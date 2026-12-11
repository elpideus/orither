//! Pictures of the virtual output, as H.264 for the phone.
//!
//! GStreamer reads the portal's PipeWire stream and encodes it with the first encoder that
//! works: NVENC, then VA-API (Intel/AMD, low-power first), then x264, then OpenH264.
//! The caps on `pipewiresrc` set the monitor's size: KWin 6.8 and Mutter resize a virtual
//! output to what its consumer negotiates.
//!
//! The stream suits a link that loses nothing and is paced by the sender: no B-frames, one
//! reference, an unbounded GOP with an IDR only when [`Capture::key_frame`] asks (after the
//! pacer skipped pictures), SPS/PPS before every IDR, split into a config packet of their
//! own the way scrcpy's framing carries them. The bit rate changes while playing.

use std::{
    collections::VecDeque,
    os::fd::{AsRawFd, OwnedFd},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, anyhow, bail};
use gstreamer::{self as gst, prelude::*};
use gstreamer_app::AppSink;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Encoder {
    Nvenc,
    VaLowPower,
    Va,
    X264,
    OpenH264,
}

impl Encoder {
    /// In the order they are tried.
    pub const ALL: [Encoder; 5] = [Encoder::Nvenc, Encoder::VaLowPower, Encoder::Va, Encoder::X264, Encoder::OpenH264];

    pub fn name(self) -> &'static str {
        match self {
            Encoder::Nvenc => "nvh264enc",
            Encoder::VaLowPower => "vah264lpenc",
            Encoder::Va => "vah264enc",
            Encoder::X264 => "x264enc",
            Encoder::OpenH264 => "openh264enc",
        }
    }

    pub fn by_name(name: &str) -> Option<Encoder> {
        Encoder::ALL.into_iter().find(|encoder| encoder.name() == name || encoder.short() == name)
    }

    pub fn short(self) -> &'static str {
        match self {
            Encoder::Nvenc => "nvenc",
            Encoder::VaLowPower => "valp",
            Encoder::Va => "va",
            Encoder::X264 => "x264",
            Encoder::OpenH264 => "openh264",
        }
    }

    pub fn hardware(self) -> bool {
        matches!(self, Encoder::Nvenc | Encoder::VaLowPower | Encoder::Va)
    }

    /// The elements from raw pictures to H.264, as `gst-launch` writes them, with only the
    /// settings this GStreamer's encoder has. The AppImage carries Ubuntu 22.04's GStreamer 1.20,
    /// whose NVENC knows none of 1.22's presets and tunings.
    pub fn launch(self, kbps: u32, fps: u32) -> String {
        match self {
            // High rather than NVENC's own Baseline: CABAC, and every phone decodes it.
            Encoder::Nvenc => {
                let generation = if has_property(self.name(), "tune") { Nvenc::Current } else { Nvenc::Before1_22 };
                format!("nvh264enc name=encoder {} ! video/x-h264,profile=high", settable(self.name(), &nvenc(generation, kbps, fps)))
            }
            Encoder::VaLowPower | Encoder::Va => format!(
                "vapostproc ! video/x-raw(memory:VAMemory),format=NV12 ! {} name=encoder rate-control=cbr b-frames=0 \
                 ref-frames=1 target-usage=7 key-int-max=1024 bitrate={kbps} cpb-size={}",
                self.name(),
                // About one frame of buffer, as for NVENC.
                (kbps / fps.max(1)).max(1)
            ),
            // 4:2:0 in: given BGRA, videoconvert offers Y444 and x264 writes High 4:4:4
            // Predictive, which phone decoders refuse.
            Encoder::X264 => format!(
                "videoconvert ! video/x-raw,format=I420 ! x264enc name=encoder tune=zerolatency speed-preset=ultrafast \
                 bframes=0 sliced-threads=true key-int-max=2147483647 bitrate={kbps} vbv-buf-capacity={} \
                 ! video/x-h264,profile=high",
                (1000 / fps.max(1)).max(1)
            ),
            Encoder::OpenH264 => format!(
                "videoconvert ! video/x-raw,format=I420 ! openh264enc name=encoder usage-type=screen complexity=low \
                 rate-control=bitrate gop-size=2147483647 bitrate={}",
                kbps * 1000
            ),
        }
    }

    fn set_kbps(self, encoder: &gst::Element, kbps: u32) {
        match self {
            Encoder::OpenH264 => encoder.set_property("bitrate", kbps * 1000),
            _ => encoder.set_property("bitrate", kbps),
        }
    }

    /// Whether this GStreamer has the elements; it says nothing about the GPU.
    pub fn present(self) -> bool {
        let needs: &[&str] = match self {
            Encoder::VaLowPower | Encoder::Va => &["vapostproc", self.name()],
            Encoder::X264 | Encoder::OpenH264 => &["videoconvert", self.name()],
            Encoder::Nvenc => &[self.name()],
        };
        needs.iter().all(|name| gst::ElementFactory::find(name).is_some())
    }
}

