use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use worldgen_hytale::assets::{
    BiomeKind, LayerKind, WorldGenAssets, WorldGenStore, MAX_MASK_IMAGE_DIMENSION,
};
use worldgen_model::registry::Registries;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn assets_enabled() -> bool {
    !matches!(
        std::env::var("HYTALE_TEST_ASSETS").as_deref(),
        Ok("0" | "false" | "off")
    )
}

struct TempPack(PathBuf);

impl Drop for TempPack {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_pack(name: &str) -> TempPack {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "hytale-worldgen-assets-{}-{nonce}-{name}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).expect("create temp pack root");
    TempPack(root)
}

fn write_file(root: &Path, relative: &str, value: &Value) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
    std::fs::write(path, serde_json::to_vec(value).expect("encode JSON")).expect("write file");
}

fn write_raw(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
    std::fs::write(path, bytes).expect("write bytes");
}

fn write_png(root: &Path, relative: &str, width: u32, height: u32) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
    let file = File::create(&path).expect("create PNG");
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("write PNG header");
    let pixels = vec![0x33u8; width as usize * height as usize * 3];
    writer.write_image_data(&pixels).expect("write PNG pixels");
}

fn base_world() -> Value {
    json!({
        "Width": 1,
        "Height": 1,
        "OffsetX": 0,
        "OffsetY": 0,
        "Randomizer": {"Generators": []},
        "Masks": [{"Weight": 1.0, "Mask": {"Type": "ClimateMask", "Asset": "Mask1"}}],
        "ZonePattern": {"Scale": 0.1, "Jitter": 0.1, "Randomizer": {"Generators": []}}
    })
}

fn minimal_pack(name: &str) -> TempPack {
    let pack = temp_pack(name);
    let root = &pack.0;
    write_file(root, "Server/WorldGen/Worlds/Default.json", &base_world());
    write_file(
        root,
        "Server/WorldGen/Zones/Zone1.json",
        &json!({
            "SeedName": "Zone1",
            "CaveConfig": "Cave1",
            "Worlds": [{
                "World": "Default",
                "Order": 0,
                "ConvertedPin": true,
                "Colors": [{"Color": "#00ff00", "Rank": 0, "ConvertedPin": true}]
            }],
            "BiomeGenerator": {"GridGenerator": {"Scale": 0.1, "Jitter": 0.1}},
            "Discovery": {"Display": false}
        }),
    );
    write_file(
        root,
        "Server/WorldGen/Biomes/Biome1.json",
        &json!({
            "Type": "Tile",
            "SeedName": "Biome1",
            "Zones": [{"Zone": "Zone1", "Order": 0, "ConvertedPin": true}],
            "TerrainHeightThreshold": {"Type": "Basic", "Positions": [0, 1], "Values": [1, 0]},
            "Layers": {"Default": "Rock_Stone"},
            "Water": [],
            "Weight": 1.0,
            "SizeModifier": 1.0
        }),
    );
    write_file(
        root,
        "Server/WorldGen/Layers/Layer1.json",
        &json!({
            "Type": "Static",
            "DirectEntry": true,
            "Biomes": [{"Biome": "Biome1", "Order": 0, "ConvertedPin": true, "SeedIndex": 0}],
            "Entries": [{
                "SeedIndex": 0,
                "Blocks": {"Entries": [{"SeedIndex": 0, "Block": "Rock_Stone", "Primitive": true, "Repeat": 1}]},
                "Min": [0],
                "Max": [1]
            }]
        }),
    );
    write_file(
        root,
        "Server/WorldGen/Covers/Cover1.json",
        &json!({
            "Biomes": [{
                "Biome": "Biome1",
                "Order": 0,
                "ConvertedPin": true,
                "SeedIndex": 0,
                "Blocks": [{"Block": "Rock_Stone", "Weight": 1.0, "SeedIndex": 0}],
                "Density": 1.0
            }]
        }),
    );
    write_file(
        root,
        "Server/WorldGen/PrefabPatterns/Pattern1.json",
        &json!({
            "GridGenerator": {"Scale": 0.1, "Jitter": 0.1},
            "Biomes": [{
                "Biome": "Biome1",
                "Order": 0,
                "ConvertedPin": true,
                "SeedIndex": 0,
                "Prefabs": [{"Prefab": "Test.Prefab", "Weight": 1.0}]
            }],
            "Mask": "Mask1"
        }),
    );
    write_file(
        root,
        "Server/WorldGen/UniquePrefabs/Unique1.json",
        &json!({
            "Zones": [{
                "Zone": "Zone1",
                "Order": 0,
                "ConvertedPin": true,
                "SeedIndex": 0,
                "Name": "Spawn",
                "Prefabs": [{"Prefab": "Test.Prefab", "Weight": 1.0}],
                "Config": {"Anchor": {"X": 0, "Y": 0}, "SpawnOffset": {"X": 0, "Y": 0, "Z": 0}}
            }]
        }),
    );
    write_file(
        root,
        "Server/WorldGen/BlockMasks/Mask1.json",
        &json!({"Type": "Blocks", "Blocks": [{"Block": "Rock_Stone"}]}),
    );
    write_file(
        root,
        "Server/WorldGen/Noises/Noise1.json",
        &json!({"Type": "CONSTANT", "Value": 0.5}),
    );
    write_file(
        root,
        "Server/WorldGen/ClimateMasks/Mask1.json",
        &json!({
            "Randomizer": {"Generators": []},
            "Noise": {
                "Thresholds": {"Land": 0.5, "Island": 0.8, "BeachSize": 0.05, "ShallowOceanSize": 0.15},
                "Continent": "Noise1",
                "Temperature": "Noise1",
                "Intensity": "Noise1"
            },
            "Climate": {"FadeMode": "CHILDREN", "FadeRadius": 50.0, "FadeDistance": 100.0, "Climates": []}
        }),
    );
    write_file(
        root,
        "Server/WorldGen/CaveNodes/Node1.json",
        &json!({"Type": "EMPTY_LINE", "SeedName": "Node1", "Length": [0]}),
    );
    write_file(
        root,
        "Server/WorldGen/CaveTypes/Cave1.json",
        &json!({
            "Name": "Cave1",
            "SeedName": "Cave1",
            "Entry": "Node1",
            "EntryPoints": {"Scale": 1.0, "Density": [0.0, 1.0]},
            "Yaw": [0, 360],
            "Pitch": 0,
            "Depth": 10,
            "HeightRadiusFactor": {"Type": "Basic", "Positions": [0, 1], "Values": [1, 1]},
            "CaveConfigs": [{"CaveConfig": "Cave1", "Order": 0, "ConvertedPin": true}]
        }),
    );
    write_file(
        root,
        "Server/Prefabs/Test/Prefab.prefab.json",
        &json!({"Blocks": {}}),
    );
    pack
}

