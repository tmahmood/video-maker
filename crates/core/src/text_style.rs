//! Shared text styling and rasterization helpers.
//!
//! Static watermarks and animated text overlays use the same resolved style
//! model and glyph compositor so shadows, outlines, glows and gradient fills
//! behave consistently everywhere. Styling layers are rendered in a bounded
//! text-sized tile in the deterministic order `shadow -> glow -> outline ->
//! fill`; unstyled text keeps its original fast glyph path.

use ab_glyph::{point, Font, FontVec, Glyph, GlyphId, PxScale, ScaleFont};
use image::{GrayImage, Luma, Rgba, RgbaImage};

use crate::config::GradientDirection;

/// Resolved drop shadow for text.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTextShadow {
    pub color: Rgba<u8>,
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub opacity: f32,
}

/// Resolved outline/stroke for text.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTextOutline {
    pub color: Rgba<u8>,
    pub width: f32,
}

/// Resolved persistent glow/halo for text.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTextGlow {
    /// `None` follows the fill colour.
    pub color: Option<Rgba<u8>>,
    pub radius: f32,
    pub opacity: f32,
}

/// Resolved gradient fill for text.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTextGradient {
    pub color: Rgba<u8>,
    pub direction: GradientDirection,
}

/// Complete resolved text style shared by watermarks and animated text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ResolvedTextStyle {
    pub shadow: Option<ResolvedTextShadow>,
    pub outline: Option<ResolvedTextOutline>,
    pub glow: Option<ResolvedTextGlow>,
    pub gradient: Option<ResolvedTextGradient>,
}

impl ResolvedTextStyle {
    /// Whether no styling layer is enabled.
    pub fn is_empty(&self) -> bool {
        self.shadow.is_none()
            && self.outline.is_none()
            && self.glow.is_none()
            && self.gradient.is_none()
    }
}

/// One glyph placed on the canvas, including its animated fill colour and
/// opacity.
pub(crate) struct PlacedGlyph {
    pub id: GlyphId,
    pub position: (f32, f32),
    pub color: Rgba<u8>,
    pub opacity: f32,
}

/// Additional animated glow produced by the `glow` text animation.
pub(crate) struct ExtraGlow {
    pub radius: f32,
    /// Opacity multiplier excluding the glyph/text opacity already stored in
    /// the text mask.
    pub opacity: f32,
}

struct PreparedGlyph<'a> {
    glyph: &'a PlacedGlyph,
}