/// NVENC's GStreamer element before 1.22 names its presets differently and has no tuning.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Nvenc {
    Current,
    Before1_22,
}

/// NVENC's settings: no B-frames, an unbounded GOP, the lowest latency, and about one frame of
/// buffer, so that the decoder never waits for more than one picture.
fn nvenc(generation: Nvenc, kbps: u32, fps: u32) -> Vec<(&'static str, String)> {
    let frame_kbits = (kbps / fps.max(1)).max(1);
    let mut wanted: Vec<(&'static str, String)> = match generation {
        Nvenc::Current => vec![("preset", "p1".into()), ("tune", "ultra-low-latency".into()), ("rc-mode", "cbr".into())],
        Nvenc::Before1_22 => vec![("preset", "low-latency-hp".into()), ("rc-mode", "cbr-ld-hq".into())],
    };
    wanted.extend([
        ("bframes", "0".into()),
        ("gop-size", "-1".into()),
        ("zerolatency", "true".into()),
        ("rc-lookahead", "0".into()),
        ("repeat-sequence-header", "true".into()),
        ("bitrate", kbps.to_string()),
        ("vbv-buffer-size", frame_kbits.to_string()),
    ]);
    wanted
}

/// Whether this GStreamer's `element` has `property`.
fn has_property(element: &str, property: &str) -> bool {
    gst::ElementFactory::make(element).build().is_ok_and(|probe| probe.find_property(property).is_some())
}

/// The settings among `wanted` that this GStreamer's `element` takes, as `gst-launch` writes them:
/// a property it lacks, or a value its list of choices lacks, would stop the whole pipeline.
fn settable(element: &str, wanted: &[(&str, String)]) -> String {
    let Ok(probe) = gst::ElementFactory::make(element).build() else { return String::new() };
    let takes = |name: &str, value: &str| {
        let Some(spec) = probe.find_property(name) else { return false };
        match spec.downcast_ref::<gst::glib::ParamSpecEnum>() {
            Some(choices) => choices.enum_class().value_by_nick(value).is_some(),
            None => true,
        }
    };
    let kept: Vec<String> = wanted.iter().filter(|(name, value)| takes(name, value)).map(|(name, value)| format!("{name}={value}")).collect();
    let left: Vec<&str> = wanted.iter().filter(|(name, value)| !takes(name, value)).map(|(name, _)| *name).collect();
    if !left.is_empty() {
        tracing::debug!("{element} here has no {}", left.join(", "));
    }
    kept.join(" ")
}

