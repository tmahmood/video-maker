//! Continuous (ambient) image motion.
//!
//! Unlike entry/exit animations, motion is independent of the image's reveal
//! transforms. By default it runs for the whole image slot; an optional
//! `start`/`duration` window places it inside the slot. Geometric motions
//! (`ken-burns` and `float`) produce a transform that is composed with the
//! animation state, while pixel motions (`wave`, `ripple`, `lens`, `shimmer`
//! and `confetti`) resample, shade, blur or overlay the fitted image once per
//! frame.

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
        MotionKind::Ripple if motion.ripple_multi => multi_ripple_image(base, motion, t),
        MotionKind::Ripple => ripple_image(base, motion, t),
        MotionKind::Lens => lens_image(base, motion, t),
        MotionKind::Shimmer => shimmer_image(base, motion, t),
        MotionKind::Confetti => confetti_image(base, motion, t),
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

fn clear_attenuation(px: f32, py: f32, centre: (f32, f32), clear_radius: f32, feather: f32) -> f32 {
    if clear_radius <= 0.0 {
        return 1.0;
    }
    let distance = (px - centre.0).hypot(py - centre.1);
    if distance <= clear_radius {
        return 0.0;
    }
    let edge = ((distance - clear_radius) / feather).clamp(0.0, 1.0);
    edge * edge * (3.0 - 2.0 * edge)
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
    let clear_radius = motion.clear_radius * shorter;
    let feather = (clear_radius * 0.25).max(1.0);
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
                let offset = (y * width + x) * 4;
                let attenuation =
                    clear_attenuation(px, py, (centre_x, centre_y), clear_radius, feather);
                if attenuation <= 0.0 {
                    row[x * 4..x * 4 + 4].copy_from_slice(&raw[offset..offset + 4]);
                    continue;
                }
                let dx = px - centre_x;
                let dy = py - centre_y;
                let distance = (dx * dx + dy * dy).sqrt();
                if distance >= reach {
                    row[x * 4..x * 4 + 4].copy_from_slice(&raw[offset..offset + 4]);
                    continue;
                }
                let falloff = 1.0 - distance / reach;
                let envelope = falloff * falloff;
                let wave_phase = distance * wave_number - phase;
                let shift = wave_phase.sin() * amplitude * envelope * attenuation;
                let (ux, uy) = if distance > 0.001 {
                    (dx / distance, dy / distance)
                } else {
                    (0.0, 0.0)
                };
                let sample = sample_bilinear(raw, width, height, px - ux * shift, py - uy * shift);
                // A soft bright/dark gleam on the ring crests reads as a water
                // surface without changing the image's alpha.
                let gleam = wave_phase.cos() * envelope * highlight * attenuation;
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

const RIPPLE_STREAM_COUNT: u64 = 0x01;
const RIPPLE_STREAM_SHUFFLE: u64 = 0x02;
const RIPPLE_STREAM_ORDER: u64 = 0x03;
const RIPPLE_STREAM_PHASE: u64 = 0x04;
const RIPPLE_STREAM_ACTIVE: u64 = 0x05;
const RIPPLE_STREAM_JITTER_X: u64 = 0x06;
const RIPPLE_STREAM_JITTER_Y: u64 = 0x07;
const RIPPLE_STREAM_FALLBACK_X: u64 = 0x08;
const RIPPLE_STREAM_FALLBACK_Y: u64 = 0x09;

#[derive(Debug, Clone, Copy, PartialEq)]
struct RippleSource {
    centre: (f32, f32),
    phase: f32,
    start: f64,
    active: f64,
}

impl RippleSource {
    fn envelope(&self, t: f64, period: f64) -> f32 {
        if period <= 0.0 {
            return 1.0;
        }
        let local = (t - self.start).rem_euclid(period);
        if local >= self.active {
            return 0.0;
        }
        let u = (local / self.active) as f32;
        let s = (std::f32::consts::PI * u).sin();
        s * s
    }
}

fn random_unit(seed: u64, index: u64, stream: u64) -> f32 {
    let mixed =
        seed ^ index.wrapping_mul(0x9e3779b97f4a7c15) ^ stream.wrapping_mul(0xbf58476d1ce4e5b9);
    random_fraction(mixed) as f32
}

fn shuffled_indices(count: usize, seed: u64, stream: u64) -> Vec<usize> {
    let mut values: Vec<usize> = (0..count).collect();
    for i in (1..count).rev() {
        let roll = random_unit(seed, i as u64, stream);
        let j = ((roll * (i + 1) as f32).floor() as usize).min(i);
        values.swap(i, j);
    }
    values
}

fn ripple_source_count(motion: &ResolvedMotion) -> usize {
    let min = motion.ripple_count_min.max(1);
    let max = motion.ripple_count_max.max(min);
    if min == max {
        return min as usize;
    }
    let span = (max - min + 1) as u64;
    let draw = (random_fraction(motion.seed ^ RIPPLE_STREAM_COUNT) * span as f64)
        .floor()
        .min((span - 1) as f64) as u64;
    (min as u64 + draw) as usize
}

fn ripple_centres(
    count: usize,
    width: f32,
    height: f32,
    clear_centre: (f32, f32),
    clear_radius: f32,
    seed: u64,
) -> Vec<(f32, f32)> {
    let mut centres = Vec::with_capacity(count);
    let blocked = |x: f32, y: f32| {
        if clear_radius <= 0.0 {
            return false;
        }
        let dx = x - clear_centre.0;
        let dy = y - clear_centre.1;
        dx * dx + dy * dy <= clear_radius * clear_radius
    };
    let aspect = (width / height.max(1.0)).max(0.01);
    let target = count.saturating_mul(2).max(1);
    let cols = ((target as f32 * aspect).sqrt().ceil() as usize).max(1);
    let rows = target.div_ceil(cols);
    let cells = (cols * rows).max(1);
    for cell in shuffled_indices(cells, seed, RIPPLE_STREAM_SHUFFLE) {
        if centres.len() >= count {
            break;
        }
        let col = cell % cols;
        let row = cell / cols;
        for attempt in 0..8u64 {
            let jitter_x = random_unit(seed, cell as u64 * 8 + attempt, RIPPLE_STREAM_JITTER_X);
            let jitter_y = random_unit(seed, cell as u64 * 8 + attempt, RIPPLE_STREAM_JITTER_Y);
            let x = (col as f32 + 0.15 + 0.7 * jitter_x) * width / cols as f32;
            let y = (row as f32 + 0.15 + 0.7 * jitter_y) * height / rows as f32;
            if !blocked(x, y) {
                centres.push((x, y));
                break;
            }
        }
    }
    let mut attempt = 0u64;
    while centres.len() < count && attempt < (count as u64).saturating_mul(200) {
        let x = (0.04 + 0.92 * random_unit(seed, attempt, RIPPLE_STREAM_FALLBACK_X)) * width;
        let y = (0.04 + 0.92 * random_unit(seed, attempt, RIPPLE_STREAM_FALLBACK_Y)) * height;
        if !blocked(x, y) {
            centres.push((x, y));
        }
        attempt += 1;
    }
    centres
}

fn ripple_sources(motion: &ResolvedMotion, width: usize, height: usize) -> Vec<RippleSource> {
    let count = ripple_source_count(motion);
    let shorter = width.min(height) as f32;
    let clear_centre = anchor_centre(motion, width, height);
    let clear_radius = motion.clear_radius * shorter;
    let centres = ripple_centres(
        count,
        width as f32,
        height as f32,
        clear_centre,
        clear_radius,
        motion.seed,
    );
    let source_count = centres.len();
    if source_count == 0 {
        return Vec::new();
    }
    let slots = shuffled_indices(source_count, motion.seed, RIPPLE_STREAM_ORDER);
    let period = if motion.speed > 0.0 {
        1.0 / motion.speed
    } else {
        0.0
    };
    centres
        .into_iter()
        .enumerate()
        .map(|(index, centre)| {
            let phase =
                std::f32::consts::TAU * random_unit(motion.seed, index as u64, RIPPLE_STREAM_PHASE);
            let slot = slots[index];
            let start = if period > 0.0 {
                (slot as f64 + 0.5) / source_count as f64 * period
            } else {
                0.0
            };
            let active = if period > 0.0 {
                period
                    * (0.55
                        + 0.25
                            * random_unit(motion.seed, index as u64, RIPPLE_STREAM_ACTIVE) as f64)
            } else {
                0.0
            };
            RippleSource {
                centre,
                phase,
                start,
                active,
            }
        })
        .collect()
}

fn multi_ripple_image(base: &RgbaImage, motion: &ResolvedMotion, t: f64) -> Option<RgbaImage> {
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
    let reach = (motion.radius * shorter).max(1.0);
    let reach_squared = reach * reach;
    let (clear_x, clear_y) = anchor_centre(motion, width, height);
    let clear_radius = motion.clear_radius * shorter;
    let feather = (clear_radius * 0.25).max(1.0);
    let period = if motion.speed > 0.0 {
        1.0 / motion.speed
    } else {
        0.0
    };
    let active: Vec<(RippleSource, f32)> = ripple_sources(motion, width, height)
        .into_iter()
        .filter_map(|source| {
            let envelope = source.envelope(t, period);
            (envelope > 0.0).then_some((source, envelope))
        })
        .collect();
    if active.is_empty() {
        return None;
    }
    let phase_time = (t * motion.speed * TAU) as f32;
    let highlight =
        (motion.strength * 60.0).clamp(0.0, 180.0) / (active.len() as f32).sqrt().max(1.0);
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
                let offset = (y * width + x) * 4;
                let attenuation =
                    clear_attenuation(px, py, (clear_x, clear_y), clear_radius, feather);
                if attenuation <= 0.0 {
                    row[x * 4..x * 4 + 4].copy_from_slice(&raw[offset..offset + 4]);
                    continue;
                }
                let mut shift_x = 0.0f32;
                let mut shift_y = 0.0f32;
                let mut gleam = 0.0f32;
                let mut touched = false;
                for (source, envelope) in &active {
                    let dx = px - source.centre.0;
                    let dy = py - source.centre.1;
                    let distance_squared = dx * dx + dy * dy;
                    if distance_squared >= reach_squared {
                        continue;
                    }
                    let distance = distance_squared.sqrt();
                    let falloff = 1.0 - distance / reach;
                    let spatial = falloff * falloff * envelope;
                    let wave_phase = distance * wave_number - phase_time + source.phase;
                    let shift = wave_phase.sin() * amplitude * spatial;
                    let (ux, uy) = if distance > 0.001 {
                        (dx / distance, dy / distance)
                    } else {
                        (0.0, 0.0)
                    };
                    shift_x += ux * shift;
                    shift_y += uy * shift;
                    gleam += wave_phase.cos() * spatial * highlight;
                    touched = true;
                }
                if !touched {
                    row[x * 4..x * 4 + 4].copy_from_slice(&raw[offset..offset + 4]);
                    continue;
                }
                let shift_x = shift_x * attenuation;
                let shift_y = shift_y * attenuation;
                let gleam = gleam * attenuation;
                let sample = sample_bilinear(raw, width, height, px - shift_x, py - shift_y);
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
    let sigma = motion.shimmer_blur * motion.strength;
    if sigma <= 0.05 {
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
    let amount_scale = motion.strength.clamp(0.0, 1.0);
    let blurred = image::imageops::fast_blur(base, sigma);
    let raw = base.as_raw();
    let blurred_raw = blurred.as_raw();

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
                if distance >= band_width || amount_scale <= 0.0 {
                    row[x * 4..x * 4 + 4].copy_from_slice(source);
                    continue;
                }
                let edge = 1.0 - distance / band_width;
                let shape = edge * edge * (3.0 - 2.0 * edge);
                let amount = (shape * amount_scale).clamp(0.0, 1.0);
                for channel in 0..3 {
                    let sharp = f32::from(source[channel]);
                    let soft = f32::from(blurred_raw[source_offset + channel]);
                    row[x * 4 + channel] =
                        (sharp + (soft - sharp) * amount).round().clamp(0.0, 255.0) as u8;
                }
                row[x * 4 + 3] = source[3];
            }
        });

    Some(output)
}

