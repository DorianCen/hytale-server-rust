//! Build-299 `IWorldGenProvider` selection and legacy-provider compatibility.
//!
//! Java registers the `HytaleAssets` provider as the default codec and keeps
//! the retired `Hytale` ID as a compatibility codec that maps `Name` to the
//! `HytaleAssets` `Config` world key and ignores `Version`/`Path`. This module
//! parses that provider identity from a `WorldConfig.WorldGen` object and
//! validates the simple provider configs (`Flat`, `Void`, `Dummy`,
//! `CubicTest`) so the CLI/server can select providers deterministically.
//!
//! The old folder-layout loader remains available only through the explicit
//! legacy/test fixture path (`HytaleWorldGenProvider` and
//! `ChunkGeneratorJsonLoader`); `Type: "Hytale"` in a world config is the new
//! Java compatibility provider and maps to a `WorldGenWorldAsset` key.

use serde_json::Value;
use worldgen_model::registry::Registries;

use crate::world_gen_provider::{Semver, WorldGenLoadError};

/// Java `HytaleAssetsWorldGenProvider.ID`.
pub const HYTALE_ASSETS_ID: &str = "HytaleAssets";
/// Java `HytaleAssetsWorldGenProvider.DEFAULT_CONFIG`.
pub const HYTALE_ASSETS_DEFAULT_CONFIG: &str = "Default";
/// Java legacy provider ID.
pub const HYTALE_LEGACY_ID: &str = "Hytale";
/// Java `FlatWorldGenProvider.ID`.
pub const FLAT_ID: &str = "Flat";
/// Java `VoidWorldGenProvider.ID`.
pub const VOID_ID: &str = "Void";
/// Java `DummyWorldGenProvider.ID`.
pub const DUMMY_ID: &str = "Dummy";
/// Java `CubicTestWorldGenProvider.ID`.
pub const CUBIC_TEST_ID: &str = "CubicTest";

/// `CubicTestWorldGenProvider.DEFAULT_TINT` (`Color(91, 158, 40)`).
pub const CUBIC_TEST_DEFAULT_TINT: (u8, u8, u8) = (91, 158, 40);
/// `FlatWorldGenProvider.DEFAULT_TINT` (`Color(91, 158, 40)`).
pub const FLAT_DEFAULT_TINT: (u8, u8, u8) = (91, 158, 40);
/// Java `CubicTestWorldGenProvider.DEFAULT_SPAWN_Y`.
pub const CUBIC_TEST_DEFAULT_SPAWN_Y: i32 = 160;
/// Java `CubicTestWorldGenProvider.DEFAULT_PREFAB_CELL_SIZE`.
pub const CUBIC_TEST_DEFAULT_PREFAB_CELL_SIZE: i32 = 64;
/// Java `CubicTestWorldGenProvider.DEFAULT_MAX_PREFAB_EXTENT`.
pub const CUBIC_TEST_DEFAULT_MAX_PREFAB_EXTENT: i32 = 32;
/// Java `CubicTestWorldGenProvider.DEFAULT_PREFAB_DENSITY`.
pub const CUBIC_TEST_DEFAULT_PREFAB_DENSITY: f32 = 0.4;

/// The canonical `HytaleAssets` provider config (`Config` world key).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HytaleAssetsWorldGenProviderConfig {
    /// `WorldGenWorldAsset` key (default `"Default"`).
    pub config: String,
}

impl Default for HytaleAssetsWorldGenProviderConfig {
    fn default() -> Self {
        Self {
            config: HYTALE_ASSETS_DEFAULT_CONFIG.to_string(),
        }
    }
}

/// The legacy `Hytale` provider mapping (`Name` becomes the world key; the
/// retired `Version`/`Path` fields are ignored).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HytaleLegacyWorldGenProviderConfig {
    /// Mapped `WorldGenWorldAsset` key (the legacy `Name`, default
    /// `"Default"`).
    pub config: String,
    /// Retired `Version` value, preserved for diagnostics only.
    pub ignored_version: Option<Semver>,
    /// Retired `Path` value, preserved for diagnostics only.
    pub ignored_path: Option<String>,
}

