//! Photos and files that are dragged out of the window. Other programs take files that lie on this
//! computer, so they are fetched into Orither's cache while the person drags, and the system takes the
//! drag over once they are here (`crate::drag`). They stay there for a while: a chat may read them
//! only when it sends, and the same ones are at hand when they are dragged again.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::SystemTime,
};

use anyhow::{Context, Result, ensure};
use async_trait::async_trait;
use orither_link::Session;
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{Manager, async_runtime};
use tokio::sync::watch;

use super::{
    Feature, Phone,
    kept::{KEPT, sweep},
    transfer::{Place, Source, UnderWay, cancel, fetch, file_name},
};

#[derive(Deserialize)]
struct Wanted {
    #[serde(flatten)]
    source: Source,
    /// When it was last changed, which tells it from what it was before.
    date: i64,
}

/// Files on their way from the phone. Let go of too early they still come, for the next time.
struct Coming {
    /// As [`cancel`] knows them.
    way: u64,
    /// The folders they will be in, which tell them from others.
    folders: Vec<PathBuf>,
    /// Turns true once they are here, and closes if they never are.
    here: watch::Receiver<bool>,
}

#[derive(Default)]
struct Held {
    /// What the last drag took hold of, as [`cancel`] knows it.
    way: Option<u64>,
    /// What can be dragged out now.
    ready: Vec<PathBuf>,
    coming: Vec<Coming>,
}

impl Held {
    /// Takes hold of files that are on their way already, if they are. Asked for once more they would begin anew.
    fn joins(&mut self, folders: &[PathBuf]) -> Option<watch::Receiver<bool>> {
        let coming = self.coming.iter().find(|coming| coming.folders == folders)?;
        (self.way, self.ready) = (Some(coming.way), Vec::new());
        Some(coming.here.clone())
    }

    /// `way` is over, with these files or with none.
    fn over(&mut self, way: u64, ready: Option<Vec<PathBuf>>) {
        self.coming.retain(|coming| coming.way != way);
        // Another drag may have begun meanwhile.
        if let Some(ready) = ready.filter(|_| self.way == Some(way)) {
            self.ready = ready;
        }
    }
}

type Shared = Arc<Mutex<Held>>;

fn lock(held: &Shared) -> std::sync::MutexGuard<'_, Held> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Drag {
    phone: Phone,
    held: Shared,
}

impl Drag {
    pub fn new(phone: Phone) -> Arc<dyn Feature> {
        let drag = Self { phone, held: Shared::default() };
        if let Ok(root) = drag.root() {
            std::thread::spawn(move || sweep(&root, &[], SystemTime::now(), KEPT));
        }
        Arc::new(drag)
    }

    fn root(&self) -> Result<PathBuf> {
        Ok(self.phone.app.path().app_cache_dir()?.join("dragged"))
    }

    /// Fetches what is dragged now, except for what is here from before. The page hears how far it is.
    async fn fetch(&self, peer: Option<&str>, files: Vec<Wanted>) -> Result<Value> {
        let session = self.phone.session_for(peer)?;
        let (root, peer) = (self.root()?, session.peer().to_string());
        let folders: Vec<_> = files.iter().map(|file| root.join(key(&peer, file))).collect();
        let joined = lock(&self.held).joins(&folders);
        if let Some(mut here) = joined {
            here.wait_for(|here| *here).await.context("they did not come")?;
            return Ok(json!(files.len()));
        }
        let (phone, held) = (self.phone.clone(), self.held.clone());
        let tell = move |method: &str, body: Value| {
            // What the drag before took hold of may still be coming too.
            if lock(&held).way == body["id"].as_u64() {
                phone.tell_ui("drag", method, body);
            }
        };
        let way = UnderWay::told_to(files.len() as u64, Box::new(tell));
        let (arrived, here) = watch::channel(false);
        let keep = {
            let mut held = lock(&self.held);
            (held.way, held.ready) = (Some(way.id()), Vec::new());
            held.coming.push(Coming { way: way.id(), folders: folders.clone(), here });
            held.coming.iter().flat_map(|coming| coming.folders.clone()).collect::<Vec<_>>()
        };
        let brought = Self::bring(&session, &files, &folders, &way, (root, keep)).await;
        let (ready, outcome) = match brought {
            Ok(ready) => (Some(ready), Ok(json!(files.len()))),
            Err(err) => (None, Err(err)),
        };
        lock(&self.held).over(way.id(), ready);
        arrived.send_replace(outcome.is_ok());
        outcome
    }

