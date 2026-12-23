//! Application-level configuration.
//!
//! This is the configuration that customises the defaults of the program. It is
//! deliberately separate from the user's `usrcfg`: the application config holds
//! values such as the default canvas size, frame rate, animation durations and
//! the ffmpeg binary, while the usrcfg describes the images and their
//! animations.
//!
//! The application config is optional. When no file is present the built-in
//! defaults are used.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::config::{parse_toml, AnimationKind, Direction, Easing, Fit};

/// Name of the application configuration file looked up in the current
/// directory when `--config` is not given.
pub const CONFIG_FILE_NAME: &str = "animation_builder.toml";

/// Application configuration.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Default video properties.
    pub video: VideoConfig,
    /// Defaults used by image sections that do not specify their own values.
    pub defaults: ImageDefaults,
    /// How ffmpeg is invoked.
    pub ffmpeg: FfmpegConfig,
    /// Where and how logs are written.
    pub logging: LoggingConfig,
}

/// Default video properties. Any of these can be overridden per-usrcfg in its
/// `[output]` section.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Canvas colour behind the images, in any CSS colour format.
    pub background: String,
    /// Output file used when the usrcfg has no `[output].path`.
    pub default_output: PathBuf,
}

impl Default for VideoConfig {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 30,
            background: "#000000".to_string(),
            default_output: PathBuf::from("animation.mp4"),
        }
    }
}

/// Defaults for image sections. These keep usrcfg files short: a minimal image
/// section only needs a `path`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageDefaults {
    /// How long each image is visible, in seconds.
    pub duration: f64,
    /// Default duration of entry and exit animations, in seconds.
    pub animation_duration: f64,
    pub entry: AnimationKind,
    pub exit: AnimationKind,
    /// Easing applied to animations unless the animation section overrides it.
    pub easing: Easing,
    /// Whether a crossfade between image slots is enabled by default.
    pub crossfade: bool,
    /// Crossfade duration used by `crossfade = true` or when enabled by default.
    pub crossfade_duration: f64,
    /// Easing applied to the crossfade blend.
    pub crossfade_easing: Easing,
    /// Whether a carousel transition between image slots is enabled by default.
    pub carousel: bool,
    /// Carousel transition duration used by `carousel = true` or when enabled
    /// by default.
    pub carousel_duration: f64,
    /// Direction in which the carousel slides.
    pub carousel_direction: Direction,
    /// Zoom-out scale of the current image during a carousel transition.
    pub carousel_scale: f32,
    /// Easing applied to the carousel transition.
    pub carousel_easing: Easing,
    /// How images are fitted into the canvas.
    pub fit: Fit,
}

impl Default for ImageDefaults {
    fn default() -> Self {
        Self {
            duration: 3.0,
            animation_duration: 0.8,
            entry: AnimationKind::Fade,
            exit: AnimationKind::Fade,
            easing: Easing::EaseInOutCubic,
            crossfade: false,
            crossfade_duration: 0.5,
            crossfade_easing: Easing::Linear,
            carousel: false,
            carousel_duration: 0.8,
            carousel_direction: Direction::Left,
            carousel_scale: 0.65,
            carousel_easing: Easing::EaseInOutCubic,
            fit: Fit::Contain,
        }
    }
}

/// ffmpeg invocation settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FfmpegConfig {
    /// Path or name of the ffmpeg binary.
    pub binary: String,
    /// libx264 preset used for mp4/mov/mkv output.
    pub preset: String,
    /// libx264 CRF (lower is better quality and larger files).
    pub crf: u8,
    /// libvpx-vp9 CRF used for webm output.
    pub webm_crf: u8,
    /// Optional thread count passed to ffmpeg.
    pub threads: Option<u32>,
    /// Extra arguments appended to the ffmpeg command, before the output path.
    pub extra_args: Vec<String>,
}

impl Default for FfmpegConfig {
    fn default() -> Self {
        Self {
            binary: "ffmpeg".to_string(),
            preset: "medium".to_string(),
            crf: 18,
            webm_crf: 32,
            threads: None,
            extra_args: Vec::new(),
        }
    }
}

/// Logging settings. Logs are always written to a file; nothing is logged to
/// stdout by the library itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LoggingConfig {
    /// Directory where rolling log files are created.
    pub directory: PathBuf,
    /// `tracing` filter directive, for example `info` or
    /// `animation_builder=debug`.
    pub level: String,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            directory: PathBuf::from("logs"),
            level: "info".to_string(),
        }
    }
}

impl AppConfig {
    /// Load the application config from an explicit path.
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read application config {}", path.display()))?;
        parse_toml(&text)
            .with_context(|| format!("failed to parse application config {}", path.display()))
    }

    /// Load the application config from `explicit`, or from
    /// [`CONFIG_FILE_NAME`] in the current directory if it exists. Falls back to
    /// the built-in defaults.
    pub fn discover(explicit: Option<&Path>) -> Result<(Self, Option<PathBuf>)> {
        if let Some(path) = explicit {
            return Ok((Self::load(path)?, Some(path.to_path_buf())));
        }

        let candidate = PathBuf::from(CONFIG_FILE_NAME);
        if candidate.is_file() {
            Ok((Self::load(&candidate)?, Some(candidate)))
        } else {
            Ok((Self::default(), None))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_defaults_are_sane() {
        let config = AppConfig::default();
        assert_eq!(config.video.width, 1920);
        assert_eq!(config.video.height, 1080);
        assert_eq!(config.video.fps, 30);
        assert_eq!(config.defaults.duration, 3.0);
        assert_eq!(config.defaults.entry, AnimationKind::Fade);
        assert!(!config.defaults.crossfade);
        assert_eq!(config.defaults.crossfade_duration, 0.5);
        assert_eq!(config.defaults.crossfade_easing, Easing::Linear);
        assert!(!config.defaults.carousel);
        assert_eq!(config.defaults.carousel_duration, 0.8);
        assert_eq!(config.defaults.carousel_direction, Direction::Left);
        assert_eq!(config.defaults.carousel_scale, 0.65);
        assert_eq!(config.defaults.carousel_easing, Easing::EaseInOutCubic);
    }

    #[test]
    fn app_config_can_be_partially_overridden() {
        let config: AppConfig = parse_toml(
            r#"
                [video]
                width = 1280
                height = 720

                [defaults]
                duration = 2.5

                [ffmpeg]
                crf = 22
            "#,
        )
        .unwrap();

        assert_eq!(config.video.width, 1280);
        assert_eq!(config.video.height, 720);
        assert_eq!(config.video.fps, 30);
        assert_eq!(config.defaults.duration, 2.5);
        assert_eq!(config.ffmpeg.crf, 22);
        assert_eq!(config.ffmpeg.preset, "medium");
    }

    #[test]
    fn crossfade_defaults_can_be_overridden_and_roundtrip() {
        let config: AppConfig = parse_toml(
            "[defaults]\ncrossfade = true\ncrossfade_duration = 0.75\ncrossfade_easing = 'ease-out-cubic'\n",
        )
        .unwrap();
        let serialized = toml::to_string(&config).unwrap();
        let roundtrip: AppConfig = parse_toml(&serialized).unwrap();
        assert!(roundtrip.defaults.crossfade);
        assert_eq!(roundtrip.defaults.crossfade_duration, 0.75);
        assert_eq!(roundtrip.defaults.crossfade_easing, Easing::EaseOutCubic);
    }
}
