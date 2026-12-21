//! P0 asset packet encoders.
//!
//! Java sends one `Update*` packet per asset store on join; `AssetDumper` dumped
//! the exact payloads to `testdata/golden/server/assets/`. This module builds
//! the same packets from the Rust [`AssetRegistry`].
//!
//! The file-backed stores whose ids match Java (BlockBoundingBoxes,
//! Environment, Fluid, PhysicalMaterial) can be byte-compared. `BlockType` and
//! `Item` contain Rust-owned ids for contained assets (see
//! [`crate::registry`]), so their envelopes are built from the same packet types
//! but cannot be byte-compared until the Java contained-asset order is modelled.
//!
//! Java serializes the packet maps in ascending integer key order because
//! `AssetDumper.canonicalizeMaps` sorts every protocol map first; the Rust
//! encoders use `BTreeMap` for the same order.

mod block_type;
mod child;
mod input_action;
mod item;
mod tag_pattern;

use std::collections::{BTreeMap, BTreeSet};

use hytale_protocol::generated::assets::{
    UpdateAbilityKeywords, UpdateAmbienceFX, UpdateBeamConfigs, UpdateBlockGroups,
    UpdateBlockHitboxes, UpdateBlockSets, UpdateConnectedBlockRuleSets, UpdateEntityEffects,
    UpdateEntityStatTypes, UpdateEntityUIComponents, UpdateEnvironments, UpdateEqualizerEffects,
    UpdateFieldcraftCategories, UpdateFluids, UpdateHitboxCollisionConfig, UpdateInteractions,
    UpdateItemCategories, UpdateItemPlayerAnimations, UpdateItemQualities, UpdateItemReticles,
    UpdateItemSoundSets, UpdateModelvfxs, UpdateMusicContainers, UpdateMusicTransitions,
    UpdateParticleSpawners, UpdateParticleSystems, UpdatePhysicalMaterials,
    UpdateProjectileConfigs, UpdateRecipes, UpdateRepulsionConfig, UpdateResourceTypes,
    UpdateReverbEffects, UpdateRootInteractions, UpdateSoundSets, UpdateStingers, UpdateTrails,
    UpdateUnarmedInteractions, UpdateWeathers,
};
use hytale_protocol::generated::common::{
    AOECircleSelector, AOECylinderSelector, AbilityKeyword, AmbienceFX, AmbienceFXAltitude,
    AmbienceFXAmbientBed, AmbienceFXBlockSoundSet, AmbienceFXConditions,
    AmbienceFXPhysicalMaterial, AmbienceFXSound, AmbienceFXSoundEffect, AmbienceFXSoundPlay3D,
    AmbienceStateWrite, AmbienceTransitionSpeed, AndConnectedBlockRule, ApplyEffectInteraction,
    ApplyForceInteraction, AudioCategoryDuckingRule, BarBeatDuration, BarBeatPosition, BeamConfig,
    BenchRequirement, BenchType, BlockConditionInteraction, BlockGroup, BlockSet, BlockTextures,
    BlockTypeConnectedBlockShape, BreakBlockInteraction, BuilderToolInteraction, CameraAxis,
    CameraNode, CameraSettings, CancelChainInteraction, ChainFlagInteraction, ChainingInteraction,
    ChangeActiveSlotInteraction, ChangeBlockInteraction, ChangeStatBehaviour,
    ChangeStatInteraction, ChangeStateInteraction, ChargingDelay, ChargingInteraction,
    ClearEntityEffectInteraction, Cloud, CollisionType, Color, ColorAlpha, ColorLight,
    CombatTextEntityUIAnimationEventType, CombatTextEntityUIComponentAnimationEvent,
    ComparisonOperator, ConditionInteraction, ConnectedBlockFaceTags, ConnectedBlockMatchType,
    ConnectedBlockPattern, ConnectedBlockRule, ConnectedBlockRuleSetAsset, ConnectedBlockShape,
    ConnectedBlockUpdateMode, CooldownConditionInteraction, CraftingRecipe, CurveType,
    DamageEntityInteraction, DestinationAlign, Direction, DonutSelector, DragEraseBlockInteraction,
    DragPlaceBlockInteraction, DurabilityConditionInteraction, Edge, EffectConditionInteraction,
    EffectDirection, EmitShape, EntityEffect, EntityPart, EntityStatEffects,
    EntityStatResetBehavior, EntityStatType, EntityUIComponent, EntityUIType, EqualizerEffect,
    ExtrudePlaceBlockInteraction, FXRenderMode, FaceTagConnectedBlockRule, FadeCurve, FailOnType,
    FirstClickInteraction, Fluid, FluidDrawType, FluidParticle, FogOptions, GameMode,
    GroundedConditionInteraction, HitSphere, Hitbox, HitboxCollisionConfig,
    HorizontalMusicContainer, HorizontalSelector, HorizontalSelectorDirection, InitialVelocity,
    Interaction, InteractionCooldown, InteractionTarget, InteractionType, IntersectionHighlight,
    ItemAnimation, ItemCategory, ItemGridInfoDisplayMode, ItemPlayerAnimations,
    ItemPullbackConfiguration, ItemQuality, ItemReticle, ItemReticleClientEvent, ItemReticleConfig,
    ItemSoundEvent, ItemSoundSet, LayerPlacement, LoopOption, Match, MaterialQuantity,
    MemoriesConditionInteraction, Model, ModelAttachment, ModelParticle, ModelVFX,
    ModifyInventoryInteraction, MovementConditionInteraction, MusicContainer, MusicMarker,
    MusicSync, MusicTransition, MusicTransitionType, NearFar, NotConnectedBlockRule, Opacity,
    OrConnectedBlockRule, OverlapBehavior as ProtocolOverlapBehavior, ParallelInteraction,
    Particle, ParticleAnimationFrame, ParticleAttractor, ParticleCollision,
    ParticleCollisionAction, ParticleCollisionBlockType, ParticleRotationInfluence,
    ParticleScaleRatioConstraint, ParticleSpawner, ParticleSpawnerGroup, ParticleSystem,
    ParticleUVOption, PhysicalMaterial, PhysicsConfig, PhysicsType, PickBlockInteraction,
    PlaceBlockInteraction, PlaceModeSelectInteraction, ProjectileConfig, ProjectileInteraction,
    RandomMode, RandomMusicContainer, Range, RangeVector2f, RangeVector3f, Rangeb, Rangef,
    RaycastSelector, RemoveEntityInteraction, RepeatInteraction, ReplaceInteraction,
    RepulsionConfig, ResetCooldownInteraction, ResourceType, ReverbEffect, RoofState,
    RootInteraction, RotationMode, SegmentMusicContainer, SelectInteraction, Selector,
    SelectorAnchor, SequenceMusicContainer, SerialInteraction, ShaderType, ShapeConnectedBlockRule,
    ShelterType, SimpleBlockInteraction, SimpleInteraction, SingleTrackMusicContainer, Size,
    SoftParticle, SoundCategory, SoundSet, SpaceSize, StabSelector, StateBinding, StateDelta,
    StateFade, StatsConditionInteraction, Stinger, StingerBinding, StingerShortLead,
    SubCategoryDefinition, SurfaceDrawPlaceBlockInteraction, SurfaceType, SwitchTo, SyncPoint,
    TagPatternConnectedBlockShape, TemplatedConnectedBlockShape, TempoSettings, Trail,
    TriggerCooldownInteraction, UVMotion, UVMotionCurveType, UpdateType, UseBlockInteraction,
    UseEntityInteraction, ValueType, Vector2i, Vector3i, WaitForDataFrom, Weather, WeatherParticle,
    WieldingInteraction, WiggleWeights, WorldEnvironment,
};
use hytale_protocol::generated::wire::{Packet, Vector2f, Vector3f, Wire};
use hytale_protocol::io::{ProtocolError, Writer};
use serde_json::Value;
use thiserror::Error;

use crate::packets::child::decibels_to_linear;
use crate::registry::{AssetCollection, AssetRegistry, TagPatternNode};

/// Errors from the asset packet encoders.
#[derive(Debug, Error)]
pub enum AssetPacketError {
    /// An indexed asset is missing its numeric id.
    #[error("asset `{key}` in {store} has no numeric id")]
    MissingId {
        /// Store name.
        store: &'static str,
        /// Asset key.
        key: String,
    },
    /// A decoded asset is not the expected JSON object/shape.
    #[error("invalid asset `{key}` in {store}: {message}")]
    InvalidAsset {
        /// Store name.
        store: &'static str,
        /// Asset key.
        key: String,
        /// What is wrong.
        message: String,
    },
    /// The wire encoder failed.
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
}

/// Result alias for the asset packet encoders.
pub type Result<T> = std::result::Result<T, AssetPacketError>;

/// A deterministic, Rust-owned tag index registry.
///
/// Java's global tag indexes come from the order the full 54-store asset graph
/// initializes. The Rust snapshot owns its block/item ids and its tag indexes
/// for the same reason: the client only needs the `ServerTags` map and every
/// asset packet to agree. Indexes are assigned alphabetically over every tag,
/// value, `key=value` composite and `TagPattern` `Equals` tag found in the
/// loaded documents. This differs from Java's creation order but is
/// deterministic and identical for repeated calls.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagRegistry {
    indexes: BTreeMap<String, i32>,
}

impl TagRegistry {
    /// Collect tags from every loaded asset document and tag pattern.
    pub fn from_assets(registry: &AssetRegistry) -> Self {
        let mut names = BTreeSet::new();
        for record in registry.environments.iter() {
            collect_tags(&record.value, &mut names);
        }
        for record in registry.fluids.iter() {
            collect_tags(&record.value.json, &mut names);
        }
        for record in registry.block_types.iter() {
            collect_tags(&record.value.json, &mut names);
        }
        for record in registry.items.iter() {
            collect_tags(&record.value, &mut names);
        }
        for record in registry.block_types.iter() {
            let json = &record.value.json;
            if let Some(name) = json.get("TransitionToTag").and_then(Value::as_str) {
                names.insert(name.to_string());
            }
            collect_support_tags(json.get("Support"), &mut names);
            collect_support_tags(json.get("Supporting"), &mut names);
        }
        // `EqualsTagOp.afterDecode` calls `getOrCreateTagIndex`, so a tag used
        // only by a pattern still receives a deterministic client index.
        for record in registry.tag_patterns.iter() {
            collect_pattern_tags(&record.value.pattern, &mut names);
        }
        // `ItemReticleConfig.processConfig` assigns every server-event key a
        // global tag index (`AssetRegistry.getOrCreateTagIndex`).
        for record in registry.item_reticles.iter() {
            if let Some(events) = record.value.get("ServerEvents").and_then(Value::as_object) {
                names.extend(events.keys().cloned());
            }
        }
        let indexes = names
            .into_iter()
            .enumerate()
            .map(|(index, name)| (name, index as i32))
            .collect();
        Self { indexes }
    }

    /// Look up a tag index.
    pub fn index(&self, tag: &str) -> Option<i32> {
        self.indexes.get(tag).copied()
    }

    /// The `ServerTags` packet payload.
    pub fn map(&self) -> BTreeMap<String, i32> {
        self.indexes.clone()
    }

    /// Expand an asset's `Tags` object into its tag index set.
    pub fn expanded(&self, tags: Option<&Value>) -> Option<Vec<i32>> {
        let tags = tags?.as_object()?;
        let mut found = BTreeSet::new();
        for (tag, values) in tags {
            if let Some(index) = self.index(tag) {
                found.insert(index);
            }
            if let Some(values) = values.as_array() {
                for value in values.iter().filter_map(Value::as_str) {
                    if let Some(index) = self.index(value) {
                        found.insert(index);
                    }
                    if let Some(index) = self.index(&format!("{tag}={value}")) {
                        found.insert(index);
                    }
                }
            }
        }
        (!found.is_empty()).then(|| found.into_iter().collect())
    }
}

fn collect_tags(value: &Value, names: &mut BTreeSet<String>) {
    let Some(tags) = value.get("Tags").and_then(Value::as_object) else {
        return;
    };
    for (tag, values) in tags {
        names.insert(tag.clone());
        if let Some(values) = values.as_array() {
            for value in values.iter().filter_map(Value::as_str) {
                names.insert(value.to_string());
                names.insert(format!("{tag}={value}"));
            }
        }
    }
}

fn collect_pattern_tags(pattern: &TagPatternNode, names: &mut BTreeSet<String>) {
    match pattern {
        TagPatternNode::Equals { tag } => {
            names.insert(tag.clone());
        }
        TagPatternNode::And { operands } | TagPatternNode::Or { operands } => {
            for operand in operands {
                collect_pattern_tags(operand, names);
            }
        }
        TagPatternNode::Not { pattern } => collect_pattern_tags(pattern, names),
    }
}

fn collect_support_tags(value: Option<&Value>, names: &mut BTreeSet<String>) {
    let Some(map) = value.and_then(Value::as_object) else {
        return;
    };
    for entries in map.values().filter_map(Value::as_array) {
        for entry in entries {
            if let Some(tag) = entry.get("TagId").and_then(Value::as_str) {
                names.insert(tag.to_string());
            }
        }
    }
}

/// One encoded, unframed asset packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetPacket {
    /// Store name that produced the packet.
    pub store: &'static str,
    /// Packet registry id.
    pub id: u32,
    /// Uncompressed, unframed wire payload.
    pub payload: Vec<u8>,
}

impl AssetPacket {
    fn encode<T: Packet + Wire>(store: &'static str, packet: &T) -> Result<Self> {
        let mut writer = Writer::new();
        packet.encode(&mut writer)?;
        Ok(Self {
            store,
            id: T::ID,
            payload: writer.into_inner(),
        })
    }
}

impl AssetRegistry {
    /// The config-asset packets and the matching `ServerTags` map.
    ///
    /// Java sends one init packet per store with a packet generator. This port
    /// encodes every enabled store. The order is dependency-driven: every
    /// numeric index reference arrives before its consumer.
    ///
    /// `BlockBoundingBoxes`/`PhysicalMaterial` → `SoundEvent` → `BlockSoundSet`
    /// → `FluidFX` → `Fluid` → `Environment` → `TagPattern` → `BlockType` →
    /// `BlockParticleSet`/`BlockBreakingDecal` → item child stores → `Item`.
    /// Tag indexes are owned by the Rust snapshot, so every packet and
    /// `ServerTags` agree.
    pub fn config_assets(&self) -> Result<ConfigAssets> {
        let tags = TagRegistry::from_assets(self);
        Ok(ConfigAssets {
            packets: vec![
                self.block_hitbox_packet()?,
                self.physical_material_packet()?,
                self.sound_event_packet()?,
                self.block_sound_set_packet()?,
                self.fluid_fx_packet()?,
                self.fluid_packet(&tags)?,
                self.environment_packet(&tags)?,
                self.tag_pattern_packet(&tags)?,
                self.block_type_packet(&tags)?,
                self.block_particle_set_packet()?,
                self.block_breaking_decal_packet()?,
                self.item_sound_set_packet()?,
                self.item_quality_packet()?,
                self.item_reticle_packet_with_tags(&tags)?,
                self.item_category_packet()?,
                self.item_player_animations_packet()?,
                self.entity_stat_types_packet()?,
                self.entity_effects_packet()?,
                self.projectile_configs_packet()?,
                self.weathers_packet(&tags)?,
                self.item_packet(&tags)?,
                // Release clients require every asset type to be initialized
                // before `WorldLoadFinished`, even when this port does not yet
                // model that store's content. Java always sends one `Update*`
                // packet per enabled store. The maps/vectors must be present
                // (empty), not null: the client dereferences them while
                // handling the packet.
                self.block_sets_packet()?,
                self.block_groups_packet()?,
                self.trails_packet()?,
                self.particle_systems_packet()?,
                self.particle_spawners_packet()?,
                self.model_vfxs_packet()?,
                self.fieldcraft_categories_packet()?,
                self.resource_types_packet()?,
                self.recipes_packet()?,
                self.ambience_fx_packet()?,
                self.interactions_packet()?,
                self.root_interactions_packet()?,
                // Java loads `InputActionDefinition` after `RootInteraction`
                // (and registers it after `BlockBoundingBoxes`); its configs
                // reference root-interaction indexes.
                self.input_action_configs_packet()?,
                self.unarmed_interactions_packet()?,
                self.entity_ui_components_packet()?,
                self.hitbox_collision_configs_packet()?,
                self.repulsion_configs_packet()?,
                self.sound_sets_packet()?,
                self.audio_category_packet()?,
                self.reverb_effects_packet()?,
                self.equalizer_effects_packet()?,
                self.music_containers_packet()?,
                self.audio_state_packet()?,
                self.connected_block_rule_sets_packet(&tags)?,
                self.music_transitions_packet()?,
                self.stingers_packet()?,
                self.beam_configs_packet()?,
                self.ability_keywords_packet()?,
            ],
            tags: tags.map(),
        })
    }

    /// The config-asset packets without the tag map.
    pub fn config_packets(&self) -> Result<Vec<AssetPacket>> {
        Ok(self.config_assets()?.packets)
    }

    /// `UpdateTagPatterns` (id 84) from the `TagPattern` store.
    pub fn tag_pattern_packet(&self, tags: &TagRegistry) -> Result<AssetPacket> {
        tag_pattern::tag_pattern_packet(self, tags)
    }

    /// `UpdateBlockTypes` (id 40) from the P0 `BlockType` store.
    pub fn block_type_packet(&self, tags: &TagRegistry) -> Result<AssetPacket> {
        block_type::block_type_packet(self, tags)
    }

    /// `UpdateItems` (id 54) from the P0 `Item` store.
    pub fn item_packet(&self, tags: &TagRegistry) -> Result<AssetPacket> {
        item::item_packet(self, tags)
    }

    /// `UpdateBlockSets` (id 46) from the `BlockSet` store.
    pub fn block_sets_packet(&self) -> Result<AssetPacket> {
        let block_ids: BTreeMap<String, i32> = self
            .block_types
            .iter()
            .filter_map(|record| Some((record.key.clone(), record.id?)))
            .collect();
        let all_blocks: BTreeSet<i32> = block_ids.values().copied().collect();
        let mut groups: BTreeMap<String, BTreeSet<i32>> = BTreeMap::new();
        let mut hitboxes: BTreeMap<String, BTreeSet<i32>> = BTreeMap::new();
        let mut categories: BTreeMap<String, BTreeSet<i32>> = BTreeMap::new();
        for record in self.block_types.iter() {
            let Some(id) = record.id else { continue };
            let json = &record.value.json;
            if let Some(group) = json.get("Group").and_then(Value::as_str) {
                groups.entry(group.to_string()).or_default().insert(id);
            }
            if let Some(hitbox) = json.get("HitboxType").and_then(Value::as_str) {
                let hitbox = hitbox.split('|').next().unwrap_or(hitbox);
                hitboxes.entry(hitbox.to_string()).or_default().insert(id);
            }
            if let Some(item) = self.items.get(&record.key) {
                for category in item
                    .value
                    .get("Categories")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    categories
                        .entry(category.to_string())
                        .or_default()
                        .insert(id);
                }
            }
        }

        let resolve_names = |values: Option<&Value>,
                             names: &BTreeMap<String, i32>,
                             result: &mut BTreeSet<i32>,
                             add: bool| {
            for pattern in values.and_then(Value::as_array).into_iter().flatten() {
                let Some(pattern) = pattern.as_str() else {
                    continue;
                };
                for (name, id) in names {
                    if glob_matches(pattern, name) {
                        if add {
                            result.insert(*id);
                        } else {
                            result.remove(id);
                        }
                    }
                }
            }
        };
        let resolve_groups = |values: Option<&Value>, result: &mut BTreeSet<i32>, add: bool| {
            for pattern in values.and_then(Value::as_array).into_iter().flatten() {
                let Some(pattern) = pattern.as_str() else {
                    continue;
                };
                for (name, ids) in &groups {
                    if glob_matches(pattern, name) {
                        for id in ids {
                            if add {
                                result.insert(*id);
                            } else {
                                result.remove(id);
                            }
                        }
                    }
                }
            }
        };
        let resolve_hitboxes = |values: Option<&Value>, result: &mut BTreeSet<i32>, add: bool| {
            for pattern in values.and_then(Value::as_array).into_iter().flatten() {
                let Some(pattern) = pattern.as_str() else {
                    continue;
                };
                for (name, ids) in &hitboxes {
                    if glob_matches(pattern, name) {
                        for id in ids {
                            if add {
                                result.insert(*id);
                            } else {
                                result.remove(id);
                            }
                        }
                    }
                }
            }
        };
        let resolve_categories = |values: Option<&Value>, result: &mut BTreeSet<i32>, add: bool| {
            for category_list in values.and_then(Value::as_array).into_iter().flatten() {
                let Some(list) = category_list.as_array() else {
                    continue;
                };
                let mut intersection: Option<BTreeSet<i32>> = None;
                for category in list.iter().filter_map(Value::as_str) {
                    let Some(ids) = categories.get(category) else {
                        intersection = Some(BTreeSet::new());
                        break;
                    };
                    intersection = Some(match intersection {
                        Some(current) => current.intersection(ids).copied().collect(),
                        None => ids.clone(),
                    });
                }
                for id in intersection.unwrap_or_default() {
                    if add {
                        result.insert(id);
                    } else {
                        result.remove(&id);
                    }
                }
            }
        };

