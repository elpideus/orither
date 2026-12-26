//! H.264 through Media Foundation: the graphics card's encoder where there is one that works,
//! or else the one in Windows. Pictures go in as NV12 from memory, which every encoder takes.
//!
//! The stream is what the phone gets from a Linux computer: no B-frames, a key frame only when
//! asked for one, SPS and PPS as a packet of their own before it, and a bit rate that changes
//! while it runs.

use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

use anyhow::{Context as _, Result, bail};
use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::Variant::VARIANT,
    },
    core::{GUID, Interface, Ref, implement},
};
use windows_core::IUnknownImpl;

use super::{event::Event, mf::mf};
use crate::{sps, video::{Frame, split_config}};

/// Media Foundation counts time in units of 100 ns.
const TICKS_PER_SECOND: i64 = 10_000_000;
/// An encoder that gives nothing for its first picture in this time does not work here.
const FIRST_WITHIN_MS: u32 = 1_500;
/// So many pictures between key frames that only a request makes one.
const NEVER: u32 = 1 << 20;
/// A fourth of a second's worth of the bit rate is what a key frame may take, of an encoder that
/// keeps to it by itself. With much less, Windows' own gave up on the bit rate instead.
const AHEAD_MS: u32 = 250;
/// Two quantizers to try an encoder with, and how many pictures it may take over it.
const FINE: u32 = 28;
const COARSE: u32 = 48;
const TRIED_WITH: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoder {
    /// The graphics card's, through its driver.
    Hardware,
    /// Windows' own, on the processor.
    Software,
}

impl Encoder {
    /// In the order they are tried.
    pub const ALL: [Encoder; 2] = [Encoder::Hardware, Encoder::Software];

    pub fn name(self) -> &'static str {
        match self {
            Encoder::Hardware => "the graphics card's encoder",
            Encoder::Software => "Windows' own encoder",
        }
    }

    fn flags(self) -> MFT_ENUM_FLAG {
        let kind = match self {
            Encoder::Hardware => MFT_ENUM_FLAG_HARDWARE,
            Encoder::Software => MFT_ENUM_FLAG_SYNCMFT,
        };
        MFT_ENUM_FLAG(kind.0 | MFT_ENUM_FLAG_SORTANDFILTER.0)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Both sides even.
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub kbps: u32,
}

pub struct H264 {
    transform: IMFTransform,
    codec: ICodecAPI,
    /// What an encoder that works on its own says it wants and has.
    news: Option<News>,
    /// Signalled when such an encoder has news.
    pub told: Arc<Event>,
    /// Whether the encoder brings the memory its output goes to, and how much it takes if not.
    brings_memory: bool,
    output_size: u32,
    settings: Settings,
    /// Whether each picture is as coarse as it is told.
    follows: bool,
    /// The time of its first real picture, after those that tried it, in microseconds.
    begins: u64,
}

