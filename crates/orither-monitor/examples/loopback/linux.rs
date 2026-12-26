use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use orither_link::video;
use orither_monitor::{
    capture::{self, Encoder},
    record::{Kind, Record, Tool},
    session::{Monitor, Options},
    video::{Picture, send_video_over},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
pub async fn main() -> Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).init();
    let (mut width, mut height, mut seconds, mut kbps) = (1920u32, 1200u32, 10u64, 20_000u32);
    let (mut encoder, mut dump, mut touch, mut serve) = (None, None::<PathBuf>, false, None::<u16>);
    let mut given = std::env::args().skip(1);
    while let Some(flag) = given.next() {
        let mut value = || given.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--size" => {
                let size = value()?;
                let (w, h) = size.split_once('x').context("WxH")?;
                (width, height) = (w.parse()?, h.parse()?);
            }
            "--seconds" => seconds = value()?.parse()?,
            "--kbps" => kbps = value()?.parse()?,
            "--encoder" => encoder = Some(Encoder::by_name(&value()?).context("no such encoder")?),
            "--dump" => dump = Some(value()?.into()),
            "--touch" => touch = true,
            "--serve" => serve = Some(value()?.parse()?),
            other => bail!("unknown option {other}"),
        }
    }
    capture::init()?;
    let options = Options { app_id: Some("dev.orither.desktop".into()), restore_token: None, answer_within: Duration::from_secs(60) };
    let monitor = tokio::task::spawn_blocking(move || Monitor::open(options)).await??;
    println!("{{\"monitor\":{:?},\"restore_token\":{}}}", monitor.opened.name, monitor.opened.restore_token.is_some());
    let video = monitor.video(Picture { width, height, fps: 60, kbps, encoder })?;
    println!("{{\"encoder\":{:?},\"size\":\"{}x{}\"}}", video.encoder.name(), video.width, video.height);

    // The link: pictures one way, confirmations the other.
    let (mut to_phone, mut from_computer) = tokio::io::duplex(1 << 20);
    let (mut confirm, confirmations) = tokio::io::duplex(1 << 10);
    let sending = tokio::spawn(async move { send_video_over(video, &mut to_phone, confirmations, kbps * 1000).await });

    // The phone: video::start and video::receive, as LinkStream.receiveVideo runs them.
    let (paced, codec) = video::start(&mut from_computer).await?;
    if let Some(port) = serve {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
        println!("{{\"serving\":{port}}}");
        let (mut client, _) = listener.accept().await?;
        client.set_nodelay(true)?;
        client.write_all(&codec).await?;
        let began = Instant::now();
        let received = tokio::time::timeout(
            Duration::from_secs(seconds),
            video::receive(&mut from_computer, Some(&mut confirm), &mut client),
        )
        .await;
        println!("{{\"served_for_s\":{:.1},\"ended\":{}}}", began.elapsed().as_secs_f64(), received.is_ok());
        sending.abort();
        drop(monitor);
        tokio::time::sleep(Duration::from_millis(500)).await;
        return Ok(());
    }
    let (mut decoder_in, mut decoder_out) = tokio::io::duplex(1 << 20);
    let receiving = tokio::spawn(async move { video::receive(&mut from_computer, Some(&mut confirm), &mut decoder_in).await });

    if touch {
        // The middle of the monitor, as a finger would.
        monitor.input(Record::new(Kind::Down, Tool::Finger, 0, 0.5, 0.5));
        monitor.input(Record::new(Kind::Up, Tool::Finger, 0, 0.5, 0.5));
    }

    let mut file = match &dump {
        Some(path) => Some(tokio::fs::File::create(path).await?),
        None => None,
    };
    let (mut pictures, mut keys, mut configs, mut skips, mut bytes) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let (mut late_max, mut late_sum) = (Duration::ZERO, Duration::ZERO);
    let mut first_pts: Option<(Instant, u64)> = None;
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(seconds) {
        let mut header = [0u8; 12];
        if tokio::time::timeout(Duration::from_secs(2), decoder_out.read_exact(&mut header)).await.is_err() {
            continue;
        }
        if header == video::SKIPPED {
            skips += 1;
            continue;
        }
        let flags = header[0];
        if flags & 0x80 != 0 {
            let w = u32::from_be_bytes(header[4..8].try_into()?);
            let h = u32::from_be_bytes(header[8..12].try_into()?);
            println!("{{\"session\":\"{w}x{h}\"}}");
            continue;
        }
        let length = u32::from_be_bytes(header[8..12].try_into()?) as usize;
        let mut data = vec![0; length];
        decoder_out.read_exact(&mut data).await?;
        bytes += (12 + length) as u64;
        if let Some(file) = file.as_mut() {
            file.write_all(&data).await?;
        }
        if flags & 0x40 != 0 {
            configs += 1;
            continue;
        }
        pictures += 1;
        keys += u64::from(flags & 0x20 != 0);
        // How much later than the best a picture arrives, by the encoder's clock.
        let pts = u64::from_be_bytes(header[..8].try_into()?) & ((1 << 61) - 1);
        let (start, start_pts) = *first_pts.get_or_insert((Instant::now(), pts));
        let behind = start.elapsed().saturating_sub(Duration::from_micros(pts.saturating_sub(start_pts)));
        late_max = late_max.max(behind);
        late_sum += behind;
    }
    let elapsed = began.elapsed().as_secs_f64();
    println!(
        "{{\"paced\":{paced},\"codec\":{:?},\"pictures\":{pictures},\"fps\":{:.1},\"keys\":{keys},\"configs\":{configs},\"skipped\":{skips},\
         \"kbps\":{:.0},\"behind_ms\":{{\"mean\":{:.1},\"max\":{:.1}}}}}",
        String::from_utf8_lossy(&codec),
        pictures as f64 / elapsed,
        bytes as f64 * 8.0 / 1000.0 / elapsed,
        late_sum.as_secs_f64() * 1000.0 / pictures.max(1) as f64,
        late_max.as_secs_f64() * 1000.0,
    );
    sending.abort();
    receiving.abort();
    drop(monitor);
    tokio::time::sleep(Duration::from_millis(500)).await;
    Ok(())
}
