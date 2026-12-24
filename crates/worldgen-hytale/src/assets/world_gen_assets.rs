//! Loader, validator and default-world resolver for the asset-backed
//! `Server/WorldGen` stores (build-299 world generation).
//!
//! Java registers the twelve stores in `WorldGenPlugin.setup()`, resolves
//! `Parent` inheritance through `AssetBuilderCodec`, validates membership
//! references in `WorldGenMembershipSnapshot` and builds a world from a
//! `WorldGenWorldAsset` key (`HytaleAssetsWorldGenProvider`). This module
//! ports the loading and validation side of that pipeline. The
//! `WorldGenWorldAsset.build` runtime lives in `assets::runtime`; this module
//! exposes the resolved snapshot, deterministic diagnostics and the default
//! world/zone/biome/layer resolution used by the provider layer.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::path::Path;

use hytale_assets::pack::AssetPack;
use serde_json::Value;
use worldgen_model::registry::Registries;

use crate::assets::diagnostics::{WorldGenAssetError, WorldGenDiagnostics};
use crate::assets::documents::{
    parse_document, BlockMaskAsset, CaveNodeAsset, CaveTypeAsset, ClimateMaskAsset, CoverAsset,
    LayerKind, MembershipReference, NoiseAsset, ParsedDocument, PrefabPatternAsset,
    UniquePrefabAsset, WorldGenBiomeAsset, WorldGenLayerAsset, WorldGenWorldAsset, ZoneAsset,
};
use crate::assets::store::{WorldGenStore, WorldGenStoreCounts};

/// Java `HytaleAssetsWorldGenProvider.MAX_IMAGE_DIMENSION`.
pub const MAX_MASK_IMAGE_DIMENSION: u32 = 4096;
/// Java `HytaleAssetsWorldGenProvider.MAX_IMAGE_PIXELS`.
pub const MAX_MASK_IMAGE_PIXELS: u64 = 8_388_608;

/// A decoded mask image from `Server/WorldGen/MaskImages`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaskImage {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Expanded pixel bytes (RGB or RGBA; 8-bit).
    pub pixels: Vec<u8>,
}

/// One membership declaration in deterministic resolution order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedMembership {
    /// Referenced parent key.
    pub target: String,
    /// Whether the membership carries `ConvertedPin = true`.
    pub pinned: bool,
    /// Authored converter `Order`, when present.
    pub order: Option<i32>,
    /// Authored converter `SeedIndex`, when present.
    pub seed_index: Option<i32>,
}

impl ResolvedMembership {
    fn sort_key(&self) -> (bool, i32, &str) {
        (
            !self.pinned,
            if self.pinned {
                self.order.unwrap_or(0)
            } else {
                0
            },
            self.target.as_str(),
        )
    }
}

/// The default world resolved from a `WorldGenWorldAsset`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedWorld {
    /// `WorldGenWorldAsset` key.
    pub key: String,
    /// Width in blocks.
    pub width: i32,
    /// Height (Z extent) in blocks.
    pub height: i32,
    /// X offset.
    pub offset_x: i32,
    /// Z offset.
    pub offset_y: i32,
    /// Active zone keys in membership order.
    pub zones: Vec<String>,
    /// Active biome keys in zone-membership order.
    pub biomes: Vec<String>,
    /// Active layer keys in biome-membership order.
    pub layers: Vec<String>,
    /// Cover asset keys touching an active biome.
    pub covers: Vec<String>,
    /// Prefab-pattern asset keys touching an active biome.
    pub prefab_patterns: Vec<String>,
    /// Unique-prefab asset keys touching an active zone.
    pub unique_prefabs: Vec<String>,
    /// Cave configuration names used by the active zones/cave types.
    pub cave_configs: Vec<String>,
    /// Cave-type asset keys assigned to an active cave config.
    pub cave_types: Vec<String>,
    /// Zone → ordered biome keys.
    pub biomes_by_zone: BTreeMap<String, Vec<String>>,
    /// Biome → ordered layer keys (`Static` then `Dynamic`).
    pub layers_by_biome: BTreeMap<String, Vec<String>>,
}

/// The complete loaded `Server/WorldGen` snapshot.
#[derive(Debug, Clone)]
pub struct WorldGenAssets {
    pack: AssetPack,
    /// Existing prefab selections under `Server/Prefabs` (dotted keys without
    /// the `.prefab.json` suffix).
    prefab_keys: BTreeSet<String>,
    /// Pack-relative paths of prefab files under `Server/Prefabs`.
    prefab_files: Vec<String>,
    /// `WorldGen/BlockMasks`.
    pub block_masks: BTreeMap<String, BlockMaskAsset>,
    /// `WorldGen/Noises`.
    pub noises: BTreeMap<String, NoiseAsset>,
    /// `WorldGen/ClimateMasks`.
    pub climate_masks: BTreeMap<String, ClimateMaskAsset>,
    /// `WorldGen/PrefabPatterns`.
    pub prefab_patterns: BTreeMap<String, PrefabPatternAsset>,
    /// `WorldGen/Covers`.
    pub covers: BTreeMap<String, CoverAsset>,
    /// `WorldGen/UniquePrefabs`.
    pub unique_prefabs: BTreeMap<String, UniquePrefabAsset>,
    /// `WorldGen/Layers`.
    pub layers: BTreeMap<String, WorldGenLayerAsset>,
    /// `WorldGen/Biomes`.
    pub biomes: BTreeMap<String, WorldGenBiomeAsset>,
    /// `WorldGen/CaveNodes`.
    pub cave_nodes: BTreeMap<String, CaveNodeAsset>,
    /// `WorldGen/CaveTypes`.
    pub cave_types: BTreeMap<String, CaveTypeAsset>,
    /// `WorldGen/Zones`.
    pub zones: BTreeMap<String, ZoneAsset>,
    /// `WorldGen/Worlds`.
    pub worlds: BTreeMap<String, WorldGenWorldAsset>,
}

#[derive(Debug, Clone)]
struct RawDocument {
    key: String,
    source: String,
    parent: Option<String>,
    raw: Value,
}