#[test]
fn full_pack_loads_and_validates_all_twelve_stores() {
    let root = repo_root().join("Assets/extracted");
    if !assets_enabled() || !root.is_dir() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let assets = WorldGenAssets::load(&root).expect("load worldgen stores");
    let counts = assets.counts();
    assert_eq!(counts.block_masks, 418);
    assert_eq!(counts.noises, 223);
    assert_eq!(counts.climate_masks, 1);
    assert_eq!(counts.prefab_patterns, 422);
    assert_eq!(counts.covers, 1171);
    assert_eq!(counts.unique_prefabs, 2);
    assert_eq!(counts.layers, 290);
    assert_eq!(counts.biomes, 274);
    assert_eq!(counts.cave_nodes, 3244);
    assert_eq!(counts.cave_types, 124);
    assert_eq!(counts.zones, 32);
    assert_eq!(counts.worlds, 6);
    assert_eq!(counts.total(), 6207);
    for store in WorldGenStore::ALL {
        assert_eq!(assets.store_len(store), counts.get(store));
    }

    let world = assets.default_world().expect("default world");
    assert_eq!(world.key, "Default");
    assert_eq!(world.zones.len(), 28);
    assert_eq!(world.biomes.len(), 270);
    assert_eq!(world.layers.len(), 290);
    assert_eq!(world.covers.len(), 1171);
    assert_eq!(world.prefab_patterns.len(), 422);
    assert_eq!(world.unique_prefabs.len(), 2);
    assert_eq!(world.cave_types.len(), 124);
    assert_eq!(world.cave_configs.len(), 28);
    assert_eq!(world.zones[0], "Oceans");
    assert_eq!(world.zones.last().map(String::as_str), Some("Zone4_Tier5"));
    assert_eq!(world.biomes_by_zone["Oceans"].len(), 32);
    assert_eq!(world.biomes_by_zone["Zone1_Spawn"].len(), 2);
    assert!(!world.layers_by_biome.is_empty());
    assert_eq!(assets.biomes["Tile_Cold_Barren"].kind, BiomeKind::Tile);
    assert_eq!(assets.biomes["Custom_Cold_Cities"].kind, BiomeKind::Custom);
    assert_eq!(
        assets.layers["Basalt_And_Stone_Strata_Below_114"].kind,
        LayerKind::Static
    );
    assert_eq!(
        assets.layers["Gravel_With_Pebbles_Frozen_And_Pebbles_City_River"].kind,
        LayerKind::Dynamic
    );

    let flat = assets.resolve_world("Flat").expect("Flat world");
    assert_eq!(flat.zones, vec!["Flat".to_string()]);
    assert_eq!(flat.biomes, vec!["Tile_Flat".to_string()]);
    assert!(flat.layers.is_empty());
    let void = assets.resolve_world("Void").expect("Void world");
    assert_eq!(void.zones, vec!["Void".to_string()]);
    assert_eq!(void.biomes, vec!["Tile_Void".to_string()]);
    assert!(void.layers.is_empty());

    let missing = assets
        .resolve_world("default")
        .expect_err("world keys are case-sensitive");
    assert!(
        missing.to_string().contains("Did you mean 'Default'?"),
        "{missing}"
    );

    let diagnostics = assets.validate(None);
    assert!(
        diagnostics.is_valid(),
        "structural errors: {:?}",
        diagnostics
    );
    assert_eq!(diagnostics.errors().count(), 0);
    assert_eq!(diagnostics.warnings().count(), 4);
    assert!(diagnostics
        .warnings()
        .all(|warning| warning.code == "WG-MEMBER-DUPLICATE"));
    let registries = Registries::load();
    let diagnostics = assets.validate(Some(&registries));
    assert!(diagnostics.is_valid(), "registry errors: {:?}", diagnostics);
    assert_eq!(diagnostics.warnings().count(), 4);

    for (resource, (width, height)) in [
        ("WorldGen/MaskImages/Flat.png", (1, 1)),
        ("WorldGen/MaskImages/Void.png", (1, 1)),
        ("WorldGen/MaskImages/Default_Old.png", (1012, 1012)),
    ] {
        let image = assets.load_mask_image(resource).expect("load mask image");
        assert_eq!((image.width, image.height), (width, height), "{resource}");
        assert_eq!(image.pixels.len() % (width as usize * height as usize), 0);
    }
}

