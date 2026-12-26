//! Tries the computer's screens as a phone sees them: opens the session (pre-authorize the app
//! id with `monitor.sh allow`), lists the monitors, puts the pointer on one and captures it at
//! its own size for a few seconds.
//!
//! ```text
//! tools/testbed/monitor.sh start 1920x1080 2
//! tools/testbed/monitor.sh allow dev.orither.desktop
//! tools/testbed/monitor.sh run target/debug/examples/screens [screen] [seconds]
//! ```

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
