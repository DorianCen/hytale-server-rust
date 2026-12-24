//! Java-compatible BSON chunk storage and indexed region files.
//!
//! Ported from `CoreServer/.../world/storage/BufferChunkSaver`,
//! `BufferChunkLoader`, `ChunkStore`'s holder codec and the
//! `IndexedStorageChunkStorageProvider` region layout.
//!
//! A stored chunk is a BSON document with a `Components` map keyed by the Java
//! component ids:
//!
//! ```text
//! {
//!   "Components": {
//!     "WorldChunk": {},
//!     "BlockChunk": {"Version": 4, "Data": <needsPhysics + tint>},
//!     "ChunkColumn": {"Sections": [null | {"Components": {...}}, ...]},
//!     "HeightmapColumn": {"Heightmap": {"Id": "Legacy"|"Tree", ...}}
//!   }
//! }
//! ```
//!
//! Section holders carry `Block` (`BlockSection`, version 7), `Fluid`
//! (`FluidSection`, version 0) and `Environment` (`EnvironmentSection`,
//! version 0) components, plus opaque build-299 components such as `Entity`,
//! `BlockComponent` and `PendingSpawn`. The raw root and section documents are
//! retained on [`ChunkColumn`] so unknown components/fields round-trip
//! verbatim. Legacy `EnvironmentChunk`, `EntityChunk`, `BlockComponentChunk`
//! and `BlockHealthChunk` column components are migrated on load using Java's
//! splitter conflict/dedupe rules and omitted on the next rewrite; load itself
//! never writes the region file.
//!
//! Region files are `chunks/<regionX>.<regionZ>.region.bin`; chunk
//! `(x, z)` lives in region `(x >> 5, z >> 5)` at blob index
//! `ChunkUtil.indexColumn(x & 31, z & 31)`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use bson::spec::BinarySubtype;
use bson::{Binary, Bson, Document};
use hytale_assets::registry::AssetRegistry;
use hytale_math::chunk_util::{BITS, SIZE, SIZE_MASK};
use hytale_storage::IndexedStorageFile;
use thiserror::Error;

use crate::chunk::column::{
    ChunkColumn, Heightmap, TreeHeightmap, COLUMN_COUNT, NO_HEIGHT, SECTION_COMPONENTS_LEGACY,
    SECTION_COMPONENT_BLOCK, SECTION_COMPONENT_ENVIRONMENT, SECTION_COMPONENT_FLUID,
    SECTION_COMPONENT_HEALTH, SECTION_COUNT,
};
use crate::chunk::palette::{NameLookup, NamedKey};
use crate::chunk::section::{
    BlockHealth, BlockHealthSection, BlockSection, EnvironmentSection, FluidSection, SectionError,
};
use crate::chunk::tint::TintPalette;

/// Version written for `BlockChunk`.
pub const BLOCK_CHUNK_VERSION: i32 = 4;
/// Version written for `Block`.
pub const BLOCK_SECTION_VERSION: i32 = 7;
/// Version written for `Fluid`.
pub const FLUID_SECTION_VERSION: i32 = 0;
/// Version written for `Environment`.
pub const ENVIRONMENT_SECTION_VERSION: i32 = 0;
/// Version written for `BlockHealthSection`.
pub const BLOCK_HEALTH_SECTION_VERSION: i32 = 0;
/// Default blob count of a region file.
pub const REGION_BLOB_COUNT: u32 = hytale_storage::DEFAULT_BLOB_COUNT;
/// Default segment size of a region file.
pub const REGION_SEGMENT_SIZE: u32 = hytale_storage::DEFAULT_SEGMENT_SIZE;

