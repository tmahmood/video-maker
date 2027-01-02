use animation_builder::UserConfig;

#[test]
fn disable_crossfade_schema_is_optional_boolean() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../usrcfg.schema.json")).unwrap();
    let image = &schema["$defs"]["ImageConfig"];
    let property = &image["properties"]["disable_crossfade"];
    assert!(property.is_object(), "missing disable_crossfade schema");
    assert!(property["type"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t == "boolean"));
    assert!(!image["required"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "disable_crossfade"));
}

#[test]
fn committed_schema_matches_config_types() {
    let schema = schemars::generate::SchemaSettings::draft2020_12()
        .with(|settings| settings.contract = schemars::generate::Contract::Deserialize)
        .into_generator()
        .into_root_schema_for::<UserConfig>();
    let generated = format!("{}\n", serde_json::to_string_pretty(&schema).unwrap());
    assert_eq!(
        include_str!("../usrcfg.schema.json"),
        generated,
        "usrcfg schema is stale; run cargo run --quiet --example generate_usrcfg_schema > usrcfg.schema.json"
    );
}

#[test]
fn schema_covers_nested_config_and_animation_types() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../usrcfg.schema.json")).unwrap();
    assert!(schema["properties"]["images"].is_object());
    assert!(schema["$defs"]["ImageConfig"]["required"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "path"));
    assert!(schema["$defs"]["SubAnimationConfig"]["properties"]["sweep_wedges"].is_object());
    assert!(schema["$defs"]["SubAnimationConfig"]["properties"]["break_columns"].is_object());
    let kinds = schema["$defs"]["AnimationKind"]["oneOf"].to_string()
        + &schema["$defs"]["AnimationKind"]["enum"].to_string();
    assert!(kinds.contains("circular-sweep"));
    assert!(kinds.contains("break-away"));
    assert!(kinds.contains("liquid-streaks"));
    assert!(kinds.contains("liquid-drops"));
    assert!(kinds.contains("liquid-swirl"));
    assert!(kinds.contains("pixel"));
    assert!(kinds.contains("curtain"));
    assert!(kinds.contains("card-wipe"));
    assert!(kinds.contains("burn"));
    assert!(kinds.contains("corner-converge"));
    for property in [
        "streak_count",
        "streak_angle",
        "streak_seed",
        "drop_count",
        "drop_size",
        "drop_seed",
        "swirl_count",
        "swirl_twist",
        "swirl_seed",
        "pixel_width",
        "pixel_height",
        "sweep_blur",
        "curtain_blur",
        "curtain_softness",
        "card_columns",
        "card_rows",
        "card_depth",
        "card_rotation",
        "card_distance",
        "card_seed",
        "burn_raggedness",
        "burn_char",
        "burn_embers",
        "burn_glow",
        "burn_fire_color",
        "burn_seed",
        "converge_scale",
        "converge_center_image",
        "converge_center_scale",
        "converge_distance",
        "converge_rotation",
        "converge_stagger",
        "converge_border",
        "converge_border_color",
        "converge_seed",
    ] {
        assert!(
            schema["$defs"]["AnimationConfig"]["properties"][property].is_object(),
            "AnimationConfig missing {property}"
        );
    }
    assert!(schema["properties"]["motion"].is_object());
    assert!(schema["$defs"]["ImageConfig"]["properties"]["motion"].is_object());
    assert!(schema["$defs"]["MotionConfig"]["properties"]["amplitude"].is_object());
    assert!(schema["$defs"]["MotionConfig"]["properties"]["radius"].is_object());
    assert!(schema["$defs"]["MotionConfig"]["properties"]["position"].is_object());
    assert!(schema["$defs"]["MotionConfig"]["properties"]["x"].is_object());
    assert!(schema["$defs"]["MotionConfig"]["properties"]["y"].is_object());
    assert!(schema["$defs"]["MotionConfig"]["properties"]["shimmer_blur"].is_object());
    assert!(schema["$defs"]["MotionConfig"]["properties"]["ripple_multi"].is_object());
    assert!(schema["$defs"]["MotionConfig"]["properties"]["ripple_count"].is_object());
    assert!(schema["$defs"]["MotionConfig"]["properties"]["clear_radius"].is_object());
    assert!(schema["$defs"]["MotionConfig"]["properties"]["confetti_count"].is_object());
    assert!(schema["$defs"]["MotionConfig"]["properties"]["confetti_size"].is_object());
    assert!(schema["$defs"]["MotionConfig"]["properties"]["confetti_colors"].is_object());
    assert!(schema["$defs"]["RippleCount"].is_object());
    let motion_kinds = schema["$defs"]["MotionKind"]["oneOf"].to_string()
        + &schema["$defs"]["MotionKind"]["enum"].to_string();
    assert!(motion_kinds.contains("ken-burns"));
    assert!(motion_kinds.contains("lens"));
    assert!(motion_kinds.contains("shimmer"));
    assert!(motion_kinds.contains("confetti"));
    assert!(motion_kinds.contains("ripple"));
    let kinds = schema["$defs"]["AnimationKind"]["oneOf"].to_string()
        + &schema["$defs"]["AnimationKind"]["enum"].to_string();
    assert!(kinds.contains("node-graph"));
    assert!(schema["$defs"]["AnimationConfig"]["properties"]["node_graph"].is_object());
    assert!(schema["$defs"]["NodeGraphConfig"]["properties"]["output"].is_object());
    assert!(schema["$defs"]["NodeGraphConfig"]["properties"]["nodes"].is_object());
    assert!(schema["$defs"]["GraphNodeConfig"]["properties"]["type"].is_object());
    assert!(schema["$defs"]["GraphNodeConfig"]["properties"]["inputs"].is_object());
    let node_types = schema["$defs"]["GraphNodeKind"]["oneOf"].to_string();
    assert!(node_types.contains("corner-converge"));
    assert!(node_types.contains("merge"));
    let math_ops = schema["$defs"]["MathOp"]["oneOf"].to_string();
    assert!(math_ops.contains("smoothstep"));
    assert!(schema["$defs"]["TransitionConfig"]["properties"]["carousel"].is_object());
    assert!(schema["$defs"]["TransitionConfig"]["properties"]["carousel_duration"].is_object());
    assert!(schema["$defs"]["TransitionConfig"]["properties"]["direction"].is_object());
    assert!(schema["$defs"]["TransitionConfig"]["properties"]["scale"].is_object());
    assert!(schema["properties"]["showcase"].is_object());
    for property in [
        "enabled",
        "grid_duration",
        "zoom_duration",
        "stay_duration",
        "slide_duration",
        "direction",
        "easing",
        "grid_gap",
    ] {
        assert!(
            schema["$defs"]["ShowcaseConfig"]["properties"][property].is_object(),
            "ShowcaseConfig missing {property}"
        );
    }
    assert!(schema["properties"]["text_animation"].is_object());
    assert!(schema["$defs"]["TextAnimationConfig"]["properties"]["text"].is_object());
    assert!(schema["$defs"]["TextAnimationConfig"]["properties"]["speed"].is_object());
    assert!(schema["$defs"]["TextAnimationConfig"]["properties"]["type"].is_object());
    assert!(schema["$defs"]["TextAnimationConfig"]["properties"]["secondary_effect"].is_object());
    assert!(schema["$defs"]["TextAnimationConfig"]["properties"]["path"].is_object());
    assert!(schema["$defs"]["TextAnimationTrackConfig"]["properties"]["path"].is_object());
    assert!(schema["$defs"]["TextAnimationPathPoint"]["properties"]["x"].is_object());
    assert!(schema["$defs"]["TextAnimationPathPoint"]["properties"]["y"].is_object());
    assert!(schema["$defs"]["TextAnimationKind"]
        .to_string()
        .contains("rainbow"));
    assert!(schema["$defs"]["TextAnimationKind"]
        .to_string()
        .contains("tron-light-cycle"));
    assert!(schema["$defs"]["TextAnimationKind"]
        .to_string()
        .contains("\"path\""));
    assert!(schema["$defs"]["TextAnimationSecondary"]
        .to_string()
        .contains("color-transition"));
    assert!(schema["$defs"]["WatermarkConfig"]["properties"]["letter_spacing"].is_object());
    assert!(schema["$defs"]["WatermarkConfig"]["properties"]["x"].is_object());
    assert!(schema["$defs"]["WatermarkConfig"]["properties"]["y"].is_object());
    assert!(schema["$defs"]["WatermarkPosition"]
        .to_string()
        .contains("bottom-right"));
    for object in [
        &schema["$defs"]["WatermarkConfig"],
        &schema["$defs"]["TextAnimationConfig"],
        &schema["$defs"]["TextAnimationTrackConfig"],
    ] {
        for property in [
            "shadow_color",
            "shadow_offset_x",
            "shadow_offset_y",
            "shadow_blur",
            "shadow_opacity",
            "outline_color",
            "outline_width",
            "glow_color",
            "glow_radius",
            "glow_opacity",
            "gradient_color",
            "gradient_direction",
        ] {
            assert!(
                object["properties"][property].is_object(),
                "missing text style property {property}"
            );
            assert!(
                !object["required"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|required| required == property),
                "text style property {property} must be optional"
            );
        }
    }
    let directions = schema["$defs"]["GradientDirection"].to_string();
    for direction in ["horizontal", "vertical", "diagonal"] {
        assert!(directions.contains(direction));
    }
}

