//! World-config CLI gate: load the Java fixture, write it into a save
//! directory, and create deterministic v5 defaults for a new world.

use std::path::PathBuf;

use hytale_server::{run_world_config_tool, WorldConfigToolOptions};
use hytale_world::world_config::{Box3, ChunkStorageType, Vector3d, WorldConfig};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(name: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "hytale-server-config-{}-{nonce}-{name}",
        std::process::id()
    ))
}

#[test]
fn loads_the_java_fixture_and_writes_a_save_config() {
    let save_dir = temp_dir("fixture");
    let input = repo_root().join("testdata/golden/server/world-config/config.json");
    let report = run_world_config_tool(&WorldConfigToolOptions {
        input: Some(input),
        save_dir: save_dir.clone(),
        seed: 0,
        display_name: None,
        uuid: None,
    })
    .expect("copy the Java config");

    assert!(report.loaded_existing);
    assert_eq!(report.version, 5);
    assert_eq!(report.uuid, "12345678-1234-5678-9abc-def012345678");
    assert_eq!(report.seed, 1_234_567_890_123);
    let written = WorldConfig::load(report.path).expect("reload");
    assert_eq!(written.version, 5);
    assert_eq!(written.display_name.as_deref(), Some("Rust Golden World"));
    assert_eq!(written.world_gen.type_id(), Some("Void"));
    assert_eq!(written.world_gen_provider().unwrap().type_id(), "Void");
    assert!(!written.is_seasonal_model_attachments_enabled);
    assert_eq!(
        written.chunk_config.pregenerate_region,
        Some(Box3 {
            min: Vector3d::new(-512.0, 0.0, -512.0),
            max: Vector3d::new(512.0, 319.0, 512.0),
        })
    );
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn migrates_the_v4_fixture_through_the_cli() {
    let save_dir = temp_dir("v4-migration");
    let input = repo_root().join("testdata/golden/server/world-config/config-v4.json");
    let report = run_world_config_tool(&WorldConfigToolOptions {
        input: Some(input),
        save_dir: save_dir.clone(),
        seed: 0,
        display_name: None,
        uuid: None,
    })
    .expect("migrate the Java v4 config");
    assert!(report.loaded_existing);
    assert_eq!(report.version, 5);
    let written = WorldConfig::load(report.path).expect("reload");
    assert_eq!(written.version, 5);
    assert!(written.is_seasonal_model_attachments_enabled);
    let region = written.chunk_config.pregenerate_region.expect("region");
    assert_eq!(region.min, Vector3d::new(-512.0, 0.0, -512.0));
    assert_eq!(region.max, Vector3d::new(512.0, 319.0, 512.0));
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn new_worlds_get_a_stable_uuid_and_v5_defaults() {
    let first_dir = temp_dir("first");
    let second_dir = temp_dir("second");
    let first = run_world_config_tool(&WorldConfigToolOptions {
        input: None,
        save_dir: first_dir.clone(),
        seed: 99,
        display_name: Some("Headless".to_string()),
        uuid: None,
    })
    .expect("create the first config");
    let second = run_world_config_tool(&WorldConfigToolOptions {
        input: None,
        save_dir: second_dir.clone(),
        seed: 99,
        display_name: Some("Headless".to_string()),
        uuid: None,
    })
    .expect("create the second config");

    assert!(!first.loaded_existing);
    assert_eq!(first.version, 5);
    assert_eq!(first.uuid, second.uuid);
    assert_eq!(first.seed, 99);
    assert_eq!(first.display_name.as_deref(), Some("Headless"));
    let written = WorldConfig::load(first.path).expect("reload defaults");
    assert_eq!(written.version, 5);
    assert!(written.is_seasonal_model_attachments_enabled);
    assert_eq!(written.world_gen.type_id(), Some("HytaleAssets"));
    assert_eq!(written.world_gen.get_str("Config"), Some("Default"));
    assert_eq!(
        written.chunk_storage_type().unwrap(),
        ChunkStorageType::Hytale
    );
    std::fs::remove_dir_all(first_dir).ok();
    std::fs::remove_dir_all(second_dir).ok();
}