/// Errors from the chunk storage codecs and region files.
#[derive(Debug, Error)]
pub enum ChunkStorageError {
    /// BSON decoding failed.
    #[error("invalid chunk BSON: {0}")]
    Bson(#[from] bson::de::Error),
    /// BSON encoding failed.
    #[error("failed to encode chunk BSON: {0}")]
    BsonSerialize(#[from] bson::ser::Error),
    /// The document is missing a required field or holds the wrong type.
    #[error("invalid chunk document: {0}")]
    InvalidDocument(String),
    /// A section payload was malformed.
    #[error(transparent)]
    Section(#[from] SectionError),
    /// The indexed storage file failed.
    #[error(transparent)]
    Storage(#[from] hytale_storage::StorageError),
    /// The BSON byte array was not a binary value.
    #[error("component {component}.{field} is not a BSON binary array")]
    NotBinary {
        /// Component id.
        component: &'static str,
        /// Field name.
        field: &'static str,
    },
    /// Underlying filesystem operation failed.
    #[error("storage path error: {0}")]
    Io(#[from] std::io::Error),
    /// The stored value uses a layout this port does not implement yet.
    #[error("unsupported storage layout: {0}")]
    Unsupported(&'static str),
}

/// Result alias.
pub type Result<T> = std::result::Result<T, ChunkStorageError>;

// ---------------------------------------------------------------------------
// Registry key lookups
// ---------------------------------------------------------------------------

/// Asset-name lookup over the P0 registry for one store.
pub struct RegistryNames<'a> {
    registry: &'a AssetRegistry,
    kind: StoreKind,
    fallback_name: &'a str,
    fallback_id: i32,
}

#[derive(Clone, Copy)]
enum StoreKind {
    Block,
    Fluid,
    Environment,
}

impl<'a> RegistryNames<'a> {
    /// Block names.
    pub fn blocks(registry: &'a AssetRegistry) -> Self {
        Self {
            registry,
            kind: StoreKind::Block,
            fallback_name: "Unknown",
            fallback_id: unknown_id(&registry.block_types, "Unknown"),
        }
    }

    /// Fluid names.
    pub fn fluids(registry: &'a AssetRegistry) -> Self {
        Self {
            registry,
            kind: StoreKind::Fluid,
            fallback_name: "Unknown",
            fallback_id: unknown_id(&registry.fluids, "Unknown"),
        }
    }

    /// Environment names.
    pub fn environments(registry: &'a AssetRegistry) -> Self {
        Self {
            registry,
            kind: StoreKind::Environment,
            fallback_name: "Unknown",
            fallback_id: unknown_id(&registry.environments, "Unknown"),
        }
    }

    /// Name written for ids missing from the store.
    pub const fn fallback_name(&self) -> &'a str {
        self.fallback_name
    }

    /// Id returned for names missing from the store.
    pub const fn fallback_id(&self) -> i32 {
        self.fallback_id
    }
}

fn unknown_id<T>(collection: &hytale_assets::registry::AssetCollection<T>, key: &str) -> i32 {
    collection.id_of(key).unwrap_or(0)
}

impl NameLookup for RegistryNames<'_> {
    fn name_of(&self, id: i32) -> Option<&str> {
        match self.kind {
            StoreKind::Block => self
                .registry
                .block_types
                .get_by_id(id)
                .map(|r| r.key.as_str()),
            StoreKind::Fluid => self.registry.fluids.get_by_id(id).map(|r| r.key.as_str()),
            StoreKind::Environment => self
                .registry
                .environments
                .get_by_id(id)
                .map(|r| r.key.as_str()),
        }
    }

    fn id_of(&self, name: &str) -> Option<i32> {
        match self.kind {
            StoreKind::Block => self.registry.block_types.id_of(name),
            StoreKind::Fluid => self.registry.fluids.id_of(name),
            StoreKind::Environment => self.registry.environments.id_of(name),
        }
    }

    fn fallback_name(&self) -> &str {
        self.fallback_name
    }

    fn fallback_id(&self) -> i32 {
        self.fallback_id
    }
}

// ---------------------------------------------------------------------------
// Chunk BSON codec
// ---------------------------------------------------------------------------

/// BSON chunk codec bound to name/id lookups.
pub struct ChunkCodec<'a> {
    blocks: LookupRef<'a>,
    fluids: LookupRef<'a>,
    environments: LookupRef<'a>,
}

enum LookupRef<'a> {
    Registry(RegistryNames<'a>),
    Borrowed(&'a dyn NameLookup),
}

impl NameLookup for LookupRef<'_> {
    fn name_of(&self, id: i32) -> Option<&str> {
        match self {
            Self::Registry(lookup) => lookup.name_of(id),
            Self::Borrowed(lookup) => lookup.name_of(id),
        }
    }

    fn id_of(&self, name: &str) -> Option<i32> {
        match self {
            Self::Registry(lookup) => lookup.id_of(name),
            Self::Borrowed(lookup) => lookup.id_of(name),
        }
    }
}

impl<'a> ChunkCodec<'a> {
    /// Create a codec backed by the P0 asset registry.
    pub fn new(registry: &'a AssetRegistry) -> Self {
        Self {
            blocks: LookupRef::Registry(RegistryNames::blocks(registry)),
            fluids: LookupRef::Registry(RegistryNames::fluids(registry)),
            environments: LookupRef::Registry(RegistryNames::environments(registry)),
        }
    }

    /// Create a codec from explicit name lookups.
    ///
    /// This is used by tests that decode a Java fixture with the golden
    /// registry ids (the world generator currently resolves its block ids from
    /// the golden registry dump).
    pub fn from_lookups(
        blocks: &'a dyn NameLookup,
        fluids: &'a dyn NameLookup,
        environments: &'a dyn NameLookup,
    ) -> Self {
        Self {
            blocks: LookupRef::Borrowed(blocks),
            fluids: LookupRef::Borrowed(fluids),
            environments: LookupRef::Borrowed(environments),
        }
    }

    /// Encode a runtime column as the Java `ChunkStore` holder document.
    pub fn encode(&self, column: &ChunkColumn) -> Result<Vec<u8>> {
        let document = if let Some(raw) = column.raw_storage_document() {
            self.encode_from_raw(column, raw)?
        } else {
            self.encode_fresh(column)?
        };
        let mut bytes = Vec::new();
        document.to_writer(&mut bytes)?;
        Ok(bytes)
    }

    fn encode_fresh(&self, column: &ChunkColumn) -> Result<Document> {
        let mut sections = Vec::with_capacity(SECTION_COUNT);
        let sparse_legacy_sections = column.heightmap().is_tree()
            || column
                .section_ys()
                .any(|section_y| section_y < 0 || section_y >= SECTION_COUNT as i32);
        for index in 0..SECTION_COUNT {
            let section_y = index as i32;
            if sparse_legacy_sections
                && column.section_at(section_y).is_none()
                && !column.has_pending_spawn(section_y)
            {
                // Cubic columns only materialize the legacy holders they use;
                // null slots keep the compatibility array shape without
                // creating empty 0..10 sections on reload.
                sections.push(Bson::Null);
                continue;
            }
            let mask = column.section_component_mask(section_y);
            let components =
                self.encode_section_components(column, section_y, Document::new(), mask)?;
            let mut holder = Document::new();
            holder.insert("Components", Bson::Document(components));
            sections.push(Bson::Document(holder));
        }

        let mut block_chunk_data = Vec::with_capacity(1 + column.tint_bytes().len());
        block_chunk_data.push(u8::from(column.needs_physics()));
        block_chunk_data.extend_from_slice(&column.tint_bytes());

        let mut column_component = Document::new();
        column_component.insert("Sections", Bson::Array(sections));
        let mut cubic_sections = Document::new();
        let dynamic_ys: Vec<i32> = column
            .section_ys()
            .filter(|section_y| *section_y < 0 || *section_y >= SECTION_COUNT as i32)
            .collect();
        for section_y in dynamic_ys {
            let mask = column.section_component_mask(section_y);
            let components =
                self.encode_section_components(column, section_y, Document::new(), mask)?;
            let mut holder = Document::new();
            holder.insert("Components", Bson::Document(components));
            cubic_sections.insert(section_y.to_string(), Bson::Document(holder));
        }
        if !cubic_sections.is_empty() {
            column_component.insert("CubicSections", Bson::Document(cubic_sections));
        }

        let mut chunk_components = Document::new();
        chunk_components.insert("WorldChunk", Bson::Document(Document::new()));
        chunk_components.insert(
            "BlockChunk",
            Bson::Document(versioned_bytes(BLOCK_CHUNK_VERSION, block_chunk_data)),
        );
        chunk_components.insert("ChunkColumn", Bson::Document(column_component));
        chunk_components.insert(
            "HeightmapColumn",
            Bson::Document({
                let mut document = Document::new();
                document.insert(
                    "Heightmap",
                    Bson::Document(encode_heightmap(None, column.heightmap())?),
                );
                document
            }),
        );

        let mut document = Document::new();
        document.insert("Components", Bson::Document(chunk_components));
        Ok(document)
    }

    fn encode_from_raw(&self, column: &ChunkColumn, raw: &Document) -> Result<Document> {
        let mut document = raw.clone();
        let Some(Bson::Document(components)) = document.get_mut("Components") else {
            return Err(ChunkStorageError::InvalidDocument(
                "chunk.Components is missing or not a document".to_string(),
            ));
        };

        if !components.contains_key("WorldChunk") {
            components.insert("WorldChunk", Bson::Document(Document::new()));
        }

        let mut block_chunk_data = Vec::with_capacity(1 + column.tint_bytes().len());
        block_chunk_data.push(u8::from(column.needs_physics()));
        block_chunk_data.extend_from_slice(&column.tint_bytes());
        upsert_versioned_bytes(
            components,
            "BlockChunk",
            BLOCK_CHUNK_VERSION,
            block_chunk_data,
        );

        let mut column_component = components
            .get("ChunkColumn")
            .and_then(Bson::as_document)
            .cloned()
            .unwrap_or_default();
        let mut sections = column_component
            .get("Sections")
            .and_then(Bson::as_array)
            .cloned()
            .unwrap_or_default();
        while sections.len() < SECTION_COUNT {
            sections.push(Bson::Null);
        }
        for index in 0..SECTION_COUNT {
            let section_y = index as i32;
            let mask = column.section_component_mask(section_y);
            let section = column.section_at(section_y);
            let effective_mask = if mask == 0 && section.is_some() {
                SECTION_COMPONENTS_LEGACY
            } else {
                mask
            };
            if effective_mask == 0 && section.is_none() && !column.has_pending_spawn(section_y) {
                // Preserve the opaque/raw section holder exactly (including null).
                continue;
            }
            let entry = sections.get(index).cloned().unwrap_or(Bson::Null);
            let (mut holder, existing_components) = match entry {
                Bson::Document(holder) => {
                    let components = holder
                        .get("Components")
                        .and_then(Bson::as_document)
                        .cloned()
                        .unwrap_or_default();
                    (holder, components)
                }
                Bson::Null => (Document::new(), Document::new()),
                _ => {
                    return Err(ChunkStorageError::InvalidDocument(format!(
                        "ChunkColumn.Sections[{index}] is neither a holder document nor null"
                    )))
                }
            };
            let updated = self.encode_section_components(
                column,
                section_y,
                existing_components,
                effective_mask,
            )?;
            holder.insert("Components", Bson::Document(updated));
            sections[index] = Bson::Document(holder);
        }
        column_component.insert("Sections", Bson::Array(sections));

        let had_cubic_sections = column_component.contains_key("CubicSections");
        let mut cubic_sections = column_component
            .get("CubicSections")
            .and_then(Bson::as_document)
            .cloned()
            .unwrap_or_default();
        let dynamic_ys: Vec<i32> = column
            .section_ys()
            .filter(|section_y| *section_y < 0 || *section_y >= SECTION_COUNT as i32)
            .collect();
        for section_y in dynamic_ys {
            let mask = column.section_component_mask(section_y);
            let effective_mask = if mask == 0 && column.section_at(section_y).is_some() {
                SECTION_COMPONENTS_LEGACY
            } else {
                mask
            };
            let key = section_y.to_string();
            let (mut holder, existing_components) = match cubic_sections.get(&key).cloned() {
                Some(Bson::Document(holder)) => {
                    let components = holder
                        .get("Components")
                        .and_then(Bson::as_document)
                        .cloned()
                        .unwrap_or_default();
                    (holder, components)
                }
                Some(Bson::Null) | None => (Document::new(), Document::new()),
                Some(_) => {
                    return Err(ChunkStorageError::InvalidDocument(format!(
                        "ChunkColumn.CubicSections[{key}] is neither a holder document nor null"
                    )))
                }
            };
            let updated = self.encode_section_components(
                column,
                section_y,
                existing_components,
                effective_mask,
            )?;
            holder.insert("Components", Bson::Document(updated));
            cubic_sections.insert(key, Bson::Document(holder));
        }
        if !cubic_sections.is_empty() || had_cubic_sections {
            column_component.insert("CubicSections", Bson::Document(cubic_sections));
        }
        components.insert("ChunkColumn", Bson::Document(column_component));

        if let Some(mut heightmap_column) = components
            .get("HeightmapColumn")
            .and_then(Bson::as_document)
            .cloned()
        {
            let raw_heightmap = heightmap_column
                .get("Heightmap")
                .and_then(Bson::as_document);
            let heightmap = encode_heightmap(raw_heightmap, column.heightmap())?;
            heightmap_column.insert("Heightmap", Bson::Document(heightmap));
            components.insert("HeightmapColumn", Bson::Document(heightmap_column));
        }

        for key in column.migrated_legacy_keys() {
            components.remove(key);
        }
        Ok(document)
    }

    fn encode_section_components(
        &self,
        column: &ChunkColumn,
        section_y: i32,
        mut components: Document,
        mask: u8,
    ) -> Result<Document> {
        let block_names = &self.blocks;
        let fluid_names = &self.fluids;
        let environment_names = &self.environments;

        match column.section_at(section_y) {
            Some(section) => {
                if mask & SECTION_COMPONENT_BLOCK != 0 {
                    let data = section.block.serialize_with_keys(
                        &NamedKey::new(
                            block_names,
                            block_names.fallback_name(),
                            block_names.fallback_id(),
                        ),
                        &crate::chunk::palette::ShortKey,
                        &crate::chunk::palette::ByteKey,
                    )?;
                    upsert_versioned_bytes(&mut components, "Block", BLOCK_SECTION_VERSION, data);
                }
                if mask & SECTION_COMPONENT_FLUID != 0 {
                    let data = section.fluid.serialize_with_key(&NamedKey::new(
                        fluid_names,
                        fluid_names.fallback_name(),
                        fluid_names.fallback_id(),
                    ))?;
                    upsert_plain_bytes(&mut components, "Fluid", data);
                }
                if mask & SECTION_COMPONENT_ENVIRONMENT != 0 {
                    let data = section.environment.serialize_with_lookup(
                        environment_names,
                        environment_names.fallback_name(),
                    )?;
                    upsert_plain_bytes(&mut components, "Environment", data);
                }
                if mask & SECTION_COMPONENT_HEALTH != 0 || !section.health.is_empty() {
                    components.insert(
                        "BlockHealthSection",
                        Bson::Document(section.health.encode_bson()),
                    );
                }
            }
            None => {
                if mask & SECTION_COMPONENT_BLOCK != 0 {
                    let data = BlockSection::new().serialize_with_keys(
                        &crate::chunk::palette::ShortKey,
                        &crate::chunk::palette::ShortKey,
                        &crate::chunk::palette::ByteKey,
                    )?;
                    upsert_versioned_bytes(&mut components, "Block", BLOCK_SECTION_VERSION, data);
                }
                if mask & SECTION_COMPONENT_FLUID != 0 {
                    let data = FluidSection::new().serialize()?;
                    upsert_plain_bytes(&mut components, "Fluid", data);
                }
                if mask & SECTION_COMPONENT_ENVIRONMENT != 0 {
                    let data = EnvironmentSection::uniform(0).serialize_with_lookup(
                        environment_names,
                        environment_names.fallback_name(),
                    )?;
                    upsert_plain_bytes(&mut components, "Environment", data);
                }
            }
        }
        if column.has_pending_spawn(section_y) {
            if !components.contains_key("PendingSpawn") {
                components.insert("PendingSpawn", Bson::Document(Document::new()));
            }
        } else {
            components.remove("PendingSpawn");
        }
        Ok(components)
    }

    /// Decode a Java `ChunkStore` holder document at `(0, 0)`.
    ///
    /// The BSON document does not carry chunk coordinates (Java passes them to
    /// `BufferChunkLoader` separately); use [`Self::decode_at`] when loading a
    /// real chunk.
    pub fn decode(&self, bytes: &[u8]) -> Result<ChunkColumn> {
        self.decode_at(bytes, 0, 0)
    }

    /// Decode a Java `ChunkStore` holder document for chunk `(x, z)`.
    pub fn decode_at(&self, bytes: &[u8], x: i32, z: i32) -> Result<ChunkColumn> {
        let document = Document::from_reader(bytes)?;
        let components = component_map(&document, "chunk")?;
        let block_names = &self.blocks;
        let fluid_names = &self.fluids;
        let environment_names = &self.environments;

        let mut column = ChunkColumn::new(x, z);
        column.flags_mut().on_disk = true;
        column.set_raw_document(document.clone());
        column.clear_section_component_masks();

        if let Ok(block_chunk) = components.get_document("BlockChunk") {
            let data = component_bytes_field(block_chunk, "BlockChunk", "Data")?;
            if data.is_empty() {
                return Err(ChunkStorageError::InvalidDocument(
                    "BlockChunk.Data is empty".to_string(),
                ));
            }
            column.set_needs_physics(data[0] != 0);
            let tint = TintPalette::deserialize(&data[1..]).ok_or_else(|| {
                ChunkStorageError::InvalidDocument("invalid BlockChunk tint palette".to_string())
            })?;
            column.set_tint_palette(tint);
        }

        if let Ok(column_component) = components.get_document("ChunkColumn") {
            if let Some(Bson::Array(section_values)) = column_component.get("Sections") {
                for (section_index, value) in section_values.iter().enumerate() {
                    let Bson::Document(holder) = value else {
                        continue;
                    };
                    decode_section_holder(
                        &mut column,
                        holder,
                        section_index as i32,
                        block_names,
                        fluid_names,
                        environment_names,
                    )?;
                }
            }
            if let Some(Bson::Document(cubic_sections)) = column_component.get("CubicSections") {
                for (key, value) in cubic_sections {
                    let section_y: i32 = key.parse().map_err(|_| {
                        ChunkStorageError::InvalidDocument(format!(
                            "ChunkColumn.CubicSections key is not an integer: {key}"
                        ))
                    })?;
                    if let Bson::Document(holder) = value {
                        decode_section_holder(
                            &mut column,
                            holder,
                            section_y,
                            block_names,
                            fluid_names,
                            environment_names,
                        )?;
                    } else if !matches!(value, Bson::Null) {
                        return Err(ChunkStorageError::InvalidDocument(format!(
                            "ChunkColumn.CubicSections[{key}] is neither a holder document nor null"
                        )));
                    }
                }
            }
        }

        if let Ok(heightmap_column) = components.get_document("HeightmapColumn") {
            if let Some(Bson::Document(heightmap)) = heightmap_column.get("Heightmap") {
                column.set_heightmap(decode_heightmap(heightmap)?);
            }
        }

        let mut raw_document = document.clone();
        let mut legacy_migrated = false;

        if components.contains_key("BlockHealthChunk") {
            if let Ok(legacy) = components.get_document("BlockHealthChunk") {
                if let Some(Bson::Binary(data)) = legacy.get("Data") {
                    migrate_legacy_block_health(&mut column, &data.bytes)?;
                }
            }
            column.mark_legacy_migrated("BlockHealthChunk");
            legacy_migrated = true;
        }

        if components.contains_key("EnvironmentChunk") {
            migrate_legacy_environment(&mut column, components, environment_names)?;
            column.mark_legacy_migrated("EnvironmentChunk");
            legacy_migrated = true;
        }
        if components.contains_key("EntityChunk") {
            let Some(Bson::Document(root_components)) = raw_document.get_mut("Components") else {
                return Err(ChunkStorageError::InvalidDocument(
                    "chunk.Components is missing".to_string(),
                ));
            };
            migrate_legacy_entities(root_components)?;
            column.mark_legacy_migrated("EntityChunk");
            legacy_migrated = true;
        }
        if components.contains_key("BlockComponentChunk") {
            let Some(Bson::Document(root_components)) = raw_document.get_mut("Components") else {
                return Err(ChunkStorageError::InvalidDocument(
                    "chunk.Components is missing".to_string(),
                ));
            };
            migrate_legacy_block_components(root_components)?;
            column.mark_legacy_migrated("BlockComponentChunk");
            legacy_migrated = true;
        }
        if legacy_migrated {
            column.flags_mut().needs_format_rewrite = true;
        }
        column.set_raw_document(raw_document);
        Ok(column)
    }
}

fn decode_section_holder(
    column: &mut ChunkColumn,
    holder: &Document,
    section_y: i32,
    block_names: &dyn NameLookup,
    fluid_names: &dyn NameLookup,
    environment_names: &dyn NameLookup,
) -> Result<()> {
    let section_components = component_map(holder, "section")?;
    let mut mask = 0u8;
    if section_components.contains_key("Block") {
        mask |= SECTION_COMPONENT_BLOCK;
    }
    if section_components.contains_key("Fluid") {
        mask |= SECTION_COMPONENT_FLUID;
    }
    if section_components.contains_key("Environment") {
        mask |= SECTION_COMPONENT_ENVIRONMENT;
    }
    if section_components.contains_key("BlockHealthSection") {
        mask |= SECTION_COMPONENT_HEALTH;
    }
    column.set_section_component_mask(section_y, mask);
    if section_components.contains_key("PendingSpawn") {
        column.mark_pending_spawn(section_y);
    }
    if mask == 0 {
        return Ok(());
    }

    let section = column.ensure_section_at_raw(section_y);
    if let Ok(block) = section_components.get_document("Block") {
        require_version(block, "Block", 6)?;
        let data = component_bytes_field(block, "Block", "Data")?;
        section.block = BlockSection::deserialize_with_keys(
            data,
            &NamedKey::new(
                block_names,
                block_names.fallback_name(),
                block_names.fallback_id(),
            ),
            &crate::chunk::palette::ShortKey,
            &crate::chunk::palette::ByteKey,
        )?;
    }

    if let Ok(fluid) = section_components.get_document("Fluid") {
        let data = component_bytes_field(fluid, "Fluid", "Data")?;
        section.fluid = FluidSection::deserialize_with_key(
            data,
            &NamedKey::new(
                fluid_names,
                fluid_names.fallback_name(),
                fluid_names.fallback_id(),
            ),
        )?;
    }

    if let Ok(environment) = section_components.get_document("Environment") {
        let data = component_bytes_field(environment, "Environment", "Data")?;
        section.environment = EnvironmentSection::deserialize_with_lookup(
            data,
            environment_names,
            environment_names.fallback_id(),
        )?;
    }

    if let Ok(health) = section_components.get_document("BlockHealthSection") {
        section.health = BlockHealthSection::decode_bson(health)?;
    }
    Ok(())
}

fn upsert_versioned_bytes(components: &mut Document, key: &str, version: i32, data: Vec<u8>) {
    let mut document = components
        .get(key)
        .and_then(Bson::as_document)
        .cloned()
        .unwrap_or_default();
    document.insert("Data", Bson::Binary(binary(data)));
    document.insert("Version", Bson::Int32(version));
    components.insert(key, Bson::Document(document));
}

fn upsert_plain_bytes(components: &mut Document, key: &str, data: Vec<u8>) {
    let mut document = components
        .get(key)
        .and_then(Bson::as_document)
        .cloned()
        .unwrap_or_default();
    document.insert("Data", Bson::Binary(binary(data)));
    components.insert(key, Bson::Document(document));
}

const LEGACY_HEIGHT_MASK: i32 = 511;

#[derive(Debug, Clone)]
struct LegacyEnvironmentColumn {
    max_ys: Vec<i32>,
    values: Vec<i32>,
}

impl LegacyEnvironmentColumn {
    fn index_of(&self, y: i32) -> usize {
        let n = self.max_ys.len();
        if n == 0 {
            return 0;
        }
        let mut left = 0isize;
        let mut right = n as isize - 1;
        let mut found = n as isize;
        while left <= right {
            let mid = (left + right) / 2;
            if self.max_ys[mid as usize] < y {
                left = mid + 1;
            } else {
                found = mid;
                right = mid - 1;
            }
        }
        found as usize
    }
}

fn read_legacy_u16(bytes: &[u8], offset: usize) -> Result<u16> {
    let slice = bytes.get(offset..offset + 2).ok_or_else(|| {
        ChunkStorageError::InvalidDocument("legacy chunk payload is truncated".to_string())
    })?;
    Ok(u16::from_be_bytes(
        slice.try_into().expect("two-byte slice"),
    ))
}

fn parse_legacy_environment_columns(
    bytes: &[u8],
    lookup: &dyn NameLookup,
) -> Result<Vec<LegacyEnvironmentColumn>> {
    let mut offset = 0usize;
    let mapping_count = read_be_i32(bytes, offset)?;
    offset += 4;
    if mapping_count < 0 || mapping_count as usize > bytes.len() / 6 {
        return Err(ChunkStorageError::InvalidDocument(
            "legacy EnvironmentChunk mapping count is invalid".to_string(),
        ));
    }
    let mut mapping = BTreeMap::new();
    for _ in 0..mapping_count {
        let serial_id = read_be_i32(bytes, offset)?;
        offset += 4;
        let length = read_legacy_u16(bytes, offset)? as usize;
        offset += 2;
        let name_bytes = bytes.get(offset..offset + length).ok_or_else(|| {
            ChunkStorageError::InvalidDocument(
                "legacy EnvironmentChunk environment name is truncated".to_string(),
            )
        })?;
        offset += length;
        let name = std::str::from_utf8(name_bytes).map_err(|_| {
            ChunkStorageError::InvalidDocument(
                "legacy EnvironmentChunk environment name is not UTF-8".to_string(),
            )
        })?;
        let environment_id = lookup.id_of(name).unwrap_or(lookup.fallback_id());
        mapping.insert(serial_id, environment_id);
    }

    let mut columns = Vec::with_capacity(COLUMN_COUNT);
    for _ in 0..COLUMN_COUNT {
        let run_count = read_be_i32(bytes, offset)?;
        offset += 4;
        if run_count < 0 || run_count as usize > bytes.len().saturating_sub(offset) / 8 {
            return Err(ChunkStorageError::InvalidDocument(
                "legacy EnvironmentChunk run count is invalid".to_string(),
            ));
        }
        let mut max_ys = Vec::with_capacity(run_count as usize);
        for _ in 0..run_count {
            max_ys.push(read_be_i32(bytes, offset)?);
            offset += 4;
        }
        let mut values = Vec::with_capacity(run_count as usize + 1);
        for _ in 0..=run_count {
            let serial_id = read_be_i32(bytes, offset)?;
            offset += 4;
            values.push(mapping.get(&serial_id).copied().unwrap_or(0));
        }
        columns.push(LegacyEnvironmentColumn { max_ys, values });
    }
    Ok(columns)
}

fn slice_legacy_environment(
    columns: &[LegacyEnvironmentColumn],
    section_index: usize,
) -> EnvironmentSection {
    let mut section = EnvironmentSection::new();
    let base_y = section_index as i32 * SIZE;
    let top_y = base_y + SIZE - 1;
    for (column_index, column) in columns.iter().enumerate() {
        let column_index = column_index as i32;
        let x = column_index & SIZE_MASK;
        let z = (column_index >> BITS) & SIZE_MASK;
        let mut previous = -1i32;
        let mut run = column.index_of(base_y);
        while run < column.values.len() && previous < SIZE - 1 {
            let max_y = column.max_ys.get(run).copied().unwrap_or(i32::MAX);
            let local_max = if max_y >= top_y {
                SIZE - 1
            } else if max_y < base_y {
                run += 1;
                continue;
            } else {
                max_y - base_y
            };
            if local_max <= previous {
                run += 1;
                continue;
            }
            let value = column.values[run];
            for y in (previous + 1)..=local_max {
                section.set(x, y, z, value);
            }
            previous = local_max;
            run += 1;
        }
        if previous < SIZE - 1 {
            let value = column.values.last().copied().unwrap_or(0);
            for y in (previous + 1)..SIZE {
                section.set(x, y, z, value);
            }
        }
    }
    section
}

fn migrate_legacy_environment(
    column: &mut ChunkColumn,
    root_components: &Document,
    lookup: &dyn NameLookup,
) -> Result<()> {
    let Some(Bson::Document(component)) = root_components.get("EnvironmentChunk") else {
        return Ok(());
    };
    let data = component_bytes_field(component, "EnvironmentChunk", "Data")?;
    let columns = parse_legacy_environment_columns(data, lookup)?;
    for section_index in 0..SECTION_COUNT {
        let section_y = section_index as i32;
        let existing_mask = column.section_component_mask(section_y);
        if existing_mask & SECTION_COMPONENT_ENVIRONMENT != 0 {
            continue;
        }
        let environment = slice_legacy_environment(&columns, section_index);
        let section = column.ensure_section_at_raw(section_y);
        section.environment = environment;
        column.set_section_component_mask(section_y, existing_mask | SECTION_COMPONENT_ENVIRONMENT);
    }
    Ok(())
}

fn bson_as_f64(value: &Bson) -> Option<f64> {
    match value {
        Bson::Double(value) => Some(*value),
        Bson::Int32(value) => Some(f64::from(*value)),
        Bson::Int64(value) => Some(*value as f64),
        _ => None,
    }
}

fn entity_section_y(holder: &Document) -> i32 {
    let y = holder
        .get("Components")
        .and_then(Bson::as_document)
        .and_then(|components| components.get("Transform"))
        .and_then(Bson::as_document)
        .and_then(|transform| transform.get("Position"))
        .and_then(Bson::as_document)
        .and_then(|position| position.get("Y"))
        .and_then(bson_as_f64);
    match y {
        Some(y) => (y.floor() as i32) >> BITS,
        None => 0,
    }
}

fn entity_uuid_key(holder: &Document) -> Vec<u8> {
    if let Some(Bson::Binary(binary)) = holder
        .get("Components")
        .and_then(Bson::as_document)
        .and_then(|components| components.get("UUID"))
        .and_then(Bson::as_document)
        .and_then(|uuid| uuid.get("UUID"))
    {
        if binary.bytes.len() == 16 {
            let mut key = Vec::with_capacity(17);
            key.push(0);
            key.extend_from_slice(&binary.bytes);
            return key;
        }
    }
    let mut bytes = Vec::new();
    if holder.to_writer(&mut bytes).is_err() {
        bytes = format!("{holder:?}").into_bytes();
    }
    let mut h1 = 0xcbf29ce484222325u64;
    let mut h2 = 0x9e3779b97f4a7c15u64;
    for (index, byte) in bytes.iter().enumerate() {
        h1 = (h1 ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
        h2 = (h2 ^ u64::from(*byte) ^ index as u64).wrapping_mul(0x9e3779b185ebca87);
    }
    let mut key = Vec::with_capacity(17);
    key.push(1);
    key.extend_from_slice(&h1.to_be_bytes());
    key.extend_from_slice(&h2.to_be_bytes());
    key
}

fn get_raw_section_components(components: &Document, section_index: usize) -> Result<Document> {
    let column = match components.get("ChunkColumn") {
        Some(Bson::Document(column)) => column,
        Some(_) => {
            return Err(ChunkStorageError::InvalidDocument(
                "ChunkColumn is not a document".to_string(),
            ))
        }
        None => return Ok(Document::new()),
    };
    let sections = match column.get("Sections") {
        Some(Bson::Array(sections)) => sections,
        Some(_) => {
            return Err(ChunkStorageError::InvalidDocument(
                "ChunkColumn.Sections is not an array".to_string(),
            ))
        }
        None => return Ok(Document::new()),
    };
    match sections.get(section_index) {
        Some(Bson::Document(holder)) => match holder.get("Components") {
            Some(Bson::Document(components)) => Ok(components.clone()),
            Some(_) => Err(ChunkStorageError::InvalidDocument(
                "section.Components is not a document".to_string(),
            )),
            None => Ok(Document::new()),
        },
        Some(Bson::Null) | None => Ok(Document::new()),
        Some(_) => Err(ChunkStorageError::InvalidDocument(
            "ChunkColumn.Sections entry is neither a holder document nor null".to_string(),
        )),
    }
}

fn set_raw_section_components(
    components: &mut Document,
    section_index: usize,
    components_doc: Document,
) -> Result<()> {
    if !components.contains_key("ChunkColumn") {
        components.insert("ChunkColumn", Bson::Document(Document::new()));
    }
    let Some(Bson::Document(column)) = components.get_mut("ChunkColumn") else {
        return Err(ChunkStorageError::InvalidDocument(
            "ChunkColumn is not a document".to_string(),
        ));
    };
    if !column.contains_key("Sections") {
        column.insert("Sections", Bson::Array(Vec::new()));
    }
    let Some(Bson::Array(sections)) = column.get_mut("Sections") else {
        return Err(ChunkStorageError::InvalidDocument(
            "ChunkColumn.Sections is not an array".to_string(),
        ));
    };
    while sections.len() <= section_index {
        sections.push(Bson::Null);
    }
    if matches!(sections[section_index], Bson::Null) {
        sections[section_index] = Bson::Document(Document::new());
    }
    let Some(Bson::Document(holder)) = sections.get_mut(section_index) else {
        return Err(ChunkStorageError::InvalidDocument(
            "ChunkColumn.Sections entry is neither a holder document nor null".to_string(),
        ));
    };
    holder.insert("Components", Bson::Document(components_doc));
    Ok(())
}

fn migrate_legacy_entities(root_components: &mut Document) -> Result<()> {
    let Some(Bson::Document(component)) = root_components.get("EntityChunk").cloned() else {
        return Ok(());
    };
    let entities = match component.get("Entities") {
        Some(Bson::Array(entities)) => entities.clone(),
        Some(Bson::Null) | None => Vec::new(),
        Some(_) => {
            return Err(ChunkStorageError::InvalidDocument(
                "EntityChunk.Entities is not an array".to_string(),
            ))
        }
    };
    for entity in entities {
        let Bson::Document(holder) = entity else {
            return Err(ChunkStorageError::InvalidDocument(
                "EntityChunk.Entities contains a non-document holder".to_string(),
            ));
        };
        let section_y = entity_section_y(&holder);
        if !(0..SECTION_COUNT as i32).contains(&section_y) {
            continue;
        }
        let section_index = section_y as usize;
        let mut section_components = get_raw_section_components(root_components, section_index)?;
        let mut entity_component = match section_components.get("Entity") {
            Some(Bson::Document(document)) => document.clone(),
            Some(_) => {
                return Err(ChunkStorageError::InvalidDocument(
                    "section Entity component is not a document".to_string(),
                ))
            }
            None => Document::new(),
        };
        let mut existing = match entity_component.get("Entities") {
            Some(Bson::Array(entities)) => entities.clone(),
            Some(Bson::Null) | None => Vec::new(),
            Some(_) => {
                return Err(ChunkStorageError::InvalidDocument(
                    "section Entity.Entities is not an array".to_string(),
                ))
            }
        };
        let uuid = entity_uuid_key(&holder);
        if existing.iter().any(|value| {
            value
                .as_document()
                .is_some_and(|item| entity_uuid_key(item) == uuid)
        }) {
            continue;
        }
        existing.push(Bson::Document(holder));
        entity_component.insert("Entities", Bson::Array(existing));
        section_components.insert("Entity", Bson::Document(entity_component));
        set_raw_section_components(root_components, section_index, section_components)?;
    }
    Ok(())
}

fn migrate_legacy_block_components(root_components: &mut Document) -> Result<()> {
    let Some(Bson::Document(component)) = root_components.get("BlockComponentChunk").cloned()
    else {
        return Ok(());
    };
    let block_components = match component.get("BlockComponents") {
        Some(Bson::Document(block_components)) => block_components.clone(),
        Some(Bson::Null) | None => Document::new(),
        Some(_) => {
            return Err(ChunkStorageError::InvalidDocument(
                "BlockComponentChunk.BlockComponents is not a document".to_string(),
            ))
        }
    };
    for (key, value) in block_components.iter() {
        let index: i32 = key.parse().map_err(|_| {
            ChunkStorageError::InvalidDocument(format!(
                "BlockComponentChunk index is not an integer: {key}"
            ))
        })?;
        let x = index & SIZE_MASK;
        let y = (index >> (BITS * 2)) & LEGACY_HEIGHT_MASK;
        let z = (index >> BITS) & SIZE_MASK;
        let section_y = y >> BITS;
        if !(0..SECTION_COUNT as i32).contains(&section_y) {
            continue;
        }
        let section_index = section_y as usize;
        let section_block_index = hytale_math::chunk_util::index_block(x, y, z) as u16;
        let block_key = section_block_index.to_string();
        let mut section_components = get_raw_section_components(root_components, section_index)?;
        let mut block_component = match section_components.get("BlockComponent") {
            Some(Bson::Document(document)) => document.clone(),
            Some(_) => {
                return Err(ChunkStorageError::InvalidDocument(
                    "section BlockComponent is not a document".to_string(),
                ))
            }
            None => Document::new(),
        };
        let mut blocks = match block_component.get("Blocks") {
            Some(Bson::Document(blocks)) => blocks.clone(),
            Some(Bson::Null) | None => Document::new(),
            Some(_) => {
                return Err(ChunkStorageError::InvalidDocument(
                    "section BlockComponent.Blocks is not a document".to_string(),
                ))
            }
        };
        if blocks.contains_key(&block_key) {
            continue;
        }
        blocks.insert(block_key, value.clone());
        block_component.insert("Blocks", Bson::Document(blocks));
        section_components.insert("BlockComponent", Bson::Document(block_component));
        set_raw_section_components(root_components, section_index, section_components)?;
    }
    Ok(())
}

fn read_be_i32(bytes: &[u8], offset: usize) -> Result<i32> {
    let slice = bytes.get(offset..offset + 4).ok_or_else(|| {
        ChunkStorageError::InvalidDocument("legacy BlockHealthChunk is truncated".to_string())
    })?;
    Ok(i32::from_be_bytes(slice.try_into().unwrap()))
}

fn read_be_f32(bytes: &[u8], offset: usize) -> Result<f32> {
    Ok(f32::from_bits(read_be_i32(bytes, offset)? as u32))
}

fn read_be_i64(bytes: &[u8], offset: usize) -> Result<i64> {
    let slice = bytes.get(offset..offset + 8).ok_or_else(|| {
        ChunkStorageError::InvalidDocument("legacy BlockHealthChunk is truncated".to_string())
    })?;
    Ok(i64::from_be_bytes(slice.try_into().unwrap()))
}

/// Read the deprecated column-level `BlockHealthChunk` v2 payload and move its
/// absolute entries into the matching section components.
fn migrate_legacy_block_health(column: &mut ChunkColumn, bytes: &[u8]) -> Result<()> {
    if bytes.is_empty() {
        return Ok(());
    }
    let version = bytes[0];
    let mut offset = 1;
    let health_count = read_be_i32(bytes, offset)?;
    offset += 4;
    if health_count < 0 {
        return Err(ChunkStorageError::InvalidDocument(
            "legacy BlockHealthChunk health count is negative".to_string(),
        ));
    }
    for _ in 0..health_count {
        let x = read_be_i32(bytes, offset)?;
        let y = read_be_i32(bytes, offset + 4)?;
        let z = read_be_i32(bytes, offset + 8)?;
        let health = read_be_f32(bytes, offset + 12)?;
        let last_damage_millis = read_be_i64(bytes, offset + 16)?;
        offset += 24;
        column.mark_section_component(y, SECTION_COMPONENT_HEALTH);
        let section = column.ensure_section_raw(y);
        section.health.put_health_if_absent(
            hytale_math::chunk_util::index_block(x & 31, y & 31, z & 31) as u16,
            BlockHealth {
                health,
                last_damage_millis,
            },
        );
    }
    if version > 1 {
        let fragility_count = read_be_i32(bytes, offset)?;
        offset += 4;
        if fragility_count < 0 {
            return Err(ChunkStorageError::InvalidDocument(
                "legacy BlockHealthChunk fragility count is negative".to_string(),
            ));
        }
        for _ in 0..fragility_count {
            let x = read_be_i32(bytes, offset)?;
            let y = read_be_i32(bytes, offset + 4)?;
            let z = read_be_i32(bytes, offset + 8)?;
            let seconds = read_be_f32(bytes, offset + 12)?;
            offset += 16;
            column.mark_section_component(y, SECTION_COMPONENT_HEALTH);
            let section = column.ensure_section_raw(y);
            section.health.put_fragility_if_absent(
                hytale_math::chunk_util::index_block(x & 31, y & 31, z & 31) as u16,
                seconds,
            );
        }
    }
    Ok(())
}

fn versioned_bytes(version: i32, data: Vec<u8>) -> Document {
    let mut document = component_bytes(data);
    document.insert("Version", Bson::Int32(version));
    document
}

fn component_bytes(data: Vec<u8>) -> Document {
    let mut document = Document::new();
    document.insert(
        "Data",
        Bson::Binary(Binary {
            subtype: BinarySubtype::Generic,
            bytes: data,
        }),
    );
    document
}

fn component_map<'a>(document: &'a Document, context: &str) -> Result<&'a Document> {
    match document.get("Components") {
        Some(Bson::Document(components)) => Ok(components),
        Some(_) => Err(ChunkStorageError::InvalidDocument(format!(
            "{context}.Components is not a document"
        ))),
        None => Err(ChunkStorageError::InvalidDocument(format!(
            "{context}.Components is missing"
        ))),
    }
}

fn component_bytes_field<'a>(
    document: &'a Document,
    component: &'static str,
    field: &'static str,
) -> Result<&'a [u8]> {
    match document.get(field) {
        Some(Bson::Binary(binary)) => Ok(&binary.bytes),
        Some(_) => Err(ChunkStorageError::NotBinary { component, field }),
        None => Err(ChunkStorageError::InvalidDocument(format!(
            "{component}.{field} is missing"
        ))),
    }
}

