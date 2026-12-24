//! Build-299 synthetic cubic world-generation providers.
//!
//! Mirrors the CoreServer build-299 synchronous providers that implement
//! `IWorldGen.Cubic`:
//!
//! * `FlatWorldGenProvider`
//! * `VoidWorldGenProvider`
//! * `DummyWorldGenProvider`
//! * `CubicTestWorldGenProvider`
//!
//! Block, fluid and environment names resolve to runtime ids through the
//! supplied [`Registries`], matching the Java asset-map lookups and their
//! `WorldGenLoadException` messages. The providers only depend on runtime
//! section types behind the T85 [`CubicWorldGen`] boundary.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use hytale_math::chunk_util::{self, SIZE, SIZE_MASK};
use hytale_math::fast_random::FastRandom;
use procedural::noise::hash3d;
use worldgen_hytale::prefab::buffer::prefab_buffer::PrefabBuffer;
use worldgen_hytale::prefab::buffer::prefab_buffer_call::PrefabBufferCallState;
use worldgen_hytale::prefab::prefab_rotation::PrefabRotation;
use worldgen_hytale::prefab::prefab_store::{strip_prefab_suffix, PrefabStore, JSON_FILE_SUFFIX};
use worldgen_hytale::world_gen_provider_config::{
    CubicTestWorldGenProviderConfig, FlatWorldGenProviderConfig, VoidWorldGenProviderConfig,
};
use worldgen_model::registry::Registries;

/// Java `WorldGenLoadException` as exposed by the worldgen loader.
pub use worldgen_hytale::world_gen_provider::WorldGenLoadError as ProviderLoadError;

use crate::chunk::column::{
    ChunkColumn, COLUMN_COUNT, NO_HEIGHT, SECTION_COMPONENT_BLOCK, SECTION_COMPONENT_ENVIRONMENT,
    SECTION_COMPONENT_FLUID,
};
use crate::chunk::generation::{
    ColumnHolder, CubicWorldGen, GenerationContext, SectionHolder, WorkItem,
};
use crate::chunk::palette::Palette;
use crate::chunk::section::{BlockSection, EnvironmentSection, FluidSection};
use crate::player_data::{PlayerTransform, Position, Rotation};
use crate::spawn::SpawnProvider;

/// Java `BlockType.UNKNOWN_ID` = `1` — the block placed by the `Dummy` provider.
pub const UNKNOWN_BLOCK_ID: i32 = 1;
/// Java `BlockType.EMPTY_ID` = `0` — air.
const EMPTY_BLOCK_ID: i32 = 0;
/// Java `Environment.UNKNOWN_ID` = `0`.
const UNKNOWN_ENVIRONMENT_ID: i32 = 0;
/// Java `FlatWorldGenProvider.DEFAULT_TINT` / `CubicTestWorldGenProvider.DEFAULT_TINT`
/// — `Color(91, 158, 40)`, converted with `ColorParseUtil.colorToARGBInt`.
pub const DEFAULT_TINT_ARGB: i32 = 0xFF5B_9E28u32 as i32;
/// Java `RotationTuple.NONE_INDEX` = `0`.
const ROTATION_NONE_INDEX: i32 = 0;
/// Java `FillerBlockUtil.NO_FILLER` = `0`.
const NO_FILLER: i32 = 0;

/// Resolve a Java build-299 `ColorCodec` string (`#RGB`, `#RRGGBB` or
/// `rgb(R,G,B)`) into the ARGB int produced by
/// `ColorParseUtil.colorToARGBInt(Color)`.
pub fn parse_color_argb(text: &str) -> Option<i32> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        match hex.len() {
            3 => {
                let mut channels = [0u8; 3];
                for (index, byte) in hex.bytes().enumerate() {
                    let digit = hex_digit(byte)?;
                    channels[index] = digit * 17;
                }
                Some(color_argb(channels[0], channels[1], channels[2]))
            }
            6 => {
                let red = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let green = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let blue = u8::from_str_radix(&hex[4..6], 16).ok()?;
                Some(color_argb(red, green, blue))
            }
            _ => None,
        }
    } else if let Some(inner) = text
        .strip_prefix("rgb(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let mut channels = [0u8; 3];
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() != 3 {
            return None;
        }
        for (channel, part) in channels.iter_mut().zip(parts) {
            let part = part.trim();
            if part.is_empty() || part.len() > 3 || !part.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            let value: i32 = part.parse().ok()?;
            // Java parses an int and casts it to byte (`(byte) Integer.parseInt`).
            *channel = value as u8;
        }
        Some(color_argb(channels[0], channels[1], channels[2]))
    } else {
        None
    }
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn color_argb(red: u8, green: u8, blue: u8) -> i32 {
    (0xFF00_0000u32 | (u32::from(red) << 16) | (u32::from(green) << 8) | u32::from(blue)) as i32
}

fn resolve_tint(tint: Option<&str>, default_tint: Option<i32>) -> Result<i32, ProviderLoadError> {
    match tint {
        Some(text) => parse_color_argb(text).ok_or_else(|| {
            ProviderLoadError::new("Invalid color format, expected: #RGB, #RRGGBB or rgb(R,G,B)")
        }),
        None => Ok(default_tint.unwrap_or(0)),
    }
}

fn spawn_transform(x: f64, y: f64, z: f64) -> PlayerTransform {
    PlayerTransform::new(
        Position { x, y, z },
        Rotation {
            pitch: 0.0,
            yaw: 0.0,
            roll: 0.0,
        },
    )
}

/// Java `IWorldGen.getSpawnPoints(seed)` for the synthetic providers: one
/// unrotated transform. `FitToHeightMap` is the default fallback provider.
fn default_fit_to_heightmap_spawn_provider(points: Vec<PlayerTransform>) -> SpawnProvider {
    SpawnProvider::FitToHeightMap(Box::new(SpawnProvider::Individual(points)))
}

/// One resolved `FlatWorldGenProvider.Layer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlatLayer {
    /// Inclusive lower Y bound.
    pub from: i32,
    /// Exclusive upper Y bound.
    pub to: i32,
    /// Resolved block id.
    pub block_id: i32,
    /// Resolved environment id.
    pub environment_id: i32,
}

/// Java `FlatWorldGenProvider` — layers of a single block and environment per Y.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatWorldGenProvider {
    tint: i32,
    layers: Vec<FlatLayer>,
    surface_top: i32,
}

impl FlatWorldGenProvider {
    /// Java `FlatWorldGenProvider.ID`.
    pub const ID: &'static str = "Flat";

