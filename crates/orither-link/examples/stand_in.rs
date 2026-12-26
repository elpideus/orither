//! A phone that is not there, for trying a computer's Orither without one: it links with
//! the computer, answers for the features below, and leaves what it heard and saw as
//! files in its folder. Nothing in it reaches anybody.
//!
//! `cargo run -p orither-link --example stand_in -- <folder> <step>...`, where the steps are
//!
//! - `link <data folder>`: links with the Orither whose data that is, once, as its setup does over
//!   a cable. Orither must not be running, and connects when it is started after that.
//! - `call <seconds>`: has a call go on, whose other end is a tone of 440 Hz. What the
//!   computer says into it goes to `call.wav`.
//! - `ring <seconds>`: rings that long, or until the computer answers or declines. An answered
//!   call goes on for the rest of the time, or until the computer hangs up.
//! - `wait <seconds>`: only answers. What the computer plays goes to `speaker.wav`, and a
//!   microphone it asks for hears a tone of 660 Hz. A camera it asks for films `camera.h264`
//!   over and over: 30 pictures a second, each after an access unit delimiter. A file `stop`
//!   in the folder ends that, as if another app had taken the camera. A file `stop-kept` does as
//!   Stop on the phone: it holds, over restarts too, until the computer or a file `allow` lifts it.
//!   The phone's screen, and every app opened in a window, shows `phone.h264` of 1080 by 2400.
//! - `screens <screen> <seconds>`: looks at one of the computer's screens, from 0. Its pictures
//!   go to `screen.h264`.
//! - `move <dx> <dy>` and `pinch <scale>`: a finger on the trackpad, and two that end that many
//!   times as far apart, in the small steps a phone sends.
//! - `second <taps>`: is a second screen while the steps after it go on, and taps on it:
//!   `[[<milliseconds>, <x>, <y>, <milliseconds down>]...]`, x and y from 0 to 1.
//! - `ask <feature> <method> <json>`: any call, and `say` any notice.
//! - `unlink`: forgets the computer, which hears of it as the two connect again.
//! - `after <milliseconds> <feature> <method> <json>`: that notice so much later, while the steps
//!   after it go on, as a finger on the trackpad while the phone waits for an answer.
//!
//! It has one app, whose icon it refuses. While a file `silent` is in the folder it neither sends nor
//! refuses it, as a phone that hangs.
//!
//! `called <name>` before the steps gives it a name, to tell two of them apart, and `helper-off` after
//! that answers as a phone whose helper does not run.
//!
//! Its storage is the folder `files` in its own, if there is one: the computer lists it, reads it and
//! deletes from it, a second for each file. A file `copied` is what stands behind anything it says
//! was copied on it (`say clipboard changed ...`). A file `answers` has answers in place of its own, as
//! `{"screen/foreground": {...}}`, to try what an odd phone would say.

use std::{
    collections::HashMap,
    env,
    f64::consts::TAU,
    fs::File,
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use orither_link::{Device, DeviceKind, Duplex, Event, IncomingCall, IncomingStream, Node, NodeConfig, SendStream, Session, video};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::{Instant, MissedTickBehavior, interval, sleep, timeout},
};

const CALL: &str = "stand-in-call";
const STORAGE: &str = "/stand-in";
const LINKS_WITHIN: Duration = Duration::from_secs(20);
const PIECE: Duration = Duration::from_millis(20);
/// A phone says once a frame where its fingers are.
const STEP: Duration = Duration::from_millis(16);
const STEPS: u32 = 40;

/// A file of raw 16-bit sound that players open.
struct Wav {
    file: File,
    rate: u32,
    channels: u16,
    size: u32,
}

impl Wav {
    fn create(path: &Path, rate: u32, channels: u16) -> Result<Self> {
        let mut file = File::create(path)?;
        file.write_all(&[0; 44])?;
        Ok(Self { file, rate, channels, size: 0 })
    }

    /// Adds sound, and keeps the header true, so that the file is whole whenever this ends.
    fn add(&mut self, sound: &[u8]) -> Result<()> {
        self.file.write_all(sound)?;
        self.size += sound.len() as u32;
        let frame = self.channels * 2;
        let mut header = Vec::with_capacity(44);
        header.extend(b"RIFF");
        header.extend((36 + self.size).to_le_bytes());
        header.extend(b"WAVEfmt ");
        header.extend(16u32.to_le_bytes());
        header.extend(1u16.to_le_bytes());
        header.extend(self.channels.to_le_bytes());
        header.extend(self.rate.to_le_bytes());
        header.extend((self.rate * u32::from(frame)).to_le_bytes());
        header.extend(frame.to_le_bytes());
        header.extend(16u16.to_le_bytes());
        header.extend(b"data");
        header.extend(self.size.to_le_bytes());
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&header)?;
        self.file.seek(SeekFrom::End(0))?;
        Ok(())
    }
}

