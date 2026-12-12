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
