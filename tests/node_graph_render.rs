//! Render-pipeline parity tests for node graphs.

use animation_builder::{builtin_preset, AnimationConfig, AnimationKind, Engine, UserConfig};
use image::{Rgba, RgbaImage};

const KINDS: [AnimationKind; 15] = [
    AnimationKind::Fade,
    AnimationKind::Slide,
    AnimationKind::ZoomIn,
    AnimationKind::ZoomOut,
    AnimationKind::Rotate,
    AnimationKind::CircularSweep,
    AnimationKind::BreakAway,
    AnimationKind::LiquidStreaks,
    AnimationKind::LiquidDrops,
    AnimationKind::LiquidSwirl,
    AnimationKind::Pixel,
    AnimationKind::Curtain,
    AnimationKind::CardWipe,
    AnimationKind::Burn,
    AnimationKind::CornerConverge,
];

fn base_config(path: &std::path::Path) -> UserConfig {
    toml::from_str(&format!(
        r##"
        [output]
        width = 48
        height = 36
        background = "#102030"
        [[images]]
        path = "{}"
        duration = 2.0
        fit = "stretch"
        [images.entry]
        type = "none"
        [images.exit]
        type = "none"
        "##,
        path.display()
    ))
    .unwrap()
}

fn native_animation(kind: AnimationKind) -> AnimationConfig {
    AnimationConfig {
        kind: Some(kind),
        duration: Some(1.0),
        ..AnimationConfig::default()
    }
}

fn graph_animation(kind: AnimationKind) -> AnimationConfig {
    AnimationConfig {
        kind: Some(AnimationKind::NodeGraph),
        duration: Some(1.0),
        node_graph: Some(builtin_preset(kind).expect("built-in kinds have graph presets")),
        ..AnimationConfig::default()
    }
}

#[test]
fn graph_presets_render_identically_to_every_builtin_effect() {
    let dir = tempfile::tempdir().unwrap();
    let image_path = dir.path().join("a.png");
    let pattern = RgbaImage::from_fn(48, 36, |x, y| {
        Rgba([
            (x * 5 % 256) as u8,
            (y * 7 % 256) as u8,
            ((x + y) * 3 % 256) as u8,
            255,
        ])
    });
    pattern.save(&image_path).unwrap();
    let usrcfg_path = dir.path().join("usrcfg.toml");
    let engine = Engine::with_defaults();

    for kind in KINDS {
        for (entry, time) in [(true, 0.35), (true, 0.8), (false, 1.35), (false, 1.8)] {
            let mut native = base_config(&image_path);
            let mut graph = base_config(&image_path);
            if entry {
                native.images[0].entry = Some(native_animation(kind));
                graph.images[0].entry = Some(graph_animation(kind));
            } else {
                native.images[0].exit = Some(native_animation(kind));
                graph.images[0].exit = Some(graph_animation(kind));
            }

            let native_frame = engine
                .preview_frame(&native, &usrcfg_path, 0, time)
                .unwrap();
            let graph_frame = engine.preview_frame(&graph, &usrcfg_path, 0, time).unwrap();
            assert_eq!(
                native_frame,
                graph_frame,
                "{kind:?} {} frame differs at t={time}",
                if entry { "entry" } else { "exit" }
            );
        }
    }
}