impl WorldGenAssets {
    /// Opens a directory or `.zip` asset pack and loads the twelve
    /// `Server/WorldGen` stores.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, WorldGenAssetError> {
        let pack = AssetPack::open(path.as_ref().to_path_buf())
            .map_err(|error| WorldGenAssetError::Pack(error.to_string()))?;
        Self::load_pack(pack)
    }

    /// Loads all stores from an already opened asset pack.
    pub fn load_pack(pack: AssetPack) -> Result<Self, WorldGenAssetError> {
        let files = pack
            .list()
            .map_err(|error| WorldGenAssetError::Pack(error.to_string()))?;
        let mut raw: BTreeMap<WorldGenStore, BTreeMap<String, RawDocument>> = BTreeMap::new();
        for store in WorldGenStore::ALL {
            let prefix = format!("{}/", store.pack_directory());
            let mut paths: Vec<&String> = files
                .iter()
                .filter(|path| path.starts_with(&prefix) && path.ends_with(".json"))
                .collect();
            paths.sort();
            let path_list: Vec<String> = paths.into_iter().cloned().collect();
            let contents = pack
                .read_many(&path_list)
                .map_err(|error| WorldGenAssetError::Pack(error.to_string()))?;
            let mut store_docs = BTreeMap::new();
            for (path, bytes) in path_list.iter().zip(contents) {
                let key = document_key(path).ok_or_else(|| WorldGenAssetError::InvalidAsset {
                    asset_type: store.asset_type(),
                    key: path.clone(),
                    field: "key",
                    message: "world generation assets must end with .json".to_string(),
                })?;
                let value: Value =
                    serde_json::from_slice(&bytes).map_err(|error| WorldGenAssetError::Json {
                        path: path.clone(),
                        message: error.to_string(),
                    })?;
                let object = value
                    .as_object()
                    .ok_or_else(|| WorldGenAssetError::InvalidAsset {
                        asset_type: store.asset_type(),
                        key: key.clone(),
                        field: "document",
                        message: "expected a JSON object".to_string(),
                    })?;
                let parent = match object.get("Parent") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(parent)) => Some(parent.clone()),
                    Some(_) => {
                        return Err(WorldGenAssetError::InvalidAsset {
                            asset_type: store.asset_type(),
                            key,
                            field: "Parent",
                            message: "expected a string".to_string(),
                        })
                    }
                };
                if store_docs.contains_key(&key) {
                    return Err(WorldGenAssetError::InvalidAsset {
                        asset_type: store.asset_type(),
                        key,
                        field: "key",
                        message: format!("duplicate asset key in {}", store.directory()),
                    });
                }
                store_docs.insert(
                    key.clone(),
                    RawDocument {
                        key,
                        source: path.clone(),
                        parent,
                        raw: value,
                    },
                );
            }
            let mut seen_lower: BTreeMap<String, String> = BTreeMap::new();
            for key in store_docs.keys() {
                if let Some(previous) = seen_lower.insert(key.to_ascii_lowercase(), key.clone()) {
                    if previous != key.as_str() {
                        return Err(WorldGenAssetError::InvalidAsset {
                            asset_type: store.asset_type(),
                            key: key.clone(),
                            field: "key",
                            message: format!(
                                "case-colliding asset keys '{previous}' and '{key}' in {}",
                                store.directory()
                            ),
                        });
                    }
                }
            }
            raw.insert(store, store_docs);
        }

        let mut prefab_keys = BTreeSet::new();
        let mut prefab_files = Vec::new();
        for path in &files {
            if let Some(relative) = path.strip_prefix("Server/Prefabs/") {
                let is_prefab = relative.ends_with(".prefab.json")
                    || (relative.ends_with(".lpf") && !relative.ends_with(".prefab.json.lpf"));
                if is_prefab {
                    prefab_files.push(path.clone());
                }
                if let Some(stem) = relative.strip_suffix(".prefab.json") {
                    prefab_keys.insert(stem.replace('/', "."));
                }
            }
        }
        let mut assets = Self {
            pack,
            prefab_keys,
            prefab_files,
            block_masks: BTreeMap::new(),
            noises: BTreeMap::new(),
            climate_masks: BTreeMap::new(),
            prefab_patterns: BTreeMap::new(),
            covers: BTreeMap::new(),
            unique_prefabs: BTreeMap::new(),
            layers: BTreeMap::new(),
            biomes: BTreeMap::new(),
            cave_nodes: BTreeMap::new(),
            cave_types: BTreeMap::new(),
            zones: BTreeMap::new(),
            worlds: BTreeMap::new(),
        };
        for store in WorldGenStore::ALL {
            let docs = raw.remove(&store).unwrap_or_default();
            let resolved = resolve_parents(store, docs)?;
            for document in resolved {
                let parsed = parse_document(
                    store,
                    crate::assets::documents::ResolvedAsset {
                        key: document.key.clone(),
                        source: document.source.clone(),
                        parent: document.parent.clone(),
                        document: document.raw,
                    },
                )?;
                match parsed {
                    ParsedDocument::BlockMask(asset) => {
                        assets.block_masks.insert(asset.key.clone(), asset);
                    }
                    ParsedDocument::Noise(asset) => {
                        assets.noises.insert(asset.key.clone(), asset);
                    }
                    ParsedDocument::ClimateMask(asset) => {
                        assets.climate_masks.insert(asset.key.clone(), asset);
                    }
                    ParsedDocument::PrefabPattern(asset) => {
                        assets.prefab_patterns.insert(asset.key.clone(), asset);
                    }
                    ParsedDocument::Cover(asset) => {
                        assets.covers.insert(asset.key.clone(), asset);
                    }
                    ParsedDocument::UniquePrefab(asset) => {
                        assets.unique_prefabs.insert(asset.key.clone(), asset);
                    }
                    ParsedDocument::Layer(asset) => {
                        assets.layers.insert(asset.key.clone(), asset);
                    }
                    ParsedDocument::Biome(asset) => {
                        assets.biomes.insert(asset.key.clone(), asset);
                    }
                    ParsedDocument::CaveNode(asset) => {
                        assets.cave_nodes.insert(asset.key.clone(), asset);
                    }
                    ParsedDocument::CaveType(asset) => {
                        assets.cave_types.insert(asset.key.clone(), asset);
                    }
                    ParsedDocument::Zone(asset) => {
                        assets.zones.insert(asset.key.clone(), asset);
                    }
                    ParsedDocument::World(asset) => {
                        assets.worlds.insert(asset.key.clone(), asset);
                    }
                }
            }
        }
        Ok(assets)
    }

    /// The asset pack this snapshot was loaded from.
    pub fn pack(&self) -> &AssetPack {
        &self.pack
    }

    /// Pack-relative paths of prefab files under `Server/Prefabs`.
    pub fn prefab_files(&self) -> &[String] {
        &self.prefab_files
    }

    /// The store counts of this snapshot.
    pub fn counts(&self) -> WorldGenStoreCounts {
        WorldGenStoreCounts {
            block_masks: self.block_masks.len(),
            noises: self.noises.len(),
            climate_masks: self.climate_masks.len(),
            prefab_patterns: self.prefab_patterns.len(),
            covers: self.covers.len(),
            unique_prefabs: self.unique_prefabs.len(),
            layers: self.layers.len(),
            biomes: self.biomes.len(),
            cave_nodes: self.cave_nodes.len(),
            cave_types: self.cave_types.len(),
            zones: self.zones.len(),
            worlds: self.worlds.len(),
        }
    }

    /// The number of assets loaded for one store.
    pub fn store_len(&self, store: WorldGenStore) -> usize {
        self.counts().get(store)
    }

    /// True when `key` exists in `store`.
    pub fn contains(&self, store: WorldGenStore, key: &str) -> bool {
        match store {
            WorldGenStore::BlockMask => self.block_masks.contains_key(key),
            WorldGenStore::Noise => self.noises.contains_key(key),
            WorldGenStore::ClimateMask => self.climate_masks.contains_key(key),
            WorldGenStore::PrefabPattern => self.prefab_patterns.contains_key(key),
            WorldGenStore::Cover => self.covers.contains_key(key),
            WorldGenStore::UniquePrefab => self.unique_prefabs.contains_key(key),
            WorldGenStore::Layer => self.layers.contains_key(key),
            WorldGenStore::Biome => self.biomes.contains_key(key),
            WorldGenStore::CaveNode => self.cave_nodes.contains_key(key),
            WorldGenStore::CaveType => self.cave_types.contains_key(key),
            WorldGenStore::Zone => self.zones.contains_key(key),
            WorldGenStore::World => self.worlds.contains_key(key),
        }
    }

    /// Loads one PNG mask resource relative to `Server/`, applying Java's
    /// traversal and dimension limits.
    pub fn load_mask_image(&self, resource: &str) -> Result<MaskImage, WorldGenAssetError> {
        let resource_path = Path::new(resource);
        if resource_path.is_absolute()
            || resource_path
                .components()
                .any(|component| matches!(component, std::path::Component::ParentDir))
        {
            return Err(WorldGenAssetError::InvalidAsset {
                asset_type: "WorldGenWorldAsset",
                key: "<unknown>".to_string(),
                field: "Masks.Resource",
                message: format!("Invalid world generation resource path: {resource}"),
            });
        }
        let pack_path = format!("Server/{resource}");
        let bytes = self
            .pack
            .read(&pack_path)
            .map_err(|_| WorldGenAssetError::InvalidAsset {
                asset_type: "WorldGenWorldAsset",
                key: "<unknown>".to_string(),
                field: "Masks.Resource",
                message: format!("World generation resource does not exist: {resource}"),
            })?;
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder
            .read_info()
            .map_err(|error| WorldGenAssetError::InvalidAsset {
                asset_type: "WorldGenWorldAsset",
                key: "<unknown>".to_string(),
                field: "Masks.Resource",
                message: format!(
                    "Could not load world generation mask image: {resource} ({error})"
                ),
            })?;
        let (width, height) = {
            let info = reader.info();
            (info.width, info.height)
        };
        let pixels = u64::from(width) * u64::from(height);
        if width == 0
            || height == 0
            || width > MAX_MASK_IMAGE_DIMENSION
            || height > MAX_MASK_IMAGE_DIMENSION
            || pixels > MAX_MASK_IMAGE_PIXELS
        {
            return Err(WorldGenAssetError::InvalidAsset {
                asset_type: "WorldGenWorldAsset",
                key: "<unknown>".to_string(),
                field: "Masks.Resource",
                message: format!(
                    "Mask image dimensions exceed the supported limit: {width}x{height}"
                ),
            });
        }
        let mut buffer = vec![0; reader.output_buffer_size()];
        let info =
            reader
                .next_frame(&mut buffer)
                .map_err(|error| WorldGenAssetError::InvalidAsset {
                    asset_type: "WorldGenWorldAsset",
                    key: "<unknown>".to_string(),
                    field: "Masks.Resource",
                    message: format!(
                        "Could not load world generation mask image: {resource} ({error})"
                    ),
                })?;
        buffer.truncate(info.buffer_size());
        Ok(MaskImage {
            width: info.width,
            height: info.height,
            pixels: buffer,
        })
    }

    /// Validates membership/reference integrity deterministically.
    ///
    /// When `registries` is supplied, block/fluid/environment references in
    /// biome/layer/cover/cave/block-mask documents are checked against the
    /// live registry snapshot too.
    pub fn validate(&self, registries: Option<&Registries>) -> WorldGenDiagnostics {
        let mut diagnostics = WorldGenDiagnostics::new();

        // Membership references and pin invariants. Each surface matches the
        // Java WorldGenMembershipView surface names and messages.
        for (key, zone) in &self.zones {
            if zone.seed_name.trim().is_empty() {
                diagnostics.error(
                    "WG-ASSET-INVALID",
                    format!("ZoneAsset '{key}' field 'SeedName': Zone asset has no SeedName value"),
                );
            }
            if zone.biome_generator.is_none() {
                diagnostics.error(
                    "WG-ASSET-INVALID",
                    format!("ZoneAsset '{key}' field 'BiomeGenerator': Zone asset has no BiomeGenerator value"),
                );
            }
            validate_memberships(
                &mut diagnostics,
                "Zone",
                key,
                &zone.worlds,
                &self.worlds.keys().cloned().collect::<BTreeSet<_>>(),
                "parent",
            );
            for membership in &zone.worlds {
                validate_zone_membership_values(key, membership, &mut diagnostics);
            }
        }
        for (key, biome) in &self.biomes {
            if biome.seed_name.trim().is_empty() {
                diagnostics.error(
                    "WG-ASSET-INVALID",
                    format!(
                        "WorldGenBiomeAsset '{key}' field 'SeedName': Biome asset has no SeedName value"
                    ),
                );
            }
            if biome.default_layer_block.trim().is_empty() {
                diagnostics.error(
                    "WG-ASSET-INVALID",
                    format!(
                        "WorldGenBiomeAsset '{key}' field 'Layers.Default': Default layer block does not exist: "
                    ),
                );
            } else if let Some(registries) = registries {
                if registries
                    .blocks
                    .index_of(&biome.default_layer_block)
                    .is_none()
                {
                    diagnostics.error(
                        "WG-ASSET-INVALID",
                        format!(
                            "WorldGenBiomeAsset '{key}' field 'Layers.Default': Default layer block does not exist: {}",
                            biome.default_layer_block
                        ),
                    );
                }
            }
            validate_memberships(
                &mut diagnostics,
                "Biome",
                key,
                &biome.zones,
                &self.zones.keys().cloned().collect::<BTreeSet<_>>(),
                "parent",
            );
            if let Some(retired) = &biome.retired_layer_field {
                diagnostics.error(
                    "WG-BIOME-FIELD-RETIRED",
                    format!(
                        "WorldGenBiomeAsset '{key}' field 'Layers.{retired}' is retired. Move each layer into a WorldGenLayerAsset under WorldGen/Layers that lists this biome in Biomes."
                    ),
                );
            }
        }
        for (key, layer) in &self.layers {
            let surface = match layer.kind {
                LayerKind::Static => "Layer.Static.Biomes",
                LayerKind::Dynamic => "Layer.Dynamic.Biomes",
            };
            validate_memberships(
                &mut diagnostics,
                surface,
                key,
                &layer.biomes,
                &self.biomes.keys().cloned().collect::<BTreeSet<_>>(),
                "parent",
            );
        }
        for (key, cover) in &self.covers {
            validate_memberships(
                &mut diagnostics,
                "Cover.Biomes",
                key,
                &cover.biomes,
                &self.biomes.keys().cloned().collect::<BTreeSet<_>>(),
                "parent",
            );
        }
        for (key, pattern) in &self.prefab_patterns {
            validate_memberships(
                &mut diagnostics,
                "PrefabPattern.Biomes",
                key,
                &pattern.biomes,
                &self.biomes.keys().cloned().collect::<BTreeSet<_>>(),
                "parent",
            );
            if let Some(category) = &pattern.category {
                if !category.is_empty() {
                    diagnostics.error(
                        "WG-PREFAB-CATEGORY-UNSUPPORTED",
                        format!(
                            "Asset-backed world generation cannot resolve prefab Category '{category}'. Remove Category from the authored WorldGen asset."
                        ),
                    );
                }
            }
        }
        for (key, unique) in &self.unique_prefabs {
            validate_memberships(
                &mut diagnostics,
                "UniquePrefab.Zones",
                key,
                &unique.zones,
                &self.zones.keys().cloned().collect::<BTreeSet<_>>(),
                "parent",
            );
        }
        let cave_configs = self.cave_config_keys();
        for (key, cave_type) in &self.cave_types {
            if cave_type.name.trim().is_empty() {
                diagnostics.error(
                    "WG-ASSET-INVALID",
                    format!("CaveTypeAsset '{key}' field 'Name': CaveType asset has no Name value"),
                );
            }
            if cave_type
                .entry
                .as_deref()
                .unwrap_or_default()
                .trim()
                .is_empty()
            {
                diagnostics.error(
                    "WG-ASSET-INVALID",
                    format!(
                        "CaveTypeAsset '{key}' field 'Entry': CaveType asset has no Entry value"
                    ),
                );
            }
            validate_memberships(
                &mut diagnostics,
                "CaveType.CaveConfigs",
                key,
                &cave_type.cave_configs,
                &cave_configs,
                "parent",
            );
        }
        for (key, block_mask) in &self.block_masks {
            if block_mask.kind != "Blocks" && block_mask.kind != "Replacement" {
                diagnostics.error(
                    "WG-ASSET-INVALID",
                    format!(
                        "BlockMask '{key}' field 'Type': Unsupported block mask Type '{}' (expected Blocks or Replacement)",
                        block_mask.kind
                    ),
                );
            }
        }
        for (key, pattern) in &self.prefab_patterns {
            if pattern.document.get("GridGenerator").is_none() {
                diagnostics.error(
                    "WG-ASSET-INVALID",
                    format!(
                        "PrefabPatternAsset '{key}' field 'GridGenerator': Prefab pattern asset has no GridGenerator value"
                    ),
                );
            }
        }
        for (key, climate) in &self.climate_masks {
            if climate.document.get("Noise").is_none() || climate.document.get("Climate").is_none()
            {
                diagnostics.error(
                    "WG-ASSET-INVALID",
                    format!(
                        "ClimateMaskAsset '{key}' field 'Noise': ClimateMask asset has no Noise/Climate value"
                    ),
                );
            }
        }

        // Cave node children and explicit cross-store string references.
        for (key, node) in &self.cave_nodes {
            for child in &node.child_nodes {
                if !self.cave_nodes.contains_key(child) {
                    diagnostics.error(
                        "WG-ASSET-REFERENCE-MISSING",
                        format!(
                            "CaveNode asset '{key}' has a missing Children.Node reference: {child}"
                        ),
                    );
                }
            }
        }
        for (store, keys) in self.document_sets() {
            for key in keys {
                let result = match store {
                    WorldGenStore::BlockMask => self.block_masks.get(&key).map(|asset| {
                        self.validate_document(
                            store,
                            &key,
                            &asset.document,
                            registries,
                            &mut diagnostics,
                        )
                    }),
                    WorldGenStore::Noise => self.noises.get(&key).map(|asset| {
                        self.validate_document(
                            store,
                            &key,
                            &asset.document,
                            registries,
                            &mut diagnostics,
                        )
                    }),
                    WorldGenStore::ClimateMask => self.climate_masks.get(&key).map(|asset| {
                        self.validate_document(
                            store,
                            &key,
                            &asset.document,
                            registries,
                            &mut diagnostics,
                        )
                    }),
                    WorldGenStore::PrefabPattern => self.prefab_patterns.get(&key).map(|asset| {
                        self.validate_document(
                            store,
                            &key,
                            &asset.document,
                            registries,
                            &mut diagnostics,
                        )
                    }),
                    WorldGenStore::Cover => self.covers.get(&key).map(|asset| {
                        self.validate_document(
                            store,
                            &key,
                            &asset.document,
                            registries,
                            &mut diagnostics,
                        )
                    }),
                    WorldGenStore::UniquePrefab => self.unique_prefabs.get(&key).map(|asset| {
                        self.validate_document(
                            store,
                            &key,
                            &asset.document,
                            registries,
                            &mut diagnostics,
                        )
                    }),
                    WorldGenStore::Layer => self.layers.get(&key).map(|asset| {
                        self.validate_document(
                            store,
                            &key,
                            &asset.document,
                            registries,
                            &mut diagnostics,
                        )
                    }),
                    WorldGenStore::Biome => self.biomes.get(&key).map(|asset| {
                        self.validate_document(
                            store,
                            &key,
                            &asset.document,
                            registries,
                            &mut diagnostics,
                        )
                    }),
                    WorldGenStore::CaveNode => self.cave_nodes.get(&key).map(|asset| {
                        self.validate_document(
                            store,
                            &key,
                            &asset.document,
                            registries,
                            &mut diagnostics,
                        )
                    }),
                    WorldGenStore::CaveType => self.cave_types.get(&key).map(|asset| {
                        self.validate_document(
                            store,
                            &key,
                            &asset.document,
                            registries,
                            &mut diagnostics,
                        )
                    }),
                    WorldGenStore::Zone => self.zones.get(&key).map(|asset| {
                        self.validate_document(
                            store,
                            &key,
                            &asset.document,
                            registries,
                            &mut diagnostics,
                        )
                    }),
                    WorldGenStore::World => self.worlds.get(&key).map(|asset| {
                        self.validate_document(
                            store,
                            &key,
                            &asset.document,
                            registries,
                            &mut diagnostics,
                        )
                    }),
                };
                let _ = result;
            }
        }

        // Noise reference cycles and depth (Java GuardedBuildContext).
        self.validate_noise_graph(&mut diagnostics);

        // World retired fields, image/climate mask references and PNG loading.
        for (key, world) in &self.worlds {
            if world.masks.is_empty() {
                diagnostics.error(
                    "WG-ASSET-INVALID",
                    format!(
                        "WorldGenWorldAsset '{key}' field 'Masks': World asset has no Masks values"
                    ),
                );
            }
            if world.zone_pattern.is_none() {
                diagnostics.error(
                    "WG-ASSET-INVALID",
                    format!(
                        "WorldGenWorldAsset '{key}' field 'ZonePattern': World asset has no ZonePattern value"
                    ),
                );
            }
            if let Some(retired) = &world.retired_field {
                diagnostics.error(
                    "WG-WORLD-FIELD-RETIRED",
                    format!(
                        "WG-WORLD-FIELD-RETIRED: WorldGenWorldAsset '{key}' field '{retired}' is retired. Remove ContentConfig and PrefabStore. Prefabs use the asset store; masks use explicit resource paths."
                    ),
                );
            }
            for mask in &world.masks {
                if let Some(asset) = &mask.asset {
                    if !self.climate_masks.contains_key(asset) {
                        diagnostics.error(
                            "WG-ASSET-INVALID",
                            format!(
                                "WG-ASSET-INVALID: WorldGenWorldAsset '{key}' field 'Masks.Resource': ClimateMask asset does not exist: {asset}"
                            ),
                        );
                    }
                }
                if let Some(resource) = &mask.resource {
                    if let Err(WorldGenAssetError::InvalidAsset { message, .. }) =
                        self.load_mask_image(resource)
                    {
                        diagnostics.error(
                            "WG-ASSET-INVALID",
                            format!(
                                "WG-ASSET-INVALID: WorldGenWorldAsset '{key}' field 'Masks.Resource': {message}"
                            ),
                        );
                    }
                }
            }
        }

        diagnostics
    }

    /// Like [`Self::validate`], returning the first aggregated error.
    pub fn validate_strict(
        &self,
        registries: Option<&Registries>,
    ) -> Result<(), WorldGenAssetError> {
        self.validate(registries).into_result()
    }

    /// Resolves the default `HytaleAssets` world (`Config: "Default"`).
    pub fn default_world(&self) -> Result<ResolvedWorld, WorldGenAssetError> {
        self.resolve_world("Default")
    }

    /// Resolves one world key into its active zones/biomes/layers graph.
    pub fn resolve_world(&self, world_key: &str) -> Result<ResolvedWorld, WorldGenAssetError> {
        let Some(world) = self.worlds.get(world_key) else {
            let suggestion = self.suggest_world_key(world_key);
            let hint = suggestion
                .map(|key| format!(" Config keys use exact case. Did you mean '{key}'?"))
                .unwrap_or_default();
            return Err(WorldGenAssetError::Invalid {
                message: format!(
                    "WorldGenWorld asset '{world_key}' was not found for the HytaleAssets provider.{hint}"
                ),
                diagnostics: WorldGenDiagnostics::new(),
            });
        };

        let mut active_zones = Vec::new();
        for (zone_key, zone) in &self.zones {
            let mut memberships = Vec::new();
            for membership in &zone.worlds {
                if membership.target != world_key {
                    continue;
                }
                if is_dormant(membership) {
                    continue;
                }
                let resolved = resolved_membership(membership);
                memberships.push(resolved);
            }
            if memberships.is_empty() {
                continue;
            }
            memberships.sort_by(|left, right| left.sort_key().cmp(&right.sort_key()));
            active_zones.push((memberships[0].clone(), zone_key.clone(), zone));
        }
        active_zones.sort_by(|left, right| {
            left.0
                .sort_key()
                .cmp(&right.0.sort_key())
                .then_with(|| left.1.cmp(&right.1))
        });
        if active_zones.is_empty() {
            return Err(WorldGenAssetError::Invalid {
                message: format!(
                    "WG-ASSET-INVALID: WorldGenWorldAsset '{world_key}' field 'World': World asset has no active zone memberships"
                ),
                diagnostics: WorldGenDiagnostics::new(),
            });
        }

        let zone_keys: Vec<String> = active_zones.iter().map(|(_, key, _)| key.clone()).collect();
        let mut zone_names = BTreeMap::new();
        for (_, zone_key, zone) in &active_zones {
            if zone.seed_name.is_empty() {
                return Err(WorldGenAssetError::Invalid {
                    message: format!(
                        "WG-ASSET-INVALID: ZoneAsset '{zone_key}' field 'SeedName': Zone asset has no SeedName value"
                    ),
                    diagnostics: WorldGenDiagnostics::new(),
                });
            }
            if let Some(previous) = zone_names.insert(zone.seed_name.clone(), zone_key.clone()) {
                return Err(WorldGenAssetError::Invalid {
                    message: format!(
                        "WG-ASSET-INVALID: WorldGenWorldAsset '{world_key}' field 'Zones.SeedName': Duplicate zone SeedName: {} (zones '{}' and '{}')",
                        zone.seed_name, previous, zone_key
                    ),
                    diagnostics: WorldGenDiagnostics::new(),
                });
            }
        }
        let zone_set: BTreeSet<String> = zone_keys.iter().cloned().collect();
        let mut biomes_by_zone = BTreeMap::new();
        let mut all_biomes: Vec<String> = Vec::new();
        for zone_key in &zone_keys {
            let mut memberships = Vec::new();
            for (biome_key, biome) in &self.biomes {
                for membership in &biome.zones {
                    if membership.target == *zone_key {
                        memberships.push((resolved_membership(membership), biome_key.clone()));
                    }
                }
            }
            memberships.sort_by(|left, right| {
                left.0
                    .sort_key()
                    .cmp(&right.0.sort_key())
                    .then_with(|| left.1.cmp(&right.1))
            });
            let keys: Vec<String> = memberships.into_iter().map(|(_, key)| key).collect();
            for key in &keys {
                if !all_biomes.contains(key) {
                    all_biomes.push(key.clone());
                }
            }
            biomes_by_zone.insert(zone_key.clone(), keys);
        }
        let biome_set: BTreeSet<String> = all_biomes.iter().cloned().collect();

        let mut layers = Vec::new();
        let mut layers_by_biome = BTreeMap::new();
        for biome_key in &biome_set {
            let mut static_layers = Vec::new();
            let mut dynamic_layers = Vec::new();
            for (layer_key, layer) in &self.layers {
                let count = layer
                    .biomes
                    .iter()
                    .filter(|membership| membership.target == *biome_key)
                    .count();
                for _ in 0..count {
                    match layer.kind {
                        LayerKind::Static => static_layers.push(layer_key.clone()),
                        LayerKind::Dynamic => dynamic_layers.push(layer_key.clone()),
                    }
                }
            }
            static_layers.sort();
            dynamic_layers.sort();
            let mut biome_layers = static_layers;
            biome_layers.extend(dynamic_layers);
            for key in &biome_layers {
                if !layers.contains(key) {
                    layers.push(key.clone());
                }
            }
            layers_by_biome.insert(biome_key.clone(), biome_layers);
        }

        let covers = self
            .covers
            .iter()
            .filter(|(_, cover)| {
                cover
                    .biomes
                    .iter()
                    .any(|membership| biome_set.contains(&membership.target))
            })
            .map(|(key, _)| key.clone())
            .collect();
        let prefab_patterns = self
            .prefab_patterns
            .iter()
            .filter(|(_, pattern)| {
                pattern
                    .biomes
                    .iter()
                    .any(|membership| biome_set.contains(&membership.target))
            })
            .map(|(key, _)| key.clone())
            .collect();
        let unique_prefabs = self
            .unique_prefabs
            .iter()
            .filter(|(_, unique)| {
                unique
                    .zones
                    .iter()
                    .any(|membership| zone_set.contains(&membership.target))
            })
            .map(|(key, _)| key.clone())
            .collect();

        let mut cave_configs: BTreeSet<String> = BTreeSet::new();
        for zone_key in &zone_keys {
            if let Some(cave_config) = self
                .zones
                .get(zone_key)
                .and_then(|zone| zone.cave_config.as_ref())
            {
                if !cave_config.is_empty() {
                    cave_configs.insert(cave_config.clone());
                }
            }
        }
        let cave_types = self
            .cave_types
            .iter()
            .filter(|(_, cave_type)| {
                cave_type
                    .cave_configs
                    .iter()
                    .any(|membership| cave_configs.contains(&membership.target))
            })
            .map(|(key, _)| key.clone())
            .collect();

        Ok(ResolvedWorld {
            key: world_key.to_string(),
            width: world.width,
            height: world.height,
            offset_x: world.offset_x,
            offset_y: world.offset_y,
            zones: zone_keys,
            biomes: all_biomes,
            layers,
            covers,
            prefab_patterns,
            unique_prefabs,
            cave_configs: cave_configs.into_iter().collect(),
            cave_types,
            biomes_by_zone,
            layers_by_biome,
        })
    }

    /// Suggests a case-insensitive world key when unique (Java
    /// `WorldGenMembershipSnapshot.suggestWorldKey`).
    pub fn suggest_world_key(&self, key: &str) -> Option<String> {
        let mut candidate = None;
        for world_key in self.worlds.keys() {
            if !world_key.eq_ignore_ascii_case(key) {
                continue;
            }
            if candidate.is_some() {
                return None;
            }
            candidate = Some(world_key.clone());
        }
        candidate
    }

    /// Derives the cave configuration names used by zones and cave types.
    pub fn cave_config_keys(&self) -> BTreeSet<String> {
        let mut keys = BTreeSet::new();
        for zone in self.zones.values() {
            if let Some(cave_config) = &zone.cave_config {
                if !cave_config.is_empty() {
                    keys.insert(cave_config.clone());
                }
            }
        }
        for cave_type in self.cave_types.values() {
            for membership in &cave_type.cave_configs {
                if !membership.target.is_empty() {
                    keys.insert(membership.target.clone());
                }
            }
        }
        keys
    }

    /// True when `target` selects at least one prefab under
    /// `Server/Prefabs` (exact `A.B.C` or folder wildcard `A.B.*`).
    pub fn prefab_exists(&self, target: &str) -> bool {
        if let Some(folder) = target.strip_suffix(".*") {
            let prefix = format!("{folder}.");
            self.prefab_keys
                .range(prefix.clone()..)
                .next()
                .is_some_and(|candidate| candidate.starts_with(&prefix))
        } else {
            self.prefab_keys.contains(target)
        }
    }

    fn noise_references(&self, key: &str) -> Vec<String> {
        let Some(noise) = self.noises.get(key) else {
            return Vec::new();
        };
        let mut refs = Vec::new();
        collect_noise_refs(&noise.document, &mut refs);
        refs.sort();
        refs.dedup();
        refs
    }

    fn validate_noise_graph(&self, diagnostics: &mut WorldGenDiagnostics) {
        fn visit(
            assets: &WorldGenAssets,
            key: &str,
            stack: &mut Vec<String>,
            visited: &mut BTreeSet<String>,
            reported_cycles: &mut BTreeSet<String>,
            diagnostics: &mut WorldGenDiagnostics,
        ) {
            if stack.len() > 128 {
                diagnostics.error(
                    "WG-NOISE-REFERENCE-DEPTH",
                    format!(
                        "Noise references exceed 128 entries at '{key}'. Generator build is refused."
                    ),
                );
                return;
            }
            if let Some(position) = stack.iter().position(|entry| entry == key) {
                let mut chain = stack[position..].to_vec();
                chain.push(key.to_string());
                let cycle = chain.join(" -> ");
                if reported_cycles.insert(cycle.clone()) {
                    diagnostics.error(
                        "WG-NOISE-REFERENCE-CYCLE",
                        format!("Noise reference cycle {cycle}. Generator build is refused."),
                    );
                }
                return;
            }
            if !visited.insert(key.to_string()) {
                return;
            }
            stack.push(key.to_string());
            for target in assets.noise_references(key) {
                if assets.noises.contains_key(&target) {
                    visit(
                        assets,
                        &target,
                        stack,
                        visited,
                        reported_cycles,
                        diagnostics,
                    );
                }
            }
            stack.pop();
        }

        let mut visited = BTreeSet::new();
        let mut reported_cycles = BTreeSet::new();
        for key in self.noises.keys() {
            let mut stack = Vec::new();
            visit(
                self,
                key,
                &mut stack,
                &mut visited,
                &mut reported_cycles,
                diagnostics,
            );
        }
    }

    fn document_sets(&self) -> Vec<(WorldGenStore, Vec<String>)> {
        vec![
            (
                WorldGenStore::BlockMask,
                self.block_masks.keys().cloned().collect(),
            ),
            (WorldGenStore::Noise, self.noises.keys().cloned().collect()),
            (
                WorldGenStore::ClimateMask,
                self.climate_masks.keys().cloned().collect(),
            ),
            (
                WorldGenStore::PrefabPattern,
                self.prefab_patterns.keys().cloned().collect(),
            ),
            (WorldGenStore::Cover, self.covers.keys().cloned().collect()),
            (
                WorldGenStore::UniquePrefab,
                self.unique_prefabs.keys().cloned().collect(),
            ),
            (WorldGenStore::Layer, self.layers.keys().cloned().collect()),
            (WorldGenStore::Biome, self.biomes.keys().cloned().collect()),
            (
                WorldGenStore::CaveNode,
                self.cave_nodes.keys().cloned().collect(),
            ),
            (
                WorldGenStore::CaveType,
                self.cave_types.keys().cloned().collect(),
            ),
            (WorldGenStore::Zone, self.zones.keys().cloned().collect()),
            (WorldGenStore::World, self.worlds.keys().cloned().collect()),
        ]
    }

    fn validate_document(
        &self,
        store: WorldGenStore,
        key: &str,
        document: &Value,
        registries: Option<&Registries>,
        diagnostics: &mut WorldGenDiagnostics,
    ) {
        let mut path = String::new();
        validate_value_refs(
            self,
            store,
            key,
            document,
            &mut path,
            registries,
            diagnostics,
        );
    }
}

