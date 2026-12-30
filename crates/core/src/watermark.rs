//! Text watermark rendering.
//!
//! The watermark is drawn onto every composed frame after the images and
//! crossfades have been rendered. Text is laid out glyph by glyph with
//! [`ab_glyph`] so an explicit letter spacing can be applied.

use ab_glyph::{point, Font, FontVec, Glyph, PxScale, PxScaleFont, ScaleFont};
use anyhow::{anyhow, Result};
use image::{Rgba, RgbaImage};

use crate::config::{ResolvedBanner, ResolvedWatermark, WatermarkPosition};

/// Embedded default font (DejaVu Sans, see `assets/fonts/LICENSE-DejaVu.txt`).
const DEFAULT_FONT: &[u8] = include_bytes!("../../../assets/fonts/DejaVuSans.ttf");

/// The font bytes used when a watermark does not configure a font file.
pub fn default_font() -> &'static [u8] {
    DEFAULT_FONT
}

/// Check that `bytes` contain a font [`ab_glyph`] can parse.
pub fn validate_font(bytes: &[u8]) -> Result<()> {
    FontVec::try_from_vec(bytes.to_vec())
        .map(|_| ())
        .map_err(|_| anyhow!("unsupported or invalid font data"))
}

/// Composite a banner clipped to both its rectangle and the image bounds.
pub fn draw_banner(canvas: &mut RgbaImage, banner: &ResolvedBanner) -> Result<()> {
    let width = banner.width.min(canvas.width().saturating_sub(banner.x));
    let height = banner.height.min(canvas.height().saturating_sub(banner.y));
    if width == 0 || height == 0 {
        return Ok(());
    }
    let mut area = image::imageops::crop_imm(canvas, banner.x, banner.y, width, height).to_image();
    for y in 0..height {
        for x in 0..width {
            blend(&mut area, x, y, 1.0, banner.background, 1.0);
        }
    }
    let watermark = ResolvedWatermark {
        text: banner.text.clone(),
        font: std::sync::Arc::new(default_font().to_vec()),
        font_name: "embedded DejaVu Sans".to_owned(),
        size: banner.font_size,
        letter_spacing: 0.0,
        color: banner.color,
        opacity: 1.0,
        position: WatermarkPosition::TopLeft,
        margin: 0.0,
        x: Some(0.0),
        y: Some(0.0),
    };
    Watermark::load(&watermark)?.draw(&mut area);
    image::imageops::replace(canvas, &area, i64::from(banner.x), i64::from(banner.y));
    Ok(())
}

/// A loaded watermark, ready to draw onto composed frames.
pub struct Watermark {
    font: FontVec,
    text: String,
    size: f32,
    letter_spacing: f32,
    color: Rgba<u8>,
    opacity: f32,
    position: WatermarkPosition,
    margin: f32,
    x: Option<f32>,
    y: Option<f32>,
}

impl Watermark {
    /// Parse the watermark's font and prepare it for drawing.
    pub fn load(config: &ResolvedWatermark) -> Result<Self> {
        let font = FontVec::try_from_vec((*config.font).clone())
            .map_err(|_| anyhow!("failed to parse font {}", config.font_name))?;
        Ok(Self {
            font,
            text: config.text.clone(),
            size: config.size,
            letter_spacing: config.letter_spacing,
            color: config.color,
            opacity: config.opacity,
            position: config.position,
            margin: config.margin,
            x: config.x,
            y: config.y,
        })
    }

