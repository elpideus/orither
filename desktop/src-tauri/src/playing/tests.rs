use std::{fs, path::Path, sync::atomic::{AtomicU32, Ordering}, time::Instant};

use super::*;

/// A file of this many bytes that differ, gone again after the test.
struct Sample(PathBuf, Vec<u8>);

impl Sample {
    fn of(length: usize) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("orither-playing-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let bytes: Vec<u8> = (0..length).map(|at| (at * 7 + at / 251) as u8).collect();
        let path = std::env::temp_dir().join(name);
        fs::write(&path, &bytes).unwrap();
        Self(path, bytes)
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn open(playing: &Arc<Playing>, file: &Path, to_send: bool) -> (u16, String) {
    let address = playing.open(file.into(), Some("video/mp4".into()), to_send).unwrap();
    let (port, name) = address.strip_prefix("http://127.0.0.1:").unwrap().split_once('/').unwrap();
    (port.parse().unwrap(), name.into())
}

/// What comes back for these very bytes: nothing at all, if the connection is only closed.
async fn told(port: u16, request: &str) -> Vec<u8> {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
    let _ = stream.write_all(request.as_bytes()).await;
    let mut answer = Vec::new();
    let _ = timeout(Duration::from_secs(10), stream.read_to_end(&mut answer)).await.expect("closed in time");
    answer
}

/// The head and the content of an answer.
async fn asked(port: u16, name: &str, more: &str) -> (String, Vec<u8>) {
    let answer = told(port, &format!("GET /{name} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{more}\r\n")).await;
    let end = answer.windows(4).position(|four| four == b"\r\n\r\n").expect("an answer") + 4;
    (String::from_utf8(answer[..end].to_vec()).unwrap(), answer[end..].to_vec())
}

#[tokio::test]
async fn a_player_gets_the_file_whole_or_in_parts() {
    let (playing, sample) = (Arc::<Playing>::default(), Sample::of(3 * SENT_AT_ONCE + 5));
    let (port, name) = open(&playing, &sample.0, false);
    let length = sample.1.len();

    let (head, whole) = asked(port, &name, "").await;
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
    assert!(head.contains("\r\nContent-Type: video/mp4\r\n") && head.contains("\r\nAccept-Ranges: bytes\r\n"), "{head}");
    // Neither the browser engine nor a site is to have it.
    assert!(head.contains("\r\nCache-Control: no-store\r\n") && !head.contains("Access-Control"), "{head}");
    assert!(whole == sample.1);

    for (range, first, last) in [
        ("bytes=0-", 0, length - 1),
        ("bytes=70000-", 70_000, length - 1),
        ("bytes=5-9", 5, 9),
        ("bytes=-3", length - 3, length - 1),
        ("bytes=9-18446744073709551615", 9, length - 1),
    ] {
        let (head, part) = asked(port, &name, &format!("Range: {range}\r\n")).await;
        assert!(head.starts_with("HTTP/1.1 206 "), "{range}: {head}");
        assert!(head.contains(&format!("\r\nContent-Range: bytes {first}-{last}/{length}\r\n")), "{range}: {head}");
        assert!(part == sample.1[first..=last], "{range}");
    }
}

#[tokio::test]
async fn a_range_past_the_end_or_past_all_numbers_gives_nothing() {
    let (playing, sample) = (Arc::<Playing>::default(), Sample::of(10));
    let (port, name) = open(&playing, &sample.0, false);
    for range in ["bytes=10-", "bytes=18446744073709551615-", "bytes=99999999999999999999-", "bytes=6-4", "bytes=-0", "bytes=0-1,4-5", "bytes=--1", "lines=0-1"] {
        let (head, content) = asked(port, &name, &format!("Range: {range}\r\n")).await;
        assert!(head.starts_with("HTTP/1.1 416 ") && head.contains("\r\nContent-Range: bytes */10\r\n"), "{range}: {head}");
        assert!(content.is_empty(), "{range}");
    }
}

#[tokio::test]
async fn nobody_else_gets_an_answer() {
    let (playing, sample) = (Arc::<Playing>::default(), Sample::of(10));
    let (port, name) = open(&playing, &sample.0, true);
    let (here, page) = (format!("Host: 127.0.0.1:{port}\r\n"), "Origin: tauri://localhost\r\n");
    let other = format!("{}{}", if name.starts_with('0') { '1' } else { '0' }, &name[1..]);
    for request in [
        // Without the name, or not quite with it.
        format!("GET / HTTP/1.1\r\n{here}{page}\r\n"),
        format!("GET /{other} HTTP/1.1\r\n{here}{page}\r\n"),
        format!("GET /{} HTTP/1.1\r\n{here}{page}\r\n", &name[..31]),
        format!("GET /{name}/ HTTP/1.1\r\n{here}{page}\r\n"),
        format!("GET /{name}/../{name} HTTP/1.1\r\n{here}{page}\r\n"),
        format!("GET /{name}?a HTTP/1.1\r\n{here}{page}\r\n"),
        format!("GET /../../etc/passwd HTTP/1.1\r\n{here}\r\n"),
        // To another host, or to none, or to two.
        format!("GET /{name} HTTP/1.1\r\nHost: orither.example:{port}\r\n\r\n"),
        format!("GET /{name} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n"),
        format!("GET /{name} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
        format!("GET /{name} HTTP/1.1\r\n\r\n"),
        format!("GET /{name} HTTP/1.1\r\n{here}Host: orither.example\r\n\r\n"),
        format!("GET http://127.0.0.1:{port}/{name} HTTP/1.1\r\n{here}\r\n"),
        // Anything but reading, a question whether reading is allowed among it.
        format!("OPTIONS /{name} HTTP/1.1\r\n{here}{page}Access-Control-Request-Method: GET\r\n\r\n"),
        format!("HEAD /{name} HTTP/1.1\r\n{here}\r\n"),
        format!("POST /{name} HTTP/1.1\r\n{here}Content-Length: 0\r\n\r\n"),
        format!("GET /{name} HTTP/1.0\r\n{here}\r\n"),
        "\r\n\r\n".into(),
        "\u{16}\u{3}\u{1} not HTTP\r\n\r\n".into(),
    ] {
        assert_eq!(told(port, &request).await, b"", "{request}");
    }
    assert_eq!(asked(port, &name, page).await.1, sample.1);
}

#[tokio::test]
async fn only_orithers_page_may_read_and_only_a_file_to_send() {
    let (playing, sample) = (Arc::<Playing>::default(), Sample::of(10));
    let (port, chosen) = open(&playing, &sample.0, true);
    let (_, received) = open(&playing, &sample.0, false);

    let (head, _) = asked(port, &chosen, "Origin: tauri://localhost\r\n").await;
    assert_eq!(head.matches("Access-Control").count(), 1, "{head}");
    assert!(head.contains("\r\nAccess-Control-Allow-Origin: tauri://localhost\r\n") && head.contains("\r\nVary: Origin\r\n"), "{head}");
    for origin in ["", "Origin: null\r\n", "Origin: https://orither.example\r\n", "Origin: tauri://localhost.example\r\n", "Origin: http://tauri.localhost\r\n", "Origin: TAURI://localhost\r\n"] {
        let (head, _) = asked(port, &chosen, origin).await;
        assert!(head.contains("\r\nVary: Origin\r\n") && !head.contains("Access-Control"), "{origin}: {head}");
    }
    let (head, content) = asked(port, &received, "Origin: tauri://localhost\r\n").await;
    assert!(!head.contains("Access-Control") && content == sample.1, "{head}");
}

#[tokio::test]
async fn a_name_is_new_each_time_and_ends_with_the_playing() {
    let (playing, sample) = (Arc::<Playing>::default(), Sample::of(10));
    let (port, first) = open(&playing, &sample.0, false);
    let (same_port, second) = open(&playing, &sample.0, false);
    assert_eq!(port, same_port);
    assert_ne!(first, second);
    for name in [&first, &second] {
        assert!(name.len() == 32 && name.bytes().all(|byte| byte.is_ascii_hexdigit()), "{name}");
    }

    playing.close(&format!("http://127.0.0.1:{port}/{first}"));
    assert_eq!(told(port, &format!("GET /{first} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n")).await, b"");
    assert_eq!(asked(port, &second, "").await.1, sample.1);

    // The last one takes the server with it, and closing it again harms nothing.
    playing.close(&second);
    playing.close(&second);
    let ended = Instant::now();
    while TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.is_ok() {
        assert!(ended.elapsed() < Duration::from_secs(5), "still there");
        sleep(Duration::from_millis(5)).await;
    }

    let (port, third) = open(&playing, &sample.0, false);
    assert!(third != first && third != second);
    assert_eq!(asked(port, &third, "").await.1, sample.1);
    playing.close_all();
    assert!(playing.0.lock().unwrap().server.is_none());
}

#[tokio::test]
async fn who_is_still_reading_is_cut_off() {
    // More than the system holds between the two ends, so that the sending waits.
    let (playing, sample) = (Arc::<Playing>::default(), Sample::of(32 * 1024 * 1024));
    let (port, name) = open(&playing, &sample.0, false);
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
    stream.write_all(format!("GET /{name} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes()).await.unwrap();
    let mut some = [0; 4096];
    stream.read_exact(&mut some).await.unwrap();
    playing.close(&name);
    let mut rest = Vec::new();
    let _ = timeout(Duration::from_secs(10), stream.read_to_end(&mut rest)).await.expect("closed in time");
    assert!(rest.len() < sample.1.len() / 2, "{}", rest.len());
}

#[tokio::test]
async fn a_long_a_slow_or_one_too_many_is_closed() {
    let (playing, sample) = (Arc::<Playing>::default(), Sample::of(10));
    let (port, name) = open(&playing, &sample.0, false);
    let long = format!("GET /{name} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: {}\r\n\r\n", "a".repeat(LONGEST_REQUEST));
    assert_eq!(told(port, &long).await, b"");
    let begun = Instant::now();
    assert_eq!(told(port, &format!("GET /{name} HTTP/1.1\r\n")).await, b"");
    assert!(begun.elapsed() >= SLOWEST_REQUEST && begun.elapsed() < 8 * SLOWEST_REQUEST, "{:?}", begun.elapsed());

    let mut waiting = Vec::new();
    for _ in 0..MOST_AT_ONCE {
        waiting.push(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap());
    }
    sleep(SLOWEST_REQUEST / 8).await;
    let request = format!("GET /{name} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    assert_eq!(told(port, &request).await, b"");
    drop(waiting);
    sleep(SLOWEST_REQUEST / 8).await;
    assert_eq!(asked(port, &name, "").await.1, sample.1);
}

#[test]
fn a_file_is_only_ever_called_a_sound_or_a_video() {
    assert_eq!(playable(Some("audio/ogg; codecs=opus".into())), "audio/ogg; codecs=opus");
    for other in [None, Some("text/html"), Some("video/mp4\r\nAccess-Control-Allow-Origin: *"), Some("image/svg+xml"), Some("video/é")] {
        assert_eq!(playable(other.map(str::to_owned)), "application/octet-stream", "{other:?}");
    }
}

#[test]
fn only_linux_lets_the_page_play_from_this_computer() {
    let policy = |file: &str| serde_json::from_str::<serde_json::Value>(file).unwrap()["app"]["security"]["csp"].as_str().unwrap().to_owned();
    let everywhere = policy(include_str!("../../tauri.conf.json"));
    assert_eq!(
        everywhere,
        "default-src 'self'; img-src 'self' data: blob: orither: http://orither.localhost; \
         media-src 'self' blob: orither: http://orither.localhost; style-src 'self' 'unsafe-inline'; \
         connect-src 'self' ipc: http://ipc.localhost orither: http://orither.localhost"
    );
    // The same, but for what sounds and videos may come from.
    let linux = policy(include_str!("../../tauri.linux.conf.json"));
    assert_eq!(linux.replace(" http://127.0.0.1:*", ""), everywhere);
    let open: Vec<&str> = linux.split("; ").filter(|part| part.contains("127.0.0.1")).collect();
    assert_eq!(open, ["media-src 'self' blob: orither: http://orither.localhost http://127.0.0.1:*"]);
    assert!(!Path::new(env!("CARGO_MANIFEST_DIR")).join("tauri.windows.conf.json").exists());
}

/// A phone with a file of these bytes, which goes away each time it has sent as many as it is told.
struct Far(Vec<u8>, usize);

#[async_trait::async_trait]
impl Afar for Far {
    fn length(&self) -> u64 {
        self.0.len() as u64
    }

    async fn read(&self, first: u64, count: u64) -> Result<crate::afar::Coming> {
        let first = first as usize;
        // More than was asked for, as a phone sends that goes to the end of the file.
        let some = self.0[first..].iter().copied().take((count as usize + 9).min(self.1)).collect::<Vec<u8>>();
        Ok(Box::new(std::io::Cursor::new(some)))
    }
}

#[tokio::test]
async fn a_file_on_the_phone_plays_from_any_place() {
    let bytes: Vec<u8> = (0..3 * SENT_AT_ONCE + 5).map(|at| (at * 7 + at / 251) as u8).collect();
    let playing = Arc::<Playing>::default();
    let address = playing.open_afar(Arc::new(Far(bytes.clone(), usize::MAX)), Some("video/mp4".into())).unwrap();
    let (port, name) = address.strip_prefix("http://127.0.0.1:").unwrap().split_once('/').unwrap();
    let port = port.parse().unwrap();
    let length = bytes.len();

    let (head, whole) = asked(port, name, "").await;
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n") && head.contains(&format!("\r\nContent-Length: {length}\r\n")), "{head}");
    assert!(whole == bytes);
    for (range, first, last) in [("bytes=70000-", 70_000, length - 1), ("bytes=5-9", 5, 9), ("bytes=-3", length - 3, length - 1)] {
        let (head, part) = asked(port, name, &format!("Range: {range}\r\n")).await;
        assert!(head.contains(&format!("\r\nContent-Range: bytes {first}-{last}/{length}\r\n")), "{range}: {head}");
        assert!(part == bytes[first..=last], "{range}");
    }
    let (head, nothing) = asked(port, name, &format!("Range: bytes={length}-\r\n")).await;
    assert!(head.starts_with("HTTP/1.1 416 ") && nothing.is_empty(), "{head}");
}

#[tokio::test]
async fn a_phone_that_goes_away_is_waited_for() {
    let bytes: Vec<u8> = (0..1_000).map(|at| (at % 251) as u8).collect();
    let playing = Arc::<Playing>::default();
    let address = playing.open_afar(Arc::new(Far(bytes.clone(), 400)), Some("video/mp4".into())).unwrap();
    let (port, name) = address.strip_prefix("http://127.0.0.1:").unwrap().split_once('/').unwrap();
    let (head, some) = asked(port.parse().unwrap(), name, "").await;
    assert!(head.contains("\r\nContent-Length: 1000\r\n"), "{head}");
    assert!(some == bytes);
}

#[tokio::test]
async fn a_phone_sends_no_further_than_the_player_needs() {
    let playing = Arc::<Playing>::default();
    let length = AT_FIRST as usize * 3;
    let address = playing.open_afar(Arc::new(Far(vec![7; length], usize::MAX)), Some("video/mp4".into())).unwrap();
    let (port, name) = address.strip_prefix("http://127.0.0.1:").unwrap().split_once('/').unwrap();
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port.parse().unwrap())).await.unwrap();
    stream.write_all(format!("GET /{name} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes()).await.unwrap();
    // All that comes until nothing does.
    let mut come = async || {
        let mut some = vec![0; SENT_AT_ONCE];
        let mut all = 0;
        while let Ok(Ok(count @ 1..)) = timeout(Duration::from_millis(400), stream.read(&mut some)).await {
            all += count;
        }
        all
    };
    let near = |come: usize, wanted: u64| assert!(come as u64 >= wanted && (come as u64) < wanted + 2 * SENT_AT_ONCE as u64, "{come} for {wanted}");
    near(come().await, AT_FIRST);
    playing.reach(&address, AT_FIRST + (5 << 20));
    near(come().await, 5 << 20);
    // Back to where it has been already, and an address that is none.
    playing.reach(&address, 0);
    playing.reach("http://127.0.0.1:1/nothing", u64::MAX);
    assert_eq!(come().await, 0);
    playing.reach(&address, u64::MAX);
    assert!(come().await > AT_FIRST as usize);
}
