//! The helper program, `orither-whatsapp` (`helpers/whatsapp`), and how Orither
//! speaks with it: one line of JSON each way per message.
//!
//! - Orither says `{"do":"send","n":1,"chat":"<jid>","text":"…"}` and other
//!   orders (`download`, `picture`, `read`, `chat_set`, …), each with a number
//!   `n` the answer carries back, and `{"do":"sign_out"}` to unlink.
//! - The helper says `{"event":"qr","code":"…"}` (to scan, a new one now and
//!   then), `{"event":"pair_code","code":"ABCD-EFGH"}` (to type on the phone),
//!   `{"event":"linked","id","name","phone"}`, `{"event":"chat",…}`,
//!   `{"event":"message",…}`, `{"event":"name",…}`, receipts, reactions, edits,
//!   deletions, typing, and `{"event":"answer","n":1,…}` or
//!   `{"event":"answer","n":1,"error":"…"}`. `{"event":"gone","why":"…"}` says
//!   the phone unlinked it.
//!
//! What every event means is in [`super::store`], which keeps what they say.

use std::{collections::HashMap, path::PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt},
    sync::{mpsc, oneshot},
};

pub const NAME: &str = if cfg!(windows) { "orither-whatsapp.exe" } else { "orither-whatsapp" };

/// Where the helper is: beside Orither's own program, where an installer puts
/// a Tauri sidecar; in a development build, also in its own workspace's build.
pub fn find(exe: Option<PathBuf>) -> Option<PathBuf> {
    let exe = exe?;
    let folder = exe.parent()?;
    let beside = folder.join(NAME);
    if beside.is_file() {
        return Some(beside);
    }
    #[cfg(debug_assertions)]
    for up in folder.ancestors() {
        for kind in ["debug", "release"] {
            let built = up.join("helpers").join("whatsapp").join("target").join(kind).join(NAME);
            if built.is_file() {
                return Some(built);
            }
        }
    }
    None
}

/// What Orither asks of the helper while it runs.
pub enum Order {
    /// An order with an answer.
    Ask { what: Value, done: oneshot::Sender<Result<Value>> },
    /// Unlinks Orither from the phone, then the helper ends. Says whether the
    /// helper said it was unlinked.
    SignOut { done: oneshot::Sender<bool> },
}

/// How long the helper has to say it is gone after signing out.
const SIGNING_OUT: std::time::Duration = std::time::Duration::from_secs(8);

fn stopped() -> anyhow::Error {
    anyhow!("WhatsApp's helper stopped")
}

/// Speaks with the helper until it ends, or until Orither has no more orders,
/// which closes its input and so ends it. Every event goes to `heard`.
async fn talk<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin>(
    read: R,
    mut write: W,
    heard: mpsc::Sender<Value>,
    mut orders: mpsc::Receiver<Order>,
) -> Result<()> {
    let mut lines = read.lines();
    let mut waiting: HashMap<u64, oneshot::Sender<Result<Value>>> = HashMap::new();
    let mut n = 0u64;
    loop {
        tokio::select! {
            got = lines.next_line() => {
                let line = got.context("WhatsApp's helper could not be read")?.ok_or_else(stopped)?;
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                let event = v["event"].as_str().map(str::to_owned);
                match event.as_deref() {
                    Some("answer") => {
                        let answer = match v["error"].as_str() {
                            Some(error) => Err(anyhow!("WhatsApp did not do it: {error}")),
                            None => Ok(v.clone()),
                        };
                        if let Some(done) = v["n"].as_u64().and_then(|n| waiting.remove(&n)) {
                            let _ = done.send(answer);
                        }
                    }
                    Some("problem") => tracing::warn!("WhatsApp's helper: {}", v["text"].as_str().unwrap_or_default()),
                    Some(_) if heard.send(v).await.is_err() => return Ok(()),
                    _ => {}
                }
            }
            order = orders.recv() => match order {
                Some(Order::Ask { mut what, done }) => {
                    n += 1;
                    what["n"] = json!(n);
                    let said = what.to_string() + "\n";
                    if write.write_all(said.as_bytes()).await.is_err() || write.flush().await.is_err() {
                        let _ = done.send(Err(stopped()));
                        return Err(stopped());
                    }
                    waiting.insert(n, done);
                }
                Some(Order::SignOut { done }) => {
                    let _ = write.write_all(b"{\"do\":\"sign_out\"}\n").await;
                    let _ = write.flush().await;
                    // Until the helper says it is gone and ends.
                    let mut said = false;
                    let gone = async {
                        while let Ok(Some(line)) = lines.next_line().await {
                            if let Ok(v) = serde_json::from_str::<Value>(&line)
                                && v["event"] == "gone"
                            {
                                said = true;
                                let _ = heard.send(v).await;
                            }
                        }
                    };
                    let _ = tokio::time::timeout(SIGNING_OUT, gone).await;
                    let _ = done.send(said);
                    return Ok(());
                }
                // Orither stops it: its input closes as `write` goes, and it ends.
                None => return Ok(()),
            },
        }
    }
}

