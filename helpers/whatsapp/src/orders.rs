//! What Orither asks of the helper, one line each, answered by `{"event":"answer","n":…}` with what came of it
//! (`error` when it did not work). Each order runs on its own, so a long download keeps nothing else waiting.

use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::{Arc, LazyLock};

use serde_json::{Value, json};
use tokio::sync::watch;
use whatsapp_rust::download::{ClientDownloadError, DownloadLimits, DownloadParams, MediaDecryptionError, MediaDownloader, MediaRoute, MediaType};
use whatsapp_rust::media::{AudioOptions, DocumentOptions, ImageOptions, VideoOptions};
use whatsapp_rust::prelude::*;
use whatsapp_rust::protobuf::MessageField;
use whatsapp_rust::upload::UploadOptions;
use whatsapp_rust::wacore_binary::JidExt as _;
use whatsapp_rust::{MediaRetryResult, MessageId, MessageRef, ProfilePictureLookup, ProfilePictureTarget, ReceiptVisibility, SendOptions, SendRequest};

use crate::describe::{describe, poll, unb64, unraw};
use crate::{guard, heard, say};

type Answer = Result<Value, String>;

/// The messages the person deleted before they went, by their ids.
static TAKEN_BACK: LazyLock<watch::Sender<HashSet<String>>> = LazyLock::new(Default::default);

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn said(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn jid(v: &Value, key: &str) -> Result<Jid, String> {
    let text = v[key].as_str().unwrap_or_default();
    text.parse::<Jid>().map_err(|e| format!("{text} is not a chat or a person ({e})"))
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

fn texts(v: &Value, key: &str) -> Vec<String> {
    v[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}

/// A message as WhatsApp addresses one: its chat, its id, whether it is the person's, and who wrote it (which a
/// group's message needs; a direct chat's does not).
struct Addressed {
    chat: Jid,
    id: MessageId,
    by: Option<Jid>,
    mine: bool,
}

impl Addressed {
    fn of(v: &Value) -> Result<Self, String> {
        let mine = v["mine"] == true;
        let by = if mine { None } else { v["from_id"].as_str().and_then(|s| s.parse::<Jid>().ok()) };
        Ok(Self { chat: jid(v, "chat")?, id: MessageId::new(text(v, "id")).map_err(said)?, by, mine })
    }

    fn at(&self) -> Result<MessageRef<'_>, String> {
        MessageRef::new(&self.chat, self.id.clone(), self.by.as_ref(), self.mine).map_err(said)
    }
}

/// What a message answers and whom it names, as WhatsApp's apps write it beside the words.
fn context(client: &Client, v: &Value) -> Option<Box<wa::ContextInfo>> {
    let q = &v["quote"];
    let mut context = q["raw"].as_str().and_then(unraw).map(|quoted| {
        let from = if q["mine"] == true { client.pn().map(|p| p.to_non_ad().to_string()).unwrap_or_default() } else { text(q, "from_id") };
        whatsapp_rust::wacore::proto_helpers::build_quote_context(text(q, "id"), from, &quoted)
    });
    let mentions = texts(v, "mentions");
    if !mentions.is_empty() {
        context.get_or_insert_default().mentioned_jid = mentions;
    }
    context.map(Box::new)
}

/// The key of an album's own message, which each of its pictures names.
fn album_key(chat: &Jid, id: &str) -> wa::MessageKey {
    let mut key = wa::MessageKey::default();
    (key.remote_jid, key.from_me, key.id) = (Some(chat.to_string()), Some(true), Some(id.to_owned()));
    key
}

/// A message of the person's own, as Orither keeps it once sent.
fn mine(client: &Client, chat: &Jid, id: &str, message: &wa::Message) -> Value {
    let mut line = describe(message);
    let fields = json!({
        "chat": chat.to_string(), "id": id, "from_id": client.pn().map(|p| p.to_non_ad().to_string()).unwrap_or_default(),
        "from_name": client.push_name(), "mine": true, "at": now_ms(), "state": "sent",
    });
    for (k, v) in fields.as_object().into_iter().flatten() {
        line[k] = v.clone();
    }
    line
}

/// Uploads a file, and makes the message that carries it.
async fn carrying(client: &Client, f: &Value, caption: Option<String>, context: Option<Box<wa::ContextInfo>>) -> Result<wa::Message, String> {
    let data = std::fs::read(text(f, "path")).map_err(|e| format!("the file could not be read ({e})"))?;
    let mime = f["mime"].as_str().map(str::to_string);
    let kind = f["kind"].as_str().unwrap_or("document");
    let thumb = f["thumb"].as_str().and_then(unb64);
    let number = |key: &str| f[key].as_u64().map(|n| n as u32);
    let media_type = match kind {
        "image" => MediaType::Image,
        "video" => MediaType::Video,
        "voice" | "audio" => MediaType::Audio,
        "sticker" => MediaType::Sticker,
        _ => MediaType::Document,
    };
    let upload = client.upload(data, media_type, UploadOptions::default()).await.map_err(|e| format!("it could not be uploaded ({e})"))?;
    Ok(match kind {
        "image" => {
            let mut o = ImageOptions::default();
            (o.caption, o.mimetype, o.jpeg_thumbnail, o.context_info) = (caption, mime, thumb, context);
            let mut m = whatsapp_rust::media::image_message(upload, o);
            if let Some(i) = m.image_message.as_option_mut() {
                (i.width, i.height) = (number("width"), number("height"));
            }
            m
        }
        "video" => {
            let mut o = VideoOptions::default();
            (o.caption, o.mimetype, o.jpeg_thumbnail, o.duration_seconds, o.context_info) = (caption, mime, thumb, number("seconds"), context);
            let mut m = whatsapp_rust::media::video_message(upload, o);
            if let Some(i) = m.video_message.as_option_mut() {
                (i.width, i.height) = (number("width"), number("height"));
            }
            m
        }
        "voice" | "audio" => {
            let mut o = AudioOptions::default();
            (o.mimetype, o.duration_seconds, o.ptt, o.context_info) = (mime, number("seconds"), Some(kind == "voice"), context);
            o.waveform = f["waveform"].as_str().and_then(unb64);
            whatsapp_rust::media::audio_message(upload, o)
        }
        "sticker" => {
            let mut sticker = wa::message::StickerMessage::default();
            (sticker.url, sticker.direct_path, sticker.file_length) = (Some(upload.url), Some(upload.direct_path), Some(upload.file_length));
            (sticker.media_key, sticker.media_key_timestamp) = (Some(upload.media_key.to_vec()), Some(upload.media_key_timestamp));
            (sticker.file_sha256, sticker.file_enc_sha256) = (Some(upload.file_sha256.to_vec()), Some(upload.file_enc_sha256.to_vec()));
            (sticker.mimetype, sticker.width, sticker.height) = (mime, number("width"), number("height"));
            sticker.context_info = context.map(|context| MessageField::some(*context)).unwrap_or_default();
            let mut m = wa::Message::default();
            m.sticker_message = MessageField::some(sticker);
            m
        }
        _ => {
            let name = f["name"].as_str().map(str::to_string);
            let mut o = DocumentOptions::default();
            (o.mimetype, o.file_name, o.title, o.caption, o.context_info) = (mime, name.clone(), name, caption, context);
            whatsapp_rust::media::document_message(upload, o)
        }
    })
}

/// Makes a message, unless it is taken back meanwhile.
async fn unless_taken_back<T>(id: &str, make: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    let mut taken_back = TAKEN_BACK.subscribe();
    let back = async { drop(taken_back.wait_for(|ids| ids.contains(id)).await) };
    tokio::select! {
        biased;
        () = back => Err("taken back".into()),
        made = make => made,
    }
}

/// The person deleted a message that Orither had asked to send. If it has not gone, it never goes.
fn take_back(v: &Value) -> Value {
    TAKEN_BACK.send_modify(|ids| {
        ids.insert(text(v, "id"));
    });
    json!({})
}

/// Sends a message: words, a file with a caption, or a voice message, perhaps in answer to another. Its id is
/// Orither's to choose, so that one sent again after a lost connection is the same message, not a second one.
async fn send(client: &Client, v: &Value) -> Answer {
    let to = jid(v, "chat")?;
    let words = text(v, "text");
    let context = context(client, v);
    let mut message = if v["file"].is_object() {
        unless_taken_back(&text(v, "id"), carrying(client, &v["file"], (!words.is_empty()).then_some(words), context)).await?
    } else {
        match context {
            Some(context) => wa::Message::text_with_context(words.as_str(), *context),
            None => wa::Message::text(words.as_str()),
        }
    };
    if let Some(album) = v["album"].as_str() {
        message = whatsapp_rust::wacore::proto_helpers::wrap_as_album_child(message, album_key(&to, album));
    }
    let id = MessageId::new(text(v, "id")).map_err(said)?;
    let mut options = SendOptions::default().with_message_id(id.clone());
    if let Some(seconds) = v["disappears"].as_u64().filter(|seconds| *seconds > 0) {
        options = options.with_ephemeral_expiration(seconds as u32);
    }
    let line = mine(client, &to, id.as_str(), &message);
    // From here on it goes, and Orither has it deleted for everyone if that was too late.
    unless_taken_back(id.as_str(), std::future::ready(Ok(()))).await?;
    client.send(SendRequest::new(&to, message).with_options(options)).await.map_err(said)?;
    Ok(json!({ "line": line }))
}

/// The message that opens an album: how many pictures and videos follow, each naming it.
async fn album(client: &Client, v: &Value) -> Answer {
    let mut album = wa::message::AlbumMessage::default();
    album.expected_image_count = v["images"].as_u64().map(|n| n as u32);
    album.expected_video_count = v["videos"].as_u64().map(|n| n as u32);
    let mut message = wa::Message::default();
    message.album_message = MessageField::some(album);
    let id = MessageId::new(text(v, "id")).map_err(said)?;
    client.send(SendRequest::new(&jid(v, "chat")?, message).with_options(SendOptions::default().with_message_id(id))).await.map_err(said)?;
    Ok(json!({}))
}

/// Sent on as WhatsApp's apps forward: marked forwarded, from the same file.
async fn forward(client: &Client, v: &Value) -> Answer {
    let message = unraw(&text(v, "raw")).ok_or("the message could not be read")?;
    let to = jid(v, "chat")?;
    let sent = client.forward_message(to.clone(), &message).await.map_err(said)?;
    let mut line = mine(client, &to, sent.message_id.as_str(), &sent.message);
    line["forwarded"] = json!(true);
    Ok(json!({ "line": line }))
}

/// What fetching a message's file takes: where it is on WhatsApp's servers, its key and hashes, its size and kind.
struct Media {
    path: Option<String>,
    key: Option<Vec<u8>>,
    sha: Option<Vec<u8>>,
    enc: Option<Vec<u8>>,
    length: u64,
    kind: MediaType,
}

fn media(m: &wa::Message) -> Option<Media> {
    macro_rules! of {
        ($($field:ident => $kind:ident),+) => {
            $(if let Some(x) = m.$field.as_option() {
                return Some(Media {
                    path: x.direct_path.clone(), key: x.media_key.clone(), sha: x.file_sha256.clone(),
                    enc: x.file_enc_sha256.clone(), length: x.file_length.unwrap_or(0), kind: MediaType::$kind,
                });
            })+
        };
    }
    of!(image_message => Image, video_message => Video, ptv_message => Video, audio_message => Audio, document_message => Document, sticker_message => Sticker);
    None
}

/// Why a file did not come, which Orither says in its own words.
fn refused(code: &str, why: impl std::fmt::Display) -> String {
    format!("{code}: {why}")
}

/// Every cause of `error`, for the log. The library says of an upload's address only what kind it was.
fn causes(error: &dyn std::error::Error) -> String {
    let mut all = Vec::new();
    let mut next = Some(error);
    while let Some(e) = next {
        all.push(e.to_string());
        next = e.source();
    }
    all.join("; ")
}

/// The file of an order's message, with its key and the SHA-256 it has once decrypted.
fn file_of(v: &Value) -> Result<(Media, Vec<u8>, Vec<u8>), String> {
    let message = unraw(&text(v, "raw")).ok_or_else(|| refused("unreadable", "the message could not be read"))?;
    let mut media = media(message.get_base_message()).ok_or_else(|| refused("unreadable", "the message carries no file"))?;
    let (Some(key), Some(sha)) = (media.key.take(), media.sha.take()) else { return Err(refused("unreadable", "WhatsApp gave no way to fetch it")) };
    Ok((media, key, sha))
}

/// Where Orither wants the file.
fn place(v: &Value) -> Result<std::fs::File, String> {
    std::fs::OpenOptions::new().create(true).truncate(true).read(true).write(true).open(text(v, "path")).map_err(|e| refused("disk", e))
}

/// Whether what the servers have cannot be decrypted, or is another file.
fn unsound(error: &(dyn std::error::Error + 'static)) -> bool {
    std::iter::successors(Some(error), |error| error.source()).any(|error| error.is::<MediaDecryptionError>())
}

/// The file of a message from WhatsApp's servers, decrypted into the place Orither says. They keep a file for some
/// weeks. Of one they no longer have the answer is its size and its SHA-256, by which Orither knows it on the phone.
async fn download(client: &Client, v: &Value) -> Answer {
    let (media, key, sha) = file_of(v)?;
    let hash: String = sha.iter().map(|byte| format!("{byte:02x}")).collect();
    let missing = |why: String| Ok(json!({ "missing": why, "size": media.length, "sha256": hash }));
    let (Some(direct), Some(enc)) = (media.path, media.enc) else { return missing("WhatsApp did not say where it is".into()) };
    let params = DownloadParams::encrypted(direct, &key, &sha, &enc, media.length, media.kind).map_err(|e| refused("unreadable", e))?;
    match client.download_to_writer(&params, place(v)?, DownloadLimits::default()).await {
        Ok(_) => Ok(json!({})),
        Err(e) if matches!(e, ClientDownloadError::ReferenceRejected(_)) || unsound(&e) => missing(e.to_string()),
        Err(e @ ClientDownloadError::WriterIo(_)) => Err(refused("disk", e)),
        Err(e) => Err(refused(if client.is_session_ready() { "failed" } else { "offline" }, e)),
    }
}

/// Has the phone put a file back that WhatsApp's servers no longer have, and fetches it, as WhatsApp's own apps do.
///
/// Since 29 September 2026 the phone encrypts what it puts back with a new key that it tells nobody
/// (https://github.com/tulir/whatsmeow/discussions/1275), so it is `locked`, for WhatsApp Web as well.
async fn put_back(client: &Client, v: &Value) -> Answer {
    let (media, key, sha) = file_of(v)?;
    if !client.is_session_ready() {
        return Err(refused("offline", "not connected"));
    }
    let media_key: &[u8; 32] = key.as_slice().try_into().map_err(|_| refused("unreadable", "its key is none"))?;
    let of = Addressed::of(v)?;
    let request = whatsapp_rust::MediaReuploadRequest { target: of.at()?, media_key };
    let direct_path = match client.media_reupload().request(&request).await {
        Ok(MediaRetryResult::Success { direct_path, .. }) => direct_path,
        Ok(_) => return Err(refused("gone", "the phone does not have it")),
        // The phone did not answer: it is off, or away from the network.
        Err(e) => return Err(refused("phone", e)),
    };
    // Put back, the file may be encrypted anew: its own hash is checked, not the old upload's.
    let again = DownloadParams::reupload(direct_path, &key, &sha, media.length, media.kind).map_err(|e| refused("unreadable", e))?;
    // From one server at first: a file that cannot be decrypted is the same on all of them.
    let first = MediaRoute::new(MediaRoute::default_hosts().hosts.into_iter().take(1).collect());
    let one = MediaDownloader::new(client.http_client().clone(), Arc::new(TokioRuntime), first);
    let why = |e: &(dyn std::error::Error + 'static)| {
        eprintln!("a file the phone put back did not come: {}", causes(e));
        refused(if unsound(e) { "locked" } else { "failed" }, e)
    };
    match one.download_to_writer(&again, place(v)?, DownloadLimits::default()).await {
        Ok(_) => return Ok(json!({})),
        Err(e) if unsound(&e) => return Err(why(&e)),
        Err(_) => {}
    }
    client.download_to_writer(&again, place(v)?, DownloadLimits::default()).await.map(|_| json!({})).map_err(|e| why(&e))
}

/// Where someone's (or a group's) picture is, to fetch; none when they have none or show it to nobody.
async fn picture(client: &Client, v: &Value) -> Answer {
    let who = jid(v, "id")?;
    let size = if v["full"] == true { whatsapp_rust::ProfilePictureType::Full } else { whatsapp_rust::ProfilePictureType::Preview };
    let target = if who.is_group() { ProfilePictureTarget::Group(&who) } else { ProfilePictureTarget::Contact(&who) };
    match client.pictures().lookup(whatsapp_rust::ProfilePictureRequest::new(target, size)).await.map_err(said)? {
        ProfilePictureLookup::Found(p) => Ok(json!({ "url": p.url })),
        _ => Ok(json!({ "url": null })),
    }
}

/// A group's name, description and members, said as WhatsApp has them now; or what someone says about themselves.
async fn info(client: &Client, v: &Value) -> Answer {
    let who = jid(v, "id")?;
    if who.is_group() {
        heard::say_group(client, &who).await?;
        return Ok(json!({}));
    }
    let users = client.contacts().get_user_info(std::slice::from_ref(&who)).await.map_err(said)?;
    Ok(json!({ "about": users.values().next().and_then(|u| u.status.clone()) }))
}

/// The poll Orither kept: its secret, which every vote is encrypted with, and who made it.
struct Poll {
    message: wa::Message,
    secret: Vec<u8>,
    creator: Jid,
}

impl Poll {
    fn of(client: &Client, v: &Value) -> Result<Self, String> {
        let message = unraw(&text(v, "raw")).ok_or("the poll could not be read")?;
        let secret = message.message_context_info.as_option().and_then(|c| c.message_secret.clone()).ok_or("vote on your phone: WhatsApp did not give this poll's key to Orither")?;
        let creator = if v["mine"] == true { client.pn().ok_or("not linked")?.to_non_ad() } else { jid(v, "from_id")? };
        Ok(Self { message, secret, creator })
    }
}

/// Votes in a poll for the answers chosen, by their words. None takes the vote back.
async fn vote(client: &Client, v: &Value) -> Answer {
    let poll = Poll::of(client, v)?;
    let secret = whatsapp_rust::MessageSecret::try_from(poll.secret).map_err(said)?;
    let of = Addressed::of(v)?;
    let at = whatsapp_rust::PollRef::new(of.at()?, &poll.creator, &secret).map_err(said)?;
    client.polls().vote(&at, &texts(v, "answers")).await.map_err(said)?;
    Ok(json!({}))
}

/// Which answers someone's vote chose.
async fn read_vote(client: &Client, v: &Value) -> Answer {
    let kept = Poll::of(client, v)?;
    let (Some(payload), Some(iv)) = (unb64(&text(v, "payload")), unb64(&text(v, "iv"))) else { return Err("the vote could not be read".into()) };
    let vote = whatsapp_rust::wacore::poll::PollVoteCiphertext { enc_payload: &payload, enc_iv: &iv };
    let hashes = client.polls().decrypt_vote_raw(vote, &kept.secret, &text(v, "id"), &kept.creator, &jid(v, "voter")?).await.map_err(said)?;
    let answers = poll(kept.message.get_base_message()).map(|p| heard::chosen(p, &hashes)).unwrap_or_default();
    Ok(json!({ "answers": answers }))
}

/// The person read these messages. The people who wrote them are told if `tell` says so; the person's other devices
/// always are, and the chat is marked read there too.
async fn read(client: &Client, v: &Value) -> Answer {
    let chat = jid(v, "chat")?;
    let visibility = if v["tell"] == true { ReceiptVisibility::AccountPrivacy } else { ReceiptVisibility::SelfOnly };
    let mut by: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for m in v["messages"].as_array().into_iter().flatten() {
        let who = if chat.is_group() { text(m, "from_id") } else { String::new() };
        by.entry(who).or_default().push(text(m, "id"));
    }
    let mut went = Ok(());
    for (who, ids) in &by {
        let sender = who.parse::<Jid>().ok();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        went = went.and(client.mark_as_read_with_visibility(&chat, sender.as_ref(), &ids, visibility).await.map_err(said));
    }
    went.and(client.chat_actions().mark_chat_as_read(&chat, true, None).await.map_err(said)).map(|()| json!({}))
}

/// The person listened to a voice message.
async fn played(client: &Client, v: &Value) -> Answer {
    let chat = jid(v, "chat")?;
    let sender = if chat.is_group() { jid(v, "from_id").ok() } else { None };
    let visibility = if v["tell"] == true { ReceiptVisibility::AccountPrivacy } else { ReceiptVisibility::SelfOnly };
    client.mark_as_played_with_visibility(&chat, sender.as_ref(), &[&text(v, "id")], visibility).await.map_err(said)?;
    Ok(json!({}))
}

/// Pins, archives, mutes a chat or marks it unread, on all the person's devices.
async fn chat_set(client: &Client, v: &Value) -> Answer {
    let chat = jid(v, "chat")?;
    let a = client.chat_actions();
    if let Some(pinned) = v["pinned"].as_bool() {
        if pinned { a.pin_chat(&chat).await } else { a.unpin_chat(&chat).await }.map_err(said)?;
    }
    if let Some(archived) = v["archived"].as_bool() {
        if archived { a.archive_chat(&chat, None).await } else { a.unarchive_chat(&chat, None).await }.map_err(said)?;
    }
    if let Some(until) = v["muted_until"].as_i64() {
        match until {
            0 => a.unmute_chat(&chat).await,
            -1 => a.mute_chat(&chat).await,
            until => a.mute_chat_until(&chat, until).await,
        }
        .map_err(said)?;
    }
    if let Some(marked) = v["marked"].as_bool() {
        a.mark_chat_as_read(&chat, !marked, None).await.map_err(said)?;
    }
    Ok(json!({}))
}

async fn typing(client: &Client, v: &Value) -> Answer {
    let chat = jid(v, "chat")?;
    let state = client.chatstate();
    match v["state"].as_str() {
        Some("recording") => state.send_recording(&chat).await,
        Some("paused") => state.send_paused(&chat).await,
        _ => state.send_composing(&chat).await,
    }
    .map_err(said)?;
    Ok(json!({}))
}

async fn react(client: &Client, v: &Value) -> Answer {
    client.send_reaction(&Addressed::of(v)?.at()?, &text(v, "emoji")).await.map_err(said)?;
    Ok(json!({}))
}

/// Changes the words of one of the person's own messages: its text, or the caption of what it carries.
async fn edit(client: &Client, v: &Value) -> Answer {
    let words = text(v, "text");
    let old = unraw(&text(v, "raw"));
    let captioned = old.as_ref().is_some_and(|m| m.image_message.is_set() || m.video_message.is_set() || m.document_message.is_set());
    let message = match old {
        Some(mut m) if captioned => {
            if let Some(x) = m.image_message.as_option_mut() {
                x.caption = Some(words);
            } else if let Some(x) = m.video_message.as_option_mut() {
                x.caption = Some(words);
            } else if let Some(x) = m.document_message.as_option_mut() {
                x.caption = Some(words);
            }
            m
        }
        _ => wa::Message::text(words.as_str()),
    };
    client.edit_message(whatsapp_rust::EditRequest::new(Addressed::of(v)?.at()?, message)).await.map_err(said)?;
    Ok(json!({}))
}

async fn delete(client: &Client, v: &Value) -> Answer {
    let of = Addressed::of(v)?;
    if v["for_me"] == true {
        client.chat_actions().delete_message_for_me(&of.at()?, true, v["at"].as_i64().map(|t| t / 1000)).await.map_err(said)?;
    } else {
        client.revoke_message(&of.at()?).await.map_err(said)?;
    }
    Ok(json!({}))
}

/// Older messages of a chat come from the phone, as a history passed on when it arrives (`heard::history`).
async fn older(client: &Arc<Client>, v: &Value) -> Answer {
    client.fetch_message_history(&jid(v, "chat")?, &text(v, "id"), v["mine"] == true, v["at"].as_i64().unwrap_or(0), 50).await.map_err(said)?;
    Ok(json!({}))
}

macro_rules! orders {
    ($($name:literal => $order:ident),+ $(,)?) => {
        /// What Orither may ask, apart from `sign_out` (`main.rs`), which ends this link and touches nothing else.
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub enum Order { $($order),+ }

        impl Order {
            #[cfg(test)]
            pub const ALL: &[Self] = &[$(Self::$order),+];

            pub fn named(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$order),)+
                    _ => None,
                }
            }

            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$order => $name,)+
                }
            }
        }
    };
}