fn document_key(path: &str) -> Option<String> {
    let name = path.rsplit('/').next()?;
    name.strip_suffix(".json").map(ToOwned::to_owned)
}

fn strip_worldgen_comments(value: Value) -> Value {
    match value {
        Value::Object(mut object) => {
            object.retain(|key, _| !key.starts_with('$'));
            Value::Object(
                object
                    .into_iter()
                    .map(|(key, value)| (key, strip_worldgen_comments(value)))
                    .collect(),
            )
        }
        Value::Array(values) => {
            Value::Array(values.into_iter().map(strip_worldgen_comments).collect())
        }
        other => other,
    }
}

fn strip_worldgen_root_metadata(value: Value) -> Value {
    match value {
        Value::Object(mut object) => {
            object.remove("Parent");
            object.retain(|key, _| !key.starts_with('$'));
            Value::Object(
                object
                    .into_iter()
                    .map(|(key, value)| (key, strip_worldgen_comments(value)))
                    .collect(),
            )
        }
        other => strip_worldgen_comments(other),
    }
}

fn merge_worldgen_nested(parent: Value, child: Value, replace_arrays: bool) -> Value {
    match (parent, child) {
        (Value::Object(mut parent), Value::Object(child)) => {
            for (key, value) in child {
                if key.starts_with('$') {
                    continue;
                }
                if let Some(existing) = parent.remove(&key) {
                    parent.insert(key, merge_worldgen_nested(existing, value, replace_arrays));
                } else {
                    parent.insert(key, strip_worldgen_comments(value));
                }
            }
            Value::Object(parent)
        }
        (Value::Array(mut parent), Value::Array(child)) => {
            if replace_arrays {
                Value::Array(child.into_iter().map(strip_worldgen_comments).collect())
            } else {
                parent.extend(child.into_iter().map(strip_worldgen_comments));
                Value::Array(parent)
            }
        }
        (_, child) => strip_worldgen_comments(child),
    }
}

