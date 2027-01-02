//! `animation_builder` turns a TOML description of images, animations and
//! durations into a video.
//!
//! The crate is API-first: the command line interface is a thin wrapper around
//! [`Engine`]. Everything can be driven from Rust code without going through
//! the CLI.
//!
//! The implementation is split across workspace crates:
//!
//! * `animation_builder_core` — configuration, animation, effects, motion,
//!   node graphs, watermarks and logging.
//! * `animation_builder_render` — frame composition, previews, ffmpeg encoding
//!   and the [`Engine`] facade.
//! * `animation_builder_web` — the embedded web interface and session server.
//!
//! This crate is the user-facing facade that re-exports them.
//!
//! # Quick start
//!
//! ```no_run
//! use animation_builder::{AppConfig, Engine};
//!
//! # fn main() -> anyhow::Result<()> {
//! let engine = Engine::new(AppConfig::default());
//! let report = engine.render_file("usrcfg.toml")?;
//! println!("wrote {}", report.output_path.display());
//! # Ok(())
//! # }
//! ```
//!
//! # Configuration
//!
//! There are two configuration layers:
//!
//! * [`AppConfig`] contains application defaults such as canvas size, frame
//!   rate, default animation durations, the ffmpeg binary and logging settings.
//! * [`config::UserConfig`] (the "usrcfg") describes the actual images,
//!   animations and effects. Missing values are filled in from [`AppConfig`].
//!
//! See the crate README for a complete example of both files.

pub use animation_builder_core::{
    animation, app_config, config, effects, logging, motion, node_graph, text_animation,
    text_style, watermark,
};
pub use animation_builder_render::{ffmpeg, render, Engine};
pub use animation_builder_web as web;

use std::path::{Path, PathBuf};

use anyhow::Result;

pub use animation_builder_core::app_config::AppConfig;
pub use animation_builder_core::config::{
    AnimationConfig, AnimationKind, CarouselConfig, CrossfadeConfig, Direction, Easing,
    EffectsConfig, Fit, GradientDirection, ImageConfig, InitOptions, InitReport, MotionConfig,
    MotionKind, OutputConfig, ResolvedAnimation, ResolvedConfig, ResolvedMotion, ResolvedShowcase,
    ResolvedSubAnimation, ResolvedTextAnimation, ResolvedTransition, ResolvedWatermark,
    RippleCount, ShowcaseConfig, ShowcaseFrameCounts, SubAnimationConfig, SubAnimationMode,
    TextAnimationConfig, TextAnimationKind, TextAnimationPathPoint, TextAnimationPreset,
    TextAnimationSecondary, TextStyleConfig, TransitionConfig, UserConfig, WatermarkConfig,
    WatermarkPosition,
};
pub use animation_builder_core::node_graph::{
    builtin_preset, GraphNodeConfig, GraphNodeKind, MathOp, NodeGraphConfig,
};
pub use animation_builder_core::text_style::ResolvedTextStyle;
pub use animation_builder_render::render::{render_preview_frame, save_preview_png, RenderReport};
pub use animation_builder_web::{serve as serve_web, WebOptions};

/// Convenience helper for one-off renders with the built-in application
/// configuration.
pub fn render_file(usrcfg_path: impl AsRef<Path>) -> Result<RenderReport> {
    Engine::with_defaults().render_file(usrcfg_path)
}

/// Convenience helper that generates a usrcfg in `directory` and prints the
/// resolved path in the returned report.
pub fn init_from_directory(
    directory: impl AsRef<Path>,
    options: &InitOptions,
) -> Result<InitReport> {
    Engine::with_defaults().init_from_directory(directory, options)
}

/// The default output file name used when the application config does not set
/// one.
pub fn default_output_name() -> PathBuf {
    AppConfig::default().video.default_output
}
