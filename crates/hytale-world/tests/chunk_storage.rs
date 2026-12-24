//! Java-written world storage fixture: BSON chunk documents in real
//! `IndexedStorage` region files.
//!
//! Reference data: `testdata/golden/server/storage/java-world/`, produced by
//! `tools/java-dumper/run-storage.sh` (`StorageDumper`). The same seed-0
//! chunks as the chunk-packet goldens are generated in Rust, converted into the
//! runtime model, and compared field by field with the Java document decoded
//! through [`ChunkCodec`].

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use bson::{Bson, Document};
use hytale_assets::registry::AssetRegistry;
use hytale_assets::AssetPack;
use hytale_world::chunk::column::{ChunkColumn, Heightmap, SECTION_COUNT};
use hytale_world::chunk::palette::NameLookup;
use hytale_world::chunk::storage::{
    chunk_blob_index, region_file_name, ChunkCodec, RegionFile, BLOCK_CHUNK_VERSION,
    BLOCK_SECTION_VERSION,
};
use hytale_world::registry::registries_from_assets;
use serde_json::Value;
use worldgen_hytale::chunk::chunk_generator::ChunkGenerator;
use worldgen_hytale::chunk::chunk_generator_execution::ChunkGeneratorExecution;
use worldgen_hytale::chunk::chunk_generator_resource::ChunkGeneratorResource;
use worldgen_model::registry::Registries;

const GOLDEN_DIR: &str = "../../testdata/golden/server/storage/java-world";
const SEED: i32 = 0;

/// Name lookup over the golden registry dump.
///
/// The world generator still resolves its block ids from `registries.json`, so
/// the fixture comparison must use the same id table as the generated chunk.
struct GoldenLookup<'a> {
    registries: &'a Registries,
    store: GoldenStore,
}

#[derive(Clone, Copy)]
enum GoldenStore {
    Blocks,
    Fluids,
    Environments,
}

impl NameLookup for GoldenLookup<'_> {
    fn name_of(&self, id: i32) -> Option<&str> {
        match self.store {
            GoldenStore::Blocks => self.registries.blocks.name(id),
            GoldenStore::Fluids => self.registries.fluids.name(id),
            GoldenStore::Environments => self.registries.environments.name(id),
        }
    }

    fn id_of(&self, name: &str) -> Option<i32> {
        match self.store {
            GoldenStore::Blocks => self.registries.blocks.index_of(name),
            GoldenStore::Fluids => self.registries.fluids.index_of(name),
            GoldenStore::Environments => self.registries.environments.index_of(name),
        }
    }
}

fn manifest_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn golden_dir() -> PathBuf {
    manifest_root().join(GOLDEN_DIR)
}

fn assets_available() -> bool {
    if matches!(
        std::env::var("HYTALE_TEST_ASSETS").as_deref(),
        Ok("0" | "false" | "off")
    ) {
        return false;
    }
    manifest_root().join("../../Assets/Assets.zip").is_file()
}

fn load_registry() -> AssetRegistry {
    let pack = AssetPack::open(manifest_root().join("../../Assets/Assets.zip"))
        .expect("open the base-game pack");
    AssetRegistry::load_p0(&pack).expect("load the P0 asset registry")
}

fn default_world() -> Rc<ChunkGenerator> {
    let root = manifest_root().join("../../testdata/legacy/build258/Default");
    let config = worldgen_hytale::world_gen_config::WorldGenConfig::new(
        root,
        "Default".to_string(),
        "0.0.0".to_string(),
    );
    let loader =
        worldgen_hytale::loader::chunk_generator_json_loader::ChunkGeneratorJsonLoader::new(
            procedural::json::SeedString::new("ChunkGenerator"),
            config,
        );
    loader.load()
}

fn generate_chunk(
    generator: &Rc<ChunkGenerator>,
    registries: &Rc<Registries>,
    x: i32,
    z: i32,
) -> ChunkColumn {
    let chunk = worldgen_model::chunk::GeneratedChunk::with_coordinates(
        hytale_math::chunk_util::index_chunk(x, z),
        x,
        z,
    );
    let mut execution = ChunkGeneratorExecution::with_registry(
        SEED,
        Rc::clone(generator),
        chunk,
        Rc::clone(registries),
    );
    let mut resource = ChunkGeneratorResource::new();
    execution.execute(SEED, &mut resource);
    ChunkColumn::from_generated_chunk_with_registries(execution.get_chunk(), registries)
        .expect("convert the generated chunk")
}

