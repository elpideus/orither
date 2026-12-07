//! AI tools: Orither as an MCP server, so that Claude Code, Demido Studio or any agent can
//! use the phone through it, as far as the person lets them.
//!
//! `orither --mcp` ([`mcp`]) speaks MCP on its standard input and output and passes each tool
//! call over the control channel ([`control`]) to the running Orither. There the tool's
//! arguments become a plan ([`catalogue`]), the person's choices decide whether it may run and
//! whether to ask first ([`consent`]), and the plan runs as the same calls the UI makes.

pub mod catalogue;
mod consent;
mod control;
pub mod mcp;

use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use async_trait::async_trait;
use orither_link::PeerId;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, async_runtime};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

use self::{
    catalogue::{Invalid, Kind, Output, Plan, Step, base64},
    consent::{Allowed, Answer, Choice, Entry, Gate, Refusal},
};
use crate::{
    features::{Feature, Phone},
    link::Link,
};

/// Runs this program as an MCP server instead, see [`mcp`].
pub const MCP: &str = "--mcp";

/// How long Orither looks up names for a question before it asks without them.
const DESCRIBING_TAKES_AT_MOST: Duration = Duration::from_secs(3);

/// Where the control channel listens, to take it away as Orither quits.
static LISTENING: OnceLock<PathBuf> = OnceLock::new();

/// Answers Settings and the question to the person, and keeps the gate.
pub struct Agents {
    gate: Arc<Gate>,
}

impl Agents {
    pub fn new(phone: Phone) -> Arc<dyn Feature> {
        let gate = Arc::new(Gate::new(phone.clone()));
        phone.app.manage(gate.clone());
        Arc::new(Self { gate })
    }
}

#[async_trait]
impl Feature for Agents {
    fn id(&self) -> &'static str {
        "ai"
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        let gate = &self.gate;
        Some(match method {
            "state" => Ok(gate.state()),
            "enable" => {
                gate.set_enabled(body["on"].as_bool().unwrap_or(false));
                Ok(gate.state())
            }
            "choose" => {
                let tool = body["tool"].as_str().unwrap_or_default();
                match serde_json::from_value::<Choice>(body["choice"].clone()) {
                    Ok(choice) if gate.choose(tool, choice) => Ok(gate.state()),
                    _ => Err(anyhow!("no such tool or choice")),
                }
            }
            "answer" => match (body["id"].as_u64(), serde_json::from_value::<Answer>(body["answer"].clone())) {
                (Some(id), Ok(answer)) => Ok(json!(gate.answer(id, answer))),
                _ => Err(anyhow!("an answer needs an id and once, always or deny")),
            },
            "log" => Ok(json!(gate.log())),
            "forget" => {
                gate.forget();
                Ok(Value::Null)
            }
            _ => return None,
        })
    }

    fn stopping(&self) {
        if let Some(path) = LISTENING.get() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Opens the control channel, for as long as Orither runs.
pub fn listen(app: &AppHandle) {
    let runner: Arc<dyn control::Runner> = Arc::new(AppRunner { app: app.clone() });
    match async_runtime::block_on(async { control::listen(runner) }) {
        Ok(path) => {
            tracing::info!("AI tools reach Orither at {}", path.display());
            let _ = LISTENING.set(path);
        }
        Err(err) => tracing::warn!("AI tools cannot reach Orither: {err:#}"),
    }
}

struct AppRunner {
    app: AppHandle,
}

#[async_trait]
impl control::Runner for AppRunner {
    async fn run(&self, name: String, arguments: Value, client: String) -> Result<Vec<Value>, String> {
        use_tool(&self.app, &name, &arguments, &client).await
    }
}

/// A sentence from a reason: a capital first, a full stop last.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    let mut said: String = chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default();
    if !said.ends_with(['.', '?', '!']) {
        said.push('.');
    }
    said
}