fn require_version(document: &Document, component: &str, minimum: i32) -> Result<()> {
    let version = match document.get("Version") {
        Some(Bson::Int32(version)) => *version,
        Some(Bson::Int64(version)) => *version as i32,
        _ => 0,
    };
    if version < minimum {
        return Err(ChunkStorageError::InvalidDocument(format!(
            "{component} version {version} is older than {minimum}"
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Legacy heightmap
// ---------------------------------------------------------------------------

fn encode_heightmap(raw: Option<&Document>, heightmap: &Heightmap) -> Result<Document> {
    match heightmap {
        Heightmap::Legacy(heights) => {
            let preserve = raw.is_some_and(|document| match document.get("Id") {
                None => true,
                Some(Bson::String(id)) => id.is_empty() || id == "Legacy",
                _ => false,
            });
            let mut document = if preserve {
                raw.expect("checked above").clone()
            } else {
                Document::new()
            };
            document.insert("Id", Bson::String("Legacy".to_string()));
            document.insert("Height", Bson::Binary(binary(legacy_height_bytes(heights))));
            Ok(document)
        }
        Heightmap::Tree(tree) => {
            let preserve = raw.is_some_and(
                |document| matches!(document.get("Id"), Some(Bson::String(id)) if id == "Tree"),
            );
            let mut document = if preserve {
                raw.expect("checked above").clone()
            } else {
                Document::new()
            };
            document.insert("Id", Bson::String("Tree".to_string()));
            document.insert(
                "TopValues",
                Bson::Array(tree.top_values.iter().copied().map(Bson::Int32).collect()),
            );
            document.insert(
                "CollisionTops",
                Bson::Array(
                    tree.collision_tops
                        .iter()
                        .copied()
                        .map(Bson::Int32)
                        .collect(),
                ),
            );
            for (name, values) in [
                ("EstimatedTops", &tree.estimated_tops),
                ("EstimatedCollisionTops", &tree.estimated_collision_tops),
            ] {
                if values.is_empty() {
                    document.remove(name);
                } else {
                    document.insert(
                        name,
                        Bson::Array(values.iter().copied().map(Bson::Int64).collect()),
                    );
                }
            }
            Ok(document)
        }
        Heightmap::Raw(document) => Ok(document.clone()),
    }
}

fn normalize_tree_values(values: &[i32]) -> Vec<i32> {
    let mut normalized = vec![NO_HEIGHT; COLUMN_COUNT];
    let count = values.len().min(COLUMN_COUNT);
    normalized[..count].copy_from_slice(&values[..count]);
    normalized
}

fn normalize_estimate_words(words: &[i64]) -> Vec<i64> {
    let mut normalized: Vec<i64> = words
        .iter()
        .copied()
        .take(COLUMN_COUNT.div_ceil(64))
        .collect();
    while normalized.last() == Some(&0) {
        normalized.pop();
    }
    normalized
}

fn decode_tree_int_array(document: &Document, name: &str) -> Result<Vec<i32>> {
    let Some(Bson::Array(values)) = document.get(name) else {
        return Err(ChunkStorageError::InvalidDocument(format!(
            "Tree heightmap.{name} is missing or not an array"
        )));
    };
    values
        .iter()
        .map(|value| match value {
            Bson::Int32(value) => Ok(*value),
            _ => Err(ChunkStorageError::InvalidDocument(format!(
                "Tree heightmap.{name} contains a non-int32 value"
            ))),
        })
        .collect()
}

fn decode_tree_long_array(document: &Document, name: &str) -> Result<Vec<i64>> {
    match document.get(name) {
        None | Some(Bson::Null) => Ok(Vec::new()),
        Some(Bson::Array(values)) => values
            .iter()
            .map(|value| match value {
                Bson::Int64(value) => Ok(*value),
                _ => Err(ChunkStorageError::InvalidDocument(format!(
                    "Tree heightmap.{name} contains a non-int64 value"
                ))),
            })
            .collect(),
        Some(_) => Err(ChunkStorageError::InvalidDocument(format!(
            "Tree heightmap.{name} is not an array"
        ))),
    }
}

fn decode_tree_heightmap(document: &Document) -> Result<TreeHeightmap> {
    Ok(TreeHeightmap::from_persisted(
        normalize_tree_values(&decode_tree_int_array(document, "TopValues")?),
        normalize_tree_values(&decode_tree_int_array(document, "CollisionTops")?),
        normalize_estimate_words(&decode_tree_long_array(document, "EstimatedTops")?),
        normalize_estimate_words(&decode_tree_long_array(document, "EstimatedCollisionTops")?),
    ))
}

fn decode_heightmap(document: &Document) -> Result<Heightmap> {
    let id = match document.get("Id") {
        Some(Bson::String(id)) => id.as_str(),
        _ => "Legacy",
    };
    match id {
        "Legacy" | "" => {
            let bytes = match document.get("Height") {
                Some(Bson::Binary(binary)) => &binary.bytes,
                Some(_) => {
                    return Err(ChunkStorageError::InvalidDocument(
                        "Heightmap.Height is not binary".to_string(),
                    ))
                }
                None => {
                    return Err(ChunkStorageError::InvalidDocument(
                        "Heightmap.Height is missing".to_string(),
                    ))
                }
            };
            Ok(Heightmap::Legacy(parse_legacy_height_bytes(bytes)?))
        }
        "Tree" => Ok(match decode_tree_heightmap(document) {
            Ok(tree) => Heightmap::Tree(tree),
            Err(_) => Heightmap::Raw(document.clone()),
        }),
        _ => Ok(Heightmap::Raw(document.clone())),
    }
}

/// Serialize a legacy heightmap exactly like `LegacyHeightmap`'s
/// `ShortBytePalette`: little-endian key count, keys, byte length and packed
/// 10-bit internal ids (LSB-first).
fn legacy_height_bytes(heights: &[i32]) -> Vec<u8> {
    const LENGTH: usize = 32 * 32;
    const BITS: usize = 10;
    const PACKED_BYTES: usize = (LENGTH * BITS).div_ceil(8);
    const NULL_KEY: i16 = i16::MIN;

    let mut keys: Vec<i16> = Vec::new();
    let mut internals = Vec::with_capacity(heights.len());
    for &height in heights.iter().take(LENGTH) {
        let key = if height == NO_HEIGHT || height < 0 {
            NULL_KEY
        } else if height >= 320 {
            319
        } else {
            height as i16
        };
        let internal = match keys.iter().position(|candidate| *candidate == key) {
            Some(internal) => internal,
            None => {
                keys.push(key);
                keys.len() - 1
            }
        };
        internals.push(internal as u16);
    }
    internals.resize(LENGTH, 0);
    if keys.is_empty() {
        keys.push(NULL_KEY);
    }

    let mut bytes = Vec::with_capacity(2 + keys.len() * 2 + 4 + PACKED_BYTES);
    bytes.extend_from_slice(&(keys.len() as u16).to_le_bytes());
    for key in &keys {
        bytes.extend_from_slice(&key.to_le_bytes());
    }
    bytes.extend_from_slice(&(PACKED_BYTES as i32).to_le_bytes());

    let mut packed = vec![0u8; PACKED_BYTES];
    for (index, internal) in internals.iter().enumerate() {
        let bit = index * BITS;
        let byte = bit / 8;
        let offset = bit % 8;
        let value = u32::from(*internal);
        packed[byte] |= (value << offset) as u8;
        if offset + BITS > 8 {
            packed[byte + 1] |= (value >> (8 - offset)) as u8;
        }
        if offset + BITS > 16 {
            packed[byte + 2] |= (value >> (16 - offset)) as u8;
        }
    }
    bytes.extend_from_slice(&packed);
    bytes
}

fn parse_legacy_height_bytes(bytes: &[u8]) -> Result<Vec<i32>> {
    const LENGTH: usize = 32 * 32;
    const BITS: usize = 10;
    const NULL_KEY: i16 = i16::MIN;

    if bytes.len() < 6 {
        return Err(ChunkStorageError::InvalidDocument(
            "legacy heightmap is truncated".to_string(),
        ));
    }
    let count = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
    if count == 0 || count > LENGTH {
        return Err(ChunkStorageError::InvalidDocument(
            "legacy heightmap key count is out of range".to_string(),
        ));
    }
    let key_end = 2 + count * 2;
    if bytes.len() < key_end + 4 {
        return Err(ChunkStorageError::InvalidDocument(
            "legacy heightmap is truncated".to_string(),
        ));
    }
    let mut keys = Vec::with_capacity(count);
    for index in 0..count {
        let start = 2 + index * 2;
        keys.push(i16::from_le_bytes([bytes[start], bytes[start + 1]]));
    }
    let packed_len = i32::from_le_bytes(bytes[key_end..key_end + 4].try_into().unwrap()) as usize;
    let packed_start = key_end + 4;
    if bytes.len() < packed_start + packed_len {
        return Err(ChunkStorageError::InvalidDocument(
            "legacy heightmap packed array is truncated".to_string(),
        ));
    }
    let packed = &bytes[packed_start..packed_start + packed_len];
    let mut heights = vec![NO_HEIGHT; LENGTH];
    for (index, height) in heights.iter_mut().enumerate() {
        let bit = index * BITS;
        let byte = bit / 8;
        let offset = bit % 8;
        if byte >= packed.len() {
            break;
        }
        let mut accumulator = 0u32;
        for shift in 0..3 {
            if let Some(value) = packed.get(byte + shift) {
                accumulator |= u32::from(*value) << (shift * 8);
            }
        }
        let internal = ((accumulator >> offset) & ((1 << BITS) - 1)) as usize;
        let key = *keys.get(internal).ok_or_else(|| {
            ChunkStorageError::InvalidDocument(
                "legacy heightmap internal id out of range".to_string(),
            )
        })?;
        *height = if key == NULL_KEY {
            NO_HEIGHT
        } else {
            i32::from(key)
        };
    }
    Ok(heights)
}

fn binary(bytes: Vec<u8>) -> Binary {
    Binary {
        subtype: BinarySubtype::Generic,
        bytes,
    }
}

// ---------------------------------------------------------------------------
// Region files
// ---------------------------------------------------------------------------

/// Region-file coordinates for a chunk.
pub const fn region_coords(chunk_x: i32, chunk_z: i32) -> (i32, i32) {
    (chunk_x >> BITS, chunk_z >> BITS)
}

/// Blob index of a chunk inside its region (`ChunkUtil.indexColumn`).
pub const fn chunk_blob_index(chunk_x: i32, chunk_z: i32) -> u32 {
    ((chunk_z & SIZE_MASK) << BITS | (chunk_x & SIZE_MASK)) as u32
}

/// Region file name (`<regionX>.<regionZ>.region.bin`).
pub fn region_file_name(region_x: i32, region_z: i32) -> String {
    format!("{region_x}.{region_z}.region.bin")
}

/// Parse `<regionX>.<regionZ>.region.bin` (`Java fromFileName`).
pub fn parse_region_file_name(name: &str) -> Option<(i32, i32)> {
    let mut parts = name.split('.');
    let region_x = parts.next()?.parse().ok()?;
    let region_z = parts.next()?.parse().ok()?;
    if parts.next()? != "region" || parts.next()? != "bin" || parts.next().is_some() {
        return None;
    }
    Some((region_x, region_z))
}

/// Path of the region file that owns `(chunk_x, chunk_z)` inside a world save
/// directory.
pub fn region_path(save_path: &Path, chunk_x: i32, chunk_z: i32) -> PathBuf {
    let (region_x, region_z) = region_coords(chunk_x, chunk_z);
    save_path
        .join("chunks")
        .join(region_file_name(region_x, region_z))
}

/// One Java region file (`IndexedStorageFile` with 1024 blobs).
pub struct RegionFile {
    file: IndexedStorageFile,
}

impl RegionFile {
    /// Open an existing region file, or create it when it is missing.
    pub fn open(path: &Path) -> Result<Self> {
        let file = if path.exists() {
            IndexedStorageFile::open(path, false)?
        } else {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            IndexedStorageFile::create(path, REGION_BLOB_COUNT, REGION_SEGMENT_SIZE)?
        };
        Ok(Self { file })
    }

    /// Open an existing region file read-only.
    pub fn open_read_only(path: &Path) -> Result<Self> {
        Ok(Self {
            file: IndexedStorageFile::open(path, true)?,
        })
    }

    /// Open the region file for a chunk inside a world save directory.
    pub fn open_for_chunk(save_path: &Path, chunk_x: i32, chunk_z: i32) -> Result<Self> {
        Self::open(&region_path(save_path, chunk_x, chunk_z))
    }

    /// Read a chunk document, or `None` when the slot is empty.
    pub fn read_chunk(&mut self, chunk_x: i32, chunk_z: i32) -> Result<Option<Vec<u8>>> {
        Ok(self.file.read_blob(chunk_blob_index(chunk_x, chunk_z))?)
    }

    /// Write a chunk document.
    pub fn write_chunk(&mut self, chunk_x: i32, chunk_z: i32, data: &[u8]) -> Result<()> {
        self.file
            .write_blob(chunk_blob_index(chunk_x, chunk_z), data)?;
        Ok(())
    }

    /// Remove a chunk document.
    pub fn remove_chunk(&mut self, chunk_x: i32, chunk_z: i32) -> Result<()> {
        self.file.remove_blob(chunk_blob_index(chunk_x, chunk_z))?;
        Ok(())
    }

    /// Flush the underlying file.
    pub fn flush(&mut self) -> Result<()> {
        self.file.flush()?;
        Ok(())
    }

    /// Blob indexes present in the region.
    pub fn keys(&self) -> Vec<u32> {
        self.file.keys()
    }

    /// Chunk x coordinate from a blob index inside this region.
    pub const fn x_from_index(index: u32) -> i32 {
        (index as i32) & SIZE_MASK
    }

    /// Chunk z coordinate from a blob index inside this region.
    pub const fn z_from_index(index: u32) -> i32 {
        ((index as i32) >> BITS) & SIZE_MASK
    }
}

/// Number of chunks per region edge (32).
pub const REGION_SIZE: i32 = SIZE;

#[cfg(test)]
mod tests {
    use super::*;

    struct TestNames;

    impl NameLookup for TestNames {
        fn name_of(&self, id: i32) -> Option<&str> {
            Some(Box::leak(format!("id_{id}").into_boxed_str()))
        }

        fn id_of(&self, name: &str) -> Option<i32> {
            name.strip_prefix("id_")?.parse().ok()
        }
    }

    #[test]
    fn legacy_heightmap_round_trips_all_columns() {
        let mut heights = vec![NO_HEIGHT; 32 * 32];
        for (index, height) in heights.iter_mut().enumerate() {
            *height = (index % 320) as i32;
        }
        heights[31] = NO_HEIGHT;
        heights[1023] = 127;
        let bytes = legacy_height_bytes(&heights);
        let decoded = parse_legacy_height_bytes(&bytes).expect("parse the heightmap");
        assert_eq!(decoded, heights);
    }

    #[test]
    fn chunk_document_round_trips_named_palettes_without_assets() {
        let mut column = ChunkColumn::new(3, -4);
        let section = column.ensure_section(32);
        section
            .block
            .set_block(0, 0, 0, 7, 3, 5)
            .expect("set a block");
        section.block.set_ticking(0, true);
        section.fluid.set_fluid(0, 9, 4).expect("set fluid");
        section.environment.set(1, 1, 1, 11);
        column.set_tint(2, 3, 0x1122_3344);
        column.set_needs_physics(false);
        let mut heights = vec![NO_HEIGHT; 32 * 32];
        heights[0] = 0;
        heights[1023] = 127;
        column.set_heightmap(Heightmap::Legacy(heights.clone()));

        let names = TestNames;
        let codec = ChunkCodec::from_lookups(&names, &names, &names);
        let bytes = codec.encode(&column).expect("encode");
        let decoded = codec.decode_at(&bytes, 3, -4).expect("decode");

        assert_eq!(decoded.x(), 3);
        assert_eq!(decoded.z(), -4);
        assert_eq!(decoded.get_block(0, 32, 0), 7);
        assert_eq!(decoded.get_filler(0, 32, 0), 5);
        assert_eq!(decoded.get_rotation(0, 32, 0), 3);
        assert_eq!(decoded.get_fluid_id(0, 32, 0), 9);
        assert_eq!(decoded.get_fluid_level(0, 32, 0), 4);
        assert_eq!(decoded.get_environment(1, 33, 1), 11);
        assert_eq!(decoded.tint(2, 3), 0x1122_3344);
        assert_eq!(decoded.heightmap(), &Heightmap::Legacy(heights));
        assert!(!decoded.needs_physics());
        assert!(decoded.section(32).is_some_and(|s| s.block.is_ticking(0)));
    }

    #[test]
    fn region_index_and_name_match_java() {
        assert_eq!(region_coords(0, 0), (0, 0));
        assert_eq!(region_coords(4, -5), (0, -1));
        assert_eq!(region_coords(63, 63), (1, 1));
        assert_eq!(chunk_blob_index(0, 0), 0);
        assert_eq!(chunk_blob_index(4, -5), (27 << 5) | 4);
        assert_eq!(region_file_name(0, -1), "0.-1.region.bin");
        assert_eq!(RegionFile::x_from_index(868), 4);
        assert_eq!(RegionFile::z_from_index(868), 27);
    }
}