#[test]
fn minimal_pack_resolves_default_world_and_inheritance() {
    let pack = minimal_pack("minimal");
    let root = &pack.0;
    // Parent masks: one inherits the other, and the child replaces Blocks.
    write_file(
        root,
        "Server/WorldGen/BlockMasks/ParentMask.json",
        &json!({"Type": "Blocks", "Blocks": [{"Block": "Rock_Stone"}]}),
    );
    write_file(
        root,
        "Server/WorldGen/BlockMasks/ChildMask.json",
        &json!({"Parent": "ParentMask", "Blocks": [{"Block": "Soil_Grass"}]}),
    );
    // Different-key SeedName does not inherit; same-key overlay does.
    write_file(
        root,
        "Server/WorldGen/Noises/OverlayNoise.json",
        &json!({"Type": "CONSTANT", "Value": 0.25}),
    );
    let assets = WorldGenAssets::load(root).expect("load synthetic pack");
    assert_eq!(assets.worlds["Default"].width, 1);
    assert_eq!(assets.block_masks["ChildMask"].kind, "Blocks");
    assert_eq!(
        assets.block_masks["ChildMask"].document["Blocks"][0]["Block"],
        "Soil_Grass"
    );
    let diagnostics = assets.validate(None);
    assert!(diagnostics.is_valid(), "{diagnostics:?}");
    let world = assets.default_world().expect("resolve Default");
    assert_eq!(world.zones, vec!["Zone1".to_string()]);
    assert_eq!(world.biomes, vec!["Biome1".to_string()]);
    assert_eq!(world.layers, vec!["Layer1".to_string()]);
    assert_eq!(world.covers, vec!["Cover1".to_string()]);
    assert_eq!(world.prefab_patterns, vec!["Pattern1".to_string()]);
    assert_eq!(world.unique_prefabs, vec!["Unique1".to_string()]);
    assert_eq!(world.cave_types, vec!["Cave1".to_string()]);
    assert_eq!(world.cave_configs, vec!["Cave1".to_string()]);
}
#[test]
fn parent_missing_and_cycles_are_deterministic() {
    let pack = minimal_pack("parent-missing");
    write_file(
        &pack.0,
        "Server/WorldGen/BlockMasks/Broken.json",
        &json!({"Parent": "NoSuchMask", "Type": "Blocks"}),
    );
    let error = WorldGenAssets::load(&pack.0).expect_err("missing Parent must fail");
    let message = error.to_string();
    assert!(message.contains("WG-ASSET-MISSING-PARENT"), "{message}");
    assert!(message.contains("NoSuchMask"), "{message}");

    let pack = minimal_pack("parent-cycle");
    write_file(
        &pack.0,
        "Server/WorldGen/BlockMasks/CycleA.json",
        &json!({"Parent": "CycleB"}),
    );
    write_file(
        &pack.0,
        "Server/WorldGen/BlockMasks/CycleB.json",
        &json!({"Parent": "CycleA"}),
    );
    let error = WorldGenAssets::load(&pack.0).expect_err("cyclic Parent must fail");
    let message = error.to_string();
    assert!(message.contains("WG-ASSET-PARENT-CYCLE"), "{message}");
    assert!(message.contains("CycleA"), "{message}");
    assert!(message.contains("CycleB"), "{message}");
}