impl H264 {
    /// The first encoder of this kind that gives H.264. One that lets every picture be as coarse
    /// as it is told is used that way, and any other keeps to the bit rate by itself: drivers
    /// take the first way without a word and then do as they like, so what comes out decides.
    pub fn start(kind: Encoder, settings: Settings) -> Result<Self> {
        let mf = mf()?;
        let video = |subtype| MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: subtype };
        let found = mf.transforms(MFT_CATEGORY_VIDEO_ENCODER, kind.flags(), video(MFVideoFormat_NV12), video(MFVideoFormat_H264));
        let mut why = anyhow::anyhow!("there is none");
        for activate in found {
            for follows in [true, false] {
                match Self::open(&activate, settings, follows).and_then(|mut encoder| Ok((encoder.prove()?, encoder))) {
                    Ok((proven, encoder)) if proven == follows => {
                        tracing::debug!("{} {}", kind.name(), if follows { "follows the quantizer" } else { "keeps to the bit rate by itself" });
                        return Ok(encoder);
                    }
                    Ok(_) => {}
                    Err(err) => why = err,
                }
                let _ = unsafe { activate.ShutdownObject() };
            }
        }
        Err(why.context(kind.name()))
    }

    fn open(activate: &IMFActivate, settings: Settings, follows: bool) -> Result<Self> {
        let Settings { width, height, fps, kbps } = settings;
        unsafe {
            let transform: IMFTransform = activate.ActivateObject()?;
            let attributes = transform.GetAttributes().ok();
            let works_alone = attributes.as_ref().is_some_and(|all| all.GetUINT32(&MF_TRANSFORM_ASYNC).is_ok_and(|on| on != 0));
            if let Some(attributes) = &attributes {
                if works_alone {
                    attributes.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
                }
                let _ = attributes.SetUINT32(&MF_LOW_LATENCY, 1);
            }
            let codec: ICodecAPI = transform.cast()?;
            // Drivers lack one or another of these; what counts is what comes out.
            let set = |what: &GUID, value: VARIANT| {
                let done = codec.SetValue(what, &value);
                if let Err(err) = &done {
                    tracing::debug!("the encoder does not take {what:?}: {err}");
                }
                done.is_ok()
            };
            let mode = if follows { eAVEncCommonRateControlMode_Quality } else { eAVEncCommonRateControlMode_CBR };
            set(&CODECAPI_AVEncCommonRateControlMode, VARIANT::from(mode.0 as u32));
            set(&CODECAPI_AVEncCommonMeanBitRate, VARIANT::from(kbps * 1000));
            if !follows {
                set(&CODECAPI_AVEncCommonBufferSize, VARIANT::from(kbps / 8 * AHEAD_MS));
            }
            // Windows' own takes this one after the types too, without a word, and then makes a
            // key frame every second or two all the same.
            let never = set(&CODECAPI_AVEncMPVGOPSize, VARIANT::from(NEVER));
            set(&CODECAPI_AVEncMPVDefaultBPictureCount, VARIANT::from(0u32));
            set(&CODECAPI_AVLowLatencyMode, VARIANT::from(true));

            let described = |subtype: GUID| -> Result<IMFMediaType> {
                let described = mf()?.media_type()?;
                described.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                described.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
                described.SetUINT64(&MF_MT_FRAME_SIZE, pair(width, height))?;
                described.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
                described.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                described.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                described.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
                described.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
                described.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
                described.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
                Ok(described)
            };
            let output = described(MFVideoFormat_H264)?;
            output.SetUINT32(&MF_MT_AVG_BITRATE, kbps * 1000)?;
            output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            transform.SetOutputType(0, &output, 0).context("what comes out")?;
            let input = described(MFVideoFormat_NV12)?;
            input.SetUINT32(&MF_MT_DEFAULT_STRIDE, width)?;
            transform.SetInputType(0, &input, 0).context("what goes in")?;
            if !never {
                set(&CODECAPI_AVEncMPVGOPSize, VARIANT::from(NEVER));
            }

            let stream = transform.GetOutputStreamInfo(0)?;
            let told = Arc::new(Event::new()?);
            let news = if works_alone { Some(News::follow(&transform, told.clone())?) } else { None };
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(Self {
                transform,
                codec,
                news,
                told,
                brings_memory: stream.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0,
                output_size: stream.cbSize.max(width * height),
                settings,
                follows,
                begins: 0,
            })
        }
    }

    /// Encodes a picture or two, as some drivers list an encoder that then gives nothing. Tells
    /// whether pictures come out as coarse as they are asked for.
    fn prove(&mut self) -> Result<bool> {
        let (width, height) = (self.settings.width as usize, self.settings.height as usize);
        let mut black = vec![16; crate::nv12::size(width, height)];
        black[width * height..].fill(128);
        // Marks as small as letters over the upper fourth, which no encoder gets small for free.
        let mut marks = black.clone();
        for (at, pixel) in marks[..width * (height / 4)].iter_mut().enumerate() {
            let mark = (at % width / 3 * 7 + at / width / 4 * 13) as u32;
            *pixel = 60 + (mark.wrapping_mul(0x9E37_79B1) >> 25) as u8;
        }
        let since = std::time::Instant::now();
        let (mut fed, mut came, mut keys) = (0, 0, Vec::new());
        while since.elapsed().as_millis() < u128::from(FIRST_WITHIN_MS) && came < TRIED_WITH {
            // An encoder may keep a few pictures back before the first comes out.
            if self.wants() {
                let time = fed as u64 * 1_000_000 / u64::from(self.settings.fps);
                match fed {
                    0 => self.feed(&black, time, false, COARSE)?,
                    1 => self.feed(&marks, time, self.follows, FINE)?,
                    2 => self.feed(&marks, time, self.follows, COARSE)?,
                    _ => self.feed(&marks, time, false, COARSE)?,
                }
                fed += 1;
            }
            Event::any_of(&[&self.told], if self.news.is_some() { 20 } else { 0 })?;
            for packet in self.take()?.iter().filter(|packet| !packet.config) {
                came += 1;
                if packet.key {
                    keys.push(packet.data.len());
                }
            }
            let done = if self.follows { keys.len() >= 3 } else { came > 0 };
            if done {
                break;
            }
        }
        if came == 0 {
            bail!("nothing came out of it");
        }
        self.begins = (fed as u64 + 1) * 1_000_000 / u64::from(self.settings.fps);
        Ok(self.follows && keys.get(1..3).is_some_and(|keys| keys[1] * 2 < keys[0]))
    }

    /// Whether it takes a picture now.
    pub fn wants(&self) -> bool {
        self.news.as_ref().is_none_or(|news| news.wants.load(Ordering::Acquire) > 0)
    }

    /// Hands it a picture taken at `time`, in microseconds.
    /// Only one that [`follows`](Self::follows) makes it as coarse as `quantizer`.
    pub fn feed(&mut self, nv12: &[u8], time: u64, key: bool, quantizer: u32) -> Result<()> {
        unsafe {
            if self.follows {
                self.codec.SetValue(&CODECAPI_AVEncVideoEncodeQP, &VARIANT::from(u64::from(quantizer))).context("choosing how coarse a picture is")?;
            }
            if key {
                self.codec.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32)).context("asking for a key frame")?;
            }
            let (sample, buffer) = mf()?.sample(nv12.len() as u32)?;
            let mut into = std::ptr::null_mut();
            buffer.Lock(&mut into, None, None)?;
            // SAFETY: the buffer was made this long, and is locked for us.
            std::ptr::copy_nonoverlapping(nv12.as_ptr(), into, nv12.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(nv12.len() as u32)?;
            sample.SetSampleTime((self.begins + time) as i64 * 10)?;
            sample.SetSampleDuration(TICKS_PER_SECOND / i64::from(self.settings.fps))?;
            self.transform.ProcessInput(0, &sample, 0).context("handing the encoder a picture")?;
        }
        if let Some(news) = &self.news {
            news.wants.fetch_sub(1, Ordering::AcqRel);
        }
        Ok(())
    }

    /// What came out since, in packets for the phone.
    pub fn take(&mut self) -> Result<Vec<Frame>> {
        let mut packets = Vec::new();
        while self.news.as_ref().is_none_or(|news| news.has.load(Ordering::Acquire) > 0) {
            let Some((unit, time, key)) = self.output()? else { break };
            if let Some(news) = &self.news {
                news.has.fetch_sub(1, Ordering::AcqRel);
            }
            let time = time.saturating_sub(self.begins);
            let (config, picture) = if key { split_config(&unit) } else { (&[][..], &unit[..]) };
            if key {
                let config = if config.is_empty() { self.described()? } else { config.to_vec() };
                // Decoders that do not know they may show each picture at once hold many back.
                packets.push(Frame { data: sps::low_latency(&config), pts: time, key: false, config: true, size: None });
            }
            packets.push(Frame { data: picture.to_vec(), pts: time, key, config: false, size: None });
        }
        Ok(packets)
    }

    /// The SPS and PPS of an encoder that leaves them out of its pictures.
    fn described(&self) -> Result<Vec<u8>> {
        unsafe {
            let output = self.transform.GetOutputCurrentType(0)?;
            let mut config = vec![0; output.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER).context("the encoder says nothing of its pictures")? as usize];
            output.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut config, None)?;
            Ok(config)
        }
    }

    /// One encoded picture with its time in microseconds, and whether it is a key frame.
    fn output(&self) -> Result<Option<(Vec<u8>, u64, bool)>> {
        unsafe {
            loop {
                let ours = if self.brings_memory { None } else { Some(mf()?.sample(self.output_size)?.0) };
                let mut out = [MFT_OUTPUT_DATA_BUFFER { pSample: std::mem::ManuallyDrop::new(ours), ..Default::default() }];
                let done = self.transform.ProcessOutput(0, &mut out, &mut 0);
                let [out] = out;
                let sample = std::mem::ManuallyDrop::into_inner(out.pSample);
                drop(std::mem::ManuallyDrop::into_inner(out.pEvents));
                match done {
                    Ok(()) => {}
                    Err(err) if err.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
                    Err(err) if err.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        let next = self.transform.GetOutputAvailableType(0, 0)?;
                        self.transform.SetOutputType(0, &next, 0)?;
                        continue;
                    }
                    Err(err) => return Err(err).context("encoding"),
                }
                let sample = sample.context("the encoder gave no picture")?;
                let buffer = sample.ConvertToContiguousBuffer()?;
                let (mut from, mut length) = (std::ptr::null_mut(), 0);
                buffer.Lock(&mut from, None, Some(&mut length))?;
                // SAFETY: the buffer holds this much, and is locked for us.
                let unit = std::slice::from_raw_parts(from, length as usize).to_vec();
                buffer.Unlock()?;
                let key = sample.GetUINT32(&MFSampleExtension_CleanPoint).is_ok_and(|clean| clean != 0);
                return Ok(Some((unit, (sample.GetSampleTime()? / 10) as u64, key)));
            }
        }
    }

    /// Whether each picture is as coarse as [`feed`](Self::feed) says.
    pub fn follows(&self) -> bool {
        self.follows
    }

    pub fn set_kbps(&mut self, kbps: u32) {
        self.settings.kbps = kbps;
        if self.follows {
            return;
        }
        if let Err(err) = unsafe { self.codec.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &VARIANT::from(kbps * 1000)) } {
            tracing::debug!("the encoder keeps its bit rate: {err}");
        }
    }
}