#[derive(Clone)]
pub enum Way {
    /// The helper program, where it is (`None`: not with this Orither).
    Helper(Option<PathBuf>),
    #[cfg(any(test, debug_assertions))]
    StandIn(std::sync::Arc<StandIn>),
}

impl Way {
    /// The helper beside this program, or, in a development build started with
    /// `ORITHER_DEV_WHATSAPP=stand-in`, its stand-in.
    pub fn here() -> Self {
        #[cfg(debug_assertions)]
        if std::env::var("ORITHER_DEV_WHATSAPP").as_deref() == Ok("stand-in") {
            tracing::info!("WhatsApp: the helper's stand-in, with made-up chats");
            return Way::StandIn(std::sync::Arc::new(StandIn {
                linger: std::time::Duration::from_secs(6),
                ..StandIn::default()
            }));
        }
        let found = find(std::env::current_exe().ok());
        match &found {
            Some(path) => tracing::info!("WhatsApp's helper: {}", path.display()),
            None => {
                tracing::info!("WhatsApp's helper ({NAME}) is not with this Orither, so its own client cannot link")
            }
        }
        Way::Helper(found)
    }

    pub fn is_missing(&self) -> bool {
        matches!(self, Way::Helper(None))
    }

    /// Runs the helper for the store in `folder` until it ends, linking by a code
    /// typed on the phone when `phone` is a number.
    pub async fn run(
        self,
        folder: PathBuf,
        phone: Option<String>,
        heard: mpsc::Sender<Value>,
        orders: mpsc::Receiver<Order>,
    ) -> Result<()> {
        match self {
            Way::Helper(None) => bail!("WhatsApp's helper ({NAME}) is not with this Orither"),
            Way::Helper(Some(program)) => {
                std::fs::create_dir_all(&folder)?;
                let log = std::fs::File::create(folder.join("helper.log"))?;
                let mut command = tokio::process::Command::new(program);
                command.arg("--store").arg(folder.join("whatsapp.db"));
                if let Some(phone) = &phone {
                    command.arg("--phone").arg(phone);
                }
                #[cfg(windows)]
                {
                    // No console window of its own.
                    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                    command.creation_flags(CREATE_NO_WINDOW);
                }
                let mut child = command
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .stderr(log)
                    .kill_on_drop(true)
                    .spawn()
                    .context("WhatsApp's helper did not start")?;
                let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
                    bail!("WhatsApp's helper has no input or output");
                };
                let ended = talk(tokio::io::BufReader::new(stdout), stdin, heard, orders).await;
                // Its input closed, it ends by itself; one that does not is ended on drop.
                let _ = tokio::time::timeout(std::time::Duration::from_secs(3), child.wait()).await;
                ended
            }
            #[cfg(any(test, debug_assertions))]
            Way::StandIn(s) => {
                let (ours, its) = tokio::io::duplex(64 * 1024);
                tokio::spawn(stand_in(s, phone, its));
                let (read, write) = tokio::io::split(ours);
                talk(tokio::io::BufReader::new(read), write, heard, orders).await
            }
        }
    }
}

