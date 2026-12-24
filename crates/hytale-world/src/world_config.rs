//! Per-world `config.json` (`WorldConfig`) load and save.
//!
//! Java stores the world configuration next to the chunk regions as a BSON
//! document written in strict extended JSON (`BsonUtil.writeDocument` plus the
//! `WorldConfig` builder codec). This module ports Java `57ef9e20b`
//! (`WorldConfig.VERSION = 5`), migrates v0-v4 documents on decode, and writes
//! v5 documents while preserving every unknown field.
//!
//! Provider sections (`WorldGen`, `WorldMap`, `ChunkStorage`, `ResourceStorage`
//! and `SpawnProvider`) are kept as ordered JSON objects: their `Type`/`Id` and
//! provider-specific fields belong to provider codecs, not to the world config
//! itself. Typed helpers decode `WorldGen` and `ChunkStorage.Type`.
//!
//! Region semantics: `ChunkConfig.PregenerateRegion` and
//! `ChunkConfig.KeepLoadedRegion` are v5 3D `Box` values in block coordinates
//! with inclusive maximum corners; `Min` and `Max` are normalized per axis.
//! v0-v4 `Box2D` column regions store world Z in their `Y` field and migrate to
//! `Y 0..=319`; the deprecated top-level `PregenerateRegion` (v1-v3) maps to
//! the same legacy height band.
//!
//! Ported from: `CoreServer/.../universe/world/WorldConfig.java`
//! (`WorldConfig.CODEC`, `VERSION = 5`) and
//! `CoreServer/.../universe/world/WorldConfigProvider.java`.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::de;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::spawn::SpawnProvider;
use worldgen_hytale::world_gen_provider::WorldGenLoadError;
use worldgen_hytale::world_gen_provider_config::WorldGenProviderConfig;

/// Current `WorldConfig` codec version (`WorldConfig.VERSION`).
pub const WORLD_CONFIG_VERSION: i32 = 5;
/// Minimum supported `WorldConfig` codec version.
pub const INITIAL_WORLD_CONFIG_VERSION: i32 = 0;

/// Java `WorldTimeResource.MAX_DURATION_SECONDS`.
pub const MAX_DURATION_SECONDS: i32 = i32::MAX / 2;
/// Minimum duration accepted by the daytime/nighttime validators.
pub const MIN_DURATION_SECONDS: i32 = 1;
/// Legacy column world height (`ChunkUtil.HEIGHT`, exclusive).
pub const LEGACY_WORLD_HEIGHT: i32 = 320;

/// Java `DefaultChunkStorageProvider.ID`.
pub const CHUNK_STORAGE_HYTALE: &str = "Hytale";
/// Java `RocksDbChunkStorageProvider.ID`.
pub const CHUNK_STORAGE_ROCKSDB: &str = "RocksDb";
/// Java `MigrationChunkStorageProvider.ID`.
pub const CHUNK_STORAGE_MIGRATION: &str = "Migration";
/// Java `EmptyChunkStorageProvider.ID`.
pub const CHUNK_STORAGE_EMPTY: &str = "Empty";

/// Java `GameplayConfig.DEFAULT_ID`.
pub const DEFAULT_GAMEPLAY_CONFIG: &str = "Default";

/// Java `WorldConfig.INITIAL_GAME_DAY_START_HOUR`.
pub const INITIAL_GAME_DAY_START_HOUR: u32 = 5;
/// Java `WorldConfig.INITIAL_GAME_DAY_START_MINS`.
pub const INITIAL_GAME_DAY_START_MINS: u32 = 30;

/// Default world time (`WorldTimeResource.ZERO_YEAR` + 05:30).
pub const DEFAULT_GAME_TIME: &str = "0001-01-01T05:30:00Z";

/// Errors from the world config codec.
#[derive(Debug, Error)]
pub enum WorldConfigError {
    /// Reading or writing the file failed.
    #[error("world config I/O error at {path}: {source}")]
    Io {
        /// File that failed.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },
    /// The document is not valid JSON or does not match the config schema.
    #[error("invalid world config {path}: {source}")]
    Json {
        /// File that failed.
        path: PathBuf,
        /// Underlying serde error.
        #[source]
        source: serde_json::Error,
    },
    /// A UUID field is malformed.
    #[error("invalid world UUID `{0}`")]
    InvalidUuid(String),
    /// A `ChunkStorage.Type` is not one of the Java provider ids.
    #[error("unsupported chunk storage provider `{0}`")]
    UnsupportedChunkStorage(String),
    /// A `WorldConfig` version is newer than this codec supports.
    #[error("world config version {0} is newer than supported version {WORLD_CONFIG_VERSION}")]
    UnsupportedVersion(i32),
}

/// Java `ChunkStorage.Type` provider identities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChunkStorageType {
    /// `Hytale` (`DefaultChunkStorageProvider`, IndexedStorage backing).
    Hytale,
    /// `RocksDb`.
    RocksDb,
    /// `Migration` (deprecated loader/saver chain).
    Migration,
    /// `Empty` (discards saves, never finds chunks).
    Empty,
}

impl ChunkStorageType {
    /// Every recognized provider identity, in Java registration order.
    pub const ALL: [Self; 4] = [Self::Hytale, Self::RocksDb, Self::Migration, Self::Empty];