/// Sends a tone at the pace it plays, until the computer takes no more.
async fn tone(mut to: SendStream, hertz: f64, rate: u32, channels: u16) {
    let frames = rate as usize * PIECE.as_millis() as usize / 1000;
    let (mut at, mut due) = (0u64, interval(PIECE));
    due.set_missed_tick_behavior(MissedTickBehavior::Burst);
    loop {
        due.tick().await;
        let mut piece = Vec::with_capacity(frames * channels as usize * 2);
        for _ in 0..frames {
            let level = (TAU * hertz * at as f64 / f64::from(rate)).sin() * 0.3 * f64::from(i16::MAX);
            (0..channels).for_each(|_| piece.extend((level as i16).to_le_bytes()));
            at += 1;
        }
        if to.write_all(&piece).await.is_err() {
            return;
        }
    }
}

/// Films a video again and again, paced as a phone does, until the computer takes no more or `stops` says so.
async fn film(video: &[u8], (width, height): (u32, u32), stops: impl Fn() -> bool, stream: Duplex) -> Result<()> {
    const DELIMITER: [u8; 5] = [0, 0, 0, 1, 9];
    const KEY: [u8; 5] = [0, 0, 0, 1, 0x67];
    let starts: Vec<usize> = video.windows(5).enumerate().filter(|(_, bytes)| *bytes == DELIMITER).map(|(at, _)| at).collect();
    let ends = starts.iter().skip(1).copied().chain([video.len()]);
    let pictures: Vec<&[u8]> = starts.iter().zip(ends).map(|(&from, to)| &video[from..to]).collect();
    let (mut lens, source) = tokio::io::duplex(1 << 20);
    let filming = async move {
        lens.write_all(&video::H264).await?;
        lens.write_all(&video::session(width, height)).await?;
        let (mut due, began) = (interval(Duration::from_secs(1) / 30), Instant::now());
        for picture in pictures.iter().cycle() {
            due.tick().await;
            if stops() {
                break;
            }
            let key = picture.windows(5).take(64).any(|bytes| bytes == KEY);
            lens.write_all(&video::packet(false, key, began.elapsed().as_micros() as u64, picture)).await?;
        }
        Ok(())
    };
    // The video ends once all of it is on its way.
    let (filmed, sent) = tokio::join!(filming, video::send_paced(source, stream));
    sent.and(filmed)
}

async fn keep(stream: &mut orither_link::RecvStream, mut file: Wav, what: &str) -> Result<()> {
    let mut buffer = vec![0; 64 * 1024];
    while let Some(read) = stream.read(&mut buffer).await? {
        file.add(&buffer[..read])?;
    }
    println!("{what} ended after {} bytes", file.size);
    Ok(())
}

struct Phone {
    folder: PathBuf,
    helper: bool,
    /// The state of the call going on, if there is one.
    call: Mutex<Option<&'static str>>,
    /// What each capture the computer started was asked for.
    captures: Mutex<HashMap<u64, Vec<String>>>,
    node: Node,
}

impl Phone {
    /// Where what the computer calls `path` is here.
    fn local(&self, path: &str) -> PathBuf {
        let within = Path::new(path.trim_start_matches(STORAGE)).components();
        let names = within.filter(|part| matches!(part, std::path::Component::Normal(_)));
        self.folder.join("files").join(names.collect::<PathBuf>())
    }

    /// Whether somebody stopped the camera here, which a file keeps.
    fn is_stopped(&self) -> bool {
        self.folder.join("stopped").exists()
    }

    fn tell(&self, method: &str, body: Value) {
        println!("the phone says {method} {body}");
        if let Some(session) = self.node.any_session() {
            let _ = session.notify("hardware", method, body);
        }
    }

    fn stops(&self, capture: &Value) -> bool {
        if std::fs::remove_file(self.folder.join("stop")).is_ok() {
            return true;
        }
        let kept = std::fs::rename(self.folder.join("stop-kept"), self.folder.join("stopped")).is_ok();
        if kept {
            self.tell("stopped", json!({ "what": "camera", "session": capture }));
        }
        kept
    }

