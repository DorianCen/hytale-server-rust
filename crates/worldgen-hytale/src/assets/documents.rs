//! Typed document models for the twelve `Server/WorldGen/*` stores.
//!
//! The Java asset codecs decode each store into an `AssetBuilderCodec` class;
//! the Rust port keeps the resolved JSON document alongside the fields the
//! loader, membership resolver and asset runtime need. Every document carries
//! its source pack path, resolved `Parent` key and full resolved value so
//! downstream code can read fields used by `assets::runtime` without
//! re-parsing the pack.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::assets::diagnostics::WorldGenAssetError;
use crate::assets::store::WorldGenStore;

/// Parsed helper: an asset's header shared by all twelve typed documents.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedAsset {
    /// Asset key (file stem, matching Java's id provider).
    pub key: String,
    /// Pack-relative source path.
    pub source: String,
    /// Authored `Parent` key, when present.
    pub parent: Option<String>,
    /// Resolved JSON value after `Parent` inheritance (metadata stripped).
    pub document: Value,
}

/// A generic parent-membership entry (`Worlds`, `Zones`, `Biomes`,
/// `CaveConfigs`).
#[derive(Debug, Clone, PartialEq)]
pub struct MembershipReference {
    /// Referenced parent asset key (`World`, `Zone`, `Biome`,
    /// `CaveConfig`).
    pub target: String,
    /// Java `Order` (default 0).
    pub order: i32,
    /// Java `SeedIndex` when the membership carries one.
    pub seed_index: Option<i32>,
    /// Java `ConvertedPin` (default false).
    pub converted_pin: bool,
    /// The resolved membership object (for colours, prefabs, blocks, ...).
    pub document: Value,
}

/// One weighted mask entry in a `WorldGenWorldAsset` (`Masks[]`).
#[derive(Debug, Clone, PartialEq)]
pub struct WorldMask {
    /// Selection weight (default 1.0).
    pub weight: f64,
    /// `Mask.Type`: `Image` or `ClimateMask` (or another codec key).
    pub mask_type: Option<String>,
    /// `Mask.Asset` for a `ClimateMask` mask.
    pub asset: Option<String>,
    /// `Mask.Resource` for an `Image` mask.
    pub resource: Option<String>,
    /// The full resolved mask entry.
    pub document: Value,
}

/// `WorldGenBiomeAsset` discriminator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiomeKind {
    /// `Type: "Tile"`.
    Tile,
    /// `Type: "Custom"`.
    Custom,
}

/// `WorldGenLayerAsset` discriminator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    /// `Type: "Static"`.
    Static,
    /// `Type: "Dynamic"`.
    Dynamic,
}

/// `WorldGen/Worlds/*.json` — a `WorldGenWorldAsset`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldGenWorldAsset {
    /// Asset key.
    pub key: String,
    /// Pack-relative source path.
    pub source: String,
    /// Authored `Parent` key.
    pub parent: Option<String>,
    /// Width in blocks.
    pub width: i32,
    /// Height (Z extent) in blocks.
    pub height: i32,
    /// X offset.
    pub offset_x: i32,
    /// Z offset.
    pub offset_y: i32,
    /// Coordinate randomizer raw value (parsed by `assets::runtime`).
    pub randomizer: Option<Value>,
    /// Weighted mask list.
    pub masks: Vec<WorldMask>,
    /// Zone point generator raw value (parsed by `assets::runtime`).
    pub zone_pattern: Option<Value>,
    /// Retired `ContentConfig`/`PrefabStore` field name, if authored.
    pub retired_field: Option<String>,
    /// Resolved document.
    pub document: Value,
}

/// `WorldGen/Zones/*.json` — a `ZoneAsset`.
#[derive(Debug, Clone, PartialEq)]
pub struct ZoneAsset {
    /// Asset key.
    pub key: String,
    /// Pack-relative source path.
    pub source: String,
    /// Authored `Parent` key.
    pub parent: Option<String>,
    /// Generation seed name.
    pub seed_name: String,
    /// Case-sensitive cave configuration name, when present.
    pub cave_config: Option<String>,
    /// World memberships.
    pub worlds: Vec<MembershipReference>,
    /// Biome point generator raw value (parsed by `assets::runtime`).
    pub biome_generator: Option<Value>,
    /// Discovery notification value raw (parsed by `assets::runtime`).
    pub discovery: Option<Value>,
    /// Resolved document.
    pub document: Value,
}

