//! Network packet builders for a runtime chunk column.
//!
//! Ported from the CoreServer chunk/section packet builders:
//!
//! | Packet | Java builder |
//! |---|---|
//! | `SetColumn` | `BlockChunk.getCachedColumnPacket(groupId, x, z, heightmap)` |
//! | `SetChunkTintmap` | `BlockChunk.getCachedTintsPacket(groupId, x, z)` |
//! | `SetChunk` | `BlockSection.getCachedChunkPacket(groupId, x, y, z)` |
//! | `SetChunkEnvironments` | `EnvironmentSection.getCachedPacket(groupId, x, y, z)` |
//! | `SetFluids` | `FluidSection.getCachedPacket(groupId)` |
//! | `SetChunkHeightmap` | `HeightmapSystems` |
//!
//! Every builder passes the main chunk grid network id (`0`).
//!
//! The bytes are produced by [`hytale_protocol::generated::wire::Wire`]; this
//! module only fills the same fields the Java builders fill. No packet bytes
//! are hand-encoded.

use hytale_protocol::generated::world::{
    SetChunk, SetChunkEnvironments, SetChunkHeightmap, SetChunkTintmap, SetColumn, SetFluids,
};
use hytale_protocol::io::Writer;

use super::column::ChunkColumn;
use super::section::{EnvironmentSection, Result, SectionError};

impl ChunkColumn {
    /// Main chunk grid network id (`ChunkGrid.MAIN_CHUNK_GRID_NETWORK_ID`).
    pub const MAIN_CHUNK_GRID_NETWORK_ID: i32 = 0;

    /// Java `BlockChunk.getCachedColumnPacket(0, x, z, heightmap)` —
    /// heightmap ints plus tint.
    pub fn set_column_packet(&self) -> Result<SetColumn> {
        let heightmap = self
            .heightmap()
            .serialize_to_ints()
            .ok_or(SectionError::InvalidData(
                "SetColumn requires a serializable heightmap backend",
            ))?;
        Ok(SetColumn {
            x: self.x(),
            z: self.z(),
            heightmap,
            tintmap: to_i8_vec(self.tint_bytes()),
            chunk_grid_network_id: Self::MAIN_CHUNK_GRID_NETWORK_ID,
        })
    }

    /// Java `BlockChunk.getCachedTintsPacket()`.
    pub fn tintmap_packet(&self) -> SetChunkTintmap {
        SetChunkTintmap {
            x: self.x(),
            z: self.z(),
            tintmap: to_i8_vec(self.tint_bytes()),
            chunk_grid_network_id: Self::MAIN_CHUNK_GRID_NETWORK_ID,
        }
    }

    /// Java `BlockSection.getCachedChunkPacket(x, y, z)`.
    ///
    /// An absent section is the Java `BlockSection()` installed by
    /// `ChunkSystems.EnsureSection`: all air (`data = null`), empty local light
    /// and no global light. `BlockChunk.SEND_GLOBAL_LIGHTING_DATA` is `false`
    /// in CoreServer, so global light is never part of the initial packet.
    pub fn set_chunk_packet(&self, section_y: i32) -> Result<SetChunk> {
        let (data, local_light) = match self.section_at(section_y) {
            Some(section) => {
                let data = (!section.block.is_solid_air())
                    .then(|| to_i8_vec(section.block.serialize_for_packet()));
                let local_light = if section.block.has_local_light() {
                    let mut writer = Writer::new();
                    section
                        .block
                        .local_light()
                        .serialize_for_packet(&mut writer)?;
                    Some(to_i8_vec(writer.into_inner()))
                } else {
                    None
                };
                (data, local_light)
            }
            None => (None, Some(vec![0])),
        };
        Ok(SetChunk {
            x: self.x(),
            y: section_y,
            z: self.z(),
            local_light,
            global_light: None,
            data,
            chunk_grid_network_id: Self::MAIN_CHUNK_GRID_NETWORK_ID,
        })
    }

    /// Java `EnvironmentSection.getCachedPacket(x, y, z)`.
    pub fn set_chunk_environments_packet(&self, section_y: i32) -> Result<SetChunkEnvironments> {
        let environments = match self.section_at(section_y) {
            Some(section) => section.environment.serialize_for_packet()?,
            None => EnvironmentSection::new().serialize_for_packet()?,
        };
        Ok(SetChunkEnvironments {
            x: self.x(),
            y: section_y,
            z: self.z(),
            environments: to_i8_vec(environments),
            chunk_grid_network_id: Self::MAIN_CHUNK_GRID_NETWORK_ID,
        })
    }

    /// Java `FluidSection.getCachedPacket()` — `None` for empty sections, which
    /// are never sent (CoreServer only replicates non-empty fluid sections).
    pub fn set_fluids_packet(&self, section_y: i32) -> Option<SetFluids> {
        let section = self.section_at(section_y)?;
        if section.fluid.is_empty() {
            return None;
        }
        Some(SetFluids {
            x: self.x(),
            y: section_y,
            z: self.z(),
            data: Some(to_i8_vec(section.fluid.serialize_for_packet())),
            chunk_grid_network_id: Self::MAIN_CHUNK_GRID_NETWORK_ID,
        })
    }

    /// Java `HeightmapSystems` `SetChunkHeightmap` builder.
    pub fn set_chunk_heightmap_packet(&self) -> Result<SetChunkHeightmap> {
        let heightmap = self
            .heightmap()
            .serialize_to_ints()
            .ok_or(SectionError::InvalidData(
                "SetChunkHeightmap requires a serializable heightmap backend",
            ))?;
        Ok(SetChunkHeightmap {
            chunk_grid_network_id: Self::MAIN_CHUNK_GRID_NETWORK_ID,
            x: self.x(),
            z: self.z(),
            heightmap,
        })
    }
}

fn to_i8_vec(bytes: Vec<u8>) -> Vec<i8> {
    bytes.into_iter().map(|byte| byte as i8).collect()
}