    fn allow(&self) {
        if std::fs::remove_file(self.folder.join("stopped")).is_ok() {
            self.tell("resumed", json!({ "what": "camera" }));
        }
    }

    fn calls(&self) -> Value {
        let call = self.call.lock().unwrap().map(|state| {
            let rings = state == "ringing";
            json!({
                "id": CALL, "source": "cellular", "app": "", "appLabel": "Phone", "name": "Stand-in", "number": "000",
                "picture": false, "video": false, "state": state, "since": 0,
                "can": { "answer": rings, "decline": rings, "hangup": !rings },
            })
        });
        json!({ "calls": call.into_iter().collect::<Vec<_>>() })
    }

    /// The call goes on in this state, or is over.
    fn call_is(&self, state: Option<&'static str>) {
        *self.call.lock().unwrap() = state;
        if let Some(session) = self.node.any_session() {
            let _ = session.notify("calls", "changed", self.calls());
        }
    }

    fn answer(&self, call: &IncomingCall) -> Result<Value> {
        if let Ok(answers) = std::fs::read(self.folder.join("answers"))
            && let Some(answer) = serde_json::from_slice::<Value>(&answers)?.get(format!("{}/{}", call.feature, call.method))
        {
            return Ok(answer.clone());
        }
        Ok(match (call.feature.as_str(), call.method.as_str()) {
            ("calls", "list") => self.calls(),
            ("calls", method @ ("answer" | "decline" | "hangup")) => {
                println!("the computer says {method} {}", call.body);
                self.call_is((method == "answer").then_some("active"));
                Value::Null
            }
            ("helper", "status") => {
                json!({ "running": self.helper, "launch": "", "model": "Stand-in", "recovers": false, "watches": true })
            }
            ("apps", "list") => json!([{ "package": "stand.in", "label": "Stand-in" }]),
            ("notifications", "list") => json!([]),
            ("files", "roots") => json!([{ "name": "Internal storage", "path": STORAGE, "free": 1, "total": 2 }]),
            ("files", "list") => {
                let listed = std::fs::read_dir(self.local(call.body["path"].as_str().unwrap_or(STORAGE)))?.flatten();
                let entry = |file: std::fs::DirEntry| {
                    let (name, about) = (file.file_name().to_string_lossy().into_owned(), file.metadata().ok()?);
                    Some(json!({ "name": name, "path": format!("{STORAGE}/{name}"), "folder": about.is_dir(), "size": about.len(), "modified": 0, "mime": null }))
                };
                json!(listed.filter_map(entry).collect::<Vec<_>>())
            }
            ("files", "delete") => {
                println!("the computer deletes {}", call.body["path"]);
                std::thread::sleep(Duration::from_secs(1));
                std::fs::remove_file(self.local(call.body["path"].as_str().context("no path")?))?;
                Value::Null
            }
            ("screen", "status") => json!({ "running": self.helper, "launch": "" }),
            ("screen", "abilities") => json!({ "bitRate": true }),
            ("screen", "start") => {
                let options: Vec<String> = serde_json::from_value(call.body["options"].clone())?;
                println!("the computer asks for {options:?}");
                if self.is_stopped() && options.iter().any(|option| option == "video_source=camera") {
                    self.tell("stopped", json!({ "what": "camera", "session": null }));
                    bail!("Stopped on your phone. Turn the camera on again in Orither here, or on your phone.");
                }
                let mut captures = self.captures.lock().unwrap();
                let id = captures.len() as u64 + 1;
                captures.insert(id, options);
                json!(id)
            }
            ("screen", "stop") => {
                println!("the computer stops capture {}", call.body["session"]);
                Value::Null
            }
            ("notifications", "open") | ("screen", "move") => {
                println!("the computer asks for {}/{} {}", call.feature, call.method, call.body);
                Value::Null
            }
            ("hardware", "again") => {
                println!("the computer turned on again: {}", call.body);
                self.allow();
                json!(true)
            }
            (feature, method) => bail!("the stand-in has no {feature}/{method}"),
        })
    }

