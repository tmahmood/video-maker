//! Animated text overlay rendering.
//!
//! Unlike entry/exit animations, text animations are applied continuously while
//! the text remains visible above the image. The overlay is drawn after the
//! composed frame (and after the optional static watermark), using global video
//! time so it is independent of the image timeline.

use ab_glyph::{point, Font, FontVec, Glyph, GlyphId, PxScale, PxScaleFont, ScaleFont};
use anyhow::{anyhow, Result};
use image::{Rgba, RgbaImage};

use crate::config::{
    ResolvedTextAnimation, TextAnimationKind, TextAnimationSecondary, WatermarkPosition,
};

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
        })
    }

    /// Draw the animated text onto `canvas` at global video `time` in seconds.
    pub fn draw(&self, canvas: &mut RgbaImage, time: f64) {
        if self.text.is_empty() || self.opacity <= 0.0 {
            return;
        }
        let animated_color = self.kind == TextAnimationKind::Rainbow
            || self.secondary_effect == TextAnimationSecondary::ColorTransition;
        if !animated_color && self.color.0[3] == 0 {
            return;
        }

        let phase = std::f64::consts::TAU * self.speed * time;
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

        let mut caret = left;
        let mut previous = None;
        for (index, character) in self.text.chars().enumerate() {
            let id = scaled.glyph_id(character);
            if let Some(previous) = previous {
                caret += scaled.kern(previous, id);
            }
            let (offset_x, offset_y) = self.glyph_offset(index, time, phase);
            let x = caret + offset_x;
            let y = baseline + offset_y;
            let color = self.glyph_color(index, time);

            if glow_radius > 0.25 {
                self.draw_glow(&scaled, font_scale, id, x, y, color, glow_radius, canvas);
            }
            self.draw_glyph(&scaled, font_scale, id, x, y, color, self.opacity, canvas);

            caret += scaled.h_advance(id) + self.letter_spacing;
            previous = Some(id);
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

/// Alpha-composite one antialiased glyph sample onto the canvas.
fn blend(canvas: &mut RgbaImage, x: u32, y: u32, coverage: f32, color: Rgba<u8>, opacity: f32) {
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
    fn transparent_or_empty_text_leaves_the_canvas_untouched() {
        let mut image = canvas();
        animation(|config| config.opacity = 0.0).draw(&mut image, 0.2);
        assert_eq!(painted(&image), 0);

        let mut image = canvas();
        animation(|config| config.text.clear()).draw(&mut image, 0.2);
        assert_eq!(painted(&image), 0);
    }
}