        let mut block_sets = BTreeMap::new();
        for record in self.block_sets.iter() {
            let json = &record.value;
            let mut set = BTreeSet::new();
            if json
                .get("IncludeAll")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                set.extend(&all_blocks);
            }
            resolve_names(json.get("IncludeBlockTypes"), &block_ids, &mut set, true);
            resolve_groups(json.get("IncludeBlockGroups"), &mut set, true);
            resolve_hitboxes(json.get("IncludeHitboxTypes"), &mut set, true);
            resolve_categories(json.get("IncludeCategories"), &mut set, true);
            resolve_names(json.get("ExcludeBlockTypes"), &block_ids, &mut set, false);
            resolve_groups(json.get("ExcludeBlockGroups"), &mut set, false);
            resolve_hitboxes(json.get("ExcludeHitboxTypes"), &mut set, false);
            resolve_categories(json.get("ExcludeCategories"), &mut set, false);
            block_sets.insert(
                record.key.clone(),
                BlockSet {
                    name: Some(record.key.clone()),
                    blocks: Some(set.into_iter().collect()),
                },
            );
        }
        let packet = UpdateBlockSets {
            r#type: UpdateType::Init,
            block_sets: Some(block_sets),
        };
        AssetPacket::encode("BlockSet", &packet)
    }

    /// `UpdateBlockGroups` (id 78) from the `BlockGroup` store.
    ///
    /// Java `BlockGroup.toPacket` sends the raw `Blocks` string array. The
    /// client resolves the held block item's group through this store; leaving
    /// it out leaves the store null and crashes on the first block item in the
    /// hotbar.
    pub fn block_groups_packet(&self) -> Result<AssetPacket> {
        let mut groups = BTreeMap::new();
        for record in self.block_groups.iter() {
            let blocks = record
                .value
                .get("Blocks")
                .and_then(Value::as_array)
                .map(|values| {
                    values
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            groups.insert(
                record.key.clone(),
                BlockGroup {
                    names: Some(blocks),
                },
            );
        }
        let packet = UpdateBlockGroups {
            r#type: UpdateType::Init,
            groups: Some(groups),
        };
        AssetPacket::encode("BlockGroup", &packet)
    }

    /// `UpdateInteractions` (id 56) from the `Interaction` store.
    pub fn interactions_packet(&self) -> Result<AssetPacket> {
        let mut interactions = BTreeMap::new();
        for record in self.interactions.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "Interaction",
                key: record.key.clone(),
            })?;
            interactions.insert(id, interaction_node(self, &record.key, &record.value));
        }
        let packet = UpdateInteractions {
            r#type: UpdateType::Init,
            interactions: Some(interactions),
        };
        AssetPacket::encode("Interaction", &packet)
    }

    /// `UpdateRootInteractions` (id 57) from the `RootInteraction` store.
    pub fn root_interactions_packet(&self) -> Result<AssetPacket> {
        let mut interactions = BTreeMap::new();
        for record in self.root_interactions.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "RootInteraction",
                key: record.key.clone(),
            })?;
            interactions.insert(id, root_interaction(self, &record.key, &record.value));
        }
        let packet = UpdateRootInteractions {
            r#type: UpdateType::Init,
            interactions: Some(interactions),
        };
        AssetPacket::encode("RootInteraction", &packet)
    }

    /// `UpdateUnarmedInteractions` (id 63) from the `Empty` unarmed asset.
    ///
    /// Java maps every `InteractionType` of
    /// `UnarmedInteractions.DEFAULT_UNARMED_ID` to its root-interaction index.
    /// Sending only `SwapFrom` leaves an empty hand with no primary/use/pick
    /// chain, so the client never sends block-break or pick interactions.
    pub fn unarmed_interactions_packet(&self) -> Result<AssetPacket> {
        let mut interactions = BTreeMap::new();
        for (interaction_type, root_key) in &self.unarmed_interactions {
            interactions.insert(
                *interaction_type,
                self.root_interactions
                    .id_of(root_key)
                    .unwrap_or(INTERACTION_NOT_FOUND),
            );
        }
        let packet = UpdateUnarmedInteractions {
            r#type: UpdateType::Init,
            interactions: Some(interactions),
        };
        AssetPacket::encode("UnarmedInteraction", &packet)
    }

    /// `UpdateRecipes` (id 58) from the standalone `CraftingRecipe` store.
    pub fn recipes_packet(&self) -> Result<AssetPacket> {
        let mut recipes = BTreeMap::new();
        for record in self.recipes.iter() {
            recipes.insert(
                record.key.clone(),
                crafting_recipe(&record.key, &record.value),
            );
        }
        let packet = UpdateRecipes {
            r#type: UpdateType::Init,
            recipes: Some(recipes),
            removed_recipes: None,
        };
        AssetPacket::encode("Recipes", &packet)
    }

    /// `UpdateStingers` (id 92) from the `Stinger` store.
    pub fn stingers_packet(&self) -> Result<AssetPacket> {
        let mut stingers = BTreeMap::new();
        for record in self.stingers.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "Stinger",
                key: record.key.clone(),
            })?;
            stingers.insert(id, stinger(self, &record.key, &record.value));
        }
        let packet = UpdateStingers {
            r#type: UpdateType::Init,
            stingers: Some(stingers),
        };
        AssetPacket::encode("Stinger", &packet)
    }

    /// `UpdateMusicContainers` (id 88) from the `MusicContainer` store.
    pub fn music_containers_packet(&self) -> Result<AssetPacket> {
        let mut containers = BTreeMap::new();
        for record in self.music_containers.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "MusicContainer",
                key: record.key.clone(),
            })?;
            containers.insert(id, music_container(self, &record.key, &record.value));
        }
        let packet = UpdateMusicContainers {
            r#type: UpdateType::Init,
            music_containers: Some(containers),
        };
        AssetPacket::encode("MusicContainer", &packet)
    }

    /// `UpdateAmbienceFX` (id 72) from the `AmbienceFX` store.
    pub fn ambience_fx_packet(&self) -> Result<AssetPacket> {
        let mut ambience = BTreeMap::new();
        for record in self.ambience_fxs.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "AmbienceFX",
                key: record.key.clone(),
            })?;
            ambience.insert(id, ambience_fx(self, &record.key, &record.value));
        }
        let packet = UpdateAmbienceFX {
            r#type: UpdateType::Init,
            ambience_fx: Some(ambience),
        };
        AssetPacket::encode("AmbienceFX", &packet)
    }

    /// `UpdateConnectedBlockRuleSets` (id 90) from the
    /// `ConnectedBlockRuleSet` store.
    pub fn connected_block_rule_sets_packet(&self, tags: &TagRegistry) -> Result<AssetPacket> {
        let mut rule_sets = BTreeMap::new();
        for record in self.connected_block_rule_sets.iter() {
            rule_sets.insert(
                record.key.clone(),
                connected_block_rule_set(self, tags, &record.key, &record.value),
            );
        }
        let packet = UpdateConnectedBlockRuleSets {
            r#type: UpdateType::Init,
            rule_sets: Some(rule_sets),
        };
        AssetPacket::encode("ConnectedBlockRuleSet", &packet)
    }

    /// `UpdateMusicTransitions` (id 91) from the `MusicTransition` store.
    pub fn music_transitions_packet(&self) -> Result<AssetPacket> {
        let mut transitions = BTreeMap::new();
        for record in self.music_transitions.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "MusicTransition",
                key: record.key.clone(),
            })?;
            transitions.insert(id, music_transition(self, &record.key, &record.value));
        }
        let packet = UpdateMusicTransitions {
            r#type: UpdateType::Init,
            music_transitions: Some(transitions),
        };
        AssetPacket::encode("MusicTransition", &packet)
    }

    /// `UpdateParticleSystems` (id 49) from the `ParticleSystem` store.
    pub fn particle_systems_packet(&self) -> Result<AssetPacket> {
        let mut systems = BTreeMap::new();
        for record in self.particle_systems.iter() {
            systems.insert(
                record.key.clone(),
                particle_system(&record.key, &record.value),
            );
        }
        let packet = UpdateParticleSystems {
            r#type: UpdateType::Init,
            particle_systems: Some(systems),
            // Java's init packet leaves the removed list null.
            removed_particle_systems: None,
        };
        AssetPacket::encode("ParticleSystem", &packet)
    }

    /// `UpdateParticleSpawners` (id 50) from the `ParticleSpawner` store.
    pub fn particle_spawners_packet(&self) -> Result<AssetPacket> {
        let mut spawners = BTreeMap::new();
        for record in self.particle_spawners.iter() {
            spawners.insert(
                record.key.clone(),
                particle_spawner(&record.key, &record.value),
            );
        }
        let packet = UpdateParticleSpawners {
            r#type: UpdateType::Init,
            particle_spawners: Some(spawners),
            removed_particle_spawners: None,
        };
        AssetPacket::encode("ParticleSpawner", &packet)
    }

    /// `UpdateEntityUIComponents` (id 73) from the `EntityUIComponent` store.
    pub fn entity_ui_components_packet(&self) -> Result<AssetPacket> {
        let mut components = BTreeMap::new();
        for record in self.entity_ui_components.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "EntityUIComponent",
                key: record.key.clone(),
            })?;
            let json = &record.value;
            let entity_type = match json.get("Type").and_then(Value::as_str) {
                Some("CombatText") => EntityUIType::CombatText,
                _ => EntityUIType::EntityStat,
            };
            let hitbox_offset = json
                .get("HitboxOffset")
                .and_then(Value::as_object)
                .map(|offset| Vector2f {
                    x: offset.get("X").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                    y: offset.get("Y").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                })
                .unwrap_or_default();
            let offset_range = json
                .get("RandomPositionOffsetRange")
                .and_then(Value::as_object)
                .map(|offset| {
                    let range_of = |name: &str| -> Option<Rangef> {
                        let range = offset.get(name)?.as_object()?;
                        Some(Rangef {
                            min: range.get("Min").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                            max: range.get("Max").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                        })
                    };
                    RangeVector2f {
                        x: range_of("X"),
                        y: range_of("Y"),
                    }
                })
                .unwrap_or_default();
            let animation_events = json
                .get("AnimationEvents")
                .and_then(Value::as_array)
                .map(|events| {
                    events
                        .iter()
                        .filter_map(|event| {
                            let event = event.as_object()?;
                            let position_offset = event
                                .get("PositionOffset")
                                .and_then(Value::as_object)
                                .map(|offset| Vector2f {
                                    x: offset.get("X").and_then(Value::as_f64).unwrap_or(0.0)
                                        as f32,
                                    y: offset.get("Y").and_then(Value::as_f64).unwrap_or(0.0)
                                        as f32,
                                })
                                .unwrap_or_default();
                            Some(CombatTextEntityUIComponentAnimationEvent {
                                r#type: match event.get("Type").and_then(Value::as_str) {
                                    Some("Position") => {
                                        CombatTextEntityUIAnimationEventType::Position
                                    }
                                    Some("Opacity") => {
                                        CombatTextEntityUIAnimationEventType::Opacity
                                    }
                                    _ => CombatTextEntityUIAnimationEventType::Scale,
                                },
                                start_at: event
                                    .get("StartAt")
                                    .and_then(Value::as_f64)
                                    .unwrap_or(0.0)
                                    as f32,
                                end_at: event.get("EndAt").and_then(Value::as_f64).unwrap_or(0.0)
                                    as f32,
                                start_scale: event
                                    .get("StartScale")
                                    .and_then(Value::as_f64)
                                    .unwrap_or(0.0)
                                    as f32,
                                end_scale: event
                                    .get("EndScale")
                                    .and_then(Value::as_f64)
                                    .unwrap_or(0.0)
                                    as f32,
                                position_offset,
                                start_opacity: event
                                    .get("StartOpacity")
                                    .and_then(Value::as_f64)
                                    .unwrap_or(0.0)
                                    as f32,
                                end_opacity: event
                                    .get("EndOpacity")
                                    .and_then(Value::as_f64)
                                    .unwrap_or(0.0)
                                    as f32,
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            components.insert(
                id,
                EntityUIComponent {
                    r#type: entity_type,
                    hitbox_offset,
                    unknown: false,
                    entity_stat_index: json
                        .get("EntityStat")
                        .and_then(Value::as_str)
                        .and_then(|stat| self.entity_stat_id(stat))
                        .unwrap_or(0),
                    combat_text_random_position_offset_range: offset_range,
                    combat_text_viewport_margin: number(json, "ViewportMargin") as f32,
                    combat_text_duration: number(json, "Duration") as f32,
                    combat_text_hit_angle_modifier_strength: number(
                        json,
                        "HitAngleModifierStrength",
                    ) as f32,
                    combat_text_font_size: number(json, "FontSize") as f32,
                    combat_text_color: color(json.get("TextColor")).unwrap_or_default(),
                    combat_text_animation_events: animation_events,
                },
            );
        }
        let packet = UpdateEntityUIComponents {
            r#type: UpdateType::Init,
            components: Some(components),
        };
        AssetPacket::encode("EntityUIComponent", &packet)
    }

    /// `UpdateModelvfxs` (id 53) from the `ModelVFX` store.
    pub fn model_vfxs_packet(&self) -> Result<AssetPacket> {
        let mut model_vfxs = BTreeMap::new();
        for record in self.model_vfxs.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "ModelVFX",
                key: record.key.clone(),
            })?;
            let json = &record.value;
            model_vfxs.insert(
                id,
                ModelVFX {
                    id: Some(record.key.clone()),
                    switch_to: match json.get("SwitchTo").and_then(Value::as_str) {
                        Some("PostColor") => SwitchTo::PostColor,
                        Some("Distortion") => SwitchTo::Distortion,
                        Some("Transparency") => SwitchTo::Transparency,
                        Some("AlphaTransparency") => SwitchTo::AlphaTransparency,
                        _ => SwitchTo::Disappear,
                    },
                    effect_direction: match json.get("EffectDirection").and_then(Value::as_str) {
                        Some("BottomUp") => EffectDirection::BottomUp,
                        Some("TopDown") => EffectDirection::TopDown,
                        Some("ToCenter") => EffectDirection::ToCenter,
                        Some("FromCenter") => EffectDirection::FromCenter,
                        _ => EffectDirection::None,
                    },
                    animation_duration: number(json, "AnimationDuration") as f32,
                    animation_range: json.get("AnimationRange").and_then(Value::as_object).map(
                        |range| Vector2f {
                            x: range.get("X").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                            y: range.get("Y").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                        },
                    ),
                    loop_option: match json.get("LoopOption").and_then(Value::as_str) {
                        Some("Loop") => LoopOption::Loop,
                        Some("LoopMirror") => LoopOption::LoopMirror,
                        _ => LoopOption::PlayOnce,
                    },
                    curve_type: match json.get("CurveType").and_then(Value::as_str) {
                        Some("QuartIn") => CurveType::QuartIn,
                        Some("QuartOut") => CurveType::QuartOut,
                        Some("QuartInOut") => CurveType::QuartInOut,
                        _ => CurveType::Linear,
                    },
                    highlight_color: color(json.get("HighlightColor")),
                    highlight_thickness: number(json, "HighlightThickness") as f32,
                    use_bloom_on_highlight: json
                        .get("UseBloomOnHighlight")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    use_progessive_highlight: json
                        .get("UseProgessiveHighlight")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    noise_scale: json
                        .get("NoiseScale")
                        .and_then(Value::as_object)
                        .map(|scale| Vector2f {
                            x: scale.get("X").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                            y: scale.get("Y").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                        }),
                    noise_scroll_speed: json
                        .get("NoiseScrollSpeed")
                        .and_then(Value::as_object)
                        .map(|speed| Vector2f {
                            x: speed.get("X").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                            y: speed.get("Y").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                        }),
                    post_color: color(json.get("PostColor")),
                    post_color_opacity: number(json, "PostColorOpacity") as f32,
                    opacity: number(json, "Opacity") as f32,
                },
            );
        }
        let packet = UpdateModelvfxs {
            r#type: UpdateType::Init,
            model_vf_xs: Some(model_vfxs),
        };
        AssetPacket::encode("ModelVFX", &packet)
    }

    /// `UpdateTrails` (id 48) from the `Trail` store.
    pub fn trails_packet(&self) -> Result<AssetPacket> {
        let mut trails = BTreeMap::new();
        for record in self.trails.iter() {
            let json = &record.value;
            let start = json.get("Start").and_then(edge);
            let end = json.get("End").and_then(edge);
            let animation = json.get("Animation").and_then(Value::as_object);
            trails.insert(
                record.key.clone(),
                Trail {
                    id: Some(record.key.clone()),
                    texture: json
                        .get("TexturePath")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                    life_span: json.get("LifeSpan").and_then(Value::as_i64).unwrap_or(0) as i32,
                    roll: number(json, "Roll") as f32,
                    start,
                    end,
                    light_influence: number(json, "LightInfluence") as f32,
                    render_mode: match json.get("RenderMode").and_then(Value::as_str) {
                        Some("BlendAdd") => FXRenderMode::BlendAdd,
                        Some("Erosion") => FXRenderMode::Erosion,
                        Some("Distortion") => FXRenderMode::Distortion,
                        _ => FXRenderMode::BlendLinear,
                    },
                    intersection_highlight: None,
                    smooth: json.get("Smooth").and_then(Value::as_bool).unwrap_or(false),
                    frame_size: animation
                        .and_then(|animation| animation.get("FrameSize"))
                        .and_then(Value::as_object)
                        .map(|size| Vector2i {
                            x: size.get("X").and_then(Value::as_i64).unwrap_or(0) as i32,
                            y: size.get("Y").and_then(Value::as_i64).unwrap_or(0) as i32,
                        }),
                    frame_range: animation
                        .and_then(|animation| animation.get("FrameRange"))
                        .and_then(Value::as_object)
                        .map(|range| Range {
                            min: range.get("Min").and_then(Value::as_i64).unwrap_or(0) as i32,
                            max: range.get("Max").and_then(Value::as_i64).unwrap_or(0) as i32,
                        }),
                    frame_life_span: animation
                        .and_then(|animation| animation.get("FrameLifeSpan"))
                        .and_then(Value::as_i64)
                        .unwrap_or(0) as i32,
                },
            );
        }
        let packet = UpdateTrails {
            r#type: UpdateType::Init,
            trails: Some(trails),
        };
        AssetPacket::encode("Trail", &packet)
    }

    /// `UpdateHitboxCollisionConfig` (id 74).
    pub fn hitbox_collision_configs_packet(&self) -> Result<AssetPacket> {
        let mut configs = BTreeMap::new();
        for record in self.hitbox_collision_configs.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "HitboxCollisionConfig",
                key: record.key.clone(),
            })?;
            let json = &record.value;
            configs.insert(
                id,
                HitboxCollisionConfig {
                    collision_type: match json.get("CollisionType").and_then(Value::as_str) {
                        Some("Soft") => CollisionType::Soft,
                        _ => CollisionType::Hard,
                    },
                    soft_collision_offset_ratio: number(json, "SoftCollisionOffsetRatio") as f32,
                    rotate_hitbox: json
                        .get("RotateHitbox")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    allow_entity_anchoring: json
                        .get("AllowEntityAnchoring")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    rotate_anchored_entities: json
                        .get("RotateAnchoredEntities")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                },
            );
        }
        let packet = UpdateHitboxCollisionConfig {
            r#type: UpdateType::Init,
            hitbox_collision_configs: Some(configs),
        };
        AssetPacket::encode("HitboxCollisionConfig", &packet)
    }

    /// `UpdateRepulsionConfig` (id 75).
    pub fn repulsion_configs_packet(&self) -> Result<AssetPacket> {
        let mut configs = BTreeMap::new();
        for record in self.repulsion_configs.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "RepulsionConfig",
                key: record.key.clone(),
            })?;
            let json = &record.value;
            configs.insert(
                id,
                RepulsionConfig {
                    radius: number(json, "Radius") as f32,
                    min_force: number(json, "MinForce") as f32,
                    max_force: number(json, "MaxForce") as f32,
                },
            );
        }
        let packet = UpdateRepulsionConfig {
            r#type: UpdateType::Init,
            repulsion_configs: Some(configs),
        };
        AssetPacket::encode("RepulsionConfig", &packet)
    }

    /// `UpdateAbilityKeywords` (id 94).
    pub fn ability_keywords_packet(&self) -> Result<AssetPacket> {
        let mut keywords = BTreeMap::new();
        for record in self.ability_keywords.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "AbilityKeyword",
                key: record.key.clone(),
            })?;
            let json = &record.value;
            keywords.insert(
                id,
                AbilityKeyword {
                    id: Some(record.key.clone()),
                    translation_key: json
                        .get("Name")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                    show_on_tooltip: json
                        .get("ShowOnTooltip")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                },
            );
        }
        let packet = UpdateAbilityKeywords {
            r#type: UpdateType::Init,
            max_id: next_id(&self.ability_keywords, "AbilityKeyword")?,
            ability_keywords: Some(keywords),
        };
        AssetPacket::encode("AbilityKeyword", &packet)
    }

    /// `UpdateReverbEffects` (id 81) from the `ReverbEffect` store.
    pub fn reverb_effects_packet(&self) -> Result<AssetPacket> {
        let mut effects = BTreeMap::new();
        for record in self.reverb_effects.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "ReverbEffect",
                key: record.key.clone(),
            })?;
            let json = &record.value;
            effects.insert(
                id,
                ReverbEffect {
                    id: Some(record.key.clone()),
                    dry_gain: number(json, "DryGain") as f32,
                    modal_density: number(json, "ModalDensity") as f32,
                    diffusion: number(json, "Diffusion") as f32,
                    gain: number(json, "Gain") as f32,
                    high_frequency_gain: number(json, "HighFrequencyGain") as f32,
                    decay_time: number(json, "DecayTime") as f32,
                    high_frequency_decay_ratio: number(json, "HighFrequencyDecayRatio") as f32,
                    reflection_gain: number(json, "ReflectionGain") as f32,
                    reflection_delay: number(json, "ReflectionDelay") as f32,
                    late_reverb_gain: number(json, "LateReverbGain") as f32,
                    late_reverb_delay: number(json, "LateReverbDelay") as f32,
                    room_rolloff_factor: number(json, "RoomRolloffFactor") as f32,
                    air_absorption_high_frequency_gain: number(
                        json,
                        "AirAbsorbptionHighFrequencyGain",
                    ) as f32,
                    limit_decay_high_frequency: json
                        .get("LimitDecayHighFrequency")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                },
            );
        }
        let packet = UpdateReverbEffects {
            r#type: UpdateType::Init,
            effects: Some(effects),
        };
        AssetPacket::encode("ReverbEffect", &packet)
    }

    /// `UpdateEqualizerEffects` (id 82) from the `EqualizerEffect` store.
    pub fn equalizer_effects_packet(&self) -> Result<AssetPacket> {
        let mut effects = BTreeMap::new();
        for record in self.equalizer_effects.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "EqualizerEffect",
                key: record.key.clone(),
            })?;
            let json = &record.value;
            effects.insert(
                id,
                EqualizerEffect {
                    id: Some(record.key.clone()),
                    low_gain: number(json, "LowGain") as f32,
                    low_cut_off: number(json, "LowCutOff") as f32,
                    low_mid_gain: number(json, "LowMidGain") as f32,
                    low_mid_center: number(json, "LowMidCenter") as f32,
                    low_mid_width: number(json, "LowMidWidth") as f32,
                    high_mid_gain: number(json, "HighMidGain") as f32,
                    high_mid_center: number(json, "HighMidCenter") as f32,
                    high_mid_width: number(json, "HighMidWidth") as f32,
                    high_gain: number(json, "HighGain") as f32,
                    high_cut_off: number(json, "HighCutOff") as f32,
                },
            );
        }
        let packet = UpdateEqualizerEffects {
            r#type: UpdateType::Init,
            effects: Some(effects),
        };
        AssetPacket::encode("EqualizerEffect", &packet)
    }

    /// `UpdateSoundSets` (id 79) from the `SoundSet` store.
    pub fn sound_sets_packet(&self) -> Result<AssetPacket> {
        let mut sound_sets = BTreeMap::new();
        for record in self.sound_sets.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "SoundSet",
                key: record.key.clone(),
            })?;
            let json = &record.value;
            let sounds = json
                .get("SoundEvents")
                .and_then(Value::as_object)
                .map(|events| {
                    events
                        .iter()
                        .filter_map(|(name, value)| {
                            let event = value.as_str()?;
                            Some((name.clone(), self.sound_events.id_of(event).unwrap_or(0)))
                        })
                        .collect::<BTreeMap<_, _>>()
                })
                .filter(|sounds| !sounds.is_empty());
            let category = match json.get("Category").and_then(Value::as_str) {
                Some("Music") => SoundCategory::Music,
                Some("Ambient") => SoundCategory::Ambient,
                Some("UI") => SoundCategory::UI,
                Some("Voice") => SoundCategory::Voice,
                _ => SoundCategory::SFX,
            };
            sound_sets.insert(
                id,
                SoundSet {
                    id: Some(record.key.clone()),
                    sounds,
                    category,
                },
            );
        }
        let packet = UpdateSoundSets {
            r#type: UpdateType::Init,
            sound_sets: Some(sound_sets),
        };
        AssetPacket::encode("SoundSet", &packet)
    }

    /// `UpdateResourceTypes` (id 59) from the `ResourceType` store.
    pub fn resource_types_packet(&self) -> Result<AssetPacket> {
        let mut resource_types = BTreeMap::new();
        for record in self.resource_types.iter() {
            resource_types.insert(
                record.key.clone(),
                ResourceType {
                    id: Some(record.key.clone()),
                    icon: record
                        .value
                        .get("Icon")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                },
            );
        }
        let packet = UpdateResourceTypes {
            r#type: UpdateType::Init,
            resource_types: Some(resource_types),
        };
        AssetPacket::encode("ResourceType", &packet)
    }

    /// `UpdateFieldcraftCategories` (id 58) from the `FieldcraftCategory` store.
    pub fn fieldcraft_categories_packet(&self) -> Result<AssetPacket> {
        let categories = self
            .fieldcraft_categories
            .iter()
            .map(|record| ItemCategory {
                id: record.key.clone(),
                name: record
                    .value
                    .get("Name")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                icon: record
                    .value
                    .get("Icon")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                order: record
                    .value
                    .get("Order")
                    .and_then(Value::as_i64)
                    .unwrap_or(0) as i32,
                info_display_mode: ItemGridInfoDisplayMode::default(),
                children: None,
                sub_categories: None,
            })
            .collect();
        let packet = UpdateFieldcraftCategories {
            r#type: UpdateType::Init,
            item_categories: Some(categories),
        };
        AssetPacket::encode("FieldcraftCategory", &packet)
    }

    /// `UpdateBeamConfigs` (id 93) from the `Beam` store.
    pub fn beam_configs_packet(&self) -> Result<AssetPacket> {
        let mut beam_configs = BTreeMap::new();
        for record in self.beams.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "Beam",
                key: record.key.clone(),
            })?;
            beam_configs.insert(
                id,
                BeamConfig {
                    texture: record
                        .value
                        .get("TexturePath")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                },
            );
        }
        let packet = UpdateBeamConfigs {
            r#type: UpdateType::Init,
            max_id: next_id(&self.beams, "Beam")?,
            beam_configs: Some(beam_configs),
        };
        AssetPacket::encode("BeamConfig", &packet)
    }

    /// `UpdateItemSoundSets` (id 43) from the `ItemSoundSet` store.
    pub fn item_sound_set_packet(&self) -> Result<AssetPacket> {
        let mut sets = BTreeMap::new();
        for record in self.item_sound_sets.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "ItemSoundSet",
                key: record.key.clone(),
            })?;
            let mut indices = BTreeMap::new();
            if let Some(events) = record.value.get("SoundEvents").and_then(Value::as_object) {
                for (name, value) in events {
                    let event = match name.as_str() {
                        "Drag" => ItemSoundEvent::Drag,
                        "Drop" => ItemSoundEvent::Drop,
                        other => {
                            return Err(invalid(
                                "ItemSoundSet",
                                &record.key,
                                format!("unknown ItemSoundEvent `{other}`"),
                            ))
                        }
                    };
                    let sound = value.as_str().ok_or_else(|| {
                        invalid(
                            "ItemSoundSet",
                            &record.key,
                            "SoundEvents values must be strings",
                        )
                    })?;
                    let index = self.sound_event_index(sound).ok_or_else(|| {
                        invalid(
                            "ItemSoundSet",
                            &record.key,
                            format!("missing SoundEvent `{sound}`"),
                        )
                    })?;
                    indices.insert(event, index);
                }
            }
            sets.insert(
                id,
                ItemSoundSet {
                    // Java `processConfig` always assigns a (possibly empty)
                    // index map.
                    id: record.key.clone(),
                    sound_event_indices: indices,
                },
            );
        }
        let packet = UpdateItemSoundSets {
            r#type: UpdateType::Init,
            item_sound_sets: Some(sets),
        };
        AssetPacket::encode("ItemSoundSet", &packet)
    }

    /// `UpdateItemQualities` (id 55) from the `ItemQuality` store.
    pub fn item_quality_packet(&self) -> Result<AssetPacket> {
        let mut qualities = BTreeMap::new();
        for record in self.item_qualities.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "ItemQuality",
                key: record.key.clone(),
            })?;
            let json = &record.value;
            qualities.insert(
                id,
                ItemQuality {
                    id: Some(record.key.clone()),
                    item_tooltip_texture: text(json, "ItemTooltipTexture"),
                    item_tooltip_arrow_texture: text(json, "ItemTooltipArrowTexture"),
                    slot_texture: text(json, "SlotTexture"),
                    block_slot_texture: text(json, "BlockSlotTexture"),
                    special_slot_texture: text(json, "SpecialSlotTexture"),
                    text_color: color(json.get("TextColor")),
                    localization_key: text(json, "LocalizationKey"),
                    visible_quality_label: boolean(json, "VisibleQualityLabel", false),
                    render_special_slot: boolean(json, "RenderSpecialSlot", false),
                    hide_from_search: boolean(json, "HideFromSearch", false),
                },
            );
        }
        let packet = UpdateItemQualities {
            r#type: UpdateType::Init,
            item_qualities: Some(qualities),
        };
        AssetPacket::encode("ItemQuality", &packet)
    }

    /// `UpdateItemReticles` (id 57) from the `ItemReticleConfig` store.
    pub fn item_reticle_packet(&self) -> Result<AssetPacket> {
        let tags = TagRegistry::from_assets(self);
        self.item_reticle_packet_with_tags(&tags)
    }

    fn item_reticle_packet_with_tags(&self, tags: &TagRegistry) -> Result<AssetPacket> {
        let event_indexes = tags.map();
        let mut reticles = BTreeMap::new();
        for record in self.item_reticles.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "ItemReticleConfig",
                key: record.key.clone(),
            })?;
            let json = &record.value;
            let base = json.get("Base").and_then(Value::as_array).map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>()
            });

            let server_events = match json.get("ServerEvents").and_then(Value::as_object) {
                Some(events) if !events.is_empty() => {
                    let mut map = BTreeMap::new();
                    for (event, value) in events {
                        let index = event_indexes.get(event).copied().ok_or_else(|| {
                            invalid(
                                "ItemReticleConfig",
                                &record.key,
                                format!("missing server event `{event}`"),
                            )
                        })?;
                        map.insert(index, reticle(value, 0.25));
                    }
                    Some(map)
                }
                _ => None,
            };

            let client_events = match json.get("ClientEvents").and_then(Value::as_object) {
                Some(events) if !events.is_empty() => {
                    let mut map = BTreeMap::new();
                    for (event, value) in events {
                        let event = reticle_client_event(event).ok_or_else(|| {
                            invalid(
                                "ItemReticleConfig",
                                &record.key,
                                format!("unknown ItemReticleClientEvent `{event}`"),
                            )
                        })?;
                        map.insert(event, reticle(value, 0.0));
                    }
                    Some(map)
                }
                _ => None,
            };

            reticles.insert(
                id,
                ItemReticleConfig {
                    // Java `toPacket` does not set the id.
                    id: None,
                    base,
                    server_events,
                    client_events,
                },
            );
        }
        let packet = UpdateItemReticles {
            r#type: UpdateType::Init,
            item_reticle_configs: Some(reticles),
        };
        AssetPacket::encode("ItemReticleConfig", &packet)
    }

    /// `UpdateItemCategories` (id 56) from the `ItemCategory` store.
    pub fn item_category_packet(&self) -> Result<AssetPacket> {
        let mut records: Vec<_> = self.item_categories.iter().collect();
        // The Java dumper hands the generator assets in sorted key order, and
        // `ItemCategoryPacketGenerator` preserves that array order.
        records.sort_by(|a, b| a.key.cmp(&b.key));
        let categories = records
            .into_iter()
            .map(|record| item_category(&record.key, &record.value, true))
            .collect::<Result<Vec<_>>>()?;
        let packet = UpdateItemCategories {
            r#type: UpdateType::Init,
            item_categories: categories,
        };
        AssetPacket::encode("ItemCategory", &packet)
    }

    /// `UpdateItemPlayerAnimations` (id 52) from the `ItemPlayerAnimations`
    /// store.
    pub fn item_player_animations_packet(&self) -> Result<AssetPacket> {
        let mut animations = BTreeMap::new();
        for record in self.item_player_animations.iter() {
            animations.insert(
                record.key.clone(),
                item_player_animations(&record.key, &record.value)?,
            );
        }
        let packet = UpdateItemPlayerAnimations {
            r#type: UpdateType::Init,
            item_player_animations: Some(animations),
        };
        AssetPacket::encode("ItemPlayerAnimations", &packet)
    }

    /// `UpdateEntityStatTypes` from the `EntityStatType` store.
    pub fn entity_stat_types_packet(&self) -> Result<AssetPacket> {
        let mut types = BTreeMap::new();
        for record in self.entity_stat_types.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "EntityStatType",
                key: record.key.clone(),
            })?;
            let json = &record.value;
            let number = |name: &str| -> f32 {
                json.get(name)
                    .and_then(Value::as_f64)
                    .map(|value| value as f32)
                    .unwrap_or(0.0)
            };
            types.insert(
                id,
                EntityStatType {
                    id: Some(record.key.clone()),
                    value: number("InitialValue"),
                    min: number("Min"),
                    max: number("Max"),
                    min_value_effects: stat_effects(json.get("MinValueEffects")),
                    max_value_effects: stat_effects(json.get("MaxValueEffects")),
                    reset_behavior: match json.get("ResetType").and_then(Value::as_str) {
                        Some("MaxValue") => EntityStatResetBehavior::MaxValue,
                        _ => EntityStatResetBehavior::InitialValue,
                    },
                    hide_from_tooltip: json
                        .get("HideFromTooltip")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                },
            );
        }
        let packet = UpdateEntityStatTypes {
            r#type: UpdateType::Init,
            types: Some(types),
        };
        AssetPacket::encode("EntityStatType", &packet)
    }

    /// `UpdateEntityEffects` from the `EntityEffect` store.
    pub fn entity_effects_packet(&self) -> Result<AssetPacket> {
        let mut effects = BTreeMap::new();
        for record in self.entity_effects.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "EntityEffect",
                key: record.key.clone(),
            })?;
            let json = &record.value;
            let sound = |name: &str| -> i32 {
                json.get(name)
                    .and_then(Value::as_str)
                    .and_then(|id| self.sound_events.id_of(id))
                    .unwrap_or(0)
            };
            let overlap = match json.get("OverlapBehavior").and_then(Value::as_str) {
                Some("Overwrite") => ProtocolOverlapBehavior::Overwrite,
                Some("Extend") => ProtocolOverlapBehavior::Extend,
                _ => ProtocolOverlapBehavior::Ignore,
            };
            let value_type = match json.get("ValueType").and_then(Value::as_str) {
                Some("Percent") | Some("PERCENT") => ValueType::Percent,
                _ => ValueType::Absolute,
            };
            let mut stat_modifiers = BTreeMap::new();
            for (stat, amount) in json
                .get("StatModifiers")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
            {
                if let Some(stat) = self.entity_stat_id(stat) {
                    stat_modifiers.insert(stat, amount.as_f64().unwrap_or(0.0) as f32);
                }
            }
            let model_attachments = json
                .get("ModelAttachments")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(model_attachment).collect());
            let cosmetics_to_hide =
                json.get("CosmeticsToHide")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .filter_map(item::cosmetic)
                            .collect()
                    });
            effects.insert(
                id,
                EntityEffect {
                    id: Some(record.key.clone()),
                    name: text(json, "Name"),
                    application_effects: None,
                    world_removal_sound_event_index: sound("WorldRemovalSoundEventId"),
                    local_removal_sound_event_index: sound("LocalRemovalSoundEventId"),
                    model_override: None,
                    model_attachments,
                    cosmetics_to_hide,
                    duration: json.get("Duration").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                    infinite: json
                        .get("Infinite")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    debuff: json.get("Debuff").and_then(Value::as_bool).unwrap_or(false),
                    status_effect_icon: text(json, "StatusEffectIcon"),
                    overlap_behavior: overlap,
                    damage_calculator_cooldown: json
                        .get("DamageCalculatorCooldown")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0),
                    stat_modifiers: (!stat_modifiers.is_empty()).then_some(stat_modifiers),
                    value_type,
                },
            );
        }
        let packet = UpdateEntityEffects {
            r#type: UpdateType::Init,
            entity_effects: Some(effects),
        };
        AssetPacket::encode("EntityEffect", &packet)
    }

    /// `UpdateProjectileConfigs` (id 85) from `ProjectileConfig`.
    pub fn projectile_configs_packet(&self) -> Result<AssetPacket> {
        let mut configs = BTreeMap::new();
        for record in self.projectile_configs.iter() {
            let json = &record.value;
            let physics = json.get("Physics").map(|physics| PhysicsConfig {
                r#type: PhysicsType::Standard,
                density: number(physics, "Density"),
                gravity: number(physics, "Gravity"),
                bounciness: number(physics, "Bounciness"),
                bounce_count: number(physics, "BounceCount") as i32,
                bounce_limit: number(physics, "BounceLimit"),
                sticks_vertically: boolean(physics, "SticksVertically", false),
                compute_yaw: boolean(physics, "ComputeYaw", false),
                compute_pitch: boolean(physics, "ComputePitch", false),
                rotation_mode: match physics
                    .get("RotationMode")
                    .and_then(Value::as_str)
                    .unwrap_or("None")
                {
                    "Velocity" => RotationMode::Velocity,
                    "VelocityDamped" => RotationMode::VelocityDamped,
                    "VelocityRoll" => RotationMode::VelocityRoll,
                    _ => RotationMode::None,
                },
                move_out_of_solid_speed: number(physics, "MoveOutOfSolidSpeed"),
                terminal_velocity_air: number(physics, "TerminalVelocityAir"),
                density_air: number(physics, "DensityAir"),
                terminal_velocity_water: number(physics, "TerminalVelocityWater"),
                density_water: number(physics, "DensityWater"),
                hit_water_impulse_loss: number(physics, "HitWaterImpulseLoss"),
                rotation_force: number(physics, "RotationForce"),
                speed_rotation_factor: number(physics, "SpeedRotationFactor") as f32,
                swimming_damping_factor: number(physics, "SwimmingDampingFactor"),
                allow_rolling: boolean(physics, "AllowRolling", false),
                rolling_friction_factor: number(physics, "RollingFrictionFactor"),
                rolling_speed: number(physics, "RollingSpeed") as f32,
            });
            let model = text(json, "Model").map(|asset_id| Model {
                asset_id: Some(asset_id),
                scale: 1.0,
                ..Model::default()
            });
            // Java `HitSphereConfig` and the field defaults on
            // `ProjectileConfig` (`HitBoxScale = 1`).
            let hit_sphere = json
                .get("HitSphere")
                .and_then(Value::as_object)
                .map(|sphere| HitSphere {
                    radius: map_number(sphere, "Radius"),
                });
            let hit_box_scale = json
                .get("HitBoxScale")
                .and_then(Value::as_f64)
                .unwrap_or(1.0) as f32;
            let minimum_hit_box_dimension = json
                .get("MinimumHitBoxDimension")
                .and_then(Value::as_f64)
                .unwrap_or(0.0) as f32;
            configs.insert(
                record.key.clone(),
                ProjectileConfig {
                    physics_config: physics,
                    model,
                    launch_force: json
                        .get("LaunchForce")
                        .and_then(Value::as_f64)
                        .unwrap_or(1.0),
                    spawn_offset: json.get("SpawnOffset").map(|offset| Vector3f {
                        x: number(offset, "X") as f32,
                        y: number(offset, "Y") as f32,
                        z: number(offset, "Z") as f32,
                    }),
                    rotation_offset: json
                        .get("SpawnRotationOffset")
                        .and_then(Value::as_object)
                        .map(|rotation| Direction {
                            pitch: map_number(rotation, "Pitch") as f32 * DEG_TO_RAD,
                            yaw: map_number(rotation, "Yaw") as f32 * DEG_TO_RAD,
                            roll: map_number(rotation, "Roll") as f32 * DEG_TO_RAD,
                        }),
                    rotate_spawn_offset_by_pitch: boolean(json, "RotateSpawnOffsetByPitch", true),
                    rotate_spawn_offset_by_yaw: boolean(json, "RotateSpawnOffsetByYaw", true),
                    interactions: None,
                    launch_local_sound_event_index: sound_index(
                        self,
                        json,
                        "LaunchLocalSoundEventId",
                    ),
                    launch_world_sound_event_index: sound_index(
                        self,
                        json,
                        "LaunchWorldSoundEventId",
                    ),
                    projectile_sound_event_index: sound_index(self, json, "ProjectileSoundEventId"),
                    min_scale: json.get("MinScale").and_then(Value::as_f64).unwrap_or(1.0) as f32,
                    max_scale: json.get("MaxScale").and_then(Value::as_f64).unwrap_or(1.0) as f32,
                    hit_sphere,
                    hit_box_scale,
                    minimum_hit_box_dimension,
                },
            );
        }
        let packet = UpdateProjectileConfigs {
            r#type: UpdateType::Init,
            configs: Some(configs),
            removed_configs: None,
        };
        AssetPacket::encode("ProjectileConfig", &packet)
    }

    /// `UpdateWeathers` (id 47) from the `Weather` store.
    pub fn weathers_packet(&self, tags: &TagRegistry) -> Result<AssetPacket> {
        fn time_float(value: Option<&Value>) -> Option<Vec<(f32, f32)>> {
            let entries = value?.as_array()?;
            let values: Vec<(f32, f32)> = entries
                .iter()
                .filter_map(|entry| {
                    Some((
                        entry.get("Hour").and_then(Value::as_f64)? as f32,
                        entry.get("Value").and_then(Value::as_f64)? as f32,
                    ))
                })
                .collect();
            (!values.is_empty()).then_some(values)
        }
        fn time_color(value: Option<&Value>) -> Option<Vec<(f32, Color)>> {
            let entries = value?.as_array()?;
            let values: Vec<(f32, Color)> = entries
                .iter()
                .filter_map(|entry| {
                    Some((
                        entry.get("Hour").and_then(Value::as_f64)? as f32,
                        color(entry.get("Color"))?,
                    ))
                })
                .collect();
            (!values.is_empty()).then_some(values)
        }
        fn time_color_alpha(value: Option<&Value>) -> Option<Vec<(f32, ColorAlpha)>> {
            let entries = value?.as_array()?;
            let values: Vec<(f32, ColorAlpha)> = entries
                .iter()
                .filter_map(|entry| {
                    Some((
                        entry.get("Hour").and_then(Value::as_f64)? as f32,
                        color_alpha(entry.get("Color")?)?,
                    ))
                })
                .collect();
            (!values.is_empty()).then_some(values)
        }
        fn clouds(value: Option<&Value>) -> Option<Vec<Cloud>> {
            let entries = value?.as_array()?;
            let values: Vec<Cloud> = entries
                .iter()
                .map(|entry| Cloud {
                    texture: entry
                        .get("Texture")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                    speeds: time_float(entry.get("Speeds")),
                    colors: time_color_alpha(entry.get("Colors")),
                })
                .collect();
            (!values.is_empty()).then_some(values)
        }
        fn particle(value: Option<&Value>) -> Option<WeatherParticle> {
            let object = value?.as_object()?;
            Some(WeatherParticle {
                system_id: object
                    .get("SystemId")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                color: color(object.get("Color")),
                scale: object.get("Scale").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                is_overground_only: object
                    .get("OvergroundOnly")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                position_offset_multiplier: object
                    .get("PositionOffsetMultiplier")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0) as f32,
            })
        }
        fn fog_options(value: Option<&Value>) -> Option<FogOptions> {
            let object = value?.as_object()?;
            let fixed = object
                .get("FogHeightCameraFixed")
                .and_then(Value::as_f64)
                .map(|value| value as f32);
            Some(FogOptions {
                ignore_fog_limits: object
                    .get("IgnoreFogLimits")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                effective_view_distance_multiplier: object
                    .get("EffectiveViewDistanceMultiplier")
                    .and_then(Value::as_f64)
                    .unwrap_or(1.0) as f32,
                fog_far_view_distance: 0.0,
                fog_height_camera_offset: object
                    .get("FogHeightCameraOffset")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0) as f32,
                fog_height_camera_overriden: fixed.is_some(),
                fog_height_camera_fixed: fixed.unwrap_or(0.0),
            })
        }
        let mut weathers = BTreeMap::new();
        for record in self.weathers.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "Weather",
                key: record.key.clone(),
            })?;
            let json = &record.value;
            let moons = json.get("Moons").and_then(Value::as_array).map(|moons| {
                moons
                    .iter()
                    .filter_map(|moon| {
                        Some((
                            moon.get("Day").and_then(Value::as_i64)? as i32,
                            moon.get("Texture").and_then(Value::as_str)?.to_string(),
                        ))
                    })
                    .collect()
            });
            weathers.insert(
                id,
                Weather {
                    id: Some(record.key.clone()),
                    tag_indexes: tags.expanded(json.get("Tags")),
                    stars: text(json, "Stars"),
                    moons,
                    clouds: clouds(json.get("Clouds")),
                    sunlight_damping_multiplier: time_float(json.get("SunlightDampingMultipliers")),
                    sunlight_colors: time_color(json.get("SunlightColors")),
                    sky_top_colors: time_color_alpha(json.get("SkyTopColors")),
                    sky_bottom_colors: time_color_alpha(json.get("SkyBottomColors")),
                    sky_sunset_colors: time_color_alpha(json.get("SkySunsetColors")),
                    sun_colors: time_color(json.get("SunColors")),
                    sun_scales: time_float(json.get("SunScales")),
                    sun_glow_colors: time_color_alpha(json.get("SunGlowColors")),
                    moon_colors: time_color_alpha(json.get("MoonColors")),
                    moon_scales: time_float(json.get("MoonScales")),
                    moon_glow_colors: time_color_alpha(json.get("MoonGlowColors")),
                    fog_colors: time_color(json.get("FogColors")),
                    fog_height_falloffs: time_float(json.get("FogHeightFalloffs")),
                    fog_densities: time_float(json.get("FogDensities")),
                    screen_effect: text(json, "ScreenEffect"),
                    screen_effect_colors: time_color_alpha(json.get("ScreenEffectColors")),
                    color_filters: time_color(json.get("ColorFilters")),
                    water_tints: time_color(json.get("WaterTints")),
                    particle: particle(json.get("Particle")),
                    fog_options: fog_options(json.get("FogOptions")),
                    // Java always sends `NearFar(fogDistance[0], fogDistance[1])`
                    // with `DEFAULT_FOG_DISTANCE = {-96, 1024}`. The client's
                    // Weather clone dereferences `Fog` unconditionally, so a
                    // null here is a NullReferenceException on WorldLoadFinished.
                    fog: Some(weather_fog(json.get("FogDistance"))),
                },
            );
        }
        let packet = UpdateWeathers {
            r#type: UpdateType::Init,
            weathers: Some(weathers),
        };
        AssetPacket::encode("Weather", &packet)
    }

    /// Java's `ItemReticleConfig` keys server events by `AssetRegistry`'s global
    /// tag index. That index depends on the whole 54-store load order, so this
    /// snapshot assigns deterministic indexes over the reticle event names.
    /// `UpdateFluids` (id 83) from the P0 `Fluid` store.
    pub fn fluid_packet(&self, tags: &TagRegistry) -> Result<AssetPacket> {
        let mut fluids = BTreeMap::new();
        for record in self.fluids.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "Fluid",
                key: record.key.clone(),
            })?;
            let json = &record.value.json;
            let textures = block_textures(json.get("Textures"), UNKNOWN_TEXTURE)?;
            let particles = model_particles(json.get("Particles"))?;
            let shader = shader_effects(json.get("Effect"))?;
            fluids.insert(
                id,
                Fluid {
                    id: Some(record.key.clone()),
                    max_fluid_level: i32::from(record.value.max_fluid_level),
                    cube_textures: Some(textures),
                    requires_alpha_blending: json
                        .get("RequiresAlphaBlending")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                    opacity: opacity(json.get("Opacity"))?,
                    shader_effect: Some(shader),
                    light: color_light(json.get("Light")),
                    particles: (!particles.is_empty()).then_some(particles),
                    draw_type: fluid_draw_type(json.get("DrawType"))?,
                    // Java `Fluid.processConfig`: the authored ids default to
                    // the `Empty`/`EMPTY` code-defined assets. Java leaves the
                    // `NOT_FOUND` sentinel for an unknown non-empty id.
                    fluid_fx_index: resolve_fluid_fx(self, json),
                    block_sound_set_index: resolve_block_sound_set(self, json),
                    block_particle_set_id: json
                        .get("BlockParticleSetId")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                    particle_color: color(json.get("ParticleColor")),
                    tag_indexes: tags.expanded(json.get("Tags")),
                },
            );
        }
        let packet = UpdateFluids {
            r#type: UpdateType::Init,
            fluids: Some(fluids),
        };
        AssetPacket::encode("Fluid", &packet)
    }

    /// `UpdateEnvironments` (id 61) from the P0 `Environment` store.
    pub fn environment_packet(&self, tags: &TagRegistry) -> Result<AssetPacket> {
        let mut environments = BTreeMap::new();
        for record in self.environments.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "Environment",
                key: record.key.clone(),
            })?;
            environments.insert(
                id,
                WorldEnvironment {
                    id: Some(record.key.clone()),
                    water_tint: color(record.value.get("WaterTint")),
                    // Java `Environment.toPacket` only emits the map when the
                    // authored `FluidParticles` map is non-empty, and drops keys
                    // whose FluidFX id is unknown.
                    fluid_particles: environment_fluid_particles(self, &record.value)?,
                    tag_indexes: tags.expanded(record.value.get("Tags")),
                },
            );
        }
        let packet = UpdateEnvironments {
            r#type: UpdateType::Init,
            environments: Some(environments),
            rebuild_map_geometry: true,
        };
        AssetPacket::encode("Environment", &packet)
    }

    /// `UpdatePhysicalMaterials` (id 87) from the P0 `PhysicalMaterial` store.
    pub fn physical_material_packet(&self) -> Result<AssetPacket> {
        let mut materials = BTreeMap::new();
        for record in self.physical_materials.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "PhysicalMaterial",
                key: record.key.clone(),
            })?;
            let object = record
                .value
                .as_object()
                .ok_or_else(|| invalid("PhysicalMaterial", &record.key, "expected an object"))?;
            let field = |name: &str| -> f32 {
                object.get(name).and_then(Value::as_f64).unwrap_or(0.0) as f32
            };
            materials.insert(
                id,
                PhysicalMaterial {
                    id: Some(record.key.clone()),
                    reflection_coeff: field("ReflectionCoeff"),
                    attenuation_per_block: field("AttenuationPerBlock"),
                    h_f_attenuation_per_block: field("HFAttenuationPerBlock"),
                    shelter_opacity: field("ShelterOpacity"),
                },
            );
        }
        let packet = UpdatePhysicalMaterials {
            r#type: UpdateType::Init,
            physical_materials: Some(materials),
        };
        AssetPacket::encode("PhysicalMaterial", &packet)
    }

    /// `UpdateBlockHitboxes` (id 41) from the P0 `BlockBoundingBoxes` store.
    pub fn block_hitbox_packet(&self) -> Result<AssetPacket> {
        let mut hitboxes = BTreeMap::new();
        for record in self.block_bounding_boxes.iter() {
            let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
                store: "BlockBoundingBoxes",
                key: record.key.clone(),
            })?;
            let boxes = record
                .value
                .get("Boxes")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    invalid(
                        "BlockBoundingBoxes",
                        &record.key,
                        "missing the `Boxes` array",
                    )
                })?;
            let mut boxes_out = Vec::with_capacity(boxes.len());
            for entry in boxes {
                // A missing `Min`/`Max` vector decodes as Java's zero vector.
                let min = entry.get("Min").cloned().unwrap_or(Value::Null);
                let max = entry.get("Max").cloned().unwrap_or(Value::Null);
                // Java's `Vector3d` starts at (0, 0, 0); a missing axis is 0.
                let component = |vector: &Value, name: &str| -> f32 {
                    vector.get(name).and_then(Value::as_f64).unwrap_or(0.0) as f32
                };
                boxes_out.push(Hitbox {
                    min_x: component(&min, "X"),
                    min_y: component(&min, "Y"),
                    min_z: component(&min, "Z"),
                    max_x: component(&max, "X"),
                    max_y: component(&max, "Y"),
                    max_z: component(&max, "Z"),
                });
            }
            hitboxes.insert(id, boxes_out);
        }
        let packet = UpdateBlockHitboxes {
            r#type: UpdateType::Init,
            block_base_hitboxes: Some(hitboxes),
        };
        AssetPacket::encode("BlockBoundingBoxes", &packet)
    }
}

