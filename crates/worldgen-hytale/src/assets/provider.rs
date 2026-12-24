//! Build-299 `HytaleAssetsWorldGenProvider` — staged candidate
//! build/install with epoch rejection and published snapshot tracking.
//!
//! Ports `com.hypixel.hytale.builtin.worldgen.HytaleAssetsWorldGenProvider`
//! onto the asset-graph runtime.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use worldgen_model::registry::Registries;

use crate::assets::runtime::{build_world_generator_with_options, RuntimeBuildOptions};
use crate::assets::world_gen_assets::WorldGenAssets;
use crate::chunk::chunk_generator::ChunkGenerator;
use crate::world_gen_provider::WorldGenLoadError;
use crate::world_gen_reload::{
    install_candidate, PublishedBuild, StagedInstaller, StagedWorldGenProvider,
};

static NEXT_CAPTURE_EPOCH: AtomicU64 = AtomicU64::new(1);

/// Captures a fresh snapshot epoch (Java `WorldGenMembershipSnapshot.captureEpoch`).
pub fn next_capture_epoch() -> u64 {
    NEXT_CAPTURE_EPOCH.fetch_add(1, Ordering::SeqCst)
}

/// The build-299 asset-backed provider.
pub struct HytaleAssetsWorldGenProvider {
    config: String,
    pack_path: PathBuf,
    registries: Rc<Registries>,
    runtime_options: RuntimeBuildOptions,
    published: Mutex<Option<PublishedBuild>>,
}

impl HytaleAssetsWorldGenProvider {
    /// Java `ID`.
    pub const ID: &'static str = "HytaleAssets";
    /// Java `DEFAULT_CONFIG`.
    pub const DEFAULT_CONFIG: &'static str = "Default";

    /// Construct the provider for a world config key and asset pack path.
    pub fn new(
        config: impl Into<String>,
        pack_path: impl Into<PathBuf>,
        registries: Rc<Registries>,
    ) -> Self {
        Self {
            config: config.into(),
            pack_path: pack_path.into(),
            registries,
            runtime_options: RuntimeBuildOptions::default(),
            published: Mutex::new(None),
        }
    }

    /// Overrides the extracted prefab root used during generation.
    pub fn with_assets_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.runtime_options.assets_root = Some(root.into());
        self
    }

    /// The configured `WorldGenWorldAsset` key.
    pub fn get_config(&self) -> &str {
        &self.config
    }

    /// Builds a complete candidate from the configured pack without changing
    /// the installed generator.
    pub fn build_candidate(&self) -> Result<PublishedBuild, WorldGenLoadError> {
        let assets = WorldGenAssets::load(&self.pack_path)
            .map_err(|error| WorldGenLoadError::new(error.to_string()))?;
        self.build_candidate_from_snapshot(&assets)
    }

    /// Builds a candidate from an already captured snapshot.
    pub fn build_candidate_from_snapshot(
        &self,
        assets: &WorldGenAssets,
    ) -> Result<PublishedBuild, WorldGenLoadError> {
        self.build_candidate_from_snapshot_at(assets, next_capture_epoch())
    }

    /// Builds a candidate with an explicit capture epoch.
    pub fn build_candidate_from_snapshot_at(
        &self,
        assets: &WorldGenAssets,
        capture_epoch: u64,
    ) -> Result<PublishedBuild, WorldGenLoadError> {
        if self.config.trim().is_empty() {
            return Err(WorldGenLoadError::new(
                "HytaleAssets Config must not be null or blank.",
            ));
        }
        let diagnostics = assets.validate(Some(&self.registries));
        if !diagnostics.is_valid() {
            let external_prefabs = self
                .runtime_options
                .assets_root
                .as_ref()
                .is_some_and(|root| root.join("Server").join("Prefabs").is_dir());
            let errors: Vec<String> = diagnostics
                .errors()
                .filter(|issue| {
                    !(external_prefabs && issue.message.contains("missing prefab selection"))
                })
                .map(ToString::to_string)
                .collect();
            if !errors.is_empty() {
                return Err(WorldGenLoadError::new(errors.join("; ")));
            }
        }
        let built = build_world_generator_with_options(
            assets,
            Rc::clone(&self.registries),
            &self.config,
            self.runtime_options.clone(),
        )
        .map_err(|error| WorldGenLoadError::new(error.to_string()))?;
        Ok(PublishedBuild::new(built.generator, capture_epoch))
    }

    /// Java `getGenerator()`: builds an unpublished candidate generator.
    pub fn get_generator(&self) -> Result<Rc<ChunkGenerator>, WorldGenLoadError> {
        Ok(self.build_candidate()?.generator())
    }

    /// The currently published build, if any.
    pub fn get_published_build(&self) -> Option<PublishedBuild> {
        self.published
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .map(|candidate| PublishedBuild::new(candidate.generator(), candidate.capture_epoch()))
    }

    /// Java `installCandidate(PublishedBuild, Installer)`.
    pub fn install_candidate(
        &self,
        candidate: PublishedBuild,
        installer: &dyn StagedInstaller,
    ) -> Result<bool, String> {
        install_candidate(&self.published, candidate, installer)
    }
}

impl StagedWorldGenProvider for HytaleAssetsWorldGenProvider {
    type Candidate = PublishedBuild;

    fn build_candidate(&self) -> Result<Self::Candidate, WorldGenLoadError> {
        HytaleAssetsWorldGenProvider::build_candidate(self)
    }

    fn install_candidate(
        &self,
        candidate: Self::Candidate,
        installer: &dyn StagedInstaller,
    ) -> Result<bool, String> {
        HytaleAssetsWorldGenProvider::install_candidate(self, candidate, installer)
    }
}
