//! The helper's stand-in, for the tests and for trying the window without a
//! real account. Nothing reaches WhatsApp.
//!
//! It is as unkind as WhatsApp is: it names a person now by their number and
//! now by their private id, sends the history in parts that repeat old counts,
//! brings every message missed when it connects again, some of them read on the
//! phone meanwhile, gives albums as single pictures with better copies to
//! follow, leaves a message unreadable for a while, and no longer has every
//! file it names.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}},
    time::Duration,
};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt},
    sync::watch,
};

use super::{now, record};

pub const ADA: &str = "15550009@s.whatsapp.net";
const ADA_PRIVATE: &str = "777@lid";
pub const CHARLES: &str = "15550002@s.whatsapp.net";
const CHARLES_PRIVATE: &str = "222@lid";
pub const MARY: &str = "15550003@s.whatsapp.net";
const MARY_PRIVATE: &str = "999@lid";
pub const BIKES: &str = "120363000000000004@g.us";
pub const LANDLORD: &str = "15550005@s.whatsapp.net";
pub const GROUP: &str = "120363000000000001@g.us";

/// A tiny picture, as WhatsApp puts one in a photo's message to show before the photo comes.
const THUMB: &str = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDABQODxIPDRQSEBIXFRQYHjIhHhwcHj0sLiQySUBMS0dARkVQWnNiUFVtVkVGZIhlbXd7gYKBTmCNl4x9lnN+gXz/2wBDARUXFx4aHjshITt8U0ZTfHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHx8fHz/wAARCAAYACADASIAAhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9oADAMBAAIRAxEAPwCoBTwKUCngVFzCLEAqQCgCngUXOiLIgKeBRRUHFFjwKeBRRQdMWf/Z";
/// What its file of keys begins with. The helper knows these words, and opens no such file (`helpers/whatsapp/src/login.rs`).
const KEYS: &[u8] = b"a stand-in's keys";
/// Three seconds of a test pattern and a tone.
const CLIP: &[u8] = include_bytes!("stand_in_clip.mp4");

#[derive(Default)]
pub struct StandIn {
    /// Every order, as it came.
    pub asked: Mutex<Vec<Value>>,
    pub signed_out: AtomicBool,
    /// How long it has no code, as when WhatsApp cannot be reached.
    pub silent: Duration,
    /// How long the QR code (or the code to type) shows before the phone links.
    pub linger: Duration,
    /// How long a file takes to upload.
    pub upload: Duration,
    /// The messages it was told to take back, which it does while their file uploads.
    pub taken_back: watch::Sender<HashSet<String>>,
    /// The messages that went, by their ids.
    pub went: Mutex<Vec<String>>,
    /// What it refuses next, by order, each once: "send" with "offline: no socket".
    pub refuses: Mutex<HashMap<String, Vec<String>>>,
    /// The chats its guard allows, if it is on, as the helper's own is (`helpers/whatsapp/src/guard.rs`).
    pub only_to: Option<Vec<String>>,
    /// What its guard refused, as the helper's log has it: each kind, and how many.
    pub refusals: Mutex<BTreeMap<String, u32>>,
}

impl StandIn {
    fn guards_against(&self, v: &Value) -> bool {
        let Some(only_to) = &self.only_to else { return false };
        let other = |key: &str| !v[key].as_str().is_some_and(|id| only_to.iter().any(|chat| chat == id));
        match v["do"].as_str().unwrap_or_default() {
            "sign_out" | "take_back" | "download" | "put_back" | "older" | "picture" | "info" | "read_vote" => false,
            "present" => true,
            "watch" => other("id"),
            "forward" => other("chat") || other("from"),
            _ => other("chat"),
        }
    }
}

fn message(chat: &str, id: &str, from: &str, text: &str, at: i64) -> Value {
    let kind = if chat.ends_with("@g.us") { "group" } else { "direct" };
    let name = match from {
        CHARLES | CHARLES_PRIVATE => "Charles",
        MARY | MARY_PRIVATE => "Mary",
        ADA | ADA_PRIVATE => "Ada",
        _ => "",
    };
    let mine = matches!(from, ADA | ADA_PRIVATE);
    json!({
        "event": "message", "chat": chat, "kind": kind, "id": id, "from_id": from, "from_name": name, "mine": mine,
        "text": text, "at": at, "raw": raw(id), "state": if mine { Some("sent") } else { None },
    })
}

/// What stands for the message itself: its id, by which a download knows what to make.
fn raw(id: &str) -> String {
    format!("raw-{id}")
}