/// Uses one tool for an AI tool: plans it, lets the person decide, runs it, and logs it.
async fn use_tool(app: &AppHandle, name: &str, arguments: &Value, client: &str) -> Result<Vec<Value>, String> {
    let gate = app.state::<Arc<Gate>>().inner().clone();
    let link = app.state::<Link>();
    // Said as it is, since it may start with a tool's or an argument's name.
    let mut plan = catalogue::plan(name, arguments).map_err(|Invalid(why)| format!("{why}."))?;
    let entry = |outcome: &str, detail: Option<String>, plan: &Plan, phone: Option<String>| Entry {
        time: consent::now(),
        client: client.to_owned(),
        tool: plan.tool.name.to_owned(),
        phrase: plan.phrase.clone(),
        kind: plan.tool.kind,
        outcome: outcome.to_owned(),
        detail,
        phone,
    };
    if !gate.enabled() {
        gate.record(entry("refused", Some(Refusal::Off.to_person().into()), &plan, None));
        return Err(Refusal::Off.to_ai());
    }
    let peer = resolve(&link, plan.phone.as_deref())?;
    let phone = phone_name(&link, peer);
    if plan.tool.kind == Kind::Act {
        let _ = tokio::time::timeout(DESCRIBING_TAKES_AT_MOST, describe(&link, peer, &mut plan)).await;
    }
    // From here on the AI tool may give up waiting, which ends this before anything is logged.
    let mut unfinished = Unfinished { gate: &gate, entry: Some(entry("withdrawn", Some("It stopped waiting".into()), &plan, phone.clone())) };
    let allowed = match gate.admit(plan.tool, &plan.phrase, client, phone.as_deref()).await {
        Ok(allowed) => allowed,
        Err(refusal) => {
            unfinished.entry = None;
            let outcome = if refusal == Refusal::Off { "refused" } else { "denied" };
            gate.record(entry(outcome, Some(refusal.to_person().into()), &plan, phone));
            return Err(refusal.to_ai());
        }
    };
    let how = match (allowed, plan.tool.kind) {
        (Allowed::Asked, _) => "You allowed it",
        (Allowed::Already, Kind::Read) => "Reading is allowed",
        (Allowed::Already, Kind::Act) => "Always allowed",
    };
    let ran = run(&link, peer, &plan).await;
    unfinished.entry = None;
    match ran {
        Ok(content) => {
            gate.record(entry("done", Some(how.into()), &plan, phone));
            Ok(content)
        }
        Err(err) => {
            let why = sentence(&format!("{err:#}"));
            gate.record(entry("failed", Some(why.clone()), &plan, phone));
            Err(why)
        }
    }
}

/// Logs a use the AI tool gave up on before it ended.
struct Unfinished<'a> {
    gate: &'a Gate,
    entry: Option<Entry>,
}

impl Drop for Unfinished<'_> {
    fn drop(&mut self) {
        if let Some(entry) = self.entry.take() {
            self.gate.record(entry);
        }
    }
}

/// The phone an AI tool named, by id or by name. None means the phone in focus.
fn resolve(link: &Link, phone: Option<&str>) -> Result<Option<PeerId>, String> {
    let Some(wanted) = phone.map(str::trim).filter(|wanted| !wanted.is_empty()) else { return Ok(None) };
    let peers = link.phone().node.peers();
    if let Some(found) = peers.iter().find(|status| status.peer.id.to_string() == wanted) {
        return Ok(Some(found.peer.id));
    }
    let named: Vec<PeerId> =
        peers.iter().filter(|status| status.peer.device.name.to_lowercase() == wanted.to_lowercase()).map(|status| status.peer.id).collect();
    match named.as_slice() {
        [one] => Ok(Some(*one)),
        [] => Err(format!("No linked phone is called {}. phones_list says which are.", catalogue::shortened(wanted, 40))),
        _ => Err(format!("Several phones are called {}. Give one's id, from phones_list.", catalogue::shortened(wanted, 40))),
    }
}

/// The phone a use is for, named only when there is more than one to tell apart.
fn phone_name(link: &Link, peer: Option<PeerId>) -> Option<String> {
    let peers = link.phone().node.peers();
    if peers.len() < 2 {
        return None;
    }
    let target = peer.or_else(|| link.phone().session().ok().map(|session| session.peer()))?;
    peers.into_iter().find(|status| status.peer.id == target).map(|status| status.peer.device.name)
}

