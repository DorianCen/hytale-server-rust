//! Shared worldgen boot: asset pack → phase-2 registry → worldgen registries →
//! `worldgen-server` worker pool → runtime [`ChunkColumn`].
//!
//! `headless` and the saved-world boot both need the same generator setup; this
//! module owns it so they cannot drift.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

use hytale_assets::{AssetError, AssetPack, AssetRegistry, ConfigAssets};
use hytale_interactions::{InteractionCatalog, InteractionError};
use hytale_world::chunk::column::ChunkColumn;
use hytale_world::chunk::providers::{
    generate_legacy_column, CubicTestWorldGenProvider, DummyWorldGenProvider, FlatWorldGenProvider,
    VoidWorldGenProvider,
};
use hytale_world::chunk::section::SectionError;
use hytale_world::registry::{registries_from_assets, RegistryError};
use thiserror::Error;
use worldgen_hytale::assets::{
    build_world_generator_with_options, BuiltWorldGen, RuntimeBuildOptions, WorldGenAssets,
};
use worldgen_hytale::chunk::chunk_generator_resource::ChunkGeneratorResource;
use worldgen_hytale::prefab::buffer::prefab_buffer::PrefabBuffer;
use worldgen_hytale::prefab::prefab_store::PrefabStore;
use worldgen_hytale::prefab::prefab_store_root::PrefabStoreRoot;
use worldgen_hytale::world_gen::{generate_chunk, WorldGenError, WorldGenOptions, WorldGenRequest};
use worldgen_hytale::world_gen_config::WorldGenConfig;
use worldgen_hytale::world_gen_provider_config::{
    FlatWorldGenProviderConfig, VoidWorldGenProviderConfig, WorldGenProviderConfig,
};
use worldgen_model::registry::Registries;
use worldgen_server::{ChunkProvider, ChunkProviderError, ChunkRequest, WorldGenChunkProvider};

/// Generator name passed to the world-gen loader.
pub const GENERATOR_NAME: &str = "Default";
/// Generator version passed to the world-gen loader.
pub const GENERATOR_VERSION: &str = "0.0.0";
/// Vanilla provider label used by the chunk goldens.
pub const SEED_LABEL: &str = "ChunkGenerator";

/// Paths and worker settings for a generator boot.
#[derive(Debug, Clone)]
pub struct GeneratorOptions {
    /// `Assets/Assets.zip` (or an unpacked directory).
    pub assets_pack: PathBuf,
    /// Unpacked asset tree for prefabs, environments and tint gradients.
    pub assets_root: PathBuf,
    /// World-gen data folder (`World.json`).
    pub world_dir: PathBuf,
    /// Worldgen worker count.
    pub workers: usize,
}

