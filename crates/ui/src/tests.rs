use super::*;

fn solid_ground(_x: i32, y: i32, _z: i32) -> Option<bool> {
    Some(y < 10)
}

#[test]
fn jar_candidates_include_entry_and_manifest_ids() {
    let has = |paths: &[PathBuf], id: &str, prefix: &str| {
        paths.iter().any(|path| {
            path.file_name().and_then(|name| name.to_str())
                == Some(format!("{prefix}-{id}.jar").as_str())
                && path
                    .parent()
                    .and_then(|parent| parent.file_name())
                    .and_then(|name| name.to_str())
                    == Some(id)
        })
    };
    let server = server_jar_candidates("1.20");
    assert!(has(&server, "1.20", "server"));
    assert!(has(&server, "1.20.6", "server"));
    let client = client_jar_candidates("1.20");
    assert!(has(&client, "1.20", "client"));
    assert!(has(&client, "1.20.6", "client"));
    let single = server_jar_candidates("1.21.4");
    assert!(has(&single, "1.21.4", "server"));
}

#[test]
fn compare_summary_reports_counts_nearest_and_errors() {
    let rows = vec![
        StructureRow {
            dimension: Dimension::Overworld,
            kind: StructureKind::Village,
            x: 10,
            y: None,
            z: 20,
            distance: 120.0,
            status: "jar structure start",
        },
        StructureRow {
            dimension: Dimension::Overworld,
            kind: StructureKind::Village,
            x: 30,
            y: None,
            z: 40,
            distance: 45.0,
            status: "jar structure start",
        },
    ];
    assert_eq!(
        compare_summary(&Some(Ok(rows))),
        "2 results · nearest 45 blocks"
    );
    assert_eq!(compare_summary(&Some(Ok(Vec::new()))), "0 results");
    assert_eq!(compare_summary(&Some(Err("no jar".to_string()))), "no jar");
    assert_eq!(compare_summary(&None), "No results yet");
}

#[test]
fn goto_history_deduplicates_and_caps() {
    let mut history = Vec::new();
    for index in 0..12 {
        record_goto(
            &mut history,
            GotoHistoryEntry {
                dimension: Dimension::Overworld,
                x: index as f64,
                y: 80.0,
                z: 0.0,
            },
        );
    }
    assert_eq!(history.len(), GOTO_HISTORY_LIMIT);
    assert_eq!(history[0].x, 11.0);
    assert_eq!(history[9].x, 2.0);
    record_goto(
        &mut history,
        GotoHistoryEntry {
            dimension: Dimension::Overworld,
            x: 5.0,
            y: 80.0,
            z: 0.0,
        },
    );
    assert_eq!(history.len(), GOTO_HISTORY_LIMIT);
    assert_eq!(history[0].x, 5.0);
    assert_eq!(history.iter().filter(|entry| entry.x == 5.0).count(), 1);
    record_goto(
        &mut history,
        GotoHistoryEntry {
            dimension: Dimension::Nether,
            x: 5.0,
            y: 80.0,
            z: 0.0,
        },
    );
    assert_eq!(history[0].dimension, Dimension::Nether);
    assert_eq!(history[1].dimension, Dimension::Overworld);
    assert_eq!(history.len(), GOTO_HISTORY_LIMIT);
}

#[test]
fn version_list_includes_every_registered_entry() {
    let text = all_versions_text();
    assert!(text.starts_with("49 entries: Java 43"));
    assert!(text.contains("Bedrock 6"));
    for entry in for_edition(Edition::Java).chain(for_edition(Edition::Bedrock)) {
        assert!(text.contains(entry.id), "missing {}", entry.id);
    }
    assert_eq!(text.matches(',').count(), 47);
}

#[test]
fn bedrock_map_marks_fixed_slime_chunks() {
    let version = find(Edition::Bedrock, "1.21").expect("Bedrock 1.21");
    let seed = Seed::parse(Edition::Bedrock, "dasboot").expect("seed");
    let plain = compute_cubiomes_map(
        version,
        seed,
        Dimension::Overworld,
        (0, 0),
        false,
        false,
        false,
        false,
    )
    .expect("plain map");
    let marked = compute_cubiomes_map(
        version,
        seed,
        Dimension::Overworld,
        (0, 0),
        false,
        true,
        false,
        false,
    )
    .expect("slime map");
    assert!(!plain.note.contains("green overlay"));
    assert!(
        marked
            .note
            .contains("green overlay marks fixed seed-independent Bedrock slime chunks")
    );
    assert!(plain.rgb != marked.rgb);
    let changed = plain
        .rgb
        .as_chunks::<3>()
        .0
        .iter()
        .zip(marked.rgb.as_chunks::<3>().0.iter())
        .filter(|(a, b)| a != b)
        .count();
    assert!(changed > 0);
}