#[test]
fn java_world_region_decodes_to_the_generated_column() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let golden = golden_dir();
    let manifest: Value = serde_json::from_str(
        &std::fs::read_to_string(golden.join("manifest.json")).expect("read the storage manifest"),
    )
    .expect("parse the storage manifest");

    let registries = Rc::new(Registries::load());
    let generator = default_world();
    let blocks = GoldenLookup {
        registries: &registries,
        store: GoldenStore::Blocks,
    };
    let fluids = GoldenLookup {
        registries: &registries,
        store: GoldenStore::Fluids,
    };
    let environments = GoldenLookup {
        registries: &registries,
        store: GoldenStore::Environments,
    };
    let codec = ChunkCodec::from_lookups(&blocks, &fluids, &environments);

    let mut regions: BTreeMap<String, RegionFile> = BTreeMap::new();
    let mut compared = 0usize;

    for entry in manifest["chunks"].as_array().expect("chunks array") {
        let chunk_x = entry["chunk"][0].as_i64().expect("chunk x") as i32;
        let chunk_z = entry["chunk"][1].as_i64().expect("chunk z") as i32;
        let region_name = entry["region"].as_str().expect("region name").to_string();
        let index = entry["index"].as_u64().expect("blob index") as u32;
        assert_eq!(index, chunk_blob_index(chunk_x, chunk_z));

        let region = regions.entry(region_name.clone()).or_insert_with(|| {
            let path = golden.join("chunks").join(&region_name);
            RegionFile::open_read_only(&path).expect("open the Java region file")
        });
        let bytes = region
            .read_chunk(chunk_x, chunk_z)
            .expect("read the chunk document")
            .unwrap_or_else(|| {
                panic!("chunk ({chunk_x}, {chunk_z}) is missing from {region_name}")
            });

        let decoded = codec
            .decode(&bytes)
            .unwrap_or_else(|error| panic!("decode the Java chunk: {error}"));
        let generated = generate_chunk(&generator, &registries, chunk_x, chunk_z);

        compare_columns(chunk_x, chunk_z, &decoded, &generated);
        compared += 1;
    }

    assert_eq!(compared, 2);
}

fn compare_columns(chunk_x: i32, chunk_z: i32, decoded: &ChunkColumn, generated: &ChunkColumn) {
    for y in 0..(SECTION_COUNT as i32 * 32) {
        for z in 0..32 {
            for x in 0..32 {
                assert_eq!(
                    decoded.get_block(x, y, z),
                    generated.get_block(x, y, z),
                    "block ({x}, {y}, {z}) in chunk ({chunk_x}, {chunk_z})"
                );
                assert_eq!(
                    decoded.get_filler(x, y, z),
                    generated.get_filler(x, y, z),
                    "filler ({x}, {y}, {z}) in chunk ({chunk_x}, {chunk_z})"
                );
                assert_eq!(
                    decoded.get_rotation(x, y, z),
                    generated.get_rotation(x, y, z),
                    "rotation ({x}, {y}, {z}) in chunk ({chunk_x}, {chunk_z})"
                );
                assert_eq!(
                    decoded.get_fluid_id(x, y, z),
                    generated.get_fluid_id(x, y, z),
                    "fluid ({x}, {y}, {z}) in chunk ({chunk_x}, {chunk_z})"
                );
                assert_eq!(
                    decoded.get_fluid_level(x, y, z),
                    generated.get_fluid_level(x, y, z),
                    "fluid level ({x}, {y}, {z}) in chunk ({chunk_x}, {chunk_z})"
                );
                assert_eq!(
                    decoded.get_environment(x, y, z),
                    generated.get_environment(x, y, z),
                    "environment ({x}, {y}, {z}) in chunk ({chunk_x}, {chunk_z})"
                );
            }
        }
    }

    for z in 0..32 {
        for x in 0..32 {
            assert_eq!(
                decoded.tint(x, z),
                generated.tint(x, z),
                "tint ({x}, {z}) in chunk ({chunk_x}, {chunk_z})"
            );
        }
    }

    let (Some(decoded_heights), Some(generated_heights)) = (
        decoded.heightmap().serialize_to_ints(),
        generated.heightmap().serialize_to_ints(),
    ) else {
        panic!("both heightmaps are legacy");
    };
    let mut diffs = Vec::new();
    for (index, (decoded, generated)) in decoded_heights.iter().zip(&generated_heights).enumerate()
    {
        if decoded != generated {
            diffs.push((index, *decoded, *generated));
        }
    }
    assert!(
        diffs.is_empty(),
        "chunk ({chunk_x}, {chunk_z}) heightmap differences: {} of {} (first 8: {diffs:?}); blocks 31,31: {:?}",
        diffs.len(),
        decoded_heights.len(),
        (0..320).map(|y| (y, generated.get_block(31,y,31), decoded.get_block(31,y,31))).filter(|(_,g,d)| g != d || *g != 0 || *d != 0).collect::<Vec<_>>()
    );
    assert!(decoded.needs_physics());
}