orders! {
    "send" => Send,
    "take_back" => TakeBack,
    "album" => Album,
    "forward" => Forward,
    "download" => Download,
    "put_back" => PutBack,
    "picture" => Picture,
    "info" => Info,
    "vote" => Vote,
    "read_vote" => ReadVote,
    "read" => Read,
    "played" => Played,
    "chat_set" => ChatSet,
    "typing" => Typing,
    "react" => React,
    "edit" => Edit,
    "delete" => Delete,
    "older" => Older,
    "present" => Present,
    "watch" => Watch,
}

async fn obey(client: &Arc<Client>, v: &Value) -> Answer {
    let name = v["do"].as_str().unwrap_or_default();
    let order = Order::named(name);
    guard::check(order, v)?;
    let order = order.ok_or_else(|| format!("the helper does not know \"{name}\""))?;
    match order {
        Order::Send => send(client, v).await,
        Order::TakeBack => Ok(take_back(v)),
        Order::Album => album(client, v).await,
        Order::Forward => forward(client, v).await,
        Order::Download => download(client, v).await,
        Order::PutBack => put_back(client, v).await,
        Order::Picture => picture(client, v).await,
        Order::Info => info(client, v).await,
        Order::Vote => vote(client, v).await,
        Order::ReadVote => read_vote(client, v).await,
        Order::Read => read(client, v).await,
        Order::Played => played(client, v).await,
        Order::ChatSet => chat_set(client, v).await,
        Order::Typing => typing(client, v).await,
        Order::React => react(client, v).await,
        Order::Edit => edit(client, v).await,
        Order::Delete => delete(client, v).await,
        Order::Older => older(client, v).await,
        // Whether the person looks at the page, and whether someone is online, told as it changes.
        Order::Present => {
            heard::PRESENT.store(v["here"] == true, Ordering::Relaxed);
            heard::present(client).await.map(|()| json!({}))
        }
        Order::Watch => client.presence().subscribe(jid(v, "id")?).await.map(|()| json!({})).map_err(said),
    }
}

