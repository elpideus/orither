//! What Orither logs, also in a file a person can send when asking for help: on Windows a
//! windowed program has no console, so nothing it says would be seen otherwise. The file is kept
//! small: once full it becomes `orither.old.log`, and a new one starts.

use std::{
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError},
};

use anyhow::Result;
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::Value;
use tauri::Manager;
use tauri_plugin_opener::OpenerExt;
use tracing::Subscriber;
use tracing_subscriber::{
    EnvFilter,
    field::RecordFields,
    fmt::{
        MakeWriter,
        format::{DefaultFields, FormatFields, Writer},
    },
    prelude::*,
};

use super::{Feature, Phone};

/// The most one log file holds. Two are kept.
const FULL: u64 = 1024 * 1024;
const NAME: &str = "orither.log";
const OLD: &str = "orither.old.log";

/// The file, once Orither knows where it goes. Until then, and if it cannot be made,
/// only standard output has what is logged.
static FILE: OnceLock<Mutex<Rolling>> = OnceLock::new();

/// A file that starts afresh once it would grow past `full`, keeping the one before.
struct Rolling {
    folder: PathBuf,
    file: File,
    written: u64,
    full: u64,
}

impl Rolling {
    fn open(folder: &Path, full: u64) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let file = OpenOptions::new().create(true).append(true).open(folder.join(NAME))?;
        let written = file.metadata()?.len();
        Ok(Self { folder: folder.to_owned(), file, written, full })
    }

    fn roll(&mut self) -> io::Result<()> {
        let now = self.folder.join(NAME);
        // Should the old one be held open by another program, the file is emptied instead.
        let _ = fs::rename(&now, self.folder.join(OLD));
        self.file = File::create(now)?;
        self.written = 0;
        Ok(())
    }
}

impl Write for Rolling {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.written > 0 && self.written + bytes.len() as u64 > self.full {
            self.roll()?;
        }
        self.file.write_all(bytes)?;
        self.written += bytes.len() as u64;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Writes into the file, if there is one.
struct Kept;

impl Write for Kept {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match FILE.get() {
            Some(file) => file.lock().unwrap_or_else(PoisonError::into_inner).write(bytes),
            None => Ok(bytes.len()),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The file's way of writing a span's fields, apart from the terminal's: layers that write
/// them alike share what was written for a span, colour codes and all.
#[derive(Default)]
struct PlainFields(DefaultFields);

impl<'w> FormatFields<'w> for PlainFields {
    fn format_fields<R: RecordFields>(&self, writer: Writer<'w>, fields: R) -> fmt::Result {
        self.0.format_fields(writer, fields)
    }
}

/// What is logged, to the terminal in colour and to the file without.
fn subscriber<F, T>(filter: EnvFilter, file: F, terminal: T) -> impl Subscriber + Send + Sync
where
    F: for<'w> MakeWriter<'w> + Send + Sync + 'static,
    T: for<'w> MakeWriter<'w> + Send + Sync + 'static,
{
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().fmt_fields(PlainFields::default()).with_ansi(false).with_writer(file))
        .with(tracing_subscriber::fmt::layer().with_writer(terminal))
}

/// Starts logging to standard output, and to the file once [`keep`] says where it is.
/// A panic is logged too, or a program without a console would end without a word.
pub fn start() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    subscriber(filter, || Kept, io::stdout).init();
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        tracing::error!("{panic}");
        before(panic);
    }));
}

/// Keeps the log in `folder` from now on.
pub fn keep(folder: &Path) {
    match Rolling::open(folder, FULL) {
        Ok(file) => {
            let _ = FILE.set(Mutex::new(file));
            tracing::info!("Orither {} on {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS);
        }
        Err(err) => tracing::warn!("no log file in {}: {err}", folder.display()),
    }
}

/// An error in drawing the window, with nothing of what it showed.
#[derive(Default, Deserialize)]
struct Fault {
    page: String,
    kind: String,
    at: Vec<String>,
}

pub struct Logs {
    phone: Phone,
}

impl Logs {
    pub fn new(phone: Phone) -> Arc<dyn Feature> {
        Arc::new(Self { phone })
    }

    /// Shows the log folder in the computer's file manager.
    fn open(&self) -> Result<Value> {
        let folder = self.phone.app.path().app_log_dir()?;
        fs::create_dir_all(&folder)?;
        self.phone.app.opener().open_path(folder.to_string_lossy(), None::<&str>)?;
        Ok(Value::Null)
    }
}

#[async_trait]
impl Feature for Logs {
    fn id(&self) -> &'static str {
        "logs"
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        match method {
            "open" => Some(self.open()),
            "fault" => {
                let Fault { page, kind, at } = serde_json::from_value(body.clone()).unwrap_or_default();
                tracing::error!("the window could not draw {page}: {kind} at {}", at.join(", "));
                Some(Ok(Value::Null))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("orither-log-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    fn read(folder: &Path, name: &str) -> String {
        fs::read_to_string(folder.join(name)).unwrap_or_default()
    }

    /// What one side of the log was given.
    #[derive(Clone, Default)]
    struct Said(Arc<Mutex<Vec<u8>>>);

    impl Said {
        fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    impl Write for Said {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn the_file_gets_no_colour_codes_from_the_terminals_side() {
        let (file, terminal) = (Said::default(), Said::default());
        let (to_file, to_terminal) = (file.clone(), terminal.clone());
        let log = subscriber("info".into(), move || to_file.clone(), move || to_terminal.clone());
        tracing::subscriber::with_default(log, || {
            let span = tracing::info_span!("link", peer = "a", route = tracing::field::Empty);
            // A field given later is added to what was written for the span before.
            span.record("route", "local");
            span.in_scope(|| tracing::info!("connected"));
        });
        assert!(terminal.text().contains('\u{1b}'));
        let file = file.text();
        assert!(!file.contains('\u{1b}'), "{file}");
        assert!(file.contains(r#"link{peer="a" route="local"}"#), "{file}");
    }

    #[test]
    fn a_full_log_makes_room_and_keeps_only_the_one_before() {
        let folder = folder("full");
        let mut log = Rolling::open(&folder, 10).unwrap();
        for line in ["one....\n", "two....\n", "three..\n"] {
            log.write_all(line.as_bytes()).unwrap();
        }
        assert_eq!(read(&folder, NAME), "three..\n");
        assert_eq!(read(&folder, OLD), "two....\n");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_log_goes_on_where_the_last_run_left_it() {
        let folder = folder("again");
        Rolling::open(&folder, 100).unwrap().write_all(b"before\n").unwrap();
        let mut log = Rolling::open(&folder, 100).unwrap();
        log.write_all(b"after\n").unwrap();
        assert_eq!(read(&folder, NAME), "before\nafter\n");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_line_longer_than_a_whole_log_is_still_written() {
        let folder = folder("long");
        let mut log = Rolling::open(&folder, 4).unwrap();
        log.write_all(b"a long line\n").unwrap();
        assert_eq!(read(&folder, NAME), "a long line\n");
        fs::remove_dir_all(folder).unwrap();
    }
}
