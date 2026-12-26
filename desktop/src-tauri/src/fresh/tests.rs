use std::{cell::Cell, collections::BTreeSet, sync::atomic::Ordering};

use super::*;
use crate::features::whatsapp::native::helper::StandIn;

/// A made-up home, with all that 0.6.5 could leave in it, and what is not Orither's beside each of that.
struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const OTHERS: [&str; 14] = [
    "data/dev.orither.desktop/mine.txt",
    "data/dev.orither.desktop/identity.key.bak",
    "data/dev.other/identity.key",
    "data/dev.other/whatsapp-client/whatsapp.db",
    "data/applications/firefox.desktop",
    "data/applications/orither-notes.desktop",
    "data/applications/orither-com.example.written.desktop",
    "config/dev.orither.desktop/mine.json",
    "config/dev.orither.desktop/autostart-set.json",
    "config/autostart/Orither.desktop",
    "config/other/whatsapp-client.json",
    "cache/dev.orither.desktop/opened/Letter.odt",
    "cache/other/media/song.mp3",
    "Downloads/Orither/photo.jpg",
];

impl Home {
    fn new(name: &str) -> Self {
        let home = Self(std::env::temp_dir().join(format!("orither-fresh-{name}-{}", std::process::id())));
        let _ = fs::remove_dir_all(&home.0);
        home
    }

    fn at(&self, path: &str) -> PathBuf {
        self.0.join(path)
    }

    fn put(&self, path: &str, what: &str) {
        let path = self.at(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, what).unwrap();
    }

    fn folders(&self) -> Folders {
        let data = self.at("data/dev.orither.desktop");
        Folders {
            local: data.clone(),
            data,
            settings: self.at("config/dev.orither.desktop"),
            cache: self.at("cache/dev.orither.desktop"),
            menu: Some(self.at("data/applications")),
        }
    }

    /// As an older version left it.
    fn old(name: &str) -> Self {
        let home = Self::new(name);
        for (path, _) in home.folders().goes() {
            let path = path.strip_prefix(&home.0).unwrap().to_str().unwrap().to_owned();
            let file = Path::new(&path).extension().is_some() || path.ends_with("/port");
            home.put(&if file { path } else { format!("{path}/in/it") }, "old");
        }
        home.put("data/dev.orither.desktop/whatsapp-client/whatsapp.db", "old");
        home.put(
            "data/applications/orither-com.example.clock.desktop",
            "[Desktop Entry]\nType=Application\nName=Clock\nComment=On your phone, through Orither\n\
             Exec=\"/home/a b/Orither.AppImage\" --open-app com.example.clock\nIcon=/x.png\n",
        );
        for other in OTHERS {
            home.put(other, "mine");
        }
        // Named like one of Orither's, and by a person who had a look at one.
        home.put("data/applications/orither-com.example.written.desktop", "[Desktop Entry]\nComment=On your phone, through Orither\nExec=mine\n");
        home
    }

    /// Every file, by its path from here.
    fn files(&self) -> BTreeSet<String> {
        fn look(folder: &Path, home: &Path, files: &mut BTreeSet<String>) {
            for entry in fs::read_dir(folder).unwrap().flatten() {
                if entry.file_type().unwrap().is_dir() {
                    look(&entry.path(), home, files);
                } else {
                    files.insert(entry.path().strip_prefix(home).unwrap().to_str().unwrap().replace('\\', "/"));
                }
            }
        }
        let mut files = BTreeSet::new();
        look(&self.0, &self.0, &mut files);
        files
    }

    fn start(&self) -> Result<Began> {
        afresh(&self.folders(), |_| Account::Listed, || Ok(()), Duration::ZERO)
    }

    /// The start that follows, whatever was here, finds a clean start done: only what is not Orither's, and the two marks.
    fn is_fresh(&self) {
        let mut left: BTreeSet<_> = OTHERS.map(str::to_owned).into();
        left.extend([MARK, NOTE].map(|name| format!("data/dev.orither.desktop/{name}")));
        assert_eq!(self.files(), left);
    }
}