/// `WorldGen/Biomes/*.json` — a `WorldGenBiomeAsset`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldGenBiomeAsset {
    /// Asset key.
    pub key: String,
    /// Pack-relative source path.
    pub source: String,
    /// Authored `Parent` key.
    pub parent: Option<String>,
    /// `Tile` or `Custom`.
    pub kind: BiomeKind,
    /// Generation seed name.
    pub seed_name: String,
    /// Zone memberships.
    pub zones: Vec<MembershipReference>,
    /// Default filling block from `Layers.Default`.
    pub default_layer_block: String,
    /// Default layer environment from `Layers.Environment`.
    pub layer_environment: Option<String>,
    /// Retired `Layers.Static`/`Layers.Dynamic` field name, if authored.
    pub retired_layer_field: Option<String>,
    /// String `HeightmapNoise` asset reference, if not inline.
    pub heightmap_noise_ref: Option<String>,
    /// `Weight` (default 1.0).
    pub weight: f64,
    /// `SizeModifier` (default 1.0).
    pub size_modifier: f64,
    /// `MapColor` string, when present.
    pub map_color: Option<String>,
    /// Resolved document.
    pub document: Value,
}

/// `WorldGen/Layers/*.json` — a `WorldGenLayerAsset`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldGenLayerAsset {
    /// Asset key.
    pub key: String,
    /// Pack-relative source path.
    pub source: String,
    /// Authored `Parent` key.
    pub parent: Option<String>,
    /// `Static` or `Dynamic`.
    pub kind: LayerKind,
    /// `DirectEntry` (default false).
    pub direct_entry: bool,
    /// Biome memberships.
    pub biomes: Vec<MembershipReference>,
    /// `OffsetNoise` reference when authored as a string.
    pub offset_noise_ref: Option<String>,
    /// Environment key.
    pub environment: Option<String>,
    /// Resolved document.
    pub document: Value,
}

/// `WorldGen/BlockMasks/*.json` — a `BlockMask`.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockMaskAsset {
    /// Asset key.
    pub key: String,
    /// Pack-relative source path.
    pub source: String,
    /// Authored `Parent` key.
    pub parent: Option<String>,
    /// Codec key (`Blocks` or `Replacement`).
    pub kind: String,
    /// Resolved document.
    pub document: Value,
}

/// `WorldGen/Noises/*.json` — a `NoiseAsset`.
#[derive(Debug, Clone, PartialEq)]
pub struct NoiseAsset {
    /// Asset key.
    pub key: String,
    /// Pack-relative source path.
    pub source: String,
    /// Authored `Parent` key.
    pub parent: Option<String>,
    /// Noise type discriminator (`SIMPLEX`, `DISTORTED`, ...).
    pub noise_type: String,
    /// Resolved document.
    pub document: Value,
}

/// `WorldGen/ClimateMasks/*.json` — a `ClimateMaskAsset`.
#[derive(Debug, Clone, PartialEq)]
pub struct ClimateMaskAsset {
    /// Asset key.
    pub key: String,
    /// Pack-relative source path.
    pub source: String,
    /// Authored `Parent` key.
    pub parent: Option<String>,
    /// `Noise.Continent` reference (or empty for an inline noise).
    pub continent: Option<String>,
    /// `Noise.Temperature` reference.
    pub temperature: Option<String>,
    /// `Noise.Intensity` reference.
    pub intensity: Option<String>,
    /// Resolved document.
    pub document: Value,
}

