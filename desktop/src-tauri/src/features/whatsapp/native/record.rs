//! Recording a voice message with the computer's microphone, and making of it
//! what WhatsApp sends: Opus in Ogg, with the 64 bars its bubble draws.

use std::{
    io,
    sync::{Arc, Mutex, PoisonError},
};

use anyhow::{Context, Result, anyhow, ensure};
use opus_pure::{Application, OpusEncoder};
use tokio::sync::mpsc;

/// One channel of 16-bit samples, this many a second: what Opus works in.
pub const RATE: u32 = 48_000;
/// What a voice message takes a second, in bits; WhatsApp's own are alike.
const BIT_RATE: i32 = 32_000;
const BARS: usize = 64;
/// How often the window hears how loud it is.
const BEAT: usize = RATE as usize / 10;
/// Nobody means to record for longer.
const LONGEST: usize = RATE as usize * 60 * 30;
/// The loudest of a recording below this is a microphone that hears nothing.
const SILENT: u16 = 16;

/// A recording, ready to send.
pub struct Voice {
    pub file: Vec<u8>,
    pub seconds: u32,
    /// How loud it is along its length, 0 to 100.
    pub waveform: Vec<u8>,
}

/// Samples as a voice message.
pub fn encode(samples: &[i16]) -> Result<Voice> {
    let mut encoder = OpusEncoder::new(RATE as i32, 1, Application::Voip).map_err(|err| anyhow!("{err}"))?;
    encoder.bitrate_bps = BIT_RATE;
    let file = encoder.encode_ogg_s16(samples, Vec::new()).map_err(|err| anyhow!("{err}"))?;
    let seconds = (samples.len() as f32 / RATE as f32).round().max(1.0) as u32;
    Ok(Voice { file, seconds, waveform: waveform(samples) })
}

fn loudest(samples: &[i16]) -> u16 {
    samples.iter().map(|sample| sample.unsigned_abs()).max().unwrap_or(0)
}

/// How loud each 64th is, against the loudest.
fn waveform(samples: &[i16]) -> Vec<u8> {
    let peak = f32::from(loudest(samples).max(1));
    (0..BARS)
        .map(|bar| {
            let part = &samples[samples.len() * bar / BARS..samples.len() * (bar + 1) / BARS];
            (f32::from(loudest(part)) / peak * 100.0).round() as u8
        })
        .collect()
}

#[derive(Default)]
struct Heard {
    samples: Vec<i16>,
    /// Paused: what the microphone says meanwhile is not kept.
    paused: bool,
    failed: Option<String>,
}

/// A recording under way. Dropped, the microphone is let go.
pub struct Recorder {
    heard: Arc<Mutex<Heard>>,
    listening: tokio::task::JoinHandle<()>,
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.listening.abort();
    }
}

impl Recorder {
    /// Starts to record. `level` hears ten times a second how long it is, in
    /// milliseconds, and how loud, 0 to 100.
    pub fn start(level: impl Fn(u64, u8) + Send + 'static) -> Result<Self> {
        let (said, hears) = mpsc::unbounded_channel();
        let microphone = microphone::open(said)?;
        Ok(Self::listen(hears, microphone, level))
    }

    /// Keeps what `hears` brings, as long as the recorder lives, and holds the
    /// microphone it comes from.
    fn listen(
        mut hears: mpsc::UnboundedReceiver<io::Result<Vec<i16>>>,
        microphone: impl Send + 'static,
        level: impl Fn(u64, u8) + Send + 'static,
    ) -> Self {
        let heard = Arc::new(Mutex::new(Heard::default()));
        let kept = heard.clone();
        let listening = tokio::spawn(async move {
            let _microphone = microphone;
            let mut told = 0;
            while let Some(said) = hears.recv().await {
                let mut heard = kept.lock().unwrap_or_else(PoisonError::into_inner);
                match said {
                    Ok(samples) if !heard.paused => heard.samples.extend(samples),
                    Ok(_) => {}
                    Err(err) => heard.failed = Some(err.to_string()),
                }
                let length = heard.samples.len();
                if length > LONGEST {
                    return;
                }
                if length >= told + BEAT {
                    let loud = f32::from(loudest(&heard.samples[told..])) / f32::from(i16::MAX);
                    told = length;
                    drop(heard);
                    // As the ear has it: half as loud is far less than half the wave.
                    level(length as u64 * 1_000 / u64::from(RATE), (loud.sqrt() * 100.0) as u8);
                }
            }
        });
        Self { heard, listening }
    }

    pub fn pause(&self, paused: bool) {
        self.heard.lock().unwrap_or_else(PoisonError::into_inner).paused = paused;
    }

