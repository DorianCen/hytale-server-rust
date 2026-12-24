//! Chunk packet batches for the network stream.
//!
//! The world thread emits `ChunkLoaded` events; the connection task turns each
//! event into this batch and writes the frames to the client's chunk stream.
//! Packet order follows the Java `ChunkPacketDumper` manifest:
//!
//! ```text
//! SetColumn
//! SetChunkTintmap              (full updates only)
//! per section (ascending Y):
//!   SetChunk
//!   SetChunkEnvironments
//!   SetFluids                   (when the section holds fluid)
//! ```
//!
//! The Java load-query subset in the golden manifest contains `SetColumn`, all
//! section `SetChunk` and `SetChunkEnvironments`. The live client snapshot also
//! carries non-empty `SetFluids` payloads: Java builds that packet on update,
//! but without it a joining client never learns about generated water.

use hytale_protocol::frame::{compress_payload, encode_frame};
use hytale_protocol::generated::wire::{NetworkChannel, Packet, Wire};
use hytale_protocol::generated::world::{
    SetAbsentChunks, SetChunk, SetChunkEnvironments, SetChunkTintmap, SetColumn, SetFluids,
    UnloadChunk,
};
use hytale_protocol::io::{ProtocolError, Writer};
use thiserror::Error;

use super::column::ChunkColumn;
use super::section::SectionError;

/// Compression level used by Java `PacketIO` (zstd default).
pub const DEFAULT_COMPRESSION_LEVEL: i32 = 3;

/// Errors from building or framing a chunk packet batch.
#[derive(Debug, Error)]
pub enum ChunkStreamError {
    /// A section could not be serialized.
    #[error(transparent)]
    Section(#[from] SectionError),
    /// The wire encoder or zstd failed.
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
}

/// One encoded packet ready for the chunk stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamPacket {
    /// Packet registry id.
    pub id: u32,
    /// Target channel (`Chunks` for all chunk packets).
    pub channel: NetworkChannel,
    /// Whether the frame payload must be zstd-compressed.
    pub compressed: bool,
    /// Protocol maximum payload size.
    pub max_size: u32,
    /// Uncompressed, unframed wire payload.
    pub payload: Vec<u8>,
}

impl StreamPacket {
    /// Raw payload bytes (before compression/framing).
    pub fn payload(&self) -> &[u8] {
        &self.payload
    }

    /// Frame the packet for the QUIC chunk stream (compressing when required).
    pub fn frame(&self, compression_level: i32) -> Result<Vec<u8>, ChunkStreamError> {
        let payload = if self.compressed {
            compress_payload(&self.payload, compression_level)?
        } else {
            self.payload.clone()
        };
        let mut frame = Vec::with_capacity(payload.len() + 8);
        encode_frame(self.id, &payload, &mut frame)?;
        Ok(frame)
    }
}

/// Every packet for one chunk, in Java send order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkPacketBatch {
    /// Chunk x.
    pub x: i32,
    /// Chunk z.
    pub z: i32,
    /// Packets in send order.
    pub packets: Vec<StreamPacket>,
}

impl ChunkPacketBatch {
    /// The initial join set: `SetColumn` + all `SetChunk`/`SetChunkEnvironments`.
    pub fn initial(column: &ChunkColumn) -> Result<Self, ChunkStreamError> {
        Self::build(column, false, false, false)
    }

    /// The full update set, including tint and fluid packets.
    pub fn full(column: &ChunkColumn) -> Result<Self, ChunkStreamError> {
        Self::build(column, true, false, true)
    }

    /// The initial set used by the live chunk stream.
    ///
    /// Data-less sections also carry an explicit `SetAbsentChunks` marker, as
    /// Java's `ChunkTracker` does; the payload-less `SetChunk` stays for the
    /// client path that treats it as loaded.
    ///
    /// Non-empty fluid sections carry their `SetFluids` payload. Java only
    /// builds that packet on update, but the client never receives the
    /// generated water otherwise: a load-time snapshot that omits it leaves
    /// oceans and lakes invisible.
    pub fn initial_for_client(column: &ChunkColumn) -> Result<Self, ChunkStreamError> {
        Self::build(column, false, true, true)
    }

    /// The full update set used by the live chunk stream.
    pub fn full_for_client(column: &ChunkColumn) -> Result<Self, ChunkStreamError> {
        Self::build(column, true, true, true)
    }