#[test]
fn membership_and_reference_diagnostics_are_collected() {
    let pack = minimal_pack("broken-refs");
    let root = &pack.0;
    write_file(
        root,
        "Server/WorldGen/Worlds/Default.json",
        &json!({
            "Width": 1,
            "Height": 1,
            "OffsetX": 0,
            "OffsetY": 0,
            "PrefabStore": "ASSETS",
            "Masks": [{"Weight": 1.0, "Mask": {"Type": "ClimateMask", "Asset": "MissingMask"}}],
            "ZonePattern": {"Scale": 0.1, "Jitter": 0.1, "Randomizer": {"Generators": []}}
        }),
    );
    write_file(
        root,
        "Server/WorldGen/Zones/Zone1.json",
        &json!({
            "SeedName": "Zone1",
            "CaveConfig": "Cave1",
            "Worlds": [{"World": "MissingWorld", "Order": 0, "ConvertedPin": true}],
            "BiomeGenerator": {"GridGenerator": {"Scale": 0.1, "Jitter": 0.1}}
        }),
    );
    write_file(
        root,
        "Server/WorldGen/Biomes/Biome1.json",
        &json!({
            "Type": "Tile",
            "SeedName": "Biome1",
            "Zones": [{"Zone": "Zone1", "Order": 0, "ConvertedPin": true}],
            "TerrainHeightThreshold": {"Type": "Basic", "Positions": [0, 1], "Values": [1, 0]},
            "Layers": {"Default": "No_Such_Block", "Static": []},
            "HeightmapNoise": "MissingNoise",
            "Weight": 1.0
        }),
    );
    write_file(
        root,
        "Server/WorldGen/BlockMasks/Mask1.json",
        &json!({"Type": "Blocks", "Blocks": [{"Block": "No_Such_Block"}]}),
    );
    write_file(
        root,
        "Server/WorldGen/PrefabPatterns/Pattern1.json",
        &json!({
            "GridGenerator": {"Scale": 0.1, "Jitter": 0.1},
            "Biomes": [{
                "Biome": "Biome1",
                "Order": 0,
                "ConvertedPin": true,
                "SeedIndex": 0,
                "Prefabs": [{"Prefab": "Missing.Prefab", "Weight": 1.0}]
            }],
            "Mask": "Mask1"
        }),
    );
    write_file(
        root,
        "Server/WorldGen/CaveNodes/Node1.json",
        &json!({
            "Type": "EMPTY_LINE",
            "SeedName": "Node1",
            "Children": [{"SeedIndex": 0, "Node": ["MissingNode"], "Weights": [1]}]
        }),
    );
    write_file(
        root,
        "Server/WorldGen/Noises/Noise1.json",
        &json!({"Type": "BLEND", "Noise": ["Noise2"], "Thresholds": [0, 1], "Alpha": "Noise2"}),
    );
    write_file(
        root,
        "Server/WorldGen/Noises/Noise2.json",
        &json!({"Type": "BLEND", "Noise": ["Noise1"], "Thresholds": [0, 1], "Alpha": "Noise1"}),
    );

    let assets = WorldGenAssets::load(root).expect("broken refs still load");
    let diagnostics = assets.validate(None);
    let codes: Vec<&str> = diagnostics
        .issues()
        .iter()
        .map(|issue| issue.code)
        .collect();
    for expected in [
        "WG-WORLD-FIELD-RETIRED",
        "WG-ASSET-REFERENCE-MISSING",
        "WG-BIOME-FIELD-RETIRED",
        "WG-NOISE-REFERENCE-CYCLE",
        "WG-MEMBER-MISSING-PARENT",
    ] {
        assert!(
            codes.contains(&expected),
            "missing {expected} in {diagnostics:?}"
        );
    }
    let messages: Vec<&str> = diagnostics
        .issues()
        .iter()
        .map(|issue| issue.message.as_str())
        .collect();
    assert!(messages
        .iter()
        .any(|message| message.contains("MissingNode")));
    assert!(messages
        .iter()
        .any(|message| message.contains("Missing.Prefab")));
    assert!(messages
        .iter()
        .any(|message| message.contains("MissingNoise")));
    assert!(messages
        .iter()
        .any(|message| message.contains("MissingMask")));
    assert!(messages
        .iter()
        .any(|message| message.contains("MissingWorld")));

    let registries = Registries::load();
    let diagnostics = assets.validate(Some(&registries));
    assert!(diagnostics
        .issues()
        .iter()
        .any(|issue| issue.message.contains("missing block 'No_Such_Block'")));
}

