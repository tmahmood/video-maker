//! Frame composition and video rendering.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use image::imageops::FilterType;
use image::{Rgba, RgbaImage};
use imageproc::geometric_transformations::{rotate_about_center_no_crop, Border, Interpolation};
use rayon::prelude::*;

use crate::animation::AnimationState;
use crate::app_config::AppConfig;
use crate::config::{
    easing_function, Fit, ResolvedConfig, ResolvedEffects, ResolvedImage, ResolvedOutput,
};
use crate::effects;
use crate::ffmpeg::{self, VideoEncoder};

/// Summary of a completed render.
#[derive(Debug, Clone)]
pub struct RenderReport {
    pub output_path: std::path::PathBuf,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub image_count: usize,
    pub frames: u64,
    pub duration: Duration,
    pub file_size_bytes: u64,
    pub elapsed: Duration,
}

/// Render a validated plan to video.
pub fn render(config: &ResolvedConfig, app: &AppConfig) -> Result<RenderReport> {
    let started = Instant::now();

    let version = ffmpeg::verify(&app.ffmpeg)?;
    tracing::info!(ffmpeg = %version, "ffmpeg is available");

    tracing::info!(
        usrcfg = %config.usrcfg_path.display(),
        output = %config.output.path.display(),
        width = config.output.width,
        height = config.output.height,
        fps = config.output.fps,
        images = config.images.len(),
        duration_seconds = config.total_duration_seconds(),
        global_effects = ?config.global_effects,
        "render plan"
    );
    for (index, image) in config.images.iter().enumerate() {
        tracing::info!(
            index = index + 1,
            path = %image.path.display(),
            duration = image.duration,
            fit = ?image.fit,
            entry = ?image.entry.kind,
            entry_duration = image.entry.duration,
            exit = ?image.exit.kind,
            exit_duration = image.exit.duration,
            effects = ?image.effects,
            "image"
        );
    }

    let frames_per_image = config.frames_per_image();
    let slot_starts = config.slot_start_frames();
    let total_frames = config.total_frames();
    let image_count = config.images.len();
    debug_assert_eq!(
        slot_starts
            .last()
            .copied()
            .unwrap_or(0)
            .saturating_add(frames_per_image.last().copied().unwrap_or(0)),
        total_frames
    );

    let mut encoder = VideoEncoder::start(&config.output, &app.ffmpeg)?;
    let mut canvas = RgbaImage::from_pixel(
        config.output.width,
        config.output.height,
        config.output.background,
    );
    let mut crossfade_canvas = RgbaImage::new(config.output.width, config.output.height);
    let mut prepared: Vec<(usize, RgbaImage)> = Vec::with_capacity(2);

    let mut rendered_frames = 0u64;
    let mut next_progress = 5u64;
    let mut current = 0usize;
    let render_started = Instant::now();

    for frame_index in 0..total_frames {
        // Advance past slots that have ended. During a crossfade the outgoing
        // slot is still active, so `current` deliberately stays behind.
        while current + 1 < image_count
            && frame_index >= slot_starts[current] + frames_per_image[current]
        {
            current += 1;
        }

        let slot_frames = frames_per_image[current];
        let slot_duration = slot_frames as f64 / config.output.fps as f64;
        let local_frame = frame_index - slot_starts[current];
        {
            let base = prepared_base(config, &mut prepared, current)?;
            let t = local_frame as f64 / config.output.fps as f64;
            let state = config.images[current].animation_state_with_duration(t, slot_duration);
            render_frame(&mut canvas, base, &state, &config.output);
        }

        let next = current + 1;
        if next < image_count && frame_index >= slot_starts[next] {
            // Overlap: render the incoming image into a second canvas and
            // blend the two full frames. Blending entire canvases (rather than
            // compositing the image directly) makes `contain` letterboxing
            // fade correctly.
            let overlap = config.crossfade_frames[current];
            debug_assert!(overlap > 0);
            let next_local_frame = frame_index - slot_starts[next];
            let next_slot_duration = frames_per_image[next] as f64 / config.output.fps as f64;
            {
                let base = prepared_base(config, &mut prepared, next)?;
                let t = next_local_frame as f64 / config.output.fps as f64;
                let state =
                    config.images[next].animation_state_with_duration(t, next_slot_duration);
                render_frame(&mut crossfade_canvas, base, &state, &config.output);
            }

            let progress = (next_local_frame as f64 + 1.0) / (overlap as f64 + 1.0);
            let weight = easing_function(config.transition.easing)(progress as f32) as f64;
            blend_frames(&mut canvas, &crossfade_canvas, weight as f32);
        }

        encoder
            .write_frame(&canvas)
            .with_context(|| format!("failed to encode frame {rendered_frames}"))?;

        rendered_frames += 1;
        let percent = rendered_frames * 100 / total_frames;
        if percent >= next_progress {
            tracing::info!(frame = rendered_frames, total_frames, percent, "rendering");
            next_progress = (percent / 5 + 1) * 5;
        }
    }

    tracing::info!(
        frames = rendered_frames,
        elapsed_ms = render_started.elapsed().as_millis() as u64,
        "frames rendered"
    );

    encoder.finish()?;

    let file_size_bytes = std::fs::metadata(&config.output.path)
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    let duration = Duration::from_secs_f64(rendered_frames as f64 / config.output.fps as f64);
    let (encoded_width, encoded_height) = encoded_dimensions(&config.output);

    tracing::info!(
        output = %config.output.path.display(),
        frames = rendered_frames,
        file_size_bytes,
        elapsed_ms = started.elapsed().as_millis() as u64,
        "render complete"
    );

    Ok(RenderReport {
        output_path: config.output.path.clone(),
        width: encoded_width,
        height: encoded_height,
        fps: config.output.fps,
        image_count: config.images.len(),
        frames: rendered_frames,
        duration,
        file_size_bytes,
        elapsed: started.elapsed(),
    })
}

