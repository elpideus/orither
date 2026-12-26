//! Files of the phone that lie in Orither's cache because other programs on this computer read them:
//! what was opened, copied or dragged. Each came into a folder of its own, and stays for a while: a chat
//! may read a file only when it sends, and an editor when it saves.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tauri::async_runtime;

use super::transfer;

/// How long they are kept, and how much of them.
const KEPT_FOR: Duration = Duration::from_secs(24 * 60 * 60);
pub const KEPT: u64 = 2 << 30;
/// How closely a file system may tell when a file was changed.
const AS_GOOD_AS: Duration = Duration::from_secs(1);

/// A new folder in `root`, named after this moment. What is too old there, or too much, goes first.
pub async fn folder(root: PathBuf) -> anyhow::Result<PathBuf> {
    let made = async_runtime::spawn_blocking(move || {
        clear(&root);
        fs::create_dir_all(&root)?;
        let mut moment = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        loop {
            let folder = root.join(moment.to_string());
            match fs::create_dir(&folder) {
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => moment += 1,
                made => return made.map(|()| folder),
            }
        }
    });
    Ok(made.await??)
}

/// Dates a file that came into a [`folder`] back to that one's moment, by which one can tell later
/// whether somebody here changed it.
pub fn came(file: &Path) {
    let dated = || fs::File::options().append(true).open(file)?.set_modified(file.parent().and_then(moment).ok_or(io::ErrorKind::InvalidInput)?);
    if let Err(err) = dated() {
        tracing::warn!("a file from the phone stays in the cache for good: {err}");
    }
}

fn moment(folder: &Path) -> Option<SystemTime> {
    Some(UNIX_EPOCH + Duration::from_millis(folder.file_name()?.to_str()?.parse().ok()?))
}

/// Clears away what [`folder`] made in `root`, once it is old or too much. What somebody here changed
/// stays, as it is nowhere else, and so does a file that an editor still marks as open with another
/// one beside it.
pub fn clear(root: &Path) {
    let folders = root.read_dir().into_iter().flatten().flatten().map(|entry| entry.path());
    let keep: Vec<_> = folders.filter(|folder| touched(folder) || transfer::arrives_in(folder)).collect();
    sweep(root, &keep, SystemTime::now(), KEPT);
}

fn touched(folder: &Path) -> bool {
    let Some(moment) = moment(folder) else { return true };
    folder.read_dir().into_iter().flatten().flatten().any(|file| {
        let changed = file.metadata().and_then(|file| file.modified());
        let apart = changed.map(|changed| changed.duration_since(moment).unwrap_or_else(|before| before.duration()));
        // One that never came whole is of no use to anybody.
        !apart.is_ok_and(|apart| apart < AS_GOOD_AS) && !transfer::is_part(&file.path())
    })
}

/// Clears away what is old, and then the oldest until no more than `most` bytes are left, but nothing of `keep`.
pub fn sweep(root: &Path, keep: &[PathBuf], now: SystemTime, most: u64) {
    let Ok(folders) = root.read_dir() else { return };
    let mut kept = Vec::new();
    for folder in folders.flatten().map(|entry| entry.path()).filter(|folder| !keep.contains(folder)) {
        let files = folder.read_dir().into_iter().flatten().flatten().filter_map(|file| file.metadata().ok());
        let (size, used) = files.fold((0, None), |(size, used), file| (size + file.len(), used.max(file.modified().ok())));
        // A file may be about to come into an empty one.
        let used = used.or_else(|| folder.metadata().ok()?.modified().ok());
        kept.push((used, size, folder));
    }
    kept.sort();
    let mut left: u64 = kept.iter().map(|(_, size, _)| size).sum();
    for (used, size, folder) in kept {
        let old = used.is_some_and(|used| now.duration_since(used).is_ok_and(|age| age > KEPT_FOR));
        if (old || left > most) && fs::remove_dir_all(&folder).is_ok() {
            left -= size;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(3600);

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("orither-kept-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        root
    }

    fn left(root: &Path) -> Vec<String> {
        let mut names: Vec<_> = root.read_dir().unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn what_was_dragged_stays_for_a_day_and_not_without_end() {
        let (root, now) = (root("dragged"), SystemTime::now());
        let put = |name: &str, hours: u32| {
            fs::create_dir_all(root.join(name)).unwrap();
            let file = root.join(name).join("a.jpg");
            fs::write(&file, [0; 10]).unwrap();
            fs::File::options().append(true).open(file).unwrap().set_modified(now - hours * HOUR).unwrap();
        };
        for (name, hours) in [("a", 1), ("b", 2), ("c", 3), ("old", 30), ("used", 40)] {
            put(name, hours);
        }
        fs::create_dir(root.join("empty")).unwrap();
        sweep(&root, &[root.join("used")], now, 100);
        assert_eq!(left(&root), ["a", "b", "c", "empty", "used"]);
        sweep(&root, &[root.join("used")], now, 20);
        assert_eq!(left(&root), ["a", "b", "empty", "used"]);
        put("used", 0);
        sweep(&root, &[], now, 20);
        assert_eq!(left(&root), ["a", "empty", "used"], "used again just now");
        sweep(&root.join("none"), &[], now, 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn what_was_opened_goes_after_a_day_unless_somebody_changed_it() {
        let root = root("opened");
        let new = folder(root.clone()).await.unwrap();
        fs::write(new.join("new.pdf"), "new").unwrap();
        came(&new.join("new.pdf"));
        assert_ne!(new, folder(root.clone()).await.unwrap(), "each has its own");

        let yesterday = moment(&new).unwrap() - 25 * HOUR;
        let since = yesterday.duration_since(UNIX_EPOCH).unwrap().as_millis();
        let put = |after: u128, name: &str| {
            let folder = root.join((since + after).to_string());
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(name), "from the phone").unwrap();
            came(&folder.join(name));
            folder
        };
        put(0, "read.pdf");
        // Orither ended while this one came.
        let part = put(1, "film.mp4.7.part").join("film.mp4.7.part");
        fs::File::options().append(true).open(part).unwrap().set_modified(yesterday + HOUR / 2).unwrap();
        let changed = put(2, "changed.odt");
        fs::write(changed.join("changed.odt"), "by hand").unwrap();
        let open = put(3, "open.odt");
        fs::write(open.join(".~lock.open.odt#"), "").unwrap();
        clear(&root);
        let full = left(&root).into_iter().map(|name| root.join(name)).filter(|folder| folder.read_dir().unwrap().next().is_some());
        assert_eq!(full.collect::<Vec<_>>(), [changed, open, new]);
        fs::remove_dir_all(root).unwrap();
    }
}