/// The helper's stand-in, for the tests and for trying the window without a
/// real account: it links when started, has a few made-up chats, and answers
/// what it is asked. Nothing reaches WhatsApp.
#[cfg(any(test, debug_assertions))]
#[derive(Default)]
pub struct StandIn {
    /// Every order, as it came.
    pub asked: std::sync::Mutex<Vec<Value>>,
    pub signed_out: std::sync::atomic::AtomicBool,
    /// How long the QR code (or the code to type) shows before the phone links.
    pub linger: std::time::Duration,
}

#[cfg(any(test, debug_assertions))]
async fn stand_in(s: std::sync::Arc<StandIn>, phone: Option<String>, side: tokio::io::DuplexStream) {
    use std::sync::atomic::Ordering;

    const ADA: &str = "15550001@s.whatsapp.net";
    const CHARLES: &str = "15550002@s.whatsapp.net";
    const MARY: &str = "15550003@s.whatsapp.net";
    const GROUP: &str = "120363000000000001@g.us";
    let (read, mut write) = tokio::io::split(side);
    let out = |v: Value| v.to_string() + "\n";
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let ago = |minutes: i64| now() - minutes * 60_000;
    let first = match &phone {
        Some(_) => json!({ "event": "pair_code", "code": "HERO-N123" }),
        None => json!({ "event": "qr", "code": "2@stand-in,not-a-real-code" }),
    };
    let _ = write.write_all(out(first).as_bytes()).await;
    tokio::time::sleep(s.linger).await;
    // A tiny picture, as WhatsApp puts one in a photo's message to show before the photo comes.
    let thumb = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDABQODxIPDRQSEBIXFRQYHjIhHhwcHj0sLiQySUBMS0dARkVQWnNiUFVtVkVGZIhlbXd7gYKBTmCNl4x9lnN+gXz/2wBDARUXFx4aHjshITt8U0ZTfHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHz/wAARCAAYACADASIAAhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9oADAMBAAIRAxEAPwCoBTwKUCngVFzCLEAqQCgCngUXOiLIgKeBRRUHFFjwKeBRRQdMWf/Z";
    for v in [
        json!({ "event": "linked", "id": ADA, "name": "Ada", "phone": "+15550001" }),
        json!({ "event": "chat", "id": CHARLES, "name": "Charles", "kind": "direct", "pinned": true }),
        json!({ "event": "message", "chat": CHARLES, "kind": "direct", "id": "m1", "from_id": CHARLES, "from_name": "Charles", "mine": false, "text": "Tea at four?", "at": ago(50), "old": true, "raw": "cmF3" }),
        json!({ "event": "message", "chat": CHARLES, "kind": "direct", "id": "m0", "from_id": ADA, "from_name": "Ada", "mine": true, "text": "Back from the marsh", "at": ago(55), "old": true, "state": "read", "raw": "cmF3" }),
        // History, as the phone sends it at linking: a chat with no name of its own and WhatsApp's unread
        // count, an old message in it, then names: the address book's, and a name someone gave themselves.
        json!({ "event": "chat", "id": MARY, "name": "", "kind": "direct", "unread": 2 }),
        json!({ "event": "message", "chat": MARY, "kind": "direct", "id": "h1", "from_id": MARY, "from_name": "", "mine": false, "text": "Hello from before.", "at": ago(300), "old": true, "raw": "cmF3" }),
        json!({ "event": "message", "chat": MARY, "kind": "direct", "id": "h2", "from_id": MARY, "from_name": "", "mine": false, "text": "Did the *herons* come back?", "at": ago(290), "old": true, "raw": "cmF3" }),
        json!({ "event": "name", "ids": [MARY, "999@lid"], "name": "Mary" }),
        json!({ "event": "name", "ids": [CHARLES], "name": "Chuck", "weak": true }),
        // A group, its members' messages, a photo with a caption, a sticker.
        json!({ "event": "chat", "id": GROUP, "name": "Heron Watch", "kind": "group", "unread": 1,
                "members": [{ "id": CHARLES, "admin": true }, { "id": MARY, "admin": false }, { "id": ADA, "admin": false }] }),
        json!({ "event": "message", "chat": GROUP, "chat_name": "Heron Watch", "kind": "group", "id": "g1", "from_id": "999@lid", "from_name": "Mary", "mine": false, "text": "Saturday at seven, by the north pool", "at": ago(130), "old": true, "raw": "cmF3" }),
        json!({ "event": "message", "chat": GROUP, "chat_name": "Heron Watch", "kind": "group", "id": "g2", "from_id": CHARLES, "from_name": "Charles", "mine": false, "text": "The nest", "at": ago(120), "old": true, "raw": "cmF3",
                "media": { "kind": "image", "mime": "image/jpeg", "size": 48_000, "width": 640, "height": 480, "thumb": thumb } }),
        json!({ "event": "message", "chat": GROUP, "chat_name": "Heron Watch", "kind": "group", "id": "g3", "from_id": "999@lid", "from_name": "Mary", "mine": false, "text": "", "at": ago(118), "old": true, "raw": "cmF3",
                "media": { "kind": "sticker", "mime": "image/webp", "size": 30, "format": "webp" } }),
        json!({ "event": "reaction", "chat": GROUP, "id": "g2", "from_id": "999@lid", "from_name": "Mary", "mine": false, "emoji": "😍" }),
        // A muted chat and an archived one.
        json!({ "event": "chat", "id": "15550004@s.whatsapp.net", "name": "Bike club", "kind": "direct", "muted_until": -1 }),
        json!({ "event": "message", "chat": "15550004@s.whatsapp.net", "kind": "direct", "id": "b1", "from_id": "15550004@s.whatsapp.net", "from_name": "Bike club", "mine": false, "text": "Ride moved to Sunday", "at": ago(1_500), "old": true, "raw": "cmF3" }),
        json!({ "event": "chat", "id": "15550005@s.whatsapp.net", "name": "Old landlord", "kind": "direct", "archived": true }),
        json!({ "event": "message", "chat": "15550005@s.whatsapp.net", "kind": "direct", "id": "o1", "from_id": "15550005@s.whatsapp.net", "from_name": "", "mine": false, "text": "The deposit is back", "at": ago(40_000), "old": true, "raw": "cmF3" }),
        // New since linking: a voice message in answer to the first, a reaction to it.
        json!({ "event": "message", "chat": CHARLES, "kind": "direct", "id": "m2", "from_id": CHARLES, "from_name": "Charles", "mine": false, "text": "", "at": ago(2), "raw": "cmF3",
                "media": { "kind": "voice", "mime": "audio/ogg; codecs=opus", "seconds": 4, "size": 6 }, "quote": { "id": "m1", "from_id": CHARLES, "text": "Tea at four?" } }),
        json!({ "event": "reaction", "chat": CHARLES, "id": "m0", "from_id": CHARLES, "from_name": "Charles", "mine": false, "emoji": "👍" }),
    ] {
        let _ = write.write_all(out(v).as_bytes()).await;
    }
    let mut lines = tokio::io::BufReader::new(read).lines();
    let mut sent: Vec<String> = Vec::new();
    while let Ok(Some(line)) = lines.next_line().await {
        let v: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
        s.asked.lock().unwrap().push(v.clone());
        let n = v["n"].clone();
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
        let mut answer = json!({ "event": "answer", "n": n });
        match v["do"].as_str().unwrap_or_default() {
            "sign_out" => {
                s.signed_out.store(true, Ordering::Relaxed);
                let _ =
                    write.write_all(out(json!({ "event": "gone", "why": "Unlinked from Orither." })).as_bytes()).await;
                return;
            }
            "send" => {
                let id = format!("s{n}");
                sent.push(id.clone());
                let mut line = json!({ "chat": v["chat"], "id": id, "from_id": ADA, "from_name": "Ada", "mine": true, "text": v["text"], "at": now(), "state": "sent", "raw": "cmF3" });
                if let Some(file) = v["file"].as_object() {
                    let kind = file.get("kind").and_then(Value::as_str).unwrap_or("document");
                    line["media"] =
                        json!({ "kind": kind, "mime": file.get("mime"), "name": file.get("name"), "size": 1_000 });
                }
                if let Some(id) = v["quote"]["id"].as_str() {
                    line["quote"] = json!({ "id": id, "from_id": v["quote"]["from_id"], "text": "" });
                }
                answer["line"] = line;
            }
            "download" => {
                let _ = tokio::fs::write(text("path"), b"OggS stand-in").await;
                answer["size"] = json!(13);
            }
            "picture" => answer["url"] = Value::Null,
            "read" => {
                // What their phone says back once they see the person's own messages.
                let _ = write.write_all(out(answer.clone()).as_bytes()).await;
                answer = json!({ "event": "receipt", "chat": v["chat"], "ids": sent, "state": "read" });
            }
            _ => {}
        }
        let _ = write.write_all(out(answer).as_bytes()).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_helper_beside_the_program() {
        let folder = std::env::temp_dir().join(format!("orither-helper-find-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("orither");
        assert_eq!(find(Some(exe.clone())), None);
        std::fs::write(folder.join(NAME), b"").unwrap();
        assert_eq!(find(Some(exe)), Some(folder.join(NAME)));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn answers_come_back_to_who_asked_and_events_go_on() {
        let (ours, theirs) = tokio::io::duplex(4096);
        let (heard_tx, mut heard) = mpsc::channel(8);
        let (orders_tx, orders) = mpsc::channel(8);
        let (read, write) = tokio::io::split(ours);
        let talking = tokio::spawn(talk(tokio::io::BufReader::new(read), write, heard_tx, orders));
        let (their_read, mut their_write) = tokio::io::split(theirs);
        let (done, answer) = oneshot::channel();
        orders_tx.send(Order::Ask { what: json!({ "do": "picture", "id": "1@s.whatsapp.net" }), done }).await.unwrap();
        let mut asked = tokio::io::BufReader::new(their_read).lines();
        let order: Value = serde_json::from_str(&asked.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(order["do"], "picture");
        assert_eq!(order["n"], 1);
        let said =
            "{\"event\":\"typing\",\"chat\":\"1@s.whatsapp.net\"}\n{\"event\":\"answer\",\"n\":1,\"url\":null}\n";
        their_write.write_all(said.as_bytes()).await.unwrap();
        assert_eq!(heard.recv().await.unwrap()["event"], "typing");
        assert_eq!(answer.await.unwrap().unwrap()["url"], Value::Null);
        // No more orders: it ends, and the helper's input closes.
        drop(orders_tx);
        talking.await.unwrap().unwrap();
        assert!(asked.next_line().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_refusal_is_an_error_for_who_asked() {
        let (ours, theirs) = tokio::io::duplex(4096);
        let (heard_tx, _heard) = mpsc::channel(8);
        let (orders_tx, orders) = mpsc::channel(8);
        let (read, write) = tokio::io::split(ours);
        tokio::spawn(talk(tokio::io::BufReader::new(read), write, heard_tx, orders));
        let (their_read, mut their_write) = tokio::io::split(theirs);
        let (done, answer) = oneshot::channel();
        orders_tx.send(Order::Ask { what: json!({ "do": "send" }), done }).await.unwrap();
        // The helper answers what it was asked.
        tokio::io::BufReader::new(their_read).lines().next_line().await.unwrap().unwrap();
        their_write.write_all(b"{\"event\":\"answer\",\"n\":1,\"error\":\"not on WhatsApp\"}\n").await.unwrap();
        let error = answer.await.unwrap().unwrap_err().to_string();
        assert!(error.contains("not on WhatsApp"), "{error}");
    }
}
