//! Files that the phone's share sheet sends here (feature `share`). Each comes as a stream of
//! its own, goes to Downloads, and is answered once it is whole and in its place. The files a
//! person sends together are told of in one notification, which opens their folder. No file
//! that arrives is ever opened. A web link that the person shares opens in the browser, as they
//! chose this computer for it on the phone.

use std::{
    collections::{HashMap, HashSet},
    fmt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use orither_link::{Duplex, IncomingStream, PeerId};
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{Url, async_runtime};
use tauri_plugin_opener::OpenerExt;
use tokio::{
    fs::{self, File},
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    sync::watch,
    time::{error::Elapsed, timeout},
};

use super::{
    Feature, Phone,
    notifications::{self, Own, OwnNote},
    transfer::{self, Cancelled, Place, UnderWay},
};

const CHUNK: usize = 64 * 1024;
/// How long a file may bring nothing before it is given up, as the link is gone then.
const SILENT: Duration = Duration::from_secs(30);
/// How long the next file of a lot may take to begin before the lot is told of as it is.
const NEXT_WITHIN: Duration = Duration::from_secs(10);
/// What stays free beyond a file's own size.
const SPARE: u64 = 16 * 1024 * 1024;
/// What the phone shows of a file that was not saved.
const NO_ROOM: &str = "There is not enough room on the computer";
const NOT_SAVED: &str = "The computer could not save it";
const CANCELLED: &str = "Cancelled on the computer";

/// What the phone says of a file before its bytes.
#[derive(Deserialize)]
struct Parcel {
    name: String,
    size: Option<u64>,
    /// The same for every file sent together.
    batch: String,
    index: u64,
    count: u64,
}

/// The phone stopped before the file was whole, and did not go away.
#[derive(Debug)]
struct CutShort(u64);

impl fmt::Display for CutShort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "only {} bytes came", self.0)
    }
}

impl std::error::Error for CutShort {}

/// The files sent together, as far as they have come.
struct Lot {
    way: UnderWay,
    saved: Vec<PathBuf>,
    count: u64,
    arriving: usize,
    /// Goes up as a file begins or ends, by which a wait knows that one did.
    turn: u64,
}

/// What follows a file of a lot.
enum Next {
    /// That was all: the lot, to tell of. `None` if it was told of already.
    Done(Option<Lot>),
    /// More is due. The number is what [`Lots::gave_up`] takes after the wait.
    Wait(u64),
}

/// Which lot, by the phone and its own name for it.
type Key = (String, String);

/// The lots on their way.
#[derive(Default)]
struct Lots {
    under_way: HashMap<Key, Lot>,
    /// Those the person cancelled here. Between two files the phone does not know yet, and sends the next.
    cancelled: HashSet<Key>,
}

impl Lots {
    /// Takes in that a file begins, unless its lot was cancelled here.
    fn begins(&mut self, key: &Key, count: u64, new: impl FnOnce() -> UnderWay) -> Option<UnderWay> {
        if self.cancelled.contains(key) {
            return None;
        }
        let lot = self.under_way.entry(key.clone()).or_insert_with(|| Lot { way: new(), saved: Vec::new(), count, arriving: 0, turn: 0 });
        lot.arriving += 1;
        lot.turn += 1;
        Some(lot.way.clone())
    }

    /// Takes in how a file ended. `over` says that no other follows it.
    fn ends(&mut self, key: &Key, saved: Option<PathBuf>, over: bool) -> Next {
        let Some(lot) = self.under_way.get_mut(key) else { return Next::Done(None) };
        lot.saved.extend(saved);
        lot.arriving = lot.arriving.saturating_sub(1);
        lot.turn += 1;
        if (over && lot.arriving == 0) || lot.way.is_cancelled() {
            Next::Done(self.take(key))
        } else {
            Next::Wait(lot.turn)
        }
    }

    /// The lot, if no file of it began or ended since `turn`.
    fn gave_up(&mut self, key: &Key, turn: u64) -> Option<Lot> {
        let quiet = self.under_way.get(key).is_some_and(|lot| lot.turn == turn && lot.arriving == 0);
        quiet.then(|| self.take(key)).flatten()
    }

    fn take(&mut self, key: &Key) -> Option<Lot> {
        let lot = self.under_way.remove(key)?;
        if *lot.way.cancelling().borrow() {
            self.cancelled.insert(key.clone());
        }
        Some(lot)
    }
}