/// Puts names in a question in place of ids, where the phone can say them quickly.
async fn describe(link: &Link, peer: Option<PeerId>, plan: &mut Plan) {
    let on = peer.map(|peer| peer.to_string());
    let on = on.as_deref();
    let ask = |feature: &'static str, method: &'static str, body: Value| async move { link.call_on(on, feature, method, body).await.ok() };
    let text = |value: &Value, key: &str| value[key].as_str().filter(|text| !text.is_empty()).map(str::to_owned);
    match (plan.tool.name, plan.steps.last()) {
        ("calls_answer" | "calls_decline" | "calls_hang_up", Some(Step::Call { body, .. })) => {
            let Some(listed) = ask("calls", "list", json!({})).await else { return };
            let calls = listed["calls"].as_array().cloned().unwrap_or_default();
            let Some(call) = calls.iter().find(|call| call["id"] == body["id"]) else { return };
            let Some(who) = text(call, "name").or_else(|| text(call, "number")) else { return };
            let app = text(call, "appLabel").map(|app| format!(" on {app}")).unwrap_or_default();
            let who = catalogue::shortened(&who, 50);
            plan.phrase = match plan.tool.name {
                "calls_answer" => format!("answer the call from {who}{app}"),
                "calls_decline" => format!("decline the call from {who}{app}"),
                _ => format!("hang up the call with {who}{app}"),
            };
        }
        ("calls_place_app_call", Some(Step::Call { body, .. })) => {
            let Some(contacts) = ask("calls", "contacts", json!({ "limit": 2000 })).await else { return };
            for contact in contacts.as_array().into_iter().flatten() {
                for app in contact["apps"].as_array().into_iter().flatten() {
                    if app["data"] == body["data"] {
                        let who = catalogue::shortened(&text(contact, "name").unwrap_or_else(|| "a contact".into()), 50);
                        let on = text(app, "appLabel").unwrap_or_else(|| "an app".into());
                        let video = if app["video"] == true { " with video" } else { "" };
                        plan.phrase = format!("call {who} on {on}{video}");
                        return;
                    }
                }
            }
        }
        ("notifications_open" | "notifications_dismiss", Some(step)) => {
            let key = match step {
                Step::OpenNotification { key } => json!(key),
                Step::Call { body, .. } => body["key"].clone(),
                _ => return,
            };
            let Some(listed) = ask("notifications", "list", Value::Null).await else { return };
            let Some(shown) = listed.as_array().into_iter().flatten().find(|shown| shown["key"] == key) else { return };
            let from = text(shown, "label").map(|label| format!(" from {label}")).unwrap_or_default();
            let title = text(shown, "title").map(|title| format!(" “{}”", catalogue::shortened(&title, 50))).unwrap_or_default();
            let verb = if plan.tool.name == "notifications_open" { "open" } else { "dismiss" };
            plan.phrase = format!("{verb} the notification{title}{from}");
        }
        ("apps_open" | "apps_open_window", Some(Step::Call { body, .. })) => {
            let Some(apps) = ask("apps", "list", Value::Null).await else { return };
            let Some(app) = apps.as_array().into_iter().flatten().find(|app| app["package"] == body["package"]) else { return };
            let Some(label) = text(app, "label") else { return };
            let label = catalogue::shortened(&label, 50);
            plan.phrase = if plan.tool.name == "apps_open" { format!("open {label} on your phone") } else { format!("open {label} in a window on this computer") };
        }
        ("phones_select", _) => {
            if let Some(name) = phone_name(link, peer).or_else(|| {
                let peers = link.phone().node.peers();
                peers.into_iter().find(|status| Some(status.peer.id) == peer).map(|status| status.peer.device.name)
            }) {
                plan.phrase = format!("put {} in focus", catalogue::shortened(&name, 40));
            }
        }
        ("files_write", Some(Step::Write { body, data, .. })) => {
            let Some(listed) = ask("files", "list", json!({ "path": body["folder"] })).await else { return };
            let taken = listed.as_array().into_iter().flatten().any(|entry| entry["name"] == body["name"] && entry["folder"] != true);
            if taken {
                let name = catalogue::shortened(body["name"].as_str().unwrap_or_default(), 60);
                let folder = catalogue::shortened(body["folder"].as_str().unwrap_or_default(), 60);
                plan.phrase = format!("replace {name} in {folder} on your phone with a new one ({})", catalogue::size(data.len()));
            }
        }
        _ => {}
    }
}