fn with(mut message: Value, more: Value) -> Value {
    for (key, value) in more.as_object().into_iter().flatten() {
        message[key] = value.clone();
    }
    message
}

fn picture(width: u32, height: u32) -> Value {
    json!({ "kind": "image", "mime": "image/png", "size": 48_000, "width": width, "height": height, "thumb": THUMB })
}

fn voice() -> Value {
    json!({ "kind": "voice", "mime": "audio/ogg; codecs=opus", "seconds": 4, "size": 6_000, "waveform": "CBAgMEBQYFhIOCgYCBAgMEBQYFhIOCgYCBAgMEBQYFhIOCgYCBAgMEBQYFhIOCgYCBAgMEBQYFhIOCgYCBA=" })
}

/// The history the phone sends once it linked Orither, in its order.
fn history(now: i64) -> Vec<Value> {
    let ago = |minutes: i64| now - minutes * 60_000;
    let old = |message: Value| with(message, json!({ "old": true }));
    let counts = [
        json!({ "event": "chat", "id": CHARLES, "name": "Charles", "kind": "direct", "unread": 0, "pinned": true }),
        // A chat with no name of its own, and WhatsApp's unread count.
        json!({ "event": "chat", "id": MARY, "name": "", "kind": "direct", "unread": 2 }),
        json!({ "event": "chat", "id": GROUP, "name": "Heron Watch", "kind": "group", "unread": 1 }),
        json!({ "event": "chat", "id": BIKES, "name": "Bike club", "kind": "group", "unread": 4, "muted_until": -1 }),
        json!({ "event": "chat", "id": LANDLORD, "name": "Old landlord", "kind": "direct", "unread": 1, "archived": true }),
    ];
    let mut said = vec![json!({ "event": "same", "ids": [CHARLES, CHARLES_PRIVATE] }), json!({ "event": "same", "ids": [MARY, MARY_PRIVATE] })];
    said.extend(counts.clone());
    said.extend([
        old(message(CHARLES, "m1", CHARLES, "Tea at four?", ago(50))),
        with(old(message(CHARLES, "m0", ADA, "Back from the marsh", ago(55))), json!({ "state": "read" })),
        old(message(MARY, "h1", MARY, "Hello from before.", ago(300))),
        old(message(MARY, "h2", MARY, "Did the *herons* come back?", ago(290))),
        json!({ "event": "name", "ids": [MARY, MARY_PRIVATE], "name": "Mary" }),
        json!({ "event": "name", "ids": [CHARLES], "name": "Chuck", "weak": true }),
        json!({ "event": "chat", "id": GROUP, "name": "Heron Watch", "kind": "group", "about": "Who saw what, and where. Boots, not dogs.", "members": [
            { "id": CHARLES_PRIVATE, "ids": [CHARLES_PRIVATE, CHARLES], "admin": true },
            { "id": MARY_PRIVATE, "ids": [MARY_PRIVATE, MARY], "admin": false },
            { "id": ADA_PRIVATE, "ids": [ADA_PRIVATE, ADA], "admin": false },
        ] }),
        old(message(GROUP, "g1", MARY_PRIVATE, "Saturday at seven, by the north pool", ago(130))),
        with(old(message(GROUP, "g2", CHARLES_PRIVATE, "The nest", ago(120))), json!({
            "media": picture(640, 480), "reactions": [{ "from_id": MARY_PRIVATE, "mine": false, "emoji": "😍" }],
        })),
        with(old(message(GROUP, "g3", MARY_PRIVATE, "", ago(118))), json!({
            "media": { "kind": "sticker", "mime": "image/png", "size": 30, "width": 512, "height": 512 },
        })),
    ]);
    // An album: each picture a message of its own, naming the album's.
    for n in 1..=6 {
        let size = if n % 2 == 0 { (480, 640) } else { (640, 480) };
        said.push(with(old(message(GROUP, &format!("al{n}"), MARY_PRIVATE, "", ago(100) + n * 400)), json!({ "media": picture(size.0, size.1), "album": "ALBUM1" })));
    }
    said.extend([
        json!({ "event": "better", "chat": GROUP, "id": "al1", "media": picture(4000, 3000), "raw": raw("al1-hd") }),
        with(old(message(GROUP, "p1", CHARLES_PRIVATE, "", ago(90))), json!({
            "media": { "kind": "poll", "question": "Where on Sunday?", "answers": ["North pool", "The weir", "Stay in"], "multiple": true },
            "votes": [{ "voter": MARY, "mine": false, "answers": ["North pool", "The weir"] }],
        })),
        with(old(message(GROUP, "l1", CHARLES_PRIVATE, "", ago(80))), json!({
            "media": { "kind": "location", "lat": 40.7297, "lng": 17.5772, "name": "North pool", "address": "Marsh Road", "thumb": THUMB },
        })),
        with(old(message(GROUP, "d1", CHARLES_PRIVATE, "", ago(75))), json!({
            "media": { "kind": "document", "mime": "application/pdf", "size": 182_000, "name": "Heron count 2026.pdf", "pages": 4 },
        })),
        with(old(message(GROUP, "u1", MARY_PRIVATE, "They are here: https://example.org/herons", ago(70))), json!({
            "link": { "url": "https://example.org/herons", "title": "Grey herons", "description": "A live map of this week's sightings.", "thumb": THUMB },
        })),
        with(old(message(GROUP, "n1", MARY_PRIVATE, "@777 can you bring the scope?", ago(65))), json!({ "mentions": [ADA_PRIVATE] })),
        with(old(message(CHARLES, "v1", CHARLES, "", ago(48))), json!({
            "media": { "kind": "video", "mime": "video/mp4", "size": CLIP.len(), "seconds": 3, "width": 320, "height": 180, "thumb": THUMB },
        })),
        // Two pictures no server has any more. WhatsApp on the phone does not have the first either, and puts the second
        // back when asked twice.
        with(old(message(CHARLES, "x1", CHARLES, "", ago(47))), json!({ "media": picture(640, 480) })),
        with(old(message(MARY, "x2", MARY, "From last year", ago(295))), json!({ "media": picture(480, 640) })),
        with(old(message(CHARLES, "c1", CHARLES, "", ago(46))), json!({
            "media": { "kind": "contact", "name": "The warden", "contacts": [{ "name": "The warden", "numbers": ["+1 555 0010"] }] },
        })),
        with(old(message(CHARLES, "o1", CHARLES, "", ago(45))), json!({ "elsewhere": "View once message", "raw": null })),
        // A long video, and two voice messages in a row.
        with(old(message(CHARLES, "v2", CHARLES, "The whole morning", ago(44))), json!({
            "media": { "kind": "video", "mime": "video/mp4", "size": 94_000_000, "seconds": 412, "width": 320, "height": 180, "thumb": THUMB },
        })),
        with(old(message(CHARLES, "vo1", CHARLES, "", ago(43))), json!({ "media": voice() })),
        with(old(message(CHARLES, "vo2", CHARLES, "", ago(42))), json!({ "media": voice() })),
        old(message(BIKES, "b1", "15550004@s.whatsapp.net", "Ride moved to Sunday", ago(1_500))),
        old(message(LANDLORD, "o1", LANDLORD, "The deposit is back", ago(40_000))),
    ]);
    said
}