#[test]
fn chunk_document_and_region_round_trip() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let assets = load_registry();
    let registries = Rc::new(registries_from_assets(&assets).expect("bridge the asset registry"));
    let generator = default_world();
    let codec = ChunkCodec::new(&assets);

    let (x, z) = (0, 0);
    let generated = generate_chunk(&generator, &registries, x, z);
    let bytes = codec.encode(&generated).expect("encode the chunk");
    let decoded = codec.decode(&bytes).expect("decode the chunk");
    // A generated palette's table order is not preserved across a load (Java's
    // deserialized palettes rebuild the fastutil map with its default sizing),
    // so compare the second cycle, which is the steady state of a saved world.
    let first_resave = codec.encode(&decoded).expect("re-encode the chunk");
    let reloaded = codec.decode(&first_resave).expect("decode the resave");
    let second_resave = codec.encode(&reloaded).expect("re-encode the reload");
    assert_eq!(first_resave, second_resave, "resave is stable");

    let dir = std::env::temp_dir().join(format!("hytale-region-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("chunks")).unwrap();
    let path = dir.join("chunks").join(region_file_name(0, 0));
    {
        let mut region = RegionFile::open(&path).expect("create the region");
        region.write_chunk(x, z, &bytes).expect("write the chunk");
        region.flush().expect("flush");
    }
    {
        let mut region = RegionFile::open(&path).expect("reopen the region");
        let stored = region.read_chunk(x, z).expect("read").expect("present");
        assert_eq!(stored, bytes);
        region.remove_chunk(x, z).expect("remove");
        assert!(region.read_chunk(x, z).expect("read").is_none());
    }
    std::fs::remove_dir_all(dir).ok();
}

const BUILD299_DIR: &str = "../../testdata/golden/server/storage/java-world-299";

fn build299_dir() -> PathBuf {
    manifest_root().join(BUILD299_DIR)
}

fn fixture_entry<'a>(manifest: &'a Value, kind: &str) -> &'a Value {
    manifest["chunks"]
        .as_array()
        .expect("chunks array")
        .iter()
        .find(|entry| entry["kind"].as_str() == Some(kind))
        .unwrap_or_else(|| panic!("missing fixture kind {kind}"))
}

fn read_fixture_chunk(
    dir: &std::path::Path,
    manifest: &Value,
    kind: &str,
    codec: &ChunkCodec<'_>,
) -> (i32, i32, Vec<u8>, ChunkColumn) {
    let entry = fixture_entry(manifest, kind);
    let x = entry["chunk"][0].as_i64().expect("chunk x") as i32;
    let z = entry["chunk"][1].as_i64().expect("chunk z") as i32;
    let region_name = entry["region"].as_str().expect("region name");
    let path = dir.join("chunks").join(region_name);
    let mut region = RegionFile::open_read_only(&path).expect("open region file");
    let bytes = region
        .read_chunk(x, z)
        .expect("read chunk")
        .expect("chunk blob present");
    let column = codec.decode_at(&bytes, x, z).expect("decode chunk");
    (x, z, bytes, column)
}

fn parse_doc(bytes: &[u8]) -> Document {
    Document::from_reader(bytes).expect("parse BSON")
}

fn components(doc: &Document) -> &Document {
    doc.get_document("Components")
        .expect("root Components document")
}

fn sections(doc: &Document) -> &[Bson] {
    components(doc)
        .get_document("ChunkColumn")
        .expect("ChunkColumn")
        .get_array("Sections")
        .expect("Sections array")
}

fn section_components(doc: &Document, index: usize) -> &Document {
    sections(doc)[index]
        .as_document()
        .expect("section holder")
        .get_document("Components")
        .expect("section Components")
}