/// One layer in `FlatWorldGenProvider`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatLayerConfig {
    /// Inclusive lower bound (Java default `Integer.MIN_VALUE`).
    pub from: i32,
    /// Exclusive upper bound (Java default `Integer.MAX_VALUE`).
    pub to: i32,
    /// Block type key, when set.
    pub block_type: Option<String>,
    /// Environment key, when set.
    pub environment: Option<String>,
}

/// `FlatWorldGenProvider` config.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatWorldGenProviderConfig {
    /// Tint colour string, when set.
    pub tint: Option<String>,
    /// Layers (defaults to the Java single `0..1` Soil_Grass layer).
    pub layers: Vec<FlatLayerConfig>,
}

impl Default for FlatWorldGenProviderConfig {
    fn default() -> Self {
        Self {
            tint: None,
            layers: vec![FlatLayerConfig {
                from: 0,
                to: 1,
                block_type: Some("Soil_Grass".to_string()),
                environment: None,
            }],
        }
    }
}

/// `VoidWorldGenProvider` config.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VoidWorldGenProviderConfig {
    /// Tint colour string, when set.
    pub tint: Option<String>,
    /// Environment key, when set (Java defaults to `"Default"` when building).
    pub environment: Option<String>,
}

/// `CubicTestWorldGenProvider` config.
#[derive(Debug, Clone, PartialEq)]
pub struct CubicTestWorldGenProviderConfig {
    /// Tint colour string (Java default `(91, 158, 40)`).
    pub tint: Option<String>,
    /// Environment key.
    pub environment: Option<String>,
    /// Spawn platform Y (default 160).
    pub spawn_y: i32,
    /// Neutral fill block.
    pub fill_block_type: Option<String>,
    /// Spawn platform surface block.
    pub spawn_block_type: Option<String>,
    /// Rolling-hills surface block.
    pub hills_block_type: Option<String>,
    /// Default surface block.
    pub default_block_type: Option<String>,
    /// Islands low-ground surface block.
    pub islands_ground_block_type: Option<String>,
    /// Floating-island block.
    pub islands_block_type: Option<String>,
    /// Canyon surface block.
    pub canyon_block_type: Option<String>,
    /// Caves surface block.
    pub caves_block_type: Option<String>,
    /// Water basin floor block.
    pub water_floor_block_type: Option<String>,
    /// Staircase surface block.
    pub stairs_block_type: Option<String>,
    /// Tower wall block.
    pub tower_block_type: Option<String>,
    /// Tower accent block.
    pub tower_accent_block_type: Option<String>,
    /// Water fluid key.
    pub water_fluid_type: Option<String>,
    /// Prefab asset-relative paths.
    pub prefab_paths: Vec<String>,
    /// Prefab cell edge length (default 64).
    pub prefab_cell_size: i32,
    /// Maximum prefab half-extent (default 32).
    pub max_prefab_extent: i32,
    /// Prefab density in `[0, 1]` (default 0.4).
    pub prefab_density: f32,
}

impl Default for CubicTestWorldGenProviderConfig {
    fn default() -> Self {
        Self {
            tint: None,
            environment: None,
            spawn_y: CUBIC_TEST_DEFAULT_SPAWN_Y,
            fill_block_type: None,
            spawn_block_type: None,
            hills_block_type: None,
            default_block_type: None,
            islands_ground_block_type: None,
            islands_block_type: None,
            canyon_block_type: None,
            caves_block_type: None,
            water_floor_block_type: None,
            stairs_block_type: None,
            tower_block_type: None,
            tower_accent_block_type: None,
            water_fluid_type: None,
            prefab_paths: Vec::new(),
            prefab_cell_size: CUBIC_TEST_DEFAULT_PREFAB_CELL_SIZE,
            max_prefab_extent: CUBIC_TEST_DEFAULT_MAX_PREFAB_EXTENT,
            prefab_density: CUBIC_TEST_DEFAULT_PREFAB_DENSITY,
        }
    }
}

