//! The person's link to WhatsApp, in the file of keys: opening it, and seeing it through an update of the library.
//!
//! A newer whatsapp-rust changes the file's shape as it opens it. Before it does so to a linked account, the file as
//! it was is copied beside it. If the account does not come through whole, the copy goes back in its place and the
//! helper says so: it never goes on to link anew over a login that exists. The copy goes at the first connection
//! ([`settled`]), as from then on the keys in it are out of date.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use diesel::prelude::*;
use diesel::sql_types::{BigInt, Binary, Integer, Nullable, Text};
use whatsapp_rust::store::{DeviceStore, SqliteStore};

/// The last change to the file's shape that this whatsapp-rust knows. A test tells when an update of it brings more.
const NEWEST: &str = "20261214000000";

/// What stands in the place of the keys once Orither's development build ran with the helper's stand-in.
const STAND_INS: &[u8] = b"a stand-in's keys";

/// Who is linked, and with what: all that must be the same after an update.
#[derive(QueryableByName, Debug, PartialEq)]
struct Login {
    #[diesel(sql_type = Nullable<Text>)]
    pn: Option<String>,
    #[diesel(sql_type = Integer)]
    registration_id: i32,
    #[diesel(sql_type = Binary)]
    noise_key: Vec<u8>,
    #[diesel(sql_type = Binary)]
    identity_key: Vec<u8>,
    #[diesel(sql_type = Binary)]
    adv_secret_key: Vec<u8>,
    /// How many keys there are to read what others send.
    #[diesel(sql_type = BigInt)]
    keys: i64,
}

const LOGIN: &str = "SELECT pn, registration_id, noise_key, identity_key, adv_secret_key, \
     (SELECT count(*) FROM sessions) + (SELECT count(*) FROM identities) + (SELECT count(*) FROM prekeys) \
     + (SELECT count(*) FROM sender_keys) + (SELECT count(*) FROM app_state_keys) AS keys \
     FROM device WHERE pn IS NOT NULL AND pn <> '' ORDER BY id LIMIT 1";

#[derive(QueryableByName)]
struct Shape {
    #[diesel(sql_type = Nullable<Text>)]
    version: Option<String>,
}

/// An error with what caused it, for the log.
fn whole(e: impl std::error::Error) -> String {
    let mut said = e.to_string();
    let mut cause = e.source();
    while let Some(e) = cause {
        said = format!("{said}: {e}");
        cause = e.source();
    }
    said
}

fn connect(file: &Path) -> Result<SqliteConnection, String> {
    let mut db = SqliteConnection::establish(&file.to_string_lossy()).map_err(|e| e.to_string())?;
    // The helper before this one may still be writing its last.
    diesel::sql_query("PRAGMA busy_timeout = 10000").execute(&mut db).map_err(|e| e.to_string())?;
    Ok(db)
}

fn login(db: &mut SqliteConnection) -> Result<Option<Login>, String> {
    diesel::sql_query(LOGIN).get_result(db).optional().map_err(|e| e.to_string())
}

fn beside(store: &Path, end: &str) -> PathBuf {
    let mut name = store.as_os_str().to_owned();
    name.push(end);
    name.into()
}

/// The file as it was before an update, and who was linked in it.
struct Before {
    copy: PathBuf,
    login: Login,
}

/// Copies the file if a linked account is in it and the library is about to change its shape.
fn keep(store: &Path) -> Result<Option<Before>, String> {
    if fs::metadata(store).map_or(0, |meta| meta.len()) == 0 {
        return Ok(None);
    }
    let mut db = connect(store)?;
    let shape = "SELECT max(version) AS version FROM __diesel_schema_migrations";
    let made = "SELECT name AS version FROM sqlite_master WHERE name = '__diesel_schema_migrations'";
    let shape = match diesel::sql_query(made).get_result::<Shape>(&mut db).optional().map_err(|e| e.to_string())? {
        Some(_) => diesel::sql_query(shape).get_result::<Shape>(&mut db).map_err(|e| e.to_string())?.version,
        None => None,
    };
    // Nothing in it yet, as when Orither was closed while it was made; or nothing the library would change.
    let Some(shape) = shape.filter(|shape| shape.as_str() < NEWEST) else { return Ok(None) };
    let Some(login) = login(&mut db)? else { return Ok(None) };
    // Named by the shape it has, so that an update cut short never replaces the copy from before it.
    let copy = beside(store, &format!(".{shape}.old"));
    let part = beside(&copy, ".part");
    let mut made = fs::OpenOptions::new();
    made.create(true).write(true).truncate(true);
    // For the person's user only, as the file itself is by its folder.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut made, 0o600);
    drop(made.open(&part).map_err(|e| e.to_string())?);
    diesel::sql_query("VACUUM INTO ?")
        .bind::<Text, _>(part.to_string_lossy())
        .execute(&mut db)
        .map_err(|e| e.to_string())?;
    // SQLite leaves it to the system when a copy reaches the disk, and what comes next changes the only other one.
    let written = fs::OpenOptions::new().write(true).open(&part).and_then(|part| part.sync_all());
    written.and_then(|()| fs::rename(&part, &copy)).map_err(|e| e.to_string())?;
    eprintln!("the keys are of an older shape ({shape}): a copy is kept until the first connection");
    Ok(Some(Before { copy, login }))
}

