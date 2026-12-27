use super::*;

#[test]
fn another_window_hands_over_its_privacy_choices_and_nothing_else() {
    let other = UiSettings {
        discord: PresenceMode::ShowSeed,
        telemetry: true,
        telemetry_seeds: true,
        install_id: "0123".to_string(),
        update_on_launch: false,
        skipped_update: "0.2.0".to_string(),
        fov: 91.0,
        ..UiSettings::default()
    };
    let mut mine = UiSettings::default();
    mine.take_choices(&other);
    assert_eq!(mine.fov, UiSettings::default().fov);
    mine.fov = other.fov;
    assert_eq!(mine, other);
}

#[test]
fn a_3d_version_is_shown_with_the_name_of_its_files() {
    let name = |id| version_name(Edition::Java, id);
    assert_eq!(name("1.18"), "1.18.2");
    assert_eq!(name("1.20"), "1.20.6");
    assert_eq!(name("1.20.4"), "1.20.4");
    assert_eq!(name("1.16"), "1.16");
    assert_eq!(name("26.5-snapshot-1"), "26.5-snapshot-1");
    assert_eq!(game_name(Edition::Bedrock, "1.21"), "Bedrock 1.21");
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
    let server = mcseedr_export::server_jar_candidates("1.20");
    assert!(has(&server, "1.20", "server"));
    assert!(has(&server, "1.20.6", "server"));
    let client = client_jar_candidates("1.20");
    assert!(has(&client, "1.20", "client"));
    assert!(has(&client, "1.20.6", "client"));
    let single = mcseedr_export::server_jar_candidates("1.21.4");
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
    assert_eq!(compare_summary(&Ok(rows)), "2 found, nearest 45 blocks");
    assert_eq!(compare_summary(&Ok(Vec::new())), "None found");
    assert_eq!(compare_summary(&Err("no jar".to_string())), "no jar");
}

#[test]
fn version_list_includes_every_registered_entry() {
    let text = all_versions_text();
    let [java, bedrock] =
        [Edition::Java, Edition::Bedrock].map(|edition| for_edition(edition).count());
    let start = format!("{} entries: Java {java}", java + bedrock);
    assert!(text.starts_with(&start), "{text}");
    assert!(text.contains(&format!("Bedrock {bedrock}")), "{text}");
    for entry in for_edition(Edition::Java).chain(for_edition(Edition::Bedrock)) {
        assert!(text.contains(entry.id), "missing {}", entry.id);
    }
    assert_eq!(text.matches(',').count(), java + bedrock - 2);
}

#[test]
fn snapshots_are_grouped_by_the_release_they_lead_to() {
    let known = [
        "26.5-snapshot-2",
        "26.5-snapshot-1",
        "26.4.1-rc-1",
        "26.4-rc-1",
    ];
    let families = snapshot_families(&known, "26.4.1");
    let names: Vec<&str> = families.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["26.5", "26.4.1", "26.4"]);
    assert_eq!(families[0].1, known[..2]);
    let alone = snapshot_families(&[], "26.5-snapshot-2");
    assert_eq!(alone, [("26.5", vec!["26.5-snapshot-2"])]);
}

