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
    assert_eq!(entries.len(), 36);
    let entry = entries.iter().find(|entry| entry["id"] == "26.3").unwrap();
    assert_eq!(entry["backend"], "chunker-worldgen");
    assert_eq!(entry["capabilities"]["biomes"]["id"], "exact");
    assert_eq!(entry["capabilities"]["terrain"]["id"], "compatible");
    assert_eq!(entry["capabilities"]["structures"]["id"], "unsupported");
    assert_eq!(entry["capabilities"]["features"]["id"], "unsupported");
    assert_eq!(
        entry["capabilities"]["block_rendering"]["id"],
        "unsupported"
    );

    let output = run(&args(&["versions", "--edition", "bedrock", "--json"]));
    assert!(output.status.success());
    let bedrock: Value = serde_json::from_slice(&output.stdout).unwrap();
    let bedrock = bedrock.as_array().unwrap();
    assert_eq!(bedrock.len(), 6);
    assert!(
        bedrock
            .iter()
            .all(|entry| entry["capabilities"]["biomes"]["id"] == "unsupported")
    );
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
    let output = run(&command);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("server jar"), "unexpected stderr: {stderr}");
    assert!(!dir.join("26.3").join("server-26.3.jar").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
