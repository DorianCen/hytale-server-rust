use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use worldgen_hytale::assets::{
    build_world_generator, build_world_generator_with_options, HytaleAssetsWorldGenProvider,
    RuntimeBuildOptions, WorldGenAssets,
};
use worldgen_hytale::chunk::chunk_generator_resource::ChunkGeneratorResource;
use worldgen_hytale::world_gen::{generate_chunk, WorldGenRequest};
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
        "hytale-worldgen-runtime-{}-{nonce}-{name}",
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

fn edit_json(root: &Path, relative: &str, edit: impl FnOnce(&mut Value)) {
    let path = root.join(relative);
    let bytes = std::fs::read(&path).expect("read JSON");
    let mut value: Value = serde_json::from_slice(&bytes).expect("parse JSON");
    edit(&mut value);
    write_file(root, relative, &value);
}

fn synthetic_pack(name: &str) -> TempPack {
    let pack = temp_pack(name);
    let root = &pack.0;
    write_file(
        root,
        "Server/WorldGen/Worlds/Default.json",
        &json!({
            "Width": 1,
            "Height": 1,
            "OffsetX": 0,
            "OffsetY": 0,
            "Randomizer": {"Generators": []},
            "Masks": [{"Weight": 1.0, "Mask": {"Type": "ClimateMask", "Asset": "Mask1"}}],
            "ZonePattern": {"Scale": 0.0001, "Jitter": 0.0, "Randomizer": {"Generators": []}}
        }),
    );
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
            "BiomeGenerator": {"GridGenerator": {"Scale": 0.01, "Jitter": 0.1}},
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
            "TerrainHeightThreshold": {"Type": "Basic", "Positions": [0, 1], "Values": [1, 1]},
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
                "Max": [512]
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
                "Blocks": [{"SeedIndex": 0, "Block": "Rock_Stone", "Weight": 1.0}],
                "Density": 1.0
            }]
        }),
    );
    write_file(
        root,
        "Server/WorldGen/PrefabPatterns/Pattern1.json",
        &json!({
            "GridGenerator": {"Scale": 0.001, "Jitter": 0.1},
            "Biomes": [{
                "Biome": "Biome1",
                "Order": 0,
                "ConvertedPin": true,
                "SeedIndex": 0,
                "Prefabs": [{"SeedIndex": 0, "Prefab": "Test.Prefab", "Weight": 1.0}]
            }]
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
        &json!({"Type": "CONSTANT", "Value": 0.0, "Seed": "Test"}),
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
            "Climate": {
                "FadeMode": "CHILDREN",
                "FadeRadius": 50.0,
                "FadeDistance": 100.0,
                "Climates": [{
                    "Name": "Zone 1",
                    "Color": {"Land": "#00ff00", "Shore": "#00ff00", "Ocean": "#00ff00", "ShallowOcean": "#00ff00"},
                    "Points": [{"Temperature": 0.5, "Intensity": 0.5}],
                    "Children": []
                }]
            }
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
        &json!({
            "version": 8,
            "blockIdVersion": 11,
            "anchorX": 0,
            "anchorY": 0,
            "anchorZ": 0,
            "blocks": []
        }),
    );
    pack
}

#[test]
fn synthetic_minimal_pack_builds_and_generates() {
    let pack = synthetic_pack("minimal");
    let assets = WorldGenAssets::load(&pack.0).expect("load synthetic pack");
    let diagnostics = assets.validate(None);
    assert!(diagnostics.is_valid(), "{diagnostics:?}");
    let registries = Rc::new(Registries::load());
    let built = build_world_generator(&assets, Rc::clone(&registries), "Default")
        .expect("build runtime generator");
    assert_eq!(built.world.zones, vec!["Zone1".to_string()]);
    assert_eq!(built.world.biomes, vec!["Biome1".to_string()]);
    let mut resource = ChunkGeneratorResource::new();
    let request = WorldGenRequest::new(12345, 0, 0);
    let result = generate_chunk(&built.generator, registries, &mut resource, &request)
        .expect("generate chunk");
    assert_eq!((result.chunk.get_x(), result.chunk.get_z()), (0, 0));
}

#[test]
fn unknown_world_key_reports_the_provider_error_and_suggestion() {
    let pack = synthetic_pack("unknown-world");
    let assets = WorldGenAssets::load(&pack.0).expect("load synthetic pack");
    let registries = Rc::new(Registries::load());
    let error = build_world_generator(&assets, registries, "default")
        .err()
        .expect("unknown world key must fail");
    let message = error.to_string();
    assert!(
        message
            .contains("WorldGenWorld asset 'default' was not found for the HytaleAssets provider."),
        "{message}"
    );
    assert!(message.contains("Did you mean 'Default'?"), "{message}");
}

#[test]
fn synthetic_diagnostics_match_java_error_variants() {
    // WG-COLOR-UNCLAIMED
    let pack = synthetic_pack("unclaimed-color");
    edit_json(
        &pack.0,
        "Server/WorldGen/ClimateMasks/Mask1.json",
        |value| {
            for field in ["Land", "Shore", "Ocean", "ShallowOcean"] {
                value["Climate"]["Climates"][0]["Color"][field] = json!("#ff0000");
            }
        },
    );
    let assets = WorldGenAssets::load(&pack.0).expect("load unclaimed pack");
    let registries = Rc::new(Registries::load());
    let message = build_world_generator(&assets, Rc::clone(&registries), "Default")
        .err()
        .expect("unclaimed color must fail")
        .to_string();
    assert!(
        message.contains(
            "WG-COLOR-UNCLAIMED: World 'Default' selected mask emits color '#ff0000' but no active zone claims it. Generator build is refused to preserve legacy behavior."
        ),
        "{message}"
    );

    // WG-WORLD-FIELD-RETIRED
    let pack = synthetic_pack("retired-world-field");
    edit_json(&pack.0, "Server/WorldGen/Worlds/Default.json", |value| {
        value["ContentConfig"] = json!({});
    });
    let assets = WorldGenAssets::load(&pack.0).expect("load retired world pack");
    let message = build_world_generator(&assets, Rc::clone(&registries), "Default")
        .err()
        .expect("retired world field must fail")
        .to_string();
    assert!(
        message.contains("WG-WORLD-FIELD-RETIRED: WorldGenWorldAsset 'Default' field 'ContentConfig' is retired."),
        "{message}"
    );

    // WG-BIOME-FIELD-RETIRED
    let pack = synthetic_pack("retired-biome-field");
    edit_json(&pack.0, "Server/WorldGen/Biomes/Biome1.json", |value| {
        value["Layers"]["Static"] = json!([]);
    });
    let assets = WorldGenAssets::load(&pack.0).expect("load retired biome pack");
    let message = build_world_generator(&assets, Rc::clone(&registries), "Default")
        .err()
        .expect("retired biome field must fail")
        .to_string();
    assert!(
        message.contains(
            "WG-BIOME-FIELD-RETIRED: WorldGenBiomeAsset 'Biome1' field 'Layers.Static' is retired."
        ),
        "{message}"
    );

    // WG-PREFAB-CATEGORY-UNSUPPORTED
    let pack = synthetic_pack("category");
    edit_json(
        &pack.0,
        "Server/WorldGen/PrefabPatterns/Pattern1.json",
        |value| {
            value["Category"] = json!("CustomCategory");
        },
    );
    let assets = WorldGenAssets::load(&pack.0).expect("load category pack");
    let message = build_world_generator(&assets, Rc::clone(&registries), "Default")
        .err()
        .expect("unknown category must fail")
        .to_string();
    assert!(
        message.contains(
            "WG-PREFAB-CATEGORY-UNSUPPORTED: Asset-backed world generation cannot resolve prefab Category 'CustomCategory'."
        ),
        "{message}"
    );

    // Missing prefab selection → WG-ASSET-INVALID, not a panic.
    let pack = synthetic_pack("missing-prefab");
    std::fs::remove_file(pack.0.join("Server/Prefabs/Test/Prefab.prefab.json"))
        .expect("remove prefab");
    let assets = WorldGenAssets::load(&pack.0).expect("load missing prefab pack");
    let message = build_world_generator(&assets, registries, "Default")
        .err()
        .expect("missing prefab must fail")
        .to_string();
    assert!(message.contains("WG-ASSET-INVALID"), "{message}");
    assert!(
        message.contains("Prefab selection does not exist: Test.Prefab"),
        "{message}"
    );
}

#[test]
fn runtime_build_options_override_the_prefab_root() {
    let pack = synthetic_pack("options-pack");
    std::fs::remove_file(pack.0.join("Server/Prefabs/Test/Prefab.prefab.json"))
        .expect("remove prefab from asset pack");
    let external = temp_pack("options-prefabs");
    write_file(
        &external.0,
        "Server/Prefabs/Test/Prefab.prefab.json",
        &json!({
            "version": 8,
            "blockIdVersion": 11,
            "anchorX": 0,
            "anchorY": 0,
            "anchorZ": 0,
            "blocks": []
        }),
    );
    let assets = WorldGenAssets::load(&pack.0).expect("load synthetic pack");
    let registries = Rc::new(Registries::load());
    let error = build_world_generator(&assets, Rc::clone(&registries), "Default")
        .err()
        .expect("pack without prefabs must fail with default options");
    assert!(
        error
            .to_string()
            .contains("Prefab selection does not exist: Test.Prefab"),
        "{error}"
    );
    let built = build_world_generator_with_options(
        &assets,
        Rc::clone(&registries),
        "Default",
        RuntimeBuildOptions {
            assets_root: Some(external.0.clone()),
        },
    )
    .expect("build with external prefab root");
    let mut resource = ChunkGeneratorResource::new();
    let request = WorldGenRequest::new(7, 0, 0);
    let result = generate_chunk(&built.generator, registries, &mut resource, &request)
        .expect("generate chunk with external prefabs");
    assert_eq!((result.chunk.get_x(), result.chunk.get_z()), (0, 0));
}

#[test]
fn flat_and_void_worlds_build_and_generate() {
    let root = repo_root().join("Assets/extracted");
    if !assets_enabled() || !root.is_dir() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let assets = WorldGenAssets::load(&root).expect("load worldgen stores");
    let registries = Rc::new(Registries::load());
    for world_key in ["Flat", "Void"] {
        let built = build_world_generator(&assets, Rc::clone(&registries), world_key)
            .unwrap_or_else(|error| panic!("build {world_key}: {error}"));
        let mut resource = ChunkGeneratorResource::new();
        let request = WorldGenRequest::new(0, 0, 0);
        let result = generate_chunk(
            &built.generator,
            Rc::clone(&registries),
            &mut resource,
            &request,
        )
        .unwrap_or_else(|error| panic!("generate {world_key}: {error}"));
        assert_eq!((result.chunk.get_x(), result.chunk.get_z()), (0, 0));
    }
}

#[test]
fn synthetic_zip_pack_extracts_and_builds() {
    use std::process::Command;
    if Command::new("zip").arg("-v").output().is_err() {
        eprintln!("zip unavailable");
        return;
    }
    let source = synthetic_pack("zip-src");
    let archive_dir = temp_pack("zip-arc");
    let archive = archive_dir.0.join("pack.zip");
    let status = Command::new("zip")
        .arg("-qr")
        .arg(&archive)
        .arg(".")
        .current_dir(&source.0)
        .status()
        .expect("run zip");
    assert!(status.success());
    let assets = WorldGenAssets::load(&archive).expect("load synthetic zip");
    let registries = Rc::new(Registries::load());
    let built = build_world_generator(&assets, Rc::clone(&registries), "Default")
        .expect("build from synthetic zip (extracting prefabs)");
    let mut resource = ChunkGeneratorResource::new();
    let request = WorldGenRequest::new(3, 0, 0);
    let result = generate_chunk(&built.generator, registries, &mut resource, &request)
        .expect("generate from synthetic zip");
    assert_eq!((result.chunk.get_x(), result.chunk.get_z()), (0, 0));
}

#[test]
fn zip_pack_builds_and_generates_default_world() {
    let zip = repo_root().join("Assets/Assets.zip");
    let prefabs = repo_root().join("Assets/extracted/Server/Prefabs");
    if !assets_enabled() || !zip.is_file() || !prefabs.is_dir() {
        eprintln!(
            "the base-game zip pack or extracted prefabs are not available — the test is skipped"
        );
        return;
    }
    let assets = WorldGenAssets::load(&zip).expect("load worldgen stores from zip");
    let registries = Rc::new(Registries::load());
    let built = build_world_generator(&assets, Rc::clone(&registries), "Default")
        .expect("build Default runtime generator from zip");
    assert_eq!(built.world.zones.len(), 28);
    let mut resource = ChunkGeneratorResource::new();
    let request = WorldGenRequest::new(0, 0, 0);
    let result = generate_chunk(&built.generator, registries, &mut resource, &request)
        .expect("generate Default chunk from zip");
    assert_eq!((result.chunk.get_x(), result.chunk.get_z()), (0, 0));
}

#[test]
fn default_world_builds_and_generates() {
    let root = repo_root().join("Assets/extracted");
    if !assets_enabled() || !root.is_dir() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let assets = WorldGenAssets::load(&root).expect("load worldgen stores");
    let registries = Rc::new(Registries::load());
    let built = build_world_generator(&assets, Rc::clone(&registries), "Default")
        .expect("build Default runtime generator");
    assert_eq!(built.world.zones.len(), 28);
    assert_eq!(built.world.biomes.len(), 270);
    assert_eq!(built.world.layers.len(), 290);
    assert_eq!(built.world.cave_types.len(), 124);
    let mut resource = ChunkGeneratorResource::new();
    let request = WorldGenRequest::new(0, 0, 0);
    let result = generate_chunk(&built.generator, registries, &mut resource, &request)
        .expect("generate Default chunk");
    assert_eq!((result.chunk.get_x(), result.chunk.get_z()), (0, 0));
}

#[test]
fn asset_provider_stages_installs_and_rejects_stale_candidates() {
    let pack = synthetic_pack("provider-staging");
    let provider =
        HytaleAssetsWorldGenProvider::new("Default", &pack.0, Rc::new(Registries::load()));
    let first = provider.build_candidate().expect("first candidate");
    let first_epoch = first.capture_epoch();
    let installed = std::cell::RefCell::new(Vec::<i32>::new());
    let installer = |generator: Rc<worldgen_hytale::chunk::chunk_generator::ChunkGenerator>| {
        let _ = generator;
        installed.borrow_mut().push(1);
        Ok(())
    };
    assert!(provider
        .install_candidate(first, &installer)
        .expect("install first"));
    assert_eq!(
        provider
            .get_published_build()
            .expect("published")
            .capture_epoch(),
        first_epoch
    );
    assert_eq!(installed.borrow().len(), 1);

    let second = provider.build_candidate().expect("second candidate");
    let second_epoch = second.capture_epoch();
    assert!(second_epoch > first_epoch);
    assert!(provider
        .install_candidate(second, &installer)
        .expect("install second"));
    assert_eq!(
        provider
            .get_published_build()
            .expect("published")
            .capture_epoch(),
        second_epoch
    );

    // Rebuild from a fresh snapshot at an older epoch: rejected and shut down.
    let assets = WorldGenAssets::load(&pack.0).expect("reload snapshot");
    let stale = provider
        .build_candidate_from_snapshot_at(&assets, first_epoch)
        .expect("stale candidate build");
    assert!(!provider
        .install_candidate(stale, &installer)
        .expect("stale rejected"));
    assert_eq!(
        provider
            .get_published_build()
            .expect("published")
            .capture_epoch(),
        second_epoch
    );

    // Failing installer keeps the previous published build and returns the error.
    let failing = provider.build_candidate().expect("failing candidate");
    let failing_installer = |_generator: Rc<
        worldgen_hytale::chunk::chunk_generator::ChunkGenerator,
    >| { Err("install rejected".to_string()) };
    assert_eq!(
        provider.install_candidate(failing, &failing_installer),
        Err("install rejected".to_string())
    );
    assert_eq!(
        provider
            .get_published_build()
            .expect("published")
            .capture_epoch(),
        second_epoch
    );
}
