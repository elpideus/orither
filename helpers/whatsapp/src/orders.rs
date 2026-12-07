//! What the core asks of the helper, one line each, answered by `{"event":"answer","n":…}` with what came of it
//! (`error` when it did not work). Each order runs on its own, so a long download keeps nothing else waiting. A
//! file is decrypted into its place as it downloads, so the core can serve it as it comes (`linked/stream.rs`).

use std::sync::Arc;

use serde_json::{Value, json};
use whatsapp_rust::download::{DownloadParams, Downloadable, MediaType};
use whatsapp_rust::media::{AudioOptions, DocumentOptions, ImageOptions, VideoOptions};
use whatsapp_rust::prelude::*;
use whatsapp_rust::upload::UploadOptions;
use whatsapp_rust::wacore_binary::JidExt as _;

use crate::describe::{describe, unb64, unraw};
use crate::say;

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn jid(v: &Value, key: &str) -> Result<Jid, String> {
    let text = v[key].as_str().unwrap_or_default();
    text.parse::<Jid>().map_err(|e| format!("{text} is not a chat or a person ({e})"))
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

/// The key of a message, as WhatsApp names one: its chat, whether it is the person's, its id, and in a group
/// who wrote it.
fn key(v: &Value) -> wa::MessageKey {
    let chat = text(v, "chat");
    let group = chat.ends_with("@g.us");
    wa::MessageKey {
        remote_jid: Some(chat),
        from_me: Some(v["mine"].as_bool().unwrap_or(false)),
        id: Some(text(v, "id")),
        participant: if group && !v["mine"].as_bool().unwrap_or(false) { v["from_id"].as_str().map(str::to_string) } else { None },
    }
}

/// The context of a reply: the message it answers, as the core kept it.
fn quote_context(client: &Client, q: &Value) -> Option<Box<wa::ContextInfo>> {
    let quoted = unraw(q["raw"].as_str()?)?;
    let from = if q["mine"].as_bool().unwrap_or(false) { client.pn().map(|p| p.to_string()).unwrap_or_default() } else { text(q, "from_id") };
    let mut ctx = whatsapp_rust::wacore::proto_helpers::build_quote_context(text(q, "id"), from, &quoted);
    // An answer to a status names where the status was.
    if q["status"] == true {
        ctx.remote_jid = Some("status@broadcast".into());
    }
    Some(Box::new(ctx))
}

/// Sends a message: words, a file with a caption, or a voice message, perhaps in answer to another.
async fn send(client: &Client, v: &Value) -> Result<Value, String> {
    let to = jid(v, "chat")?;
    let words = text(v, "text");
    let quote = if v["quote"].is_object() { quote_context(client, &v["quote"]) } else { None };
    if let Some(p) = v["poll"].as_object() {
        return send_poll(client, &to, p).await;
    }
    let message = if let Some(again) = v["copy"]["raw"].as_str() {
        // What another message carries (a sticker, a GIF), sent again from the same file, as WhatsApp's own apps do.
        let old = unraw(again).ok_or("that message could not be read")?;
        let mut m = wa::Message::default();
        let base = old.get_base_message();
        if let Some(st) = base.sticker_message.as_option() {
            let mut st = st.clone();
            st.context_info = quote.clone().map(|c| buffa::MessageField::some(*c)).unwrap_or_default();
            m.sticker_message = buffa::MessageField::some(st);
        } else if let Some(vid) = base.video_message.as_option() {
            let mut vid = vid.clone();
            vid.caption = (!words.is_empty()).then(|| words.clone());
            vid.context_info = quote.clone().map(|c| buffa::MessageField::some(*c)).unwrap_or_default();
            m.video_message = buffa::MessageField::some(vid);
        } else {
            return Err("only a sticker or a GIF is sent again this way".into());
        }
        m
    } else {
        match v["file"].as_object() {
            None => match quote.clone() {
                Some(ctx) => wa::Message::text_with_context(words.as_str(), *ctx),
                None => wa::Message::text(words.as_str()),
            },
            Some(f) => {
                let path = f.get("path").and_then(Value::as_str).ok_or("no file")?;
                let data = std::fs::read(path).map_err(|e| format!("the file could not be read ({e})"))?;
                let mime = f.get("mime").and_then(Value::as_str).map(str::to_string);
                let kind = f.get("kind").and_then(Value::as_str).unwrap_or("document");
                let caption = (!words.is_empty()).then(|| words.clone());
                let thumb = f.get("thumb").and_then(Value::as_str).and_then(unb64);
                let seconds = f.get("seconds").and_then(Value::as_u64).map(|s| s as u32);
                let media_type = match kind {
                    "sticker" => MediaType::Sticker,
                    "image" => MediaType::Image,
                    "video" | "gif" => MediaType::Video,
                    "voice" | "audio" => MediaType::Audio,
                    _ => MediaType::Document,
                };
                let upload = client.upload(data, media_type, UploadOptions::default()).await.map_err(|e| format!("it could not be uploaded ({e})"))?;
                let mut m = match kind {
                    // A sticker made in the window: a WebP of 512 by 512.
                    "sticker" => wa::Message {
                        sticker_message: buffa::MessageField::some(wa::message::StickerMessage {
                            url: Some(upload.url),
                            direct_path: Some(upload.direct_path),
                            media_key: Some(upload.media_key.to_vec()),
                            file_sha256: Some(upload.file_sha256.to_vec()),
                            file_enc_sha256: Some(upload.file_enc_sha256.to_vec()),
                            file_length: Some(upload.file_length),
                            media_key_timestamp: Some(upload.media_key_timestamp),
                            mimetype: Some("image/webp".into()),
                            width: Some(512),
                            height: Some(512),
                            is_animated: Some(false),
                            context_info: quote.clone().map(|c| buffa::MessageField::some(*c)).unwrap_or_default(),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    "image" => whatsapp_rust::media::image_message(upload, ImageOptions { caption, mimetype: mime, jpeg_thumbnail: thumb, context_info: quote.clone() }),
                    "video" | "gif" => whatsapp_rust::media::video_message(
                        upload,
                        VideoOptions { caption, mimetype: mime, jpeg_thumbnail: thumb, duration_seconds: seconds, gif_playback: Some(kind == "gif"), context_info: quote.clone() },
                    ),
                    "voice" | "audio" => whatsapp_rust::media::audio_message(
                        upload,
                        AudioOptions {
                            mimetype: mime,
                            duration_seconds: seconds,
                            ptt: Some(kind == "voice"),
                            waveform: f.get("waveform").and_then(Value::as_str).and_then(unb64),
                            context_info: quote.clone(),
                        },
                    ),
                    _ => whatsapp_rust::media::document_message(
                        upload,
                        DocumentOptions {
                            mimetype: mime,
                            file_name: f.get("name").and_then(Value::as_str).map(str::to_string),
                            title: f.get("name").and_then(Value::as_str).map(str::to_string),
                            caption,
                            page_count: None,
                            jpeg_thumbnail: thumb,
                            context_info: quote.clone(),
                        },
                    ),
                };
                if let Some(i) = m.image_message.as_option_mut() {
                    i.width = f.get("width").and_then(Value::as_u64).map(|w| w as u32);
                    i.height = f.get("height").and_then(Value::as_u64).map(|h| h as u32);
                }
                if let Some(i) = m.video_message.as_option_mut() {
                    i.width = f.get("width").and_then(Value::as_u64).map(|w| w as u32);
                    i.height = f.get("height").and_then(Value::as_u64).map(|h| h as u32);
                }
                m
            }
        }
    };
    let described = describe(&message);
    let sent = client.send_message(to.clone(), message).await.map_err(|e| e.to_string())?;
    let mut line = json!({ "chat": to.to_string(), "id": sent.message_id.to_string(), "from_id": client.pn().map(|p| p.to_string()).unwrap_or_default(), "from_name": client.push_name(), "mine": true, "at": now_ms(), "state": "sent" });
    for (k, val) in described.as_object().into_iter().flatten() {
        line[k] = val.clone();
    }
    Ok(json!({ "line": line }))
}

/// The file of a message, written where the core says. Media older than WhatsApp keeps is asked of the phone
/// again (a re-upload), as WhatsApp's own apps do.
async fn download(client: &Client, v: &Value) -> Result<Value, String> {
    let message = unraw(v["raw"].as_str().unwrap_or_default()).ok_or("the message could not be read")?;
    let path = text(v, "path");
    let m = message.get_base_message();
    let (params, media_key, item): (_, _, &dyn Downloadable) = if let Some(x) = m.image_message.as_option() {
        (params_of(x.direct_path.clone(), &x.media_key, &x.file_sha256, &x.file_enc_sha256, x.file_length, MediaType::Image), x.media_key.clone(), x)
    } else if let Some(x) = m.video_message.as_option() {
        (params_of(x.direct_path.clone(), &x.media_key, &x.file_sha256, &x.file_enc_sha256, x.file_length, MediaType::Video), x.media_key.clone(), x)
    } else if let Some(x) = m.audio_message.as_option() {
        (params_of(x.direct_path.clone(), &x.media_key, &x.file_sha256, &x.file_enc_sha256, x.file_length, MediaType::Audio), x.media_key.clone(), x)
    } else if let Some(x) = m.document_message.as_option() {
        (params_of(x.direct_path.clone(), &x.media_key, &x.file_sha256, &x.file_enc_sha256, x.file_length, MediaType::Document), x.media_key.clone(), x)
    } else if let Some(x) = m.sticker_message.as_option() {
        (params_of(x.direct_path.clone(), &x.media_key, &x.file_sha256, &x.file_enc_sha256, x.file_length, MediaType::Sticker), x.media_key.clone(), x)
    } else {
        return Err("this message carries no file".into());
    };
    if let Some(dir) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Decrypted into its place as it downloads: the core serves it as it comes.
    let open = || std::fs::OpenOptions::new().create(true).truncate(true).read(true).write(true).open(&path).map_err(|e| format!("it could not be kept ({e})"));
    // A channel's files are not encrypted: fetched as they are, from where WhatsApp says (G38).
    if media_key.is_none() {
        let f = client.download_to_writer(item, open()?).await.map_err(|e| format!("it could not be fetched ({e})"))?;
        return Ok(json!({ "size": f.metadata().map(|m| m.len()).unwrap_or(0) }));
    }
    let mut params = params.ok_or("WhatsApp gave no way to fetch this file")?;
    let size = match client.download_from_params_to_writer(&params, open()?).await {
        Ok(f) => f.metadata().map(|m| m.len()).unwrap_or(0),
        Err(first) => {
            // Gone from WhatsApp's servers: the phone is asked to put it back, and it is fetched again.
            let chat = jid(v, "chat")?;
            let sender = if v["from_id"].as_str().is_some_and(|s| !s.is_empty()) && text(v, "chat").ends_with("@g.us") { jid(v, "from_id").ok() } else { None };
            let key = media_key.ok_or(format!("it could not be fetched ({first})"))?;
            let id = text(v, "id");
            let req = whatsapp_rust::MediaReuploadRequest { msg_id: &id, chat_jid: &chat, media_key: &key, is_from_me: v["mine"].as_bool().unwrap_or(false), participant: sender.as_ref() };
            match client.media_reupload().request(&req).await {
                Ok(whatsapp_rust::MediaRetryResult::Success { direct_path }) => {
                    params.direct_path = direct_path;
                    let f = client.download_from_params_to_writer(&params, open()?).await.map_err(|e| format!("it could not be fetched even after the phone put it back ({e})"))?;
                    f.metadata().map(|m| m.len()).unwrap_or(0)
                }
                Ok(_) => return Err("WhatsApp no longer has this file, and the phone could not put it back (it may have been deleted there).".into()),
                Err(e) => return Err(format!("it could not be fetched ({first}), and the phone did not put it back ({e})")),
            }
        }
    };
    Ok(json!({ "size": size }))
}

fn params_of(direct_path: Option<String>, key: &Option<Vec<u8>>, sha: &Option<Vec<u8>>, enc: &Option<Vec<u8>>, length: Option<u64>, kind: MediaType) -> Option<DownloadParams> {
    Some(DownloadParams::encrypted(direct_path?, key.as_ref()?, sha.as_ref()?, enc.as_ref()?, length.unwrap_or(0), kind))
}

/// Where someone's (or a group's) picture is, to fetch; none when they have none or show it to nobody.
async fn picture(client: &Client, v: &Value) -> Result<Value, String> {
    let who = jid(v, "id")?;
    let preview = v["full"] != true;
    match client.contacts().get_profile_picture(&who, preview).await {
        Ok(Some(p)) => Ok(json!({ "url": p.url, "picture": p.id })),
        Ok(None) => Ok(json!({ "url": null })),
        Err(e) => Err(e.to_string()),
    }
}

/// A group's name, its description and its members, or someone's about text.
async fn info(client: &Client, v: &Value) -> Result<Value, String> {
    let who = jid(v, "id")?;
    // A channel: what it says of itself, how many follow it, and the person's role there (G38).
    if who.is_newsletter() {
        let c = client.newsletter().get_metadata(&who).await.map_err(|e| e.to_string())?;
        let role = c.role.map(|r| format!("{r:?}").to_lowercase());
        return Ok(json!({ "name": c.name, "about": c.description, "followers": c.subscriber_count, "verified": format!("{:?}", c.verification) == "Verified", "role": role }));
    }
    if who.is_group() {
        let g = client.groups().get_metadata(&who).await.map_err(|e| e.to_string())?;
        let members: Vec<Value> = g
            .participants
            .iter()
            .map(|p| json!({ "id": p.jid.to_string(), "phone": p.phone_number.as_ref().map(|j| j.to_string()), "lid": p.lid.as_ref().map(|j| j.to_string()), "admin": format!("{:?}", p.participant_type) != "Member" }))
            .collect();
        return Ok(json!({ "name": g.subject, "about": g.description, "members": members }));
    }
    let users = client.contacts().get_user_info(std::slice::from_ref(&who)).await.map_err(|e| e.to_string())?;
    let u = users.values().next();
    Ok(json!({ "about": u.and_then(|u| u.status.clone()), "business": u.is_some_and(|u| u.is_business), "phone": who.is_pn().then(|| format!("+{}", who.user)) }))
}

/// A poll, sent: its question and answers, one answer or several to pick; kept with its secret, to count votes.
async fn send_poll(client: &Client, to: &Jid, p: &serde_json::Map<String, Value>) -> Result<Value, String> {
    let question = p.get("question").and_then(Value::as_str).unwrap_or_default().trim().to_string();
    let options: Vec<String> = p.get("options").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|o| o.trim().to_string()).filter(|o| !o.is_empty()).collect();
    if question.is_empty() || options.len() < 2 {
        return Err("a poll needs a question and two answers at least".into());
    }
    let count = if p.get("multiple") == Some(&Value::Bool(true)) { 0 } else { 1 };
    let (sent, secret) = client.polls().create(to.clone(), &question, &options, count).await.map_err(|e| e.to_string())?;
    // The poll as it was sent, to be counted later: its question, its answers and its secret.
    let poll = wa::message::PollCreationMessage {
        name: Some(question.clone()),
        options: options.iter().map(|o| wa::message::poll_creation_message::Option { option_name: Some(o.clone()), ..Default::default() }).collect(),
        selectable_options_count: Some(count),
        ..Default::default()
    };
    let mut message = if count == 1 {
        wa::Message { poll_creation_message_v3: buffa::MessageField::some(poll), ..Default::default() }
    } else {
        wa::Message { poll_creation_message: buffa::MessageField::some(poll), ..Default::default() }
    };
    message.message_context_info = buffa::MessageField::some(wa::MessageContextInfo { message_secret: Some(secret), ..Default::default() });
    let mut line = json!({ "chat": to.to_string(), "id": sent.message_id.to_string(), "from_id": client.pn().map(|p| p.to_string()).unwrap_or_default(), "from_name": client.push_name(), "mine": true, "at": now_ms(), "state": "sent" });
    for (k, val) in describe(&message).as_object().into_iter().flatten() {
        line[k] = val.clone();
    }
    Ok(json!({ "line": line }))
}

/// The secret, the answers and who made a poll, from the poll the core kept.
fn poll_of(v: &Value) -> Result<(Vec<u8>, Vec<String>, String, Jid), String> {
    let poll = unraw(v["raw"].as_str().unwrap_or_default()).ok_or("the poll could not be read")?;
    let secret = poll.message_context_info.as_option().and_then(|c| c.message_secret.clone()).ok_or("this poll's key was not kept: vote on the phone")?;
    let base = poll.get_base_message();
    let p = base.poll_creation_message.as_option().or(base.poll_creation_message_v2.as_option()).or(base.poll_creation_message_v3.as_option()).ok_or("this is not a poll")?;
    let options: Vec<String> = p.options.iter().filter_map(|o| o.option_name.clone()).collect();
    let creator = jid(v, "creator")?;
    Ok((secret, options, text(v, "id"), creator))
}

/// Who voted for what in a poll: each vote the core kept, decrypted with the poll's secret; a later vote by the
/// same person replaces their earlier one.
async fn tally(client: &Client, v: &Value) -> Result<Value, String> {
    let (secret, options, id, creator) = poll_of(v)?;
    let votes: Vec<(Jid, Vec<u8>, Vec<u8>)> = v["votes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| Some((x["voter"].as_str()?.parse::<Jid>().ok()?, crate::describe::unb64(x["payload"].as_str()?)?, crate::describe::unb64(x["iv"].as_str()?)?)))
        .collect();
    let ciphers: Vec<(&Jid, whatsapp_rust::wacore::poll::PollVoteCiphertext<'_>)> =
        votes.iter().map(|(j, p, i)| (j, whatsapp_rust::wacore::poll::PollVoteCiphertext { enc_payload: p, enc_iv: i })).collect();
    let results = client.polls().aggregate_votes(&options, &ciphers, &secret, &id, &creator).await.map_err(|e| e.to_string())?;
    let answers: Vec<Value> = results.iter().map(|r| json!({ "text": r.name, "voters": r.voters.len(), "by": r.voters })).collect();
    Ok(json!({ "answers": answers }))
}

/// A message's sender, as WhatsApp names one in a group's message key: none for the person's own or a direct chat.
fn participant(v: &Value) -> Option<Jid> {
    (text(v, "chat").ends_with("@g.us") && v["mine"] != true).then(|| jid(v, "from_id").ok()).flatten()
}

/// A status for the person's contacts: words on a colour, or a photo or a video with a caption.
async fn status_post(client: &Client, v: &Value) -> Result<Value, String> {
    let to: Vec<Jid> = v["to"].as_array().into_iter().flatten().filter_map(|j| j.as_str()?.parse().ok()).collect();
    let words = text(v, "text");
    let message = match v["file"].as_object() {
        Some(f) => {
            let path = f.get("path").and_then(Value::as_str).ok_or("no file")?;
            let data = std::fs::read(path).map_err(|e| format!("the file could not be read ({e})"))?;
            let video = f.get("kind").and_then(Value::as_str) == Some("video");
            let upload = client.upload(data, if video { MediaType::Video } else { MediaType::Image }, UploadOptions::default()).await.map_err(|e| format!("it could not be uploaded ({e})"))?;
            let caption = (!words.trim().is_empty()).then(|| words.clone());
            let thumb = f.get("thumb").and_then(Value::as_str).and_then(unb64);
            let mime = f.get("mime").and_then(Value::as_str).map(str::to_string);
            if video {
                let seconds = f.get("seconds").and_then(Value::as_u64).map(|s| s as u32);
                whatsapp_rust::media::video_message(upload, VideoOptions { caption, mimetype: mime, jpeg_thumbnail: thumb, duration_seconds: seconds, ..Default::default() })
            } else {
                whatsapp_rust::media::image_message(upload, ImageOptions { caption, mimetype: mime, jpeg_thumbnail: thumb, context_info: None })
            }
        }
        None => wa::Message {
            extended_text_message: buffa::MessageField::some(wa::message::ExtendedTextMessage {
                text: Some(words.clone()),
                background_argb: Some(v["background"].as_u64().map(|b| b as u32).unwrap_or(0xFF1E_6E4F)),
                font: Some(
                    <wa::message::extended_text_message::FontType as buffa::Enumeration>::from_i32(v["font"].as_i64().unwrap_or(0) as i32)
                        .unwrap_or(wa::message::extended_text_message::FontType::SYSTEM),
                ),
                ..Default::default()
            }),
            ..Default::default()
        },
    };
    let described = describe(&message);
    // Who it is for, as WhatsApp's app says it: the person's contacts, some of them only, or all but some (G41).
    let privacy = match v["audience"].as_str() {
        Some("only") => whatsapp_rust::StatusPrivacySetting::AllowList,
        Some("except") => whatsapp_rust::StatusPrivacySetting::DenyList,
        _ => whatsapp_rust::StatusPrivacySetting::Contacts,
    };
    let options = whatsapp_rust::StatusSendOptions { privacy, ..Default::default() };
    let sent = client.status().send_raw(message, &to, options).await.map_err(|e| e.to_string())?;
    let at = now_ms();
    Ok(
        json!({ "story": { "who": "", "who_name": client.push_name(), "id": sent.message_id.to_string(), "at": at, "expires": at + 86_400_000, "text": described["text"], "media": described["media"], "extra": described["extra"], "seen": true, "mine": true, "raw": described["raw"] } }),
    )
}

/// Members, by their ids, for a group.
fn members(v: &Value, key: &str) -> Vec<Jid> {
    v[key].as_array().into_iter().flatten().filter_map(|j| j.as_str()?.parse().ok()).collect()
}

/// A group changed: its name, its description, its members and admins; or the person leaves it. Each change is
/// tried; what did not work is said.
async fn group_set(client: &Client, v: &Value) -> Result<Value, String> {
    let chat = jid(v, "chat")?;
    let g = client.groups();
    if v["leave"] == true && chat.is_newsletter() {
        return client.newsletter().leave(&chat).await.map(|_| json!({})).map_err(|e| e.to_string());
    }
    if v["leave"] == true {
        return g.leave(chat).await.map(|_| json!({})).map_err(|e| e.to_string());
    }
    let mut problems = Vec::new();
    if let Some(name) = v["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) {
        match whatsapp_rust::GroupSubject::new(name) {
            Ok(subject) => {
                if let Err(e) = g.set_subject(chat.clone(), subject).await {
                    problems.push(format!("the name: {e}"));
                }
            }
            Err(e) => problems.push(format!("the name: {e}")),
        }
    }
    if let Some(about) = v["about"].as_str() {
        let about = about.trim();
        let description = if about.is_empty() { Ok(None) } else { whatsapp_rust::GroupDescription::new(about).map(Some) };
        match description {
            Ok(d) => {
                if let Err(e) = g.set_description(chat.clone(), d, whatsapp_rust::PreviousDescription::Resolve).await {
                    problems.push(format!("the description: {e}"));
                }
            }
            Err(e) => problems.push(format!("the description: {e}")),
        }
    }
    for (key, what) in [("add", "adding"), ("remove", "removing"), ("promote", "making admins"), ("demote", "taking admins away")] {
        let them = members(v, key);
        if them.is_empty() {
            continue;
        }
        let went = match key {
            "add" => g.add_participants(chat.clone(), &them).await,
            "remove" => g.remove_participants(chat.clone(), &them).await,
            "promote" => g.promote_participants(chat.clone(), &them).await,
            _ => g.demote_participants(chat.clone(), &them).await,
        };
        match went {
            Ok(answers) => {
                for a in answers.iter().filter(|a| a.status.as_deref().is_some_and(|s| s != "200")) {
                    problems.push(format!("{what} {}: WhatsApp said {}", a.jid, a.status.as_deref().unwrap_or("no")));
                }
            }
            Err(e) => problems.push(format!("{what}: {e}")),
        }
    }
    Ok(json!({ "problems": problems }))
}

/// The person's privacy, as WhatsApp's settings say it.
async fn privacy(client: &Client) -> Result<Value, String> {
    let got = client.fetch_privacy_settings().await.map_err(|e| e.to_string())?;
    let settings: Vec<Value> = got.settings.iter().map(|s| json!({ "key": s.category.as_str(), "value": s.value.as_str() })).collect();
    Ok(json!({ "settings": settings }))
}

/// A channel's posts as lines (G38): by their server ids, with what each carries, and their reactions as counts
/// (a channel's can be thousands; who reacted is not told).
async fn channel_posts(client: &Client, v: &Value, before: Option<u64>) -> Result<Value, String> {
    let chat = jid(v, "chat")?;
    let posts = client.newsletter().get_messages(chat.clone(), 50, before).await.map_err(|e| e.to_string())?;
    // Opened now: WhatsApp tells the reaction counts as they change, for a few minutes.
    if before.is_none() {
        let _ = client.newsletter().subscribe_live_updates(chat.clone()).await;
    }
    let lines: Vec<Value> = posts
        .iter()
        .filter_map(|p| {
            let mut d = crate::describe::describe(p.message.as_ref()?);
            if !crate::describe::shown(&d) {
                return None;
            }
            for (k, x) in [
                ("chat", json!(chat.to_string())),
                ("id", json!(p.server_id.to_string())),
                ("from_id", json!(chat.to_string())),
                ("mine", json!(p.is_sender)),
                ("at", json!(p.timestamp as i64 * 1000)),
            ] {
                d[k] = x;
            }
            if !p.reactions.is_empty() {
                if !d["extra"].is_object() {
                    d["extra"] = json!({});
                }
                d["extra"]["counts"] = json!(p.reactions.iter().map(|r| json!({ "emoji": r.code, "count": r.count })).collect::<Vec<_>>());
            }
            Some(d)
        })
        .collect();
    Ok(json!({ "lines": lines }))
}

/// A channel post's message id, which edits and deletions name; its server id names it everywhere else (G38).
async fn post_id(client: &Client, chat: &Jid, server_id: &str) -> Result<String, String> {
    let n: u64 = server_id.parse().map_err(|_| "that post has no server id")?;
    let got = client.newsletter().get_messages(chat.clone(), 1, Some(n + 1)).await.map_err(|e| e.to_string())?;
    got.into_iter().find(|p| p.server_id == n).map(|p| p.message_id).filter(|m| !m.is_empty()).ok_or_else(|| "WhatsApp no longer has that post".into())
}

/// Words posted to a channel the person owns or runs (G38), kept by the server id WhatsApp gives the post.
async fn post_to_channel(client: &Client, v: &Value) -> Result<Value, String> {
    if v["file"].is_object() || v["poll"].is_object() || v["copy"].is_object() {
        return Err("Orither posts words to a channel; a file, a poll or a sticker is not built for channels yet (post it from WhatsApp's app)".into());
    }
    let chat = jid(v, "chat")?;
    let mut answer = send(client, &json!({ "chat": chat.to_string(), "text": text(v, "text") })).await?;
    let sent = answer["line"]["id"].as_str().unwrap_or_default().to_string();
    for wait in [300, 1200] {
        tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
        if let Ok(posts) = client.newsletter().get_messages(chat.clone(), 10, None).await
            && let Some(p) = posts.iter().find(|p| p.message_id == sent)
        {
            answer["line"]["id"] = json!(p.server_id.to_string());
            answer["line"]["from_id"] = json!(chat.to_string());
            break;
        }
    }
    Ok(answer)
}

pub async fn handle(client: Arc<Client>, v: Value) {
    let n = v["n"].clone();
    let went: Result<Value, String> = match v["do"].as_str().unwrap_or_default() {
        "send" if text(&v, "chat").ends_with("@newsletter") => post_to_channel(&client, &v).await,
        "send" => send(&client, &v).await,
        "download" => download(&client, &v).await,
        "picture" => picture(&client, &v).await,
        "tally" => tally(&client, &v).await,
        // A status seen: its poster is told, as WhatsApp's apps tell them.
        "status_seen" => match jid(&v, "who") {
            Ok(who) => client.mark_as_read(&Jid::status_broadcast(), Some(&who), &[text(&v, "id").as_str()]).await.map(|_| json!({})).map_err(|e| e.to_string()),
            Err(e) => Err(e),
        },
        "status_post" => status_post(&client, &v).await,
        "status_revoke" => client.status().revoke(text(&v, "id"), &members(&v, "to"), whatsapp_rust::StatusSendOptions::default()).await.map(|_| json!({})).map_err(|e| e.to_string()),
        "group_new" => {
            let people: Vec<whatsapp_rust::GroupParticipantOptions> = members(&v, "members").into_iter().map(whatsapp_rust::GroupParticipantOptions::new).collect();
            let options = whatsapp_rust::GroupCreateOptions::builder().subject(text(&v, "name")).participants(people).build();
            client.groups().create_group(options).await.map(|g| json!({ "chat": g.metadata.id.to_string() })).map_err(|e| e.to_string())
        }
        "group_set" => group_set(&client, &v).await,
        "group_link" => match jid(&v, "chat") {
            Ok(chat) => client
                .groups()
                .get_invite_link(chat, v["reset"] == true)
                .await
                .map(|l| json!({ "link": if l.starts_with("http") { l } else { format!("https://chat.whatsapp.com/{l}") } }))
                .map_err(|e| e.to_string()),
            Err(e) => Err(e),
        },
        "profile" => {
            let me = client.pn();
            let about = match &me {
                Some(pn) => client.contacts().get_user_info(std::slice::from_ref(pn)).await.ok().and_then(|u| u.values().next().and_then(|u| u.status.clone())),
                None => None,
            };
            Ok(json!({ "name": client.push_name(), "about": about, "phone": me.map(|p| format!("+{}", p.user)) }))
        }
        "profile_set" => {
            let p = client.profile();
            let mut problem = None;
            if let Some(name) = v["name"].as_str().map(str::trim).filter(|n| !n.is_empty())
                && let Err(e) = p.set_push_name(name).await
            {
                problem = Some(format!("the name: {e}"));
            }
            if let Some(about) = v["about"].as_str()
                && let Err(e) = p.set_status_text(about.trim()).await
            {
                problem = Some(format!("the about: {e}"));
            }
            match v["picture"].as_str() {
                Some("") => {
                    if let Err(e) = p.remove_profile_picture().await {
                        problem = Some(format!("the picture: {e}"));
                    }
                }
                Some(path) => match std::fs::read(path) {
                    Ok(bytes) => {
                        if let Err(e) = p.set_profile_picture(bytes).await {
                            problem = Some(format!("the picture: {e}"));
                        }
                    }
                    Err(e) => problem = Some(format!("the picture could not be read ({e})")),
                },
                None => {}
            }
            problem.map_or(Ok(json!({})), Err)
        }
        "privacy" => privacy(&client).await,
        "privacy_set" => {
            let key = whatsapp_rust::wacore::iq::privacy::PrivacyCategory::from(text(&v, "key").as_str());
            let value = whatsapp_rust::wacore::iq::privacy::PrivacyValue::from(text(&v, "value").as_str());
            client.set_privacy_setting(key, value).await.map(|_| json!({})).map_err(|e| e.to_string())
        }
        "vote" => match poll_of(&v) {
            Ok((secret, _, id, creator)) => {
                let chosen: Vec<String> = v["options"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
                match jid(&v, "chat") {
                    Ok(chat) => client.polls().vote(chat, &id, &creator, &secret, &chosen).await.map(|_| json!({})).map_err(|e| e.to_string()),
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(e),
        },
        // Sent on as WhatsApp's apps forward: marked forwarded, from the same file, to each chat chosen.
        "forward" => match unraw(v["raw"].as_str().unwrap_or_default()) {
            Some(message) => {
                let mut lines = Vec::new();
                let mut problem = None;
                for to in v["to"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                    let Ok(to) = to.parse::<Jid>() else { continue };
                    match client.forward_message(to.clone(), &message).await {
                        Ok(sent) => {
                            let mut line = json!({ "chat": to.to_string(), "id": sent.message_id.to_string(), "from_id": client.pn().map(|p| p.to_string()).unwrap_or_default(), "from_name": client.push_name(), "mine": true, "at": now_ms(), "state": "sent" });
                            for (k, val) in describe(&message).as_object().into_iter().flatten() {
                                line[k] = val.clone();
                            }
                            line["forwarded"] = json!(true);
                            line.as_object_mut().map(|o| o.remove("quote"));
                            lines.push(line);
                        }
                        Err(e) => problem = Some(e.to_string()),
                    }
                }
                if lines.is_empty() { Err(problem.unwrap_or_else(|| "no chat to forward to".into())) } else { Ok(json!({ "lines": lines })) }
            }
            None => Err("the message could not be read".into()),
        },
        "pin" => match jid(&v, "chat") {
            Ok(chat) => {
                let went = if v["pinned"] == false { client.unpin_message(chat, key(&v)).await } else { client.pin_message(chat, key(&v), whatsapp_rust::send::PinDuration::Days7).await };
                went.map(|_| json!({})).map_err(|e| e.to_string())
            }
            Err(e) => Err(e),
        },
        "star" => match jid(&v, "chat") {
            Ok(chat) => {
                let (who, id, mine) = (participant(&v), text(&v, "id"), v["mine"] == true);
                let a = client.chat_actions();
                let went = if v["starred"] == false { a.unstar_message(&chat, who.as_ref(), &id, mine).await } else { a.star_message(&chat, who.as_ref(), &id, mine).await };
                went.map(|_| json!({})).map_err(|e| e.to_string())
            }
            Err(e) => Err(e),
        },
        "delete_for_me" => match jid(&v, "chat") {
            Ok(chat) => client
                .chat_actions()
                .delete_message_for_me(&chat, participant(&v).as_ref(), &text(&v, "id"), v["mine"] == true, true, v["at"].as_i64().map(|t| t / 1000))
                .await
                .map(|_| json!({}))
                .map_err(|e| e.to_string()),
            Err(e) => Err(e),
        },
        "clear" => match jid(&v, "chat") {
            Ok(chat) => {
                let a = client.chat_actions();
                let went = if v["delete"] == true { a.delete_chat(&chat, true, None).await } else { a.clear_chat(&chat, false, true, None).await };
                went.map(|_| json!({})).map_err(|e| e.to_string())
            }
            Err(e) => Err(e),
        },
        "block" => match jid(&v, "id") {
            Ok(who) => {
                let b = client.blocking();
                let went = if v["blocked"] == false { b.unblock(&who).await } else { b.block(&who).await };
                went.map(|_| json!({})).map_err(|e| e.to_string())
            }
            Err(e) => Err(e),
        },
        // Whether someone is online, told as it changes, for a chat the person opened.
        "presence" => match jid(&v, "id") {
            Ok(who) => client.presence().subscribe(who).await.map(|_| json!({})).map_err(|e| e.to_string()),
            Err(e) => Err(e),
        },
        // A number, to start a chat with: whether it is on WhatsApp, and by which id.
        "check" => {
            let number: String = text(&v, "phone").chars().filter(char::is_ascii_digit).collect();
            match client.contacts().is_on_whatsapp(&[Jid::pn(number.clone())]).await {
                Ok(found) => match found.into_iter().find(|r| r.is_registered) {
                    Some(r) => Ok(json!({ "id": r.pn_jid.unwrap_or(r.jid).to_string(), "business": r.is_business })),
                    None => Err(format!("+{number} is not on WhatsApp")),
                },
                Err(e) => Err(e.to_string()),
            }
        }
        "info" => info(&client, &v).await,
        // A channel's post is reacted to by its server id (G38).
        "react" if text(&v, "chat").ends_with("@newsletter") => match (jid(&v, "chat"), text(&v, "id").parse::<u64>()) {
            (Ok(chat), Ok(server_id)) => client.newsletter().send_reaction(&chat, server_id, &text(&v, "emoji")).await.map(|_| json!({})).map_err(|e| e.to_string()),
            (Err(e), _) => Err(e),
            (_, Err(_)) => Err("that post has no server id".into()),
        },
        "react" => match jid(&v, "chat") {
            Ok(chat) => client.send_reaction(chat, key(&v), &text(&v, "emoji")).await.map(|_| json!({})).map_err(|e| e.to_string()),
            Err(e) => Err(e),
        },
        // A channel's newest posts, or the 50 before one (G38): asked of WhatsApp, not of the phone.
        "channel_posts" => channel_posts(&client, &v, None).await,
        "older" if text(&v, "chat").ends_with("@newsletter") => channel_posts(&client, &v, text(&v, "id").parse::<u64>().ok()).await,
        // Read receipts to the people who wrote, and the chat read on the person's other devices.
        // A channel's posts are not read by receipt here: WhatsApp counts a channel's views its own way.
        "read" | "typing" if text(&v, "chat").ends_with("@newsletter") => Ok(json!({})),
        "read" => match jid(&v, "chat") {
            Ok(chat) => {
                let mut by: std::collections::BTreeMap<String, Vec<String>> = Default::default();
                for m in v["messages"].as_array().into_iter().flatten() {
                    let who = if chat.is_group() { text(m, "from_id") } else { String::new() };
                    by.entry(who).or_default().push(text(m, "id"));
                }
                let mut problem = None;
                for (who, ids) in &by {
                    let sender = who.parse::<Jid>().ok();
                    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                    if let Err(e) = client.mark_as_read(&chat, sender.as_ref(), &ids).await {
                        problem = Some(e.to_string());
                    }
                }
                let _ = client.chat_actions().mark_chat_as_read(&chat, true, None).await;
                problem.map_or(Ok(json!({})), Err)
            }
            Err(e) => Err(e),
        },
        "typing" => match jid(&v, "chat") {
            Ok(chat) => {
                let c = client.chatstate();
                match v["state"].as_str() {
                    Some("recording") => c.send_recording(&chat).await,
                    Some("paused") => c.send_paused(&chat).await,
                    _ => c.send_composing(&chat).await,
                }
                .map(|_| json!({}))
                .map_err(|e| e.to_string())
            }
            Err(e) => Err(e),
        },
        // Older messages come from the phone, as a history the helper passes on when it arrives.
        "older" => match jid(&v, "chat") {
            Ok(chat) => {
                client.fetch_message_history(&chat, &text(&v, "id"), v["mine"].as_bool().unwrap_or(false), v["at"].as_i64().unwrap_or(0), 50).await.map(|_| json!({})).map_err(|e| e.to_string())
            }
            Err(e) => Err(e),
        },
        "edit" | "delete" if text(&v, "chat").ends_with("@newsletter") => match jid(&v, "chat") {
            Ok(chat) => match post_id(&client, &chat, &text(&v, "id")).await {
                Ok(id) if v["do"] == "edit" => client.newsletter().edit_message(&chat, id, wa::Message::text(text(&v, "text").as_str())).await.map(|_| json!({})).map_err(|e| e.to_string()),
                Ok(id) => client.newsletter().revoke_message(&chat, id).await.map(|_| json!({})).map_err(|e| e.to_string()),
                Err(e) => Err(e),
            },
            Err(e) => Err(e),
        },
        "edit" => match jid(&v, "chat") {
            Ok(chat) => client.edit_message(chat, text(&v, "id"), wa::Message::text(text(&v, "text").as_str())).await.map(|_| json!({})).map_err(|e| e.to_string()),
            Err(e) => Err(e),
        },
        "delete" => match jid(&v, "chat") {
            Ok(chat) => client.revoke_message(chat, text(&v, "id"), whatsapp_rust::send::RevokeType::Sender).await.map(|_| json!({})).map_err(|e| e.to_string()),
            Err(e) => Err(e),
        },
        "chat_set" => match jid(&v, "chat") {
            Ok(chat) => {
                let a = client.chat_actions();
                let mut went = Ok(());
                if let Some(p) = v["pinned"].as_bool() {
                    went = if p { a.pin_chat(&chat).await } else { a.unpin_chat(&chat).await };
                }
                if let Some(x) = v["archived"].as_bool() {
                    went = went.and(if x { a.archive_chat(&chat, None).await } else { a.unarchive_chat(&chat, None).await });
                }
                if let Some(m) = v["muted"].as_bool() {
                    went = went.and(if m { a.mute_chat(&chat).await } else { a.unmute_chat(&chat).await });
                }
                if let Some(m) = v["marked"].as_bool() {
                    went = went.and(a.mark_chat_as_read(&chat, !m, None).await);
                }
                went.map(|_| json!({})).map_err(|e| e.to_string())
            }
            Err(e) => Err(e),
        },
        other => Err(format!("the helper does not know \"{other}\"")),
    };
    match went {
        Ok(mut answer) => {
            answer["event"] = json!("answer");
            answer["n"] = n;
            say(answer)
        }
        Err(e) => say(json!({ "event": "answer", "n": n, "error": e })),
    }
}