fn parse_uuid_bytes(value: &str) -> Vec<u8> {
    let hex = value
        .chars()
        .filter(|character| *character != '-')
        .collect::<String>();
    hex.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn entity_uuid_bytes(holder: &Document) -> Vec<u8> {
    match holder
        .get_document("Components")
        .expect("entity Components")
        .get_document("UUID")
        .expect("UUID component")
        .get("UUID")
    {
        Some(Bson::Binary(binary)) => binary.bytes.clone(),
        other => panic!("UUID is not binary: {other:?}"),
    }
}

fn section_entity_uuids(doc: &Document, index: usize) -> Vec<Vec<u8>> {
    section_components(doc, index)
        .get_document("Entity")
        .expect("Entity component")
        .get_array("Entities")
        .expect("Entities array")
        .iter()
        .map(|value| entity_uuid_bytes(value.as_document().expect("entity holder")))
        .collect()
}

fn assert_block_chunk_and_section_versions(doc: &Document) {
    let block_chunk = components(doc)
        .get_document("BlockChunk")
        .expect("BlockChunk");
    assert_eq!(
        block_chunk.get_i32("Version").expect("BlockChunk.Version"),
        BLOCK_CHUNK_VERSION
    );
    for (index, value) in sections(doc).iter().enumerate() {
        let Bson::Document(holder) = value else {
            continue;
        };
        let section = holder
            .get_document("Components")
            .expect("section Components");
        let Some(Bson::Document(block)) = section.get("Block") else {
            continue;
        };
        assert_eq!(
            block.get_i32("Version").expect("Block.Version"),
            BLOCK_SECTION_VERSION,
            "section {index} Block version"
        );
    }
}

#[test]
fn build299_modern_fixture_round_trips_opaque_section_components() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let dir = build299_dir();
    let manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).unwrap())
            .expect("parse manifest");
    let registries = Rc::new(Registries::load());
    let blocks = GoldenLookup {
        registries: &registries,
        store: GoldenStore::Blocks,
    };
    let fluids = GoldenLookup {
        registries: &registries,
        store: GoldenStore::Fluids,
    };
    let environments = GoldenLookup {
        registries: &registries,
        store: GoldenStore::Environments,
    };
    let codec = ChunkCodec::from_lookups(&blocks, &fluids, &environments);
    let (x, z, bytes, column) = read_fixture_chunk(&dir, &manifest, "modern", &codec);
    assert_eq!((x, z), (2, 3));
    assert!(!column.flags().needs_format_rewrite);
    assert!(column.migrated_legacy_keys().is_empty());

    let rock_stone = registries
        .blocks
        .index_of("Rock_Stone")
        .expect("Rock_Stone id");
    let water = registries
        .fluids
        .index_of("Water_Source")
        .expect("Water_Source id");
    assert_eq!(column.get_block(2, 3, 4), rock_stone);
    assert_eq!(column.get_fluid_id(1, 2, 3), water);
    assert_eq!(column.get_fluid_level(1, 2, 3), 4);
    assert_eq!(column.tint(3, 5), 0x1234_5678);

    let Heightmap::Tree(tree) = column.heightmap() else {
        panic!("modern fixture must use a Tree heightmap");
    };
    assert_eq!(tree.top_values.len(), 1024);
    assert_eq!(tree.top_values[0], 10);
    assert_eq!(tree.top_values[1023], 17);
    assert_eq!(tree.collision_tops[0], 11);
    assert_eq!(tree.estimated_tops.len(), 16);
    assert_eq!(tree.estimated_tops[0] & 1, 1);
    assert_eq!(tree.estimated_tops[15] as u64, 1u64 << 63);
    assert_eq!(tree.estimated_collision_tops.len(), 15);
    assert_ne!(tree.estimated_collision_tops[0] & (1 << 5), 0);
    assert_ne!(tree.estimated_collision_tops[14] & (1 << 4), 0);

    let original_doc = parse_doc(&bytes);
    assert_block_chunk_and_section_versions(&original_doc);
    let entity_a = parse_uuid_bytes("00000000-0000-0000-0000-0000000000a1");
    let entity_b = parse_uuid_bytes("00000000-0000-0000-0000-0000000000b2");
    assert_eq!(
        section_entity_uuids(&original_doc, 2),
        vec![entity_a.clone(), entity_b.clone()]
    );
    assert!(section_components(&original_doc, 4)
        .get_document("BlockComponent")
        .expect("BlockComponent")
        .get_document("Blocks")
        .expect("Blocks")
        .contains_key("5350"));
    assert!(section_components(&original_doc, 5).contains_key("PendingSpawn"));

    let encoded = codec.encode(&column).expect("encode modern fixture");
    let encoded_doc = parse_doc(&encoded);
    assert_block_chunk_and_section_versions(&encoded_doc);
    for (index, key) in [
        (2usize, "Entity"),
        (4, "BlockComponent"),
        (5, "PendingSpawn"),
    ] {
        assert_eq!(
            section_components(&original_doc, index).get(key),
            section_components(&encoded_doc, index).get(key),
            "opaque section component {key} in section {index}"
        );
    }
    let decoded = codec
        .decode_at(&encoded, x, z)
        .expect("decode modern re-encode");
    assert_eq!(decoded.heightmap(), column.heightmap());
    assert_eq!(decoded.get_block(2, 3, 4), rock_stone);
    assert_eq!(decoded.tint(3, 5), 0x1234_5678);
    assert_eq!(
        section_entity_uuids(&encoded_doc, 2),
        vec![entity_a, entity_b]
    );
}

