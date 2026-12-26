use animation_builder::{Engine, UserConfig};

fn resolve(flags: &[&str], transition: &str) -> animation_builder::ResolvedConfig {
    let dir = tempfile::tempdir().unwrap();
    let mut text = format!("[output]\nfps = 10\n[transition]\n{transition}\n");
    for (index, flag) in flags.iter().enumerate() {
        std::fs::write(dir.path().join(format!("{index}.png")), []).unwrap();
        text.push_str(&format!(
            "[[images]]\npath = '{index}.png'\nduration = 1.0\n{flag}\n"
        ));
    }
    let config: UserConfig = toml::from_str(&text).unwrap();
    Engine::with_defaults()
        .resolve(&config, dir.path().join("usrcfg.toml"))
        .unwrap()
}

#[test]
fn disable_crossfade_config_defaults_and_outgoing_boundaries() {
    let default = resolve(&["", "disable_crossfade = false", ""], "crossfade = 0.3");
    assert!(default.images.iter().all(|image| !image.disable_crossfade));
    assert_eq!(default.crossfade_frames, [3, 3]);
    assert_eq!(default.slot_start_frames(), [0, 7, 14]);
    assert_eq!(default.total_frames(), 24);

    let incoming = resolve(&["", "disable_crossfade = true", ""], "crossfade = 0.3");
    assert_eq!(incoming.crossfade_frames, [3, 0]);
    assert_eq!(incoming.slot_start_frames(), [0, 7, 17]);
    assert_eq!(incoming.total_frames(), 27);

    let first_and_last = resolve(
        &["disable_crossfade = true", "", "disable_crossfade = true"],
        "crossfade = 0.3",
    );
    assert_eq!(first_and_last.crossfade_frames, [0, 3]);
    assert_eq!(first_and_last.slot_start_frames(), [0, 10, 17]);
    assert_eq!(first_and_last.total_frames(), 27);

    let single = resolve(&["disable_crossfade = true"], "crossfade = 0.3");
    assert!(single.crossfade_frames.is_empty());
    assert_eq!(single.total_frames(), 10);
    let disabled = resolve(&["disable_crossfade = true", ""], "crossfade = false");
    assert_eq!(disabled.crossfade_frames, [0]);
}

#[test]
fn disable_crossfade_config_carousel_is_unaffected() {
    let baseline = resolve(&["", "", ""], "carousel = 0.4");
    let flagged = resolve(
        &["disable_crossfade = true", "disable_crossfade = true", ""],
        "carousel = 0.4",
    );
    assert_eq!(baseline.carousel_frames, [4, 4]);
    assert_eq!(flagged.carousel_frames, baseline.carousel_frames);
    assert_eq!(flagged.slot_start_frames(), baseline.slot_start_frames());
    assert_eq!(flagged.total_frames(), baseline.total_frames());
}

#[test]
fn disable_crossfade_config_rejects_non_boolean() {
    assert!(toml::from_str::<UserConfig>(
        "[[images]]\npath = 'a.png'\ndisable_crossfade = 'true'\n"
    )
    .is_err());
}