#[test]
fn fly_collision_stops_before_solid_block() {
    let solid =
        |x: i32, y: i32, z: i32| Some((0..3).contains(&x) && y == 10 && (0..5).contains(&z));
    let mut pos = [-0.5, 10.5, 2.5];
    fly_move_axis_with(&mut pos, 0, 3.0, &solid);
    assert!(pos[0] < 0.0);
    assert!(pos[0] > -0.5);
}

#[test]
fn walk_gravity_lands_and_stops() {
    let mut pos = [2.5, 12.0, 2.5];
    let mut vel_y = -5.0;
    let mut on_ground = false;
    walk_move_axis_with(&mut pos, &mut vel_y, &mut on_ground, 1, -5.0, &solid_ground);
    assert!(on_ground);
    assert_eq!(vel_y, 0.0);
    assert!((pos[1] - 10.0).abs() < 0.11);
}

#[test]
fn walk_horizontal_movement_stops_at_wall() {
    let solid =
        |x: i32, y: i32, z: i32| Some(y < 10 || (x == 2 && (10..13).contains(&y) && z == 2));
    let mut pos = [1.5, 10.0, 2.5];
    let mut vel_y = 0.0;
    let mut on_ground = true;
    walk_move_axis_with(&mut pos, &mut vel_y, &mut on_ground, 0, 3.0, &solid);
    assert!(pos[0] < 2.0);
    assert!(pos[0] >= 1.0);
}

#[test]
fn walk_moves_on_open_floor() {
    let mut pos = [0.5, 10.0, 0.5];
    let mut vel_y = 0.0;
    let mut on_ground = true;
    walk_move_axis_with(&mut pos, &mut vel_y, &mut on_ground, 0, 1.5, &solid_ground);
    assert!((pos[0] - 2.0).abs() < 0.01);
}

fn sample_rows() -> Vec<StructureRow> {
    vec![
        StructureRow {
            dimension: Dimension::Overworld,
            kind: StructureKind::Village,
            x: 128,
            y: None,
            z: -64,
            distance: 143.108,
            status: "valid",
        },
        StructureRow {
            dimension: Dimension::Overworld,
            kind: StructureKind::Stronghold,
            x: 0,
            y: None,
            z: 0,
            distance: 0.0,
            status: "valid",
        },
    ]
}

#[test]
fn structure_csv_has_header_and_rows() {
    let csv = structure_rows_csv(&sample_rows());
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0], "kind,x,z,distance,status,dimension");
    assert!(lines[1].contains(",128,-64,143.1,valid,Overworld"));
    assert!(lines[2].contains(",0,0,0.0,valid,Overworld"));
}

#[test]
fn structure_json_round_trips() {
    let json = structure_rows_json(&sample_rows());
    let value: serde_json::Value = serde_json::from_str(&json).expect("valid json");
    let array = value.as_array().expect("array");
    assert_eq!(array.len(), 2);
    assert_eq!(array[0]["kind"], "Village");
    assert_eq!(array[0]["x"], 128);
    assert_eq!(array[0]["z"], -64);
    assert_eq!(array[1]["dimension"], "Overworld");
}

#[test]
fn csv_escape_quotes_special_values() {
    assert_eq!(csv_escape("plain"), "plain");
    assert_eq!(csv_escape("a,b"), "\"a,b\"");
    assert_eq!(csv_escape("a\"b"), "\"a\"\"b\"");
}

#[test]
fn ui_corner_radii_stay_at_most_four() {
    let large = egui::CornerRadius::same(RADIUS).nw;
    let small = egui::CornerRadius::same(RADIUS_SMALL).nw;
    assert!(large <= 4);
    assert!(small <= 4);
    assert!(small < large);
    let sources = [
        ("helpers.rs", include_str!("helpers.rs")),
        ("main.rs", include_str!("main.rs")),
        ("engine.rs", include_str!("engine.rs")),
        ("panels_world.rs", include_str!("panels_world.rs")),
        ("panels_display.rs", include_str!("panels_display.rs")),
        ("player.rs", include_str!("player.rs")),
        ("view.rs", include_str!("view.rs")),
    ];
    let mut progress_bars = 0;
    for (name, source) in sources {
        for line in source.lines() {
            let mut rest = line;
            while let Some(at) = rest.find("CornerRadius::same(") {
                rest = &rest[at + "CornerRadius::same(".len()..];
                let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
                if let Ok(value) = digits.parse::<u8>() {
                    assert!(
                        value <= 4,
                        "{name} uses a corner radius of {value} px: {line}"
                    );
                }
            }
            progress_bars += line.matches("ProgressBar::new").count();
        }
        if name != "helpers.rs" {
            assert!(
                !source.contains("ProgressBar::new"),
                "{name} must draw progress bars through the progress_bar helper"
            );
        }
    }
    assert_eq!(progress_bars, 1);
    let helpers = include_str!("helpers.rs");
    assert!(helpers.contains(".corner_radius(egui::CornerRadius::same(RADIUS_SMALL))"));
}

