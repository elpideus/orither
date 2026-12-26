//! WhatsApp. Its page is Orither's own client, see [`native`], or WhatsApp Web
//! for who chooses it, see [`web`]. The recent chats on Home come from the
//! phone's notifications, which the phone keeps, or from the client while it is
//! linked.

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

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result, bail, ensure};
use base64::Engine;
use orither_link::{RemoteError, Session};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_opener::OpenerExt;
use tokio::task::spawn_blocking;

use super::{Feature, Phone, notifications, transfer};
use crate::media::copy_all;
use native::{Client, Lost, Note, OnPhones, Outside, Want};

/// The phone's WhatsApp apps, whose notifications open in the WhatsApp page.
const APPS: [&str; 2] = ["com.whatsapp", "com.whatsapp.w4b"];
/// What the page asks of WhatsApp Web. The rest goes to the phone, or to the client.
const METHODS: [&str; 3] = ["web", "place", "reload"];
/// Where the client keeps its account, under the app's data and cache folders.
const FOLDER: &str = "whatsapp-client";
/// What a phone says to a call for something the person turned off there (`TurnedOff` in its `Switches.kt`).
const TURNED_OFF: &str = "Turned off on the phone";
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

#[async_trait::async_trait]
impl Outside for Desk {
    fn tell(&self, method: &str, body: Value) {
        self.phone.tell_ui("whatsapp", method, body);
    }

    fn notify(&self, note: Note) {
        let key = format!("{NOTE}{}", note.chat.as_deref().unwrap_or_default());
        self.notes.show(notifications::OwnNote {
            key,
            app: APPS[0].into(),
            label: "WhatsApp".into(),
            title: note.title,
            text: note.text,
            icon: note.picture,
            conversation: note.chat,
        });
    }

    fn unnotify(&self, chat: &str) {
        self.notes.close(format!("{NOTE}{chat}"));
    }

    fn went_native(&self) {
        web::stop(&self.phone);
    }

    async fn search_phones(&self, lost: &Lost, to: &Path) -> OnPhones {
        let mut found = OnPhones::NoPhone;
        let mut phones = self.phone.node.peers();
        phones.sort_by_key(|phone| Some(phone.peer.id) != self.phone.selected());
        for phone in phones.iter().filter(|phone| phone.online) {
            let Ok(session) = self.phone.session_of(&phone.peer.id) else { continue };
            // Whose WhatsApp this is no phone says, so each is asked, and the file's hash decides.
            match from_phone(&session, lost, to).await {
                Ok(OnPhones::Found) => return OnPhones::Found,
                Ok(OnPhones::Nowhere) if found == OnPhones::NotAllowed => {}
                Ok(answer) => found = answer,
                Err(err) => tracing::debug!("a file of WhatsApp's did not come from a phone: {err:#}"),
            }
        }
        found
    }
}

/// Looks for a file in WhatsApp's folders on one phone.
async fn from_phone(session: &Session, lost: &Lost, to: &Path) -> Result<OnPhones> {
    let wanted = json!({ "kind": lost.kind, "size": lost.size, "sha256": lost.sha256, "at": lost.at });
    let answer = match session.call("files", "find", wanted).await {
        Ok(answer) => answer,
        Err(err) if err.to_string() == TURNED_OFF => return Ok(OnPhones::NotAllowed),
        // The phone answered that it could not.
        Err(err) if err.is::<RemoteError>() => return Ok(OnPhones::Nowhere),
        Err(err) => return Err(err),
    };
    if answer["allowed"] != true {
        return Ok(OnPhones::NotAllowed);
    }
    let Some(path) = answer["path"].as_str() else { return Ok(OnPhones::Nowhere) };
    let stream = session.open("files", "read", json!({ "path": path })).await?;
    copy_all(stream.recv, tokio::fs::File::create(to).await?).await?;
    Ok(OnPhones::Found)
}