    /// Build a provider from a parsed config, resolving names against
    /// `registries`.
    pub fn from_config(
        config: &FlatWorldGenProviderConfig,
        registries: &Registries,
    ) -> Result<Self, ProviderLoadError> {
        let tint = resolve_tint(config.tint.as_deref(), Some(DEFAULT_TINT_ARGB))?;
        let mut layers = Vec::with_capacity(config.layers.len());
        for layer in &config.layers {
            if layer.from >= layer.to {
                return Err(ProviderLoadError::new(format!(
                    "Failed to load 'Flat' WorldGen config, 'To' must be greater than 'From': from={} to={}",
                    layer.from, layer.to
                )));
            }
            let environment_id = match layer.environment.as_deref() {
                Some(environment) => registries
                    .environments
                    .index_of(environment)
                    .ok_or_else(|| ProviderLoadError::new(format!("Unknown key! {environment}")))?,
                None => UNKNOWN_ENVIRONMENT_ID,
            };
            let block_id = match layer.block_type.as_deref() {
                Some(block) => registries
                    .blocks
                    .index_of(block)
                    .ok_or_else(|| ProviderLoadError::new(format!("Unknown key! {block}")))?,
                None => EMPTY_BLOCK_ID,
            };
            layers.push(FlatLayer {
                from: layer.from,
                to: layer.to,
                block_id,
                environment_id,
            });
        }
        Self::new(tint, layers, registries)
    }

    /// Build a flat provider from already-resolved layers.
    pub fn new(
        tint: i32,
        layers: Vec<FlatLayer>,
        registries: &Registries,
    ) -> Result<Self, ProviderLoadError> {
        for layer in &layers {
            if layer.from >= layer.to {
                return Err(ProviderLoadError::new(format!(
                    "Failed to load 'Flat' WorldGen config, 'To' must be greater than 'From': from={} to={}",
                    layer.from, layer.to
                )));
            }
        }
        let surface_top = find_flat_surface_top(&layers, registries);
        Ok(Self {
            tint,
            layers,
            surface_top,
        })
    }

    /// Resolved column tint.
    pub const fn tint(&self) -> i32 {
        self.tint
    }

    /// Resolved layers in config order.
    pub fn layers(&self) -> &[FlatLayer] {
        &self.layers
    }

    /// Predicted per-column top returned by `predictSurfaceTops`.
    pub const fn surface_top(&self) -> i32 {
        self.surface_top
    }

    /// Java `FlatWorldGen.getSpawnPoints(seed)` — `Transform(0, 81, 0)`.
    pub fn spawn_points(&self, _seed: i32) -> Vec<PlayerTransform> {
        vec![spawn_transform(0.0, 81.0, 0.0)]
    }

    /// Java default `IWorldGen.getDefaultSpawnProvider`:
    /// `FitToHeightMap(Individual(getSpawnPoints(seed)))`.
    pub fn default_spawn_provider(&self, seed: i32) -> SpawnProvider {
        default_fit_to_heightmap_spawn_provider(self.spawn_points(seed))
    }

    fn fill_section_layers(&self, min_y: i32) -> ([i32; SIZE as usize], [i32; SIZE as usize]) {
        let mut block_ids = [EMPTY_BLOCK_ID; SIZE as usize];
        let mut environment_ids = [UNKNOWN_ENVIRONMENT_ID; SIZE as usize];
        let max_y = min_y + SIZE_MASK;
        for layer in &self.layers {
            let from = layer.from.max(min_y);
            let to = (layer.to - 1).min(max_y);
            if from > to {
                continue;
            }
            for y in from..=to {
                let index = (y - min_y) as usize;
                block_ids[index] = layer.block_id;
                environment_ids[index] = layer.environment_id;
            }
        }
        (block_ids, environment_ids)
    }

    fn generate_section_inner(&self, section_y: i32) -> SectionHolder {
        let min_y = section_y << chunk_util::BITS;
        let (block_ids, environment_ids) = self.fill_section_layers(min_y);

        let mut builder = SectionBuilder::new();
        for local_y in 0..SIZE {
            let block_id = block_ids[local_y as usize];
            if block_id == EMPTY_BLOCK_ID {
                continue;
            }
            for x in 0..SIZE {
                for z in 0..SIZE {
                    builder.set_block(x, local_y, z, block_id, ROTATION_NONE_INDEX, NO_FILLER);
                }
            }
        }
        let (block, fluid) = builder.build();
        let environment = build_flat_environment_section(&environment_ids);
        make_section_holder(block, fluid, environment)
    }
}

impl CubicWorldGen for FlatWorldGenProvider {
    fn generate_column(&self, _seed: i32, _index: i64, _x: i32, _z: i32) -> WorkItem<ColumnHolder> {
        WorkItem::completed(ColumnHolder::uniform_tint(self.tint))
    }

    fn generate_section(
        &self,
        _seed: i32,
        _x: i32,
        y: i32,
        _z: i32,
        _context: &GenerationContext<'_>,
    ) -> WorkItem<SectionHolder> {
        WorkItem::completed(self.generate_section_inner(y))
    }

    fn predict_surface_tops(&self, _seed: i32, _chunk_x: i32, _chunk_z: i32) -> Vec<i32> {
        vec![self.surface_top; COLUMN_COUNT]
    }
}

fn find_flat_surface_top(layers: &[FlatLayer], registries: &Registries) -> i32 {
    let mut top = NO_HEIGHT;
    for layer in layers {
        top = top.max(opaque_or_no_height(layers, layer.to - 1, registries));
        if layer.from != i32::MIN {
            top = top.max(opaque_or_no_height(layers, layer.from - 1, registries));
        }
    }
    if top == i32::MAX - 1 {
        NO_HEIGHT
    } else {
        top
    }
}

fn opaque_or_no_height(layers: &[FlatLayer], y: i32, registries: &Registries) -> i32 {
    let mut block_id = EMPTY_BLOCK_ID;
    for layer in layers {
        if y >= layer.from && y < layer.to {
            block_id = layer.block_id;
        }
    }
    if block_is_opaque(block_id, registries) {
        y
    } else {
        NO_HEIGHT
    }
}

/// Java `HeightmapColumn.BLOCK_CLASS` opacity bit: unknown non-empty ids are
/// classified opaque, while id 0 is the always-transparent empty block.
fn block_is_opaque(block_id: i32, registries: &Registries) -> bool {
    if block_id == EMPTY_BLOCK_ID {
        return false;
    }
    match registries.blocks.get(block_id) {
        Some(block) => !block.opacity.is_transparent(),
        None => true,
    }
}

