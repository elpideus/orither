//! The Wireless Monitor spike: opens a virtual monitor through the portal, checks that its
//! size follows the caps, encodes it with each encoder while measuring cost and latency,
//! and puts touch and pointer on it over libei. Run it inside the nested session only:
//!
//!     tools/testbed/monitor.sh start
//!     tools/testbed/monitor.sh allow dev.orither.desktop
//!     tools/testbed/monitor.sh run target/release/examples/spike --size 2560x1600 --encoders nvenc,valp,x264
//!
//! Options: --size WxH (repeatable), --encoders a,b,c, --seconds N, --kbps K, --fps F,
//! --dump DIR (writes each run's H.264), --touch, --board (starts board.py on the monitor),
//! --resize WxH (renegotiates mid-run), --hold N (keeps the monitor N seconds at the end).

use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use orither_monitor::{
    capture::{self, Capture, Encoder, Settings},
    input::{Eis, Gesture},
    portal::{Options, Portal},
};

struct Args {
    app_id: String,
    sizes: Vec<(u32, u32)>,
    encoders: Vec<Encoder>,
    seconds: u64,
    kbps: u32,
    fps: u32,
    dump: Option<PathBuf>,
    touch: bool,
    board: bool,
    resize: Option<(u32, u32)>,
    hold: u64,
    /// Also measure the source with no encoder.
    raw: bool,
}

fn size(text: &str) -> Result<(u32, u32)> {
    let (w, h) = text.split_once('x').context("sizes are WxH")?;
    Ok((w.parse()?, h.parse()?))
}

fn args() -> Result<Args> {
    let mut args = Args {
        app_id: "dev.orither.desktop".into(),
        sizes: Vec::new(),
        encoders: Vec::new(),
        seconds: 10,
        kbps: 20_000,
        fps: 60,
        dump: None,
        touch: false,
        board: false,
        resize: None,
        hold: 0,
        raw: false,
    };
    let mut given = std::env::args().skip(1);
    while let Some(flag) = given.next() {
        let mut value = || given.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--app-id" => args.app_id = value()?,
            "--size" => args.sizes.push(size(&value()?)?),
            "--encoders" => {
                for name in value()?.split(',') {
                    if name == "raw" {
                        args.raw = true;
                        continue;
                    }
                    args.encoders.push(Encoder::by_name(name).with_context(|| format!("no encoder {name}"))?);
                }
            }
            "--seconds" => args.seconds = value()?.parse()?,
            "--kbps" => args.kbps = value()?.parse()?,
            "--fps" => args.fps = value()?.parse()?,
            "--dump" => args.dump = Some(value()?.into()),
            "--touch" => args.touch = true,
            "--board" => args.board = true,
            "--resize" => args.resize = Some(size(&value()?)?),
            "--hold" => args.hold = value()?.parse()?,
            other => bail!("unknown option {other}"),
        }
    }
    if args.sizes.is_empty() {
        args.sizes.push((1920, 1200));
    }
    Ok(args)
}

/// CPU time of a process in seconds, from /proc/PID/stat.
fn cpu_seconds(pid: &str) -> Option<f64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    let ticks: f64 = fields.get(11)?.parse::<f64>().ok()? + fields.get(12)?.parse::<f64>().ok()?;
    // SAFETY: sysconf has no preconditions.
    Some(ticks / unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64)
}

/// monitor.sh passes the nested KWin's pid: its environ is unreadable, so it is hard to find.
fn kwin_pid() -> Option<String> {
    std::env::var("ORITHER_KWIN_PID").ok().filter(|pid| !pid.is_empty())
}