pub struct WhatsApp {
    phone: Phone,
    client: Arc<Client>,
    #[cfg(target_os = "linux")]
    playing: Arc<crate::playing::Playing>,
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
        #[cfg(target_os = "linux")]
        let playing = Arc::<crate::playing::Playing>::default();
        // Also for the page's start, which closes what an earlier page had open.
        #[cfg(target_os = "linux")]
        phone.app.manage(playing.clone());
        Arc::new(Self {
            phone,
            client,
            #[cfg(target_os = "linux")]
            playing,
        })
    }

    /// What the page asks of the client.
    async fn native(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        let client = &self.client;
        let text = |name: &str| body[name].as_str().filter(|text| !text.is_empty());
        Some(match method {
            "client" => Ok(client.status()),
            "use" => client.choose(body["mode"] == "native", body["understood"] == true).map(|()| client.status()),
            "link" => client.link(text("phone")).map(|()| Value::Null),
            "connect" => {
                client.connect();
                Ok(client.status())
            }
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
            "people" => Ok(client.people()),
            "search" => {
                let (client, words) = (client.clone(), text("text").unwrap_or_default().to_owned());
                let chat = text("chat").map(str::to_owned);
                let found = spawn_blocking(move || client.search(&words, chat.as_deref())).await;
                found.map_err(Into::into)
            }
            "viewing" => {
                client.viewing(body["here"] == true, text("chat").map(str::to_owned));
                Ok(Value::Null)
            }
            "record" => client.record(text("what").unwrap_or_default()).await,
            "attach" => attach(client, body),
            "detach" => {
                client.files().detach(text("token").unwrap_or_default());
                Ok(Value::Null)
            }
            #[cfg(target_os = "linux")]
            "play" => self.play(body).await,
            #[cfg(target_os = "linux")]
            "stop" => {
                self.playing.close(text("address").unwrap_or_default());
                Ok(Value::Null)
            }
            "messages" | "about" | "info" | "read" | "typing" | "draft" | "older" | "set_chat" | "send" => {
                match text("chat").context("which chat?") {
                    Ok(chat) => self.in_chat(method, chat, body).await,
                    Err(err) => Err(err),
                }
            }
            "again" | "forward" | "react" | "vote" | "edit" | "delete" | "played" | "fetch" | "save" | "open" => {
                match text("chat").zip(text("id")).context("which message?") {
                    Ok((chat, id)) => self.on_message(method, chat, id, body).await,
                    Err(err) => Err(err),
                }
            }
            _ => return None,
        })
    }

    /// Where WebKit plays a sound or a video from until told to `stop`: a message's, or a file's
    /// chosen for sending.
    #[cfg(target_os = "linux")]
    async fn play(&self, body: &Value) -> Result<Value> {
        let text = |name: &str| body[name].as_str().context("play what?");
        let (path, mime, to_send) = if body["token"].is_string() {
            let file = self.client.files().attached(text("token")?)?;
            (file.path, Some(file.mime), true)
        } else {
            let (path, mime) = self.client.file(text("chat")?, text("id")?).await?;
            (path, mime, false)
        };
        Ok(json!({ "address": self.playing.open(path, mime, to_send)? }))
    }

    async fn in_chat(&self, method: &str, chat: &str, body: &Value) -> Result<Value> {
        let client = &self.client;
        let text = |name: &str| body[name].as_str().unwrap_or_default();
        match method {
            "messages" => {
                let want = if let Some(ids) = body["ids"].as_array() {
                    Want::These(ids.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                } else if let Some(id) = body["before"].as_str() {
                    Want::Before(id.to_owned())
                } else if let Some(id) = body["around"].as_str() {
                    Want::Around(id.to_owned())
                } else {
                    Want::Newest
                };
                return Ok(client.messages(chat, &want));
            }
            "about" => return Ok(client.about(chat)),
            "info" => return client.info(chat).await,
            "send" => return client.send(chat, body).await,
            "read" => client.read(chat).await,
            "typing" => client.typing(chat, text("state")).await,
            "draft" => client.draft(chat, text("text")),
            "older" => client.older(chat).await?,
            _ => client.set_chat(chat, body).await?,
        }
        Ok(Value::Null)
    }

    async fn on_message(&self, method: &str, chat: &str, id: &str, body: &Value) -> Result<Value> {
        let client = &self.client;
        let texts = |name: &str| -> Vec<String> {
            body[name].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
        };
        let text = |name: &str| body[name].as_str().unwrap_or_default();
        match method {
            "again" => client.again(chat, id)?,
            "forward" => client.forward(chat, id, &texts("to")).await?,
            "react" => client.react(chat, id, text("emoji")).await?,
            "vote" => client.vote(chat, id, texts("answers")).await?,
            "edit" => client.edit(chat, id, text("text")).await?,
            "delete" => client.delete(chat, id, body["everyone"] == true).await?,
            "played" => client.played(chat, id).await?,
            "save" => return self.save(chat, id).await,
            "open" => {
                let (path, mime) = client.file(chat, id).await?;
                let mime = mime.unwrap_or_default();
                // What someone sent is only opened if opening it cannot run it.
                let harmless = ["image/", "video/", "audio/", "application/pdf"].iter().any(|kind| mime.starts_with(kind));
                ensure!(harmless, "Save it first, then open it from Downloads");
                self.phone.app.opener().open_path(path.to_string_lossy(), None::<&str>)?;
            }
            // Fetched, so that the page can show it, or say why it cannot.
            _ => drop(client.file(chat, id).await?),
        }
        Ok(Value::Null)
    }

    /// Saves a message's file in Downloads, under a name not taken yet.
    async fn save(&self, chat: &str, id: &str) -> Result<Value> {
        let (path, _) = self.client.file(chat, id).await?;
        let name = self.client.file_name(chat, id).unwrap_or_else(|| "WhatsApp file".into());
        let saved = transfer::save_copy(&path, &transfer::downloads(&self.phone.app)?, &name).await?;
        transfer::tell_saved(&self.phone, "Downloads", vec![saved]);
        Ok(Value::Null)
    }
}

/// Files to send: by their paths, or the bytes of one that has none.
fn attach(client: &Client, body: &Value) -> Result<Value> {
    if let Some(data) = body["data"].as_str() {
        let bytes = base64::engine::general_purpose::STANDARD.decode(data).context("the file came broken")?;
        let file = client.files().attach_bytes(body["name"].as_str().unwrap_or("file"), &bytes)?;
        return Ok(json!({ "files": [file] }));
    }
    let paths = body["paths"].as_array().into_iter().flatten().filter_map(Value::as_str).map(PathBuf::from);
    Ok(json!({ "files": client.files().attach_paths(&paths.collect::<Vec<_>>())? }))
}

/// The client's pictures and files, for `orither://localhost/whatsapp/…`: where
/// each is, and its type.
pub async fn media<R: Runtime>(app: &AppHandle<R>, method: &str, body: &Value) -> Result<(PathBuf, Option<String>)> {
    let client = client(app).context("no WhatsApp client")?;
    let text = |name: &str| body[name].as_str().context("asked for nothing");
    Ok(match method {
        "picture" => (client.picture(text("id")?).await?.context("no picture")?, None),
        "file" => client.file(text("chat")?, text("id")?).await?,
        "attached" => {
            let attached = client.files().attached(text("token")?)?;
            (attached.path, Some(attached.mime))
        }
        _ => bail!("WhatsApp has no {method}"),
    })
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
