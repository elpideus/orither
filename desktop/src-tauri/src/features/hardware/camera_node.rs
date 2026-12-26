//! The webcam in PipeWire, where Discord, GNOME's programs and browsers that ask the camera
//! portal look for cameras. WirePlumber looks at a camera once, as its device appears, and
//! v4l2loopback's is none until [`super::webcam`] has put a picture on it, so WirePlumber
//! leaves it out. Orither then has PipeWire list it, through a `pw-cli` that stays open:
//! PipeWire takes the camera away again as that ends.

use std::{
    env,
    io::{self, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    task::JoinHandle,
    time::{Instant, sleep, sleep_until},
};

use super::CAMERA_LABEL;

/// How long PipeWire gets to finish what it is at before this looks at its cameras.
const SETTLES: Duration = Duration::from_millis(500);
/// How soon PipeWire is asked anew once it went away, and how seldom while it stays away.
const AGAIN: Duration = Duration::from_secs(1);
const AGAIN_AT_MOST: Duration = Duration::from_secs(60);

/// Keeps the webcam among PipeWire's cameras for as long as it lives.
pub struct CameraNode(JoinHandle<()>);

impl CameraNode {
    /// The webcam at `path` has to show a picture by now. PipeWire remembers the size it has,
    /// so one that opens again with another size takes a new node.
    pub fn of(path: &Path) -> Self {
        Self::asked_for(path, request(path))
    }

    fn asked_for(path: &Path, request: String) -> Self {
        Self(tokio::spawn(keep(path.to_owned(), request)))
    }
}

impl Drop for CameraNode {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Lists the camera again each time PipeWire was gone. Without PipeWire there is nothing to
/// do, as programs then only know the device itself.
async fn keep(path: PathBuf, request: String) {
    let (mut wait, mut said) = (AGAIN, false);
    loop {
        match list(&path, &request).await {
            Ok(()) => (wait, said) = (AGAIN, false),
            Err(err) => {
                if !said {
                    tracing::info!("programs that look for cameras through PipeWire do not find the phone's: {err:#}");
                }
                if err.downcast_ref::<io::Error>().is_some_and(|err| err.kind() == io::ErrorKind::NotFound) {
                    return;
                }
                (wait, said) = ((wait * 2).min(AGAIN_AT_MOST), true);
            }
        }
        sleep(wait).await;
    }
}

/// Follows PipeWire's cameras, and lists this one while nobody else does. Ends well when
/// PipeWire went away, or when WirePlumber lists the camera after all, as it does once it
/// starts anew: there would be two of it.
async fn list(path: &Path, request: &str) -> Result<()> {
    // Not a pipe: pw-cli does not notice when one closes, so after a crash of Orither it would
    // run on, and keep the camera listed.
    let (mut asks, input) = UnixStream::pair()?;
    let mut pipewire = tool("pw-cli")
        .stdin(OwnedFd::from(input))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("running pw-cli")?;
    let mut says = BufReader::new(pipewire.stdout.take().context("pw-cli says nothing")?).lines();
    let (mut answered, mut listed) = (false, false);
    let mut look_at = None;
    loop {
        tokio::select! {
            line = says.next_line() => match line? {
                None if answered => return Ok(()),
                None => bail!("PipeWire does not run"),
                Some(line) if is_news(&line) => {
                    answered = true;
                    look_at.get_or_insert_with(|| Instant::now() + SETTLES);
                }
                Some(_) => {}
            },
            () = sleep_until(look_at.unwrap_or_else(Instant::now)), if look_at.is_some() => {
                look_at = None;
                match (listed, cameras(&dump().await?, path)?) {
                    (false, 0) => {
                        asks.write_all(request.as_bytes())?;
                        listed = true;
                        look_at = Some(Instant::now() + SETTLES);
                    }
                    (true, 0) => bail!("PipeWire does not take it"),
                    (true, 2..) => return Ok(()),
                    _ => {}
                }
            }
        }
    }
}

/// One of PipeWire's own programs. In an AppImage it would load the image's libraries, which
/// are not the ones it was built with.
fn tool(name: &str) -> Command {
    let mut command = Command::new(name);
    if env::var_os("APPDIR").is_some() {
        command.env_remove("LD_LIBRARY_PATH");
    }
    command.kill_on_drop(true);
    command
}

/// Asks for the camera in a line that pw-cli takes. Last by priority, so that a camera of this
/// computer's own stays the first choice.
fn request(path: &Path) -> String {
    format!(
        "create-node spa-node-factory {{ factory.name = api.v4l2.source api.v4l2.path = \"{}\" node.name = \"orither_camera\" \
         node.description = \"{CAMERA_LABEL}\" node.nick = \"{CAMERA_LABEL}\" media.class = \"Video/Source\" media.role = \"Camera\" \
         node.pause-on-idle = false priority.session = 1 priority.driver = 1 }}\n",
        path.display()
    )
}

/// Whether a line of pw-cli's says that PipeWire answered, or that a camera came or went.
fn is_news(line: &str) -> bool {
    line.contains(" is named '") || line.contains("media.class = \"Video/Source\"")
}

/// All that PipeWire has, as JSON.
async fn dump() -> Result<Vec<u8>> {
    let output = tool("pw-dump").stdin(Stdio::null()).stderr(Stdio::null()).output().await.context("running pw-dump")?;
    ensure!(output.status.success(), "PipeWire does not say what it has");
    Ok(output.stdout)
}

/// How many times programs find the camera at `path`, whoever lists it. WirePlumber has a
/// device of the same path even where it makes no camera of it.
fn cameras(dump: &[u8], path: &Path) -> Result<usize> {
    let objects: Vec<Value> = serde_json::from_slice(dump).context("reading what PipeWire has")?;
    let is_it = |object: &&Value| {
        let props = &object["info"]["props"];
        object["type"] == "PipeWire:Interface:Node" && props["media.class"] == "Video/Source" && props["api.v4l2.path"].as_str().map(Path::new) == Some(path)
    };
    Ok(objects.iter().filter(is_it).count())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const PATH: &str = "/dev/video0";

    fn object(kind: &str, class: &str, path: &str) -> Value {
        json!({ "id": 45, "type": format!("PipeWire:Interface:{kind}"), "info": { "props": { "media.class": class, "api.v4l2.path": path } } })
    }

    fn found(objects: &[Value]) -> usize {
        cameras(&serde_json::to_vec(objects).unwrap(), Path::new(PATH)).unwrap()
    }

    #[test]
    fn a_device_without_a_camera_is_not_listed() {
        let others = [
            object("Device", "Video/Device", PATH),
            object("Node", "Video/Source", "/dev/video1"),
            json!({ "id": 0, "type": "PipeWire:Interface:Core", "info": { "props": {} } }),
            json!({ "id": 60, "type": "PipeWire:Interface:Metadata", "metadata": [] }),
        ];
        assert_eq!(found(&others), 0);
        assert_eq!(found(&[&others[..], &[object("Node", "Video/Source", PATH)]].concat()), 1);
    }

    #[test]
    fn what_is_no_list_is_an_error() {
        assert!(cameras(b"", Path::new(PATH)).is_err());
    }

    #[test]
    fn the_request_is_one_line_and_goes_with_who_asked() {
        let request = request(Path::new(PATH));
        assert!(request.starts_with("create-node spa-node-factory { factory.name = api.v4l2.source api.v4l2.path = \"/dev/video0\" "));
        assert!(request.ends_with(" }\n") && request.lines().count() == 1);
        assert!(request.contains("node.description = \"Orither Camera\"") && request.contains("media.role = \"Camera\""));
        assert!(!request.contains("linger"));
    }

    #[test]
    fn only_an_answer_and_cameras_are_news() {
        assert!(is_news(">> remote 0 is named 'pipewire-0'"));
        assert!(is_news(" \t\tmedia.class = \"Video/Source\""));
        assert!(!is_news("remote 0 added global: \tid 46, type PipeWire:Interface:Client/3"));
        assert!(!is_news(" \t\tmedia.class = \"Stream/Output/Audio\""));
    }

    /// A node of PipeWire's own that opens nothing, under the camera's words.
    fn stand_in(path: &Path, name: &str) -> String {
        request(path).replace("api.v4l2.source", "support.node.driver").replace("orither_camera", name)
    }

    /// Waits until the camera at `path` is listed once, by `name`, or not at all.
    async fn lists(path: &Path, name: Option<&str>) {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let dump = dump().await.unwrap();
            let named = name.is_none_or(|name| String::from_utf8_lossy(&dump).contains(&format!("\"{name}\"")));
            if named && cameras(&dump, path).unwrap() == usize::from(name.is_some()) {
                return;
            }
            assert!(Instant::now() < until, "still not listed as {name:?} alone");
            sleep(Duration::from_millis(100)).await;
        }
    }

    #[tokio::test]
    #[ignore = "needs a PipeWire of its own: tools/testbed/monitor.sh run"]
    async fn the_camera_is_listed_once_whoever_lists_it() {
        let runtime = env::var("XDG_RUNTIME_DIR").unwrap();
        assert!(runtime.contains("orither-testbed"), "this is somebody's own PipeWire");
        let path = Path::new("/dev/orither-test");
        lists(path, None).await;
        let node = CameraNode::asked_for(path, stand_in(path, "ours"));
        lists(path, Some("ours")).await;

        let (mut asks, input) = UnixStream::pair().unwrap();
        let mut other = tool("pw-cli").stdin(OwnedFd::from(input)).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        asks.write_all(stand_in(path, "theirs").as_bytes()).unwrap();
        lists(path, Some("theirs")).await;
        drop(asks);
        assert!(other.wait().await.unwrap().success());
        lists(path, Some("ours")).await;

        drop(node);
        lists(path, None).await;
    }
}