/// How `pipewiresrc` is told which stream to read: by its serial where it knows serials
/// (PipeWire 0.3.64 and later), else by the node's id, as PipeWire 0.3.48 in the AppImage wants.
fn source_target(node: u32, serial: Option<u64>) -> String {
    match serial {
        Some(serial) if has_property("pipewiresrc", "target-object") => format!("target-object={serial}"),
        _ => format!("path={node}"),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// The size to ask for, which a virtual output takes on; 0 by 0 takes the stream's own,
    /// as a monitor that is plugged in has.
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub kbps: u32,
    pub encoder: Encoder,
}

/// One encoded picture, or the SPS/PPS that come before an IDR.
#[derive(Debug, PartialEq)]
pub struct Frame {
    pub data: Vec<u8>,
    /// Microseconds, from the pipeline's clock.
    pub pts: u64,
    pub key: bool,
    pub config: bool,
    /// The pictures' size from here on, on the first packet after it changed.
    pub size: Option<(u32, u32)>,
}

/// Per-frame timings, for the spike and for the stats overlay.
#[derive(Default)]
pub struct Timings {
    /// Microseconds from a picture entering the encoder to its H.264 leaving it.
    pub encode_us: Vec<u32>,
    /// Microseconds from `pipewiresrc` handing a picture on to the appsink having it.
    pub pipeline_us: Vec<u32>,
    pub bytes: u64,
    pub frames: u64,
    pub keys: u64,
    /// The size and format the stream negotiated.
    pub caps: Option<String>,
}

/// When pictures entered each stage, oldest first. Pictures come out in the order they go
/// in (no B-frames), and GstVideoEncoder shifts timestamps by 1000 hours, so order is what
/// pairs them, not PTS.
#[derive(Default)]
struct Clocks {
    into_encoder: VecDeque<Instant>,
    from_source: VecDeque<Instant>,
}

/// More in flight than this means a picture was dropped inside: start over.
const IN_FLIGHT: usize = 8;

fn stamp(queue: &mut VecDeque<Instant>) {
    if queue.len() >= IN_FLIGHT {
        queue.clear();
    }
    queue.push_back(Instant::now());
}

pub struct Capture {
    pipeline: gst::Pipeline,
    sink: AppSink,
    encoder: gst::Element,
    kind: Encoder,
    pending: Option<Frame>,
    pub timings: Arc<Mutex<Timings>>,
    /// Kept open while the pipeline uses it: `pipewiresrc` takes its own copy on connect,
    /// and a pipeline started again takes another.
    pipewire: OwnedFd,
    node: u32,
    serial: Option<u64>,
    settings: Settings,
    /// A new size, for the next packet to say.
    resized: Option<(u32, u32)>,
}

/// How soon `pipewiresrc` sends the last picture again when nothing changed. KWin renders
/// only on damage, so after a change no picture may follow for a long while, and decoders
/// that give a picture back only once the next arrives (Android's software AVC decoder holds
/// two) would show the change that late. Repeated pictures encode to a few hundred bytes.
const KEEPALIVE_MS: u32 = 100;

/// The most pictures a second to ask for, best first: `fps`, then a hair less, to 1 Hz under
/// it, then fewer. KWin streams an output at most at its refresh rate, which for the modes it
/// works out itself (custom modes, a monitor's own) is often just under 60 Hz, 59.953 say:
/// asking for exactly 60 then matches nothing and the stream never starts. PipeWire takes the
/// first of these within what the output offers.
fn frame_rates(fps: u32) -> String {
    let mut rates = vec![format!("{fps}/1")];
    let hundredths = fps * 100;
    rates.extend((hundredths.saturating_sub(100)..hundredths).rev().map(|rate| format!("{rate}/100")));
    rates.extend([50, 48, 30, 25, 24].into_iter().filter(|rate| *rate < fps.saturating_sub(1)).map(|rate| format!("{rate}/1")));
    format!("(fraction){{ {} }}", rates.join(", "))
}

pub fn init() -> Result<()> {
    gst::init().context("GStreamer")
}

impl Capture {
    /// `target` is the node's serial when the portal gave one, else its id.
    pub fn start(pipewire: OwnedFd, node: u32, serial: Option<u64>, settings: &Settings) -> Result<Self> {
        init()?;
        let target = source_target(node, serial);
        let size = if settings.width > 0 && settings.height > 0 {
            format!("width={},height={},", settings.width, settings.height)
        } else {
            String::new()
        };
        let description = format!(
            "pipewiresrc name=source fd={fd} {target} keepalive-time={KEEPALIVE_MS} always-copy=false do-timestamp=true \
             ! video/x-raw,{size}max-framerate={rates} \
             ! {encoder} ! h264parse config-interval=-1 \
             ! video/x-h264,stream-format=byte-stream,alignment=au \
             ! appsink name=sink sync=false max-buffers=4 emit-signals=false",
            fd = pipewire.as_raw_fd(),
            rates = frame_rates(settings.fps),
            encoder = settings.encoder.launch(settings.kbps, settings.fps),
        );
        tracing::debug!("monitor pipeline: {description}");
        let pipeline = gst::parse::launch(&description)?
            .downcast::<gst::Pipeline>()
            .map_err(|_| anyhow!("not a pipeline"))?;
        let by_name = |name: &str| pipeline.by_name(name).ok_or_else(|| anyhow!("no {name} in the pipeline"));
        let sink = by_name("sink")?.downcast::<AppSink>().map_err(|_| anyhow!("no appsink"))?;
        let encoder = by_name("encoder")?;
        let source = by_name("source")?;
        let timings = Arc::new(Mutex::new(Timings::default()));
        let clocks = Arc::new(Mutex::new(Clocks::default()));
        say_live(&source);
        watch(&source, &encoder, &sink, &clocks, &timings);

        pipeline.set_state(gst::State::Playing).context("starting the monitor pipeline")?;
        let capture = Self {
            pipeline,
            sink,
            encoder,
            kind: settings.encoder,
            pending: None,
            timings,
            pipewire,
            node,
            serial,
            settings: *settings,
            resized: None,
        };
        capture.check(Duration::from_secs(5))?;
        Ok(capture)
    }

    /// Fails if the pipeline posted an error, or does not reach PLAYING in time.
    fn check(&self, within: Duration) -> Result<()> {
        let bus = self.pipeline.bus().ok_or_else(|| anyhow!("no bus"))?;
        let until = Instant::now() + within;
        loop {
            if let Some(message) = bus.pop_filtered(&[gst::MessageType::Error])
                && let gst::MessageView::Error(err) = message.view()
            {
                bail!("{} ({})", err.error(), err.debug().unwrap_or_default());
            }
            let (_, state, _) = self.pipeline.state(gst::ClockTime::from_mseconds(50));
            if state == gst::State::Playing {
                return Ok(());
            }
            if Instant::now() > until {
                bail!("the monitor pipeline did not start");
            }
        }
    }

    pub fn encoder(&self) -> Encoder {
        self.kind
    }

    /// The pictures' size, once the first one came out.
    pub fn size(&self) -> Option<(u32, u32)> {
        let caps = self.sink.static_pad("sink")?.current_caps()?;
        let structure = caps.structure(0)?;
        let side = |name: &str| structure.get::<i32>(name).ok().and_then(|side| u32::try_from(side).ok());
        Some((side("width")?, side("height")?))
    }

    /// Starts again at another size, the one the desktop's output now has: it was turned, or
    /// given another resolution. KWin follows the size its consumer asks for, and takes the
    /// one it has as no change. The first packet after says the size.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        let pipewire = self.pipewire.try_clone().context("pipewire")?;
        let settings = Settings { width, height, ..self.settings };
        let (node, serial) = (self.node, self.serial);
        // One consumer at a time: two would ask the output for two sizes.
        let _ = self.pipeline.set_state(gst::State::Null);
        *self = Self::start(pipewire, node, serial, &settings)?;
        self.resized = Some((width, height));
        Ok(())
    }

    /// The next encoded packet, waiting up to `within`. Errors end the capture.
    pub fn next(&mut self, within: Duration) -> Result<Option<Frame>> {
        let packet = self.next_packet(within)?;
        Ok(packet.map(|mut frame| {
            frame.size = self.resized.take();
            frame
        }))
    }

    fn next_packet(&mut self, within: Duration) -> Result<Option<Frame>> {
        if let Some(frame) = self.pending.take() {
            return Ok(Some(frame));
        }
        if let Some(bus) = self.pipeline.bus()
            && let Some(message) = bus.pop_filtered(&[gst::MessageType::Error, gst::MessageType::Eos]) {
                match message.view() {
                    gst::MessageView::Error(err) => bail!("{} ({})", err.error(), err.debug().unwrap_or_default()),
                    _ => bail!("the monitor's stream ended"),
                }
            }
        let Some(sample) = self.sink.try_pull_sample(gst::ClockTime::from_nseconds(within.as_nanos() as u64)) else {
            return Ok(None);
        };
        let buffer = sample.buffer().ok_or_else(|| anyhow!("a sample without a buffer"))?;
        let map = buffer.map_readable()?;
        let pts = buffer.pts().map(|pts| pts.useconds()).unwrap_or(0);
        let key = !buffer.flags().contains(gst::BufferFlags::DELTA_UNIT);
        let (config, picture) = if key { split_config(&map) } else { (&[][..], &map[..]) };
        let frame = Frame { data: picture.to_vec(), pts, key, config: false, size: None };
        if config.is_empty() {
            return Ok(Some(frame));
        }
        self.pending = Some(frame);
        // Decoders that do not know they may show each picture at once hold many back.
        Ok(Some(Frame { data: crate::sps::low_latency(config), pts, key: false, config: true, size: None }))
    }

    pub fn set_kbps(&mut self, kbps: u32) {
        // A pipeline started again starts where this one is.
        self.settings.kbps = kbps;
        self.kind.set_kbps(&self.encoder, kbps);
    }

    /// Makes the next picture an IDR with SPS/PPS, without waiting on the phone.
    pub fn key_frame(&self) {
        let event = gst::event::CustomUpstream::new(
            gst::Structure::builder("GstForceKeyUnit")
                .field("running-time", u64::MAX)
                .field("all-headers", true)
                .field("count", 0u32)
                .build(),
        );
        if !self.sink.send_event(event) {
            tracing::debug!("the encoder did not take a key frame request");
        }
    }

    /// Pauses with the output kept: a short drop of the link should not move windows.
    pub fn pause(&self, paused: bool) {
        let state = if paused { gst::State::Paused } else { gst::State::Playing };
        let _ = self.pipeline.set_state(state);
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// `pipewiresrc` (PipeWire 1.6) answers latency queries as not live until its stream is
/// streaming, as it reads `stream.is-live` only then, but encoders ask while caps are
/// negotiated, before that. GStreamer's VA encoders then keep up to four pictures back
/// (34-65 ms measured) instead of none. The source is live, so it says so here.
fn say_live(source: &gst::Element) {
    if let Some(pad) = source.static_pad("src") {
        pad.add_probe(gst::PadProbeType::QUERY_UPSTREAM | gst::PadProbeType::PULL, |_, info| {
            if let Some(gst::PadProbeData::Query(query)) = &mut info.data
                && let gst::QueryViewMut::Latency(latency) = query.view_mut()
            {
                let (_, min, max) = latency.result();
                latency.set(true, min, max);
            }
            gst::PadProbeReturn::Ok
        });
    }
}

type OnBuffer = Box<dyn Fn(&gst::Pad, &gst::BufferRef) + Send + Sync>;

fn watch(source: &gst::Element, encoder: &gst::Element, sink: &AppSink, clocks: &Arc<Mutex<Clocks>>, timings: &Arc<Mutex<Timings>>) {
    let probe = |element: &gst::Element, pad: &str, on: OnBuffer| {
        if let Some(pad) = element.static_pad(pad) {
            pad.add_probe(gst::PadProbeType::BUFFER, move |pad, info| {
                if let Some(gst::PadProbeData::Buffer(buffer)) = &info.data {
                    on(pad, buffer);
                }
                gst::PadProbeReturn::Ok
            });
        }
    };
    let (ours, timed) = (clocks.clone(), timings.clone());
    probe(
        source,
        "src",
        Box::new(move |pad, _| {
            stamp(&mut ours.lock().unwrap().from_source);
            let mut timings = timed.lock().unwrap();
            if timings.caps.is_none() {
                timings.caps = pad.current_caps().map(|caps| caps.to_string());
            }
        }),
    );
    let ours = clocks.clone();
    probe(encoder, "sink", Box::new(move |_, _| stamp(&mut ours.lock().unwrap().into_encoder)));
    let (ours, timed) = (clocks.clone(), timings.clone());
    probe(
        encoder,
        "src",
        Box::new(move |_, _| {
            let entered = ours.lock().unwrap().into_encoder.pop_front();
            if let Some(entered) = entered {
                timed.lock().unwrap().encode_us.push(entered.elapsed().as_micros() as u32);
            }
        }),
    );
    let (ours, timed) = (clocks.clone(), timings.clone());
    probe(
        sink.upcast_ref(),
        "sink",
        Box::new(move |_, buffer| {
            // Never hold both locks: the source's probe takes them one after the other.
            let from = ours.lock().unwrap().from_source.pop_front();
            let mut timings = timed.lock().unwrap();
            timings.frames += 1;
            timings.bytes += buffer.size() as u64;
            if !buffer.flags().contains(gst::BufferFlags::DELTA_UNIT) {
                timings.keys += 1;
            }
            if let Some(from) = from {
                timings.pipeline_us.push(from.elapsed().as_micros() as u32);
            }
        }),
    );
}

/// Splits an access unit into its leading SPS/PPS (and anything before the first slice)
/// and the picture: scrcpy's framing, which the phone's decoder expects, carries them apart.
pub fn split_config(unit: &[u8]) -> (&[u8], &[u8]) {
    let mut at = 0;
    while let Some(start) = next_start(unit, at) {
        let header = start.1;
        let Some(&nal) = unit.get(header) else { break };
        // 1 is a slice, 5 an IDR slice: the picture starts at its start code.
        if matches!(nal & 0x1f, 1 | 5) {
            return (&unit[..start.0], &unit[start.0..]);
        }
        at = header;
    }
    (&[], unit)
}

/// The next start code at or after `from`: where it begins and where its NAL header is.
fn next_start(data: &[u8], from: usize) -> Option<(usize, usize)> {
    let mut i = from;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 {
            if data[i + 2] == 1 {
                return Some((i, i + 3));
            }
            if data[i + 2] == 0 && data.get(i + 3) == Some(&1) {
                return Some((i, i + 4));
            }
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_60_then_a_hair_less() {
        let rates = frame_rates(60);
        assert!(rates.starts_with("(fraction){ 60/1, 5999/100, 5998/100,"), "{rates}");
        assert!(rates.ends_with("5901/100, 5900/100, 50/1, 48/1, 30/1, 25/1, 24/1 }"), "{rates}");
        // GStreamer reads it as a list, which pipewiresrc offers PipeWire in this order.
        gst::init().unwrap();
        let caps: gst::Caps = format!("video/x-raw,max-framerate={rates}").parse().unwrap();
        let list = caps.structure(0).unwrap().get::<gst::List>("max-framerate").unwrap();
        assert_eq!(list.len(), 106);
        assert_eq!(list.first().unwrap().get::<gst::Fraction>().unwrap(), gst::Fraction::new(60, 1));
    }

    #[test]
    fn splits_sps_pps_from_an_idr() {
        let unit = [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3, 0, 0, 1, 0x65, 9, 9, 9];
        let (config, picture) = split_config(&unit);
        assert_eq!(config, &unit[..13]);
        assert_eq!(picture, &[0, 0, 1, 0x65, 9, 9, 9]);
    }

    #[test]
    fn leaves_a_plain_picture_whole() {
        let unit = [0, 0, 0, 1, 0x41, 7, 7];
        let (config, picture) = split_config(&unit);
        assert!(config.is_empty());
        assert_eq!(picture, &unit);
    }

    #[test]
    fn knows_encoders_by_either_name() {
        assert_eq!(Encoder::by_name("nvh264enc"), Some(Encoder::Nvenc));
        assert_eq!(Encoder::by_name("valp"), Some(Encoder::VaLowPower));
        assert!(Encoder::X264.launch(8000, 60).contains("vbv-buf-capacity=16"));
    }

    #[test]
    fn nvenc_is_set_up_for_its_generation() {
        let current = nvenc(Nvenc::Current, 12000, 60);
        assert!(current.contains(&("vbv-buffer-size", "200".to_owned())));
        assert!(current.contains(&("tune", "ultra-low-latency".to_owned())));
        let before = nvenc(Nvenc::Before1_22, 12000, 60);
        assert!(before.contains(&("preset", "low-latency-hp".to_owned())));
        assert!(!before.iter().any(|(name, _)| *name == "tune"));
    }

    #[test]
    fn settings_an_element_lacks_are_left_out() {
        init().unwrap();
        // Every GStreamer has `fakesink`, with a `sync` switch and a `state-error` list of choices.
        let set = settable("fakesink", &[
            ("sync", "false".to_owned()),
            ("no-such-setting", "1".to_owned()),
            ("state-error", "no-such-choice".to_owned()),
            ("state-error", "none".to_owned()),
        ]);
        assert_eq!(set, "sync=false state-error=none");
        assert_eq!(settable("no-such-element", &[("sync", "false".to_owned())]), "");
    }
}
