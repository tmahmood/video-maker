//! Static image effects.
//!
//! Effects are applied once to each source image after it has been fitted to
//! the canvas, before any per-frame animation transforms. Keeping them static
//! makes rendering predictable and cheap.

use image::{Rgba, RgbaImage};
use rayon::prelude::*;

use crate::config::ResolvedEffects;

/// Apply all non-neutral effects in a deterministic order: blur, colour
/// adjustments, then vignette, then edge bevel.
pub fn apply(image: &mut RgbaImage, effects: &ResolvedEffects) {
    if effects.is_identity() {
        return;
    }

    if effects.blur > f32::EPSILON {
        *image = imageproc::filter::gaussian_blur_f32(image, effects.blur);
    }

    if needs_colour_pass(effects) {
        apply_colour(image, effects);
    }

    if effects.vignette > f32::EPSILON {
        apply_vignette(image, effects.vignette);
    }

    if effects.bevel_width > f32::EPSILON && effects.bevel_strength > f32::EPSILON {
        apply_bevel(image, effects.bevel_width, effects.bevel_strength);
    }
}

fn needs_colour_pass(effects: &ResolvedEffects) -> bool {
    effects.grayscale
        || effects.sepia
        || effects.brightness.abs() > f32::EPSILON
        || (effects.contrast - 1.0).abs() > f32::EPSILON
        || (effects.saturation - 1.0).abs() > f32::EPSILON
}

fn apply_colour(image: &mut RgbaImage, effects: &ResolvedEffects) {
    image.as_mut().par_chunks_exact_mut(4).for_each(|pixel| {
        let mut r = pixel[0] as f32;
        let mut g = pixel[1] as f32;
        let mut b = pixel[2] as f32;

        if effects.brightness.abs() > f32::EPSILON {
            let offset = effects.brightness * 255.0;
            r += offset;
            g += offset;
            b += offset;
        }

        if (effects.contrast - 1.0).abs() > f32::EPSILON {
            r = (r - 128.0) * effects.contrast + 128.0;
            g = (g - 128.0) * effects.contrast + 128.0;
            b = (b - 128.0) * effects.contrast + 128.0;
        }

        if (effects.saturation - 1.0).abs() > f32::EPSILON {
            let luma = luma(r, g, b);
            r = luma + (r - luma) * effects.saturation;
            g = luma + (g - luma) * effects.saturation;
            b = luma + (b - luma) * effects.saturation;
        }

        if effects.grayscale {
            let luma = luma(r, g, b);
            r = luma;
            g = luma;
            b = luma;
        }

        if effects.sepia {
            let (r0, g0, b0) = (r, g, b);
            r = 0.393 * r0 + 0.769 * g0 + 0.189 * b0;
            g = 0.349 * r0 + 0.686 * g0 + 0.168 * b0;
            b = 0.272 * r0 + 0.534 * g0 + 0.131 * b0;
        }

        pixel[0] = clamp_u8(r);
        pixel[1] = clamp_u8(g);
        pixel[2] = clamp_u8(b);
    });
}

fn apply_vignette(image: &mut RgbaImage, strength: f32) {
    let width = image.width() as usize;
    if width == 0 {
        return;
    }
    let cx = (width as f32 - 1.0) * 0.5;
    let cy = (image.height() as f32 - 1.0) * 0.5;
    let max_distance = (cx * cx + cy * cy).sqrt().max(1.0);

    image
        .as_mut()
        .par_chunks_exact_mut(width * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let dy = (y as f32 - cy) / max_distance;
            let (pixels, _) = row.as_chunks_mut::<4>();
            for (x, pixel) in pixels.iter_mut().enumerate() {
                let dx = (x as f32 - cx) / max_distance;
                let distance_squared = (dx * dx + dy * dy).min(1.0);
                let factor = 1.0 - strength * distance_squared;
                pixel[0] = clamp_u8(pixel[0] as f32 * factor);
                pixel[1] = clamp_u8(pixel[1] as f32 * factor);
                pixel[2] = clamp_u8(pixel[2] as f32 * factor);
            }
        });
}