    /// Draw the watermark onto `canvas`, replacing its pixels in place.
    pub fn draw(&self, canvas: &mut RgbaImage) {
        if self.text.is_empty() || self.opacity <= 0.0 || self.color.0[3] == 0 {
            return;
        }

        let scale = PxScale::from(self.size);
        let scaled = self.font.as_scaled(scale);
        let width = self.text_width(&scaled);
        let ascent = scaled.ascent();
        let height = ascent - scaled.descent();
        let (left, top) = self.origin(canvas, width, height);
        let baseline = top + ascent;

        let mut caret = left;
        let mut previous = None;
        for character in self.text.chars() {
            let id = scaled.glyph_id(character);
            if let Some(previous) = previous {
                caret += scaled.kern(previous, id);
            }
            let glyph = Glyph {
                id,
                scale,
                position: point(caret, baseline),
            };
            if let Some(outlined) = scaled.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                let origin_x = bounds.min.x.round() as i32;
                let origin_y = bounds.min.y.round() as i32;
                let color = self.color;
                let opacity = self.opacity;
                outlined.draw(|x, y, coverage| {
                    let x = x as i32 + origin_x;
                    let y = y as i32 + origin_y;
                    if x >= 0 && y >= 0 {
                        blend(canvas, x as u32, y as u32, coverage, color, opacity);
                    }
                });
            }
            caret += scaled.h_advance(id) + self.letter_spacing;
            previous = Some(id);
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
    use crate::config::WatermarkPosition;
    use std::sync::Arc;

    fn watermark(overrides: impl FnOnce(&mut ResolvedWatermark)) -> Watermark {
        let mut config = ResolvedWatermark {
            text: "WATER".to_owned(),
            font: Arc::new(DEFAULT_FONT.to_vec()),
            font_name: "embedded".to_owned(),
            size: 32.0,
            letter_spacing: 0.0,
            color: Rgba([255, 255, 255, 255]),
            opacity: 1.0,
            position: WatermarkPosition::TopLeft,
            margin: 4.0,
            x: None,
            y: None,
        };
        overrides(&mut config);
        Watermark::load(&config).unwrap()
    }

    fn canvas() -> RgbaImage {
        RgbaImage::from_pixel(200, 100, Rgba([0, 0, 0, 255]))
    }

    fn painted(image: &RgbaImage) -> usize {
        image
            .pixels()
            .filter(|pixel| pixel.0 != [0, 0, 0, 255])
            .count()
    }

    #[test]
    fn banner_clips_and_composites_alpha() {
        let mut image = RgbaImage::from_pixel(8, 8, Rgba([0, 0, 255, 255]));
        let mut banner = ResolvedBanner {
            text: String::new(),
            x: 6,
            y: 6,
            width: 10,
            height: 10,
            font_size: 12.0,
            color: Rgba([255, 255, 255, 255]),
            background: Rgba([255, 0, 0, 128]),
        };
        draw_banner(&mut image, &banner).unwrap();
        assert_eq!(image.get_pixel(5, 6).0, [0, 0, 255, 255]);
        assert_eq!(image.get_pixel(7, 7).0, [128, 0, 127, 255]);
        let previous = image.clone();
        banner.x = 8;
        draw_banner(&mut image, &banner).unwrap();
        assert_eq!(image, previous);
    }

    #[test]
    fn draws_visible_text_at_the_requested_position() {
        let mut top_left = canvas();
        watermark(|_| {}).draw(&mut top_left);
        assert!(painted(&top_left) > 100);
        assert!(top_left
            .enumerate_pixels()
            .all(|(x, y, pixel)| *pixel == Rgba([0, 0, 0, 255]) || (x < 100 && y < 60)));

        let mut bottom_right = canvas();
        watermark(|config| config.position = WatermarkPosition::BottomRight)
            .draw(&mut bottom_right);
        assert!(bottom_right
            .enumerate_pixels()
            .any(|(x, y, pixel)| x > 140 && y > 70 && *pixel != Rgba([0, 0, 0, 255])));
        assert_ne!(top_left, bottom_right);
    }

    #[test]
    fn coordinates_override_the_anchor_per_axis() {
        let mut image = canvas();
        watermark(|config| {
            config.text = "HI".to_owned();
            config.size = 24.0;
            config.x = Some(60.0);
            config.y = Some(20.0);
        })
        .draw(&mut image);
        let painted: Vec<_> = image
            .enumerate_pixels()
            .filter(|(_, _, pixel)| pixel.0 != [0, 0, 0, 255])
            .map(|(x, y, _)| (x, y))
            .collect();
        assert!(!painted.is_empty());
        assert!(painted.iter().all(|&(x, y)| x >= 60 && y >= 20));

        // Supplying only one coordinate overrides that axis and leaves the
        // other axis under the named anchor's control.
        let mut partial = canvas();
        watermark(|config| {
            config.text = "HI".to_owned();
            config.size = 24.0;
            config.position = WatermarkPosition::BottomRight;
            config.x = Some(6.0);
        })
        .draw(&mut partial);
        let painted: Vec<_> = partial
            .enumerate_pixels()
            .filter(|(_, _, pixel)| pixel.0 != [0, 0, 0, 255])
            .map(|(x, y, _)| (x, y))
            .collect();
        assert!(!painted.is_empty());
        assert!(painted.iter().all(|&(x, y)| x < 60 && y > 50));
    }

    #[test]
    fn size_letter_spacing_colour_and_opacity_change_the_result() {
        let render = |overrides: fn(&mut ResolvedWatermark)| {
            let mut image = canvas();
            watermark(overrides).draw(&mut image);
            image
        };

        let base = render(|_| {});
        assert_ne!(base, render(|config| config.size = 48.0));
        assert_ne!(base, render(|config| config.letter_spacing = 6.0));
        assert_ne!(base, render(|config| config.color = Rgba([255, 0, 0, 255])));
        let faded = render(|config| config.opacity = 0.5);
        assert_ne!(base, faded);
        let brightness = |image: &RgbaImage| {
            image
                .pixels()
                .map(|pixel| u64::from(pixel.0[0]) + u64::from(pixel.0[1]) + u64::from(pixel.0[2]))
                .sum::<u64>()
        };
        assert!(brightness(&faded) < brightness(&base));
    }

    #[test]
    fn transparent_or_empty_watermarks_leave_the_canvas_untouched() {
        let mut image = canvas();
        watermark(|config| config.opacity = 0.0).draw(&mut image);
        assert_eq!(painted(&image), 0);

        let mut image = canvas();
        watermark(|config| config.text.clear()).draw(&mut image);
        assert_eq!(painted(&image), 0);
    }

    #[test]
    fn invalid_font_data_is_rejected() {
        assert!(validate_font(b"not a font").is_err());
        assert!(validate_font(DEFAULT_FONT).is_ok());
    }
}
