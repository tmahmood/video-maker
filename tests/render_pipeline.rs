//! End-to-end tests for the render pipeline and the CLI's init command.

use std::fs::File;
use std::io::BufReader;
use std::process::Command;

use animation_builder::{AppConfig, Engine};
use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, Rgba, RgbaImage};

fn ffmpeg_available() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

fn make_image(path: &std::path::Path, colour: [u8; 3]) {
    let image = RgbaImage::from_pixel(120, 90, Rgba([colour[0], colour[1], colour[2], 255]));
    image.save(path).unwrap();
}

fn make_sized_image(path: &std::path::Path, width: u32, height: u32, colour: [u8; 3]) {
    let image = RgbaImage::from_pixel(width, height, Rgba([colour[0], colour[1], colour[2], 255]));
    image.save(path).unwrap();
}

#[test]
fn timeline_text_clips_overlap_and_follow_entry_and_clip_timing() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 160, 90, [0, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    std::fs::write(
        &path,
        r##"
        [output]
        width = 160
        height = 90
        fps = 10
        background = "#000000"

        [[images]]
        path = "a.png"
        duration = 3.0
        fit = "stretch"

        [images.entry]
        type = "none"

        [images.exit]
        type = "none"

        [[text_animations]]
        text = "FIRST"
        start = 0.5
        duration = 1.5
        type = "none"
        position = "top-left"
        x = 10.0
        y = 10.0
        size = 24.0

        [text_animations.entry]
        type = "fade"
        duration = 0.5

        [text_animations.exit]
        type = "fade"
        duration = 0.5

        [[text_animations]]
        text = "SECOND"
        start = 1.0
        duration = 1.5
        type = "none"
        position = "top-left"
        x = 95.0
        y = 10.0
        size = 24.0

        [text_animations.entry]
        type = "slide"
        duration = 0.5
        direction = "left"
        "##,
    )
    .unwrap();

    let config = animation_builder::UserConfig::load(&path).unwrap();
    let mut without_text = config.clone();
    without_text.text_animations.clear();
    let engine = Engine::with_defaults();
    let baseline_at_entry = engine.preview_frame(&without_text, &path, 0, 0.5).unwrap();
    let at_entry = engine.preview_frame(&config, &path, 0, 0.5).unwrap();
    assert_eq!(at_entry, baseline_at_entry);

    let baseline_during = engine.preview_frame(&without_text, &path, 0, 1.5).unwrap();
    let during = engine.preview_frame(&config, &path, 0, 1.5).unwrap();
    assert_ne!(during, baseline_during);
    let lit_pixels = |x_range: std::ops::Range<u32>| {
        let mut count = 0;
        for y in 0..50 {
            for x in x_range.clone() {
                if during.get_pixel(x, y).0[..3]
                    .iter()
                    .any(|channel| *channel > 32)
                {
                    count += 1;
                }
            }
        }
        count
    };
    assert!(lit_pixels(0..80) > 0, "first clip should be visible");
    assert!(
        lit_pixels(80..160) > 0,
        "overlapping second clip should be visible"
    );

    let baseline_after = engine.preview_frame(&without_text, &path, 0, 2.75).unwrap();
    let after = engine.preview_frame(&config, &path, 0, 2.75).unwrap();
    assert_eq!(after, baseline_after);
}

#[test]
fn typewriter_reveals_text_one_character_at_a_time_and_holds_the_result() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 160, 90, [0, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    std::fs::write(
        &path,
        r##"
        [output]
        width = 160
        height = 90
        fps = 10
        background = "#000000"

        [[images]]
        path = "a.png"
        duration = 3.0
        fit = "stretch"

        [images.entry]
        type = "none"

        [images.exit]
        type = "none"

        [text_animation]
        text = "TYPE"
        type = "typewriter"
        speed = 2.0
        position = "top-left"
        x = 10.0
        y = 10.0
        size = 24.0
        "##,
    )
    .unwrap();

    let config = animation_builder::UserConfig::load(&path).unwrap();
    let mut without_text = config.clone();
    without_text.text_animation = None;
    let mut static_text = config.clone();
    static_text.text_animation.as_mut().unwrap().kind =
        Some(animation_builder::TextAnimationKind::None);
    let engine = Engine::with_defaults();

    let before_first_character = engine.preview_frame(&config, &path, 0, 0.49).unwrap();
    assert_eq!(
        before_first_character,
        engine.preview_frame(&without_text, &path, 0, 0.49).unwrap()
    );

    let one_character = engine.preview_frame(&config, &path, 0, 0.5).unwrap();
    let two_characters = engine.preview_frame(&config, &path, 0, 1.0).unwrap();
    assert_ne!(one_character, before_first_character);
    assert_ne!(two_characters, one_character);

    let completed = engine.preview_frame(&config, &path, 0, 2.0).unwrap();
    assert_eq!(
        completed,
        engine.preview_frame(&static_text, &path, 0, 2.0).unwrap()
    );
}

#[test]
fn typewriter_text_clip_starts_revealing_at_its_timeline_position() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 160, 90, [0, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    std::fs::write(
        &path,
        r##"
        [output]
        width = 160
        height = 90
        fps = 10
        background = "#000000"

        [[images]]
        path = "a.png"
        duration = 4.0
        fit = "stretch"

        [images.entry]
        type = "none"

        [images.exit]
        type = "none"

        [[text_animations]]
        text = "TYPE"
        start = 0.5
        duration = 3.0
        type = "typewriter"
        speed = 2.0
        position = "top-left"
        x = 10.0
        y = 10.0
        size = 24.0

        [text_animations.entry]
        type = "none"

        [text_animations.exit]
        type = "none"
        "##,
    )
    .unwrap();

    let config = animation_builder::UserConfig::load(&path).unwrap();
    let mut without_clip = config.clone();
    without_clip.text_animations.clear();
    let mut static_text = config.clone();
    static_text.text_animations[0].animation.kind =
        Some(animation_builder::TextAnimationKind::None);
    let engine = Engine::with_defaults();

    let before_first_character = engine.preview_frame(&config, &path, 0, 0.99).unwrap();
    assert_eq!(
        before_first_character,
        engine.preview_frame(&without_clip, &path, 0, 0.99).unwrap()
    );
    let one_character = engine.preview_frame(&config, &path, 0, 1.0).unwrap();
    let two_characters = engine.preview_frame(&config, &path, 0, 1.5).unwrap();
    assert_ne!(one_character, before_first_character);
    assert_ne!(two_characters, one_character);
    assert_eq!(
        engine.preview_frame(&config, &path, 0, 2.5).unwrap(),
        engine.preview_frame(&static_text, &path, 0, 2.5).unwrap()
    );
}

#[test]
fn path_text_animation_travels_from_the_drawn_path_and_settles_in_place() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 160, 90, [0, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    std::fs::write(
        &path,
        r##"
        [output]
        width = 160
        height = 90
        fps = 10
        background = "#000000"

        [[images]]
        path = "a.png"
        duration = 3.0
        fit = "stretch"

        [images.entry]
        type = "none"

        [images.exit]
        type = "none"

        [text_animation]
        text = "PATH"
        type = "path"
        path = [{ x = 0.05, y = 0.2 }, { x = 0.5, y = 0.85 }, { x = 0.95, y = 0.2 }]
        speed = 1.0
        position = "top-left"
        x = 10.0
        y = 10.0
        size = 24.0
        "##,
    )
    .unwrap();

    let config = animation_builder::UserConfig::load(&path).unwrap();
    let mut without_text = config.clone();
    without_text.text_animation = None;
    let mut static_text = config.clone();
    static_text.text_animation.as_mut().unwrap().kind =
        Some(animation_builder::TextAnimationKind::None);
    let engine = Engine::with_defaults();

    let start = engine.preview_frame(&config, &path, 0, 0.0).unwrap();
    assert_eq!(
        start,
        engine.preview_frame(&without_text, &path, 0, 0.0).unwrap()
    );

    let travelling = engine.preview_frame(&config, &path, 0, 0.35).unwrap();
    let later = engine.preview_frame(&config, &path, 0, 0.55).unwrap();
    let settling = engine.preview_frame(&config, &path, 0, 0.85).unwrap();
    let settled = engine.preview_frame(&config, &path, 0, 1.0).unwrap();
    assert_ne!(travelling, start);
    assert_ne!(travelling, later);
    assert_ne!(settling, later);
    assert_eq!(
        settled,
        engine.preview_frame(&static_text, &path, 0, 1.0).unwrap()
    );
    assert_eq!(
        engine.preview_frame(&config, &path, 0, 2.0).unwrap(),
        engine.preview_frame(&static_text, &path, 0, 2.0).unwrap()
    );
}

#[test]
fn path_text_clip_starts_travelling_at_its_timeline_position() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 160, 90, [0, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    std::fs::write(
        &path,
        r##"
        [output]
        width = 160
        height = 90
        fps = 10
        background = "#000000"

        [[images]]
        path = "a.png"
        duration = 4.0
        fit = "stretch"

        [images.entry]
        type = "none"

        [images.exit]
        type = "none"

        [[text_animations]]
        text = "PATH"
        start = 0.5
        duration = 3.0
        type = "path"
        path = [{ x = 0.05, y = 0.2 }, { x = 0.5, y = 0.85 }, { x = 0.95, y = 0.2 }]
        speed = 1.0
        position = "top-left"
        x = 10.0
        y = 10.0
        size = 24.0

        [text_animations.entry]
        type = "none"

        [text_animations.exit]
        type = "none"
        "##,
    )
    .unwrap();

    let config = animation_builder::UserConfig::load(&path).unwrap();
    let mut without_clip = config.clone();
    without_clip.text_animations.clear();
    let mut static_text = config.clone();
    static_text.text_animations[0].animation.kind =
        Some(animation_builder::TextAnimationKind::None);
    let engine = Engine::with_defaults();

    assert_eq!(
        engine.preview_frame(&config, &path, 0, 0.49).unwrap(),
        engine.preview_frame(&without_clip, &path, 0, 0.49).unwrap()
    );
    let travelling = engine.preview_frame(&config, &path, 0, 0.85).unwrap();
    let later = engine.preview_frame(&config, &path, 0, 1.05).unwrap();
    let start = engine.preview_frame(&config, &path, 0, 0.5).unwrap();
    assert_ne!(travelling, start);
    assert_ne!(travelling, later);
    assert_eq!(
        engine.preview_frame(&config, &path, 0, 1.5).unwrap(),
        engine.preview_frame(&static_text, &path, 0, 1.5).unwrap()
    );
}

#[test]
fn bevel_is_applied_from_global_and_image_effects_in_preview() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 40, 40, [128, 128, 128]);
    let path = dir.path().join("usrcfg.toml");
    let preview = |global: &str, image_effects: &str| {
        std::fs::write(
            &path,
            format!(
                r#"
            [output]
            width = 40
            height = 40
            {global}
            [[images]]
            path = "a.png"
            duration = 2.0
            fit = "stretch"
            {image_effects}
        "#
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, 1.0)
            .unwrap()
    };
    for (global, image_effects) in [
        ("[effects]\nbevel_width = 4\nbevel_strength = 0.5", ""),
        (
            "",
            "[images.effects]\nbevel_width = 4\nbevel_strength = 0.5",
        ),
    ] {
        let frame = preview(global, image_effects);
        assert!(frame.get_pixel(20, 0)[0] > 128);
        assert!(frame.get_pixel(20, 39)[0] < 128);
        assert_eq!(frame.get_pixel(20, 20)[0], 128);
    }
}

