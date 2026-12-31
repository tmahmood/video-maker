//! Frame composition and video rendering for `animation_builder`.
//!
//! The crate exposes the [`Engine`] facade used by the CLI and web interface,
//! the render pipeline, preview helpers and the ffmpeg encoder wrapper.

pub mod ffmpeg;
pub mod render;

use std::path::{Path, PathBuf};

use anyhow::Result;

use animation_builder_core::app_config::AppConfig;
use animation_builder_core::config::{InitOptions, InitReport, ResolvedConfig, UserConfig};

pub use render::{RenderProgress, RenderReport};

/// The main entry point of the rendering library.
///
/// An engine owns an [`AppConfig`] and can render any number of usrcfg files
/// with the same defaults.
#[derive(Debug, Clone)]
pub struct Engine {
    app: AppConfig,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new(AppConfig::default())
    }
}

impl Engine {
    /// Create an engine with the given application configuration.
    pub fn new(app: AppConfig) -> Self {
        Self { app }
    }

    /// Create an engine with built-in defaults.
    pub fn with_defaults() -> Self {
        Self::default()
    }

    /// Access the application configuration in use.
    pub fn app_config(&self) -> &AppConfig {
        &self.app
    }

    /// Load a usrcfg, validate it and render it.
    pub fn render_file(&self, usrcfg_path: impl AsRef<Path>) -> Result<RenderReport> {
        let usrcfg_path = usrcfg_path.as_ref();
        let usrcfg = UserConfig::load(usrcfg_path)?;
        self.render_user_config(&usrcfg, usrcfg_path)
    }

    /// Validate and render an in-memory usrcfg. Relative paths are resolved
    /// against `usrcfg_path`.
    pub fn render_user_config(
        &self,
        usrcfg: &UserConfig,
        usrcfg_path: impl AsRef<Path>,
    ) -> Result<RenderReport> {
        let resolved = self.resolve(usrcfg, usrcfg_path)?;
        render::render(&resolved, &self.app)
    }

    /// Validate and render an in-memory usrcfg, reporting frame progress as it
    /// is encoded. Relative paths are resolved against `usrcfg_path`.
    pub fn render_user_config_with_progress<F>(
        &self,
        usrcfg: &UserConfig,
        usrcfg_path: impl AsRef<Path>,
        progress: F,
    ) -> Result<RenderReport>
    where
        F: FnMut(RenderProgress),
    {
        let resolved = self.resolve(usrcfg, usrcfg_path)?;
        render::render_with_progress(&resolved, &self.app, progress)
    }

    /// Validate a usrcfg and return the resolved render plan without rendering.
    /// Useful for a GUI that wants to show the timeline before rendering.
    pub fn resolve(
        &self,
        usrcfg: &UserConfig,
        usrcfg_path: impl AsRef<Path>,
    ) -> Result<ResolvedConfig> {
        usrcfg.resolve(&self.app, usrcfg_path)
    }

    /// Generate a usrcfg for every supported image in `directory`.
    pub fn init_from_directory(
        &self,
        directory: impl AsRef<Path>,
        options: &InitOptions,
    ) -> Result<InitReport> {
        UserConfig::generate_from_directory(directory, &self.app, options)
    }

    /// Render a single preview frame to memory.
    pub fn preview_frame(
        &self,
        usrcfg: &UserConfig,
        usrcfg_path: impl AsRef<Path>,
        image_index: usize,
        t: f64,
    ) -> Result<image::RgbaImage> {
        let resolved = self.resolve(usrcfg, usrcfg_path)?;
        render::render_preview_frame(&resolved, image_index, t)
    }

    /// Render a single preview frame and save it as a PNG.
    pub fn save_preview_frame(
        &self,
        usrcfg: &UserConfig,
        usrcfg_path: impl AsRef<Path>,
        image_index: usize,
        t: f64,
        output: impl AsRef<Path>,
    ) -> Result<()> {
        let resolved = self.resolve(usrcfg, usrcfg_path)?;
        render::save_preview_png(&resolved, image_index, t, output.as_ref())
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_engine_matches_app_defaults() {
        let engine = Engine::default();
        assert_eq!(engine.app_config().video.width, 1920);
        assert_eq!(default_output_name(), PathBuf::from("animation.mp4"));
    }
}
