//! The capture in a program of its own, `orither-capture`, for Orither's AppImage.
//!
//! The AppImage carries the GStreamer of the system it is built on, Ubuntu 22.04's 1.20,
//! because WebKit needs one that matches it. That GStreamer's PipeWire source (from PipeWire
//! 0.3.48) cannot take pictures from today's desktops ("error alloc buffers: Invalid
//! argument"), and its NVENC knows only the presets NVIDIA's drivers dropped. One process
//! cannot hold two GStreamers, so the capture runs in a helper started with none of the
//! AppImage's environment and the system's libraries ahead of the bundled ones: the system's
//! GStreamer, as Orither from a package uses. Its pictures come back on its standard output,
//! and the key frames and bit rates the pacer asks for go to its standard input.
//!
//! The PipeWire connection the portal opened is handed down as an inherited descriptor.

use std::{
    cell::Cell,
    env,
    io::{self, BufReader, BufWriter, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
};

use anyhow::{Context, Result, anyhow, bail};

use crate::{
    capture::{Encoder, Frame},
    session::{self, Control, Picture, Video},
};

pub const NAME: &str = "orither-capture";
/// Names another helper to use, wherever Orither runs, for tests.
const OVERRIDE: &str = "ORITHER_CAPTURE_HELPER";
/// Where systems keep their libraries, Debian's, Fedora's, then Arch's way.
const SYSTEM_LIBRARIES: [&str; 3] = ["/usr/lib/x86_64-linux-gnu", "/usr/lib64", "/usr/lib"];
/// What the helper keeps of Orither's environment: who and where it runs, and logging.
const KEPT: [&str; 14] = [
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LC_ALL",
    "XDG_RUNTIME_DIR",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "DBUS_SESSION_BUS_ADDRESS",
    "WAYLAND_DISPLAY",
    "DISPLAY",
    "RUST_LOG",
    "GST_DEBUG",
];

const STARTED: u8 = 1;
const FRAME: u8 = 2;
const FAILED: u8 = 3;
const KEY_FRAME: u8 = 1;
const KBPS: u8 = 2;
const RESIZE: u8 = 3;
const KEY: u8 = 1;
const CONFIG: u8 = 2;
/// The frame starts a new size, which follows its time.
const SIZED: u8 = 4;
/// No picture is anywhere near this; a length beyond it means the stream is not the helper's.
const LARGEST: usize = 64 << 20;

/// What the helper says, each a byte for its kind and then its fields, big-endian.
#[derive(Debug, PartialEq)]
pub(crate) enum Record {
    /// The capture runs: its encoder and size. Pictures follow.
    Started { encoder: String, width: u32, height: u32 },
    Frame(Frame),
    /// It could not capture, and why.
    Failed(String),
}

pub(crate) fn write_record(out: &mut impl Write, record: &Record) -> io::Result<()> {
    match record {
        Record::Started { encoder, width, height } => {
            out.write_all(&[STARTED, encoder.len().min(255) as u8])?;
            out.write_all(&encoder.as_bytes()[..encoder.len().min(255)])?;
            out.write_all(&width.to_be_bytes())?;
            out.write_all(&height.to_be_bytes())
        }
        Record::Frame(frame) => {
            let flags = if frame.key { KEY } else { 0 } | if frame.config { CONFIG } else { 0 } | if frame.size.is_some() { SIZED } else { 0 };
            out.write_all(&[FRAME, flags])?;
            out.write_all(&frame.pts.to_be_bytes())?;
            if let Some((width, height)) = frame.size {
                out.write_all(&width.to_be_bytes())?;
                out.write_all(&height.to_be_bytes())?;
            }
            out.write_all(&(frame.data.len() as u32).to_be_bytes())?;
            out.write_all(&frame.data)
        }
        Record::Failed(why) => {
            out.write_all(&[FAILED])?;
            out.write_all(&(why.len() as u32).to_be_bytes())?;
            out.write_all(why.as_bytes())
        }
    }
}

pub(crate) fn read_record(input: &mut impl Read) -> io::Result<Record> {
    let byte = |input: &mut dyn Read| -> io::Result<u8> {
        let mut one = [0];
        input.read_exact(&mut one)?;
        Ok(one[0])
    };
    let number = |input: &mut dyn Read| -> io::Result<u32> {
        let mut four = [0; 4];
        input.read_exact(&mut four)?;
        Ok(u32::from_be_bytes(four))
    };
    let bytes = |input: &mut dyn Read, length: usize| -> io::Result<Vec<u8>> {
        if length > LARGEST {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "a record too large"));
        }
        let mut read = vec![0; length];
        input.read_exact(&mut read)?;
        Ok(read)
    };
    match byte(input)? {
        STARTED => {
            let length = usize::from(byte(input)?);
            let encoder = String::from_utf8_lossy(&bytes(input, length)?).into_owned();
            Ok(Record::Started { encoder, width: number(input)?, height: number(input)? })
        }
        FRAME => {
            let flags = byte(input)?;
            let mut eight = [0; 8];
            input.read_exact(&mut eight)?;
            let size = if flags & SIZED != 0 { Some((number(input)?, number(input)?)) } else { None };
            let length = number(input)? as usize;
            let data = bytes(input, length)?;
            Ok(Record::Frame(Frame { data, pts: u64::from_be_bytes(eight), key: flags & KEY != 0, config: flags & CONFIG != 0, size }))
        }
        FAILED => {
            let length = number(input)? as usize;
            Ok(Record::Failed(String::from_utf8_lossy(&bytes(input, length)?).into_owned()))
        }
        other => Err(io::Error::new(io::ErrorKind::InvalidData, format!("a record of kind {other}"))),
    }
}