/// The link in what the phone sent, which only a browser opens: any other kind can start a program.
fn web_link(body: &Value) -> Result<Url> {
    let link = Url::parse(body["url"].as_str().context("no link")?).context("an odd link")?;
    ensure!(matches!(link.scheme(), "http" | "https"), "not a web link");
    Ok(link)
}

/// How the notification counts them.
fn words(saved: usize, count: u64, phone: &str) -> String {
    match (saved as u64, count) {
        (1, 1) => format!("1 file from {phone}"),
        (saved, count) if saved >= count => format!("{saved} files from {phone}"),
        (saved, count) => format!("{saved} of {count} files from {phone}"),
    }
}

/// How much room the person has where `folder` is, when the system says.
#[cfg(target_os = "linux")]
fn free(folder: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the path ends with a zero byte, and statvfs fills `stats` whenever it returns 0.
    let stats = unsafe { (libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) == 0).then(|| stats.assume_init()) }?;
    #[allow(clippy::unnecessary_cast)]
    Some((stats.f_bavail as u64).saturating_mul(stats.f_frsize as u64))
}

#[cfg(windows)]
fn free(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::PCWSTR};
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: the path ends with a zero, and both live until the call returns.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(path.as_ptr()), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn free(_folder: &Path) -> Option<u64> {
    None
}

/// Writes what a stream brings into `to`: the whole file, and no more.
async fn receive(
    from: &mut (impl AsyncRead + Unpin),
    to: &Path,
    size: Option<u64>,
    mut advanced: impl FnMut(usize),
) -> Result<()> {
    let mut file = File::create(to).await.context("creating the file")?;
    let mut buffer = vec![0; CHUNK];
    let mut done = 0;
    loop {
        let read = timeout(SILENT, from.read(&mut buffer)).await.context("the phone stopped sending")??;
        if read == 0 {
            break;
        }
        done += read as u64;
        ensure!(size.is_none_or(|size| done <= size), "more came than the phone announced");
        file.write_all(&buffer[..read]).await?;
        advanced(read);
    }
    // A full disk can show only here.
    file.flush().await?;
    ensure!(size.is_none_or(|size| done == size), CutShort(done));
    Ok(())
}

/// Saves one file in `folder`, over no other, and says where it is. A file that does not arrive
/// whole leaves nothing.
async fn save(
    folder: &Path,
    parcel: &Parcel,
    way: &UnderWay,
    from: &mut (impl AsyncRead + Unpin),
    advanced: impl FnMut(usize),
) -> Result<PathBuf> {
    fs::create_dir_all(folder).await.context("making the folder")?;
    if let Some(size) = parcel.size {
        ensure!(free(folder).is_none_or(|free| free >= size.saturating_add(SPARE)), NO_ROOM);
    }
    let place = Place::new(folder, &transfer::file_name(&parcel.name));
    way.unless_cancelled(receive(from, place.partial(), parcel.size, advanced)).await?;
    place.keep().await
}

/// What the phone is told went wrong. The log has the rest.
fn told_of(err: &anyhow::Error) -> &'static str {
    let full = err.chain().any(|cause| {
        cause.downcast_ref::<std::io::Error>().is_some_and(|io| io.kind() == std::io::ErrorKind::StorageFull)
    });
    if full || err.to_string() == NO_ROOM { NO_ROOM } else { NOT_SAVED }
}

/// Whether the person cancelled on the phone, which ends the stream and not the connection. It
/// sends nothing more of the lot then.
fn is_cancelled_there(err: &anyhow::Error) -> bool {
    err.is::<CutShort>() || transfer::is_broken_off(err)
}

/// Whether the phone went away in the middle of a file. Only then can it not say so itself.
fn is_gone(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        let lost = |io: &std::io::Error| io.kind() == std::io::ErrorKind::NotConnected;
        cause.is::<Elapsed>() || cause.downcast_ref().is_some_and(lost)
    })
}

fn name_of(phone: &Phone, peer: PeerId) -> String {
    let from = phone.peers().into_iter().find(|status| status.peer.id == peer);
    from.map_or_else(|| "your phone".into(), |status| status.peer.device.name)
}

/// Tells the person of a lot, in Orither's window and in a notification, unless nothing of it
/// arrived: the phone says so itself then.
fn tell(phone: &Phone, notes: &Own, peer: PeerId, batch: &str, lot: Lot) {
    if lot.saved.is_empty() {
        return;
    }
    transfer::tell_saved(phone, "Downloads", lot.saved.clone());
    let text = match &lot.saved[..] {
        [only] => only.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        _ => "Saved in Downloads".into(),
    };
    notes.show(OwnNote {
        key: format!("files/{batch}"),
        app: notifications::FILES.into(),
        label: "Orither".into(),
        title: words(lot.saved.len(), lot.count, &name_of(phone, peer)),
        text,
        icon: notifications::orither_icon(&phone.app),
        // A click shows these in their folder.
        conversation: serde_json::to_string(&lot.saved).ok(),
    });
}

