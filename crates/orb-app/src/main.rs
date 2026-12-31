#![windows_subsystem = "windows"]

mod controller;
mod graphics;
mod panel;
mod selftest;
mod storage;
mod taskbar;
mod worker;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;

use orb_platform_windows as platform;
use orb_recovery::Session;
use storage::Folders;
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
    folders: Folders,
    /// What Windows runs to start this copy again.
    startup_command: String,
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
            folders: Folders::default(),
            startup_command: String::new(),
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
        let data = data.map(std::path::absolute).transpose()?;
        options.startup_command = startup_command(&std::env::current_exe()?, data.as_deref());
        options.folders = match data.or_else(portable_data) {
            Some(path) => Folders::single(&path)?,
            None => Folders::of_user()?,
        };
        Ok(options)
    }
}

fn startup_command(exe: &Path, data: Option<&Path>) -> String {
    // A backslash before the closing quote would escape it.
    let quote = |path: &Path| {
        let path = path.to_string_lossy();
        let slash = if path.ends_with('\\') { "\\" } else { "" };
        format!("\"{path}{slash}\"")
    };
    match data {
        Some(data) => format!("{} --data-dir {}", quote(exe), quote(data)),
        None => quote(exe),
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
        .build(&options.folders.local)?;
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
    options.folders.create()?;
    if let Some(owner) = options.guard_of {
        taskbar::guard(owner, &options.folders.local);
        return Ok(true);
    }

    // One instance per settings folder; launching again brings a hidden orb back.
    let key = options
        .folders
        .settings
        .to_string_lossy()
        .to_lowercase()
        .replace('\\', "/");
    let title = format!("OrbTaskbar {key}");
    let mutex = format!("Local\\{}", title.replace('/', "_"));
    if !platform::single_instance(&mutex) {
        platform::signal_existing_instance(&title);
        return Ok(true);
    }

    // Before anything opens these files, the log included.
    let not_moved = options.folders.migrate();
    let _ = DATA.set(options.folders.local.clone());
    start_logging(&options)?;
    for (path, error) in not_moved {
        tracing::warn!(path = %path.display(), %error, "could not move to the local folder");
    }
    platform::enable_dpi_awareness();
    platform::init_com();
    if options.restore_defaults {
        orb_recovery::restore_defaults(&options.folders.settings, &options.folders.local)?;
    }
    let session = Session::begin(&options.folders.local)?;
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
        controller::Controller::new(&options.folders, &title, safe_mode, options.keep_expanded)?;
    controller.startup_command = options.startup_command.clone();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_startup_command_quotes_its_paths() {
        let exe = Path::new(r"C:\My Apps\orb-taskbar.exe");
        assert_eq!(
            startup_command(exe, None),
            r#""C:\My Apps\orb-taskbar.exe""#
        );
        assert_eq!(
            startup_command(exe, Some(Path::new(r"D:\"))),
            r#""C:\My Apps\orb-taskbar.exe" --data-dir "D:\\""#
        );
    }
}
