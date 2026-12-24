//! Runtime construction for the asset-backed build-299 `WorldGenerator`.
//!
//! Ports `HytaleAssetsWorldGenProvider` / `WorldGenWorldAsset.build` and
//! the asset builders (`NoiseAsset`, `ClimateMaskAsset`, `WorldGenBiomeAsset`,
//! `WorldGenLayerAsset`, `CoverAsset`, `PrefabPatternAsset`, `ZoneAsset`,
//! `CaveTypeAsset`, `CaveNodeAsset`) into the existing runtime object graph.

pub mod biome;
pub mod block_mask;
pub mod cave;
pub mod climate;
pub mod common;
pub mod context;
pub mod membership;
pub mod noise;
pub mod prefab_pattern;
pub mod values;
pub mod world;
pub mod zone;

use std::path::PathBuf;
use std::rc::Rc;

use worldgen_model::registry::Registries;

use crate::assets::diagnostics::WorldGenAssetError;
use crate::assets::world_gen_assets::{ResolvedWorld, WorldGenAssets};
use crate::chunk::chunk_generator::ChunkGenerator;
use crate::loader::world_gen_prefab_loader::WorldGenPrefabLoader;

/// Options for the asset-graph runtime build.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeBuildOptions {
    /// Optional root of the extracted asset pack used to resolve
    /// `Server/Prefabs` (defaults to the pack root when loaded from a
    /// directory, or a temporary extraction of the zip prefab tree).
    pub assets_root: Option<PathBuf>,
}

/// The built world generator and its resolved world metadata.
pub struct BuiltWorldGen {
    /// The runtime chunk generator.
    pub generator: Rc<ChunkGenerator>,
    /// The resolved world/zone/biome/layer snapshot.
    pub world: ResolvedWorld,
    /// The registry snapshot used to resolve block/fluid/environment ids.
    pub registries: Rc<Registries>,
    /// The prefab loader (its caches are cleared by `ChunkGenerator::shutdown`).
    pub prefab_loader: Rc<WorldGenPrefabLoader>,
    /// The `WorldGenWorld` asset key.
    pub world_key: String,
}

impl From<&RuntimeBuildOptions> for RuntimeBuildOptions {
    fn from(options: &RuntimeBuildOptions) -> Self {
        options.clone()
    }
}

/// Builds the `HytaleAssets` world generator for `world_key` using the
/// default options.
pub fn build_world_generator(
    assets: &WorldGenAssets,
    registries: Rc<Registries>,
    world_key: &str,
) -> Result<BuiltWorldGen, WorldGenAssetError> {
    build_world_generator_with_options(
        assets,
        registries,
        world_key,
        RuntimeBuildOptions::default(),
    )
}

/// Builds the world generator with explicit options (prefab assets root).
pub fn build_world_generator_with_options(
    assets: &WorldGenAssets,
    registries: Rc<Registries>,
    world_key: &str,
    options: impl Into<RuntimeBuildOptions>,
) -> Result<BuiltWorldGen, WorldGenAssetError> {
    world::build(assets, registries, world_key, options.into())
}