fn build_flat_environment_section(
    environment_ids: &[i32; SIZE as usize],
) -> Option<EnvironmentSection> {
    let mut run_ids = Vec::new();
    let mut run_max_ys = Vec::new();
    for y in 0..SIZE as usize {
        if y == SIZE as usize - 1 || environment_ids[y + 1] != environment_ids[y] {
            run_ids.push(environment_ids[y]);
            run_max_ys.push(y as u8);
        }
    }
    if run_ids.len() == 1 {
        return (run_ids[0] != UNKNOWN_ENVIRONMENT_ID)
            .then(|| EnvironmentSection::uniform(run_ids[0]));
    }

    let mut section = EnvironmentSection::uniform(run_ids[0]);
    for z in 0..SIZE {
        for x in 0..SIZE {
            let mut min_y = 0i32;
            for (&environment_id, &max_y) in run_ids.iter().zip(&run_max_ys) {
                let max_y = i32::from(max_y);
                section
                    .set_range(x, z, min_y, max_y, environment_id)
                    .expect("flat environment runs lie inside one section");
                min_y = max_y + 1;
            }
        }
    }
    Some(section)
}

/// Java `VoidWorldGenProvider` — empty sections plus a tint/environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoidWorldGenProvider {
    tint: i32,
    environment_id: i32,
}

impl VoidWorldGenProvider {
    /// Java `VoidWorldGenProvider.ID`.
    pub const ID: &'static str = "Void";

    /// Build a provider from a parsed config, resolving environment names
    /// against `registries`. The Java default environment key is `"Default"`.
    pub fn from_config(
        config: &VoidWorldGenProviderConfig,
        registries: &Registries,
    ) -> Result<Self, ProviderLoadError> {
        let tint = resolve_tint(config.tint.as_deref(), None)?;
        let environment = config.environment.as_deref().unwrap_or("Default");
        let environment_id = registries
            .environments
            .index_of(environment)
            .ok_or_else(|| ProviderLoadError::new(format!("Unknown key! {environment}")))?;
        Ok(Self {
            tint,
            environment_id,
        })
    }

    /// Build a void provider from resolved ids.
    pub const fn new(tint: i32, environment_id: i32) -> Self {
        Self {
            tint,
            environment_id,
        }
    }

    /// Resolved column tint.
    pub const fn tint(&self) -> i32 {
        self.tint
    }

    /// Resolved environment id.
    pub const fn environment_id(&self) -> i32 {
        self.environment_id
    }

    /// Java `VoidWorldGen.getSpawnPoints(seed)` — `Transform(0, 1, 0)`.
    pub fn spawn_points(&self, _seed: i32) -> Vec<PlayerTransform> {
        vec![spawn_transform(0.0, 1.0, 0.0)]
    }

    /// Java default `IWorldGen.getDefaultSpawnProvider`:
    /// `FitToHeightMap(Individual(getSpawnPoints(seed)))`.
    pub fn default_spawn_provider(&self, seed: i32) -> SpawnProvider {
        default_fit_to_heightmap_spawn_provider(self.spawn_points(seed))
    }
}

impl CubicWorldGen for VoidWorldGenProvider {
    fn generate_column(&self, _seed: i32, _index: i64, _x: i32, _z: i32) -> WorkItem<ColumnHolder> {
        WorkItem::completed(ColumnHolder::uniform_tint(self.tint))
    }

    fn generate_section(
        &self,
        _seed: i32,
        _x: i32,
        _y: i32,
        _z: i32,
        _context: &GenerationContext<'_>,
    ) -> WorkItem<SectionHolder> {
        let environment = (self.environment_id != UNKNOWN_ENVIRONMENT_ID)
            .then(|| EnvironmentSection::uniform(self.environment_id));
        WorkItem::completed(make_section_holder(BlockSection::new(), None, environment))
    }

    fn predict_surface_tops(&self, _seed: i32, _chunk_x: i32, _chunk_z: i32) -> Vec<i32> {
        vec![NO_HEIGHT; COLUMN_COUNT]
    }
}

/// Java `DummyWorldGenProvider` — a single layer of unknown blocks at Y=0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DummyWorldGenProvider;

impl DummyWorldGenProvider {
    /// Java `DummyWorldGenProvider.ID`.
    pub const ID: &'static str = "Dummy";

    /// A dummy provider.
    pub const fn new() -> Self {
        Self
    }

    /// Java `DummyWorldGen.getSpawnPoints(seed)` — `Transform(0, 1, 0)`.
    pub fn spawn_points(&self, _seed: i32) -> Vec<PlayerTransform> {
        vec![spawn_transform(0.0, 1.0, 0.0)]
    }

    /// Java default `IWorldGen.getDefaultSpawnProvider`:
    /// `FitToHeightMap(Individual(getSpawnPoints(seed)))`.
    pub fn default_spawn_provider(&self, seed: i32) -> SpawnProvider {
        default_fit_to_heightmap_spawn_provider(self.spawn_points(seed))
    }
}

impl CubicWorldGen for DummyWorldGenProvider {
    fn generate_column(&self, _seed: i32, _index: i64, _x: i32, _z: i32) -> WorkItem<ColumnHolder> {
        WorkItem::completed(ColumnHolder::new())
    }

    fn generate_section(
        &self,
        _seed: i32,
        _x: i32,
        y: i32,
        _z: i32,
        _context: &GenerationContext<'_>,
    ) -> WorkItem<SectionHolder> {
        let mut builder = SectionBuilder::new();
        if y == 0 {
            for x in 0..SIZE {
                for z in 0..SIZE {
                    builder.set_block(x, 0, z, UNKNOWN_BLOCK_ID, ROTATION_NONE_INDEX, NO_FILLER);
                }
            }
        }
        let (block, fluid) = builder.build();
        WorkItem::completed(make_section_holder(block, fluid, None))
    }

    fn predict_surface_tops(&self, _seed: i32, _chunk_x: i32, _chunk_z: i32) -> Vec<i32> {
        vec![0; COLUMN_COUNT]
    }
}

/// Java `CubicTestWorldGenProvider` — deterministic colour-coded feature
/// regions used to exercise cubic sections and heightmap prediction.
pub struct CubicTestWorldGenProvider {
    tint_id: i32,
    environment_id: i32,
    spawn_y: i32,
    blocks: RegionBlocks,
    water_fluid_id: i32,
    water_fluid_level: i8,
    prefabs: Vec<Rc<PrefabBuffer>>,
    prefab_cell_size: i32,
    max_prefab_extent: i32,
    prefab_density: f32,
    spawn_suppress_xz: i32,
    spawn_suppress_y_min: i32,
    spawn_suppress_y_max: i32,
}