    /// The Java provider id written in `ChunkStorage.Type`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hytale => CHUNK_STORAGE_HYTALE,
            Self::RocksDb => CHUNK_STORAGE_ROCKSDB,
            Self::Migration => CHUNK_STORAGE_MIGRATION,
            Self::Empty => CHUNK_STORAGE_EMPTY,
        }
    }

    /// Parse a `ChunkStorage.Type` string.
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            CHUNK_STORAGE_HYTALE => Ok(Self::Hytale),
            CHUNK_STORAGE_ROCKSDB => Ok(Self::RocksDb),
            CHUNK_STORAGE_MIGRATION => Ok(Self::Migration),
            CHUNK_STORAGE_EMPTY => Ok(Self::Empty),
            other => Err(WorldConfigError::UnsupportedChunkStorage(other.to_string())),
        }
    }

    /// Resolve a provider section; an omitted `Type` uses Java's Hytale default.
    pub fn from_config(config: &ConfigObject) -> Result<Self> {
        match config.type_id() {
            Some(type_id) => Self::parse(type_id),
            None => Ok(Self::Hytale),
        }
    }
}

/// Result alias for world config operations.
pub type Result<T> = std::result::Result<T, WorldConfigError>;

impl WorldConfig {
    /// Resolve the configured Java `SpawnProvider`, when present.
    pub fn spawn_provider(&self) -> Option<SpawnProvider> {
        self.spawn_provider
            .as_ref()
            .and_then(|provider| SpawnProvider::from_value(&Value::Object(provider.0.clone())))
    }

    /// Parse `WorldGen` into the shared build-299 provider configuration.
    pub fn world_gen_provider(
        &self,
    ) -> std::result::Result<WorldGenProviderConfig, WorldGenLoadError> {
        WorldGenProviderConfig::from_world_gen(&Value::Object(self.world_gen.0.clone()))
    }

    /// Parse `ChunkStorage.Type`.
    pub fn chunk_storage_type(&self) -> Result<ChunkStorageType> {
        ChunkStorageType::from_config(&self.chunk_storage)
    }

    /// Clamp duration overrides to Java's `1..=MAX_DURATION_SECONDS` validator range.
    pub fn clamp_time_bounds(&mut self) {
        self.daytime_duration_seconds = self.daytime_duration_seconds.map(clamp_duration);
        self.nighttime_duration_seconds = self.nighttime_duration_seconds.map(clamp_duration);
    }
}

fn clamp_duration(value: i32) -> i32 {
    value.clamp(MIN_DURATION_SECONDS, MAX_DURATION_SECONDS)
}

/// A world UUID in the Java extended-JSON shape
/// `{"$binary":"<base64>","$type":"04"}`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorldUuid {
    bytes: [u8; 16],
}

impl WorldUuid {
    /// Build from the 16 big-endian bytes Java writes
    /// (`UUID.getMostSignificantBits` then `getLeastSignificantBits`).
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self { bytes }
    }

    /// Deterministic UUID for a headless world or player label.
    ///
    /// Java generates random UUIDs for new worlds. Headless tools need a value
    /// that is stable across runs, so this derives one from the seed and label
    /// (FNV-1a expanded to 16 bytes, with the v4 version/variant bits set).
    /// Existing configs and player files keep their UUIDs; this is only used
    /// when a new document is created.
    pub fn derive(seed: i64, label: &str) -> Self {
        let mut bytes = [0u8; 16];
        for (pass, chunk) in bytes.chunks_mut(8).enumerate() {
            let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
            for byte in seed.to_le_bytes() {
                hash ^= u64::from(byte) ^ pass as u64;
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
            for byte in label.bytes() {
                hash ^= u64::from(byte) ^ pass as u64;
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
            chunk.copy_from_slice(&hash.to_be_bytes());
        }
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        Self { bytes }
    }

    /// The 16 big-endian bytes.
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.bytes
    }
}

impl fmt::Debug for WorldUuid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("WorldUuid")
            .field(&self.to_string())
            .finish()
    }
}

impl fmt::Display for WorldUuid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = &self.bytes;
        write!(
            formatter,
            "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12],
            b[13], b[14], b[15]
        )
    }
}

impl std::str::FromStr for WorldUuid {
    type Err = WorldConfigError;

    fn from_str(value: &str) -> Result<Self> {
        let mut nibbles = Vec::with_capacity(32);
        for ch in value.chars() {
            match ch {
                '-' => continue,
                '0'..='9' => nibbles.push(ch as u8 - b'0'),
                'a'..='f' => nibbles.push(ch as u8 - b'a' + 10),
                'A'..='F' => nibbles.push(ch as u8 - b'A' + 10),
                _ => return Err(WorldConfigError::InvalidUuid(value.to_string())),
            }
        }
        if nibbles.len() != 32 {
            return Err(WorldConfigError::InvalidUuid(value.to_string()));
        }
        let mut bytes = [0u8; 16];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = (nibbles[index * 2] << 4) | nibbles[index * 2 + 1];
        }
        Ok(Self { bytes })
    }
}

