//! Tries the computer's screens on Windows as a phone sees them: lists the monitors, puts the
//! pointer on one, and sends its pictures through the encoder and the pacer to a stand-in for
//! the phone, which confirms them as the phone does. Run it in the desktop's own session:
//!
//! ```text
//! windows_screens.exe [--screen N] [--seconds S] [--kbps K] [--encoder hardware|software] [--dump FILE]
//! ```
//!
//! With `ORITHER_TEST_VIDEO_KBPS=2000` the receiver takes no more than that, so the pacer
//! drops, the encoder makes key frames when told and the bit rate comes down.

#[cfg(not(windows))]
fn main() {
    eprintln!("this tries Windows' capture; see examples/screens for Linux");
}

#[cfg(windows)]
#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> anyhow::Result<()> {
    use std::time::{Duration, Instant};

    use anyhow::{Context, bail};
    use orither_link::video;
    use orither_monitor::{
        Encoder,
        screens::Screens,
        video::{Picture, send_video_over},
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).init();
    let (mut screen, mut seconds, mut kbps, mut encoder, mut dump) = (0usize, 5u64, 20_000u32, None, None);
    let mut given = std::env::args().skip(1);
    while let Some(flag) = given.next() {
        let mut value = || given.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--screen" => screen = value()?.parse()?,
            "--seconds" => seconds = value()?.parse()?,
            "--kbps" => kbps = value()?.parse()?,
            "--encoder" => {
                encoder = Some(match value()?.as_str() {
                    "hardware" => Encoder::Hardware,
                    "software" => Encoder::Software,
                    other => bail!("no encoder {other}"),
                });
            }
            "--dump" => dump = Some(tokio::fs::File::create(value()?).await?),
            other => bail!("unknown option {other}"),
        }
    }
    println!("supported: {}", orither_monitor::windows::supported());
    let screens = Screens::open()?;
    for (index, shown) in screens.screens.iter().enumerate() {
        println!("screen {index}: {:?} at {:?}, {:?}", shown.name, shown.position, shown.size);
    }
    screens.point_at(screen);
    let began = Instant::now();
    let video = screens.video(screen, Picture { width: 0, height: 0, fps: 60, kbps, encoder })?;
    println!("{}x{} with {}, after {} ms", video.width, video.height, video.encoder.name(), began.elapsed().as_millis());

    let (mut to_phone, mut from_computer) = tokio::io::duplex(1 << 20);
    let (mut confirm, confirmations) = tokio::io::duplex(1 << 10);
    let sending = tokio::spawn(async move { send_video_over(video, &mut to_phone, confirmations, kbps * 1000).await });
    let (_, codec) = video::start(&mut from_computer).await?;
    let (mut into, mut packets) = tokio::io::duplex(1 << 20);
    let receiving = tokio::spawn(async move { video::receive(&mut from_computer, Some(&mut confirm), &mut into).await });

    let (mut pictures, mut keys, mut skips, mut bytes) = (0u64, 0u64, 0u64, 0u64);
    let mut behind = Vec::new();
    let mut each_second = vec![0; seconds as usize];
    let (mut last, mut gap) = (Duration::ZERO, Duration::ZERO);
    let mut first = None;
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(seconds) {
        let mut header = [0u8; 12];
        if tokio::time::timeout(Duration::from_secs(2), packets.read_exact(&mut header)).await.is_err() {
            println!("nothing for 2 s");
            continue;
        }
        if header == video::SKIPPED {
            skips += 1;
            continue;
        }
        let number = |at: usize| u32::from_be_bytes(header[at..at + 4].try_into().unwrap());
        if header[0] & 0x80 != 0 {
            println!("size {}x{}", number(4), number(8));
            continue;
        }
        let mut data = vec![0; number(8) as usize];
        packets.read_exact(&mut data).await?;
        bytes += data.len() as u64;
        if let Some(file) = dump.as_mut() {
            file.write_all(&data).await?;
        }
        if header[0] & 0x40 != 0 {
            println!("config, {} bytes, at {} ms", data.len(), began.elapsed().as_millis());
            continue;
        }
        pictures += 1;
        let now = began.elapsed();
        if let Some(count) = each_second.get_mut(now.as_secs() as usize) {
            *count += 1;
        }
        gap = gap.max(now - last);
        last = now;
        if header[0] & 0x20 != 0 {
            keys += 1;
            println!("key frame, {} bytes, at {} ms", data.len(), began.elapsed().as_millis());
        }
        // How much later than the first a picture arrives, by the capture's clock.
        let time = u64::from_be_bytes(header[..8].try_into()?) & ((1 << 61) - 1);
        let (start, start_time) = *first.get_or_insert((Instant::now(), time));
        behind.push(start.elapsed().as_micros() as i64 - (time as i64 - start_time as i64));
    }
    let elapsed = began.elapsed().as_secs_f64();
    behind.sort_unstable();
    let at = |part: usize| behind.get(behind.len() * part / 100).map_or(0.0, |late| *late as f64 / 1000.0);
    println!(
        "{}: {pictures} pictures, {:.1} a second, {keys} key, {skips} skips, {:.0} kbit/s; later than the first by {:.1} ms (median), {:.1} ms (95 %)",
        String::from_utf8_lossy(&codec),
        pictures as f64 / elapsed,
        bytes as f64 * 8.0 / 1000.0 / elapsed,
        at(50),
        at(95),
    );
    println!("in each second: {each_second:?}; at most {} ms without a new one", gap.as_millis());
    sending.abort();
    receiving.abort();
    tokio::time::sleep(Duration::from_millis(300)).await;
    Ok(())
}