/// Tells the person of a file whose phone went away in the middle of it.
fn tell_lost(phone: &Phone, notes: &Own, peer: PeerId, parcel: &Parcel) {
    notes.show(OwnNote {
        key: format!("files/{}/lost", parcel.batch),
        app: notifications::opens("home"),
        label: "Orither".into(),
        title: format!("{} did not arrive", transfer::file_name(&parcel.name)),
        text: format!("The connection to {} broke off. Send it again once it is back.", name_of(phone, peer)),
        icon: notifications::orither_icon(&phone.app),
        conversation: None,
    });
}

pub struct Share {
    phone: Phone,
    notes: Own,
    lots: Arc<Mutex<Lots>>,
}

fn locked(lots: &Mutex<Lots>) -> MutexGuard<'_, Lots> {
    lots.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Share {
    pub fn new(phone: Phone, notes: Own) -> Arc<dyn Feature> {
        Arc::new(Self { phone, notes, lots: Arc::default() })
    }

    /// Takes in how a file of a lot ended, and tells of the lot once nothing more is coming.
    fn ended(&self, peer: PeerId, key: Key, saved: Option<PathBuf>, over: bool, mut cancelling: watch::Receiver<bool>) {
        let next = locked(&self.lots).ends(&key, saved, over);
        match next {
            Next::Done(None) => {}
            Next::Done(Some(lot)) => tell(&self.phone, &self.notes, peer, &key.1, lot),
            Next::Wait(turn) => {
                let (phone, notes, lots) = (self.phone.clone(), self.notes.clone(), self.lots.clone());
                async_runtime::spawn(async move {
                    // It can be cancelled between two files as well.
                    let _ = timeout(NEXT_WITHIN, cancelling.wait_for(|cancelled| *cancelled)).await;
                    let given_up = locked(&lots).gave_up(&key, turn);
                    if let Some(lot) = given_up {
                        tell(&phone, &notes, peer, &key.1, lot);
                    }
                });
            }
        }
    }
}