/// Runs a plan's steps in order, and gives back what the AI tool gets.
async fn run(link: &Link, peer: Option<PeerId>, plan: &Plan) -> Result<Vec<Value>> {
    let on = peer.map(|peer| peer.to_string());
    let mut last = Value::Null;
    let mut read: Option<(Vec<u8>, bool)> = None;
    for step in &plan.steps {
        match step {
            Step::Phones => last = phones(link),
            Step::Select => {
                let peer = peer.context("which phone?")?;
                link.select(Some(peer));
                last = Value::Null;
            }
            Step::Call { feature, method, body, optional } => {
                let mut body = body.clone();
                // The computer's calls feature takes the phone in the body.
                if *feature == "calls" && ["route", "audio"].contains(method) && let Some(on) = &on {
                    body["peer"] = json!(on);
                }
                match link.call_on(on.as_deref(), feature, method, body).await {
                    Ok(answer) => last = answer,
                    Err(err) if *optional => tracing::debug!("{feature}/{method} for an AI tool: {err:#}"),
                    Err(err) => return Err(err),
                }
            }
            Step::Notify { feature, method, body } => {
                link.session_for(on.as_deref())?.notify(feature, method, body.clone())?;
            }
            Step::Read { feature, method, body, limit } => {
                let session = link.session_for(on.as_deref())?;
                let stream = session.open(feature, method, body.clone()).await?;
                read = Some(read_at_most(stream.recv, *limit).await?);
            }
            Step::Write { feature, method, body, data } => {
                let session = link.session_for(on.as_deref())?;
                let mut stream = session.open(feature, method, body.clone()).await?;
                AsyncWriteExt::write_all(&mut stream.send, data).await?;
                stream.send.finish()?;
                tokio::io::copy(&mut stream.recv, &mut tokio::io::sink()).await?;
            }
            Step::OpenNotification { key } => open_notification(link, peer, key).await?,
            Step::Settings => {
                let notifications = link.call("notifications", "state", Value::Null).await?;
                let clipboard = link.call("clipboard", "state", Value::Null).await?;
                last = json!({
                    "show_phone_notifications": notifications["enabled"],
                    "share_the_clipboard": clipboard["enabled"],
                });
            }
        }
    }
    shape(&plan.output, last, read)
}

/// The linked phones, as an AI tool needs them.
fn phones(link: &Link) -> Value {
    let in_use = link.phone().session().ok().map(|session| session.peer());
    let phones: Vec<Value> = link
        .phone()
        .node
        .peers()
        .into_iter()
        .map(|status| {
            json!({
                "id": status.peer.id.to_string(),
                "name": status.peer.device.name,
                "kind": status.peer.device.kind,
                "connected": status.online,
                "route": status.route,
                "in_focus": Some(status.peer.id) == in_use,
                "linked_at": status.peer.paired_at * 1000,
            })
        })
        .collect();
    json!(phones)
}

/// Reads a stream up to `limit` bytes, and says whether there was more.
async fn read_at_most(mut stream: impl AsyncRead + Unpin, limit: usize) -> Result<(Vec<u8>, bool)> {
    let mut bytes = Vec::new();
    let mut buffer = vec![0; 64 * 1024];
    while bytes.len() <= limit {
        let read = stream.read(&mut buffer).await?;
        if read == 0 {
            return Ok((bytes, false));
        }
        bytes.extend_from_slice(&buffer[..read]);
    }
    bytes.truncate(limit);
    Ok((bytes, true))
}

/// Opens a notification as a click on it does, from what the phone lists for it.
async fn open_notification(link: &Link, peer: Option<PeerId>, key: &str) -> Result<()> {
    let in_use = link.phone().session()?.peer();
    if peer.is_some_and(|peer| peer != in_use) {
        bail!("notifications open from the phone in focus; put that phone in focus first (phones_select)");
    }
    let listed = link.call_on(None, "notifications", "list", Value::Null).await?;
    let shown = listed.as_array().into_iter().flatten().find(|shown| shown["key"] == key).context("that notification is gone")?;
    let body = json!({
        "key": key,
        "app": shown["app"],
        "label": shown["label"],
        "title": shown["title"],
        "conversation": shown["conversation"],
    });
    link.call("notifications", "open", body).await?;
    Ok(())
}

fn text(text: impl Into<String>) -> Value {
    json!({ "type": "text", "text": text.into() })
}

/// Pictures a file's name says it is.
fn picture_type(name: &str) -> Option<&'static str> {
    let extension = name.rsplit_once('.')?.1.to_lowercase();
    Some(match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
}

