//! Golden parity for the initial chunk network packets (build-299 oracle).
//!
//! Reference data: `testdata/golden/server/chunks-pkts/`, produced by the
//! build-299 Java `ChunkPacketDumper` from deterministic synthetic chunk states
//! covering legacy sections 0..9 and arbitrary negative/high section Ys. The
//! manifest carries the exact tint, Tree heightmap and section states; this
//! test reconstructs the runtime `ChunkColumn` and compares every packet
//! encoded by the generated protocol types byte-for-byte.
//!
//! `sentAtInit == true` entries (`SetColumn`, `SetChunk`,
//! `SetChunkEnvironments`) are the initial join set. `SetChunkTintmap`,
//! `SetChunkHeightmap` and `SetFluids` are real Java serializations of the same
//! state but are only sent on updates; they are checked too for encoder
//! coverage. Every payload carries the main chunk grid network id `0`.

use std::path::PathBuf;

use hytale_protocol::generated::wire::Wire;
use hytale_protocol::generated::world::SetChunkHeightmap;
use hytale_protocol::io::Writer;
use hytale_world::chunk::column::{ChunkColumn, Heightmap, TreeHeightmap};
use hytale_world::chunk::section::{BlockSection, EnvironmentSection, FluidSection};
use hytale_world::chunk::stream::ChunkPacketBatch;
use hytale_world::chunk::tint::TintPalette;
use serde_json::Value;

const GOLDEN_DIR: &str = "../../testdata/golden/server/chunks-pkts";

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(GOLDEN_DIR)
}

fn encode<T: Wire>(packet: &T) -> Vec<u8> {
    let mut writer = Writer::new();
    packet.encode(&mut writer).expect("encode the packet");
    writer.into_inner()
}

fn compare(name: &str, section: Option<(i64, i64, i64)>, expected: &[u8], actual: &[u8]) {
    if expected == actual {
        return;
    }
    let first = expected.iter().zip(actual.iter()).position(|(a, b)| a != b);
    panic!(
        "{name} {section:?} differs: golden {} bytes, rust {} bytes, first difference {first:?}\n\
         golden {:02x?}\nrust   {:02x?}",
        expected.len(),
        actual.len(),
        &expected
            [first.unwrap_or(0).saturating_sub(16)..expected.len().min(first.unwrap_or(0) + 48)],
        &actual[first.unwrap_or(0).saturating_sub(16)..actual.len().min(first.unwrap_or(0) + 48)],
    );
}

fn i32_array(value: &Value, field: &str) -> Vec<i32> {
    value[field]
        .as_array()
        .unwrap_or_else(|| panic!("missing {field} array"))
        .iter()
        .map(|entry| entry.as_i64().expect("integer array entry") as i32)
        .collect()
}

fn build_column(chunk: &Value) -> ChunkColumn {
    let x = chunk["chunk"][0].as_i64().expect("chunk x") as i32;
    let z = chunk["chunk"][1].as_i64().expect("chunk z") as i32;
    let mut column = ChunkColumn::new(x, z);

    let tint_values = i32_array(&chunk["state"], "tint");
    assert_eq!(tint_values.len(), 1024);
    let mut tint = TintPalette::new();
    for x in 0..32 {
        for z in 0..32 {
            tint.set(x, z, tint_values[((z & 31) << 5 | (x & 31)) as usize]);
        }
    }
    column.set_tint_palette(tint);

    let mut tree = TreeHeightmap::new();
    let tops = i32_array(&chunk["state"], "heightmap");
    assert_eq!(tops.len(), 1024);
    tree.top_values = tops;
    column.set_heightmap(Heightmap::Tree(tree));

    for section in chunk["state"]["sections"]
        .as_array()
        .expect("sections array")
    {
        let y = section["y"].as_i64().expect("section y") as i32;
        let mut block = BlockSection::new();
        for entry in section["blocks"].as_array().expect("blocks array") {
            block
                .set_block(
                    entry[0].as_i64().unwrap() as i32,
                    entry[1].as_i64().unwrap() as i32,
                    entry[2].as_i64().unwrap() as i32,
                    entry[3].as_i64().unwrap() as i32,
                    entry[4].as_i64().unwrap() as i32,
                    entry[5].as_i64().unwrap() as i32,
                )
                .expect("set block");
        }
        let mut fluid = FluidSection::new();
        for entry in section["fluids"].as_array().expect("fluids array") {
            fluid
                .set_fluid_at(
                    entry[0].as_i64().unwrap() as i32,
                    entry[1].as_i64().unwrap() as i32,
                    entry[2].as_i64().unwrap() as i32,
                    entry[3].as_i64().unwrap() as i32,
                    entry[4].as_i64().unwrap() as i8,
                )
                .expect("set fluid");
        }
        let uniform = section["uniformEnvironment"].as_i64().expect("uniform env") as i32;
        let mut environment = EnvironmentSection::uniform(uniform);
        for entry in section["environmentOverrides"]
            .as_array()
            .expect("environment overrides")
        {
            environment.set(
                entry[0].as_i64().unwrap() as i32,
                entry[1].as_i64().unwrap() as i32,
                entry[2].as_i64().unwrap() as i32,
                entry[3].as_i64().unwrap() as i32,
            );
        }
        let target = column.ensure_section_at(y);
        target.block = block;
        target.fluid = fluid;
        target.environment = environment;
    }
    column
}