impl std::fmt::Debug for CubicTestWorldGenProvider {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CubicTestWorldGenProvider")
            .field("tint_id", &self.tint_id)
            .field("environment_id", &self.environment_id)
            .field("spawn_y", &self.spawn_y)
            .field("blocks", &self.blocks)
            .field("water_fluid_id", &self.water_fluid_id)
            .field("water_fluid_level", &self.water_fluid_level)
            .field("prefabs", &self.prefabs.len())
            .field("prefab_cell_size", &self.prefab_cell_size)
            .field("max_prefab_extent", &self.max_prefab_extent)
            .field("prefab_density", &self.prefab_density)
            .finish()
    }
}

impl CubicTestWorldGenProvider {
    /// Java `CubicTestWorldGenProvider.ID`.
    pub const ID: &'static str = "CubicTest";

    /// Build from config without prefab files. Works cleanly when
    /// `prefab_paths` is empty; a non-empty list requires a prefab root.
    pub fn from_config(
        config: &CubicTestWorldGenProviderConfig,
        registries: &Registries,
    ) -> Result<Self, ProviderLoadError> {
        if !config.prefab_paths.is_empty() {
            return Err(ProviderLoadError::new(
                "CubicTest PrefabPaths require a prefab root",
            ));
        }
        Self::from_config_with_prefabs(config, registries, Vec::new())
    }

    /// Build from config, loading the configured prefab keys from
    /// `prefab_root` (the directory that contains the prefab files, i.e.
    /// Java's `PrefabStore.getAssetPrefabsPath()`).
    pub fn from_config_with_prefab_root(
        config: &CubicTestWorldGenProviderConfig,
        registries: &Registries,
        prefab_root: &Path,
    ) -> Result<Self, ProviderLoadError> {
        let prefabs = load_prefabs(&config.prefab_paths, registries, prefab_root)?;
        Self::from_config_with_prefabs(config, registries, prefabs)
    }

    /// Build from config, resolving prefab keys under
    /// `<assets_root>/Server/Prefabs` (Java's
    /// `PrefabStore.getAssetPrefabsPath()` for an asset pack root).
    pub fn from_config_with_assets_root(
        config: &CubicTestWorldGenProviderConfig,
        registries: &Registries,
        assets_root: &Path,
    ) -> Result<Self, ProviderLoadError> {
        let prefab_root = assets_root.join("Server").join("Prefabs");
        Self::from_config_with_prefab_root(config, registries, &prefab_root)
    }

    fn from_config_with_prefabs(
        config: &CubicTestWorldGenProviderConfig,
        registries: &Registries,
        prefabs: Vec<Rc<PrefabBuffer>>,
    ) -> Result<Self, ProviderLoadError> {
        let tint_id = resolve_tint(config.tint.as_deref(), Some(DEFAULT_TINT_ARGB))?;

        let environment_id = match config.environment.as_deref() {
            Some(environment) => {
                registries
                    .environments
                    .index_of(environment)
                    .ok_or_else(|| {
                        ProviderLoadError::new(format!("Unknown environment: {environment}"))
                    })?
            }
            None => UNKNOWN_ENVIRONMENT_ID,
        };

        let blocks = RegionBlocks {
            fill: resolve_cubic_block(
                registries,
                config.fill_block_type.as_deref(),
                "FillBlockType",
            )?,
            spawn: resolve_cubic_block(
                registries,
                config.spawn_block_type.as_deref(),
                "SpawnBlockType",
            )?,
            hills: resolve_cubic_block(
                registries,
                config.hills_block_type.as_deref(),
                "HillsBlockType",
            )?,
            default_hills: resolve_cubic_block(
                registries,
                config.default_block_type.as_deref(),
                "DefaultBlockType",
            )?,
            islands_ground: resolve_cubic_block(
                registries,
                config.islands_ground_block_type.as_deref(),
                "IslandsGroundBlockType",
            )?,
            islands: resolve_cubic_block(
                registries,
                config.islands_block_type.as_deref(),
                "IslandsBlockType",
            )?,
            canyon: resolve_cubic_block(
                registries,
                config.canyon_block_type.as_deref(),
                "CanyonBlockType",
            )?,
            caves: resolve_cubic_block(
                registries,
                config.caves_block_type.as_deref(),
                "CavesBlockType",
            )?,
            water_floor: resolve_cubic_block(
                registries,
                config.water_floor_block_type.as_deref(),
                "WaterFloorBlockType",
            )?,
            stairs: resolve_cubic_block(
                registries,
                config.stairs_block_type.as_deref(),
                "StairsBlockType",
            )?,
            tower: resolve_cubic_block(
                registries,
                config.tower_block_type.as_deref(),
                "TowerBlockType",
            )?,
            tower_accent: resolve_cubic_block(
                registries,
                config.tower_accent_block_type.as_deref(),
                "TowerAccentBlockType",
            )?,
        };

        let water_fluid_type = config
            .water_fluid_type
            .as_deref()
            .ok_or_else(|| ProviderLoadError::new("WaterFluidType must be set."))?;
        let water_fluid_id = registries
            .fluids
            .index_of(water_fluid_type)
            .ok_or_else(|| {
                ProviderLoadError::new(format!("Unknown WaterFluidType: {water_fluid_type}"))
            })?;
        let water_fluid_level = registries.fluids.get_max_fluid_level(water_fluid_id);

        if config.prefab_cell_size <= 0 {
            return Err(ProviderLoadError::new(format!(
                "PrefabCellSize must be positive, got {}",
                config.prefab_cell_size
            )));
        }
        if config.max_prefab_extent < 0 {
            return Err(ProviderLoadError::new(format!(
                "MaxPrefabExtent must be non-negative, got {}",
                config.max_prefab_extent
            )));
        }
        if !(0.0..=1.0).contains(&config.prefab_density) {
            return Err(ProviderLoadError::new(format!(
                "PrefabDensity must be in [0, 1], got {}",
                config.prefab_density
            )));
        }

        let spawn_y = config.spawn_y;
        let spawn_suppress_xz = PREFAB_KEEP_OUT_HALF_EXTENT + config.max_prefab_extent;
        let spawn_suppress_y_min = spawn_y - PREFAB_KEEP_OUT_HALF_HEIGHT - config.max_prefab_extent;
        let spawn_suppress_y_max = spawn_y + PREFAB_KEEP_OUT_HALF_HEIGHT + config.max_prefab_extent;

        Ok(Self {
            tint_id,
            environment_id,
            spawn_y,
            blocks,
            water_fluid_id,
            water_fluid_level,
            prefabs,
            prefab_cell_size: config.prefab_cell_size,
            max_prefab_extent: config.max_prefab_extent,
            prefab_density: config.prefab_density,
            spawn_suppress_xz,
            spawn_suppress_y_min,
            spawn_suppress_y_max,
        })
    }

    /// Resolved column tint.
    pub const fn tint(&self) -> i32 {
        self.tint_id
    }

