//! Asset-backed build-299 world generation (`Server/WorldGen` stores).
//!
//! This module owns the twelve store loaders, `Parent` inheritance, typed
//! document models, deterministic validation diagnostics and the default
//! world/zone/biome/layer resolution used by
//! `HytaleAssetsWorldGenProvider`. Runtime chunk generation from this graph
//! is ported in T82; the legacy `Server/World/Default` folder loader remains
//! available as an explicit fixture mode.

pub mod diagnostics;
pub mod documents;
pub mod store;
pub mod world_gen_assets;

pub use diagnostics::{
    DiagnosticSeverity, WorldGenAssetError, WorldGenDiagnostic, WorldGenDiagnostics,
};
pub use documents::{
    BiomeKind, BlockMaskAsset, CaveNodeAsset, CaveTypeAsset, ClimateMaskAsset, CoverAsset,
    LayerKind, MembershipReference, NoiseAsset, ParsedDocument, PrefabPatternAsset, ResolvedAsset,
    UniquePrefabAsset, WorldGenBiomeAsset, WorldGenLayerAsset, WorldGenWorldAsset, ZoneAsset,
};
pub use store::{WorldGenStore, WorldGenStoreCounts, WORLD_GEN_ROOT};
pub use world_gen_assets::{
    MaskImage, ResolvedMembership, ResolvedWorld, WorldGenAssets, MAX_MASK_IMAGE_DIMENSION,
    MAX_MASK_IMAGE_PIXELS,
};
