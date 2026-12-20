//! Continuous (ambient) image motion.
//!
//! Unlike entry/exit animations, motion runs for the whole image slot and is
//! independent of the image's reveal transforms. Geometric motions (`ken-burns`
//! and `float`) produce a transform that is composed with the animation state,
//! while pixel motions (`wave`, `ripple`, `lens` and `shimmer`) resample or
//! shade the fitted image once per frame.

use std::f64::consts::TAU;

use image::RgbaImage;
use rayon::prelude::*;

use crate::config::{Direction, MotionKind, ResolvedMotion, WatermarkPosition};

/// Geometric part of a motion effect. Distances are in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionTransform {
    pub scale: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub rotation_deg: f32,
}

impl Default for MotionTransform {
    fn default() -> Self {
        Self {
            scale: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
            rotation_deg: 0.0,
        }
    }
}

/// Evaluate the geometric part of a motion at `t` seconds into a slot of
/// `duration` seconds.
pub fn transform(
    motion: &ResolvedMotion,
    canvas_width: u32,
    canvas_height: u32,
    t: f64,
    duration: f64,
) -> MotionTransform {
    if !motion.is_active() {
        return MotionTransform::default();
    }

    match motion.kind {
        MotionKind::KenBurns => {
            if duration <= 0.0 {
                return MotionTransform::default();
            }
            let progress = (t / duration).clamp(0.0, 1.0);
            let eased = progress * progress * (3.0 - 2.0 * progress);
            let scale = 1.0 + motion.zoom as f64 * motion.strength as f64 * eased;
            let (dx, dy) = match motion.direction {
                Direction::Left => (-1.0, 0.0),
                Direction::Right => (1.0, 0.0),
                Direction::Up => (0.0, -1.0),
                Direction::Down => (0.0, 1.0),
            };
            let travel = (eased - 0.5) * motion.distance as f64 * motion.strength as f64;
            MotionTransform {
                scale: scale as f32,
                offset_x: (travel * dx * canvas_width as f64) as f32,
                offset_y: (travel * dy * canvas_height as f64) as f32,
                rotation_deg: 0.0,
            }
        }
        MotionKind::Float => {
            let phase =
                (t * motion.speed * TAU + seed_phase(motion.seed) as f64).rem_euclid(TAU) as f32;
            let strength = motion.strength;
            let offset_x = phase.sin() * motion.distance * strength * canvas_width as f32;
            let offset_y =
                (2.0 * phase).sin() * motion.distance * strength * canvas_height as f32 * 0.6;
            let rotation_deg = (phase + 0.7).sin() * motion.degrees * strength;
            let breath = 0.5 - 0.5 * (2.0 * phase).cos();
            MotionTransform {
                scale: 1.0 + motion.scale * strength * breath,
                offset_x,
                offset_y,
                rotation_deg,
            }
        }
        _ => MotionTransform::default(),
    }
}

/// Apply a pixel motion to `base`, returning the animated image, or `None`
/// when the motion is geometric or has no visual effect.
pub fn apply_pixels(base: &RgbaImage, motion: &ResolvedMotion, t: f64) -> Option<RgbaImage> {
    if !motion.is_active() {
        return None;
    }
    match motion.kind {
        MotionKind::Wave => wave_image(base, motion, t),
        MotionKind::Ripple => ripple_image(base, motion, t),
        MotionKind::Lens => lens_image(base, motion, t),
        MotionKind::Shimmer => shimmer_image(base, motion, t),
        _ => None,
    }
}

fn anchor_centre(motion: &ResolvedMotion, width: usize, height: usize) -> (f32, f32) {
    let (anchor_x, anchor_y) = match motion.position {
        WatermarkPosition::TopLeft => (0.0, 0.0),
        WatermarkPosition::TopCenter => (0.5, 0.0),
        WatermarkPosition::TopRight => (1.0, 0.0),
        WatermarkPosition::CenterLeft => (0.0, 0.5),
        WatermarkPosition::Center => (0.5, 0.5),
        WatermarkPosition::CenterRight => (1.0, 0.5),
        WatermarkPosition::BottomLeft => (0.0, 1.0),
        WatermarkPosition::BottomCenter => (0.5, 1.0),
        WatermarkPosition::BottomRight => (1.0, 1.0),
    };
    (
        motion.x.unwrap_or(width as f32 * anchor_x),
        motion.y.unwrap_or(height as f32 * anchor_y),
    )
}