/// GPU time this process used per DRM engine, in nanoseconds (from /proc/self/fdinfo).
fn drm_engines() -> HashMap<String, u64> {
    let mut seen = HashMap::new();
    let mut clients = std::collections::HashSet::new();
    let Ok(entries) = fs::read_dir("/proc/self/fdinfo") else { return seen };
    for entry in entries.flatten() {
        let Ok(info) = fs::read_to_string(entry.path()) else { continue };
        let field = |name: &str| info.lines().find_map(|line| line.strip_prefix(name).map(|rest| rest.trim().to_owned()));
        let (Some(driver), Some(client)) = (field("drm-driver:"), field("drm-client-id:")) else { continue };
        // Several fds can share one DRM client.
        if !clients.insert((driver.clone(), client)) {
            continue;
        }
        for line in info.lines() {
            if let Some(rest) = line.strip_prefix("drm-engine-")
                && let Some((engine, value)) = rest.split_once(':')
                    && let Some(ns) = value.trim().strip_suffix(" ns").and_then(|ns| ns.trim().parse::<u64>().ok()) {
                        *seen.entry(format!("{driver}/{engine}")).or_default() += ns;
                    }
        }
    }
    seen
}

/// Samples NVIDIA's GPU and encoder utilization every 250 ms while it runs.
struct NvidiaSampler {
    child: Child,
    samples: Arc<Mutex<Vec<(u32, u32)>>>,
}

impl NvidiaSampler {
    fn start() -> Option<Self> {
        let mut child = Command::new("nvidia-smi")
            .args(["--query-gpu=utilization.gpu,utilization.encoder", "--format=csv,noheader,nounits", "-lms", "250"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let samples = Arc::new(Mutex::new(Vec::new()));
        let out = child.stdout.take()?;
        let theirs = samples.clone();
        thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let mut parts = line.split(',').map(|part| part.trim().parse::<u32>().unwrap_or(0));
                if let (Some(gpu), Some(encoder)) = (parts.next(), parts.next()) {
                    theirs.lock().unwrap().push((gpu, encoder));
                }
            }
        });
        Some(Self { child, samples })
    }

    fn mean(&mut self) -> (f64, f64) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let samples = self.samples.lock().unwrap();
        let n = samples.len().max(1) as f64;
        (samples.iter().map(|s| s.0 as f64).sum::<f64>() / n, samples.iter().map(|s| s.1 as f64).sum::<f64>() / n)
    }
}

fn percentile(values: &mut [u32], p: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_unstable();
    values[((values.len() - 1) as f64 * p).round() as usize] as f64 / 1000.0
}

/// The virtual output's geometry, as KWin reports it.
fn outputs() -> String {
    let out = Command::new("kscreen-doctor").arg("-o").output().map(|out| String::from_utf8_lossy(&out.stdout).into_owned());
    let text = out.unwrap_or_default();
    let clean: String = text.split('\x1b').map(|part| part.split_once('m').map_or(part, |(_, rest)| rest)).collect();
    let mut summary = Vec::new();
    let mut name = String::new();
    for line in clean.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Output: ") {
            name = rest.split_whitespace().nth(1).unwrap_or_default().to_owned();
        } else if let Some(geometry) = line.strip_prefix("Geometry: ") {
            summary.push(format!("{name} {geometry}"));
        } else if let Some(scale) = line.strip_prefix("Scale: ") {
            summary.push(format!("scale {scale}"));
        }
    }
    summary.join(", ")
}