    async fn stream(self: Arc<Self>, incoming: IncomingStream) -> Result<()> {
        let Duplex { send, mut recv } = incoming.stream;
        match (incoming.feature.as_str(), incoming.method.as_str()) {
            ("calls", "audio") if self.helper => {
                println!("the computer takes the call's sound");
                let heard = Wav::create(&self.folder.join("call.wav"), 16_000, 1)?;
                tokio::select! {
                    () = tone(send, 440.0, 16_000, 1) => println!("the computer hears no more of the call"),
                    kept = keep(&mut recv, heard, "what the computer says") => kept?,
                }
            }
            ("speaker", "play") => {
                println!("the computer plays on the phone");
                keep(&mut recv, Wav::create(&self.folder.join("speaker.wav"), 48_000, 2)?, "what the computer plays").await?;
            }
            ("files", "read") | ("clipboard", "read") => {
                println!("the computer reads {}/{} {}", incoming.feature, incoming.method, incoming.body);
                let copied = || self.folder.join("copied");
                let mut file = tokio::fs::File::open(incoming.body["path"].as_str().map_or_else(copied, |path| self.local(path))).await?;
                let mut send = send;
                tokio::io::copy(&mut file, &mut send).await?;
                send.finish()?;
                let _ = send.stopped().await;
            }
            ("screen", "attach") => {
                let asked = self.captures.lock().unwrap().get(&incoming.body["session"].as_u64().unwrap_or(0)).cloned();
                let asked = asked.context("no such capture")?;
                if asked.iter().any(|option| option == "audio_source=mic") {
                    println!("the computer listens to the phone's microphone");
                    tone(send, 660.0, 48_000, 2).await;
                    println!("the computer listens no more");
                } else if asked.iter().any(|option| option == "video_source=camera") {
                    println!("the camera films");
                    let ended = film(&tokio::fs::read(self.folder.join("camera.h264")).await?, (1280, 720), || self.stops(&incoming.body["session"]), Duplex { send, recv }).await;
                    println!("the camera films no more: {ended:?}");
                } else if incoming.body["channel"] == 0 {
                    let ended = film(&tokio::fs::read(self.folder.join("phone.h264")).await?, (1080, 2400), || false, Duplex { send, recv }).await;
                    println!("the computer shows capture {} no more: {ended:?}", incoming.body["session"]);
                } else {
                    // What is clicked and typed there goes nowhere.
                    let mut buffer = [0; 1024];
                    while recv.read(&mut buffer).await?.is_some() {}
                }
            }
            ("apps", "icon") if self.folder.join("silent").exists() => {
                println!("the computer waits for an icon");
                std::future::pending::<()>().await;
            }
            (feature, method) => println!("the stand-in takes no {feature}/{method}"),
        }
        Ok(())
    }

    fn follow(self: Arc<Self>, event: Event) {
        match event {
            Event::Call(call) => match self.answer(&call) {
                Ok(body) => call.responder.ok(body),
                Err(err) => call.responder.err(err),
            },
            Event::Stream(stream) => {
                tokio::spawn(async move {
                    if let Err(err) = self.stream(stream).await {
                        println!("stream: {err:#}");
                    }
                });
            }
            Event::Connected(peer) => {
                println!("connected to {}", peer.device.name);
                if self.is_stopped() {
                    self.tell("stopped", json!({ "what": "camera", "session": null }));
                }
            }
            Event::Disconnected(_) => println!("disconnected"),
            Event::Notice { feature, method, body, .. } => println!("heard {feature}/{method} {body}"),
            _ => {}
        }
    }
}

/// Watches one of the computer's screens as the phone's app does.
async fn watch(session: &Session, folder: &Path, screen: u64, seconds: u64) -> Result<()> {
    println!("offer: {}", session.call("screens", "offer", json!({})).await?);
    let asked = Instant::now();
    let opened = session.call("screens", "open", json!({})).await?;
    println!("opened after {} ms: {opened}", asked.elapsed().as_millis());
    let body = json!({ "session": opened["session"], "screen": screen });
    session.notify("screens", "point", body.clone())?;
    let Duplex { mut send, mut recv } = session.open("screens", "video", body.clone()).await?;
    let (paced, codec) = video::start(&mut recv).await.context("no pictures came")?;
    println!("{} after {} ms", String::from_utf8_lossy(&codec), asked.elapsed().as_millis());
    let (mut into, mut packets) = tokio::io::duplex(1 << 20);
    let receiving = tokio::spawn(async move { video::receive(&mut recv, paced.then_some(&mut send), &mut into).await });
    let mut file = tokio::fs::File::create(folder.join("screen.h264")).await?;
    let (mut pictures, mut keys, mut skips) = (0u64, 0u64, 0u64);
    let until = Instant::now() + Duration::from_secs(seconds);
    loop {
        let mut header = [0; 12];
        match tokio::time::timeout_at(until, packets.read_exact(&mut header)).await {
            Err(_) => break,
            Ok(Err(_)) => {
                println!("the pictures ended");
                break;
            }
            Ok(Ok(_)) => {}
        }
        let number = |at: usize| u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]);
        if header == video::SKIPPED {
            skips += 1;
        } else if header[0] & 0x80 != 0 {
            println!("pictures of {}x{}", number(4), number(8));
        } else {
            let mut data = vec![0; number(8) as usize];
            packets.read_exact(&mut data).await?;
            file.write_all(&data).await?;
            pictures += u64::from(header[0] & 0x40 == 0);
            keys += u64::from(header[0] & 0x20 != 0);
        }
    }
    println!("{pictures} pictures, {keys} key, {skips} skips");
    receiving.abort();
    session.notify("screens", "close", body)
}

