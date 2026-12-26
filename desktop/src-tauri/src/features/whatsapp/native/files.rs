//! The files messages carry, those the person is about to send, and people's
//! pictures: fetched when shown, and kept under the cache.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, SystemTime},
};

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use super::{Client, helper::Refusal, record::Voice, store::Line};

/// How long a person's picture is kept before it is asked for again.
const PICTURE_KEPT: Duration = Duration::from_secs(24 * 60 * 60);
const FETCH_WITHIN: Duration = Duration::from_secs(300);
/// How long a file that WhatsApp put back so that nobody can open it is not put back again.
const LOCKED: Duration = Duration::from_secs(24 * 60 * 60);
const CONNECT: &str = "Connect your phone to Orither and try again to get it from there.";
/// The window knows it by its words, and leads to the Files page (`native/files.ts`).
const ALLOW: &str = "Turn on Files for your phone and try again to get it from there.";
/// The largest file WhatsApp takes.
const LARGEST: u64 = 100 * 1024 * 1024;

/// A file chosen, pasted, dropped or recorded, before it is sent.
#[derive(Clone)]
pub struct Attached {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub kind: &'static str,
    pub mime: String,
    /// A copy Orither made, which goes when it is sent or let go.
    ours: bool,
    pub voice: Option<(u32, Vec<u8>)>,
}

/// A message's file that WhatsApp's servers no longer have, as it is known on a phone.
pub struct Lost {
    /// The message's kind, which says in which of WhatsApp's folders to look first.
    pub kind: String,
    pub size: u64,
    /// In hexadecimal.
    pub sha256: String,
    /// When the message was sent.
    pub at: i64,
}

/// What came of looking for a file on the connected phones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnPhones {
    Found,
    Nowhere,
    /// A phone does not let Orither look, and none that does has it.
    NotAllowed,
    NoPhone,
}

pub struct Files {
    cache: PathBuf,
    /// A few at a time: people's pictures, and apart from them, so that
    /// neither waits for the other, the files of messages.
    pictures: Semaphore,
    messages: Semaphore,
    /// Those being fetched, so that one shown twice is fetched once.
    fetching: Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
    attached: Mutex<HashMap<String, Attached>>,
}

/// A name for a file that holds what an id names.
fn hashed(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex()[..24].to_owned()
}

/// What kind of message a file goes as, and its type, by its name.
pub fn kind_of(path: &Path) -> (&'static str, &'static str) {
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "jpg" | "jpeg" => ("image", "image/jpeg"),
        "png" => ("image", "image/png"),
        "webp" => ("image", "image/webp"),
        "mp4" | "m4v" => ("video", "video/mp4"),
        "3gp" => ("video", "video/3gpp"),
        "ogg" | "opus" => ("audio", "audio/ogg; codecs=opus"),
        "mp3" => ("audio", "audio/mpeg"),
        "m4a" => ("audio", "audio/mp4"),
        "aac" => ("audio", "audio/aac"),
        "gif" => ("document", "image/gif"),
        "pdf" => ("document", "application/pdf"),
        "txt" => ("document", "text/plain"),
        "zip" => ("document", "application/zip"),
        "doc" => ("document", "application/msword"),
        "docx" => ("document", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
        "xls" => ("document", "application/vnd.ms-excel"),
        "xlsx" => ("document", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        "ppt" => ("document", "application/vnd.ms-powerpoint"),
        "pptx" => ("document", "application/vnd.openxmlformats-officedocument.presentationml.presentation"),
        _ => ("document", "application/octet-stream"),
    }
}

/// The end a file of this type takes.
pub fn extension_of(mime: &str) -> &'static str {
    match mime.split(';').next().unwrap_or_default().trim() {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "video/mp4" => "mp4",
        "video/3gpp" => "3gp",
        "video/quicktime" => "mov",
        "video/webm" => "webm",
        "video/x-matroska" => "mkv",
        "audio/ogg" => "ogg",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "audio/aac" => "aac",
        "audio/amr" => "amr",
        "audio/flac" => "flac",
        "audio/wav" | "audio/x-wav" => "wav",
        "application/pdf" => "pdf",
        _ => "bin",
    }
}

fn sha256(path: &Path) -> std::io::Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn here(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.len() > 0)
}

impl Files {
    pub fn new(cache: PathBuf) -> Self {
        Self {
            cache,
            pictures: Semaphore::new(4),
            messages: Semaphore::new(4),
            fetching: Mutex::default(),
            attached: Mutex::default(),
        }
    }