    fn build(
        column: &ChunkColumn,
        include_updates: bool,
        absent_packets: bool,
        include_fluids: bool,
    ) -> Result<Self, ChunkStreamError> {
        let section_ys = column.packet_section_ys();
        let mut packets = Vec::with_capacity(section_ys.len() * 4 + 2);
        push(&column.set_column_packet()?, &mut packets)?;
        if include_updates {
            push(&column.tintmap_packet(), &mut packets)?;
        }
        for section_y in section_ys {
            let chunk = column.set_chunk_packet(section_y)?;
            let absent = chunk.data.is_none();
            push(&chunk, &mut packets)?;
            push(
                &column.set_chunk_environments_packet(section_y)?,
                &mut packets,
            )?;
            if absent_packets && absent {
                push(
                    &SetAbsentChunks {
                        x: column.x(),
                        z: column.z(),
                        ys: Some(vec![section_y]),
                        chunk_grid_network_id: ChunkColumn::MAIN_CHUNK_GRID_NETWORK_ID,
                    },
                    &mut packets,
                )?;
            }
            if include_fluids {
                if let Some(fluids) = column.set_fluids_packet(section_y) {
                    push(&fluids, &mut packets)?;
                }
            }
        }
        Ok(Self {
            x: column.x(),
            z: column.z(),
            packets,
        })
    }

    /// Encode every packet as a QUIC-ready frame.
    pub fn frames(&self, compression_level: i32) -> Result<Vec<Vec<u8>>, ChunkStreamError> {
        self.packets
            .iter()
            .map(|packet| packet.frame(compression_level))
            .collect()
    }

    /// Uncompressed payload bytes in the batch.
    pub fn payload_bytes(&self) -> usize {
        self.packets.iter().map(|packet| packet.payload.len()).sum()
    }
}

fn push<T: Packet + Wire>(
    packet: &T,
    packets: &mut Vec<StreamPacket>,
) -> Result<(), ChunkStreamError> {
    let mut writer = Writer::new();
    packet.encode(&mut writer)?;
    packets.push(StreamPacket {
        id: T::ID,
        channel: T::CHANNEL,
        compressed: T::COMPRESSED,
        max_size: T::MAX_SIZE,
        payload: writer.into_inner(),
    });
    Ok(())
}

/// The `UnloadChunk` packet for a chunk that left the view.
pub fn unload_chunk(x: i32, z: i32) -> Result<StreamPacket, ChunkStreamError> {
    let mut packets = Vec::with_capacity(1);
    push(
        &UnloadChunk {
            chunk_x: x,
            chunk_z: z,
            chunk_grid_network_id: ChunkColumn::MAIN_CHUNK_GRID_NETWORK_ID,
        },
        &mut packets,
    )?;
    Ok(packets.remove(0))
}