/// What happened while Orither was away: thirty messages, most of them read on
/// the phone already, all told at once and in no helpful order.
fn missed(now: i64) -> Vec<Value> {
    let away = |message: Value| with(message, json!({ "offline": true }));
    let mut said = Vec::new();
    for n in 0..20 {
        said.push(away(message(CHARLES_PRIVATE, &format!("off{n}"), CHARLES_PRIVATE, &format!("Heron number {n}"), now - 600_000 + n * 1_000)));
    }
    for n in 0..8 {
        said.push(away(message(GROUP, &format!("goff{n}"), MARY_PRIVATE, &format!("Seen at the weir, {n}"), now - 500_000 + n * 1_000)));
    }
    said.push(away(message(BIKES, "boff", "15550004@s.whatsapp.net", "Bring lights", now - 400_000)));
    // Charles's were read on the phone, and WhatsApp says so by his number.
    let read: Vec<String> = (15..20).map(|n| format!("off{n}")).collect();
    said.push(json!({ "event": "read_elsewhere", "chat": CHARLES, "ids": read, "at": now - 300_000 }));
    said.push(json!({ "event": "caught_up" }));
    said
}

/// A made-up picture: a slope of colour, another for each message.
pub fn painted(id: &str) -> Vec<u8> {
    let (width, height) = (480u32, 360u32);
    let seed = blake3::hash(id.as_bytes());
    let base = seed.as_bytes();
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            let (dx, dy) = (x as i32 - 330, y as i32 - 110);
            let sun = dx * dx + dy * dy < 1_900;
            let hill = y as f32 > 230.0 + 40.0 * (x as f32 / 70.0 + f32::from(base[3])).sin();
            for tint in &base[..3] {
                let from = f32::from(*tint) * 0.5 + 60.0;
                let shade = from + (y as f32 / height as f32) * 80.0;
                pixels.push(if sun { 245 } else if hill { (from * 0.45) as u8 } else { shade.min(255.0) as u8 });
            }
        }
    }
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.write_header().and_then(|mut writer| writer.write_image_data(&pixels)).expect("a picture in memory");
    file
}