    /// Held while a file is fetched; whoever wants the same one waits here, then finds it.
    async fn turn(&self, path: &Path) -> tokio::sync::OwnedMutexGuard<()> {
        let lock = {
            let mut fetching = self.fetching.lock().unwrap_or_else(PoisonError::into_inner);
            fetching.retain(|_, lock| Arc::strong_count(lock) > 1);
            fetching.entry(path.to_owned()).or_default().clone()
        };
        lock.lock_owned().await
    }

    fn attach(&self, attached: Attached) -> Value {
        let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let token = hashed(&format!("{}{nanos}", attached.path.display()));
        let (seconds, waveform) = attached.voice.clone().unzip();
        let told = json!({
            "token": token, "name": attached.name, "size": attached.size, "kind": attached.kind, "mime": attached.mime,
            "seconds": seconds, "waveform": waveform.map(|bars| super::base64(&bars)),
        });
        self.attached.lock().unwrap_or_else(PoisonError::into_inner).insert(token, attached);
        told
    }

    /// Files of this computer, to send.
    pub fn attach_paths(&self, paths: &[PathBuf]) -> Result<Vec<Value>> {
        let attached = paths.iter().map(|path| {
            let meta = fs::metadata(path).with_context(|| format!("{} cannot be read", path.display()))?;
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            ensure!(meta.is_file(), "{name} is a folder. Send the files in it instead.");
            ensure!(meta.len() > 0, "{name} is empty");
            ensure!(meta.len() <= LARGEST, "{name} is too large. WhatsApp takes files up to 100 MB.");
            let (kind, mime) = kind_of(path);
            Ok(Attached { path: path.clone(), name, size: meta.len(), kind, mime: mime.into(), ours: false, voice: None })
        });
        let attached: Vec<Attached> = attached.collect::<Result<_>>()?;
        Ok(attached.into_iter().map(|attached| self.attach(attached)).collect())
    }

    /// A file that is nowhere on this computer yet: pasted, or a picture made ready to send.
    pub fn attach_bytes(&self, name: &str, bytes: &[u8]) -> Result<Value> {
        ensure!(!bytes.is_empty(), "There is nothing in it");
        ensure!(bytes.len() as u64 <= LARGEST, "WhatsApp takes files up to 100 MB");
        let name = Path::new(name).file_name().map_or_else(|| "file".into(), |name| name.to_string_lossy().into_owned());
        let (kind, mime) = kind_of(Path::new(&name));
        let path = self.write_ours(&name, bytes)?;
        Ok(self.attach(Attached { path, name, size: bytes.len() as u64, kind, mime: mime.into(), ours: true, voice: None }))
    }

    pub fn attach_voice(&self, voice: Voice) -> Result<Value> {
        let path = self.write_ours("voice.ogg", &voice.file)?;
        Ok(self.attach(Attached {
            path,
            name: "voice.ogg".into(),
            size: voice.file.len() as u64,
            kind: "voice",
            mime: "audio/ogg; codecs=opus".into(),
            ours: true,
            voice: Some((voice.seconds, voice.waveform)),
        }))
    }

    fn write_ours(&self, name: &str, bytes: &[u8]) -> Result<PathBuf> {
        let folder = self.cache.join("outgoing");
        fs::create_dir_all(&folder)?;
        let extension = Path::new(name).extension().map_or("bin".into(), |e| e.to_string_lossy().into_owned());
        let path = folder.join(format!("{}.{extension}", hashed(&blake3::hash(bytes).to_hex())));
        fs::write(&path, bytes)?;
        Ok(path)
    }

    pub fn attached(&self, token: &str) -> Result<Attached> {
        let attached = self.attached.lock().unwrap_or_else(PoisonError::into_inner).get(token).cloned();
        attached.context("That file is no longer here. Choose it again.")
    }

    /// Not to be sent after all, or sent.
    pub fn detach(&self, token: &str) {
        let attached = self.attached.lock().unwrap_or_else(PoisonError::into_inner).remove(token);
        if let Some(attached) = attached.filter(|attached| attached.ours) {
            let _ = fs::remove_file(attached.path);
        }
    }

    pub fn picture_path(&self, id: &str) -> PathBuf {
        self.cache.join("pictures").join(hashed(id))
    }