/// Makes this phone the computer's second screen, and taps on it when `taps` say.
async fn second(session: Session, taps: Vec<(u64, f64, f64, u64)>) -> Result<()> {
    let began = Instant::now();
    let started = session.call("monitor", "start", json!({ "width": 1920, "height": 1080, "density": 160 })).await?;
    println!("a second screen after {} ms: {started}", began.elapsed().as_millis());
    let Duplex { mut send, mut recv } = session.open("monitor", "video", started.clone()).await?;
    let (paced, _) = video::start(&mut recv).await.context("no pictures came")?;
    tokio::spawn(async move { video::receive(&mut recv, paced.then_some(&mut send), &mut tokio::io::sink()).await });
    let mut input = session.open("monitor", "input", started).await?.send;
    // Down and up as in `orither_monitor::record`: the kind, the place and the pressure.
    let record = |kind: u8, x: f64, y: f64| {
        let [x, y] = [x, y].map(|at| ((at * 65535.0) as u16).to_be_bytes());
        [kind, 0, 0, 0, x[0], x[1], y[0], y[1], 128, 0, 0, 0, 0, 0, 0, 0]
    };
    for (at, x, y, down) in taps {
        tokio::time::sleep_until(began + Duration::from_millis(at)).await;
        input.write_all(&record(1, x, y)).await?;
        sleep(Duration::from_millis(down)).await;
        input.write_all(&record(3, x, y)).await?;
        println!("tapped the second screen at {x}, {y}");
    }
    std::future::pending().await
}