#[test]
fn build299_chunk_packets_match_the_java_serializers() {
    let golden = golden_dir();
    let manifest: Value = serde_json::from_str(
        &std::fs::read_to_string(golden.join("manifest.json")).expect("read the manifest"),
    )
    .expect("parse the manifest");
    assert_eq!(manifest["seed"].as_i64(), Some(0));

    let mut compared = 0usize;
    let mut saw_negative_section = false;
    let mut saw_high_section = false;
    let chunks = manifest["chunks"].as_array().expect("chunks array");
    assert_eq!(chunks.len(), 2);

    for chunk in chunks {
        let column = build_column(chunk);
        let manifest_packets = chunk["packets"].as_array().expect("packets array");

        let state_y: Vec<i32> = chunk["state"]["sections"]
            .as_array()
            .expect("sections")
            .iter()
            .map(|section| section["y"].as_i64().unwrap() as i32)
            .collect();
        saw_negative_section |= state_y.iter().any(|y| *y < 0);
        saw_high_section |= state_y.iter().any(|y| *y >= 10);
        assert_eq!(column.packet_section_ys(), state_y);

        // Every manifest packet is encoded by the matching Rust builder and
        // compared byte-for-byte with the Java packet object payload.
        for packet in manifest_packets {
            let name = packet["name"].as_str().expect("packet name");
            let section = packet.get("section").map(|section| {
                (
                    section[0].as_i64().expect("section x"),
                    section[1].as_i64().expect("section y"),
                    section[2].as_i64().expect("section z"),
                )
            });
            let expected = std::fs::read(golden.join(packet["file"].as_str().expect("file")))
                .expect("read the golden payload");
            assert_eq!(
                expected.len(),
                packet["size"].as_u64().expect("size") as usize,
                "manifest size for {name} {section:?}"
            );
            assert_eq!(packet["id"].as_u64().expect("id") as u32, actual_id(name));
            let actual = match name {
                "SetColumn" => encode(&column.set_column_packet().expect("SetColumn")),
                "SetChunkTintmap" => encode(&column.tintmap_packet()),
                "SetChunkHeightmap" => encode(
                    &column
                        .set_chunk_heightmap_packet()
                        .expect("SetChunkHeightmap"),
                ),
                "SetChunk" => {
                    let (_, section_y, _) = section.expect("SetChunk section");
                    encode(&column.set_chunk_packet(section_y as i32).expect("SetChunk"))
                }
                "SetChunkEnvironments" => {
                    let (_, section_y, _) = section.expect("SetChunkEnvironments section");
                    encode(
                        &column
                            .set_chunk_environments_packet(section_y as i32)
                            .expect("SetChunkEnvironments"),
                    )
                }
                "SetFluids" => {
                    let (_, section_y, _) = section.expect("SetFluids section");
                    encode(
                        &column
                            .set_fluids_packet(section_y as i32)
                            .expect("the golden section holds fluid"),
                    )
                }
                other => panic!("unknown golden packet {other}"),
            };
            compare(name, section, &expected, &actual);
            compared += 1;
        }

        // The full stream batch carries the manifest packets in manifest order,
        // excluding the standalone heightmap update packet.
        let expected_full: Vec<&Value> = manifest_packets
            .iter()
            .filter(|packet| packet["name"].as_str() != Some("SetChunkHeightmap"))
            .collect();
        let full = ChunkPacketBatch::full(&column).expect("full packet batch");
        assert_eq!(full.packets.len(), expected_full.len());
        for (batch_packet, packet) in full.packets.iter().zip(&expected_full) {
            assert_eq!(
                batch_packet.id,
                packet["id"].as_u64().expect("id") as u32,
                "full batch id ({})",
                packet["name"].as_str().unwrap_or("?")
            );
            let expected = std::fs::read(golden.join(packet["file"].as_str().expect("file")))
                .expect("read golden");
            assert_eq!(batch_packet.payload(), expected.as_slice());
        }

        // The initial batch is exactly the `sentAtInit` subset.
        let expected_initial: Vec<&Value> = manifest_packets
            .iter()
            .filter(|packet| packet["sentAtInit"].as_bool() == Some(true))
            .collect();
        let initial = ChunkPacketBatch::initial(&column).expect("initial packet batch");
        assert_eq!(initial.packets.len(), expected_initial.len());
        for (batch_packet, packet) in initial.packets.iter().zip(&expected_initial) {
            assert_eq!(batch_packet.id, packet["id"].as_u64().expect("id") as u32);
            let expected = std::fs::read(golden.join(packet["file"].as_str().expect("file")))
                .expect("read golden");
            assert_eq!(batch_packet.payload(), expected.as_slice());
        }
    }
    assert_eq!(compared, 38, "every golden packet was compared");
    assert!(
        saw_negative_section,
        "fixture must cover negative Y sections"
    );
    assert!(saw_high_section, "fixture must cover sections above 0..9");
}

fn actual_id(name: &str) -> u32 {
    use hytale_protocol::generated::wire::Packet;
    match name {
        "SetColumn" => hytale_protocol::generated::world::SetColumn::ID,
        "SetChunkTintmap" => hytale_protocol::generated::world::SetChunkTintmap::ID,
        "SetChunkHeightmap" => SetChunkHeightmap::ID,
        "SetChunk" => hytale_protocol::generated::world::SetChunk::ID,
        "SetChunkEnvironments" => hytale_protocol::generated::world::SetChunkEnvironments::ID,
        "SetFluids" => hytale_protocol::generated::world::SetFluids::ID,
        other => panic!("unknown packet name {other}"),
    }
}