fn merge_worldgen_values(parent: Value, child: Value, replace_arrays: bool) -> Value {
    match (parent, child) {
        (Value::Object(mut parent), Value::Object(child)) => {
            for (key, value) in child {
                if key == "Parent" || key.starts_with('$') {
                    continue;
                }
                if let Some(existing) = parent.remove(&key) {
                    parent.insert(key, merge_worldgen_nested(existing, value, replace_arrays));
                } else {
                    parent.insert(key, strip_worldgen_comments(value));
                }
            }
            Value::Object(parent)
        }
        (_, child) => strip_worldgen_root_metadata(child),
    }
}

fn resolve_parents(
    store: WorldGenStore,
    docs: BTreeMap<String, RawDocument>,
) -> Result<Vec<RawDocument>, WorldGenAssetError> {
    fn resolve_one(
        store: WorldGenStore,
        docs: &BTreeMap<String, RawDocument>,
        key: &str,
        resolved: &mut BTreeMap<String, Value>,
        chain: &mut Vec<String>,
    ) -> Result<Value, WorldGenAssetError> {
        if let Some(value) = resolved.get(key) {
            return Ok(value.clone());
        }
        let Some(doc) = docs.get(key) else {
            return Err(WorldGenAssetError::MissingParent {
                asset_type: store.asset_type(),
                key: chain.last().cloned().unwrap_or_default(),
                parent: key.to_string(),
            });
        };
        if chain.iter().any(|visited| visited == key) {
            let mut cycle = chain.clone();
            cycle.push(key.to_string());
            return Err(WorldGenAssetError::ParentCycle {
                asset_type: store.asset_type(),
                key: key.to_string(),
                chain: cycle.join(" -> "),
            });
        }
        chain.push(key.to_string());
        let value = if let Some(parent) = &doc.parent {
            if !docs.contains_key(parent) {
                return Err(WorldGenAssetError::MissingParent {
                    asset_type: store.asset_type(),
                    key: key.to_string(),
                    parent: parent.clone(),
                });
            }
            let parent_value = resolve_one(store, docs, parent, resolved, chain)?;
            let mut merged = merge_worldgen_values(parent_value, doc.raw.clone(), true);
            // Java's same-key `SeedName` overlay rule: different-key assets do
            // not inherit the parent's seed identity unless they author one.
            if matches!(
                store,
                WorldGenStore::Zone | WorldGenStore::Biome | WorldGenStore::CaveNode
            ) && doc.key != *parent
                && !doc
                    .raw
                    .as_object()
                    .is_some_and(|map| map.contains_key("SeedName"))
            {
                if let Some(map) = merged.as_object_mut() {
                    map.remove("SeedName");
                }
            }
            merged
        } else {
            merge_worldgen_values(Value::Object(Default::default()), doc.raw.clone(), true)
        };
        chain.pop();
        resolved.insert(key.to_string(), value.clone());
        Ok(value)
    }

    let mut resolved = BTreeMap::new();
    for key in docs.keys() {
        let mut chain = Vec::new();
        resolve_one(store, &docs, key, &mut resolved, &mut chain)?;
    }
    Ok(docs
        .into_values()
        .map(|doc| RawDocument {
            key: doc.key.clone(),
            source: doc.source,
            parent: doc.parent,
            raw: resolved.get(&doc.key).cloned().unwrap_or(Value::Null),
        })
        .collect())
}