/// `WorldGen/PrefabPatterns/*.json` — a `PrefabPatternAsset`.
#[derive(Debug, Clone, PartialEq)]
pub struct PrefabPatternAsset {
    /// Asset key.
    pub key: String,
    /// Pack-relative source path.
    pub source: String,
    /// Authored `Parent` key.
    pub parent: Option<String>,
    /// Biome memberships.
    pub biomes: Vec<MembershipReference>,
    /// `Mask` block-mask reference when authored as a string.
    pub mask_ref: Option<String>,
    /// `ParentBlocks` block-mask reference when authored as a string.
    pub parent_blocks_ref: Option<String>,
    /// `Category` key (unsupported authored categories are a browse-time
    /// Java error, kept for diagnostics).
    pub category: Option<String>,
    /// Resolved document.
    pub document: Value,
}

/// `WorldGen/Covers/*.json` — a `CoverAsset`.
#[derive(Debug, Clone, PartialEq)]
pub struct CoverAsset {
    /// Asset key.
    pub key: String,
    /// Pack-relative source path.
    pub source: String,
    /// Authored `Parent` key.
    pub parent: Option<String>,
    /// Biome memberships.
    pub biomes: Vec<MembershipReference>,
    /// Resolved document.
    pub document: Value,
}

/// `WorldGen/UniquePrefabs/*.json` — a `UniquePrefabAsset`.
#[derive(Debug, Clone, PartialEq)]
pub struct UniquePrefabAsset {
    /// Asset key.
    pub key: String,
    /// Pack-relative source path.
    pub source: String,
    /// Authored `Parent` key.
    pub parent: Option<String>,
    /// Zone memberships.
    pub zones: Vec<MembershipReference>,
    /// Resolved document.
    pub document: Value,
}

/// `WorldGen/CaveNodes/*.json` — a `CaveNodeAsset`.
#[derive(Debug, Clone, PartialEq)]
pub struct CaveNodeAsset {
    /// Asset key.
    pub key: String,
    /// Pack-relative source path.
    pub source: String,
    /// Authored `Parent` key.
    pub parent: Option<String>,
    /// Node type discriminator (`PIPE`, `PREFAB`, ...).
    pub node_type: String,
    /// Optional `SeedName`.
    pub seed_name: Option<String>,
    /// Child node keys gathered from `Children[].Node`.
    pub child_nodes: Vec<String>,
    /// `Mask` block-mask reference when authored as a string.
    pub mask_ref: Option<String>,
    /// Resolved document.
    pub document: Value,
}

/// `WorldGen/CaveTypes/*.json` — a `CaveTypeAsset`.
#[derive(Debug, Clone, PartialEq)]
pub struct CaveTypeAsset {
    /// Asset key.
    pub key: String,
    /// Pack-relative source path.
    pub source: String,
    /// Authored `Parent` key.
    pub parent: Option<String>,
    /// Display `Name`.
    pub name: String,
    /// `SeedName`.
    pub seed_name: String,
    /// Entry cave-node key.
    pub entry: Option<String>,
    /// Cave-config memberships.
    pub cave_configs: Vec<MembershipReference>,
    /// `BlockMask` reference when authored as a string.
    pub block_mask_ref: Option<String>,
    /// `FixedEntryHeightNoise` reference when authored as a string.
    pub fixed_entry_height_noise_ref: Option<String>,
    /// Resolved document.
    pub document: Value,
}

fn object<'a>(
    store: WorldGenStore,
    key: &str,
    value: &'a Value,
) -> Result<&'a Map<String, Value>, WorldGenAssetError> {
    value
        .as_object()
        .ok_or_else(|| WorldGenAssetError::InvalidAsset {
            asset_type: store.asset_type(),
            key: key.to_string(),
            field: "document",
            message: "expected a JSON object".to_string(),
        })
}

fn invalid(
    store: WorldGenStore,
    key: &str,
    field: &'static str,
    message: impl Into<String>,
) -> WorldGenAssetError {
    WorldGenAssetError::InvalidAsset {
        asset_type: store.asset_type(),
        key: key.to_string(),
        field,
        message: message.into(),
    }
}

fn opt_string(
    store: WorldGenStore,
    key: &str,
    map: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<String>, WorldGenAssetError> {
    match map.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(invalid(store, key, field, "expected a string")),
    }
}