fn run(portal: &Portal, started: &orither_monitor::portal::Started, args: &Args, encoder: Encoder, (width, height): (u32, u32)) -> Result<()> {
    let stream = &started.streams[0];
    let settings = Settings { width, height, fps: args.fps, kbps: args.kbps, encoder };
    let mut nvidia = NvidiaSampler::start();
    thread::sleep(Duration::from_secs(2));
    let idle = nvidia.as_mut().map(|sampler| sampler.mean());
    let mut nvidia = NvidiaSampler::start();
    let kwin = kwin_pid();
    let started_at = Instant::now();
    let mut capture = match Capture::start(portal.pipewire(&started.session)?, stream.node, stream.serial, &settings) {
        Ok(capture) => capture,
        Err(err) => {
            println!("{{\"encoder\":\"{}\",\"size\":\"{width}x{height}\",\"error\":{:?}}}", encoder.short(), format!("{err:#}"));
            return Ok(());
        }
    };
    let setup_ms = started_at.elapsed().as_millis();
    // Let negotiation and the first pictures settle before measuring.
    let mut dump = match &args.dump {
        Some(dir) => {
            fs::create_dir_all(dir)?;
            Some(fs::File::create(dir.join(format!("{}-{width}x{height}.h264", encoder.short())))?)
        }
        None => None,
    };
    let warm = Instant::now();
    while warm.elapsed() < Duration::from_secs(1) {
        if let Some(frame) = capture.next(Duration::from_millis(100))?
            && let Some(file) = dump.as_mut() {
                file.write_all(&frame.data)?;
            }
    }
    let geometry = outputs();
    let caps = capture.timings.lock().unwrap().caps.take();
    *capture.timings.lock().unwrap() = capture::Timings { caps, ..Default::default() };
    let (cpu_before, kwin_before, gpu_before) = (cpu_seconds("self"), kwin.as_deref().and_then(cpu_seconds), drm_engines());
    let measuring = Instant::now();
    let total = Duration::from_secs(args.seconds);
    let (mut key_asked, mut key_seen_after) = (None::<Instant>, None::<u128>);
    let mut halved = false;
    let mut bytes_halves = [0u64; 2];
    while measuring.elapsed() < total {
        let Some(frame) = capture.next(Duration::from_millis(100))? else { continue };
        if let Some(file) = dump.as_mut() {
            file.write_all(&frame.data)?;
        }
        bytes_halves[halved as usize] += frame.data.len() as u64;
        // A quarter in: ask for a key frame, as the pacer will after skipping.
        if key_asked.is_none() && measuring.elapsed() > total / 4 {
            capture.key_frame();
            key_asked = Some(Instant::now());
        } else if let (Some(asked), None, true) = (key_asked, key_seen_after, frame.key) {
            key_seen_after = Some(asked.elapsed().as_micros());
        }
        // Halfway: halve the bit rate while playing.
        if !halved && measuring.elapsed() > total / 2 {
            capture.set_kbps(args.kbps / 2);
            halved = true;
        }
    }
    let elapsed = measuring.elapsed().as_secs_f64();
    let cpu = cpu_before.zip(cpu_seconds("self")).map(|(a, b)| (b - a) / elapsed * 100.0);
    let kwin_cpu = kwin_before.zip(kwin.as_deref().and_then(cpu_seconds)).map(|(a, b)| (b - a) / elapsed * 100.0);
    let gpu_after = drm_engines();
    let gpu: Vec<String> = gpu_after
        .iter()
        .filter_map(|(engine, after)| {
            let busy = (after - gpu_before.get(engine).copied().unwrap_or(0)) as f64 / (elapsed * 1e9) * 100.0;
            (busy > 0.05).then(|| format!("{engine} {busy:.1}%"))
        })
        .collect();
    let nv = nvidia.as_mut().map(|sampler| sampler.mean());
    let mut timings = capture.timings.lock().unwrap();
    let frames = timings.frames;
    let caps = timings.caps.clone().unwrap_or_default();
    let (encode_median, encode_p95, encode_max) =
        (percentile(&mut timings.encode_us, 0.5), percentile(&mut timings.encode_us, 0.95), percentile(&mut timings.encode_us, 1.0));
    let (pipe_median, pipe_p95) = (percentile(&mut timings.pipeline_us, 0.5), percentile(&mut timings.pipeline_us, 0.95));
    let half = elapsed / 2.0;
    println!(
        "{{\"encoder\":\"{enc}\",\"size\":\"{width}x{height}\",\"outputs\":{geometry:?},\"caps\":{caps:?},\"setup_ms\":{setup_ms},\
         \"fps\":{fps:.1},\"encode_ms\":{{\"median\":{encode_median:.2},\"p95\":{encode_p95:.2},\"max\":{encode_max:.2}}},\
         \"pipeline_ms\":{{\"median\":{pipe_median:.2},\"p95\":{pipe_p95:.2}}},\"kbps_first_half\":{k1:.0},\"kbps_second_half\":{k2:.0},\
         \"keys\":{keys},\"key_after_request_ms\":{key:?},\"cpu_percent\":{cpu:.1},\"kwin_cpu_percent\":{kwin_cpu:.1},\
         \"drm_engines\":{gpu:?},\"nvidia_gpu_encoder_percent\":{nv:?},\"nvidia_idle\":{idle:?}}}",
        enc = encoder.short(),
        fps = frames as f64 / elapsed,
        k1 = bytes_halves[0] as f64 * 8.0 / 1000.0 / half,
        k2 = bytes_halves[1] as f64 * 8.0 / 1000.0 / half,
        keys = timings.keys,
        key = key_seen_after.map(|us| us as f64 / 1000.0),
        cpu = cpu.unwrap_or(-1.0),
        kwin_cpu = kwin_cpu.unwrap_or(-1.0),
    );
    drop(timings);
    if let Some(next) = args.resize {
        // Renegotiating means a new pipeline on the same node: KWin follows the new caps.
        drop(capture);
        let settings = Settings { width: next.0, height: next.1, ..settings };
        let mut again = Capture::start(portal.pipewire(&started.session)?, stream.node, stream.serial, &settings)?;
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until {
            again.next(Duration::from_millis(100))?;
        }
        println!("{{\"resized_to\":\"{}x{}\",\"outputs\":{:?},\"caps\":{:?}}}", next.0, next.1, outputs(), again.timings.lock().unwrap().caps);
    }
    Ok(())
}