pub async fn handle(client: Arc<Client>, v: Value) {
    let went = obey(&client, &v).await;
    // What failed for want of a connection says so, to be asked again once there is one.
    let lost = |e: &String| !client.is_session_ready() && !["offline: ", "disk: ", "unreadable: ", "gone: ", "locked: ", "guarded: "].iter().any(|kind| e.starts_with(kind));
    let mut answer = went.unwrap_or_else(|e| json!({ "error": if lost(&e) { refused("offline", e) } else { e } }));
    (answer["event"], answer["n"]) = (json!("answer"), v["n"].clone());
    say(answer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_that_carries_a_file_can_be_fetched() {
        let mut video = wa::message::VideoMessage::default();
        (video.direct_path, video.media_key, video.file_length) = (Some("/v/t62".into()), Some(vec![1; 32]), Some(9));
        let mut round = wa::Message::default();
        round.ptv_message = MessageField::some(video);
        let found = media(&round).expect("a round video carries a file");
        assert_eq!((found.path.as_deref(), found.length), (Some("/v/t62"), 9));
        assert!(media(&wa::Message::text("hi")).is_none());
    }

    #[tokio::test]
    async fn a_message_taken_back_is_not_made_any_further_and_no_other_is_held_up() {
        let made = || std::future::ready(Ok("made"));
        // Its file uploads, for as long as that takes.
        let uploads = tokio::spawn(unless_taken_back("3EB0AA", std::future::pending::<Result<(), String>>()));
        tokio::task::yield_now().await;
        take_back(&json!({ "do": "take_back", "id": "3EB0AA" }));
        assert_eq!(uploads.await.unwrap(), Err("taken back".to_string()));
        // Taken back before it was even asked for, as each order runs on its own.
        assert_eq!(unless_taken_back("3EB0AA", made()).await, Err("taken back".to_string()));
        assert_eq!(unless_taken_back("3EB0BB", made()).await, Ok("made"));
    }

    #[test]
    fn a_file_that_cannot_be_decrypted_is_told_from_one_that_did_not_come() {
        use whatsapp_rust::{download::DownloadCause, wacore::error::BoxedErrorSource};
        let failed = |cause| ClientDownloadError::HostsUnreachable(BoxedErrorSource::new(cause));
        assert!(unsound(&failed(DownloadCause::Decryption(MediaDecryptionError::InvalidMac))));
        assert!(!unsound(&failed(DownloadCause::Io(std::io::ErrorKind::TimedOut.into()))));
        assert!(!unsound(&ClientDownloadError::NoHosts));
    }
}
