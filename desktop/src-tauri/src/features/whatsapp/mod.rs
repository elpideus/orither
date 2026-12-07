//! WhatsApp. Its page is WhatsApp Web by default, see [`web`], or Orither's own
//! client once the person chooses it, see [`native`]. The recent chats on its
//! tile come from the phone's notifications, which the phone keeps, or from the
//! client while it is on.

#[cfg(any(target_os = "linux", windows))]
mod common;
#[cfg(target_os = "linux")]
mod look;
pub mod native;
#[cfg(target_os = "linux")]
mod web;
#[cfg(windows)]
#[path = "web_windows.rs"]
mod web;

use std::{path::PathBuf, sync::Arc};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime};

use super::{Feature, Phone, notifications};
use native::{Client, Note, Outside};

/// The phone's WhatsApp apps, whose notifications open in the WhatsApp page.
const APPS: [&str; 2] = ["com.whatsapp", "com.whatsapp.w4b"];
/// What the page asks of WhatsApp Web. The rest goes to the phone, or to the client.
const METHODS: [&str; 4] = ["web", "place", "reload", "reveal"];
/// Where the client keeps its account, under the app's data and cache folders.
const FOLDER: &str = "whatsapp-client";
/// The key of the client's notifications on this computer.
const NOTE: &str = "whatsapp/";

pub fn owns(app: &str) -> bool {
    APPS.contains(&app)
}

/// The chat a notification from the phone is about.
pub struct Chat {
    pub title: String,
    /// WhatsApp's own id for it, when the phone said.
    pub id: Option<String>,
}

fn client<R: Runtime>(app: &AppHandle<R>) -> Option<Arc<Client>> {
    app.try_state::<Arc<Client>>().map(|client| client.inner().clone())
}

/// Whether the client is on and linked, which tells of new messages itself, so
/// that the phone's WhatsApp notifications do not show as well.
pub fn tells_of_messages(app: &AppHandle) -> bool {
    client(app).is_some_and(|client| client.active())
}

/// Whether WhatsApp Web may start: never while the client is chosen.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
fn web_allowed(app: &AppHandle) -> bool {
    !client(app).is_some_and(|client| client.native())
}

/// Shows the WhatsApp page, on this chat if it can be found.
pub fn open(phone: &Phone, chat: Chat) {
    show_page(phone);
    if let Some(client) = client(&phone.app).filter(|client| client.native()) {
        if let Some(id) = client.find(chat.id.as_deref(), &chat.title, same_chat) {
            phone.tell_ui("whatsapp", "open", json!({ "chat": id }));
        }
        return;
    }
    web::open(phone, chat);
}