/// Draw a collection of placed glyphs with optional shared text styling.
///
/// When `style` is empty the caller is expected to use its original fast path;
/// this function still works and simply draws the fill, but callers use the
/// style to preserve exact legacy output.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_placed_glyphs(
    canvas: &mut RgbaImage,
    font: &FontVec,
    scale: PxScale,
    glyphs: &[PlacedGlyph],
    style: &ResolvedTextStyle,
    default_color: Rgba<u8>,
    extra_glow: Option<ExtraGlow>,
    base_opacity: f32,
) {
    if glyphs.is_empty() || canvas.width() == 0 || canvas.height() == 0 {
        return;
    }
    let scaled = font.as_scaled(scale);
    let prepared: Vec<PreparedGlyph<'_>> = glyphs
        .iter()
        .filter(|glyph| glyph.opacity > f32::EPSILON)
        .map(|glyph| PreparedGlyph { glyph })
        .collect();
    if prepared.is_empty() {
        return;
    }

    // Determine the actual glyph bounds first so the style tile only contains
    // the pixels needed for this text.
    let mut union_min_x = i32::MAX;
    let mut union_min_y = i32::MAX;
    let mut union_max_x = i32::MIN;
    let mut union_max_y = i32::MIN;
    let mut prepared_bounds = Vec::with_capacity(prepared.len());
    for entry in &prepared {
        let glyph = Glyph {
            id: entry.glyph.id,
            scale,
            position: point(entry.glyph.position.0, entry.glyph.position.1),
        };
        let Some(outlined) = scaled.outline_glyph(glyph) else {
            prepared_bounds.push(None);
            continue;
        };
        let bounds = outlined.px_bounds();
        let origin_x = bounds.min.x.round() as i32;
        let origin_y = bounds.min.y.round() as i32;
        let width = bounds.width() as i32;
        let height = bounds.height() as i32;
        if width <= 0 || height <= 0 {
            prepared_bounds.push(None);
            continue;
        }
        union_min_x = union_min_x.min(origin_x);
        union_min_y = union_min_y.min(origin_y);
        union_max_x = union_max_x.max(origin_x + width);
        union_max_y = union_max_y.max(origin_y + height);
        prepared_bounds.push(Some((origin_x, origin_y)));
    }
    if union_min_x >= union_max_x || union_min_y >= union_max_y {
        return;
    }

    let mut pad_left = 2.0f32;
    let mut pad_right = 2.0f32;
    let mut pad_top = 2.0f32;
    let mut pad_bottom = 2.0f32;
    if let Some(shadow) = &style.shadow {
        let blur_pad = shadow.blur * 1.5 + 2.0;
        pad_left = pad_left.max(blur_pad + (-shadow.offset_x).max(0.0));
        pad_right = pad_right.max(blur_pad + shadow.offset_x.max(0.0));
        pad_top = pad_top.max(blur_pad + (-shadow.offset_y).max(0.0));
        pad_bottom = pad_bottom.max(blur_pad + shadow.offset_y.max(0.0));
    }
    if let Some(glow) = &style.glow {
        let blur_pad = glow.radius * 1.5 + 2.0;
        pad_left = pad_left.max(blur_pad);
        pad_right = pad_right.max(blur_pad);
        pad_top = pad_top.max(blur_pad);
        pad_bottom = pad_bottom.max(blur_pad);
    }
    if let Some(extra) = &extra_glow {
        let blur_pad = extra.radius * 1.5 + 2.0;
        pad_left = pad_left.max(blur_pad);
        pad_right = pad_right.max(blur_pad);
        pad_top = pad_top.max(blur_pad);
        pad_bottom = pad_bottom.max(blur_pad);
    }
    if let Some(outline) = &style.outline {
        let outline_pad = outline.width.ceil() + 2.0;
        pad_left = pad_left.max(outline_pad);
        pad_right = pad_right.max(outline_pad);
        pad_top = pad_top.max(outline_pad);
        pad_bottom = pad_bottom.max(outline_pad);
    }

    // The tile covers the glyph bounds plus the style extents (including
    // shifted shadows). It intentionally is not clamped to the canvas: an
    // off-canvas glyph may still cast a shadow or glow that lands on it.
    let left = (union_min_x as f32 - pad_left).floor() as i32;
    let right = (union_max_x as f32 + pad_right).ceil() as i32;
    let top = (union_min_y as f32 - pad_top).floor() as i32;
    let bottom = (union_max_y as f32 + pad_bottom).ceil() as i32;
    if left >= right || top >= bottom {
        return;
    }
    let tile_width = (right - left) as usize;
    let tile_height = (bottom - top) as usize;
    let mut mask = vec![0.0f32; tile_width * tile_height];
    let mut silhouette = vec![0.0f32; tile_width * tile_height];

    for (entry, bounds) in prepared.iter().zip(prepared_bounds.iter()) {
        let Some((origin_x, origin_y)) = *bounds else {
            continue;
        };
        let glyph = Glyph {
            id: entry.glyph.id,
            scale,
            position: point(entry.glyph.position.0, entry.glyph.position.1),
        };
        let Some(outlined) = scaled.outline_glyph(glyph) else {
            continue;
        };
        let opacity = entry.glyph.opacity.clamp(0.0, 1.0);
        outlined.draw(|x, y, coverage| {
            let canvas_x = x as i32 + origin_x;
            let canvas_y = y as i32 + origin_y;
            let tile_x = canvas_x - left;
            let tile_y = canvas_y - top;
            if tile_x < 0
                || tile_y < 0
                || tile_x >= tile_width as i32
                || tile_y >= tile_height as i32
            {
                return;
            }
            let index = tile_y as usize * tile_width + tile_x as usize;
            let coverage = coverage.clamp(0.0, 1.0);
            let weighted = coverage * opacity;
            if weighted > mask[index] {
                mask[index] = weighted;
            }
            if coverage > silhouette[index] {
                silhouette[index] = coverage;
            }
        });
    }

    // 1. Drop shadow.
    if let Some(shadow) = &style.shadow {
        if shadow.opacity > 0.0 && shadow.color.0[3] > 0 {
            let blurred =
                gaussian_blur_mask(&mask, tile_width, tile_height, (shadow.blur * 0.5).max(0.0));
            composite_mask(
                canvas,
                &blurred,
                tile_width,
                tile_height,
                left,
                top,
                shadow.color,
                shadow.opacity,
                shadow.offset_x,
                shadow.offset_y,
            );
        }
    }

    // 2. Persistent glow and any animated glow from `type = "glow"`.
    if let Some(glow) = &style.glow {
        if glow.opacity > 0.0 {
            let color = glow.color.unwrap_or(default_color);
            if color.0[3] > 0 {
                let blurred = gaussian_blur_mask(
                    &mask,
                    tile_width,
                    tile_height,
                    (glow.radius * 0.5).max(0.0),
                );
                composite_mask(
                    canvas,
                    &blurred,
                    tile_width,
                    tile_height,
                    left,
                    top,
                    color,
                    glow.opacity,
                    0.0,
                    0.0,
                );
            }
        }
    }
    if let Some(extra) = &extra_glow {
        if extra.radius > 0.25 && extra.opacity > 0.0 && default_color.0[3] > 0 {
            let blurred = gaussian_blur_mask(
                &mask,
                tile_width,
                tile_height,
                (extra.radius * 0.5).max(0.0),
            );
            composite_mask(
                canvas,
                &blurred,
                tile_width,
                tile_height,
                left,
                top,
                default_color,
                extra.opacity,
                0.0,
                0.0,
            );
        }
    }

    // 3. Outline.
    if let Some(outline) = &style.outline {
        if outline.width > 0.0 && outline.color.0[3] > 0 && base_opacity > 0.0 {
            let binary = GrayImage::from_fn(tile_width as u32, tile_height as u32, |x, y| {
                let index = y as usize * tile_width + x as usize;
                if silhouette[index] > 0.05 {
                    Luma([255])
                } else {
                    Luma([0])
                }
            });
            let distance =
                imageproc::distance_transform::euclidean_squared_distance_transform(&binary);
            let mut outline_mask = vec![0.0f32; tile_width * tile_height];
            for (index, value) in outline_mask.iter_mut().enumerate() {
                let x = (index % tile_width) as u32;
                let y = (index / tile_width) as u32;
                let distance = distance.get_pixel(x, y)[0].sqrt() as f32;
                let ring = (outline.width + 0.5 - distance).clamp(0.0, 1.0);
                // Keep the stroke outside the glyph so a transparent fill still
                // shows a hollow outline rather than a solid silhouette.
                let coverage = ring * (1.0 - silhouette[index].clamp(0.0, 1.0));
                if coverage > 0.0 {
                    *value = coverage;
                }
            }
            composite_mask(
                canvas,
                &outline_mask,
                tile_width,
                tile_height,
                left,
                top,
                outline.color,
                base_opacity,
                0.0,
                0.0,
            );
        }
    }

    // 4. Fill, sampled directly from the glyph outlines for exact
    // antialiasing. Gradients are evaluated per canvas pixel.
    let fill_min_x = union_min_x as f32;
    let fill_min_y = union_min_y as f32;
    let fill_width = (union_max_x - union_min_x).max(1) as f32;
    let fill_height = (union_max_y - union_min_y).max(1) as f32;
    for (entry, bounds) in prepared.iter().zip(prepared_bounds.iter()) {
        let Some((origin_x, origin_y)) = *bounds else {
            continue;
        };
        let entry_glyph = entry.glyph;
        let glyph = Glyph {
            id: entry_glyph.id,
            scale,
            position: point(entry_glyph.position.0, entry_glyph.position.1),
        };
        let Some(outlined) = scaled.outline_glyph(glyph) else {
            continue;
        };
        outlined.draw(|x, y, coverage| {
            let canvas_x = x as i32 + origin_x;
            let canvas_y = y as i32 + origin_y;
            if canvas_x < 0 || canvas_y < 0 {
                return;
            }
            let color = if let Some(gradient) = &style.gradient {
                let norm_x = ((canvas_x as f32 + 0.5 - fill_min_x) / fill_width).clamp(0.0, 1.0);
                let norm_y = ((canvas_y as f32 + 0.5 - fill_min_y) / fill_height).clamp(0.0, 1.0);
                let progress = match gradient.direction {
                    GradientDirection::Horizontal => norm_x,
                    GradientDirection::Vertical => norm_y,
                    GradientDirection::Diagonal => (norm_x + norm_y) * 0.5,
                };
                lerp_color(entry_glyph.color, gradient.color, progress)
            } else {
                entry_glyph.color
            };
            blend(
                canvas,
                canvas_x as u32,
                canvas_y as u32,
                coverage,
                color,
                entry_glyph.opacity,
            );
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn composite_mask(
    canvas: &mut RgbaImage,
    mask: &[f32],
    width: usize,
    height: usize,
    left: i32,
    top: i32,
    color: Rgba<u8>,
    opacity: f32,
    shift_x: f32,
    shift_y: f32,
) {
    if opacity <= 0.0 || color.0[3] == 0 {
        return;
    }
    let canvas_width = canvas.width() as i32;
    let canvas_height = canvas.height() as i32;
    let start_x = left.max(0);
    let end_x = (left + width as i32).min(canvas_width);
    let start_y = top.max(0);
    let end_y = (top + height as i32).min(canvas_height);
    for canvas_y in start_y..end_y {
        let mask_y = (canvas_y - top) as f32 - shift_y;
        for canvas_x in start_x..end_x {
            let mask_x = (canvas_x - left) as f32 - shift_x;
            let coverage = sample_mask(mask, width, height, mask_x, mask_y);
            if coverage > 0.0005 {
                blend(
                    canvas,
                    canvas_x as u32,
                    canvas_y as u32,
                    coverage,
                    color,
                    opacity,
                );
            }
        }
    }
}

fn sample_mask(mask: &[f32], width: usize, height: usize, x: f32, y: f32) -> f32 {
    if x < -1.0 || y < -1.0 || x > width as f32 || y > height as f32 {
        return 0.0;
    }
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let sample = |sx: i32, sy: i32| -> f32 {
        if sx < 0 || sy < 0 || sx >= width as i32 || sy >= height as i32 {
            0.0
        } else {
            mask[sy as usize * width + sx as usize]
        }
    };
    let top = sample(x0, y0) * (1.0 - fx) + sample(x0 + 1, y0) * fx;
    let bottom = sample(x0, y0 + 1) * (1.0 - fx) + sample(x0 + 1, y0 + 1) * fx;
    top * (1.0 - fy) + bottom * fy
}

fn gaussian_blur_mask(mask: &[f32], width: usize, height: usize, sigma: f32) -> Vec<f32> {
    if sigma <= 0.01 || width == 0 || height == 0 || mask.is_empty() {
        return mask.to_vec();
    }
    let radius = (sigma * 3.0).ceil() as i32;
    let kernel_length = (radius * 2 + 1) as usize;
    let mut kernel = Vec::with_capacity(kernel_length);
    let denominator = 2.0 * sigma * sigma;
    let mut total = 0.0f32;
    for offset in -radius..=radius {
        let value = (-(offset * offset) as f32 / denominator).exp();
        kernel.push(value);
        total += value;
    }
    if total > 0.0 {
        for value in &mut kernel {
            *value /= total;
        }
    }

    let mut horizontal = vec![0.0f32; width * height];
    for y in 0..height {
        for x in 0..width {
            let mut sum = 0.0f32;
            for (index, weight) in kernel.iter().enumerate() {
                let source_x = x as i32 + index as i32 - radius;
                if source_x >= 0 && source_x < width as i32 {
                    sum += mask[y * width + source_x as usize] * weight;
                }
            }
            horizontal[y * width + x] = sum;
        }
    }

    let mut output = vec![0.0f32; width * height];
    for y in 0..height {
        for x in 0..width {
            let mut sum = 0.0f32;
            for (index, weight) in kernel.iter().enumerate() {
                let source_y = y as i32 + index as i32 - radius;
                if source_y >= 0 && source_y < height as i32 {
                    sum += horizontal[source_y as usize * width + x] * weight;
                }
            }
            output[y * width + x] = sum;
        }
    }
    output
}

/// Linearly interpolate two RGBA colours; `progress` is clamped to `0..=1`.
pub(crate) fn lerp_color(from: Rgba<u8>, to: Rgba<u8>, progress: f32) -> Rgba<u8> {
    let progress = progress.clamp(0.0, 1.0);
    let channel = |index: usize| {
        (f32::from(from.0[index]) + (f32::from(to.0[index]) - f32::from(from.0[index])) * progress)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Rgba([channel(0), channel(1), channel(2), channel(3)])
}

/// Alpha-composite one antialiased glyph sample onto the canvas.
pub(crate) fn blend(
    canvas: &mut RgbaImage,
    x: u32,
    y: u32,
    coverage: f32,
    color: Rgba<u8>,
    opacity: f32,
) {
    if x >= canvas.width() || y >= canvas.height() {
        return;
    }
    let source_alpha = coverage.clamp(0.0, 1.0) * opacity * (color.0[3] as f32 / 255.0);
    if source_alpha <= 0.0 {
        return;
    }

    let pixel = canvas.get_pixel_mut(x, y);
    let destination_alpha = pixel.0[3] as f32 / 255.0;
    let inverse = 1.0 - source_alpha;
    let output_alpha = source_alpha + destination_alpha * inverse;
    if output_alpha <= 0.0 {
        return;
    }
    for channel in 0..3 {
        let value = (color.0[channel] as f32 * source_alpha
            + pixel.0[channel] as f32 * destination_alpha * inverse)
            / output_alpha;
        pixel.0[channel] = value.round().clamp(0.0, 255.0) as u8;
    }
    pixel.0[3] = (output_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
}