    /// Resolved uniform environment id (`0` when unset).
    pub const fn environment_id(&self) -> i32 {
        self.environment_id
    }

    /// Spawn platform surface Y.
    pub const fn spawn_y(&self) -> i32 {
        self.spawn_y
    }

    /// Water fluid max level used for basin cells.
    pub const fn water_fluid_level(&self) -> i8 {
        self.water_fluid_level
    }

    /// Java `CubicTestWorldGen.getSpawnPoints(seed)` —
    /// `Transform(0.5, spawnY + 1, 0.5)`.
    pub fn spawn_points(&self, _seed: i32) -> Vec<PlayerTransform> {
        vec![spawn_transform(0.5, f64::from(self.spawn_y) + 1.0, 0.5)]
    }

    /// Java `CubicTestWorldGen.getDefaultSpawnProvider(seed)` overrides the
    /// default fallback with a plain `IndividualSpawnProvider` (no height fit).
    pub fn default_spawn_provider(&self, seed: i32) -> SpawnProvider {
        SpawnProvider::Individual(self.spawn_points(seed))
    }

    fn generate_section_inner(&self, seed: i32, cx: i32, cy: i32, cz: i32) -> SectionHolder {
        let mut builder = SectionBuilder::new();
        let base_x = cx << chunk_util::BITS;
        let base_y = cy << chunk_util::BITS;
        let base_z = cz << chunk_util::BITS;

        for lz in 0..SIZE {
            let world_z = base_z + lz;
            for lx in 0..SIZE {
                let world_x = base_x + lx;
                let region = region_at(world_x, world_z);
                let surface = self.surface_y(world_x, world_z, region);
                let tower_wall = region == Region::Tower && tower_wall_at(world_x, world_z);
                let tower_step = if tower_wall {
                    tower_helix_step(world_x, world_z)
                } else {
                    0
                };
                for ly in 0..SIZE {
                    let world_y = base_y + ly;
                    let block_id = self.block_at(
                        world_x, world_y, world_z, region, surface, tower_wall, tower_step,
                    );
                    if block_id != EMPTY_BLOCK_ID {
                        builder.set_block(lx, ly, lz, block_id, ROTATION_NONE_INDEX, NO_FILLER);
                    } else if fluid_at(world_y, region, surface) {
                        builder.set_fluid(lx, ly, lz, self.water_fluid_id, self.water_fluid_level);
                    }
                }
            }
        }

        self.apply_prefabs(
            seed,
            base_x,
            base_y,
            base_z,
            base_x + SIZE,
            base_y + SIZE,
            base_z + SIZE,
            &mut builder,
        );

        let (block, fluid) = builder.build();
        let environment = (self.environment_id != UNKNOWN_ENVIRONMENT_ID)
            .then(|| EnvironmentSection::uniform(self.environment_id));
        make_section_holder(block, fluid, environment)
    }

