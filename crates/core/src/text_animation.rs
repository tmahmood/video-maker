//! Animated text overlay rendering.
//!
//! Unlike entry/exit animations, text animations are applied continuously while
//! the text remains visible above the image. The overlay is drawn after the
//! composed frame (and after the optional static watermark), using global video
//! time so it is independent of the image timeline.

use std::sync::OnceLock;

use ab_glyph::{
    point, Font, FontVec, Glyph, GlyphId, OutlineCurve, PxScale, PxScaleFont, ScaleFont,
};
use anyhow::{anyhow, Result};
use image::{Rgba, RgbaImage};

use crate::config::{
    ResolvedTextAnimation, TextAnimationKind, TextAnimationPathPoint, TextAnimationSecondary,
    WatermarkPosition,
};
use crate::text_style::{blend, draw_placed_glyphs, ExtraGlow, PlacedGlyph, ResolvedTextStyle};

/// Fraction of the path animation timeline over which letter starts are spread.
const PATH_STAGGER: f64 = 0.55;
/// Portion of each letter's local progress spent travelling along the path;
/// the remainder settles from the path end into the letter's actual position.
const PATH_TRAVEL_END: f64 = 0.72;
/// Portion of each letter's local progress used to fade it in at the path start.
const PATH_FADE_IN: f64 = 0.08;

/// One flattened line segment of the glyph outline path used by the Tron light
/// cycle animation, with its cumulative distance along the whole text outline.
struct TronSegment {
    a: (f32, f32),
    b: (f32, f32),
    start: f32,
    end: f32,
}

/// Cached outline path for the Tron light cycle animation, relative to the
/// text box's top-left corner.
struct TronPath {
    segments: Vec<TronSegment>,
    total_length: f32,
    width: f32,
    height: f32,
}

/// A lit portion of the outline path for one animation frame.
struct TronFragment {
    a: (f32, f32),
    b: (f32, f32),
    brightness: f32,
}

/// A loaded text animation, ready to draw onto composed frames.
pub struct TextAnimation {
    font: FontVec,
    text: String,
    size: f32,
    letter_spacing: f32,
    color: Rgba<u8>,
    color_to: Rgba<u8>,
    opacity: f32,
    position: WatermarkPosition,
    margin: f32,
    x: Option<f32>,
    y: Option<f32>,
    kind: TextAnimationKind,
    secondary_effect: TextAnimationSecondary,
    speed: f64,
    strength: f32,
    path: Vec<TextAnimationPathPoint>,
    style: ResolvedTextStyle,
    tron_path: OnceLock<TronPath>,
}

impl TextAnimation {
    /// Parse the text overlay's font and prepare it for drawing.
    pub fn load(config: &ResolvedTextAnimation) -> Result<Self> {
        let font = FontVec::try_from_vec((*config.font).clone())
            .map_err(|_| anyhow!("failed to parse font {}", config.font_name))?;
        Ok(Self {
            font,
            text: config.text.clone(),
            size: config.size,
            letter_spacing: config.letter_spacing,
            color: config.color,
            color_to: config.color_to,
            opacity: config.opacity,
            position: config.position,
            margin: config.margin,
            x: config.x,
            y: config.y,
            kind: config.kind,
            secondary_effect: config.secondary_effect,
            speed: config.speed,
            strength: config.strength,
            path: config.path.clone(),
            style: config.style.clone(),
            tron_path: OnceLock::new(),
        })
    }