    /// Where a message's file is kept. A better copy of a picture is another file.
    pub fn path(&self, chat: &str, id: &str, media: &Value) -> PathBuf {
        let extension = media["mime"].as_str().map_or("bin", extension_of);
        let better = if media["better"] == true { "/better" } else { "" };
        self.cache.join("files").join(format!("{}.{extension}", hashed(&format!("{chat}/{id}{better}"))))
    }

    /// Keeps a file sent, or forwarded, to show it without fetching it back.
    pub fn keep(&self, from: &Path, to: &Path) {
        let kept = fs::create_dir_all(to.parent().unwrap_or(&self.cache)).and_then(|()| fs::copy(from, to));
        if let Err(err) = kept {
            tracing::debug!("keeping a file sent: {err}");
        }
    }
}

impl Client {
    pub(super) fn picture_path(&self, chat: &str) -> PathBuf {
        self.files.picture_path(chat)
    }

    /// Someone's picture, or a group's, kept for a day; none when they have none
    /// or show it to nobody.
    pub async fn picture(&self, id: &str) -> Result<Option<PathBuf>> {
        let id = self.store().resolve(id);
        let path = self.picture_path(&id);
        let fresh = |path: &Path| {
            let meta = fs::metadata(path).ok()?;
            let age = meta.modified().ok()?.elapsed().unwrap_or_default();
            (age < PICTURE_KEPT).then_some(meta.len() > 0)
        };
        let _same = self.files.turn(&path).await;
        if let Some(some) = fresh(&path) {
            return Ok(some.then_some(path));
        }
        let _turn = self.files.pictures.acquire().await?;
        let asked = async {
            let answer = self.ask(json!({ "do": "picture", "id": id })).await?;
            let Some(url) = answer["url"].as_str() else { return Ok(Vec::new()) };
            crate::features::setup::install_crypto();
            let http = reqwest::Client::builder().timeout(Duration::from_secs(30)).build()?;
            anyhow::Ok(http.get(url).send().await?.error_for_status()?.bytes().await?.to_vec())
        };
        match asked.await {
            Ok(bytes) => {
                fs::create_dir_all(path.parent().unwrap_or(&path))?;
                // Empty: none to show, asked for again tomorrow.
                fs::write(&path, &bytes)?;
                Ok((!bytes.is_empty()).then_some(path))
            }
            // Without a connection, the one from before today.
            Err(_) if here(&path) => Ok(Some(path)),
            Err(err) => Err(err),
        }
    }

    /// A message with the file it carries, and where that is, or would be, kept: under any of
    /// the ids its chat was ever kept under.
    fn carried(&self, chat: &str, id: &str) -> Result<(Line, PathBuf)> {
        let mut store = self.store();
        let chat = store.resolve(chat);
        let line = store.line(&chat, id).context("That message is gone")?;
        let media = line.media.clone().context("That message carries no file")?;
        let paths: Vec<PathBuf> = store.ids(&chat).iter().map(|chat| self.files.path(chat, id, &media)).collect();
        let path = paths.iter().find(|path| here(path)).unwrap_or(&paths[0]).clone();
        Ok((line, path))
    }

    /// Where a message's file is kept, if it is here.
    pub(super) fn kept_file(&self, chat: &str, id: &str) -> Option<PathBuf> {
        self.carried(chat, id).ok().map(|(_, path)| path).filter(|path| here(path))
    }

    /// The name a message's file is saved under.
    pub fn file_name(&self, chat: &str, id: &str) -> Option<String> {
        let line = self.store().line(chat, id)?;
        let media = line.media?;
        if let Some(name) = media["name"].as_str().filter(|name| !name.is_empty()) {
            return Some(name.to_owned());
        }
        let kind = media["kind"].as_str().unwrap_or("file");
        let extension = media["mime"].as_str().map_or("bin", extension_of);
        Some(format!("WhatsApp {kind} {}.{extension}", line.id))
    }

