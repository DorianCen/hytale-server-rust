//! Build-299 provider selection through hytale-server's WorldGenerator.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use hytale_server::{GenerationError, GeneratorOptions, WorldGenerator};
use serde_json::json;
use worldgen_hytale::world_gen_provider_config::WorldGenProviderConfig;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn assets_enabled() -> bool {
    !matches!(
        std::env::var("HYTALE_TEST_ASSETS").as_deref(),
        Ok("0" | "false" | "off")
    )
}

fn options(tmp: &Path) -> GeneratorOptions {
    GeneratorOptions {
        assets_pack: repo_root().join("Assets/Assets.zip"),
        assets_root: repo_root().join("Assets/extracted"),
        world_dir: if repo_root()
            .join("testdata/WorldGen/Server/WorldGen")
            .is_dir()
        {
            repo_root().join("testdata/WorldGen")
        } else {
            tmp.to_path_buf()
        },
        workers: 1,
    }
}

#[test]
fn hytale_assets_provider_builds_and_generates_from_the_fixture() {
    if !assets_enabled() || !repo_root().join("Assets/Assets.zip").is_file() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let tmp = std::env::temp_dir().join(format!("hytale-provider-{}-{nonce}", std::process::id()));
    let provider = WorldGenProviderConfig::from_world_gen(
        &json!({"Type": "HytaleAssets", "Config": "Default"}),
    )
    .expect("provider config");
    let generator = WorldGenerator::open_with_provider(&options(&tmp), &provider)
        .unwrap_or_else(|error| panic!("open asset provider: {error}"));
    let column = generator
        .generate(0, 0, 0)
        .unwrap_or_else(|error| panic!("generate chunk: {error}"));
    assert_eq!((column.x(), column.z()), (0, 0));
    assert_ne!(column.tint(0, 0), 0);
    // The default world has terrain in the surface section.
    assert!((0..320).any(|y| column.get_block(0, y, 0) != 0));
    generator.shutdown();
}

#[test]
fn flat_provider_generates_a_layer_and_spawn_fallback() {
    if !assets_enabled() || !repo_root().join("Assets/Assets.zip").is_file() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let tmp = std::env::temp_dir().join(format!("hytale-flat-{}-{nonce}", std::process::id()));
    let provider = WorldGenProviderConfig::from_world_gen(&json!({"Type": "Flat"}))
        .expect("flat provider config");
    let generator = WorldGenerator::open_with_provider(&options(&tmp), &provider)
        .unwrap_or_else(|error| panic!("open flat provider: {error}"));
    let column = generator
        .generate(0, 0, 0)
        .unwrap_or_else(|error| panic!("generate flat chunk: {error}"));
    assert_ne!(column.get_block(0, 0, 0), 0);
    assert_eq!(column.get_block(0, 1, 0), 0);
    assert!(generator.default_spawn_provider(0).is_some());
    generator.shutdown();
}

#[test]
fn invalid_provider_config_is_reported() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let tmp = std::env::temp_dir().join(format!("hytale-bad-{}-{nonce}", std::process::id()));
    let provider = WorldGenProviderConfig::HytaleAssets(
        worldgen_hytale::world_gen_provider_config::HytaleAssetsWorldGenProviderConfig {
            config: String::new(),
        },
    );
    let error = WorldGenerator::open_with_provider(&options(&tmp), &provider)
        .err()
        .expect("blank config rejected");
    assert!(matches!(error, GenerationError::Provider(_)), "{error}");
}