#[test]
fn a_snapshot_says_what_differs() {
    let pair = |what: &str, about: &str| (what.to_string(), about.to_string());
    let mut report = SnapshotReport {
        id: "26.5-snapshot-1".to_string(),
        rules: "26.4.1",
        changed: Vec::new(),
        new_blocks: Vec::new(),
        left_out: Vec::new(),
        broken: Vec::new(),
    };
    assert_eq!(snapshot_lines(&report).len(), 1);
    report.changed = vec!["Aquifer".to_string(), "Beardifier".to_string()];
    report.new_blocks = vec![pair("ruby_bricks", "bricks")];
    report.left_out = vec![pair("feature minecraft:gem", "unknown feature")];
    report.broken = vec![(Dimension::End, "unknown function".to_string())];
    let lines = snapshot_lines(&report);
    let [_, broken, changed, blocks, left_out] = &lines[..] else {
        panic!("{lines:?}");
    };
    assert_eq!(broken.1, "End: unknown function");
    assert!(changed.0.ends_with("26.4.1: 2"), "{changed:?}");
    assert_eq!(blocks.1, "ruby_bricks: bricks");
    assert_eq!(left_out.1, "feature minecraft:gem: unknown feature");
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
        ("chart.rs", include_str!("chart.rs")),
        ("export.rs", include_str!("export.rs")),
        ("gallery.rs", include_str!("gallery.rs")),
        ("places.rs", include_str!("places.rs")),
        ("player.rs", include_str!("player.rs")),
        ("presence.rs", include_str!("presence.rs")),
        ("search.rs", include_str!("search.rs")),
        ("settings.rs", include_str!("settings.rs")),
        ("shell.rs", include_str!("shell.rs")),
        ("studio.rs", include_str!("studio.rs")),
        ("telemetry.rs", include_str!("telemetry.rs")),
        ("view.rs", include_str!("view.rs")),
        ("widgets.rs", include_str!("widgets.rs")),
        ("world.rs", include_str!("world.rs")),
    ];
    for (name, source) in sources {
        for part in source.split("CornerRadius::same(").skip(1) {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            let value: u8 = digits.parse().unwrap_or(0);
            assert!(value <= 4, "{name} uses a corner radius of {value} px");
        }
        assert!(
            !source.contains("ProgressBar::new"),
            "{name} must draw progress bars through the progress_bar helper"
        );
    }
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
        let surfaces = [p.bg, p.panel, p.card, p.tab];
        let states = [p.exact, p.compatible, p.approx, p.unsupported];
        let mut pairs = vec![
            (p.accent_text, p.accent, 4.5),
            (p.accent, p.accent_dim, 4.5),
            (p.text, p.hover, 4.5),
            (p.text, p.selection, 4.5),
        ];
        for surface in surfaces {
            pairs.push((p.text, surface, 7.0));
            for ink in [p.muted, p.accent, p.warn, p.error]
                .into_iter()
                .chain(states)
            {
                pairs.push((ink, surface, 4.5));
            }
        }
        for (ink, surface, least) in pairs {
            let found = contrast(ink, surface);
            assert!(
                found >= least,
                "{theme:?}: {ink:?} on {surface:?} is {found}"
            );
        }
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
        particles: false,
        chunk_animation: false,
        smooth_lighting: false,
        time_of_day: 0.5,
        time_cycle: true,
        weather: true,
        continuous: false,
        show_fps: false,
        show_player_marker: true,
        fov: 80.0,
        camera_mode: CameraMode::Map,
        visual_effects: false,
        visual_effects_bloom: false,
        shadows: false,
        ambient_occlusion: false,
        light_shafts: false,
        reflections: false,
        player_slim: true,
        turntable: false,
        player_idle: false,
        player_username: "Tester".to_string(),
        player_skin_path: "C:/skin.png".to_string(),
        update_on_launch: false,
        skipped_update: "0.2.0".to_string(),
        telemetry: true,
        install_id: "0123".to_string(),
        discord: PresenceMode::ShowSeed,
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
    wild.best_times.insert("26.3/1".to_string(), f64::NAN);
    wild.best_times.insert("26.3/2".to_string(), 95.0);
    wild.sanitize();
    assert_eq!(wild.best_times.len(), 1);
    assert_eq!(wild.view_distance, VIEW_DISTANCE_MAX);
    assert_eq!(wild.lod_range, crate::stream::LOD_RANGE_MAX);
    assert_eq!(wild.fov, 100.0);
    assert_eq!(wild.time_of_day, 0.25);
    std::fs::write(
        &path,
        r#"{"theme":"Nether","view_distance":8,"lod_range":2048,"lighting_full":true}"#,
    )
    .expect("write old settings");
    let upgraded = UiSettings::load(&path);
    assert_eq!(upgraded.theme, Theme::Nether);
    assert_eq!(upgraded.lod_range, crate::stream::LOD_RANGE_DEFAULT);
    let older = UiSettings {
        revision: 1,
        ..settings
    };
    older.save(&path).expect("save older settings");
    let upgraded = UiSettings::load(&path);
    assert_eq!(upgraded.view_distance, UiSettings::default().view_distance);
    let mut same_choices = upgraded.clone();
    same_choices.take_choices(&older);
    assert_eq!(upgraded, same_choices);
    let _ = std::fs::remove_file(path);
}