/// A film or a sound of the tester's, in place of the stand-in's own few seconds.
fn own(kind: &str) -> Option<Vec<u8>> {
    std::fs::read(std::env::var_os(format!("ORITHER_DEV_WHATSAPP_{kind}"))?).ok()
}

/// The file a message names.
fn file(raw: &str) -> Vec<u8> {
    let id = raw.trim_start_matches("raw-");
    match id {
        _ if id.starts_with("vo") || id.starts_with('m') => {
            if let Some(sound) = own("SOUND") {
                return sound;
            }
            let tone = (0..record::RATE as usize * 4).map(|n| {
                let at = n as f32 / record::RATE as f32;
                ((at * 330.0 * std::f32::consts::TAU).sin() * 9_000.0 * (0.4 + 0.6 * (at * 5.0).sin().abs())) as i16
            });
            record::encode(&tone.collect::<Vec<_>>()).expect("a tone").file
        }
        _ if id.starts_with('v') => own("VIDEO").unwrap_or_else(|| CLIP.to_vec()),
        _ => painted(id),
    }
}

pub async fn run(s: Arc<StandIn>, phone: Option<String>, folder: PathBuf, side: tokio::io::DuplexStream) {
    let (read, write) = tokio::io::split(side);
    let shared = Arc::new(tokio::sync::Mutex::new(write));
    let mut write = shared.lock().await;
    let linked = folder.join("whatsapp.db");
    let again = linked.exists();
    let mut first = Vec::new();
    if let Some(only_to) = &s.only_to {
        let _ = write.write_all(format!("{}\n", json!({ "event": "guard", "allowed": only_to })).as_bytes()).await;
    }
    if !again {
        tokio::time::sleep(s.silent).await;
        let step = match &phone {
            Some(_) => json!({ "event": "pair_code", "code": "HERO-N123" }),
            None => json!({ "event": "qr", "code": "2@stand-in,not-a-real-code" }),
        };
        let _ = write.write_all(format!("{step}\n").as_bytes()).await;
        tokio::time::sleep(s.linger).await;
        let _ = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&linked, KEYS));
    }
    first.push(json!({ "event": "linked", "id": ADA, "name": "Ada", "phone": "+15550009" }));
    first.push(json!({ "event": "same", "ids": [ADA, ADA_PRIVATE] }));
    if again {
        first.extend(missed(now()));
    } else {
        first.extend(history(now()));
        // New since linking, by the id the history did not use: a voice message in answer to the first.
        first.push(with(message(CHARLES_PRIVATE, "m2", CHARLES_PRIVATE, "", now() - 120_000), json!({
            "media": voice(),
            "quote": { "id": "m1", "from_id": CHARLES_PRIVATE, "text": "Tea at four?" },
        })));
        first.push(json!({ "event": "reaction", "chat": CHARLES_PRIVATE, "id": "m0", "from_id": CHARLES_PRIVATE, "mine": false, "emoji": "👍" }));
        first.push(with(message(GROUP, "w1", CHARLES_PRIVATE, "", now() - 60_000), json!({ "unread_yet": true, "raw": null })));
        first.push(json!({ "event": "caught_up" }));
    }
    for line in first {
        let _ = write.write_all(format!("{line}\n").as_bytes()).await;
    }
    drop(write);
    let mut lines = tokio::io::BufReader::new(read).lines();
    // What uploads ends with the helper.
    let mut uploads = tokio::task::JoinSet::new();
    while let Ok(Some(line)) = lines.next_line().await {
        let v: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
        s.asked.lock().unwrap().push(v.clone());
        if v["do"] == "send" && v["file"].is_object() && !s.upload.is_zero() {
            uploads.spawn(uploaded(s.clone(), v, shared.clone()));
            continue;
        }
        for said in answers(&s, &v) {
            let _ = shared.lock().await.write_all(format!("{said}\n").as_bytes()).await;
        }
        if s.signed_out.load(Ordering::Relaxed) {
            return;
        }
    }
}

/// Sends a file once it is uploaded, unless it is taken back until then.
async fn uploaded(s: Arc<StandIn>, v: Value, write: Arc<tokio::sync::Mutex<impl AsyncWriteExt + Unpin>>) {
    let mut taken_back = s.taken_back.subscribe();
    let back = taken_back.wait_for(|ids| v["id"].as_str().is_some_and(|id| ids.contains(id)));
    let said = match tokio::time::timeout(s.upload, back).await {
        Ok(_) => vec![json!({ "event": "answer", "n": v["n"], "error": "taken back" })],
        Err(_) => answers(&s, &v),
    };
    for said in said {
        let _ = write.lock().await.write_all(format!("{said}\n").as_bytes()).await;
    }
}