fn resolved_membership(membership: &MembershipReference) -> ResolvedMembership {
    let order = membership
        .document
        .get("Order")
        .and_then(Value::as_i64)
        .map(|value| value as i32);
    let seed_index = membership
        .document
        .get("SeedIndex")
        .and_then(Value::as_i64)
        .map(|value| value as i32);
    ResolvedMembership {
        target: membership.target.clone(),
        pinned: membership.converted_pin,
        order,
        seed_index,
    }
}

fn is_dormant(membership: &MembershipReference) -> bool {
    let has = |field: &str| {
        membership
            .document
            .get(field)
            .and_then(Value::as_array)
            .is_some_and(|values| !values.is_empty())
    };
    !has("Colors") && !has("UniqueZones")
}

fn validate_memberships(
    diagnostics: &mut WorldGenDiagnostics,
    surface: &str,
    child: &str,
    memberships: &[MembershipReference],
    parents: &BTreeSet<String>,
    parent_word: &str,
) {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for membership in memberships {
        *counts.entry(membership.target.as_str()).or_default() += 1;
    }
    for (target, count) in &counts {
        if *count > 1 {
            diagnostics.warning(
                "WG-MEMBER-DUPLICATE",
                format!(
                    "WG-MEMBER-DUPLICATE: {surface} child '{child}' declares {parent_word} '{target}' more than once. All duplicate memberships are skipped."
                ),
            );
        }
    }
    for membership in memberships {
        let target = membership.target.as_str();
        if counts.get(target).copied().unwrap_or_default() > 1 {
            continue;
        }
        if !parents.contains(target) {
            let canonical = parents
                .iter()
                .find(|parent| parent.eq_ignore_ascii_case(target));
            if let Some(canonical) = canonical {
                diagnostics.error(
                    "WG-MEMBER-CASE-COLLISION",
                    format!(
                        "WG-MEMBER-CASE-COLLISION: {surface} key '{target}' differs only by case from canonical key '{canonical}'. Membership is skipped."
                    ),
                );
            } else {
                diagnostics.error(
                    "WG-MEMBER-MISSING-PARENT",
                    format!(
                        "WG-MEMBER-MISSING-PARENT: {surface} child '{child}' references missing {parent_word} '{target}'. Membership is skipped."
                    ),
                );
            }
            continue;
        }
        let has_order = membership.document.get("Order").is_some();
        let has_seed = membership.document.get("SeedIndex").is_some();
        let order = membership.document.get("Order").and_then(Value::as_i64);
        let seed_index = membership.document.get("SeedIndex").and_then(Value::as_i64);
        if membership.converted_pin {
            if order.is_some_and(|value| value < 0) || seed_index.is_some_and(|value| value < 0) {
                diagnostics.error(
                    "WG-MEMBER-PIN-INVALID",
                    format!(
                        "WG-MEMBER-PIN-INVALID: {surface} child '{child}' parent '{target}' has ConvertedPin without a nonnegative Order. Membership is skipped."
                    ),
                );
            }
        } else if has_order || has_seed {
            diagnostics.warning(
                "WG-MEMBER-NATIVE-ORDER",
                format!(
                    "WG-MEMBER-NATIVE-ORDER: {surface} child '{child}' parent '{target}' sets converter-only Order without ConvertedPin. Order is ignored and the membership is ordered as native."
                ),
            );
        }
    }
}