impl Serialize for WorldUuid {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = Map::new();
        map.insert(
            "$binary".to_string(),
            Value::String(base64_encode(&self.bytes)),
        );
        map.insert("$type".to_string(), Value::String("04".to_string()));
        map.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for WorldUuid {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        parse_uuid_value(&value).map_err(de::Error::custom)
    }
}

fn parse_uuid_value(value: &Value) -> Result<WorldUuid> {
    match value {
        Value::String(text) => text.parse(),
        Value::Object(map) => {
            let binary = map
                .get("$binary")
                .and_then(Value::as_str)
                .ok_or_else(|| WorldConfigError::InvalidUuid(value.to_string()))?;
            if let Some(subtype) = map.get("$type").and_then(Value::as_str) {
                if subtype != "04" {
                    return Err(WorldConfigError::InvalidUuid(value.to_string()));
                }
            }
            let bytes = base64_decode(binary)?;
            let bytes: [u8; 16] = bytes
                .try_into()
                .map_err(|_| WorldConfigError::InvalidUuid(value.to_string()))?;
            Ok(WorldUuid { bytes })
        }
        _ => Err(WorldConfigError::InvalidUuid(value.to_string())),
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let packed = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(packed >> 18) as usize & 0x3f] as char);
        out.push(ALPHABET[(packed >> 12) as usize & 0x3f] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(packed >> 6) as usize & 0x3f] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[packed as usize & 0x3f] as char
        } else {
            '='
        });
    }
    out
}

fn base64_decode(text: &str) -> Result<Vec<u8>> {
    let invalid = || WorldConfigError::InvalidUuid(text.to_string());
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut accumulator: u32 = 0;
    let mut bits = 0u32;
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return Err(invalid()),
        } as u32;
        accumulator = (accumulator << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((accumulator >> bits) as u8);
        }
    }
    Ok(out)
}

/// An ordered JSON object used for provider sections and preserved documents.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ConfigObject(pub Map<String, Value>);

impl ConfigObject {
    /// Build an object from key/value pairs (preserving their order).
    pub fn new(entries: impl IntoIterator<Item = (impl Into<String>, Value)>) -> Self {
        let mut map = Map::new();
        for (key, value) in entries {
            map.insert(key.into(), value);
        }
        Self(map)
    }

    /// Provider id from `Type` (world gen / map / storage) or `Id` (spawn).
    pub fn type_id(&self) -> Option<&str> {
        self.0
            .get("Type")
            .or_else(|| self.0.get("Id"))
            .and_then(Value::as_str)
    }

    /// A string field.
    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(Value::as_str)
    }

    /// A raw field.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }
}

/// A 2D vector in a legacy Box2D ({"X":..,"Y":..}).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vector2d {
    /// X coordinate.
    #[serde(rename = "X")]
    pub x: f64,
    /// Y coordinate.
    #[serde(rename = "Y")]
    pub y: f64,
}

/// Java Box2D (Min/Max Vector2d), retained for v0-v4 migration.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Box2d {
    /// Minimum corner.
    #[serde(rename = "Min")]
    pub min: Vector2d,
    /// Maximum corner.
    #[serde(rename = "Max")]
    pub max: Vector2d,
}

/// A 3D vector in Java Vector3dUtil.CODEC shape ({"X":..,"Y":..,"Z":..}).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vector3d {
    /// X coordinate.
    #[serde(rename = "X")]
    pub x: f64,
    /// Y coordinate.
    #[serde(rename = "Y")]
    pub y: f64,
    /// Z coordinate.
    #[serde(rename = "Z")]
    pub z: f64,
}

impl Vector3d {
    /// Construct a 3D vector.
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }
}

/// Java Box (Min/Max Vector3d), the v5 region shape.
///
/// Coordinates are block coordinates and the maximum corner is inclusive.
/// Normalized regions always have min <= max per axis.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Box3 {
    /// Minimum corner.
    #[serde(rename = "Min")]
    pub min: Vector3d,
    /// Maximum corner.
    #[serde(rename = "Max")]
    pub max: Vector3d,
}

impl Box3 {
    /// Construct a 3D box without normalizing it.
    pub const fn new(min: Vector3d, max: Vector3d) -> Self {
        Self { min, max }
    }

    /// Build the legacy column region mapped to Y 0..=319.
    ///
    /// min_z is the legacy Min.Y for Box2D regions; for the top-level legacy
    /// PregenerateRegion it is Min.Z and the legacy Y is ignored.
    pub fn legacy_columns(min_x: f64, min_z: f64, max_x: f64, max_z: f64) -> Self {
        Self {
            min: Vector3d::new(min_x, 0.0, min_z),
            max: Vector3d::new(max_x, f64::from(LEGACY_WORLD_HEIGHT - 1), max_z),
        }
        .normalized()
    }

    /// Swap inverted axes like Java Box.normalize().
    pub fn normalize(&mut self) {
        if self.min.x > self.max.x {
            std::mem::swap(&mut self.min.x, &mut self.max.x);
        }
        if self.min.y > self.max.y {
            std::mem::swap(&mut self.min.y, &mut self.max.y);
        }
        if self.min.z > self.max.z {
            std::mem::swap(&mut self.min.z, &mut self.max.z);
        }
    }

