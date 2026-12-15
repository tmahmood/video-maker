//! End-to-end tests for the render pipeline and the CLI's init command.

use std::process::Command;

use animation_builder::{AppConfig, Engine};
use image::{Rgba, RgbaImage};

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
