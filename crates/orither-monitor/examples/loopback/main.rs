//! The computer's half of the Wireless Monitor end to end, with a stand-in for the phone:
//! a monitor from the portal, its pictures through the encoder, the pacer and its hooks,
//! over a pipe to a receiver that confirms as the phone does. Run in the nested session:
//!
//!     tools/testbed/monitor.sh run ORITHER_TEST_VIDEO_KBPS=3000 RUST_LOG=orither_monitor=debug \
//!         target/release/examples/loopback --seconds 15 --dump /tmp/received.h264
//!
//! `ORITHER_TEST_VIDEO_KBPS` makes the receiver take no more than that (the link's own
//! test knob), so the pacer drops, the encoder makes key frames when told and the bit rate
//! comes down. Options: --size WxH, --seconds N, --kbps K (the route's top), --encoder NAME,
//! --dump FILE (what the phone would decode, for decode_probe), --touch (sends a tap), and
//! --serve PORT: hands what the phone gets (the codec id and the packets, after video::receive
//! confirmed them) to one TCP client on 127.0.0.1:PORT, such as the app's MonitorDecoder on
//! an emulator through `adb reverse`.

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
