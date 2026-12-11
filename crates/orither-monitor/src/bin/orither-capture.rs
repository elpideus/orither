//! `orither-capture`: Orither's capture of the computer's screens and its extra monitor, in a
//! program of its own, so that an AppImage of Orither captures with the system's GStreamer
//! (`orither_monitor::sidecar`). Orither starts it; it is no use on its own.

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    use std::process::ExitCode;

    let mut args = std::env::args().skip(1).peekable();
    if args.peek().map(String::as_str) == Some("--version") {
        println!("orither-capture {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    // Its log goes where Orither's does: Orither passes its standard error on.
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    match orither_monitor::sidecar::serve(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("orither-capture: {err:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("orither-capture is for Linux only");
}
