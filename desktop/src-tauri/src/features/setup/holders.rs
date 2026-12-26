//! The other programs that may have a phone Orither cannot reach: only one adb server can hold it.

use std::path::Path;

use serde::Serialize;

use crate::adb;

/// Another program that has the phone.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Holder {
    pub pid: u32,
    pub name: String,
    pub folder: String,
    pub since: String,
    /// Whether it is this person's, and so theirs to stop.
    pub stoppable: bool,
}

/// Every other adb server on this computer. `ours` counts as well where Orither has no adb that speaks with it.
pub fn holders(ours: bool) -> Vec<Holder> {
    let home = std::env::home_dir();
    adb::servers().into_iter().filter(|server| ours || !server.orithers).map(|server| holder(server, home.as_deref())).collect()
}

fn holder(server: adb::Server, home: Option<&Path>) -> Holder {
    // One that runs on its own was started by whatever asked adb first, which nothing tells any more.
    let alone = ["", "systemd", "init"].contains(&server.parent.as_str());
    Holder {
        pid: server.pid,
        name: if alone { "Android’s adb tool".into() } else { server.parent },
        folder: folder(Path::new(&server.program), home),
        since: lasting(server.age_secs),
        stoppable: server.stoppable,
    }
}

/// Where a program lives, with the person's own folder as `~`.
fn folder(program: &Path, home: Option<&Path>) -> String {
    let folder = program.parent().unwrap_or(program);
    match home.and_then(|home| folder.strip_prefix(home).ok()) {
        Some(inside) => Path::new("~").join(inside).display().to_string(),
        None => folder.display().to_string(),
    }
}

fn lasting(seconds: u64) -> String {
    let (amount, unit) = match seconds {
        0..120 => (1, "minute"),
        120..7200 => (seconds / 60, "minute"),
        7200..172_800 => (seconds / 3600, "hour"),
        _ => (seconds / 86_400, "day"),
    };
    if amount == 1 { format!("for a {unit}") } else { format!("for {amount} {unit}s") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_holder_is_named_as_a_person_knows_it() {
        let server = |parent: &str, age_secs| adb::Server {
            pid: 7, port: 5038, program: "/home/a/Android/Sdk/platform-tools/adb".into(), parent: parent.into(), age_secs, stoppable: true, orithers: false,
        };
        let home = Some(Path::new("/home/a"));
        let studio = holder(server("studio", 3 * 3600), home);
        assert_eq!((studio.name.as_str(), studio.since.as_str()), ("studio", "for 3 hours"));
        assert_eq!(studio.folder, format!("~{0}Android/Sdk/platform-tools", std::path::MAIN_SEPARATOR));
        let alone = holder(server("systemd", 30), None);
        assert_eq!((alone.name.as_str(), alone.since.as_str()), ("Android’s adb tool", "for a minute"));
        assert_eq!(alone.folder, "/home/a/Android/Sdk/platform-tools");
    }
}