    /// Normalized copy of this box.
    pub fn normalized(mut self) -> Self {
        self.normalize();
        self
    }
}

/// v5 or legacy v4 chunk-region input.
#[derive(Debug, Clone)]
enum RegionInput {
    ThreeD(Box3),
    TwoD(Box2d),
}

impl RegionInput {
    fn into_chunk_region(self) -> Box3 {
        match self {
            Self::ThreeD(region) => region.normalized(),
            Self::TwoD(region) => {
                Box3::legacy_columns(region.min.x, region.min.y, region.max.x, region.max.y)
            }
        }
    }

    fn into_legacy_top_level_region(self) -> Box3 {
        match self {
            Self::ThreeD(region) => {
                Box3::legacy_columns(region.min.x, region.min.z, region.max.x, region.max.z)
            }
            Self::TwoD(region) => {
                Box3::legacy_columns(region.min.x, region.min.y, region.max.x, region.max.y)
            }
        }
    }
}

impl<'de> Deserialize<'de> for RegionInput {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let object = value
            .as_object()
            .ok_or_else(|| de::Error::custom("region must be an object"))?;
        let min = object
            .get("Min")
            .and_then(Value::as_object)
            .ok_or_else(|| de::Error::custom("region Min must be an object"))?;
        let max = object
            .get("Max")
            .and_then(Value::as_object)
            .ok_or_else(|| de::Error::custom("region Max must be an object"))?;
        if min.contains_key("Z") || max.contains_key("Z") {
            serde_json::from_value(value)
                .map(Self::ThreeD)
                .map_err(de::Error::custom)
        } else {
            serde_json::from_value(value)
                .map(Self::TwoD)
                .map_err(de::Error::custom)
        }
    }
}

/// Java WorldConfig.ChunkConfig, v5 3D block-coordinate regions.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ChunkConfig {
    /// Region pregenerated on world start (block coordinates, max inclusive).
    #[serde(
        rename = "PregenerateRegion",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub pregenerate_region: Option<Box3>,
    /// Region kept loaded after first load (block coordinates, max inclusive).
    #[serde(
        rename = "KeepLoadedRegion",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub keep_loaded_region: Option<Box3>,
    /// Unknown nested fields preserved across load/save.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ChunkConfig {
    /// Normalize both regions like Java ChunkConfig.CODEC.afterDecode.
    pub fn normalize_regions(&mut self) {
        if let Some(region) = &mut self.pregenerate_region {
            region.normalize();
        }
        if let Some(region) = &mut self.keep_loaded_region {
            region.normalize();
        }
    }
}

#[derive(Deserialize)]
struct ChunkConfigWire {
    #[serde(rename = "PregenerateRegion", default)]
    pregenerate_region: Option<RegionInput>,
    #[serde(rename = "KeepLoadedRegion", default)]
    keep_loaded_region: Option<RegionInput>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl<'de> Deserialize<'de> for ChunkConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let wire = ChunkConfigWire::deserialize(deserializer)?;
        let mut config = Self {
            pregenerate_region: wire.pregenerate_region.map(RegionInput::into_chunk_region),
            keep_loaded_region: wire.keep_loaded_region.map(RegionInput::into_chunk_region),
            extra: wire.extra,
        };
        config.normalize_regions();
        Ok(config)
    }
}

/// Java `ClientEffectWorldSettings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientEffects {
    /// `SunHeightPercent`.
    #[serde(rename = "SunHeightPercent")]
    pub sun_height_percent: f64,
    /// `SunAngleDegrees` (the codec stores radians and re-encodes degrees).
    #[serde(rename = "SunAngleDegrees")]
    pub sun_angle_degrees: f64,
    /// `BloomIntensity`.
    #[serde(rename = "BloomIntensity")]
    pub bloom_intensity: f64,
    /// `BloomPower`.
    #[serde(rename = "BloomPower")]
    pub bloom_power: f64,
    /// `SunIntensity`.
    #[serde(rename = "SunIntensity")]
    pub sun_intensity: f64,
    /// `SunshaftIntensity`.
    #[serde(rename = "SunshaftIntensity")]
    pub sunshaft_intensity: f64,
    /// `SunshaftScaleFactor`.
    #[serde(rename = "SunshaftScaleFactor")]
    pub sunshaft_scale_factor: f64,
}

impl Default for ClientEffects {
    fn default() -> Self {
        // The Java field initialisers; `SunAngleDegrees` is 0.
        Self {
            sun_height_percent: 100.0,
            sun_angle_degrees: 0.0,
            bloom_intensity: 0.3,
            bloom_power: 8.0,
            sun_intensity: 0.25,
            sunshaft_intensity: 0.3,
            sunshaft_scale_factor: 4.0,
        }
    }
}

