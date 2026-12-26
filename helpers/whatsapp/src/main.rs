//! orither-whatsapp: WhatsApp as a linked device, for Orither's own WhatsApp client. README.md says where it comes
//! from, and how it changes.
//!
//! Started by Orither with `--store <file>` (WhatsApp's keys, in Orither's own folder for them) and, to link by a
//! code typed on the phone instead of a QR code, `--phone <number>`. It speaks lines of JSON: what WhatsApp says
//! goes out on its standard output (`heard.rs`), Orither's orders come in on its standard input (`orders.rs`).
//! Orither's `features/whatsapp/native/helper.rs` says what each line is. Its log goes to standard error, which
//! Orither keeps in a file: ids and counts, not what people say.
//!
//! It connects again by itself after the network goes or the computer sleeps, and says when it does. It ends when
//! its input closes, or when WhatsApp ends the session for good, after saying why.

mod describe;
mod guard;
mod heard;
mod login;
mod orders;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};
use tokio::io::AsyncBufReadExt;
use whatsapp_rust::pair_code::PairCodeOptions;
use whatsapp_rust::prelude::*;
use whatsapp_rust::store::DeviceStore;
use whatsapp_rust::waproto::whatsapp::device_props::HistorySyncConfig;
use whatsapp_rust::wacore::store::{DevicePropsOverride, device::default_history_sync_config};

/// How many events wait for Orither to read them before the newest are lost. A long absence brings thousands.
const WAITING: usize = 65_536;
/// How often it looks whether the computer slept.
const LOOK: Duration = Duration::from_secs(5);
/// How far the clock on the wall runs ahead of the time awake before it counts as sleep.
const SLEPT: Duration = Duration::from_secs(15);

/// One line out to Orither. A lock keeps each line whole.
pub fn say(v: Value) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

/// What of its history the phone gives as Orither is linked. What is not asked for then never comes later.
fn history_wanted() -> HistorySyncConfig {
    let mut wanted = default_history_sync_config();
    // The small previews of pictures and videos, as other clients ask for them. The phone still decides: WhatsApp turns
    // them on by account, and on the one tried in December 2026 none came.
    wanted.thumbnail_sync_days_limit = Some(60);
    wanted
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

/// The library's log on standard error: warnings, and how the connection goes.
struct Log;
impl log::Log for Log {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn || (m.target().contains("lifecycle") && m.level() <= log::Level::Info)
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            eprintln!("{now} {} [{}] {}", r.level(), r.target(), r.args());
        }
    }
    fn flush(&self) {}
}

/// Whether the computer slept since the last look: the clock went on, the time awake did not.
struct Awake {
    wall: SystemTime,
    awake: Instant,
}

impl Awake {
    fn slept(&mut self) -> bool {
        let (wall, awake) = (SystemTime::now(), Instant::now());
        let passed = wall.duration_since(self.wall).unwrap_or_default();
        let slept = passed.saturating_sub(awake - self.awake) > SLEPT || awake - self.awake > LOOK + SLEPT;
        (self.wall, self.awake) = (wall, awake);
        slept
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    // Which build this is: the release's version, stamped as Orither's is, so the two that travel together say so.
    if args.iter().any(|a| a == "--version") {
        println!("orither-whatsapp {}", option_env!("ORITHER_VERSION").unwrap_or(env!("CARGO_PKG_VERSION")));
        return;
    }
    // Whether the guard is on, for whoever lets this program reach WhatsApp only with it. It goes no further.
    if args.iter().any(|a| a == "--guarded") {
        std::process::exit(match guard::first_words() {
            Some(words) => {
                say(words);
                0
            }
            None => 3,
        });
    }
    let _ = log::set_logger(&Log).map(|()| log::set_max_level(log::LevelFilter::Info));
    if let Some(words) = guard::first_words() {
        say(words);
    }
    let Some(store) = arg(&args, "--store") else {
        eprintln!("orither-whatsapp: give --store <file>");
        std::process::exit(2);
    };
    let store: Arc<Path> = PathBuf::from(store).into();
    let backend = match login::open(&store).await {
        Ok(b) => b,
        Err(why) => {
            say(json!({ "event": "stopped", "why": why }));
            std::process::exit(1);
        }
    };
    // Whose account it is, before there is a connection.
    match backend.load().await {
        Ok(Some(device)) => {
            if let Some(pn) = &device.pn {
                heard::account("account", pn, &device.push_name);
            }
        }
        Ok(None) => {}
        Err(e) => eprintln!("the account could not be read: {e}"),
    }
    // What the phone calls it among its linked devices. A copy for tries is told from the person's own there.
    let name = if guard::here().is_some() { "Orither (a try)" } else { "Orither" };
    let mut builder = Bot::builder()
        .with_backend(backend)
        .with_device_props(DevicePropsOverride::new().with_os(name).with_history_sync_config(history_wanted()))
        // Only `heard::present` says whether the person is here. By itself the library would say so at every connection.
        .with_presence_policy(whatsapp_rust::PresencePolicy::Manual)
        // In the order WhatsApp says them: a message read on the phone is read after it came, not before.
        .with_event_delivery(EventDelivery::Ordered { capacity: WAITING })
        .on_qr_code(|code, _| async move { say(json!({ "event": "qr", "code": code })) })
        .on_pair_code(|code, _| async move { say(json!({ "event": "pair_code", "code": code })) })
        .on_event_for(&heard::KINDS, move |event, client| {
            let store = store.clone();
            async move {
                if matches!(&*event, Event::Connected(_)) {
                    login::settled(&store);
                }
                heard::event(&event, &client).await
            }
        })
        .on_message(|ctx| async move { heard::message(&ctx).await });
    if let Some(phone) = arg(&args, "--phone") {
        builder = builder.with_pair_code(PairCodeOptions { phone_number: phone, ..Default::default() });
    }
    let bot = match builder.build().await {
        Ok(b) => b,
        Err(e) => {
            say(json!({ "event": "stopped", "why": format!("WhatsApp's client could not start ({e})") }));
            std::process::exit(1);
        }
    };
    let _watch = guard::watch(&bot.client());
    let mut handle = bot.spawn();
    let client: Arc<Client> = handle.client();
    let mut lines = tokio::io::BufReader::new(tokio::io::stdin()).lines();
    let mut look = tokio::time::interval(LOOK);
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut awake = Awake { wall: SystemTime::now(), awake: Instant::now() };
    loop {
        tokio::select! {
            line = lines.next_line() => {
                let Ok(Some(line)) = line else { break };
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                if v["do"] == "sign_out" {
                    // What came of it is in the log: WhatsApp told, and this computer's copy of the account removed.
                    let report = client.logout().await;
                    eprintln!("unlinked: {report:?}");
                    let told = matches!(report.deregistration, whatsapp_rust::DeregistrationOutcome::Confirmed);
                    say(json!({ "event": "gone", "why": "Unlinked from Orither.", "told": told }));
                    break;
                }
                tokio::spawn(orders::handle(client.clone(), v));
            }
            // WhatsApp ended the session, and why was said as it came (`heard::event`).
            ended = &mut handle => {
                eprintln!("the session ended: {ended:?}");
                return;
            }
            // After sleep the connection is dead, though nothing says so for a while: a new one at once.
            _ = look.tick() => if awake.slept() {
                eprintln!("the computer slept: connecting again");
                client.reconnect_immediately().await;
            }
        }
    }
    if let Err(e) = handle.shutdown().await.into_result() {
        log::warn!("stopped untidily: {e}");
    }
}
