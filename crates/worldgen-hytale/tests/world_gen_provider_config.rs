use serde_json::json;
use worldgen_hytale::world_gen_provider::Semver;
use worldgen_hytale::world_gen_provider_config::{
    CubicTestWorldGenProviderConfig, FlatLayerConfig, WorldGenProviderConfig,
    CUBIC_TEST_DEFAULT_PREFAB_CELL_SIZE, CUBIC_TEST_DEFAULT_SPAWN_Y, HYTALE_ASSETS_DEFAULT_CONFIG,
    HYTALE_ASSETS_ID, HYTALE_LEGACY_ID,
};
use worldgen_model::registry::Registries;

#[test]
fn hytale_assets_defaults_and_config() {
    let default = WorldGenProviderConfig::default();
    assert_eq!(default.type_id(), HYTALE_ASSETS_ID);
    assert_eq!(
        default.world_asset_key(),
        Some(HYTALE_ASSETS_DEFAULT_CONFIG)
    );

    for value in [json!({}), json!({"Type": "HytaleAssets"})] {
        let parsed = WorldGenProviderConfig::from_world_gen(&value).expect("default provider");
        assert_eq!(
            parsed,
            WorldGenProviderConfig::HytaleAssets(
                worldgen_hytale::world_gen_provider_config::HytaleAssetsWorldGenProviderConfig {
                    config: "Default".to_string(),
                }
            )
        );
    }
    let parsed =
        WorldGenProviderConfig::from_world_gen(&json!({"Type": "HytaleAssets", "Config": "Flat"}))
            .expect("explicit config");
    assert_eq!(parsed.world_asset_key(), Some("Flat"));
    parsed.validate(None).expect("valid");
}

#[test]
fn hytale_assets_rejects_retired_keys_and_blank_config() {
    let error = WorldGenProviderConfig::from_world_gen(&json!({
        "Type": "HytaleAssets", "Config": "Default", "Path": "/tmp/world"
    }))
    .expect_err("Path is retired");
    assert_eq!(
        error.to_string(),
        "HytaleAssets provider key 'Path' is no longer supported. Use Config to select a WorldGenWorld asset."
    );
    let error = WorldGenProviderConfig::from_world_gen(&json!({
        "Type": "HytaleAssets", "Name": "Default"
    }))
    .expect_err("Name is retired");
    assert_eq!(
        error.to_string(),
        "HytaleAssets provider key 'Name' is no longer supported. Use Config to select a WorldGenWorld asset."
    );
    for blank in [
        json!({"Type": "HytaleAssets", "Config": ""}),
        json!({"Type": "HytaleAssets", "Config": null}),
    ] {
        let error =
            WorldGenProviderConfig::from_world_gen(&blank).expect_err("blank config rejected");
        assert_eq!(
            error.to_string(),
            "HytaleAssets Config must not be null or blank."
        );
    }
    let error =
        WorldGenProviderConfig::from_world_gen(&json!({"Type": "WAT"})).expect_err("unknown");
    assert_eq!(
        error.to_string(),
        "Unknown world generator provider type 'WAT'"
    );
    let error = WorldGenProviderConfig::from_world_gen(&json!([])).expect_err("object required");
    assert!(error.to_string().contains("must be a JSON object"));
}

#[test]
fn legacy_hytale_maps_name_to_config_and_ignores_retired_fields() {
    let parsed = WorldGenProviderConfig::from_world_gen(&json!({
        "Type": "Hytale",
        "Name": "MyWorld",
        "Version": "1.2.3",
        "Path": "/not/used"
    }))
    .expect("legacy provider");
    let WorldGenProviderConfig::HytaleLegacy(ref provider) = parsed else {
        panic!("expected legacy Hytale variant");
    };
    assert_eq!(provider.config, "MyWorld");
    assert_eq!(
        provider.ignored_version,
        Some(Semver::parse("1.2.3").unwrap())
    );
    assert_eq!(provider.ignored_path.as_deref(), Some("/not/used"));
    assert_eq!(parsed.type_id(), HYTALE_LEGACY_ID);
    assert_eq!(parsed.world_asset_key(), Some("MyWorld"));

    let default = WorldGenProviderConfig::from_world_gen(&json!({"Type": "Hytale"}))
        .expect("legacy defaults");
    assert_eq!(default.world_asset_key(), Some("Default"));
    default.validate(None).expect("valid");
}

