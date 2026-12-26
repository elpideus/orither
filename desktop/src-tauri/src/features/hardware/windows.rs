//! The phone's devices on Windows, as far as they need no driver of Orither's. The speaker is
//! a copy of what this computer plays, which goes on playing here too, and the microphone goes
//! through a virtual cable the person has installed: a sound device of our own would take a
//! driver in the kernel. The camera is a class that programs load (`orither-camera`), in this
//! person's list of cameras while it is turned on (`registered`), with or without a phone.

#[path = "registered.rs"]
mod registered;

use std::time::Duration;

use anyhow::{Context, Result, bail};
use orither_camera::Feed;
use orither_link::{PeerId, Session};
use serde_json::{Value, json};
use tauri::AppHandle;
use tokio::time::{Instant, sleep};

use super::{
    cable,
    capture::{Capture, End, STAY_ON_FOR},
    filming::Filming,
    picture::{Size, nv12},
};
use crate::{
    features::Phone,
    sound::{self, Endpoint, Format, Input, Output, Player, Recorder, Waiting},
    tray,
};

/// The phone's speaker takes 16-bit stereo at 48 kHz, and its microphone gives it.
const PHONE_SOUND: Format = Format { rate: 48_000, channels: 2 };
const WAITING: Waiting = Waiting { first: Duration::from_millis(60), most: Duration::from_millis(240) };
/// How often it looks whether a program records from the cable, or looks at the camera.
const LOOK_EVERY: Duration = Duration::from_millis(300);
/// Where people get one, free for their own use. Its maker's terms are between them.
const GET_ONE: &str = "https://vb-audio.com/Cable/";
/// The camera's one size.
const CAMERA: Size = Size { width: orither_camera::WIDTH as u32, height: orither_camera::HEIGHT as u32 };
/// A program that looks asks for thirty pictures a second.
const LOOKED_WITHIN: u64 = 1_000;
const NO_CABLE: &str = "Windows needs a virtual sound cable for this, such as VB\u{2011}CABLE. Install one, then turn this on.";
const NO_CAMERA: &str = "The camera cannot start, as another program has taken its place in this computer's memory. Restart the computer, then turn the camera on again.";

/// Nothing is lent until the user asks: with the speaker on, the phone plays all that this
/// computer plays.
pub const AT_FIRST: [&str; 0] = [];

pub fn blocked(id: &str) -> Option<String> {
    match id {
        "speaker" => None,
        "microphone" => find_cable().is_none().then(|| NO_CABLE.into()),
        _ => (!registered::available()).then(|| "This Orither came without its camera. Install Orither again.".into()),
    }
}

/// How the device shows on this computer: the speaker as a copy of all it plays, the microphone
/// as the cable's other end, by its name, and the camera as one. `get` is where people find a
/// cable. Programs that run already look for cameras only once, so they `restart` to see it.
pub fn how(id: &str) -> Value {
    match id {
        "speaker" => json!({ "kind": "copy" }),
        "microphone" => match find_cable() {
            Some(cable) => json!({ "kind": "cable", "name": cable.records.name }),
            None => json!({ "kind": "cable", "get": GET_ONE }),
        },
        "camera" if registered::available() => json!({ "kind": "device", "name": registered::NAME, "restart": true }),
        _ => Value::Null,
    }
}

pub fn remove_devices() {}

/// The camera is in the list of cameras for as long as it is turned on. Whether programs see the
/// device without a phone.
pub fn want(id: &str, wanted: bool, app: &AppHandle) -> Result<bool> {
    match id {
        "camera" if wanted => registered::add(app).map(|()| true),
        "camera" => registered::remove(app).map(|()| false),
        _ => Ok(false),
    }
}

pub fn can_set_up(_id: &str) -> bool {
    false
}

pub async fn set_up(id: &str) -> Result<()> {
    bail!("{id} needs no setup")
}

pub async fn run(id: &str, phone: &Phone, session: Session) -> Result<()> {
    match id {
        "speaker" => speaker(session).await,
        "microphone" => microphone(phone, session).await,
        "camera" => camera(phone, session).await,
        other => bail!("no device {other}"),
    }
}