#[test]
fn build299_legacy_fixture_matches_java_splitter_output() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let dir = build299_dir();
    let manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).unwrap())
            .expect("parse manifest");
    let registries = Rc::new(Registries::load());
    let blocks = GoldenLookup {
        registries: &registries,
        store: GoldenStore::Blocks,
    };
    let fluids = GoldenLookup {
        registries: &registries,
        store: GoldenStore::Fluids,
    };
    let environments = GoldenLookup {
        registries: &registries,
        store: GoldenStore::Environments,
    };
    let codec = ChunkCodec::from_lookups(&blocks, &fluids, &environments);
    let (x, z, legacy_bytes, column) = read_fixture_chunk(&dir, &manifest, "legacy", &codec);
    assert_eq!((x, z), (-3, 2));
    assert!(column.flags().needs_format_rewrite);
    assert!(column.migrated_legacy_keys().contains("EnvironmentChunk"));
    assert!(column.migrated_legacy_keys().contains("EntityChunk"));
    assert!(column
        .migrated_legacy_keys()
        .contains("BlockComponentChunk"));

    let legacy_doc = parse_doc(&legacy_bytes);
    assert_block_chunk_and_section_versions(&legacy_doc);
    assert!(components(&legacy_doc).contains_key("EnvironmentChunk"));
    assert!(components(&legacy_doc).contains_key("EntityChunk"));
    assert!(components(&legacy_doc).contains_key("BlockComponentChunk"));
    let raw_stored = column
        .raw_storage_document()
        .expect("raw document retained");
    for legacy_key in ["EnvironmentChunk", "EntityChunk", "BlockComponentChunk"] {
        assert!(components(raw_stored).contains_key(legacy_key));
    }
    assert!(section_components(raw_stored, 1).contains_key("Entity"));
    assert!(section_components(raw_stored, 1).contains_key("BlockComponent"));

    let default_env = registries
        .environments
        .index_of("Default")
        .expect("Default env");
    let alt_env = registries
        .environments
        .index_of("Env_Zone1_Plains")
        .expect("Env_Zone1_Plains env");
    assert_eq!(column.get_environment(0, 0, 0), alt_env);
    assert_eq!(column.get_environment(0, 31, 0), alt_env);
    assert_eq!(column.get_environment(0, 32, 0), alt_env);
    assert_eq!(column.get_environment(0, 56, 0), default_env);
    assert_eq!(column.get_environment(0, 64, 0), default_env);
    assert_eq!(column.get_environment(5, 200, 7), default_env);

    let encoded = codec
        .encode(&column)
        .expect("encode migrated legacy fixture");
    let encoded_doc = parse_doc(&encoded);
    for legacy_key in ["EnvironmentChunk", "EntityChunk", "BlockComponentChunk"] {
        assert!(
            !components(&encoded_doc).contains_key(legacy_key),
            "{legacy_key} must be omitted on rewrite"
        );
    }
    assert_block_chunk_and_section_versions(&encoded_doc);

    let new_uuid = parse_uuid_bytes("00000000-0000-0000-0000-0000000000c3");
    let conflict_uuid = parse_uuid_bytes("00000000-0000-0000-0000-0000000000d4");
    let section2_uuid = parse_uuid_bytes("00000000-0000-0000-0000-0000000000e5");
    assert_eq!(
        section_entity_uuids(&encoded_doc, 1),
        vec![conflict_uuid.clone(), new_uuid.clone()]
    );
    assert_eq!(section_entity_uuids(&encoded_doc, 2), vec![section2_uuid]);

    let existing_blocks = section_components(&legacy_doc, 1)
        .get_document("BlockComponent")
        .expect("existing BlockComponent")
        .get_document("Blocks")
        .expect("existing Blocks");
    let migrated_blocks = section_components(&encoded_doc, 1)
        .get_document("BlockComponent")
        .expect("migrated BlockComponent")
        .get_document("Blocks")
        .expect("migrated Blocks");
    assert_eq!(migrated_blocks.get("4293"), existing_blocks.get("4293"));
    let legacy_components = components(&legacy_doc)
        .get_document("BlockComponentChunk")
        .expect("BlockComponentChunk")
        .get_document("BlockComponents")
        .expect("BlockComponents");
    assert_eq!(migrated_blocks.get("13575"), legacy_components.get("46343"));
    assert_eq!(migrated_blocks.len(), 2);

    let expected_bytes = std::fs::read(dir.join("expected/legacy-migrated.bson"))
        .expect("read Java migrated expected document");
    let expected = codec
        .decode_at(&expected_bytes, x, z)
        .expect("decode Java migrated expected document");
    assert!(!expected.flags().needs_format_rewrite);
    for y in 0..320 {
        for z_local in 0..32 {
            for x_local in 0..32 {
                assert_eq!(
                    column.get_environment(x_local, y, z_local),
                    expected.get_environment(x_local, y, z_local),
                    "environment ({x_local}, {y}, {z_local})"
                );
            }
        }
    }
    for y in [0, 3, 31, 32, 40, 64, 200] {
        for z_local in [0, 3, 15, 31] {
            for x_local in [0, 2, 15, 31] {
                assert_eq!(
                    column.get_block(x_local, y, z_local),
                    expected.get_block(x_local, y, z_local),
                    "block ({x_local}, {y}, {z_local})"
                );
                assert_eq!(
                    column.get_fluid_id(x_local, y, z_local),
                    expected.get_fluid_id(x_local, y, z_local),
                    "fluid ({x_local}, {y}, {z_local})"
                );
            }
        }
    }
    assert_eq!(column.heightmap(), expected.heightmap());
    let expected_doc = parse_doc(&expected_bytes);
    assert_eq!(
        section_entity_uuids(&encoded_doc, 1),
        section_entity_uuids(&expected_doc, 1)
    );
    assert_eq!(
        section_entity_uuids(&encoded_doc, 2),
        section_entity_uuids(&expected_doc, 2)
    );
    assert_eq!(
        section_components(&encoded_doc, 1)
            .get_document("BlockComponent")
            .unwrap()
            .get_document("Blocks")
            .unwrap(),
        section_components(&expected_doc, 1)
            .get_document("BlockComponent")
            .unwrap()
            .get_document("Blocks")
            .unwrap()
    );
}