#[test]
fn flat_provider_defaults_parsing_and_validation() {
    let parsed =
        WorldGenProviderConfig::from_world_gen(&json!({"Type": "Flat"})).expect("default flat");
    let WorldGenProviderConfig::Flat(flat) = &parsed else {
        panic!("flat");
    };
    assert_eq!(
        flat.layers,
        vec![FlatLayerConfig {
            from: 0,
            to: 1,
            block_type: Some("Soil_Grass".to_string()),
            environment: None,
        }]
    );
    parsed.validate(None).expect("valid without registries");

    let parsed = WorldGenProviderConfig::from_world_gen(&json!({
        "Type": "Flat",
        "Tint": "#5b9e28",
        "Layers": [
            {"From": -64, "To": 0, "BlockType": "Rock_Stone", "Environment": "Default"},
            {"To": 64}
        ]
    }))
    .expect("custom flat");
    let WorldGenProviderConfig::Flat(flat) = &parsed else {
        panic!("flat");
    };
    assert_eq!(flat.tint.as_deref(), Some("#5b9e28"));
    assert_eq!(flat.layers.len(), 2);
    assert_eq!(flat.layers[0].from, -64);
    assert_eq!(flat.layers[1].to, 64);
    assert_eq!(flat.layers[1].block_type, None);
    let registries = Registries::load();
    parsed
        .validate(Some(&registries))
        .expect("registry names valid");

    let bad = WorldGenProviderConfig::from_world_gen(&json!({
        "Type": "Flat",
        "Layers": [{"From": 5, "To": 5}]
    }))
    .expect("parses");
    let error = bad.validate(None).expect_err("From >= To rejected");
    assert!(error
        .to_string()
        .contains("'To' must be greater than 'From'"));

    let unknown = WorldGenProviderConfig::from_world_gen(&json!({
        "Type": "Flat",
        "Layers": [{"From": 0, "To": 1, "BlockType": "No_Such_Block"}]
    }))
    .expect("parses");
    assert_eq!(
        unknown
            .validate(Some(&registries))
            .expect_err("unknown block")
            .to_string(),
        "Unknown key! No_Such_Block"
    );
}

#[test]
fn void_dummy_and_cubic_test_provider_configs() {
    let parsed = WorldGenProviderConfig::from_world_gen(&json!({
        "Type": "Void",
        "Tint": "#5b9e28",
        "Environment": "Default"
    }))
    .expect("void");
    assert_eq!(parsed.type_id(), "Void");
    let registries = Registries::load();
    parsed.validate(Some(&registries)).expect("void valid");
    let unknown = WorldGenProviderConfig::from_world_gen(&json!({
        "Type": "Void", "Environment": "No_Such_Environment"
    }))
    .expect("void parses");
    assert_eq!(
        unknown
            .validate(Some(&registries))
            .expect_err("unknown env")
            .to_string(),
        "Unknown key! No_Such_Environment"
    );

    let dummy = WorldGenProviderConfig::from_world_gen(&json!({"Type": "Dummy"})).expect("dummy");
    assert_eq!(dummy, WorldGenProviderConfig::Dummy);
    dummy.validate(Some(&registries)).expect("dummy valid");

    let cubic_json = json!({
        "Type": "CubicTest",
        "Tint": "#5b9e28",
        "Environment": "Default",
        "SpawnY": 160,
        "FillBlockType": "Rock_Stone",
        "SpawnBlockType": "Rock_Stone",
        "HillsBlockType": "Rock_Stone",
        "DefaultBlockType": "Rock_Stone",
        "IslandsGroundBlockType": "Rock_Stone",
        "IslandsBlockType": "Rock_Stone",
        "CanyonBlockType": "Rock_Stone",
        "CavesBlockType": "Rock_Stone",
        "WaterFloorBlockType": "Rock_Stone",
        "StairsBlockType": "Rock_Stone",
        "TowerBlockType": "Rock_Stone",
        "TowerAccentBlockType": "Rock_Stone",
        "WaterFluidType": "Water_Source",
        "PrefabPaths": ["Test.Prefab"],
        "PrefabCellSize": 64,
        "MaxPrefabExtent": 32,
        "PrefabDensity": 0.4
    });
    let parsed = WorldGenProviderConfig::from_world_gen(&cubic_json).expect("cubic test");
    let WorldGenProviderConfig::CubicTest(cubic) = &parsed else {
        panic!("cubic test");
    };
    assert_eq!(cubic.spawn_y, CUBIC_TEST_DEFAULT_SPAWN_Y);
    assert_eq!(cubic.prefab_cell_size, CUBIC_TEST_DEFAULT_PREFAB_CELL_SIZE);
    assert_eq!(cubic.prefab_paths, vec!["Test.Prefab".to_string()]);
    parsed
        .validate(Some(&registries))
        .expect("cubic test valid");

    let mut missing = cubic_json.clone();
    missing.as_object_mut().unwrap().remove("WaterFluidType");
    let parsed = WorldGenProviderConfig::from_world_gen(&missing).expect("parses");
    assert_eq!(
        parsed.validate(None).expect_err("required").to_string(),
        "WaterFluidType must be set."
    );
    let mut bad_density = cubic_json.clone();
    bad_density["PrefabDensity"] = json!(1.5);
    let parsed = WorldGenProviderConfig::from_world_gen(&bad_density).expect("parses");
    assert!(parsed
        .validate(None)
        .expect_err("density")
        .to_string()
        .contains("PrefabDensity must be in [0, 1]"));
    let mut bad_cell = cubic_json;
    bad_cell["PrefabCellSize"] = json!(0);
    let parsed = WorldGenProviderConfig::from_world_gen(&bad_cell).expect("parses");
    assert!(parsed
        .validate(None)
        .expect_err("cell size")
        .to_string()
        .contains("PrefabCellSize must be positive"));
    let _ = CubicTestWorldGenProviderConfig::default();
}
