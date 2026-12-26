//! The helper's guard from outside, and the test session that lets the helper reach WhatsApp only with it. Nothing here
//! connects: `--guarded` ends before that, and the session finds no `bwrap`, without which it starts nothing.
#![cfg(target_os = "linux")]

use std::{
    fs::{self, Permissions},
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Output},
};

const HELPER: &str = env!("CARGO_BIN_EXE_orither-whatsapp");
const SWITCH: &str = "ORITHER_WHATSAPP_ONLY_TO";
const GROUP: &str = "120363000000000001@g.us";

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("orither-guarded-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn file(&self, name: &str, text: &str, mode: u32) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, text).unwrap();
        fs::set_permissions(&path, Permissions::from_mode(mode)).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn told(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

#[test]
fn the_helper_says_whether_its_guard_is_on() {
    let folder = Folder::new("words");
    let without = Command::new(HELPER).arg("--guarded").env_remove(SWITCH).output().unwrap();
    assert_eq!((without.status.code(), without.stdout.len()), (Some(3), 0));
    for (name, list, allowed) in [
        ("one", format!("# for tries\n{GROUP}\n"), format!("[\"{GROUP}\"]")),
        ("empty", String::new(), "[]".into()),
        ("named", "Heron Watch\n".into(), "[]".into()),
    ] {
        let with = Command::new(HELPER).arg("--guarded").env(SWITCH, folder.file(name, &list, 0o600)).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&with.stdout).trim(), format!("{{\"allowed\":{allowed},\"event\":\"guard\"}}"));
        assert!(with.status.success() && !told(&with).contains("Heron"));
    }
    let missing = Command::new(HELPER).arg("--guarded").env(SWITCH, folder.0.join("missing")).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&missing.stdout).trim(), "{\"allowed\":[],\"event\":\"guard\"}");
}

/// `desktop.sh start` as for a real account, with the few programs its checks need and without bwrap.
fn start(folder: &Folder, list: &Path, helper: &str) -> Output {
    let bin = folder.0.join("bin");
    if !bin.exists() {
        fs::create_dir(&bin).unwrap();
        for name in ["bash", "cat", "chmod", "dirname", "env", "grep", "mkdir", "realpath", "stat", "timeout"] {
            let program = ["/usr/bin", "/bin"].iter().map(|at| Path::new(at).join(name)).find(|path| path.exists());
            symlink(program.unwrap_or_else(|| panic!("no {name}")), bin.join(name)).unwrap();
        }
    }
    Command::new(bin.join("bash"))
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/testbed/desktop.sh"))
        .args(["start", "/bin/true"])
        .env("PATH", &bin)
        .env("ORITHER_TESTBED", folder.0.join("state"))
        .env("ORITHER_TESTBED_WHATSAPP", list)
        .env("ORITHER_TESTBED_WHATSAPP_HELPER", helper)
        .output()
        .unwrap()
}

#[test]
fn the_test_session_does_not_start_on_a_real_account_without_the_guard() {
    let folder = Folder::new("session");
    let list = folder.file("chats", GROUP, 0o600);
    let open = folder.file("open", GROUP, 0o644);
    let says_nothing = folder.file("old", "#!/bin/sh\nexit 0\n", 0o700);
    let refuses = folder.file("newer", "#!/bin/sh\necho 'no such option' >&2\nexit 2\n", 0o700);
    for (list, helper, why) in [
        (&list, says_nothing.to_str().unwrap(), "this helper has no guard"),
        (&list, refuses.to_str().unwrap(), "this helper has no guard"),
        (&list, "", "must name the helper"),
        (&list, "/nothing/here", "must name the helper"),
        (&folder.0.join("missing"), HELPER, "must be a file of yours"),
        (&open, HELPER, "must be a file of yours"),
    ] {
        let went = start(&folder, list, helper);
        assert!(!went.status.success(), "{why}");
        assert!(told(&went).contains("no start on a real account") && told(&went).contains(why), "{why}: {}", told(&went));
        assert!(!folder.0.join("state/desktop/profile").exists(), "{why}: something began");
    }
    // With the guard it goes on, as far as it can here.
    let went = start(&folder, &list, HELPER);
    assert!(!went.status.success() && told(&went).contains("bubblewrap (bwrap) is needed"), "{}", told(&went));
}