#[test]
fn all_that_an_older_version_kept_goes_and_nothing_beside_it() {
    let home = Home::old("all");
    let began = home.start().unwrap();
    assert_eq!(began, Began { afresh: true, account: Some(Account::Listed), left: Vec::new() });
    home.is_fresh();
    assert_eq!(fs::read_to_string(home.at("cache/dev.orither.desktop/opened/Letter.odt")).unwrap(), "mine");
}

#[test]
fn it_happens_once_and_never_on_a_new_computer() {
    let home = Home::new("once");
    assert_eq!(home.start().unwrap(), Began::default());
    assert_eq!(home.files(), BTreeSet::from([format!("data/dev.orither.desktop/{MARK}")]));

    // From here on it is this version's, or a later one's.
    let home = Home::old("twice");
    home.start().unwrap();
    for (path, _) in home.folders().goes() {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "new").unwrap();
    }
    let before = home.files();
    assert_eq!(home.start().unwrap(), Began::default());
    assert_eq!(home.files(), before);
    // Whatever is in the mark, as a later version may write more.
    fs::write(home.folders().data.join(MARK), "").unwrap();
    assert_eq!(home.start().unwrap(), Began::default());
    assert_eq!(home.files(), before);
}

#[test]
fn a_start_after_one_that_ended_in_the_middle_begins_again() {
    let removals = Home::old("count").folders().goes().len();
    for ended_after in 0..=removals {
        let home = Home::old("middle");
        let folders = home.folders();
        write(&folders.data.join(NOTE), br#"{"account":null}"#).unwrap();
        for (path, _) in folders.goes().into_iter().take(ended_after) {
            remove(&path, Instant::now()).unwrap();
        }
        assert!(home.start().unwrap().afresh, "after {ended_after}");
        home.is_fresh();
    }
}

#[test]
fn what_became_of_the_account_is_asked_once() {
    let home = Home::old("asked");
    write(&home.folders().data.join(NOTE), br#"{"account":"signed-out"}"#).unwrap();
    let asked = Cell::new(false);
    let sign_out = |_: &Path| {
        asked.set(true);
        Account::None
    };
    let began = afresh(&home.folders(), sign_out, || Ok(()), Duration::ZERO).unwrap();
    assert_eq!((began.account, asked.get()), (Some(Account::SignedOut), false));
}

#[test]
fn names_are_names_and_nothing_twice() {
    let names: Vec<_> = DATA.iter().chain(&SETTINGS).chain(&PAGES).chain(&CACHE).chain(&[SESSION]).collect();
    assert!(names.iter().all(|name| !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':', '*'])));
    for list in [&DATA[..], &SETTINGS, &PAGES, &CACHE] {
        assert_eq!(list.iter().collect::<BTreeSet<_>>().len(), list.len());
    }
    // What stays is on none of them.
    for stays in ["autostart-set", "opened", "gstreamer-plugins", "gstreamer-registry.bin", MARK, NOTE] {
        assert!(!names.iter().any(|name| **name == stays), "{stays}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_goes_and_what_it_leads_to_stays() {
    use std::os::unix::fs::symlink;

    let home = Home::old("links");
    let folders = home.folders();
    home.put("elsewhere/pictures/one.jpg", "mine");
    home.put("elsewhere/peers.json", "mine");
    for name in ["whatsapp-client", "storage"] {
        fs::remove_dir_all(folders.data.join(name)).unwrap();
        symlink(home.at("elsewhere/pictures"), folders.data.join(name)).unwrap();
    }
    fs::remove_file(folders.data.join("peers.json")).unwrap();
    symlink(home.at("elsewhere/peers.json"), folders.data.join("peers.json")).unwrap();
    // In a folder that goes, and one that leads nowhere.
    symlink(home.at("elsewhere/pictures"), folders.cache.join("media/pictures")).unwrap();
    symlink(home.at("nowhere"), folders.settings.join("ai-tools.json.new")).unwrap();
    fs::remove_file(folders.settings.join("ai-tools.json")).unwrap();
    symlink(home.at("nowhere"), folders.settings.join("ai-tools.json")).unwrap();
    symlink(home.at("elsewhere/peers.json"), home.at("data/applications/orither-com.example.link.desktop")).unwrap();
    home.start().unwrap();
    assert_eq!(fs::read_to_string(home.at("elsewhere/pictures/one.jpg")).unwrap(), "mine");
    assert_eq!(fs::read_to_string(home.at("elsewhere/peers.json")).unwrap(), "mine");
    let files = home.files();
    assert!(!files.contains("data/dev.orither.desktop/peers.json") && !files.contains("config/dev.orither.desktop/ai-tools.json"));
    assert!(files.contains("data/applications/orither-com.example.link.desktop"));
}

#[cfg(unix)]
#[test]
fn nothing_starts_on_half_of_it_and_a_cache_is_no_half() {
    use std::os::unix::fs::PermissionsExt;

    let locked = |path: &Path, locked: bool| fs::set_permissions(path, fs::Permissions::from_mode(if locked { 0o500 } else { 0o700 })).unwrap();
    let home = Home::old("half");
    let (data, cache) = (home.folders().data, home.folders().cache);
    let (chats, media) = (data.join("whatsapp-client/in"), cache.join("media/in"));
    locked(&chats, true);
    locked(&media, true);
    // Root may write anywhere, as in a container: nothing can be locked there.
    if fs::write(chats.join("probe"), "").is_ok() {
        return;
    }
    let failed = home.start().unwrap_err();
    assert!(format!("{failed:#}").contains("whatsapp-client"), "{failed:#}");
    assert!(!data.join(MARK).exists() && data.join(NOTE).exists());

    locked(&chats, false);
    let began = home.start().unwrap();
    assert!(began.afresh && began.left.len() == 1 && began.left[0].contains("media"), "{began:?}");
    locked(&media, false);
}

#[test]
fn a_shortcut_is_known_by_its_words() {
    let home = Home::new("shortcuts");
    let wide = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let ours = [&[0x4c, 0, 0][..], &wide("On your phone, through Orither"), &wide("--open-app com.example.clock")].concat();
    home.put("menu/Notes.lnk", "mine");
    fs::write(home.at("menu/Clock.lnk"), &ours).unwrap();
    fs::write(home.at("menu/Clock.txt"), &ours).unwrap();
    fs::write(home.at("menu/Mine.lnk"), wide("On your phone, through Orither")).unwrap();
    assert_eq!(menu::entries(&home.at("menu")), [home.at("menu/Clock.lnk")]);
    assert!(menu::entries(&home.at("no such folder")).is_empty());
}

fn stand_in(stand_in: StandIn) -> (std::sync::Arc<StandIn>, Way) {
    let stand_in = std::sync::Arc::new(stand_in);
    (stand_in.clone(), Way::StandIn(stand_in))
}

#[tokio::test]
async fn an_account_that_is_linked_is_signed_out() {
    let home = Home::new("account");
    let folder = home.at("whatsapp-client");
    let (it, way) = stand_in(StandIn::default());
    assert_eq!(whatsapp::sign_out(&folder, way.clone()).await, Account::None);
    assert!(it.asked.lock().unwrap().is_empty());

    home.put("whatsapp-client/whatsapp.db", "keys");
    assert_eq!(whatsapp::sign_out(&folder, way).await, Account::SignedOut);
    assert!(it.signed_out.load(Ordering::Relaxed));
    // Without its helper nobody can say.
    assert_eq!(whatsapp::sign_out(&folder, Way::Helper(None)).await, Account::Listed);
}