/// Puts the file back as it was. Windows lets go of a file a moment after it is closed.
async fn put_back(store: &Path, copy: &Path) -> std::io::Result<()> {
    for tries in (0..10).rev() {
        let done = ["-wal", "-shm"].iter().try_for_each(|end| match fs::remove_file(beside(store, end)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        });
        match done.and_then(|()| fs::rename(copy, store)) {
            Err(_) if tries > 0 => tokio::time::sleep(Duration::from_millis(200)).await,
            done => return done,
        }
    }
    Ok(())
}

/// The account as the library reads it once the file is in its new shape.
async fn check(store: &Path, opened: &SqliteStore, before: &Login) -> Result<(), String> {
    let after = login(&mut connect(store)?)?;
    if after.as_ref() != Some(before) {
        return Err("the account is not the same after the change".into());
    }
    let device = opened.load().await.map_err(whole)?;
    let linked = device.and_then(|device| device.pn).is_some();
    linked.then_some(()).ok_or_else(|| "the library does not see the account".into())
}

fn starts_with(file: &Path, words: &[u8]) -> bool {
    use std::io::Read;
    let mut start = Vec::new();
    let read = fs::File::open(file).and_then(|file| file.take(words.len() as u64).read_to_end(&mut start));
    read.is_ok() && start == words
}

/// Opens the keys, or says, in words for the person, why not.
pub async fn open(store: &Path) -> Result<SqliteStore, String> {
    if starts_with(store, STAND_INS) {
        eprintln!("these are the stand-in's keys, not WhatsApp's");
        return Err("The chats here are made up, for a test of Orither, and are not linked to WhatsApp. Unlink them in \
                    Settings, then link your own."
            .into());
    }
    let before = keep(store).map_err(|e| {
        eprintln!("the keys could not be read or copied: {e}");
        "Orither could not open its link to your WhatsApp, and left it as it was. Check that the disk is not full, \
         then try again."
    })?;
    let opened = SqliteStore::open(&store.to_string_lossy()).await.map_err(whole);
    let opened = match (opened, &before) {
        (Ok(opened), Some(before)) => check(store, &opened, &before.login).await.map(|()| opened),
        (opened, _) => opened,
    };
    match (opened, before) {
        (Ok(opened), _) => Ok(opened),
        (Err(e), None) => {
            eprintln!("the keys could not be opened: {e}");
            Err("Orither could not open its link to your WhatsApp, and left it as it was. Try again.".into())
        }
        (Err(e), Some(before)) => {
            eprintln!("the keys could not be carried over: {e}");
            match put_back(store, &before.copy).await {
                Ok(()) => eprintln!("they are as they were"),
                Err(e) => eprintln!("nor put back ({e}): they are in {}", before.copy.display()),
            }
            Err("This version of Orither could not take over its link to your WhatsApp. The link is kept as it was. \
                 Try again, or use WhatsApp Web until the next update."
                .into())
        }
    }
}

/// Connected: the copies of before an update go.
pub fn settled(store: &Path) {
    let (Some(folder), Some(name)) = (store.parent(), store.file_name()) else { return };
    let start = format!("{}.", name.to_string_lossy());
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if name.starts_with(&start) && (name.ends_with(".old") || name.ends_with(".old.part")) {
            match fs::remove_file(file.path()) {
                Ok(()) => eprintln!("connected: the copy of the keys from before the update is gone"),
                Err(e) => eprintln!("the copy of the keys from before the update could not be removed: {e}"),
            }
        }
    }
}

#[cfg(test)]
mod tests;