/// How starting the helper went wrong.
pub(crate) enum Failure {
    /// It could not run, or ended saying nothing: the capture may still work here.
    Absent(anyhow::Error),
    /// It ran, could not capture, and said why.
    Ran(anyhow::Error),
}

pub(crate) struct Sidecar {
    program: PathBuf,
    libraries: PathBuf,
}

impl Sidecar {
    /// The helper, when Orither runs from an AppImage (`APPDIR`) and the system has a GStreamer
    /// of its own; none otherwise, and the capture runs in Orither.
    pub(crate) fn wanted() -> Option<Self> {
        let program = match env::var_os(OVERRIDE) {
            Some(program) => PathBuf::from(program),
            None if env::var_os("APPDIR").is_some() => env::current_exe().ok()?.parent()?.join(NAME),
            None => return None,
        };
        let libraries = SYSTEM_LIBRARIES.iter().map(PathBuf::from).find(|folder| folder.join("libgstreamer-1.0.so.0").exists())?;
        program.is_file().then_some(Self { program, libraries })
    }

    /// Starts the helper on the portal's PipeWire connection, and waits until it says that the
    /// capture runs, and at what size, or why it does not.
    pub(crate) fn start(&self, pipewire: &OwnedFd, node: u32, serial: Option<u64>, picture: Picture) -> Result<Video, Failure> {
        let fd = pipewire.as_raw_fd();
        let mut command = Command::new(&self.program);
        command.env_clear();
        for name in KEPT {
            if let Some(value) = env::var_os(name) {
                command.env(name, value);
            }
        }
        // Ahead of the AppImage's libraries, which the helper's RUNPATH names.
        command.env("PATH", "/usr/local/bin:/usr/bin:/bin").env("LD_LIBRARY_PATH", &self.libraries);
        let or_none = |value: Option<String>| value.unwrap_or_else(|| "-".into());
        command.args([
            "--fd".into(),
            fd.to_string(),
            "--node".into(),
            node.to_string(),
            "--serial".into(),
            or_none(serial.map(|serial| serial.to_string())),
            "--width".into(),
            picture.width.to_string(),
            "--height".into(),
            picture.height.to_string(),
            "--fps".into(),
            picture.fps.to_string(),
            "--kbps".into(),
            picture.kbps.to_string(),
            "--encoder".into(),
            or_none(picture.encoder.map(|encoder| encoder.name().to_owned())),
        ]);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
        // SAFETY: between fork and exec only fcntl runs, which is async-signal-safe. It lets the
        // helper keep the PipeWire connection, which Rust opened close-on-exec.
        unsafe {
            command.pre_exec(move || {
                if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command.spawn().with_context(|| format!("starting {}", self.program.display())).map_err(Failure::Absent)?;
        let mut out = BufReader::new(child.stdout.take().expect("piped"));
        let mut input = child.stdin.take().expect("piped");
        let (encoder, size) = match read_record(&mut out) {
            Ok(Record::Started { encoder, width, height }) => (encoder, (width, height)),
            Ok(Record::Failed(why)) => {
                let _ = child.wait();
                return Err(Failure::Ran(anyhow!(why)));
            }
            Ok(Record::Frame(_)) => return Err(Failure::Absent(anyhow!("the helper sent a picture before it started"))),
            Err(err) => {
                let status = child.wait();
                return Err(Failure::Absent(anyhow!("the helper said nothing ({err}) and ended: {status:?}")));
            }
        };
        tracing::info!("capturing in {NAME}, on the system's GStreamer, with {encoder}");

        let (frames_in, frames) = mpsc::channel();
        let (control, controls) = mpsc::channel::<Control>();
        let reading = thread::Builder::new().name("capture helper".into()).spawn(move || {
            loop {
                match read_record(&mut out) {
                    Ok(Record::Frame(frame)) => {
                        if frames_in.send(frame).is_err() {
                            break;
                        }
                    }
                    Ok(Record::Failed(why)) => {
                        tracing::warn!("the monitor's pictures stopped: {why}");
                        break;
                    }
                    Ok(Record::Started { .. }) => {}
                    Err(_) => break,
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        });
        // Dropping the input, as the video goes, ends the helper.
        let steering = thread::Builder::new().name("capture helper control".into()).spawn(move || {
            while let Ok(control) = controls.recv() {
                let sent = match control {
                    Control::KeyFrame => input.write_all(&[KEY_FRAME]),
                    Control::Kbps(kbps) => input.write_all(&[KBPS]).and_then(|()| input.write_all(&kbps.to_be_bytes())),
                    Control::Resize(width, height) => input
                        .write_all(&[RESIZE])
                        .and_then(|()| input.write_all(&width.to_be_bytes()))
                        .and_then(|()| input.write_all(&height.to_be_bytes())),
                };
                if sent.and_then(|()| input.flush()).is_err() {
                    break;
                }
            }
        });
        if let Err(err) = reading.and(steering) {
            return Err(Failure::Absent(err.into()));
        }
        let encoder = Encoder::by_name(&encoder).unwrap_or(Encoder::X264);
        Ok(Video::from_parts(frames, control, encoder, size))
    }
}

/// What the helper was asked for.
struct Asked {
    fd: i32,
    node: u32,
    serial: Option<u64>,
    picture: Picture,
}

fn asked(mut args: impl Iterator<Item = String>) -> Result<Asked> {
    let mut asked = Asked { fd: -1, node: 0, serial: None, picture: Picture { width: 0, height: 0, fps: 60, kbps: 8000, encoder: None } };
    while let Some(name) = args.next() {
        let value = args.next().with_context(|| format!("{name} needs a value"))?;
        let given = |value: &str| (value != "-").then(|| value.to_owned());
        match name.as_str() {
            "--fd" => asked.fd = value.parse()?,
            "--node" => asked.node = value.parse()?,
            "--serial" => asked.serial = given(&value).map(|serial| serial.parse()).transpose()?,
            "--width" => asked.picture.width = value.parse()?,
            "--height" => asked.picture.height = value.parse()?,
            "--fps" => asked.picture.fps = value.parse()?,
            "--kbps" => asked.picture.kbps = value.parse()?,
            "--encoder" => {
                asked.picture.encoder = given(&value).map(|name| Encoder::by_name(&name).with_context(|| format!("no encoder {name}"))).transpose()?
            }
            other => bail!("no option {other}"),
        }
    }
    if asked.fd < 0 {
        bail!("--fd is missing");
    }
    Ok(asked)
}

/// The helper itself: captures as asked on the command line, until Orither closes its input or
/// stops reading.
pub fn serve(args: impl Iterator<Item = String>) -> Result<()> {
    let Asked { fd, node, serial, picture } = asked(args)?;
    // SAFETY: Orither handed this descriptor down for the helper alone.
    let pipewire = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut out = BufWriter::new(io::stdout().lock());
    let (capture, first, (width, height)) = match session::open_capture(pipewire, node, serial, picture) {
        Ok(opened) => opened,
        Err(err) => {
            write_record(&mut out, &Record::Failed(format!("{err:#}")))?;
            return Ok(out.flush()?);
        }
    };
    write_record(&mut out, &Record::Started { encoder: capture.encoder().name().into(), width, height })?;
    for frame in first {
        write_record(&mut out, &Record::Frame(frame))?;
    }
    out.flush()?;

    let (tell, controls) = mpsc::channel();
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        let mut kind = [0];
        let number = |input: &mut io::StdinLock| {
            let mut four = [0; 4];
            input.read_exact(&mut four).ok().map(|()| u32::from_be_bytes(four))
        };
        while input.read_exact(&mut kind).is_ok() {
            let control = match kind[0] {
                KEY_FRAME => Control::KeyFrame,
                KBPS => match number(&mut input) {
                    Some(kbps) => Control::Kbps(kbps),
                    None => break,
                },
                RESIZE => match (number(&mut input), number(&mut input)) {
                    (Some(width), Some(height)) => Control::Resize(width, height),
                    _ => break,
                },
                _ => break,
            };
            if tell.send(control).is_err() {
                break;
            }
        }
        // Orither closed its end: the helper is done.
    });
    let ended = Cell::new(false);
    session::pump(
        capture,
        || match controls.try_recv() {
            Ok(control) => Some(control),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                ended.set(true);
                None
            }
        },
        |frame| !ended.get() && write_record(&mut out, &Record::Frame(frame)).and_then(|()| out.flush()).is_ok(),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_read_back_as_written() {
        let records = [
            Record::Started { encoder: "nvh264enc".into(), width: 2560, height: 1440 },
            Record::Frame(Frame { data: vec![0, 0, 0, 1, 0x67, 9], pts: 1_234_567, key: false, config: true, size: None }),
            Record::Frame(Frame { data: vec![0, 0, 1, 0x65], pts: 1_234_568, key: true, config: false, size: None }),
            // The first after the output was turned upright.
            Record::Frame(Frame { data: vec![0, 0, 0, 1, 0x67, 7], pts: 1_234_569, key: false, config: true, size: Some((1080, 2400)) }),
            Record::Failed("no H.264 encoder".into()),
        ];
        let mut written = Vec::new();
        for record in &records {
            write_record(&mut written, record).unwrap();
        }
        let mut reading = written.as_slice();
        for record in &records {
            assert_eq!(&read_record(&mut reading).unwrap(), record);
        }
        assert!(read_record(&mut reading).is_err());
    }

    #[test]
    fn something_else_on_the_pipe_is_refused() {
        assert!(read_record(&mut [9u8, 0, 0].as_slice()).is_err());
        // A picture far larger than any.
        assert!(read_record(&mut [FRAME, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff].as_slice()).is_err());
    }

    #[test]
    fn reads_what_it_is_asked_for() {
        let args = ["--fd", "7", "--node", "44", "--serial", "-", "--width", "0", "--height", "0", "--fps", "60", "--kbps", "20000", "--encoder", "-"];
        let first = asked(args.iter().map(|arg| (*arg).to_owned())).unwrap();
        assert_eq!((first.fd, first.node, first.serial, first.picture.kbps), (7, 44, None, 20000));
        assert!(first.picture.encoder.is_none());
        let args = ["--fd", "7", "--serial", "812", "--encoder", "x264"];
        let second = asked(args.iter().map(|arg| (*arg).to_owned())).unwrap();
        assert_eq!((second.serial, second.picture.encoder), (Some(812), Some(Encoder::X264)));
        assert!(super::asked(["--node", "1"].iter().map(|arg| (*arg).to_owned())).is_err());
    }
}