/// What the helper says to an order: its answer, and what follows from it.
fn answers(s: &StandIn, v: &Value) -> Vec<Value> {
    let text = |key: &str| v[key].as_str().unwrap_or_default();
    let what = text("do");
    let answer = |more: Value| with(json!({ "event": "answer", "n": v["n"] }), more);
    let refused = s.refuses.lock().unwrap().get_mut(what).filter(|errors| !errors.is_empty()).map(|errors| errors.remove(0));
    if let Some(error) = refused {
        return vec![answer(json!({ "error": error }))];
    }
    if s.guards_against(v) {
        *s.refusals.lock().unwrap().entry(v["do"].as_str().unwrap_or_default().to_owned()).or_default() += 1;
        return vec![answer(json!({ "error": "guarded: not on the list" }))];
    }
    match what {
        "sign_out" => {
            s.signed_out.store(true, Ordering::Relaxed);
            vec![json!({ "event": "gone", "why": "Unlinked from Orither." })]
        }
        "take_back" => {
            s.taken_back.send_modify(|ids| {
                ids.insert(text("id").to_owned());
            });
            vec![answer(json!({}))]
        }
        "send" => {
            s.went.lock().unwrap().push(text("id").to_owned());
            let mut line = with(message(text("chat"), text("id"), ADA, text("text"), now()), json!({ "mentions": v["mentions"], "album": v["album"] }));
            if let Some(file) = v["file"].as_object() {
                line["media"] = json!(file);
                line["media"]["size"] = json!(1_000);
            }
            if let Some(id) = v["quote"]["id"].as_str() {
                line["quote"] = json!({ "id": id, "from_id": v["quote"]["from_id"], "text": "" });
            }
            // Their phone has it at once.
            let receipt = json!({ "event": "receipt", "chat": v["chat"], "ids": [v["id"]], "from_id": CHARLES_PRIVATE, "state": "delivered" });
            vec![answer(json!({ "line": line })), receipt]
        }
        "forward" => {
            let id = format!("F{}", v["n"]);
            vec![answer(json!({ "line": with(message(text("chat"), &id, ADA, "Forwarded", now()), json!({ "forwarded": true })) }))]
        }
        "download" | "put_back" => {
            let asked = s.asked.lock().unwrap().iter().filter(|order| order["do"] == what && order["raw"] == v["raw"]).count();
            let bytes = file(text("raw"));
            vec![answer(match (what, text("raw")) {
                ("download", "raw-x1" | "raw-x2") => {
                    json!({ "missing": "the media server says 410", "size": bytes.len(), "sha256": format!("{:x}", Sha256::digest(&bytes)) })
                }
                ("put_back", "raw-x1") => json!({ "error": "gone: the phone does not have it" }),
                ("put_back", _) if asked < 2 => json!({ "error": "phone: no answer" }),
                _ => std::fs::write(text("path"), bytes).err().map_or(json!({}), |err| json!({ "error": format!("disk: {err}") })),
            })]
        }
        "picture" => vec![answer(json!({ "url": null }))],
        "info" => vec![answer(json!({ "about": "At the marsh" }))],
        "read_vote" => vec![answer(json!({ "answers": ["The weir"] }))],
        // What their phone says back once they see the person's own messages.
        "read" => {
            let sent: Vec<Value> = s.asked.lock().unwrap().iter().filter(|order| order["do"] == "send").map(|order| order["id"].clone()).collect();
            vec![answer(json!({})), json!({ "event": "receipt", "chat": v["chat"], "ids": sent, "from_id": CHARLES_PRIVATE, "state": "read" })]
        }
        "older" => {
            let at = v["at"].as_i64().unwrap_or_default();
            let mut said = vec![answer(json!({}))];
            if !text("id").starts_with("older") {
                said.extend((1..=3).map(|n| with(message(text("chat"), &format!("older{n}"), CHARLES, &format!("Long ago, {n}"), at - n * 60_000), json!({ "old": true }))));
            }
            said.push(json!({ "event": "older", "chat": v["chat"], "came": said.len() - 1 }));
            said
        }
        "watch" => vec![answer(json!({})), json!({ "event": "presence", "id": v["id"], "online": true, "last_seen": null })],
        _ => vec![answer(json!({}))],
    }
}