#[test]
fn ui_themes_are_distinct_and_readable() {
    fn channel(value: u8) -> f32 {
        let c = value as f32 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    fn luminance(color: egui::Color32) -> f32 {
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }
    fn contrast(a: egui::Color32, b: egui::Color32) -> f32 {
        let la = luminance(a);
        let lb = luminance(b);
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }
    let mut bgs = Vec::new();
    for theme in Theme::ALL {
        let p = palette(theme);
        assert!(contrast(p.text, p.bg) >= 7.0, "text on bg for {:?}", theme);
        assert!(
            contrast(p.text, p.panel) >= 7.0,
            "text on panel for {:?}",
            theme
        );
        assert!(
            contrast(p.text, p.card) >= 7.0,
            "text on card for {:?}",
            theme
        );
        assert!(
            contrast(p.muted, p.card) >= 4.0,
            "muted text on card for {:?}",
            theme
        );
        assert!(
            contrast(p.accent_text, p.accent) >= 4.5,
            "text on accent for {:?}",
            theme
        );
        assert!(
            contrast(p.accent, p.bg) >= 3.0,
            "accent on bg for {:?}",
            theme
        );
        bgs.push(p);
    }
    for i in 0..bgs.len() {
        for j in (i + 1)..bgs.len() {
            assert!(bgs[i].bg != bgs[j].bg);
            assert!(bgs[i].accent != bgs[j].accent);
        }
    }
}

#[test]
fn ui_settings_round_trip_and_sanitize() {
    let path = std::env::temp_dir().join(format!(
        "mcseedr-ui-settings-{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    ));
    let settings = UiSettings {
        theme: Theme::Nether,
        view_distance: 6,
        lod_enabled: false,
        fog_enabled: false,
        animations: false,
        chunk_animation: false,
        lighting_full: false,
        time_of_day: 0.5,
        time_cycle: true,
        weather: true,
        continuous: false,
        show_fps: false,
        show_player_marker: true,
        fov: 80.0,
        iso_enabled: true,
        visual_effects: false,
        visual_effects_bloom: false,
        shadows: false,
        ambient_occlusion: false,
        reflections: false,
        raymarch: true,
        ray_query: true,
        player_slim: true,
        player_turntable: true,
        player_idle: false,
        player_username: "Tester".to_string(),
        player_skin_path: "C:/skin.png".to_string(),
        player_yaw: 123.0,
        player_pitch: -12.0,
        player_distance: 5.5,
        player_target: [1.0, 2.0, 3.0],
        player_yaw_angle: 45.0,
        ..UiSettings::default()
    };
    settings.save(&path).expect("save settings");
    let loaded = UiSettings::load(&path);
    assert_eq!(loaded, settings);
    let mut wild = settings.clone();
    wild.view_distance = 99;
    wild.lod_range = 99_999;
    wild.fov = 900.0;
    wild.time_of_day = f32::NAN;
    wild.sanitize();
    assert_eq!(wild.view_distance, 8);
    assert_eq!(wild.lod_range, crate::stream::LOD_RANGE_MAX);
    assert_eq!(wild.fov, 100.0);
    assert_eq!(wild.time_of_day, 0.25);
    let _ = std::fs::remove_file(path);
}

#[test]
fn ui_settings_defaults_max_graphics() {
    let defaults = UiSettings::default();
    assert_eq!(defaults.view_distance, 8);
    assert!(defaults.lod_enabled);
    assert_eq!(defaults.lod_range, crate::stream::LOD_RANGE_DEFAULT);
    assert!(defaults.fog_enabled);
    assert!(defaults.animations);
    assert!(defaults.chunk_animation);
    assert!(defaults.lighting_full);
    assert!(defaults.weather);
    assert!(defaults.continuous);
    assert!(defaults.show_fps);
    assert_eq!(defaults.time_of_day, 0.25);
    assert!(!defaults.time_cycle);
    assert!(!defaults.show_player_marker);
    assert_eq!(defaults.fov, 62.0);
    assert!(!defaults.iso_enabled);
    assert!(!defaults.raymarch);
    assert!(defaults.ray_query);
    let mut high = UiSettings {
        view_distance: 2,
        ..UiSettings::default()
    };
    high.sanitize();
    assert_eq!(high.view_distance, 2);
}