#[test]
fn ui_settings_defaults_max_graphics() {
    let defaults = UiSettings::default();
    assert_eq!(defaults.view_distance, 12);
    assert!(defaults.lod_enabled);
    assert_eq!(defaults.lod_range, crate::stream::LOD_RANGE_DEFAULT);
    assert!(defaults.fog_enabled);
    assert!(defaults.animations);
    assert!(defaults.particles);
    assert!(defaults.chunk_animation);
    assert!(defaults.smooth_lighting);
    assert!(defaults.light_shafts);
    assert!(!defaults.weather);
    assert!(defaults.continuous);
    assert!(!defaults.show_fps);
    assert!(defaults.minimap);
    assert!(defaults.markers);
    assert!(defaults.update_on_launch);
    assert_eq!(defaults.time_of_day, 0.25);
    assert!(!defaults.time_cycle);
    assert!(!defaults.show_player_marker);
    assert_eq!(defaults.fov, 70.0);
    assert_eq!(defaults.camera_mode, CameraMode::Orbit);
    let mut high = UiSettings {
        view_distance: 2,
        ..UiSettings::default()
    };
    high.sanitize();
    assert_eq!(high.view_distance, 2);
}

#[test]
fn a_dismissed_problem_stays_away() {
    let mut trouble = Trouble::default();
    for text in ["the game file is damaged", "no space left"] {
        trouble.report(text);
        assert_eq!(trouble.shown.as_deref(), Some(text));
        trouble.dismiss();
        trouble.report(text);
        assert_eq!(trouble.shown, None);
    }
}

#[test]
fn crashes_are_written_down_and_the_log_stays_small() {
    let folder = std::env::temp_dir().join(format!("mcseedr-crash-{}", std::process::id()));
    let log = folder.join("crash.log");
    log_crash(&log, "main", "first trouble").unwrap();
    log_crash(&log, "worker", "second trouble").unwrap();
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains("main: first trouble") && text.contains("worker: second trouble"));
    std::fs::write(&log, vec![b'x'; CRASH_LOG_LIMIT as usize + 1]).unwrap();
    log_crash(&log, "main", "after the limit").unwrap();
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains("after the limit") && text.len() < 200);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn crowded_markers_of_a_save_make_room_for_each_other() {
    let mark = |look: Look, x: f64, y: f64| Mark {
        look,
        name: String::new(),
        x,
        y: Some(y),
        z: 0.5,
        found: false,
        guess: false,
    };
    let sign = Look::Spot(SpotKind::Label);
    let build = Look::Spot(SpotKind::Build);
    let marks = || {
        let signs = (0..40).map(|at| mark(sign, f64::from(at) * 0.5, 64.5));
        let more = [mark(sign, 3.0, 90.5), mark(build, 3.0, 64.5)];
        let places = (0..3).map(|_| mark(Look::Place, 3.0, 64.5));
        signs.chain(more).chain(places).collect::<Vec<Mark>>()
    };
    let count = |marks: &[Mark], look: Look| marks.iter().filter(|mark| mark.look == look).count();
    let shown = thin(marks(), false, |_| 8.0);
    assert_eq!(
        [sign, build, Look::Place].map(|look| count(&shown, look)),
        [3, 1, 3]
    );
    let shown = thin(marks(), true, |_| 8.0);
    assert_eq!(
        [sign, build, Look::Place].map(|look| count(&shown, look)),
        [2, 1, 3]
    );
    assert_eq!(count(&thin(marks(), false, |_| 0.1), sign), 20);
}