fn wave_image(base: &RgbaImage, motion: &ResolvedMotion, t: f64) -> Option<RgbaImage> {
    let width = base.width() as usize;
    let height = base.height() as usize;
    if width == 0 || height == 0 {
        return None;
    }
    let shorter = width.min(height) as f32;
    let amplitude = motion.amplitude * motion.strength * shorter;
    if amplitude.abs() < 0.01 {
        return None;
    }
    let wavelength = (motion.wavelength * shorter).max(1.0);
    let angle = motion.degrees.to_radians();
    let (dir_x, dir_y) = (angle.cos(), angle.sin());
    let phase = (t * motion.speed * TAU + seed_phase(motion.seed) as f64).rem_euclid(TAU) as f32;
    let wave_number = std::f32::consts::TAU / wavelength;
    let clear_radius = motion.radius * shorter;
    let feather = (clear_radius * 0.25).max(1.0);
    let (centre_x, centre_y) = anchor_centre(motion, width, height);
    let raw = base.as_raw();
    let mut output = RgbaImage::new(width as u32, height as u32);

    output
        .as_mut()
        .par_chunks_exact_mut(width * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let py = y as f32 + 0.5;
            for x in 0..width {
                let px = x as f32 + 0.5;
                let attenuation = if clear_radius > 0.0 {
                    let dx = px - centre_x;
                    let dy = py - centre_y;
                    let distance = (dx * dx + dy * dy).sqrt();
                    if distance <= clear_radius {
                        let source = (y * width + x) * 4;
                        row[x * 4..x * 4 + 4].copy_from_slice(&raw[source..source + 4]);
                        continue;
                    }
                    let edge = ((distance - clear_radius) / feather).clamp(0.0, 1.0);
                    edge * edge * (3.0 - 2.0 * edge)
                } else {
                    1.0
                };
                let along = px * dir_x + py * dir_y;
                let shift = (along * wave_number - phase).sin() * amplitude * attenuation;
                let sample =
                    sample_bilinear(raw, width, height, px + dir_x * shift, py + dir_y * shift);
                row[x * 4..x * 4 + 4].copy_from_slice(&sample);
            }
        });

    Some(output)
}

fn ripple_image(base: &RgbaImage, motion: &ResolvedMotion, t: f64) -> Option<RgbaImage> {
    let width = base.width() as usize;
    let height = base.height() as usize;
    if width == 0 || height == 0 {
        return None;
    }
    let shorter = width.min(height) as f32;
    let amplitude = motion.amplitude * motion.strength * shorter;
    if amplitude.abs() < 0.01 {
        return None;
    }
    let wavelength = (motion.wavelength * shorter).max(1.0);
    let wave_number = std::f32::consts::TAU / wavelength;
    let phase = (t * motion.speed * TAU + seed_phase(motion.seed) as f64).rem_euclid(TAU) as f32;
    let reach = (motion.radius * shorter).max(1.0);
    let (centre_x, centre_y) = anchor_centre(motion, width, height);
    let highlight = (motion.strength * 60.0).clamp(0.0, 180.0);
    let raw = base.as_raw();
    let mut output = RgbaImage::new(width as u32, height as u32);

    output
        .as_mut()
        .par_chunks_exact_mut(width * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let py = y as f32 + 0.5;
            for x in 0..width {
                let px = x as f32 + 0.5;
                let dx = px - centre_x;
                let dy = py - centre_y;
                let distance = (dx * dx + dy * dy).sqrt();
                if distance >= reach {
                    let offset = (y * width + x) * 4;
                    row[x * 4..x * 4 + 4].copy_from_slice(&raw[offset..offset + 4]);
                    continue;
                }
                let falloff = 1.0 - distance / reach;
                let envelope = falloff * falloff;
                let wave_phase = distance * wave_number - phase;
                let shift = wave_phase.sin() * amplitude * envelope;
                let (ux, uy) = if distance > 0.001 {
                    (dx / distance, dy / distance)
                } else {
                    (0.0, 0.0)
                };
                let sample = sample_bilinear(raw, width, height, px - ux * shift, py - uy * shift);
                // A soft bright/dark gleam on the ring crests reads as a water
                // surface without changing the image's alpha.
                let gleam = wave_phase.cos() * envelope * highlight;
                let mut pixel = [0u8; 4];
                for channel in 0..3 {
                    pixel[channel] =
                        (sample[channel] as f32 + gleam).clamp(0.0, 255.0).round() as u8;
                }
                pixel[3] = sample[3];
                row[x * 4..x * 4 + 4].copy_from_slice(&pixel);
            }
        });

    Some(output)
}