/// A per-world config.json document (Java WorldConfig codec v5).
///
/// The known fields mirror WorldConfig.CODEC v5 in codec order. Loading any
/// v0-v4 document migrates it to the v5 in-memory shape: regions become 3D
/// block boxes, the seasonal flag defaults to true, and out-of-range duration
/// overrides clamp to the Java validator range. Unknown fields are preserved in
/// extra.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WorldConfig {
    /// Codec version (Version); always written as WORLD_CONFIG_VERSION.
    #[serde(rename = "Version")]
    pub version: i32,
    /// World UUID (UUID).
    #[serde(rename = "UUID")]
    pub uuid: WorldUuid,
    /// Player-facing name (DisplayName).
    #[serde(
        rename = "DisplayName",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub display_name: Option<String>,
    /// Generation seed (Seed).
    #[serde(rename = "Seed", default)]
    pub seed: i64,
    /// Spawn provider (SpawnProvider).
    #[serde(
        rename = "SpawnProvider",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub spawn_provider: Option<ConfigObject>,
    /// World generator provider (WorldGen).
    #[serde(rename = "WorldGen", default = "default_world_gen")]
    pub world_gen: ConfigObject,
    /// World map provider (WorldMap).
    #[serde(rename = "WorldMap", default = "default_world_map")]
    pub world_map: ConfigObject,
    /// Optional per-world world-map overrides (WorldMapConfig).
    #[serde(
        rename = "WorldMapConfig",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub world_map_config: Option<Value>,
    /// Chunk storage provider (ChunkStorage).
    #[serde(rename = "ChunkStorage", default = "default_chunk_storage")]
    pub chunk_storage: ConfigObject,
    /// Chunk settings (ChunkConfig).
    #[serde(rename = "ChunkConfig", default)]
    pub chunk_config: ChunkConfig,
    /// IsTicking.
    #[serde(rename = "IsTicking", default = "default_true")]
    pub is_ticking: bool,
    /// IsBlockTicking.
    #[serde(rename = "IsBlockTicking", default = "default_true")]
    pub is_block_ticking: bool,
    /// IsPvpEnabled.
    #[serde(rename = "IsPvpEnabled", default)]
    pub is_pvp_enabled: bool,
    /// IsFallDamageEnabled.
    #[serde(rename = "IsFallDamageEnabled", default = "default_true")]
    pub is_fall_damage_enabled: bool,
    /// IsSeasonalModelAttachmentsEnabled (Java default true).
    #[serde(rename = "IsSeasonalModelAttachmentsEnabled", default = "default_true")]
    pub is_seasonal_model_attachments_enabled: bool,
    /// IsGameTimePaused.
    #[serde(rename = "IsGameTimePaused", default)]
    pub is_game_time_paused: bool,
    /// GameTime (ISO-8601 instant string).
    #[serde(rename = "GameTime", default = "default_game_time")]
    pub game_time: String,
    /// ForcedWeather.
    #[serde(
        rename = "ForcedWeather",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub forced_weather: Option<String>,
    /// ClientEffects.
    #[serde(rename = "ClientEffects", default)]
    pub client_effects: ClientEffects,
    /// RequiredPlugins (plugin id -> version range).
    #[serde(rename = "RequiredPlugins", default)]
    pub required_plugins: Map<String, Value>,
    /// GameMode (Adventure/Creative; absent means server default).
    #[serde(rename = "GameMode", skip_serializing_if = "Option::is_none", default)]
    pub game_mode: Option<String>,
    /// DefaultPermissionGroup.
    #[serde(
        rename = "DefaultPermissionGroup",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub default_permission_group: Option<String>,
    /// IsSpawningNPC.
    #[serde(rename = "IsSpawningNPC", default = "default_true")]
    pub is_spawning_npc: bool,
    /// IsBlockSpawnersEnabled.
    #[serde(rename = "IsBlockSpawnersEnabled", default = "default_true")]
    pub is_block_spawners_enabled: bool,
    /// IsSpawnMarkersEnabled.
    #[serde(rename = "IsSpawnMarkersEnabled", default = "default_true")]
    pub is_spawn_markers_enabled: bool,
    /// IsAllNPCFrozen.
    #[serde(rename = "IsAllNPCFrozen", default)]
    pub is_all_npc_frozen: bool,
    /// GameplayConfig asset id; absent means DEFAULT_GAMEPLAY_CONFIG.
    #[serde(
        rename = "GameplayConfig",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub gameplay_config: Option<String>,
    /// Death overrides.
    #[serde(rename = "Death", skip_serializing_if = "Option::is_none", default)]
    pub death_config_override: Option<Value>,
    /// DaytimeDurationSeconds override (clamped to Java 1..=MAX_DURATION_SECONDS).
    #[serde(
        rename = "DaytimeDurationSeconds",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub daytime_duration_seconds: Option<i32>,
    /// NighttimeDurationSeconds override (clamped to Java 1..=MAX_DURATION_SECONDS).
    #[serde(
        rename = "NighttimeDurationSeconds",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub nighttime_duration_seconds: Option<i32>,
    /// IsCompassUpdating.
    #[serde(rename = "IsCompassUpdating", default = "default_true")]
    pub is_compass_updating: bool,
    /// IsSavingPlayers.
    #[serde(rename = "IsSavingPlayers", default = "default_true")]
    pub is_saving_players: bool,
    /// IsSavingChunks.
    #[serde(rename = "IsSavingChunks", default = "default_true")]
    pub is_saving_chunks: bool,
    /// SaveNewChunks.
    #[serde(rename = "SaveNewChunks", default = "default_true")]
    pub save_new_chunks: bool,
    /// IsUnloadingChunks.
    #[serde(rename = "IsUnloadingChunks", default = "default_true")]
    pub is_unloading_chunks: bool,
    /// IsObjectiveMarkersEnabled.
    #[serde(rename = "IsObjectiveMarkersEnabled", default = "default_true")]
    pub is_objective_markers_enabled: bool,
    /// DeleteOnUniverseStart.
    #[serde(rename = "DeleteOnUniverseStart", default)]
    pub delete_on_universe_start: bool,
    /// DeleteOnRemove.
    #[serde(rename = "DeleteOnRemove", default)]
    pub delete_on_remove: bool,
    /// CrashRecovery.
    #[serde(
        rename = "CrashRecovery",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub crash_recovery: Option<Value>,
    /// DisabledFluidTickers.
    #[serde(rename = "DisabledFluidTickers", default)]
    pub disabled_fluid_tickers: BTreeSet<String>,
    /// Resource storage provider (ResourceStorage).
    #[serde(rename = "ResourceStorage", default = "default_resource_storage")]
    pub resource_storage: ConfigObject,
    /// Plugin configuration (Plugin).
    #[serde(rename = "Plugin", default)]
    pub plugin: Map<String, Value>,
    /// Fields this port does not model yet, preserved verbatim.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Deserialize)]