/// Sends what this computer plays to the phone, and nothing while nothing plays.
async fn speaker(session: Session) -> Result<()> {
    let recorder = Recorder::open(Input::Everything, PHONE_SOUND).await?;
    let stream = session.open("speaker", "play", json!({})).await?;
    let stopped = stream.send.stopped();
    tokio::select! {
        biased;
        // Stopping it on the phone is no failure.
        Ok(_) = stopped => Ok(()),
        recorded = recorder.record(stream.send) => recorded,
    }
}

/// The two ends of a cable: what is played into one is recorded from the other.
struct Cable {
    plays: Endpoint,
    records: Endpoint,
}

fn find_cable() -> Option<Cable> {
    let (mut plays, mut records) = sound::endpoints().inspect_err(|err| tracing::warn!("listing sound devices: {err:#}")).ok()?;
    let names = |ends: &[Endpoint]| ends.iter().map(|end| end.name.clone()).collect::<Vec<_>>();
    let (input, output) = cable::find(&names(&plays), &names(&records))?;
    Some(Cable { plays: plays.swap_remove(input), records: records.swap_remove(output) })
}

/// The phone only listens while a program records from the cable, as a built-in microphone would.
async fn microphone(phone: &Phone, session: Session) -> Result<()> {
    let cable = find_cable().context(NO_CABLE)?;
    loop {
        while !sound::in_use(&cable.records)? {
            sleep(LOOK_EVERY).await;
        }
        tracing::info!("a program records from {}, so the phone listens", cable.records.name);
        let player = Player::open(Output::Device(cable.plays.id.clone()), PHONE_SOUND, WAITING).await?;
        let (_capture, sound) = Capture::microphone(phone, &session).await?;
        tokio::select! {
            played = player.play(sound.recv) => match End::of(played)? {
                End::Stopped => return Ok(()),
                End::Untaken => {
                    tracing::info!("the phone listened for nobody and stopped, so it is asked anew");
                    continue;
                }
            },
            unused = unused(&cable.records) => unused?,
        }
        tracing::info!("nothing records from the cable now, so the phone stops listening");
    }
}

/// Waits until no program has recorded from `end` for a while.
async fn unused(end: &Endpoint) -> Result<()> {
    let mut used = Instant::now();
    while used.elapsed() < STAY_ON_FOR {
        sleep(LOOK_EVERY).await;
        if sound::in_use(end)? {
            used = Instant::now();
        }
    }
    Ok(())
}

/// The phone films only while a program asks for its pictures.
async fn camera(phone: &Phone, session: Session) -> Result<()> {
    let feed = Feed::new().context(NO_CAMERA)?;
    let peer = session.peer();
    'filming: loop {
        while !feed.in_use(LOOKED_WITHIN) {
            sleep(LOOK_EVERY).await;
        }
        tracing::info!("a program looks at the camera, so the phone films");
        let shown = Shown::new(phone, &peer);
        let mut filming = Filming::start(phone, &session, CAMERA).await?;
        let mut used = Instant::now();
        while used.elapsed() < STAY_ON_FOR {
            tokio::select! {
                picture = filming.pictures.recv() => match picture {
                    Some(picture) => feed.show(&nv12(&picture.bytes, CAMERA)),
                    None => {
                        feed.clear();
                        match filming.why().await? {
                            End::Stopped => return Ok(()),
                            End::Untaken => {
                                tracing::info!("the phone filmed for nobody and stopped, so it is asked anew");
                                continue 'filming;
                            }
                        }
                    }
                },
                () = sleep(LOOK_EVERY) => {}
            }
            if feed.in_use(LOOKED_WITHIN) {
                used = Instant::now();
            }
        }
        drop((filming, shown));
        // After the last picture, so that none stays.
        feed.clear();
        tracing::info!("nothing looks at the camera now, so the phone stops filming");
    }
}

/// The tray and the taskbar say that the phone films until this is dropped.
struct Shown(AppHandle);

impl Shown {
    fn new(phone: &Phone, peer: &PeerId) -> Self {
        tray::phone_films(&phone.app, Some(&phone.name(peer)));
        Self(phone.app.clone())
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        tray::phone_films(&self.0, None);
    }
}