/// What KWin delivers with no encoder: the source's rate and the readback's cost alone.
fn raw(portal: &Portal, started: &orither_monitor::portal::Started, args: &Args, (width, height): (u32, u32)) -> Result<()> {
    use gstreamer::{self as gst, prelude::*};
    let stream = &started.streams[0];
    let fd = portal.pipewire(&started.session)?;
    let target = stream.serial.map_or(format!("path={}", stream.node), |serial| format!("target-object={serial}"));
    let pipeline = gst::parse::launch(&format!(
        "pipewiresrc fd={} {target} always-copy=false do-timestamp=true ! video/x-raw,width={width},height={height},max-framerate={}/1 ! fakesink name=sink sync=false",
        std::os::fd::AsRawFd::as_raw_fd(&fd),
        args.fps
    ))?;
    let bin = pipeline.clone().downcast::<gst::Bin>().unwrap();
    let count = Arc::new(Mutex::new(0u64));
    let counted = count.clone();
    bin.by_name("sink").unwrap().static_pad("sink").unwrap().add_probe(gst::PadProbeType::BUFFER, move |_, _| {
        *counted.lock().unwrap() += 1;
        gst::PadProbeReturn::Ok
    });
    pipeline.set_state(gst::State::Playing)?;
    thread::sleep(Duration::from_secs(2));
    let kwin = kwin_pid();
    let (cpu_before, kwin_before, frames_before) = (cpu_seconds("self"), kwin.as_deref().and_then(cpu_seconds), *count.lock().unwrap());
    let measuring = Instant::now();
    thread::sleep(Duration::from_secs(args.seconds));
    let elapsed = measuring.elapsed().as_secs_f64();
    let frames = *count.lock().unwrap() - frames_before;
    let cpu = cpu_before.zip(cpu_seconds("self")).map(|(a, b)| (b - a) / elapsed * 100.0);
    let kwin_cpu = kwin_before.zip(kwin.as_deref().and_then(cpu_seconds)).map(|(a, b)| (b - a) / elapsed * 100.0);
    pipeline.set_state(gst::State::Null)?;
    println!(
        "{{\"encoder\":\"raw\",\"size\":\"{width}x{height}\",\"fps\":{:.1},\"cpu_percent\":{:.1},\"kwin_cpu_percent\":{:.1}}}",
        frames as f64 / elapsed,
        cpu.unwrap_or(-1.0),
        kwin_cpu.unwrap_or(-1.0)
    );
    Ok(())
}

/// ConnectToEIS works once per session, so the connection is kept for every test.
fn connect_eis(portal: &Portal, started: &orither_monitor::portal::Started) -> Result<Eis> {
    let mapping_id = started.streams[0].mapping_id.clone().context("the stream has no mapping_id")?;
    Eis::connect(portal.eis(&started.session)?, "orither-spike", &mapping_id)
}

