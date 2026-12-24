//! Build-299 provider selection and generation through worldgen-cli.

use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_path(name: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "worldgen-cli-{name}-{}-{nonce}.json",
        std::process::id()
    ))
}

#[test]
fn default_provider_generates_a_chunk_from_the_build299_fixture() {
    let root = repo_root();
    let assets = root.join("Assets/extracted");
    if !assets.is_dir() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let out = temp_path("asset");
    let output = Command::new(env!("CARGO_BIN_EXE_worldgen-cli"))
        .args(["generate", "--assets-pack"])
        .arg(root.join("testdata/WorldGen"))
        .arg("--assets-root")
        .arg(&assets)
        .args(["--seed", "0", "--chunk", "0,0", "--out"])
        .arg(&out)
        .output()
        .expect("run worldgen-cli generate");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let document: Value =
        serde_json::from_str(&std::fs::read_to_string(&out).expect("read output"))
            .expect("parse output");
    let chunks = document["chunks"].as_array().expect("chunks");
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0]["x"], 0);
    assert_eq!(chunks[0]["z"], 0);
    assert_eq!(
        chunks[0]["columns"].as_array().expect("columns").len(),
        1024
    );
    let _ = std::fs::remove_file(out);
}

#[test]
fn flat_provider_generates_without_a_world_folder() {
    let out = temp_path("flat");
    let output = Command::new(env!("CARGO_BIN_EXE_worldgen-cli"))
        .args([
            "generate",
            "--provider",
            "flat",
            "--seed",
            "0",
            "--chunk",
            "0,0",
            "--out",
        ])
        .arg(&out)
        .output()
        .expect("run worldgen-cli generate");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let document: Value =
        serde_json::from_str(&std::fs::read_to_string(&out).expect("read output"))
            .expect("parse output");
    let chunks = document["chunks"].as_array().expect("chunks");
    assert_eq!(chunks.len(), 1);
    assert_eq!(
        chunks[0]["columns"].as_array().expect("columns").len(),
        1024
    );
    let _ = std::fs::remove_file(out);
}