    /// The end of the recording, as a voice message.
    pub async fn finish(self) -> Result<Voice> {
        let heard = std::mem::take(&mut *self.heard.lock().unwrap_or_else(PoisonError::into_inner));
        drop(self);
        if let Some(why) = heard.failed.filter(|_| heard.samples.is_empty()) {
            return Err(anyhow!("The microphone could not be used: {why}"));
        }
        ensure!(heard.samples.len() > RATE as usize / 4, "Nothing was recorded. Is a microphone connected?");
        ensure!(loudest(&heard.samples) > SILENT, "The microphone heard nothing. Is it muted, or another one chosen?");
        tokio::task::spawn_blocking(move || encode(&heard.samples)).await.context("making the voice message")?
    }
}

/// The default microphone, through the sound server's own recorder, as calls do.
#[cfg(target_os = "linux")]
mod microphone {
    use std::{io, process::Stdio};

    use anyhow::{Context, Result};
    use tokio::{
        io::AsyncReadExt,
        process::{Child, Command},
        sync::mpsc::UnboundedSender,
    };

    use super::RATE;

    pub fn open(said: UnboundedSender<io::Result<Vec<i16>>>) -> Result<Child> {
        let mut recorder = Command::new("parec")
            .args(["--raw", "--format=s16le", "--channels=1", "--latency-msec=50", "--client-name=Orither"])
            .arg(format!("--rate={RATE}"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .context("The microphone could not be used: parec is not installed")?;
        let (Some(mut sound), Some(mut errors)) = (recorder.stdout.take(), recorder.stderr.take()) else {
            unreachable!("both are piped");
        };
        tokio::spawn(async move {
            let mut block = vec![0u8; 9_600];
            // A sample cut in two by the end of a block waits for its other half.
            let mut kept = 0;
            loop {
                match sound.read(&mut block[kept..]).await {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        let have = kept + read;
                        let samples = block[..have].as_chunks::<2>().0.iter().map(|pair| i16::from_le_bytes(*pair));
                        if said.send(Ok(samples.collect())).is_err() {
                            return;
                        }
                        kept = have % 2;
                        block[0] = block[have - 1];
                    }
                }
            }
            let mut why = String::new();
            let _ = errors.read_to_string(&mut why).await;
            let why = why.lines().last().unwrap_or("it stopped").to_owned();
            let _ = said.send(Err(io::Error::other(why)));
        });
        Ok(recorder)
    }
}

/// The default microphone, through WASAPI, which converts to what is asked.
#[cfg(windows)]
mod microphone {
    use std::{
        io,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread,
        time::Duration,
    };

    use anyhow::Result;
    use tokio::sync::mpsc::UnboundedSender;
    use windows::Win32::{
        Media::Audio::{
            AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
            MMDeviceEnumerator, WAVE_FORMAT_PCM, WAVEFORMATEX, eCapture, eCommunications,
        },
        System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize},
    };

    use super::RATE;

    /// Ends the thread that records when dropped.
    pub struct Open(Arc<AtomicBool>);

    impl Drop for Open {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    pub fn open(said: UnboundedSender<io::Result<Vec<i16>>>) -> Result<Open> {
        let over = Arc::new(AtomicBool::new(false));
        let ended = over.clone();
        thread::spawn(move || {
            // SAFETY: COM is started for this thread, and ended after all it made is gone.
            unsafe {
                let started = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
                if let Err(err) = record(&said, &ended) {
                    let _ = said.send(Err(io::Error::other(err.message())));
                }
                if started {
                    CoUninitialize();
                }
            }
        });
        Ok(Open(over))
    }

