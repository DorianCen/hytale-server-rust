use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn cli_validates_the_hytale_assets_provider() {
    if matches!(
        std::env::var("HYTALE_TEST_ASSETS").as_deref(),
        Ok("0" | "false" | "off")
    ) {
        eprintln!("HYTALE_TEST_ASSETS disables the asset-backed CLI test");
        return;
    }
    let pack = repo_root().join("Assets/extracted");
    if !pack.is_dir() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let output = Command::new(env!("CARGO_BIN_EXE_worldgen-cli"))
        .args(["validate", "--provider", "hytale-assets", "--assets-pack"])
        .arg(&pack)
        .output()
        .expect("run worldgen-cli validate");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "stdout: {stdout}\nstderr: {stderr}"
    );
    assert!(stdout.contains("6207 assets loaded"), "{stdout}");
    assert!(
        stdout.contains("28 zones, 270 biomes, 290 layers"),
        "{stdout}"
    );

    let rejected = Command::new(env!("CARGO_BIN_EXE_worldgen-cli"))
        .args([
            "validate",
            "--world-gen",
            r#"{"Type":"HytaleAssets","Path":"/tmp/retired"}"#,
        ])
        .output()
        .expect("run worldgen-cli validate with rejected provider");
    assert!(!rejected.status.success());
    let stderr = String::from_utf8_lossy(&rejected.stderr);
    assert!(
        stderr.contains("HytaleAssets provider key 'Path' is no longer supported"),
        "{stderr}"
    );
}
