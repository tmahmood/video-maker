//! Frame composition and video rendering.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use image::imageops::FilterType;
use image::{Rgba, RgbaImage};
use imageproc::geometric_transformations::{
    rotate_about_center_no_crop, warp_into, Border, Interpolation, Projection,
};
use rayon::prelude::*;

use crate::ffmpeg::{self, VideoEncoder};
use animation_builder_core::animation::AnimationState;
use animation_builder_core::app_config::AppConfig;
use animation_builder_core::config::{
    easing_function, Direction, Fit, ResolvedConfig, ResolvedEffects, ResolvedImage,
    ResolvedModifications, ResolvedMotion, ResolvedOutput, ResolvedShowcase, ShowcaseFrameCounts,
};
use animation_builder_core::text_animation::TextAnimation;
use animation_builder_core::watermark::Watermark;
use animation_builder_core::{effects, motion};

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
            motion = ?image.motion,
            "image"
        );
    }

    if let Some(showcase) = config.showcase {
        return render_showcase(config, app, showcase, started);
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
    let watermark = config.watermark.as_ref().map(Watermark::load).transpose()?;
    let text_animation = config
        .text_animation
        .as_ref()
        .map(TextAnimation::load)
        .transpose()?;
    let mut canvas = RgbaImage::from_pixel(
        config.output.width,
        config.output.height,
        config.output.background,
    );
    let mut crossfade_canvas = RgbaImage::new(config.output.width, config.output.height);
    let mut prepared_images: Vec<(usize, PreparedImage)> = Vec::with_capacity(2);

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
        let next = current + 1;
        let next_index = (next < image_count).then_some(next);
        {
            let t = local_frame as f64 / config.output.fps as f64;
            let state = config.images[current].animation_state_with_duration(t, slot_duration);
            let backdrop_index = if shows_exit_backdrop(&config.images[current], t, slot_duration) {
                next_index
            } else {
                None
            };
            let (prepared, backdrop) =
                prepared_pair(config, &mut prepared_images, current, backdrop_index)?;
            render_frame_with_motion(
                &mut canvas,
                &prepared.foreground,
                &state,
                &config.output,
                backdrop.map(|prepared| &prepared.backdrop),
                motion_for_frame(&config.images[current], t, slot_duration),
            );
        }

        if next < image_count && frame_index >= slot_starts[next] {
            let overlap_frames = config.transition_overlap_frames();
            let overlap = overlap_frames[current];
            debug_assert!(overlap > 0);
            let next_local_frame = frame_index - slot_starts[next];
            let next_slot_duration = frames_per_image[next] as f64 / config.output.fps as f64;
            let progress = (next_local_frame as f64 + 1.0) / (overlap as f64 + 1.0);

            if config.transition.carousel > 0.0 {
                let current_t = local_frame as f64 / config.output.fps as f64;
                let next_t = next_local_frame as f64 / config.output.fps as f64;
                render_carousel_overlap(
                    &mut canvas,
                    config,
                    &mut prepared_images,
                    current,
                    next,
                    progress,
                    current_t,
                    slot_duration,
                    next_t,
                    next_slot_duration,
                )?;
            } else {
                // Crossfade overlap: render the incoming image over its own
                // next image as a backdrop into a second canvas and blend the
                // two full frames. Blending entire canvases (rather than
                // compositing the image directly) makes `contain` letterboxing
                // fade correctly. The backdrop only appears during that
                // image's exit animation.
                {
                    let t = next_local_frame as f64 / config.output.fps as f64;
                    let state =
                        config.images[next].animation_state_with_duration(t, next_slot_duration);
                    let after = (next + 1 < image_count).then_some(next + 1);
                    let backdrop_index =
                        if shows_exit_backdrop(&config.images[next], t, next_slot_duration) {
                            after
                        } else {
                            None
                        };
                    let (prepared, backdrop) =
                        prepared_pair(config, &mut prepared_images, next, backdrop_index)?;
                    render_frame_with_motion(
                        &mut crossfade_canvas,
                        &prepared.foreground,
                        &state,
                        &config.output,
                        backdrop.map(|prepared| &prepared.backdrop),
                        motion_for_frame(&config.images[next], t, next_slot_duration),
                    );
                }

                let weight = easing_function(config.transition.easing)(progress as f32) as f64;
                blend_frames(&mut canvas, &crossfade_canvas, weight as f32);
            }
        }

        if let Some(watermark) = &watermark {
            watermark.draw(&mut canvas);
        }
        if let Some(text_animation) = &text_animation {
            text_animation.draw(&mut canvas, frame_index as f64 / config.output.fps as f64);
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

/// Timeline phase at a given frame of the grid showcase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShowcasePhase {
    Grid,
    Zoom { index: usize, local: u64 },
    Stay { index: usize, local: u64 },
    Slide { index: usize, local: u64 },
}

/// Determine the showcase phase for a frame index.
fn showcase_phase(
    frame_index: u64,
    counts: ShowcaseFrameCounts,
    image_count: usize,
) -> ShowcasePhase {
    if frame_index < counts.grid {
        return ShowcasePhase::Grid;
    }
    let mut cursor = counts.grid;
    for index in 0..image_count {
        if frame_index < cursor + counts.zoom {
            return ShowcasePhase::Zoom {
                index,
                local: frame_index - cursor,
            };
        }
        cursor += counts.zoom;
        if frame_index < cursor + counts.stay {
            return ShowcasePhase::Stay {
                index,
                local: frame_index - cursor,
            };
        }
        cursor += counts.stay;
        if index + 1 < image_count {
            if frame_index < cursor + counts.slide {
                return ShowcasePhase::Slide {
                    index,
                    local: frame_index - cursor,
                };
            }
            cursor += counts.slide;
        }
    }
    ShowcasePhase::Grid
}

/// A rectangle in canvas pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ShowcaseRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl ShowcaseRect {
    fn lerp(self, other: Self, t: f64) -> Self {
        let lerp = |a: f64, b: f64| a + (b - a) * t;
        Self {
            x: lerp(self.x, other.x),
            y: lerp(self.y, other.y),
            width: lerp(self.width, other.width),
            height: lerp(self.height, other.height),
        }
    }
}

/// Automatic grid layout for the showcase. Columns/rows are derived from the
/// image count, so each cell scales with the number of images; the last row is
/// centred when it is not full.
struct ShowcaseGrid {
    columns: u32,
    rows: u32,
    cells: Vec<ShowcaseRect>,
}

impl ShowcaseGrid {
    fn new(width: u32, height: u32, image_count: usize, gap_fraction: f32) -> Self {
        let count = image_count.max(1);
        let columns = (count as f64).sqrt().ceil().max(1.0) as u32;
        let rows = count.div_ceil(columns as usize).max(1) as u32;
        let canvas_width = f64::from(width);
        let canvas_height = f64::from(height);
        let requested_gap =
            canvas_width.min(canvas_height) * f64::from(gap_fraction.clamp(0.0, 0.4));
        let gap = requested_gap
            .min(canvas_width / f64::from(columns + 1) * 0.45)
            .min(canvas_height / f64::from(rows + 1) * 0.45)
            .max(0.0);
        let cell_width =
            ((canvas_width - gap * f64::from(columns + 1)) / f64::from(columns)).max(1.0);
        let cell_height = ((canvas_height - gap * f64::from(rows + 1)) / f64::from(rows)).max(1.0);

        let mut cells = Vec::with_capacity(count);
        for index in 0..count {
            let row = (index as u32) / columns;
            let column = (index as u32) % columns;
            let row_count = ((count - row as usize * columns as usize) as u32).min(columns);
            let leading = f64::from(columns - row_count) * (cell_width + gap) / 2.0;
            cells.push(ShowcaseRect {
                x: gap + leading + f64::from(column) * (cell_width + gap),
                y: gap + f64::from(row) * (cell_height + gap),
                width: cell_width,
                height: cell_height,
            });
        }

        Self {
            columns,
            rows,
            cells,
        }
    }

    fn cell(&self, index: usize) -> ShowcaseRect {
        self.cells[index]
    }
}

