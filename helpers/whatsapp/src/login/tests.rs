//! `tests/linked-0.7.db` is a made-up account in a file the helper of Orither 0.6.5 made (whatsapp-rust 0.7), filled
//! by that library: a conversation with one person and a group, keys in reserve, what the phone synced. In
//! `linked-0.7.json` is what that person sent after: one message overtaken by the next before the update, one sent
//! after it, and one in the group, still encrypted.

use std::sync::Arc;

use base64::Engine;
use rand::SeedableRng;
use whatsapp_rust::store::persistence_manager::PersistenceManager;
use whatsapp_rust::store::signal_adapter::SignalProtocolStoreAdapter;
use whatsapp_rust::store::signal_cache::SignalStoreCache;
use whatsapp_rust::wacore::libsignal::protocol::{
    CiphertextMessage, SignalMessage, UsePQRatchet, group_decrypt, message_decrypt, message_encrypt,
};
use whatsapp_rust::wacore::libsignal::store::sender_key_name::SenderKeyName;
use whatsapp_rust::wacore::types::jid::JidExt as _;

use super::*;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("orither-login-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn with_the_old_link(name: &str) -> (Self, PathBuf) {
        let folder = Self::new(name);
        let store = folder.0.join("whatsapp.db");
        fs::write(&store, include_bytes!("../../tests/linked-0.7.db")).unwrap();
        (folder, store)
    }

    fn files(&self) -> Vec<String> {
        let mut files: Vec<String> =
            fs::read_dir(&self.0).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        files.sort();
        files
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn one(db: &mut SqliteConnection, sql: &str) -> Option<String> {
    diesel::sql_query(sql).get_result::<Shape>(db).unwrap().version
}

fn shape(store: &Path) -> Option<String> {
    one(&mut connect(store).unwrap(), "SELECT max(version) AS version FROM __diesel_schema_migrations")
}

const OLD: &str = "whatsapp.db.20260703000001.old";

#[tokio::test]
async fn a_link_made_by_orither_0_6_5_goes_on_as_it_was() {
    let (folder, store) = Folder::with_the_old_link("goes-on");
    let opened = open(&store).await.unwrap();
    assert_eq!(shape(&store).as_deref(), Some(NEWEST));

    // The copy is the file as it was, and the person's user's only.
    let copy = folder.0.join(OLD);
    assert_eq!(shape(&copy).as_deref(), Some("20260703000001"));
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&copy).unwrap().permissions()) & 0o777, 0o600);

    // Every row of every table is there, in all the columns there still are.
    let mut db = connect(&store).unwrap();
    diesel::sql_query("ATTACH ? AS old").bind::<Text, _>(copy.to_string_lossy()).execute(&mut db).unwrap();
    let tables = "SELECT name AS version FROM old.sqlite_master WHERE type = 'table' AND name NOT LIKE '\\_\\_%' ESCAPE '\\' AND name NOT LIKE 'sqlite%'";
    let tables: Vec<Shape> = diesel::sql_query(tables).load(&mut db).unwrap();
    assert!(tables.len() > 15, "{} tables", tables.len());
    let mut rows = 0;
    for table in tables.into_iter().filter_map(|table| table.version) {
        let columns = format!(
            "SELECT group_concat(name) AS version FROM pragma_table_info('{table}', 'old') \
             WHERE name IN (SELECT name FROM pragma_table_info('{table}', 'main'))"
        );
        let columns = one(&mut db, &columns).unwrap();
        let count = |table: &str| format!("SELECT CAST(count(*) AS TEXT) AS version FROM {table}");
        let (before, after) = (count(&format!("old.{table}")), count(&format!("main.{table}")));
        let before = one(&mut db, &before);
        assert_eq!(before, one(&mut db, &after), "{table}");
        let lost = count(&format!("(SELECT {columns} FROM old.{table} EXCEPT SELECT {columns} FROM main.{table})"));
        assert_eq!(one(&mut db, &lost).as_deref(), Some("0"), "{table}");
        rows += before.unwrap().parse::<usize>().unwrap();
    }
    assert!(rows > 50, "{rows} rows");

    // And it is of use: what was sent before and after the update can be read, and answered.
    let sent: serde_json::Value = serde_json::from_str(include_str!("../../tests/linked-0.7.json")).unwrap();
    let bytes = |key: &str| base64::engine::general_purpose::STANDARD.decode(sent[key].as_str().unwrap()).unwrap();
    let from = sent["peer"].as_str().unwrap().parse::<whatsapp_rust::Jid>().unwrap().to_protocol_address();
    let manager = Arc::new(PersistenceManager::new(Arc::new(opened)).await.unwrap());
    assert_eq!(manager.get_device_snapshot().push_name, "Made Up");
    let cache = Arc::new(SignalStoreCache::new());
    let mut stores = SignalProtocolStoreAdapter::new(manager.clone(), cache.clone());
    let mut rng = rand::rngs::StdRng::seed_from_u64(1);
    for (key, words) in [("next", "sent after the update"), ("late", "sent before the update, came after it")] {
        let message = CiphertextMessage::SignalMessage(SignalMessage::try_from(&bytes(key)[..]).unwrap());
        let read = message_decrypt(
            &message,
            &from,
            &mut stores.session_store,
            &mut stores.identity_store,
            &mut stores.pre_key_store,
            &stores.signed_pre_key_store,
            &mut rng,
            UsePQRatchet::No,
        );
        assert_eq!(String::from_utf8(read.await.unwrap().plaintext).unwrap(), words);
    }
    let name = SenderKeyName::from_parts(sent["group"].as_str().unwrap(), &from.to_string());
    let read = group_decrypt(&bytes("group_message"), &mut stores.sender_key_store, &name).await.unwrap();
    assert_eq!(read, b"in the group, after the update");
    let answer = message_encrypt(b"an answer", &from, &mut stores.session_store, &mut stores.identity_store).await;
    assert!(matches!(&answer, Ok(CiphertextMessage::SignalMessage(_))), "the same conversation, not a new one");
    cache.flush(&*manager.backend()).await.unwrap();
    if let Some(out) = std::env::var_os("ORITHER_TEST_ANSWER") {
        let answer = base64::engine::general_purpose::STANDARD.encode(answer.unwrap().serialize());
        fs::write(out, serde_json::json!({ "answer": answer }).to_string()).unwrap();
    }

    settled(&store);
    assert!(!folder.files().iter().any(|file| file.contains(".old")), "{:?}", folder.files());
    // Once it is in its new shape there is nothing more to keep.
    drop((manager, stores));
    open(&store).await.unwrap();
    assert!(!folder.files().iter().any(|file| file.contains(".old")), "{:?}", folder.files());
}

