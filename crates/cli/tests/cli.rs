use serde_json::Value;
use std::process::{Command, Output};

const BIOME_VECTORS: &str = include_str!("../../../tests/fixtures/biome_vectors.json");
const STRUCTURE_VECTORS: &str = include_str!("../../../tests/fixtures/structure_vectors.json");

fn run(args: &[String]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mcseedr"))
        .args(args)
        .output()
        .expect("run mcseedr")
}

fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

fn run_ok(values: &[&str]) -> String {
    let output = run(&args(values));
    assert!(
        output.status.success(),
        "command failed: {}\n{}",
        values.join(" "),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("stdout is utf8")
}

#[test]
fn version_registry_keeps_26_3_claims_honest() {
    let output = run(&args(&["versions", "--edition", "java", "--json"]));
    assert!(output.status.success());
    let list: Value = serde_json::from_slice(&output.stdout).unwrap();
    let entries = list.as_array().unwrap();
    assert_eq!(entries.len(), 44);
    let entry = entries.iter().find(|entry| entry["id"] == "26.3").unwrap();
    assert_eq!(entry["backend"], "chunker-worldgen");
    assert_eq!(entry["capabilities"]["biomes"]["id"], "exact");
    assert_eq!(entry["capabilities"]["terrain"]["id"], "compatible");
    assert_eq!(entry["capabilities"]["structures"]["id"], "compatible");
    assert_eq!(
        entry["capabilities"]["structure_viability"]["id"],
        "compatible"
    );
    assert_eq!(entry["capabilities"]["features"]["id"], "compatible");
    assert_eq!(entry["capabilities"]["block_rendering"]["id"], "compatible");

    let output = run(&args(&["versions", "--edition", "bedrock", "--json"]));
    assert!(output.status.success());
    let bedrock: Value = serde_json::from_slice(&output.stdout).unwrap();
    let bedrock = bedrock.as_array().unwrap();
    assert_eq!(bedrock.len(), 6);
    for entry in bedrock {
        let id = entry["id"].as_str().unwrap();
        if id == "1.16" || id == "1.17" {
            assert_eq!(entry["capabilities"]["biomes"]["id"], "unsupported");
        } else {
            assert_eq!(entry["backend"], "cubiomes-biomes");
            assert_eq!(entry["capabilities"]["biomes"]["id"], "compatible");
            assert_eq!(entry["capabilities"]["overworld"]["id"], "compatible");
            assert_eq!(entry["capabilities"]["terrain"]["id"], "unsupported");
            assert_eq!(entry["capabilities"]["structures"]["id"], "unsupported");
        }
    }
}

#[test]
fn biome_fixtures_match_cli_json() {
    let root: Value = serde_json::from_str(BIOME_VECTORS).unwrap();
    for vector in root["vectors"].as_array().unwrap() {
        let version = vector["version"].as_str().unwrap();
        let seed = vector["seed"].as_str().unwrap();
        let dimension = vector["dimension"].as_str().unwrap();
        let x = vector["x"].as_i64().unwrap();
        let y = vector["y"].as_i64().unwrap();
        let z = vector["z"].as_i64().unwrap();
        let scale = vector["scale"].as_i64().unwrap();
        let command = vec![
            "biome".to_string(),
            "--version".to_string(),
            version.to_string(),
            "--seed".to_string(),
            seed.to_string(),
            "--dimension".to_string(),
            dimension.to_string(),
            "--y".to_string(),
            y.to_string(),
            "--scale".to_string(),
            scale.to_string(),
            x.to_string(),
            z.to_string(),
            "--json".to_string(),
        ];
        let output = run(&command);
        assert!(
            output.status.success(),
            "biome command failed: {}\n{}",
            command.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["biome"], vector["biome"]);
        assert_eq!(value["biome_id"], vector["biome_id"]);
        assert_eq!(value["color"], vector["color"]);
    }
}

#[test]
fn versions_with_3d_worlds_have_no_shaded_or_large_biome_maps() {
    for option in ["--relief", "--large-biomes"] {
        let command = ["biomes", "--version", "26.3", "--seed", "1", option];
        let output = run(&command.map(String::from));
        assert!(!output.status.success());
        let text = String::from_utf8_lossy(&output.stderr).to_string();
        assert!(
            text.contains("only for versions without 3D worlds"),
            "{text}"
        );
    }
}

#[test]
fn biome_maps_start_at_the_block_they_are_asked_for() {
    let biome_at = |command: &[&str], place: [&str; 3]| {
        let [dimension, x, z] = place;
        let common = ["--version", "1.17.1", "--seed", "dasboot", "--json"];
        let mut words = vec![command[0], "--dimension", dimension];
        words.extend(common);
        words.extend(&command[1..]);
        match command[0] {
            "biome" => words.extend(["--", x, z]),
            _ => words.extend(["--width", "1", "--height", "1", "--x", x, "--z", z]),
        }
        serde_json::from_str::<Value>(&run_ok(&words)).unwrap()
    };
    let mut seen = std::collections::BTreeSet::new();
    for [x, z] in [
        ["-1024", "-1024"],
        ["-256", "512"],
        ["768", "-512"],
        ["2048", "1024"],
    ] {
        let place = ["nether", x, z];
        let single = biome_at(&["biome", "--scale", "4"], place);
        seen.insert(single["biome"].to_string());
        for scale in ["4", "16", "64", "256"] {
            let map = biome_at(&["biomes", "--scale", scale], place);
            assert_eq!(
                map["biomes"][0]["biome"], single["biome"],
                "{x} {z} 1:{scale}"
            );
        }
        let place = ["overworld", x, z];
        let single = biome_at(&["biome", "--scale", "4"], place);
        seen.insert(single["biome"].to_string());
        let map = biome_at(&["biomes", "--scale", "4"], place);
        assert_eq!(map["biomes"][0]["biome"], single["biome"], "{x} {z}");
    }
    assert!(seen.len() > 3, "{seen:?}");
}

#[test]
fn bedrock_modern_biome_matches_java_profile() {
    let bedrock: Value = serde_json::from_str(&run_ok(&[
        "biome",
        "--edition",
        "bedrock",
        "--version",
        "1.18",
        "--seed",
        "dasboot",
        "--json",
        "0",
        "0",
    ]))
    .unwrap();
    let java: Value = serde_json::from_str(&run_ok(&[
        "biome",
        "--version",
        "1.19.2",
        "--seed",
        "dasboot",
        "--json",
        "0",
        "0",
    ]))
    .unwrap();
    assert_eq!(bedrock["edition"], "bedrock");
    assert_eq!(bedrock["seed"], java["seed"]);
    assert_eq!(bedrock["biome"], java["biome"]);
    assert_eq!(bedrock["biome_id"], java["biome_id"]);
    let output = run(&args(&[
        "biome",
        "--edition",
        "bedrock",
        "--version",
        "1.18",
        "--seed",
        "dasboot",
        "--dimension",
        "nether",
        "0",
        "0",
    ]));
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Nether is Unsupported for Bedrock 1.18"));
}

#[test]
fn structure_fixtures_match_cli_json() {
    let root: Value = serde_json::from_str(STRUCTURE_VECTORS).unwrap();
    for vector in root["vectors"].as_array().unwrap() {
        let version = vector["version"].as_str().unwrap();
        let seed = vector["seed"].as_str().unwrap();
        let kind = vector["kind"].as_str().unwrap();
        let radius = vector["radius"].as_f64().unwrap();
        let limit = vector["limit"].as_u64().unwrap();
        let command = vec![
            "structures".to_string(),
            "--version".to_string(),
            version.to_string(),
            "--seed".to_string(),
            seed.to_string(),
            "--kind".to_string(),
            kind.to_string(),
            "--radius".to_string(),
            radius.to_string(),
            "--limit".to_string(),
            limit.to_string(),
            "--json".to_string(),
        ];
        let output = run(&command);
        assert!(
            output.status.success(),
            "structures command failed: {}\n{}",
            command.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        let results = value["results"].as_array().unwrap();
        let expected = vector["results"].as_array().unwrap();
        assert_eq!(results.len(), expected.len());
        for (row, expected_position) in results.iter().zip(expected) {
            assert_eq!(row["x"], expected_position[0]);
            assert_eq!(row["z"], expected_position[1]);
        }
        if let Some(estimate) = vector.get("first_estimate") {
            assert_eq!(value["first_estimate"]["x"], estimate[0]);
            assert_eq!(value["first_estimate"]["z"], estimate[1]);
        }
    }
}

#[test]
fn seed_overflow_is_rejected_with_a_signed_suggestion() {
    let output = run(&args(&["seed", "--edition", "java", "9223372036854775808"]));
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("outside the signed 64-bit range"));
    assert!(stderr.contains("-9223372036854775808"));
    let stdout = run_ok(&["seed", "--edition", "java", "3055141959546"]);
    assert!(stdout.contains("3055141959546"));
}

#[test]
fn export_rejects_unknown_version_and_bad_position() {
    let output = run(&args(&[
        "-seed",
        "dasboot",
        "-ver",
        "not-a-version",
        "-chunksize",
        "4",
        "-no-download",
    ]));
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("unknown Java version"),
        "unexpected stderr: {stderr}"
    );
    let output = run(&args(&[
        "-seed",
        "dasboot",
        "-pos",
        "nope",
        "-chunksize",
        "4",
        "-no-download",
    ]));
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("position must be x,z"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn export_all_exports_cubiomes_maps_without_downloading() {
    let dir = std::env::temp_dir().join(format!("mcseedr-export-all-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let jars = dir.join("jars");
    let out = dir.join("out");
    std::fs::create_dir_all(&dir).unwrap();
    let out_text = out.to_string_lossy().to_string();
    let jars_text = jars.to_string_lossy().to_string();
    let output = run(&args(&[
        "-seed",
        "dasboot",
        "-ver",
        "all",
        "-chunksize",
        "4",
        "-pos",
        "0,0",
        "-out",
        &out_text,
        "-jars-dir",
        &jars_text,
        "-no-download",
    ]));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Export summary: 22 exported, 0 skipped, 22 failed"),
        "stdout: {stdout}"
    );
    assert!(out.join("mcseedr-dasboot-b1.7.png").is_file());
    assert!(!out.join("mcseedr-dasboot-1.19.png").exists());
    assert!(!out.join("mcseedr-dasboot-1.19.3.png").exists());
    assert!(!out.join("mcseedr-dasboot-1.21.4.png").exists());
    assert!(!out.join("mcseedr-dasboot-1.21.11.png").exists());
    assert!(!out.join("mcseedr-dasboot-26.1.png").exists());
    assert!(!out.join("mcseedr-dasboot-26.2.png").exists());
    assert!(!out.join("mcseedr-dasboot-26.4.png").exists());
    assert!(!out.join("mcseedr-dasboot-26.4.1.png").exists());
    assert!(!out.join("mcseedr-dasboot-26.3.png").exists());
    assert!(stdout.contains("failed 1.18: the official 1.18 server jar"));
    assert!(stdout.contains("failed 1.19: the official 1.19 server jar"));
    assert!(stdout.contains("failed 1.19.3: the official 1.19.3 server jar"));
    assert!(stdout.contains("failed 1.21.4: the official 1.21.4 server jar"));
    assert!(stdout.contains("failed 1.21.11: the official 1.21.11 server jar"));
    assert!(stdout.contains("failed 26.1: the official 26.1 server jar"));
    assert!(stdout.contains("failed 26.2: the official 26.2 server jar"));
    assert!(stdout.contains("failed 26.3: the official 26.3 server jar"));
    assert!(stdout.contains("failed 26.4: the official 26.4 server jar"));
    assert!(stdout.contains("failed 26.4.1: the official 26.4.1 server jar"));
    assert!(!jars.join("1.21.4").join("server-1.21.4.jar").exists());
    assert!(!jars.join("1.21.11").join("server-1.21.11.jar").exists());
    assert!(!jars.join("26.1").join("server-26.1.jar").exists());
    assert!(!jars.join("26.2").join("server-26.2.jar").exists());
    assert!(!jars.join("26.3").join("server-26.3.jar").exists());
    assert!(!jars.join("26.4").join("server-26.4.jar").exists());
    assert!(!jars.join("26.4.1").join("server-26.4.1.jar").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn terrain_without_data_does_not_download() {
    let dir = std::env::temp_dir().join(format!("mcseedr-no-download-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cache = dir.to_string_lossy().to_string();
    let command = vec![
        "terrain".to_string(),
        "--version".to_string(),
        "26.3".to_string(),
        "--seed".to_string(),
        "12345".to_string(),
        "--cache-dir".to_string(),
        cache,
    ];
    let output = Command::new(env!("CARGO_BIN_EXE_mcseedr"))
        .args(&command)
        .env("MCSEEDR_JARS_DIR", &dir)
        .env("MCSEEDR_CACHE_DIR", &dir)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("server jar"), "unexpected stderr: {stderr}");
    assert!(!dir.join("26.3").join("server-26.3.jar").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_snapshot_without_its_files_says_so() {
    let dir = std::env::temp_dir().join(format!("mcseedr-snapshot-{}", std::process::id()));
    let ask = |values: &[&str]| {
        let mut program = Command::new(env!("CARGO_BIN_EXE_mcseedr"));
        program.args(values).env("MCSEEDR_JARS_DIR", &dir);
        let output = program.env("MCSEEDR_CACHE_DIR", &dir).output().unwrap();
        assert!(!output.status.success());
        String::from_utf8_lossy(&output.stderr).to_string()
    };
    let missing = ask(&["snapshots", "26.5-snapshot-1"]);
    assert!(missing.contains("--allow-download"), "{missing}");
    let release = ask(&["snapshots", "26.4"]);
    assert!(release.contains("not a snapshot"), "{release}");
    let old = ask(&["terrain", "--version", "25w14a", "--seed", "1"]);
    assert!(old.contains("unknown Java version 25w14a"), "{old}");
    assert!(!dir.exists());
}

#[test]
fn bedrock_slime_chunks_use_fixed_seed_independent_pattern() {
    let first: Value = serde_json::from_str(&run_ok(&[
        "slime",
        "--edition",
        "bedrock",
        "--seed",
        "dasboot",
        "--radius",
        "4",
        "--json",
    ]))
    .unwrap();
    let second: Value = serde_json::from_str(&run_ok(&[
        "slime",
        "--edition",
        "bedrock",
        "--seed",
        "12345",
        "--radius",
        "4",
        "--json",
    ]))
    .unwrap();
    assert_eq!(first["count"], 10);
    assert_eq!(first["count"], second["count"]);
    assert_eq!(first["results"], second["results"]);
    assert_eq!(first["edition"], "bedrock");
    assert_eq!(first["seed_dependent"], false);
    let coords: Vec<(i64, i64)> = first["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["chunk_x"].as_i64().unwrap(),
                row["chunk_z"].as_i64().unwrap(),
            )
        })
        .collect();
    for expected in [
        (-4, -1),
        (-4, 2),
        (-3, -2),
        (-3, -1),
        (-1, 0),
        (0, -2),
        (0, 4),
        (1, -2),
        (3, 0),
        (3, 1),
    ] {
        assert!(coords.contains(&expected), "missing {expected:?}");
    }
}

#[test]
fn saved_export_writes_png_and_manifest_for_saved_seeds() {
    let dir = std::env::temp_dir().join(format!("mcseedr-saved-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let saved = dir.join("saved-seeds.json");
    let out = dir.join("out");
    let data = serde_json::json!({
        "version": 1,
        "seeds": [
            {
                "name": "Autoplay favourite",
                "seed": "dasboot",
                "edition": "java",
                "version": "1.19.2",
                "dimension": "overworld",
                "position": [12.5, 70.0, -8.5]
            },
            {
                "name": "Bedrock test",
                "seed": "dasboot",
                "edition": "bedrock",
                "version": "1.21",
                "dimension": "overworld",
                "position": null
            }
        ]
    });
    std::fs::write(&saved, serde_json::to_string_pretty(&data).unwrap()).unwrap();
    let output = run_ok(&[
        "saved-export",
        "--file",
        saved.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--chunksize",
        "2",
        "--json",
    ]);
    let summary: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(summary["exported"], 1);
    assert_eq!(summary["skipped"], 1);
    assert_eq!(summary["failed"], 0);
    assert!(out.join("01-autoplay-favourite.png").exists());
    let manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("batch-manifest.json")).unwrap())
            .unwrap();
    let entries = manifest["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["status"], "exported");
    assert_eq!(entries[0]["structure_status"], "ok");
    assert!(entries[0]["structures"].is_u64());
    let structure_file = entries[0]["structure_file"].as_str().unwrap();
    assert!(std::path::Path::new(structure_file).exists());
    assert_eq!(
        entries[1]["status"],
        "skipped: PNG export needs a Java version"
    );
    assert_eq!(
        entries[1]["structure_status"],
        "skipped: structure list needs a Java version"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn java_structure_lists_and_search_go_match_when_jars_are_cached() {
    use mcseedr_core::{default_cache_dir, jar_version_ids};
    let cache = default_cache_dir();
    struct Case {
        version: &'static str,
        verify_kind: &'static str,
        radius: f64,
        must_have: &'static [&'static str],
        must_not: &'static [&'static str],
    }
    let cases = [
        Case {
            version: "1.18",
            verify_kind: "village",
            radius: 2048.0,
            must_have: &["village", "mineshaft", "world_spawn"],
            must_not: &[
                "ancient_city",
                "trail_ruins",
                "trial_chambers",
                "abandoned_camp",
                "geode",
                "dungeon",
                "ravine",
                "blue_ice_iceberg",
            ],
        },
        Case {
            version: "1.20.4",
            verify_kind: "trail_ruins",
            radius: 4096.0,
            must_have: &["ancient_city", "trail_ruins", "mineshaft", "world_spawn"],
            must_not: &["trial_chambers", "abandoned_camp", "geode", "dungeon"],
        },
        Case {
            version: "1.21.4",
            verify_kind: "trial_chambers",
            radius: 4096.0,
            must_have: &[
                "ancient_city",
                "trail_ruins",
                "trial_chambers",
                "world_spawn",
            ],
            must_not: &["abandoned_camp", "geode", "ravine", "blue_ice_iceberg"],
        },
        Case {
            version: "26.3",
            verify_kind: "abandoned_camp",
            radius: 2048.0,
            must_have: &[
                "ancient_city",
                "trail_ruins",
                "trial_chambers",
                "abandoned_camp",
                "world_spawn",
            ],
            must_not: &["geode", "dungeon", "ravine", "blue_ice_iceberg"],
        },
    ];
    for case in cases {
        let version = case.version;
        let verify_kind = case.verify_kind;
        let radius = case.radius;
        let must_have = case.must_have;
        let must_not = case.must_not;
        let has_jar = jar_version_ids(version)
            .iter()
            .any(|id| cache.join(id).join(format!("server-{id}.jar")).is_file());
        if !has_jar {
            eprintln!("skipping real structure check for Java {version}: jar not cached");
            continue;
        }
        let output = run_ok(&[
            "structures",
            "--version",
            version,
            "--seed",
            "dasboot",
            "--list",
            "--json",
        ]);
        let list: Value = serde_json::from_str(&output).unwrap();
        let ids: Vec<&str> = list["structures"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        for expected in must_have {
            assert!(
                ids.contains(expected),
                "{version} list missing {expected}: {ids:?}"
            );
        }
        for absent in must_not {
            assert!(
                !ids.contains(absent),
                "{version} list has absent {absent}: {ids:?}"
            );
        }
        let notes: Vec<&str> = list["not_structures"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        for non in ["geode", "dungeon", "ravine", "blue_ice_iceberg"] {
            assert!(
                notes.contains(&non),
                "{version} missing non-structure note {non}"
            );
        }
        let rejected = run(&args(&[
            "structures",
            "--version",
            version,
            "--seed",
            "dasboot",
            "--kind",
            "geode",
            "--limit",
            "1",
            "--json",
        ]));
        assert!(!rejected.status.success());
        let stderr = String::from_utf8_lossy(&rejected.stderr).to_ascii_lowercase();
        assert!(
            stderr.contains("not a structure"),
            "{version} geode error: {stderr}"
        );
        let output = run_ok(&[
            "structures",
            "--version",
            version,
            "--seed",
            "dasboot",
            "--kind",
            verify_kind,
            "--radius",
            &radius.to_string(),
            "--limit",
            "1",
            "--verify",
            "--json",
        ]);
        let value: Value = serde_json::from_str(&output).unwrap();
        let results = value["results"].as_array().unwrap();
        assert_eq!(results.len(), 1, "{version} {verify_kind} results: {value}");
        let verification = &value["verification"];
        assert_eq!(
            verification["confirmed"], true,
            "{version} {verify_kind} verification: {verification}"
        );
        assert!(
            verification["chunks_scanned"].as_u64().unwrap_or(0) >= 1,
            "{version} {verify_kind} chunks"
        );
        assert!(
            !verification["matched_blocks"]
                .as_array()
                .unwrap()
                .is_empty(),
            "{version} {verify_kind} matched blocks"
        );
        assert!(results[0]["x"].is_i64());
        assert!(results[0]["z"].is_i64());
    }
}

#[test]
fn seed_search_parallel_matches_single_thread() {
    let base = [
        "search",
        "--version",
        "1.19.2",
        "--start",
        "1442317192",
        "--count",
        "32",
        "--kind",
        "village",
        "--radius",
        "1024",
        "--json",
    ];
    let mut single_args = base.to_vec();
    single_args.extend(["--threads", "1"]);
    let single: Value = serde_json::from_str(&run_ok(&single_args)).unwrap();
    let mut parallel_args = base.to_vec();
    parallel_args.extend(["--threads", "8"]);
    let parallel: Value = serde_json::from_str(&run_ok(&parallel_args)).unwrap();
    let single_results = single["results"].as_array().unwrap();
    assert!(!single_results.is_empty());
    assert_eq!(single["searched"], 32);
    assert_eq!(parallel["searched"], 32);
    assert_eq!(parallel["ordered"], true);
    assert_eq!(parallel["results"], single["results"]);
    let mut unordered_args = base.to_vec();
    unordered_args.extend(["--threads", "8", "--unordered"]);
    let unordered: Value = serde_json::from_str(&run_ok(&unordered_args)).unwrap();
    assert_eq!(unordered["ordered"], false);
    let key = |row: &Value| {
        (
            row["seed"].as_i64().unwrap(),
            row["x"].as_i64().unwrap(),
            row["z"].as_i64().unwrap(),
        )
    };
    let mut expected: Vec<Value> = single_results.clone();
    expected.sort_by_key(key);
    let mut actual: Vec<Value> = unordered["results"].as_array().unwrap().clone();
    actual.sort_by_key(key);
    assert_eq!(actual, expected);
}