struct SyntheticNames;
impl NameLookup for SyntheticNames {
    fn name_of(&self, id: i32) -> Option<&str> {
        Some(Box::leak(format!("id_{id}").into_boxed_str()))
    }
    fn id_of(&self, name: &str) -> Option<i32> {
        name.strip_prefix("id_")?.parse().ok()
    }
}

#[test]
fn unknown_components_and_unsupported_heightmap_forms_round_trip() {
    let names = SyntheticNames;
    let codec = ChunkCodec::from_lookups(&names, &names, &names);
    let column = ChunkColumn::new(1, 2);
    let fresh = codec.encode(&column).expect("encode fresh column");
    let mut document = parse_doc(&fresh);
    let root = document
        .get_mut("Components")
        .and_then(Bson::as_document_mut)
        .expect("Components");
    root.insert(
        "CustomColumn",
        Bson::Document(bson::doc! { "Flag": true, "Count": 7 }),
    );
    let block_chunk = root
        .get_mut("BlockChunk")
        .and_then(Bson::as_document_mut)
        .expect("BlockChunk");
    block_chunk.insert("Extra", Bson::String("keep".to_string()));
    let sections = root
        .get_mut("ChunkColumn")
        .and_then(Bson::as_document_mut)
        .and_then(|column| column.get_mut("Sections"))
        .and_then(Bson::as_array_mut)
        .expect("Sections");
    let section0 = sections[0]
        .as_document_mut()
        .and_then(|holder| holder.get_mut("Components"))
        .and_then(Bson::as_document_mut)
        .expect("section 0 Components");
    section0.insert(
        "CustomSection",
        Bson::Document(bson::doc! { "Nested": { "A": 1 }, "Data": Bson::Binary(bson::Binary { subtype: bson::spec::BinarySubtype::Generic, bytes: vec![1, 2, 3] }) }),
    );
    let future_heightmap = bson::doc! { "Id": "Future", "Foo": 42, "Bar": [1, 2] };
    root.get_mut("HeightmapColumn")
        .and_then(Bson::as_document_mut)
        .expect("HeightmapColumn")
        .insert("Heightmap", Bson::Document(future_heightmap.clone()));
    let mut bytes = Vec::new();
    document
        .to_writer(&mut bytes)
        .expect("serialize synthetic doc");

    let decoded = codec
        .decode_at(&bytes, 1, 2)
        .expect("decode synthetic column");
    assert_eq!(
        decoded.heightmap(),
        &Heightmap::Raw(future_heightmap.clone())
    );
    let reencoded = codec.encode(&decoded).expect("re-encode synthetic column");
    let output = parse_doc(&reencoded);
    assert_eq!(
        components(&output).get("CustomColumn"),
        Some(&Bson::Document(bson::doc! { "Flag": true, "Count": 7 }))
    );
    assert_eq!(
        components(&output)
            .get_document("BlockChunk")
            .unwrap()
            .get("Extra"),
        Some(&Bson::String("keep".to_string()))
    );
    assert_eq!(
        section_components(&output, 0).get("CustomSection"),
        Some(&Bson::Document(
            bson::doc! { "Nested": { "A": 1 }, "Data": Bson::Binary(bson::Binary { subtype: bson::spec::BinarySubtype::Generic, bytes: vec![1, 2, 3] }) }
        ))
    );
    assert_eq!(
        components(&output)
            .get_document("HeightmapColumn")
            .unwrap()
            .get_document("Heightmap")
            .unwrap(),
        &future_heightmap
    );
    let reloaded = codec
        .decode_at(&reencoded, 1, 2)
        .expect("decode synthetic output");
    assert_eq!(reloaded.heightmap(), decoded.heightmap());
}

