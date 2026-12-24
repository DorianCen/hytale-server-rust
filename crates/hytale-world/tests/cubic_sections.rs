//! T85 cubic section model, arbitrary-Y storage/packets and Tree heightmap runtime.

use std::path::PathBuf;

use bson::Document;
use hytale_protocol::generated::wire::{Packet, Wire};
use hytale_protocol::generated::world::{
    SetAbsentChunks, SetChunk, SetChunkEnvironments, SetChunkHeightmap, SetColumn, SetFluids,
    UnloadChunk,
};
use hytale_protocol::io::{Reader, Writer};
use hytale_world::chunk::column::{
    ChunkColumn, ChunkFlags, Heightmap, TreeHeightmap, SECTION_COUNT,
};
use hytale_world::chunk::generation::{
    ColumnHolder, CubicWorldGen, GenerationContext, SectionHolder, WorkItem,
};
use hytale_world::chunk::palette::NameLookup;
use hytale_world::chunk::section::BlockSection;
use hytale_world::chunk::storage::ChunkCodec;
use hytale_world::chunk::stream::{unload_chunk, ChunkPacketBatch};
use hytale_world::chunk::NO_HEIGHT;
use hytale_world::world::{World, WorldStorage};

struct TestNames;

impl NameLookup for TestNames {
    fn name_of(&self, id: i32) -> Option<&str> {
        Some(Box::leak(format!("id_{id}").into_boxed_str()))
    }

    fn id_of(&self, name: &str) -> Option<i32> {
        name.strip_prefix("id_")?.parse().ok()
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "hytale-cubic-{}-{nonce}-{name}",
        std::process::id()
    ))
}

fn column_index(x: i32, z: i32) -> usize {
    ((z & 31) << 5 | (x & 31)) as usize
}

fn encode<T: Wire>(packet: &T) -> Vec<u8> {
    let mut writer = Writer::new();
    packet.encode(&mut writer).expect("encode packet");
    writer.into_inner()
}