fn touch(eis: &mut Eis) -> Result<()> {
    // Take in whatever changed since: a resize replaces the device.
    eis.dispatch(Duration::from_millis(200))?;
    let began = Instant::now();
    let region = eis.ready_within(Duration::from_secs(5))?;
    println!("{{\"eis_ready_ms\":{},\"region\":\"{region:?}\",\"all_regions\":{:?}}}", began.elapsed().as_millis(), eis.describe());
    let mut sent = 0;
    for (x, y) in [(0.25f32, 0.25f32), (0.75, 0.75)] {
        sent += eis.send(Gesture::TouchDown { slot: 0, x, y })? as u32;
        for step in 1..=10 {
            let t = step as f32 / 10.0;
            sent += eis.send(Gesture::TouchMove { slot: 0, x: x + 0.1 * t, y })? as u32;
            eis.dispatch(Duration::from_millis(8))?;
        }
        sent += eis.send(Gesture::TouchUp { slot: 0 })? as u32;
        eis.dispatch(Duration::from_millis(50))?;
    }
    // Two fingers at once.
    sent += eis.send(Gesture::TouchDown { slot: 0, x: 0.1, y: 0.9 })? as u32;
    sent += eis.send(Gesture::TouchDown { slot: 1, x: 0.9, y: 0.1 })? as u32;
    eis.dispatch(Duration::from_millis(30))?;
    sent += eis.send(Gesture::TouchUp { slot: 0 })? as u32;
    sent += eis.send(Gesture::TouchUp { slot: 1 })? as u32;
    // The pen as an absolute pointer, with a click.
    sent += eis.send(Gesture::PointerMove { x: 0.5, y: 0.5 })? as u32;
    sent += eis.send(Gesture::Button { code: 0x110, pressed: true })? as u32;
    sent += eis.send(Gesture::Button { code: 0x110, pressed: false })? as u32;
    eis.dispatch(Duration::from_millis(200))?;
    println!("{{\"gestures_sent\":{sent}}}");
    Ok(())
}

fn main() -> Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).init();
    let args = args()?;
    capture::init()?;
    let present: Vec<&str> = Encoder::ALL.iter().filter(|encoder| encoder.present()).map(|encoder| encoder.short()).collect();
    let mut portal = Portal::connect(Some(&args.app_id))?;
    println!("{{\"offer\":\"{:?}\",\"encoders_present\":{present:?},\"outputs_before\":{:?}}}", portal.offer(), outputs());
    let began = Instant::now();
    let started = portal.start(&Options::default())?;
    println!(
        "{{\"start_ms\":{},\"devices\":{},\"restore_token\":{},\"streams\":\"{:?}\",\"outputs_after_start\":{:?}}}",
        began.elapsed().as_millis(),
        started.devices,
        started.restore_token.is_some(),
        started.streams,
        outputs()
    );
    let mut board = None;
    if args.board {
        let name = started.streams[0].mapping_id.clone().unwrap_or_default();
        let here = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/board.py");
        let log = std::env::var("BOARD_LOG").unwrap_or_else(|_| "/dev/null".into());
        board = Some(Command::new("python3").arg("-I").arg(here).args(["--connector", &name, "--log", &log]).spawn()?);
        thread::sleep(Duration::from_secs(3));
    }
    let result = (|| -> Result<()> {
        let mut eis = if args.touch { Some(connect_eis(&portal, &started)?) } else { None };
        if let Some(eis) = eis.as_mut() {
            touch(eis)?;
        }
        for &size in &args.sizes {
            if args.raw {
                raw(&portal, &started, &args, size)?;
            }
            for &encoder in &args.encoders {
                run(&portal, &started, &args, encoder, size)?;
            }
        }
        // Again once a pipeline renegotiated the size: KWin replaces the absolute device,
        // and the region must follow.
        if let (Some(eis), false) = (eis.as_mut(), args.encoders.is_empty()) {
            touch(eis)?;
        }
        if args.hold > 0 {
            thread::sleep(Duration::from_secs(args.hold));
        }
        Ok(())
    })();
    portal.close(&started.session);
    thread::sleep(Duration::from_millis(500));
    println!("{{\"outputs_after_close\":{:?}}}", outputs());
    if let Some(mut board) = board {
        let _ = board.kill();
        let _ = board.wait();
    }
    result
}