    /// The file a message carries, fetched the first time, with its type: from WhatsApp's
    /// servers, or from the phone once they no longer have it.
    pub async fn file(&self, chat: &str, id: &str) -> Result<(PathBuf, Option<String>)> {
        let (line, path) = self.carried(chat, id)?;
        let mime = line.media.as_ref().and_then(|media| media["mime"].as_str());
        let mime = mime.map(|mime| mime.split(';').next().unwrap_or(mime).trim().to_owned());
        if here(&path) {
            return Ok((path, mime));
        }
        let _same = self.files.turn(&path).await;
        if here(&path) {
            return Ok((path, mime));
        }
        let raw = line.raw.context("Orither did not get what fetching it needs. Open it on your phone.")?;
        let _turn = self.files.messages.acquire().await?;
        fs::create_dir_all(path.parent().unwrap_or(&path))?;
        let part = path.with_extension("part");
        let chat = self.store().resolve(chat);
        let mut order = json!({ "do": "download", "raw": raw, "path": part, "chat": chat, "id": id, "from_id": line.from_id, "mine": line.mine });
        let answer = self.ask_within(order.clone(), FETCH_WITHIN).await?;
        if answer["missing"].is_string() {
            let media = line.media.unwrap_or_default();
            let kind = if media["round"] == true { "round" } else { media["kind"].as_str().unwrap_or_default() };
            let (size, hash) = (answer["size"].as_u64().unwrap_or_default(), answer["sha256"].as_str().unwrap_or_default());
            order["do"] = json!("put_back");
            self.fetch_lost(Lost { kind: kind.into(), size, sha256: hash.into(), at: line.at }, &part, order).await?;
        }
        fs::rename(&part, &path)?;
        Ok((path, mime))
    }

    /// Fetches what WhatsApp's servers no longer have from the storage of a connected phone, or,
    /// while none lets Orither look there, has WhatsApp on the phone put it back.
    async fn fetch_lost(&self, lost: Lost, part: &Path, put_back: Value) -> Result<()> {
        let found = self.outside.search_phones(&lost, part).await;
        let advice = match found {
            OnPhones::Found | OnPhones::Nowhere => {
                let copy = part.to_owned();
                let same = found == OnPhones::Found
                    && tokio::task::spawn_blocking(move || sha256(&copy)).await?.is_ok_and(|hash| hash == lost.sha256);
                ensure!(same, Refusal::new("gone: not on the phone"));
                return Ok(());
            }
            OnPhones::NotAllowed => ALLOW,
            OnPhones::NoPhone => CONNECT,
        };
        let locked = part.with_extension("locked");
        let lately = fs::metadata(&locked).and_then(|meta| meta.modified()).is_ok_and(|at| at.elapsed().unwrap_or_default() < LOCKED);
        let mut refusal = if lately {
            Refusal::new("locked: put back less than a day ago")
        } else {
            let refusal = match self.ask_within(put_back, FETCH_WITHIN).await {
                Ok(_) => return Ok(()),
                Err(err) => err.downcast::<Refusal>()?,
            };
            if refusal.kind == "locked" {
                fs::write(&locked, b"")?;
            }
            refusal
        };
        refusal.advice = Some(advice);
        Err(refusal.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_go_as_what_they_are() {
        assert_eq!(kind_of(Path::new("a/Heron.JPG")), ("image", "image/jpeg"));
        assert_eq!(kind_of(Path::new("plan.pdf")), ("document", "application/pdf"));
        assert_eq!(kind_of(Path::new("clip.mp4")).0, "video");
        assert_eq!(kind_of(Path::new("notes")), ("document", "application/octet-stream"));
        assert_eq!(extension_of("audio/ogg; codecs=opus"), "ogg");
    }

    #[test]
    fn a_pasted_file_goes_once_it_is_let_go_and_a_chosen_one_stays() {
        let folder = std::env::temp_dir().join(format!("orither-wa-attach-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let files = Files::new(folder.join("cache"));
        let token = |told: &Value| told["token"].as_str().unwrap().to_owned();
        // A name from the page never leaves the folder.
        let pasted = files.attach_bytes("../../heron.jpg", b"a picture").unwrap();
        assert_eq!((&pasted["name"], &pasted["kind"]), (&json!("heron.jpg"), &json!("image")));
        let path = files.attached(&token(&pasted)).unwrap().path;
        assert!(path.starts_with(folder.join("cache")) && path.is_file());
        files.detach(&token(&pasted));
        assert!(!path.exists() && files.attached(&token(&pasted)).is_err());

        let chosen = folder.join("plan.pdf");
        fs::write(&chosen, b"plan").unwrap();
        let told = files.attach_paths(std::slice::from_ref(&chosen)).unwrap();
        files.detach(&token(&told[0]));
        assert!(chosen.is_file());
        let why = files.attach_paths(std::slice::from_ref(&folder)).unwrap_err().to_string();
        assert!(why.contains("is a folder"), "{why}");
        fs::remove_dir_all(folder).unwrap();
    }
}