fn string_or_empty(
    store: WorldGenStore,
    key: &str,
    map: &Map<String, Value>,
    field: &'static str,
) -> Result<String, WorldGenAssetError> {
    Ok(opt_string(store, key, map, field)?.unwrap_or_default())
}

fn opt_i32(
    store: WorldGenStore,
    key: &str,
    map: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<i32>, WorldGenAssetError> {
    match map.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .and_then(|number| i32::try_from(number).ok())
            .map(Some)
            .ok_or_else(|| invalid(store, key, field, "expected an integer")),
    }
}

fn i32_or(
    store: WorldGenStore,
    key: &str,
    map: &Map<String, Value>,
    field: &'static str,
    default: i32,
) -> Result<i32, WorldGenAssetError> {
    Ok(opt_i32(store, key, map, field)?.unwrap_or(default))
}

fn opt_f64(
    store: WorldGenStore,
    key: &str,
    map: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<f64>, WorldGenAssetError> {
    match map.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .map(Some)
            .ok_or_else(|| invalid(store, key, field, "expected a number")),
    }
}

fn bool_or(
    store: WorldGenStore,
    key: &str,
    map: &Map<String, Value>,
    field: &'static str,
    default: bool,
) -> Result<bool, WorldGenAssetError> {
    match map.get(field) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(invalid(store, key, field, "expected a boolean")),
    }
}

fn membership_list(
    store: WorldGenStore,
    key: &str,
    map: &Map<String, Value>,
    field: &'static str,
    target_field: &'static str,
) -> Result<Vec<MembershipReference>, WorldGenAssetError> {
    let Some(value) = map.get(field) else {
        return Ok(Vec::new());
    };
    if value.is_null() {
        return Ok(Vec::new());
    }
    let Some(entries) = value.as_array() else {
        return Err(invalid(store, key, field, "expected an array"));
    };
    let mut memberships = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(entry_map) = entry.as_object() else {
            return Err(invalid(
                store,
                key,
                field,
                "membership entries must be objects",
            ));
        };
        let target = entry_map
            .get(target_field)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let order = match entry_map.get("Order") {
            None | Some(Value::Null) => 0,
            Some(value) => value
                .as_i64()
                .and_then(|number| i32::try_from(number).ok())
                .ok_or_else(|| invalid(store, key, field, "Order must be an integer"))?,
        };
        let seed_index = match entry_map.get("SeedIndex") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_i64()
                    .and_then(|number| i32::try_from(number).ok())
                    .ok_or_else(|| invalid(store, key, field, "SeedIndex must be an integer"))?,
            ),
        };
        let converted_pin = match entry_map.get("ConvertedPin") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            Some(_) => return Err(invalid(store, key, field, "ConvertedPin must be a boolean")),
        };
        memberships.push(MembershipReference {
            target,
            order,
            seed_index,
            converted_pin,
            document: entry.clone(),
        });
    }
    Ok(memberships)
}

fn opt_string_or_inline(map: &Map<String, Value>, field: &str) -> Option<String> {
    map.get(field)
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

fn parse_mask_object(entry: &Value) -> WorldMask {
    let mask = entry.get("Mask").unwrap_or(&Value::Null);
    let weight = entry.get("Weight").and_then(Value::as_f64).unwrap_or(1.0);
    WorldMask {
        weight,
        mask_type: mask
            .get("Type")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        asset: mask
            .get("Asset")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        resource: mask
            .get("Resource")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        document: entry.clone(),
    }
}

fn collect_child_nodes(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(node) = map.get("Node") {
                match node {
                    Value::String(text) => out.push(text.clone()),
                    Value::Array(values) => {
                        for item in values {
                            if let Some(text) = item.as_str() {
                                out.push(text.to_string());
                            }
                        }
                    }
                    _ => {}
                }
            }
            for (key, child) in map {
                if key != "Node" {
                    collect_child_nodes(child, out);
                }
            }
        }
        Value::Array(values) => {
            for item in values {
                collect_child_nodes(item, out);
            }
        }
        _ => {}
    }
}