struct WorldConfigWire {
    #[serde(rename = "Version", default = "default_wire_version")]
    version: i32,
    #[serde(rename = "UUID")]
    uuid: WorldUuid,
    #[serde(rename = "DisplayName", default)]
    display_name: Option<String>,
    #[serde(rename = "Seed", default)]
    seed: i64,
    #[serde(rename = "SpawnProvider", default)]
    spawn_provider: Option<ConfigObject>,
    #[serde(rename = "WorldGen", default = "default_world_gen")]
    world_gen: ConfigObject,
    #[serde(rename = "WorldMap", default = "default_world_map")]
    world_map: ConfigObject,
    #[serde(rename = "WorldMapConfig", default)]
    world_map_config: Option<Value>,
    #[serde(rename = "ChunkStorage", default = "default_chunk_storage")]
    chunk_storage: ConfigObject,
    #[serde(rename = "ChunkConfig", default)]
    chunk_config: ChunkConfig,
    #[serde(rename = "IsTicking", default = "default_true")]
    is_ticking: bool,
    #[serde(rename = "IsBlockTicking", default = "default_true")]
    is_block_ticking: bool,
    #[serde(rename = "IsPvpEnabled", default)]
    is_pvp_enabled: bool,
    #[serde(rename = "IsFallDamageEnabled", default = "default_true")]
    is_fall_damage_enabled: bool,
    #[serde(rename = "IsSeasonalModelAttachmentsEnabled", default = "default_true")]
    is_seasonal_model_attachments_enabled: bool,
    #[serde(rename = "IsGameTimePaused", default)]
    is_game_time_paused: bool,
    #[serde(rename = "GameTime", default = "default_game_time")]
    game_time: String,
    #[serde(rename = "ForcedWeather", default)]
    forced_weather: Option<String>,
    #[serde(rename = "ClientEffects", default)]
    client_effects: ClientEffects,
    #[serde(rename = "RequiredPlugins", default)]
    required_plugins: Map<String, Value>,
    #[serde(rename = "GameMode", default)]
    game_mode: Option<String>,
    #[serde(rename = "DefaultPermissionGroup", default)]
    default_permission_group: Option<String>,
    #[serde(rename = "IsSpawningNPC", default = "default_true")]
    is_spawning_npc: bool,
    #[serde(rename = "IsBlockSpawnersEnabled", default = "default_true")]
    is_block_spawners_enabled: bool,
    #[serde(rename = "IsSpawnMarkersEnabled", default = "default_true")]
    is_spawn_markers_enabled: bool,
    #[serde(rename = "IsAllNPCFrozen", default)]
    is_all_npc_frozen: bool,
    #[serde(rename = "GameplayConfig", default)]
    gameplay_config: Option<String>,
    #[serde(rename = "Death", default)]
    death_config_override: Option<Value>,
    #[serde(rename = "DaytimeDurationSeconds", default)]
    daytime_duration_seconds: Option<i32>,
    #[serde(rename = "NighttimeDurationSeconds", default)]
    nighttime_duration_seconds: Option<i32>,
    #[serde(rename = "IsCompassUpdating", default = "default_true")]
    is_compass_updating: bool,
    #[serde(rename = "IsSavingPlayers", default = "default_true")]
    is_saving_players: bool,
    #[serde(rename = "IsSavingChunks", default = "default_true")]
    is_saving_chunks: bool,
    #[serde(rename = "SaveNewChunks", default = "default_true")]
    save_new_chunks: bool,
    #[serde(rename = "IsUnloadingChunks", default = "default_true")]
    is_unloading_chunks: bool,
    #[serde(rename = "IsObjectiveMarkersEnabled", default = "default_true")]
    is_objective_markers_enabled: bool,
    #[serde(rename = "DeleteOnUniverseStart", default)]
    delete_on_universe_start: bool,
    #[serde(rename = "DeleteOnRemove", default)]
    delete_on_remove: bool,
    #[serde(rename = "CrashRecovery", default)]
    crash_recovery: Option<Value>,
    #[serde(rename = "DisabledFluidTickers", default)]
    disabled_fluid_tickers: BTreeSet<String>,
    #[serde(rename = "ResourceStorage", default = "default_resource_storage")]
    resource_storage: ConfigObject,
    #[serde(rename = "Plugin", default)]
    plugin: Map<String, Value>,
    #[serde(rename = "PregenerateRegion", default)]
    legacy_pregenerate_region: Option<Value>,
    #[serde(rename = "SpawnPoint", default)]
    legacy_spawn_point: Option<Value>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl<'de> Deserialize<'de> for WorldConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let wire = WorldConfigWire::deserialize(deserializer)?;
        if wire.version > WORLD_CONFIG_VERSION {
            return Err(de::Error::custom(format!(
                "world config version {} is newer than supported version {}",
                wire.version, WORLD_CONFIG_VERSION
            )));
        }
        if wire.version < INITIAL_WORLD_CONFIG_VERSION {
            return Err(de::Error::custom(format!(
                "world config version {} is older than supported version {}",
                wire.version, INITIAL_WORLD_CONFIG_VERSION
            )));
        }