/// Render the grid showcase timeline to video.
fn render_showcase(
    config: &ResolvedConfig,
    app: &AppConfig,
    showcase: ResolvedShowcase,
    started: Instant,
) -> Result<RenderReport> {
    let counts = showcase.frame_counts(config.output.fps, config.images.len());
    let total_frames = counts.total;
    let mut encoder = VideoEncoder::start(&config.output, &app.ffmpeg)?;
    let watermark = config.watermark.as_ref().map(Watermark::load).transpose()?;
    let text_animation = config
        .text_animation
        .as_ref()
        .map(TextAnimation::load)
        .transpose()?;

    let grid = ShowcaseGrid::new(
        config.output.width,
        config.output.height,
        config.images.len(),
        showcase.grid_gap,
    );
    let black = Rgba([0, 0, 0, 255]);
    let mut grid_canvas = RgbaImage::from_pixel(config.output.width, config.output.height, black);
    let mut tile_rects = Vec::with_capacity(config.images.len());
    for (index, image) in config.images.iter().enumerate() {
        let cell = grid.cell(index);
        let cell_width = cell.width.round().max(1.0) as u32;
        let cell_height = cell.height.round().max(1.0) as u32;
        let thumbnail =
            prepare_showcase_thumbnail(image, cell_width, cell_height, &config.global_effects)
                .with_context(|| {
                    format!(
                        "failed to prepare showcase thumbnail for {}",
                        image.path.display()
                    )
                })?;
        let x = (cell.x + (cell.width - f64::from(thumbnail.width())) / 2.0).round();
        let y = (cell.y + (cell.height - f64::from(thumbnail.height())) / 2.0).round();
        composite(
            &mut grid_canvas,
            &thumbnail,
            x as i64,
            y as i64,
            1.0,
            &AnimationState::default(),
        );
        tile_rects.push(ShowcaseRect {
            x,
            y,
            width: f64::from(thumbnail.width()),
            height: f64::from(thumbnail.height()),
        });
    }

    tracing::info!(
        columns = grid.columns,
        rows = grid.rows,
        grid_frames = counts.grid,
        zoom_frames = counts.zoom,
        stay_frames = counts.stay,
        slide_frames = counts.slide,
        total_frames,
        "grid showcase geometry"
    );

    let mut canvas = RgbaImage::from_pixel(config.output.width, config.output.height, black);
    let mut prepared_images: Vec<(usize, PreparedImage)> = Vec::with_capacity(2);
    let mut rendered_frames = 0u64;
    let mut next_progress = 5u64;
    let render_started = Instant::now();
    let fullscreen = ShowcaseRect {
        x: 0.0,
        y: 0.0,
        width: f64::from(config.output.width),
        height: f64::from(config.output.height),
    };

    for frame_index in 0..total_frames {
        match showcase_phase(frame_index, counts, config.images.len()) {
            ShowcasePhase::Grid => {
                canvas.as_mut().copy_from_slice(grid_canvas.as_raw());
            }
            ShowcasePhase::Zoom { index, local } => {
                ensure_prepared(config, &mut prepared_images, index)?;
                let backdrop = &prepared_at(&prepared_images, index).backdrop;
                let progress = if counts.zoom <= 1 {
                    1.0
                } else {
                    (local + 1) as f64 / counts.zoom as f64
                };
                let eased = easing_function(showcase.easing)(progress.clamp(0.0, 1.0) as f32)
                    .clamp(0.0, 1.0) as f64;
                // Blend in the cover-fitted backdrop during the first few percent
                // of the zoom so a tile whose aspect differs from the canvas
                // changes crop smoothly instead of popping.
                let fade = (progress / 0.08).clamp(0.0, 1.0);
                let opacity = (fade * fade * (3.0 - 2.0 * fade)) as f32;
                canvas.as_mut().copy_from_slice(grid_canvas.as_raw());
                composite_showcase_zoom(
                    &mut canvas,
                    backdrop,
                    tile_rects[index],
                    fullscreen,
                    eased,
                    opacity,
                );
            }
            ShowcasePhase::Stay { index, .. } => {
                ensure_prepared(config, &mut prepared_images, index)?;
                let backdrop = &prepared_at(&prepared_images, index).backdrop;
                canvas.pixels_mut().for_each(|pixel| *pixel = black);
                composite(&mut canvas, backdrop, 0, 0, 1.0, &AnimationState::default());
            }
            ShowcasePhase::Slide { index, local } => {
                ensure_prepared(config, &mut prepared_images, index)?;
                let backdrop = &prepared_at(&prepared_images, index).backdrop;
                let progress = if counts.slide <= 1 {
                    1.0
                } else {
                    (local + 1) as f64 / counts.slide as f64
                };
                let eased = easing_function(showcase.easing)(progress.clamp(0.0, 1.0) as f32)
                    .clamp(0.0, 1.0) as f64;
                let (dir_x, dir_y) = match showcase.direction {
                    Direction::Left => (-1.0, 0.0),
                    Direction::Right => (1.0, 0.0),
                    Direction::Up => (0.0, -1.0),
                    Direction::Down => (0.0, 1.0),
                };
                let width = f64::from(config.output.width);
                let height = f64::from(config.output.height);
                let current_x = (dir_x * eased * width).round() as i64;
                let current_y = (dir_y * eased * height).round() as i64;
                let grid_x = (-dir_x * (1.0 - eased) * width).round() as i64;
                let grid_y = (-dir_y * (1.0 - eased) * height).round() as i64;
                canvas.pixels_mut().for_each(|pixel| *pixel = black);
                composite(
                    &mut canvas,
                    &grid_canvas,
                    grid_x,
                    grid_y,
                    1.0,
                    &AnimationState::default(),
                );
                composite(
                    &mut canvas,
                    backdrop,
                    current_x,
                    current_y,
                    1.0,
                    &AnimationState::default(),
                );
            }
        }

        if let Some(watermark) = &watermark {
            watermark.draw(&mut canvas);
        }
        if let Some(text_animation) = &text_animation {
            text_animation.draw(&mut canvas, frame_index as f64 / config.output.fps as f64);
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

/// Composite one frame of an image zooming from its grid tile to fullscreen.
///
/// The cover-fitted backdrop is scaled uniformly to cover the interpolated
/// rectangle and then cropped to it, so the image never stretches as the tile
/// aspect transitions to the canvas aspect.
fn composite_showcase_zoom(
    canvas: &mut RgbaImage,
    backdrop: &RgbaImage,
    start: ShowcaseRect,
    end: ShowcaseRect,
    progress: f64,
    opacity: f32,
) {
    if opacity <= 0.0 || backdrop.width() == 0 || backdrop.height() == 0 {
        return;
    }
    let rect = start.lerp(end, progress);
    let width = rect.width.round().max(1.0) as u32;
    let height = rect.height.round().max(1.0) as u32;
    let x = rect.x.round() as i64;
    let y = rect.y.round() as i64;
    if width == backdrop.width() && height == backdrop.height() {
        composite(canvas, backdrop, x, y, opacity, &AnimationState::default());
        return;
    }
    let scale = (f64::from(width) / f64::from(backdrop.width()))
        .max(f64::from(height) / f64::from(backdrop.height()));
    let scaled_width = (f64::from(backdrop.width()) * scale).ceil().max(1.0) as u32;
    let scaled_height = (f64::from(backdrop.height()) * scale).ceil().max(1.0) as u32;
    let scaled =
        image::imageops::resize(backdrop, scaled_width, scaled_height, FilterType::Triangle);
    let crop_x = scaled_width.saturating_sub(width) / 2;
    let crop_y = scaled_height.saturating_sub(height) / 2;
    if crop_x == 0 && crop_y == 0 && scaled_width == width && scaled_height == height {
        composite(canvas, &scaled, x, y, opacity, &AnimationState::default());
        return;
    }
    let cropped = image::imageops::crop_imm(&scaled, crop_x, crop_y, width, height).to_image();
    composite(canvas, &cropped, x, y, opacity, &AnimationState::default());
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

/// An image prepared for the render loop in the two variants the compositor
/// needs: the configured fit for the image itself, and a cover fit revealed
/// behind the previous image while it exits.
struct PreparedImage {
    foreground: RgbaImage,
    backdrop: RgbaImage,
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
    Ok(prepare_image_variants(image, output, global_effects)?.foreground)
}

/// Decode an image file into an RGBA buffer.
fn decode_image(image: &ResolvedImage) -> Result<RgbaImage> {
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
    if image.modifications.is_identity() {
        return Ok(source);
    }
    let modified = apply_modifications(source, &image.modifications).with_context(|| {
        format!(
            "failed to apply modifications to image {}",
            image.path.display()
        )
    })?;
    tracing::debug!(
        path = %image.path.display(),
        width = modified.width(),
        height = modified.height(),
        modifications = ?image.modifications,
        "image modified in memory"
    );
    Ok(modified)
}

/// Apply non-destructive crop, rotation, mirroring, resize and banner edits to a
/// decoded copy of the source image. The caller owns the buffer; the image
/// file on disk is never touched.
fn apply_modifications(
    mut image: RgbaImage,
    modifications: &ResolvedModifications,
) -> Result<RgbaImage> {
    if modifications.is_identity() {
        return Ok(image);
    }
    if image.width() == 0 || image.height() == 0 {
        bail!("source image has no pixels");
    }

    let has_crop = modifications.crop_x != 0
        || modifications.crop_y != 0
        || modifications.crop_width.is_some()
        || modifications.crop_height.is_some();
    if has_crop {
        let source_width = image.width();
        let source_height = image.height();
        if modifications.crop_x >= source_width {
            bail!(
                "crop_x {} is outside source image width {}",
                modifications.crop_x,
                source_width
            );
        }
        if modifications.crop_y >= source_height {
            bail!(
                "crop_y {} is outside source image height {}",
                modifications.crop_y,
                source_height
            );
        }
        let max_width = source_width - modifications.crop_x;
        let max_height = source_height - modifications.crop_y;
        let requested_width = modifications.crop_width.unwrap_or(max_width);
        let requested_height = modifications.crop_height.unwrap_or(max_height);
        let crop_width = requested_width.min(max_width);
        let crop_height = requested_height.min(max_height);
        if crop_width == 0 || crop_height == 0 {
            bail!("crop area must not be empty");
        }
        if crop_width != requested_width || crop_height != requested_height {
            tracing::warn!(
                requested_width,
                requested_height,
                crop_width,
                crop_height,
                "crop rectangle exceeds source image; clamping to source bounds"
            );
        }
        image = image::imageops::crop_imm(
            &image,
            modifications.crop_x,
            modifications.crop_y,
            crop_width,
            crop_height,
        )
        .to_image();
    }

    if modifications.rotate != 0 {
        image = match modifications.rotate {
            90 => image::imageops::rotate90(&image),
            180 => image::imageops::rotate180(&image),
            270 => image::imageops::rotate270(&image),
            other => bail!("unsupported image rotation {other}; expected 0, 90, 180 or 270"),
        };
    }
    if modifications.flip_horizontal {
        image = image::imageops::flip_horizontal(&image);
    }
    if modifications.flip_vertical {
        image = image::imageops::flip_vertical(&image);
    }

    if modifications.width.is_some() || modifications.height.is_some() {
        let (source_width, source_height) = image.dimensions();
        let target_width = match (modifications.width, modifications.height) {
            (Some(width), _) => width,
            (None, Some(height)) => ((f64::from(source_width) * f64::from(height)
                / f64::from(source_height))
            .round() as u32)
                .max(1),
            (None, None) => source_width,
        };
        let target_height = match (modifications.width, modifications.height) {
            (_, Some(height)) => height,
            (Some(width), None) => ((f64::from(source_height) * f64::from(width)
                / f64::from(source_width))
            .round() as u32)
                .max(1),
            (None, None) => source_height,
        };
        if u64::from(target_width) * u64::from(target_height) > 40_000_000 {
            bail!(
                "resized image {}x{} exceeds 40 million pixels",
                target_width,
                target_height
            );
        }
        if target_width != source_width || target_height != source_height {
            image =
                image::imageops::resize(&image, target_width, target_height, FilterType::Lanczos3);
        }
    }

    if let Some(banner) = &modifications.banner {
        animation_builder_core::watermark::draw_banner(&mut image, banner)?;
    }
    Ok(image)
}

/// Prepare the configured view and the cover-fit backdrop from one decode.
fn prepare_image_variants(
    image: &ResolvedImage,
    output: &ResolvedOutput,
    global_effects: &ResolvedEffects,
) -> Result<PreparedImage> {
    let source = decode_image(image)?;

    Ok(PreparedImage {
        foreground: fit_and_apply(&source, image.fit, image, output, global_effects),
        backdrop: fit_and_apply(&source, Fit::Cover, image, output, global_effects),
    })
}

/// Build a grid thumbnail for the showcase effect: contain-fit the source
/// image into one grid cell and apply its static effects.
fn prepare_showcase_thumbnail(
    image: &ResolvedImage,
    width: u32,
    height: u32,
    global_effects: &ResolvedEffects,
) -> Result<RgbaImage> {
    let source = decode_image(image)?;
    let mut thumbnail = fit_image(&source, Fit::Contain, width, height);
    effects::apply(&mut thumbnail, &image.effects);
    effects::apply(&mut thumbnail, global_effects);
    Ok(thumbnail)
}

fn fit_and_apply(
    source: &RgbaImage,
    fit: Fit,
    image: &ResolvedImage,
    output: &ResolvedOutput,
    global_effects: &ResolvedEffects,
) -> RgbaImage {
    let mut fitted = fit_image(source, fit, output.width, output.height);
    effects::apply(&mut fitted, &image.effects);
    effects::apply(&mut fitted, global_effects);
    fitted
}

/// Make sure both images needed by one frame are loaded into the small cache.
/// At most two images (and their two variants) are kept at a time.
fn ensure_prepared(
    config: &ResolvedConfig,
    cache: &mut Vec<(usize, PreparedImage)>,
    index: usize,
) -> Result<()> {
    if cache.iter().any(|(cached, _)| *cached == index) {
        return Ok(());
    }

    if cache.len() >= 3 {
        cache.remove(0);
    }

    let image = &config.images[index];
    tracing::info!(
        index = index + 1,
        path = %image.path.display(),
        "preparing image"
    );
    let prepared = prepare_image_variants(image, &config.output, &config.global_effects)
        .with_context(|| format!("failed to prepare image {}", image.path.display()))?;
    tracing::debug!(
        path = %image.path.display(),
        width = prepared.foreground.width(),
        height = prepared.foreground.height(),
        "image prepared"
    );

    cache.push((index, prepared));
    Ok(())
}

/// Prepare and borrow the current image together with the next image used as
/// its exit backdrop.
fn prepared_pair<'a>(
    config: &ResolvedConfig,
    cache: &'a mut Vec<(usize, PreparedImage)>,
    first: usize,
    second: Option<usize>,
) -> Result<(&'a PreparedImage, Option<&'a PreparedImage>)> {
    ensure_prepared(config, cache, first)?;
    if let Some(second) = second {
        ensure_prepared(config, cache, second)?;
    }

    let first_prepared = &cache
        .iter()
        .find(|(cached, _)| *cached == first)
        .expect("first image was just prepared")
        .1;
    let second_prepared = second.map(|second| {
        &cache
            .iter()
            .find(|(cached, _)| *cached == second)
            .expect("second image was just prepared")
            .1
    });

    Ok((first_prepared, second_prepared))
}

/// Fraction of a carousel transition spent zooming the current image out
/// before the slide towards the next image begins.
const CAROUSEL_ZOOM_PORTION: f64 = 0.45;

/// Render one overlapping frame of the carousel transition.
///
/// The current image first zooms out while the previous and next images slide
/// in from its sides. The strip then slides in the configured direction so the
/// next image takes the place of the current one. The carousel is a true
/// overlap: its frames are shared by the two adjacent slots.
#[allow(clippy::too_many_arguments)]
fn render_carousel_overlap(
    canvas: &mut RgbaImage,
    config: &ResolvedConfig,
    cache: &mut Vec<(usize, PreparedImage)>,
    current: usize,
    next: usize,
    progress: f64,
    current_t: f64,
    current_slot_duration: f64,
    next_t: f64,
    next_slot_duration: f64,
) -> Result<()> {
    let previous = current.checked_sub(1);
    ensure_prepared(config, cache, current)?;
    ensure_prepared(config, cache, next)?;
    if let Some(previous) = previous {
        ensure_prepared(config, cache, previous)?;
    }

    let transition = config.transition;
    let current_image = &config.images[current];
    let current_state =
        current_image.animation_state_with_duration(current_t, current_slot_duration);
    let next_image = &config.images[next];
    let next_state = next_image.animation_state_with_duration(next_t, next_slot_duration);

    let current_snapshot = carousel_snapshot(
        &prepared_at(cache, current).foreground,
        &current_state,
        &config.output,
        motion_for_frame(current_image, current_t, current_slot_duration),
    );
    let next_snapshot = carousel_snapshot(
        &prepared_at(cache, next).foreground,
        &next_state,
        &config.output,
        motion_for_frame(next_image, next_t, next_slot_duration),
    );
    let previous_snapshot = previous.map(|index| {
        carousel_snapshot(
            &prepared_at(cache, index).foreground,
            &AnimationState::default(),
            &config.output,
            None,
        )
    });

    let p = easing_function(transition.carousel_easing)(progress.clamp(0.0, 1.0) as f32)
        .clamp(0.0, 1.0) as f64;
    let target_scale = f64::from(transition.carousel_scale).clamp(0.1, 0.95);
    // Side cards sit close enough to peek into the canvas while the current
    // image is zoomed out, and the outgoing card travels far enough to leave
    // the canvas entirely.
    let spacing = target_scale + 0.05;
    let travel = 0.5 + target_scale / 2.0 + 0.02;
    let zoom_end = CAROUSEL_ZOOM_PORTION;
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let (dir_x, dir_y) = match transition.carousel_direction {
        Direction::Left => (-1.0, 0.0),
        Direction::Right => (1.0, 0.0),
        Direction::Up => (0.0, -1.0),
        Direction::Down => (0.0, 1.0),
    };
    let canvas_width = canvas.width() as f64;
    let canvas_height = canvas.height() as f64;
    let card_centre = |offset: f64| {
        (
            canvas_width / 2.0 + dir_x * offset * canvas_width,
            canvas_height / 2.0 + dir_y * offset * canvas_height,
        )
    };

    canvas
        .pixels_mut()
        .for_each(|pixel| *pixel = config.output.background);

    if p <= zoom_end {
        // Zoom-out phase: the current image shrinks in the centre while the
        // previous and next images slide in from its sides.
        let z = (p / zoom_end).clamp(0.0, 1.0);
        let current_scale = lerp(1.0, target_scale, z);
        let (current_x, current_y) = card_centre(0.0);
        let (next_x, next_y) = card_centre(-spacing * z);
        let (previous_x, previous_y) = card_centre(spacing * z);

        if let Some(snapshot) = &previous_snapshot {
            composite_carousel_card(canvas, snapshot, previous_x, previous_y, target_scale, 1.0);
        }
        composite_carousel_card(canvas, &next_snapshot, next_x, next_y, target_scale, 1.0);
        composite_carousel_card(
            canvas,
            &current_snapshot,
            current_x,
            current_y,
            current_scale,
            1.0,
        );
    } else {
        // Slide phase: the whole carousel moves in the configured direction.
        // The next image grows to fill the canvas as it reaches the centre.
        let s = ((p - zoom_end) / (1.0 - zoom_end)).clamp(0.0, 1.0);
        let current_scale = lerp(target_scale, target_scale * 0.85, s);
        let next_scale = lerp(target_scale, 1.0, s);
        let previous_scale = lerp(target_scale, target_scale * 0.85, s);
        let (current_x, current_y) = card_centre(travel * s);
        let (next_x, next_y) = card_centre(-spacing * (1.0 - s));
        let (previous_x, previous_y) = card_centre(spacing + travel * s);

        if let Some(snapshot) = &previous_snapshot {
            composite_carousel_card(
                canvas,
                snapshot,
                previous_x,
                previous_y,
                previous_scale,
                1.0,
            );
        }
        composite_carousel_card(
            canvas,
            &current_snapshot,
            current_x,
            current_y,
            current_scale,
            1.0,
        );
        composite_carousel_card(canvas, &next_snapshot, next_x, next_y, next_scale, 1.0);
    }

    Ok(())
}

fn prepared_at(cache: &[(usize, PreparedImage)], index: usize) -> &PreparedImage {
    &cache
        .iter()
        .find(|(cached, _)| *cached == index)
        .expect("image was just prepared")
        .1
}

/// Render a full-canvas snapshot of one image for a carousel card.
fn carousel_snapshot(
    base: &RgbaImage,
    state: &AnimationState,
    output: &ResolvedOutput,
    motion: Option<MotionAt<'_>>,
) -> RgbaImage {
    let mut snapshot = RgbaImage::from_pixel(output.width, output.height, output.background);
    render_frame_with_motion(&mut snapshot, base, state, output, None, motion);
    snapshot
}

/// Scale a full-canvas carousel snapshot about its centre and composite it
/// onto the output canvas.
fn composite_carousel_card(
    canvas: &mut RgbaImage,
    snapshot: &RgbaImage,
    centre_x: f64,
    centre_y: f64,
    scale: f64,
    opacity: f32,
) {
    if scale <= 0.0 || opacity <= 0.0 {
        return;
    }
    let width = (snapshot.width() as f64 * scale).round().max(1.0) as u32;
    let height = (snapshot.height() as f64 * scale).round().max(1.0) as u32;
    let scaled;
    let card = if width == snapshot.width() && height == snapshot.height() {
        snapshot
    } else {
        scaled = image::imageops::resize(snapshot, width, height, FilterType::Triangle);
        &scaled
    };
    let x = (centre_x - card.width() as f64 / 2.0).round() as i64;
    let y = (centre_y - card.height() as f64 / 2.0).round() as i64;
    composite(canvas, card, x, y, opacity, &AnimationState::default());
}

/// Whether the next image should be used as the backdrop at `t` seconds into a
/// `duration`-second slot.
///
/// The backdrop is only revealed while this image is playing its exit
/// animation, so entry animations and the hold in between show the configured
/// background colour instead of the next image.
fn shows_exit_backdrop(image: &ResolvedImage, t: f64, duration: f64) -> bool {
    exit_is_running(image, t, duration)
}

/// Whether the exit animation window has opened at `t` seconds into a
/// `duration`-second slot.
fn exit_is_running(image: &ResolvedImage, t: f64, duration: f64) -> bool {
    image.exit.is_active() && t >= duration - image.exit.duration
}

/// Sample continuous motion for a frame.
///
/// Continuous motion runs normally until the exit animation starts. From that
/// point the motion state is frozen at its value at the exit start and used as
/// the exit image; the exit animation is applied on top of that frozen state.
/// This avoids both a jump back to the static image and the exit animation
/// being masked by motion continuing underneath it. A timed motion window
/// (`start` / `duration`) is only active between its boundaries and its
/// sample time is relative to the window start.
fn motion_for_frame<'a>(image: &'a ResolvedImage, t: f64, duration: f64) -> Option<MotionAt<'a>> {
    if !image.motion.is_active() {
        return None;
    }
    let start = image.motion.start.max(0.0);
    let end = match image.motion.duration {
        Some(length) => (start + length).min(duration),
        None => duration,
    };
    let sample_t = if exit_is_running(image, t, duration) {
        (duration - image.exit.duration).max(0.0)
    } else {
        t
    };
    if sample_t < start || sample_t > end {
        return None;
    }
    let local_t = sample_t - start;
    let local_duration = image
        .motion
        .duration
        .map(|length| length.min((duration - start).max(0.0)))
        .unwrap_or((duration - start).max(0.0));
    Some(MotionAt {
        motion: &image.motion,
        t: local_t,
        duration: local_duration,
    })
}

/// Rotate `image` about its centre without cropping, keeping the expanded
/// canvas dimensions the same parity as the input.
///
/// `rotate_about_center_no_crop` rounds the bounding box up to the next whole
/// pixel. For continuous rotation (such as `float` motion, or its fade-out)
/// that parity changes as the angle crosses zero, shifting the rotated image
/// by half a pixel. Matching the source parity keeps the centre on the same
/// pixel grid so the motion fades smoothly.
fn rotate_about_center_stable(
    image: &RgbaImage,
    theta: f32,
    interpolation: Interpolation,
    border: Border<Rgba<u8>>,
) -> RgbaImage {
    let (width, height) = image.dimensions();
    let cos = theta.cos().abs();
    let sin = theta.sin().abs();
    let raw_width = (height as f32 * sin + width as f32 * cos).ceil() as u32;
    let raw_height = (width as f32 * sin + height as f32 * cos).ceil() as u32;
    let output_width = if (raw_width + width) % 2 == 0 {
        raw_width
    } else {
        raw_width + 1
    };
    let output_height = if (raw_height + height) % 2 == 0 {
        raw_height
    } else {
        raw_height + 1
    };
    let mut output = RgbaImage::new(output_width.max(1), output_height.max(1));
    let projection = Projection::translate(output_width as f32 / 2.0, output_height as f32 / 2.0)
        * Projection::rotate(theta)
        * Projection::translate(-(width as f32 / 2.0), -(height as f32 / 2.0));
    warp_into(image, projection, interpolation, border, &mut output);
    output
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

/// Render one frame of the timeline onto `canvas`, using the configured
/// background colour only.
pub fn render_frame(
    canvas: &mut RgbaImage,
    base: &RgbaImage,
    state: &AnimationState,
    output: &ResolvedOutput,
) {
    render_frame_with_backdrop(canvas, base, state, output, None);
}

/// Continuous motion sampled at a point in an image slot.
#[derive(Debug, Clone, Copy)]
struct MotionAt<'a> {
    motion: &'a ResolvedMotion,
    /// Motion sample time. Frozen at the exit start while the exit runs.
    t: f64,
    duration: f64,
}

/// Render one frame of the timeline onto `canvas`.
///
/// When `backdrop` is supplied it is composited over the configured background
/// colour at full canvas size, so an exit animation reveals the next image
/// instead of empty canvas.
fn render_frame_with_backdrop(
    canvas: &mut RgbaImage,
    base: &RgbaImage,
    state: &AnimationState,
    output: &ResolvedOutput,
    backdrop: Option<&RgbaImage>,
) {
    render_frame_with_motion(canvas, base, state, output, backdrop, None);
}

/// Render one frame with optional continuous motion applied to `base`.
fn render_frame_with_motion(
    canvas: &mut RgbaImage,
    base: &RgbaImage,
    state: &AnimationState,
    output: &ResolvedOutput,
    backdrop: Option<&RgbaImage>,
    motion: Option<MotionAt<'_>>,
) {
    canvas
        .pixels_mut()
        .for_each(|pixel| *pixel = output.background);

    if let Some(backdrop) = backdrop {
        let blur = state.curtain_backdrop_blur.max(state.sweep_backdrop_blur);
        let blurred = blur_image(backdrop, blur);
        composite(
            canvas,
            blurred.as_ref().unwrap_or(backdrop),
            0,
            0,
            1.0,
            &AnimationState::default(),
        );
    }

    if state.opacity <= 0.0
        || state.circular_sweep <= 0.0
        || state.liquid_streaks <= 0.0
        || state.liquid_drops <= 0.0
        || state.liquid_swirl <= 0.0
        || state.pixel <= 0.0
        || state.curtain <= 0.0
        || state.card_wipe <= 0.0
        || state.burn <= 0.0
        || (state.corner_converge <= 0.0 && !(state.converge_center_image && !state.converge_exit))
    {
        return;
    }

    let sampled_motion = motion.map(|sample| (*sample.motion, sample.t, sample.duration));
    let motion_pixels =
        sampled_motion.and_then(|(motion, t, _)| motion::apply_pixels(base, &motion, t));
    let base = motion_pixels.as_ref().unwrap_or(base);
    let blur = state.curtain_image_blur.max(state.sweep_image_blur);
    let blurred = blur_image(base, blur);
    let base = blurred.as_ref().unwrap_or(base);
    let motion_transform = sampled_motion
        .map(|(motion, t, duration)| {
            motion::transform(&motion, canvas.width(), canvas.height(), t, duration)
        })
        .unwrap_or_default();

    let scale = state.scale as f32 * motion_transform.scale;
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

    let rotation = state.rotation_deg as f32 + motion_transform.rotation_deg;
    let rotated: Option<RgbaImage> = if rotation.abs() > 1e-6 {
        Some(rotate_about_center_stable(
            scaled_ref,
            rotation.to_radians(),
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

    let centre_x = canvas_width / 2.0
        + state.offset_x * (canvas_width + image_width) / 2.0
        + motion_transform.offset_x as f64;
    let centre_y = canvas_height / 2.0
        + state.offset_y * (canvas_height + image_height) / 2.0
        + motion_transform.offset_y as f64;

    let x = (centre_x - image_width / 2.0).round() as i64;
    let y = (centre_y - image_height / 2.0).round() as i64;

    if state.break_away > 1e-6 {
        composite_broken(canvas, transformed, x, y, state.opacity as f32, state);
    } else if state.card_wipe < 1.0 - 1e-9 {
        composite_card_wipe(canvas, transformed, x, y, state.opacity as f32, state);
    } else if state.corner_converge < 1.0 - 1e-9 {
        composite_corner_converge(canvas, transformed, x, y, state.opacity as f32, state);
    } else {
        composite(canvas, transformed, x, y, state.opacity as f32, state);
    }
}

/// Blur an image with the fast approximate Gaussian filter when `sigma` is
/// meaningful. Returns `None` for negligible blur so callers can reuse the
/// original buffer.
fn blur_image(image: &RgbaImage, sigma: f64) -> Option<RgbaImage> {
    (sigma > 0.05).then(|| image::imageops::fast_blur(image, sigma as f32))
}

/// Composite an image that has shattered into a grid of pieces.
///
/// Every piece drifts away from the image centre, spins by a seeded amount and
/// fades as the break completes. At `break_away == 0` the pieces sit exactly in
/// place, so the image looks untouched; at `1` they are fully transparent.
fn composite_broken(
    canvas: &mut RgbaImage,
    image: &RgbaImage,
    x: i64,
    y: i64,
    opacity: f32,
    state: &AnimationState,
) {
    let columns = state.break_columns.clamp(1, 16);
    let rows = state.break_rows.clamp(1, 16);
    let image_width = image.width();
    let image_height = image.height();
    if image_width == 0 || image_height == 0 {
        return;
    }

    let progress = state.break_away.clamp(0.0, 1.0);
    let opacity = opacity.clamp(0.0, 1.0) * (1.0 - progress * progress) as f32;
    if opacity <= 0.0 {
        return;
    }

    let cell_width = image_width.div_ceil(columns);
    let cell_height = image_height.div_ceil(rows);
    let half_width = image_width as f64 / 2.0;
    let half_height = image_height as f64 / 2.0;
    let travel_x = (canvas.width() as f64 + image_width as f64) / 2.0;
    let travel_y = (canvas.height() as f64 + image_height as f64) / 2.0;
    let spread = progress * state.break_distance;
    let masked = AnimationState {
        circular_sweep: 1.0,
        ..*state
    };

    for row in 0..rows {
        let top = row * cell_height;
        if top >= image_height {
            break;
        }
        let height = cell_height.min(image_height - top);
        for column in 0..columns {
            let left = column * cell_width;
            if left >= image_width {
                break;
            }
            let width = cell_width.min(image_width - left);
            let piece = image::imageops::crop_imm(image, left, top, width, height).to_image();

            let seed = state
                .break_seed
                .wrapping_add(u64::from(row * columns + column));
            let direction_x = (left as f64 + width as f64 / 2.0 - half_width) / half_width;
            let direction_y = (top as f64 + height as f64 / 2.0 - half_height) / half_height;
            let jitter_x = random_fraction(seed) * 2.0 - 1.0;
            let jitter_y = random_fraction(seed ^ 0x9e37_79b9_7f4a_7c15) * 2.0 - 1.0;
            let offset_x = (direction_x + jitter_x * 0.5) * spread * travel_x;
            let offset_y = (direction_y + jitter_y * 0.5) * spread * travel_y;

            let spin =
                (random_fraction(seed ^ 0x5eed_5eed_5eed_5eed) * 2.0 - 1.0) * state.break_rotation;
            let rotated: Option<RgbaImage> = if spin.abs() > 1e-6 {
                Some(rotate_about_center_no_crop(
                    &piece,
                    (spin as f32).to_radians(),
                    Interpolation::Bilinear,
                    Border::Constant(Rgba([0, 0, 0, 0])),
                ))
            } else {
                None
            };
            let rotated_ref = rotated.as_ref().unwrap_or(&piece);

            let target_x = x + left as i64 + offset_x.round() as i64;
            let target_y = y + top as i64 + offset_y.round() as i64;
            composite(canvas, rotated_ref, target_x, target_y, opacity, &masked);
        }
    }
}

/// One card of the `card-wipe` transition, positioned in canvas space.
struct CardInstance {
    left: u32,
    top: u32,
    width: u32,
    height: u32,
    /// Destination quad corners in canvas coordinates, ordered top-left,
    /// top-right, bottom-right, bottom-left.
    corners: [(f64, f64); 4],
    /// Clipped canvas bounding box: left, top, width, height.
    bbox: (i64, i64, u32, u32),
    /// Depth sort key: larger values are farther from the viewer.
    z: f64,
    alpha: f32,
    settled: bool,
}

/// Composite an image that is assembling from (or breaking into) a grid of
/// 3D cards for the `card-wipe` transition.
///
/// The image is split into a grid of cards. Each card starts deeper in the
/// scene, tilted around all three axes and scattered away from its home, then
/// eases toward its exact flat position as its local progress reaches one. A
/// seeded delay combined with the configured wipe direction makes the cards
/// collect in a sweeping wave. `progress == 1` leaves every card settled, and
/// the caller uses the normal compositor for the untouched image.
fn composite_card_wipe(
    canvas: &mut RgbaImage,
    image: &RgbaImage,
    x: i64,
    y: i64,
    opacity: f32,
    state: &AnimationState,
) {
    let progress = state.card_wipe.clamp(0.0, 1.0);
    let opacity = opacity.clamp(0.0, 1.0);
    if progress <= 0.0 || progress >= 1.0 || opacity <= 0.0 {
        return;
    }
    let image_width = image.width();
    let image_height = image.height();
    if image_width == 0 || image_height == 0 {
        return;
    }

    let columns = state.card_columns.clamp(1, 32) as usize;
    let rows = state.card_rows.clamp(1, 32) as usize;
    let cell_width = image_width.div_ceil(columns as u32).max(1);
    let cell_height = image_height.div_ceil(rows as u32).max(1);
    let half_width = f64::from(image_width) / 2.0;
    let half_height = f64::from(image_height) / 2.0;
    let canvas_width = i64::from(canvas.width());
    let canvas_height = i64::from(canvas.height());
    let travel_x = (canvas_width as f64 + f64::from(image_width)) / 2.0;
    let travel_y = (canvas_height as f64 + f64::from(image_height)) / 2.0;
    let short_side = f64::from(image_width.min(image_height)).max(1.0);
    let camera_distance = 1.25
        * f64::from(image_width)
            .hypot(f64::from(image_height))
            .max(1.0);
    let start_depth = state.card_depth.max(0.0) * short_side;
    let max_rotation = state.card_rotation.max(0.0).to_radians();
    let spread = state.card_distance.max(0.0);

    // Cards are released in a directional wave with seeded jitter. Keeping the
    // delay below one leaves every card time to settle before progress reaches
    // one.
    const MAX_DELAY: f64 = 0.45;
    let local_span = 1.0 - MAX_DELAY;

    let mut cards = Vec::with_capacity(columns * rows);
    for row in 0..rows {
        let top = (row as u32) * cell_height;
        if top >= image_height {
            break;
        }
        let height = cell_height.min(image_height - top);
        for column in 0..columns {
            let left = (column as u32) * cell_width;
            if left >= image_width {
                break;
            }
            let width = cell_width.min(image_width - left);
            let index = (row * columns + column) as u64;
            let seed = state
                .card_seed
                .wrapping_add(index.wrapping_mul(0x9e37_79b9_7f4a_7c15))
                ^ 0x243f_6a88_85a3_08d3;

            let centre_in_image_x = f64::from(left) + f64::from(width) / 2.0;
            let centre_in_image_y = f64::from(top) + f64::from(height) / 2.0;
            let u = centre_in_image_x / f64::from(image_width);
            let v = centre_in_image_y / f64::from(image_height);
            let (along, across) = match state.card_direction {
                Direction::Left => (u, v),
                Direction::Right => (1.0 - u, v),
                Direction::Up => (v, u),
                Direction::Down => (1.0 - v, u),
            };
            let wave = 0.78 * along + 0.22 * across;
            let jitter = random_fraction(seed ^ 0x7f4a_7c15_9e37_79b9);
            let delay = MAX_DELAY * (0.55 * wave + 0.45 * jitter);
            let local = ((progress - delay) / local_span).clamp(0.0, 1.0);

            if local >= 1.0 - 1e-9 {
                let target_x = x + i64::from(left);
                let target_y = y + i64::from(top);
                if target_x + i64::from(width) <= 0
                    || target_y + i64::from(height) <= 0
                    || target_x >= canvas_width
                    || target_y >= canvas_height
                {
                    continue;
                }
                cards.push(CardInstance {
                    left,
                    top,
                    width,
                    height,
                    corners: [(0.0, 0.0); 4],
                    bbox: (target_x, target_y, width, height),
                    z: 0.0,
                    alpha: opacity,
                    settled: true,
                });
                continue;
            }

            let alpha = opacity * smoothstep(0.0, 0.35, local) as f32;
            if alpha <= 0.0 {
                continue;
            }
            let remaining = (1.0 - local).powi(3);
            let tilt = |salt: u64, scale: f64| {
                (random_fraction(seed ^ salt) * 2.0 - 1.0) * max_rotation * scale * remaining
            };
            let yaw = tilt(0x9e37_79b9_7f4a_7c15, 1.0);
            let pitch = tilt(0xbf58_476d_1ce4_e5b9, 1.0);
            let roll = tilt(0x94d0_49bb_1331_11eb, 0.6);

            let direction_x = (centre_in_image_x - half_width) / half_width.max(1.0);
            let direction_y = (centre_in_image_y - half_height) / half_height.max(1.0);
            let jitter_x = random_fraction(seed ^ 0xd6e8_feb8_6659_fd93) * 2.0 - 1.0;
            let jitter_y = random_fraction(seed ^ 0xa5a5_5a5a_c3c3_3c3c) * 2.0 - 1.0;
            let offset_x = (direction_x + 0.35 * jitter_x) * remaining * spread * travel_x;
            let offset_y = (direction_y + 0.35 * jitter_y) * remaining * spread * travel_y;
            let offset_z = remaining * start_depth;
            let centre_x = x as f64 + centre_in_image_x + offset_x;
            let centre_y = y as f64 + centre_in_image_y + offset_y;

            let half_card_width = f64::from(width) / 2.0;
            let half_card_height = f64::from(height) / 2.0;
            let source_corners = [
                (-half_card_width, -half_card_height),
                (half_card_width, -half_card_height),
                (half_card_width, half_card_height),
                (-half_card_width, half_card_height),
            ];
            let (sin_yaw, cos_yaw) = yaw.sin_cos();
            let (sin_pitch, cos_pitch) = pitch.sin_cos();
            let (sin_roll, cos_roll) = roll.sin_cos();
            let mut corners = [(0.0f64, 0.0f64); 4];
            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for (corner, (source_x, source_y)) in corners.iter_mut().zip(source_corners) {
                // Rotate around X (pitch), then Y (yaw), then Z (roll) about
                // the card's centre, push it back in depth and project it
                // through a finite camera. The sign of z is into the screen.
                let pitched_z = source_y * sin_pitch;
                let pitched_y = source_y * cos_pitch;
                let yaw_x = source_x * cos_yaw + pitched_z * sin_yaw;
                let yaw_z = -source_x * sin_yaw + pitched_z * cos_yaw;
                let rolled_x = yaw_x * cos_roll - pitched_y * sin_roll;
                let rolled_y = yaw_x * sin_roll + pitched_y * cos_roll;
                let depth = yaw_z + offset_z;
                let perspective =
                    camera_distance / (camera_distance + depth).max(camera_distance * 0.25);
                let screen_x = centre_x + rolled_x * perspective;
                let screen_y = centre_y + rolled_y * perspective;
                *corner = (screen_x, screen_y);
                min_x = min_x.min(screen_x);
                min_y = min_y.min(screen_y);
                max_x = max_x.max(screen_x);
                max_y = max_y.max(screen_y);
            }

            let bbox_left = (min_x.floor() as i64).max(0);
            let bbox_top = (min_y.floor() as i64).max(0);
            let bbox_right = (max_x.ceil() as i64).min(canvas_width);
            let bbox_bottom = (max_y.ceil() as i64).min(canvas_height);
            if bbox_left >= bbox_right || bbox_top >= bbox_bottom {
                continue;
            }
            cards.push(CardInstance {
                left,
                top,
                width,
                height,
                corners,
                bbox: (
                    bbox_left,
                    bbox_top,
                    (bbox_right - bbox_left) as u32,
                    (bbox_bottom - bbox_top) as u32,
                ),
                z: offset_z,
                alpha,
                settled: false,
            });
        }
    }

    // Paint far cards first so nearer cards overlap them correctly. Settled
    // cards sit at z = 0 and are painted last, on top of any card still
    // arriving from behind the image plane.
    cards.sort_by(|a, b| b.z.total_cmp(&a.z));
    for card in cards {
        let piece = image::imageops::crop_imm(image, card.left, card.top, card.width, card.height)
            .to_image();
        if card.settled {
            composite(
                canvas,
                &piece,
                card.bbox.0,
                card.bbox.1,
                card.alpha,
                &AnimationState::default(),
            );
            continue;
        }

        let (bbox_x, bbox_y, bbox_width, bbox_height) = card.bbox;
        let from = [
            (0.0, 0.0),
            (card.width as f32, 0.0),
            (card.width as f32, card.height as f32),
            (0.0, card.height as f32),
        ];
        let to = card.corners.map(|(corner_x, corner_y)| {
            (
                (corner_x - bbox_x as f64) as f32,
                (corner_y - bbox_y as f64) as f32,
            )
        });
        let Some(projection) = Projection::from_control_points(from, to) else {
            continue;
        };
        let mut warped = RgbaImage::new(bbox_width, bbox_height);
        warp_into(
            &piece,
            projection,
            Interpolation::Bilinear,
            // Clamp sample coordinates to the card's edge pixels so nearly
            // settled cards meet without hairline gaps between tiles.
            Border::Replicate,
            &mut warped,
        );
        composite(
            canvas,
            &warped,
            bbox_x,
            bbox_y,
            card.alpha,
            &AnimationState::default(),
        );
    }
}

/// Composite four copies of the image converging from (or separating towards)
/// the four canvas corners for the `corner-converge` transition.
///
/// `state.corner_converge` runs from `0` (copies fully off-screen at the
/// corners) to `1` (one untouched image at the centre). Each copy starts at
/// `converge_scale`, rotates by an alternating amount and travels along the
/// diagonal from its corner. A seeded per-copy offset lets the copies arrive
/// slightly out of step. At `corner_converge == 1` the caller uses the normal
/// compositor, so the settled image is pixel-identical.
///
/// When `converge_center_image` is enabled, an upright centered copy is drawn
/// in front of the moving copies. It starts at `converge_center_scale` and
/// grows to fill the frame as convergence completes, carrying the same border
/// as the moving copies while it is scaled down. On exits and `out`
/// sub-animations it shrinks and fades out so the backdrop is fully revealed
/// at the end.
fn composite_corner_converge(
    canvas: &mut RgbaImage,
    image: &RgbaImage,
    x: i64,
    y: i64,
    opacity: f32,
    state: &AnimationState,
) {
    let convergence = state.corner_converge.clamp(0.0, 1.0);
    let dispersion = 1.0 - convergence;
    let opacity = opacity.clamp(0.0, 1.0);
    let show_center = state.converge_center_image;
    let center_opacity = if show_center {
        let fade = if state.converge_exit {
            convergence as f32
        } else {
            1.0
        };
        opacity * fade
    } else {
        0.0
    };
    let show_copies = dispersion > 0.0 && dispersion < 1.0;
    if opacity <= 0.0
        || (!show_copies && center_opacity <= 0.0)
        || image.width() == 0
        || image.height() == 0
    {
        return;
    }

    // Composite the copies so that when all four overlap at the centre they
    // add up to the requested opacity instead of over-darkening the settled
    // frame when another animation (such as fade) is combined with this one.
    let copy_alpha = if opacity >= 1.0 - f32::EPSILON {
        1.0
    } else {
        (1.0 - (1.0 - f64::from(opacity)).powf(0.25)) as f32
    };

    let centre_x = x as f64 + f64::from(image.width()) / 2.0;
    let centre_y = y as f64 + f64::from(image.height()) / 2.0;

    if show_copies {
        let stagger = state.converge_stagger.clamp(0.0, 0.5);
        const CORNERS: [(f64, f64, f64); 4] = [
            (-1.0, -1.0, 1.0),
            (1.0, -1.0, -1.0),
            (1.0, 1.0, 1.0),
            (-1.0, 1.0, -1.0),
        ];

        for (index, (corner_x, corner_y, rotation_sign)) in CORNERS.into_iter().enumerate() {
            let seed = state
                .converge_seed
                .wrapping_add((index as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15))
                ^ 0x243f_6a88_85a3_08d3;
            let offset = stagger * random_fraction(seed);
            // Copies with a larger offset settle at the centre earlier (entry) and
            // wait there longer before departing (exit). Both endpoints are exact.
            let local = if dispersion <= offset {
                0.0
            } else {
                ((dispersion - offset) / (1.0 - offset)).clamp(0.0, 1.0)
            };

            let local_scale = 1.0 + (state.converge_scale - 1.0) * local;
            let target_width = (f64::from(image.width()) * local_scale).round().max(1.0) as u32;
            let target_height = (f64::from(image.height()) * local_scale).round().max(1.0) as u32;
            let scaled: Option<RgbaImage> =
                ((target_width, target_height) != (image.width(), image.height())).then(|| {
                    image::imageops::resize(
                        image,
                        target_width,
                        target_height,
                        FilterType::Triangle,
                    )
                });
            let scaled_ref = scaled.as_ref().unwrap_or(image);

            // Show a crisp border around each moving copy, fading into the copy
            // as it reaches its settled position so the final merged image has no
            // border at all.
            let border_fraction = state.converge_border.clamp(0.0, 0.25) as f32;
            let border_alpha = smoothstep(0.0, 0.25, local) as f32;
            let bordered = with_border(
                scaled_ref,
                border_fraction,
                state.converge_border_color,
                border_alpha,
            );
            let bordered_ref = bordered.as_ref().unwrap_or(scaled_ref);

            let angle = rotation_sign * state.converge_rotation * local;
            let rotated: Option<RgbaImage> = (angle.abs() > 1e-6).then(|| {
                rotate_about_center_no_crop(
                    bordered_ref,
                    angle.to_radians() as f32,
                    Interpolation::Bilinear,
                    Border::Constant(Rgba([0, 0, 0, 0])),
                )
            });
            let copy = rotated.as_ref().unwrap_or(bordered_ref);

            let copy_width = f64::from(copy.width());
            let copy_height = f64::from(copy.height());
            let travel_x = (f64::from(canvas.width()) + copy_width) / 2.0;
            let travel_y = (f64::from(canvas.height()) + copy_height) / 2.0;
            let copy_centre_x = centre_x + corner_x * local * state.converge_distance * travel_x;
            let copy_centre_y = centre_y + corner_y * local * state.converge_distance * travel_y;
            let target_x = (copy_centre_x - copy_width / 2.0).round() as i64;
            let target_y = (copy_centre_y - copy_height / 2.0).round() as i64;

            composite(
                canvas,
                copy,
                target_x,
                target_y,
                copy_alpha,
                &AnimationState::default(),
            );
        }
    }

    if center_opacity > 0.0 {
        let center_scale = 1.0 + (state.converge_center_scale - 1.0) * dispersion;
        let target_width = (f64::from(image.width()) * center_scale).round().max(1.0) as u32;
        let target_height = (f64::from(image.height()) * center_scale).round().max(1.0) as u32;
        let scaled: Option<RgbaImage> =
            ((target_width, target_height) != (image.width(), image.height())).then(|| {
                image::imageops::resize(image, target_width, target_height, FilterType::Triangle)
            });
        let scaled_ref = scaled.as_ref().unwrap_or(image);
        // Give the main center image the same border as the moving copies; it
        // fades away as the image grows to fill the frame.
        let border_fraction = state.converge_border.clamp(0.0, 0.25) as f32;
        let border_alpha = smoothstep(0.0, 0.25, dispersion) as f32;
        let bordered = with_border(
            scaled_ref,
            border_fraction,
            state.converge_border_color,
            border_alpha,
        );
        let center = bordered.as_ref().unwrap_or(scaled_ref);
        let target_x = (centre_x - f64::from(center.width()) / 2.0).round() as i64;
        let target_y = (centre_y - f64::from(center.height()) / 2.0).round() as i64;
        composite(
            canvas,
            center,
            target_x,
            target_y,
            center_opacity,
            &AnimationState::default(),
        );
    }
}

/// Return a copy of `image` with an inset border painted around it, or `None`
/// when the border is disabled or fully transparent.
fn with_border(
    image: &RgbaImage,
    border_fraction: f32,
    color: Rgba<u8>,
    alpha: f32,
) -> Option<RgbaImage> {
    if border_fraction <= 0.0 || alpha <= 1e-4 {
        return None;
    }
    let mut bordered = image.clone();
    let border_width = ((image.width().min(image.height()) as f32 * border_fraction)
        .round()
        .max(1.0)) as u32;
    paint_border(&mut bordered, border_width, color, alpha);
    Some(bordered)
}

/// Paint an inset border of `width` pixels around `image` in place, blending
/// `color` over the existing pixels with `alpha`.
fn paint_border(image: &mut RgbaImage, width: u32, color: Rgba<u8>, alpha: f32) {
    let image_width = image.width();
    let image_height = image.height();
    if image_width == 0 || image_height == 0 {
        return;
    }
    let width = width
        .min(image_width.div_ceil(2))
        .min(image_height.div_ceil(2));
    if width == 0 {
        return;
    }
    let alpha = alpha.clamp(0.0, 1.0) * f32::from(color[3]) / 255.0;
    if alpha <= 0.0 {
        return;
    }

    for y in 0..image_height {
        let horizontal = y < width || y >= image_height - width;
        for x in 0..image_width {
            if !horizontal && x >= width && x < image_width - width {
                continue;
            }
            let pixel = image.get_pixel_mut(x, y);
            let destination_alpha = f32::from(pixel[3]) / 255.0;
            let output_alpha = alpha + destination_alpha * (1.0 - alpha);
            if output_alpha <= 0.0 {
                continue;
            }
            for channel in 0..3 {
                let source = f32::from(color[channel]) * alpha;
                let destination = f32::from(pixel[channel]) * destination_alpha;
                pixel[channel] = ((source + destination * (1.0 - alpha)) / output_alpha)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
            pixel[3] = (output_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// Alpha-composite `image` onto `canvas` at `(x, y)` with an extra opacity
/// multiplier. The loop operates directly on the raw buffers and is
/// parallelised by destination row.
fn composite(
    canvas: &mut RgbaImage,
    image: &RgbaImage,
    x: i64,
    y: i64,
    opacity: f32,
    state: &AnimationState,
) {
    let sweep_segments = f64::from(state.sweep_wedges.max(1));
    let sweep = state.circular_sweep;
    let liquid_streaks = state.liquid_streaks.clamp(0.0, 1.0);
    let liquid_drops = state.liquid_drops.clamp(0.0, 1.0);
    let liquid_swirl = state.liquid_swirl.clamp(0.0, 1.0);
    let pixel = state.pixel.clamp(0.0, 1.0);
    let curtain = state.curtain.clamp(0.0, 1.0);
    let burn = state.burn.clamp(0.0, 1.0);
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity <= 0.0
        || sweep <= 0.0
        || liquid_streaks <= 0.0
        || liquid_drops <= 0.0
        || liquid_swirl <= 0.0
        || pixel <= 0.0
        || curtain <= 0.0
        || burn <= 0.0
        || image.width() == 0
        || image.height() == 0
    {
        return;
    }

    let canvas_width = canvas.width() as i64;
    let canvas_height = canvas.height() as i64;
    let image_width = image.width() as i64;
    let image_height = image.height() as i64;
    let streaks = (liquid_streaks < 1.0)
        .then(|| LiquidStreakField::new(state, image.width(), image.height()));
    let drops =
        (liquid_drops < 1.0).then(|| LiquidDropField::new(state, image.width(), image.height()));
    let swirl =
        (liquid_swirl < 1.0).then(|| LiquidSwirlField::new(state, image.width(), image.height()));
    let pixels = (pixel < 1.0).then(|| PixelField::new(state, image.width(), image.height()));
    let burn_field =
        (burn < 1.0 - 1e-9).then(|| BurnField::new(state, image.width(), image.height()));
    let liquid_active = streaks.is_some() || drops.is_some() || swirl.is_some();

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
    let start_angle = if state.sweep_random_start {
        random_fraction(state.sweep_seed) * std::f64::consts::TAU
    } else {
        0.0
    };
    let max_radius = (image_width as f64 / 2.0).hypot(image_height as f64 / 2.0);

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

            for (column, (source_pixel, destination_pixel)) in source_pixels
                .iter()
                .zip(destination_pixels.iter_mut())
                .enumerate()
            {
                if sweep < 1.0 {
                    let dx = (source_x + column) as f64 + 0.5 - image_width as f64 / 2.0;
                    let dy = source_y as f64 + 0.5 - image_height as f64 / 2.0;
                    let absolute_angle = dx.atan2(-dy).rem_euclid(std::f64::consts::TAU);
                    let angle = (absolute_angle - start_angle).rem_euclid(std::f64::consts::TAU);
                    let segment_position = angle / std::f64::consts::TAU * sweep_segments;
                    let segment_fraction = segment_position.fract();
                    let sector = (absolute_angle / std::f64::consts::TAU * sweep_segments) as u64;
                    let factor = if state.sweep_random_radius {
                        0.5 + 0.5 * random_fraction(state.sweep_seed.wrapping_add(sector))
                    } else if state.sweep_vary_pace {
                        0.75 + 0.25
                            * random_fraction(
                                state.sweep_seed.wrapping_add(segment_position as u64),
                            )
                    } else {
                        1.0
                    };
                    if if state.sweep_sideways {
                        let band = (dx.hypot(dy) / max_radius * sweep_segments) as u64;
                        let rate = 0.6 + 0.4 * random_fraction(state.sweep_seed.wrapping_add(band));
                        angle > (sweep / rate).min(1.0) * std::f64::consts::TAU
                    } else {
                        angle > sweep * std::f64::consts::TAU
                    } {
                        continue;
                    }
                    if state.sweep_exit
                        && segment_fraction.min(1.0 - segment_fraction) < 0.1 * (1.0 - sweep)
                    {
                        continue;
                    }
                    if (state.sweep_random_radius || state.sweep_vary_pace)
                        && dx.hypot(dy) > max_radius * (sweep / factor).min(1.0)
                    {
                        continue;
                    }
                }
                let mut curtain_coverage = 1.0f64;
                if curtain < 1.0 {
                    curtain_coverage = curtain_coverage_at(
                        state,
                        (source_x + column) as f64,
                        source_y as f64,
                        image_width as f64,
                        image_height as f64,
                    );
                    if curtain_coverage <= 0.0 {
                        continue;
                    }
                }
                if let Some(pixels) = &pixels {
                    if !pixels.visible((source_x + column) as u32, source_y as u32, pixel) {
                        continue;
                    }
                }
                let mut liquid_coverage = 1.0f32;
                if let Some(streaks) = &streaks {
                    let arrival = streaks.arrival((source_x + column) as f64, source_y as f64);
                    liquid_coverage *= liquid_mask(liquid_streaks, arrival);
                    if liquid_coverage <= 0.0 {
                        continue;
                    }
                }
                if let Some(drops) = &drops {
                    let arrival = drops.arrival((source_x + column) as f64, source_y as f64);
                    liquid_coverage *= liquid_mask(liquid_drops, arrival);
                    if liquid_coverage <= 0.0 {
                        continue;
                    }
                }
                if let Some(swirl) = &swirl {
                    let arrival = swirl.arrival((source_x + column) as f64, source_y as f64);
                    liquid_coverage *= liquid_mask(liquid_swirl, arrival);
                    if liquid_coverage <= 0.0 {
                        continue;
                    }
                }
                let burn_sample = burn_field
                    .as_ref()
                    .map(|field| field.sample((source_x + column) as u32, source_y as u32));
                if matches!(burn_sample, Some(BurnSample::Hidden)) {
                    continue;
                }
                let mut shaded_pixel = *source_pixel;
                if liquid_active {
                    let rim = (liquid_coverage * (1.0 - liquid_coverage) * 4.0).min(1.0) * 0.25;
                    if rim > 0.0 {
                        for value in &mut shaded_pixel[..3] {
                            let current = *value as f32;
                            *value = (current + (255.0 - current) * rim)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                        }
                    }
                }
                let mut burn_coverage = 1.0f32;
                if let Some(sample) = burn_sample {
                    match sample {
                        BurnSample::Hidden => continue,
                        BurnSample::Overlay { alpha, color } => {
                            shaded_pixel[..3].copy_from_slice(&color);
                            burn_coverage = alpha;
                        }
                        BurnSample::Visible { char, glow, color } => {
                            if char > 0.0 {
                                const CHAR_COLOUR: [f32; 3] = [14.0, 9.0, 6.0];
                                let amount = (char * 0.94).clamp(0.0, 1.0);
                                for channel in 0..3 {
                                    let current = shaded_pixel[channel] as f32;
                                    let value = current + (CHAR_COLOUR[channel] - current) * amount;
                                    shaded_pixel[channel] = value.round().clamp(0.0, 255.0) as u8;
                                }
                            }
                            if glow > 0.0 {
                                let amount = glow.clamp(0.0, 1.0);
                                for channel in 0..3 {
                                    let current = shaded_pixel[channel] as f32;
                                    let value =
                                        current + (color[channel] as f32 - current) * amount;
                                    shaded_pixel[channel] = value.round().clamp(0.0, 255.0) as u8;
                                }
                            }
                        }
                    }
                }
                let source_alpha = shaded_pixel[3] as f32 / 255.0
                    * opacity
                    * liquid_coverage
                    * curtain_coverage as f32
                    * burn_coverage;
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
                        let value = shaded_pixel[channel] as f32 * source_alpha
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
                    let value = (shaded_pixel[channel] as f32 * source_alpha
                        + destination_pixel[channel] as f32 * destination_alpha * inverse)
                        / output_alpha;
                    destination_pixel[channel] = value.round().clamp(0.0, 255.0) as u8;
                }
                destination_pixel[3] = (output_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        });
}

/// Coverage of a pixel by the soft-edged curtain mask.
///
/// The curtain edge travels across the image in the configured direction,
/// starting at one side (`direction`) and moving away from it. `entry` reveals
/// the animated image behind the edge; `exit` hides it behind the same moving
/// edge, revealing the backdrop instead.
fn curtain_coverage_at(state: &AnimationState, x: f64, y: f64, width: f64, height: f64) -> f64 {
    let visible = state.curtain.clamp(0.0, 1.0);
    let softness = state.curtain_softness.clamp(0.0, 0.5);
    let horizontal = matches!(state.curtain_direction, Direction::Left | Direction::Right);
    let (coordinate, length) = if horizontal { (x, width) } else { (y, height) };
    if length <= 0.0 {
        return 0.0;
    }
    let position = coordinate / length;
    let low_side_visible =
        matches!(state.curtain_direction, Direction::Left | Direction::Up) != state.curtain_exit;
    let span = 1.0 + 2.0 * softness;
    let boundary = if low_side_visible {
        -softness + visible * span
    } else {
        1.0 + softness - visible * span
    };
    let half = softness / 2.0;
    if low_side_visible {
        1.0 - smoothstep(boundary - half, boundary + half, position)
    } else {
        smoothstep(boundary - half, boundary + half, position)
    }
}

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    if edge1 <= edge0 {
        return if x < edge1 { 0.0 } else { 1.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// One pixel's burn-mask decision.
enum BurnSample {
    /// The pixel is fully consumed and away from the fire front.
    Hidden,
    /// The pixel belongs to the visible image, optionally charred and/or
    /// warmed by the ember line.
    Visible {
        char: f32,
        glow: f32,
        color: [u8; 3],
    },
    /// The pixel is behind the front, so the image is gone; only a fading
    /// ember/glow halo is drawn over the backdrop.
    Overlay { alpha: f32, color: [u8; 3] },
}

/// Geometry and procedural detail for the `burn` transition.
///
/// A ragged, swaying front travels across the image in the configured
/// direction. Pixels behind it are consumed so the next image (or the
/// background on entry) shows through. Just ahead of the front a dark band of
/// charred paper fades back into the intact image, with a glowing, flickering
/// ember line riding the boundary.
struct BurnField {
    width: f64,
    height: f64,
    direction: Direction,
    exit: bool,
    progress: f64,
    raggedness: f64,
    char_width: f64,
    ember_width: f64,
    glow: f64,
    fire_color: [f32; 3],
    seed: u64,
}

impl BurnField {
    fn new(state: &AnimationState, image_width: u32, image_height: u32) -> Self {
        let visible = state.burn.clamp(0.0, 1.0);
        Self {
            width: f64::from(image_width.max(1)),
            height: f64::from(image_height.max(1)),
            direction: state.burn_direction,
            exit: state.burn_exit,
            // The fire always sweeps from one edge to the other. Entry
            // reveals behind the front while exit consumes behind it.
            progress: if state.burn_exit {
                1.0 - visible
            } else {
                visible
            },
            raggedness: state.burn_raggedness.clamp(0.0, 0.35),
            char_width: state.burn_char.clamp(0.0, 0.5),
            ember_width: state.burn_embers.clamp(0.005, 0.15),
            glow: state.burn_glow.clamp(0.0, 2.0),
            fire_color: [
                f32::from(state.burn_fire_color.0[0]),
                f32::from(state.burn_fire_color.0[1]),
                f32::from(state.burn_fire_color.0[2]),
            ],
            seed: state.burn_seed,
        }
    }

    /// Convert image pixel coordinates into `along` (progress from the fire's
    /// starting edge to its destination) and `across` (orthogonal coordinate),
    /// both in `0..=1`.
    fn axes(&self, x: u32, y: u32) -> (f64, f64) {
        let u = (f64::from(x) + 0.5) / self.width;
        let v = (f64::from(y) + 0.5) / self.height;
        match self.direction {
            Direction::Right => (u, v),
            Direction::Left => (1.0 - u, v),
            Direction::Down => (v, u),
            Direction::Up => (1.0 - v, u),
        }
    }

    /// Position of the ragged fire front for a given `across` coordinate.
    fn front(&self, across: f64) -> f64 {
        let tau = std::f64::consts::TAU;
        let phase = random_fraction(self.seed ^ 0x517c_c1b7_2722_0a95) * tau;
        let travel = self.progress;
        let n1 = (tau * 1.7 * across + phase + travel * 9.0).sin();
        let n2 = (tau * 3.9 * across - phase * 0.7 + travel * 15.0 + 1.1).sin();
        let n3 = (tau * 8.3 * across + phase * 1.3 - travel * 21.0 + 2.2).sin();
        let n4 = (tau * 15.7 * across + phase * 0.4 + travel * 27.0 + 0.7).sin();
        let wave = 0.44 * n1 + 0.28 * n2 + 0.17 * n3 + 0.11 * n4;
        // Lean the positive tongues into sharper flame-like peaks.
        let tongue = if wave >= 0.0 { wave.powf(1.35) } else { wave };
        let margin = self.raggedness + 0.03;
        -margin + travel * (1.0 + 2.0 * margin) + self.raggedness * tongue
    }

    fn ember_colour(&self, core: f64, spark: f64) -> [u8; 3] {
        let heat = (core * (0.7 + 0.3 * spark)).clamp(0.0, 1.0) as f32;
        let extra = (self.glow - 1.0).max(0.0) as f32;
        // Cooler outer embers stay close to the chosen fire colour at reduced
        // brightness, while the hot core and brighter glow settings lift it
        // toward white. Black stays black because the lift scales with the
        // colour's own brightness.
        let brightness = self.fire_color.iter().copied().fold(0.0f32, f32::max) / 255.0;
        let shade = 0.82 + 0.12 * spark as f32;
        let white_mix = (0.45 * brightness + 0.10 * extra).clamp(0.0, 1.0);
        let mut colour = [0u8; 3];
        for (channel, base) in self.fire_color.into_iter().enumerate() {
            let outer = base * shade;
            let hot = base + (255.0 - base) * white_mix;
            colour[channel] = (outer + (hot - outer) * heat).round().clamp(0.0, 255.0) as u8;
        }
        colour
    }

    fn sample(&self, x: u32, y: u32) -> BurnSample {
        let (along, across) = self.axes(x, y);
        let front = self.front(across);
        let distance = along - front;
        // Positive when the pixel is inside the part of the image that is
        // supposed to be visible.
        let visible_distance = if self.exit { distance } else { -distance };
        if visible_distance < -self.ember_width * 4.5 {
            return BurnSample::Hidden;
        }

        let spark = 0.35
            + 0.65
                * burn_value_noise(
                    self.seed ^ 0x243f_6a88_85a3_08d3,
                    across * 28.0 + self.progress * 9.0,
                );
        let core = (-(visible_distance / self.ember_width).powi(2)).exp();
        let halo = (-(visible_distance / (self.ember_width * 2.0)).powi(2)).exp();
        let colour = self.ember_colour(core * spark, spark);

        if visible_distance < 0.0 {
            let alpha = ((core * (0.55 + 0.45 * spark) + halo * 0.18) * self.glow).clamp(0.0, 1.0);
            if alpha <= 0.004 {
                BurnSample::Hidden
            } else {
                BurnSample::Overlay {
                    alpha: alpha as f32,
                    color: colour,
                }
            }
        } else {
            let char_noise = burn_value_noise(
                self.seed ^ 0xbf58_476d_1ce4_e5b9,
                across * 17.0 + self.progress * 4.0,
            );
            let effective_char = self.char_width * (0.8 + 0.35 * char_noise);
            let char = if effective_char > 1e-6 {
                1.0 - smoothstep(0.35, 1.0, visible_distance / effective_char)
            } else {
                0.0
            };
            let glow = ((core * (0.55 + 0.45 * spark) + halo * 0.08) * self.glow).clamp(0.0, 1.0);
            BurnSample::Visible {
                char: char as f32,
                glow: glow as f32,
                color: colour,
            }
        }
    }
}

fn burn_value_noise(seed: u64, position: f64) -> f64 {
    let cell = position.floor();
    let fraction = position - cell;
    let cell_index = cell as i64 as u64;
    let left = random_fraction(seed.wrapping_add(cell_index.wrapping_mul(0x9e37_79b9_7f4a_7c15)));
    let right = random_fraction(
        seed.wrapping_add(
            cell_index
                .wrapping_add(1)
                .wrapping_mul(0x9e37_79b9_7f4a_7c15),
        ),
    );
    let smooth = fraction * fraction * (3.0 - 2.0 * fraction);
    left + (right - left) * smooth
}

/// Geometry for the parallel streams of the `liquid-streaks` transition.
struct LiquidStreakField {
    direction_x: f64,
    direction_y: f64,
    width: f64,
    height: f64,
    half_along: f64,
    half_across: f64,
    count: f64,
    seed: u64,
}

impl LiquidStreakField {
    fn new(state: &AnimationState, image_width: u32, image_height: u32) -> Self {
        let angle = f64::from(state.streak_angle).to_radians();
        let direction_x = angle.cos();
        let direction_y = angle.sin();
        let width = f64::from(image_width);
        let height = f64::from(image_height);
        Self {
            direction_x,
            direction_y,
            width,
            height,
            half_along: (direction_x.abs() * width + direction_y.abs() * height) / 2.0,
            half_across: (direction_y.abs() * width + direction_x.abs() * height) / 2.0,
            count: f64::from(state.streak_count.max(1)),
            seed: state.streak_seed,
        }
    }

    /// Arrival threshold in `0..=1` for a source pixel: the pixel is revealed
    /// once the transition progress passes this value.
    fn arrival(&self, x: f64, y: f64) -> f64 {
        let centered_x = x + 0.5 - self.width / 2.0;
        let centered_y = y + 0.5 - self.height / 2.0;
        let along = centered_x * self.direction_x + centered_y * self.direction_y;
        let across = -centered_x * self.direction_y + centered_y * self.direction_x;
        let u = ((along / self.half_along) + 1.0) * 0.5;
        let v = (((across / self.half_across) + 1.0) * 0.5).clamp(0.0, 1.0);

        let band_position = v * self.count;
        let band = (band_position.floor() as i64).clamp(0, self.count as i64 - 1) as u64;
        let within = band_position - band_position.floor();
        let seed = self
            .seed
            .wrapping_add(band.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let speed = 0.75 + 0.5 * random_fraction(seed);
        let delay = 0.32 * random_fraction(seed ^ 0x243f_6a88_85a3_08d3);
        let phase = random_fraction(seed ^ 0x1319_8a2e_0370_7344);
        let cross = within * 2.0 - 1.0;
        // The middle of each stream advances as a rounded tongue.
        let tongue_delay = 0.14 * cross * cross;
        let pulse =
            0.05 * ((u * std::f64::consts::TAU * 2.0 + phase * std::f64::consts::TAU).sin());
        ((u * speed + delay + tongue_delay + pulse) / 1.8).clamp(0.0, 1.0)
    }
}

struct LiquidDrop {
    x: f64,
    y: f64,
    spawn: f64,
    reach: f64,
}

/// Jittered grid of droplets for the `liquid-drops` transition. Distances are
/// measured in units of the image's shorter side so droplets stay round.
struct LiquidDropField {
    cols: usize,
    rows: usize,
    cell_width: f64,
    cell_height: f64,
    short_side: f64,
    fallback_phase: f64,
    drops: Vec<LiquidDrop>,
}

impl LiquidDropField {
    fn new(state: &AnimationState, image_width: u32, image_height: u32) -> Self {
        let short_side = f64::from(image_width.min(image_height)).max(1.0);
        let aspect_width = f64::from(image_width) / short_side;
        let aspect_height = f64::from(image_height) / short_side;
        let target = state.drop_count.max(1) as usize;
        let cols = ((target as f64 * aspect_width / aspect_height)
            .sqrt()
            .round() as usize)
            .clamp(1, target);
        let rows = (target.div_ceil(cols)).max(1);
        let cell_width = aspect_width / cols as f64;
        let cell_height = aspect_height / rows as f64;
        let diagonal = aspect_width.hypot(aspect_height);
        let base_reach = f64::from(state.drop_size) * diagonal;
        let mut drops = Vec::with_capacity(cols * rows);

        for row in 0..rows {
            for column in 0..cols {
                let seed = state.drop_seed.wrapping_add((row * cols + column) as u64);
                let jitter_x = random_fraction(seed);
                let jitter_y = random_fraction(seed ^ 0x9e37_79b9_7f4a_7c15);
                let spawn = 0.35 * random_fraction(seed ^ 0x5eed_5eed_5eed_5eed);
                let reach_scale = 0.7 + 0.6 * random_fraction(seed ^ 0xa5a5_5a5a_c3c3_3c3c);
                drops.push(LiquidDrop {
                    x: (column as f64 + 0.15 + 0.7 * jitter_x) * cell_width,
                    y: (row as f64 + 0.15 + 0.7 * jitter_y) * cell_height,
                    spawn,
                    reach: (base_reach * reach_scale).max(1e-6),
                });
            }
        }
        Self {
            cols,
            rows,
            cell_width,
            cell_height,
            short_side,
            fallback_phase: random_fraction(state.drop_seed ^ 0x517c_c1b7_2722_0a95)
                * std::f64::consts::TAU,
            drops,
        }
    }

    /// Arrival threshold in `0..=1` for a source pixel.
    fn arrival(&self, x: f64, y: f64) -> f64 {
        let px = (x + 0.5) / self.short_side;
        let py = (y + 0.5) / self.short_side;
        let column = ((px / self.cell_width).floor() as isize).clamp(0, self.cols as isize - 1);
        let row = ((py / self.cell_height).floor() as isize).clamp(0, self.rows as isize - 1);

        let mut best_distance = f64::INFINITY;
        let mut best = &self.drops[0];
        for neighbor_row in (row - 1).max(0)..=(row + 1).min(self.rows as isize - 1) {
            for neighbor_column in (column - 1).max(0)..=(column + 1).min(self.cols as isize - 1) {
                let drop =
                    &self.drops[neighbor_row as usize * self.cols + neighbor_column as usize];
                let dx = px - drop.x;
                let dy = py - drop.y;
                let distance = dx * dx + dy * dy;
                if distance < best_distance {
                    best_distance = distance;
                    best = drop;
                }
            }
        }
        let drop_arrival = best.spawn + (1.0 - best.spawn) * (best_distance.sqrt() / best.reach);
        // A gentle rising liquid wash catches any gaps left by very small
        // droplets near the end of the transition.
        let wave = 0.5 + 0.5 * (px * 1.9 + py * 1.3 + self.fallback_phase).sin();
        drop_arrival.min(0.74 + 0.24 * wave)
    }
}

/// Seeded parameters for one spiralling liquid arm.
struct SwirlArm {
    speed: f64,
    delay: f64,
    phase: f64,
}

/// Geometry for the `liquid-swirl` transition: seeded liquid arms spiral out
/// from the image centre while a moving threshold reveals them.
struct LiquidSwirlField {
    width: f64,
    height: f64,
    max_radius: f64,
    count: usize,
    twist: f64,
    wave_phase: f64,
    arms: Vec<SwirlArm>,
}

impl LiquidSwirlField {
    fn new(state: &AnimationState, image_width: u32, image_height: u32) -> Self {
        let width = f64::from(image_width);
        let height = f64::from(image_height);
        let max_radius = (width / 2.0).hypot(height / 2.0).max(1e-6);
        let count = state.swirl_count.max(1) as usize;
        let twist = f64::from(state.swirl_twist);
        let wave_phase =
            random_fraction(state.swirl_seed ^ 0x517c_c1b7_2722_0a95) * std::f64::consts::TAU;
        let arms = (0..count)
            .map(|arm| {
                let seed = state
                    .swirl_seed
                    .wrapping_add((arm as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
                SwirlArm {
                    speed: 0.75 + 0.5 * random_fraction(seed),
                    delay: 0.3 * random_fraction(seed ^ 0x243f_6a88_85a3_08d3),
                    phase: random_fraction(seed ^ 0x1319_8a2e_0370_7344) * std::f64::consts::TAU,
                }
            })
            .collect();
        Self {
            width,
            height,
            max_radius,
            count,
            twist,
            wave_phase,
            arms,
        }
    }

    /// Arrival threshold in `0..=1` for a source pixel: the pixel is revealed
    /// once the transition progress passes this value.
    fn arrival(&self, x: f64, y: f64) -> f64 {
        let dx = x + 0.5 - self.width / 2.0;
        let dy = y + 0.5 - self.height / 2.0;
        let radius = (dx.hypot(dy) / self.max_radius).min(1.0);
        let angle = dy.atan2(dx).rem_euclid(std::f64::consts::TAU);
        let wave = 0.08 * (radius * std::f64::consts::TAU * 2.5 + self.wave_phase).sin();
        let spiral = angle + self.twist * std::f64::consts::TAU * radius + wave;
        let band_position = spiral / std::f64::consts::TAU * self.count as f64;
        let floor = band_position.floor();
        let arm_index = (floor.rem_euclid(self.count as f64) as usize).min(self.count - 1);
        let within = band_position - floor;
        let cross = within * 2.0 - 1.0;
        // The centre of each liquid arm leads its edges, giving rounded tongues.
        let tongue_delay = 0.14 * cross * cross;
        let arm = &self.arms[arm_index];
        let pulse = 0.05 * (radius * std::f64::consts::TAU * 2.0 + arm.phase).sin();
        // Fade arm-specific variation into the centre so every arm emerges
        // together from one point before separating along its own spiral.
        let spread = smoothstep(0.0, 0.18, radius);
        ((radius * arm.speed + (arm.delay + tongue_delay + pulse) * spread) / 1.8).clamp(0.0, 1.0)
    }
}

/// Grid of rectangular pixel blocks for the `pixel` transition. Each block is
/// revealed as a whole at a deterministic scattered threshold.
struct PixelField {
    tile_width: u32,
    tile_height: u32,
    columns: u32,
    rows: u32,
}

impl PixelField {
    fn new(state: &AnimationState, image_width: u32, image_height: u32) -> Self {
        let tile_width = state.pixel_width.max(1);
        let tile_height = state.pixel_height.max(1);
        Self {
            tile_width,
            tile_height,
            columns: image_width.div_ceil(tile_width).max(1),
            rows: image_height.div_ceil(tile_height).max(1),
        }
    }

    fn visible(&self, x: u32, y: u32, progress: f64) -> bool {
        if progress >= 1.0 {
            return true;
        }
        if progress <= 0.0 {
            return false;
        }
        let column = (x / self.tile_width).min(self.columns - 1);
        let row = (y / self.tile_height).min(self.rows - 1);
        let seed = ((u64::from(row) << 32) | u64::from(column)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        progress >= random_fraction(seed ^ 0x7f4a_7c15_9e37_79b9)
    }
}

/// Soft coverage of a liquid mask at `progress` for a pixel whose arrival
/// threshold is `arrival`.
fn liquid_mask(progress: f64, arrival: f64) -> f32 {
    if progress >= 1.0 {
        return 1.0;
    }
    if progress <= 0.0 {
        return 0.0;
    }
    let edge = ((progress - arrival) / 0.03).clamp(0.0, 1.0);
    (edge * edge * (3.0 - 2.0 * edge)) as f32
}

fn random_fraction(seed: u64) -> f64 {
    let mut value = seed.wrapping_add(0x9e3779b97f4a7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((value ^ (value >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// Render a plan without writing a video. Useful for previewing a single frame
/// through the library API.
pub fn render_preview_frame(
    config: &ResolvedConfig,
    image_index: usize,
    t: f64,
) -> Result<RgbaImage> {
    let mut cache = Vec::new();
    let watermark = config.watermark.as_ref().map(Watermark::load).transpose()?;
    let text_animation = config
        .text_animation
        .as_ref()
        .map(TextAnimation::load)
        .transpose()?;
    render_preview_frame_cached(
        config,
        image_index,
        t,
        &mut cache,
        watermark.as_ref(),
        text_animation.as_ref(),
    )
}

/// Render a static frame of one image with its configured fit, effects,
/// background and watermark but without entry/exit animation or motion.
///
/// The web interface uses this for the clickable watermark preview so
/// placements on the preview map directly to output-canvas coordinates.
pub fn render_static_preview_frame(
    config: &ResolvedConfig,
    image_index: usize,
) -> Result<RgbaImage> {
    let image = config
        .images
        .get(image_index)
        .with_context(|| format!("image index {image_index} is out of range"))?;
    let watermark = config.watermark.as_ref().map(Watermark::load).transpose()?;
    let text_animation = config
        .text_animation
        .as_ref()
        .map(TextAnimation::load)
        .transpose()?;
    let prepared = prepare_image(image, &config.output, &config.global_effects)?;
    let mut canvas = RgbaImage::from_pixel(
        config.output.width,
        config.output.height,
        config.output.background,
    );
    render_frame_with_motion(
        &mut canvas,
        &prepared,
        &AnimationState::default(),
        &config.output,
        None,
        None,
    );
    if let Some(watermark) = watermark {
        watermark.draw(&mut canvas);
    }
    if let Some(text_animation) = text_animation {
        text_animation.draw(&mut canvas, 0.0);
    }
    Ok(canvas)
}

/// Render several preview frames of one image, reusing its decoded and prepared
/// image across the sequence.
pub fn render_preview_frames(
    config: &ResolvedConfig,
    image_index: usize,
    times: &[f64],
) -> Result<Vec<RgbaImage>> {
    let watermark = config.watermark.as_ref().map(Watermark::load).transpose()?;
    let text_animation = config
        .text_animation
        .as_ref()
        .map(TextAnimation::load)
        .transpose()?;
    let mut cache = Vec::new();
    let mut frames = Vec::with_capacity(times.len());
    for &t in times {
        frames.push(render_preview_frame_cached(
            config,
            image_index,
            t,
            &mut cache,
            watermark.as_ref(),
            text_animation.as_ref(),
        )?);
    }
    Ok(frames)
}

fn render_preview_frame_cached(
    config: &ResolvedConfig,
    image_index: usize,
    t: f64,
    cache: &mut Vec<(usize, PreparedImage)>,
    watermark: Option<&Watermark>,
    text_animation: Option<&TextAnimation>,
) -> Result<RgbaImage> {
    let image = config
        .images
        .get(image_index)
        .with_context(|| format!("image index {image_index} is out of range"))?;
    let t = t.clamp(0.0, image.duration);
    let next = (image_index + 1 < config.images.len())
        .then_some(image_index + 1)
        .filter(|_| shows_exit_backdrop(image, t, image.duration));
    let (prepared, backdrop) = prepared_pair(config, cache, image_index, next)?;
    let state = image.animation_state(t);
    let mut canvas = RgbaImage::from_pixel(
        config.output.width,
        config.output.height,
        config.output.background,
    );
    render_frame_with_motion(
        &mut canvas,
        &prepared.foreground,
        &state,
        &config.output,
        backdrop.map(|prepared| &prepared.backdrop),
        motion_for_frame(image, t, image.duration),
    );
    if let Some(watermark) = watermark {
        watermark.draw(&mut canvas);
    }
    if let Some(text_animation) = text_animation {
        text_animation.draw(&mut canvas, t);
    }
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
    fn stable_rotation_keeps_small_angles_aligned() {
        let source = RgbaImage::from_fn(80, 60, |x, y| {
            Rgba([
                (x * 3 % 256) as u8,
                (y * 4 % 256) as u8,
                ((x * 2 + y * 3) % 256) as u8,
                255,
            ])
        });
        let border = Border::Constant(Rgba([0, 0, 0, 0]));

        let identity = rotate_about_center_stable(&source, 0.0, Interpolation::Bilinear, border);
        assert_eq!(identity, source);

        for angle in [1e-7_f32, 0.001_f32.to_radians(), 0.005_f32.to_radians()] {
            let rotated =
                rotate_about_center_stable(&source, angle, Interpolation::Bilinear, border);
            let (width, height) = rotated.dimensions();
            assert_eq!((width - source.width()) % 2, 0);
            assert_eq!((height - source.height()) % 2, 0);
            let (shift_x, shift_y) = ((width - source.width()) / 2, (height - source.height()) / 2);
            let mut difference = 0u64;
            for y in 0..source.height() {
                for x in 0..source.width() {
                    let original = source.get_pixel(x, y).0;
                    let shifted = rotated.get_pixel(x + shift_x, y + shift_y).0;
                    for channel in 0..3 {
                        difference += u64::from(original[channel].abs_diff(shifted[channel]));
                    }
                }
            }
            // Bilinear interpolation truncates to integer channels, so a tiny
            // rotation may move values by one level, but must not shift the
            // image by the half-pixel caused by an odd bounding box.
            assert!(
                difference <= u64::from(source.width() * source.height() * 3),
                "angle {angle}: difference {difference}"
            );
        }
    }

    #[test]
    fn sweep_wedges_have_different_outward_growth_rates() {
        let background = Rgba([0, 0, 0, 0]);
        let source = image(201, 201, Rgba([255, 255, 255, 255]));
        let mut canvas = image(201, 201, background);
        let state = AnimationState {
            circular_sweep: 0.4,
            sweep_seed: 3,
            sweep_vary_pace: true,
            ..AnimationState::default()
        };
        composite(&mut canvas, &source, 0, 0, 1.0, &state);
        let visible = |angle: f64, radius: f64| {
            let x = (100.0 + radius * angle.sin()).round() as u32;
            let y = (100.0 - radius * angle.cos()).round() as u32;
            *canvas.get_pixel(x, y) != background
        };
        assert!((0..90).any(|radius| {
            let r = f64::from(radius);
            let samples: Vec<_> = (0..3)
                .map(|wedge| visible((f64::from(wedge) + 0.5) * std::f64::consts::TAU / 8.0, r))
                .collect();
            samples.contains(&true) && samples.contains(&false)
        }));
    }

    #[test]
    fn varied_wedge_pacing_is_seeded_and_monotonic_for_entries_and_exits() {
        let background = Rgba([0, 0, 0, 0]);
        let source = image(81, 81, Rgba([255, 255, 255, 255]));
        let render = |progress, seed, exit, sideways| {
            let mut canvas = image(81, 81, background);
            let state = AnimationState {
                circular_sweep: progress,
                sweep_vary_pace: true,
                sweep_random_start: true,
                sweep_sideways: sideways,
                sweep_exit: exit,
                sweep_seed: seed,
                ..AnimationState::default()
            };
            composite(&mut canvas, &source, 0, 0, 1.0, &state);
            canvas
        };
        for exit in [false, true] {
            for sideways in [false, true] {
                assert_eq!(render(0.0, 3, exit, sideways), image(81, 81, background));
                assert_eq!(render(1.0, 3, exit, sideways), source);
                assert_eq!(
                    render(0.5, 3, exit, sideways),
                    render(0.5, 3, exit, sideways)
                );
                assert_ne!(
                    render(0.5, 3, exit, sideways),
                    render(0.5, 4, exit, sideways)
                );
                let mut previous = render(0.0, 3, exit, sideways);
                for step in 1..=20 {
                    let next = render(f64::from(step) / 20.0, 3, exit, sideways);
                    assert!(previous
                        .pixels()
                        .zip(next.pixels())
                        .all(|(a, b)| *a == background || a == b));
                    previous = next;
                }
            }
        }
    }

    #[test]
    fn sideways_sweep_starts_at_one_line_and_has_a_jagged_front() {
        let background = Rgba([0, 0, 0, 0]);
        let source = image(101, 101, Rgba([255, 255, 255, 255]));
        let mut canvas = image(101, 101, background);
        let state = AnimationState {
            circular_sweep: 0.1,
            sweep_sideways: true,
            ..AnimationState::default()
        };
        composite(&mut canvas, &source, 0, 0, 1.0, &state);
        for radius in [20.0, 35.0, 45.0] {
            for (angle, visible) in [(0.1_f64, true), (3.0_f64, false)] {
                let x = (50.0 + radius * angle.sin()).round() as u32;
                let y = (50.0 - radius * angle.cos()).round() as u32;
                assert_eq!(*canvas.get_pixel(x, y) != background, visible);
            }
        }
        stateful_jagged_front(&source, background);
    }

    fn stateful_jagged_front(source: &RgbaImage, background: Rgba<u8>) {
        let mut canvas = image(101, 101, background);
        let state = AnimationState {
            circular_sweep: 0.3,
            sweep_sideways: true,
            sweep_seed: 3,
            ..AnimationState::default()
        };
        composite(&mut canvas, source, 0, 0, 1.0, &state);
        assert!((0..360).any(|degree| {
            let angle = f64::from(degree).to_radians();
            let pixel = |radius: f64| {
                let x = (50.0 + radius * angle.sin()).round() as u32;
                let y = (50.0 - radius * angle.cos()).round() as u32;
                *canvas.get_pixel(x, y) != background
            };
            pixel(20.0) != pixel(45.0)
        }));
    }

    #[test]
    fn sideways_sweep_is_seeded_monotonic_and_keeps_exit_gaps() {
        let background = Rgba([0, 0, 0, 0]);
        let source = image(101, 101, Rgba([255, 255, 255, 255]));
        let render = |progress, seed, random_start, random_radius, exit| {
            let mut canvas = image(101, 101, background);
            let state = AnimationState {
                circular_sweep: progress,
                sweep_sideways: true,
                sweep_random_start: random_start,
                sweep_random_radius: random_radius,
                sweep_seed: seed,
                sweep_exit: exit,
                ..AnimationState::default()
            };
            composite(&mut canvas, &source, 0, 0, 1.0, &state);
            canvas
        };
        for start in [false, true] {
            for radius in [false, true] {
                for exit in [false, true] {
                    assert_eq!(
                        render(0.0, 3, start, radius, exit),
                        image(101, 101, background)
                    );
                    assert_eq!(render(1.0, 3, start, radius, exit), source);
                    let mut previous = render(0.0, 3, start, radius, exit);
                    for step in 1..=20 {
                        let next = render(step as f64 / 20.0, 3, start, radius, exit);
                        assert!(previous
                            .pixels()
                            .zip(next.pixels())
                            .all(|(a, b)| *a == background || a == b));
                        previous = next;
                    }
                }
                if start || radius {
                    assert_eq!(
                        render(0.4, 3, start, radius, false),
                        render(0.4, 3, start, radius, false)
                    );
                    assert_ne!(
                        render(0.4, 3, start, radius, false),
                        render(0.4, 4, start, radius, false)
                    );
                }
            }
        }
        assert_ne!(
            render(0.35, 3, false, false, false),
            render(0.35, 3, false, true, false)
        );
        assert_ne!(
            render(0.35, 3, false, false, false),
            render(0.35, 4, false, false, false)
        );
        let entry = render(0.9, 3, false, false, false);
        let exit = render(0.9, 3, false, false, true);
        assert_ne!(entry, exit);
        assert_eq!(*entry.get_pixel(50, 5), *source.get_pixel(50, 5));
        assert_eq!(*exit.get_pixel(50, 5), background);
    }

    #[test]
    fn circular_sweep_is_clockwise_and_reaches_rectangular_corners() {
        let background = Rgba([0, 0, 0, 0]);
        let foreground = Rgba([200, 30, 10, 255]);
        let source = image(9, 5, foreground);
        for (sweep, visible) in [
            (0.0, [false, false, false, false]),
            (0.25, [true, false, false, false]),
            (0.5, [true, true, false, false]),
            (0.75, [true, true, true, false]),
            (1.0, [true, true, true, true]),
        ] {
            let mut canvas = image(9, 5, background);
            let state = AnimationState {
                circular_sweep: sweep,
                ..AnimationState::default()
            };
            composite(&mut canvas, &source, 0, 0, 1.0, &state);
            for ((x, y), visible) in [(8, 0), (8, 4), (0, 4), (0, 0)].into_iter().zip(visible) {
                assert_eq!(
                    *canvas.get_pixel(x, y),
                    if visible { foreground } else { background }
                );
            }
        }
    }

    #[test]
    fn circular_sweep_preserves_alpha_clipping_and_transforms_deterministically() {
        let output = ResolvedOutput {
            path: "out.mp4".into(),
            width: 11,
            height: 9,
            fps: 30,
            background: Rgba([20, 40, 60, 100]),
        };
        let base = image(8, 6, Rgba([200, 100, 50, 128]));
        let mut state = AnimationState {
            opacity: 0.6,
            scale: 1.3,
            rotation_deg: 23.0,
            offset_x: 0.25,
            circular_sweep: 0.5,
            ..AnimationState::default()
        };
        let mut partial = image(11, 9, output.background);
        render_frame(&mut partial, &base, &state, &output);
        let mut repeat = partial.clone();
        render_frame(&mut repeat, &base, &state, &output);
        assert_eq!(partial, repeat);
        state.circular_sweep = 1.0;
        let mut full = partial.clone();
        render_frame(&mut full, &base, &state, &output);
        assert!(partial.pixels().any(|p| *p != output.background));
        assert!(partial.pixels().zip(full.pixels()).any(|(p, f)| p != f));
        for (p, f) in partial.pixels().zip(full.pixels()) {
            assert!(*p == output.background || p == f);
        }
    }

    #[test]
    fn random_sweep_is_seeded_monotonic_and_reaches_endpoints() {
        let background = Rgba([0, 0, 0, 0]);
        let source = image(81, 57, Rgba([255, 255, 255, 255]));
        let render = |progress, seed, start, radius| {
            let mut canvas = image(81, 57, background);
            let state = AnimationState {
                circular_sweep: progress,
                sweep_random_start: start,
                sweep_random_radius: radius,
                sweep_seed: seed,
                ..AnimationState::default()
            };
            composite(&mut canvas, &source, 0, 0, 1.0, &state);
            canvas
        };
        for (start, radius) in [(true, false), (false, true), (true, true)] {
            assert_eq!(render(0.0, 3, start, radius), image(81, 57, background));
            assert_eq!(render(1.0, 3, start, radius), source);
            assert_eq!(
                render(0.45, 3, start, radius),
                render(0.45, 3, start, radius)
            );
            assert_ne!(
                render(0.45, 3, start, radius),
                render(0.45, 4, start, radius)
            );
            let mut previous = render(0.0, 3, start, radius);
            for step in 1..=20 {
                let next = render(step as f64 / 20.0, 3, start, radius);
                assert!(previous
                    .pixels()
                    .zip(next.pixels())
                    .all(|(a, b)| *a == background || a == b));
                previous = next;
            }
        }
    }

    #[test]
    fn separated_exit_is_monotonic_with_random_variations() {
        let source = image(81, 57, Rgba([255, 255, 255, 255]));
        let background = Rgba([0, 0, 0, 0]);
        for random_radius in [false, true] {
            let mut previous = source.clone();
            for step in 0..=20 {
                let mut next = image(81, 57, background);
                let state = AnimationState {
                    circular_sweep: 1.0 - step as f64 / 20.0,
                    sweep_random_start: true,
                    sweep_random_radius: random_radius,
                    sweep_seed: 42,
                    sweep_exit: true,
                    ..AnimationState::default()
                };
                composite(&mut next, &source, 0, 0, 1.0, &state);
                assert!(previous
                    .pixels()
                    .zip(next.pixels())
                    .all(|(a, b)| *b == background || a == b));
                previous = next;
            }
            assert_eq!(previous, image(81, 57, background));
        }
    }

    #[test]
    fn liquid_streaks_reveal_monotonically_and_respect_options() {
        let background = Rgba([0, 0, 0, 255]);
        let source = image(80, 60, Rgba([255, 255, 255, 255]));
        let render = |progress, seed, angle, count| {
            let mut canvas = image(80, 60, background);
            let state = AnimationState {
                liquid_streaks: progress,
                streak_seed: seed,
                streak_angle: angle,
                streak_count: count,
                ..AnimationState::default()
            };
            composite(&mut canvas, &source, 0, 0, 1.0, &state);
            canvas
        };

        assert_eq!(render(0.0, 3, 0.0, 12), image(80, 60, background));
        assert_eq!(render(1.0, 3, 0.0, 12), source);

        let middle = render(0.4, 3, 0.0, 12);
        assert!(middle.pixels().any(|pixel| *pixel == background));
        assert!(middle.pixels().any(|pixel| pixel.0[3] == 255));
        assert_eq!(middle, render(0.4, 3, 0.0, 12));
        assert_ne!(middle, render(0.4, 4, 0.0, 12));
        assert_ne!(middle, render(0.4, 3, 30.0, 12));
        assert_ne!(middle, render(0.4, 3, 0.0, 5));

        let mut previous = render(0.0, 3, 0.0, 12);
        for step in 1..=20 {
            let next = render(step as f64 / 20.0, 3, 0.0, 12);
            assert!(previous.pixels().zip(next.pixels()).all(|(a, b)| {
                // Opaque white source on an opaque black background reveals
                // monotonically without ever becoming darker.
                a.0[0] <= b.0[0] && a.0[1] <= b.0[1] && a.0[2] <= b.0[2]
            }));
            previous = next;
        }
    }

    #[test]
    fn liquid_drops_reveal_monotonically_and_respect_options() {
        let background = Rgba([0, 0, 0, 0]);
        let source = image(80, 60, Rgba([255, 255, 255, 255]));
        let render = |progress, seed, size, count| {
            let mut canvas = image(80, 60, background);
            let state = AnimationState {
                liquid_drops: progress,
                drop_seed: seed,
                drop_size: size,
                drop_count: count,
                ..AnimationState::default()
            };
            composite(&mut canvas, &source, 0, 0, 1.0, &state);
            canvas
        };

        assert_eq!(render(0.0, 3, 0.18, 24), image(80, 60, background));
        assert_eq!(render(1.0, 3, 0.18, 24), source);

        let middle = render(0.5, 3, 0.18, 24);
        assert_eq!(middle, render(0.5, 3, 0.18, 24));
        assert!(middle.pixels().any(|pixel| pixel.0[3] == 0));
        assert!(middle.pixels().any(|pixel| pixel.0[3] == 255));
        assert_ne!(middle, render(0.5, 4, 0.18, 24));
        assert_ne!(middle, render(0.5, 3, 0.3, 24));
        assert_ne!(middle, render(0.5, 3, 0.18, 8));

        let mut previous = render(0.0, 3, 0.18, 24);
        for step in 1..=20 {
            let next = render(step as f64 / 20.0, 3, 0.18, 24);
            assert!(previous
                .pixels()
                .zip(next.pixels())
                .all(|(a, b)| a.0[3] <= b.0[3]));
            previous = next;
        }
    }

    #[test]
    fn liquid_swirl_reveals_monotonically_and_respects_options() {
        let background = Rgba([0, 0, 0, 255]);
        let source = image(80, 60, Rgba([255, 255, 255, 255]));
        let render = |progress, seed, count, twist| {
            let mut canvas = image(80, 60, background);
            let state = AnimationState {
                liquid_swirl: progress,
                swirl_seed: seed,
                swirl_count: count,
                swirl_twist: twist,
                ..AnimationState::default()
            };
            composite(&mut canvas, &source, 0, 0, 1.0, &state);
            canvas
        };

        assert_eq!(render(0.0, 3, 6, 1.5), image(80, 60, background));
        assert_eq!(render(1.0, 3, 6, 1.5), source);

        let middle = render(0.4, 3, 6, 1.5);
        assert!(middle.pixels().any(|pixel| *pixel == background));
        assert!(middle.pixels().any(|pixel| pixel.0[3] == 255));
        assert_eq!(middle, render(0.4, 3, 6, 1.5));
        assert_ne!(middle, render(0.4, 4, 6, 1.5));
        assert_ne!(middle, render(0.4, 3, 3, 1.5));
        assert_ne!(middle, render(0.4, 3, 6, -1.5));
        assert_ne!(middle, render(0.4, 3, 6, 0.0));

        for seed in [1, 3, 42, 99] {
            let early = render(0.05, seed, 6, 1.5);
            assert_ne!(*early.get_pixel(40, 30), background);
            assert_eq!(*early.get_pixel(0, 0), background);
            assert_eq!(*early.get_pixel(79, 59), background);
        }

        let mut previous = render(0.0, 3, 6, 1.5);
        for step in 1..=20 {
            let next = render(step as f64 / 20.0, 3, 6, 1.5);
            assert!(previous.pixels().zip(next.pixels()).all(|(a, b)| {
                // Opaque white source on an opaque black background reveals
                // monotonically without ever becoming darker.
                a.0[0] <= b.0[0] && a.0[1] <= b.0[1] && a.0[2] <= b.0[2]
            }));
            previous = next;
        }
    }

    #[test]
    fn break_away_shatters_pieces_and_reaches_endpoints() {
        let background = Rgba([0, 0, 0, 255]);
        let output = ResolvedOutput {
            path: "out.mp4".into(),
            width: 80,
            height: 60,
            fps: 30,
            background,
        };
        let source = image(80, 60, Rgba([255, 255, 255, 255]));
        let render = |progress, seed| {
            let mut canvas = image(80, 60, background);
            let state = AnimationState {
                break_away: progress,
                break_seed: seed,
                ..AnimationState::default()
            };
            render_frame(&mut canvas, &source, &state, &output);
            canvas
        };

        assert_eq!(render(0.0, 3), source);
        assert_eq!(render(1.0, 3), image(80, 60, background));

        let middle = render(0.5, 3);
        assert_eq!(middle, render(0.5, 3));
        assert_ne!(middle, render(0.5, 4));
        assert!(middle.pixels().any(|pixel| *pixel == background));
        assert!(middle.pixels().any(|pixel| *pixel != background));
    }

    #[test]
    fn break_away_pieces_diverge_from_the_centre() {
        let background = Rgba([0, 0, 0, 0]);
        let output = ResolvedOutput {
            path: "out.mp4".into(),
            width: 80,
            height: 60,
            fps: 30,
            background,
        };
        let source = image(80, 60, Rgba([255, 255, 255, 255]));
        let render = |progress| {
            let mut canvas = image(80, 60, background);
            let state = AnimationState {
                break_away: progress,
                break_distance: 0.5,
                break_seed: 1,
                ..AnimationState::default()
            };
            render_frame(&mut canvas, &source, &state, &output);
            canvas
        };

        let intact = render(0.0);
        let broken = render(0.3);
        // The centre of the image keeps most of its coverage, while the outer
        // edges open up gaps between pieces.
        let covered = |canvas: &RgbaImage, y: u32| {
            (0..80).filter(|x| canvas.get_pixel(*x, y).0[3] > 0).count()
        };
        assert!(covered(&broken, 30) > 40);
        assert!(covered(&broken, 5) < covered(&intact, 5));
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
    fn backdrop_replaces_the_background_colour_behind_the_current_image() {
        let output = ResolvedOutput {
            path: "out.mp4".into(),
            width: 10,
            height: 10,
            fps: 30,
            background: Rgba([0, 0, 255, 255]),
        };
        let base = image(4, 4, Rgba([255, 0, 0, 255]));
        let backdrop = image(10, 10, Rgba([0, 255, 0, 255]));
        let hidden = AnimationState {
            offset_x: -1.0,
            ..AnimationState::default()
        };

        let mut canvas = image(10, 10, output.background);
        render_frame_with_backdrop(&mut canvas, &base, &hidden, &output, Some(&backdrop));
        assert!(canvas
            .pixels()
            .all(|pixel| *pixel == Rgba([0, 255, 0, 255])));

        let mut canvas = image(10, 10, output.background);
        render_frame_with_backdrop(&mut canvas, &base, &hidden, &output, None);
        assert!(canvas.pixels().all(|pixel| *pixel == output.background));

        let mut canvas = image(10, 10, output.background);
        let visible = AnimationState::default();
        render_frame_with_backdrop(&mut canvas, &base, &visible, &output, Some(&backdrop));
        assert_eq!(canvas.get_pixel(0, 0).0, [0, 255, 0, 255]);
        assert_eq!(canvas.get_pixel(5, 5).0, [255, 0, 0, 255]);
    }

    #[test]
    fn showcase_grid_sizes_cells_from_image_count_and_centres_last_row() {
        let four = ShowcaseGrid::new(200, 200, 4, 0.0);
        assert_eq!((four.columns, four.rows), (2, 2));
        assert_eq!(
            four.cell(0),
            ShowcaseRect {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 100.0
            }
        );
        assert_eq!(four.cell(3).x, 100.0);
        assert_eq!(four.cell(3).y, 100.0);

        let two = ShowcaseGrid::new(200, 200, 2, 0.0);
        assert_eq!((two.columns, two.rows), (2, 1));
        assert_eq!(two.cell(0).width, 100.0);
        assert_eq!(two.cell(0).height, 200.0);

        let three = ShowcaseGrid::new(200, 200, 3, 0.0);
        assert_eq!((three.columns, three.rows), (2, 2));
        assert_eq!(three.cell(2).x, 50.0);
        assert_eq!(three.cell(2).y, 100.0);

        let gapped = ShowcaseGrid::new(200, 100, 4, 0.1);
        assert_eq!((gapped.columns, gapped.rows), (2, 2));
        for cell in &gapped.cells {
            assert!(cell.x >= 0.0 && cell.y >= 0.0);
            assert!(cell.x + cell.width <= 200.0);
            assert!(cell.y + cell.height <= 100.0);
        }
        assert!(gapped.cell(0).width < 100.0);
    }

    #[test]
    fn showcase_phase_walks_grid_zoom_stay_and_slide() {
        let counts = ShowcaseFrameCounts {
            grid: 5,
            zoom: 10,
            stay: 5,
            slide: 3,
            total: 56,
        };
        assert_eq!(showcase_phase(0, counts, 3), ShowcasePhase::Grid);
        assert_eq!(showcase_phase(4, counts, 3), ShowcasePhase::Grid);
        assert_eq!(
            showcase_phase(5, counts, 3),
            ShowcasePhase::Zoom { index: 0, local: 0 }
        );
        assert_eq!(
            showcase_phase(14, counts, 3),
            ShowcasePhase::Zoom { index: 0, local: 9 }
        );
        assert_eq!(
            showcase_phase(15, counts, 3),
            ShowcasePhase::Stay { index: 0, local: 0 }
        );
        assert_eq!(
            showcase_phase(20, counts, 3),
            ShowcasePhase::Slide { index: 0, local: 0 }
        );
        assert_eq!(
            showcase_phase(23, counts, 3),
            ShowcasePhase::Zoom { index: 1, local: 0 }
        );
        // The last image stays fullscreen and has no slide-out phase.
        assert_eq!(
            showcase_phase(55, counts, 3),
            ShowcasePhase::Stay { index: 2, local: 4 }
        );
    }

    #[test]
    fn showcase_zoom_fills_the_canvas_at_completion() {
        let backdrop = image(80, 60, Rgba([255, 0, 0, 255]));
        let start = ShowcaseRect {
            x: 20.0,
            y: 15.0,
            width: 20.0,
            height: 15.0,
        };
        let end = ShowcaseRect {
            x: 0.0,
            y: 0.0,
            width: 80.0,
            height: 60.0,
        };
        let mut canvas = image(80, 60, Rgba([0, 0, 255, 255]));
        composite_showcase_zoom(&mut canvas, &backdrop, start, end, 1.0, 1.0);
        assert!(canvas
            .pixels()
            .all(|pixel| *pixel == Rgba([255, 0, 0, 255])));

        let mut canvas = image(80, 60, Rgba([0, 0, 255, 255]));
        composite_showcase_zoom(&mut canvas, &backdrop, start, end, 0.0, 1.0);
        assert_eq!(canvas.get_pixel(0, 0).0, [0, 0, 255, 255]);
        assert_eq!(canvas.get_pixel(30, 20).0, [255, 0, 0, 255]);
    }

    #[test]
    fn showcase_zoom_preserves_aspect_ratio_and_stays_inside_its_tile() {
        // A 2:1 backdrop zooming into a narrow portrait tile must be cropped
        // rather than squashed, and must not spill outside the target rect.
        let backdrop = RgbaImage::from_fn(80, 40, |x, _| {
            if x < 20 {
                Rgba([255, 0, 0, 255])
            } else if x < 60 {
                Rgba([0, 255, 0, 255])
            } else {
                Rgba([0, 0, 255, 255])
            }
        });
        let start = ShowcaseRect {
            x: 30.0,
            y: 20.0,
            width: 20.0,
            height: 20.0,
        };
        let end = ShowcaseRect {
            x: 0.0,
            y: 0.0,
            width: 80.0,
            height: 40.0,
        };
        let mut canvas = image(80, 40, Rgba([0, 0, 0, 255]));
        composite_showcase_zoom(&mut canvas, &backdrop, start, end, 0.0, 1.0);
        // Cover-scaling the 2:1 backdrop to the square tile crops one quarter
        // from each side, leaving only the centre green band in the tile.
        for (x, y) in [(32, 22), (40, 30), (47, 37)] {
            assert_eq!(canvas.get_pixel(x, y).0, [0, 255, 0, 255]);
        }
        assert_eq!(canvas.get_pixel(50, 30).0, [0, 0, 0, 255]);
        assert_eq!(canvas.get_pixel(29, 30).0, [0, 0, 0, 255]);
        assert_eq!(canvas.get_pixel(40, 19).0, [0, 0, 0, 255]);

        let mut canvas = image(80, 40, Rgba([0, 0, 0, 255]));
        composite_showcase_zoom(&mut canvas, &backdrop, start, end, 1.0, 0.0);
        assert!(canvas.pixels().all(|pixel| *pixel == Rgba([0, 0, 0, 255])));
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

    #[test]
    fn modifications_crop_rotate_flip_and_resize_in_memory() {
        let source =
            RgbaImage::from_fn(4, 3, |x, y| Rgba([(x * 10) as u8, (y * 20) as u8, 7, 255]));

        let cropped = apply_modifications(
            source.clone(),
            &ResolvedModifications {
                crop_x: 1,
                crop_y: 1,
                crop_width: Some(2),
                crop_height: Some(2),
                ..ResolvedModifications::default()
            },
        )
        .unwrap();
        assert_eq!(cropped.dimensions(), (2, 2));
        assert_eq!(cropped.get_pixel(0, 0).0, [10, 20, 7, 255]);
        assert_eq!(cropped.get_pixel(1, 1).0, [20, 40, 7, 255]);

        let clamped = apply_modifications(
            source.clone(),
            &ResolvedModifications {
                crop_x: 2,
                crop_y: 1,
                crop_width: Some(99),
                crop_height: Some(99),
                ..ResolvedModifications::default()
            },
        )
        .unwrap();
        assert_eq!(clamped.dimensions(), (2, 2));

        let out_of_bounds = apply_modifications(
            source.clone(),
            &ResolvedModifications {
                crop_x: 4,
                ..ResolvedModifications::default()
            },
        )
        .unwrap_err();
        assert!(out_of_bounds.to_string().contains("crop_x"));

        let rotated = apply_modifications(
            source.clone(),
            &ResolvedModifications {
                rotate: 90,
                ..ResolvedModifications::default()
            },
        )
        .unwrap();
        assert_eq!(rotated.dimensions(), (3, 4));
        assert_eq!(rotated.get_pixel(2, 0), source.get_pixel(0, 0));
        assert_eq!(rotated.get_pixel(0, 0), source.get_pixel(0, 2));

        let flipped = apply_modifications(
            source.clone(),
            &ResolvedModifications {
                flip_horizontal: true,
                flip_vertical: true,
                ..ResolvedModifications::default()
            },
        )
        .unwrap();
        assert_eq!(flipped.dimensions(), (4, 3));
        assert_eq!(flipped.get_pixel(0, 0), source.get_pixel(3, 2));

        let sized = apply_modifications(
            RgbaImage::from_pixel(4, 2, Rgba([200, 100, 50, 255])),
            &ResolvedModifications {
                width: Some(8),
                height: None,
                ..ResolvedModifications::default()
            },
        )
        .unwrap();
        assert_eq!(sized.dimensions(), (8, 4));
        assert_eq!(sized.get_pixel(0, 0).0, [200, 100, 50, 255]);

        let sized_by_height = apply_modifications(
            RgbaImage::from_pixel(4, 2, Rgba([200, 100, 50, 255])),
            &ResolvedModifications {
                height: Some(3),
                ..ResolvedModifications::default()
            },
        )
        .unwrap();
        assert_eq!(sized_by_height.dimensions(), (6, 3));

        let combined = apply_modifications(
            source.clone(),
            &ResolvedModifications {
                crop_x: 1,
                crop_width: Some(2),
                rotate: 90,
                flip_horizontal: true,
                width: Some(4),
                height: Some(4),
                ..ResolvedModifications::default()
            },
        )
        .unwrap();
        assert_eq!(combined.dimensions(), (4, 4));
        // The source pattern was not mutated by the in-memory edits.
        assert_eq!(source.dimensions(), (4, 3));
        assert_eq!(source.get_pixel(0, 0).0, [0, 0, 7, 255]);
    }
}