/// Shade the inside of the alpha silhouette with light from the upper left.
fn apply_bevel(image: &mut RgbaImage, width: f32, strength: f32) {
    let image_width = image.width() as usize;
    let image_height = image.height() as usize;
    if image_width == 0 || image_height == 0 || width <= 0.0 || strength <= 0.0 {
        return;
    }

    // Manhattan distance to transparency or the outside of the image.
    let mut edge = vec![u32::MAX; image_width * image_height];
    let mut queue: Vec<(usize, usize)> = Vec::new();
    for y in 0..image_height {
        for x in 0..image_width {
            let index = y * image_width + x;
            let alpha = image.get_pixel(x as u32, y as u32).0[3];
            if alpha == 0 {
                edge[index] = 0;
                queue.push((x, y));
            } else if x == 0 || y == 0 || x + 1 == image_width || y + 1 == image_height {
                edge[index] = 1;
                queue.push((x, y));
            }
        }
    }
    if queue.is_empty() {
        return;
    }

    let mut head = 0;
    while head < queue.len() {
        let (x, y) = queue[head];
        head += 1;
        let index = y * image_width + x;
        let distance = edge[index];
        let next = distance + 1;
        for (nx, ny) in [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ] {
            if nx >= image_width || ny >= image_height {
                continue;
            }
            let nindex = ny * image_width + nx;
            if next < edge[nindex] {
                edge[nindex] = next;
                queue.push((nx, ny));
            }
        }
    }

    image
        .as_mut()
        .par_chunks_exact_mut(image_width * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let (pixels, _) = row.as_chunks_mut::<4>();
            for (x, pixel) in pixels.iter_mut().enumerate() {
                let distance = edge[y * image_width + x];
                if pixel[3] == 0 || (distance - 1) as f32 >= width {
                    continue;
                }
                let sample = |x: isize, y: isize| {
                    if x < 0 || y < 0 || x >= image_width as isize || y >= image_height as isize {
                        0.0
                    } else {
                        edge[y as usize * image_width + x as usize] as f32
                    }
                };
                let (x, y) = (x as isize, y as isize);
                let dx = sample(x + 1, y) - sample(x - 1, y);
                let dy = sample(x, y + 1) - sample(x, y - 1);
                let normal_length = dx.hypot(dy);
                if normal_length > 0.0 {
                    let falloff = 1.0 - (distance - 1) as f32 / width;
                    let light = (dx + dy) / (normal_length * std::f32::consts::SQRT_2);
                    let adjustment = 128.0 * strength * falloff * light;
                    for channel in &mut pixel[..3] {
                        *channel = clamp_u8(*channel as f32 + adjustment);
                    }
                }
            }
        });
}

fn luma(r: f32, g: f32, b: f32) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn clamp_u8(value: f32) -> u8 {
    value.clamp(0.0, 255.0).round() as u8
}

/// Multiply the alpha channel of an image by `opacity`. Used for fades during
/// per-frame rendering.
pub fn multiply_alpha(image: &mut RgbaImage, opacity: f32) {
    if (opacity - 1.0).abs() <= f32::EPSILON {
        return;
    }
    let opacity = opacity.clamp(0.0, 1.0);
    image.as_mut().par_chunks_exact_mut(4).for_each(|pixel| {
        pixel[3] = (pixel[3] as f32 * opacity).round() as u8;
    });
}