#[test]
fn arbitrary_negative_and_high_sections_survive_storage_round_trip() {
    let dir = temp_dir("storage");
    let names = TestNames;
    let codec = ChunkCodec::from_lookups(&names, &names, &names);

    let mut column = ChunkColumn::new(-2, 5);
    column.set_block(3, -40, 4, 7, 1, 2).unwrap();
    column.set_fluid(3, -40, 4, 2, 5).unwrap();
    assert!(column.set_environment(3, -40, 4, 9));
    column.set_block(10, 400, 11, 8, 0, 0).unwrap();
    column.mark_pending_spawn(12);
    assert_eq!(column.lowest_section_y(), Some(-2));
    assert_eq!(column.highest_section_y(), Some(12));
    assert_eq!(column.section_ys().collect::<Vec<_>>(), vec![-2, 12]);

    let mut tree = TreeHeightmap::new();
    tree.set_top(3, 4, -40, false);
    tree.set_collision_top(3, 4, -39, false);
    tree.set_top(10, 11, 400, false);
    tree.set_top(0, 0, 100, true);
    column.set_heightmap(Heightmap::Tree(tree.clone()));

    {
        let mut world = World::new(WorldStorage::new(&dir));
        world.insert_chunk(column);
        assert_eq!(world.save_all(&codec).expect("save"), 1);
    }

    let mut storage = WorldStorage::new(&dir);
    let decoded = storage
        .load_chunk(&codec, -2, 5)
        .expect("load")
        .expect("present");
    assert_eq!(decoded.x(), -2);
    assert_eq!(decoded.z(), 5);
    assert_eq!(decoded.section_ys().collect::<Vec<_>>(), vec![-2, 12]);
    assert_eq!(decoded.lowest_section_y(), Some(-2));
    assert_eq!(decoded.highest_section_y(), Some(12));
    assert_eq!(decoded.get_block(3, -40, 4), 7);
    assert_eq!(decoded.get_rotation(3, -40, 4), 1);
    assert_eq!(decoded.get_filler(3, -40, 4), 2);
    assert_eq!(decoded.get_fluid_id(3, -40, 4), 2);
    assert_eq!(decoded.get_fluid_level(3, -40, 4), 5);
    assert_eq!(decoded.get_environment(3, -40, 4), 9);
    assert_eq!(decoded.get_block(10, 400, 11), 8);
    assert!(decoded.has_pending_spawn(12));
    assert!(!decoded.has_pending_spawn(-2));
    assert_eq!(decoded.heightmap(), &Heightmap::Tree(tree.clone()));
    assert_eq!(decoded.heightmap().height(3, 4), Some(-40));
    assert_eq!(decoded.heightmap().collision_height(3, 4), Some(-39));
    let Heightmap::Tree(decoded_tree) = decoded.heightmap() else {
        panic!("Tree heightmap expected");
    };
    assert!(decoded_tree.is_estimated(0, 0));
    assert!(!decoded_tree.is_estimated(3, 4));

    // The compatibility Sections array stays 10 entries while out-of-range
    // sections live in the Rust CubicSections extension.
    let encoded = codec.encode(&decoded).expect("re-encode");
    let document = Document::from_reader(encoded.as_slice()).expect("BSON");
    let column_component = document
        .get_document("Components")
        .unwrap()
        .get_document("ChunkColumn")
        .unwrap();
    assert_eq!(
        column_component.get_array("Sections").unwrap().len(),
        SECTION_COUNT
    );
    let cubic = column_component
        .get_document("CubicSections")
        .expect("CubicSections");
    assert!(cubic.contains_key("-2"));
    assert!(cubic.contains_key("12"));
    let decoded_again = codec.decode_at(&encoded, -2, 5).expect("decode again");
    assert_eq!(decoded_again.get_block(3, -40, 4), 7);
    assert_eq!(decoded_again.get_block(10, 400, 11), 8);
    assert_eq!(decoded_again.heightmap(), &Heightmap::Tree(tree.clone()));

    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn tree_heightmap_runtime_tracks_tops_estimates_and_installs() {
    let mut tree = TreeHeightmap::new();
    let mut predictions = vec![NO_HEIGHT; 1024];
    predictions[column_index(1, 2)] = 100;
    predictions[column_index(2, 2)] = 5;
    tree.seed_predictions(&predictions);
    assert_eq!(tree.top_value(1, 2), 100);
    assert!(!tree.is_estimated(1, 2));

    let mut section0 = BlockSection::new();
    section0.set_block(1, 5, 2, 7, 0, 0).unwrap();
    let classify = |block_id: i32| match block_id {
        7 => (true, true),
        8 => (true, false),
        _ => (false, false),
    };
    let span = tree
        .on_section_generated(0, &section0, classify)
        .expect("section 0 moved a top");
    assert!(tree.drain_install_top_moves().is_some());
    let _ = span;
    // (2,2)'s only source was its prediction in section 0, now superseded.
    assert_eq!(tree.top_value(2, 2), NO_HEIGHT);
    assert_eq!(tree.top_value(1, 2), 100);

    let mut section_minus1 = BlockSection::new();
    section_minus1.set_block(3, 27, 4, 7, 0, 0).unwrap();
    tree.on_section_generated(-1, &section_minus1, classify);
    assert_eq!(tree.top_value(3, 4), -5);
    assert_eq!(tree.collision_top(3, 4), -5);
    let (old, new) = tree.on_block_changed(-1, 3, -5, 4, false, false);
    assert_eq!((old, new), (-5, NO_HEIGHT));
    assert_eq!(tree.collision_top(3, 4), NO_HEIGHT);
    assert_eq!(tree.top_value(1, 2), 100);

    let mut section3 = BlockSection::new();
    section3.set_block(1, 14, 2, 7, 0, 0).unwrap();
    tree.on_section_generated(3, &section3, classify);
    // 3*32 + 14 = 110, and the prediction in section 3 is dropped.
    assert_eq!(tree.top_value(1, 2), 110);
    let (old, new) = tree.on_block_changed(3, 1, 110, 2, false, false);
    assert_eq!((old, new), (110, 5));
    assert_eq!(tree.top_value(1, 2), 5);

    let mut negative = BlockSection::new();
    negative.set_block(0, 30, 0, 7, 0, 0).unwrap();
    let span = tree
        .rebuild_from_sections([(-2, &negative)], classify)
        .expect("rebuild moved top");
    assert!(span.to_or_from_empty);
    assert_eq!(tree.top_value(0, 0), -34);
    assert_eq!(tree.collision_top(0, 0), -34);
    assert!(tree.has_section(-2));
    tree.unload_section(-2);
    assert!(!tree.has_section(-2));

    tree.set_top(4, 4, 20, true);
    assert!(tree.is_estimated(4, 4));
    assert!(tree.has_pending_resolves());
    assert_eq!(tree.pending_resolve_count(), 1);
    assert_eq!(tree.drain_pending_resolves(), vec![column_index(4, 4)]);
    tree.mark_pending_resolves(&[column_index(1, 1)]);
    assert!(!tree.drain_changed_columns().is_empty());
    assert_eq!(tree.drain_changed_columns(), Vec::<usize>::new());
}

#[test]
fn generation_boundary_reads_column_and_installs_holders() {
    struct MockGen {
        tint: i32,
    }
    impl CubicWorldGen for MockGen {
        fn generate_column(
            &self,
            _seed: i32,
            _index: i64,
            _x: i32,
            _z: i32,
        ) -> WorkItem<ColumnHolder> {
            WorkItem::completed(ColumnHolder::uniform_tint(self.tint))
        }

        fn generate_section(
            &self,
            _seed: i32,
            _x: i32,
            y: i32,
            _z: i32,
            context: &GenerationContext<'_>,
        ) -> WorkItem<SectionHolder> {
            let tint = context
                .get_column_component::<hytale_world::chunk::tint::TintPalette>()
                .expect("column tint component");
            if y == 99 || tint.get(0, 0) == 0 {
                return WorkItem::none();
            }
            let mut block = BlockSection::new();
            block.set_block(1, 2, 3, 7, 0, 0).unwrap();
            let flags = context
                .get_column_component::<ChunkFlags>()
                .expect("column flags");
            assert!(!flags.newly_generated);
            assert!(context.raw_component("CustomColumn").is_none());
            assert_eq!(context.read(|column| column.x()), 0);
            WorkItem::completed(
                SectionHolder::from_block_section(block)
                    .with_component_mask(hytale_world::chunk::column::SECTION_COMPONENT_BLOCK)
                    .generated(),
            )
        }

        fn predict_surface_tops(&self, _seed: i32, _x: i32, _z: i32) -> Vec<i32> {
            let mut tops = vec![NO_HEIGHT; 1024];
            tops[0] = 8;
            tops
        }
    }

    let gen = MockGen { tint: 0x1234_5678 };
    let mut column = ChunkColumn::new(0, 0);
    let holder = gen
        .generate_column(42, column.index(), 0, 0)
        .into_result()
        .expect("column holder");
    holder.apply_to(&mut column);
    assert_eq!(column.tint(0, 0), 0x1234_5678);
    assert_eq!(holder.into_column(1, 2).tint(5, 6), 0x1234_5678);

    let context = GenerationContext::new(&column);
    assert_eq!(
        context
            .get_column_component::<hytale_world::chunk::tint::TintPalette>()
            .unwrap()
            .get(3, 4),
        0x1234_5678
    );
    assert_eq!(context.read(|column| column.z()), 0);

    let cancelled = WorkItem::<SectionHolder>::cancelled();
    assert!(cancelled.is_cancelled());
    assert!(cancelled.into_result().is_none());
    let none = WorkItem::<SectionHolder>::none();
    assert!(none.into_result().is_none());
    let shared = WorkItem::completed(ColumnHolder::new());
    let clone = shared.clone();
    assert!(!shared.is_cancelled());
    clone.cancel();
    assert!(shared.is_cancelled());
    assert!(shared.into_result().is_some());

    let section_item = gen.generate_section(42, 0, -1, 0, &context);
    assert!(!section_item.is_cancelled());
    let holder = section_item.into_result().expect("section holder");
    assert!(holder.newly_generated());
    assert!(holder.pending_spawn());
    assert_eq!(holder.section().block.get_block(1, 2, 3), 7);
    assert_eq!(
        holder.component_mask(),
        hytale_world::chunk::column::SECTION_COMPONENT_BLOCK
    );
    holder.install_into(&mut column, -1);
    assert_eq!(column.get_block(1, -30, 3), 7);
    assert!(column.has_pending_spawn(-1));
    assert!(column.flags().newly_generated);
    assert!(column.flags().needs_saving);
    assert!(column.clear_pending_spawn(-1));
    assert!(!column.has_pending_spawn(-1));

    let absent = gen.generate_section(42, 0, 99, 0, &GenerationContext::new(&column));
    assert!(absent.into_result().is_none());
    let tops = gen.predict_surface_tops(42, 0, 0);
    assert_eq!(tops.len(), 1024);
    assert_eq!(tops[0], 8);
    assert_eq!(tops[1], NO_HEIGHT);

    let mut tree = TreeHeightmap::new();
    tree.seed_predictions(&tops);
    column.set_heightmap(Heightmap::Tree(tree));
    let context = GenerationContext::new(&column);
    assert_eq!(context.height(0, 0), Some(8));
    assert!(context.get_column_component::<TreeHeightmap>().is_some());
}

#[test]
fn cubic_section_packets_carry_main_grid_id_and_arbitrary_y() {
    let mut column = ChunkColumn::new(4, -5);
    let mut tree = TreeHeightmap::new();
    tree.set_top(1, 2, -40, false);
    tree.set_top(3, 4, 400, false);
    tree.set_top(5, 6, 70, false);
    column.set_heightmap(Heightmap::Tree(tree.clone()));
    column.set_block(1, -40, 2, 7, 0, 0).unwrap();
    column.set_fluid(1, -40, 2, 2, 3).unwrap();
    column.set_environment(1, -40, 2, 9);
    column.set_block(3, 400, 4, 8, 0, 0).unwrap();
    column.ensure_section_at(14);

    assert_eq!(column.packet_section_ys(), vec![-2, 12, 14]);
    let legacy = ChunkColumn::new(0, 0);
    assert_eq!(
        legacy.packet_section_ys(),
        (0..SECTION_COUNT as i32).collect::<Vec<_>>()
    );
    let mut empty_tree = ChunkColumn::new(0, 0);
    empty_tree.set_heightmap(Heightmap::Tree(TreeHeightmap::new()));
    assert!(empty_tree.packet_section_ys().is_empty());

    let set_column_bytes = encode(&column.set_column_packet().expect("SetColumn"));
    let set_column =
        SetColumn::decode(&mut Reader::new(&set_column_bytes)).expect("decode SetColumn");
    assert_eq!(set_column.chunk_grid_network_id, 0);
    assert_eq!((set_column.x, set_column.z), (4, -5));
    assert_eq!(set_column.heightmap, tree.top_values);
    assert_eq!(
        encode(&column.set_column_packet().unwrap()),
        set_column_bytes
    );
    assert_eq!(
        column.tintmap_packet().chunk_grid_network_id,
        ChunkColumn::MAIN_CHUNK_GRID_NETWORK_ID
    );
    let heightmap_bytes = encode(
        &column
            .set_chunk_heightmap_packet()
            .expect("SetChunkHeightmap"),
    );
    let heightmap_packet =
        SetChunkHeightmap::decode(&mut Reader::new(&heightmap_bytes)).expect("decode heightmap");
    assert_eq!(heightmap_packet.chunk_grid_network_id, 0);
    assert_eq!((heightmap_packet.x, heightmap_packet.z), (4, -5));
    assert_eq!(heightmap_packet.heightmap, tree.top_values);

    for section_y in [-2, 12, 14] {
        let bytes = encode(&column.set_chunk_packet(section_y).expect("SetChunk"));
        let decoded = SetChunk::decode(&mut Reader::new(&bytes)).expect("decode SetChunk");
        assert_eq!(decoded.chunk_grid_network_id, 0);
        assert_eq!((decoded.x, decoded.y, decoded.z), (4, section_y, -5));
        if section_y == 14 {
            assert!(decoded.data.is_none());
        } else {
            assert!(decoded.data.is_some());
        }
        let env_bytes = encode(
            &column
                .set_chunk_environments_packet(section_y)
                .expect("SetChunkEnvironments"),
        );
        let env = SetChunkEnvironments::decode(&mut Reader::new(&env_bytes))
            .expect("decode SetChunkEnvironments");
        assert_eq!(env.chunk_grid_network_id, 0);
        assert_eq!((env.x, env.y, env.z), (4, section_y, -5));
    }

    let fluid_bytes = encode(&column.set_fluids_packet(-2).expect("SetFluids"));
    let fluid = SetFluids::decode(&mut Reader::new(&fluid_bytes)).expect("decode SetFluids");
    assert_eq!(fluid.chunk_grid_network_id, 0);
    assert_eq!((fluid.x, fluid.y, fluid.z), (4, -2, -5));
    assert!(fluid.data.is_some());
    assert!(column.set_fluids_packet(12).is_none());

    let batch = ChunkPacketBatch::initial_for_client(&column).expect("client batch");
    let chunk_sections: Vec<i32> = batch
        .packets
        .iter()
        .filter(|packet| packet.id == SetChunk::ID)
        .map(|packet| {
            let decoded =
                SetChunk::decode(&mut Reader::new(packet.payload())).expect("decode SetChunk");
            assert_eq!(decoded.chunk_grid_network_id, 0);
            decoded.y
        })
        .collect();
    assert_eq!(chunk_sections, vec![-2, 12, 14]);
    let absent: Vec<i32> = batch
        .packets
        .iter()
        .filter(|packet| packet.id == SetAbsentChunks::ID)
        .flat_map(|packet| {
            let decoded = SetAbsentChunks::decode(&mut Reader::new(packet.payload()))
                .expect("decode SetAbsentChunks");
            assert_eq!(decoded.chunk_grid_network_id, 0);
            decoded.ys.expect("ys")
        })
        .collect();
    assert_eq!(absent, vec![14]);

    let unload = unload_chunk(4, -5).expect("unload");
    let unload_bytes = unload.payload();
    let decoded = UnloadChunk::decode(&mut Reader::new(unload_bytes)).expect("decode UnloadChunk");
    assert_eq!(decoded.chunk_grid_network_id, 0);
    assert_eq!((decoded.chunk_x, decoded.chunk_z), (4, -5));
}