#[test]
fn tree_heightmap_empty_estimate_fields_are_omitted_and_round_trip() {
    let names = SyntheticNames;
    let codec = ChunkCodec::from_lookups(&names, &names, &names);
    let mut column = ChunkColumn::new(4, 5);
    let mut tree = hytale_world::chunk::TreeHeightmap::new();
    tree.top_values[0] = 12;
    tree.collision_tops[1023] = 99;
    column.set_heightmap(Heightmap::Tree(tree.clone()));
    let bytes = codec.encode(&column).expect("encode tree heightmap");
    let document = parse_doc(&bytes);
    let hm = components(&document)
        .get_document("HeightmapColumn")
        .unwrap()
        .get_document("Heightmap")
        .unwrap();
    assert_eq!(hm.get_str("Id").unwrap(), "Tree");
    assert!(!hm.contains_key("EstimatedTops"));
    assert!(!hm.contains_key("EstimatedCollisionTops"));
    let decoded = codec
        .decode_at(&bytes, 4, 5)
        .expect("decode tree heightmap");
    assert_eq!(decoded.heightmap(), &Heightmap::Tree(tree.clone()));

    tree.estimated_tops = vec![1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, i64::MIN];
    tree.estimated_collision_tops = vec![0x10];
    column.set_heightmap(Heightmap::Tree(tree));
    let bytes = codec.encode(&column).expect("encode tree estimates");
    let document = parse_doc(&bytes);
    let hm = components(&document)
        .get_document("HeightmapColumn")
        .unwrap()
        .get_document("Heightmap")
        .unwrap();
    assert_eq!(hm.get_array("EstimatedTops").unwrap().len(), 16);
    assert_eq!(hm.get_array("EstimatedCollisionTops").unwrap().len(), 1);
    let decoded = codec
        .decode_at(&bytes, 4, 5)
        .expect("decode tree estimates");
    let Heightmap::Tree(tree) = decoded.heightmap() else {
        panic!("tree");
    };
    assert_eq!(tree.estimated_tops.len(), 16);
    assert_eq!(tree.estimated_collision_tops, vec![0x10]);
}