#[test]
fn schema_describes_serde_aliases() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../usrcfg.schema.json")).unwrap();
    for (object, canonical, alias) in [
        (&schema, "effects", "global_effects"),
        (
            &schema["$defs"]["ImageConfig"],
            "sub_animations",
            "animations",
        ),
    ] {
        assert!(object["properties"][alias].is_object());
        assert_eq!(object["properties"][alias], object["properties"][canonical]);
        assert!(object["allOf"]
            .as_array()
            .unwrap()
            .iter()
            .any(|constraint| {
                constraint["not"]["required"] == serde_json::json!([canonical, alias])
            }));
    }
    for (object, canonical, alias) in [
        (&schema["$defs"]["AnimationConfig"], "pixel_width", "width"),
        (
            &schema["$defs"]["AnimationConfig"],
            "pixel_height",
            "height",
        ),
        (
            &schema["$defs"]["SubAnimationConfig"],
            "pixel_width",
            "width",
        ),
        (
            &schema["$defs"]["SubAnimationConfig"],
            "pixel_height",
            "height",
        ),
        (&schema["$defs"]["AnimationConfig"], "curtain_blur", "blur"),
        (
            &schema["$defs"]["SubAnimationConfig"],
            "curtain_blur",
            "blur",
        ),
        (&schema["$defs"]["AnimationConfig"], "node_graph", "graph"),
        (
            &schema["$defs"]["SubAnimationConfig"],
            "node_graph",
            "graph",
        ),
        (&schema["$defs"]["MotionConfig"], "shimmer_blur", "blur"),
        (
            &schema["$defs"]["TransitionConfig"],
            "direction",
            "carousel_direction",
        ),
        (
            &schema["$defs"]["TransitionConfig"],
            "scale",
            "carousel_scale",
        ),
    ] {
        assert!(object["properties"][alias].is_object());
        assert_eq!(object["properties"][alias], object["properties"][canonical]);
        assert!(object["allOf"]
            .as_array()
            .unwrap()
            .iter()
            .any(|constraint| {
                constraint["not"]["required"] == serde_json::json!([canonical, alias])
            }));
    }
    assert!(toml::from_str::<UserConfig>("[global_effects]\nblur = 2.0\n[[images]]\npath = 'a.png'\n[[images.animations]]\nstart = 0.0\nduration = 1.0\n").is_ok());
    assert!(toml::from_str::<UserConfig>("[effects]\n[global_effects]\n").is_err());
    assert!(toml::from_str::<UserConfig>(
        "[[images]]\npath = 'a.png'\nsub_animations = []\nanimations = []\n"
    )
    .is_err());
    assert!(toml::from_str::<UserConfig>(
        "[motion]\nshimmer_blur = 4\nblur = 4\n[[images]]\npath = 'a.png'\n"
    )
    .is_err());
    assert!(
        toml::from_str::<UserConfig>("[motion]\nblur = 4\n[[images]]\npath = 'a.png'\n").is_ok()
    );
    assert!(toml::from_str::<UserConfig>(
        "[transition]\ndirection = 'left'\ncarousel_direction = 'left'\n[[images]]\npath = 'a.png'\n"
    )
    .is_err());
    assert!(toml::from_str::<UserConfig>(
        "[transition]\nscale = 0.5\ncarousel_scale = 0.5\n[[images]]\npath = 'a.png'\n"
    )
    .is_err());
}