fn lens_image(base: &RgbaImage, motion: &ResolvedMotion, t: f64) -> Option<RgbaImage> {
    let width = base.width() as usize;
    let height = base.height() as usize;
    if width == 0 || height == 0 {
        return None;
    }
    let shorter = width.min(height) as f32;
    let radius = (motion.radius * shorter).max(1.0);
    let radius_squared = radius * radius;
    let magnification = motion.magnification * motion.strength;
    let phase = (t * motion.speed * TAU + seed_phase(motion.seed) as f64).rem_euclid(TAU) as f32;
    let canvas_width = width as f32;
    let canvas_height = height as f32;
    let centre_x = canvas_width * 0.5 + (canvas_width * 0.5 - radius).max(0.0) * phase.cos();
    let centre_y = canvas_height * 0.5 + (canvas_height * 0.5 - radius).max(0.0) * phase.sin();
    let raw = base.as_raw();
    let mut output = RgbaImage::new(width as u32, height as u32);

    output
        .as_mut()
        .par_chunks_exact_mut(width * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let py = y as f32 + 0.5;
            for x in 0..width {
                let px = x as f32 + 0.5;
                let dx = px - centre_x;
                let dy = py - centre_y;
                let distance_squared = dx * dx + dy * dy;
                if distance_squared >= radius_squared {
                    let offset = (y * width + x) * 4;
                    row[x * 4..x * 4 + 4].copy_from_slice(&raw[offset..offset + 4]);
                    continue;
                }

                let distance = distance_squared.sqrt();
                let normalised = distance / radius;
                let falloff = (1.0 - normalised * normalised).max(0.0);
                let falloff = falloff * falloff;
                let factor = (1.0 + magnification * falloff).max(0.01);
                let sample = sample_bilinear(
                    raw,
                    width,
                    height,
                    centre_x + dx / factor,
                    centre_y + dy / factor,
                );

                // A soft glassy rim: brighter toward the upper-left light.
                let (nx, ny) = if distance > 0.001 {
                    (dx / distance, dy / distance)
                } else {
                    (0.0, 0.0)
                };
                let rim = normalised.powi(6);
                let light = (-nx - ny) * std::f32::consts::FRAC_1_SQRT_2;
                let adjustment = (light * 55.0 * motion.strength * rim).clamp(-90.0, 90.0);
                let mut pixel = [0u8; 4];
                for channel in 0..3 {
                    pixel[channel] = (sample[channel] as f32 + adjustment)
                        .clamp(0.0, 255.0)
                        .round() as u8;
                }
                pixel[3] = sample[3];
                row[x * 4..x * 4 + 4].copy_from_slice(&pixel);
            }
        });

    Some(output)
}