/// Errors from the generator boot or one chunk conversion.
#[derive(Debug, Error)]
pub enum GenerationError {
    /// The asset pack could not be loaded.
    #[error(transparent)]
    Asset(#[from] AssetError),
    /// The asset registry could not be bridged into the worldgen registries.
    #[error(transparent)]
    Registry(#[from] RegistryError),
    /// The generation service failed to load or generate.
    #[error(transparent)]
    Chunk(#[from] ChunkProviderError),
    /// The worldgen service failed to start.
    #[error(transparent)]
    WorldGen(#[from] WorldGenError),
    /// The generated chunk could not be converted.
    #[error(transparent)]
    Section(#[from] SectionError),
    /// A required path is missing.
    #[error("required path is missing: {path} ({what})")]
    MissingPath {
        /// Path that was checked.
        path: PathBuf,
        /// What the path should contain.
        what: &'static str,
    },
    /// Interaction assets failed to load for the shared context.
    #[error(transparent)]
    Interactions(#[from] InteractionError),
    /// The shared config burst could not be encoded.
    #[error(transparent)]
    AssetPackets(#[from] hytale_assets::AssetPacketError),
    /// The worker count is zero.
    #[error("the worldgen worker count must be positive")]
    NoWorkers,
    /// The world generator provider config or asset-backed loader failed.
    #[error("world generator provider error: {0}")]
    Provider(String),
}

/// Asset and packet state that is independent of one world.
///
/// A process can serve several worlds from one asset pack; constructing the
/// phase-2 registry, interaction catalog and encoded config burst once avoids
/// repeating the expensive decode/encode work per world. Sharing is opt-in with
/// `HYTALE_SHARED_ASSETS=1` (the test scripts enable it).
#[derive(Clone)]
pub struct SharedGeneratorAssets {
    assets: Arc<AssetRegistry>,
    registries: Arc<Registries>,
    interactions: Arc<InteractionCatalog>,
    config_assets: Arc<ConfigAssets>,
}

impl SharedGeneratorAssets {
    /// The phase-2 asset registry.
    pub fn assets(&self) -> &AssetRegistry {
        &self.assets
    }

    /// The worldgen registries derived from the asset pack.
    pub fn registries(&self) -> &Arc<Registries> {
        &self.registries
    }

    /// The interaction catalog loaded from the asset pack.
    pub fn interactions(&self) -> Arc<InteractionCatalog> {
        Arc::clone(&self.interactions)
    }

    /// The encoded config asset burst shared by every session.
    pub fn config_assets(&self) -> Arc<ConfigAssets> {
        Arc::clone(&self.config_assets)
    }
}

static SHARED_GENERATOR_ASSETS: OnceLock<Mutex<HashMap<PathBuf, Arc<SharedGeneratorAssets>>>> =
    OnceLock::new();

fn shared_assets_enabled() -> bool {
    matches!(
        std::env::var("HYTALE_SHARED_ASSETS").as_deref(),
        Ok("1" | "true" | "on" | "yes")
    )
}

/// Load (or reuse) the process-wide asset context for one pack.
fn shared_generator_assets(
    options: &GeneratorOptions,
) -> Result<Arc<SharedGeneratorAssets>, GenerationError> {
    let key =
        std::fs::canonicalize(&options.assets_pack).unwrap_or_else(|_| options.assets_pack.clone());
    let cache = SHARED_GENERATOR_ASSETS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut cache = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(shared) = cache.get(&key) {
        return Ok(Arc::clone(shared));
    }

    let pack = AssetPack::open(&options.assets_pack)?;
    let assets = Arc::new(AssetRegistry::load_phase2(&pack)?);
    let registries = Arc::new(registries_from_assets(&assets)?);
    let interactions = Arc::new(InteractionCatalog::load(&pack)?);
    let config_assets = Arc::new(assets.config_assets()?);
    let shared = Arc::new(SharedGeneratorAssets {
        assets,
        registries,
        interactions,
        config_assets,
    });
    cache.insert(key, Arc::clone(&shared));
    Ok(shared)
}

/// Synchronous synthetic provider backend (Flat/Void/Dummy/CubicTest).
enum SyntheticWorldGen {
    Flat(FlatWorldGenProvider),
    Void(VoidWorldGenProvider),
    Dummy(DummyWorldGenProvider),
    CubicTest(CubicTestWorldGenProvider),
}

impl SyntheticWorldGen {
    fn generate(&self, seed: i32, chunk_x: i32, chunk_z: i32) -> Option<ChunkColumn> {
        match self {
            Self::Flat(provider) => generate_legacy_column(provider, seed, chunk_x, chunk_z),
            Self::Void(provider) => generate_legacy_column(provider, seed, chunk_x, chunk_z),
            Self::Dummy(provider) => generate_legacy_column(provider, seed, chunk_x, chunk_z),
            Self::CubicTest(provider) => generate_legacy_column(provider, seed, chunk_x, chunk_z),
        }
    }

    fn default_spawn_provider(&self, seed: i32) -> hytale_world::spawn::SpawnProvider {
        match self {
            Self::Flat(provider) => provider.default_spawn_provider(seed),
            Self::Void(provider) => provider.default_spawn_provider(seed),
            Self::Dummy(provider) => provider.default_spawn_provider(seed),
            Self::CubicTest(provider) => provider.default_spawn_provider(seed),
        }
    }
}

/// The active chunk-generation backend.
enum GeneratorBackend {
    Legacy(WorldGenChunkProvider),
    Synthetic(SyntheticWorldGen),
    Asset(Box<BuiltWorldGen>),
}

/// One asset registry + generator pair.
pub struct WorldGenerator {
    assets: Arc<AssetRegistry>,
    registries: Arc<Registries>,
    provider: GeneratorBackend,
    /// CoreServer asset-pack prefabs (`Server/Prefabs`), resolved with the
    /// same block/fluid registries the generator uses.
    prefabs: PrefabStore,
    /// Process-wide asset/interaction/config context when sharing is enabled.
    shared: Option<Arc<SharedGeneratorAssets>>,
    /// Reused per-world scratch resource (keeps the generator binding and
    /// prefab cache warm across chunks).
    resource: RefCell<ChunkGeneratorResource>,
}

impl WorldGenerator {
    /// Load the asset pack and start the legacy folder-fixture generator
    /// workers.
    ///
    /// This is the explicit archived legacy folder-fixture path
    /// (`testdata/legacy/build258/Default`). New worlds select a provider
    /// through [`Self::open_with_provider`].
    pub fn open(options: &GeneratorOptions) -> Result<Self, GenerationError> {
        require_pack(&options.assets_pack, "asset pack")?;
        require_dir(&options.assets_root, "unpacked asset tree")?;
        require_file(&options.world_dir.join("World.json"), "world configuration")?;
        if options.workers == 0 {
            return Err(GenerationError::NoWorkers);
        }

        let shared = if shared_assets_enabled() {
            Some(shared_generator_assets(options)?)
        } else {
            None
        };
        let (assets, registries) = match &shared {
            Some(shared) => (Arc::clone(&shared.assets), Arc::clone(&shared.registries)),
            None => {
                let pack = AssetPack::open(&options.assets_pack)?;
                // Phase 2 loads every child store the join streams.
                let assets = Arc::new(AssetRegistry::load_phase2(&pack)?);
                let registries = Arc::new(registries_from_assets(&assets)?);
                (assets, registries)
            }
        };
        let prefab_root = PrefabStoreRoot::resolve_prefab_store(
            PrefabStoreRoot::Assets,
            &options.world_dir,
            &options.assets_root,
        );
        let prefabs = PrefabStore::new(prefab_root, Rc::new((*registries).clone()));
        let config = WorldGenConfig::new(
            options.world_dir.clone(),
            GENERATOR_NAME.to_string(),
            GENERATOR_VERSION.to_string(),
        );
        let provider = WorldGenChunkProvider::new(
            config,
            WorldGenOptions {
                workers: options.workers,
                seed_label: SEED_LABEL.to_string(),
                assets_root: Some(options.assets_root.clone()),
                registries_path: None,
                registries: Some(Arc::clone(&registries)),
            },
        )?;
        Ok(Self {
            assets,
            registries,
            provider: GeneratorBackend::Legacy(provider),
            prefabs,
            shared,
            resource: RefCell::new(ChunkGeneratorResource::new()),
        })
    }

    /// Selects the world generator provider from the world config.
    ///
    /// Validates the provider config and loads the asset-backed
    /// `Server/WorldGen` stores for `HytaleAssets` / legacy `Hytale`, builds
    /// the asset-graph runtime generator (or a synthetic provider backend) and
    /// keeps the explicit legacy `World.json` fixture folder compatibility for
    /// the versioned legacy tests.
    pub fn open_with_provider(
        options: &GeneratorOptions,
        provider: &WorldGenProviderConfig,
    ) -> Result<Self, GenerationError> {
        provider
            .validate(None)
            .map_err(|error| GenerationError::Provider(error.to_string()))?;
        match provider {
            WorldGenProviderConfig::HytaleLegacy(_)
                if options.world_dir.join("World.json").is_file() =>
            {
                // Explicit archived folder fixture compatibility for the
                // versioned legacy tests.
                Self::open(options)
            }
            WorldGenProviderConfig::HytaleAssets(_) | WorldGenProviderConfig::HytaleLegacy(_) => {
                Self::open_asset(options, provider)
            }
            WorldGenProviderConfig::Flat(_)
            | WorldGenProviderConfig::Void(_)
            | WorldGenProviderConfig::Dummy
            | WorldGenProviderConfig::CubicTest(_) => Self::open_synthetic(options, provider),
        }
    }

    fn open_asset(
        options: &GeneratorOptions,
        provider: &WorldGenProviderConfig,
    ) -> Result<Self, GenerationError> {
        require_pack(&options.assets_pack, "asset pack")?;
        if options.workers == 0 {
            return Err(GenerationError::NoWorkers);
        }
        let shared = if shared_assets_enabled() {
            Some(shared_generator_assets(options)?)
        } else {
            None
        };
        let (assets, registries) = match &shared {
            Some(shared) => (Arc::clone(&shared.assets), Arc::clone(&shared.registries)),
            None => {
                let pack = AssetPack::open(&options.assets_pack)?;
                let assets = Arc::new(AssetRegistry::load_phase2(&pack)?);
                let registries = Arc::new(registries_from_assets(&assets)?);
                (assets, registries)
            }
        };
        let world_pack = if options.world_dir.join("Server").join("WorldGen").is_dir() {
            options.world_dir.as_path()
        } else {
            options.assets_pack.as_path()
        };
        let world_assets = WorldGenAssets::load(world_pack)
            .map_err(|error| GenerationError::Provider(error.to_string()))?;
        let diagnostics = world_assets.validate(Some(&registries));
        if !diagnostics.is_valid() {
            let external_prefabs = options.assets_root.join("Server").join("Prefabs").is_dir();
            let errors: Vec<String> = diagnostics
                .errors()
                .filter(|issue| {
                    !(external_prefabs && issue.message.contains("missing prefab selection"))
                })
                .map(ToString::to_string)
                .collect();
            if !errors.is_empty() {
                return Err(GenerationError::Provider(errors.join("; ")));
            }
        }
        let world_key = provider.world_asset_key().unwrap_or("Default");
        let mut build_options = RuntimeBuildOptions::default();
        if options.assets_root.join("Server").join("Prefabs").is_dir() {
            build_options.assets_root = Some(options.assets_root.clone());
        }
        let built = build_world_generator_with_options(
            &world_assets,
            Rc::new((*registries).clone()),
            world_key,
            build_options,
        )
        .map_err(|error| GenerationError::Provider(error.to_string()))?;
        let prefab_root = PrefabStoreRoot::resolve_prefab_store(
            PrefabStoreRoot::Assets,
            &options.world_dir,
            &options.assets_root,
        );
        let prefabs = PrefabStore::new(prefab_root, Rc::new((*registries).clone()));
        Ok(Self {
            assets,
            registries,
            provider: GeneratorBackend::Asset(Box::new(built)),
            prefabs,
            shared,
            resource: RefCell::new(ChunkGeneratorResource::new()),
        })
    }

    fn open_synthetic(
        options: &GeneratorOptions,
        provider: &WorldGenProviderConfig,
    ) -> Result<Self, GenerationError> {
        require_pack(&options.assets_pack, "asset pack")?;
        require_dir(&options.assets_root, "unpacked asset tree")?;
        if options.workers == 0 {
            return Err(GenerationError::NoWorkers);
        }
        let shared = if shared_assets_enabled() {
            Some(shared_generator_assets(options)?)
        } else {
            None
        };
        let (assets, registries) = match &shared {
            Some(shared) => (Arc::clone(&shared.assets), Arc::clone(&shared.registries)),
            None => {
                let pack = AssetPack::open(&options.assets_pack)?;
                let assets = Arc::new(AssetRegistry::load_phase2(&pack)?);
                let registries = Arc::new(registries_from_assets(&assets)?);
                (assets, registries)
            }
        };
        provider
            .validate(Some(&registries))
            .map_err(|error| GenerationError::Provider(error.message))?;
        let synthetic = match provider {
            WorldGenProviderConfig::Flat(FlatWorldGenProviderConfig { .. }) => {
                let WorldGenProviderConfig::Flat(flat) = provider else {
                    unreachable!()
                };
                SyntheticWorldGen::Flat(
                    FlatWorldGenProvider::from_config(flat, &registries)
                        .map_err(|error| GenerationError::Provider(error.to_string()))?,
                )
            }
            WorldGenProviderConfig::Void(VoidWorldGenProviderConfig { .. }) => {
                let WorldGenProviderConfig::Void(void) = provider else {
                    unreachable!()
                };
                SyntheticWorldGen::Void(
                    VoidWorldGenProvider::from_config(void, &registries)
                        .map_err(|error| GenerationError::Provider(error.to_string()))?,
                )
            }
            WorldGenProviderConfig::Dummy => SyntheticWorldGen::Dummy(DummyWorldGenProvider::new()),
            WorldGenProviderConfig::CubicTest(_) => {
                let WorldGenProviderConfig::CubicTest(cubic) = provider else {
                    unreachable!()
                };
                let root = options.assets_root.join("Server").join("Prefabs");
                let cubic_provider = if cubic.prefab_paths.is_empty() {
                    CubicTestWorldGenProvider::from_config(cubic, &registries)
                } else {
                    CubicTestWorldGenProvider::from_config_with_prefab_root(
                        cubic,
                        &registries,
                        &root,
                    )
                }
                .map_err(|error| GenerationError::Provider(error.to_string()))?;
                SyntheticWorldGen::CubicTest(cubic_provider)
            }
            _ => unreachable!(),
        };
        let prefab_root = PrefabStoreRoot::resolve_prefab_store(
            PrefabStoreRoot::Assets,
            &options.world_dir,
            &options.assets_root,
        );
        let prefabs = PrefabStore::new(prefab_root, Rc::new((*registries).clone()));
        Ok(Self {
            assets,
            registries,
            provider: GeneratorBackend::Synthetic(synthetic),
            prefabs,
            shared,
            resource: RefCell::new(ChunkGeneratorResource::new()),
        })
    }

    /// The phase-2 asset registry used for the storage/packet codecs.
    pub fn assets(&self) -> &AssetRegistry {
        &self.assets
    }

    /// Shared handle to the phase-2 asset registry.
    pub fn assets_arc(&self) -> Arc<AssetRegistry> {
        Arc::clone(&self.assets)
    }

    /// The shared asset context, when `HYTALE_SHARED_ASSETS` is enabled.
    pub fn shared_assets(&self) -> Option<Arc<SharedGeneratorAssets>> {
        self.shared.as_ref().map(Arc::clone)
    }

    /// The prefab store rooted at `Assets/<pack>/Server/Prefabs`.
    pub fn prefab_store(&self) -> &PrefabStore {
        &self.prefabs
    }

    /// Resolve and load one prefab by its dotted name.
    ///
    /// Returns `None` when the name matches no prefab file.
    pub fn prefab(&self, name: &str) -> Option<Rc<PrefabBuffer>> {
        let paths = self.prefabs.resolve(name);
        let path = paths.first()?;
        Some(self.prefabs.load(path))
    }

    /// Generate one chunk and convert it to the runtime column.
    pub fn generate(
        &self,
        seed: i32,
        chunk_x: i32,
        chunk_z: i32,
    ) -> Result<ChunkColumn, GenerationError> {
        match &self.provider {
            GeneratorBackend::Legacy(provider) => {
                let result = provider.generate(ChunkRequest::new(seed, chunk_x, chunk_z))?;
                Ok(ChunkColumn::from_generated_chunk_with_registries(
                    &result.chunk,
                    &self.registries,
                )?)
            }
            GeneratorBackend::Synthetic(provider) => {
                provider.generate(seed, chunk_x, chunk_z).ok_or_else(|| {
                    GenerationError::Provider("the synthetic provider returned no column".into())
                })
            }
            GeneratorBackend::Asset(built) => {
                let mut resource = self.resource.borrow_mut();
                let result = generate_chunk(
                    &built.generator,
                    Rc::clone(&built.registries),
                    &mut resource,
                    &WorldGenRequest::new(seed, chunk_x, chunk_z),
                )?;
                Ok(ChunkColumn::from_generated_chunk_with_registries(
                    &result.chunk,
                    &self.registries,
                )?)
            }
        }
    }

    /// Java IWorldGen.getDefaultSpawnProvider(seed) fallback when the world
    /// config carries no explicit SpawnProvider.
    pub fn default_spawn_provider(&self, seed: i32) -> Option<hytale_world::spawn::SpawnProvider> {
        match &self.provider {
            GeneratorBackend::Legacy(_) => None,
            GeneratorBackend::Synthetic(provider) => Some(provider.default_spawn_provider(seed)),
            GeneratorBackend::Asset(built) => {
                let points = built
                    .generator
                    .get_spawn_points(seed)
                    .into_iter()
                    .map(|transform| {
                        let position = transform.get_position();
                        let rotation = transform.get_rotation();
                        hytale_world::player_data::PlayerTransform::new(
                            hytale_world::player_data::Position {
                                x: position.x,
                                y: position.y,
                                z: position.z,
                            },
                            hytale_world::player_data::Rotation {
                                pitch: rotation.pitch(),
                                yaw: rotation.yaw(),
                                roll: rotation.roll(),
                            },
                        )
                    })
                    .collect();
                Some(hytale_world::spawn::SpawnProvider::FitToHeightMap(
                    Box::new(hytale_world::spawn::SpawnProvider::Individual(points)),
                ))
            }
        }
    }

    /// Stop the generator workers.
    pub fn shutdown(&self) {
        match &self.provider {
            GeneratorBackend::Legacy(provider) => provider.shutdown(),
            GeneratorBackend::Synthetic(_) => {}
            GeneratorBackend::Asset(built) => built.generator.shutdown(),
        }
    }
}

fn require_file(path: &std::path::Path, what: &'static str) -> Result<(), GenerationError> {
    if path.is_file() {
        Ok(())
    } else {
        Err(GenerationError::MissingPath {
            path: path.to_path_buf(),
            what,
        })
    }
}

/// Asset packs can be a `.zip` or an extracted directory.
fn require_pack(path: &std::path::Path, what: &'static str) -> Result<(), GenerationError> {
    if path.is_file() || path.is_dir() {
        Ok(())
    } else {
        Err(GenerationError::MissingPath {
            path: path.to_path_buf(),
            what,
        })
    }
}

fn require_dir(path: &std::path::Path, what: &'static str) -> Result<(), GenerationError> {
    if path.is_dir() {
        Ok(())
    } else {
        Err(GenerationError::MissingPath {
            path: path.to_path_buf(),
            what,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use worldgen_hytale::world_gen_provider_config::{
        HytaleAssetsWorldGenProviderConfig, WorldGenProviderConfig,
    };

    #[test]
    fn provider_selection_validates_before_touching_the_legacy_world_folder() {
        let options = GeneratorOptions {
            assets_pack: PathBuf::from("/nonexistent/Assets.zip"),
            assets_root: PathBuf::from("/nonexistent/extracted"),
            world_dir: PathBuf::from("/nonexistent/world"),
            workers: 1,
        };
        let provider = WorldGenProviderConfig::HytaleAssets(HytaleAssetsWorldGenProviderConfig {
            config: String::new(),
        });
        let error = WorldGenerator::open_with_provider(&options, &provider)
            .err()
            .expect("blank Config is rejected");
        assert!(
            error
                .to_string()
                .contains("HytaleAssets Config must not be null or blank."),
            "{error}"
        );
    }
}
