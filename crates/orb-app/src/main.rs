#![windows_subsystem = "windows"]

mod controller;
mod graphics;
mod panel;
mod selftest;
mod taskbar;
mod worker;

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Instant;

use anyhow::Context;
use orb_platform_windows as platform;
use orb_recovery::Session;
use tracing_appender::rolling::{RollingFileAppender, Rotation};

static MARKER: OnceLock<PathBuf> = OnceLock::new();
static DATA: OnceLock<PathBuf> = OnceLock::new();

/// For exits that skip the normal shutdown.
fn restore_taskbar() {
    if let Some(data) = DATA.get() {
        taskbar::restore(data);
    }
}

struct Options {
    data: PathBuf,
    safe_mode: bool,
    restore_defaults: bool,
    keep_expanded: bool,
    selftest: Option<PathBuf>,
    /// Set in the helper process that outlives a killed app to restore the taskbar.
    guard_of: Option<u32>,
}

impl Options {
    fn parse() -> anyhow::Result<Self> {
        let mut options = Self {
            data: PathBuf::new(),
            safe_mode: false,
            restore_defaults: false,
            keep_expanded: false,
            selftest: None,
            guard_of: None,
        };
        let mut data = None;
        let mut args = std::env::args_os().skip(1);
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--data-dir") => data = args.next().map(PathBuf::from),
                Some("--selftest") => options.selftest = args.next().map(PathBuf::from),
                Some("--safe-mode") => options.safe_mode = true,
                Some("--restore-defaults") => options.restore_defaults = true,
                Some("--keep-expanded") => options.keep_expanded = true,
                Some("--taskbar-guard") => {
                    options.guard_of = args.next().and_then(|p| p.to_str()?.parse().ok());
                }
                _ => {}
            }
        }
        let data = match data {
            Some(path) => path,
            None => match portable_data() {
                Some(path) => path,
                None => PathBuf::from(std::env::var_os("APPDATA").context("APPDATA is not set")?)
                    .join("OrbTaskbar"),
            },
        };
        options.data = std::path::absolute(data)?;
        Ok(options)
    }
}

/// A `data` folder next to the executable makes the copy portable.
fn portable_data() -> Option<PathBuf> {
    let data = std::env::current_exe().ok()?.parent()?.join("data");
    data.is_dir().then_some(data)
}

fn start_logging(options: &Options) -> anyhow::Result<()> {
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("orb")
        .filename_suffix("log")
        .max_log_files(3)
        .build(&options.data)?;
    tracing_subscriber::fmt()
        .with_writer(appender)
        .with_ansi(false)
        .init();
    std::panic::set_hook(Box::new(|info| {
        tracing::error!(%info, "panic");
        restore_taskbar();
    }));
    Ok(())
}

fn run(started: Instant) -> anyhow::Result<bool> {
    let options = Options::parse()?;
    std::fs::create_dir_all(&options.data)?;
    if let Some(owner) = options.guard_of {
        taskbar::guard(owner, &options.data);
        return Ok(true);
    }

    // One instance per data directory; launching again brings a hidden orb back.
    let key = options
        .data
        .to_string_lossy()
        .to_lowercase()
        .replace('\\', "/");
    let title = format!("OrbTaskbar {key}");
    let mutex = format!("Local\\{}", title.replace('/', "_"));
    if !platform::single_instance(&mutex) {
        platform::signal_existing_instance(&title);
        return Ok(true);
    }

    let _ = DATA.set(options.data.clone());
    start_logging(&options)?;
    platform::enable_dpi_awareness();
    platform::init_com();
    if options.restore_defaults {
        orb_recovery::restore_defaults(&options.data)?;
    }
    let session = Session::begin(&options.data)?;
    let _ = MARKER.set(session.marker().to_path_buf());
    platform::Window::on_end_session(|| {
        restore_taskbar();
        if let Some(marker) = MARKER.get() {
            let _ = std::fs::remove_file(marker);
        }
    });

    let safe_mode = options.safe_mode || session.safe_mode();
    if safe_mode {
        tracing::warn!(crashes = session.crashes, "starting in safe mode");
    }
    let mut controller =
        controller::Controller::new(&options.data, &title, safe_mode, options.keep_expanded)?;
    controller.start()?;
    tracing::info!(
        milliseconds = started.elapsed().as_secs_f64() * 1000.0,
        "ready"
    );

    let passed = match &options.selftest {
        Some(output) => selftest::run(&mut controller, output)?,
        None => {
            platform::run(|event| controller.handle(event));
            true
        }
    };
    controller.shutdown();
    session.end();
    Ok(passed)
}

fn main() -> std::process::ExitCode {
    let started = Instant::now();
    match run(started) {
        Ok(true) => std::process::ExitCode::SUCCESS,
        Ok(false) => std::process::ExitCode::FAILURE,
        Err(error) => {
            tracing::error!(%error, "fatal");
            std::process::ExitCode::FAILURE
        }
    }
}