fn shimmer_image(base: &RgbaImage, motion: &ResolvedMotion, t: f64) -> Option<RgbaImage> {
    let width = base.width() as usize;
    let height = base.height() as usize;
    if width == 0 || height == 0 {
        return None;
    }
    let angle = motion.degrees.to_radians();
    let (dir_x, dir_y) = (angle.cos(), angle.sin());
    let corners = [
        (0.5, 0.5),
        (width as f32 - 0.5, 0.5),
        (0.5, height as f32 - 0.5),
        (width as f32 - 0.5, height as f32 - 0.5),
    ];
    let mut min_projection = f32::INFINITY;
    let mut max_projection = f32::NEG_INFINITY;
    for (x, y) in corners {
        let projection = x * dir_x + y * dir_y;
        min_projection = min_projection.min(projection);
        max_projection = max_projection.max(projection);
    }
    let extent = (max_projection - min_projection).max(1.0);
    let band_width = (motion.width * extent).max(1.0);
    let offset = random_fraction(motion.seed);
    let cycle = (t * motion.speed + offset).rem_euclid(1.0) as f32;
    let centre = min_projection - band_width + cycle * (extent + 2.0 * band_width);
    let opacity = (0.65 * motion.strength).clamp(0.0, 1.0);
    let raw = base.as_raw();

    if opacity <= 0.0 {
        return None;
    }

    let mut output = RgbaImage::new(width as u32, height as u32);
    output
        .as_mut()
        .par_chunks_exact_mut(width * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let py = y as f32 + 0.5;
            for x in 0..width {
                let source_offset = (y * width + x) * 4;
                let source = &raw[source_offset..source_offset + 4];
                let px = x as f32 + 0.5;
                let projection = px * dir_x + py * dir_y;
                let distance = (projection - centre).abs();
                if distance >= band_width {
                    row[x * 4..x * 4 + 4].copy_from_slice(source);
                    continue;
                }
                let edge = 1.0 - distance / band_width;
                let shape = edge * edge * (3.0 - 2.0 * edge);
                let amount = (shape * opacity).clamp(0.0, 1.0);
                for channel in 0..3 {
                    let value = source[channel] as f32;
                    row[x * 4 + channel] =
                        (value + (255.0 - value) * amount).round().clamp(0.0, 255.0) as u8;
                }
                row[x * 4 + 3] = source[3];
            }
        });

    Some(output)
}

/// Bilinear sample using pixel-centre continuous coordinates, clamped at the
/// image edges so the rectangle stays fully covered.
fn sample_bilinear(raw: &[u8], width: usize, height: usize, x: f32, y: f32) -> [u8; 4] {
    let x = x.clamp(0.5, width as f32 - 0.5) - 0.5;
    let y = y.clamp(0.5, height as f32 - 0.5) - 0.5;
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;

    let index = |px: usize, py: usize| (py * width + px) * 4;
    let p00 = &raw[index(x0, y0)..index(x0, y0) + 4];
    let p10 = &raw[index(x1, y0)..index(x1, y0) + 4];
    let p01 = &raw[index(x0, y1)..index(x0, y1) + 4];
    let p11 = &raw[index(x1, y1)..index(x1, y1) + 4];

    let mut result = [0u8; 4];
    for channel in 0..4 {
        let top = p00[channel] as f32 * (1.0 - fx) + p10[channel] as f32 * fx;
        let bottom = p01[channel] as f32 * (1.0 - fx) + p11[channel] as f32 * fx;
        result[channel] = (top * (1.0 - fy) + bottom * fy).round().clamp(0.0, 255.0) as u8;
    }
    result
}

fn seed_phase(seed: u64) -> f32 {
    (random_fraction(seed) * TAU) as f32
}