/// Actual encoded dimensions. H.264/VP9 need even dimensions, so the odd
/// canvas is rounded down to even, matching the ffmpeg scale filter.
fn encoded_dimensions(output: &ResolvedOutput) -> (u32, u32) {
    let is_gif = output
        .path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.eq_ignore_ascii_case("gif"))
        .unwrap_or(false);
    if is_gif {
        (output.width, output.height)
    } else {
        (
            output.width - output.width % 2,
            output.height - output.height % 2,
        )
    }
}

/// Load an image, fit it to the canvas and apply its static effects.
///
/// The image's own effects are applied first, then `global_effects`, matching
/// the usrcfg semantics where `[effects]` sits on top of `[images.effects]`.
pub fn prepare_image(
    image: &ResolvedImage,
    output: &ResolvedOutput,
    global_effects: &ResolvedEffects,
) -> Result<RgbaImage> {
    let reader = image::ImageReader::open(&image.path)
        .with_context(|| format!("failed to open image {}", image.path.display()))?
        .with_guessed_format()
        .with_context(|| format!("failed to detect image format {}", image.path.display()))?;
    let decoded = reader
        .decode()
        .with_context(|| format!("failed to decode image {}", image.path.display()))?;
    let source = decoded.to_rgba8();
    tracing::debug!(
        path = %image.path.display(),
        width = source.width(),
        height = source.height(),
        "image loaded"
    );

    let mut fitted = fit_image(&source, image.fit, output.width, output.height);
    effects::apply(&mut fitted, &image.effects);
    effects::apply(&mut fitted, global_effects);
    Ok(fitted)
}

