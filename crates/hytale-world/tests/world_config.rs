//! World config (config.json) compatibility with the Java WorldConfig
//! codec v5, v4 migration and provider identity helpers.

use std::path::PathBuf;

use hytale_world::world_config::{
    Box2d, Box3, ChunkStorageType, Vector2d, Vector3d, WorldConfig, WorldConfigError, WorldUuid,
    DEFAULT_GAMEPLAY_CONFIG, LEGACY_WORLD_HEIGHT, MAX_DURATION_SECONDS, WORLD_CONFIG_VERSION,
};
use worldgen_hytale::world_gen_provider_config::WorldGenProviderConfig;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/golden/server/world-config")
        .join(name)
}

fn temp_dir(name: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "hytale-world-config-{}-{nonce}-{name}",
        std::process::id()
    ))
}

#[test]
fn reads_the_java_world_config_fixture() {
    let config = WorldConfig::load(fixture("config.json")).expect("the Java fixture loads");

    assert_eq!(config.version, WORLD_CONFIG_VERSION);
    assert_eq!(
        config.uuid,
        "12345678-1234-5678-9abc-def012345678".parse().unwrap()
    );
    assert_eq!(config.display_name.as_deref(), Some("Rust Golden World"));
    assert_eq!(config.seed, 1_234_567_890_123);
    assert_eq!(config.game_time, "2026-10-22T12:34:56Z");
    assert_eq!(config.game_mode.as_deref(), Some("Adventure"));
    assert_eq!(config.gameplay_config_id(), DEFAULT_GAMEPLAY_CONFIG);
    assert!(!config.is_ticking);
    assert!(config.is_block_ticking);
    assert!(config.is_pvp_enabled);
    assert!(!config.is_fall_damage_enabled);
    assert!(!config.is_seasonal_model_attachments_enabled);
    assert!(config.is_game_time_paused);
    assert!(!config.is_spawning_npc);
    assert!(config.is_block_spawners_enabled);
    assert!(!config.is_spawn_markers_enabled);
    assert!(config.is_all_npc_frozen);
    assert!(!config.is_saving_players);
    assert!(config.is_saving_chunks);
    assert!(!config.save_new_chunks);
    assert!(!config.is_unloading_chunks);
    assert!(!config.is_compass_updating);
    assert!(config.is_objective_markers_enabled);
    assert_eq!(
        config.disabled_fluid_tickers.iter().collect::<Vec<_>>(),
        vec!["Fluid=Water"]
    );

    assert_eq!(config.world_gen.type_id(), Some("Void"));
    assert_eq!(config.world_gen.get_str("Tint"), Some("#5b9e28"));
    assert_eq!(
        config.world_gen.get_str("Environment"),
        Some("Env_Zone1_Plains")
    );
    let provider = config.world_gen_provider().expect("WorldGen helper parses");
    assert_eq!(provider.type_id(), "Void");
    assert!(matches!(
        provider,
        WorldGenProviderConfig::Void(ref void)
            if void.tint.as_deref() == Some("#5b9e28")
                && void.environment.as_deref() == Some("Env_Zone1_Plains")
    ));
    assert_eq!(config.world_map.type_id(), Some("Disabled"));
    assert_eq!(config.chunk_storage.type_id(), Some("Hytale"));
    assert_eq!(
        config.chunk_storage_type().expect("storage helper"),
        ChunkStorageType::Hytale
    );
    assert_eq!(config.resource_storage.type_id(), Some("Hytale"));

    let spawn = config.spawn_provider.as_ref().expect("spawn provider");
    assert_eq!(spawn.type_id(), Some("Global"));
    let spawn_point = spawn.get("SpawnPoint").expect("spawn point");
    assert_eq!(spawn_point["X"].as_f64(), Some(10.5));
    assert_eq!(spawn_point["Y"].as_f64(), Some(80.0));
    assert_eq!(spawn_point["Z"].as_f64(), Some(-3.5));

    assert_eq!(
        config.chunk_config.pregenerate_region,
        Some(Box3 {
            min: Vector3d::new(-512.0, 0.0, -512.0),
            max: Vector3d::new(512.0, 319.0, 512.0),
        })
    );
    assert_eq!(
        config.chunk_config.keep_loaded_region,
        Some(Box3 {
            min: Vector3d::new(-64.0, 0.0, -64.0),
            max: Vector3d::new(64.0, 319.0, 64.0),
        })
    );

    assert_eq!(config.client_effects.sun_height_percent, 75.0);
    assert_eq!(config.client_effects.sun_angle_degrees, 71.6197280883789);
    assert_eq!(config.client_effects.bloom_power, 4.0);
    assert!(config.required_plugins.is_empty());
    assert!(config.plugin.is_empty());
    assert!(config.extra.is_empty());
    assert!(config.chunk_config.extra.is_empty());
}

