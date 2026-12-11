//! Tries the computer's screens as a phone sees them: opens the session (pre-authorize the app
//! id with `monitor.sh allow`), lists the monitors, puts the pointer on one and captures it at
//! its own size for a few seconds.
//!
//! ```text
//! tools/testbed/monitor.sh start 1920x1080 2
//! tools/testbed/monitor.sh allow dev.orither.desktop
//! tools/testbed/monitor.sh run target/debug/examples/screens [screen] [seconds]
//! ```

use std::time::{Duration, Instant};

use anyhow::Result;
use orither_monitor::{
    screens::{Options, Screens},
    session::Picture,
};

fn main() -> Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).init();
    let mut args = std::env::args().skip(1);
    let screen: usize = args.next().map_or(Ok(0), |arg| arg.parse())?;
    let seconds: u64 = args.next().map_or(Ok(3), |arg| arg.parse())?;
    let started = Instant::now();
    let options = Options { app_id: Some("dev.orither.desktop".into()), restore_token: None, answer_within: Duration::from_secs(60) };
    let screens = Screens::open(options)?;
    println!("opened in {} ms, token {}", started.elapsed().as_millis(), screens.restore_token.is_some());
    for (index, shown) in screens.screens.iter().enumerate() {
        println!("screen {}: {:?} at {:?}, {:?}", index + 1, shown.name, shown.position, shown.size);
    }
    screens.point_at(screen);
    let picture = Picture { width: 0, height: 0, fps: 60, kbps: 20_000, encoder: None };
    let video = screens.video(screen, picture)?;
    println!("screen {} is {}x{}, encoded with {}", screen + 1, video.width, video.height, video.encoder.name());
    let (frames, bytes, keys) = video.drain(Duration::from_secs(seconds));
    println!("{frames} packets, {keys} key, {} kbit/s", bytes * 8 / 1000 / seconds.max(1));
    // Each thread lets go of its pipeline before the process ends: exiting under a running
    // NVENC encoder can hang in CUDA's own exit handlers.
    drop(video);
    drop(screens);
    std::thread::sleep(Duration::from_millis(300));
    Ok(())
}