/// Packet ids covered by a batch, for diagnostics.
pub fn chunk_packet_ids() -> [u32; 6] {
    [
        SetColumn::ID,
        SetChunkTintmap::ID,
        SetChunk::ID,
        SetChunkEnvironments::ID,
        SetAbsentChunks::ID,
        SetFluids::ID,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::column::SECTION_COUNT;
    use hytale_protocol::frame::{decode_frame, decompress_payload};
    use hytale_protocol::io::Reader;

    #[test]
    fn initial_and_full_batches_differ_only_by_update_packets() {
        let mut column = ChunkColumn::new(4, -5);
        column.set_block(1, 64, 1, 7, 0, 0).expect("set block");
        column.set_tint(1, 1, 0x1234_5678);

        let initial = ChunkPacketBatch::initial(&column).expect("initial");
        let full = ChunkPacketBatch::full(&column).expect("full");
        assert_eq!(initial.x, 4);
        assert_eq!(initial.z, -5);
        assert!(initial
            .packets
            .iter()
            .all(|packet| packet.id != SetChunkTintmap::ID));
        assert!(full
            .packets
            .iter()
            .any(|packet| packet.id == SetChunkTintmap::ID));
        assert!(full.packets.len() > initial.packets.len());
    }

    #[test]
    fn unload_chunk_frames_a_chunks_channel_packet() {
        let packet = unload_chunk(4, -5).expect("unload packet");
        assert_eq!(packet.id, UnloadChunk::ID);
        assert_eq!(packet.channel, NetworkChannel::Chunks);
        assert!(!packet.compressed);
        let frame = packet.frame(DEFAULT_COMPRESSION_LEVEL).expect("frame");
        let (decoded, consumed) = decode_frame(&frame, packet.max_size)
            .expect("decode frame")
            .expect("complete");
        assert_eq!(consumed, frame.len());
        let unloaded =
            UnloadChunk::decode(&mut Reader::new(decoded.payload)).expect("decode UnloadChunk");
        assert_eq!((unloaded.chunk_x, unloaded.chunk_z), (4, -5));
    }

    #[test]
    fn client_batch_adds_absent_markers_for_data_less_sections() {
        let column = ChunkColumn::new(0, 0);
        let batch = ChunkPacketBatch::initial_for_client(&column).expect("client batch");
        let absent: Vec<i32> = batch
            .packets
            .iter()
            .filter(|packet| packet.id == SetAbsentChunks::ID)
            .flat_map(|packet| {
                let decoded =
                    SetAbsentChunks::decode(&mut Reader::new(packet.payload())).expect("decode");
                assert_eq!((decoded.x, decoded.z), (0, 0));
                decoded.ys.expect("ys")
            })
            .collect();
        assert_eq!(absent, (0..SECTION_COUNT as i32).collect::<Vec<_>>());
        assert_eq!(
            batch
                .packets
                .iter()
                .filter(|packet| packet.id == SetChunk::ID)
                .count(),
            SECTION_COUNT
        );
        assert!(ChunkPacketBatch::initial(&column)
            .expect("raw batch")
            .packets
            .iter()
            .all(|packet| packet.id != SetAbsentChunks::ID));
    }

    #[test]
    fn client_initial_batch_carries_generated_fluids() {
        let mut column = ChunkColumn::new(0, 0);
        column
            .set_fluid(1, 100, 2, 2, 1)
            .expect("set the water fluid");
        assert_eq!(column.get_fluid_id(1, 100, 2), 2);

        let client = ChunkPacketBatch::initial_for_client(&column).expect("client batch");
        let fluids: Vec<_> = client
            .packets
            .iter()
            .filter(|packet| packet.id == SetFluids::ID)
            .collect();
        assert_eq!(
            fluids.len(),
            1,
            "the client snapshot must carry the non-empty fluid section"
        );
        let decoded = SetFluids::decode(&mut Reader::new(fluids[0].payload())).expect("SetFluids");
        assert_eq!((decoded.x, decoded.y, decoded.z), (0, 3, 0));
        assert!(decoded.data.is_some_and(|data| !data.is_empty()));

        assert!(
            ChunkPacketBatch::initial(&column)
                .expect("raw Java batch")
                .packets
                .iter()
                .all(|packet| packet.id != SetFluids::ID),
            "the Java load-query subset stays unchanged"
        );
    }

    #[test]
    fn frames_round_trip_through_the_protocol_decoder() {
        let mut column = ChunkColumn::new(0, 0);
        column.set_block(2, 64, 3, 9, 0, 0).expect("set block");
        let batch = ChunkPacketBatch::full(&column).expect("batch");
        let frames = batch
            .frames(DEFAULT_COMPRESSION_LEVEL)
            .expect("encode frames");

        for (packet, frame) in batch.packets.iter().zip(frames) {
            let (decoded, consumed) = decode_frame(&frame, packet.max_size)
                .expect("decode frame")
                .expect("frame");
            assert_eq!(consumed, frame.len());
            assert_eq!(decoded.packet_id, packet.id);
            let payload = if packet.compressed {
                decompress_payload(decoded.payload, packet.max_size as usize).expect("decompress")
            } else {
                decoded.payload.to_vec()
            };
            assert_eq!(payload, packet.payload);
            assert_eq!(packet.channel, NetworkChannel::Chunks);

            // The generated decoder accepts the payload, which is the client-side
            // contract for every packet in the stream.
            let mut reader = Reader::new(&payload);
            match packet.id {
                SetColumn::ID => {
                    SetColumn::decode(&mut reader).expect("decode SetColumn");
                }
                SetChunk::ID => {
                    SetChunk::decode(&mut reader).expect("decode SetChunk");
                }
                SetChunkEnvironments::ID => {
                    SetChunkEnvironments::decode(&mut reader).expect("decode SetChunkEnvironments");
                }
                SetChunkTintmap::ID => {
                    SetChunkTintmap::decode(&mut reader).expect("decode SetChunkTintmap");
                }
                SetFluids::ID => {
                    SetFluids::decode(&mut reader).expect("decode SetFluids");
                }
                other => panic!("unexpected packet id {other}"),
            }
        }
    }
}