#[async_trait::async_trait]
impl Feature for Share {
    fn id(&self) -> &'static str {
        "share"
    }

    async fn answer(&self, _peer: &PeerId, method: &str, body: &Value) -> Option<Result<Value>> {
        match method {
            "link" => Some(web_link(body).and_then(|link| {
                self.phone.app.opener().open_url(link, None::<&str>)?;
                Ok(json!({ "opened": true }))
            })),
            _ => None,
        }
    }

    async fn stream(&self, incoming: IncomingStream) -> Result<()> {
        ensure!(incoming.method == "file", "share takes no stream {}", incoming.method);
        let IncomingStream { peer, body, stream: Duplex { mut send, mut recv }, .. } = incoming;
        let parcel: Parcel = serde_json::from_value(body).context("an odd file from the phone")?;
        let key = (peer.to_string(), parcel.batch.clone());
        let way = locked(&self.lots).begins(&key, parcel.count, || UnderWay::new(&self.phone, parcel.count));
        let outcome = match &way {
            None => Err(Cancelled.into()),
            Some(way) => {
                async {
                    let folder = transfer::downloads(&self.phone.app)?;
                    let name = transfer::file_name(&parcel.name);
                    let mut progress = way.file(&name, parcel.index, parcel.size);
                    save(&folder, &parcel, way, &mut recv, |read| progress.advance(read)).await
                }
                .await
            }
        };
        let mut over = parcel.index + 1 >= parcel.count;
        let answer = match &outcome {
            Ok(saved) => {
                way.iter().for_each(UnderWay::arrived);
                json!({ "saved": saved.file_name().unwrap_or_default().to_string_lossy() })
            }
            Err(err) if err.is::<Cancelled>() => json!({ "error": CANCELLED, "cancelled": true }),
            Err(err) => {
                tracing::warn!("saving a file from the phone: {err:#}");
                if is_gone(err) {
                    over = true;
                    tell_lost(&self.phone, &self.notes, peer, &parcel);
                } else if is_cancelled_there(err) {
                    way.iter().for_each(UnderWay::cancelled_there);
                }
                json!({ "error": told_of(err) })
            }
        };
        let answered = async {
            send.write_all(answer.to_string().as_bytes()).await?;
            send.finish()?;
            anyhow::Ok(())
        }
        .await;
        if let Some(way) = way {
            self.ended(peer, key, outcome.ok(), over, way.cancelling());
        }
        answered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("orither-share-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn parcel(name: &str, size: Option<u64>) -> Parcel {
        Parcel { name: name.into(), size, batch: "lot".into(), index: 0, count: 1 }
    }

    fn entries(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn only_a_web_link_opens() {
        assert_eq!(web_link(&json!({ "url": "https://example.org/a?b=c#d" })).unwrap().as_str(), "https://example.org/a?b=c#d");
        for odd in ["file:///etc/passwd", "javascript:alert(1)", "steam://run/1", "example.org", "-help", ""] {
            assert!(web_link(&json!({ "url": odd })).is_err(), "{odd}");
        }
        assert!(web_link(&json!({})).is_err());
    }

    #[tokio::test]
    async fn a_whole_file_is_saved_under_a_clean_name_and_over_no_other() {
        let folder = folder("whole");
        std::fs::write(folder.join("photo.jpg"), "the person's own").unwrap();
        let mut heard = 0;
        let parcel = parcel("../../photo.jpg", Some(5));
        let saved = save(&folder, &parcel, &UnderWay::unseen(1), &mut &b"hello"[..], |read| heard += read).await.unwrap();
        assert_eq!(saved, folder.join("photo (1).jpg"));
        assert_eq!(heard, 5);
        assert_eq!(std::fs::read_to_string(&saved).unwrap(), "hello");
        assert_eq!(std::fs::read_to_string(folder.join("photo.jpg")).unwrap(), "the person's own");
        assert_eq!(entries(&folder), ["photo (1).jpg", "photo.jpg"]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn a_file_that_is_not_all_there_leaves_nothing() {
        let folder = folder("cut");
        for (size, sent) in [(9, &b"hello"[..]), (2, &b"hello"[..])] {
            let err = save(&folder, &parcel("a.txt", Some(size)), &UnderWay::unseen(1), &mut &sent[..], |_| {}).await.unwrap_err();
            assert_eq!(told_of(&err), NOT_SAVED, "{err:#}");
            assert_eq!(entries(&folder), [""; 0]);
        }
        // A length the phone does not know cannot be checked.
        let saved = save(&folder, &parcel("a.txt", None), &UnderWay::unseen(1), &mut &b"hello"[..], |_| {}).await.unwrap();
        assert_eq!(saved, folder.join("a.txt"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Brings a few bytes, and then ends in its own way.
    struct Breaks(&'static [u8], Option<std::io::ErrorKind>);

    impl AsyncRead for Breaks {
        fn poll_read(
            mut self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
            to: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            if self.0.is_empty() {
                return self.1.map_or(std::task::Poll::Pending, |kind| std::task::Poll::Ready(Err(kind.into())));
            }
            to.put_slice(std::mem::take(&mut self.0));
            std::task::Poll::Ready(Ok(()))
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_phone_that_went_away_is_told_from_a_file_cancelled_there() {
        use std::io::ErrorKind::{ConnectionReset, NotConnected};
        let folder = folder("gone");
        for (ends, gone) in [(None, true), (Some(NotConnected), true), (Some(ConnectionReset), false)] {
            let mut from = Breaks(b"hello", ends);
            let err = save(&folder, &parcel("a.txt", Some(9)), &UnderWay::unseen(1), &mut from, |_| {}).await.unwrap_err();
            assert_eq!((is_gone(&err), is_cancelled_there(&err)), (gone, !gone), "{err:#}");
            assert_eq!(entries(&folder), [""; 0]);
        }
        // Cancelled just after a whole piece, it only ends too early.
        let err = save(&folder, &parcel("a.txt", Some(9)), &UnderWay::unseen(1), &mut &b"hello"[..], |_| {}).await.unwrap_err();
        assert!(is_cancelled_there(&err) && !is_gone(&err), "{err:#}");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(any(target_os = "linux", windows))]
    #[tokio::test]
    async fn a_file_with_no_room_for_it_is_refused_before_its_first_byte() {
        let folder = folder("room");
        let mut bytes = &b"hello"[..];
        let err = save(&folder, &parcel("big.iso", Some(u64::MAX / 2)), &UnderWay::unseen(1), &mut bytes, |_| {}).await.unwrap_err();
        assert_eq!(told_of(&err), NO_ROOM, "{err:#}");
        assert_eq!(bytes, b"hello", "it read the file it had no room for");
        assert_eq!(entries(&folder), [""; 0]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_lot_is_told_of_once_nothing_more_is_coming() {
        let mut lots = Lots::default();
        let key = ("phone".to_owned(), "lot".to_owned());
        let ended = Arc::new(Mutex::new(Vec::new()));
        let way = || {
            let ended = ended.clone();
            UnderWay::told_to(3, Box::new(move |method, body| ended.lock().unwrap().push((method.to_owned(), body))))
        };
        lots.begins(&key, 3, way).unwrap().arrived();
        let Next::Wait(first) = lots.ends(&key, Some("1".into()), false) else { panic!("two are still due") };
        lots.begins(&key, 3, way).unwrap();
        assert!(lots.gave_up(&key, first).is_none(), "the next one had begun");
        let Next::Wait(second) = lots.ends(&key, None, false) else { panic!("one is still due") };
        // The phone goes silent: what came is what there is.
        let lot = lots.gave_up(&key, second).unwrap();
        assert_eq!((lot.saved.len(), lot.count), (1, 3));
        assert!(lots.gave_up(&key, second).is_none(), "told of twice");
        assert!(ended.lock().unwrap().is_empty(), "the window forgot a lot that was still under way");
        drop(lot);
        let body = json!({ "cancelled": null, "name": "", "arrived": 1, "count": 3 });
        let (method, mut said) = ended.lock().unwrap().remove(0);
        said.as_object_mut().unwrap().remove("id");
        assert_eq!((method.as_str(), said), ("ended", body));

        lots.begins(&key, 1, || UnderWay::unseen(1)).unwrap();
        assert!(matches!(lots.ends(&key, Some("2".into()), true), Next::Done(Some(lot)) if lot.saved.len() == 1));
        assert!(lots.under_way.is_empty() && lots.cancelled.is_empty());
    }

    #[test]
    fn a_lot_cancelled_here_takes_no_file_more_and_one_cancelled_there_ends_at_once() {
        let mut lots = Lots::default();
        let key = |batch: &str| ("phone".to_owned(), batch.to_owned());
        let begin = |lots: &mut Lots, batch| lots.begins(&key(batch), 3, || UnderWay::unseen(3));

        // Between two files, when nothing of it is arriving.
        let way = begin(&mut lots, "here").unwrap();
        let Next::Wait(turn) = lots.ends(&key("here"), Some("1".into()), false) else { panic!("two are still due") };
        assert!(transfer::cancel(way.id()));
        assert_eq!(lots.gave_up(&key("here"), turn).unwrap().saved.len(), 1);
        assert!(begin(&mut lots, "here").is_none(), "it took the next file of a cancelled lot");
        assert!(matches!(lots.ends(&key("here"), None, true), Next::Done(None)), "told of twice");

        let way = begin(&mut lots, "there").unwrap();
        way.cancelled_there();
        assert!(matches!(lots.ends(&key("there"), None, false), Next::Done(Some(_))));
        assert!(begin(&mut lots, "another").is_some());
    }

    #[tokio::test]
    async fn a_file_cancelled_here_leaves_nothing_even_at_its_last_byte() {
        let folder = folder("cancelled");
        let way = UnderWay::unseen(1);
        // Its bytes stop coming after the first few, and the person cancels as they do.
        let mut from = Breaks(b"hello", None);
        let id = way.id();
        let err = save(&folder, &parcel("a.txt", Some(9)), &way, &mut from, |_| assert!(transfer::cancel(id))).await.unwrap_err();
        assert!(err.is::<Cancelled>(), "{err:#}");
        assert_eq!(entries(&folder), [""; 0]);

        // As the last byte comes in it goes one way or the other, and what is said of it is so.
        let way = UnderWay::unseen(1);
        let id = way.id();
        let whole = save(&folder, &parcel("a.txt", Some(5)), &way, &mut &b"hello"[..], |_| assert!(transfer::cancel(id))).await;
        match whole {
            Ok(saved) => assert_eq!((saved, entries(&folder)), (folder.join("a.txt"), vec!["a.txt".to_owned()])),
            Err(err) => assert_eq!((err.is::<Cancelled>(), entries(&folder)), (true, Vec::new())),
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_notification_counts_what_arrived() {
        assert_eq!(words(1, 1, "Pixel 8"), "1 file from Pixel 8");
        assert_eq!(words(3, 3, "Pixel 8"), "3 files from Pixel 8");
        assert_eq!(words(2, 3, "Pixel 8"), "2 of 3 files from Pixel 8");
        assert_eq!(words(1, 3, "Pixel 8"), "1 of 3 files from Pixel 8");
    }
}