/// A decoded `WorldConfig.WorldGen` provider selection.
#[derive(Debug, Clone, PartialEq)]
pub enum WorldGenProviderConfig {
    /// Canonical build-299 `HytaleAssets` provider.
    HytaleAssets(HytaleAssetsWorldGenProviderConfig),
    /// Legacy `Hytale` provider alias (maps `Name` to a world asset key).
    HytaleLegacy(HytaleLegacyWorldGenProviderConfig),
    /// Synthetic flat provider.
    Flat(FlatWorldGenProviderConfig),
    /// Synthetic void provider.
    Void(VoidWorldGenProviderConfig),
    /// Synthetic dummy provider.
    Dummy,
    /// Synthetic cubic test provider.
    CubicTest(Box<CubicTestWorldGenProviderConfig>),
}

impl Default for WorldGenProviderConfig {
    fn default() -> Self {
        Self::HytaleAssets(HytaleAssetsWorldGenProviderConfig::default())
    }
}

impl WorldGenProviderConfig {
    /// The provider `Type` string.
    pub fn type_id(&self) -> &'static str {
        match self {
            Self::HytaleAssets(_) => HYTALE_ASSETS_ID,
            Self::HytaleLegacy(_) => HYTALE_LEGACY_ID,
            Self::Flat(_) => FLAT_ID,
            Self::Void(_) => VOID_ID,
            Self::Dummy => DUMMY_ID,
            Self::CubicTest(_) => CUBIC_TEST_ID,
        }
    }

    /// The `WorldGenWorldAsset` key selected by `HytaleAssets`/legacy `Hytale`
    /// providers, if any.
    pub fn world_asset_key(&self) -> Option<&str> {
        match self {
            Self::HytaleAssets(provider) => Some(&provider.config),
            Self::HytaleLegacy(provider) => Some(&provider.config),
            _ => None,
        }
    }

    /// Parses a `WorldConfig.WorldGen` object.
    ///
    /// An omitted `Type` selects the Java default `HytaleAssets` provider.
    pub fn from_world_gen(value: &Value) -> Result<Self, WorldGenLoadError> {
        let Some(object) = value.as_object() else {
            return Err(WorldGenLoadError::new(
                "WorldGen provider config must be a JSON object",
            ));
        };
        let type_id = match object.get("Type") {
            None | Some(Value::Null) => HYTALE_ASSETS_ID,
            Some(Value::String(text)) => text.as_str(),
            Some(_) => {
                return Err(WorldGenLoadError::new(
                    "WorldGen provider Type must be a string",
                ))
            }
        };
        match type_id {
            HYTALE_ASSETS_ID => {
                let canonical = object
                    .get("Path")
                    .map(|_| "Path")
                    .or_else(|| object.get("Name").map(|_| "Name"));
                if let Some(key) = canonical {
                    return Err(WorldGenLoadError::new(format!(
                        "HytaleAssets provider key '{key}' is no longer supported. Use Config to select a WorldGenWorld asset."
                    )));
                }
                let config = match object.get("Config") {
                    None => HYTALE_ASSETS_DEFAULT_CONFIG.to_string(),
                    Some(Value::String(text)) if !text.trim().is_empty() => text.clone(),
                    Some(Value::String(_)) | Some(Value::Null) => {
                        return Err(WorldGenLoadError::new(
                            "HytaleAssets Config must not be null or blank.",
                        ))
                    }
                    Some(_) => {
                        return Err(WorldGenLoadError::new(
                            "HytaleAssets Config must be a string",
                        ))
                    }
                };
                Ok(Self::HytaleAssets(HytaleAssetsWorldGenProviderConfig {
                    config,
                }))
            }
            HYTALE_LEGACY_ID => {
                let name = match object.get("Name") {
                    None | Some(Value::Null) => HYTALE_ASSETS_DEFAULT_CONFIG.to_string(),
                    Some(Value::String(text)) if !text.is_empty() => text.clone(),
                    Some(Value::String(_)) => {
                        return Err(WorldGenLoadError::new(
                            "The legacy Hytale provider Name must not be blank",
                        ))
                    }
                    Some(_) => {
                        return Err(WorldGenLoadError::new("The Name field must be a string"))
                    }
                };
                // Retired fields are ignored, including malformed versions;
                // they only survive for diagnostics.
                let ignored_version = match object.get("Version") {
                    Some(Value::String(text)) => Semver::parse(text).ok(),
                    _ => None,
                };
                let ignored_path = object
                    .get("Path")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                Ok(Self::HytaleLegacy(HytaleLegacyWorldGenProviderConfig {
                    config: name,
                    ignored_version,
                    ignored_path,
                }))
            }
            FLAT_ID => Ok(Self::Flat(parse_flat(object)?)),
            VOID_ID => Ok(Self::Void(parse_void(object)?)),
            DUMMY_ID => Ok(Self::Dummy),
            CUBIC_TEST_ID => Ok(Self::CubicTest(Box::new(parse_cubic_test(object)?))),
            other => Err(WorldGenLoadError::new(format!(
                "Unknown world generator provider type '{other}'"
            ))),
        }
    }

    /// Validates the provider config values and, when supplied, asset names
    /// against the live registries.
    pub fn validate(&self, registries: Option<&Registries>) -> Result<(), WorldGenLoadError> {
        match self {
            Self::HytaleAssets(provider) => {
                if provider.config.trim().is_empty() {
                    return Err(WorldGenLoadError::new(
                        "HytaleAssets Config must not be null or blank.",
                    ));
                }
            }
            Self::HytaleLegacy(provider) => {
                if provider.config.trim().is_empty() {
                    return Err(WorldGenLoadError::new(
                        "HytaleAssets Config must not be null or blank.",
                    ));
                }
            }
            Self::Flat(flat) => validate_flat(flat, registries)?,
            Self::Void(void) => {
                let environment = void.environment.as_deref().unwrap_or("Default");
                if let Some(registries) = registries {
                    if registries.environments.index_of(environment).is_none() {
                        return Err(WorldGenLoadError::new(format!(
                            "Unknown key! {environment}"
                        )));
                    }
                }
            }
            Self::Dummy => {}
            Self::CubicTest(cubic) => validate_cubic_test(cubic, registries)?,
        }
        Ok(())
    }
}