impl Drop for H264 {
    fn drop(&mut self) {
        unsafe {
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            if let Ok(transform) = self.transform.cast::<IMFShutdown>() {
                let _ = transform.Shutdown();
            }
        }
    }
}

/// Two numbers in one, as Media Foundation writes sizes and rates.
fn pair(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

/// How many pictures an encoder that works on its own wants, and how many it has.
struct News {
    wants: Arc<AtomicU32>,
    has: Arc<AtomicU32>,
}

impl News {
    fn follow(transform: &IMFTransform, told: Arc<Event>) -> Result<Self> {
        let (wants, has) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
        let events: IMFMediaEventGenerator = transform.cast()?;
        let listener: IMFAsyncCallback = Listener { events: events.clone(), wants: wants.clone(), has: has.clone(), told }.into();
        unsafe { events.BeginGetEvent(&listener, None)? };
        Ok(Self { wants, has })
    }
}

#[implement(IMFAsyncCallback)]
struct Listener {
    events: IMFMediaEventGenerator,
    wants: Arc<AtomicU32>,
    has: Arc<AtomicU32>,
    told: Arc<Event>,
}

impl IMFAsyncCallback_Impl for Listener_Impl {
    fn GetParameters(&self, _: *mut u32, _: *mut u32) -> windows::core::Result<()> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }

    /// Asks for the next event until the encoder shuts down, which ends the asking with an error.
    fn Invoke(&self, result: Ref<IMFAsyncResult>) -> windows::core::Result<()> {
        unsafe {
            let event = self.events.EndGetEvent(result.as_ref())?;
            let kind = MF_EVENT_TYPE(event.GetType()? as i32);
            if kind == METransformNeedInput {
                self.wants.fetch_add(1, Ordering::AcqRel);
            } else if kind == METransformHaveOutput {
                self.has.fetch_add(1, Ordering::AcqRel);
            }
            self.told.signal();
            self.events.BeginGetEvent(&self.to_interface::<IMFAsyncCallback>(), None)
        }
    }
}