#[tokio::test]
async fn an_update_that_fails_leaves_the_link_as_it_was() {
    let (folder, store) = Folder::with_the_old_link("fails");
    // One of the changes cannot be made, after others were.
    diesel::sql_query("CREATE TABLE kyber_state (in_the_way INTEGER)").execute(&mut connect(&store).unwrap()).unwrap();
    let before = login(&mut connect(&store).unwrap()).unwrap().unwrap();
    for _ in 0..2 {
        let why = open(&store).await.err().unwrap();
        assert!(why.contains("kept as it was") && !why.contains("kyber"), "{why}");
        assert_eq!(shape(&store).as_deref(), Some("20260703000001"));
        assert_eq!(login(&mut connect(&store).unwrap()).unwrap().as_ref(), Some(&before));
        assert_eq!(folder.files(), ["whatsapp.db"]);
    }
    // What stood in the way is gone, as in the next update.
    diesel::sql_query("DROP TABLE kyber_state").execute(&mut connect(&store).unwrap()).unwrap();
    open(&store).await.unwrap();
    assert_eq!(login(&mut connect(&store).unwrap()).unwrap(), Some(before));
}

#[tokio::test]
async fn an_account_that_does_not_come_through_is_put_back() {
    let (folder, store) = Folder::with_the_old_link("changed");
    // The update loses the account's row.
    let lose = "CREATE TRIGGER lose AFTER INSERT ON __diesel_schema_migrations \
                WHEN new.version = '20261204000000' BEGIN DELETE FROM device; END";
    diesel::sql_query(lose).execute(&mut connect(&store).unwrap()).unwrap();
    let why = open(&store).await.err().unwrap();
    assert!(why.contains("kept as it was"), "{why}");
    assert!(login(&mut connect(&store).unwrap()).unwrap().is_some());
    assert_eq!(folder.files(), ["whatsapp.db"]);
}

#[tokio::test]
async fn a_file_that_cannot_be_read_is_not_written_over() {
    let folder = Folder::new("unreadable");
    let store = folder.0.join("whatsapp.db");
    fs::write(&store, vec![b'x'; 8192]).unwrap();
    let why = open(&store).await.err().unwrap();
    assert!(why.contains("left it as it was"), "{why}");
    assert_eq!(fs::read(&store).unwrap(), vec![b'x'; 8192]);
}

#[tokio::test]
async fn a_new_file_has_the_newest_shape_and_no_copy() {
    let folder = Folder::new("new");
    let store = folder.0.join("whatsapp.db");
    drop(open(&store).await.unwrap());
    // If this fails after an update of whatsapp-rust: NEWEST is the version it shows here.
    assert_eq!(shape(&store).as_deref(), Some(NEWEST));
    assert!(!folder.files().iter().any(|file| file.contains(".old")));
}

/// Nothing connects before the keys are open (`main`), so a file that is none ends the helper there.
#[tokio::test]
async fn what_is_no_file_of_keys_is_not_opened_and_stays() {
    let folder = Folder::new("no-keys");
    let store = folder.0.join("whatsapp.db");
    for (junk, says) in [(STAND_INS, "made up"), (b"something else altogether".as_slice(), "left it as it was")] {
        fs::write(&store, junk).unwrap();
        let why = open(&store).await.err().expect("not opened");
        assert!(why.contains(says), "{why}");
        assert_eq!(fs::read(&store).unwrap(), junk);
    }
}