    /// Records until `over`.
    ///
    /// # Safety
    /// COM is started on this thread.
    unsafe fn record(said: &UnboundedSender<io::Result<Vec<i16>>>, over: &AtomicBool) -> windows::core::Result<()> {
        // SAFETY: the format outlives `Initialize`, and each buffer is read before it is released.
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IAudioClient =
                devices.GetDefaultAudioEndpoint(eCapture, eCommunications)?.Activate(CLSCTX_ALL, None)?;
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: RATE,
                nAvgBytesPerSec: RATE * 2,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let converted = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            // A fifth of a second, in the 100 nanoseconds WASAPI counts in.
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, converted, 2_000_000, 0, &raw const format, None)?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            while !over.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(50));
                while capture.GetNextPacketSize()? > 0 {
                    let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                    capture.GetBuffer(&raw mut data, &raw mut frames, &raw mut flags, None, None)?;
                    let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                    let samples = if silent || data.is_null() {
                        vec![0; frames as usize]
                    } else {
                        std::slice::from_raw_parts(data.cast::<i16>(), frames as usize).to_vec()
                    };
                    capture.ReleaseBuffer(frames)?;
                    if said.send(Ok(samples)).is_err() {
                        return Ok(());
                    }
                }
            }
            client.Stop()
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod microphone {
    use std::io;

    use anyhow::{Result, bail};
    use tokio::sync::mpsc::UnboundedSender;

    pub fn open(_said: UnboundedSender<io::Result<Vec<i16>>>) -> Result<()> {
        bail!("Voice messages are only recorded on Linux and Windows for now")
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use opus_pure::{MAX_PACKET_SAMPLES, OggOpusReader, Trim};

    use super::*;

    fn tone(seconds: f32, loud: f32) -> Vec<i16> {
        let count = (RATE as f32 * seconds) as usize;
        (0..count).map(|n| ((n as f32 * 330.0 * std::f32::consts::TAU / RATE as f32).sin() * loud) as i16).collect()
    }

    /// The samples of a voice message, as its player hears them.
    fn decoded(file: &[u8]) -> Vec<f32> {
        let mut reader = OggOpusReader::new_strict(file).unwrap();
        assert_eq!(reader.head().channel_count, 1);
        let mut decoder = reader.head().decoder(RATE as i32).unwrap();
        let mut trim = Trim::new(reader.head(), RATE as i32, 1).unwrap();
        let mut block = vec![0.0; MAX_PACKET_SAMPLES];
        let mut all = Vec::new();
        for packet in reader.packets() {
            let packet = packet.unwrap();
            let count = decoder.decode(&packet.data, MAX_PACKET_SAMPLES, &mut block).unwrap();
            all.extend_from_slice(trim.keep(&packet, &block[..count]));
        }
        all
    }

    #[test]
    fn a_tone_comes_back_as_long_and_as_high_as_it_went_in() {
        let voice = encode(&tone(2.5, 9_000.0)).unwrap();
        assert_eq!(voice.seconds, 3);
        let heard = decoded(&voice.file);
        assert_eq!(heard.len(), RATE as usize * 5 / 2);
        let waves = heard.windows(2).filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0).count();
        assert!((waves as f32 / 2.5 - 330.0).abs() < 5.0, "{waves} waves");
    }

    #[test]
    fn the_bars_follow_how_loud_it_is() {
        let mut samples = tone(1.0, 2_000.0);
        samples.extend(tone(1.0, 20_000.0));
        let bars = waveform(&samples);
        assert_eq!(bars.len(), BARS);
        assert!(bars[..30].iter().all(|bar| (5..20).contains(bar)) && bars[34..].iter().all(|bar| *bar > 90), "{bars:?}");
        assert_eq!(waveform(&[]), [0; BARS]);
    }

    #[tokio::test]
    async fn a_recording_keeps_what_was_said_while_it_was_not_paused() {
        let (said, hears) = mpsc::unbounded_channel();
        let (beat, mut beats) = mpsc::unbounded_channel();
        let recorder = Recorder::listen(hears, (), move |length, loud| beat.send((length, loud)).unwrap());
        said.send(Ok(tone(0.5, 9_000.0))).unwrap();
        let (length, loud) = beats.recv().await.unwrap();
        assert!(length == 500 && (45..60).contains(&loud), "{length} {loud}");
        recorder.pause(true);
        said.send(Ok(tone(3.0, 9_000.0))).unwrap();
        // Until what was said in the pause was heard, and let go.
        tokio::time::sleep(Duration::from_millis(50)).await;
        recorder.pause(false);
        said.send(Ok(tone(0.5, 9_000.0))).unwrap();
        assert_eq!(beats.recv().await.unwrap().0, 1_000);
        assert_eq!(recorder.finish().await.unwrap().seconds, 1);
    }

    #[tokio::test]
    async fn nothing_heard_is_said_and_not_sent() {
        let (said, hears) = mpsc::unbounded_channel();
        said.send(Err(io::Error::other("Connection refused"))).unwrap();
        let recorder = Recorder::listen(hears, (), |_, _| ());
        tokio::time::sleep(Duration::from_millis(50)).await;
        let why = recorder.finish().await.err().unwrap().to_string();
        assert!(why.contains("Connection refused"), "{why}");
        let (said, hears) = mpsc::unbounded_channel();
        said.send(Ok(vec![0; RATE as usize])).unwrap();
        let recorder = Recorder::listen(hears, (), |_, _| ());
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(recorder.finish().await.err().unwrap().to_string().contains("heard nothing"));
    }
}
