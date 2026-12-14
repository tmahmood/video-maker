//! Command line interface. The CLI is intentionally small; almost everything
//! is configured through the usrcfg and the application config.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use animation_builder::app_config::AppConfig;
use animation_builder::config::InitOptions;
use animation_builder::{logging, Engine};

#[derive(Debug, Parser)]
#[command(
    name = "animation_builder",
    version,
    about = "Turn images described by a TOML file into an animated video",
    long_about = None
)]
struct Cli {
    /// Application config file. Defaults to ./animation_builder.toml when it
    /// exists, otherwise built-in defaults are used.
    #[arg(long, global = true, value_name = "FILE")]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Render a usrcfg file to video.
    Render {
        /// Path to the usrcfg TOML file.
        #[arg(value_name = "USRCFG")]
        usrcfg: PathBuf,
    },
    /// Generate a usrcfg file from a directory containing images.
    Init {
        /// Directory containing the images.
        #[arg(value_name = "IMAGE_DIR")]
        directory: PathBuf,

        /// Where to write the usrcfg. Defaults to <IMAGE_DIR>/usrcfg.toml.
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,

        /// Duration of each image in seconds.
        #[arg(long, value_name = "SECONDS")]
        duration: Option<f64>,
    },
    /// Start the built-in web interface for editing sessions.
    Serve {
        /// Address to bind to. Use 0.0.0.0 to allow access from other devices.
        #[arg(long, default_value = "127.0.0.1")]
        bind: String,

        /// TCP port to listen on.
        #[arg(long, default_value_t = 8080)]
        port: u16,

        /// Directory for the session database and uploaded files.
        #[arg(long, default_value = "web_sessions", value_name = "DIR")]
        data_dir: PathBuf,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // Errors after logging is initialised are also written to the log
            // file by `run`; this keeps the message visible on the terminal.
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let (app, config_path) =
        AppConfig::discover(cli.config.as_deref()).context("failed to load application config")?;

    let _log_guard = logging::init(&app.logging).context("failed to initialise logging")?;
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        app_config = ?config_path,
        args = ?std::env::args().collect::<Vec<_>>(),
        "animation_builder starting"
    );

    let engine = Engine::new(app);
    tracing::info!(config = ?engine.app_config(), "application configuration");
    let result = execute(&engine, cli.command);

    match &result {
        Ok(()) => tracing::info!("animation_builder finished"),
        Err(error) => tracing::error!(error = %format!("{error:#}"), "command failed"),
    }

    result
}

fn execute(engine: &Engine, command: Command) -> Result<()> {
    match command {
        Command::Render { usrcfg } => {
            let report = engine
                .render_file(&usrcfg)
                .with_context(|| format!("failed to render {}", usrcfg.display()))?;

            println!("Wrote {}", report.output_path.display());
            println!(
                "Video: {}x{} @ {} fps, {} frames ({:.2}s)",
                report.width,
                report.height,
                report.fps,
                report.frames,
                report.duration.as_secs_f64()
            );
            println!("Images: {}", report.image_count);
            println!("Size: {}", format_bytes(report.file_size_bytes));
            println!("Elapsed: {:.2}s", report.elapsed.as_secs_f64());
            println!(
                "Logs: {}",
                logging::log_directory(&engine.app_config().logging).display()
            );
        }
        Command::Init {
            directory,
            output,
            duration,
        } => {
            let report = engine
                .init_from_directory(&directory, &InitOptions { output, duration })
                .with_context(|| {
                    format!("failed to generate usrcfg from {}", directory.display())
                })?;

            println!(
                "Wrote {} with {} image(s)",
                report.config_path.display(),
                report.image_count
            );
            println!(
                "Render it with: animation_builder render {}",
                report.config_path.display()
            );
            println!(
                "Logs: {}",
                logging::log_directory(&engine.app_config().logging).display()
            );
        }
        Command::Serve {
            bind,
            port,
            data_dir,
        } => {
            animation_builder::serve_web(
                engine.app_config().clone(),
                animation_builder::WebOptions {
                    bind,
                    port,
                    data_dir,
                },
            )
            .context("web interface failed")?;
        }
    }

    Ok(())
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