#[test]
fn round_trips_the_java_fixture_without_losing_fields() {
    let path = fixture("config.json");
    let config = WorldConfig::load(&path).expect("load");
    let text = config.to_json_pretty().expect("serialize");
    let committed = std::fs::read_to_string(&path).expect("read fixture");
    assert_eq!(
        text.trim_end(),
        committed.trim_end(),
        "Rust preserves the v5 Java fixture field order and formatting"
    );
    let reloaded = WorldConfig::from_json(&text).expect("parse");
    assert_eq!(config, reloaded);
}

#[test]
fn migrates_the_v4_fixture_to_v5() {
    let config = WorldConfig::load(fixture("config-v4.json")).expect("v4 fixture loads");
    assert_eq!(config.version, WORLD_CONFIG_VERSION);
    assert!(config.is_seasonal_model_attachments_enabled);
    assert_eq!(
        config.chunk_config.pregenerate_region,
        Some(Box3 {
            min: Vector3d::new(-512.0, 0.0, -512.0),
            max: Vector3d::new(512.0, 319.0, 512.0),
        })
    );
    assert_eq!(
        config.chunk_config.keep_loaded_region,
        Some(Box3 {
            min: Vector3d::new(-64.0, 0.0, -64.0),
            max: Vector3d::new(64.0, 319.0, 64.0),
        })
    );
    let text = config.to_json_pretty().expect("serialize");
    let document: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(document["Version"], 5);
    assert_eq!(
        document["ChunkConfig"]["PregenerateRegion"]["Min"]["Y"].as_f64(),
        Some(0.0)
    );
    assert_eq!(
        document["ChunkConfig"]["PregenerateRegion"]["Max"]["Y"].as_f64(),
        Some(319.0)
    );
    assert!(document["ChunkConfig"]["PregenerateRegion"]["Max"]
        .get("Z")
        .is_some());
    let reloaded = WorldConfig::from_json(&text).expect("reparse");
    assert_eq!(reloaded, config);
}

#[test]
fn migrates_legacy_top_level_and_deprecated_fields() {
    let source = r#"{
        "Version": 1,
        "UUID": {"$binary": "EjRWeBI0VniavN7wEjRWeA==", "$type": "04"},
        "SpawnPoint": {"X": 1.5, "Y": 2.0, "Z": 3.5, "Pitch": 0.0, "Yaw": 90.0, "Roll": 0.0},
        "PregenerateRegion": {
            "Min": {"X": 10.0, "Y": 5.0, "Z": -20.0},
            "Max": {"X": 20.0, "Y": 200.0, "Z": -10.0}
        },
        "ChunkConfig": {
            "KeepLoadedRegion": {
                "Min": {"X": 64.0, "Y": 32.0},
                "Max": {"X": -64.0, "Y": -32.0}
            }
        }
    }"#;
    let config = WorldConfig::from_json(source).expect("legacy config loads");
    assert_eq!(config.version, WORLD_CONFIG_VERSION);
    assert_eq!(
        config.chunk_config.pregenerate_region,
        Some(Box3 {
            min: Vector3d::new(10.0, 0.0, -20.0),
            max: Vector3d::new(20.0, 319.0, -10.0),
        })
    );
    assert_eq!(
        config.chunk_config.keep_loaded_region,
        Some(Box3 {
            min: Vector3d::new(-64.0, 0.0, -32.0),
            max: Vector3d::new(64.0, 319.0, 32.0),
        })
    );
    let spawn = config
        .spawn_provider
        .as_ref()
        .expect("legacy SpawnPoint maps");
    assert_eq!(spawn.type_id(), Some("Global"));
    assert_eq!(spawn.get("SpawnPoint").unwrap()["X"], 1.5);
    assert!(!config.extra.contains_key("PregenerateRegion"));
    assert!(!config.extra.contains_key("SpawnPoint"));

    let text = config.to_json_pretty().expect("serialize");
    let document: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(document["Version"], 5);
    assert!(document.get("SpawnPoint").is_none());
    assert!(document.get("PregenerateRegion").is_none());
}

#[test]
fn preserves_unknown_fields_and_normalizes_v5_boxes() {
    let source = r#"{
        "Version": 5,
        "UUID": {"$binary": "EjRWeBI0VniavN7wEjRWeA==", "$type": "04"},
        "Seed": 1,
        "FutureSection": {"Enabled": true, "Count": 3},
        "ChunkConfig": {
            "PregenerateRegion": {
                "Min": {"X": 10.0, "Y": 400.0, "Z": 5.0},
                "Max": {"X": -10.0, "Y": -5.0, "Z": -5.0}
            },
            "FutureChunkField": 7
        },
        "DaytimeDurationSeconds": 0,
        "NighttimeDurationSeconds": 2000000000
    }"#;
    let config = WorldConfig::from_json(source).expect("parse");
    assert_eq!(config.extra.len(), 1);
    assert_eq!(config.extra["FutureSection"]["Count"].as_i64(), Some(3));
    assert_eq!(
        config.chunk_config.extra["FutureChunkField"].as_i64(),
        Some(7)
    );
    assert_eq!(
        config.chunk_config.pregenerate_region,
        Some(Box3 {
            min: Vector3d::new(-10.0, -5.0, -5.0),
            max: Vector3d::new(10.0, 400.0, 5.0),
        })
    );
    assert_eq!(config.daytime_duration_seconds, Some(1));
    assert_eq!(
        config.nighttime_duration_seconds,
        Some(MAX_DURATION_SECONDS)
    );

    let text = config.to_json_pretty().expect("serialize");
    let reloaded = WorldConfig::from_json(&text).expect("reparse");
    assert_eq!(
        reloaded.extra["FutureSection"]["Enabled"].as_bool(),
        Some(true)
    );
    assert_eq!(
        reloaded.chunk_config.extra["FutureChunkField"].as_i64(),
        Some(7)
    );
}