fn parse_color_field(
    object: &serde_json::Map<String, Value>,
    field: &'static str,
) -> Result<Option<String>, WorldGenLoadError> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(WorldGenLoadError::new(format!(
            "WorldGen provider {field} must be a colour string"
        ))),
    }
}

fn parse_string_field(
    object: &serde_json::Map<String, Value>,
    field: &'static str,
) -> Result<Option<String>, WorldGenLoadError> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(WorldGenLoadError::new(format!(
            "WorldGen provider {field} must be a string"
        ))),
    }
}

fn parse_flat(
    object: &serde_json::Map<String, Value>,
) -> Result<FlatWorldGenProviderConfig, WorldGenLoadError> {
    let tint = parse_color_field(object, "Tint")?;
    let layers = match object.get("Layers") {
        None | Some(Value::Null) => FlatWorldGenProviderConfig::default().layers,
        Some(Value::Array(values)) => {
            let mut layers = Vec::with_capacity(values.len());
            for value in values {
                let Some(layer) = value.as_object() else {
                    return Err(WorldGenLoadError::new(
                        "Flat provider Layers entries must be objects",
                    ));
                };
                let from = match layer.get("From") {
                    None | Some(Value::Null) => i32::MIN,
                    Some(value) => value
                        .as_i64()
                        .and_then(|number| i32::try_from(number).ok())
                        .ok_or_else(|| {
                            WorldGenLoadError::new("Flat provider Layer.From must be an integer")
                        })?,
                };
                let to = match layer.get("To") {
                    None | Some(Value::Null) => i32::MAX,
                    Some(value) => value
                        .as_i64()
                        .and_then(|number| i32::try_from(number).ok())
                        .ok_or_else(|| {
                            WorldGenLoadError::new("Flat provider Layer.To must be an integer")
                        })?,
                };
                let block_type = parse_string_field(layer, "BlockType")?;
                let environment = parse_string_field(layer, "Environment")?;
                layers.push(FlatLayerConfig {
                    from,
                    to,
                    block_type,
                    environment,
                });
            }
            layers
        }
        Some(_) => {
            return Err(WorldGenLoadError::new(
                "Flat provider Layers must be an array",
            ))
        }
    };
    Ok(FlatWorldGenProviderConfig { tint, layers })
}

