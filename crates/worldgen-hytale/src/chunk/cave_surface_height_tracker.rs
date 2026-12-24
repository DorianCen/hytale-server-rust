// Ported from: build-299 `builtin/WorldGenerator/.../chunk/CaveSurfaceHeightTracker.java`
//! Java `CaveSurfaceHeightTracker` — tracks the exact live opaque surface
//! height of each local column while the cave stage writes blocks.

use hytale_math::chunk_util;
use worldgen_model::chunk::GeneratedChunk;
use worldgen_model::registry::{Registries, DEFAULT_BLOCK_TYPE};

/// Java `CaveSurfaceHeightTracker.UNKNOWN_HEIGHT` = `-1`.
const UNKNOWN_HEIGHT: i16 = -1;

/// Java `ChunkGeneratorExecution.CaveSurfaceHeightStatistics`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CaveSurfaceHeightStatistics {
    /// Full column scans performed.
    pub full_scans: u64,
    /// Lookups served from the live height cache.
    pub tracker_hits: u64,
    /// Re-scans after the cached top block was removed.
    pub rescans: u64,
}

/// Java `CaveSurfaceHeightTracker.isOpaque(int blockId)`.
pub(crate) fn is_opaque(block_id: i32, registry: &Registries) -> bool {
    if block_id == 0 {
        return false;
    }
    let Some(info) = registry.blocks.get(block_id) else {
        return false;
    };
    let _ = DEFAULT_BLOCK_TYPE;
    !info.opacity.is_transparent()
}

/// Java `GeneratedBlockChunk.getHeight(int x, int z)` — the highest
/// non-transparent block of the column (0 when none exists).
#[allow(deprecated)] // Java `ChunkUtil.HEIGHT` (deprecated in Java too).
pub(crate) fn chunk_height(chunk: &GeneratedChunk, registry: &Registries, x: i32, z: i32) -> i32 {
    let mut y = chunk_util::HEIGHT;
    loop {
        y -= 1;
        if y <= 0 {
            break;
        }
        if is_opaque(chunk.get_block(x, y, z), registry) {
            break;
        }
    }
    y
}

/// Java `CaveSurfaceHeightTracker`.
pub(crate) struct CaveSurfaceHeightTracker {
    enabled: bool,
    collect_statistics: bool,
    heights: Vec<i16>,
    full_scans: u64,
    tracker_hits: u64,
    rescans: u64,
}

impl CaveSurfaceHeightTracker {
    /// Java `CaveSurfaceHeightTracker(GeneratedBlockChunk chunk, boolean
    /// enabled, boolean collectStatistics)`.
    pub fn new(enabled: bool, collect_statistics: bool) -> Self {
        let heights = if enabled {
            vec![UNKNOWN_HEIGHT; (chunk_util::SIZE * chunk_util::SIZE) as usize]
        } else {
            Vec::new()
        };
        Self {
            enabled,
            collect_statistics,
            heights,
            full_scans: 0,
            tracker_hits: 0,
            rescans: 0,
        }
    }

    /// Java `int getHeight(int x, int z)`.
    pub fn get_height(
        &mut self,
        chunk: &GeneratedChunk,
        registry: &Registries,
        x: i32,
        z: i32,
    ) -> i32 {
        if self.enabled {
            let index = column_index(x, z);
            let height = self.heights[index];
            if height != UNKNOWN_HEIGHT {
                if self.collect_statistics {
                    self.tracker_hits += 1;
                }
                return i32::from(height);
            }
            let height = self.full_scan(chunk, registry, x, z);
            self.heights[index] = height as i16;
            return height;
        }
        self.full_scan(chunk, registry, x, z)
    }

    fn full_scan(&mut self, chunk: &GeneratedChunk, registry: &Registries, x: i32, z: i32) -> i32 {
        if self.collect_statistics {
            self.full_scans += 1;
        }
        chunk_height(chunk, registry, x, z)
    }

    /// Java `void recordAcceptedWrite(int x, int y, int z, int blockId)`.
    #[allow(deprecated)] // Java ChunkUtil.HEIGHT
    pub fn record_accepted_write(
        &mut self,
        chunk: &GeneratedChunk,
        registry: &Registries,
        x: i32,
        y: i32,
        z: i32,
        block_id: i32,
    ) {
        if !self.enabled || y <= 0 || y >= chunk_util::HEIGHT {
            return;
        }
        let index = column_index(x, z);
        let current_height = i32::from(self.heights[index]);
        if current_height == i32::from(UNKNOWN_HEIGHT) {
            return;
        }

        let opaque = is_opaque(block_id, registry);
        if opaque && y > current_height {
            self.heights[index] = y as i16;
        } else if !opaque && y == current_height {
            self.heights[index] = self.scan_below(chunk, registry, x, z, y) as i16;
            if self.collect_statistics {
                self.rescans += 1;
            }
        }
    }