#[test]
fn duplicate_and_case_colliding_memberships_are_diagnosed() {
    let pack = minimal_pack("duplicate-membership");
    write_file(
        &pack.0,
        "Server/WorldGen/Covers/Cover1.json",
        &json!({
            "Biomes": [
                {"Biome": "Biome1", "Order": 0, "ConvertedPin": true, "SeedIndex": 0,
                 "Blocks": [{"Block": "Rock_Stone"}]},
                {"Biome": "Biome1", "Order": 1, "ConvertedPin": true, "SeedIndex": 1,
                 "Blocks": [{"Block": "Rock_Stone"}]}
            ]
        }),
    );
    let assets = WorldGenAssets::load(&pack.0).expect("load");
    let diagnostics = assets.validate(None);
    assert!(diagnostics.is_valid());
    assert!(diagnostics
        .warnings()
        .any(|issue| issue.code == "WG-MEMBER-DUPLICATE"));
    assert!(diagnostics
        .warnings()
        .next()
        .expect("warning")
        .message
        .contains("Cover.Biomes"));

    let pack = minimal_pack("case-collision");
    write_file(
        &pack.0,
        "Server/WorldGen/Covers/Cover1.json",
        &json!({
            "Biomes": [{
                "Biome": "biome1",
                "Order": 0,
                "ConvertedPin": true,
                "SeedIndex": 0,
                "Blocks": [{"Block": "Rock_Stone"}]
            }]
        }),
    );
    let assets = WorldGenAssets::load(&pack.0).expect("load");
    let diagnostics = assets.validate(None);
    assert!(!diagnostics.is_valid());
    assert!(diagnostics
        .errors()
        .any(|issue| issue.code == "WG-MEMBER-CASE-COLLISION" && issue.message.contains("Biome1")));
}

#[test]
fn different_key_parents_do_not_inherit_seed_name() {
    let pack = minimal_pack("seed-inherit");
    write_file(
        &pack.0,
        "Server/WorldGen/Zones/ParentZone.json",
        &json!({
            "SeedName": "ParentSeed",
            "BiomeGenerator": {"GridGenerator": {"Scale": 0.1, "Jitter": 0.1}}
        }),
    );
    write_file(
        &pack.0,
        "Server/WorldGen/Zones/ChildZone.json",
        &json!({"Parent": "ParentZone"}),
    );
    let assets = WorldGenAssets::load(&pack.0).expect("load");
    assert_eq!(assets.zones["ParentZone"].seed_name, "ParentSeed");
    assert_eq!(assets.zones["ChildZone"].seed_name, "");
    assert!(assets.zones["ChildZone"].document.get("SeedName").is_none());
    assert!(assets.zones["ChildZone"].biome_generator.is_some());
}