fn parse_void(
    object: &serde_json::Map<String, Value>,
) -> Result<VoidWorldGenProviderConfig, WorldGenLoadError> {
    Ok(VoidWorldGenProviderConfig {
        tint: parse_color_field(object, "Tint")?,
        environment: parse_string_field(object, "Environment")?,
    })
}

fn parse_cubic_test(
    object: &serde_json::Map<String, Value>,
) -> Result<CubicTestWorldGenProviderConfig, WorldGenLoadError> {
    let int_field = |field: &str, default: i32| -> Result<i32, WorldGenLoadError> {
        match object.get(field) {
            None | Some(Value::Null) => Ok(default),
            Some(value) => value
                .as_i64()
                .and_then(|number| i32::try_from(number).ok())
                .ok_or_else(|| {
                    WorldGenLoadError::new(format!("CubicTest provider {field} must be an integer"))
                }),
        }
    };
    let float_field = |field: &str, default: f32| -> Result<f32, WorldGenLoadError> {
        match object.get(field) {
            None | Some(Value::Null) => Ok(default),
            Some(value) => value.as_f64().map(|number| number as f32).ok_or_else(|| {
                WorldGenLoadError::new(format!("CubicTest provider {field} must be a number"))
            }),
        }
    };
    let prefab_paths = match object.get("PrefabPaths") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| {
                value.as_str().map(ToOwned::to_owned).ok_or_else(|| {
                    WorldGenLoadError::new("CubicTest provider PrefabPaths must contain strings")
                })
            })
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => {
            return Err(WorldGenLoadError::new(
                "CubicTest provider PrefabPaths must be an array",
            ))
        }
    };
    Ok(CubicTestWorldGenProviderConfig {
        tint: parse_color_field(object, "Tint")?,
        environment: parse_string_field(object, "Environment")?,
        spawn_y: int_field("SpawnY", CUBIC_TEST_DEFAULT_SPAWN_Y)?,
        fill_block_type: parse_string_field(object, "FillBlockType")?,
        spawn_block_type: parse_string_field(object, "SpawnBlockType")?,
        hills_block_type: parse_string_field(object, "HillsBlockType")?,
        default_block_type: parse_string_field(object, "DefaultBlockType")?,
        islands_ground_block_type: parse_string_field(object, "IslandsGroundBlockType")?,
        islands_block_type: parse_string_field(object, "IslandsBlockType")?,
        canyon_block_type: parse_string_field(object, "CanyonBlockType")?,
        caves_block_type: parse_string_field(object, "CavesBlockType")?,
        water_floor_block_type: parse_string_field(object, "WaterFloorBlockType")?,
        stairs_block_type: parse_string_field(object, "StairsBlockType")?,
        tower_block_type: parse_string_field(object, "TowerBlockType")?,
        tower_accent_block_type: parse_string_field(object, "TowerAccentBlockType")?,
        water_fluid_type: parse_string_field(object, "WaterFluidType")?,
        prefab_paths,
        prefab_cell_size: int_field("PrefabCellSize", CUBIC_TEST_DEFAULT_PREFAB_CELL_SIZE)?,
        max_prefab_extent: int_field("MaxPrefabExtent", CUBIC_TEST_DEFAULT_MAX_PREFAB_EXTENT)?,
        prefab_density: float_field("PrefabDensity", CUBIC_TEST_DEFAULT_PREFAB_DENSITY)?,
    })
}