pub(crate) fn parse_document(
    store: WorldGenStore,
    asset: ResolvedAsset,
) -> Result<ParsedDocument, WorldGenAssetError> {
    let map = object(store, &asset.key, &asset.document)?;
    let parsed = match store {
        WorldGenStore::World => {
            let mut masks = Vec::new();
            if let Some(Value::Array(values)) = map.get("Masks") {
                for value in values {
                    masks.push(parse_mask_object(value));
                }
            } else if let Some(value) = map.get("Masks") {
                if !value.is_null() {
                    return Err(invalid(store, &asset.key, "Masks", "expected an array"));
                }
            }
            ParsedDocument::World(WorldGenWorldAsset {
                key: asset.key.clone(),
                source: asset.source,
                parent: asset.parent,
                width: i32_or(store, &asset.key, map, "Width", 0)?,
                height: i32_or(store, &asset.key, map, "Height", 0)?,
                offset_x: i32_or(store, &asset.key, map, "OffsetX", 0)?,
                offset_y: i32_or(store, &asset.key, map, "OffsetY", 0)?,
                randomizer: map.get("Randomizer").filter(|v| !v.is_null()).cloned(),
                masks,
                zone_pattern: map.get("ZonePattern").filter(|v| !v.is_null()).cloned(),
                retired_field: ["ContentConfig", "PrefabStore"]
                    .into_iter()
                    .find(|field| map.contains_key(*field))
                    .map(ToOwned::to_owned),
                document: asset.document,
            })
        }
        WorldGenStore::Zone => ParsedDocument::Zone(ZoneAsset {
            key: asset.key.clone(),
            source: asset.source.clone(),
            parent: asset.parent.clone(),
            seed_name: string_or_empty(store, &asset.key, map, "SeedName")?,
            cave_config: opt_string(store, &asset.key, map, "CaveConfig")?,
            worlds: membership_list(store, &asset.key, map, "Worlds", "World")?,
            biome_generator: map.get("BiomeGenerator").filter(|v| !v.is_null()).cloned(),
            discovery: map.get("Discovery").filter(|v| !v.is_null()).cloned(),
            document: asset.document,
        }),
        WorldGenStore::Biome => {
            let kind_text = string_or_empty(store, &asset.key, map, "Type")?;
            let kind = match kind_text.as_str() {
                "Tile" => BiomeKind::Tile,
                "Custom" => BiomeKind::Custom,
                other => {
                    return Err(invalid(
                        store,
                        &asset.key,
                        "Type",
                        format!("unsupported biome Type '{other}' (expected Tile or Custom)"),
                    ))
                }
            };
            let mut default_layer_block = String::new();
            let mut layer_environment = None;
            let mut retired_layer_field = None;
            if let Some(layers) = map.get("Layers") {
                if !layers.is_null() {
                    let Some(layer_map) = layers.as_object() else {
                        return Err(invalid(store, &asset.key, "Layers", "expected an object"));
                    };
                    if let Some(block) = opt_string(store, &asset.key, layer_map, "Default")? {
                        default_layer_block = block;
                    }
                    layer_environment = opt_string(store, &asset.key, layer_map, "Environment")?;
                    for retired in ["Static", "Dynamic"] {
                        if layer_map.contains_key(retired) {
                            retired_layer_field = Some(retired.to_string());
                            break;
                        }
                    }
                }
            }
            ParsedDocument::Biome(WorldGenBiomeAsset {
                key: asset.key.clone(),
                source: asset.source.clone(),
                parent: asset.parent.clone(),
                kind,
                seed_name: string_or_empty(store, &asset.key, map, "SeedName")?,
                zones: membership_list(store, &asset.key, map, "Zones", "Zone")?,
                default_layer_block,
                layer_environment,
                retired_layer_field,
                heightmap_noise_ref: opt_string_or_inline(map, "HeightmapNoise"),
                weight: opt_f64(store, &asset.key, map, "Weight")?.unwrap_or(1.0),
                size_modifier: opt_f64(store, &asset.key, map, "SizeModifier")?.unwrap_or(1.0),
                map_color: opt_string(store, &asset.key, map, "MapColor")?,
                document: asset.document,
            })
        }
        WorldGenStore::Layer => {
            let kind_text = string_or_empty(store, &asset.key, map, "Type")?;
            let kind = match kind_text.as_str() {
                "Static" => LayerKind::Static,
                "Dynamic" => LayerKind::Dynamic,
                other => {
                    return Err(invalid(
                        store,
                        &asset.key,
                        "Type",
                        format!("unsupported layer Type '{other}' (expected Static or Dynamic)"),
                    ))
                }
            };
            ParsedDocument::Layer(WorldGenLayerAsset {
                key: asset.key.clone(),
                source: asset.source.clone(),
                parent: asset.parent.clone(),
                kind,
                direct_entry: bool_or(store, &asset.key, map, "DirectEntry", false)?,
                biomes: membership_list(store, &asset.key, map, "Biomes", "Biome")?,
                offset_noise_ref: opt_string_or_inline(map, "OffsetNoise"),
                environment: opt_string(store, &asset.key, map, "Environment")?,
                document: asset.document,
            })
        }
        WorldGenStore::BlockMask => {
            let kind_text = string_or_empty(store, &asset.key, map, "Type")?;
            if kind_text.is_empty() {
                return Err(invalid(
                    store,
                    &asset.key,
                    "Type",
                    "missing block mask Type",
                ));
            }
            ParsedDocument::BlockMask(BlockMaskAsset {
                key: asset.key,
                source: asset.source,
                parent: asset.parent,
                kind: kind_text,
                document: asset.document,
            })
        }
        WorldGenStore::Noise => {
            let noise_type = string_or_empty(store, &asset.key, map, "Type")?;
            if noise_type.is_empty() {
                return Err(invalid(store, &asset.key, "Type", "missing noise Type"));
            }
            ParsedDocument::Noise(NoiseAsset {
                key: asset.key,
                source: asset.source,
                parent: asset.parent,
                noise_type,
                document: asset.document,
            })
        }
        WorldGenStore::ClimateMask => {
            let noise = map.get("Noise").and_then(Value::as_object);
            ParsedDocument::ClimateMask(ClimateMaskAsset {
                key: asset.key.clone(),
                source: asset.source.clone(),
                parent: asset.parent.clone(),
                continent: noise.and_then(|n| opt_string_or_inline(n, "Continent")),
                temperature: noise.and_then(|n| opt_string_or_inline(n, "Temperature")),
                intensity: noise.and_then(|n| opt_string_or_inline(n, "Intensity")),
                document: asset.document,
            })
        }
        WorldGenStore::PrefabPattern => ParsedDocument::PrefabPattern(PrefabPatternAsset {
            key: asset.key.clone(),
            source: asset.source.clone(),
            parent: asset.parent.clone(),
            biomes: membership_list(store, &asset.key, map, "Biomes", "Biome")?,
            mask_ref: opt_string_or_inline(map, "Mask"),
            parent_blocks_ref: opt_string_or_inline(map, "ParentBlocks"),
            category: opt_string(store, &asset.key, map, "Category")?,
            document: asset.document,
        }),
        WorldGenStore::Cover => ParsedDocument::Cover(CoverAsset {
            key: asset.key.clone(),
            source: asset.source.clone(),
            parent: asset.parent.clone(),
            biomes: membership_list(store, &asset.key, map, "Biomes", "Biome")?,
            document: asset.document,
        }),
        WorldGenStore::UniquePrefab => ParsedDocument::UniquePrefab(UniquePrefabAsset {
            key: asset.key.clone(),
            source: asset.source.clone(),
            parent: asset.parent.clone(),
            zones: membership_list(store, &asset.key, map, "Zones", "Zone")?,
            document: asset.document,
        }),
        WorldGenStore::CaveNode => {
            let node_type = string_or_empty(store, &asset.key, map, "Type")?;
            if node_type.is_empty() {
                return Err(invalid(store, &asset.key, "Type", "missing cave node Type"));
            }
            let mut child_nodes = Vec::new();
            if let Some(children) = map.get("Children") {
                collect_child_nodes(children, &mut child_nodes);
            }
            ParsedDocument::CaveNode(CaveNodeAsset {
                key: asset.key.clone(),
                source: asset.source.clone(),
                parent: asset.parent.clone(),
                node_type,
                seed_name: opt_string(store, &asset.key, map, "SeedName")?,
                child_nodes,
                mask_ref: opt_string_or_inline(map, "Mask"),
                document: asset.document,
            })
        }
        WorldGenStore::CaveType => ParsedDocument::CaveType(CaveTypeAsset {
            key: asset.key.clone(),
            source: asset.source.clone(),
            parent: asset.parent.clone(),
            name: string_or_empty(store, &asset.key, map, "Name")?,
            seed_name: string_or_empty(store, &asset.key, map, "SeedName")?,
            entry: opt_string(store, &asset.key, map, "Entry")?,
            cave_configs: membership_list(store, &asset.key, map, "CaveConfigs", "CaveConfig")?,
            block_mask_ref: opt_string_or_inline(map, "BlockMask"),
            fixed_entry_height_noise_ref: opt_string_or_inline(map, "FixedEntryHeightNoise"),
            document: asset.document,
        }),
    };
    Ok(parsed)
}

