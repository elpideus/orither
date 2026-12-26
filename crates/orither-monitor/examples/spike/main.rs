//! The Wireless Monitor spike: opens a virtual monitor through the portal, checks that its
//! size follows the caps, encodes it with each encoder while measuring cost and latency,
//! and puts touch and pointer on it over libei. Run it inside the nested session only:
//!
//!     tools/testbed/monitor.sh start
//!     tools/testbed/monitor.sh allow dev.orither.desktop
//!     tools/testbed/monitor.sh run target/release/examples/spike --size 2560x1600 --encoders nvenc,valp,x264
//!
//! Options: --size WxH (repeatable), --encoders a,b,c, --seconds N, --kbps K, --fps F,
//! --dump DIR (writes each run's H.264), --touch, --board (starts board.py on the monitor),
//! --resize WxH (renegotiates mid-run), --hold N (keeps the monitor N seconds at the end).

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    linux::main()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("this tries what only Linux has");
}