fn validate_flat(
    flat: &FlatWorldGenProviderConfig,
    registries: Option<&Registries>,
) -> Result<(), WorldGenLoadError> {
    for layer in &flat.layers {
        if layer.from >= layer.to {
            return Err(WorldGenLoadError::new(format!(
                "Failed to load 'Flat' WorldGen config, 'To' must be greater than 'From': from={} to={}",
                layer.from, layer.to
            )));
        }
        if let Some(registries) = registries {
            if let Some(block) = &layer.block_type {
                if registries.blocks.index_of(block).is_none() {
                    return Err(WorldGenLoadError::new(format!("Unknown key! {block}")));
                }
            }
            if let Some(environment) = &layer.environment {
                if registries.environments.index_of(environment).is_none() {
                    return Err(WorldGenLoadError::new(format!(
                        "Unknown key! {environment}"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn validate_cubic_test(
    cubic: &CubicTestWorldGenProviderConfig,
    registries: Option<&Registries>,
) -> Result<(), WorldGenLoadError> {
    let required_blocks = [
        ("FillBlockType", &cubic.fill_block_type),
        ("SpawnBlockType", &cubic.spawn_block_type),
        ("HillsBlockType", &cubic.hills_block_type),
        ("DefaultBlockType", &cubic.default_block_type),
        ("IslandsGroundBlockType", &cubic.islands_ground_block_type),
        ("IslandsBlockType", &cubic.islands_block_type),
        ("CanyonBlockType", &cubic.canyon_block_type),
        ("CavesBlockType", &cubic.caves_block_type),
        ("WaterFloorBlockType", &cubic.water_floor_block_type),
        ("StairsBlockType", &cubic.stairs_block_type),
        ("TowerBlockType", &cubic.tower_block_type),
        ("TowerAccentBlockType", &cubic.tower_accent_block_type),
    ];
    for (field, value) in required_blocks {
        let Some(block) = value else {
            return Err(WorldGenLoadError::new(format!("{field} must be set.")));
        };
        if let Some(registries) = registries {
            if registries.blocks.index_of(block).is_none() {
                return Err(WorldGenLoadError::new(format!("Unknown {field}: {block}")));
            }
        }
    }
    let Some(fluid) = &cubic.water_fluid_type else {
        return Err(WorldGenLoadError::new("WaterFluidType must be set."));
    };
    if let Some(registries) = registries {
        if let Some(environment) = &cubic.environment {
            if registries.environments.index_of(environment).is_none() {
                return Err(WorldGenLoadError::new(format!(
                    "Unknown environment: {environment}"
                )));
            }
        }
        if registries.fluids.index_of(fluid).is_none() {
            return Err(WorldGenLoadError::new(format!(
                "Unknown WaterFluidType: {fluid}"
            )));
        }
    }
    if cubic.prefab_cell_size <= 0 {
        return Err(WorldGenLoadError::new(format!(
            "PrefabCellSize must be positive, got {}",
            cubic.prefab_cell_size
        )));
    }
    if cubic.max_prefab_extent < 0 {
        return Err(WorldGenLoadError::new(format!(
            "MaxPrefabExtent must be non-negative, got {}",
            cubic.max_prefab_extent
        )));
    }
    if !(0.0..=1.0).contains(&cubic.prefab_density) {
        return Err(WorldGenLoadError::new(format!(
            "PrefabDensity must be in [0, 1], got {}",
            cubic.prefab_density
        )));
    }
    Ok(())
}