/// Load an image into a small cache used by the render loop. At most two images
/// are needed at a time (the outgoing and incoming images of a crossfade).
fn prepared_base<'a>(
    config: &ResolvedConfig,
    cache: &'a mut Vec<(usize, RgbaImage)>,
    index: usize,
) -> Result<&'a RgbaImage> {
    if let Some(position) = cache.iter().position(|(cached, _)| *cached == index) {
        return Ok(&cache[position].1);
    }

    if cache.len() >= 2 {
        cache.remove(0);
    }

    let image = &config.images[index];
    tracing::info!(
        index = index + 1,
        path = %image.path.display(),
        "preparing image"
    );
    let base = prepare_image(image, &config.output, &config.global_effects)
        .with_context(|| format!("failed to prepare image {}", image.path.display()))?;
    tracing::debug!(
        path = %image.path.display(),
        width = base.width(),
        height = base.height(),
        "image prepared"
    );

    cache.push((index, base));
    Ok(&cache.last().expect("image was just pushed").1)
}

/// Blend `source` over `destination` by `weight` (0 = destination, 1 = source).
/// Both are full canvases that already contain the background.
fn blend_frames(destination: &mut RgbaImage, source: &RgbaImage, weight: f32) {
    debug_assert_eq!(destination.dimensions(), source.dimensions());
    let weight = weight.clamp(0.0, 1.0);
    if weight <= 0.0 {
        return;
    }
    if weight >= 1.0 {
        destination.as_mut().copy_from_slice(source.as_raw());
        return;
    }

    let inverse = 1.0 - weight;
    destination
        .as_mut()
        .par_chunks_exact_mut(4)
        .zip(source.as_raw().par_chunks_exact(4))
        .for_each(|(destination_pixel, source_pixel)| {
            for channel in 0..4 {
                let value = source_pixel[channel] as f32 * weight
                    + destination_pixel[channel] as f32 * inverse;
                destination_pixel[channel] = value.round().clamp(0.0, 255.0) as u8;
            }
        });
}

/// Fit a source image to the canvas according to the configured strategy.
pub fn fit_image(source: &RgbaImage, fit: Fit, width: u32, height: u32) -> RgbaImage {
    if source.width() == 0 || source.height() == 0 {
        return RgbaImage::new(width.max(1), height.max(1));
    }

    match fit {
        Fit::Contain => {
            let scale =
                (width as f64 / source.width() as f64).min(height as f64 / source.height() as f64);
            let new_width = ((source.width() as f64 * scale).round() as u32).clamp(1, width.max(1));
            let new_height =
                ((source.height() as f64 * scale).round() as u32).clamp(1, height.max(1));
            image::imageops::resize(source, new_width, new_height, FilterType::Lanczos3)
        }
        Fit::Cover => {
            let scale =
                (width as f64 / source.width() as f64).max(height as f64 / source.height() as f64);
            let new_width = (source.width() as f64 * scale).round().max(1.0) as u32;
            let new_height = (source.height() as f64 * scale).round().max(1.0) as u32;
            let resized =
                image::imageops::resize(source, new_width, new_height, FilterType::Lanczos3);
            let x = new_width.saturating_sub(width) / 2;
            let y = new_height.saturating_sub(height) / 2;
            image::imageops::crop_imm(&resized, x, y, width, height).to_image()
        }
        Fit::Stretch => {
            image::imageops::resize(source, width.max(1), height.max(1), FilterType::Lanczos3)
        }
    }
}