        let mut config = WorldConfig {
            version: WORLD_CONFIG_VERSION,
            uuid: wire.uuid,
            display_name: wire.display_name,
            seed: wire.seed,
            spawn_provider: wire.spawn_provider,
            world_gen: wire.world_gen,
            world_map: wire.world_map,
            world_map_config: wire.world_map_config,
            chunk_storage: wire.chunk_storage,
            chunk_config: wire.chunk_config,
            is_ticking: wire.is_ticking,
            is_block_ticking: wire.is_block_ticking,
            is_pvp_enabled: wire.is_pvp_enabled,
            is_fall_damage_enabled: wire.is_fall_damage_enabled,
            is_seasonal_model_attachments_enabled: wire.is_seasonal_model_attachments_enabled,
            is_game_time_paused: wire.is_game_time_paused,
            game_time: wire.game_time,
            forced_weather: wire.forced_weather,
            client_effects: wire.client_effects,
            required_plugins: wire.required_plugins,
            game_mode: wire.game_mode,
            default_permission_group: wire.default_permission_group,
            is_spawning_npc: wire.is_spawning_npc,
            is_block_spawners_enabled: wire.is_block_spawners_enabled,
            is_spawn_markers_enabled: wire.is_spawn_markers_enabled,
            is_all_npc_frozen: wire.is_all_npc_frozen,
            gameplay_config: wire.gameplay_config,
            death_config_override: wire.death_config_override,
            daytime_duration_seconds: wire.daytime_duration_seconds,
            nighttime_duration_seconds: wire.nighttime_duration_seconds,
            is_compass_updating: wire.is_compass_updating,
            is_saving_players: wire.is_saving_players,
            is_saving_chunks: wire.is_saving_chunks,
            save_new_chunks: wire.save_new_chunks,
            is_unloading_chunks: wire.is_unloading_chunks,
            is_objective_markers_enabled: wire.is_objective_markers_enabled,
            delete_on_universe_start: wire.delete_on_universe_start,
            delete_on_remove: wire.delete_on_remove,
            crash_recovery: wire.crash_recovery,
            disabled_fluid_tickers: wire.disabled_fluid_tickers,
            resource_storage: wire.resource_storage,
            plugin: wire.plugin,
            extra: wire.extra,
        };

        if let Some(point) = wire.legacy_spawn_point {
            if wire.version <= 1 {
                if config.spawn_provider.is_none() {
                    let mut map = Map::new();
                    map.insert("Id".to_string(), Value::String("Global".to_string()));
                    map.insert("SpawnPoint".to_string(), point);
                    config.spawn_provider = Some(ConfigObject(map));
                }
            } else {
                config.extra.insert("SpawnPoint".to_string(), point);
            }
        }
        if let Some(raw_region) = wire.legacy_pregenerate_region {
            if wire.version <= 3 {
                let region: RegionInput =
                    serde_json::from_value(raw_region).map_err(de::Error::custom)?;
                config.chunk_config.pregenerate_region =
                    Some(region.into_legacy_top_level_region());
            } else {
                config
                    .extra
                    .insert("PregenerateRegion".to_string(), raw_region);
            }
        }
        config.chunk_config.normalize_regions();
        config.clamp_time_bounds();
        Ok(config)
    }
}

fn default_wire_version() -> i32 {
    INITIAL_WORLD_CONFIG_VERSION
}
fn default_true() -> bool {
    true
}
fn default_game_time() -> String {
    DEFAULT_GAME_TIME.to_string()
}
fn default_world_gen() -> ConfigObject {
    ConfigObject::new([
        ("Type", Value::String("HytaleAssets".to_string())),
        ("Config", Value::String("Default".to_string())),
    ])
}
fn default_world_map() -> ConfigObject {
    ConfigObject::new([("Type", Value::String("WorldGen".to_string()))])
}
fn default_chunk_storage() -> ConfigObject {
    ConfigObject::new([("Type", Value::String(CHUNK_STORAGE_HYTALE.to_string()))])
}
fn default_resource_storage() -> ConfigObject {
    ConfigObject::new([("Type", Value::String("Hytale".to_string()))])
}