async fn session(node: &Node) -> Result<Session> {
    timeout(Duration::from_secs(60), async {
        loop {
            if let Some(session) = node.any_session() {
                return session;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .context("the computer never connected")
}

/// Links `phone` with the Orither whose data is in `folder`, and returns that one's name.
async fn link(phone: &Node, folder: &Path) -> Result<String> {
    let folder = folder.canonicalize().with_context(|| format!("{} is no folder yet: start Orither once", folder.display()))?;
    ensure!(!is_somebodys_own(&folder), "that is the Orither somebody uses on this computer");
    // The port it keeps to, which nobody else has while it runs.
    if let Some(port) = std::fs::read_to_string(folder.join("port")).ok().and_then(|port| port.trim().parse::<u16>().ok()) {
        ensure!(std::net::UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, port)).is_ok(), "that Orither is running: close it first");
    }
    let device = Device { name: "Computer".into(), kind: DeviceKind::Desktop };
    let (computer, mut events) = Node::start(NodeConfig { data_dir: folder, device, offline: true }).await?;
    let linked = async {
        let linking = computer.start_linking();
        let (near, far) = tokio::io::duplex(1 << 16);
        let (at_computer, at_phone) = tokio::join!(computer.add_cable(near), phone.add_cable(far));
        at_computer.and(at_phone)?;
        let peer = phone.join(&linking.key(&phone.id())?).await?;
        while !matches!(events.recv().await.context("the computer's side ended")?, Event::Paired(_)) {}
        anyhow::Ok(peer.device.name)
    };
    let linked = timeout(LINKS_WITHIN, linked).await;
    // Whatever came of it, Orither can have its folder back.
    computer.shutdown().await;
    linked.context("the two did not link")?
}

/// Whether `folder` is where Orither keeps its data for whoever uses this computer. In the Windows
/// test machine that is the one to link with.
fn is_somebodys_own(folder: &Path) -> bool {
    const OWN: &str = ".local/share/dev.orither.desktop";
    // Also where a link leads there, and where a test has given itself another home.
    let linked_to = env::home_dir().and_then(|home| home.join(OWN).canonicalize().ok());
    cfg!(unix) && (linked_to.is_some_and(|own| folder.starts_with(own)) || folder.to_string_lossy().contains(&format!("/{OWN}")))
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let folder = PathBuf::from(args.next().context("usage: stand_in <folder> <step>...")?);
    std::fs::create_dir_all(&folder)?;
    let mut steps = args.peekable();
    let called = steps.next_if_eq("called").map(|_| steps.next().context("called what?")).transpose()?;
    let helper = steps.next_if_eq("helper-off").is_none();
    let device = Device { name: called.unwrap_or_else(|| "Stand-in".into()), kind: DeviceKind::Phone };
    let (node, mut events) = Node::start(NodeConfig { data_dir: folder.clone(), device, offline: false }).await?;
    let phone = Arc::new(Phone { folder, helper, call: Mutex::default(), captures: Mutex::default(), node: node.clone() });
    let answering = phone.clone();
    tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            answering.clone().follow(event);
        }
    });
    let allowing = phone.clone();
    tokio::spawn(async move {
        loop {
            sleep(Duration::from_millis(200)).await;
            if std::fs::remove_file(allowing.folder.join("allow")).is_ok() {
                allowing.allow();
            }
        }
    });
    while let Some(step) = steps.next() {
        let mut next = || steps.next().with_context(|| format!("{step} needs more"));
        match step.as_str() {
            "link" => println!("linked with {}", link(&node, Path::new(&next()?)).await?),
            "call" | "ring" => {
                let ends = Duration::from_secs(next()?.parse()?);
                session(&node).await?;
                phone.call_is(Some(if step == "call" { "active" } else { "ringing" }));
                let began = Instant::now();
                while began.elapsed() < ends && phone.call.lock().unwrap().is_some() {
                    sleep(Duration::from_millis(50)).await;
                }
                phone.call_is(None);
                sleep(Duration::from_secs(1)).await;
            }
            "wait" => {
                let seconds = next()?.parse()?;
                session(&node).await?;
                sleep(Duration::from_secs(seconds)).await;
            }
            "screens" => {
                let (screen, seconds) = (next()?.parse()?, next()?.parse()?);
                if let Err(err) = watch(&session(&node).await?, &phone.folder, screen, seconds).await {
                    println!("screens: {err:#}");
                }
            }
            "move" => {
                let (dx, dy): (f64, f64) = (next()?.parse()?, next()?.parse()?);
                let session = session(&node).await?;
                for _ in 0..STEPS {
                    session.notify("input", "move", json!({ "dx": dx / f64::from(STEPS), "dy": dy / f64::from(STEPS) }))?;
                    sleep(STEP).await;
                }
            }
            "pinch" => {
                let scale: f64 = next()?.parse()?;
                let session = session(&node).await?;
                for step in 1..=STEPS {
                    let now = scale.powf(f64::from(step) / f64::from(STEPS));
                    session.notify("input", "pinch", json!({ "scale": now }))?;
                    sleep(STEP).await;
                }
                // A phone's fingers rest a moment, and say nothing meanwhile.
                sleep(Duration::from_millis(400)).await;
                session.notify("input", "pinch", json!({ "end": true, "done": true }))?;
            }
            "after" => {
                let wait = Duration::from_millis(next()?.parse()?);
                let (feature, method, body) = (next()?, next()?, serde_json::from_str::<Value>(&next()?)?);
                let session = session(&node).await?;
                tokio::spawn(async move {
                    sleep(wait).await;
                    println!("{feature}/{method} {body}: {:?}", session.notify(&feature, &method, body.clone()));
                });
            }
            "unlink" => {
                let computer = session(&node).await?.peer();
                node.unpair(&computer)?;
                sleep(Duration::from_secs(10)).await;
            }
            "second" => {
                let taps = serde_json::from_str(&next()?)?;
                let session = session(&node).await?;
                tokio::spawn(async move {
                    if let Err(err) = second(session, taps).await {
                        println!("second screen: {err:#}");
                    }
                });
            }
            "ask" | "say" => {
                let (feature, method, body) = (next()?, next()?, serde_json::from_str(&next()?)?);
                let session = session(&node).await?;
                if step == "say" {
                    session.notify(&feature, &method, body)?;
                } else {
                    match session.call(&feature, &method, body).await {
                        Ok(answer) => println!("{feature}/{method}: {answer}"),
                        Err(err) => println!("{feature}/{method} failed: {err:#}"),
                    }
                }
            }
            other => bail!("no step {other}"),
        }
    }
    // The last notices are still on their way.
    sleep(Duration::from_millis(200)).await;
    node.shutdown().await;
    Ok(())
}