fn collect_noise_refs(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (field, child) in map {
                if matches!(field.as_str(), "Noise" | "Alpha" | "NoiseLookup") {
                    match child {
                        Value::String(target) => out.push(target.clone()),
                        Value::Array(values) => {
                            for value in values {
                                if let Some(target) = value.as_str() {
                                    out.push(target.to_string());
                                }
                            }
                        }
                        _ => {}
                    }
                }
                collect_noise_refs(child, out);
            }
        }
        Value::Array(values) => {
            for value in values {
                collect_noise_refs(value, out);
            }
        }
        _ => {}
    }
}

fn is_hex_color(value: &Value) -> bool {
    value.as_str().is_some_and(|text| {
        text.len() == 7
            && text.starts_with('#')
            && text[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

fn validate_zone_membership_values(
    zone_key: &str,
    membership: &MembershipReference,
    diagnostics: &mut WorldGenDiagnostics,
) {
    if membership.target.is_empty() {
        return;
    }
    if let Some(colors) = membership.document.get("Colors").and_then(Value::as_array) {
        let mut seen = BTreeSet::new();
        for color in colors {
            let text = color.get("Color").cloned().unwrap_or(Value::Null);
            if !is_hex_color(&text) {
                diagnostics.error(
                    "WG-COLOR-INVALID",
                    format!(
                        "WG-COLOR-INVALID: Zone '{zone_key}' world '{}' field 'Color' has invalid six-digit color '{}'. Containing row is skipped.",
                        membership.target,
                        text.as_str().unwrap_or_default()
                    ),
                );
                continue;
            }
            let normalized = text.as_str().unwrap_or_default().to_ascii_lowercase();
            if !seen.insert(normalized.clone()) {
                diagnostics.error(
                    "WG-COLOR-DUPLICATE",
                    format!(
                        "WG-COLOR-DUPLICATE: World '{}' zone '{zone_key}' claims color '{normalized}' more than once. The membership is skipped.",
                        membership.target
                    ),
                );
                continue;
            }
            if color
                .get("ConvertedPin")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                let rank = color.get("Rank").and_then(Value::as_i64);
                if !rank.is_some_and(|value| value >= 0) {
                    diagnostics.error(
                        "WG-COLOR-PIN-INVALID",
                        format!(
                            "WG-COLOR-PIN-INVALID: Zone '{zone_key}' world '{}' color '{}' has ConvertedPin without a nonnegative Rank. The claim is skipped.",
                            membership.target, normalized
                        ),
                    );
                }
            } else if color.get("Rank").is_some() {
                diagnostics.warning(
                    "WG-COLOR-NATIVE-RANK",
                    format!(
                        "WG-COLOR-NATIVE-RANK: Zone '{zone_key}' world '{}' color '{}' sets converter-only Rank without ConvertedPin. The rank is ignored.",
                        membership.target, normalized
                    ),
                );
            }
        }
    }
    if let Some(unique_zones) = membership
        .document
        .get("UniqueZones")
        .and_then(Value::as_array)
    {
        let mut seen = BTreeSet::new();
        for rule in unique_zones {
            let serialized = serde_json::to_string(rule).unwrap_or_default();
            if !seen.insert(serialized) {
                diagnostics.error(
                    "WG-UNIQUE-DUPLICATE",
                    format!(
                        "WG-UNIQUE-DUPLICATE: Zone '{zone_key}' world '{}' repeats the same unique-placement rule. All exact duplicates are skipped.",
                        membership.target
                    ),
                );
            }
        }
    }
}

fn check_prefab_ref(
    assets: &WorldGenAssets,
    field: &str,
    context_store: WorldGenStore,
    context_key: &str,
    target: &str,
    diagnostics: &mut WorldGenDiagnostics,
) {
    if target.is_empty() {
        return;
    }
    if !assets.prefab_exists(target) {
        diagnostics.error(
            "WG-ASSET-REFERENCE-MISSING",
            format!(
                "WG-ASSET-REFERENCE-MISSING: {} '{context_key}' field '{field}' references missing prefab selection '{target}'",
                context_store.asset_type()
            ),
        );
    }
}

fn check_ref(
    assets: &WorldGenAssets,
    store: WorldGenStore,
    field: &str,
    context_store: WorldGenStore,
    context_key: &str,
    value: &str,
    diagnostics: &mut WorldGenDiagnostics,
) {
    if value.is_empty() {
        return;
    }
    if !assets.contains(store, value) {
        diagnostics.error(
            "WG-ASSET-REFERENCE-MISSING",
            format!(
                "WG-ASSET-REFERENCE-MISSING: {} '{context_key}' field '{field}' references missing {} asset '{value}'",
                context_store.asset_type(),
                store.asset_type()
            ),
        );
    }
}

fn validate_value_refs(
    assets: &WorldGenAssets,
    store: WorldGenStore,
    key: &str,
    value: &Value,
    path: &mut String,
    registries: Option<&Registries>,
    diagnostics: &mut WorldGenDiagnostics,
) {
    match value {
        Value::Object(map) => {
            for (field, child) in map {
                let previous_len = path.len();
                if !path.is_empty() {
                    path.push('.');
                }
                path.push_str(field);
                match (field.as_str(), child) {
                    ("Mask" | "ParentBlocks" | "BlockMask", Value::String(target)) => {
                        check_ref(
                            assets,
                            WorldGenStore::BlockMask,
                            path,
                            store,
                            key,
                            target,
                            diagnostics,
                        );
                    }
                    (
                        "Noise"
                        | "Alpha"
                        | "NoiseLookup"
                        | "HeightmapNoise"
                        | "OffsetNoise"
                        | "RepeatNoise"
                        | "MinNoise"
                        | "MaxNoise"
                        | "FixedEntryHeightNoise"
                        | "Continent"
                        | "Temperature"
                        | "Intensity",
                        Value::String(target),
                    ) => {
                        check_ref(
                            assets,
                            WorldGenStore::Noise,
                            path,
                            store,
                            key,
                            target,
                            diagnostics,
                        );
                    }
                    ("Entry", Value::String(target)) if store == WorldGenStore::CaveType => {
                        check_ref(
                            assets,
                            WorldGenStore::CaveNode,
                            path,
                            store,
                            key,
                            target,
                            diagnostics,
                        );
                    }
                    ("Prefab" | "Prefabs", Value::String(target)) => {
                        check_prefab_ref(assets, path, store, key, target, diagnostics);
                    }
                    ("Prefab" | "Prefabs", Value::Array(values)) => {
                        let previous_len = path.len();
                        path.push_str("[]");
                        for value in values {
                            if let Some(target) = value.as_str() {
                                check_prefab_ref(assets, path, store, key, target, diagnostics);
                            } else {
                                validate_value_refs(
                                    assets,
                                    store,
                                    key,
                                    value,
                                    path,
                                    registries,
                                    diagnostics,
                                );
                            }
                        }
                        path.truncate(previous_len);
                    }
                    ("Block", Value::String(target)) => {
                        if let Some(registries) = registries {
                            if let Some(fluid) = target.strip_prefix("fluid#") {
                                if registries.fluids.index_of(fluid).is_none() {
                                    diagnostics.error(
                                        "WG-ASSET-REFERENCE-MISSING",
                                        format!(
                                            "{} '{key}' field '{path}' references missing fluid '{fluid}'",
                                            store.asset_type()
                                        ),
                                    );
                                }
                            } else {
                                let name = target.split('|').next().unwrap_or(target);
                                if registries.blocks.index_of(name).is_none() {
                                    diagnostics.error(
                                        "WG-ASSET-REFERENCE-MISSING",
                                        format!(
                                            "{} '{key}' field '{path}' references missing block '{name}'",
                                            store.asset_type()
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    ("Fluid", Value::String(target)) => {
                        if let Some(registries) = registries {
                            if registries.fluids.index_of(target).is_none() {
                                diagnostics.error(
                                    "WG-ASSET-REFERENCE-MISSING",
                                    format!(
                                        "{} '{key}' field '{path}' references missing fluid '{target}'",
                                        store.asset_type()
                                    ),
                                );
                            }
                        }
                    }
                    ("Environment", Value::String(target)) => {
                        if let Some(registries) = registries {
                            if registries.environments.index_of(target).is_none() {
                                diagnostics.error(
                                    "WG-ASSET-REFERENCE-MISSING",
                                    format!(
                                        "WG-ASSET-REFERENCE-MISSING: {} '{key}' field '{path}' references missing environment '{target}'",
                                        store.asset_type()
                                    ),
                                );
                            }
                        }
                    }
                    ("Name", Value::String(target))
                        if store == WorldGenStore::Biome && path.contains("Environment") =>
                    {
                        if let Some(registries) = registries {
                            if registries.environments.index_of(target).is_none() {
                                diagnostics.error(
                                    "WG-ASSET-REFERENCE-MISSING",
                                    format!(
                                        "WG-ASSET-REFERENCE-MISSING: {} '{key}' field '{path}' references missing environment '{target}'",
                                        store.asset_type()
                                    ),
                                );
                            }
                        }
                    }
                    ("Parent", Value::String(target))
                        if path.starts_with("Biomes[].Parent")
                            || path.starts_with("Covers[].Parent") =>
                    {
                        check_ref(
                            assets,
                            WorldGenStore::BlockMask,
                            path,
                            store,
                            key,
                            target,
                            diagnostics,
                        );
                    }
                    _ => {
                        validate_value_refs(
                            assets,
                            store,
                            key,
                            child,
                            path,
                            registries,
                            diagnostics,
                        );
                    }
                }
                path.truncate(previous_len);
            }
        }
        Value::Array(values) => {
            let previous_len = path.len();
            path.push_str("[]");
            for entry in values {
                validate_value_refs(assets, store, key, entry, path, registries, diagnostics);
            }
            path.truncate(previous_len);
        }
        _ => {}
    }
}

impl WorldGenAssets {
    /// Convenience: validate the full snapshot against live worldgen registries.
    pub fn validate_with_registries(
        &self,
        registries: &Registries,
    ) -> Result<(), WorldGenAssetError> {
        self.validate_strict(Some(registries))
    }

    /// Convenience: validate only structural/reference integrity.
    pub fn validate_structure(&self) -> Result<(), WorldGenAssetError> {
        self.validate_strict(None)
    }
}