    /// Fetches each into its folder, and makes room for them first: nothing in `keep` goes.
    async fn bring(session: &Session, files: &[Wanted], folders: &[PathBuf], way: &UnderWay, (root, keep): (PathBuf, Vec<PathBuf>)) -> Result<Vec<PathBuf>> {
        async_runtime::spawn_blocking(move || sweep(&root, &keep, SystemTime::now(), KEPT)).await?;
        let mut ready = Vec::with_capacity(files.len());
        for (index, (Wanted { source, .. }, folder)) in files.iter().zip(folders).enumerate() {
            let name = file_name(&source.name);
            let place = folder.join(&name);
            if is_kept(&place, source.size) {
                way.arrived();
                ready.push(place);
                continue;
            }
            tokio::fs::create_dir_all(folder).await?;
            ready.push(fetch(session, source, Place::replacing(folder, &name), way, index as u64).await?);
        }
        Ok(ready)
    }

    /// Hands them to the system while the button is still held, and says whether something took them.
    async fn out(&self) -> Result<bool> {
        let ready = lock(&self.held).ready.clone();
        ensure!(!ready.is_empty(), "nothing is ready to be dragged");
        let window = self.phone.app.get_webview_window("main").context("there is no window")?;
        crate::drag::out(&window, ready).await
    }
}

#[async_trait]
impl Feature for Drag {
    fn id(&self) -> &'static str {
        "drag"
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        Some(match method {
            "fetch" => self.fetch(body["peer"].as_str(), serde_json::from_value(body["files"].clone()).ok()?).await,
            "out" => self.out().await.map(|taken| json!(taken)),
            // The person let go of them inside the window, or pressed Escape, or it takes too long.
            "stop" => {
                if let Some(window) = self.phone.app.get_webview_window("main") {
                    crate::drag::stop(&window);
                }
                let way = lock(&self.held).way;
                Ok(json!(way.is_some_and(cancel)))
            }
            _ => return None,
        })
    }
}

/// The folder one is kept in, which is its own, as two of them may have one name.
fn key(peer: &str, Wanted { source, date }: &Wanted) -> String {
    let what = json!([peer, source.feature, source.method, source.body, source.size, date]).to_string();
    blake3::hash(what.as_bytes()).to_hex()[..24].to_owned()
}

/// Whether it is here from before. It stays a while longer then.
fn is_kept(place: &Path, size: Option<u64>) -> bool {
    let known = place.metadata().is_ok_and(|kept| size.is_none_or(|size| size == kept.len()));
    if known && let Ok(file) = std::fs::File::options().append(true).open(place) {
        let _ = file.set_modified(SystemTime::now());
    }
    known
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn one_that_is_here_from_before_is_used_again() {
        let file = std::env::temp_dir().join(format!("orither-dragged-{}", std::process::id()));
        std::fs::write(&file, [0; 10]).unwrap();
        let yesterday = SystemTime::now() - Duration::from_secs(24 * 3600);
        std::fs::File::options().append(true).open(&file).unwrap().set_modified(yesterday).unwrap();
        assert!(is_kept(&file, Some(10)) && !is_kept(&file, Some(11)));
        assert!(file.metadata().unwrap().modified().unwrap() > yesterday, "it stays from now on");
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn dragged_again_while_they_come_they_do_not_begin_anew() {
        let folders = |name: &str| vec![PathBuf::from(name)];
        let mut held = Held::default();
        let mut comes = |way, name| {
            let (_, here) = watch::channel(false);
            held.way = Some(way);
            held.coming.push(Coming { way, folders: folders(name), here });
        };
        comes(1, "film");
        comes(2, "photo");
        held.over(2, Some(folders("photo/a.jpg")));
        assert_eq!(held.ready, folders("photo/a.jpg"));

        assert!(held.joins(&folders("photo")).is_none(), "it is here");
        assert!(held.joins(&folders("film")).is_some());
        assert!(held.ready.is_empty(), "the photo is not what is dragged now");
        held.over(1, Some(folders("film/b.mp4")));
        assert_eq!(held.ready, folders("film/b.mp4"));
        assert!(held.joins(&folders("film")).is_none());
    }

    #[test]
    fn each_file_has_a_folder_of_its_own_as_long_as_it_is_the_same() {
        let wanted = |path: &str, date: i64| -> Wanted { serde_json::from_value(json!({ "feature": "files", "method": "read", "body": { "path": path }, "name": "a.jpg", "size": 3, "date": date })).unwrap() };
        assert_eq!(key("one", &wanted("/a", 1)), key("one", &wanted("/a", 1)));
        for other in [key("two", &wanted("/a", 1)), key("one", &wanted("/b", 1)), key("one", &wanted("/a", 2))] {
            assert_ne!(other, key("one", &wanted("/a", 1)));
        }
    }
}