const CONFETTI_X: u64 = 0x10;
const CONFETTI_Y: u64 = 0x11;
const CONFETTI_FALL: u64 = 0x12;
const CONFETTI_LONG: u64 = 0x13;
const CONFETTI_SHORT: u64 = 0x14;
const CONFETTI_SWAY: u64 = 0x15;
const CONFETTI_SWAY_RATE: u64 = 0x16;
const CONFETTI_PHASE: u64 = 0x17;
const CONFETTI_ROTATION: u64 = 0x18;
const CONFETTI_SPIN: u64 = 0x19;
const CONFETTI_FLIP: u64 = 0x1a;
const CONFETTI_FLIP_RATE: u64 = 0x1b;
const CONFETTI_COLOR: u64 = 0x1c;

fn confetti_image(base: &RgbaImage, motion: &ResolvedMotion, t: f64) -> Option<RgbaImage> {
    let width = base.width() as usize;
    let height = base.height() as usize;
    if width == 0 || height == 0 || motion.confetti_count == 0 || motion.confetti_colors.is_empty()
    {
        return None;
    }
    let shorter = width.min(height) as f32;
    let unit = (motion.confetti_size * shorter).max(1.0) * motion.strength;
    if !unit.is_finite() || unit < 0.01 {
        return None;
    }
    let width_f = width as f32;
    let height_f = height as f32;
    let margin = unit;
    let travel = height_f + 2.0 * margin;
    let clock = t * motion.speed;
    let palette = &motion.confetti_colors;
    let palette_len = palette.len();
    let mut output = base.clone();
    let raw = output.as_mut();

    for index in 0..u64::from(motion.confetti_count) {
        let rand = |stream| random_unit(motion.seed, index, stream);
        let base_x = rand(CONFETTI_X) * width_f;
        let y_phase = rand(CONFETTI_Y);
        let fall_rate = 0.65 + 0.7 * rand(CONFETTI_FALL);
        let long_side = unit * (0.65 + 0.5 * rand(CONFETTI_LONG));
        let short_side = long_side * (0.35 + 0.25 * rand(CONFETTI_SHORT));
        let sway = unit * (0.5 + 0.9 * rand(CONFETTI_SWAY));
        let sway_rate = 0.4 + 1.2 * rand(CONFETTI_SWAY_RATE);
        let phase = rand(CONFETTI_PHASE) * std::f32::consts::TAU;
        let base_angle = rand(CONFETTI_ROTATION) * std::f32::consts::TAU;
        let spin = (rand(CONFETTI_SPIN) - 0.5) * 2.4;
        let flip_phase = rand(CONFETTI_FLIP) * std::f32::consts::TAU;
        let flip_rate = 0.6 + rand(CONFETTI_FLIP_RATE);
        let colour =
            palette[((rand(CONFETTI_COLOR) * palette_len as f32) as usize).min(palette_len - 1)];

        let fall = (f64::from(y_phase) + clock * f64::from(fall_rate)).rem_euclid(1.0) as f32;
        let centre_y = fall * travel - margin;
        let centre_x =
            base_x + sway * (clock * TAU * f64::from(sway_rate) + f64::from(phase)).sin() as f32;
        let angle = base_angle + (clock * TAU * f64::from(spin)) as f32;
        let flip = ((clock * TAU * f64::from(flip_rate) + f64::from(flip_phase)).cos() as f32)
            .abs()
            .max(0.08);
        let half_width = long_side * 0.5 * flip;
        let half_height = short_side * 0.5;
        let radius = (long_side * 0.5).hypot(short_side * 0.5);
        if centre_y + radius < 0.0
            || centre_y - radius > height_f
            || centre_x + radius < 0.0
            || centre_x - radius > width_f
        {
            continue;
        }

        let min_x = (centre_x - radius).floor().max(0.0) as usize;
        let max_x = ((centre_x + radius).ceil() as usize).min(width - 1);
        let min_y = (centre_y - radius).floor().max(0.0) as usize;
        let max_y = ((centre_y + radius).ceil() as usize).min(height - 1);
        if min_x > max_x || min_y > max_y {
            continue;
        }
        let (sin, cos) = angle.sin_cos();
        let alpha_scale = (f32::from(colour[3]) / 255.0).clamp(0.0, 1.0);
        if alpha_scale <= 0.0 {
            continue;
        }
        let colour_rgb = [
            f32::from(colour[0]),
            f32::from(colour[1]),
            f32::from(colour[2]),
        ];
        for y in min_y..=max_y {
            let py = y as f32 + 0.5;
            let dy = py - centre_y;
            for x in min_x..=max_x {
                let px = x as f32 + 0.5;
                let dx = px - centre_x;
                let lx = dx * cos + dy * sin;
                let ly = -dx * sin + dy * cos;
                let edge_x = half_width - lx.abs();
                let edge_y = half_height - ly.abs();
                if edge_x <= -0.5 || edge_y <= -0.5 {
                    continue;
                }
                let coverage = (edge_x + 0.5).clamp(0.0, 1.0) * (edge_y + 0.5).clamp(0.0, 1.0);
                let alpha = alpha_scale * coverage;
                if alpha <= 0.0 {
                    continue;
                }
                let offset = (y * width + x) * 4;
                for channel in 0..3 {
                    let current = f32::from(raw[offset + channel]);
                    raw[offset + channel] =
                        (current + (colour_rgb[channel] - current) * alpha).round() as u8;
                }
            }
        }
    }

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
        let mut other = wave.clone();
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

        let mut wider = wave.clone();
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
        let mut other = ripple.clone();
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

        let mut wider = ripple.clone();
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
    fn multi_ripple_count_supports_fixed_and_seeded_random_ranges() {
        let mut fixed = motion(MotionKind::Ripple);
        fixed.ripple_multi = true;
        fixed.ripple_count_min = 5;
        fixed.ripple_count_max = 5;
        assert_eq!(ripple_source_count(&fixed), 5);

        let mut ranged = motion(MotionKind::Ripple);
        ranged.ripple_multi = true;
        ranged.ripple_count_min = 2;
        ranged.ripple_count_max = 5;
        let mut seen = std::collections::BTreeSet::new();
        for seed in 0..32u64 {
            ranged.seed = seed;
            let count = ripple_source_count(&ranged);
            assert!((2..=5).contains(&count));
            assert_eq!(count, ripple_source_count(&ranged));
            seen.insert(count);
        }
        assert!(seen.len() > 1, "range should produce random counts");
        assert_eq!(ripple_source_count(&motion(MotionKind::Ripple)), 1);
    }

    #[test]
    fn multi_ripple_spreads_centres_and_avoids_the_clear_area() {
        let width = 80.0f32;
        let height = 60.0f32;
        let clear_centre = (40.0, 30.0);
        let clear_radius = 15.0;
        let centres = ripple_centres(6, width, height, clear_centre, clear_radius, 42);
        assert_eq!(centres.len(), 6);
        assert_eq!(
            centres,
            ripple_centres(6, width, height, clear_centre, clear_radius, 42)
        );
        assert_ne!(
            centres,
            ripple_centres(6, width, height, clear_centre, clear_radius, 43)
        );
        for &(x, y) in &centres {
            let distance = (x - clear_centre.0).hypot(y - clear_centre.1);
            assert!(
                distance > clear_radius,
                "source at ({x}, {y}) in clear area"
            );
        }
        let min_x = centres.iter().map(|c| c.0).fold(f32::INFINITY, f32::min);
        let max_x = centres
            .iter()
            .map(|c| c.0)
            .fold(f32::NEG_INFINITY, f32::max);
        let min_y = centres.iter().map(|c| c.1).fold(f32::INFINITY, f32::min);
        let max_y = centres
            .iter()
            .map(|c| c.1)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(max_x - min_x > width * 0.5, "sources should span the width");
        assert!(
            max_y - min_y > height * 0.5,
            "sources should span the height"
        );

        let mut multi = motion(MotionKind::Ripple);
        multi.ripple_multi = true;
        multi.ripple_count_min = 5;
        multi.ripple_count_max = 5;
        let sources = ripple_sources(&multi, 80, 60);
        assert_eq!(sources.len(), 5);
        let mut order: Vec<(usize, f64)> = sources
            .iter()
            .enumerate()
            .map(|(index, source)| (index, source.start))
            .collect();
        order.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
        let order: Vec<usize> = order.into_iter().map(|(index, _)| index).collect();
        assert_ne!(order, (0..5).collect::<Vec<_>>());
        assert!(sources.iter().any(|source| source.start > 0.0));
    }

    #[test]
    fn multi_ripple_animates_spread_sources_but_leaves_clear_area_untouched() {
        let base = patterned(96, 72);
        let mut multi = motion(MotionKind::Ripple);
        multi.ripple_multi = true;
        multi.ripple_count_min = 4;
        multi.ripple_count_max = 4;
        multi.clear_radius = 0.25;
        multi.amplitude = 0.08;
        multi.speed = 0.5;
        multi.radius = 0.8;
        multi.seed = 11;
        let first = apply_pixels(&base, &multi, 0.6).unwrap();
        let later = apply_pixels(&base, &multi, 0.9).unwrap();
        assert_eq!(first.dimensions(), base.dimensions());
        assert_eq!(first, apply_pixels(&base, &multi, 0.6).unwrap());
        assert_ne!(first, later);
        let mut changed_outside = false;
        let clear_radius = multi.clear_radius * 72.0;
        for (x, y, pixel) in first.enumerate_pixels() {
            let distance = (x as f32 + 0.5 - 48.0).hypot(y as f32 + 0.5 - 36.0);
            if distance <= clear_radius {
                assert_eq!(
                    pixel,
                    base.get_pixel(x, y),
                    "multi-ripple pixel ({x}, {y}) inside clear radius moved"
                );
            } else if *pixel != *base.get_pixel(x, y) {
                changed_outside = true;
            }
        }
        assert!(
            changed_outside,
            "multi-ripple should animate outside clear area"
        );
        let mut single = multi.clone();
        single.ripple_multi = false;
        assert_ne!(first, apply_pixels(&base, &single, 0.6).unwrap());

        let mut other_seed = multi.clone();
        other_seed.seed = 99;
        assert_ne!(first, apply_pixels(&base, &other_seed, 0.6).unwrap());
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
        let mut other = lens.clone();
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
    fn shimmer_blurs_the_band_instead_of_adding_colour_and_preserves_alpha() {
        // A flat image cannot change when blurred, so shimmer must no longer
        // brighten it with a colour highlight.
        let flat = RgbaImage::from_pixel(40, 40, Rgba([50, 60, 70, 180]));
        let mut shimmer = motion(MotionKind::Shimmer);
        shimmer.width = 0.35;
        shimmer.speed = 0.5;
        shimmer.shimmer_blur = 12.0;
        let flat_frame = apply_pixels(&flat, &shimmer, 0.5).unwrap();
        assert_eq!(flat_frame, flat);

        let base = RgbaImage::from_fn(48, 48, |x, y| {
            let colour = if ((x / 2) + (y / 2)) % 2 == 0 {
                [20, 40, 60]
            } else {
                [200, 180, 160]
            };
            let alpha = if (x + y) % 2 == 0 { 120 } else { 220 };
            Rgba([colour[0], colour[1], colour[2], alpha])
        });
        let channel_bounds = |channel: usize| {
            base.pixels().fold((u8::MAX, u8::MIN), |(min, max), pixel| {
                (min.min(pixel.0[channel]), max.max(pixel.0[channel]))
            })
        };
        let bounds: Vec<_> = (0..3).map(channel_bounds).collect();
        let contrast = |image: &RgbaImage| -> u64 {
            let luma = |x: u32, y: u32| -> i32 {
                let pixel = image.get_pixel(x, y).0;
                i32::from(pixel[0]) + i32::from(pixel[1]) + i32::from(pixel[2])
            };
            let mut sum = 0u64;
            for y in 0..image.height() {
                for x in 0..image.width() {
                    if x + 1 < image.width() {
                        sum += (luma(x, y) - luma(x + 1, y)).unsigned_abs() as u64;
                    }
                    if y + 1 < image.height() {
                        sum += (luma(x, y) - luma(x, y + 1)).unsigned_abs() as u64;
                    }
                }
            }
            sum
        };
        let base_contrast = contrast(&base);

        let frames: Vec<_> = (0..30)
            .map(|step| apply_pixels(&base, &shimmer, step as f64 * 0.1).unwrap())
            .collect();
        assert!(frames.iter().any(|frame| frame != &base));
        assert!(frames.windows(2).any(|pair| pair[0] != pair[1]));
        let most_blurred = frames.iter().min_by_key(|frame| contrast(frame)).unwrap();
        assert!(
            contrast(most_blurred) < base_contrast,
            "blur should reduce local contrast"
        );
        for frame in &frames {
            assert_eq!(frame.dimensions(), base.dimensions());
            for (pixel, source) in frame.pixels().zip(base.pixels()) {
                assert_eq!(pixel[3], source[3], "shimmer must preserve alpha");
                for channel in 0..3 {
                    let (min, max) = bounds[channel];
                    assert!(
                        (min..=max).contains(&pixel[channel]),
                        "shimmer must blur, not add colour: {} outside {min}..={max}",
                        pixel[channel]
                    );
                }
            }
        }
        // The band never covers the whole image, so sharp pixels remain.
        assert!(most_blurred
            .pixels()
            .zip(base.pixels())
            .any(|(pixel, source)| pixel == source));
        assert!(most_blurred
            .pixels()
            .zip(base.pixels())
            .any(|(pixel, source)| pixel != source));

        assert_eq!(
            apply_pixels(&base, &shimmer, 0.5).unwrap(),
            apply_pixels(&base, &shimmer, 0.5).unwrap(),
            "shimmer must be deterministic"
        );
        let mut other_seed = shimmer.clone();
        other_seed.seed = 99;
        assert_ne!(
            apply_pixels(&base, &shimmer, 0.5).unwrap(),
            apply_pixels(&base, &other_seed, 0.5).unwrap()
        );

        let mut still = shimmer.clone();
        still.speed = 0.0;
        assert_eq!(
            apply_pixels(&base, &still, 0.0).unwrap(),
            apply_pixels(&base, &still, 5.0).unwrap()
        );

        let mut disabled = shimmer.clone();
        disabled.shimmer_blur = 0.0;
        assert!(apply_pixels(&base, &disabled, 0.5).is_none());
        disabled = shimmer.clone();
        disabled.strength = 0.0;
        assert!(apply_pixels(&base, &disabled, 0.5).is_none());
    }

    #[test]
    fn confetti_falls_sways_tumbles_and_honours_palette_and_strength() {
        let base = patterned(96, 72);
        let mut confetti = motion(MotionKind::Confetti);
        confetti.confetti_count = 40;
        confetti.confetti_size = 0.04;
        confetti.speed = 0.5;
        let first = apply_pixels(&base, &confetti, 0.25).unwrap();
        let later = apply_pixels(&base, &confetti, 0.75).unwrap();
        assert_eq!(first.dimensions(), base.dimensions());
        assert_eq!(first, apply_pixels(&base, &confetti, 0.25).unwrap());
        assert_ne!(first, base);
        assert_ne!(first, later);
        assert!(first.pixels().zip(base.pixels()).any(|(a, b)| a != b));

        // Every visible piece uses a palette colour, and confetti never changes
        // the base image's alpha channel.
        confetti.confetti_colors = vec![Rgba([255, 0, 0, 255]), Rgba([0, 255, 0, 255])];
        let palette_frame = apply_pixels(&base, &confetti, 0.25).unwrap();
        for (pixel, source) in palette_frame.pixels().zip(base.pixels()) {
            assert_eq!(pixel[3], source[3]);
            if pixel != source {
                assert!(
                    pixel[2] <= source[2],
                    "red/green confetti pixel {pixel:?} must not increase blue over {source:?}"
                );
            }
        }

        let mut other_seed = confetti.clone();
        other_seed.seed = 99;
        assert_ne!(
            palette_frame,
            apply_pixels(&base, &other_seed, 0.25).unwrap()
        );

        let mut more = confetti.clone();
        more.confetti_count = 80;
        assert_ne!(palette_frame, apply_pixels(&base, &more, 0.25).unwrap());

        let mut bigger = confetti.clone();
        bigger.confetti_size = 0.08;
        assert_ne!(palette_frame, apply_pixels(&base, &bigger, 0.25).unwrap());

        let mut still = confetti.clone();
        still.speed = 0.0;
        assert_eq!(
            apply_pixels(&base, &still, 0.0).unwrap(),
            apply_pixels(&base, &still, 5.0).unwrap()
        );

        let mut disabled = confetti.clone();
        disabled.confetti_colors.clear();
        assert!(apply_pixels(&base, &disabled, 0.5).is_none());
        disabled = confetti.clone();
        disabled.strength = 0.0;
        assert!(apply_pixels(&base, &disabled, 0.5).is_none());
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

        let mut different = float.clone();
        different.seed = 99;
        assert_ne!(start, transform(&different, 200, 100, 0.0, 3.0));
        let mut weak = float.clone();
        weak.strength = 0.5;
        let weak_sample = transform(&weak, 200, 100, period * 0.25, 3.0);
        assert!((weak_sample.offset_x - quarter.offset_x * 0.5).abs() < 1e-4);
        let mut off = float.clone();
        off.strength = 0.0;
        assert_eq!(
            transform(&off, 200, 100, 1.0, 3.0),
            MotionTransform::default()
        );
    }
}
