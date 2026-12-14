//! Local file logging with daily rotation (task UR-S1-11).
//!
//! Logs go to the per-user app log folder
//! (`%LOCALAPPDATA%\com.uraniumremote.desktop\logs`), one file per day, newest 7 kept.
//! Level defaults to `info`; set the `URANIUM_LOG` environment variable to override
//! (for example `URANIUM_LOG=debug`). Never log secrets: use `redact::redact_json`.

use std::error::Error;
use std::path::Path;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{Builder, Rotation};
use tracing_subscriber::EnvFilter;

pub const MAX_LOG_FILES: usize = 7;

/// Starts logging. Keep the returned guard alive for the whole app run,
/// or buffered log lines are lost on exit.
pub fn init(dir: &Path) -> Result<WorkerGuard, Box<dyn Error>> {
    std::fs::create_dir_all(dir)?;
    let appender = Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("uranium-remote")
        .filename_suffix("log")
        .max_log_files(MAX_LOG_FILES)
        .build(dir)?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter = EnvFilter::try_from_env("URANIUM_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .with_target(true)
        .try_init()
        .map_err(|e| e.to_string())?;
    Ok(guard)
}