/// Text, if the bytes are text; a file cut short may end in half a character.
fn as_text(bytes: &[u8], cut: bool) -> Option<&str> {
    if bytes.contains(&0) {
        return None;
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Some(text),
        Err(err) if cut && err.error_len().is_none() => std::str::from_utf8(&bytes[..err.valid_up_to()]).ok(),
        Err(_) => None,
    }
}

/// What an AI tool gets: MCP content blocks.
fn shape(output: &Output, last: Value, read: Option<(Vec<u8>, bool)>) -> Result<Vec<Value>> {
    let json_text = |value: &Value| text(value.to_string());
    Ok(match output {
        Output::Json if last.is_null() => vec![text("Nothing.")],
        Output::Json => vec![json_text(&last)],
        Output::Done if last.is_null() || last == true => vec![text("Done.")],
        Output::Done => vec![text("Done."), json_text(&last)],
        Output::Image(mime) => {
            let (bytes, _) = read.context("nothing was read")?;
            if bytes.is_empty() {
                bail!("the phone has no picture of it");
            }
            vec![json!({ "type": "image", "data": base64::encode(&bytes), "mimeType": mime })]
        }
        Output::File(name) => {
            let (bytes, cut) = read.context("nothing was read")?;
            let note = cut.then(|| text(format!("This is the first {} of the file; it goes on. Ask again with a larger max_bytes, up to 4 MiB, to read more.", catalogue::size(bytes.len()))));
            let mut blocks = if bytes.is_empty() {
                vec![text("The file is empty, or the phone could not read it.")]
            } else if let (Some(mime), false) = (picture_type(name), cut) {
                vec![json!({ "type": "image", "data": base64::encode(&bytes), "mimeType": mime })]
            } else if let Some(content) = as_text(&bytes, cut) {
                vec![text(content)]
            } else {
                vec![
                    text(format!("{name} is not text ({}). Its bytes follow as base64.", catalogue::size(bytes.len()))),
                    json!({ "type": "resource", "resource": { "uri": format!("orither://phone/files/{}", name), "mimeType": "application/octet-stream", "blob": base64::encode(&bytes) } }),
                ]
            };
            blocks.extend(note);
            blocks
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_back_is_shaped_for_a_model() {
        assert_eq!(shape(&Output::Json, json!([{ "a": 1 }]), None).unwrap(), vec![text(r#"[{"a":1}]"#)]);
        assert_eq!(shape(&Output::Done, Value::Null, None).unwrap(), vec![text("Done.")]);
        let picture = shape(&Output::Image("image/jpeg"), Value::Null, Some((vec![1, 2, 3], false))).unwrap();
        assert_eq!(picture[0], json!({ "type": "image", "data": "AQID", "mimeType": "image/jpeg" }));
        assert!(shape(&Output::Image("image/jpeg"), Value::Null, Some((vec![], false))).is_err());

        let file = |name: &str, bytes: &[u8], cut: bool| shape(&Output::File(name.into()), Value::Null, Some((bytes.to_vec(), cut))).unwrap();
        assert_eq!(file("notes.txt", b"hello", false), vec![text("hello")]);
        // Cut in the middle of "è", the text up to it, and a word that it goes on.
        let cut = file("notes.txt", "caffè".as_bytes().split_last().unwrap().1, true);
        assert_eq!(cut[0], text("caff"));
        assert!(cut[1]["text"].as_str().unwrap().contains("goes on"));
        assert_eq!(file("a.PNG", &[137, 80], false)[0]["type"], "image");
        let binary = file("a.bin", &[0, 159, 146, 150], false);
        assert_eq!(binary[1]["resource"]["blob"], base64::encode(&[0, 159, 146, 150]));
    }

    #[test]
    fn reasons_read_as_sentences() {
        assert_eq!(sentence("number is needed"), "Number is needed.");
        assert_eq!(sentence("Done."), "Done.");
    }

    #[tokio::test]
    async fn a_read_stops_at_its_limit() {
        let data = vec![7u8; 1000];
        assert_eq!(read_at_most(&data[..], 10).await.unwrap(), (vec![7; 10], true));
        assert_eq!(read_at_most(&data[..], 1000).await.unwrap(), (data.clone(), false));
    }
}