fn random_fraction(seed: u64) -> f64 {
    let mut value = seed.wrapping_add(0x9e3779b97f4a7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((value ^ (value >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn patterned(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| {
            Rgba([
                (x * 7 % 256) as u8,
                (y * 5 % 256) as u8,
                ((x + y) * 3 % 256) as u8,
                255,
            ])
        })
    }

    fn motion(kind: MotionKind) -> ResolvedMotion {
        ResolvedMotion {
            kind,
            seed: 7,
            ..ResolvedMotion::default()
        }
    }

    #[test]
    fn wave_moves_over_time_is_seeded_and_keeps_dimensions() {
        let base = patterned(64, 48);
        let wave = motion(MotionKind::Wave);
        let first = apply_pixels(&base, &wave, 0.0).unwrap();
        let second = apply_pixels(&base, &wave, 0.25).unwrap();
        assert_eq!(first.dimensions(), base.dimensions());
        assert_eq!(first, apply_pixels(&base, &wave, 0.0).unwrap());
        assert_ne!(first, second);
        assert_ne!(first, base);
        let mut other = wave;
        other.seed = 99;
        assert_ne!(first, apply_pixels(&base, &other, 0.0).unwrap());
        other.amplitude = 0.0;
        assert!(apply_pixels(&base, &other, 0.0).is_none());
        assert!(apply_pixels(&base, &motion(MotionKind::None), 0.0).is_none());
    }

    #[test]
    fn wave_radius_leaves_the_center_clear_and_animates_outside() {
        let base = patterned(80, 60);
        let mut wave = motion(MotionKind::Wave);
        wave.radius = 0.4;
        let masked = apply_pixels(&base, &wave, 0.0).unwrap();
        assert_eq!(masked.dimensions(), base.dimensions());

        let shorter = 60.0_f32;
        let radius = wave.radius * shorter;
        let (centre_x, centre_y) = (40.0_f32, 30.0_f32);
        let mut moved_outside = false;
        for y in 0..base.height() {
            for x in 0..base.width() {
                let dx = x as f32 + 0.5 - centre_x;
                let dy = y as f32 + 0.5 - centre_y;
                let inside = dx * dx + dy * dy <= radius * radius;
                let original = base.get_pixel(x, y);
                let result = masked.get_pixel(x, y);
                if inside {
                    assert_eq!(result, original, "pixel ({x}, {y}) inside radius moved");
                } else if result != original {
                    moved_outside = true;
                }
            }
        }
        assert!(
            moved_outside,
            "wave should still move pixels outside radius"
        );

        let mut wider = wave;
        wider.radius = 0.8;
        assert_ne!(masked, apply_pixels(&base, &wider, 0.0).unwrap());

        let mut disabled = wave;
        disabled.radius = 0.0;
        let full = apply_pixels(&base, &disabled, 0.0).unwrap();
        assert!(full.pixels().zip(base.pixels()).any(|(a, b)| a != b));
        assert_ne!(full, masked);
    }

    #[test]
    fn wave_clear_radius_position_moves_the_untouched_area() {
        let base = patterned(80, 60);
        let mut wave = motion(MotionKind::Wave);
        wave.radius = 0.4;
        let centered = apply_pixels(&base, &wave, 0.0).unwrap();

        wave.position = WatermarkPosition::TopLeft;
        let corner = apply_pixels(&base, &wave, 0.0).unwrap();
        assert_ne!(corner, centered);

        let radius = wave.radius * 60.0;
        let mut moved = false;
        for y in 0..base.height() {
            for x in 0..base.width() {
                let distance = (x as f32 + 0.5).hypot(y as f32 + 0.5);
                let original = base.get_pixel(x, y);
                let result = corner.get_pixel(x, y);
                if distance <= radius {
                    assert_eq!(
                        result, original,
                        "pixel ({x}, {y}) inside top-left radius moved"
                    );
                } else if result != original {
                    moved = true;
                }
            }
        }
        assert!(moved, "wave should still animate outside the corner radius");
        assert_ne!(
            corner.get_pixel(40, 30),
            centered.get_pixel(40, 30),
            "moving the clear circle should animate the image center"
        );
    }

    #[test]
    fn wave_clear_radius_coordinates_override_the_anchor_per_axis() {
        let base = patterned(80, 60);
        let mut wave = motion(MotionKind::Wave);
        wave.radius = 0.4;
        let centered = apply_pixels(&base, &wave, 0.0).unwrap();

        // The center anchor is (40, 30) on an 80x60 image. Explicit
        // coordinates reach the same position even with a corner anchor.
        wave.position = WatermarkPosition::TopLeft;
        wave.x = Some(40.0);
        wave.y = Some(30.0);
        assert_eq!(apply_pixels(&base, &wave, 0.0).unwrap(), centered);

        // An X coordinate overrides only the horizontal axis: TopLeft with
        // x = 40 matches TopCenter with its default anchor.
        wave.y = None;
        let x_only = apply_pixels(&base, &wave, 0.0).unwrap();
        let mut top_center = motion(MotionKind::Wave);
        top_center.radius = 0.4;
        top_center.position = WatermarkPosition::TopCenter;
        assert_eq!(x_only, apply_pixels(&base, &top_center, 0.0).unwrap());
        assert_ne!(x_only, centered);
    }

    #[test]
    fn ripple_is_seeded_animates_over_time_and_preserves_alpha() {
        let base = RgbaImage::from_fn(96, 72, |x, y| {
            Rgba([
                (x * 7 % 256) as u8,
                (y * 5 % 256) as u8,
                ((x + y) * 3 % 256) as u8,
                180,
            ])
        });
        let ripple = motion(MotionKind::Ripple);
        let first = apply_pixels(&base, &ripple, 0.0).unwrap();
        let second = apply_pixels(&base, &ripple, 0.25).unwrap();
        assert_eq!(first.dimensions(), base.dimensions());
        assert_eq!(first, apply_pixels(&base, &ripple, 0.0).unwrap());
        assert_ne!(first, second);
        assert_ne!(first, base);
        assert!(first.pixels().all(|pixel| pixel[3] == 180));
        let mut other = ripple;
        other.seed = 99;
        assert_ne!(first, apply_pixels(&base, &other, 0.0).unwrap());
        other.amplitude = 0.0;
        assert!(apply_pixels(&base, &other, 0.0).is_none());
    }

    #[test]
    fn ripple_reach_clips_the_rings_and_centre_follows_anchor_and_coordinates() {
        let base = patterned(80, 60);
        let mut ripple = motion(MotionKind::Ripple);
        ripple.radius = 0.4;
        let centered = apply_pixels(&base, &ripple, 0.0).unwrap();
        assert_eq!(centered.dimensions(), base.dimensions());

        let reach = ripple.radius * 60.0;
        let mut moved_inside = false;
        for (x, y, pixel) in centered.enumerate_pixels() {
            let distance = (x as f32 + 0.5 - 40.0).hypot(y as f32 + 0.5 - 30.0);
            if distance >= reach {
                assert_eq!(
                    pixel,
                    base.get_pixel(x, y),
                    "pixel ({x}, {y}) beyond ripple reach moved"
                );
            } else if *pixel != *base.get_pixel(x, y) {
                moved_inside = true;
            }
        }
        assert!(
            moved_inside,
            "ripple should animate pixels inside its reach"
        );

        let mut wider = ripple;
        wider.radius = 0.9;
        assert_ne!(centered, apply_pixels(&base, &wider, 0.0).unwrap());

        ripple.position = WatermarkPosition::TopLeft;
        let corner = apply_pixels(&base, &ripple, 0.0).unwrap();
        let mut moved_corner = false;
        for (x, y, pixel) in corner.enumerate_pixels() {
            let distance = (x as f32 + 0.5).hypot(y as f32 + 0.5);
            if distance >= reach {
                assert_eq!(
                    pixel,
                    base.get_pixel(x, y),
                    "pixel ({x}, {y}) beyond top-left ripple reach moved"
                );
            } else if *pixel != *base.get_pixel(x, y) {
                moved_corner = true;
            }
        }
        assert!(moved_corner);
        assert_ne!(corner, centered);

        ripple.position = WatermarkPosition::TopLeft;
        ripple.x = Some(40.0);
        ripple.y = Some(30.0);
        assert_eq!(apply_pixels(&base, &ripple, 0.0).unwrap(), centered);

        ripple.y = None;
        let x_only = apply_pixels(&base, &ripple, 0.0).unwrap();
        let mut top_center = motion(MotionKind::Ripple);
        top_center.radius = 0.4;
        top_center.position = WatermarkPosition::TopCenter;
        assert_eq!(x_only, apply_pixels(&base, &top_center, 0.0).unwrap());
        assert_ne!(x_only, centered);
    }

    #[test]
    fn lens_sweeps_and_magnifies_without_changing_size() {
        let base = patterned(80, 60);
        let lens = motion(MotionKind::Lens);
        let first = apply_pixels(&base, &lens, 0.0).unwrap();
        let later = apply_pixels(&base, &lens, 1.0).unwrap();
        assert_eq!(first.dimensions(), base.dimensions());
        assert_eq!(first, apply_pixels(&base, &lens, 0.0).unwrap());
        assert_ne!(first, base);
        assert_ne!(first, later);
        let mut other = lens;
        other.seed = 1234;
        assert_ne!(first, apply_pixels(&base, &other, 0.0).unwrap());
        // Pixels outside the lens are unchanged.
        let shorter = 60.0_f32;
        let radius = lens.radius * shorter;
        let phase = seed_phase(lens.seed);
        let centre_x = 80.0 * 0.5 + (80.0 * 0.5 - radius) * phase.cos();
        let centre_y = 60.0 * 0.5 + (60.0 * 0.5 - radius) * phase.sin();
        let far_x = if centre_x > 40.0 { 1 } else { 78 };
        let far_y = if centre_y > 30.0 { 1 } else { 58 };
        assert_eq!(first.get_pixel(far_x, far_y), base.get_pixel(far_x, far_y));
    }

    #[test]
    fn shimmer_passes_a_bright_band_and_preserves_alpha() {
        let base = RgbaImage::from_pixel(40, 40, Rgba([50, 60, 70, 180]));
        let shimmer = motion(MotionKind::Shimmer);
        let brightest = (0..30)
            .map(|step| apply_pixels(&base, &shimmer, step as f64 * 0.05).unwrap())
            .max_by_key(|frame| frame.pixels().map(|pixel| pixel[0]).max().unwrap())
            .unwrap();
        assert!(brightest.pixels().any(|pixel| pixel[0] > 50));
        assert!(brightest.pixels().all(|pixel| pixel[3] == 180));
        let frames: Vec<_> = (0..6)
            .map(|step| apply_pixels(&base, &shimmer, step as f64 * 0.3).unwrap())
            .collect();
        assert!(frames.windows(2).any(|pair| pair[0] != pair[1]));
        let mut other = shimmer;
        other.speed = 0.0;
        let still_a = apply_pixels(&base, &other, 0.0).unwrap();
        let still_b = apply_pixels(&base, &other, 5.0).unwrap();
        assert_eq!(still_a, still_b);
        other.strength = 0.0;
        assert!(apply_pixels(&base, &other, 0.0).is_none());
    }

    #[test]
    fn ken_burns_pans_and_zooms_monotonically_across_the_slot() {
        let ken = motion(MotionKind::KenBurns);
        let start = transform(&ken, 200, 100, 0.0, 4.0);
        let middle = transform(&ken, 200, 100, 2.0, 4.0);
        let end = transform(&ken, 200, 100, 4.0, 4.0);
        assert_eq!(start.scale, 1.0);
        assert!(start.scale < middle.scale && middle.scale < end.scale);
        assert!(start.offset_x < 0.0 && start.offset_x < middle.offset_x);
        assert!(middle.offset_x < end.offset_x && end.offset_x > 0.0);
        assert_eq!(end.offset_y, 0.0);
        assert_eq!(end.rotation_deg, 0.0);
        let mut up = ken;
        up.direction = Direction::Up;
        let start = transform(&up, 200, 100, 0.0, 4.0);
        let end = transform(&up, 200, 100, 4.0, 4.0);
        assert!(start.offset_y > 0.0 && end.offset_y < 0.0);
        assert_eq!(start.offset_x, 0.0);
        assert_eq!(
            transform(&motion(MotionKind::None), 200, 100, 1.0, 4.0),
            MotionTransform::default()
        );
    }

    #[test]
    fn float_is_periodic_seeded_and_scales_with_strength() {
        let float = motion(MotionKind::Float);
        let period = 1.0 / float.speed;
        let start = transform(&float, 200, 100, 0.0, 3.0);
        let quarter = transform(&float, 200, 100, period * 0.25, 3.0);
        let repeat = transform(&float, 200, 100, period, 3.0);
        assert!((start.scale - repeat.scale).abs() < 1e-5);
        assert!((start.offset_x - repeat.offset_x).abs() < 1e-4);
        assert!((start.offset_y - repeat.offset_y).abs() < 1e-4);
        assert!((start.rotation_deg - repeat.rotation_deg).abs() < 1e-4);
        assert_ne!(start, quarter);
        assert!(start.scale >= 1.0 && quarter.scale >= 1.0);

        let mut different = float;
        different.seed = 99;
        assert_ne!(start, transform(&different, 200, 100, 0.0, 3.0));
        let mut weak = float;
        weak.strength = 0.5;
        let weak_sample = transform(&weak, 200, 100, period * 0.25, 3.0);
        assert!((weak_sample.offset_x - quarter.offset_x * 0.5).abs() < 1e-4);
        let mut off = float;
        off.strength = 0.0;
        assert_eq!(
            transform(&off, 200, 100, 1.0, 3.0),
            MotionTransform::default()
        );
    }
}