/// The config packets plus the tag map they were encoded with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigAssets {
    /// Encoded init packets.
    pub packets: Vec<AssetPacket>,
    /// `ServerTags` map.
    pub tags: BTreeMap<String, i32>,
}

const UNKNOWN_TEXTURE: &str = "BlockTextures/Unknown.png";

/// Java `TrigMathUtil.degToRad`.
const DEG_TO_RAD: f32 = std::f32::consts::PI / 180.0;

fn text(json: &Value, name: &str) -> Option<String> {
    json.get(name)
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

fn boolean(json: &Value, name: &str, fallback: bool) -> bool {
    json.get(name).and_then(Value::as_bool).unwrap_or(fallback)
}

/// Java `Weather.DEFAULT_FOG_DISTANCE`.
const DEFAULT_FOG_DISTANCE: NearFar = NearFar {
    near: -96.0,
    far: 1024.0,
};

fn weather_fog(value: Option<&Value>) -> NearFar {
    let Some(values) = value.and_then(Value::as_array) else {
        return DEFAULT_FOG_DISTANCE;
    };
    NearFar {
        near: values
            .first()
            .and_then(Value::as_f64)
            .unwrap_or(DEFAULT_FOG_DISTANCE.near as f64) as f32,
        far: values
            .get(1)
            .and_then(Value::as_f64)
            .unwrap_or(DEFAULT_FOG_DISTANCE.far as f64) as f32,
    }
}

fn connected_block_face_tags(value: Option<&Value>) -> Option<ConnectedBlockFaceTags> {
    let object = value?.as_object()?;
    let tags = |name: &str| -> Option<Vec<String>> {
        let values = object.get(name)?.as_array()?;
        let values: Vec<String> = values
            .iter()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect();
        (!values.is_empty()).then_some(values)
    };
    let face_tags = ConnectedBlockFaceTags {
        north: tags("North"),
        east: tags("East"),
        south: tags("South"),
        west: tags("West"),
        up: tags("Up"),
        down: tags("Down"),
    };
    (face_tags.north.is_some()
        || face_tags.east.is_some()
        || face_tags.south.is_some()
        || face_tags.west.is_some()
        || face_tags.up.is_some()
        || face_tags.down.is_some())
    .then_some(face_tags)
}

fn rotation_index(value: Option<&Value>) -> i32 {
    let Some(object) = value.and_then(Value::as_object) else {
        return 0;
    };
    let axis = |name: &str| -> i32 {
        match object.get(name).and_then(Value::as_str) {
            Some("Ninety") => 1,
            Some("OneEighty") => 2,
            Some("TwoSeventy") => 3,
            _ => 0,
        }
    };
    axis("Roll") * 16 + axis("Pitch") * 4 + axis("Yaw")
}

fn rotation_group(value: Option<&Value>) -> Vec<i32> {
    let Some(object) = value.and_then(Value::as_object) else {
        return vec![0];
    };
    let axis = |name: &str| -> Vec<i32> {
        match object.get(name).and_then(Value::as_str) {
            Some("All") => vec![0, 1, 2, 3],
            Some("Ninety") => vec![1],
            Some("OneEighty") => vec![2],
            Some("TwoSeventy") => vec![3],
            _ => vec![0],
        }
    };
    let mut rotations = Vec::new();
    for yaw in axis("Yaw") {
        for pitch in axis("Pitch") {
            for roll in axis("Roll") {
                let index = roll * 16 + pitch * 4 + yaw;
                if !rotations.contains(&index) {
                    rotations.push(index);
                }
            }
        }
    }
    rotations
}

fn connected_block_shape(
    registry: &AssetRegistry,
    tags: &TagRegistry,
    value: &Value,
) -> Option<ConnectedBlockShape> {
    let object = value.as_object()?;
    let face_tags = connected_block_face_tags(object.get("FaceTags"));
    let relative_rotation_index = rotation_index(object.get("RelativeRotation"));
    Some(match object.get("Type").and_then(Value::as_str)? {
        "Templated" => {
            ConnectedBlockShape::TemplatedConnectedBlockShape(TemplatedConnectedBlockShape {
                face_tags,
                relative_rotation_index,
                template_id: object
                    .get("TemplateId")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
            })
        }
        "BlockType" => {
            let block_id = object
                .get("Block")
                .and_then(Value::as_str)
                .and_then(|block| registry.block_types.id_of(block))
                .unwrap_or(0);
            ConnectedBlockShape::BlockTypeConnectedBlockShape(BlockTypeConnectedBlockShape {
                face_tags,
                relative_rotation_index,
                block_id,
            })
        }
        "TagPattern" => {
            let pattern_value = object.get("TagPattern")?;
            let pattern = if let Some(pattern_key) = pattern_value.as_str() {
                registry
                    .tag_patterns
                    .get(pattern_key)
                    .map(|record| record.value.pattern.clone())?
            } else {
                crate::registry::parse_tag_pattern(pattern_value).ok()?
            };
            ConnectedBlockShape::TagPatternConnectedBlockShape(TagPatternConnectedBlockShape {
                face_tags,
                relative_rotation_index,
                tag_pattern: Some(tag_pattern::encode_node(&pattern, tags).ok()?),
            })
        }
        _ => return None,
    })
}

fn vector3i(value: Option<&Value>) -> Vector3i {
    let Some(object) = value.and_then(Value::as_object) else {
        return Vector3i::default();
    };
    Vector3i {
        x: object.get("X").and_then(Value::as_i64).unwrap_or(0) as i32,
        y: object.get("Y").and_then(Value::as_i64).unwrap_or(0) as i32,
        z: object.get("Z").and_then(Value::as_i64).unwrap_or(0) as i32,
    }
}

fn connected_block_rule(value: &Value) -> Option<ConnectedBlockRule> {
    let object = value.as_object()?;
    Some(match object.get("Type").and_then(Value::as_str)? {
        "FaceTag" => ConnectedBlockRule::FaceTagConnectedBlockRule(FaceTagConnectedBlockRule {
            position_offset: vector3i(object.get("PositionOffset")),
            face_tags: connected_block_face_tags(object.get("FaceTags")),
            match_type: match object.get("MatchType").and_then(Value::as_str) {
                Some("All") => ConnectedBlockMatchType::All,
                _ => ConnectedBlockMatchType::Any,
            },
        }),
        "And" => ConnectedBlockRule::AndConnectedBlockRule(AndConnectedBlockRule {
            rules: object
                .get("Rules")
                .and_then(Value::as_array)
                .map(|rules| {
                    rules
                        .iter()
                        .filter_map(connected_block_rule)
                        .collect::<Vec<_>>()
                })
                .filter(|rules| !rules.is_empty()),
        }),
        "Or" => ConnectedBlockRule::OrConnectedBlockRule(OrConnectedBlockRule {
            rules: object
                .get("Rules")
                .and_then(Value::as_array)
                .map(|rules| {
                    rules
                        .iter()
                        .filter_map(connected_block_rule)
                        .collect::<Vec<_>>()
                })
                .filter(|rules| !rules.is_empty()),
        }),
        "Not" => {
            let rule = object.get("Rule").and_then(connected_block_rule)?;
            ConnectedBlockRule::NotConnectedBlockRule(Box::new(NotConnectedBlockRule {
                rule: Box::new(rule),
            }))
        }
        "Shape" => ConnectedBlockRule::ShapeConnectedBlockRule(ShapeConnectedBlockRule {
            position_offset: vector3i(object.get("PositionOffset")),
            shape_id: object
                .get("ShapeId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            allowed_rotations: object
                .get("AllowedRotations")
                .map(|rotations| rotation_group(Some(rotations)))
                .filter(|rotations| !rotations.is_empty()),
        }),
        _ => return None,
    })
}

fn connected_block_pattern(value: &Value) -> Option<ConnectedBlockPattern> {
    let object = value.as_object()?;
    let mut rotations = Vec::new();
    for group in object
        .get("RotationTransforms")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for index in rotation_group(Some(group)) {
            if !rotations.contains(&index) {
                rotations.push(index);
            }
        }
    }
    Some(ConnectedBlockPattern {
        rule: object.get("Rule").and_then(connected_block_rule),
        rotations: (!rotations.is_empty()).then_some(rotations),
        transform_rules_with_orientation: object
            .get("TransformRulesWithOrientation")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        output_shape_id: object
            .get("Output")
            .and_then(|output| output.get("ShapeId"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    })
}

fn connected_block_rule_set(
    registry: &AssetRegistry,
    tags: &TagRegistry,
    key: &str,
    json: &Value,
) -> ConnectedBlockRuleSetAsset {
    let shapes = json
        .get("Shapes")
        .and_then(Value::as_object)
        .map(|shapes| {
            shapes
                .iter()
                .filter_map(|(name, shape)| {
                    Some((name.clone(), connected_block_shape(registry, tags, shape)?))
                })
                .collect::<BTreeMap<_, _>>()
        })
        .unwrap_or_default();
    let patterns = json
        .get("Patterns")
        .and_then(Value::as_array)
        .map(|patterns| {
            patterns
                .iter()
                .filter_map(connected_block_pattern)
                .collect::<Vec<_>>()
        })
        .filter(|patterns| !patterns.is_empty());
    ConnectedBlockRuleSetAsset {
        id: key.to_string(),
        update_mode: match json.get("UpdateMode").and_then(Value::as_str) {
            Some("PlaceUpdate") => ConnectedBlockUpdateMode::PlaceUpdate,
            Some("IgnoreUpdates") => ConnectedBlockUpdateMode::IgnoreUpdates,
            _ => ConnectedBlockUpdateMode::UpdatePlaceUpdate,
        },
        shapes: Some(shapes),
        patterns,
    }
}

/// Java `AssetMapWithIndexes.NOT_FOUND` (`Integer.MIN_VALUE`).
///
/// Optional indexed-asset references use this sentinel; `0` is a real asset id
/// and must never mean "missing". The interaction, child-store and unarmed
/// encoders share this value.
pub const ASSET_NOT_FOUND: i32 = i32::MIN;

/// Interaction id-space alias for [`ASSET_NOT_FOUND`].
///
/// `0` is a real interaction id, so using it for "no interaction" makes the
/// client follow the first interaction instead of stopping, which can loop
/// forever on a chain.
pub const INTERACTION_NOT_FOUND: i32 = ASSET_NOT_FOUND;

fn nested_interaction_index(
    registry: &AssetRegistry,
    parent_key: &str,
    field: &str,
    value: Option<&Value>,
) -> i32 {
    match value {
        Some(Value::String(id)) => registry
            .interactions
            .id_of(id)
            .unwrap_or(INTERACTION_NOT_FOUND),
        Some(Value::Object(_)) => registry
            .interactions
            .id_of(&format!("*{parent_key}_{field}"))
            .unwrap_or(INTERACTION_NOT_FOUND),
        _ => INTERACTION_NOT_FOUND,
    }
}

/// Resolve a Java `RootInteraction.CHILD_ASSET_CODEC` reference.
///
/// Root interactions are a separate id space from `Interaction` nodes; writing
/// an interaction id here makes the client fork an unrelated root and can loop.
fn nested_root_interaction_index(
    registry: &AssetRegistry,
    parent_key: &str,
    field: &str,
    value: Option<&Value>,
) -> i32 {
    match value {
        Some(Value::String(id)) => registry
            .root_interactions
            .id_of(id)
            .unwrap_or(INTERACTION_NOT_FOUND),
        Some(Value::Object(_)) => registry
            .root_interactions
            .id_of(&format!("*{parent_key}_{field}"))
            .unwrap_or(INTERACTION_NOT_FOUND),
        _ => INTERACTION_NOT_FOUND,
    }
}

/// Resolve a `RootInteraction[]` field (Java `Parallel.Interactions`).
fn root_interaction_indices(
    registry: &AssetRegistry,
    parent_key: &str,
    field: &str,
    value: Option<&Value>,
) -> Vec<i32> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .map(|(index, child)| match child {
            Value::String(id) => registry
                .root_interactions
                .id_of(id)
                .unwrap_or(INTERACTION_NOT_FOUND),
            Value::Object(_) => registry
                .root_interactions
                .id_of(&format!("*{parent_key}_{field}_{index}"))
                .unwrap_or(INTERACTION_NOT_FOUND),
            _ => INTERACTION_NOT_FOUND,
        })
        .collect()
}

/// Resolve a map of root interaction references (`Charging.Forks`).
fn root_interaction_map(
    registry: &AssetRegistry,
    parent_key: &str,
    field: &str,
    value: Option<&Value>,
) -> Option<BTreeMap<InteractionType, i32>> {
    let map = value?.as_object()?;
    Some(
        map.iter()
            .filter_map(|(key, child)| {
                let interaction_type = interaction_type_by_name(key)?;
                let id = match child {
                    Value::String(id) => registry
                        .root_interactions
                        .id_of(id)
                        .unwrap_or(INTERACTION_NOT_FOUND),
                    Value::Object(_) => registry
                        .root_interactions
                        .id_of(&format!("*{parent_key}_{field}_{key}"))
                        .unwrap_or(INTERACTION_NOT_FOUND),
                    _ => INTERACTION_NOT_FOUND,
                };
                Some((interaction_type, id))
            })
            .collect(),
    )
}

fn interaction_type_by_name(name: &str) -> Option<InteractionType> {
    Some(match name {
        "Primary" => InteractionType::Primary,
        "Secondary" => InteractionType::Secondary,
        "Ability1" => InteractionType::Ability1,
        "Ability2" => InteractionType::Ability2,
        "Ability3" => InteractionType::Ability3,
        "Ability4" => InteractionType::Ability4,
        "Use" => InteractionType::Use,
        "Pick" => InteractionType::Pick,
        "Pickup" => InteractionType::Pickup,
        "CollisionEnter" => InteractionType::CollisionEnter,
        "CollisionLeave" => InteractionType::CollisionLeave,
        "Collision" => InteractionType::Collision,
        "EntityStatEffect" => InteractionType::EntityStatEffect,
        "SwapTo" => InteractionType::SwapTo,
        "SwapFrom" => InteractionType::SwapFrom,
        "Death" => InteractionType::Death,
        "Wielding" => InteractionType::Wielding,
        "Held" => InteractionType::Held,
        "HeldOffhand" => InteractionType::HeldOffhand,
        "Equipped" => InteractionType::Equipped,
        "Dodge" => InteractionType::Dodge,
        "GameModeSwap" => InteractionType::GameModeSwap,
        "OnBreak" => InteractionType::OnBreak,
        "OnBreakImpact" => InteractionType::OnBreakImpact,
        _ => return None,
    })
}

struct InteractionBase {
    wait_for_data_from: WaitForDataFrom,
    effects: Option<hytale_protocol::generated::common::InteractionEffects>,
    horizontal_speed_multiplier: f32,
    run_time: f32,
    on_item_change_behavior: hytale_protocol::generated::common::InteractionItemChangeBehavior,
    settings: Option<
        BTreeMap<
            hytale_protocol::generated::common::GameMode,
            hytale_protocol::generated::common::InteractionSettings,
        >,
    >,
    rules: hytale_protocol::generated::common::InteractionRules,
    tags: Option<Vec<i32>>,
    camera: Option<hytale_protocol::generated::common::InteractionCameraSettings>,
    next: i32,
    failed: i32,
}

fn interaction_target(value: Option<&Value>) -> InteractionTarget {
    match value.and_then(Value::as_str) {
        Some("Owner") => InteractionTarget::Owner,
        Some("Target") => InteractionTarget::Target,
        _ => InteractionTarget::User,
    }
}

fn interaction_cooldown(value: Option<&Value>) -> Option<InteractionCooldown> {
    let object = value?.as_object()?;
    Some(InteractionCooldown {
        cooldown_id: object
            .get("Id")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        cooldown: map_number(object, "Cooldown") as f32,
        click_bypass: object
            .get("ClickBypass")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        charge_times: object
            .get("Charges")
            .and_then(Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_f64)
                    .map(|value| value as f32)
                    .collect::<Vec<_>>()
            })
            .filter(|values| !values.is_empty()),
        skip_cooldown_reset: object
            .get("SkipCooldownReset")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        interrupt_recharge: object
            .get("InterruptRecharge")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn comparison_operator(value: Option<&Value>) -> ComparisonOperator {
    match value.and_then(Value::as_str) {
        Some("LessOrEqual") => ComparisonOperator::LessOrEqual,
        Some("GreaterThan") => ComparisonOperator::GreaterThan,
        Some("GreaterOrEqual") => ComparisonOperator::GreaterOrEqual,
        Some("Equal") => ComparisonOperator::Equal,
        Some("NotEqual") => ComparisonOperator::NotEqual,
        _ => ComparisonOperator::LessThan,
    }
}

fn interaction_base(registry: &AssetRegistry, key: &str, json: &Value) -> InteractionBase {
    InteractionBase {
        wait_for_data_from: WaitForDataFrom::None,
        effects: None,
        horizontal_speed_multiplier: json
            .get("HorizontalSpeedMultiplier")
            .and_then(Value::as_f64)
            .unwrap_or(1.0) as f32,
        run_time: number(json, "RunTime") as f32,
        on_item_change_behavior: Default::default(),
        settings: None,
        rules: Default::default(),
        tags: None,
        camera: None,
        next: nested_interaction_index(registry, key, "Next", json.get("Next")),
        failed: nested_interaction_index(registry, key, "Failed", json.get("Failed")),
    }
}

fn interaction_indices(
    registry: &AssetRegistry,
    key: &str,
    _field: &str,
    value: Option<&Value>,
) -> Vec<i32> {
    value
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .enumerate()
                .map(|(index, value)| match value {
                    Value::String(id) => registry
                        .interactions
                        .id_of(id)
                        .unwrap_or(INTERACTION_NOT_FOUND),
                    Value::Object(_) => registry
                        .interactions
                        .id_of(&format!("*{key}_Interactions_{index}"))
                        .unwrap_or(INTERACTION_NOT_FOUND),
                    _ => INTERACTION_NOT_FOUND,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn charging_delay(value: Option<&Value>) -> Option<ChargingDelay> {
    let object = value?.as_object()?;
    Some(ChargingDelay {
        min_delay: map_number(object, "MinDelay") as f32,
        max_delay: map_number(object, "MaxDelay") as f32,
        max_total_delay: map_number(object, "MaxTotalDelay") as f32,
        min_health: map_number(object, "MinHealth") as f32,
        max_health: map_number(object, "MaxHealth") as f32,
    })
}

/// Java interaction types whose `generatePacket()` returns
/// `com.hypixel.hytale.protocol.SimpleBlockInteraction`.
///
/// Block-derived interactions that do not override `generatePacket()` inherit
/// `SimpleBlockInteraction.generatePacket()`. Sending `SimpleInteraction`
/// instead drops the `UseLatestTarget` flag and uses the wrong protocol type id.
/// List derived from the `Interaction.CODEC` registrations in
/// `CoreServer/.../InteractionModule.java` and the builtin plugin registries.
fn is_simple_block_type(name: &str) -> bool {
    matches!(
        name,
        "AddItem"
            | "Bed"
            | "CanBreakRespawnPoint"
            | "CarryBlock"
            | "ChangeFarmingStage"
            | "CycleBlockGroup"
            | "Door"
            | "FertilizeSoil"
            | "HarvestCrop"
            | "LaunchPad"
            | "OpenBenchPage"
            | "OpenContainer"
            | "OpenProcessingBench"
            | "PlaceFluid"
            | "Portal"
            | "PortalReturn"
            | "Seating"
            | "SpawnMinecart"
            | "SpawnNPC"
            | "TeleportConfigInstance"
            | "UseCaptureCrate"
            | "UseCoop"
            | "UseWateringCan"
    )
}

fn simple_block_from_base(base: InteractionBase, json: &Value) -> SimpleBlockInteraction {
    SimpleBlockInteraction {
        wait_for_data_from: base.wait_for_data_from,
        effects: base.effects,
        horizontal_speed_multiplier: base.horizontal_speed_multiplier,
        run_time: base.run_time,
        on_item_change_behavior: base.on_item_change_behavior,
        settings: base.settings,
        rules: base.rules,
        tags: base.tags,
        camera: base.camera,
        next: base.next,
        failed: base.failed,
        use_latest_target: json
            .get("UseLatestTarget")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}

/// Resolve a `ChainingInteraction.Next` array. Inline objects are registered as
/// contained interaction assets by `load_contained_interactions` with Java's
/// generated key `*<parent>_Next_<index>`.
fn chaining_next(registry: &AssetRegistry, key: &str, value: Option<&Value>) -> Vec<i32> {
    value
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .enumerate()
                .map(|(index, value)| match value {
                    Value::String(id) => registry
                        .interactions
                        .id_of(id)
                        .unwrap_or(INTERACTION_NOT_FOUND),
                    Value::Object(_) => registry
                        .interactions
                        .id_of(&format!("*{key}_Next_{index}"))
                        .unwrap_or(INTERACTION_NOT_FOUND),
                    _ => INTERACTION_NOT_FOUND,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Resolve a `ChainingInteraction.Flags` map. Inline objects use Java's generated
/// key `*<parent>_Flags_<flag>`; string values are direct interaction ids.
/// Resolve a numeric-keyed child map (`Charging.Next`,
/// `MemoriesCondition.Next`). Java's `generateKey` includes the map key, e.g.
/// `*<parent>_Next_0.5` or `*<parent>_Next_2`.
fn interaction_keyed_children(
    registry: &AssetRegistry,
    parent_key: &str,
    field: &str,
    value: Option<&Value>,
) -> Vec<(String, i32)> {
    let Some(map) = value.and_then(Value::as_object) else {
        return Vec::new();
    };
    map.iter()
        .map(|(map_key, value)| {
            let id = match value {
                Value::String(id) => registry
                    .interactions
                    .id_of(id)
                    .unwrap_or(INTERACTION_NOT_FOUND),
                Value::Object(_) => registry
                    .interactions
                    .id_of(&format!("*{parent_key}_{field}_{map_key}"))
                    .unwrap_or(INTERACTION_NOT_FOUND),
                _ => INTERACTION_NOT_FOUND,
            };
            (map_key.clone(), id)
        })
        .collect()
}

/// Resolve `Charging.Next`/`Wielding.Next` into the protocol's float/int pairs.
fn charged_next(
    registry: &AssetRegistry,
    key: &str,
    value: Option<&Value>,
) -> Option<Vec<(f32, i32)>> {
    let value = value?;
    if let Some(map) = value.as_object() {
        // Wielding's `Next` is a single child object, while Charging's `Next`
        // is a float-keyed map of children.
        if map.contains_key("Type")
            || map.contains_key("Parent")
            || map.contains_key("Interactions")
            || map.contains_key("Next")
            || map.contains_key("Failed")
        {
            let id = nested_interaction_index(registry, key, "Next", Some(value));
            return Some(vec![(0.0, id)]);
        }
        let mut next = interaction_keyed_children(registry, key, "Next", Some(value))
            .into_iter()
            .filter_map(|(seconds, id)| seconds.parse::<f32>().ok().map(|seconds| (seconds, id)))
            .collect::<Vec<_>>();
        next.sort_by(|left, right| left.0.total_cmp(&right.0));
        return (!next.is_empty()).then_some(next);
    }
    let id = nested_interaction_index(registry, key, "Next", Some(value));
    Some(vec![(0.0, id)])
}

/// Resolve `MemoriesCondition.Next` into a level -> interaction map.
fn memories_next(registry: &AssetRegistry, key: &str, value: Option<&Value>) -> BTreeMap<i32, i32> {
    interaction_keyed_children(registry, key, "Next", value)
        .into_iter()
        .filter_map(|(level, id)| level.parse::<i32>().ok().map(|level| (level, id)))
        .collect()
}

fn chaining_flags(
    registry: &AssetRegistry,
    key: &str,
    value: Option<&Value>,
) -> Option<BTreeMap<String, i32>> {
    let flags = value?.as_object()?;
    Some(
        flags
            .iter()
            .map(|(flag, value)| {
                let id = match value {
                    Value::String(id) => registry
                        .interactions
                        .id_of(id)
                        .unwrap_or(INTERACTION_NOT_FOUND),
                    Value::Object(_) => registry
                        .interactions
                        .id_of(&format!("*{key}_Flags_{flag}"))
                        .unwrap_or(INTERACTION_NOT_FOUND),
                    _ => INTERACTION_NOT_FOUND,
                };
                (flag.clone(), id)
            })
            .collect(),
    )
}

fn selector_from_json(value: Option<&Value>) -> Selector {
    let Some(object) = value.and_then(Value::as_object) else {
        return Selector::default();
    };
    let number = |name: &str| object.get(name).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let flag = |name: &str| object.get(name).and_then(Value::as_bool).unwrap_or(false);
    let offset = object.get("Offset").and_then(vector3);
    match object
        .get("Id")
        .and_then(Value::as_str)
        .unwrap_or("AOECircle")
    {
        "Horizontal" => Selector::HorizontalSelector(HorizontalSelector {
            extend_top: number("ExtendTop"),
            extend_bottom: number("ExtendBottom"),
            yaw_length: number("Length"),
            yaw_start_offset: number("YawStartOffset"),
            pitch_offset: number("PitchOffset"),
            roll_offset: number("RollOffset"),
            start_distance: number("StartDistance"),
            end_distance: number("EndDistance"),
            direction: match object.get("Direction").and_then(Value::as_str) {
                Some("ToRight") => HorizontalSelectorDirection::ToRight,
                _ => HorizontalSelectorDirection::ToLeft,
            },
            test_line_of_sight: flag("TestLineOfSight"),
            ignore_pitch: flag("IgnorePitch"),
            ignore_yaw: flag("IgnoreYaw"),
            anchor: match object.get("Anchor").and_then(Value::as_str) {
                Some("Feet") => SelectorAnchor::Feet,
                _ => SelectorAnchor::Eyes,
            },
        }),
        "AOECylinder" => Selector::AOECylinderSelector(AOECylinderSelector {
            range: number("Range"),
            height: number("Height"),
            offset,
        }),
        "Raycast" => Selector::RaycastSelector(RaycastSelector {
            offset,
            distance: number("Distance") as i32,
            block_tag_index: 0,
            ignore_fluids: flag("IgnoreFluids"),
            ignore_empty_collision_material: flag("IgnoreEmptyCollisionMaterial"),
            distance_attribute: object
                .get("DistanceAttribute")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
        }),
        "Stab" => Selector::StabSelector(StabSelector {
            extend_top: number("ExtendTop"),
            extend_bottom: number("ExtendBottom"),
            extend_left: number("ExtendLeft"),
            extend_right: number("ExtendRight"),
            yaw_offset: number("YawOffset"),
            pitch_offset: number("PitchOffset"),
            roll_offset: number("RollOffset"),
            start_distance: number("StartDistance"),
            end_distance: number("EndDistance"),
            test_line_of_sight: flag("TestLineOfSight"),
            ignore_pitch: flag("IgnorePitch"),
            ignore_yaw: flag("IgnoreYaw"),
            anchor: match object.get("Anchor").and_then(Value::as_str) {
                Some("Feet") => SelectorAnchor::Feet,
                _ => SelectorAnchor::Eyes,
            },
            size_attribute: object
                .get("SizeAttribute")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
        }),
        "Donut" => Selector::DonutSelector(DonutSelector {
            min_radius: number("MinRadius"),
            max_radius: number("MaxRadius"),
            width: number("Width"),
            height: number("Height"),
            angle: number("Angle"),
            offset,
            yaw_offset: number("YawOffset"),
        }),
        _ => Selector::AOECircleSelector(AOECircleSelector {
            range: number("Range"),
            offset,
            size_attribute: object
                .get("SizeAttribute")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
        }),
    }
}

fn interaction_node(registry: &AssetRegistry, key: &str, json: &Value) -> Interaction {
    let base = interaction_base(registry, key, json);
    let node_type = json.get("Type").and_then(Value::as_str).unwrap_or("Simple");
    match node_type {
        "DamageEntity" => Interaction::DamageEntityInteraction(DamageEntityInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            blocked: nested_interaction_index(registry, key, "Blocked", json.get("Blocked")),
            damage_effects: None,
            angled_damage: None,
            targeted_damage: BTreeMap::new(),
            entity_stats_on_hit: None,
        }),
        "Serial" => Interaction::SerialInteraction(SerialInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            serial_interactions: interaction_indices(
                registry,
                key,
                "Interactions",
                json.get("Interactions"),
            ),
        }),
        "Selector" => Interaction::SelectInteraction(SelectInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            selector: selector_from_json(json.get("Selector")),
            ignore_owner: json
                .get("IgnoreOwner")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            hit_entity: nested_root_interaction_index(
                registry,
                key,
                "HitEntity",
                json.get("HitEntity"),
            ),
            hit_entity_rules: None,
            fail_on: match json.get("FailOn").and_then(Value::as_str) {
                Some("Entity") => FailOnType::Entity,
                Some("Block") => FailOnType::Block,
                Some("Either") => FailOnType::Either,
                _ => FailOnType::Neither,
            },
        }),
        "StatsCondition" => Interaction::StatsConditionInteraction(StatsConditionInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            costs: json
                .get("Costs")
                .and_then(Value::as_object)
                .map(|costs| {
                    costs
                        .iter()
                        .filter_map(|(stat, amount)| {
                            Some((registry.entity_stat_id(stat)?, amount.as_f64()? as f32))
                        })
                        .collect::<BTreeMap<_, _>>()
                })
                .filter(|costs| !costs.is_empty()),
            less_than: json
                .get("LessThan")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            lenient: json
                .get("Lenient")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            value_type: match json.get("ValueType").and_then(Value::as_str) {
                Some("Absolute") => ValueType::Absolute,
                _ => ValueType::Percent,
            },
            use_ability_cost: json
                .get("UseAbilityCost")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
        "Charging" => Interaction::ChargingInteraction(ChargingInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            failed: base.failed,
            allow_indefinite_hold: json
                .get("AllowIndefiniteHold")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            display_progress: json
                .get("DisplayProgress")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            cancel_on_other_click: json
                .get("CancelOnOtherClick")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            fail_on_damage: json
                .get("FailOnDamage")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            mouse_sensitivity_adjustment_target: number(json, "MouseSensitivityAdjustmentTarget")
                as f32,
            mouse_sensitivity_adjustment_duration: number(
                json,
                "MouseSensitivityAdjustmentDuration",
            ) as f32,
            charged_next: charged_next(registry, key, json.get("Next")),
            forks: root_interaction_map(registry, key, "Forks", json.get("Forks")),
            charging_delay: charging_delay(json.get("Delay")),
        }),
        "Wielding" => Interaction::WieldingInteraction(WieldingInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            failed: base.failed,
            allow_indefinite_hold: false,
            display_progress: false,
            cancel_on_other_click: json
                .get("CancelOnOtherClick")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            fail_on_damage: json
                .get("FailOnDamage")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            mouse_sensitivity_adjustment_target: 0.0,
            mouse_sensitivity_adjustment_duration: 0.0,
            charged_next: charged_next(registry, key, json.get("Next")),
            forks: root_interaction_map(registry, key, "Forks", json.get("Forks")),
            charging_delay: None,
            blocked_effects: None,
            has_modifiers: json.get("DamageModifiers").is_some(),
            angled_wielding: None,
        }),
        "Parallel" => Interaction::ParallelInteraction(ParallelInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: root_interaction_indices(registry, key, "Interactions", json.get("Interactions")),
        }),
        "Chaining" => Interaction::ChainingInteraction(ChainingInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            chain_id: json
                .get("ChainId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
            chaining_allowance: number(json, "ChainingAllowance") as f32,
            chaining_next: chaining_next(registry, key, json.get("Next")),
            flags: chaining_flags(registry, key, json.get("Flags")),
        }),
        "ChainFlag" => Interaction::ChainFlagInteraction(ChainFlagInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            chain_id: json
                .get("ChainId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            flag: json
                .get("Flag")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        }),
        "CooldownCondition" => {
            Interaction::CooldownConditionInteraction(CooldownConditionInteraction {
                wait_for_data_from: base.wait_for_data_from,
                effects: base.effects,
                horizontal_speed_multiplier: base.horizontal_speed_multiplier,
                run_time: base.run_time,
                on_item_change_behavior: base.on_item_change_behavior,
                settings: base.settings,
                rules: base.rules,
                tags: base.tags,
                camera: base.camera,
                next: base.next,
                failed: base.failed,
                cooldown_id: json
                    .get("Id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
        }
        "Condition" => Interaction::ConditionInteraction(ConditionInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            required_game_mode: match json.get("RequiredGameMode").and_then(Value::as_str) {
                Some("Creative") => Some(GameMode::Creative),
                Some("Adventure") => Some(GameMode::Adventure),
                _ => None,
            },
            jumping: json.get("Jumping").and_then(Value::as_bool),
            swimming: json.get("Swimming").and_then(Value::as_bool),
            crouching: json.get("Crouching").and_then(Value::as_bool),
            running: json.get("Running").and_then(Value::as_bool),
            flying: json.get("Flying").and_then(Value::as_bool),
            gliding: json.get("Gliding").and_then(Value::as_bool),
        }),
        "Projectile" => Interaction::ProjectileInteraction(ProjectileInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            config_id: json
                .get("Config")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
            ignore_pitch: json
                .get("IgnorePitch")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            ignore_yaw: json
                .get("IgnoreYaw")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            ignore_roll: json
                .get("IgnoreRoll")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
        "EffectCondition" => Interaction::EffectConditionInteraction(EffectConditionInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            entity_effects: json
                .get("EntityEffectIds")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter_map(|id| registry.entity_effects.id_of(id))
                .collect(),
            r#match: match json.get("Match").and_then(Value::as_str) {
                Some("None") => Match::None,
                _ => Match::All,
            },
            entity_target: interaction_target(json.get("Entity")),
        }),
        "BlockCondition" => Interaction::BlockConditionInteraction(BlockConditionInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            use_latest_target: json
                .get("UseLatestTarget")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            matchers: None,
        }),
        "Repeat" => Interaction::RepeatInteraction(RepeatInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            fork_interactions: nested_root_interaction_index(
                registry,
                key,
                "ForkInteractions",
                json.get("ForkInteractions"),
            ),
            repeat: json.get("Repeat").and_then(Value::as_i64).unwrap_or(0) as i32,
        }),
        "RemoveEntity" => Interaction::RemoveEntityInteraction(RemoveEntityInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            entity_target: interaction_target(json.get("Entity")),
        }),
        "BuilderTool" => Interaction::BuilderToolInteraction(BuilderToolInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
        }),
        "PlaceModeSelect" => Interaction::PlaceModeSelectInteraction(PlaceModeSelectInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            default_interactions: nested_interaction_index(
                registry,
                key,
                "DefaultInteractions",
                json.get("DefaultInteractions"),
            ),
            replace_interactions: nested_interaction_index(
                registry,
                key,
                "ReplaceInteractions",
                json.get("ReplaceInteractions"),
            ),
            retype_interactions: nested_interaction_index(
                registry,
                key,
                "RetypeInteractions",
                json.get("RetypeInteractions"),
            ),
            extrude_interactions: nested_interaction_index(
                registry,
                key,
                "ExtrudeInteractions",
                json.get("ExtrudeInteractions"),
            ),
            surface_draw_interactions: nested_interaction_index(
                registry,
                key,
                "SurfaceDrawInteractions",
                json.get("SurfaceDrawInteractions"),
            ),
            fast_place_interactions: nested_interaction_index(
                registry,
                key,
                "FastPlaceInteractions",
                json.get("FastPlaceInteractions"),
            ),
        }),
        // Java `CarryPlaceBlockInteraction` reuses the `PlaceBlockInteraction`
        // packet with a `-1` block id and no held-item consumption.
        "CarryPlaceBlock" => Interaction::PlaceBlockInteraction(PlaceBlockInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            block_id: -1,
            remove_item_in_hand: false,
            quick_replace: false,
            quick_retype: false,
            no_physics: false,
        }),
        "PlaceBlock" => Interaction::PlaceBlockInteraction(PlaceBlockInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            block_id: json
                .get("BlockTypeToPlace")
                .and_then(Value::as_str)
                .and_then(|id| registry.block_types.id_of(id))
                .unwrap_or(0),
            remove_item_in_hand: json
                .get("RemoveItemInHand")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            quick_replace: json
                .get("QuickReplace")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            quick_retype: json
                .get("QuickRetype")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            no_physics: json
                .get("NoPhysics")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
        "TriggerCooldown" => Interaction::TriggerCooldownInteraction(TriggerCooldownInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            cooldown: interaction_cooldown(json.get("Cooldown")),
            use_ability_cooldown: json
                .get("UseAbilityCooldown")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
        "DurabilityCondition" => {
            Interaction::DurabilityConditionInteraction(DurabilityConditionInteraction {
                wait_for_data_from: base.wait_for_data_from,
                effects: base.effects,
                horizontal_speed_multiplier: base.horizontal_speed_multiplier,
                run_time: base.run_time,
                on_item_change_behavior: base.on_item_change_behavior,
                settings: base.settings,
                rules: base.rules,
                tags: base.tags,
                camera: base.camera,
                next: base.next,
                failed: base.failed,
                threshold: number(json, "Threshold") as f32,
                value_type: match json.get("ValueType").and_then(Value::as_str) {
                    Some("Percent") => ValueType::Percent,
                    _ => ValueType::Absolute,
                },
                operator: comparison_operator(json.get("Operator")),
            })
        }
        "UseBlock" => Interaction::UseBlockInteraction(UseBlockInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            use_latest_target: json
                .get("UseLatestTarget")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
        "ChangeStat" => Interaction::ChangeStatInteraction(ChangeStatInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            entity_target: interaction_target(json.get("Entity")),
            value_type: match json.get("ValueType").and_then(Value::as_str) {
                Some("Percent") => ValueType::Percent,
                _ => ValueType::Absolute,
            },
            stat_modifiers: json
                .get("StatModifiers")
                .and_then(Value::as_object)
                .map(|modifiers| {
                    modifiers
                        .iter()
                        .filter_map(|(stat, amount)| {
                            Some((registry.entity_stat_id(stat)?, amount.as_f64()? as f32))
                        })
                        .collect::<BTreeMap<_, _>>()
                })
                .filter(|modifiers| !modifiers.is_empty()),
            change_stat_behaviour: match json.get("ChangeStatBehaviour").and_then(Value::as_str) {
                Some("Set") => ChangeStatBehaviour::Set,
                Some("Min") => ChangeStatBehaviour::Min,
                Some("Max") => ChangeStatBehaviour::Max,
                _ => ChangeStatBehaviour::Add,
            },
            use_ability_cost: json
                .get("UseAbilityCost")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
        "ChangeState" => Interaction::ChangeStateInteraction(ChangeStateInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            use_latest_target: json
                .get("UseLatestTarget")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            state_changes: json
                .get("Changes")
                .and_then(Value::as_object)
                .map(|changes| {
                    changes
                        .iter()
                        .filter_map(|(from, to)| Some((from.clone(), to.as_str()?.to_string())))
                        .collect::<BTreeMap<_, _>>()
                })
                .filter(|changes| !changes.is_empty()),
            require_block_placement: json
                .get("RequireBlockPlacement")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
        "ApplyEffect" => Interaction::ApplyEffectInteraction(ApplyEffectInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            effect_id: json
                .get("EffectId")
                .and_then(Value::as_str)
                .and_then(|id| registry.entity_effects.id_of(id))
                .unwrap_or(0),
            entity_target: interaction_target(json.get("Entity")),
        }),
        "ChangeBlock" => Interaction::ChangeBlockInteraction(ChangeBlockInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            use_latest_target: json
                .get("UseLatestTarget")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            block_changes: json
                .get("Changes")
                .and_then(Value::as_object)
                .map(|changes| {
                    changes
                        .iter()
                        .filter_map(|(from, to)| {
                            Some((
                                registry.block_types.id_of(from)?,
                                registry.block_types.id_of(to.as_str()?)?,
                            ))
                        })
                        .collect::<BTreeMap<_, _>>()
                })
                .filter(|changes| !changes.is_empty()),
            world_sound_event_index: json
                .get("WorldSoundEventId")
                .and_then(Value::as_str)
                .and_then(|id| registry.sound_events.id_of(id))
                .unwrap_or(0),
            require_not_broken: json
                .get("RequireNotBroken")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
        "GroundedCondition" => {
            Interaction::GroundedConditionInteraction(GroundedConditionInteraction {
                wait_for_data_from: base.wait_for_data_from,
                effects: base.effects,
                horizontal_speed_multiplier: base.horizontal_speed_multiplier,
                run_time: base.run_time,
                on_item_change_behavior: base.on_item_change_behavior,
                settings: base.settings,
                rules: base.rules,
                tags: base.tags,
                camera: base.camera,
                next: base.next,
                failed: base.failed,
                tolerance: number(json, "Tolerance") as f32,
            })
        }
        "MemoriesCondition" => {
            Interaction::MemoriesConditionInteraction(MemoriesConditionInteraction {
                wait_for_data_from: base.wait_for_data_from,
                effects: base.effects,
                horizontal_speed_multiplier: base.horizontal_speed_multiplier,
                run_time: base.run_time,
                on_item_change_behavior: base.on_item_change_behavior,
                settings: base.settings,
                rules: base.rules,
                tags: base.tags,
                camera: base.camera,
                memories_next: memories_next(registry, key, json.get("Next")),
                failed: base.failed,
            })
        }
        "ClearEntityEffect" => {
            Interaction::ClearEntityEffectInteraction(ClearEntityEffectInteraction {
                wait_for_data_from: base.wait_for_data_from,
                effects: base.effects,
                horizontal_speed_multiplier: base.horizontal_speed_multiplier,
                run_time: base.run_time,
                on_item_change_behavior: base.on_item_change_behavior,
                settings: base.settings,
                rules: base.rules,
                tags: base.tags,
                camera: base.camera,
                next: base.next,
                failed: base.failed,
                effect_id: json
                    .get("EntityEffectId")
                    .and_then(Value::as_str)
                    .and_then(|id| registry.entity_effects.id_of(id))
                    .unwrap_or(0),
                entity_target: interaction_target(json.get("Entity")),
            })
        }
        "BreakBlock" => Interaction::BreakBlockInteraction(BreakBlockInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            use_latest_target: json
                .get("UseLatestTarget")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            harvest: json
                .get("Harvest")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            soft_only: json
                .get("SoftOnly")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
        "PickBlock" => Interaction::PickBlockInteraction(PickBlockInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            use_latest_target: json
                .get("UseLatestTarget")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
        "FirstClick" => Interaction::FirstClickInteraction(FirstClickInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            click: nested_interaction_index(registry, key, "Click", json.get("Click")),
            held: nested_interaction_index(registry, key, "Held", json.get("Held")),
        }),
        "ModifyInventory" => Interaction::ModifyInventoryInteraction(ModifyInventoryInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            required_game_mode: None,
            item_to_remove: None,
            adjust_held_item_quantity: json
                .get("AdjustHeldItemQuantity")
                .and_then(Value::as_i64)
                .unwrap_or(0) as i32,
            item_to_add: None,
            broken_item: None,
            adjust_held_item_durability: number(json, "AdjustHeldItemDurability"),
        }),
        "ApplyForce" => Interaction::ApplyForceInteraction(ApplyForceInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            velocity_config: None,
            change_velocity_type: match json.get("ChangeVelocityType").and_then(Value::as_str) {
                Some("Set") => hytale_protocol::generated::common::ChangeVelocityType::Set,
                _ => hytale_protocol::generated::common::ChangeVelocityType::Add,
            },
            forces: Vec::new(),
            duration: number(json, "RunTime") as f32,
            vertical_clamp: None,
            wait_for_ground: json
                .get("WaitForGround")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            wait_for_collision: json
                .get("WaitForCollision")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            ground_check_delay: number(json, "GroundCheckDelay") as f32,
            collision_check_delay: number(json, "CollisionCheckDelay") as f32,
            ground_next: nested_interaction_index(
                registry,
                key,
                "GroundNext",
                json.get("GroundNext"),
            ),
            collision_next: nested_interaction_index(
                registry,
                key,
                "CollisionNext",
                json.get("CollisionNext"),
            ),
            raycast_distance: number(json, "RaycastDistance") as f32,
            raycast_height_offset: number(json, "RaycastHeightOffset") as f32,
            raycast_mode: Default::default(),
            use_target_block_for_direction: false,
        }),
        "UseEntity" => Interaction::UseEntityInteraction(UseEntityInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
        }),
        "MovementCondition" => {
            Interaction::MovementConditionInteraction(MovementConditionInteraction {
                wait_for_data_from: base.wait_for_data_from,
                effects: base.effects,
                horizontal_speed_multiplier: base.horizontal_speed_multiplier,
                run_time: base.run_time,
                on_item_change_behavior: base.on_item_change_behavior,
                settings: base.settings,
                rules: base.rules,
                tags: base.tags,
                camera: base.camera,
                next: base.next,
                failed: base.failed,
                forward: nested_interaction_index(registry, key, "Forward", json.get("Forward")),
                back: nested_interaction_index(registry, key, "Back", json.get("Back")),
                left: nested_interaction_index(registry, key, "Left", json.get("Left")),
                right: nested_interaction_index(registry, key, "Right", json.get("Right")),
                forward_left: nested_interaction_index(
                    registry,
                    key,
                    "ForwardLeft",
                    json.get("ForwardLeft"),
                ),
                forward_right: nested_interaction_index(
                    registry,
                    key,
                    "ForwardRight",
                    json.get("ForwardRight"),
                ),
                back_left: nested_interaction_index(
                    registry,
                    key,
                    "BackLeft",
                    json.get("BackLeft"),
                ),
                back_right: nested_interaction_index(
                    registry,
                    key,
                    "BackRight",
                    json.get("BackRight"),
                ),
            })
        }
        "DragPlaceBlock" => Interaction::DragPlaceBlockInteraction(DragPlaceBlockInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            fork_interactions: nested_root_interaction_index(
                registry,
                key,
                "ForkInteractions",
                json.get("ForkInteractions"),
            ),
            max_blocks_per_tick: json
                .get("MaxBlocksPerTick")
                .and_then(Value::as_i64)
                .unwrap_or(0) as i32,
            max_blocks_per_gesture: json
                .get("MaxBlocksPerGesture")
                .and_then(Value::as_i64)
                .unwrap_or(0) as i32,
        }),
        // Java `DragEraseBlockInteraction` extends `DragPlaceBlockInteraction`
        // and uses the same packet fields with a distinct protocol type id.
        "DragEraseBlock" => Interaction::DragEraseBlockInteraction(DragEraseBlockInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            fork_interactions: nested_root_interaction_index(
                registry,
                key,
                "ForkInteractions",
                json.get("ForkInteractions"),
            ),
            max_blocks_per_tick: json
                .get("MaxBlocksPerTick")
                .and_then(Value::as_i64)
                .unwrap_or(0) as i32,
            max_blocks_per_gesture: json
                .get("MaxBlocksPerGesture")
                .and_then(Value::as_i64)
                .unwrap_or(0) as i32,
        }),
        "ExtrudePlaceBlock" => {
            Interaction::ExtrudePlaceBlockInteraction(ExtrudePlaceBlockInteraction {
                wait_for_data_from: base.wait_for_data_from,
                effects: base.effects,
                horizontal_speed_multiplier: base.horizontal_speed_multiplier,
                run_time: base.run_time,
                on_item_change_behavior: base.on_item_change_behavior,
                settings: base.settings,
                rules: base.rules,
                tags: base.tags,
                camera: base.camera,
                next: base.next,
                failed: base.failed,
                fork_interactions: nested_root_interaction_index(
                    registry,
                    key,
                    "ForkInteractions",
                    json.get("ForkInteractions"),
                ),
                max_blocks_per_tick: json
                    .get("MaxBlocksPerTick")
                    .and_then(Value::as_i64)
                    .unwrap_or(0) as i32,
                max_blocks_per_gesture: json
                    .get("MaxBlocksPerGesture")
                    .and_then(Value::as_i64)
                    .unwrap_or(0) as i32,
            })
        }
        "SurfaceDrawPlaceBlock" => {
            Interaction::SurfaceDrawPlaceBlockInteraction(SurfaceDrawPlaceBlockInteraction {
                wait_for_data_from: base.wait_for_data_from,
                effects: base.effects,
                horizontal_speed_multiplier: base.horizontal_speed_multiplier,
                run_time: base.run_time,
                on_item_change_behavior: base.on_item_change_behavior,
                settings: base.settings,
                rules: base.rules,
                tags: base.tags,
                camera: base.camera,
                next: base.next,
                failed: base.failed,
                fork_interactions: nested_root_interaction_index(
                    registry,
                    key,
                    "ForkInteractions",
                    json.get("ForkInteractions"),
                ),
                max_blocks_per_tick: json
                    .get("MaxBlocksPerTick")
                    .and_then(Value::as_i64)
                    .unwrap_or(0) as i32,
                max_blocks_per_gesture: json
                    .get("MaxBlocksPerGesture")
                    .and_then(Value::as_i64)
                    .unwrap_or(0) as i32,
            })
        }
        "Replace" => Interaction::ReplaceInteraction(ReplaceInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            default_value: nested_root_interaction_index(
                registry,
                key,
                "DefaultValue",
                json.get("DefaultValue"),
            ),
            variable: json
                .get("Var")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
        }),
        "ResetCooldown" => Interaction::ResetCooldownInteraction(ResetCooldownInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            cooldown: interaction_cooldown(json.get("Cooldown")),
        }),
        "CancelChain" => Interaction::CancelChainInteraction(CancelChainInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
            chain_id: json
                .get("ChainId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        }),
        "ChangeActiveSlot" => {
            Interaction::ChangeActiveSlotInteraction(ChangeActiveSlotInteraction {
                wait_for_data_from: base.wait_for_data_from,
                effects: base.effects,
                horizontal_speed_multiplier: base.horizontal_speed_multiplier,
                run_time: base.run_time,
                on_item_change_behavior: base.on_item_change_behavior,
                settings: base.settings,
                rules: base.rules,
                tags: base.tags,
                camera: base.camera,
                // Java `ChangeActiveSlotInteraction.UNSET_INT`; the chain
                // supplies the slot when the asset has no explicit target.
                target_slot: json
                    .get("TargetSlot")
                    .and_then(Value::as_i64)
                    .map_or(i32::MIN, |slot| slot as i32),
            })
        }
        _ if is_simple_block_type(node_type) => {
            Interaction::SimpleBlockInteraction(simple_block_from_base(base, json))
        }
        _ => Interaction::SimpleInteraction(SimpleInteraction {
            wait_for_data_from: base.wait_for_data_from,
            effects: base.effects,
            horizontal_speed_multiplier: base.horizontal_speed_multiplier,
            run_time: base.run_time,
            on_item_change_behavior: base.on_item_change_behavior,
            settings: base.settings,
            rules: base.rules,
            tags: base.tags,
            camera: base.camera,
            next: base.next,
            failed: base.failed,
        }),
    }
}

fn root_interaction(registry: &AssetRegistry, key: &str, json: &Value) -> RootInteraction {
    let interactions = interaction_indices(registry, key, "Interactions", json.get("Interactions"));
    RootInteraction {
        id: Some(key.to_string()),
        interactions,
        cooldown: None,
        settings: None,
        rules: Default::default(),
        tags: None,
        click_queuing_timeout: number(json, "ClickQueuingTimeout") as f32,
        require_new_click: json
            .get("RequireNewClick")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        hud_input_binding_entry: json
            .get("HudInputBindingEntry")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
    }
}

fn material_quantity(value: &Value) -> Option<MaterialQuantity> {
    let object = value.as_object()?;
    Some(MaterialQuantity {
        item_id: object
            .get("ItemId")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        item_tag: object.get("ItemTag").and_then(Value::as_i64).unwrap_or(0) as i32,
        resource_type_id: object
            .get("ResourceTypeId")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        quantity: object.get("Quantity").and_then(Value::as_i64).unwrap_or(0) as i32,
    })
}

fn material_quantities(value: Option<&Value>) -> Option<Vec<MaterialQuantity>> {
    let values = value?.as_array()?;
    let values: Vec<MaterialQuantity> = values.iter().filter_map(material_quantity).collect();
    (!values.is_empty()).then_some(values)
}

fn bench_requirements(value: Option<&Value>) -> Option<Vec<BenchRequirement>> {
    let requirements = value?.as_array()?;
    let requirements: Vec<BenchRequirement> = requirements
        .iter()
        .filter_map(|requirement| {
            let requirement = requirement.as_object()?;
            Some(BenchRequirement {
                r#type: match requirement.get("Type").and_then(Value::as_str) {
                    Some("Processing") => BenchType::Processing,
                    Some("DiagramCrafting") => BenchType::DiagramCrafting,
                    Some("StructuralCrafting") => BenchType::StructuralCrafting,
                    _ => BenchType::Crafting,
                },
                id: requirement
                    .get("Id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                categories: requirement
                    .get("Categories")
                    .and_then(Value::as_array)
                    .map(|categories| {
                        categories
                            .iter()
                            .filter_map(Value::as_str)
                            .map(ToOwned::to_owned)
                            .collect::<Vec<_>>()
                    })
                    .filter(|categories| !categories.is_empty()),
                required_tier_level: requirement
                    .get("RequiredTierLevel")
                    .and_then(Value::as_i64)
                    .unwrap_or(0) as i32,
                required_augment_tags: requirement
                    .get("RequiredAugmentTags")
                    .and_then(Value::as_array)
                    .map(|tags| {
                        tags.iter()
                            .filter_map(Value::as_str)
                            .map(ToOwned::to_owned)
                            .collect::<Vec<_>>()
                    })
                    .filter(|tags| !tags.is_empty()),
            })
        })
        .collect();
    (!requirements.is_empty()).then_some(requirements)
}

fn crafting_recipe(key: &str, json: &Value) -> CraftingRecipe {
    let primary_output = json.get("PrimaryOutput").and_then(material_quantity);
    let outputs = material_quantities(json.get("Output")).or_else(|| {
        // Java `CraftingRecipe.processConfig`: an omitted `Output` defaults to
        // the primary output.
        primary_output.clone().map(|output| vec![output])
    });
    CraftingRecipe {
        id: Some(key.to_string()),
        inputs: material_quantities(json.get("Input")),
        outputs,
        primary_output,
        bench_requirement: bench_requirements(json.get("BenchRequirement")),
        knowledge_required: json
            .get("KnowledgeRequired")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        time_seconds: number(json, "TimeSeconds") as f32,
        required_memories_level: json
            .get("RequiredMemoriesLevel")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32,
    }
}

fn audio_ducking_rules(
    registry: &AssetRegistry,
    value: Option<&Value>,
) -> Option<Vec<AudioCategoryDuckingRule>> {
    let rules = value?.as_array()?;
    let rules: Vec<AudioCategoryDuckingRule> = rules
        .iter()
        .filter_map(|rule| {
            let rule = rule.as_object()?;
            Some(AudioCategoryDuckingRule {
                target_audio_category_index: rule
                    .get("TargetCategory")
                    .and_then(Value::as_str)
                    .and_then(|id| registry.audio_categories.id_of(id))
                    .unwrap_or(0),
                ducking_volume_db: map_number(rule, "DuckingVolumeDb") as f32,
                attack_ms: map_number(rule, "AttackMs") as f32,
                hold_ms: map_number(rule, "HoldMs") as f32,
                release_ms: map_number(rule, "ReleaseMs") as f32,
                curve: fade_curve(rule.get("Curve")),
                release_curve: fade_curve(rule.get("ReleaseCurve")),
                priority: rule.get("Priority").and_then(Value::as_i64).unwrap_or(0) as i16,
            })
        })
        .collect();
    (!rules.is_empty()).then_some(rules)
}

fn stinger(registry: &AssetRegistry, key: &str, json: &Value) -> Stinger {
    let music_container_index = match json.get("MusicContainer") {
        Some(Value::String(id)) => registry.music_containers.id_of(id).unwrap_or(0),
        Some(Value::Object(_)) => registry
            .music_containers
            .id_of(&format!("*{key}_MusicContainer"))
            .unwrap_or(0),
        _ => 0,
    };
    Stinger {
        id: Some(key.to_string()),
        music_container_index,
        max_instance: json.get("MaxInstance").and_then(Value::as_i64).unwrap_or(1) as i32,
        priority: json.get("Priority").and_then(Value::as_i64).unwrap_or(0) as i16,
        exclusion_group: json
            .get("ExclusionGroup")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        audio_category_index: json
            .get("AudioCategory")
            .and_then(Value::as_str)
            .and_then(|id| registry.audio_categories.id_of(id))
            .unwrap_or(0),
        volume: decibels_to_linear(json.get("Volume").and_then(Value::as_f64).unwrap_or(0.0) as f32),
        ducking_rules: audio_ducking_rules(registry, json.get("DuckingRules")),
    }
}

fn tempo_settings(value: Option<&Value>) -> Option<TempoSettings> {
    let object = value?.as_object()?;
    Some(TempoSettings {
        bpm: map_number(object, "Bpm") as f32,
        beats_per_bar: object
            .get("BeatsPerBar")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32,
        beat_value: object.get("BeatValue").and_then(Value::as_i64).unwrap_or(0) as i32,
    })
}

fn stinger_bindings(
    registry: &AssetRegistry,
    value: Option<&Value>,
) -> Option<Vec<StingerBinding>> {
    let bindings = value?.as_array()?;
    let bindings: Vec<StingerBinding> = bindings
        .iter()
        .filter_map(|binding| {
            let object = binding.as_object()?;
            Some(StingerBinding {
                music_event: object
                    .get("MusicEvent")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                stinger_index: object
                    .get("Stinger")
                    .and_then(Value::as_str)
                    .and_then(|id| registry.stingers.id_of(id))
                    .unwrap_or(0),
                play_at: music_sync(object.get("PlayAt")),
                min_repeat_interval_seconds: map_number(object, "MinRepeatIntervalSeconds") as f32,
                short_lead: match object.get("ShortLead").and_then(Value::as_str) {
                    Some("Skip") => StingerShortLead::Skip,
                    Some("Defer") => StingerShortLead::Defer,
                    Some("TrimPickup") => StingerShortLead::TrimPickup,
                    _ => StingerShortLead::DropPickup,
                },
            })
        })
        .collect();
    (!bindings.is_empty()).then_some(bindings)
}

fn music_container_child_indices(
    registry: &AssetRegistry,
    key: &str,
    value: Option<&Value>,
) -> Option<Vec<i32>> {
    let children = value?.as_array()?;
    let indices: Vec<i32> = children
        .iter()
        .enumerate()
        .map(|(index, child)| match child {
            Value::String(name) => registry.music_containers.id_of(name).unwrap_or(0),
            Value::Object(_) => registry
                .music_containers
                .id_of(&format!("*{key}_Children_{index}"))
                .unwrap_or(0),
            _ => 0,
        })
        .collect();
    (!indices.is_empty()).then_some(indices)
}

fn music_layer_container_index(
    registry: &AssetRegistry,
    key: &str,
    index: usize,
    value: Option<&Value>,
) -> i32 {
    match value {
        Some(Value::String(name)) => registry.music_containers.id_of(name).unwrap_or(0),
        Some(Value::Object(_)) => registry
            .music_containers
            .id_of(&format!("*{key}_Layers_{index}_Container"))
            .unwrap_or(0),
        _ => 0,
    }
}

fn music_container_layers(
    registry: &AssetRegistry,
    key: &str,
    value: Option<&Value>,
) -> Option<Vec<LayerPlacement>> {
    let layers = value?.as_array()?;
    let layers: Vec<LayerPlacement> = layers
        .iter()
        .enumerate()
        .filter_map(|(index, layer)| {
            let layer = layer.as_object()?;
            Some(LayerPlacement {
                container_index: music_layer_container_index(
                    registry,
                    key,
                    index,
                    layer.get("Container"),
                ),
                name: layer
                    .get("Name")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                clip_start: bar_beat_duration(layer.get("ClipStart")),
                state_bindings: state_bindings(registry, layer.get("StateBindings")),
            })
        })
        .collect();
    (!layers.is_empty()).then_some(layers)
}

fn bar_beat_position(value: Option<&Value>) -> Option<BarBeatPosition> {
    let object = value?.as_object()?;
    Some(BarBeatPosition {
        bar: object.get("Bar").and_then(Value::as_i64).unwrap_or(1) as i32,
        beat: object.get("Beat").and_then(Value::as_i64).unwrap_or(1) as i32,
        ms: map_number(object, "Ms") as f32,
    })
}

fn music_markers(value: Option<&Value>, tempo: Option<&TempoSettings>) -> Option<Vec<MusicMarker>> {
    let markers = value?.as_array()?;
    let mut markers: Vec<MusicMarker> = markers
        .iter()
        .filter_map(|marker| {
            let marker = marker.as_object()?;
            Some(MusicMarker {
                name: marker
                    .get("Name")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                at: bar_beat_position(marker.get("At")),
            })
        })
        .collect();
    let position_ms = |position: &BarBeatPosition| -> f32 {
        match tempo {
            Some(tempo) if tempo.bpm > 0.0 => {
                let beat_duration = 60000.0 / tempo.bpm
                    * if tempo.beat_value <= 0 {
                        1.0
                    } else {
                        4.0 / tempo.beat_value as f32
                    };
                ((position.bar - 1) * tempo.beats_per_bar + (position.beat - 1)) as f32
                    * beat_duration
                    + position.ms
            }
            _ => position.ms,
        }
    };
    markers.sort_by(|left, right| {
        let left = left.at.as_ref().map_or(0.0, position_ms);
        let right = right.at.as_ref().map_or(0.0, position_ms);
        left.total_cmp(&right)
    });
    (!markers.is_empty()).then_some(markers)
}

struct MusicContainerBase {
    volume: f32,
    loop_count: i32,
    weight: f32,
    silence_after: Option<Rangef>,
    exit_silence: Option<Rangef>,
    fade_in_duration: f32,
    fade_out_duration: f32,
    transition_type: MusicTransitionType,
    transition_duration: f32,
    exit_at: Option<MusicSync>,
    align: Option<DestinationAlign>,
    align_marker_name: Option<String>,
    play_to_completion: bool,
    resume_memory_duration: f32,
    name_translation_key: Option<String>,
    audio_category_index: i32,
    tempo: Option<TempoSettings>,
    state_bindings: Option<Vec<StateBinding>>,
    stingers: Option<Vec<StingerBinding>>,
}

fn music_container_base(registry: &AssetRegistry, json: &Value) -> MusicContainerBase {
    let tempo = tempo_settings(json.get("Tempo"));
    MusicContainerBase {
        volume: decibels_to_linear(json.get("Volume").and_then(Value::as_f64).unwrap_or(0.0) as f32),
        loop_count: json.get("LoopCount").and_then(Value::as_i64).unwrap_or(1) as i32,
        weight: json.get("Weight").and_then(Value::as_f64).unwrap_or(1.0) as f32,
        silence_after: ranged_f32(json.get("SilenceAfter")),
        exit_silence: ranged_f32(json.get("ExitSilence")),
        fade_in_duration: number(json, "FadeInDuration") as f32,
        fade_out_duration: number(json, "FadeOutDuration") as f32,
        transition_type: match json.get("TransitionType").and_then(Value::as_str) {
            Some("Crossfade") => MusicTransitionType::Crossfade,
            Some("Immediate") => MusicTransitionType::Immediate,
            _ => MusicTransitionType::FadeOutFadeIn,
        },
        transition_duration: number(json, "TransitionDuration") as f32,
        exit_at: music_sync(json.get("ExitAt")),
        align: json
            .get("Align")
            .and_then(Value::as_str)
            .map(|align| match align {
                "NamedMarker" => DestinationAlign::NamedMarker,
                "SamePosition" => DestinationAlign::SamePosition,
                _ => DestinationAlign::EntryMarker,
            }),
        align_marker_name: json
            .get("AlignMarker")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        play_to_completion: json
            .get("PlayToCompletion")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        resume_memory_duration: json
            .get("ResumeMemoryDuration")
            .and_then(Value::as_f64)
            .unwrap_or(30.0) as f32,
        name_translation_key: json
            .get("NameTranslationKey")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        audio_category_index: json
            .get("AudioCategory")
            .and_then(Value::as_str)
            .and_then(|id| registry.audio_categories.id_of(id))
            .unwrap_or(0),
        tempo,
        state_bindings: state_bindings(registry, json.get("StateBindings")),
        stingers: stinger_bindings(registry, json.get("Stingers")),
    }
}

fn music_container(registry: &AssetRegistry, key: &str, json: &Value) -> MusicContainer {
    let base = music_container_base(registry, json);
    match json
        .get("Type")
        .and_then(Value::as_str)
        .unwrap_or("SingleTrack")
    {
        "Random" => MusicContainer::RandomMusicContainer(RandomMusicContainer {
            volume: base.volume,
            loop_count: base.loop_count,
            weight: base.weight,
            silence_after: base.silence_after,
            exit_silence: base.exit_silence,
            fade_in_duration: base.fade_in_duration,
            fade_out_duration: base.fade_out_duration,
            transition_type: base.transition_type,
            transition_duration: base.transition_duration,
            exit_at: base.exit_at,
            align: base.align,
            align_marker_name: base.align_marker_name,
            play_to_completion: base.play_to_completion,
            resume_memory_duration: base.resume_memory_duration,
            name_translation_key: base.name_translation_key,
            audio_category_index: base.audio_category_index,
            tempo: base.tempo,
            state_bindings: base.state_bindings,
            stingers: base.stingers,
            mode: match json.get("Mode").and_then(Value::as_str) {
                Some("Random") => RandomMode::Random,
                _ => RandomMode::Shuffle,
            },
            avoid_repeat_count: json
                .get("AvoidRepeatCount")
                .and_then(Value::as_i64)
                .unwrap_or(0) as i32,
            children: music_container_child_indices(registry, key, json.get("Children")),
        }),
        "Sequence" => MusicContainer::SequenceMusicContainer(SequenceMusicContainer {
            volume: base.volume,
            loop_count: base.loop_count,
            weight: base.weight,
            silence_after: base.silence_after,
            exit_silence: base.exit_silence,
            fade_in_duration: base.fade_in_duration,
            fade_out_duration: base.fade_out_duration,
            transition_type: base.transition_type,
            transition_duration: base.transition_duration,
            exit_at: base.exit_at,
            align: base.align,
            align_marker_name: base.align_marker_name,
            play_to_completion: base.play_to_completion,
            resume_memory_duration: base.resume_memory_duration,
            name_translation_key: base.name_translation_key,
            audio_category_index: base.audio_category_index,
            tempo: base.tempo.clone(),
            state_bindings: base.state_bindings.clone(),
            stingers: base.stingers.clone(),
            children: music_container_child_indices(registry, key, json.get("Children")),
        }),
        "Horizontal" => {
            let audio_state_id = json.get("AudioState").and_then(Value::as_str);
            let audio_state = audio_state_id.and_then(|id| registry.audio_states.get(id));
            let values: Vec<&str> = audio_state
                .into_iter()
                .flat_map(|state| {
                    state
                        .value
                        .get("Values")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                })
                .filter_map(Value::as_str)
                .collect();
            let phase_value_indices =
                json.get("Phases")
                    .and_then(Value::as_array)
                    .and_then(|phases| {
                        if values.is_empty() {
                            return None;
                        }
                        let mut indices = vec![-1; values.len()];
                        for phase in phases {
                            let Some(phase) = phase.as_object() else {
                                continue;
                            };
                            let Some(value) = phase.get("Value").and_then(Value::as_str) else {
                                continue;
                            };
                            let Some(index) =
                                values.iter().position(|candidate| *candidate == value)
                            else {
                                continue;
                            };
                            indices[index] =
                                phase.get("Phase").and_then(Value::as_i64).unwrap_or(-1) as i32;
                        }
                        Some(indices)
                    });
            MusicContainer::HorizontalMusicContainer(HorizontalMusicContainer {
                volume: base.volume,
                loop_count: base.loop_count,
                weight: base.weight,
                silence_after: base.silence_after,
                exit_silence: base.exit_silence,
                fade_in_duration: base.fade_in_duration,
                fade_out_duration: base.fade_out_duration,
                transition_type: base.transition_type,
                transition_duration: base.transition_duration,
                exit_at: base.exit_at,
                align: base.align,
                align_marker_name: base.align_marker_name,
                play_to_completion: base.play_to_completion,
                resume_memory_duration: base.resume_memory_duration,
                name_translation_key: base.name_translation_key,
                audio_category_index: base.audio_category_index,
                tempo: base.tempo.clone(),
                state_bindings: base.state_bindings.clone(),
                stingers: base.stingers.clone(),
                default_phase_transition_type: match json
                    .get("DefaultPhaseTransitionType")
                    .and_then(Value::as_str)
                {
                    Some("FadeOutFadeIn") => MusicTransitionType::FadeOutFadeIn,
                    Some("Immediate") => MusicTransitionType::Immediate,
                    _ => MusicTransitionType::Crossfade,
                },
                default_phase_transition_duration: number(json, "DefaultPhaseTransitionDuration")
                    as f32,
                children: music_container_child_indices(registry, key, json.get("Children")),
                audio_state_index: audio_state.and_then(|state| state.id).unwrap_or(0),
                phase_value_indices,
            })
        }
        "Segment" => MusicContainer::SegmentMusicContainer(SegmentMusicContainer {
            volume: base.volume,
            loop_count: base.loop_count,
            weight: base.weight,
            silence_after: base.silence_after,
            exit_silence: base.exit_silence,
            fade_in_duration: base.fade_in_duration,
            fade_out_duration: base.fade_out_duration,
            transition_type: base.transition_type,
            transition_duration: base.transition_duration,
            exit_at: base.exit_at,
            align: base.align,
            align_marker_name: base.align_marker_name,
            play_to_completion: base.play_to_completion,
            resume_memory_duration: base.resume_memory_duration,
            name_translation_key: base.name_translation_key,
            audio_category_index: base.audio_category_index,
            tempo: base.tempo.clone(),
            state_bindings: base.state_bindings.clone(),
            stingers: base.stingers.clone(),
            layers: music_container_layers(registry, key, json.get("Layers")),
            entry_marker: bar_beat_duration(json.get("EntryMarker")),
            exit_marker: bar_beat_duration(json.get("ExitMarker")),
            markers: music_markers(json.get("Markers"), base.tempo.as_ref()),
        }),
        _ => MusicContainer::SingleTrackMusicContainer(SingleTrackMusicContainer {
            volume: base.volume,
            loop_count: base.loop_count,
            weight: base.weight,
            silence_after: base.silence_after,
            exit_silence: base.exit_silence,
            fade_in_duration: base.fade_in_duration,
            fade_out_duration: base.fade_out_duration,
            transition_type: base.transition_type,
            transition_duration: base.transition_duration,
            exit_at: base.exit_at,
            align: base.align,
            align_marker_name: base.align_marker_name,
            play_to_completion: base.play_to_completion,
            resume_memory_duration: base.resume_memory_duration,
            name_translation_key: base.name_translation_key,
            audio_category_index: base.audio_category_index,
            tempo: base.tempo,
            state_bindings: base.state_bindings,
            stingers: base.stingers,
            track: json
                .get("Track")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
        }),
    }
}

fn rangeb(value: Option<&Value>, fallback: Rangeb) -> Rangeb {
    let Some(object) = value.and_then(Value::as_object) else {
        return fallback;
    };
    Rangeb {
        min: object.get("Min").and_then(Value::as_i64).unwrap_or(0) as i8,
        max: object.get("Max").and_then(Value::as_i64).unwrap_or(0) as i8,
    }
}

fn state_bindings(registry: &AssetRegistry, value: Option<&Value>) -> Option<Vec<StateBinding>> {
    let bindings = value?.as_array()?;
    let bindings: Vec<StateBinding> = bindings
        .iter()
        .filter_map(|binding| {
            let object = binding.as_object()?;
            let state_id = object.get("AudioState").and_then(Value::as_str)?;
            let state = registry.audio_states.get(state_id)?;
            let values: Vec<&str> = state
                .value
                .get("Values")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let deltas = object
                .get("Deltas")
                .and_then(Value::as_array)
                .map(|deltas| {
                    deltas
                        .iter()
                        .filter_map(|delta| {
                            let delta = delta.as_object()?;
                            let value_name = delta.get("Value").and_then(Value::as_str);
                            let value_index = value_name
                                .and_then(|name| values.iter().position(|value| *value == name))
                                .map_or(-1, |index| index as i32);
                            Some(StateDelta {
                                value_index,
                                volume_db: map_number(delta, "VolumeDb") as f32,
                                mute: delta.get("Mute").and_then(Value::as_bool).unwrap_or(false),
                                pitch_semitones: map_number(delta, "PitchSemitones") as f32,
                                fade: delta.get("Fade").and_then(state_fade),
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .filter(|deltas| !deltas.is_empty());
            Some(StateBinding {
                audio_state_index: state.id.unwrap_or(0),
                deltas,
            })
        })
        .collect();
    (!bindings.is_empty()).then_some(bindings)
}

fn state_fade(value: &Value) -> Option<StateFade> {
    let object = value.as_object()?;
    Some(StateFade {
        duration: bar_beat_duration(object.get("Duration")),
        curve: fade_curve(object.get("Curve")),
        delay: bar_beat_duration(object.get("Delay")),
    })
}

fn ambience_fx_conditions(
    registry: &AssetRegistry,
    key: &str,
    value: Option<&Value>,
) -> Option<AmbienceFXConditions> {
    let object = value?.as_object()?;
    let tag_index = |field: &str| -> i32 {
        let pattern_key = match object.get(field) {
            Some(Value::String(name)) => name.clone(),
            _ => format!("*{key}_Conditions_{field}"),
        };
        registry.tag_patterns.id_of(&pattern_key).unwrap_or(-1)
    };
    let indices = |field: &str, store: &AssetCollection<Value>| -> Option<Vec<i32>> {
        let values = object.get(field)?.as_array()?;
        Some(
            values
                .iter()
                .filter_map(Value::as_str)
                .map(|value| store.id_of(value).unwrap_or(0))
                .collect(),
        )
    };
    let surrounding = object
        .get("SurroundingBlockSoundSets")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let entry = entry.as_object()?;
                    Some(AmbienceFXBlockSoundSet {
                        block_sound_set_index: entry
                            .get("BlockSoundSetId")
                            .and_then(Value::as_str)
                            .and_then(|id| registry.block_sound_sets.id_of(id))
                            .unwrap_or(0),
                        percent: ranged_f32(entry.get("Percent")).unwrap_or_default(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .filter(|entries| !entries.is_empty());
    let physical_materials = |field: &str| -> Option<Vec<AmbienceFXPhysicalMaterial>> {
        let entries = object.get(field)?.as_array()?;
        let entries: Vec<AmbienceFXPhysicalMaterial> = entries
            .iter()
            .filter_map(|entry| {
                let entry = entry.as_object()?;
                Some(AmbienceFXPhysicalMaterial {
                    physical_material_index: entry
                        .get("PhysicalMaterialId")
                        .and_then(Value::as_str)
                        .and_then(|id| registry.physical_materials.id_of(id))
                        .unwrap_or(0),
                    percent: ranged_f32(entry.get("Percent")).unwrap_or_default(),
                })
            })
            .collect();
        (!entries.is_empty()).then_some(entries)
    };
    let enums = |field: &str| -> Option<Vec<&str>> {
        let values = object.get(field)?.as_array()?;
        Some(values.iter().filter_map(Value::as_str).collect())
    };
    let spaces = enums("Space").map(|values| {
        values
            .into_iter()
            .map(|value| match value {
                "Tiny" => SpaceSize::Tiny,
                "Small" => SpaceSize::Small,
                "Medium" => SpaceSize::Medium,
                "Large" => SpaceSize::Large,
                "Unbounded" => SpaceSize::Unbounded,
                _ => SpaceSize::Any,
            })
            .collect::<Vec<_>>()
    });
    let shelters = enums("Shelter").map(|values| {
        values
            .into_iter()
            .map(|value| match value {
                "Open" => ShelterType::Open,
                "Partial" => ShelterType::Partial,
                "Sheltered" => ShelterType::Sheltered,
                "Enclosed" => ShelterType::Enclosed,
                _ => ShelterType::Any,
            })
            .collect::<Vec<_>>()
    });
    let surfaces = enums("Surfaces").map(|values| {
        values
            .into_iter()
            .map(|value| match value {
                "Reflective" => SurfaceType::Reflective,
                "Mixed" => SurfaceType::Mixed,
                "Absorbent" => SurfaceType::Absorbent,
                _ => SurfaceType::Any,
            })
            .collect::<Vec<_>>()
    });
    Some(AmbienceFXConditions {
        never: object
            .get("Never")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        environment_indices: indices("EnvironmentIds", &registry.environments)
            .filter(|values| !values.is_empty()),
        weather_indices: indices("WeatherIds", &registry.weathers)
            .filter(|values| !values.is_empty()),
        fluid_fx_indices: indices("FluidFXIds", &registry.fluid_fx),
        environment_tag_pattern_index: tag_index("EnvironmentTagPattern"),
        weather_tag_pattern_index: tag_index("WeatherTagPattern"),
        surrounding_block_sound_sets: surrounding,
        altitude: ranged_i32(Some(object.get("Altitude").unwrap_or(&Value::Null)))
            .unwrap_or(Range { min: 0, max: 512 }),
        walls: rangeb(object.get("Walls"), Rangeb { min: 0, max: 4 }),
        roof: object.get("Roof").and_then(Value::as_bool).unwrap_or(false),
        roof_material_tag_pattern_index: tag_index("RoofMaterialTagPattern"),
        floor: object
            .get("Floor")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        sun_light_level: rangeb(object.get("SunLightLevel"), Rangeb { min: 0, max: 15 }),
        torch_light_level: rangeb(object.get("TorchLightLevel"), Rangeb { min: 0, max: 15 }),
        global_light_level: rangeb(object.get("GlobalLightLevel"), Rangeb { min: 0, max: 15 }),
        day_time: ranged_f32(object.get("DayTime")).unwrap_or(Rangef {
            min: 0.0,
            max: 24.0,
        }),
        space: spaces,
        shelter: shelters,
        surfaces,
        roof_state: match object.get("RoofState").and_then(Value::as_str) {
            Some("Roofed") => RoofState::Roofed,
            Some("Unroofed") => RoofState::Unroofed,
            _ => RoofState::Any,
        },
        space_scale_range: ranged_f32(object.get("SpaceScaleRange")),
        space_scale_min_range: ranged_f32(object.get("SpaceScaleMinRange")),
        space_scale_max_range: ranged_f32(object.get("SpaceScaleMaxRange")),
        escaped_ray_percent_range: ranged_f32(object.get("EscapedRayPercentRange")),
        reflection_coeff_range: ranged_f32(object.get("ReflectionCoeffRange")),
        absorption_coeff_range: ranged_f32(object.get("AbsorptionCoeffRange")),
        roof_distance_range: ranged_f32(object.get("RoofDistanceRange")),
        surface_physical_materials: physical_materials("SurfacePhysicalMaterials"),
        surface_physical_materials_match_any: object
            .get("SurfacePhysicalMaterialsMatchAny")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        exterior_roof_physical_materials: physical_materials("ExteriorRoofPhysicalMaterials"),
        exterior_roof_physical_materials_match_any: object
            .get("ExteriorRoofPhysicalMaterialsMatchAny")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn ambience_fx_sound(registry: &AssetRegistry, value: &Value) -> Option<AmbienceFXSound> {
    let object = value.as_object()?;
    Some(AmbienceFXSound {
        sound_event_index: object
            .get("SoundEventId")
            .and_then(Value::as_str)
            .and_then(|id| registry.sound_events.id_of(id))
            .unwrap_or(0),
        play3_d: match object.get("Play3D").and_then(Value::as_str) {
            Some("LocationName") => AmbienceFXSoundPlay3D::LocationName,
            Some("LocationNameRandom") => AmbienceFXSoundPlay3D::LocationNameRandom,
            Some("No") => AmbienceFXSoundPlay3D::No,
            _ => AmbienceFXSoundPlay3D::Random,
        },
        block_sound_set_index: object
            .get("BlockSoundSetId")
            .and_then(Value::as_str)
            .and_then(|id| registry.block_sound_sets.id_of(id))
            .unwrap_or(0),
        altitude: match object.get("Altitude").and_then(Value::as_str) {
            Some("Lowest") => AmbienceFXAltitude::Lowest,
            Some("Highest") => AmbienceFXAltitude::Highest,
            Some("Random") => AmbienceFXAltitude::Random,
            _ => AmbienceFXAltitude::Normal,
        },
        frequency: ranged_f32(object.get("Frequency")).unwrap_or(Rangef {
            min: 1.0,
            max: 10.0,
        }),
        radius: ranged_i32(object.get("Radius")).unwrap_or(Range { min: 0, max: 24 }),
        max_bodies_per_emitter: object
            .get("MaxBodiesPerEmitter")
            .and_then(Value::as_i64)
            .unwrap_or(8) as i32,
        sunlight_range: object
            .get("SunlightRange")
            .map(|value| rangeb(Some(value), Rangeb { min: 0, max: 0 })),
        state_bindings: state_bindings(registry, object.get("StateBindings")),
    })
}

fn ambience_fx(registry: &AssetRegistry, key: &str, json: &Value) -> AmbienceFX {
    let sounds = json
        .get("Sounds")
        .and_then(Value::as_array)
        .map(|sounds| {
            sounds
                .iter()
                .filter_map(|sound| ambience_fx_sound(registry, sound))
                .collect::<Vec<_>>()
        })
        .filter(|sounds| !sounds.is_empty());
    let ambient_bed = json
        .get("AmbientBed")
        .and_then(Value::as_object)
        .map(|bed| AmbienceFXAmbientBed {
            track: bed
                .get("Track")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .unwrap_or_default(),
            volume: decibels_to_linear(map_number(bed, "Volume") as f32),
            transition_speed: match bed.get("TransitionSpeed").and_then(Value::as_str) {
                Some("Fast") => AmbienceTransitionSpeed::Fast,
                Some("Instant") => AmbienceTransitionSpeed::Instant,
                _ => AmbienceTransitionSpeed::Default,
            },
            state_bindings: state_bindings(registry, bed.get("StateBindings")),
        });
    let sound_effect = json
        .get("SoundEffect")
        .and_then(Value::as_object)
        .map(|effect| AmbienceFXSoundEffect {
            reverb_effect_index: effect
                .get("ReverbEffectId")
                .and_then(Value::as_str)
                .and_then(|id| registry.reverb_effects.id_of(id))
                .unwrap_or(0),
            equalizer_effect_index: effect
                .get("EqualizerEffectId")
                .and_then(Value::as_str)
                .and_then(|id| registry.equalizer_effects.id_of(id))
                .unwrap_or(0),
            is_instant: effect
                .get("IsInstant")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        });
    let blocked = json
        .get("BlockedAmbienceFxIds")
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .filter_map(|id| registry.ambience_fxs.id_of(id))
                .collect::<Vec<_>>()
        })
        .filter(|ids| !ids.is_empty());
    let set_states = json
        .get("SetStates")
        .and_then(Value::as_array)
        .map(|states| {
            states
                .iter()
                .filter_map(|state| {
                    let state = state.as_object()?;
                    let state_id = state.get("AudioState").and_then(Value::as_str)?;
                    let record = registry.audio_states.get(state_id)?;
                    let values: Vec<&str> = record
                        .value
                        .get("Values")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .collect();
                    let value_index = state
                        .get("Value")
                        .and_then(Value::as_str)
                        .and_then(|value| values.iter().position(|candidate| *candidate == value))
                        .map_or(-1, |index| index as i32);
                    Some(AmbienceStateWrite {
                        audio_state_index: record.id.unwrap_or(0),
                        value_index,
                        transition_override: None,
                    })
                })
                .collect::<Vec<_>>()
        })
        .filter(|states| !states.is_empty());
    let music_container_index = match json.get("MusicContainer") {
        Some(Value::String(id)) => registry.music_containers.id_of(id).unwrap_or(0),
        Some(Value::Object(_)) => registry
            .music_containers
            .id_of(&format!("*{key}_MusicContainer"))
            .unwrap_or(0),
        _ => 0,
    };
    AmbienceFX {
        id: Some(key.to_string()),
        conditions: ambience_fx_conditions(registry, key, json.get("Conditions")),
        sounds,
        music_container_index,
        ambient_bed,
        sound_effect,
        priority: json.get("Priority").and_then(Value::as_i64).unwrap_or(0) as i32,
        blocked_ambience_fx_indices: blocked,
        audio_category_index: json
            .get("AudioCategory")
            .and_then(Value::as_str)
            .and_then(|id| registry.audio_categories.id_of(id))
            .unwrap_or(0),
        set_states,
    }
}

fn bar_beat_duration(value: Option<&Value>) -> Option<BarBeatDuration> {
    let object = value?.as_object()?;
    Some(BarBeatDuration {
        bars: object.get("Bars").and_then(Value::as_i64).unwrap_or(0) as i32,
        beats: map_number(object, "Beats") as f32,
        ms: map_number(object, "Ms") as f32,
    })
}

fn music_sync(value: Option<&Value>) -> Option<MusicSync> {
    let object = value?.as_object()?;
    Some(MusicSync {
        point: match object.get("Point").and_then(Value::as_str) {
            Some("NextBeat") => SyncPoint::NextBeat,
            Some("NextBar") => SyncPoint::NextBar,
            Some("ExitMarker") => SyncPoint::ExitMarker,
            Some("NextMarker") => SyncPoint::NextMarker,
            _ => SyncPoint::Immediate,
        },
        marker_name: object
            .get("Marker")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        offset: bar_beat_duration(object.get("Offset")),
        bar_multiple: object
            .get("BarMultiple")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32,
    })
}

fn fade_curve(value: Option<&Value>) -> FadeCurve {
    match value.and_then(Value::as_str) {
        Some("Linear") => FadeCurve::Linear,
        Some("Logarithmic") => FadeCurve::Logarithmic,
        Some("Exponential") => FadeCurve::Exponential,
        Some("SCurve") => FadeCurve::SCurve,
        _ => FadeCurve::EqualPowerSine,
    }
}

fn tag_pattern_matches(node: &TagPatternNode, tags: &[String]) -> bool {
    match node {
        TagPatternNode::Equals { tag } => tags.iter().any(|candidate| candidate == tag),
        TagPatternNode::And { operands } => operands
            .iter()
            .all(|operand| tag_pattern_matches(operand, tags)),
        TagPatternNode::Or { operands } => operands
            .iter()
            .any(|operand| tag_pattern_matches(operand, tags)),
        TagPatternNode::Not { pattern } => !tag_pattern_matches(pattern, tags),
    }
}

fn music_match_specificity(value: Option<&Value>) -> i32 {
    let Some(object) = value.and_then(Value::as_object) else {
        return 0;
    };
    if object.get("Container").and_then(Value::as_str).is_some() {
        2
    } else if object.contains_key("TagPattern") {
        1
    } else {
        0
    }
}

fn music_match_indices(registry: &AssetRegistry, value: Option<&Value>) -> Option<Vec<i32>> {
    let object = value?.as_object()?;
    if let Some(container) = object.get("Container").and_then(Value::as_str) {
        return Some(
            registry
                .music_containers
                .id_of(container)
                .into_iter()
                .collect(),
        );
    }
    if let Some(pattern_id) = object.get("TagPattern").and_then(Value::as_str) {
        let Some(pattern) = registry.tag_patterns.get(pattern_id) else {
            return Some(Vec::new());
        };
        let mut indices = registry
            .music_containers
            .iter()
            .filter_map(|record| {
                let tags = record.value.get("Tags").and_then(Value::as_array)?;
                let tags: Vec<String> = tags
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect();
                if tag_pattern_matches(&pattern.value.pattern, &tags) {
                    record.id
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        indices.sort_unstable();
        return Some(indices);
    }
    None
}

fn music_transition(registry: &AssetRegistry, key: &str, json: &Value) -> MusicTransition {
    let from = music_match_indices(registry, json.get("From"));
    let to = music_match_indices(registry, json.get("To"));
    MusicTransition {
        id: Some(key.to_string()),
        from_container_indices: from,
        to_container_indices: to,
        exit_at: music_sync(json.get("ExitAt")),
        align: match json.get("Align").and_then(Value::as_str) {
            Some("NamedMarker") => DestinationAlign::NamedMarker,
            Some("SamePosition") => DestinationAlign::SamePosition,
            _ => DestinationAlign::EntryMarker,
        },
        align_marker_name: json
            .get("AlignMarker")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        fade_out_duration: bar_beat_duration(json.get("FadeOutDuration")),
        fade_out_curve: fade_curve(json.get("FadeOutCurve")),
        fade_out_delay: bar_beat_duration(json.get("FadeOutDelay")),
        fade_in_duration: bar_beat_duration(json.get("FadeInDuration")),
        fade_in_curve: fade_curve(json.get("FadeInCurve")),
        play_post_exit: json
            .get("PlayPostExit")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        post_event: json
            .get("PostEvent")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        priority: json.get("Priority").and_then(Value::as_i64).unwrap_or(0) as i32,
        specificity: music_match_specificity(json.get("From")) * 3
            + music_match_specificity(json.get("To")),
    }
}

fn ranged_f32(value: Option<&Value>) -> Option<Rangef> {
    let object = value?.as_object()?;
    Some(Rangef {
        min: object.get("Min").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        max: object.get("Max").and_then(Value::as_f64).unwrap_or(0.0) as f32,
    })
}

fn ranged_i32(value: Option<&Value>) -> Option<Range> {
    let object = value?.as_object()?;
    Some(Range {
        min: object.get("Min").and_then(Value::as_i64).unwrap_or(0) as i32,
        max: object.get("Max").and_then(Value::as_i64).unwrap_or(0) as i32,
    })
}

fn ranged_rangeb(value: Option<&Value>) -> Option<Rangeb> {
    let object = value?.as_object()?;
    Some(Rangeb {
        min: object.get("Min").and_then(Value::as_i64).unwrap_or(0) as i8,
        max: object.get("Max").and_then(Value::as_i64).unwrap_or(0) as i8,
    })
}

fn range_vector2f(value: Option<&Value>) -> Option<RangeVector2f> {
    let object = value?.as_object()?;
    Some(RangeVector2f {
        x: ranged_f32(object.get("X")),
        y: ranged_f32(object.get("Y")),
    })
}

fn range_vector3f(value: Option<&Value>) -> Option<RangeVector3f> {
    let object = value?.as_object()?;
    Some(RangeVector3f {
        x: ranged_f32(object.get("X")),
        y: ranged_f32(object.get("Y")),
        z: ranged_f32(object.get("Z")),
    })
}

fn direction(value: Option<&Value>) -> Option<Direction> {
    let object = value?.as_object()?;
    Some(Direction {
        yaw: object.get("Yaw").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        pitch: object.get("Pitch").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        roll: object.get("Roll").and_then(Value::as_f64).unwrap_or(0.0) as f32,
    })
}

fn size(value: Option<&Value>) -> Option<Size> {
    let object = value?.as_object()?;
    Some(Size {
        width: object.get("Width").and_then(Value::as_i64).unwrap_or(0) as i32,
        height: object.get("Height").and_then(Value::as_i64).unwrap_or(0) as i32,
    })
}

fn map_number(object: &serde_json::Map<String, Value>, name: &str) -> f64 {
    object.get(name).and_then(Value::as_f64).unwrap_or(0.0)
}

fn particle_animation_frame(value: &Value) -> Option<ParticleAnimationFrame> {
    let object = value.as_object()?;
    Some(ParticleAnimationFrame {
        frame_index: ranged_rangeb(object.get("FrameIndex")),
        scale: range_vector2f(object.get("Scale")),
        rotation: range_vector3f(object.get("Rotation")),
        color: color(object.get("Color")),
        // Java's `ParticleAnimationFrame.UNASSIGNED_OPACITY`.
        opacity: object
            .get("Opacity")
            .and_then(Value::as_f64)
            .unwrap_or(-1.0) as f32,
    })
}

fn particle(value: Option<&Value>) -> Option<Particle> {
    let object = value?.as_object()?;
    let animation_frames = object
        .get("Animation")
        .and_then(Value::as_object)
        .map(|frames| {
            frames
                .iter()
                .filter_map(|(index, frame)| {
                    Some((index.parse::<i32>().ok()?, particle_animation_frame(frame)?))
                })
                .collect::<BTreeMap<_, _>>()
        })
        .unwrap_or_default();
    Some(Particle {
        texture_path: object
            .get("Texture")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        frame_size: size(object.get("FrameSize")),
        uv_option: match object.get("UVOption").and_then(Value::as_str) {
            Some("RandomFlipU") => ParticleUVOption::RandomFlipU,
            Some("RandomFlipV") => ParticleUVOption::RandomFlipV,
            Some("RandomFlipUV") => ParticleUVOption::RandomFlipUV,
            Some("FlipU") => ParticleUVOption::FlipU,
            Some("FlipV") => ParticleUVOption::FlipV,
            Some("FlipUV") => ParticleUVOption::FlipUV,
            _ => ParticleUVOption::None,
        },
        scale_ratio_constraint: match object.get("ScaleRatioConstraint").and_then(Value::as_str) {
            Some("Preserved") => ParticleScaleRatioConstraint::Preserved,
            Some("None") => ParticleScaleRatioConstraint::None,
            _ => ParticleScaleRatioConstraint::OneToOne,
        },
        soft_particles: match object.get("SoftParticles").and_then(Value::as_str) {
            Some("Disable") => SoftParticle::Disable,
            Some("Require") => SoftParticle::Require,
            _ => SoftParticle::Enable,
        },
        soft_particles_fade_factor: object
            .get("SoftParticlesFadeFactor")
            .and_then(Value::as_f64)
            .unwrap_or(1.0) as f32,
        camera_near_fade_start_distance: map_number(object, "CameraNearFadeStartDistance") as f32,
        camera_near_fade_end_distance: map_number(object, "CameraNearFadeEndDistance") as f32,
        camera_far_fade_start_distance: map_number(object, "CameraFarFadeStartDistance") as f32,
        camera_far_fade_end_distance: map_number(object, "CameraFarFadeEndDistance") as f32,
        use_sprite_blending: object
            .get("UseSpriteBlending")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        initial_animation_frame: object
            .get("InitialAnimationFrame")
            .and_then(particle_animation_frame),
        collision_animation_frame: object
            .get("CollisionAnimationFrame")
            .and_then(particle_animation_frame),
        animation_frames,
    })
}

fn particle_attractor(value: &Value) -> Option<ParticleAttractor> {
    let object = value.as_object()?;
    Some(ParticleAttractor {
        position: object.get("Position").and_then(vector3),
        radial_axis: object.get("RadialAxis").and_then(vector3),
        trail_position_multiplier: map_number(object, "TrailPositionMultiplier") as f32,
        radius: map_number(object, "Radius") as f32,
        radial_acceleration: map_number(object, "RadialAcceleration") as f32,
        radial_tangent_acceleration: map_number(object, "RadialTangentAcceleration") as f32,
        linear_acceleration: object.get("LinearAcceleration").and_then(vector3),
        radial_impulse: map_number(object, "RadialImpulse") as f32,
        radial_tangent_impulse: map_number(object, "RadialTangentImpulse") as f32,
        linear_impulse: object.get("LinearImpulse").and_then(vector3),
        damping_multiplier: object.get("DampingMultiplier").and_then(vector3),
    })
}

fn particle_collision(value: Option<&Value>) -> Option<ParticleCollision> {
    let object = value?.as_object()?;
    Some(ParticleCollision {
        block_type: match object.get("BlockType").and_then(Value::as_str) {
            Some("Air") => ParticleCollisionBlockType::Air,
            Some("Solid") => ParticleCollisionBlockType::Solid,
            Some("All") => ParticleCollisionBlockType::All,
            _ => ParticleCollisionBlockType::None,
        },
        action: match object.get("Action").and_then(Value::as_str) {
            Some("LastFrame") => ParticleCollisionAction::LastFrame,
            Some("Linger") => ParticleCollisionAction::Linger,
            _ => ParticleCollisionAction::Expire,
        },
        particle_rotation_influence: particle_rotation_influence(
            object.get("ParticleRotationInfluence"),
        ),
    })
}

fn particle_rotation_influence(value: Option<&Value>) -> ParticleRotationInfluence {
    match value.and_then(Value::as_str) {
        Some("Billboard") => ParticleRotationInfluence::Billboard,
        Some("BillboardY") => ParticleRotationInfluence::BillboardY,
        Some("BillboardVelocity") => ParticleRotationInfluence::BillboardVelocity,
        Some("Velocity") => ParticleRotationInfluence::Velocity,
        _ => ParticleRotationInfluence::None,
    }
}

fn initial_velocity(value: Option<&Value>) -> Option<InitialVelocity> {
    let object = value?.as_object()?;
    Some(InitialVelocity {
        yaw: ranged_f32(object.get("Yaw")),
        pitch: ranged_f32(object.get("Pitch")),
        speed: ranged_f32(object.get("Speed")),
    })
}

fn uv_motion(value: Option<&Value>) -> Option<UVMotion> {
    let object = value?.as_object()?;
    Some(UVMotion {
        texture: object
            .get("Texture")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        add_random_uv_offset: object
            .get("AddRandomUVOffset")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        speed_x: map_number(object, "SpeedX") as f32,
        speed_y: map_number(object, "SpeedY") as f32,
        scale: map_number(object, "Scale") as f32,
        strength: map_number(object, "Strength") as f32,
        strength_curve_type: match object.get("StrengthCurveType").and_then(Value::as_str) {
            Some("IncreaseLinear") => UVMotionCurveType::IncreaseLinear,
            Some("IncreaseQuartIn") => UVMotionCurveType::IncreaseQuartIn,
            Some("IncreaseQuartInOut") => UVMotionCurveType::IncreaseQuartInOut,
            Some("IncreaseQuartOut") => UVMotionCurveType::IncreaseQuartOut,
            Some("DecreaseLinear") => UVMotionCurveType::DecreaseLinear,
            Some("DecreaseQuartIn") => UVMotionCurveType::DecreaseQuartIn,
            Some("DecreaseQuartInOut") => UVMotionCurveType::DecreaseQuartInOut,
            Some("DecreaseQuartOut") => UVMotionCurveType::DecreaseQuartOut,
            _ => UVMotionCurveType::Constant,
        },
    })
}

fn intersection_highlight(value: Option<&Value>) -> Option<IntersectionHighlight> {
    let object = value?.as_object()?;
    Some(IntersectionHighlight {
        highlight_threshold: map_number(object, "HighlightThreshold") as f32,
        highlight_color: color(object.get("HighlightColor")),
    })
}

fn particle_spawner_group(value: &Value) -> Option<ParticleSpawnerGroup> {
    let object = value.as_object()?;
    Some(ParticleSpawnerGroup {
        spawner_id: object
            .get("SpawnerId")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        position_offset: object.get("PositionOffset").and_then(vector3),
        rotation_offset: direction(object.get("RotationOffset")),
        fixed_rotation: object
            .get("FixedRotation")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        start_delay: map_number(object, "StartDelay") as f32,
        spawn_rate: ranged_f32(object.get("SpawnRate")),
        wave_delay: ranged_f32(object.get("WaveDelay")),
        total_spawners: object
            .get("TotalSpawners")
            .and_then(Value::as_i64)
            .unwrap_or(1) as i32,
        max_concurrent: object
            .get("MaxConcurrent")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32,
        initial_velocity: initial_velocity(object.get("InitialVelocity")),
        emit_offset: range_vector3f(object.get("EmitOffset")),
        life_span: ranged_f32(object.get("LifeSpan")),
        attractors: object
            .get("Attractors")
            .and_then(Value::as_array)
            .map(|attractors| {
                attractors
                    .iter()
                    .filter_map(particle_attractor)
                    .collect::<Vec<_>>()
            })
            .filter(|attractors| !attractors.is_empty()),
    })
}

fn particle_system(key: &str, json: &Value) -> ParticleSystem {
    ParticleSystem {
        id: Some(key.to_string()),
        spawners: json
            .get("Spawners")
            .and_then(Value::as_array)
            .map(|spawners| {
                spawners
                    .iter()
                    .filter_map(particle_spawner_group)
                    .collect::<Vec<_>>()
            })
            .filter(|spawners| !spawners.is_empty()),
        life_span: number(json, "LifeSpan") as f32,
        cull_distance: number(json, "CullDistance") as f32,
        bounding_radius: number(json, "BoundingRadius") as f32,
        is_important: json
            .get("IsImportant")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}

fn particle_spawner(key: &str, json: &Value) -> ParticleSpawner {
    let rotation_influence = particle_rotation_influence(json.get("ParticleRotationInfluence"));
    let collision = particle_collision(json.get("ParticleCollision")).map(|mut collision| {
        // Java falls back to the spawner's rotation influence when the
        // collision block does not define one.
        if json
            .get("ParticleCollision")
            .and_then(Value::as_object)
            .and_then(|collision| collision.get("ParticleRotationInfluence"))
            .is_none()
        {
            collision.particle_rotation_influence = rotation_influence;
        }
        collision
    });
    ParticleSpawner {
        id: Some(key.to_string()),
        particle: particle(json.get("Particle")),
        shape: match json.get("Shape").and_then(Value::as_str) {
            Some("Cube") => EmitShape::Cube,
            _ => EmitShape::Sphere,
        },
        emit_offset: range_vector3f(json.get("EmitOffset")),
        camera_offset: number(json, "CameraOffset") as f32,
        use_emit_direction: json
            .get("UseEmitDirection")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        life_span: number(json, "LifeSpan") as f32,
        spawn_rate: ranged_f32(json.get("SpawnRate")),
        spawn_burst: json
            .get("SpawnBurst")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        wave_delay: ranged_f32(json.get("WaveDelay")),
        total_particles: ranged_i32(json.get("TotalParticles")),
        max_concurrent_particles: json
            .get("MaxConcurrentParticles")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32,
        initial_velocity: initial_velocity(json.get("InitialVelocity")),
        velocity_stretch_multiplier: number(json, "VelocityStretchMultiplier") as f32,
        particle_rotation_influence: rotation_influence,
        particle_rotate_with_spawner: json
            .get("ParticleRotateWithSpawner")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        is_low_res: json
            .get("IsLowRes")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        trail_spawner_position_multiplier: number(json, "TrailSpawnerPositionMultiplier") as f32,
        trail_spawner_rotation_multiplier: number(json, "TrailSpawnerRotationMultiplier") as f32,
        particle_collision: collision,
        render_mode: match json.get("RenderMode").and_then(Value::as_str) {
            Some("BlendAdd") => FXRenderMode::BlendAdd,
            Some("Erosion") => FXRenderMode::Erosion,
            Some("Distortion") => FXRenderMode::Distortion,
            _ => FXRenderMode::BlendLinear,
        },
        light_influence: number(json, "LightInfluence") as f32,
        linear_filtering: json
            .get("LinearFiltering")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        particle_life_span: ranged_f32(json.get("ParticleLifeSpan")),
        uv_motion: uv_motion(json.get("UVMotion")),
        attractors: json
            .get("Attractors")
            .and_then(Value::as_array)
            .map(|attractors| {
                attractors
                    .iter()
                    .filter_map(particle_attractor)
                    .collect::<Vec<_>>()
            })
            .filter(|attractors| !attractors.is_empty()),
        intersection_highlight: intersection_highlight(json.get("IntersectionHighlight")),
    }
}

fn number(json: &Value, name: &str) -> f64 {
    json.get(name).and_then(Value::as_f64).unwrap_or(0.0)
}

fn sound_index(registry: &AssetRegistry, json: &Value, name: &str) -> i32 {
    json.get(name)
        .and_then(Value::as_str)
        .and_then(|id| registry.sound_events.id_of(id))
        .unwrap_or(0)
}

fn reticle(value: &Value, default_duration: f32) -> ItemReticle {
    ItemReticle {
        hide_base: value
            .get("HideBase")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        parts: value.get("Parts").and_then(Value::as_array).map(|parts| {
            parts
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        }),
        duration: value
            .get("Duration")
            .and_then(Value::as_f64)
            .map(|duration| duration as f32)
            .unwrap_or(default_duration),
    }
}

fn reticle_client_event(name: &str) -> Option<ItemReticleClientEvent> {
    Some(match name {
        "OnHit" => ItemReticleClientEvent::OnHit,
        "Wielding" => ItemReticleClientEvent::Wielding,
        "OnMovementLeft" => ItemReticleClientEvent::OnMovementLeft,
        "OnMovementRight" => ItemReticleClientEvent::OnMovementRight,
        "OnMovementBack" => ItemReticleClientEvent::OnMovementBack,
        _ => return None,
    })
}

fn item_category(key: &str, value: &Value, top_level: bool) -> Result<ItemCategory> {
    let id = value
        .get("Id")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .or_else(|| top_level.then(|| key.to_string()))
        .unwrap_or_default();
    let info_display_mode = match value.get("InfoDisplayMode").and_then(Value::as_str) {
        None | Some("Tooltip") => ItemGridInfoDisplayMode::Tooltip,
        Some("Adjacent") => ItemGridInfoDisplayMode::Adjacent,
        Some("None") => ItemGridInfoDisplayMode::None,
        Some(other) => {
            return Err(invalid(
                "ItemCategory",
                key,
                format!("unknown ItemGridInfoDisplayMode `{other}`"),
            ))
        }
    };
    let mut children = Vec::new();
    if let Some(values) = value.get("Children").and_then(Value::as_array) {
        let mut ordered: Vec<(&Value, i32)> = values
            .iter()
            .map(|child| {
                (
                    child,
                    child.get("Order").and_then(Value::as_i64).unwrap_or(0) as i32,
                )
            })
            .collect();
        // Java `afterDecode` sorts children by `Order`.
        ordered.sort_by_key(|(_, order)| *order);
        for (child, _) in ordered {
            children.push(item_category(key, child, false)?);
        }
    }
    let sub_categories = value
        .get("SubCategories")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .map(|sub| SubCategoryDefinition {
                    id: sub
                        .get("Id")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                        .unwrap_or_default(),
                    name: sub
                        .get("Name")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                    description: sub
                        .get("Description")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                    order: sub.get("Order").and_then(Value::as_i64).unwrap_or(0) as i32,
                })
                .collect()
        });
    Ok(ItemCategory {
        id,
        name: value
            .get("Name")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        icon: value
            .get("Icon")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        order: value.get("Order").and_then(Value::as_i64).unwrap_or(0) as i32,
        info_display_mode,
        children: (!children.is_empty()).then_some(children),
        sub_categories,
    })
}

fn item_player_animations(key: &str, value: &Value) -> Result<ItemPlayerAnimations> {
    let mut animations = BTreeMap::new();
    if let Some(entries) = value.get("Animations").and_then(Value::as_object) {
        for (name, animation) in entries {
            animations.insert(name.clone(), item_animation(key, name, animation)?);
        }
    }
    Ok(ItemPlayerAnimations {
        id: Some(key.to_string()),
        animations,
        wiggle_weights: value
            .get("WiggleWeights")
            .and_then(Value::as_object)
            .map(wiggle_weights),
        camera: value
            .get("Camera")
            .and_then(Value::as_object)
            .map(camera_settings),
        pullback_config: value
            .get("PullbackConfig")
            .and_then(Value::as_object)
            .map(pullback_config),
        use_first_person_override: value
            .get("UseFirstPersonOverrides")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn item_animation(store_key: &str, name: &str, value: &Value) -> Result<ItemAnimation> {
    let Some(object) = value.as_object() else {
        return Err(invalid(
            "ItemPlayerAnimations",
            store_key,
            format!("animation `{name}` must be an object"),
        ));
    };
    let field = |name: &str| {
        object
            .get(name)
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
    };
    Ok(ItemAnimation {
        third_person: field("ThirdPerson"),
        third_person_moving: field("ThirdPersonMoving"),
        third_person_face: field("ThirdPersonFace"),
        first_person: field("FirstPerson"),
        first_person_override: field("FirstPersonOverride"),
        keep_previous_first_person_animation: object
            .get("KeepPreviousFirstPersonAnimation")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        speed: object.get("Speed").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        // Java `ItemAnimation.blendingDuration` defaults to 0.2.
        blending_duration: object
            .get("BlendingDuration")
            .and_then(Value::as_f64)
            .unwrap_or(0.2) as f32,
        looping: object
            .get("Looping")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        clips_geometry: object
            .get("ClipsGeometry")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn wiggle_weights(object: &serde_json::Map<String, Value>) -> WiggleWeights {
    let field =
        |name: &str| -> f32 { object.get(name).and_then(Value::as_f64).unwrap_or(0.0) as f32 };
    WiggleWeights {
        x: field("X"),
        x_deceleration: field("XDeceleration"),
        y: field("Y"),
        y_deceleration: field("YDeceleration"),
        z: field("Z"),
        z_deceleration: field("ZDeceleration"),
        roll: field("Roll"),
        roll_deceleration: field("RollDeceleration"),
        pitch: field("Pitch"),
        pitch_deceleration: field("PitchDeceleration"),
    }
}

fn camera_settings(object: &serde_json::Map<String, Value>) -> CameraSettings {
    CameraSettings {
        position_offset: object.get("PositionOffset").and_then(vector3),
        yaw: object
            .get("Yaw")
            .and_then(Value::as_object)
            .map(camera_axis),
        pitch: object
            .get("Pitch")
            .and_then(Value::as_object)
            .map(camera_axis),
    }
}

fn camera_axis(object: &serde_json::Map<String, Value>) -> CameraAxis {
    CameraAxis {
        angle_range: object
            .get("AngleRange")
            .and_then(Value::as_object)
            .map(|range| Rangef {
                min: range.get("Min").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                max: range.get("Max").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            }),
        target_nodes: object
            .get("TargetNodes")
            .and_then(Value::as_array)
            .map(|nodes| {
                nodes
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(camera_node)
                    .collect()
            }),
    }
}

fn camera_node(name: &str) -> Option<CameraNode> {
    Some(match name {
        "None" => CameraNode::None,
        "Head" => CameraNode::Head,
        "LShoulder" => CameraNode::LShoulder,
        "RShoulder" => CameraNode::RShoulder,
        "Belly" => CameraNode::Belly,
        _ => return None,
    })
}

fn pullback_config(object: &serde_json::Map<String, Value>) -> ItemPullbackConfiguration {
    ItemPullbackConfiguration {
        left_offset_override: object.get("LeftOffsetOverride").and_then(vector3),
        left_rotation_override: object.get("LeftRotationOverride").and_then(vector3),
        right_offset_override: object.get("RightOffsetOverride").and_then(vector3),
        right_rotation_override: object.get("RightRotationOverride").and_then(vector3),
    }
}

fn vector3(value: &Value) -> Option<Vector3f> {
    if let Some(values) = value.as_array() {
        return Some(Vector3f {
            x: values.first().and_then(Value::as_f64).unwrap_or(0.0) as f32,
            y: values.get(1).and_then(Value::as_f64).unwrap_or(0.0) as f32,
            z: values.get(2).and_then(Value::as_f64).unwrap_or(0.0) as f32,
        });
    }
    let object = value.as_object()?;
    Some(Vector3f {
        x: object.get("X").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        y: object.get("Y").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        z: object.get("Z").and_then(Value::as_f64).unwrap_or(0.0) as f32,
    })
}

fn glob_matches(pattern: &str, value: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let value: Vec<char> = value.chars().collect();
    let (mut p, mut v) = (0usize, 0usize);
    let (mut star, mut mark) = (None, 0usize);
    while v < value.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == value[v]) {
            p += 1;
            v += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            p += 1;
            mark = v;
        } else if let Some(star) = star {
            p = star + 1;
            mark += 1;
            v = mark;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

fn edge(value: &Value) -> Option<Edge> {
    let object = value.as_object()?;
    Some(Edge {
        color: object.get("Color").and_then(color_alpha),
        width: object.get("Width").and_then(Value::as_f64).unwrap_or(0.0) as f32,
    })
}

fn color_alpha(value: &Value) -> Option<ColorAlpha> {
    let text = value.as_str()?;
    // Weather assets use both `#RRGGBBAA` and Java's `rgba(#RRGGBB, 0.5)`.
    if let Some(inner) = text
        .strip_prefix("rgba(")
        .and_then(|text| text.strip_suffix(')'))
    {
        let (hex, alpha) = inner.split_once(',')?;
        let hex = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
        let red = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let green = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let blue = u8::from_str_radix(&hex[4..6], 16).ok()?;
        let alpha = (alpha.trim().parse::<f64>().ok()?.clamp(0.0, 1.0) * 255.0).round() as u8;
        return Some(ColorAlpha {
            alpha: alpha as i8,
            red: red as i8,
            green: green as i8,
            blue: blue as i8,
        });
    }
    let hex = text.strip_prefix('#').unwrap_or(text);
    let (alpha, rgb) = if hex.len() == 8 {
        (u8::from_str_radix(&hex[0..2], 16).ok()?, &hex[2..])
    } else {
        (255, hex)
    };
    let red = u8::from_str_radix(&rgb[0..2], 16).ok()?;
    let green = u8::from_str_radix(&rgb[2..4], 16).ok()?;
    let blue = u8::from_str_radix(&rgb[4..6], 16).ok()?;
    Some(ColorAlpha {
        alpha: alpha as i8,
        red: red as i8,
        green: green as i8,
        blue: blue as i8,
    })
}

fn color(value: Option<&Value>) -> Option<Color> {
    let text = value?.as_str()?;
    let hex = text.strip_prefix('#').unwrap_or(text);
    let digits: Vec<char> = hex.chars().collect();
    let (red, green, blue) = match digits.len() {
        3 => (
            format!("{}{}", digits[0], digits[0]),
            format!("{}{}", digits[1], digits[1]),
            format!("{}{}", digits[2], digits[2]),
        ),
        6 | 8 => (
            digits[digits.len() - 6..digits.len() - 4].iter().collect(),
            digits[digits.len() - 4..digits.len() - 2].iter().collect(),
            digits[digits.len() - 2..].iter().collect(),
        ),
        _ => return None,
    };
    Some(Color {
        red: u8::from_str_radix(&red, 16).ok()? as i8,
        green: u8::from_str_radix(&green, 16).ok()? as i8,
        blue: u8::from_str_radix(&blue, 16).ok()? as i8,
    })
}

fn color_light(value: Option<&Value>) -> Option<ColorLight> {
    let object = value?.as_object()?;
    let text = object.get("Color")?.as_str()?;
    let hex = text.strip_prefix('#').unwrap_or(text);
    let (red, green, blue) = if hex.len() == 3 {
        let mut digits = hex.chars();
        (
            digits.next()?.to_digit(16)? as u8,
            digits.next()?.to_digit(16)? as u8,
            digits.next()?.to_digit(16)? as u8,
        )
    } else if hex.len() == 6 {
        (
            u8::from_str_radix(&hex[0..2], 16).ok()? / 17,
            u8::from_str_radix(&hex[2..4], 16).ok()? / 17,
            u8::from_str_radix(&hex[4..6], 16).ok()? / 17,
        )
    } else {
        return None;
    };
    Some(ColorLight {
        radius: object.get("Radius").and_then(Value::as_i64).unwrap_or(0) as i8,
        red: red as i8,
        green: green as i8,
        blue: blue as i8,
    })
}

fn opacity(value: Option<&Value>) -> Result<Opacity> {
    Ok(match value.and_then(Value::as_str) {
        None | Some("Solid") => Opacity::Solid,
        Some("Semitransparent") => Opacity::Semitransparent,
        Some("Cutout") => Opacity::Cutout,
        Some("Transparent") => Opacity::Transparent,
        Some(other) => return Err(invalid("Fluid", other, "unknown Opacity")),
    })
}

fn fluid_draw_type(value: Option<&Value>) -> Result<FluidDrawType> {
    Ok(match value.and_then(Value::as_str) {
        None | Some("Liquid") => FluidDrawType::Liquid,
        Some("None") => FluidDrawType::None,
        Some(other) => return Err(invalid("Fluid", other, "unknown DrawType")),
    })
}

fn shader_effects(value: Option<&Value>) -> Result<Vec<ShaderType>> {
    let Some(values) = value.and_then(Value::as_array) else {
        return Ok(vec![ShaderType::None]);
    };
    let mut shader = Vec::with_capacity(values.len());
    for value in values {
        let name = value
            .as_str()
            .ok_or_else(|| invalid("Fluid", "Effect", "shader names must be strings"))?;
        shader.push(match name {
            "None" => ShaderType::None,
            "Wind" => ShaderType::Wind,
            "WindAttached" => ShaderType::WindAttached,
            "WindRandom" => ShaderType::WindRandom,
            "WindFractal" => ShaderType::WindFractal,
            "Ice" => ShaderType::Ice,
            "Water" => ShaderType::Water,
            "Lava" => ShaderType::Lava,
            "Slime" => ShaderType::Slime,
            "Ripple" => ShaderType::Ripple,
            other => return Err(invalid("Fluid", other, "unknown shader effect")),
        });
    }
    if shader.is_empty() {
        shader.push(ShaderType::None);
    }
    Ok(shader)
}

fn block_textures(value: Option<&Value>, fallback: &str) -> Result<Vec<BlockTextures>> {
    let entries: Vec<&Value> = match value {
        Some(Value::Array(values)) => values.iter().collect(),
        Some(Value::Object(_)) => vec![value.unwrap()],
        _ => {
            return Ok(vec![BlockTextures {
                top: Some(fallback.to_string()),
                bottom: Some(fallback.to_string()),
                front: Some(fallback.to_string()),
                back: Some(fallback.to_string()),
                left: Some(fallback.to_string()),
                right: Some(fallback.to_string()),
                weight: 1.0,
            }])
        }
    };
    let weights: Vec<f64> = entries
        .iter()
        .map(|entry| entry.get("Weight").and_then(Value::as_f64).unwrap_or(1.0))
        .collect();
    let total: f64 = weights.iter().sum();
    let mut textures = Vec::with_capacity(entries.len());
    for (entry, weight) in entries.iter().zip(weights) {
        let all = entry.get("All").and_then(Value::as_str);
        let sides = entry.get("Sides").and_then(Value::as_str);
        let up_down = entry.get("UpDown").and_then(Value::as_str);
        let field = |name: &str, fallback: Option<&str>| {
            entry
                .get(name)
                .and_then(Value::as_str)
                .or(fallback)
                .map(ToOwned::to_owned)
        };
        let horizontal = sides.or(all);
        let north = field("North", horizontal);
        let south = field("South", horizontal);
        let west = field("West", horizontal);
        let east = field("East", horizontal);
        textures.push(BlockTextures {
            top: field("Up", up_down.or(all)),
            bottom: field("Down", up_down.or(all)),
            front: south,
            back: north,
            left: west,
            right: east,
            weight: if total > 0.0 {
                (weight / total) as f32
            } else {
                weight as f32
            },
        });
    }
    Ok(textures)
}

fn model_attachment(value: &Value) -> Option<ModelAttachment> {
    Some(ModelAttachment {
        model: text(value, "Model"),
        texture: text(value, "Texture"),
        gradient_set: text(value, "GradientSet"),
        gradient_id: text(value, "GradientId"),
    })
}

fn model_particles(value: Option<&Value>) -> Result<Vec<ModelParticle>> {
    let Some(values) = value.and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut particles = Vec::with_capacity(values.len());
    for value in values {
        let target = value
            .get("TargetEntityPart")
            .and_then(Value::as_str)
            .unwrap_or("Self");
        let target_entity_part = match target {
            "Self" => EntityPart::Self_,
            "Entity" => EntityPart::Entity,
            "PrimaryItem" => EntityPart::PrimaryItem,
            "SecondaryItem" => EntityPart::SecondaryItem,
            other => return Err(invalid("Fluid", other, "unknown TargetEntityPart")),
        };
        let offset = value.get("PositionOffset").and_then(Value::as_object);
        let position_offset = offset.map(|offset| Vector3f {
            x: offset.get("X").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            y: offset.get("Y").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            z: offset.get("Z").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        });
        let rotation = value.get("RotationOffset").and_then(Value::as_object);
        let rotation_offset = rotation.map(|rotation| Direction {
            yaw: rotation.get("Yaw").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            pitch: rotation.get("Pitch").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            roll: rotation.get("Roll").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        });
        particles.push(ModelParticle {
            system_id: value
                .get("SystemId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
            scale: value.get("Scale").and_then(Value::as_f64).unwrap_or(1.0) as f32,
            color: color(value.get("Color")),
            target_entity_part,
            target_node_name: value
                .get("TargetNodeName")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
            position_offset,
            rotation_offset,
            detached_from_model: value
                .get("DetachedFromModel")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            clear_particles_on_remove: value
                .get("ClearParticlesOnRemove")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        });
    }
    Ok(particles)
}

/// Java `AssetMapWithIndexes.NOT_FOUND`.
const NOT_FOUND: i32 = ASSET_NOT_FOUND;

/// Java `Fluid.processConfig` FluidFX index.
fn resolve_fluid_fx(registry: &AssetRegistry, json: &Value) -> i32 {
    let id = json
        .get("FluidFXId")
        .and_then(Value::as_str)
        .unwrap_or("Empty");
    if id.eq_ignore_ascii_case("Empty") {
        0
    } else {
        registry.fluid_fx.id_of(id).unwrap_or(NOT_FOUND)
    }
}

/// Java `Fluid.processConfig` BlockSoundSet index.
fn resolve_block_sound_set(registry: &AssetRegistry, json: &Value) -> i32 {
    let id = json
        .get("BlockSoundSetId")
        .and_then(Value::as_str)
        .unwrap_or("EMPTY");
    if id.eq_ignore_ascii_case("EMPTY") {
        0
    } else {
        registry.block_sound_sets.id_of(id).unwrap_or(NOT_FOUND)
    }
}

/// Java `Environment.toPacket` fluid-particle map.
fn environment_fluid_particles(
    registry: &AssetRegistry,
    json: &Value,
) -> Result<Option<BTreeMap<i32, FluidParticle>>> {
    let Some(particles) = json.get("FluidParticles").and_then(Value::as_object) else {
        return Ok(None);
    };
    if particles.is_empty() {
        return Ok(None);
    }
    let mut out = BTreeMap::new();
    for (key, value) in particles {
        if let Some(index) = registry.fluid_fx.id_of(key) {
            out.insert(index, child::fluid_particle(value)?);
        }
    }
    Ok(Some(out))
}

fn stat_effects(value: Option<&Value>) -> Option<EntityStatEffects> {
    let value = value?;
    Some(EntityStatEffects {
        trigger_at_zero: value
            .get("TriggerAtZero")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        sound_event_index: 0,
        particles: None,
    })
}

fn next_id<T>(collection: &AssetCollection<T>, store: &'static str) -> Result<i32> {
    let mut max = -1;
    for record in collection.iter() {
        let id = record.id.ok_or_else(|| AssetPacketError::MissingId {
            store,
            key: record.key.clone(),
        })?;
        max = max.max(id);
    }
    Ok(max + 1)
}

fn invalid(store: &'static str, key: &str, message: impl Into<String>) -> AssetPacketError {
    AssetPacketError::InvalidAsset {
        store,
        key: key.to_string(),
        message: message.into(),
    }
}