#[test]
fn renders_a_video_from_a_usrcfg() {
    if !ffmpeg_available() {
        eprintln!("skipping render test: ffmpeg not available");
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    make_image(&dir.path().join("a.png"), [220, 60, 40]);
    make_image(&dir.path().join("b.png"), [30, 70, 200]);

    let usrcfg = r##"
        [output]
        path = "out.mp4"
        width = 160
        height = 120
        fps = 10
        background = "#123456"

        [effects]
        saturation = 1.2
        vignette = 0.1

        [[images]]
        path = "a.png"
        duration = 0.5

        [images.entry]
        type = "slide"
        direction = "left"
        duration = 0.2

        [images.exit]
        type = "zoom-out"
        duration = 0.2

        [[images]]
        path = "b.png"
        duration = 0.5
        fit = "cover"

        [images.entry]
        type = "rotate"
        duration = 0.2
        degrees = 18.0

        [images.effects]
        vignette = 0.3
        contrast = 1.2
    "##;
    let usrcfg_path = dir.path().join("usrcfg.toml");
    std::fs::write(&usrcfg_path, usrcfg).unwrap();

    let engine = Engine::new(AppConfig::default());
    let report = engine.render_file(&usrcfg_path).unwrap();

    assert_eq!(report.output_path, dir.path().join("out.mp4"));
    assert_eq!(report.width, 160);
    assert_eq!(report.height, 120);
    assert_eq!(report.fps, 10);
    assert_eq!(report.image_count, 2);
    assert_eq!(report.frames, 10);
    assert!(report.file_size_bytes > 0);
    assert!(dir.path().join("out.mp4").is_file());
}

#[test]
fn break_away_shatters_the_image_and_is_seeded() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 80, 60, [255, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    let render = |seed: u64, time: f64| {
        std::fs::write(
            &path,
            format!(
                r##"
                [output]
                width = 80
                height = 60
                background = "#000000"
                [[images]]
                path = "a.png"
                duration = 2.0
                fit = "stretch"
                [images.entry]
                type = "break-away"
                duration = 1.0
                easing = "linear"
                break_seed = {seed}
                [images.exit]
                type = "none"
            "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };

    assert!(render(1, 0.0).pixels().all(|pixel| pixel.0[0] == 0));
    assert!(render(1, 1.0).pixels().all(|pixel| pixel.0[0] == 255));
    let middle = render(1, 0.5);
    assert!(middle.pixels().any(|pixel| pixel.0[0] == 0));
    assert!(middle.pixels().any(|pixel| pixel.0[0] > 0));
    assert_eq!(middle, render(1, 0.5));
    assert_ne!(middle, render(2, 0.5));
}

#[test]
fn watermark_is_on_every_frame_and_respects_its_options() {
    let dir = tempfile::tempdir().unwrap();
    make_image(&dir.path().join("a.png"), [0, 0, 0]);
    std::fs::write(
        dir.path().join("custom.ttf"),
        animation_builder::watermark::default_font(),
    )
    .unwrap();
    let path = dir.path().join("usrcfg.toml");
    let render = |watermark: &str, time: f64| {
        std::fs::write(
            &path,
            format!(
                r##"
                [output]
                width = 160
                height = 90
                background = "#000000"
                [[images]]
                path = "a.png"
                duration = 1.0
                fit = "stretch"
                [images.entry]
                type = "none"
                [images.exit]
                type = "none"
                {watermark}
            "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };

    let watermark = r##"
        [watermark]
        text = "HELLO"
        size = 24
        color = "#ff0000"
        position = "top-left"
        margin = 4
    "##;
    assert_eq!(render(watermark, 0.0), render(watermark, 0.9));

    let frame = render(watermark, 0.5);
    assert!(frame.pixels().any(|pixel| pixel.0[0] > 0));
    assert!(frame
        .enumerate_pixels()
        .all(|(x, y, pixel)| pixel.0[0] == 0 || (x < 140 && y < 60)));
    assert!(render("", 0.5)
        .pixels()
        .all(|pixel| pixel.0 == [0, 0, 0, 255]));

    let larger = watermark.replace("size = 24", "size = 36");
    let spaced = watermark.replace("margin = 4", "margin = 4\n        letter_spacing = 8");
    let moved = watermark.replace("top-left", "bottom-right");
    assert_ne!(frame, render(&larger, 0.5));
    assert_ne!(frame, render(&spaced, 0.5));
    assert_ne!(frame, render(&moved, 0.5));

    let custom_font = watermark.replace("margin = 4", "margin = 4\n        font = \"custom.ttf\"");
    assert_eq!(frame, render(&custom_font, 0.5));

    let coordinates = watermark.replace("margin = 4", "margin = 4\n        x = 50\n        y = 40");
    let coordinate_frame = render(&coordinates, 0.5);
    assert_ne!(frame, coordinate_frame);
    let red_pixels: Vec<_> = coordinate_frame
        .enumerate_pixels()
        .filter(|(_, _, pixel)| pixel.0[0] > 0)
        .map(|(x, y, _)| (x, y))
        .collect();
    assert!(!red_pixels.is_empty());
    assert!(red_pixels.iter().all(|&(x, y)| x >= 50 && y >= 40));
}

#[test]
fn text_style_effects_render_for_watermarks_and_animated_text() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 160, 90, [20, 20, 20]);
    let path = dir.path().join("usrcfg.toml");
    let render = |watermark_style: &str, animation_style: &str| {
        std::fs::write(
            &path,
            format!(
                r##"
                [output]
                width = 160
                height = 90
                background = "#000000"

                [[images]]
                path = "a.png"
                duration = 0.5
                fit = "stretch"
                [images.entry]
                type = "none"
                [images.exit]
                type = "none"

                [watermark]
                text = "FX"
                size = 26
                position = "top-left"
                x = 4
                y = 4
                color = "#ffffff"
                {watermark_style}

                [text_animation]
                text = "FX"
                type = "none"
                size = 26
                position = "bottom-right"
                x = 60
                y = 50
                color = "#ffffff"
                {animation_style}
            "##,
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, 0.1)
            .unwrap()
    };

    let base = render("", "");
    let effects = [
        ("shadow", "shadow_color = \"#ff0000\"\nshadow_offset_x = 3\nshadow_offset_y = 3\nshadow_blur = 2\nshadow_opacity = 0.9"),
        ("outline", "outline_color = \"#0000ff\"\noutline_width = 2"),
        ("glow", "glow_color = \"#00ff00\"\nglow_radius = 6\nglow_opacity = 0.7"),
        ("gradient", "gradient_color = \"#ff00ff\"\ngradient_direction = \"horizontal\""),
    ];
    for (name, style) in effects {
        let styled_watermark = render(style, "");
        assert_ne!(
            base, styled_watermark,
            "watermark {name} style should change the rendered frame"
        );
        assert_eq!(
            styled_watermark,
            render(style, ""),
            "watermark {name} style should render deterministically"
        );
        let styled_animation = render("", style);
        assert_ne!(
            base, styled_animation,
            "animated text {name} style should change the rendered frame"
        );
    }
}

#[test]
fn liquid_transitions_render_entry_exit_and_options() {
    let dir = tempfile::tempdir().unwrap();
    make_image(&dir.path().join("a.png"), [255, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    let render = |entry: &str, entry_extra: &str, exit: &str, exit_extra: &str, time: f64| {
        std::fs::write(
            &path,
            format!(
                r##"
                [output]
                width = 80
                height = 60
                background = "#000000"
                [[images]]
                path = "a.png"
                duration = 2.0
                fit = "stretch"
                [images.entry]
                type = "{entry}"
                duration = 1.0
                easing = "linear"
                {entry_extra}
                [images.exit]
                type = "{exit}"
                duration = 1.0
                easing = "linear"
                {exit_extra}
            "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };
    let black = |frame: &RgbaImage| frame.pixels().all(|pixel| pixel.0 == [0, 0, 0, 255]);
    let has_black = |frame: &RgbaImage| frame.pixels().any(|pixel| pixel.0 == [0, 0, 0, 255]);
    let has_red = |frame: &RgbaImage| frame.pixels().any(|pixel| pixel.0[0] > 0);

    for (kind, options, variant) in [
        (
            "liquid-streaks",
            "streak_count = 10\nstreak_angle = -20\nstreak_seed = 7",
            "streak_count = 10\nstreak_angle = -20\nstreak_seed = 8",
        ),
        (
            "liquid-drops",
            "drop_count = 20\ndrop_size = 0.22\ndrop_seed = 7",
            "drop_count = 20\ndrop_size = 0.22\ndrop_seed = 8",
        ),
        (
            "liquid-swirl",
            "swirl_count = 8\nswirl_twist = 1.5\nswirl_seed = 7",
            "swirl_count = 8\nswirl_twist = 1.5\nswirl_seed = 8",
        ),
    ] {
        assert!(black(&render(kind, options, "none", "", 0.0)));
        assert_eq!(
            render(kind, options, "none", "", 1.0),
            RgbaImage::from_pixel(80, 60, Rgba([255, 0, 0, 255]))
        );
        let middle = render(kind, options, "none", "", 0.45);
        assert!(has_black(&middle) && has_red(&middle));
        assert_eq!(middle, render(kind, options, "none", "", 0.45));
        assert_ne!(middle, render(kind, variant, "none", "", 0.45));

        assert_eq!(
            render("none", "", kind, options, 0.0),
            RgbaImage::from_pixel(80, 60, Rgba([255, 0, 0, 255]))
        );
        let exit_middle = render("none", "", kind, options, 1.5);
        assert!(has_black(&exit_middle) && has_red(&exit_middle));
        assert!(black(&render("none", "", kind, options, 2.0)));
    }
}

#[test]
fn pixel_transition_renders_entry_exit_and_block_sizes() {
    let dir = tempfile::tempdir().unwrap();
    make_image(&dir.path().join("a.png"), [255, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    let render = |entry: &str, entry_extra: &str, exit: &str, exit_extra: &str, time: f64| {
        std::fs::write(
            &path,
            format!(
                r##"
                    [output]
                    width = 80
                    height = 60
                    background = "#000000"
                    [[images]]
                    path = "a.png"
                    duration = 2.0
                    fit = "stretch"
                    [images.entry]
                    type = "{entry}"
                    duration = 1.0
                    easing = "linear"
                    {entry_extra}
                    [images.exit]
                    type = "{exit}"
                    duration = 1.0
                    easing = "linear"
                    {exit_extra}
                "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };
    let black = |frame: &RgbaImage| frame.pixels().all(|pixel| pixel.0 == [0, 0, 0, 255]);
    let has_black = |frame: &RgbaImage| frame.pixels().any(|pixel| pixel.0 == [0, 0, 0, 255]);
    let has_red = |frame: &RgbaImage| frame.pixels().any(|pixel| pixel.0[0] > 0);

    let options = "pixel_width = 20\npixel_height = 15";
    let alias = "width = 20\nheight = 15";
    assert!(black(&render("pixel", options, "none", "", 0.0)));
    assert_eq!(
        render("pixel", options, "none", "", 1.0),
        RgbaImage::from_pixel(80, 60, Rgba([255, 0, 0, 255]))
    );
    let middle = render("pixel", options, "none", "", 0.45);
    assert!(has_black(&middle) && has_red(&middle));
    assert_eq!(middle, render("pixel", options, "none", "", 0.45));
    assert_eq!(middle, render("pixel", alias, "none", "", 0.45));
    assert_ne!(
        middle,
        render(
            "pixel",
            "pixel_width = 10\npixel_height = 10",
            "none",
            "",
            0.45
        )
    );
    assert_ne!(
        middle,
        render(
            "pixel",
            "pixel_width = 20\npixel_height = 30",
            "none",
            "",
            0.45
        )
    );

    assert_eq!(
        render("none", "", "pixel", options, 0.0),
        RgbaImage::from_pixel(80, 60, Rgba([255, 0, 0, 255]))
    );
    let exit_middle = render("none", "", "pixel", options, 1.5);
    assert!(has_black(&exit_middle) && has_red(&exit_middle));
    assert!(black(&render("none", "", "pixel", options, 2.0)));
}

#[test]
fn card_wipe_collects_image_in_3d_and_supports_entry_exit_and_options() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 80, 60, [255, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    let render = |entry: &str, entry_extra: &str, exit: &str, exit_extra: &str, time: f64| {
        std::fs::write(
            &path,
            format!(
                r##"
                [output]
                width = 80
                height = 60
                background = "#000000"
                [[images]]
                path = "a.png"
                duration = 2.0
                fit = "stretch"
                [images.entry]
                type = "{entry}"
                duration = 1.0
                easing = "linear"
                {entry_extra}
                [images.exit]
                type = "{exit}"
                duration = 1.0
                easing = "linear"
                {exit_extra}
            "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };
    let black = |frame: &RgbaImage| frame.pixels().all(|pixel| pixel.0 == [0, 0, 0, 255]);
    let has_black = |frame: &RgbaImage| frame.pixels().any(|pixel| pixel.0 == [0, 0, 0, 255]);
    let has_red = |frame: &RgbaImage| frame.pixels().any(|pixel| pixel.0[0] > 0);

    let options = "card_columns = 8\ncard_rows = 6\ncard_seed = 7";
    assert!(black(&render("card-wipe", options, "none", "", 0.0)));
    assert_eq!(
        render("card-wipe", options, "none", "", 1.0),
        RgbaImage::from_pixel(80, 60, Rgba([255, 0, 0, 255]))
    );
    let middle = render("card-wipe", options, "none", "", 0.45);
    assert!(has_black(&middle) && has_red(&middle));
    assert_eq!(middle, render("card-wipe", options, "none", "", 0.45));
    assert_ne!(
        middle,
        render(
            "card-wipe",
            "card_columns = 8\ncard_rows = 6\ncard_seed = 8",
            "none",
            "",
            0.45
        )
    );

    for alternative in [
        "card_columns = 4\ncard_rows = 3\ncard_seed = 7",
        "card_columns = 8\ncard_rows = 6\ncard_depth = 2.5\ncard_seed = 7",
        "card_columns = 8\ncard_rows = 6\ncard_rotation = 20\ncard_seed = 7",
        "card_columns = 8\ncard_rows = 6\ncard_distance = 1.0\ncard_seed = 7",
        "card_columns = 8\ncard_rows = 6\ndirection = \"right\"\ncard_seed = 7",
    ] {
        assert_ne!(
            middle,
            render("card-wipe", alternative, "none", "", 0.45),
            "option did not affect rendering: {alternative}"
        );
    }

    // The wipe is directional: a left-start wave forms the left side first,
    // while a right-start wave forms the right side first.
    let red_by_side = |frame: &RgbaImage| {
        let mut left = 0u32;
        let mut right = 0u32;
        for (x, _y, pixel) in frame.enumerate_pixels() {
            if pixel.0[0] > 0 {
                if x < 40 {
                    left += 1;
                } else {
                    right += 1;
                }
            }
        }
        (left, right)
    };
    let left_wave = red_by_side(&render(
        "card-wipe",
        "card_columns = 6\ncard_rows = 4\ndirection = \"left\"\ncard_seed = 3",
        "none",
        "",
        0.3,
    ));
    let right_wave = red_by_side(&render(
        "card-wipe",
        "card_columns = 6\ncard_rows = 4\ndirection = \"right\"\ncard_seed = 3",
        "none",
        "",
        0.3,
    ));
    assert!(left_wave.0 > left_wave.1, "left wave: {left_wave:?}");
    assert!(right_wave.1 > right_wave.0, "right wave: {right_wave:?}");

    assert_eq!(
        render("none", "", "card-wipe", options, 0.0),
        RgbaImage::from_pixel(80, 60, Rgba([255, 0, 0, 255]))
    );
    let exit_middle = render("none", "", "card-wipe", options, 1.5);
    assert!(has_black(&exit_middle) && has_red(&exit_middle));
    assert!(black(&render("none", "", "card-wipe", options, 2.0)));
}

#[test]
fn card_wipe_exit_reveals_next_image_backdrop() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 80, 60, [255, 0, 0]);
    make_sized_image(&dir.path().join("b.png"), 80, 60, [0, 0, 255]);
    let path = dir.path().join("usrcfg.toml");
    std::fs::write(
        &path,
        r##"
        [output]
        width = 80
        height = 60
        background = "#000000"
        [[images]]
        path = "a.png"
        duration = 2.0
        fit = "stretch"
        [images.entry]
        type = "none"
        [images.exit]
        type = "card-wipe"
        duration = 1.0
        easing = "linear"
        card_columns = 6
        card_rows = 4
        card_seed = 5
        [[images]]
        path = "b.png"
        duration = 1.0
        fit = "stretch"
        [images.entry]
        type = "none"
        [images.exit]
        type = "none"
        "##,
    )
    .unwrap();
    let config = animation_builder::UserConfig::load(&path).unwrap();
    let preview = |time: f64| {
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };
    let hold = preview(1.0);
    assert!(hold.pixels().all(|pixel| pixel.0 == [255, 0, 0, 255]));
    let exit_middle = preview(1.5);
    assert!(exit_middle.pixels().any(|pixel| pixel.0[2] > pixel.0[0]));
    assert!(exit_middle.pixels().any(|pixel| pixel.0[0] > pixel.0[2]));
    let done = preview(2.0);
    assert!(done.pixels().all(|pixel| pixel.0 == [0, 0, 255, 255]));
}

#[test]
fn burn_entry_reveals_the_image_with_a_ragged_ember_front() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 100, 80, [220, 40, 30]);
    let path = dir.path().join("usrcfg.toml");
    let render = |extra: &str, direction: &str, seed: u64, time: f64| {
        std::fs::write(
            &path,
            format!(
                r##"
                [output]
                width = 100
                height = 80
                background = "#000000"
                [[images]]
                path = "a.png"
                duration = 2.0
                fit = "stretch"
                [images.entry]
                type = "burn"
                duration = 1.0
                easing = "linear"
                direction = "{direction}"
                burn_seed = {seed}
                {extra}
                [images.exit]
                type = "none"
            "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };
    let black = |frame: &RgbaImage| frame.pixels().all(|pixel| pixel.0 == [0, 0, 0, 255]);
    let red = |frame: &RgbaImage| frame.pixels().all(|pixel| pixel.0 == [220, 40, 30, 255]);

    assert!(black(&render("", "left", 5, 0.0)));
    assert!(red(&render("", "left", 5, 1.0)));
    let middle = render("", "left", 5, 0.5);
    assert!(middle.pixels().any(|pixel| pixel.0[0] > 150));
    assert!(middle.pixels().any(|pixel| pixel.0 == [0, 0, 0, 255]));
    assert!(middle
        .pixels()
        .any(|pixel| { pixel.0[0] > 210 && pixel.0[1] > 70 && pixel.0[2] < 170 }));
    assert_eq!(middle, render("", "left", 5, 0.5));
    assert_ne!(middle, render("", "left", 8, 0.5));
    assert_ne!(middle, render("burn_raggedness = 0.2", "left", 5, 0.5));
    assert_ne!(middle, render("burn_char = 0.25", "left", 5, 0.5));
    assert_ne!(middle, render("burn_embers = 0.07", "left", 5, 0.5));
    assert_ne!(middle, render("burn_glow = 1.6", "left", 5, 0.5));
    assert_ne!(middle, render("", "right", 5, 0.5));

    // The fire colour tints the embers, glow halo and hot core. A green flame
    // over the red source image must contain green-dominant fire pixels.
    let green_fire = render("burn_fire_color = \"#00ff00\"", "left", 5, 0.5);
    assert_ne!(middle, green_fire);
    let green_embers = green_fire
        .pixels()
        .filter(|pixel| {
            let [red, green, blue, _] = pixel.0;
            green > 150 && green > red && green > blue
        })
        .count();
    assert!(
        green_embers > 10,
        "expected green burn embers, found {green_embers}"
    );
    let orange_embers = middle
        .pixels()
        .filter(|pixel| {
            let [red, green, blue, _] = pixel.0;
            red > 200 && green > 80 && red > green && green > blue
        })
        .count();
    assert!(orange_embers > 10);

    // Leftward fire starts at the right edge: the right side is consumed first.
    let right_consumed = render("", "left", 5, 0.35);
    let left_consumed = render("", "right", 5, 0.35);
    let red_on_left = |frame: &RgbaImage| {
        (0..50)
            .flat_map(|x| (0..80).map(move |y| (x, y)))
            .filter(|(x, y)| frame.get_pixel(*x, *y).0[0] > 80)
            .count()
    };
    assert!(red_on_left(&right_consumed) < red_on_left(&left_consumed));
}

#[test]
fn burn_exit_reveals_next_image_with_char_and_embers_until_the_veil_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 100, 80, [220, 40, 30]);
    make_sized_image(&dir.path().join("b.png"), 100, 80, [30, 90, 220]);
    let path = dir.path().join("usrcfg.toml");
    let render = |direction: &str, time: f64| {
        std::fs::write(
            &path,
            format!(
                r##"
                [output]
                width = 100
                height = 80
                background = "#000000"
                [[images]]
                path = "a.png"
                duration = 2.0
                fit = "stretch"
                [images.entry]
                type = "none"
                [images.exit]
                type = "burn"
                duration = 1.0
                easing = "linear"
                direction = "{direction}"
                burn_seed = 11
                [[images]]
                path = "b.png"
                duration = 1.0
                fit = "stretch"
                [images.entry]
                type = "none"
                [images.exit]
                type = "none"
            "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };
    let hold = render("up", 1.0);
    assert!(hold.pixels().all(|pixel| pixel.0 == [220, 40, 30, 255]));
    assert!(render("up", 2.0)
        .pixels()
        .all(|pixel| pixel.0 == [30, 90, 220, 255]));

    let middle = render("up", 1.5);
    // Upward fire burns from the bottom: the next image appears below while the
    // current image remains above.
    assert!(middle.get_pixel(50, 2).0[0] > middle.get_pixel(50, 2).0[2]);
    assert!(middle.get_pixel(50, 77).0[2] > middle.get_pixel(50, 77).0[0]);
    // The front is ragged rather than a straight horizontal line.
    let mut boundary_rows = Vec::new();
    for x in 0..100 {
        let boundary = (0..80)
            .find(|y| {
                let pixel = middle.get_pixel(x, *y).0;
                i16::from(pixel[2]) > i16::from(pixel[0]) + 25 && pixel[2] > 80
            })
            .unwrap_or(80);
        boundary_rows.push(boundary);
    }
    let min = *boundary_rows.iter().min().unwrap();
    let max = *boundary_rows.iter().max().unwrap();
    assert!(max - min >= 2, "front should be ragged: {min}..{max}");
    // A glowing ember line and dark charred paper sit along the front.
    assert!(middle
        .pixels()
        .any(|pixel| { pixel.0[0] > 200 && pixel.0[1] > 80 && pixel.0[2] < 140 }));
    assert!(middle
        .pixels()
        .any(|pixel| { pixel.0[0] < 70 && pixel.0[1] < 45 && pixel.0[2] < 40 }));

    let opposite = render("down", 1.5);
    assert!(opposite.get_pixel(50, 2).0[2] > opposite.get_pixel(50, 2).0[0]);
    assert!(opposite.get_pixel(50, 77).0[0] > opposite.get_pixel(50, 77).0[2]);
}

#[test]
fn corner_converge_copies_come_from_the_corners_and_merge_into_one_image() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 80, 60, [255, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    let render = |options: &str, time: f64| {
        std::fs::write(
            &path,
            format!(
                r##"
                [output]
                width = 80
                height = 60
                background = "#000000"
                [[images]]
                path = "a.png"
                duration = 2.0
                fit = "stretch"
                [images.entry]
                type = "corner-converge"
                duration = 1.0
                easing = "linear"
                {options}
                [images.exit]
                type = "none"
            "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };
    let is_red = |frame: &RgbaImage, x: u32, y: u32| frame.get_pixel(x, y).0 == [255, 0, 0, 255];
    let is_black = |frame: &RgbaImage, x: u32, y: u32| frame.get_pixel(x, y).0 == [0, 0, 0, 255];
    let base = "converge_stagger = 0\nconverge_seed = 7";

    assert!(render(base, 0.0)
        .pixels()
        .all(|pixel| pixel.0 == [0, 0, 0, 255]));

    // Early on, four small copies sit in the four corners and the middle is
    // still empty.
    let early = render(base, 0.25);
    for (x, y) in [(3, 3), (76, 3), (3, 56), (76, 56)] {
        assert!(is_red(&early, x, y), "corner ({x}, {y}) should show a copy");
    }
    assert!(is_black(&early, 40, 30), "the centre should still be empty");

    // Halfway the four copies have moved in from the corners, leaving a black
    // cross between them.
    let middle = render(base, 0.5);
    for (x, y) in [(5, 5), (74, 5), (5, 54), (74, 54)] {
        assert!(
            is_red(&middle, x, y),
            "corner ({x}, {y}) should show a copy"
        );
    }
    for (x, y) in [(40, 30), (40, 10), (10, 30)] {
        assert!(is_black(&middle, x, y), "gap ({x}, {y}) should be black");
    }
    assert_eq!(middle, render(base, 0.5));

    // Later the copies overlap and cover the centre, then settle into the
    // exact image.
    let late = render(base, 0.65);
    assert!(is_red(&late, 40, 30));
    assert_eq!(
        render(base, 1.0),
        RgbaImage::from_pixel(80, 60, Rgba([255, 0, 0, 255]))
    );
    assert!(is_red(&render(base, 1.5), 40, 30));

    for alternative in [
        "converge_scale = 1.3\nconverge_stagger = 0\nconverge_seed = 7",
        "converge_distance = 0.4\nconverge_stagger = 0\nconverge_seed = 7",
        "converge_rotation = 45\nconverge_stagger = 0\nconverge_seed = 7",
        "converge_stagger = 0.35\nconverge_seed = 7",
    ] {
        assert_ne!(
            middle,
            render(alternative, 0.5),
            "option did not affect rendering: {alternative}"
        );
    }
    assert_ne!(
        render("converge_stagger = 0.35\nconverge_seed = 7", 0.45),
        render("converge_stagger = 0.35\nconverge_seed = 8", 0.45),
        "the stagger seed should reorder the copies"
    );
}

#[test]
fn corner_converge_center_image_sits_in_front_and_grows_to_fill() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 80, 60, [255, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    let render = |options: &str, time: f64| {
        std::fs::write(
            &path,
            format!(
                r##"
                [output]
                width = 80
                height = 60
                background = "#000000"
                [[images]]
                path = "a.png"
                duration = 2.0
                fit = "stretch"
                [images.entry]
                type = "corner-converge"
                duration = 1.0
                easing = "linear"
                {options}
                [images.exit]
                type = "none"
            "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };
    let is_red = |frame: &RgbaImage, x: u32, y: u32| frame.get_pixel(x, y).0 == [255, 0, 0, 255];
    let is_green = |frame: &RgbaImage, x: u32, y: u32| frame.get_pixel(x, y).0 == [0, 255, 0, 255];
    let is_black = |frame: &RgbaImage, x: u32, y: u32| frame.get_pixel(x, y).0 == [0, 0, 0, 255];
    let options = "converge_scale = 0.5\nconverge_center_image = true\n\
                   converge_center_scale = 0.4\n\
                   converge_stagger = 0\nconverge_rotation = 0\n\
                   converge_distance = 1.0\nconverge_seed = 7\n\
                   converge_border = 0.08\nconverge_border_color = \"#00ff00\"";

    // The transition starts with a smaller scaled-down upright image at the
    // center, carrying the same green border as the moving copies.
    let start = render(options, 0.0);
    assert!(is_red(&start, 40, 30));
    assert!(is_green(&start, 24, 30));
    assert!(is_green(&start, 40, 18));
    assert!(is_black(&start, 23, 30));
    assert!(is_black(&start, 40, 17));
    assert!(is_black(&start, 12, 12));

    // A larger center scale option starts the main image bigger.
    let bigger_start = render(
        &options.replace("converge_center_scale = 0.4", "converge_center_scale = 0.5"),
        0.0,
    );
    assert!(is_green(&bigger_start, 20, 30));
    assert!(is_red(&bigger_start, 24, 30));

    // With the border disabled the scaled center image is borderless.
    let borderless_start = render(
        "converge_scale = 0.5\nconverge_center_image = true\n\
         converge_center_scale = 0.4\n\
         converge_stagger = 0\nconverge_rotation = 0\n\
         converge_distance = 1.0\nconverge_seed = 7\nconverge_border = 0",
        0.0,
    );
    assert!(!borderless_start
        .pixels()
        .any(|pixel| pixel.0 == [0, 255, 0, 255]));
    assert!(is_red(&borderless_start, 24, 30));
    assert!(is_black(&borderless_start, 23, 30));

    // At halfway the center image has grown into the gap between the copies
    // and its border has moved out with its edge.
    let middle = render(options, 0.5);
    assert!(is_green(&middle, 12, 30));
    assert!(is_green(&middle, 40, 9));
    assert!(is_red(&middle, 15, 30));
    assert!(is_red(&middle, 40, 30));
    // Copies and their green borders sit behind the center image: its opaque
    // interior hides any copy borders underneath.
    let green_inside = (15..65)
        .flat_map(|x| (12..48).map(move |y| (x, y)))
        .filter(|(x, y)| is_green(&middle, *x, *y))
        .count();
    assert_eq!(green_inside, 0, "center image should be drawn on top");

    // Close to settling the center border fades into the red image.
    let fading = render(options, 0.95);
    let border = fading.get_pixel(1, 30).0;
    assert!(
        border[0] > 200 && border[1] > 5 && border[1] < 80 && border[2] == 0,
        "expected a fading green border on the center image, got {border:?}"
    );

    // The default (option off) has no center image at the start, and the
    // option makes the exact final frame identical to the normal image.
    let without_center = render(
        "converge_scale = 0.5\nconverge_stagger = 0\nconverge_rotation = 0\n\
         converge_distance = 1.0\nconverge_seed = 7",
        0.0,
    );
    assert!(without_center
        .pixels()
        .all(|pixel| pixel.0 == [0, 0, 0, 255]));
    assert_eq!(
        render(options, 1.0),
        RgbaImage::from_pixel(80, 60, Rgba([255, 0, 0, 255]))
    );
}

#[test]
fn corner_converge_center_image_shrinks_and_fades_out_on_exit() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 80, 60, [255, 0, 0]);
    make_sized_image(&dir.path().join("b.png"), 80, 60, [0, 0, 255]);
    let path = dir.path().join("usrcfg.toml");
    std::fs::write(
        &path,
        r##"
        [output]
        width = 80
        height = 60
        background = "#000000"
        [[images]]
        path = "a.png"
        duration = 2.0
        fit = "stretch"
        [images.entry]
        type = "none"
        [images.exit]
        type = "corner-converge"
        duration = 1.0
        easing = "linear"
        converge_scale = 0.5
        converge_center_image = true
        converge_stagger = 0
        converge_rotation = 0
        converge_seed = 5
        converge_border = 0
        [[images]]
        path = "b.png"
        duration = 1.0
        fit = "stretch"
        [images.entry]
        type = "none"
        [images.exit]
        type = "none"
        "##,
    )
    .unwrap();
    let config = animation_builder::UserConfig::load(&path).unwrap();
    let preview = |time: f64| {
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };
    let red = Rgba([255, 0, 0, 255]);
    let blue = Rgba([0, 0, 255, 255]);

    assert!(preview(1.0).pixels().all(|pixel| pixel.0 == red.0));
    let middle = preview(1.5);
    // The center image shrinks and becomes translucent over the gap between
    // the outgoing copies, blending the red image with the blue next image.
    let blended = middle.get_pixel(12, 30).0;
    assert!(
        blended[0] > 80 && blended[2] > 80 && blended[0] < 200 && blended[2] < 200,
        "expected a half-faded center image, got {blended:?}"
    );
    // The separating copies remain visible near the corners.
    assert_eq!(middle.get_pixel(5, 5).0, red.0);
    // By the end the center image has faded away completely.
    assert!(preview(2.0).pixels().all(|pixel| pixel.0 == blue.0));
}

#[test]
fn corner_converge_borders_follow_copy_motion_and_vanish_when_settled() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 120, 90, [255, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    let render = |options: &str, time: f64| {
        std::fs::write(
            &path,
            format!(
                r##"
                [output]
                width = 120
                height = 90
                background = "#000000"
                [[images]]
                path = "a.png"
                duration = 2.0
                fit = "stretch"
                [images.entry]
                type = "corner-converge"
                duration = 1.0
                easing = "linear"
                converge_stagger = 0
                converge_rotation = 0
                converge_seed = 7
                {options}
                [images.exit]
                type = "none"
            "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };
    let count_white = |frame: &RgbaImage| {
        frame
            .pixels()
            .filter(|pixel| pixel.0 == [255, 255, 255, 255])
            .count()
    };
    let settled = RgbaImage::from_pixel(120, 90, Rgba([255, 0, 0, 255]));

    // While the copies fly in, each one has a crisp white border.
    let moving = render("", 0.5);
    assert!(
        count_white(&moving) > 0,
        "moving copies should have a border"
    );

    // Close to settling the border fades into the image, and at the exact
    // settled frame it is completely gone.
    let fading = render("", 0.95);
    assert!(
        fading.pixels().any(|pixel| {
            pixel.0[0] == 255 && pixel.0[1] > 5 && pixel.0[1] < 200 && pixel.0[1] == pixel.0[2]
        }),
        "the border should fade into the copy as it settles"
    );
    assert_eq!(render("", 1.0), settled);
    assert!(render("", 1.5)
        .pixels()
        .all(|pixel| pixel.0 == [255, 0, 0, 255]));

    // Width and colour are configurable; zero width disables the border.
    let green = render("converge_border_color = \"#00ff00\"", 0.5);
    assert!(green.pixels().any(|pixel| pixel.0 == [0, 255, 0, 255]));
    assert_ne!(moving, green);
    assert_ne!(
        moving,
        render("converge_border = 0.08", 0.5),
        "a wider border should change the moving frame"
    );
    let borderless = render("converge_border = 0", 0.5);
    assert_eq!(count_white(&borderless), 0);
    assert_eq!(
        borderless,
        render(
            "converge_border = 0\nconverge_border_color = \"#00ff00\"",
            0.5
        )
    );
}

#[test]
fn corner_converge_exit_separates_copies_to_reveal_the_next_image() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 80, 60, [255, 0, 0]);
    make_sized_image(&dir.path().join("b.png"), 80, 60, [0, 0, 255]);
    let path = dir.path().join("usrcfg.toml");
    std::fs::write(
        &path,
        r##"
        [output]
        width = 80
        height = 60
        background = "#000000"
        [[images]]
        path = "a.png"
        duration = 2.0
        fit = "stretch"
        [images.entry]
        type = "none"
        [images.exit]
        type = "corner-converge"
        duration = 1.0
        easing = "linear"
        converge_stagger = 0
        converge_seed = 5
        [[images]]
        path = "b.png"
        duration = 1.0
        fit = "stretch"
        [images.entry]
        type = "none"
        [images.exit]
        type = "none"
        "##,
    )
    .unwrap();
    let config = animation_builder::UserConfig::load(&path).unwrap();
    let preview = |time: f64| {
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };
    let red = Rgba([255, 0, 0, 255]);
    let blue = Rgba([0, 0, 255, 255]);

    assert!(preview(1.0).pixels().all(|pixel| pixel.0 == red.0));
    let middle = preview(1.5);
    // The outgoing copies sit in the corners while the next image shows
    // through the cross-shaped gap.
    for (x, y) in [(5, 5), (74, 5), (5, 54), (74, 54)] {
        assert_eq!(middle.get_pixel(x, y).0, red.0);
    }
    for (x, y) in [(40, 30), (40, 10), (10, 30)] {
        assert_eq!(middle.get_pixel(x, y).0, blue.0);
    }
    assert!(preview(2.0).pixels().all(|pixel| pixel.0 == blue.0));
}

#[test]
fn configured_wedges_change_sweep_rendering() {
    let dir = tempfile::tempdir().unwrap();
    make_image(&dir.path().join("a.png"), [255, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    let render = |wedges, time| {
        let config = format!(
            r##"
            [output]
            width = 80
            height = 60
            background = "#000000"
            [[images]]
            path = "a.png"
            duration = 2.0
            fit = "stretch"
            [images.entry]
            type = "circular-sweep"
            duration = 1.0
            easing = "linear"
            sweep_sideways = true
            sweep_wedges = {wedges}
            [images.exit]
            type = "none"
        "##
        );
        std::fs::write(&path, config).unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };
    assert_ne!(render(3, 0.5), render(8, 0.5));
    assert_eq!(render(3, 0.0), render(8, 0.0));
    assert_eq!(render(3, 1.0), render(8, 1.0));
}

#[test]
fn sideways_sweep_reveals_from_a_single_line() {
    let dir = tempfile::tempdir().unwrap();
    make_image(&dir.path().join("a.png"), [255, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    let render = |sideways: bool, time| {
        let config = format!(
            r##"
            [output]
            width = 80
            height = 60
            background = "#000000"
            [[images]]
            path = "a.png"
            duration = 2.0
            fit = "stretch"
            [images.entry]
            type = "circular-sweep"
            duration = 1.0
            easing = "linear"
            sweep_sideways = {sideways}
            sweep_random_start = false
            sweep_random_radius = false
            sweep_vary_pace = false
            [images.exit]
            type = "none"
        "##
        );
        std::fs::write(&path, config).unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };
    let sideways = render(true, 0.25);
    let normal = render(false, 0.25);
    assert_ne!(sideways, normal);
    assert!(sideways
        .enumerate_pixels()
        .any(|(x, y, p)| x >= 40 && y < 30 && p.0[0] == 255));
    assert!(sideways
        .enumerate_pixels()
        .all(|(x, y, p)| x >= 40 || y < 30 || p.0[0] == 0));
    assert!(normal
        .enumerate_pixels()
        .all(|(x, y, p)| x >= 40 || y < 30 || p.0[0] == 0));
    assert!(render(true, 0.0).pixels().all(|p| p.0[0] == 0));
    assert!(render(true, 1.0).pixels().all(|p| p.0[0] == 255));
}

#[test]
fn circular_sweep_exit_separates_wedges() {
    let dir = tempfile::tempdir().unwrap();
    make_image(&dir.path().join("a.png"), [255, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    std::fs::write(
        &path,
        r##"
        [output]
        width = 120
        height = 90
        background = "#000000"
        [[images]]
        path = "a.png"
        duration = 2.0
        fit = "stretch"
        [images.entry]
        type = "none"
        [images.exit]
        type = "circular-sweep"
        duration = 1.0
        easing = "linear"
        sweep_random_start = false
    "##,
    )
    .unwrap();
    let config = animation_builder::UserConfig::load(&path).unwrap();
    let engine = Engine::with_defaults();
    let frame = |time| engine.preview_frame(&config, &path, 0, time).unwrap();
    assert_eq!(frame(1.0).get_pixel(79, 25).0[0], 255);
    let middle = frame(1.5);
    assert_eq!(middle.get_pixel(79, 25).0[0], 0);
    assert_eq!(middle.get_pixel(80, 28).0[0], 255);
    assert!(frame(2.0).pixels().all(|pixel| pixel.0[0] == 0));
}

#[test]
fn circular_sweep_exit_uses_random_angle_by_default() {
    let dir = tempfile::tempdir().unwrap();
    make_image(&dir.path().join("a.png"), [255, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    let render = |option: &str, seed: u64, time| {
        let config = format!(
            r##"
            [output]
            width = 80
            height = 60
            background = "#000000"
            [[images]]
            path = "a.png"
            duration = 2.0
            fit = "stretch"
            [images.entry]
            type = "none"
            [images.exit]
            type = "circular-sweep"
            duration = 1.0
            easing = "linear"
            sweep_seed = {seed}
            {option}
        "##
        );
        std::fs::write(&path, config).unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, time)
            .unwrap()
    };
    let middle = render("", 42, 1.5);
    assert_eq!(middle, render("sweep_random_start = true", 42, 1.5));
    assert_ne!(middle, render("sweep_random_start = false", 42, 1.5));
    assert_ne!(middle, render("", 43, 1.5));
    assert_eq!(middle, render("", 42, 1.5));
    assert!(render("", 42, 1.0).pixels().all(|p| p.0[0] == 255));
    assert!(render("", 42, 2.0).pixels().all(|p| p.0[0] == 0));
}

#[test]
fn random_circular_sweep_is_reproducible_and_completes() {
    let dir = tempfile::tempdir().unwrap();
    make_image(&dir.path().join("a.png"), [255, 0, 0]);
    let path = dir.path().join("usrcfg.toml");
    let make_config = |seed| {
        format!(
            r##"
        [output]
        width = 80
        height = 60
        background = "#000000"
        [[images]]
        path = "a.png"
        duration = 2.0
        fit = "stretch"
        [images.entry]
        type = "circular-sweep"
        duration = 1.0
        easing = "linear"
        sweep_random_start = true
        sweep_random_radius = true
        sweep_seed = {seed}
        [images.exit]
        type = "none"
    "##
        )
    };
    std::fs::write(&path, make_config(42)).unwrap();
    let config = animation_builder::UserConfig::load(&path).unwrap();
    let engine = Engine::with_defaults();
    let preview = |config: &animation_builder::UserConfig, time| {
        engine.preview_frame(config, &path, 0, time).unwrap()
    };
    let middle = preview(&config, 0.3);
    assert_eq!(middle, preview(&config, 0.3));
    assert!(preview(&config, 0.0).pixels().all(|p| p.0[0] == 0));
    assert!(preview(&config, 1.0).pixels().all(|p| p.0[0] == 255));
    std::fs::write(&path, make_config(43)).unwrap();
    let different = animation_builder::UserConfig::load(&path).unwrap();
    assert_ne!(middle, preview(&different, 0.3));
}

#[test]
fn circular_sweep_reveals_the_image_clockwise() {
    let dir = tempfile::tempdir().unwrap();
    make_image(&dir.path().join("a.png"), [255, 0, 0]);
    let usrcfg = r##"
        [output]
        width = 80
        height = 60
        background = "#000000"

        [[images]]
        path = "a.png"
        duration = 2.0
        fit = "stretch"

        [images.entry]
        type = "circular-sweep"
        duration = 1.0
        easing = "linear"
        sweep_random_start = false
        sweep_random_radius = false
        sweep_vary_pace = false

        [images.exit]
        type = "none"
    "##;
    let path = dir.path().join("usrcfg.toml");
    std::fs::write(&path, usrcfg).unwrap();
    let config = animation_builder::UserConfig::load(&path).unwrap();
    let engine = Engine::with_defaults();
    let start = engine.preview_frame(&config, &path, 0, 0.0).unwrap();
    let quarter = engine.preview_frame(&config, &path, 0, 0.25).unwrap();
    let complete = engine.preview_frame(&config, &path, 0, 1.0).unwrap();
    assert_eq!(start.get_pixel(60, 10).0[0], 0);
    assert_eq!(quarter.get_pixel(60, 10).0[0], 255);
    assert_eq!(quarter.get_pixel(60, 50).0[0], 0);
    assert_eq!(complete.get_pixel(0, 0).0[0], 255);
    assert_eq!(complete.get_pixel(79, 59).0[0], 255);
}

#[test]
fn sub_animation_pulse_fades_at_its_start_time_relative_to_the_image() {
    let dir = tempfile::tempdir().unwrap();
    make_image(&dir.path().join("a.png"), [255, 0, 0]);
    let usrcfg = r##"
        [output]
        path = "out.mp4"
        width = 80
        height = 60
        background = "#000000"

        [[images]]
        path = "a.png"
        duration = 1.0

        [images.entry]
        type = "none"

        [images.exit]
        type = "none"

        [[images.sub_animations]]
        type = "fade"
        start = 0.2
        duration = 0.4
        mode = "pulse"
    "##;
    let usrcfg_path = dir.path().join("usrcfg.toml");
    std::fs::write(&usrcfg_path, usrcfg).unwrap();

    let engine = Engine::with_defaults();
    let usrcfg = animation_builder::UserConfig::load(&usrcfg_path).unwrap();

    // Before the window starts the image is fully visible.
    let before = engine.preview_frame(&usrcfg, &usrcfg_path, 0, 0.1).unwrap();
    assert_eq!(before.get_pixel(40, 30).0[0], 255);

    // Halfway through the pulse the fade reaches its peak (fully transparent).
    let middle = engine.preview_frame(&usrcfg, &usrcfg_path, 0, 0.4).unwrap();
    assert_eq!(middle.get_pixel(40, 30).0[0], 0);

    // After the window the image is back to normal.
    let after = engine.preview_frame(&usrcfg, &usrcfg_path, 0, 0.8).unwrap();
    assert_eq!(after.get_pixel(40, 30).0[0], 255);
}

#[test]
fn renders_a_crossfade_between_image_slots() {
    if !ffmpeg_available() {
        eprintln!("skipping render test: ffmpeg not available");
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    make_image(&dir.path().join("a.png"), [220, 60, 40]);
    make_image(&dir.path().join("b.png"), [30, 70, 200]);

    let usrcfg = r##"
        [output]
        path = "out.mp4"
        width = 160
        height = 120
        fps = 10

        [transition]
        crossfade = 0.3

        [[images]]
        path = "a.png"
        duration = 1.0

        [images.entry]
        type = "none"

        [images.exit]
        type = "none"

        [[images]]
        path = "b.png"
        duration = 1.0

        [images.entry]
        type = "none"

        [images.exit]
        type = "none"
    "##;
    let usrcfg_path = dir.path().join("usrcfg.toml");
    std::fs::write(&usrcfg_path, usrcfg).unwrap();

    let engine = Engine::new(AppConfig::default());
    let report = engine.render_file(&usrcfg_path).unwrap();

    // Two 10-frame slots overlap by 3 frames.
    assert_eq!(report.frames, 17);
    assert!((report.duration.as_secs_f64() - 1.7).abs() < 1e-9);
    assert!(dir.path().join("out.mp4").is_file());
    if Command::new("ffprobe").arg("-version").output().is_ok() {
        let probe = Command::new("ffprobe")
            .args(["-v", "error", "-count_frames", "-select_streams", "v:0"])
            .args(["-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"])
            .arg(dir.path().join("out.mp4"))
            .output()
            .unwrap();
        assert!(probe.status.success());
        assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(), "17");
    }
}

fn decode_video_frames(path: &std::path::Path, width: u32, height: u32) -> Vec<RgbaImage> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let frame_bytes = width as usize * height as usize * 4;
    assert_eq!(output.stdout.len() % frame_bytes, 0);
    output
        .stdout
        .chunks_exact(frame_bytes)
        .map(|bytes| RgbaImage::from_raw(width, height, bytes.to_vec()).unwrap())
        .collect()
}

fn is_dominant(pixel: &Rgba<u8>, channel: usize) -> bool {
    let value = pixel.0[channel];
    let others = (0..3).filter(|&index| index != channel);
    value > 150 && others.clone().all(|index| pixel.0[index] < 90)
}

#[test]
fn disable_crossfade_render_cuts_only_the_outgoing_boundary() {
    if !ffmpeg_available() {
        eprintln!("skipping render test: ffmpeg not available");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 80, 60, [255, 0, 0]);
    make_sized_image(&dir.path().join("b.png"), 80, 60, [0, 255, 0]);
    make_sized_image(&dir.path().join("c.png"), 80, 60, [0, 0, 255]);
    let path = dir.path().join("usrcfg.toml");
    std::fs::write(
        &path,
        r#"
        [output]
        path = "out.mp4"
        width = 80
        height = 60
        fps = 10
        [transition]
        crossfade = 0.4
        [[images]]
        path = "a.png"
        duration = 1.0
        disable_crossfade = true
        [images.entry]
        type = "none"
        [images.exit]
        type = "none"
        [[images]]
        path = "b.png"
        duration = 1.0
        [images.entry]
        type = "none"
        [images.exit]
        type = "none"
        [[images]]
        path = "c.png"
        duration = 1.0
        [images.entry]
        type = "none"
        [images.exit]
        type = "none"
    "#,
    )
    .unwrap();
    let report = Engine::with_defaults().render_file(&path).unwrap();
    assert_eq!(report.frames, 26);
    let frames = decode_video_frames(&dir.path().join("out.mp4"), 80, 60);
    assert_eq!(frames.len(), 26);
    assert!(is_dominant(frames[9].get_pixel(40, 30), 0));
    assert!(is_dominant(frames[10].get_pixel(40, 30), 1));
    let blend = frames[17].get_pixel(40, 30).0;
    assert!(
        blend[1] > 40 && blend[2] > 40,
        "expected green/blue blend: {blend:?}"
    );
    assert!(is_dominant(frames[20].get_pixel(40, 30), 2));
}

#[test]
fn carousel_transition_shows_neighbors_and_slides_in_the_set_direction() {
    if !ffmpeg_available() {
        eprintln!("skipping render test: ffmpeg not available");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 80, 60, [255, 0, 0]);
    make_sized_image(&dir.path().join("b.png"), 80, 60, [0, 255, 0]);
    make_sized_image(&dir.path().join("c.png"), 80, 60, [0, 0, 255]);

    let render = |direction: &str| {
        let usrcfg = format!(
            r##"
            [output]
            path = "out.mp4"
            width = 80
            height = 60
            fps = 10
            background = "#000000"

            [transition]
            carousel = 0.4
            direction = "{direction}"
            scale = 0.65
            easing = "linear"

            [[images]]
            path = "a.png"
            duration = 0.6
            fit = "stretch"
            [images.entry]
            type = "none"
            [images.exit]
            type = "none"

            [[images]]
            path = "b.png"
            duration = 0.6
            fit = "stretch"
            [images.entry]
            type = "none"
            [images.exit]
            type = "none"

            [[images]]
            path = "c.png"
            duration = 0.6
            fit = "stretch"
            [images.entry]
            type = "none"
            [images.exit]
            type = "none"
        "##
        );
        let usrcfg_path = dir.path().join(format!("usrcfg-{direction}.toml"));
        std::fs::write(&usrcfg_path, usrcfg).unwrap();
        let engine = Engine::with_defaults();
        let report = engine.render_file(&usrcfg_path).unwrap();
        // Three 6-frame slots overlap by 3 frames at each boundary.
        assert_eq!(report.frames, 12);
        decode_video_frames(&dir.path().join("out.mp4"), 80, 60)
    };

    // Transition from the green middle image to the blue last image: the red
    // previous image sits on one side and blue next image on the other while
    // green is zoomed out. Frame 6 is the first overlap frame of that boundary.
    let left = render("left");
    assert_eq!(left.len(), 12);
    let zoomed_out = &left[6];
    assert!(is_dominant(zoomed_out.get_pixel(2, 30), 0));
    assert!(is_dominant(zoomed_out.get_pixel(40, 30), 1));
    assert!(is_dominant(zoomed_out.get_pixel(77, 30), 2));

    // The next frame has slid left: the current green image is on the left and
    // the incoming blue image has moved into the right half.
    let sliding = &left[8];
    assert!(is_dominant(sliding.get_pixel(10, 30), 1));
    assert!(is_dominant(sliding.get_pixel(70, 30), 2));

    // Reversing the direction mirrors the visible neighbors and slide.
    let right = render("right");
    let zoomed_out = &right[6];
    assert!(is_dominant(zoomed_out.get_pixel(2, 30), 2));
    assert!(is_dominant(zoomed_out.get_pixel(40, 30), 1));
    assert!(is_dominant(zoomed_out.get_pixel(77, 30), 0));
    let sliding = &right[8];
    assert!(is_dominant(sliding.get_pixel(10, 30), 2));
    assert!(is_dominant(sliding.get_pixel(70, 30), 1));

    // The final image is fully visible again after the transition.
    assert!(left[11].pixels().all(|pixel| is_dominant(pixel, 2)));
}

#[test]
fn curtain_transition_reveals_next_image_and_sharpens_progressively() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 80, 60, [220, 30, 30]);
    let striped = RgbaImage::from_fn(80, 60, |x, _| {
        if (x / 4) % 2 == 0 {
            Rgba([0, 0, 0, 255])
        } else {
            Rgba([255, 255, 255, 255])
        }
    });
    striped.save(dir.path().join("b.png")).unwrap();

    let path = dir.path().join("usrcfg.toml");
    std::fs::write(
        &path,
        r##"
            [output]
            width = 80
            height = 60
            background = "#000000"
            [[images]]
            path = "a.png"
            duration = 2.0
            fit = "stretch"
            [images.entry]
            type = "none"
            [images.exit]
            type = "curtain"
            direction = "left"
            duration = 1.0
            easing = "linear"
            curtain_blur = 16.0
            [[images]]
            path = "b.png"
            duration = 2.0
            fit = "stretch"
            [images.entry]
            type = "none"
        "##,
    )
    .unwrap();
    let config = animation_builder::UserConfig::load(&path).unwrap();
    let engine = Engine::with_defaults();
    let frame = |t| engine.preview_frame(&config, &path, 0, t).unwrap();

    // Before the exit starts the red image fills the frame.
    assert!(frame(1.0)
        .pixels()
        .all(|pixel| pixel.0 == [220, 30, 30, 255]));

    // Mid-transition: the next image is revealed from the left while its
    // blurred patch is soft, and the current image still covers the right.
    let early = frame(1.25);
    assert!(early.get_pixel(2, 30).0[0] < 220);
    assert_eq!(early.get_pixel(79, 30).0, [220, 30, 30, 255]);
    let sharpness = |image: &RgbaImage| -> u32 {
        (1..12)
            .map(|x| {
                (i32::from(image.get_pixel(x, 30).0[0])
                    - i32::from(image.get_pixel(x - 1, 30).0[0]))
                .unsigned_abs()
            })
            .sum()
    };
    let early_sharpness = sharpness(&early);

    // Later the same revealed patch is much sharper and the right side has
    // started revealing the next image too.
    let late = frame(1.8);
    let late_sharpness = sharpness(&late);
    assert!(
        late_sharpness > early_sharpness * 2,
        "expected progressive sharpening: early={early_sharpness}, late={late_sharpness}"
    );
    assert!(late.get_pixel(70, 30).0[0] < 220);
    assert_eq!(late.get_pixel(79, 30).0, [220, 30, 30, 255]);

    // At the end the next image is fully revealed and crisp.
    let complete = frame(2.0);
    assert_eq!(complete.get_pixel(0, 0).0, [0, 0, 0, 255]);
    assert_eq!(complete.get_pixel(4, 0).0, [255, 255, 255, 255]);
}

#[test]
fn curtain_direction_controls_reveal_side_for_exit_and_entry() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 40, 30, [255, 0, 0]);
    make_sized_image(&dir.path().join("b.png"), 40, 30, [0, 255, 0]);
    let path = dir.path().join("usrcfg.toml");
    let render = |exit_direction: &str, t: f64| {
        std::fs::write(
            &path,
            format!(
                r##"
                    [output]
                    width = 40
                    height = 30
                    background = "#000000"
                    [[images]]
                    path = "a.png"
                    duration = 2.0
                    fit = "stretch"
                    [images.entry]
                    type = "none"
                    [images.exit]
                    type = "curtain"
                    direction = "{exit_direction}"
                    duration = 1.0
                    easing = "linear"
                    curtain_softness = 0.0
                    [[images]]
                    path = "b.png"
                    duration = 2.0
                    fit = "stretch"
                    [images.entry]
                    type = "none"
                "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, t)
            .unwrap()
    };

    // Exiting from the right leaves the left side red and reveals green from
    // the right edge.
    let right = render("right", 1.5);
    assert_eq!(right.get_pixel(2, 15).0, [255, 0, 0, 255]);
    assert_eq!(right.get_pixel(37, 15).0, [0, 255, 0, 255]);
    let left = render("left", 1.5);
    assert_eq!(left.get_pixel(2, 15).0, [0, 255, 0, 255]);
    assert_eq!(left.get_pixel(37, 15).0, [255, 0, 0, 255]);

    // Entry reveals the incoming image from the configured side over the
    // background.
    let entry_path = dir.path().join("entry.toml");
    std::fs::write(
        &entry_path,
        r##"
            [output]
            width = 40
            height = 30
            background = "#000000"
            [[images]]
            path = "b.png"
            duration = 2.0
            fit = "stretch"
            [images.entry]
            type = "curtain"
            direction = "down"
            duration = 1.0
            easing = "linear"
            curtain_softness = 0.0
            [images.exit]
            type = "none"
        "##,
    )
    .unwrap();
    let entry_config = animation_builder::UserConfig::load(&entry_path).unwrap();
    let entry = Engine::with_defaults()
        .preview_frame(&entry_config, &entry_path, 0, 0.5)
        .unwrap();
    assert_eq!(entry.get_pixel(20, 2).0, [0, 0, 0, 255]);
    assert_eq!(entry.get_pixel(20, 27).0, [0, 255, 0, 255]);
}

#[test]
fn circular_sweep_exit_blurs_next_image_progressively() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 80, 60, [220, 30, 30]);
    let striped = RgbaImage::from_fn(80, 60, |x, _| {
        if (x / 4) % 2 == 0 {
            Rgba([0, 0, 0, 255])
        } else {
            Rgba([255, 255, 255, 255])
        }
    });
    striped.save(dir.path().join("b.png")).unwrap();
    let path = dir.path().join("usrcfg.toml");
    let render = |blur: f64, t: f64| {
        std::fs::write(
            &path,
            format!(
                r##"
                    [output]
                    width = 80
                    height = 60
                    background = "#000000"
                    [[images]]
                    path = "a.png"
                    duration = 2.0
                    fit = "stretch"
                    [images.entry]
                    type = "none"
                    [images.exit]
                    type = "circular-sweep"
                    duration = 1.0
                    easing = "linear"
                    sweep_random_start = false
                    sweep_random_radius = false
                    sweep_vary_pace = false
                    sweep_blur = {blur}
                    [[images]]
                    path = "b.png"
                    duration = 2.0
                    fit = "stretch"
                    [images.entry]
                    type = "none"
                "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, t)
            .unwrap()
    };
    let sharpness = |image: &RgbaImage| -> u32 {
        (1..12)
            .map(|x| {
                (i32::from(image.get_pixel(x, 10).0[0])
                    - i32::from(image.get_pixel(x - 1, 10).0[0]))
                .unsigned_abs()
            })
            .sum()
    };

    // The top-left wedge is revealed early. The next image starts blurred and
    // sharpens as the sweep advances, then is fully clear at the end.
    let early = render(16.0, 1.25);
    let late = render(16.0, 1.75);
    let complete = render(16.0, 2.0);
    let early_sharpness = sharpness(&early);
    let late_sharpness = sharpness(&late);
    assert!(
        late_sharpness > early_sharpness * 2,
        "expected progressive sharpening: early={early_sharpness}, late={late_sharpness}"
    );
    assert!(early.get_pixel(5, 10).0[0] < 220);
    assert_ne!(early, render(8.0, 1.25));

    // Disabling the blur reveals the same crisp next-image pixels immediately.
    let sharp_early = render(0.0, 1.25);
    for x in 1..12 {
        assert_eq!(
            sharp_early.get_pixel(x, 10),
            complete.get_pixel(x, 10),
            "pixel column {x} differs"
        );
    }
}

#[test]
fn circular_sweep_entry_blurs_image_progressively() {
    let dir = tempfile::tempdir().unwrap();
    let striped = RgbaImage::from_fn(80, 60, |x, _| {
        if (x / 4) % 2 == 0 {
            Rgba([0, 0, 0, 255])
        } else {
            Rgba([255, 255, 255, 255])
        }
    });
    striped.save(dir.path().join("a.png")).unwrap();
    let path = dir.path().join("usrcfg.toml");
    let render = |blur: f64, t: f64| {
        std::fs::write(
            &path,
            format!(
                r##"
                    [output]
                    width = 80
                    height = 60
                    background = "#000000"
                    [[images]]
                    path = "a.png"
                    duration = 2.0
                    fit = "stretch"
                    [images.entry]
                    type = "circular-sweep"
                    duration = 1.0
                    easing = "linear"
                    sweep_random_start = false
                    sweep_random_radius = false
                    sweep_vary_pace = false
                    sweep_blur = {blur}
                    [images.exit]
                    type = "none"
                "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &path, 0, t)
            .unwrap()
    };
    let sharpness = |image: &RgbaImage| -> u32 {
        (51..62)
            .map(|x| {
                (i32::from(image.get_pixel(x, 20).0[0])
                    - i32::from(image.get_pixel(x - 1, 20).0[0]))
                .unsigned_abs()
            })
            .sum()
    };

    // The top-right quadrant is revealed first; it is blurred at the start of
    // the sweep and clears as the image becomes fully visible.
    let early = render(16.0, 0.25);
    let late = render(16.0, 0.75);
    let complete = render(16.0, 1.0);
    let early_sharpness = sharpness(&early);
    let late_sharpness = sharpness(&late);
    assert!(
        late_sharpness > early_sharpness * 2,
        "expected progressive sharpening: early={early_sharpness}, late={late_sharpness}"
    );
    assert_ne!(early, render(8.0, 0.25));

    let sharp_early = render(0.0, 0.25);
    for x in 51..62 {
        assert_eq!(
            sharp_early.get_pixel(x, 20),
            complete.get_pixel(x, 20),
            "pixel column {x} differs"
        );
    }
}

#[test]
fn next_image_is_only_a_backdrop_during_the_exit_animation() {
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 30, 90, [255, 0, 0]);
    make_sized_image(&dir.path().join("b.png"), 90, 30, [0, 0, 255]);
    let usrcfg = r##"
        [output]
        width = 80
        height = 60
        background = "#000000"
        fps = 10

        [[images]]
        path = "a.png"
        duration = 1.0
        fit = "contain"

        [images.entry]
        type = "fade"
        duration = 0.2

        [images.exit]
        type = "fade"
        duration = 0.2

        [[images]]
        path = "b.png"
        duration = 1.0
        fit = "contain"

        [images.entry]
        type = "none"

        [images.exit]
        type = "none"
    "##;
    let usrcfg_path = dir.path().join("usrcfg.toml");
    std::fs::write(&usrcfg_path, usrcfg).unwrap();

    let engine = Engine::with_defaults();
    let config = animation_builder::UserConfig::load(&usrcfg_path).unwrap();

    let first = |t| engine.preview_frame(&config, &usrcfg_path, 0, t).unwrap();

    // During the entry animation the portrait image's side bars keep the
    // configured background colour instead of already showing the next image.
    assert_eq!(first(0.1).get_pixel(0, 30).0, [0, 0, 0, 255]);
    // The hold between entry and exit also keeps the background colour.
    let hold = first(0.5);
    assert_eq!(hold.get_pixel(0, 30).0, [0, 0, 0, 255]);
    assert_eq!(hold.get_pixel(40, 30).0, [255, 0, 0, 255]);
    // Only once the exit animation starts does the landscape next image show
    // through the side bars (cover-fit blue).
    assert_eq!(first(0.85).get_pixel(0, 30).0, [0, 0, 255, 255]);

    // The last image has no next image, so the background colour remains.
    let last = engine.preview_frame(&config, &usrcfg_path, 1, 0.5).unwrap();
    assert_eq!(last.get_pixel(0, 0).0, [0, 0, 0, 255]);
}

#[test]
fn init_creates_a_renderable_usrcfg() {
    let dir = tempfile::tempdir().unwrap();
    make_image(&dir.path().join("10.png"), [10, 20, 30]);
    make_image(&dir.path().join("2.png"), [40, 50, 60]);

    let engine = Engine::with_defaults();
    let report = engine
        .init_from_directory(
            dir.path(),
            &animation_builder::config::InitOptions {
                output: Some(dir.path().join("generated.toml")),
                duration: Some(1.0),
            },
        )
        .unwrap();

    assert_eq!(report.image_count, 2);
    let parsed = animation_builder::UserConfig::load(&report.config_path).unwrap();
    assert_eq!(parsed.images[0].path.to_string_lossy(), "2.png");
    assert_eq!(parsed.images[1].path.to_string_lossy(), "10.png");
    // The first image in natural order defines the video size.
    assert_eq!(parsed.output.width, Some(120));
    assert_eq!(parsed.output.height, Some(90));
    assert_eq!(parsed.images[0].duration, Some(1.0));
}

#[test]
fn preview_frame_has_canvas_dimensions() {
    let dir = tempfile::tempdir().unwrap();
    make_image(&dir.path().join("a.png"), [1, 2, 3]);
    let usrcfg = r##"
        [output]
        path = "out.mp4"
        width = 80
        height = 60

        [[images]]
        path = "a.png"
        duration = 1.0

        [images.entry]
        type = "fade"
        duration = 0.5
    "##;
    let usrcfg_path = dir.path().join("usrcfg.toml");
    std::fs::write(&usrcfg_path, usrcfg).unwrap();

    let engine = Engine::with_defaults();
    let usrcfg = animation_builder::UserConfig::load(&usrcfg_path).unwrap();
    let frame = engine
        .preview_frame(&usrcfg, &usrcfg_path, 0, 0.25)
        .unwrap();
    assert_eq!(frame.dimensions(), (80, 60));
    // Halfway through a 0.5s linear-ish fade, the image is partially blended
    // over the black background.
    let pixel = frame.get_pixel(40, 30).0;
    assert!(pixel[0] < 255 || pixel[1] < 255 || pixel[2] < 255);
}

#[test]
fn global_effects_are_applied_after_image_effects() {
    let dir = tempfile::tempdir().unwrap();
    make_image(&dir.path().join("a.png"), [200, 50, 20]);
    let usrcfg = r##"
        [output]
        path = "out.mp4"
        width = 120
        height = 90

        [effects]
        grayscale = true

        [[images]]
        path = "a.png"
        duration = 1.0

        [images.entry]
        type = "none"

        [images.exit]
        type = "none"

        [images.effects]
        sepia = true
    "##;
    let usrcfg_path = dir.path().join("usrcfg.toml");
    std::fs::write(&usrcfg_path, usrcfg).unwrap();

    let engine = Engine::with_defaults();
    let usrcfg = animation_builder::UserConfig::load(&usrcfg_path).unwrap();
    let frame = engine.preview_frame(&usrcfg, &usrcfg_path, 0, 0.5).unwrap();
    let pixel = frame.get_pixel(60, 45).0;

    // Sepia first, then global grayscale, leaves equal channels. The other
    // order would produce a tinted pixel.
    assert_eq!(pixel[0], pixel[1]);
    assert_eq!(pixel[1], pixel[2]);
    assert_ne!(pixel[0], 200);
}

#[test]
fn continuous_motion_animates_displayed_images_independently_of_entry_exit() {
    let dir = tempfile::tempdir().unwrap();
    let pattern = RgbaImage::from_fn(80, 60, |x, y| {
        Rgba([
            (x * 3 % 256) as u8,
            (y * 4 % 256) as u8,
            ((x * 2 + y * 3) % 256) as u8,
            255,
        ])
    });
    pattern.save(dir.path().join("a.png")).unwrap();
    pattern.save(dir.path().join("b.png")).unwrap();
    pattern.save(dir.path().join("c.png")).unwrap();
    let usrcfg_path = dir.path().join("usrcfg.toml");
    let make_config = |motion: &str| {
        std::fs::write(
            &usrcfg_path,
            format!(
                r#"
                [output]
                path = "out.mp4"
                width = 80
                height = 60
                {motion}
                [[images]]
                path = "a.png"
                duration = 3.0
                [images.entry]
                type = "none"
                [images.exit]
                type = "none"

                [[images]]
                path = "b.png"
                duration = 3.0
                [images.entry]
                type = "none"
                [images.exit]
                type = "none"
                [images.motion]
                type = "lens"
                speed = 0.5

                [[images]]
                path = "c.png"
                duration = 3.0
                [images.entry]
                type = "none"
                [images.exit]
                type = "none"
                [images.motion]
                type = "none"
            "#
            ),
        )
        .unwrap();
        animation_builder::UserConfig::load(&usrcfg_path).unwrap()
    };
    let engine = Engine::with_defaults();

    let still = make_config("");
    let still_early = engine.preview_frame(&still, &usrcfg_path, 0, 0.5).unwrap();
    let still_late = engine.preview_frame(&still, &usrcfg_path, 0, 1.5).unwrap();
    assert_eq!(still_early, still_late);

    for kind in [
        "ken-burns",
        "float",
        "wave",
        "ripple",
        "lens",
        "shimmer",
        "confetti",
    ] {
        let config = make_config(&format!("[motion]\ntype = \"{kind}\"\nseed = 11"));
        let early = engine.preview_frame(&config, &usrcfg_path, 0, 0.5).unwrap();
        let late = engine.preview_frame(&config, &usrcfg_path, 0, 1.5).unwrap();
        assert_eq!(early.dimensions(), (80, 60));
        assert_eq!(
            early,
            engine.preview_frame(&config, &usrcfg_path, 0, 0.5).unwrap(),
            "{kind} must be deterministic"
        );
        assert_ne!(early, late, "{kind} should animate while displayed");
    }

    let config = make_config("[motion]\ntype = \"wave\"\nseed = 5\nspeed = 0.5");
    // Global motion applies to the image without an override.
    let global_early = engine.preview_frame(&config, &usrcfg_path, 0, 0.5).unwrap();
    let global_late = engine.preview_frame(&config, &usrcfg_path, 0, 1.5).unwrap();
    assert_ne!(global_early, global_late);
    // A per-image override replaces the global wave with a lens.
    let lens_early = engine.preview_frame(&config, &usrcfg_path, 1, 0.5).unwrap();
    let lens_late = engine.preview_frame(&config, &usrcfg_path, 1, 1.5).unwrap();
    assert_ne!(lens_early, lens_late);
    assert_ne!(global_early, lens_early);
    // `type = "none"` on an image disables the global motion.
    let override_none = engine.preview_frame(&config, &usrcfg_path, 2, 0.5).unwrap();
    let override_none_late = engine.preview_frame(&config, &usrcfg_path, 2, 1.5).unwrap();
    assert_eq!(override_none, override_none_late);

    // Motion stays active during the static hold between entry and exit and is
    // independent of the entry/exit transforms.
    std::fs::write(
        &usrcfg_path,
        r#"
            [output]
            path = "out.mp4"
            width = 80
            height = 60
            [motion]
            type = "float"
            seed = 3
            speed = 0.5
            [[images]]
            path = "a.png"
            duration = 2.0
            [images.entry]
            type = "fade"
            duration = 0.2
            [images.exit]
            type = "fade"
            duration = 0.2
        "#,
    )
    .unwrap();
    let with_animations = animation_builder::UserConfig::load(&usrcfg_path).unwrap();
    let first = engine
        .preview_frame(&with_animations, &usrcfg_path, 0, 0.5)
        .unwrap();
    let second = engine
        .preview_frame(&with_animations, &usrcfg_path, 0, 1.0)
        .unwrap();
    assert_ne!(first, second);
    // The image is fully visible in the hold while still moving.
    assert!(first.pixels().any(|pixel| *pixel != Rgba([0, 0, 0, 255])));
}

#[test]
fn timed_motion_runs_only_inside_its_window() {
    let dir = tempfile::tempdir().unwrap();
    let pattern = RgbaImage::from_fn(80, 60, |x, y| {
        Rgba([
            (x * 3 % 256) as u8,
            (y * 4 % 256) as u8,
            ((x * 2 + y * 3) % 256) as u8,
            255,
        ])
    });
    pattern.save(dir.path().join("a.png")).unwrap();
    let usrcfg_path = dir.path().join("usrcfg.toml");
    let make_config = |motion: &str| {
        std::fs::write(
            &usrcfg_path,
            format!(
                r#"
                [output]
                path = "out.mp4"
                width = 80
                height = 60
                [motion]
                {motion}
                [[images]]
                path = "a.png"
                duration = 3.0
                [images.entry]
                type = "none"
                [images.exit]
                type = "none"
            "#
            ),
        )
        .unwrap();
        animation_builder::UserConfig::load(&usrcfg_path).unwrap()
    };
    let engine = Engine::with_defaults();
    let still = make_config("");
    let timed = make_config("type = \"wave\"\nseed = 9\nspeed = 1.0\nstart = 0.5\nduration = 1.0");
    let frame = |config: &animation_builder::UserConfig, t: f64| {
        engine.preview_frame(config, &usrcfg_path, 0, t).unwrap()
    };

    // Before and after the window the image is static.
    assert_eq!(frame(&timed, 0.25), frame(&still, 0.25));
    assert_eq!(frame(&timed, 1.75), frame(&still, 1.75));
    // Inside the window the motion animates.
    let early = frame(&timed, 0.75);
    let late = frame(&timed, 1.25);
    assert_ne!(early, frame(&still, 0.75));
    assert_ne!(late, frame(&still, 1.25));
    assert_ne!(early, late);
    // The motion is deterministic.
    assert_eq!(frame(&timed, 0.75), early);

    // A per-image motion window overrides the global one and is clamped to
    // the image duration.
    std::fs::write(
        &usrcfg_path,
        r#"
            [output]
            path = "out.mp4"
            width = 80
            height = 60
            [motion]
            type = "wave"
            seed = 9
            speed = 1.0
            start = 0.5
            duration = 1.0
            [[images]]
            path = "a.png"
            duration = 3.0
            [images.entry]
            type = "none"
            [images.exit]
            type = "none"
            [images.motion]
            type = "wave"
            seed = 9
            speed = 1.0
            start = 1.75
            duration = 5.0
        "#,
    )
    .unwrap();
    let clamped = animation_builder::UserConfig::load(&usrcfg_path).unwrap();
    assert_eq!(frame(&clamped, 1.5), frame(&still, 1.5));
    assert_ne!(frame(&clamped, 2.25), frame(&still, 2.25));
    let resolved = engine.resolve(&clamped, &usrcfg_path).unwrap();
    assert_eq!(resolved.images[0].motion.start, 1.75);
    assert_eq!(resolved.images[0].motion.duration, Some(1.25));
}

#[test]
fn shimmer_motion_blurs_instead_of_brightening_and_can_disable() {
    let dir = tempfile::tempdir().unwrap();
    let pattern = RgbaImage::from_fn(80, 60, |x, y| {
        let colour = if ((x / 2) + (y / 2)) % 2 == 0 {
            [20, 40, 60]
        } else {
            [200, 180, 160]
        };
        Rgba([colour[0], colour[1], colour[2], 255])
    });
    pattern.save(dir.path().join("pattern.png")).unwrap();
    let flat = RgbaImage::from_pixel(80, 60, Rgba([50, 60, 70, 255]));
    flat.save(dir.path().join("flat.png")).unwrap();
    let usrcfg_path = dir.path().join("usrcfg.toml");
    let make_config = |image: &str, motion: &str| {
        std::fs::write(
            &usrcfg_path,
            format!(
                r##"
                [output]
                path = "out.mp4"
                width = 80
                height = 60
                background = "#000000"
                [motion]
                {motion}
                [[images]]
                path = "{image}"
                duration = 2.0
                fit = "stretch"
                [images.entry]
                type = "none"
                [images.exit]
                type = "none"
            "##
            ),
        )
        .unwrap();
        animation_builder::UserConfig::load(&usrcfg_path).unwrap()
    };
    let engine = Engine::with_defaults();
    let frame = |config: &animation_builder::UserConfig, t: f64| {
        engine.preview_frame(config, &usrcfg_path, 0, t).unwrap()
    };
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

    // A flat image cannot change when blurred: no colour highlight is added.
    let flat_still = make_config("flat.png", "type = \"none\"");
    let flat_shimmer = make_config("flat.png", "type = \"shimmer\"\nseed = 5\nspeed = 1.0");
    assert_eq!(frame(&flat_shimmer, 0.5), frame(&flat_still, 0.5));

    let still = make_config("pattern.png", "type = \"none\"");
    let motion = make_config(
        "pattern.png",
        "type = \"shimmer\"\nseed = 5\nspeed = 1.0\nwidth = 0.35\nshimmer_blur = 12",
    );
    let still_frame = frame(&still, 0.5);
    let base_contrast = contrast(&still_frame);
    let frames: Vec<_> = (0..20)
        .map(|step| frame(&motion, f64::from(step) * 0.05))
        .collect();
    let blurred = frames.iter().min_by_key(|image| contrast(image)).unwrap();
    assert!(
        contrast(blurred) < base_contrast,
        "shimmer band should blur the image"
    );
    assert_ne!(blurred, &still_frame);
    assert_eq!(
        frame(&motion, 0.35),
        frame(&motion, 0.35),
        "shimmer should be deterministic"
    );
    assert!(blurred
        .pixels()
        .zip(still_frame.pixels())
        .any(|(pixel, source)| pixel == source));
    for image in &frames {
        for pixel in image.pixels() {
            assert_eq!(pixel[3], 255);
            assert!((20..=200).contains(&pixel[0]));
            assert!((40..=180).contains(&pixel[1]));
            assert!((60..=160).contains(&pixel[2]));
        }
    }

    let disabled = make_config(
        "pattern.png",
        "type = \"shimmer\"\nseed = 5\nspeed = 1.0\nshimmer_blur = 0",
    );
    assert_eq!(frame(&disabled, 0.5), still_frame);
}

#[test]
fn confetti_motion_overlays_seeded_pieces_and_respects_custom_palette() {
    let dir = tempfile::tempdir().unwrap();
    let solid = RgbaImage::from_pixel(80, 60, Rgba([30, 30, 30, 255]));
    solid.save(dir.path().join("solid.png")).unwrap();
    let usrcfg_path = dir.path().join("usrcfg.toml");
    let render = |motion: &str, time: f64| {
        std::fs::write(
            &usrcfg_path,
            format!(
                r##"
                [output]
                path = "out.mp4"
                width = 80
                height = 60
                background = "#000000"
                [motion]
                {motion}
                [[images]]
                path = "solid.png"
                duration = 2.0
                fit = "stretch"
                [images.entry]
                type = "none"
                [images.exit]
                type = "none"
            "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&usrcfg_path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &usrcfg_path, 0, time)
            .unwrap()
    };

    let still = render("type = \"none\"", 0.5);
    let confetti = "type = \"confetti\"\nseed = 5\nspeed = 1.0\nconfetti_count = 30\nconfetti_size = 0.06\nconfetti_colors = [\"#ff0000\", \"#00ff00\"]";
    let early = render(confetti, 0.25);
    let late = render(confetti, 0.75);
    assert_eq!(early.dimensions(), (80, 60));
    assert_eq!(
        early,
        render(confetti, 0.25),
        "confetti must be deterministic"
    );
    assert_ne!(early, still, "confetti should overlay pieces");
    assert_ne!(early, late, "confetti pieces should fall over time");
    let mut red_only = true;
    let mut green_only = true;
    let mut changed = 0usize;
    for (pixel, source) in early.pixels().zip(still.pixels()) {
        assert_eq!(pixel[3], source[3]);
        if pixel != source {
            changed += 1;
            red_only &= pixel[0] >= source[0] && pixel[1] <= source[1] && pixel[2] <= source[2];
            green_only &= pixel[1] >= source[1] && pixel[0] <= source[0] && pixel[2] <= source[2];
        }
    }
    assert!(changed > 0, "confetti should draw visible pieces");
    assert!(
        red_only || green_only || {
            // Overlapping red and green pieces blend both channels upward,
            // while blue (zero in both palette colours) never rises.
            early
                .pixels()
                .zip(still.pixels())
                .filter(|(pixel, source)| pixel != source)
                .all(|(pixel, source)| pixel[2] <= source[2])
        },
        "confetti pieces should be drawn from the configured palette"
    );

    let default_palette = render(
        "type = \"confetti\"\nseed = 5\nspeed = 1.0\nconfetti_count = 30\nconfetti_size = 0.06",
        0.25,
    );
    assert_ne!(default_palette, early);

    let disabled = render("type = \"confetti\"\nseed = 5\nstrength = 0", 0.5);
    assert_eq!(disabled, still);
}

#[test]
fn continuous_motion_freezes_current_state_when_exit_starts() {
    let dir = tempfile::tempdir().unwrap();
    let pattern = RgbaImage::from_fn(80, 60, |x, y| {
        Rgba([
            (x * 3 % 256) as u8,
            (y * 4 % 256) as u8,
            ((x * 2 + y * 3) % 256) as u8,
            255,
        ])
    });
    pattern.save(dir.path().join("a.png")).unwrap();
    let usrcfg_path = dir.path().join("usrcfg.toml");
    let make_config = |motion: &str, exit: &str| {
        std::fs::write(
            &usrcfg_path,
            format!(
                r##"
                [output]
                path = "out.mp4"
                width = 80
                height = 60
                background = "#000000"
                {motion}
                [[images]]
                path = "a.png"
                duration = 2.0
                fit = "stretch"
                [images.entry]
                type = "none"
                [images.exit]
                {exit}
            "##
            ),
        )
        .unwrap();
        animation_builder::UserConfig::load(&usrcfg_path).unwrap()
    };
    let engine = Engine::with_defaults();
    let still_fade = make_config("", "type = \"fade\"\nduration = 0.5\neasing = \"linear\"");
    let frame = |config: &animation_builder::UserConfig, t: f64| {
        engine.preview_frame(config, &usrcfg_path, 0, t).unwrap()
    };
    let scaled = |image: &RgbaImage, weight: f32| {
        RgbaImage::from_fn(image.width(), image.height(), |x, y| {
            let pixel = image.get_pixel(x, y);
            let channel = |index: usize| {
                (f32::from(pixel.0[index]) * weight)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            Rgba([channel(0), channel(1), channel(2), pixel.0[3]])
        })
    };

    let exit_start = 2.0 - 0.5;
    let probe = exit_start + 0.25;
    let background = Rgba([0, 0, 0, 255]);
    assert!(frame(&still_fade, exit_start)
        .pixels()
        .any(|pixel| *pixel != background));
    assert_eq!(
        frame(&still_fade, probe),
        scaled(&frame(&still_fade, exit_start), 0.5)
    );
    assert!(frame(&still_fade, 2.0)
        .pixels()
        .all(|pixel| *pixel == background));

    for kind in [
        "ken-burns",
        "float",
        "wave",
        "ripple",
        "lens",
        "shimmer",
        "confetti",
    ] {
        let motion = format!("[motion]\ntype = \"{kind}\"\nseed = 11\nspeed = 0.5");
        let moving = make_config(
            &motion,
            "type = \"fade\"\nduration = 0.5\neasing = \"linear\"",
        );
        let always = make_config(&motion, "type = \"none\"");

        // Motion is fully active before the exit window.
        assert_eq!(
            frame(&moving, exit_start - 0.25),
            frame(&always, exit_start - 0.25),
            "{kind} should keep moving until the exit starts"
        );
        assert_ne!(
            frame(&moving, exit_start - 0.25),
            frame(&still_fade, exit_start - 0.25),
            "{kind} should differ from the static image before the exit"
        );

        // At the exit start the current moving frame becomes the exit image
        // instead of resetting to the static image.
        let frozen = frame(&always, exit_start);
        assert_eq!(
            frame(&moving, exit_start),
            frozen,
            "{kind} should start the exit from its current motion state"
        );
        assert_ne!(
            frame(&moving, exit_start),
            frame(&still_fade, exit_start),
            "{kind} must not reset to the static image at the exit start"
        );

        // The motion is frozen during the exit while the exit animation is
        // applied on top. For a linear fade at the halfway point this is the
        // frozen frame at half brightness.
        let expected = scaled(&frozen, 0.5);
        let actual = frame(&moving, probe);
        let close = actual.pixels().zip(expected.pixels()).all(|(a, b)| {
            a.0[..3]
                .iter()
                .zip(&b.0[..3])
                .all(|(a, b)| a.abs_diff(*b) <= 2)
        });
        assert!(
            close,
            "{kind} should apply the exit fade on the frozen current state"
        );
        let continued = scaled(&frame(&always, probe), 0.5);
        assert_ne!(
            actual, continued,
            "{kind} motion must be frozen during the exit, not still running"
        );
        assert!(frame(&moving, 2.0)
            .pixels()
            .all(|pixel| *pixel == background));
    }
}

#[test]
fn wave_motion_radius_keeps_center_clear_and_animates_outside() {
    let dir = tempfile::tempdir().unwrap();
    let pattern = RgbaImage::from_fn(80, 60, |x, y| {
        Rgba([
            (x * 7 % 256) as u8,
            (y * 5 % 256) as u8,
            ((x + y) * 3 % 256) as u8,
            255,
        ])
    });
    pattern.save(dir.path().join("a.png")).unwrap();
    let usrcfg_path = dir.path().join("usrcfg.toml");
    let render = |motion: &str| {
        std::fs::write(
            &usrcfg_path,
            format!(
                r##"
                [output]
                path = "out.mp4"
                width = 80
                height = 60
                background = "#000000"
                [motion]
                {motion}
                [[images]]
                path = "a.png"
                duration = 2.0
                fit = "stretch"
                [images.entry]
                type = "none"
                [images.exit]
                type = "none"
            "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&usrcfg_path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &usrcfg_path, 0, 0.5)
            .unwrap()
    };

    let still = render("type = \"none\"");
    let wave = "type = \"wave\"\nspeed = 0.0\nseed = 3\namplitude = 0.08\nwavelength = 0.25";
    let radius = 0.4_f32;
    let masked = render(&format!("{wave}\nradius = {radius}"));
    let full = render(&format!("{wave}\nradius = 0.0"));

    let (centre_x, centre_y) = (40.0_f32, 30.0_f32);
    let clear_radius = radius * 60.0;
    let mut moved_outside = false;
    for (x, y, pixel) in masked.enumerate_pixels() {
        let dx = x as f32 + 0.5 - centre_x;
        let dy = y as f32 + 0.5 - centre_y;
        if dx * dx + dy * dy <= clear_radius * clear_radius {
            assert_eq!(
                pixel,
                still.get_pixel(x, y),
                "pixel ({x}, {y}) inside wave radius should be untouched"
            );
        } else if *pixel != *still.get_pixel(x, y) {
            moved_outside = true;
        }
    }
    assert!(moved_outside, "wave should animate pixels outside radius");
    assert_ne!(masked, full);
    assert!(full.pixels().zip(still.pixels()).any(|(a, b)| a != b));

    let corner = render(&format!(
        "{wave}\nradius = {radius}\nposition = \"top-left\""
    ));
    let mut moved_outside = false;
    for (x, y, pixel) in corner.enumerate_pixels() {
        let distance = (x as f32 + 0.5).hypot(y as f32 + 0.5);
        if distance <= clear_radius {
            assert_eq!(
                pixel,
                still.get_pixel(x, y),
                "pixel ({x}, {y}) inside top-left radius should be untouched"
            );
        } else if *pixel != *still.get_pixel(x, y) {
            moved_outside = true;
        }
    }
    assert!(moved_outside);
    assert_ne!(corner, masked);

    let coordinates = render(&format!(
        "{wave}\nradius = {radius}\nposition = \"top-left\"\nx = 40\ny = 30"
    ));
    assert_eq!(coordinates, masked);
}

#[test]
fn ripple_motion_radiates_from_the_configured_centre() {
    let dir = tempfile::tempdir().unwrap();
    let pattern = RgbaImage::from_fn(80, 60, |x, y| {
        Rgba([
            (x * 7 % 256) as u8,
            (y * 5 % 256) as u8,
            ((x + y) * 3 % 256) as u8,
            255,
        ])
    });
    pattern.save(dir.path().join("a.png")).unwrap();
    let usrcfg_path = dir.path().join("usrcfg.toml");
    let render = |motion: &str, time: f64| {
        std::fs::write(
            &usrcfg_path,
            format!(
                r##"
                [output]
                path = "out.mp4"
                width = 80
                height = 60
                background = "#000000"
                [motion]
                {motion}
                [[images]]
                path = "a.png"
                duration = 2.0
                fit = "stretch"
                [images.entry]
                type = "none"
                [images.exit]
                type = "none"
            "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&usrcfg_path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &usrcfg_path, 0, time)
            .unwrap()
    };

    let still = render("type = \"none\"", 0.5);
    let ripple = "type = \"ripple\"\nspeed = 0.5\nseed = 3\namplitude = 0.08\nwavelength = 0.25";
    let radius = 0.4_f32;
    let centered = render(&format!("{ripple}\nradius = {radius}"), 0.5);
    let later = render(&format!("{ripple}\nradius = {radius}"), 1.0);
    assert_ne!(centered, still, "ripple should animate the image");
    assert_ne!(centered, later, "ripple rings should expand over time");

    let reach = radius * 60.0;
    let mut moved_inside = false;
    for (x, y, pixel) in centered.enumerate_pixels() {
        let distance = (x as f32 + 0.5 - 40.0).hypot(y as f32 + 0.5 - 30.0);
        if distance >= reach {
            assert_eq!(
                pixel,
                still.get_pixel(x, y),
                "pixel ({x}, {y}) beyond ripple reach should be untouched"
            );
        } else if *pixel != *still.get_pixel(x, y) {
            moved_inside = true;
        }
    }
    assert!(moved_inside, "ripple should animate inside its reach");

    let corner = render(
        &format!("{ripple}\nradius = {radius}\nposition = \"top-left\""),
        0.5,
    );
    assert_ne!(corner, centered);
    let coordinates = render(
        &format!("{ripple}\nradius = {radius}\nposition = \"top-left\"\nx = 40\ny = 30"),
        0.5,
    );
    assert_eq!(coordinates, centered);
}

#[test]
fn grid_showcase_renders_grid_zoom_stay_and_slide_timeline() {
    if !ffmpeg_available() {
        eprintln!("skipping render test: ffmpeg not available");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    make_sized_image(&dir.path().join("a.png"), 80, 60, [255, 0, 0]);
    make_sized_image(&dir.path().join("b.png"), 80, 60, [0, 255, 0]);
    make_sized_image(&dir.path().join("c.png"), 80, 60, [0, 0, 255]);
    let usrcfg = r##"
        [output]
        path = "out.gif"
        width = 80
        height = 60
        fps = 10
        background = "#ffffff"

        [showcase]
        grid_duration = 0.2
        zoom_duration = 0.4
        stay_duration = 0.2
        slide_duration = 0.2
        direction = "left"
        easing = "linear"
        grid_gap = 0.0

        [[images]]
        path = "a.png"
        [[images]]
        path = "b.png"
        [[images]]
        path = "c.png"
    "##;
    let path = dir.path().join("usrcfg.toml");
    std::fs::write(&path, usrcfg).unwrap();
    let report = Engine::with_defaults().render_file(&path).unwrap();
    assert_eq!(report.frames, 24);
    assert_eq!(report.image_count, 3);

    let decoder = GifDecoder::new(BufReader::new(
        File::open(dir.path().join("out.gif")).unwrap(),
    ))
    .unwrap();
    let frames: Vec<RgbaImage> = decoder
        .into_frames()
        .collect_frames()
        .unwrap()
        .into_iter()
        .map(|frame| frame.into_buffer())
        .collect();
    assert_eq!(frames.len(), 24);
    let black = Rgba([0, 0, 0, 255]);

    // Frame 0 is the complete grid on a black background, overriding the white
    // output background. Three images form a 2x2 grid with the last row centred.
    let grid = &frames[0];
    assert!(is_dominant(grid.get_pixel(5, 5), 0));
    assert!(is_dominant(grid.get_pixel(45, 5), 1));
    assert!(is_dominant(grid.get_pixel(30, 45), 2));
    assert_eq!(grid.get_pixel(5, 45).0, black.0);
    assert_eq!(grid.get_pixel(70, 45).0, black.0);

    // Zoom local 0 is a quarter of the way; local 3 reaches fullscreen red and
    // the following two stay frames remain red.
    assert_ne!(frames[2].get_pixel(70, 50).0, [255, 0, 0, 255]);
    for frame in &frames[5..8] {
        assert!(is_dominant(frame.get_pixel(40, 30), 0));
    }

    // Slide from image 0 to the grid: after half the slide the red current
    // image has moved left and the grid enters from the right.
    let slide = &frames[8];
    assert!(is_dominant(slide.get_pixel(20, 30), 0));
    assert_eq!(slide.get_pixel(50, 45).0, black.0);
    assert!(is_dominant(slide.get_pixel(70, 45), 2));

    // Image 1 zooms to fullscreen green, holds, then slides to the grid; image
    // 2 zooms to fullscreen blue and the video ends on its fullscreen hold.
    for frame in &frames[13..16] {
        assert!(is_dominant(frame.get_pixel(40, 30), 1));
    }
    for frame in &frames[21..24] {
        assert!(is_dominant(frame.get_pixel(40, 30), 2));
    }
}

#[test]
fn multi_ripple_spreads_sources_and_respects_clear_radius() {
    let dir = tempfile::tempdir().unwrap();
    let pattern = RgbaImage::from_fn(96, 72, |x, y| {
        Rgba([
            (x * 7 % 256) as u8,
            (y * 5 % 256) as u8,
            ((x + y) * 3 % 256) as u8,
            255,
        ])
    });
    pattern.save(dir.path().join("a.png")).unwrap();
    let usrcfg_path = dir.path().join("usrcfg.toml");
    let render = |motion: &str, time: f64| {
        std::fs::write(
            &usrcfg_path,
            format!(
                r##"
                [output]
                path = "out.mp4"
                width = 96
                height = 72
                background = "#000000"
                [motion]
                {motion}
                [[images]]
                path = "a.png"
                duration = 2.0
                fit = "stretch"
                [images.entry]
                type = "none"
                [images.exit]
                type = "none"
            "##
            ),
        )
        .unwrap();
        let config = animation_builder::UserConfig::load(&usrcfg_path).unwrap();
        Engine::with_defaults()
            .preview_frame(&config, &usrcfg_path, 0, time)
            .unwrap()
    };

    let still = render("type = \"none\"", 0.6);
    let multi = "type = \"ripple\"\nripple_multi = true\nripple_count = [3, 5]\nclear_radius = 0.25\nspeed = 0.5\nseed = 11\namplitude = 0.08\nwavelength = 0.25\nradius = 0.8";
    let early = render(multi, 0.6);
    let late = render(multi, 0.9);
    assert_ne!(early, still, "multi-ripple should animate the image");
    assert_ne!(early, late, "multi-ripple sources should evolve over time");
    let clear_radius = 0.25 * 72.0;
    let mut moved_outside = false;
    for (x, y, pixel) in early.enumerate_pixels() {
        let distance = (x as f32 + 0.5 - 48.0).hypot(y as f32 + 0.5 - 36.0);
        if distance <= clear_radius {
            assert_eq!(
                pixel,
                still.get_pixel(x, y),
                "pixel ({x}, {y}) inside the clear area should be untouched"
            );
        } else if *pixel != *still.get_pixel(x, y) {
            moved_outside = true;
        }
    }
    assert!(
        moved_outside,
        "multi-ripple should animate outside the clear area"
    );

    let without_clear = render(&multi.replace("clear_radius = 0.25\n", ""), 0.6);
    assert_ne!(without_clear, early);
    let corner = render(
        &format!("{multi}\nposition = \"top-left\"\nx = 48\ny = 36"),
        0.6,
    );
    assert_eq!(
        corner, early,
        "clear-area coordinates should match the centered anchor"
    );
}