/// Convenience helper for tests and callers that need a solid canvas.
pub fn filled_canvas(width: u32, height: u32, color: Rgba<u8>) -> RgbaImage {
    RgbaImage::from_pixel(width, height, color)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn neutral_effects() -> ResolvedEffects {
        ResolvedEffects {
            blur: 0.0,
            grayscale: false,
            sepia: false,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            vignette: 0.0,
            bevel_width: 0.0,
            bevel_strength: 1.0,
        }
    }

    #[test]
    fn identity_effects_leave_image_untouched() {
        let mut image = RgbaImage::from_pixel(2, 2, Rgba([10, 20, 30, 255]));
        let before = image.clone();
        apply(&mut image, &neutral_effects());
        assert_eq!(image, before);
    }

    #[test]
    fn brightness_and_grayscale_are_applied() {
        let mut image = RgbaImage::from_pixel(1, 1, Rgba([100, 100, 100, 255]));
        let mut effects = neutral_effects();
        effects.brightness = 0.5;
        apply(&mut image, &effects);
        assert_eq!(image.get_pixel(0, 0).0, [228, 228, 228, 255]);

        let mut image = RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 255]));
        let mut effects = neutral_effects();
        effects.grayscale = true;
        apply(&mut image, &effects);
        let pixel = image.get_pixel(0, 0).0;
        assert_eq!(pixel[0], pixel[1]);
        assert_eq!(pixel[1], pixel[2]);
        assert_eq!(pixel[3], 255);
    }

    #[test]
    fn vignette_darkens_corners_more_than_centre() {
        let mut image = RgbaImage::from_pixel(9, 9, Rgba([200, 200, 200, 255]));
        let mut effects = neutral_effects();
        effects.vignette = 0.5;
        apply(&mut image, &effects);
        let centre = image.get_pixel(4, 4).0[0];
        let corner = image.get_pixel(0, 0).0[0];
        assert_eq!(centre, 200);
        assert!(corner < centre);
    }

    #[test]
    fn bevel_changes_edge_pixels_only() {
        let mut image = RgbaImage::from_pixel(9, 9, Rgba([100, 100, 100, 255]));
        image.get_pixel_mut(4, 4).0 = [100, 100, 100, 0];
        let before = image.clone();
        apply_bevel(&mut image, 2.0, 1.0);
        // Deep centre is not near an edge.
        assert_eq!(image.get_pixel(4, 4), before.get_pixel(4, 4));
        // At least one edge pixel changed.
        assert_ne!(image, before);
    }

    #[test]
    fn bevel_shades_opposite_edges_and_respects_width_and_strength() {
        let original = RgbaImage::from_pixel(15, 15, Rgba([128, 128, 128, 200]));
        let mut image = original.clone();
        apply_bevel(&mut image, 2.0, 1.0);
        assert!(image.get_pixel(7, 0)[0] > 128);
        assert!(image.get_pixel(7, 14)[0] < 128);
        assert_eq!(image.get_pixel(7, 7), original.get_pixel(7, 7));
        assert_eq!(image.get_pixel(7, 2), original.get_pixel(7, 2));
        assert!(image.pixels().all(|pixel| pixel[3] == 200));

        let mut wide = original.clone();
        apply_bevel(&mut wide, 4.0, 0.5);
        assert!(wide.get_pixel(7, 2)[0] > 128);
        assert!(wide.get_pixel(7, 0)[0] < image.get_pixel(7, 0)[0]);

        let mut flat = original.clone();
        apply_bevel(&mut flat, 4.0, 0.0);
        assert_eq!(flat, original);
    }

    #[test]
    fn bevel_follows_transparent_silhouettes_and_holes() {
        let mut image = RgbaImage::from_pixel(15, 15, Rgba([23, 45, 67, 0]));
        for y in 2..13 {
            for x in 2..13 {
                image.put_pixel(x, y, Rgba([128, 128, 128, 255]));
            }
        }
        image.put_pixel(7, 7, Rgba([23, 45, 67, 0]));
        let before = image.clone();
        apply_bevel(&mut image, 2.0, 1.0);
        assert!(image.get_pixel(7, 2)[0] > 128);
        assert!(image.get_pixel(7, 12)[0] < 128);
        assert!(image.get_pixel(7, 6)[0] < 128);
        assert!(image.get_pixel(7, 8)[0] > 128);
        assert_eq!(image.get_pixel(7, 7), before.get_pixel(7, 7));
        assert_eq!(image.get_pixel(0, 0), before.get_pixel(0, 0));
    }

    #[test]
    fn bevel_with_zero_width_leaves_image_untouched() {
        let mut image = RgbaImage::from_pixel(5, 5, Rgba([100, 100, 100, 255]));
        let before = image.clone();
        apply_bevel(&mut image, 0.0, 1.0);
        assert_eq!(image, before);
    }

    #[test]
    fn neutral_effects_skip_bevel() {
        let mut image = RgbaImage::from_pixel(4, 4, Rgba([100, 100, 100, 255]));
        let before = image.clone();
        apply(&mut image, &neutral_effects());
        assert_eq!(image, before);
    }

    #[test]
    fn blur_preserves_dimensions() {
        let mut image = RgbaImage::from_pixel(16, 12, Rgba([100, 100, 100, 255]));
        let mut effects = neutral_effects();
        effects.blur = 2.0;
        apply(&mut image, &effects);
        assert_eq!(image.dimensions(), (16, 12));
    }

    #[test]
    fn multiply_alpha_scales_transparency() {
        let mut image = RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 200]));
        multiply_alpha(&mut image, 0.5);
        assert_eq!(image.get_pixel(0, 0).0, [255, 0, 0, 100]);
    }
}