impl WorldConfig {
    /// A new config with Java-compatible defaults and a deterministic UUID seed.
    pub fn new(uuid: WorldUuid, seed: i64, display_name: Option<String>) -> Self {
        Self {
            version: WORLD_CONFIG_VERSION,
            uuid,
            display_name,
            seed,
            spawn_provider: None,
            world_gen: default_world_gen(),
            world_map: default_world_map(),
            world_map_config: None,
            chunk_storage: default_chunk_storage(),
            chunk_config: ChunkConfig::default(),
            is_ticking: true,
            is_block_ticking: true,
            is_pvp_enabled: false,
            is_fall_damage_enabled: true,
            is_seasonal_model_attachments_enabled: true,
            is_game_time_paused: false,
            game_time: default_game_time(),
            forced_weather: None,
            client_effects: ClientEffects::default(),
            required_plugins: Map::new(),
            game_mode: None,
            default_permission_group: None,
            is_spawning_npc: true,
            is_block_spawners_enabled: true,
            is_spawn_markers_enabled: true,
            is_all_npc_frozen: false,
            gameplay_config: Some(DEFAULT_GAMEPLAY_CONFIG.to_string()),
            death_config_override: None,
            daytime_duration_seconds: None,
            nighttime_duration_seconds: None,
            is_compass_updating: true,
            is_saving_players: true,
            is_saving_chunks: true,
            save_new_chunks: true,
            is_unloading_chunks: true,
            is_objective_markers_enabled: true,
            delete_on_universe_start: false,
            delete_on_remove: false,
            crash_recovery: None,
            disabled_fluid_tickers: BTreeSet::new(),
            resource_storage: default_resource_storage(),
            plugin: Map::new(),
            extra: Map::new(),
        }
    }

    /// The gameplay-config asset id, resolving Java's default.
    pub fn gameplay_config_id(&self) -> &str {
        self.gameplay_config
            .as_deref()
            .unwrap_or(DEFAULT_GAMEPLAY_CONFIG)
    }

    /// `config.json` inside a world save directory.
    pub fn path_in(save_dir: impl AsRef<Path>) -> PathBuf {
        save_dir.as_ref().join("config.json")
    }

    /// Load a config document from disk.
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let text = fs::read_to_string(path).map_err(|source| WorldConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let config = serde_json::from_str(&text).map_err(|source| WorldConfigError::Json {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(config)
    }

    /// Parse a config document from a string.
    pub fn from_json(text: &str) -> std::result::Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    /// Render the document in Java's pretty JSON style.
    pub fn to_json_pretty(&self) -> std::result::Result<String, serde_json::Error> {
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        Ok(text)
    }

    /// Save atomically, keeping Java's `.bak` copy of a replaced file.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|source| WorldConfigError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
        if path.is_file() {
            let backup = backup_path(path);
            fs::copy(path, &backup).map_err(|source| WorldConfigError::Io {
                path: backup,
                source,
            })?;
        }
        let text = self
            .to_json_pretty()
            .map_err(|source| WorldConfigError::Json {
                path: path.to_path_buf(),
                source,
            })?;
        let temporary = temporary_path(path);
        fs::write(&temporary, text).map_err(|source| WorldConfigError::Io {
            path: temporary.clone(),
            source,
        })?;
        fs::rename(&temporary, path).map_err(|source| WorldConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(())
    }
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".bak");
    PathBuf::from(name)
}

fn temporary_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".tmp");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_json_matches_java_extended_json() {
        let uuid = WorldUuid::from_bytes([
            0x12, 0x34, 0x56, 0x78, 0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0, 0x12, 0x34,
            0x56, 0x78,
        ]);
        assert_eq!(uuid.to_string(), "12345678-1234-5678-9abc-def012345678");
        let json = serde_json::to_string(&uuid).unwrap();
        assert_eq!(
            json,
            r#"{"$binary":"EjRWeBI0VniavN7wEjRWeA==","$type":"04"}"#
        );
        let decoded: WorldUuid = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, uuid);
    }

    #[test]
    fn defaults_match_java() {
        let config = WorldConfig::new(
            "00000000-0000-0000-0000-000000000001".parse().unwrap(),
            7,
            None,
        );
        assert_eq!(config.version, WORLD_CONFIG_VERSION);
        assert!(config.is_ticking);
        assert!(!config.is_pvp_enabled);
        assert!(config.is_fall_damage_enabled);
        assert!(config.is_seasonal_model_attachments_enabled);
        assert!(config.save_new_chunks);
        assert_eq!(config.game_time, DEFAULT_GAME_TIME);
        assert_eq!(config.gameplay_config_id(), DEFAULT_GAMEPLAY_CONFIG);
        assert_eq!(config.world_gen.type_id(), Some("HytaleAssets"));
        assert_eq!(config.world_gen.get_str("Config"), Some("Default"));
        assert_eq!(config.chunk_storage.type_id(), Some("Hytale"));
        assert_eq!(
            config.chunk_storage_type().unwrap(),
            ChunkStorageType::Hytale
        );
    }
}
