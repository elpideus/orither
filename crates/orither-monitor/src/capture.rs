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

    /// The elements from raw pictures to H.264, as `gst-launch` writes them.
    pub fn launch(self, kbps: u32, fps: u32) -> String {
        // About one frame of buffer: the decoder never waits for more than one picture.
        let frame_kbits = (kbps / fps.max(1)).max(1);
        match self {
            // High rather than NVENC's own Baseline: CABAC, and every phone decodes it.
            Encoder::Nvenc => format!(
                "nvh264enc name=encoder preset=p1 tune=ultra-low-latency rc-mode=cbr bframes=0 gop-size=-1 \
                 zerolatency=true rc-lookahead=0 repeat-sequence-header=true bitrate={kbps} vbv-buffer-size={frame_kbits} \
                 ! video/x-h264,profile=high"
            ),
            Encoder::VaLowPower | Encoder::Va => format!(
                "vapostproc ! video/x-raw(memory:VAMemory),format=NV12 ! {} name=encoder rate-control=cbr b-frames=0 \
                 ref-frames=1 target-usage=7 key-int-max=1024 bitrate={kbps} cpb-size={frame_kbits}",
                self.name()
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
pub struct Frame {
    pub data: Vec<u8>,
    /// Microseconds, from the pipeline's clock.
    pub pts: u64,
    pub key: bool,
    pub config: bool,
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
    /// Kept open while the pipeline uses it: `pipewiresrc` takes its own copy on connect.
    _pipewire: OwnedFd,
}

/// How soon `pipewiresrc` sends the last picture again when nothing changed. KWin renders
/// only on damage, so after a change no picture may follow for a long while, and decoders
/// that give a picture back only once the next arrives (Android's software AVC decoder holds
/// two) would show the change that late. Repeated pictures encode to a few hundred bytes.
const KEEPALIVE_MS: u32 = 100;

pub fn init() -> Result<()> {
    gst::init().context("GStreamer")
}

impl Capture {
    /// `target` is the node's serial when the portal gave one, else its id.
    pub fn start(pipewire: OwnedFd, node: u32, serial: Option<u64>, settings: &Settings) -> Result<Self> {
        init()?;
        let target = match serial {
            Some(serial) => format!("target-object={serial}"),
            None => format!("path={node}"),
        };
        let size = if settings.width > 0 && settings.height > 0 {
            format!("width={},height={},", settings.width, settings.height)
        } else {
            String::new()
        };
        let description = format!(
            "pipewiresrc name=source fd={fd} {target} keepalive-time={KEEPALIVE_MS} always-copy=false do-timestamp=true \
             ! video/x-raw,{size}max-framerate={fps}/1 \
             ! {encoder} ! h264parse config-interval=-1 \
             ! video/x-h264,stream-format=byte-stream,alignment=au \
             ! appsink name=sink sync=false max-buffers=4 emit-signals=false",
            fd = pipewire.as_raw_fd(),
            fps = settings.fps,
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
        let capture = Self { pipeline, sink, encoder, kind: settings.encoder, pending: None, timings, _pipewire: pipewire };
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

    /// The next encoded packet, waiting up to `within`. Errors end the capture.
    pub fn next(&mut self, within: Duration) -> Result<Option<Frame>> {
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
        let frame = Frame { data: picture.to_vec(), pts, key, config: false };
        if config.is_empty() {
            return Ok(Some(frame));
        }
        self.pending = Some(frame);
        // Decoders that do not know they may show each picture at once hold many back.
        Ok(Some(Frame { data: crate::sps::low_latency(config), pts, key: false, config: true }))
    }

    pub fn set_kbps(&self, kbps: u32) {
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
        assert!(Encoder::Nvenc.launch(12000, 60).contains("vbv-buffer-size=200"));
    }
}