    fn surface_y(&self, world_x: i32, world_z: i32, region: Region) -> i32 {
        match region {
            Region::Spawn => self.spawn_y,
            Region::Hills | Region::Default | Region::Caves => {
                SEA_LEVEL + hill_noise(world_x, world_z, HILL_AMPLITUDE)
            }
            Region::Canyon => CANYON_BASE + hill_noise(world_x, world_z, CANYON_AMPLITUDE),
            Region::Islands => ISLAND_GROUND_Y,
            Region::Water => WATER_LEVEL - WATER_FLOOR_DROP + hill_noise(world_x, world_z, 4),
            Region::Staircase => {
                STAIR_BASE + STAIR_STEP * world_x.div_euclid(SIZE).rem_euclid(STAIR_PERIOD_CHUNKS)
            }
            Region::Tower => TOWER_BASE,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn block_at(
        &self,
        world_x: i32,
        world_y: i32,
        world_z: i32,
        region: Region,
        surface: i32,
        tower_wall: bool,
        tower_step: i32,
    ) -> i32 {
        if region == Region::Islands
            && world_y >= ISLAND_MIN_Y
            && island_at(world_x, world_y, world_z)
        {
            return self.blocks.islands;
        }
        if tower_wall && world_y > surface {
            return if tower_step
                .wrapping_sub(world_y)
                .rem_euclid(TOWER_SPIRAL_STEPS)
                < TOWER_SPIRAL_BAND
            {
                self.blocks.tower_accent
            } else {
                self.blocks.tower
            };
        }
        if world_y > surface || world_y <= surface - CRUST_DEPTH {
            return EMPTY_BLOCK_ID;
        }
        if region == Region::Spawn && world_y <= surface - SPAWN_CRUST {
            return EMPTY_BLOCK_ID;
        }
        if region == Region::Caves && world_y < surface - 1 && cave_at(world_x, world_y, world_z) {
            return EMPTY_BLOCK_ID;
        }
        if world_y == surface {
            self.surface_block(region)
        } else {
            self.blocks.fill
        }
    }

    const fn surface_block(&self, region: Region) -> i32 {
        match region {
            Region::Spawn => self.blocks.spawn,
            Region::Hills => self.blocks.hills,
            Region::Default => self.blocks.default_hills,
            Region::Islands => self.blocks.islands_ground,
            Region::Canyon => self.blocks.canyon,
            Region::Caves => self.blocks.caves,
            Region::Water => self.blocks.water_floor,
            Region::Staircase => self.blocks.stairs,
            Region::Tower => self.blocks.tower,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_prefabs(
        &self,
        seed: i32,
        min_x: i32,
        min_y: i32,
        min_z: i32,
        max_x: i32,
        max_y: i32,
        max_z: i32,
        builder: &mut SectionBuilder,
    ) {
        if self.prefabs.is_empty() {
            return;
        }

        let cell_min_x = floor_div(min_x - self.max_prefab_extent, self.prefab_cell_size);
        let cell_max_x = floor_div(max_x + self.max_prefab_extent - 1, self.prefab_cell_size);
        let cell_min_y = floor_div(min_y - self.max_prefab_extent, self.prefab_cell_size);
        let cell_max_y = floor_div(max_y + self.max_prefab_extent - 1, self.prefab_cell_size);
        let cell_min_z = floor_div(min_z - self.max_prefab_extent, self.prefab_cell_size);
        let cell_max_z = floor_div(max_z + self.max_prefab_extent - 1, self.prefab_cell_size);

        for cell_x in cell_min_x..=cell_max_x {
            for cell_y in cell_min_y..=cell_max_y {
                for cell_z in cell_min_z..=cell_max_z {
                    self.apply_prefab_cell(
                        seed, cell_x, cell_y, cell_z, min_x, min_y, min_z, max_x, max_y, max_z,
                        builder,
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_prefab_cell(
        &self,
        seed: i32,
        cell_x: i32,
        cell_y: i32,
        cell_z: i32,
        min_x: i32,
        min_y: i32,
        min_z: i32,
        max_x: i32,
        max_y: i32,
        max_z: i32,
        builder: &mut SectionBuilder,
    ) {
        let cell_hash = hash3d(seed, cell_x, cell_y, cell_z);
        let mut rng = FastRandom::new(i64::from(cell_hash));
        if rng.next_float() >= self.prefab_density {
            return;
        }

        let prefab_index = rng.next_int_bound(self.prefabs.len() as i32) as usize;
        let anchor_world_x = cell_x
            .wrapping_mul(self.prefab_cell_size)
            .wrapping_add(rng.next_int_bound(self.prefab_cell_size));
        let anchor_world_y = cell_y
            .wrapping_mul(self.prefab_cell_size)
            .wrapping_add(rng.next_int_bound(self.prefab_cell_size));
        let anchor_world_z = cell_z
            .wrapping_mul(self.prefab_cell_size)
            .wrapping_add(rng.next_int_bound(self.prefab_cell_size));

        if self.is_in_spawn_keep_out(anchor_world_x, anchor_world_y, anchor_world_z) {
            return;
        }

        let prefab = &self.prefabs[prefab_index];
        let access = prefab.new_access();
        // Java's prefab paste path has no chance-bearing blocks; Rust's
        // PrefabBuffer traversal rolls any such chance from a deterministic
        // per-cell seed so independently generated sections still agree.
        let call = PrefabBufferCallState::new(
            FastRandom::new(i64::from(cell_hash).wrapping_add(1)),
            PrefabRotation::Rotation0,
        );
        access.for_each(
            &mut |_, _, _, _| true,
            &mut |visit, _| {
                let world_x = visit.x + anchor_world_x;
                let world_y = visit.y + anchor_world_y;
                let world_z = visit.z + anchor_world_z;
                let max_extent = i64::from(self.max_prefab_extent);
                let in_bounds = world_x >= min_x
                    && world_x < max_x
                    && world_y >= min_y
                    && world_y < max_y
                    && world_z >= min_z
                    && world_z < max_z
                    && i64::from(visit.x).abs() <= max_extent
                    && i64::from(visit.y).abs() <= max_extent
                    && i64::from(visit.z).abs() <= max_extent;
                if visit.block_id != EMPTY_BLOCK_ID && in_bounds {
                    builder.set_block(
                        world_x - min_x,
                        world_y - min_y,
                        world_z - min_z,
                        visit.block_id,
                        visit.rotation,
                        visit.filler,
                    );
                }
                if visit.fluid_level != 0 && in_bounds {
                    builder.set_fluid(
                        world_x - min_x,
                        world_y - min_y,
                        world_z - min_z,
                        visit.fluid_id,
                        visit.fluid_level,
                    );
                }
            },
            None,
            &call,
        );
    }

    fn is_in_spawn_keep_out(&self, world_x: i32, world_y: i32, world_z: i32) -> bool {
        world_x >= -self.spawn_suppress_xz
            && world_x < self.spawn_suppress_xz
            && world_z >= -self.spawn_suppress_xz
            && world_z < self.spawn_suppress_xz
            && world_y >= self.spawn_suppress_y_min
            && world_y < self.spawn_suppress_y_max
    }
}

impl CubicWorldGen for CubicTestWorldGenProvider {
    fn generate_column(&self, _seed: i32, _index: i64, _x: i32, _z: i32) -> WorkItem<ColumnHolder> {
        WorkItem::completed(ColumnHolder::uniform_tint(self.tint_id))
    }

    fn generate_section(
        &self,
        seed: i32,
        x: i32,
        y: i32,
        z: i32,
        _context: &GenerationContext<'_>,
    ) -> WorkItem<SectionHolder> {
        WorkItem::completed(self.generate_section_inner(seed, x, y, z))
    }

    fn predict_surface_tops(&self, _seed: i32, chunk_x: i32, chunk_z: i32) -> Vec<i32> {
        let mut tops = vec![NO_HEIGHT; COLUMN_COUNT];
        let base_x = chunk_x << chunk_util::BITS;
        let base_z = chunk_z << chunk_util::BITS;
        for local_z in 0..SIZE {
            let world_z = base_z + local_z;
            for local_x in 0..SIZE {
                let world_x = base_x + local_x;
                let region = region_at(world_x, world_z);
                let top = if region == Region::Staircase {
                    NO_HEIGHT
                } else if region == Region::Islands {
                    let orb_top = island_top(world_x, world_z);
                    if orb_top != NO_HEIGHT {
                        orb_top
                    } else {
                        ISLAND_GROUND_Y
                    }
                } else if region == Region::Tower {
                    if tower_wall_at(world_x, world_z) {
                        NO_HEIGHT
                    } else {
                        self.surface_y(world_x, world_z, region)
                    }
                } else {
                    self.surface_y(world_x, world_z, region)
                };
                tops[chunk_util::index_column(local_x, local_z) as usize] = top;
            }
        }
        tops
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RegionBlocks {
    fill: i32,
    spawn: i32,
    hills: i32,
    default_hills: i32,
    islands_ground: i32,
    islands: i32,
    canyon: i32,
    caves: i32,
    water_floor: i32,
    stairs: i32,
    tower: i32,
    tower_accent: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Region {
    Spawn,
    Hills,
    Default,
    Islands,
    Canyon,
    Caves,
    Water,
    Staircase,
    Tower,
}

const REGION_SIZE: i32 = 512;
const PREFAB_KEEP_OUT_HALF_EXTENT: i32 = 48;
const PREFAB_KEEP_OUT_HALF_HEIGHT: i32 = 16;

const CRUST_DEPTH: i32 = 24;
const SPAWN_CRUST: i32 = 4;
const SEA_LEVEL: i32 = 128;
const HILL_AMPLITUDE: i32 = 48;
const CANYON_BASE: i32 = -1024;
const CANYON_AMPLITUDE: i32 = 64;
const ISLAND_GROUND_Y: i32 = 64;
const ISLAND_CELL: i32 = 128;
const ISLAND_RADIUS: i32 = 20;
const ISLAND_MIN_Y: i32 = 512;
const ISLAND_Y_SPAN: i32 = 1024;
const WATER_LEVEL: i32 = 128;
const WATER_FLOOR_DROP: i32 = 12;
const STAIR_BASE: i32 = 96;
const STAIR_STEP: i32 = 24;
const STAIR_PERIOD_CHUNKS: i32 = 16;
const TOWER_BASE: i32 = SEA_LEVEL;
const TOWER_HALF: i32 = 16;
const TOWER_WALL: i32 = 2;
const TOWER_SPIRAL_STEPS: i32 = SIZE;
const TOWER_SPIRAL_BAND: i32 = 4;

fn resolve_cubic_block(
    registries: &Registries,
    key: Option<&str>,
    field_name: &str,
) -> Result<i32, ProviderLoadError> {
    let key = key.ok_or_else(|| ProviderLoadError::new(format!("{field_name} must be set.")))?;
    registries
        .blocks
        .index_of(key)
        .ok_or_else(|| ProviderLoadError::new(format!("Unknown {field_name}: {key}")))
}

fn load_prefabs(
    prefab_paths: &[String],
    registries: &Registries,
    prefab_root: &Path,
) -> Result<Vec<Rc<PrefabBuffer>>, ProviderLoadError> {
    if prefab_paths.is_empty() {
        return Ok(Vec::new());
    }
    let store = PrefabStore::new(prefab_root.to_path_buf(), Rc::new(registries.clone()));
    let mut prefabs = Vec::with_capacity(prefab_paths.len());
    for key in prefab_paths {
        if !prefab_key_is_safe(key) {
            return Err(ProviderLoadError::new(format!(
                "Failed to load prefab {key}"
            )));
        }
        let paths = store.resolve(key);
        let Some(path) = paths.first() else {
            return Err(ProviderLoadError::new(format!(
                "Failed to load prefab {key}"
            )));
        };
        if !json_prefab_exists(path) {
            return Err(ProviderLoadError::new(format!(
                "Failed to load prefab {key}"
            )));
        }
        prefabs.push(store.load(path));
    }
    Ok(prefabs)
}

fn prefab_key_is_safe(key: &str) -> bool {
    !key.is_empty()
        && !key.starts_with('/')
        && !key.contains('\\')
        && !key
            .split(['.', '/'])
            .any(|segment| segment.is_empty() || segment == "..")
}

fn json_prefab_exists(path: &Path) -> bool {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let stripped = strip_prefab_suffix(&file_name);
    let json_path = path
        .parent()
        .map(|parent| parent.join(format!("{stripped}{JSON_FILE_SUFFIX}")))
        .unwrap_or_else(|| PathBuf::from(format!("{stripped}{JSON_FILE_SUFFIX}")));
    json_path.is_file()
}

fn floor_div(value: i32, divisor: i32) -> i32 {
    value.div_euclid(divisor)
}

fn region_at(world_x: i32, world_z: i32) -> Region {
    let rx = floor_div(world_x + REGION_SIZE / 2, REGION_SIZE);
    let rz = floor_div(world_z + REGION_SIZE / 2, REGION_SIZE);
    match (rx, rz) {
        (0, 0) => Region::Spawn,
        (1, 0) => Region::Hills,
        (0, 1) => Region::Islands,
        (-1, 0) => Region::Canyon,
        (0, -1) => Region::Caves,
        (1, 1) => Region::Water,
        (-1, -1) => Region::Staircase,
        (-1, 1) => Region::Tower,
        _ => Region::Default,
    }
}

fn hill_noise(x: i32, z: i32, amplitude: i32) -> i32 {
    let n = 0.6 * (f64::from(x) * 0.045).sin() * (f64::from(z) * 0.045).cos()
        + 0.4 * (f64::from(x + z) * 0.02).sin();
    java_round_to_i32(f64::from(amplitude) * n)
}

fn java_round_to_i32(value: f64) -> i32 {
    (value + 0.5).floor() as i32
}

fn tower_wall_at(world_x: i32, world_z: i32) -> bool {
    let centre_x = floor_div(world_x + REGION_SIZE / 2, REGION_SIZE) * REGION_SIZE;
    let centre_z = floor_div(world_z + REGION_SIZE / 2, REGION_SIZE) * REGION_SIZE;
    let dx = (world_x - centre_x).abs();
    let dz = (world_z - centre_z).abs();
    if dx >= TOWER_HALF || dz >= TOWER_HALF {
        return false;
    }
    TOWER_HALF - dx <= TOWER_WALL || TOWER_HALF - dz <= TOWER_WALL
}

fn tower_helix_step(world_x: i32, world_z: i32) -> i32 {
    let centre_x = floor_div(world_x + REGION_SIZE / 2, REGION_SIZE) * REGION_SIZE;
    let centre_z = floor_div(world_z + REGION_SIZE / 2, REGION_SIZE) * REGION_SIZE;
    let angle = f64::from(world_z - centre_z).atan2(f64::from(world_x - centre_x));
    let step =
        java_round_to_i32(angle / (2.0 * std::f64::consts::PI) * f64::from(TOWER_SPIRAL_STEPS));
    step.rem_euclid(TOWER_SPIRAL_STEPS)
}

fn fluid_at(world_y: i32, region: Region, surface: i32) -> bool {
    region == Region::Water && world_y > surface && world_y <= WATER_LEVEL
}

fn island_horizontal_sq(world_x: i32, world_z: i32) -> i32 {
    let dx = world_x - (world_x.div_euclid(ISLAND_CELL) * ISLAND_CELL + ISLAND_CELL / 2);
    let dz = world_z - (world_z.div_euclid(ISLAND_CELL) * ISLAND_CELL + ISLAND_CELL / 2);
    dx.wrapping_mul(dx).wrapping_add(dz.wrapping_mul(dz))
}

fn island_centre_y(world_x: i32, world_z: i32) -> i32 {
    let cell_x = world_x.div_euclid(ISLAND_CELL);
    let cell_z = world_z.div_euclid(ISLAND_CELL);
    ISLAND_MIN_Y + hash3d(0, cell_x, 0, cell_z).rem_euclid(ISLAND_Y_SPAN)
}

fn island_at(world_x: i32, world_y: i32, world_z: i32) -> bool {
    let horizontal = island_horizontal_sq(world_x, world_z);
    if horizontal > ISLAND_RADIUS * ISLAND_RADIUS {
        return false;
    }
    let dy = world_y.wrapping_sub(island_centre_y(world_x, world_z));
    horizontal.wrapping_add(2i32.wrapping_mul(dy).wrapping_mul(dy)) <= ISLAND_RADIUS * ISLAND_RADIUS
}

fn island_top(world_x: i32, world_z: i32) -> i32 {
    let horizontal = island_horizontal_sq(world_x, world_z);
    if horizontal > ISLAND_RADIUS * ISLAND_RADIUS {
        return NO_HEIGHT;
    }
    let dy = (f64::from(ISLAND_RADIUS * ISLAND_RADIUS - horizontal) / 2.0).sqrt() as i32;
    island_centre_y(world_x, world_z) + dy
}

fn cave_at(world_x: i32, world_y: i32, world_z: i32) -> bool {
    let c = (f64::from(world_x) * 0.12).sin()
        + (f64::from(world_y) * 0.12).sin()
        + (f64::from(world_z) * 0.12).sin();
    c > 1.3
}

struct SectionBuilder {
    blocks: Vec<i32>,
    fillers: Vec<i32>,
    rotations: Vec<i32>,
    filler_first_use: Vec<i32>,
    rotation_first_use: Vec<i32>,
    fluid: Option<FluidSection>,
}

impl SectionBuilder {
    fn new() -> Self {
        let count = chunk_util::SIZE_BLOCKS as usize;
        Self {
            blocks: vec![EMPTY_BLOCK_ID; count],
            fillers: vec![NO_FILLER; count],
            rotations: vec![ROTATION_NONE_INDEX; count],
            filler_first_use: Vec::new(),
            rotation_first_use: Vec::new(),
            fluid: None,
        }
    }

    fn set_block(&mut self, x: i32, y: i32, z: i32, block_id: i32, rotation: i32, filler: i32) {
        let index = chunk_util::index_block(x, y, z) as usize;
        self.blocks[index] = block_id;
        self.fillers[index] = filler;
        self.rotations[index] = rotation;
        if filler != NO_FILLER && !self.filler_first_use.contains(&filler) {
            self.filler_first_use.push(filler);
        }
        if rotation != ROTATION_NONE_INDEX && !self.rotation_first_use.contains(&rotation) {
            self.rotation_first_use.push(rotation);
        }
    }

    fn set_fluid(&mut self, x: i32, y: i32, z: i32, fluid_id: i32, level: i8) {
        let fluid = self.fluid.get_or_insert_with(FluidSection::new);
        fluid
            .set_fluid_at(x, y, z, fluid_id, level)
            .expect("section-local fluid write is in range");
    }

    fn build(self) -> (BlockSection, Option<FluidSection>) {
        let block_palette = Palette::from_generated_ids(&self.blocks)
            .expect("a section's block palette always fits");
        let filler_palette = Palette::from_ids_with_order(&self.fillers, &self.filler_first_use)
            .expect("a section's filler palette always fits");
        let rotation_palette =
            Palette::from_ids_with_order(&self.rotations, &self.rotation_first_use)
                .expect("a section's rotation palette always fits");
        (
            BlockSection::from_palettes(block_palette, filler_palette, rotation_palette),
            self.fluid,
        )
    }
}

fn make_section_holder(
    block: BlockSection,
    fluid: Option<FluidSection>,
    environment: Option<EnvironmentSection>,
) -> SectionHolder {
    let mut mask = SECTION_COMPONENT_BLOCK;
    let fluid = match fluid {
        Some(fluid) => {
            mask |= SECTION_COMPONENT_FLUID;
            fluid
        }
        None => FluidSection::new(),
    };
    let environment = match environment {
        Some(environment) => {
            mask |= SECTION_COMPONENT_ENVIRONMENT;
            environment
        }
        None => EnvironmentSection::new(),
    };
    SectionHolder::from_components(block, fluid, environment)
        .with_component_mask(mask)
        .generated()
}

/// Generate a runtime column for an explicit list of section Ys from a
/// [`CubicWorldGen`] provider.
///
/// This is the legacy-shaped helper: it applies the tint-only column holder,
/// then asks the generator for each requested section with a
/// [`GenerationContext`] over the column being built and installs returned
/// section holders. Absent sections (`WorkItem::none`) are skipped; a
/// cancelled item aborts the build and returns `None`.
pub fn generate_column_with_sections<G, I>(
    generator: &G,
    seed: i32,
    chunk_x: i32,
    chunk_z: i32,
    section_ys: I,
) -> Option<ChunkColumn>
where
    G: CubicWorldGen + ?Sized,
    I: IntoIterator<Item = i32>,
{
    let index = chunk_util::index_chunk(chunk_x, chunk_z);
    let column_item = generator.generate_column(seed, index, chunk_x, chunk_z);
    if column_item.is_cancelled() {
        return None;
    }
    let column_holder = column_item.into_result()?;
    let mut column = column_holder.into_column(chunk_x, chunk_z);

    for section_y in section_ys {
        let item = {
            let context = GenerationContext::new(&column);
            generator.generate_section(seed, chunk_x, section_y, chunk_z, &context)
        };
        if item.is_cancelled() {
            return None;
        }
        if let Some(holder) = item.into_result() {
            holder.install_into(&mut column, section_y);
        }
    }
    Some(column)
}

/// Generate a legacy-range (sections `0..10`) runtime column from a provider.
pub fn generate_legacy_column<G: CubicWorldGen + ?Sized>(
    generator: &G,
    seed: i32,
    chunk_x: i32,
    chunk_z: i32,
) -> Option<ChunkColumn> {
    generate_column_with_sections(generator, seed, chunk_x, chunk_z, 0..10)
}

/// Generate an inclusive arbitrary section-Y range for a cubic runtime column.
pub fn generate_cubic_column<G: CubicWorldGen + ?Sized>(
    generator: &G,
    seed: i32,
    chunk_x: i32,
    chunk_z: i32,
    min_section_y: i32,
    max_section_y: i32,
) -> Option<ChunkColumn> {
    generate_column_with_sections(
        generator,
        seed,
        chunk_x,
        chunk_z,
        min_section_y..=max_section_y,
    )
}

/// Convenience methods for legacy-shaped column generation.
pub trait CubicWorldGenExt: CubicWorldGen {
    /// Generate sections `0..10` into one runtime column.
    fn generate_legacy_column(&self, seed: i32, chunk_x: i32, chunk_z: i32) -> Option<ChunkColumn> {
        generate_legacy_column(self, seed, chunk_x, chunk_z)
    }

    /// Generate explicit section Ys into one runtime column.
    fn generate_column_with_sections<I>(
        &self,
        seed: i32,
        chunk_x: i32,
        chunk_z: i32,
        section_ys: I,
    ) -> Option<ChunkColumn>
    where
        I: IntoIterator<Item = i32>,
    {
        generate_column_with_sections(self, seed, chunk_x, chunk_z, section_ys)
    }

    /// Generate an inclusive arbitrary section-Y range into one runtime column.
    fn generate_cubic_column(
        &self,
        seed: i32,
        chunk_x: i32,
        chunk_z: i32,
        min_section_y: i32,
        max_section_y: i32,
    ) -> Option<ChunkColumn> {
        generate_cubic_column(self, seed, chunk_x, chunk_z, min_section_y, max_section_y)
    }
}

impl<T: CubicWorldGen + ?Sized> CubicWorldGenExt for T {}