/// One parsed document from any of the twelve stores.
#[derive(Debug, Clone, PartialEq)]
pub enum ParsedDocument {
    /// `WorldGenWorldAsset`.
    World(WorldGenWorldAsset),
    /// `ZoneAsset`.
    Zone(ZoneAsset),
    /// `WorldGenBiomeAsset`.
    Biome(WorldGenBiomeAsset),
    /// `WorldGenLayerAsset`.
    Layer(WorldGenLayerAsset),
    /// `BlockMask`.
    BlockMask(BlockMaskAsset),
    /// `NoiseAsset`.
    Noise(NoiseAsset),
    /// `ClimateMaskAsset`.
    ClimateMask(ClimateMaskAsset),
    /// `PrefabPatternAsset`.
    PrefabPattern(PrefabPatternAsset),
    /// `CoverAsset`.
    Cover(CoverAsset),
    /// `UniquePrefabAsset`.
    UniquePrefab(UniquePrefabAsset),
    /// `CaveNodeAsset`.
    CaveNode(CaveNodeAsset),
    /// `CaveTypeAsset`.
    CaveType(CaveTypeAsset),
}

impl ParsedDocument {
    /// The underlying resolved JSON document.
    pub fn document(&self) -> &Value {
        match self {
            Self::World(asset) => &asset.document,
            Self::Zone(asset) => &asset.document,
            Self::Biome(asset) => &asset.document,
            Self::Layer(asset) => &asset.document,
            Self::BlockMask(asset) => &asset.document,
            Self::Noise(asset) => &asset.document,
            Self::ClimateMask(asset) => &asset.document,
            Self::PrefabPattern(asset) => &asset.document,
            Self::Cover(asset) => &asset.document,
            Self::UniquePrefab(asset) => &asset.document,
            Self::CaveNode(asset) => &asset.document,
            Self::CaveType(asset) => &asset.document,
        }
    }

    /// The asset key.
    pub fn key(&self) -> &str {
        match self {
            Self::World(asset) => &asset.key,
            Self::Zone(asset) => &asset.key,
            Self::Biome(asset) => &asset.key,
            Self::Layer(asset) => &asset.key,
            Self::BlockMask(asset) => &asset.key,
            Self::Noise(asset) => &asset.key,
            Self::ClimateMask(asset) => &asset.key,
            Self::PrefabPattern(asset) => &asset.key,
            Self::Cover(asset) => &asset.key,
            Self::UniquePrefab(asset) => &asset.key,
            Self::CaveNode(asset) => &asset.key,
            Self::CaveType(asset) => &asset.key,
        }
    }
}

/// A map from asset key to a typed document.
pub type AssetMap<T> = BTreeMap<String, T>;