    /// Draw the animated text onto `canvas` at global video `time` in seconds.
    pub fn draw(&self, canvas: &mut RgbaImage, time: f64) {
        if self.text.is_empty() || self.opacity <= 0.0 {
            return;
        }
        let animated_color = self.kind == TextAnimationKind::Rainbow
            || self.secondary_effect == TextAnimationSecondary::ColorTransition;
        if self.style.is_empty() && !animated_color && self.color.0[3] == 0 {
            return;
        }

        if self.kind == TextAnimationKind::TronLightCycle {
            self.draw_tron_light_cycle(canvas, time);
            return;
        }

        let visible_character_count = if self.kind == TextAnimationKind::Typewriter {
            (time.max(0.0) * self.speed).floor() as usize
        } else {
            usize::MAX
        };
        if visible_character_count == 0 {
            return;
        }

        let phase = std::f64::consts::TAU * self.speed * time;
        let path_progress = if self.kind == TextAnimationKind::Path {
            (time.max(0.0) * self.speed).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let path_char_count = self.text.chars().count();
        let pulse_scale = match self.kind {
            TextAnimationKind::Pulse => {
                (1.0 + 0.08 * f64::from(self.strength) * phase.sin()).max(0.25)
            }
            _ => 1.0,
        };
        let font_scale = PxScale::from(self.size * pulse_scale as f32);
        let scaled = self.font.as_scaled(font_scale);
        let width = self.text_width(&scaled);
        let ascent = scaled.ascent();
        let height = ascent - scaled.descent();
        let (left, top) = self.origin(canvas, width, height);
        let baseline = top + ascent;

        let glow_radius = self.glow_radius(phase);
        let styled = !self.style.is_empty();
        let mut placements = Vec::new();

        let mut caret = left;
        let mut previous = None;
        for (index, character) in self.text.chars().take(visible_character_count).enumerate() {
            let id = scaled.glyph_id(character);
            if let Some(previous) = previous {
                caret += scaled.kern(previous, id);
            }
            let advance = scaled.h_advance(id);
            let (offset_x, offset_y) = self.glyph_offset(index, time, phase);
            let mut x = caret + offset_x;
            let mut y = baseline + offset_y;
            let mut glyph_opacity = self.opacity;
            if self.kind == TextAnimationKind::Path {
                let local = path_letter_progress(index, path_char_count, path_progress);
                if local <= 0.0 {
                    caret += advance + self.letter_spacing;
                    previous = Some(id);
                    continue;
                }
                let fade = (local / PATH_FADE_IN).clamp(0.0, 1.0) as f32;
                if fade <= 0.0 {
                    caret += advance + self.letter_spacing;
                    previous = Some(id);
                    continue;
                }
                glyph_opacity *= fade;
                if path_progress >= 1.0 || local >= 1.0 || self.path.len() < 2 {
                    x = caret;
                    y = baseline;
                } else {
                    let vertical_offset = (ascent + scaled.descent()) * 0.5;
                    let actual_center = (caret + advance * 0.5, baseline - vertical_offset);
                    let (center_x, center_y) = if local < PATH_TRAVEL_END {
                        let along = smoothstep01(local / PATH_TRAVEL_END) as f32;
                        path_point_at(&self.path, along, canvas.width(), canvas.height())
                    } else {
                        let settle =
                            smoothstep01((local - PATH_TRAVEL_END) / (1.0 - PATH_TRAVEL_END))
                                as f32;
                        let end = path_point_at(&self.path, 1.0, canvas.width(), canvas.height());
                        (
                            end.0 + (actual_center.0 - end.0) * settle,
                            end.1 + (actual_center.1 - end.1) * settle,
                        )
                    };
                    x = center_x - advance * 0.5;
                    y = center_y + vertical_offset;
                }
            }
            let color = self.glyph_color(index, time);

            if styled {
                placements.push(PlacedGlyph {
                    id,
                    position: (x, y),
                    color,
                    opacity: glyph_opacity,
                });
            } else {
                if glow_radius > 0.25 {
                    self.draw_glow(&scaled, font_scale, id, x, y, color, glow_radius, canvas);
                }
                self.draw_glyph(&scaled, font_scale, id, x, y, color, glyph_opacity, canvas);
            }

            caret += advance + self.letter_spacing;
            previous = Some(id);
        }
        if styled && !placements.is_empty() {
            let extra_glow = (glow_radius > 0.25).then(|| ExtraGlow {
                radius: glow_radius,
                opacity: 0.07 * self.strength.clamp(0.0, 1.5),
            });
            draw_placed_glyphs(
                canvas,
                &self.font,
                font_scale,
                &placements,
                &self.style,
                self.color,
                extra_glow,
                self.opacity,
            );
        }
    }

    fn tron_path(&self) -> &TronPath {
        self.tron_path.get_or_init(|| self.build_tron_path())
    }

    fn build_tron_path(&self) -> TronPath {
        let font_scale = PxScale::from(self.size);
        let scaled = self.font.as_scaled(font_scale);
        let width = self.text_width(&scaled);
        let ascent = scaled.ascent();
        let height = ascent - scaled.descent();
        let h_factor = scaled.h_scale_factor();
        let v_factor = scaled.v_scale_factor();
        let mut segments = Vec::new();
        let mut total_length = 0.0;
        let mut caret = 0.0;
        let mut previous = None;
        for character in self.text.chars() {
            let id = scaled.glyph_id(character);
            if let Some(previous) = previous {
                caret += scaled.kern(previous, id);
            }
            if let Some(outline) = self.font.outline(id) {
                let origin = (caret, ascent);
                for curve in &outline.curves {
                    append_tron_curve(
                        curve,
                        h_factor,
                        v_factor,
                        origin,
                        &mut segments,
                        &mut total_length,
                    );
                }
            }
            caret += scaled.h_advance(id) + self.letter_spacing;
            previous = Some(id);
        }
        TronPath {
            segments,
            total_length,
            width,
            height,
        }
    }

    /// Trace the text outlines with a glowing light-cycle trail. The head
    /// moves along all glyph contours in order; the trail behind it fades out
    /// and wraps around at the end of a cycle so the loop is seamless.
    fn draw_tron_light_cycle(&self, canvas: &mut RgbaImage, time: f64) {
        let canvas_width = canvas.width();
        let canvas_height = canvas.height();
        if canvas_width == 0 || canvas_height == 0 {
            return;
        }
        let path = self.tron_path();
        if path.segments.is_empty() || path.total_length <= 0.0 {
            return;
        }
        let (origin_x, origin_y) = self.origin(canvas, path.width, path.height);
        let head_distance = (time * self.speed).rem_euclid(1.0) as f32 * path.total_length;
        let Some(head) = tron_point_at(&path.segments, head_distance) else {
            return;
        };
        let head_abs = (head.0 + origin_x, head.1 + origin_y);
        let base_color = self.glyph_color(0, time);

        let strength = self.strength.max(0.0);
        let trail_length = path.total_length * (0.85 * strength).clamp(0.0, 0.98);
        let mut fragments = Vec::new();
        if trail_length > 0.0 {
            let trail_start = head_distance - trail_length;
            if trail_start >= 0.0 {
                collect_tron_fragments(
                    &path.segments,
                    trail_start,
                    head_distance,
                    head_distance,
                    path.total_length,
                    trail_length,
                    &mut fragments,
                );
            } else {
                collect_tron_fragments(
                    &path.segments,
                    0.0,
                    head_distance,
                    head_distance,
                    path.total_length,
                    trail_length,
                    &mut fragments,
                );
                collect_tron_fragments(
                    &path.segments,
                    path.total_length + trail_start,
                    path.total_length,
                    head_distance,
                    path.total_length,
                    trail_length,
                    &mut fragments,
                );
            }
        }

        let glow_radius = (self.size * 0.16 * (0.55 + 0.45 * strength)).clamp(2.0, 80.0);
        let half_width = (self.size * 0.028 * (0.7 + 0.3 * strength.min(2.0))).clamp(0.75, 8.0);
        let head_radius = (self.size * 0.05 * (0.8 + 0.2 * strength.min(2.0))).clamp(1.5, 12.0);
        let head_glow_radius = glow_radius * 1.5 + head_radius;
        let path_margin = glow_radius.ceil() + 2.0;

        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for fragment in &fragments {
            for point in [fragment.a, fragment.b] {
                let x = point.0 + origin_x;
                let y = point.1 + origin_y;
                min_x = min_x.min(x - path_margin);
                max_x = max_x.max(x + path_margin);
                min_y = min_y.min(y - path_margin);
                max_y = max_y.max(y + path_margin);
            }
        }
        let head_margin = head_glow_radius.ceil() + 2.0;
        min_x = min_x.min(head_abs.0 - head_margin);
        max_x = max_x.max(head_abs.0 + head_margin);
        min_y = min_y.min(head_abs.1 - head_margin);
        max_y = max_y.max(head_abs.1 + head_margin);

        let cw = canvas_width as f32;
        let ch = canvas_height as f32;
        if max_x <= 0.0 || max_y <= 0.0 || min_x >= cw || min_y >= ch {
            return;
        }
        let bx0 = min_x.floor().clamp(0.0, cw - 1.0) as usize;
        let by0 = min_y.floor().clamp(0.0, ch - 1.0) as usize;
        let bx1 = max_x.ceil().clamp(0.0, cw - 1.0) as usize;
        let by1 = max_y.ceil().clamp(0.0, ch - 1.0) as usize;
        if bx1 < bx0 || by1 < by0 {
            return;
        }
        let width = bx1 - bx0 + 1;
        let height = by1 - by0 + 1;
        let mut glow_mask = vec![0.0f32; width * height];
        let mut core_mask = vec![0.0f32; width * height];
        let mut head_mask = vec![0.0f32; width * height];

        for fragment in &fragments {
            let a = (fragment.a.0 + origin_x, fragment.a.1 + origin_y);
            let b = (fragment.b.0 + origin_x, fragment.b.1 + origin_y);
            let frag_min_x = (a.0.min(b.0) - glow_radius)
                .floor()
                .clamp(bx0 as f32, bx1 as f32) as usize;
            let frag_max_x = (a.0.max(b.0) + glow_radius)
                .ceil()
                .clamp(bx0 as f32, bx1 as f32) as usize;
            let frag_min_y = (a.1.min(b.1) - glow_radius)
                .floor()
                .clamp(by0 as f32, by1 as f32) as usize;
            let frag_max_y = (a.1.max(b.1) + glow_radius)
                .ceil()
                .clamp(by0 as f32, by1 as f32) as usize;
            for y in frag_min_y..=frag_max_y {
                let py = y as f32 + 0.5;
                for x in frag_min_x..=frag_max_x {
                    let px = x as f32 + 0.5;
                    let distance = distance_to_segment((px, py), a, b);
                    let index = (y - by0) * width + (x - bx0);
                    if distance < glow_radius {
                        let falloff = (1.0 - distance / glow_radius).clamp(0.0, 1.0);
                        let glow = falloff.powf(2.2) * fragment.brightness * 0.9;
                        if glow > glow_mask[index] {
                            glow_mask[index] = glow;
                        }
                    }
                    if distance < half_width + 0.5 {
                        let core =
                            (half_width + 0.5 - distance).clamp(0.0, 1.0) * fragment.brightness;
                        if core > core_mask[index] {
                            core_mask[index] = core;
                        }
                    }
                }
            }
        }

        let head_min_x = (head_abs.0 - head_glow_radius)
            .floor()
            .clamp(bx0 as f32, bx1 as f32) as usize;
        let head_max_x = (head_abs.0 + head_glow_radius)
            .ceil()
            .clamp(bx0 as f32, bx1 as f32) as usize;
        let head_min_y = (head_abs.1 - head_glow_radius)
            .floor()
            .clamp(by0 as f32, by1 as f32) as usize;
        let head_max_y = (head_abs.1 + head_glow_radius)
            .ceil()
            .clamp(by0 as f32, by1 as f32) as usize;
        for y in head_min_y..=head_max_y {
            let py = y as f32 + 0.5;
            for x in head_min_x..=head_max_x {
                let px = x as f32 + 0.5;
                let dx = px - head_abs.0;
                let dy = py - head_abs.1;
                let distance = (dx * dx + dy * dy).sqrt();
                let index = (y - by0) * width + (x - bx0);
                if distance < head_glow_radius {
                    let falloff = (1.0 - distance / head_glow_radius).clamp(0.0, 1.0);
                    let glow = falloff.powf(2.0);
                    if glow > glow_mask[index] {
                        glow_mask[index] = glow;
                    }
                }
                if distance < head_radius + 0.75 {
                    let core = (head_radius + 0.75 - distance).clamp(0.0, 1.0);
                    if core > head_mask[index] {
                        head_mask[index] = core;
                    }
                }
            }
        }

        let white = Rgba([255, 255, 255, base_color.0[3]]);
        let core_color = lerp_color(base_color, white, 0.35);
        let head_color = lerp_color(base_color, white, 0.85);
        for local_y in 0..height {
            for local_x in 0..width {
                let index = local_y * width + local_x;
                let x = (bx0 + local_x) as u32;
                let y = (by0 + local_y) as u32;
                let glow = glow_mask[index];
                if glow > 0.002 {
                    blend(canvas, x, y, glow.min(1.0), base_color, self.opacity);
                }
                let core = core_mask[index];
                if core > 0.002 {
                    blend(canvas, x, y, core.min(1.0), core_color, self.opacity);
                }
                let head_core = head_mask[index];
                if head_core > 0.002 {
                    blend(canvas, x, y, head_core.min(1.0), head_color, self.opacity);
                }
            }
        }
    }

    fn glyph_offset(&self, index: usize, time: f64, phase: f64) -> (f32, f32) {
        let size = self.size;
        let strength = self.strength;
        match self.kind {
            TextAnimationKind::Wave => {
                let wave = (phase - index as f64 * 0.65).sin() as f32;
                (0.0, size * 0.16 * strength * wave)
            }
            TextAnimationKind::Bounce => {
                let cycle = (time * self.speed + index as f64 * 0.12).rem_euclid(1.0);
                let hop = 4.0 * cycle * (1.0 - cycle);
                (0.0, -(size * 0.24 * strength * hop as f32))
            }
            TextAnimationKind::Shake => {
                let fast = phase * 4.0;
                let dx = size * 0.035 * strength * (fast + index as f64 * 2.3).sin() as f32;
                let dy = size * 0.035 * strength * (fast * 1.3 + index as f64 * 1.7).cos() as f32;
                (dx, dy)
            }
            _ => (0.0, 0.0),
        }
    }

    fn glow_radius(&self, phase: f64) -> f32 {
        if self.kind != TextAnimationKind::Glow {
            return 0.0;
        }
        let pulse = (0.65 + 0.35 * (phase.sin() * 0.5 + 0.5)) as f32;
        self.size * 0.10 * self.strength * pulse
    }

    fn glyph_color(&self, index: usize, time: f64) -> Rgba<u8> {
        let base_color = match self.kind {
            TextAnimationKind::Rainbow => {
                let hue = (time * self.speed + index as f64 * 0.04).rem_euclid(1.0);
                let (red, green, blue) = hsv_to_rgb(hue, 1.0, 1.0);
                Rgba([
                    (red * 255.0).round().clamp(0.0, 255.0) as u8,
                    (green * 255.0).round().clamp(0.0, 255.0) as u8,
                    (blue * 255.0).round().clamp(0.0, 255.0) as u8,
                    self.color.0[3],
                ])
            }
            _ => self.color,
        };
        if self.secondary_effect == TextAnimationSecondary::ColorTransition {
            let cycle = 0.5 - 0.5 * (std::f64::consts::TAU * self.speed * time).cos();
            return lerp_color(self.color, self.color_to, cycle);
        }
        base_color
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_glow(
        &self,
        scaled: &PxScaleFont<&FontVec>,
        font_scale: PxScale,
        id: GlyphId,
        x: f32,
        y: f32,
        color: Rgba<u8>,
        radius: f32,
        canvas: &mut RgbaImage,
    ) {
        let diagonal = std::f32::consts::FRAC_1_SQRT_2;
        let directions: [(f32, f32); 8] = [
            (1.0, 0.0),
            (diagonal, diagonal),
            (0.0, 1.0),
            (-diagonal, diagonal),
            (-1.0, 0.0),
            (-diagonal, -diagonal),
            (0.0, -1.0),
            (diagonal, -diagonal),
        ];
        let halo_opacity = self.opacity * (0.07 * self.strength.clamp(0.0, 1.5));
        if halo_opacity <= 0.0 {
            return;
        }
        for (dx, dy) in directions {
            self.draw_glyph(
                scaled,
                font_scale,
                id,
                x + dx * radius,
                y + dy * radius,
                color,
                halo_opacity,
                canvas,
            );
            self.draw_glyph(
                scaled,
                font_scale,
                id,
                x + dx * radius * 0.5,
                y + dy * radius * 0.5,
                color,
                halo_opacity,
                canvas,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_glyph(
        &self,
        scaled: &PxScaleFont<&FontVec>,
        font_scale: PxScale,
        id: GlyphId,
        x: f32,
        y: f32,
        color: Rgba<u8>,
        opacity: f32,
        canvas: &mut RgbaImage,
    ) {
        let glyph = Glyph {
            id,
            scale: font_scale,
            position: point(x, y),
        };
        if let Some(outlined) = scaled.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            let origin_x = bounds.min.x.round() as i32;
            let origin_y = bounds.min.y.round() as i32;
            outlined.draw(|x, y, coverage| {
                let x = x as i32 + origin_x;
                let y = y as i32 + origin_y;
                if x >= 0 && y >= 0 {
                    blend(canvas, x as u32, y as u32, coverage, color, opacity);
                }
            });
        }
    }

    /// Width of the laid-out text in pixels, including kerning and letter
    /// spacing but excluding the spacing after the final glyph.
    fn text_width(&self, scaled: &PxScaleFont<&FontVec>) -> f32 {
        let mut width = 0.0;
        let mut previous = None;
        let mut count = 0usize;
        for character in self.text.chars() {
            let id = scaled.glyph_id(character);
            if let Some(previous) = previous {
                width += scaled.kern(previous, id);
            }
            width += scaled.h_advance(id);
            count += 1;
            previous = Some(id);
        }
        if count > 1 {
            width += self.letter_spacing * (count - 1) as f32;
        }
        width
    }

    /// Top-left corner of the text box from the configured coordinates or
    /// named anchor.
    fn origin(&self, canvas: &RgbaImage, width: f32, height: f32) -> (f32, f32) {
        let margin = self.margin.max(0.0);
        let canvas_width = canvas.width() as f32;
        let canvas_height = canvas.height() as f32;
        let anchored_x = match self.position {
            WatermarkPosition::TopLeft
            | WatermarkPosition::CenterLeft
            | WatermarkPosition::BottomLeft => margin,
            WatermarkPosition::TopCenter
            | WatermarkPosition::Center
            | WatermarkPosition::BottomCenter => (canvas_width - width) / 2.0,
            WatermarkPosition::TopRight
            | WatermarkPosition::CenterRight
            | WatermarkPosition::BottomRight => canvas_width - margin - width,
        };
        let anchored_y = match self.position {
            WatermarkPosition::TopLeft
            | WatermarkPosition::TopCenter
            | WatermarkPosition::TopRight => margin,
            WatermarkPosition::CenterLeft
            | WatermarkPosition::Center
            | WatermarkPosition::CenterRight => (canvas_height - height) / 2.0,
            WatermarkPosition::BottomLeft
            | WatermarkPosition::BottomCenter
            | WatermarkPosition::BottomRight => canvas_height - margin - height,
        };
        (self.x.unwrap_or(anchored_x), self.y.unwrap_or(anchored_y))
    }
}

/// Local progress of one letter through the path animation.
fn path_letter_progress(index: usize, count: usize, progress: f64) -> f64 {
    let start = if count > 1 {
        index as f64 / (count - 1) as f64 * PATH_STAGGER
    } else {
        0.0
    };
    ((progress - start) / (1.0 - PATH_STAGGER)).clamp(0.0, 1.0)
}

/// Smoothstep interpolation in `0..=1`.
fn smoothstep01(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

/// Point along the normalized polyline path at `progress`, converted to canvas
/// pixels.
fn path_point_at(
    points: &[TextAnimationPathPoint],
    progress: f32,
    canvas_width: u32,
    canvas_height: u32,
) -> (f32, f32) {
    let width = canvas_width.max(1) as f32;
    let height = canvas_height.max(1) as f32;
    let Some(first) = points.first() else {
        return (0.0, 0.0);
    };
    let at = |point: &TextAnimationPathPoint| (point.x * width, point.y * height);
    if points.len() == 1 || progress <= 0.0 {
        return at(first);
    }
    let progress = progress.clamp(0.0, 1.0);
    let mut total = 0.0;
    for pair in points.windows(2) {
        let a = at(&pair[0]);
        let b = at(&pair[1]);
        total += ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    }
    if total <= f32::EPSILON {
        return at(first);
    }
    let target = total * progress;
    let mut accumulated = 0.0;
    for pair in points.windows(2) {
        let a = at(&pair[0]);
        let b = at(&pair[1]);
        let length = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        if accumulated + length >= target {
            let fraction = if length > f32::EPSILON {
                ((target - accumulated) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            return (a.0 + (b.0 - a.0) * fraction, a.1 + (b.1 - a.1) * fraction);
        }
        accumulated += length;
    }
    at(points.last().unwrap_or(first))
}

/// Transform and flatten one glyph outline curve into short line segments.
fn append_tron_curve(
    curve: &OutlineCurve,
    h_factor: f32,
    v_factor: f32,
    origin: (f32, f32),
    segments: &mut Vec<TronSegment>,
    total_length: &mut f32,
) {
    let map = |point: ab_glyph::Point| {
        (
            point.x * h_factor + origin.0,
            -point.y * v_factor + origin.1,
        )
    };
    match curve {
        OutlineCurve::Line(p0, p1) => {
            append_tron_line(map(*p0), map(*p1), segments, total_length);
        }
        OutlineCurve::Quad(p0, p1, p2) => {
            let p0 = map(*p0);
            let p1 = map(*p1);
            let p2 = map(*p2);
            let approximate = point_distance(p0, p1) + point_distance(p1, p2);
            let steps = ((approximate / 2.5).ceil() as usize).clamp(4, 48);
            let mut previous = p0;
            for step in 1..=steps {
                let t = step as f32 / steps as f32;
                let inverse = 1.0 - t;
                let point = (
                    inverse * inverse * p0.0 + 2.0 * inverse * t * p1.0 + t * t * p2.0,
                    inverse * inverse * p0.1 + 2.0 * inverse * t * p1.1 + t * t * p2.1,
                );
                append_tron_line(previous, point, segments, total_length);
                previous = point;
            }
        }
        OutlineCurve::Cubic(p0, p1, p2, p3) => {
            let p0 = map(*p0);
            let p1 = map(*p1);
            let p2 = map(*p2);
            let p3 = map(*p3);
            let approximate =
                point_distance(p0, p1) + point_distance(p1, p2) + point_distance(p2, p3);
            let steps = ((approximate / 2.5).ceil() as usize).clamp(6, 64);
            let mut previous = p0;
            for step in 1..=steps {
                let t = step as f32 / steps as f32;
                let inverse = 1.0 - t;
                let point = (
                    inverse * inverse * inverse * p0.0
                        + 3.0 * inverse * inverse * t * p1.0
                        + 3.0 * inverse * t * t * p2.0
                        + t * t * t * p3.0,
                    inverse * inverse * inverse * p0.1
                        + 3.0 * inverse * inverse * t * p1.1
                        + 3.0 * inverse * t * t * p2.1
                        + t * t * t * p3.1,
                );
                append_tron_line(previous, point, segments, total_length);
                previous = point;
            }
        }
    }
}

fn append_tron_line(
    a: (f32, f32),
    b: (f32, f32),
    segments: &mut Vec<TronSegment>,
    total_length: &mut f32,
) {
    let length = point_distance(a, b);
    if length <= 0.05 {
        return;
    }
    let start = *total_length;
    let end = start + length;
    segments.push(TronSegment { a, b, start, end });
    *total_length = end;
}

fn point_distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    (dx * dx + dy * dy).sqrt()
}

fn tron_segment_point(segment: &TronSegment, distance: f32) -> (f32, f32) {
    let span = (segment.end - segment.start).max(f32::EPSILON);
    let progress = ((distance - segment.start) / span).clamp(0.0, 1.0);
    (
        segment.a.0 + (segment.b.0 - segment.a.0) * progress,
        segment.a.1 + (segment.b.1 - segment.a.1) * progress,
    )
}

fn tron_point_at(segments: &[TronSegment], distance: f32) -> Option<(f32, f32)> {
    let segment = segments
        .iter()
        .find(|segment| distance <= segment.end)
        .or_else(|| segments.last())?;
    Some(tron_segment_point(segment, distance))
}

#[allow(clippy::too_many_arguments)]
fn collect_tron_fragments(
    segments: &[TronSegment],
    range_start: f32,
    range_end: f32,
    head_distance: f32,
    total_length: f32,
    trail_length: f32,
    fragments: &mut Vec<TronFragment>,
) {
    if range_end <= range_start {
        return;
    }
    for segment in segments {
        let start = segment.start.max(range_start);
        let end = segment.end.min(range_end);
        if end <= start {
            continue;
        }
        let middle = (start + end) * 0.5;
        let behind = (head_distance - middle).rem_euclid(total_length);
        let fade = (1.0 - behind / trail_length).clamp(0.0, 1.0);
        let brightness = fade.powf(1.5);
        if brightness < 0.01 {
            continue;
        }
        fragments.push(TronFragment {
            a: tron_segment_point(segment, start),
            b: tron_segment_point(segment, end),
            brightness,
        });
    }
}

fn distance_to_segment(point: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let vx = b.0 - a.0;
    let vy = b.1 - a.1;
    let length_squared = vx * vx + vy * vy;
    let progress = if length_squared > 0.0 {
        (((point.0 - a.0) * vx + (point.1 - a.1) * vy) / length_squared).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = point.0 - (a.0 + vx * progress);
    let dy = point.1 - (a.1 + vy * progress);
    (dx * dx + dy * dy).sqrt()
}

/// Linearly interpolate two RGBA colours; `progress` is clamped to `0..=1`.
fn lerp_color(from: Rgba<u8>, to: Rgba<u8>, progress: f64) -> Rgba<u8> {
    let progress = progress.clamp(0.0, 1.0) as f32;
    let channel = |index: usize| {
        (f32::from(from.0[index]) + (f32::from(to.0[index]) - f32::from(from.0[index])) * progress)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Rgba([channel(0), channel(1), channel(2), channel(3)])
}

/// Convert an HSV colour (`hue` in `0..1`, saturation and value in `0..1`) to
/// linear RGB fractions in `0..1`.
fn hsv_to_rgb(hue: f64, saturation: f64, value: f64) -> (f64, f64, f64) {
    let sector = (hue.rem_euclid(1.0) * 6.0).floor();
    let fraction = hue.rem_euclid(1.0) * 6.0 - sector;
    let p = value * (1.0 - saturation);
    let q = value * (1.0 - saturation * fraction);
    let t = value * (1.0 - saturation * (1.0 - fraction));
    match sector as i32 % 6 {
        0 => (value, t, p),
        1 => (q, value, p),
        2 => (p, value, t),
        3 => (p, q, value),
        4 => (t, p, value),
        _ => (value, p, q),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::TextAnimationKind;
    use std::sync::Arc;

    fn animation(overrides: impl FnOnce(&mut ResolvedTextAnimation)) -> TextAnimation {
        let mut config = ResolvedTextAnimation {
            text: "HELLO".to_owned(),
            font: Arc::new(crate::watermark::default_font().to_vec()),
            font_name: "embedded".to_owned(),
            size: 32.0,
            letter_spacing: 0.0,
            color: Rgba([255, 255, 255, 255]),
            color_to: Rgba([255, 0, 0, 255]),
            opacity: 1.0,
            position: WatermarkPosition::Center,
            margin: 24.0,
            x: None,
            y: None,
            kind: TextAnimationKind::None,
            secondary_effect: TextAnimationSecondary::None,
            speed: 1.0,
            strength: 1.0,
            path: Vec::new(),
            style: ResolvedTextStyle::default(),
        };
        overrides(&mut config);
        TextAnimation::load(&config).unwrap()
    }

    fn canvas() -> RgbaImage {
        RgbaImage::from_pixel(220, 100, Rgba([0, 0, 0, 255]))
    }

    fn painted(image: &RgbaImage) -> usize {
        image
            .pixels()
            .filter(|pixel| pixel.0 != [0, 0, 0, 255])
            .count()
    }

    #[test]
    fn draws_text_over_the_image_and_keeps_it_visible() {
        let mut image = RgbaImage::from_pixel(220, 100, Rgba([20, 40, 60, 255]));
        animation(|config| config.kind = TextAnimationKind::Pulse).draw(&mut image, 0.25);
        assert!(image.pixels().any(|pixel| pixel.0 != [20, 40, 60, 255]));
        assert!(image.pixels().any(|pixel| pixel.0 == [20, 40, 60, 255]));
    }

    #[test]
    fn animations_change_the_text_while_none_stays_static() {
        for kind in [
            TextAnimationKind::Pulse,
            TextAnimationKind::Wave,
            TextAnimationKind::Bounce,
            TextAnimationKind::Shake,
            TextAnimationKind::Glow,
            TextAnimationKind::Rainbow,
            TextAnimationKind::TronLightCycle,
        ] {
            let mut first = canvas();
            let mut second = canvas();
            animation(|config| config.kind = kind).draw(&mut first, 0.0);
            animation(|config| config.kind = kind).draw(&mut second, 0.31);
            assert!(painted(&first) > 100, "{kind:?} should be visible");
            assert_ne!(first, second, "{kind:?} should animate over time");
        }

        let mut first = canvas();
        let mut second = canvas();
        animation(|config| config.kind = TextAnimationKind::None).draw(&mut first, 0.0);
        animation(|config| config.kind = TextAnimationKind::None).draw(&mut second, 0.31);
        assert_eq!(first, second);
    }

    #[test]
    fn typewriter_reveals_characters_at_its_configured_rate() {
        let draw = |time| {
            let mut image = canvas();
            animation(|config| {
                config.kind = TextAnimationKind::Typewriter;
                config.speed = 2.0;
            })
            .draw(&mut image, time);
            image
        };
        let before_first_character = draw(0.49);
        let one_character = draw(0.5);
        let two_characters = draw(1.0);
        let complete = draw(2.5);
        let mut static_text = canvas();
        animation(|config| config.kind = TextAnimationKind::None).draw(&mut static_text, 2.5);

        assert_eq!(before_first_character, canvas());
        assert_ne!(one_character, before_first_character);
        assert_ne!(two_characters, one_character);
        assert_eq!(complete, static_text);
    }

    #[test]
    fn path_letters_follow_the_path_and_settle_into_their_actual_positions() {
        let path = vec![
            TextAnimationPathPoint { x: 0.05, y: 0.15 },
            TextAnimationPathPoint { x: 0.5, y: 0.85 },
            TextAnimationPathPoint { x: 0.95, y: 0.15 },
        ];
        let draw = |time| {
            let mut image = canvas();
            animation(|config| {
                config.kind = TextAnimationKind::Path;
                config.speed = 1.0;
                config.path = path.clone();
            })
            .draw(&mut image, time);
            image
        };
        let mut static_text = canvas();
        animation(|config| config.kind = TextAnimationKind::None).draw(&mut static_text, 1.0);

        let start = draw(0.0);
        let travelling = draw(0.35);
        let later = draw(0.55);
        let settle = draw(0.85);
        let complete = draw(1.0);

        assert_eq!(start, canvas(), "letters are not drawn before their start");
        assert!(
            painted(&travelling) > 0,
            "letters should appear on the path"
        );
        assert_ne!(travelling, later, "letters should move along the path");
        assert_ne!(settle, complete, "letters should still be settling");
        assert_eq!(
            complete, static_text,
            "the settled text matches its real position"
        );
        assert_eq!(draw(2.0), static_text, "the settled text stays in place");
    }

    #[test]
    fn tron_light_cycle_traces_a_moving_glowing_outline_with_a_bright_head() {
        let draw = |time| {
            let mut image = canvas();
            animation(|config| {
                config.kind = TextAnimationKind::TronLightCycle;
                config.color = Rgba([0, 255, 255, 255]);
                config.size = 48.0;
                config.speed = 1.0;
                config.strength = 1.0;
            })
            .draw(&mut image, time);
            image
        };
        let start = draw(0.0);
        let quarter = draw(0.25);
        assert!(painted(&start) > 100);
        assert_ne!(start, quarter, "the light-cycle trail should move");
        assert!(
            start
                .pixels()
                .any(|pixel| pixel.0[0] < 120 && pixel.0[1] > 120 && pixel.0[2] > 120),
            "the trail should use the configured neon colour"
        );
        assert!(
            start
                .pixels()
                .any(|pixel| pixel.0[0] > 180 && pixel.0[1] > 220 && pixel.0[2] > 220),
            "the light-cycle head should have a bright core"
        );

        let no_trail = {
            let mut image = canvas();
            animation(|config| {
                config.kind = TextAnimationKind::TronLightCycle;
                config.strength = 0.0;
            })
            .draw(&mut image, 0.0);
            image
        };
        assert!(painted(&no_trail) > 0);
        assert!(
            painted(&no_trail) < painted(&start),
            "zero strength should keep only the moving head"
        );
    }

    #[test]
    fn color_transition_changes_gradually_between_two_colours() {
        let mut start = canvas();
        let mut middle = canvas();
        let mut end = canvas();
        let animation = animation(|config| {
            config.secondary_effect = TextAnimationSecondary::ColorTransition;
            config.color = Rgba([255, 255, 255, 255]);
            config.color_to = Rgba([255, 0, 0, 255]);
            config.speed = 1.0;
        });
        animation.draw(&mut start, 0.0);
        animation.draw(&mut middle, 0.25);
        animation.draw(&mut end, 0.5);
        let brightest = |image: &RgbaImage| {
            image
                .pixels()
                .filter(|pixel| pixel.0[0] > 0)
                .max_by_key(|pixel| pixel.0[0])
                .map(|pixel| pixel.0)
        };
        let start_pixel = brightest(&start).unwrap();
        let middle_pixel = brightest(&middle).unwrap();
        let end_pixel = brightest(&end).unwrap();
        assert_eq!(start_pixel, [255, 255, 255, 255]);
        assert!(middle_pixel[1] > 0 && middle_pixel[1] < 255);
        assert_eq!(end_pixel, [255, 0, 0, 255]);
    }

    #[test]
    fn secondary_color_transition_combines_with_a_primary_effect() {
        let mut first = canvas();
        let mut second = canvas();
        let animation = animation(|config| {
            config.kind = TextAnimationKind::Wave;
            config.secondary_effect = TextAnimationSecondary::ColorTransition;
            config.color = Rgba([255, 255, 255, 255]);
            config.color_to = Rgba([0, 0, 255, 255]);
            config.speed = 1.0;
        });
        animation.draw(&mut first, 0.0);
        animation.draw(&mut second, 0.35);
        assert_ne!(first, second);
        let has_white =
            |image: &RgbaImage| image.pixels().any(|pixel| pixel.0 == [255, 255, 255, 255]);
        let has_blue = |image: &RgbaImage| {
            image
                .pixels()
                .any(|pixel| pixel.0[2] > pixel.0[0] + 40 && pixel.0[2] > pixel.0[1] + 40)
        };
        assert!(has_white(&first));
        assert!(has_blue(&second), "colour should shift together with wave");
    }

    #[test]
    fn rainbow_cycles_the_text_colour() {
        let mut first = canvas();
        let mut second = canvas();
        animation(|config| config.kind = TextAnimationKind::Rainbow).draw(&mut first, 0.0);
        animation(|config| config.kind = TextAnimationKind::Rainbow).draw(&mut second, 0.25);
        let color_of = |image: &RgbaImage| {
            image
                .enumerate_pixels()
                .find(|(_, _, pixel)| pixel.0 != [0, 0, 0, 255])
                .map(|(_, _, pixel)| pixel.0)
        };
        assert_ne!(color_of(&first), color_of(&second));
    }

    #[test]
    fn shared_text_style_layers_change_animated_text_rendering() {
        use crate::text_style::{
            ResolvedTextGlow, ResolvedTextGradient, ResolvedTextOutline, ResolvedTextShadow,
        };

        let render = |style: ResolvedTextStyle| {
            let mut image = canvas();
            animation(|config| config.style = style).draw(&mut image, 0.25);
            image
        };
        let base = render(ResolvedTextStyle::default());
        let shadow = render(ResolvedTextStyle {
            shadow: Some(ResolvedTextShadow {
                color: Rgba([255, 0, 0, 255]),
                offset_x: 3.0,
                offset_y: 3.0,
                blur: 1.0,
                opacity: 0.8,
            }),
            ..ResolvedTextStyle::default()
        });
        let outline = render(ResolvedTextStyle {
            outline: Some(ResolvedTextOutline {
                color: Rgba([0, 0, 255, 255]),
                width: 2.0,
            }),
            ..ResolvedTextStyle::default()
        });
        let glow = render(ResolvedTextStyle {
            glow: Some(ResolvedTextGlow {
                color: None,
                radius: 8.0,
                opacity: 0.8,
            }),
            ..ResolvedTextStyle::default()
        });
        let gradient = render(ResolvedTextStyle {
            gradient: Some(ResolvedTextGradient {
                color: Rgba([0, 255, 0, 255]),
                direction: crate::config::GradientDirection::Horizontal,
            }),
            ..ResolvedTextStyle::default()
        });
        for (name, styled) in [
            ("shadow", &shadow),
            ("outline", &outline),
            ("glow", &glow),
            ("gradient", &gradient),
        ] {
            assert_ne!(&base, styled, "{name} should change rendering");
        }

        // Styled text still combines with the animated glow effect.
        let mut styled_glow = canvas();
        animation(|config| {
            config.kind = TextAnimationKind::Glow;
            config.style.outline = Some(ResolvedTextOutline {
                color: Rgba([255, 255, 255, 255]),
                width: 1.0,
            });
        })
        .draw(&mut styled_glow, 0.25);
        assert!(painted(&styled_glow) > 100);

        // Transparent fill can still show an outline.
        let mut outlined = canvas();
        animation(|config| {
            config.color = Rgba([255, 255, 255, 0]);
            config.style.outline = Some(ResolvedTextOutline {
                color: Rgba([255, 255, 255, 255]),
                width: 2.0,
            });
        })
        .draw(&mut outlined, 0.0);
        assert!(painted(&outlined) > 0);
    }

    #[test]
    fn transparent_or_empty_text_leaves_the_canvas_untouched() {
        let mut image = canvas();
        animation(|config| config.opacity = 0.0).draw(&mut image, 0.2);
        assert_eq!(painted(&image), 0);

        let mut image = canvas();
        animation(|config| config.text.clear()).draw(&mut image, 0.2);
        assert_eq!(painted(&image), 0);
    }
}
