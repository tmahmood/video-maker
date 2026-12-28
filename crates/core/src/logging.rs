//! File logging.
//!
//! Logs are written to daily rolling files in the configured directory. The
//! library never writes logs to stdout, so it can be embedded in another
//! application without interfering with its output.

use std::path::PathBuf;

use anyhow::{Context, Result};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;

use crate::app_config::LoggingConfig;

/// Keeps the background log writer alive for as long as the guard is alive.
/// Drop it at the end of `main` so that the last log lines are flushed.
pub struct LoggingGuard {
    _guard: WorkerGuard,
}

/// Initialise file logging. Calling this more than once is harmless; the first
/// subscriber wins, but a guard is still returned.
pub fn init(config: &LoggingConfig) -> Result<LoggingGuard> {
    std::fs::create_dir_all(&config.directory).with_context(|| {
        format!(
            "failed to create log directory {}",
            config.directory.display()
        )
    })?;

    let appender = tracing_appender::rolling::daily(&config.directory, "animation_builder.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);

    let filter = EnvFilter::try_new(&config.level).unwrap_or_else(|error| {
        eprintln!(
            "warning: invalid log level {:?} ({error}); falling back to info",
            config.level
        );
        EnvFilter::new("info")
    });

    let result = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .with_target(true)
        .with_thread_ids(false)
        .try_init();

    if let Err(error) = result {
        tracing::debug!("logging was already initialised: {error}");
    }

    Ok(LoggingGuard { _guard: guard })
}

/// The directory where logs are written. The exact daily file name is chosen
/// by `tracing-appender`.
pub fn log_directory(config: &LoggingConfig) -> PathBuf {
    config.directory.clone()
}
