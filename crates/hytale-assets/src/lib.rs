//! `hytale-assets` — asset pack loading and typed Hytale assets.
//!
//! This crate owns the read-only asset VFS over `Assets.zip` and mod directories,
//! the store dependency graph and `Parent` inheritance resolver, the typed asset
//! structs, deterministic index-map id assignment, and the asset packet encoders.
//! It consumes protocol packet types but never depends on the world, network, or
//! server layers.

#![deny(clippy::all)]

pub mod common;
pub mod gameplay;
pub mod movement;
pub mod order;
pub mod pack;
pub mod packets;
pub mod parent;
pub mod registry;
pub mod translations;

pub use common::{CommonAssetError, CommonAssetInfo, CommonAssetRegistry};
pub use gameplay::{
    GameplayCombatConfig, GameplayConfigAsset, GameplayPlayerConfig, GameplayWorldConfig,
    DEFAULT_GAMEPLAY_CONFIG_ID,
};
pub use movement::{java_default_movement, MovementConfigAsset, DEFAULT_MOVEMENT_CONFIG_ID};
pub use order::{order_stores, StoreNode};
pub use pack::{AssetError, AssetKey, AssetPack, ParentProvider};
pub use packets::{AssetPacket, AssetPacketError, ConfigAssets, TagRegistry};
pub use parent::{merge_shallow, merge_values, ArrayMerge, MergeHook, ParentResolver};
pub use registry::{
    AssetCollection, AssetRecord, AssetRegistry, BlockSupport, BlockTypeAsset, BlockTypeSupport,
    Face, FluidAsset, MapKind, StoreSpec, SupportRequirement, TagPatternAsset, TagPatternNode,
    CHILD_STORES, INPUT_ACTION_DEFINITION, MOVEMENT_CONFIG, P0_STORES, TAG_PATTERN_STORE,
};
pub use translations::{load as load_translations, DEFAULT_LANGUAGE};