    /// Java `void invalidateAll()`.
    pub fn invalidate_all(&mut self) {
        if self.enabled {
            self.heights.fill(UNKNOWN_HEIGHT);
        }
    }

    /// Java `private int scanBelow(int x, int z, int exclusiveUpperBound)`.
    #[allow(deprecated)] // Java ChunkUtil.HEIGHT
    fn scan_below(
        &self,
        chunk: &GeneratedChunk,
        registry: &Registries,
        x: i32,
        z: i32,
        exclusive_upper_bound: i32,
    ) -> i32 {
        let mut y = exclusive_upper_bound.min(chunk_util::HEIGHT);
        while {
            y -= 1;
            y > 0
        } {
            if is_opaque(chunk.get_block(x, y, z), registry) {
                break;
            }
        }
        y
    }

    /// Java `Statistics statistics()`.
    pub fn statistics(&self) -> CaveSurfaceHeightStatistics {
        CaveSurfaceHeightStatistics {
            full_scans: self.full_scans,
            tracker_hits: self.tracker_hits,
            rescans: self.rescans,
        }
    }
}

#[inline]
fn column_index(x: i32, z: i32) -> usize {
    ((z & chunk_util::SIZE_MASK) << chunk_util::BITS | (x & chunk_util::SIZE_MASK)) as usize
}
#[cfg(test)]
mod tests {
    use super::*;
    use worldgen_model::registry::{
        BlockRegistry, BlockTypeInfo, DrawType, FluidRegistry, Opacity,
    };

    fn registry() -> Registries {
        let transparent = BlockTypeInfo::new(DrawType::Empty).with_opacity(Opacity::Transparent);
        Registries::new(
            BlockRegistry::new(vec![
                Some(BlockTypeInfo::new(DrawType::Empty)),
                Some(BlockTypeInfo::new(DrawType::Cube)),
                Some(transparent),
            ]),
            FluidRegistry::empty(),
        )
    }

    #[test]
    fn tracker_initializes_lazily_and_records_live_writes() {
        let registry = registry();
        let mut chunk = GeneratedChunk::with_coordinates(0, 0, 0);
        chunk.set_block(3, 10, 4, 1, 0, 0);
        chunk.set_block(3, 20, 4, 1, 0, 0);
        let mut tracker = CaveSurfaceHeightTracker::new(true, true);

        assert_eq!(tracker.get_height(&chunk, &registry, 3, 4), 20);
        assert_eq!(tracker.get_height(&chunk, &registry, 3, 4), 20);
        // Opaque write above the top raises it.
        tracker.record_accepted_write(&chunk, &registry, 3, 30, 4, 1);
        assert_eq!(tracker.get_height(&chunk, &registry, 3, 4), 30);
        // A non-opaque write at the top rescans below.
        chunk.set_block(3, 30, 4, 0, 0, 0);
        tracker.record_accepted_write(&chunk, &registry, 3, 30, 4, 2);
        assert_eq!(tracker.get_height(&chunk, &registry, 3, 4), 20);
        chunk.set_block(3, 20, 4, 0, 0, 0);
        tracker.record_accepted_write(&chunk, &registry, 3, 20, 4, 0);
        assert_eq!(tracker.get_height(&chunk, &registry, 3, 4), 10);
        // Lower non-opaque writes are ignored.
        tracker.record_accepted_write(&chunk, &registry, 3, 5, 4, 0);
        assert_eq!(tracker.get_height(&chunk, &registry, 3, 4), 10);
        tracker.invalidate_all();
        assert_eq!(tracker.get_height(&chunk, &registry, 3, 4), 10);
        let stats = tracker.statistics();
        assert!(stats.full_scans >= 2);
        assert!(stats.tracker_hits >= 1);
        assert_eq!(stats.rescans, 2);
    }

    #[test]
    fn disabled_tracker_always_scans_without_caching() {
        let registry = registry();
        let mut chunk = GeneratedChunk::with_coordinates(0, 0, 0);
        chunk.set_block(0, 5, 0, 1, 0, 0);
        let mut tracker = CaveSurfaceHeightTracker::new(false, true);
        assert_eq!(tracker.get_height(&chunk, &registry, 0, 0), 5);
        chunk.set_block(0, 7, 0, 1, 0, 0);
        assert_eq!(tracker.get_height(&chunk, &registry, 0, 0), 7);
        assert_eq!(tracker.statistics().tracker_hits, 0);
        assert_eq!(tracker.statistics().rescans, 0);
        assert_eq!(tracker.statistics().full_scans, 2);
    }
}
