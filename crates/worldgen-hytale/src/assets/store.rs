//! The twelve `Server/WorldGen/*` asset stores introduced in build 299.
//!
//! Java registers these in `WorldGenPlugin.setup()`; this module mirrors the
//! registration order, asset paths and asset type names so diagnostics match
//! the Java oracle.

/// Root under `Server/` holding all world-generation asset stores.
pub const WORLD_GEN_ROOT: &str = "Server/WorldGen";

/// The twelve asset-backed world-generation stores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WorldGenStore {
    /// `WorldGen/BlockMasks` (`BlockMask`).
    BlockMask,
    /// `WorldGen/Noises` (`NoiseAsset`).
    Noise,
    /// `WorldGen/ClimateMasks` (`ClimateMaskAsset`).
    ClimateMask,
    /// `WorldGen/PrefabPatterns` (`PrefabPatternAsset`).
    PrefabPattern,
    /// `WorldGen/Covers` (`CoverAsset`).
    Cover,
    /// `WorldGen/UniquePrefabs` (`UniquePrefabAsset`).
    UniquePrefab,
    /// `WorldGen/Layers` (`WorldGenLayerAsset`).
    Layer,
    /// `WorldGen/Biomes` (`WorldGenBiomeAsset`).
    Biome,
    /// `WorldGen/CaveNodes` (`CaveNodeAsset`).
    CaveNode,
    /// `WorldGen/CaveTypes` (`CaveTypeAsset`).
    CaveType,
    /// `WorldGen/Zones` (`ZoneAsset`).
    Zone,
    /// `WorldGen/Worlds` (`WorldGenWorldAsset`).
    World,
}

impl WorldGenStore {
    /// Every store in `WorldGenPlugin.setup()` registration order.
    pub const ALL: [Self; 12] = [
        Self::BlockMask,
        Self::Noise,
        Self::ClimateMask,
        Self::PrefabPattern,
        Self::Cover,
        Self::UniquePrefab,
        Self::Layer,
        Self::Biome,
        Self::CaveNode,
        Self::CaveType,
        Self::Zone,
        Self::World,
    ];

    /// The Java asset class simple name used in diagnostics.
    pub fn asset_type(self) -> &'static str {
        match self {
            Self::BlockMask => "BlockMask",
            Self::Noise => "NoiseAsset",
            Self::ClimateMask => "ClimateMaskAsset",
            Self::PrefabPattern => "PrefabPatternAsset",
            Self::Cover => "CoverAsset",
            Self::UniquePrefab => "UniquePrefabAsset",
            Self::Layer => "WorldGenLayerAsset",
            Self::Biome => "WorldGenBiomeAsset",
            Self::CaveNode => "CaveNodeAsset",
            Self::CaveType => "CaveTypeAsset",
            Self::Zone => "ZoneAsset",
            Self::World => "WorldGenWorldAsset",
        }
    }

    /// The directory name under `Server/WorldGen` and `WorldGenPlugin` path.
    pub fn directory(self) -> &'static str {
        match self {
            Self::BlockMask => "BlockMasks",
            Self::Noise => "Noises",
            Self::ClimateMask => "ClimateMasks",
            Self::PrefabPattern => "PrefabPatterns",
            Self::Cover => "Covers",
            Self::UniquePrefab => "UniquePrefabs",
            Self::Layer => "Layers",
            Self::Biome => "Biomes",
            Self::CaveNode => "CaveNodes",
            Self::CaveType => "CaveTypes",
            Self::Zone => "Zones",
            Self::World => "Worlds",
        }
    }

    /// The pack-relative directory path of this store.
    pub fn pack_directory(self) -> String {
        format!("{WORLD_GEN_ROOT}/{}", self.directory())
    }

    /// The Java `AssetStore` path (`WorldGen/<Directory>`).
    pub fn asset_store_path(self) -> &'static str {
        match self {
            Self::BlockMask => "WorldGen/BlockMasks",
            Self::Noise => "WorldGen/Noises",
            Self::ClimateMask => "WorldGen/ClimateMasks",
            Self::PrefabPattern => "WorldGen/PrefabPatterns",
            Self::Cover => "WorldGen/Covers",
            Self::UniquePrefab => "WorldGen/UniquePrefabs",
            Self::Layer => "WorldGen/Layers",
            Self::Biome => "WorldGen/Biomes",
            Self::CaveNode => "WorldGen/CaveNodes",
            Self::CaveType => "WorldGen/CaveTypes",
            Self::Zone => "WorldGen/Zones",
            Self::World => "WorldGen/Worlds",
        }
    }
}

/// Store counts returned by the loader (useful in tests and diagnostics).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorldGenStoreCounts {
    /// `BlockMask` assets.
    pub block_masks: usize,
    /// `NoiseAsset` assets.
    pub noises: usize,
    /// `ClimateMaskAsset` assets.
    pub climate_masks: usize,
    /// `PrefabPatternAsset` assets.
    pub prefab_patterns: usize,
    /// `CoverAsset` assets.
    pub covers: usize,
    /// `UniquePrefabAsset` assets.
    pub unique_prefabs: usize,
    /// `WorldGenLayerAsset` assets.
    pub layers: usize,
    /// `WorldGenBiomeAsset` assets.
    pub biomes: usize,
    /// `CaveNodeAsset` assets.
    pub cave_nodes: usize,
    /// `CaveTypeAsset` assets.
    pub cave_types: usize,
    /// `ZoneAsset` assets.
    pub zones: usize,
    /// `WorldGenWorldAsset` assets.
    pub worlds: usize,
}

impl WorldGenStoreCounts {
    /// Total number of loaded assets across all twelve stores.
    pub fn total(&self) -> usize {
        self.block_masks
            + self.noises
            + self.climate_masks
            + self.prefab_patterns
            + self.covers
            + self.unique_prefabs
            + self.layers
            + self.biomes
            + self.cave_nodes
            + self.cave_types
            + self.zones
            + self.worlds
    }

    /// The count of one store.
    pub fn get(&self, store: WorldGenStore) -> usize {
        match store {
            WorldGenStore::BlockMask => self.block_masks,
            WorldGenStore::Noise => self.noises,
            WorldGenStore::ClimateMask => self.climate_masks,
            WorldGenStore::PrefabPattern => self.prefab_patterns,
            WorldGenStore::Cover => self.covers,
            WorldGenStore::UniquePrefab => self.unique_prefabs,
            WorldGenStore::Layer => self.layers,
            WorldGenStore::Biome => self.biomes,
            WorldGenStore::CaveNode => self.cave_nodes,
            WorldGenStore::CaveType => self.cave_types,
            WorldGenStore::Zone => self.zones,
            WorldGenStore::World => self.worlds,
        }
    }
}