#[cfg(any(target_os = "linux", windows))]
fn same_chat(phone: &str, kept: &str) -> bool {
    common::same_chat(phone, kept)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn same_chat(phone: &str, kept: &str) -> bool {
    phone.trim().eq_ignore_ascii_case(kept.trim())
}

fn show_page(phone: &Phone) {
    crate::show_window(&phone.app);
    phone.tell_ui("whatsapp", "show", Value::Null);
}

/// What the client reaches: the window, the desktop's notifications, and WhatsApp Web.
struct Desk {
    phone: Phone,
    notes: notifications::Own,
}

impl Outside for Desk {
    fn tell(&self, method: &str, body: Value) {
        self.phone.tell_ui("whatsapp", method, body);
    }

    fn notify(&self, note: Note) {
        let key = format!("{NOTE}{}", note.chat);
        self.notes.show(notifications::OwnNote {
            key,
            app: APPS[0].into(),
            label: "WhatsApp".into(),
            title: note.title,
            text: note.text,
            icon: note.picture,
            conversation: Some(note.chat),
        });
    }

    fn unnotify(&self, chat: &str) {
        self.notes.close(format!("{NOTE}{chat}"));
    }

    fn went_native(&self) {
        web::stop(&self.phone);
    }
}

pub struct WhatsApp {
    phone: Phone,
    client: Arc<Client>,
}

impl WhatsApp {
    pub fn new(phone: Phone, notes: notifications::Own) -> Arc<dyn Feature> {
        let path = phone.app.path();
        let folders = path.app_data_dir().and_then(|data| Ok((data, path.app_cache_dir()?, path.app_config_dir()?)));
        let (data, cache, config) =
            folders.unwrap_or_else(|_| (PathBuf::from(FOLDER), PathBuf::from(FOLDER), PathBuf::from(".")));
        let desk = Arc::new(Desk { phone: phone.clone(), notes });
        let client = Client::new(
            data.join(FOLDER),
            cache.join(FOLDER),
            config.join(format!("{FOLDER}.json")),
            native::helper::Way::here(),
            desk,
        );
        phone.app.manage(client.clone());
        web::install(&phone);
        client.start();
        Arc::new(Self { phone, client })
    }

    /// What the page asks of the client.
    async fn native(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        let client = &self.client;
        let text = |name: &str| body[name].as_str().filter(|text| !text.is_empty());
        let chat = || text("chat").context("which chat?");
        Some(match method {
            "client" => Ok(client.status()),
            "use" => client.choose(body["mode"] == "native", body["understood"] == true).map(|()| client.status()),
            "link" => client.link(text("phone")).map(|()| Value::Null),
            "cancel" => {
                client.cancel().await;
                Ok(Value::Null)
            }
            "unlink" => client.unlink().await,
            "options" => {
                client.options(body["receipts"].as_bool(), body["notify"].as_bool());
                Ok(client.status())
            }
            "list" => Ok(client.list()),
            "messages" => chat().map(|chat| client.messages(chat, text("before"))),
            "send" => match chat() {
                Ok(chat) => {
                    let file = text("file").map(PathBuf::from);
                    client.send(chat, body["text"].as_str().unwrap_or_default(), text("quote"), file.as_deref()).await
                }
                Err(err) => Err(err),
            },
            "read" => match chat() {
                Ok(chat) => client.read(chat).await.map(|()| Value::Null),
                Err(err) => Err(err),
            },
            "viewing" => {
                client.viewing(text("chat").map(str::to_owned));
                Ok(Value::Null)
            }
            "save" => self.save(body).await,
            _ => return None,
        })
    }

    /// Saves a message's file in Downloads, under a name not taken yet.
    async fn save(&self, body: &Value) -> Result<Value> {
        let (chat, id) =
            (body["chat"].as_str().context("which chat?")?, body["id"].as_str().context("which message?")?);
        let (path, _) = self.client.file(chat, id).await?;
        let name = self.client.file_name(chat, id).unwrap_or_else(|| "WhatsApp file".into());
        let downloads = self.phone.app.path().download_dir()?;
        std::fs::create_dir_all(&downloads)?;
        let saved = free_name(&downloads, &name);
        std::fs::copy(&path, &saved).with_context(|| format!("saving in {}", downloads.display()))?;
        let name = saved.file_name().map(|name| name.to_string_lossy().into_owned());
        self.phone.tell_ui("whatsapp", "saved", json!({ "name": name, "path": saved }));
        Ok(json!({ "path": saved }))
    }
}

#[cfg(any(target_os = "linux", windows))]
use common::free_name;

/// A name in the folder that nothing has yet.
#[cfg(not(any(target_os = "linux", windows)))]
fn free_name(folder: &std::path::Path, suggested: &str) -> PathBuf {
    let name = std::path::Path::new(suggested).file_name().map_or_else(|| "Download".into(), ToOwned::to_owned);
    folder.join(name)
}

/// The client's pictures and files, for `orither://localhost/whatsapp/…`: the
/// bytes and their type.
pub async fn media<R: Runtime>(app: &AppHandle<R>, method: &str, body: &Value) -> Result<(Vec<u8>, Option<String>)> {
    let client = client(app).context("no WhatsApp client")?;
    let text = |name: &str| body[name].as_str().context("asked for nothing");
    let (path, mime) = match method {
        "picture" => (client.picture(text("id")?).await?.context("no picture")?, None),
        "file" => client.file(text("chat")?, text("id")?).await?,
        _ => bail!("WhatsApp has no {method}"),
    };
    Ok((tokio::fs::read(path).await?, mime))
}

#[async_trait::async_trait]
impl Feature for WhatsApp {
    fn id(&self) -> &'static str {
        "whatsapp"
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        // A chat picked from the home page opens like a click on its notification.
        if method == "chat" {
            let title = body["title"].as_str().unwrap_or_default().to_owned();
            open(&self.phone, Chat { title, id: body["id"].as_str().map(str::to_owned) });
            return Some(Ok(Value::Null));
        }
        if let Some(answer) = self.native(method, body).await {
            return Some(answer);
        }
        if !METHODS.contains(&method) {
            return None;
        }
        Some(web::command(&self.phone, method, body).await)
    }

    fn stopping(&self) {
        self.client.stopping();
    }
}

/// Elsewhere, Orither has no WhatsApp Web of its own yet.
#[cfg(not(any(target_os = "linux", windows)))]
mod web {
    use anyhow::{Result, bail};
    use serde_json::{Value, json};

    use super::{Chat, Phone};

    pub fn install(_phone: &Phone) {}

    pub fn stop(_phone: &Phone) {}

    pub fn open(_phone: &Phone, _chat: Chat) {}

    pub async fn command(_phone: &Phone, method: &str, _body: &Value) -> Result<Value> {
        match method {
            "web" => Ok(json!({ "state": "unsupported", "unread": 0 })),
            _ => bail!("WhatsApp Web is only built in on Linux and Windows for now"),
        }
    }
}