#[test]
fn mask_images_load_and_reject_traversal_missing_and_oversized_files() {
    let pack = minimal_pack("mask-images");
    let root = &pack.0;
    write_png(root, "Server/WorldGen/MaskImages/Tiny.png", 1, 1);
    write_raw(root, "Server/WorldGen/MaskImages/Broken.png", b"not a png");
    write_file(
        root,
        "Server/WorldGen/Worlds/Default.json",
        &json!({
            "Width": 1,
            "Height": 1,
            "OffsetX": 0,
            "OffsetY": 0,
            "Randomizer": {"Generators": []},
            "Masks": [{"Weight": 1.0, "Mask": {"Type": "Image", "Resource": "WorldGen/MaskImages/Tiny.png"}}],
            "ZonePattern": {"Scale": 0.1, "Jitter": 0.1, "Randomizer": {"Generators": []}}
        }),
    );
    let assets = WorldGenAssets::load(root).expect("load");
    let image = assets
        .load_mask_image("WorldGen/MaskImages/Tiny.png")
        .expect("load tiny PNG");
    assert_eq!((image.width, image.height), (1, 1));
    assert_eq!(image.pixels.len(), 3);
    assert!(assets.validate(None).is_valid());

    let traversal = assets
        .load_mask_image("../outside.png")
        .expect_err("traversal rejected");
    assert!(traversal
        .to_string()
        .contains("Invalid world generation resource path"));
    let missing = assets
        .load_mask_image("WorldGen/MaskImages/Missing.png")
        .expect_err("missing resource");
    assert!(missing
        .to_string()
        .contains("World generation resource does not exist"));
    let broken = assets
        .load_mask_image("WorldGen/MaskImages/Broken.png")
        .expect_err("broken PNG");
    assert!(broken
        .to_string()
        .contains("Could not load world generation mask image"));
    let _ = MAX_MASK_IMAGE_DIMENSION;

    write_png(root, "Server/WorldGen/MaskImages/Huge.png", 4097, 1);
    let huge = assets
        .load_mask_image("WorldGen/MaskImages/Huge.png")
        .expect_err("oversized mask");
    assert!(huge
        .to_string()
        .contains("Mask image dimensions exceed the supported limit: 4097x1"));
}

#[test]
fn zip_pack_loads_the_same_store_counts() {
    let zip = repo_root().join("Assets/Assets.zip");
    if !assets_enabled() || !zip.is_file() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let assets = WorldGenAssets::load(&zip).expect("load worldgen stores from zip");
    assert_eq!(assets.counts().total(), 6207);
    assert_eq!(
        assets.default_world().expect("default world").zones.len(),
        28
    );
}

#[test]
fn zone_color_and_unique_membership_values_are_validated() {
    let pack = minimal_pack("zone-colors");
    write_file(
        &pack.0,
        "Server/WorldGen/Zones/Zone1.json",
        &json!({
            "SeedName": "Zone1",
            "CaveConfig": "Cave1",
            "Worlds": [{
                "World": "Default",
                "Order": 0,
                "ConvertedPin": true,
                "Colors": [
                    {"Color": "#00ff00", "Rank": 0, "ConvertedPin": true},
                    {"Color": "#00FF00", "Rank": 1, "ConvertedPin": true},
                    {"Color": "#12345", "Rank": 2, "ConvertedPin": true}
                ],
                "UniqueZones": [
                    {"Color": "#ff0000", "ParentColors": [], "Radius": 1, "Padding": 0},
                    {"Color": "#ff0000", "ParentColors": [], "Radius": 1, "Padding": 0}
                ]
            }],
            "BiomeGenerator": {"GridGenerator": {"Scale": 0.1, "Jitter": 0.1}}
        }),
    );
    let assets = WorldGenAssets::load(&pack.0).expect("load");
    let diagnostics = assets.validate(None);
    let codes: Vec<&str> = diagnostics
        .issues()
        .iter()
        .map(|issue| issue.code)
        .collect();
    assert!(codes.contains(&"WG-COLOR-DUPLICATE"), "{diagnostics:?}");
    assert!(codes.contains(&"WG-COLOR-INVALID"), "{diagnostics:?}");
    assert!(codes.contains(&"WG-UNIQUE-DUPLICATE"), "{diagnostics:?}");
}