/// Render one frame of the timeline onto `canvas`.
pub fn render_frame(
    canvas: &mut RgbaImage,
    base: &RgbaImage,
    state: &AnimationState,
    output: &ResolvedOutput,
) {
    canvas
        .pixels_mut()
        .for_each(|pixel| *pixel = output.background);

    if state.opacity <= 0.0 {
        return;
    }

    let scale = state.scale as f32;
    let scaled: Option<RgbaImage> = if (scale - 1.0).abs() > 1e-4 {
        let width = (base.width() as f32 * scale).round().max(1.0) as u32;
        let height = (base.height() as f32 * scale).round().max(1.0) as u32;
        Some(image::imageops::resize(
            base,
            width,
            height,
            FilterType::Triangle,
        ))
    } else {
        None
    };
    let scaled_ref = scaled.as_ref().unwrap_or(base);

    let rotated: Option<RgbaImage> = if state.rotation_deg.abs() > 1e-6 {
        Some(rotate_about_center_no_crop(
            scaled_ref,
            (state.rotation_deg as f32).to_radians(),
            Interpolation::Bilinear,
            Border::Constant(Rgba([0, 0, 0, 0])),
        ))
    } else {
        None
    };
    let transformed = rotated.as_ref().unwrap_or(scaled_ref);

    let canvas_width = canvas.width() as f64;
    let canvas_height = canvas.height() as f64;
    let image_width = transformed.width() as f64;
    let image_height = transformed.height() as f64;

    let centre_x = canvas_width / 2.0 + state.offset_x * (canvas_width + image_width) / 2.0;
    let centre_y = canvas_height / 2.0 + state.offset_y * (canvas_height + image_height) / 2.0;

    let x = (centre_x - image_width / 2.0).round() as i64;
    let y = (centre_y - image_height / 2.0).round() as i64;

    composite(canvas, transformed, x, y, state.opacity as f32);
}