#[test]
fn new_world_defaults_and_provider_storage_helpers() {
    let uuid: WorldUuid = "00000000-0000-0000-0000-000000000003".parse().unwrap();
    let config = WorldConfig::new(uuid, 42, Some("Helpers".to_string()));
    assert_eq!(config.version, WORLD_CONFIG_VERSION);
    assert_eq!(config.world_gen.type_id(), Some("HytaleAssets"));
    assert_eq!(config.world_gen.get_str("Config"), Some("Default"));
    let provider = config
        .world_gen_provider()
        .expect("default provider parses");
    assert_eq!(
        provider,
        WorldGenProviderConfig::HytaleAssets(Default::default())
    );
    assert_eq!(config.chunk_storage.type_id(), Some("Hytale"));
    assert_eq!(
        config.chunk_storage_type().unwrap(),
        ChunkStorageType::Hytale
    );
    assert!(config.is_seasonal_model_attachments_enabled);
}

#[test]
fn provider_and_storage_identity_helpers_parse_new_and_legacy_forms() {
    for (type_id, expected) in [
        ("Hytale", ChunkStorageType::Hytale),
        ("RocksDb", ChunkStorageType::RocksDb),
        ("Migration", ChunkStorageType::Migration),
        ("Empty", ChunkStorageType::Empty),
    ] {
        assert_eq!(ChunkStorageType::parse(type_id).unwrap(), expected);
        assert_eq!(expected.as_str(), type_id);
        let config = WorldConfig::from_json(&format!(
            r#"{{"Version":5,"UUID":{{"$binary":"EjRWeBI0VniavN7wEjRWeA==","$type":"04"}},"ChunkStorage":{{"Type":"{type_id}"}}}}"#
        ))
        .expect("parse storage");
        assert_eq!(config.chunk_storage_type().unwrap(), expected);
    }
    assert!(matches!(
        ChunkStorageType::parse("IndexedStorage"),
        Err(WorldConfigError::UnsupportedChunkStorage(_))
    ));

    let legacy = WorldConfig::from_json(
        r#"{
            "Version": 5,
            "UUID": {"$binary": "EjRWeBI0VniavN7wEjRWeA==", "$type": "04"},
            "WorldGen": {"Type": "Hytale", "Name": "Custom", "Version": "garbage", "Path": "old"}
        }"#,
    )
    .expect("parse legacy provider");
    let parsed = legacy.world_gen_provider().expect("legacy helper parses");
    assert_eq!(parsed.type_id(), "Hytale");
    assert_eq!(parsed.world_asset_key(), Some("Custom"));
    assert!(matches!(
        parsed,
        WorldGenProviderConfig::HytaleLegacy(ref cfg)
            if cfg.config == "Custom"
                && cfg.ignored_version.is_none()
                && cfg.ignored_path.as_deref() == Some("old")
    ));
}

#[test]
fn saves_atomically_and_keeps_a_backup() {
    let dir = temp_dir("save");
    let path = WorldConfig::path_in(&dir);
    let uuid: WorldUuid = "00000000-0000-0000-0000-000000000002".parse().unwrap();
    let mut config = WorldConfig::new(uuid, 42, Some("Test World".to_string()));
    config.is_seasonal_model_attachments_enabled = false;
    config.save(&path).expect("first save");
    assert!(path.is_file());

    config.seed = 43;
    config.save(&path).expect("second save");
    assert!(path.with_extension("json.bak").is_file());

    let loaded = WorldConfig::load(&path).expect("reload");
    assert_eq!(loaded.version, 5);
    assert_eq!(loaded.seed, 43);
    assert!(!loaded.is_seasonal_model_attachments_enabled);
    assert_eq!(loaded.display_name.as_deref(), Some("Test World"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn legacy_2d_types_remain_available_for_migration_math() {
    let region = Box2d {
        min: Vector2d { x: -2.0, y: 3.0 },
        max: Vector2d { x: 4.0, y: 5.0 },
    };
    let boxed = Box3::legacy_columns(region.min.x, region.min.y, region.max.x, region.max.y);
    assert_eq!(boxed.min, Vector3d::new(-2.0, 0.0, 3.0));
    assert_eq!(boxed.max, Vector3d::new(4.0, 319.0, 5.0));
    assert_eq!(LEGACY_WORLD_HEIGHT, 320);
}
