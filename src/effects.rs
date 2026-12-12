//! Static image effects.
//!
//! Effects are applied once to each source image after it has been fitted to
//! the canvas, before any per-frame animation transforms. Keeping them static
//! makes rendering predictable and cheap.

use image::{Rgba, RgbaImage};
use rayon::prelude::*;

use crate::config::ResolvedEffects;

/// Apply all non-neutral effects in a deterministic order: blur, colour
/// adjustments, then vignette.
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