/// Alpha-composite `image` onto `canvas` at `(x, y)` with an extra opacity
/// multiplier. The loop operates directly on the raw buffers and is
/// parallelised by destination row.
fn composite(canvas: &mut RgbaImage, image: &RgbaImage, x: i64, y: i64, opacity: f32) {
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 || image.width() == 0 || image.height() == 0 {
        return;
    }

    let canvas_width = canvas.width() as i64;
    let canvas_height = canvas.height() as i64;
    let image_width = image.width() as i64;
    let image_height = image.height() as i64;

    let start_x = x.max(0);
    let start_y = y.max(0);
    let end_x = (x + image_width).min(canvas_width);
    let end_y = (y + image_height).min(canvas_height);
    if start_x >= end_x || start_y >= end_y {
        return;
    }

    let copy_width = (end_x - start_x) as usize;
    let source_x = (start_x - x) as usize;
    let canvas_row_bytes = canvas_width as usize * 4;
    let image_row_bytes = image_width as usize * 4;
    let source = image.as_raw();

    canvas
        .as_mut()
        .par_chunks_exact_mut(canvas_row_bytes)
        .enumerate()
        .skip(start_y as usize)
        .take((end_y - start_y) as usize)
        .for_each(|(canvas_y, canvas_row)| {
            let source_y = (canvas_y as i64 - y) as usize;
            let source_start = source_y * image_row_bytes + source_x * 4;
            let source_row = &source[source_start..source_start + copy_width * 4];
            let destination_start = start_x as usize * 4;
            let destination_row =
                &mut canvas_row[destination_start..destination_start + copy_width * 4];

            let (source_pixels, _) = source_row.as_chunks::<4>();
            let (destination_pixels, _) = destination_row.as_chunks_mut::<4>();

            for (source_pixel, destination_pixel) in
                source_pixels.iter().zip(destination_pixels.iter_mut())
            {
                let source_alpha = source_pixel[3] as f32 / 255.0 * opacity;
                if source_alpha <= 0.0 {
                    continue;
                }
                let destination_alpha = destination_pixel[3] as f32 / 255.0;
                let inverse = 1.0 - source_alpha;

                // The common case is an opaque canvas (the configured
                // background). Avoid the divide needed for true source-over
                // compositing with transparency.
                if destination_alpha >= 0.9999 {
                    for channel in 0..3 {
                        let value = source_pixel[channel] as f32 * source_alpha
                            + destination_pixel[channel] as f32 * inverse;
                        destination_pixel[channel] = value.round().clamp(0.0, 255.0) as u8;
                    }
                    destination_pixel[3] = 255;
                    continue;
                }

                let output_alpha = source_alpha + destination_alpha * inverse;
                if output_alpha <= 0.0 {
                    destination_pixel.copy_from_slice(&[0, 0, 0, 0]);
                    continue;
                }

                for channel in 0..3 {
                    let value = (source_pixel[channel] as f32 * source_alpha
                        + destination_pixel[channel] as f32 * destination_alpha * inverse)
                        / output_alpha;
                    destination_pixel[channel] = value.round().clamp(0.0, 255.0) as u8;
                }
                destination_pixel[3] = (output_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        });
}

/// Render a plan without writing a video. Useful for previewing a single frame
/// through the library API.
pub fn render_preview_frame(
    config: &ResolvedConfig,
    image_index: usize,
    t: f64,
) -> Result<RgbaImage> {
    let image = config
        .images
        .get(image_index)
        .with_context(|| format!("image index {image_index} is out of range"))?;
    let base = prepare_image(image, &config.output, &config.global_effects)?;
    let state = image.animation_state(t.clamp(0.0, image.duration));
    let mut canvas = RgbaImage::from_pixel(
        config.output.width,
        config.output.height,
        config.output.background,
    );
    render_frame(&mut canvas, &base, &state, &config.output);
    Ok(canvas)
}

/// Save a preview frame as PNG, mostly useful for debugging and GUI integration
/// later.
pub fn save_preview_png(
    config: &ResolvedConfig,
    image_index: usize,
    t: f64,
    path: &Path,
) -> Result<()> {
    let frame = render_preview_frame(config, image_index, t)?;
    frame
        .save(path)
        .with_context(|| format!("failed to save preview frame {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32, color: Rgba<u8>) -> RgbaImage {
        RgbaImage::from_pixel(width, height, color)
    }

    #[test]
    fn contain_fits_within_canvas_and_preserves_ratio() {
        let source = image(200, 100, Rgba([255, 0, 0, 255]));
        let fitted = fit_image(&source, Fit::Contain, 100, 100);
        assert_eq!(fitted.dimensions(), (100, 50));
    }

    #[test]
    fn cover_fills_canvas() {
        let source = image(100, 200, Rgba([255, 0, 0, 255]));
        let fitted = fit_image(&source, Fit::Cover, 100, 100);
        assert_eq!(fitted.dimensions(), (100, 100));
    }

    #[test]
    fn stretch_fills_canvas() {
        let source = image(32, 16, Rgba([255, 0, 0, 255]));
        let fitted = fit_image(&source, Fit::Stretch, 100, 60);
        assert_eq!(fitted.dimensions(), (100, 60));
    }

    #[test]
    fn blending_full_canvases_interpolates_channels() {
        let mut destination = image(2, 2, Rgba([0, 0, 0, 255]));
        let source = image(2, 2, Rgba([100, 200, 40, 255]));

        blend_frames(&mut destination, &source, 0.25);
        assert_eq!(destination.get_pixel(1, 1).0, [25, 50, 10, 255]);

        blend_frames(&mut destination, &source, 1.0);
        assert_eq!(destination.get_pixel(1, 1).0, [100, 200, 40, 255]);

        blend_frames(&mut destination, &source, 0.0);
        assert_eq!(destination.get_pixel(1, 1).0, [100, 200, 40, 255]);
    }

    #[test]
    fn frame_outside_canvas_is_clipped_and_background_is_preserved() {
        let output = ResolvedOutput {
            path: "out.mp4".into(),
            width: 100,
            height: 100,
            fps: 30,
            background: Rgba([0, 0, 255, 255]),
        };
        let base = image(50, 50, Rgba([255, 0, 0, 255]));
        let mut canvas = image(100, 100, Rgba([0, 0, 0, 255]));

        let state = AnimationState {
            offset_x: -1.0,
            ..AnimationState::default()
        };
        render_frame(&mut canvas, &base, &state, &output);
        // Fully off-screen: only the background remains.
        assert_eq!(canvas.get_pixel(0, 0).0, [0, 0, 255, 255]);

        let state = AnimationState::default();
        render_frame(&mut canvas, &base, &state, &output);
        assert_eq!(canvas.get_pixel(50, 50).0, [255, 0, 0, 255]);
        assert_eq!(canvas.get_pixel(0, 0).0, [0, 0, 255, 255]);
    }
}
