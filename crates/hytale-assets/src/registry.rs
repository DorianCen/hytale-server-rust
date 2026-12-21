//! P0 asset stores and the deterministic registry snapshot.
//!
//! Ported behavior from `CoreServer/.../asset/**` and
//! `AssetStore/src/main/java/com/hypixel/hytale/assetstore/**`.
//!
//! The loader reads the raw JSON documents from an [`AssetPack`], resolves
//! `Parent` chains with the Java `AssetBuilderCodec` rule (a child field
//! replaces the inherited field, absent fields are inherited), and assigns
//! numeric ids once. The resulting [`AssetRegistry`] is the server's snapshot:
//! world generation, network encoders and storage all consume the same ids.
//!
//! ## Id assignment
//!
//! Java hands out ids in asset-load order. For stores whose assets live in
//! ordinary files the order is reproducible: the pack's files are walked in
//! reverse zip order, non-parented assets are committed first, and parented
//! assets are resolved in waves. The waiting-asset wave follows the iteration
//! order of Java's `ConcurrentHashMap` (spread hash slot, then the node order
//! the table holds after its resize-time partial reversals). The Rust port
//! models that order, so `BlockBoundingBoxes`, `Fluid`, `Environment`,
//! `BlockSoundSet`, `FluidFX`, `SoundEvent` and `PhysicalMaterial` ids match the
//! committed Java golden.
//!
//! `BlockType` assets are mostly *contained* in `Server/Item/Items` documents.
//! Java's contained-asset loader groups them through `HashMap`s, so the
//! contained-block order is Java-implementation detail rather than a stable
//! content order. Those ids are Rust-owned: the same keys, fields and semantic
//! values as Java, but the numeric order after the four preloaded blocks and
//! the standalone `Server/Item/Block/Blocks` assets is the port's own order.
//! The registry is never re-derived from a golden dump at runtime.

use std::collections::{BTreeMap, HashMap, HashSet};

use hytale_protocol::generated::common::{
    Animation, AnimationSet, BlockMaterial, BlockNeighbor, CameraSettings, DetailBox, DrawType,
    Hitbox, InteractionType, Model, ModelAttachment, Opacity, Rangef,
};
use hytale_protocol::generated::wire::Vector3f;
use serde_json::{json, Value};

use crate::gameplay::GameplayConfigAsset;
use crate::movement::MovementConfigAsset;
use crate::pack::{AssetError, AssetPack, ParentProvider};
use crate::parent::{merge_shallow, MergeHook, ParentResolver};

/// How a store maps keys to numeric ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapKind {
    /// `DefaultAssetMap`: key → asset only, no numeric ids.
    Default,
    /// `IndexedAssetMap`: key → id, no id-indexed array.
    Indexed,
    /// `IndexedLookupTableAssetMap`: key → id plus an id-indexed array.
    IndexedLookupTable,
    /// `BlockTypeAssetMap`: like the lookup table, with sub-key tracking.
    BlockType,
}

/// One P0 store registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoreSpec {
    /// Store name (the Java asset class simple name).
    pub name: &'static str,
    /// Pack-relative directory (`Server/...`).
    pub path: &'static str,
    /// Id mapping kind.
    pub map: MapKind,
}

/// P0 store specs, in the inventory order.
pub const P0_STORES: &[StoreSpec] = &[
    StoreSpec {
        name: "BlockBoundingBoxes",
        path: "Server/Item/Block/Hitboxes",
        map: MapKind::IndexedLookupTable,
    },
    StoreSpec {
        name: "BlockType",
        path: "Server/Item/Block/Blocks",
        map: MapKind::BlockType,
    },
    StoreSpec {
        name: "BlockTypeListAsset",
        path: "Server/BlockTypeList",
        map: MapKind::Default,
    },
    StoreSpec {
        name: "Environment",
        path: "Server/Environments",
        map: MapKind::IndexedLookupTable,
    },
    StoreSpec {
        name: "Fluid",
        path: "Server/Item/Block/Fluids",
        map: MapKind::IndexedLookupTable,
    },
    StoreSpec {
        name: "Item",
        path: "Server/Item/Items",
        map: MapKind::Default,
    },
    StoreSpec {
        name: "PhysicalMaterial",
        path: "Server/Item/Block/PhysicalMaterials",
        map: MapKind::IndexedLookupTable,
    },
    StoreSpec {
        name: "PrefabListAsset",
        path: "Server/PrefabList",
        map: MapKind::Default,
    },
];

const BLOCK_BOUNDING_BOXES: StoreSpec = P0_STORES[0];
const BLOCK_TYPE: StoreSpec = P0_STORES[1];
const BLOCK_TYPE_LIST: StoreSpec = P0_STORES[2];
const ENVIRONMENT: StoreSpec = P0_STORES[3];
const FLUID: StoreSpec = P0_STORES[4];
const ITEM: StoreSpec = P0_STORES[5];
const PHYSICAL_MATERIAL: StoreSpec = P0_STORES[6];
const PREFAB_LIST: StoreSpec = P0_STORES[7];

/// `EntityStatType` store (`Server/Entity/Stats`). Used to resolve item
/// `Utility.EntityStatsToClear`/`DisplayEntityStatsHUD` names to ids and by the
/// gameplay stat map. Java preloads `Unknown` at id 0.
pub const ENTITY_STAT_TYPE: StoreSpec = StoreSpec {
    name: "EntityStatType",
    path: "Server/Entity/Stats",
    map: MapKind::IndexedLookupTable,
};

/// `EntityEffect` store (`Server/Entity/Effects`). Effect assets are referenced
/// by item interactions and applied by the gameplay effect controller.
pub const ENTITY_EFFECT: StoreSpec = StoreSpec {
    name: "EntityEffect",
    path: "Server/Entity/Effects",
    map: MapKind::IndexedLookupTable,
};

/// `DamageCause` store (`Server/Entity/Damage`, no packet generator).
pub const DAMAGE_CAUSE: StoreSpec = StoreSpec {
    name: "DamageCause",
    path: "Server/Entity/Damage",
    map: MapKind::IndexedLookupTable,
};

/// Legacy `Projectile` store (`Server/Projectiles`, `DefaultAssetMap`).
pub const PROJECTILE_STORE: StoreSpec = StoreSpec {
    name: "Projectile",
    path: "Server/Projectiles",
    map: MapKind::Default,
};

/// New-style `ProjectileConfig` store (`Server/ProjectileConfigs`,
/// `DefaultAssetMap`).
pub const PROJECTILE_CONFIG_STORE: StoreSpec = StoreSpec {
    name: "ProjectileConfig",
    path: "Server/ProjectileConfigs",
    map: MapKind::Default,
};

/// `Weather` store (`Server/Weathers`). Java preloads `Unknown` at id 0.
pub const WEATHER: StoreSpec = StoreSpec {
    name: "Weather",
    path: "Server/Weathers",
    map: MapKind::IndexedLookupTable,
};

/// Internal `MovementConfig` store (no asset packet; selected by
/// `GameplayConfig.Player.MovementConfig` and sent through
/// `UpdateMovementSettings`).
pub const MOVEMENT_CONFIG: StoreSpec = StoreSpec {
    name: "MovementConfig",
    path: "Server/Entity/MovementConfig",
    map: MapKind::IndexedLookupTable,
};

/// The `TagPattern` store (Java `TagPatterns`, `IndexedLookupTableAssetMap`).
///
/// This store is not part of P0 because item/block decoding does not depend on
/// it. [`AssetRegistry::load_phase2`] loads it together with the P0 snapshot.
pub const TAG_PATTERN_STORE: StoreSpec = StoreSpec {
    name: "TagPattern",
    path: "Server/TagPatterns",
    map: MapKind::IndexedLookupTable,
};

/// The internal `GameplayConfig` store (`DefaultAssetMap`, no packet generator).
///
/// Loaded with every registry so the world can build `WorldGameplayConfig` and
/// resolve its day/night settings. The store has no numeric ids.
pub const GAMEPLAY_CONFIG_STORE: StoreSpec = StoreSpec {
    name: "GameplayConfig",
    path: "Server/GameplayConfigs",
    map: MapKind::Default,
};

/// Stores whose documents contain `TagPattern.CHILD_ASSET_CODEC` fields.
const AMBIENCE_FX_PATH: &str = "Server/Audio/AmbienceFX";
const MUSIC_TRANSITION_PATH: &str = "Server/Audio/MusicTransitions";

/// Item-side child stores loaded by [`AssetRegistry::load_phase2`].
pub const ITEM_CHILD_STORES: &[StoreSpec] = &[
    StoreSpec {
        name: "ItemSoundSet",
        path: "Server/Audio/ItemSounds",
        map: MapKind::IndexedLookupTable,
    },
    StoreSpec {
        name: "ItemQuality",
        path: "Server/Item/Qualities",
        map: MapKind::IndexedLookupTable,
    },
    StoreSpec {
        name: "ItemReticleConfig",
        path: "Server/Item/Reticles",
        map: MapKind::IndexedLookupTable,
    },
    StoreSpec {
        name: "ItemCategory",
        path: "Server/Item/Category/CreativeLibrary",
        map: MapKind::Default,
    },
    StoreSpec {
        name: "ItemPlayerAnimations",
        path: "Server/Item/Animations",
        map: MapKind::Default,
    },
];

const ITEM_SOUND_SET: StoreSpec = ITEM_CHILD_STORES[0];
const ITEM_QUALITY: StoreSpec = ITEM_CHILD_STORES[1];
const ITEM_RETICLE: StoreSpec = ITEM_CHILD_STORES[2];
const ITEM_CATEGORY: StoreSpec = ITEM_CHILD_STORES[3];
const ITEM_PLAYER_ANIMATIONS: StoreSpec = ITEM_CHILD_STORES[4];

/// Stores the P0 packets resolve child indexes through.
///
/// `AudioCategory` and `AudioState` are not streamed by this task; they are
/// loaded because `SoundEvent` resolves its `AudioCategory`, `StateBindings`
/// and `DuckingRules` against them.
pub const CHILD_STORES: &[StoreSpec] = &[
    StoreSpec {
        name: "BlockBreakingDecal",
        path: "Server/Item/Block/BreakingDecals",
        map: MapKind::Default,
    },
    StoreSpec {
        name: "BlockParticleSet",
        path: "Server/Item/Block/Particles",
        map: MapKind::Default,
    },
    StoreSpec {
        name: "BlockSoundSet",
        path: "Server/Item/Block/Sounds",
        map: MapKind::IndexedLookupTable,
    },
    StoreSpec {
        name: "FluidFX",
        path: "Server/Item/Block/FluidFX",
        map: MapKind::IndexedLookupTable,
    },
    StoreSpec {
        name: "SoundEvent",
        path: "Server/Audio/SoundEvents",
        map: MapKind::IndexedLookupTable,
    },
    StoreSpec {
        name: "AudioCategory",
        path: "Server/Audio/AudioCategories",
        map: MapKind::IndexedLookupTable,
    },
    StoreSpec {
        name: "AudioState",
        path: "Server/Audio/AudioStates",
        map: MapKind::IndexedLookupTable,
    },
];

const BLOCK_BREAKING_DECAL: StoreSpec = CHILD_STORES[0];
const BLOCK_PARTICLE_SET: StoreSpec = CHILD_STORES[1];
const BLOCK_SOUND_SET: StoreSpec = CHILD_STORES[2];
const FLUID_FX: StoreSpec = CHILD_STORES[3];
const SOUND_EVENT: StoreSpec = CHILD_STORES[4];
const AUDIO_CATEGORY: StoreSpec = CHILD_STORES[5];
const AUDIO_STATE: StoreSpec = CHILD_STORES[6];

/// `MusicContainer` playlists/tracks (`Server/Audio/MusicContainers`).
const MUSIC_CONTAINER: StoreSpec = StoreSpec {
    name: "MusicContainer",
    path: "Server/Audio/MusicContainers",
    map: MapKind::IndexedLookupTable,
};

const REVERB_EFFECT: StoreSpec = StoreSpec {
    name: "ReverbEffect",
    path: "Server/Audio/Reverb",
    map: MapKind::IndexedLookupTable,
};

const EQUALIZER_EFFECT: StoreSpec = StoreSpec {
    name: "EqualizerEffect",
    path: "Server/Audio/EQ",
    map: MapKind::IndexedLookupTable,
};

const SOUND_SET: StoreSpec = StoreSpec {
    name: "SoundSet",
    path: "Server/Audio/SoundSets",
    map: MapKind::IndexedLookupTable,
};

const RESOURCE_TYPE: StoreSpec = StoreSpec {
    name: "ResourceType",
    path: "Server/Item/ResourceTypes",
    map: MapKind::Default,
};

const FIELDCRAFT_CATEGORY: StoreSpec = StoreSpec {
    name: "FieldcraftCategory",
    path: "Server/Item/Category/Fieldcraft",
    map: MapKind::Default,
};

const BEAM_CONFIG: StoreSpec = StoreSpec {
    name: "Beam",
    path: "Server/Entity/Beams",
    map: MapKind::IndexedLookupTable,
};

const HITBOX_COLLISION: StoreSpec = StoreSpec {
    name: "HitboxCollisionConfig",
    path: "Server/Entity/HitboxCollision",
    map: MapKind::IndexedLookupTable,
};

const REPULSION_CONFIG: StoreSpec = StoreSpec {
    name: "RepulsionConfig",
    path: "Server/Entity/Repulsion",
    map: MapKind::IndexedLookupTable,
};

const ABILITY_KEYWORD: StoreSpec = StoreSpec {
    name: "AbilityKeyword",
    path: "Server/Abilities/Keywords",
    map: MapKind::IndexedLookupTable,
};

const TRAIL: StoreSpec = StoreSpec {
    name: "Trail",
    path: "Server/Entity/Trails",
    map: MapKind::IndexedLookupTable,
};

const MODEL_VFX: StoreSpec = StoreSpec {
    name: "ModelVFX",
    path: "Server/Entity/ModelVFX",
    map: MapKind::IndexedLookupTable,
};

const ENTITY_UI_COMPONENT: StoreSpec = StoreSpec {
    name: "EntityUIComponent",
    path: "Server/Entity/UI",
    map: MapKind::IndexedLookupTable,
};

const BLOCK_SET: StoreSpec = StoreSpec {
    name: "BlockSet",
    path: "Server/Item/Block/Sets",
    map: MapKind::IndexedLookupTable,
};

const BLOCK_GROUP: StoreSpec = StoreSpec {
    name: "BlockGroup",
    path: "Server/Item/Groups",
    map: MapKind::Default,
};

const PARTICLE_SYSTEM: StoreSpec = StoreSpec {
    name: "ParticleSystem",
    path: "Server/Particles",
    map: MapKind::IndexedLookupTable,
};

const PARTICLE_SPAWNER: StoreSpec = StoreSpec {
    name: "ParticleSpawner",
    path: "Server/Particles",
    map: MapKind::Default,
};

const MUSIC_TRANSITION: StoreSpec = StoreSpec {
    name: "MusicTransition",
    path: "Server/Audio/MusicTransitions",
    map: MapKind::IndexedLookupTable,
};

const CONNECTED_BLOCK_RULE_SET: StoreSpec = StoreSpec {
    name: "ConnectedBlockRuleSet",
    path: "Server/Item/ConnectedBlockRuleSets",
    map: MapKind::Default,
};

const CUSTOM_CONNECTED_BLOCK_TEMPLATE: StoreSpec = StoreSpec {
    name: "CustomConnectedBlockTemplate",
    path: "Server/Item/CustomConnectedBlockTemplates",
    map: MapKind::Default,
};

const AMBIENCE_FX: StoreSpec = StoreSpec {
    name: "AmbienceFX",
    path: "Server/Audio/AmbienceFX",
    map: MapKind::IndexedLookupTable,
};

const STINGER: StoreSpec = StoreSpec {
    name: "Stinger",
    path: "Server/Audio/Stingers",
    map: MapKind::IndexedLookupTable,
};

const RECIPE: StoreSpec = StoreSpec {
    name: "Recipes",
    path: "Server/Item/Recipes",
    map: MapKind::Default,
};

const INTERACTION: StoreSpec = StoreSpec {
    name: "Interaction",
    path: "Server/Item/Interactions",
    map: MapKind::IndexedLookupTable,
};

const UNARMED_INTERACTION_PATH: &str = "Server/Item/Unarmed/Interactions";

const ROOT_INTERACTION: StoreSpec = StoreSpec {
    name: "RootInteraction",
    path: "Server/Item/RootInteractions",
    map: MapKind::IndexedLookupTable,
};

/// `InputActionDefinition` store (`Server/InputActions`).
///
/// Java registers the store after `BlockBoundingBoxes` and loads it after
/// `RootInteraction`. Vanilla has no documents; mod packs can add rebindable
/// client input actions.
pub const INPUT_ACTION_DEFINITION: StoreSpec = StoreSpec {
    name: "InputActionDefinition",
    path: "Server/InputActions",
    map: MapKind::IndexedLookupTable,
};

/// One loaded asset with its assigned id and provenance.
#[derive(Debug, Clone)]
pub struct AssetRecord<T> {
    /// Asset key (case-insensitive lookup uses the ASCII lowercase form).
    pub key: String,
    /// Numeric id for indexed stores.
    pub id: Option<i32>,
    /// Raw `Parent` key from the source document, before resolution.
    pub parent: Option<String>,
    /// Pack-relative source path, or `<preloaded>`.
    pub source: String,
    /// True for a code-defined asset that has no pack file.
    pub preloaded: bool,
    /// Decoded asset.
    pub value: T,
}

/// An ordered asset table with key and id indexes.
#[derive(Debug, Clone)]
pub struct AssetCollection<T> {
    records: Vec<AssetRecord<T>>,
    by_key: HashMap<String, usize>,
    by_id: Vec<Option<usize>>,
}

impl<T> AssetCollection<T> {
    /// An empty collection, used by `load_p0` for stores a loader does not
    /// populate.
    fn empty() -> Self {
        Self {
            records: Vec::new(),
            by_key: HashMap::new(),
            by_id: Vec::new(),
        }
    }

    fn new(store: &str, records: Vec<AssetRecord<T>>) -> Result<Self, AssetError> {
        let mut by_key = HashMap::with_capacity(records.len());
        for (index, record) in records.iter().enumerate() {
            let key = record.key.to_ascii_lowercase();
            if by_key.insert(key, index).is_some() {
                return Err(AssetError::DuplicateAsset {
                    store: store.to_string(),
                    key: record.key.clone(),
                });
            }
        }

        let mut by_id: Vec<Option<usize>> = Vec::new();
        for (index, record) in records.iter().enumerate() {
            let Some(id) = record.id else { continue };
            if id < 0 {
                return Err(AssetError::InvalidAsset {
                    store: store.to_string(),
                    key: record.key.clone(),
                    message: format!("negative asset id {id}"),
                });
            }
            let id = id as usize;
            if by_id.len() <= id {
                by_id.resize(id + 1, None);
            }
            if by_id[id].is_some() {
                return Err(AssetError::DuplicateAssetId {
                    store: store.to_string(),
                    id: id as i32,
                });
            }
            by_id[id] = Some(index);
        }

        Ok(Self {
            records,
            by_key,
            by_id,
        })
    }

    /// All records in load order.
    pub fn iter(&self) -> impl Iterator<Item = &AssetRecord<T>> {
        self.records.iter()
    }

    /// Look up an asset by key, case-insensitively.
    pub fn get(&self, key: &str) -> Option<&AssetRecord<T>> {
        self.by_key
            .get(&key.to_ascii_lowercase())
            .map(|index| &self.records[*index])
    }

    /// Look up an indexed asset by numeric id.
    pub fn get_by_id(&self, id: i32) -> Option<&AssetRecord<T>> {
        if id < 0 {
            return None;
        }
        self.by_id
            .get(id as usize)
            .and_then(|index| *index)
            .map(|index| &self.records[index])
    }

    /// Resolve a key to its id.
    pub fn id_of(&self, key: &str) -> Option<i32> {
        self.get(key).and_then(|record| record.id)
    }

    /// Number of assets (including preloaded ones).
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Whether the store is empty.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

/// Java `BlockType.getDrawType()`, `getOpacity()`, `getMaterial()` and the two
/// support probes the world generator observes.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockTypeAsset {
    /// Draw type.
    pub draw_type: DrawType,
    /// Opacity.
    pub opacity: Opacity,
    /// Material.
    pub material: BlockMaterial,
    /// Support requirements, or `None` for the Java `null` map.
    pub support: Option<BlockTypeSupport>,
    /// Item key whose document contained this block (`BlockType.getItem()`),
    /// or `None` for a standalone/preloaded block.
    pub container_item: Option<String>,
    /// Merged asset document (parents resolved).
    pub json: Value,
}

impl BlockTypeAsset {
    /// Java `getSupport(RotationTuple.NONE_INDEX)` reduced to the two faces the
    /// world generator probes.
    pub fn base_support(&self) -> Option<BlockSupport> {
        self.support.as_ref().map(|support| support.at(0))
    }

    /// Java `getSupport(rotationIndex)` reduced to `DOWN` / `UP` membership.
    pub fn support_at(&self, rotation_index: u8) -> Option<BlockSupport> {
        self.support
            .as_ref()
            .map(|support| support.at(rotation_index))
    }
}

/// Java `Fluid.maxFluidLevel`.
#[derive(Debug, Clone, PartialEq)]
pub struct FluidAsset {
    /// Maximum fluid level (`0..=15`).
    pub max_fluid_level: i8,
    /// Merged asset document.
    pub json: Value,
}

/// One decoded `TagPattern` op node.
///
/// Mirrors Java's `EqualsTagOp`, `AndPatternOp`, `OrPatternOp` and
/// `NotPatternOp`. `tagIndex` is resolved lazily from the shared
/// [`crate::TagRegistry`] so patterns and ServerTags always agree.
#[derive(Debug, Clone, PartialEq)]
pub enum TagPatternNode {
    /// Java `EqualsTagOp` (`Op: "Equals"`, `Tag: "<name>"`).
    Equals {
        /// Raw tag key (`Tag`), including composites such as `Void=Tier2`.
        tag: String,
    },
    /// Java `AndPatternOp` (`Op: "And"`, `Patterns: [...]`).
    And {
        /// Operands in source order.
        operands: Vec<TagPatternNode>,
    },
    /// Java `OrPatternOp` (`Op: "Or"`, `Patterns: [...]`).
    Or {
        /// Operands in source order.
        operands: Vec<TagPatternNode>,
    },
    /// Java `NotPatternOp` (`Op: "Not"`, `Pattern: {...}`).
    Not {
        /// Nested pattern.
        pattern: Box<TagPatternNode>,
    },
}

/// A loaded `TagPattern` asset.
#[derive(Debug, Clone, PartialEq)]
pub struct TagPatternAsset {
    /// Decoded op tree.
    pub pattern: TagPatternNode,
    /// Raw source document.
    pub json: Value,
}

/// The two support probes `CaveNodeShapeUtils` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockSupport {
    /// `getSupport(index).containsKey(BlockFace.DOWN)`.
    pub down: bool,
    /// `getSupport(index).containsKey(BlockFace.UP)`.
    pub up: bool,
}

/// Java `Rotation` ordinal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Rotation {
    None = 0,
    Ninety = 1,
    OneEighty = 2,
    TwoSeventy = 3,
}

impl Rotation {
    fn from_ordinal(ordinal: u8) -> Self {
        match ordinal & 3 {
            0 => Self::None,
            1 => Self::Ninety,
            2 => Self::OneEighty,
            _ => Self::TwoSeventy,
        }
    }
}

/// A `BlockFace` / `BlockNeighbor` direction vector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Face(i8, i8, i8);

const FACE_UP: Face = Face(0, 1, 0);
const FACE_DOWN: Face = Face(0, -1, 0);
const FACE_NORTH: Face = Face(0, 0, -1);
const FACE_SOUTH: Face = Face(0, 0, 1);
const FACE_EAST: Face = Face(1, 0, 0);
const FACE_WEST: Face = Face(-1, 0, 0);

const ALL_FACES: [Face; 26] = [
    FACE_UP,
    FACE_DOWN,
    FACE_NORTH,
    FACE_EAST,
    FACE_SOUTH,
    FACE_WEST,
    Face(0, 1, -1),
    Face(0, 1, 1),
    Face(1, 1, 0),
    Face(-1, 1, 0),
    Face(0, -1, -1),
    Face(0, -1, 1),
    Face(1, -1, 0),
    Face(-1, -1, 0),
    Face(1, 0, -1),
    Face(1, 0, 1),
    Face(-1, 0, 1),
    Face(-1, 0, -1),
    Face(1, 1, -1),
    Face(1, 1, 1),
    Face(-1, 1, 1),
    Face(-1, 1, -1),
    Face(1, -1, -1),
    Face(1, -1, 1),
    Face(-1, -1, 1),
    Face(-1, -1, -1),
];

const BLOCK_SIDES: [Face; 6] = [
    FACE_UP, FACE_DOWN, FACE_NORTH, FACE_EAST, FACE_SOUTH, FACE_WEST,
];
const CARDINAL_DIRECTIONS: [Face; 4] = [FACE_NORTH, FACE_EAST, FACE_SOUTH, FACE_WEST];
const HORIZONTAL: [Face; 8] = [
    FACE_NORTH,
    Face(1, 0, -1),
    FACE_EAST,
    Face(1, 0, 1),
    FACE_SOUTH,
    Face(-1, 0, 1),
    FACE_WEST,
    Face(-1, 0, -1),
];
const UP_CARDINAL_DIRECTIONS: [Face; 4] =
    [Face(0, 1, -1), Face(1, 1, 0), Face(0, 1, 1), Face(-1, 1, 0)];
const DOWN_CARDINAL_DIRECTIONS: [Face; 4] = [
    Face(0, -1, -1),
    Face(1, -1, 0),
    Face(0, -1, 1),
    Face(-1, -1, 0),
];

impl Face {
    fn normalize(name: &str) -> String {
        name.chars()
            .filter(|character| character.is_ascii_alphanumeric())
            .map(|character| character.to_ascii_lowercase())
            .collect()
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        let name = Self::normalize(name);
        Some(match name.as_str() {
            "up" => FACE_UP,
            "down" => FACE_DOWN,
            "north" => FACE_NORTH,
            "east" => FACE_EAST,
            "south" => FACE_SOUTH,
            "west" => FACE_WEST,
            "upnorth" => Face(0, 1, -1),
            "upsouth" => Face(0, 1, 1),
            "upeast" => Face(1, 1, 0),
            "upwest" => Face(-1, 1, 0),
            "downnorth" => Face(0, -1, -1),
            "downsouth" => Face(0, -1, 1),
            "downeast" => Face(1, -1, 0),
            "downwest" => Face(-1, -1, 0),
            "northeast" => Face(1, 0, -1),
            "southeast" => Face(1, 0, 1),
            "southwest" => Face(-1, 0, 1),
            "northwest" => Face(-1, 0, -1),
            "upnortheast" => Face(1, 1, -1),
            "upsoutheast" => Face(1, 1, 1),
            "upsouthwest" => Face(-1, 1, 1),
            "upnorthwest" => Face(-1, 1, -1),
            "downnortheast" => Face(1, -1, -1),
            "downsoutheast" => Face(1, -1, 1),
            "downsouthwest" => Face(-1, -1, 1),
            "downnorthwest" => Face(-1, -1, -1),
            _ => return None,
        })
    }

    pub(crate) fn expand(name: &str) -> Option<Vec<Self>> {
        let normalized = Self::normalize(name);
        Some(match normalized.as_str() {
            "all" => ALL_FACES.to_vec(),
            "blocksides" => BLOCK_SIDES.to_vec(),
            "cardinaldirections" => CARDINAL_DIRECTIONS.to_vec(),
            "horizontal" => HORIZONTAL.to_vec(),
            "upcardinaldirections" => UP_CARDINAL_DIRECTIONS.to_vec(),
            "downcardinaldirections" => DOWN_CARDINAL_DIRECTIONS.to_vec(),
            _ => vec![Self::from_name(&normalized)?],
        })
    }

    /// Map this direction to the protocol `BlockNeighbor` used by the
    /// `support` / `supporting` dictionaries.
    pub(crate) fn neighbor(self) -> BlockNeighbor {
        match (self.0, self.1, self.2) {
            (0, 1, 0) => BlockNeighbor::Up,
            (0, -1, 0) => BlockNeighbor::Down,
            (0, 0, -1) => BlockNeighbor::North,
            (1, 0, 0) => BlockNeighbor::East,
            (0, 0, 1) => BlockNeighbor::South,
            (-1, 0, 0) => BlockNeighbor::West,
            (0, 1, -1) => BlockNeighbor::UpNorth,
            (0, 1, 1) => BlockNeighbor::UpSouth,
            (1, 1, 0) => BlockNeighbor::UpEast,
            (-1, 1, 0) => BlockNeighbor::UpWest,
            (0, -1, -1) => BlockNeighbor::DownNorth,
            (0, -1, 1) => BlockNeighbor::DownSouth,
            (1, -1, 0) => BlockNeighbor::DownEast,
            (-1, -1, 0) => BlockNeighbor::DownWest,
            (1, 0, -1) => BlockNeighbor::NorthEast,
            (1, 0, 1) => BlockNeighbor::SouthEast,
            (-1, 0, 1) => BlockNeighbor::SouthWest,
            (-1, 0, -1) => BlockNeighbor::NorthWest,
            (1, 1, -1) => BlockNeighbor::UpNorthEast,
            (1, 1, 1) => BlockNeighbor::UpSouthEast,
            (-1, 1, 1) => BlockNeighbor::UpSouthWest,
            (-1, 1, -1) => BlockNeighbor::UpNorthWest,
            (1, -1, -1) => BlockNeighbor::DownNorthEast,
            (1, -1, 1) => BlockNeighbor::DownSouthEast,
            (-1, -1, 1) => BlockNeighbor::DownSouthWest,
            _ => BlockNeighbor::DownNorthWest,
        }
    }

    /// Java `Rotation.rotate(Vector3ic, yaw, pitch, roll)`.
    fn rotate(self, yaw: Rotation, pitch: Rotation, roll: Rotation) -> Self {
        let (mut x, mut y, mut z) = (self.0, self.1, self.2);
        match roll {
            Rotation::None => {}
            Rotation::Ninety => (x, y, z) = (-y, x, z),
            Rotation::OneEighty => (x, y, z) = (-x, -y, z),
            Rotation::TwoSeventy => (x, y, z) = (y, -x, z),
        }
        match pitch {
            Rotation::None => {}
            Rotation::Ninety => (x, y, z) = (x, -z, y),
            Rotation::OneEighty => (x, y, z) = (x, -y, -z),
            Rotation::TwoSeventy => (x, y, z) = (x, z, -y),
        }
        match yaw {
            Rotation::None => {}
            Rotation::Ninety => (x, y, z) = (z, y, -x),
            Rotation::OneEighty => (x, y, z) = (-x, y, -z),
            Rotation::TwoSeventy => (x, y, z) = (-z, y, x),
        }
        Self(x, y, z)
    }
}

/// One `RequiredBlockFaceSupport` entry after expanding a `MergedBlockFaces`
/// alias.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SupportRequirement {
    /// Face the requirement is attached to.
    pub face: Face,
    /// Java `RequiredBlockFaceSupport.isRotated()`.
    pub rotate: bool,
}

/// Java `BlockType.support` reduced to the data the world generator and the
/// packet encoders need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockTypeSupport {
    /// Faces present in the base support map. A face with an empty requirement
    /// list still counts for `containsKey`, matching Java's decoded map.
    pub faces: Vec<Face>,
    /// Requirement entries with their rotation flag.
    pub requirements: Vec<SupportRequirement>,
}

impl BlockTypeSupport {
    /// Java `BlockType.getSupport(rotationIndex)` reduced to `DOWN` / `UP`
    /// membership.
    pub fn at(&self, rotation_index: u8) -> BlockSupport {
        if rotation_index == 0 {
            return BlockSupport {
                down: self.faces.contains(&FACE_DOWN),
                up: self.faces.contains(&FACE_UP),
            };
        }
        let roll = Rotation::from_ordinal(rotation_index / 16);
        let pitch = Rotation::from_ordinal((rotation_index / 4) % 4);
        let yaw = Rotation::from_ordinal(rotation_index % 4);
        let mut down = false;
        let mut up = false;
        for requirement in &self.requirements {
            let face = if requirement.rotate {
                requirement.face.rotate(yaw, pitch, roll)
            } else {
                requirement.face
            };
            down |= face == FACE_DOWN;
            up |= face == FACE_UP;
        }
        BlockSupport { down, up }
    }
}

/// The P0 asset registry snapshot.
#[derive(Debug, Clone)]
pub struct AssetRegistry {
    /// `BlockType`.
    pub block_types: AssetCollection<BlockTypeAsset>,
    /// `Fluid`.
    pub fluids: AssetCollection<FluidAsset>,
    /// `Environment`.
    pub environments: AssetCollection<Value>,
    /// `Item`.
    pub items: AssetCollection<Value>,
    /// `PhysicalMaterial`.
    pub physical_materials: AssetCollection<Value>,
    /// `BlockBoundingBoxes`.
    pub block_bounding_boxes: AssetCollection<Value>,
    /// `BlockTypeListAsset`.
    pub block_type_lists: AssetCollection<Value>,
    /// `PrefabListAsset`.
    pub prefab_lists: AssetCollection<Value>,
    /// `TagPattern` (loaded by [`AssetRegistry::load_phase2`]).
    pub tag_patterns: AssetCollection<TagPatternAsset>,
    /// Internal `GameplayConfig` store (no packet; used by the world clock and
    /// the join `WorldGameplayConfig` packet).
    pub gameplay_configs: AssetCollection<GameplayConfigAsset>,
    /// Internal `MovementConfig` store (no packet; selected by the gameplay
    /// config and sent through `UpdateMovementSettings`).
    pub movement_configs: AssetCollection<MovementConfigAsset>,
    /// `EntityStatType` store (`Server/Entity/Stats`, `Unknown` preloaded at 0).
    pub entity_stat_types: AssetCollection<Value>,
    /// `EntityEffect` store (`Server/Entity/Effects`).
    pub entity_effects: AssetCollection<Value>,
    /// `DamageCause` store (`Server/Entity/Damage`).
    pub damage_causes: AssetCollection<Value>,
    /// Legacy `Projectile` store (`Server/Projectiles`).
    pub projectiles: AssetCollection<Value>,
    /// New-style `ProjectileConfig` store (`Server/ProjectileConfigs`).
    pub projectile_configs: AssetCollection<Value>,
    /// `Weather` store (`Server/Weathers`, `Unknown` preloaded at 0).
    pub weathers: AssetCollection<Value>,
    /// `ItemSoundSet` (loaded by [`Self::load_phase2`]).
    pub item_sound_sets: AssetCollection<Value>,
    /// `ItemQuality` (loaded by [`Self::load_phase2`]).
    pub item_qualities: AssetCollection<Value>,
    /// `ItemReticleConfig` (loaded by [`Self::load_phase2`]).
    pub item_reticles: AssetCollection<Value>,
    /// `ItemCategory` (loaded by [`Self::load_phase2`]).
    pub item_categories: AssetCollection<Value>,
    /// `ItemPlayerAnimations` (loaded by [`Self::load_phase2`]).
    pub item_player_animations: AssetCollection<Value>,
    /// Per-item source document before parent resolution, used where Java
    /// fields are not inherited (`Item.Quality`) or generate contained ids.
    item_local: HashMap<String, Value>,
    /// `ItemPlayerAnimations` assets contained in items/states
    /// (`*<item>_PlayerAnimationsId`).
    item_contained_animations: Vec<RawAsset>,
    /// `BlockBreakingDecal` (P1).
    pub block_breaking_decals: AssetCollection<Value>,
    /// `BlockParticleSet` (P1).
    pub block_particle_sets: AssetCollection<Value>,
    /// `BlockSoundSet` (P1).
    pub block_sound_sets: AssetCollection<Value>,
    /// `FluidFX` (P1).
    pub fluid_fx: AssetCollection<Value>,
    /// `SoundEvent` (P1).
    pub sound_events: AssetCollection<Value>,
    /// `AudioCategory` (dependency of `SoundEvent`).
    pub audio_categories: AssetCollection<Value>,
    /// `AudioState` (dependency of `SoundEvent`).
    pub audio_states: AssetCollection<Value>,
    /// `MusicContainer` (dependency of encounter forced music).
    pub music_containers: AssetCollection<Value>,
    /// `ReverbEffect` (`Server/Audio/Reverb`).
    pub reverb_effects: AssetCollection<Value>,
    /// `EqualizerEffect` (`Server/Audio/EQ`).
    pub equalizer_effects: AssetCollection<Value>,
    /// `SoundSet` (`Server/Audio/SoundSets`).
    pub sound_sets: AssetCollection<Value>,
    /// `ResourceType` (`Server/Item/ResourceTypes`).
    pub resource_types: AssetCollection<Value>,
    /// `FieldcraftCategory` (`Server/Item/Category/Fieldcraft`).
    pub fieldcraft_categories: AssetCollection<Value>,
    /// `Beam` (`Server/Entity/Beams`).
    pub beams: AssetCollection<Value>,
    /// `HitboxCollisionConfig` (`Server/Entity/HitboxCollision`).
    pub hitbox_collision_configs: AssetCollection<Value>,
    /// `RepulsionConfig` (`Server/Entity/Repulsion`).
    pub repulsion_configs: AssetCollection<Value>,
    /// `AbilityKeyword` (`Server/Abilities/Keywords`).
    pub ability_keywords: AssetCollection<Value>,
    /// `Trail` (`Server/Entity/Trails`).
    pub trails: AssetCollection<Value>,
    /// `ModelVFX` (`Server/Entity/ModelVFX`).
    pub model_vfxs: AssetCollection<Value>,
    /// `EntityUIComponent` (`Server/Entity/UI`).
    pub entity_ui_components: AssetCollection<Value>,
    /// `BlockSet` (`Server/Item/Block/Sets`).
    pub block_sets: AssetCollection<Value>,
    /// `BlockGroup` (`Server/Item/Groups`).
    pub block_groups: AssetCollection<Value>,
    /// `ParticleSystem` (`Server/Particles/*.particlesystem`).
    pub particle_systems: AssetCollection<Value>,
    /// `ParticleSpawner` (`Server/Particles/**/*.particlespawner`).
    pub particle_spawners: AssetCollection<Value>,
    /// `MusicTransition` (`Server/Audio/MusicTransitions`).
    pub music_transitions: AssetCollection<Value>,
    /// `ConnectedBlockRuleSet` (`Server/Item/ConnectedBlockRuleSets`).
    pub connected_block_rule_sets: AssetCollection<Value>,
    /// Deprecated `CustomConnectedBlockTemplate` fence/wall rule-set templates.
    pub custom_connected_block_templates: AssetCollection<Value>,
    /// `AmbienceFX` (`Server/Audio/AmbienceFX`, `Empty` preloaded at 0).
    pub ambience_fxs: AssetCollection<Value>,
    /// `Stinger` (`Server/Audio/Stingers`, `EMPTY` preloaded at 0).
    pub stingers: AssetCollection<Value>,
    /// Standalone `CraftingRecipe` store (`Server/Item/Recipes`).
    pub recipes: AssetCollection<Value>,
    /// `Interaction` store (`Server/Item/Interactions`).
    pub interactions: AssetCollection<Value>,
    /// `RootInteraction` store (`Server/Item/RootInteractions` plus the inline
    /// roots of the default `UnarmedInteractions.Empty` asset).
    pub root_interactions: AssetCollection<Value>,
    /// `InputActionDefinition` store (`Server/InputActions`).
    pub input_action_definitions: AssetCollection<Value>,
    /// Manifest `Name` of the loaded pack, used as `InputActionConfig.packName`.
    pack_name: String,
    /// `UnarmedInteractions.Empty` mapping (`InteractionType` -> root key).
    pub unarmed_interactions: BTreeMap<InteractionType, String>,
    /// Every `UnarmedInteractions` asset keyed by id (`Block`, `Empty`, `Item`),
    /// each mapping `InteractionType` -> root key. Java `Item.processConfig`
    /// merges the item's own `PlayerAnimationsId` map and then `Empty`.
    pub unarmed_interactions_by_id: UnarmedInteractionsById,
    /// Full `Server/Models/Human/Player.json` packet for the default model.
    pub player_model: Option<Model>,
}

impl AssetRegistry {
    /// Load the P0 stores from `pack`.
    ///
    /// The item-side child stores stay empty; use [`Self::load_phase2`] to load
    /// them as well.
    pub fn load_p0(pack: &AssetPack) -> Result<Self, AssetError> {
        let item_load = load_items(pack)?;
        let block_types = load_block_types(pack, item_load.contained_block_types)?;
        let fluids = load_indexed_store(pack, &FLUID, fluid_preloads(), parse_fluid)?;
        let environments =
            load_indexed_store(pack, &ENVIRONMENT, environment_preloads(), parse_key_asset)?;
        let physical_materials = load_indexed_store(
            pack,
            &PHYSICAL_MATERIAL,
            physical_material_preloads(),
            parse_key_asset,
        )?;
        let block_bounding_boxes = load_indexed_store(
            pack,
            &BLOCK_BOUNDING_BOXES,
            block_bounding_box_preloads(),
            parse_key_asset,
        )?;
        let block_type_lists = load_default_store(pack, &BLOCK_TYPE_LIST, Vec::new())?;
        let prefab_lists = load_default_store(pack, &PREFAB_LIST, Vec::new())?;
        let gameplay_configs = load_keyed_store(
            pack,
            &GAMEPLAY_CONFIG_STORE,
            GameplayConfigAsset::from_value,
        )?;
        let movement_configs = load_indexed_store(
            pack,
            &MOVEMENT_CONFIG,
            Vec::new(),
            MovementConfigAsset::from_value,
        )?;
        let entity_stat_types = load_indexed_store(
            pack,
            &ENTITY_STAT_TYPE,
            entity_stat_type_preloads(),
            parse_key_asset,
        )?;
        let entity_effects = load_indexed_store(pack, &ENTITY_EFFECT, Vec::new(), parse_key_asset)?;
        let damage_causes = load_indexed_store_with(
            pack,
            &DAMAGE_CAUSE,
            Vec::new(),
            parse_key_asset,
            MergeHook::Custom(merge_damage_cause),
        )?;
        let projectiles = load_default_store(pack, &PROJECTILE_STORE, Vec::new())?;
        let projectile_configs = load_default_store_with(
            pack,
            &PROJECTILE_CONFIG_STORE,
            Vec::new(),
            MergeHook::Replace,
        )?;
        let weathers = load_indexed_store(pack, &WEATHER, weather_preloads(), parse_key_asset)?;

        Ok(Self {
            block_types,
            fluids,
            environments,
            items: item_load.items,
            physical_materials,
            block_bounding_boxes,
            block_type_lists,
            prefab_lists,
            tag_patterns: AssetCollection::new(TAG_PATTERN_STORE.name, Vec::new())?,
            gameplay_configs,
            movement_configs,
            entity_stat_types,
            entity_effects,
            damage_causes,
            projectiles,
            projectile_configs,
            weathers,
            item_sound_sets: AssetCollection::empty(),
            item_qualities: AssetCollection::empty(),
            item_reticles: AssetCollection::empty(),
            item_categories: AssetCollection::empty(),
            item_player_animations: AssetCollection::empty(),
            item_local: item_load.local,
            item_contained_animations: item_load.contained_animations,
            block_breaking_decals: AssetCollection::empty(),
            block_particle_sets: AssetCollection::empty(),
            block_sound_sets: AssetCollection::empty(),
            fluid_fx: AssetCollection::empty(),
            sound_events: AssetCollection::empty(),
            audio_categories: AssetCollection::empty(),
            audio_states: AssetCollection::empty(),
            music_containers: AssetCollection::empty(),
            reverb_effects: AssetCollection::empty(),
            equalizer_effects: AssetCollection::empty(),
            sound_sets: AssetCollection::empty(),
            resource_types: AssetCollection::empty(),
            fieldcraft_categories: AssetCollection::empty(),
            beams: AssetCollection::empty(),
            hitbox_collision_configs: AssetCollection::empty(),
            repulsion_configs: AssetCollection::empty(),
            ability_keywords: AssetCollection::empty(),
            trails: AssetCollection::empty(),
            model_vfxs: AssetCollection::empty(),
            entity_ui_components: AssetCollection::empty(),
            block_sets: AssetCollection::empty(),
            block_groups: AssetCollection::empty(),
            particle_systems: AssetCollection::empty(),
            particle_spawners: AssetCollection::empty(),
            music_transitions: AssetCollection::empty(),
            connected_block_rule_sets: AssetCollection::empty(),
            custom_connected_block_templates: AssetCollection::empty(),
            ambience_fxs: AssetCollection::empty(),
            stingers: AssetCollection::empty(),
            recipes: AssetCollection::empty(),
            interactions: AssetCollection::empty(),
            root_interactions: AssetCollection::empty(),
            input_action_definitions: AssetCollection::empty(),
            pack_name: load_pack_name(pack),
            unarmed_interactions: BTreeMap::new(),
            unarmed_interactions_by_id: BTreeMap::new(),
            player_model: None,
        })
    }

    /// Load P0 plus the block/fluid, item-side child stores and `TagPattern`.
    ///
    /// Java load order: AudioState/AudioCategory precede SoundEvent,
    /// SoundEvent precedes BlockSoundSet, and FluidFX precedes Fluid. Ids are
    /// assigned per store, so only the resolution order matters at packet time,
    /// but keep the same sequence for clarity. `load_p0` is intentionally left
    /// unchanged: callers that only need the smaller snapshot keep it.
    pub fn load_phase2(pack: &AssetPack) -> Result<Self, AssetError> {
        let mut registry = Self::load_p0(pack)?;

        registry.audio_states =
            load_indexed_store(pack, &AUDIO_STATE, audio_state_preloads(), parse_key_asset)?;
        registry.music_containers = load_music_containers(pack)?;
        registry.reverb_effects =
            load_indexed_store(pack, &REVERB_EFFECT, Vec::new(), parse_key_asset)?;
        registry.equalizer_effects =
            load_indexed_store(pack, &EQUALIZER_EFFECT, Vec::new(), parse_key_asset)?;
        registry.sound_sets = load_indexed_store(pack, &SOUND_SET, Vec::new(), parse_key_asset)?;
        registry.resource_types = load_default_store(pack, &RESOURCE_TYPE, Vec::new())?;
        registry.fieldcraft_categories =
            load_default_store(pack, &FIELDCRAFT_CATEGORY, Vec::new())?;
        registry.beams = load_indexed_store(pack, &BEAM_CONFIG, Vec::new(), parse_key_asset)?;
        registry.hitbox_collision_configs =
            load_indexed_store(pack, &HITBOX_COLLISION, Vec::new(), parse_key_asset)?;
        registry.repulsion_configs =
            load_indexed_store(pack, &REPULSION_CONFIG, Vec::new(), parse_key_asset)?;
        registry.ability_keywords =
            load_indexed_store(pack, &ABILITY_KEYWORD, Vec::new(), parse_key_asset)?;
        registry.trails = load_indexed_store(pack, &TRAIL, Vec::new(), parse_key_asset)?;
        registry.model_vfxs = load_indexed_store(pack, &MODEL_VFX, Vec::new(), parse_key_asset)?;
        registry.entity_ui_components =
            load_indexed_store(pack, &ENTITY_UI_COMPONENT, Vec::new(), parse_key_asset)?;
        registry.block_sets = load_indexed_store(pack, &BLOCK_SET, Vec::new(), parse_key_asset)?;
        registry.block_groups = load_default_store(pack, &BLOCK_GROUP, Vec::new())?;
        registry.particle_systems =
            load_indexed_store_extension(pack, &PARTICLE_SYSTEM, "particlesystem")?;
        registry.particle_spawners =
            load_indexed_store_extension(pack, &PARTICLE_SPAWNER, "particlespawner")?;
        registry.music_transitions = load_indexed_store(
            pack,
            &MUSIC_TRANSITION,
            music_transition_preloads(),
            parse_key_asset,
        )?;
        registry.connected_block_rule_sets = load_default_store_with(
            pack,
            &CONNECTED_BLOCK_RULE_SET,
            Vec::new(),
            MergeHook::Custom(merge_connected_block_rule_set),
        )?;
        registry.custom_connected_block_templates =
            load_default_store(pack, &CUSTOM_CONNECTED_BLOCK_TEMPLATE, Vec::new())?;
        registry.ambience_fxs =
            load_indexed_store(pack, &AMBIENCE_FX, ambience_fx_preloads(), parse_key_asset)?;
        registry.stingers =
            load_indexed_store(pack, &STINGER, stinger_preloads(), parse_key_asset)?;
        registry.recipes = load_default_store(pack, &RECIPE, Vec::new())?;
        registry.interactions = load_interactions(pack)?;
        let (root_interactions, unarmed_interactions, unarmed_by_id) =
            load_root_interactions(pack)?;
        registry.root_interactions = root_interactions;
        registry.unarmed_interactions = unarmed_interactions;
        registry.unarmed_interactions_by_id = unarmed_by_id;
        registry.input_action_definitions =
            load_indexed_store(pack, &INPUT_ACTION_DEFINITION, Vec::new(), parse_key_asset)?;
        registry.audio_categories = load_indexed_store(
            pack,
            &AUDIO_CATEGORY,
            audio_category_preloads(),
            parse_key_asset,
        )?;
        registry.sound_events =
            load_indexed_store(pack, &SOUND_EVENT, sound_event_preloads(), parse_key_asset)?;
        registry.player_model = Some(load_player_model(pack, &registry.sound_events)?);
        registry.block_sound_sets = load_indexed_store_with(
            pack,
            &BLOCK_SOUND_SET,
            block_sound_set_preloads(),
            parse_key_asset,
            MergeHook::Custom(merge_block_sound_set),
        )?;
        registry.fluid_fx =
            load_indexed_store(pack, &FLUID_FX, fluid_fx_preloads(), parse_key_asset)?;
        registry.block_breaking_decals =
            load_default_store(pack, &BLOCK_BREAKING_DECAL, Vec::new())?;
        registry.block_particle_sets = load_default_store(pack, &BLOCK_PARTICLE_SET, Vec::new())?;

        registry.item_sound_sets =
            load_indexed_store(pack, &ITEM_SOUND_SET, Vec::new(), parse_key_asset)?;
        registry.item_qualities = load_indexed_store(
            pack,
            &ITEM_QUALITY,
            item_quality_preloads(),
            parse_key_asset,
        )?;
        registry.item_reticles = load_indexed_store(
            pack,
            &ITEM_RETICLE,
            item_reticle_preloads(),
            parse_key_asset,
        )?;
        registry.item_categories = load_default_store(pack, &ITEM_CATEGORY, Vec::new())?;
        registry.item_player_animations =
            load_item_player_animations(pack, &registry.item_contained_animations)?;
        registry.tag_patterns = load_tag_patterns(pack)?;
        Ok(registry)
    }

    /// Java `BlockType.getAssetMap().getAsset(key)`.
    pub fn block_type(&self, key: &str) -> Option<&BlockTypeAsset> {
        self.block_types.get(key).map(|record| &record.value)
    }

    /// Java `Fluid.getAssetMap().getAsset(key)`.
    pub fn fluid(&self, key: &str) -> Option<&FluidAsset> {
        self.fluids.get(key).map(|record| &record.value)
    }

    /// Resolve an `EntityStatType` asset name to its deterministic id.
    pub fn entity_stat_id(&self, key: &str) -> Option<i32> {
        self.entity_stat_types.id_of(key)
    }

    /// Resolve an `EntityEffect` asset name to its deterministic id.
    pub fn entity_effect_id(&self, key: &str) -> Option<i32> {
        self.entity_effects.id_of(key)
    }

    /// Resolve a `DamageCause` asset name to its deterministic id.
    pub fn damage_cause_id(&self, key: &str) -> Option<i32> {
        self.damage_causes.id_of(key)
    }

    /// Resolve a `MusicContainer` asset name to its deterministic id.
    pub fn music_container_id(&self, key: &str) -> Option<i32> {
        self.music_containers.id_of(key)
    }

    /// One legacy `Projectile` document.
    pub fn projectile(&self, key: &str) -> Option<&Value> {
        self.projectiles.get(key).map(|record| &record.value)
    }

    /// One new-style `ProjectileConfig` document.
    pub fn projectile_config(&self, key: &str) -> Option<&Value> {
        self.projectile_configs.get(key).map(|record| &record.value)
    }

    /// Resolve a `Weather` asset name to its deterministic id.
    pub fn weather_id(&self, key: &str) -> Option<i32> {
        self.weathers.id_of(key)
    }

    /// Pack manifest name used by `InputActionConfig.packName`.
    pub(crate) fn pack_name(&self) -> &str {
        &self.pack_name
    }

    /// The source item document before `Parent` resolution (`None` for a key
    /// the item store does not contain).
    pub fn item_local_json(&self, key: &str) -> Option<&Value> {
        self.item_local.get(&key.to_ascii_lowercase())
    }

    /// Java `SoundEvent.getAssetMap().getIndex(key)`.
    pub fn sound_event_index(&self, key: &str) -> Option<i32> {
        self.sound_events.id_of(key)
    }
}

// ---------------------------------------------------------------------------
// Raw loading
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct RawAsset {
    key: String,
    parent: Option<String>,
    /// Top-level item document that contained this block type.
    container_item: Option<String>,
    source: String,
    preloaded: bool,
    value: Value,
}

#[derive(Debug, Clone)]
struct LoadedAsset {
    raw: RawAsset,
    merged: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MissingParentPolicy {
    Error,
    Drop,
}

struct ValueProvider<'a> {
    values: &'a HashMap<String, Value>,
}

impl ParentProvider for ValueProvider<'_> {
    fn load(&self, key: &str) -> Option<Value> {
        self.values.get(&key.to_ascii_lowercase()).cloned()
    }
}

fn read_store_files(pack: &AssetPack, path: &str) -> Result<Vec<RawAsset>, AssetError> {
    let prefix = format!("{path}/");
    let mut files: Vec<String> = pack
        .list_in_storage_order()?
        .into_iter()
        .filter(|file| file.starts_with(&prefix) && file.ends_with(".json"))
        .collect();
    // Java's zip `Files.walkFileTree` hands the files to the store in the
    // reverse of the zip central-directory order on this pack.
    files.reverse();

    let contents = pack.read_many(&files)?;
    let mut assets = Vec::with_capacity(files.len());
    for (path, bytes) in files.into_iter().zip(contents) {
        let key = asset_key(&path);
        let value: Value = serde_json::from_slice(&bytes).map_err(|source| AssetError::Json {
            key: path.clone(),
            source,
        })?;
        let parent = value
            .get("Parent")
            .and_then(Value::as_str)
            .map(str::to_string);
        assets.push(RawAsset {
            key,
            parent,
            container_item: None,
            source: path,
            preloaded: false,
            value,
        });
    }
    Ok(assets)
}

fn asset_key(path: &str) -> String {
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .strip_suffix(".json")
        .unwrap_or(path)
        .to_string()
}

/// Load `Interaction` files plus the inline `Next`/`Failed` children and the
/// inline interaction children of `RootInteraction.Interactions`.
fn load_interactions(pack: &AssetPack) -> Result<AssetCollection<Value>, AssetError> {
    let mut preloaded = preloaded_assets_with(interaction_preloads());
    let mut loaded: HashSet<String> = preloaded
        .iter()
        .map(|asset| asset.key.to_ascii_lowercase())
        .collect();
    let files = read_store_files(pack, INTERACTION.path)?;
    let files = apply_preload_replacements(&mut preloaded, files);
    let mut raw = files;
    raw.extend(load_contained_interactions(pack)?);
    let ordered = assign_phase(
        raw,
        &mut loaded,
        MissingParentPolicy::Error,
        INTERACTION.name,
    )?;
    let mut all = preloaded;
    all.extend(ordered);
    let resolved = resolve_assets(all, INTERACTION.name, MergeHook::Shallow)?;
    let records = resolved
        .into_iter()
        .enumerate()
        .map(|(index, asset)| {
            let id = i32::try_from(index).map_err(|_| AssetError::InvalidAsset {
                store: INTERACTION.name.to_string(),
                key: asset.raw.key.clone(),
                message: "asset id exceeds i32".to_string(),
            })?;
            Ok(AssetRecord {
                key: asset.raw.key,
                id: Some(id),
                parent: asset.raw.parent,
                source: asset.raw.source,
                preloaded: asset.raw.preloaded,
                value: asset.merged,
            })
        })
        .collect::<Result<Vec<_>, AssetError>>()?;
    AssetCollection::new(INTERACTION.name, records)
}

/// Load the default player model as the full protocol packet Java sends.
///
fn load_pack_name(pack: &AssetPack) -> String {
    const DEFAULT_PACK_KEY: &str = "Hytale:Hytale";
    pack.read("manifest.json")
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|manifest| {
            manifest
                .get("Name")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| DEFAULT_PACK_KEY.to_string())
}

/// Java `Model.toPacket` copies `Path`, `Texture`, `EyeHeight`, animation sets
/// and the hitbox. Sending only `assetId` leaves the client with no eye offset
/// (camera at foot level) and no animation sets.
fn load_player_model(
    pack: &AssetPack,
    sound_events: &AssetCollection<Value>,
) -> Result<Model, AssetError> {
    let bytes = pack.read("Server/Models/Human/Player.json")?;
    let json: Value = serde_json::from_slice(&bytes).map_err(|source| AssetError::Json {
        key: "Server/Models/Human/Player.json".to_string(),
        source,
    })?;
    Ok(model_from_json("Player", &json, sound_events))
}

fn model_from_json(key: &str, json: &Value, sound_events: &AssetCollection<Value>) -> Model {
    let number = |name: &str| {
        json.get(name)
            .and_then(Value::as_f64)
            .map(|value| value as f32)
    };
    let animation_sets = json
        .get("AnimationSets")
        .and_then(Value::as_object)
        .map(|sets| {
            sets.iter()
                .map(|(set_id, set)| {
                    let animations = set
                        .get("Animations")
                        .and_then(Value::as_array)
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|item| {
                                    let name = item.get("Animation").and_then(Value::as_str)?;
                                    let sound_event_index = item
                                        .get("SoundEventId")
                                        .and_then(Value::as_str)
                                        .and_then(|id| sound_events.id_of(id))
                                        .unwrap_or(0);
                                    Some(Animation {
                                        name: Some(name.to_string()),
                                        speed: item
                                            .get("Speed")
                                            .and_then(Value::as_f64)
                                            .unwrap_or(1.0)
                                            as f32,
                                        // Java `ModelAsset.Animation` field defaults.
                                        blending_duration: item
                                            .get("BlendingDuration")
                                            .and_then(Value::as_f64)
                                            .unwrap_or(0.2)
                                            as f32,
                                        looping: item
                                            .get("Looping")
                                            .and_then(Value::as_bool)
                                            .unwrap_or(true),
                                        weight: item
                                            .get("Weight")
                                            .and_then(Value::as_f64)
                                            .unwrap_or(1.0)
                                            as f32,
                                        footstep_intervals: item
                                            .get("FootstepIntervals")
                                            .and_then(Value::as_array)
                                            .map(|values| {
                                                values
                                                    .iter()
                                                    .filter_map(Value::as_i64)
                                                    .map(|value| value as i32)
                                                    .collect()
                                            })
                                            .unwrap_or_default(),
                                        sound_event_index,
                                        passive_loop_count: item
                                            .get("PassiveLoopCount")
                                            .and_then(Value::as_i64)
                                            .and_then(|value| i32::try_from(value).ok())
                                            .unwrap_or(1),
                                    })
                                })
                                .collect()
                        });
                    let next_animation_delay = set
                        .get("NextAnimationDelay")
                        .and_then(Value::as_object)
                        .map(|range| Rangef {
                            min: range.get("Min").and_then(Value::as_f64).unwrap_or(2.0) as f32,
                            max: range.get("Max").and_then(Value::as_f64).unwrap_or(10.0) as f32,
                        })
                        .unwrap_or(Rangef {
                            min: 2.0,
                            max: 10.0,
                        });
                    (
                        set_id.clone(),
                        AnimationSet {
                            id: Some(set_id.clone()),
                            animations,
                            next_animation_delay: Some(next_animation_delay),
                        },
                    )
                })
                .collect()
        });
    let hitbox = json.get("HitBox").and_then(hitbox_from_json);
    let camera = json.get("Camera").and_then(|camera| {
        let offset = camera.get("PositionOffset")?;
        Some(CameraSettings {
            position_offset: Some(vector3f(offset)),
            yaw: None,
            pitch: None,
        })
    });
    let detail_boxes = json
        .get("DetailBoxes")
        .and_then(Value::as_object)
        .map(|boxes| {
            boxes
                .iter()
                .map(|(key, entries)| {
                    let entries = entries
                        .as_array()
                        .map(|items| items.iter().filter_map(detail_box_from_json).collect())
                        .unwrap_or_default();
                    (key.clone(), entries)
                })
                .collect()
        });
    let attachments = json
        .get("DefaultAttachments")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| ModelAttachment {
                    model: item
                        .get("Model")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    texture: item
                        .get("Texture")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    gradient_set: item
                        .get("GradientSet")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    gradient_id: item
                        .get("GradientId")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                })
                .collect()
        });
    Model {
        asset_id: Some(key.to_string()),
        path: json
            .get("Model")
            .and_then(Value::as_str)
            .map(str::to_string),
        texture: json
            .get("Texture")
            .and_then(Value::as_str)
            .map(str::to_string),
        gradient_set: json
            .get("GradientSet")
            .and_then(Value::as_str)
            .map(str::to_string),
        gradient_id: json
            .get("GradientId")
            .and_then(Value::as_str)
            .map(str::to_string),
        scale: number("Scale").unwrap_or(1.0),
        eye_height: number("EyeHeight").unwrap_or(0.0),
        crouch_offset: number("CrouchOffset").unwrap_or(0.0),
        sitting_offset: number("SittingOffset").unwrap_or(0.0),
        sleeping_offset: number("SleepingOffset").unwrap_or(0.0),
        animation_sets,
        attachments,
        hitbox,
        camera,
        detail_boxes,
        ..Model::default()
    }
}

fn vector3f(value: &Value) -> Vector3f {
    Vector3f {
        x: value.get("X").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        y: value.get("Y").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        z: value.get("Z").and_then(Value::as_f64).unwrap_or(0.0) as f32,
    }
}

fn hitbox_from_json(hitbox: &Value) -> Option<Hitbox> {
    let min = hitbox.get("Min")?;
    let max = hitbox.get("Max")?;
    Some(Hitbox {
        min_x: min.get("X")?.as_f64()? as f32,
        min_y: min.get("Y")?.as_f64()? as f32,
        min_z: min.get("Z")?.as_f64()? as f32,
        max_x: max.get("X")?.as_f64()? as f32,
        max_y: max.get("Y")?.as_f64()? as f32,
        max_z: max.get("Z")?.as_f64()? as f32,
    })
}

fn detail_box_from_json(value: &Value) -> Option<DetailBox> {
    let offset = value.get("Offset")?;
    let hitbox = value.get("Box")?;
    Some(DetailBox {
        offset: vector3f(offset),
        r#box: hitbox_from_json(hitbox),
    })
}

/// Load `RootInteraction` files plus the inline roots of
/// `UnarmedInteractions.Empty`.
///
/// Java's `UnarmedInteractions.CODEC` uses `RootInteraction.CHILD_ASSET_CODEC`,
/// which registers each inline `Interactions` value as a root interaction
/// asset. The packet generator then maps every `InteractionType` of the
/// `Empty` asset to that root's index. Without these roots the client receives
/// only `SwapFrom` and cannot run primary/use/pick with an empty hand.
/// `UnarmedInteractions` assets keyed by id, each mapping an interaction type to
/// the root-interaction asset key.
type UnarmedInteractionsById = BTreeMap<String, BTreeMap<InteractionType, String>>;

/// Loaded `RootInteraction` collection, the default unarmed map, and every
/// unarmed asset keyed by id.
type RootInteractionLoad = (
    AssetCollection<Value>,
    BTreeMap<InteractionType, String>,
    UnarmedInteractionsById,
);

fn load_root_interactions(pack: &AssetPack) -> Result<RootInteractionLoad, AssetError> {
    let mut preloaded = preloaded_assets_with(root_interaction_preloads());
    let mut loaded: HashSet<String> = preloaded
        .iter()
        .map(|asset| asset.key.to_ascii_lowercase())
        .collect();
    let mut files = read_store_files(pack, ROOT_INTERACTION.path)?;
    // Java's `RootInteraction.CHILD_ASSET_CODEC` registers inline roots contained
    // in interaction nodes (`Parallel.Interactions`, `Replace.DefaultValue`,
    // `Select.HitEntity`, fork fields) in the same root-interaction asset map.
    files.extend(load_contained_root_interactions(pack)?);
    let mut by_id: UnarmedInteractionsById = BTreeMap::new();
    for asset in read_store_files(pack, UNARMED_INTERACTION_PATH)? {
        let Some(entries) = asset.value.get("Interactions").and_then(Value::as_object) else {
            continue;
        };
        let unarmed = by_id.entry(asset.key.clone()).or_default();
        for (type_name, value) in entries {
            let Some(interaction_type) = interaction_type(type_name) else {
                continue;
            };
            if let Some(reference) = value.as_str() {
                unarmed.insert(interaction_type, reference.to_string());
                continue;
            }
            if !value.is_object() {
                continue;
            }
            let key = format!("*{}_{type_name}", asset.key);
            unarmed.insert(interaction_type, key.clone());
            files.push(contained_interaction(key, &asset.source, value.clone()));
        }
    }
    // Java registers the default swap root on the default unarmed asset.
    by_id
        .entry("Empty".to_string())
        .or_default()
        .entry(InteractionType::SwapFrom)
        .or_insert_with(|| "*Default_Swap".to_string());
    let unarmed = by_id.get("Empty").cloned().unwrap_or_default();
    let files = apply_preload_replacements(&mut preloaded, files);
    let ordered = assign_phase(
        files,
        &mut loaded,
        MissingParentPolicy::Error,
        ROOT_INTERACTION.name,
    )?;
    let mut all = preloaded;
    all.extend(ordered);
    let resolved = resolve_assets(all, ROOT_INTERACTION.name, MergeHook::Shallow)?;
    let records = resolved
        .into_iter()
        .enumerate()
        .map(|(index, asset)| {
            let id = i32::try_from(index).map_err(|_| AssetError::InvalidAsset {
                store: ROOT_INTERACTION.name.to_string(),
                key: asset.raw.key.clone(),
                message: "asset id exceeds i32".to_string(),
            })?;
            Ok(AssetRecord {
                key: asset.raw.key,
                id: Some(id),
                parent: asset.raw.parent,
                source: asset.raw.source,
                preloaded: asset.raw.preloaded,
                value: asset.merged,
            })
        })
        .collect::<Result<Vec<_>, AssetError>>()?;
    Ok((
        AssetCollection::new(ROOT_INTERACTION.name, records)?,
        unarmed,
        by_id,
    ))
}

fn interaction_type(name: &str) -> Option<InteractionType> {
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
        _ => return None,
    })
}

fn load_contained_interactions(pack: &AssetPack) -> Result<Vec<RawAsset>, AssetError> {
    let mut out = Vec::new();
    for asset in read_store_files(pack, INTERACTION.path)? {
        extract_inline_interactions(&asset.key, &asset.value, &asset.source, &mut out);
    }
    for asset in read_store_files(pack, ROOT_INTERACTION.path)? {
        let Some(interactions) = asset.value.get("Interactions").and_then(Value::as_array) else {
            continue;
        };
        for (index, child) in interactions.iter().enumerate() {
            if !child.is_object() {
                continue;
            }
            let key = format!("*{}_Interactions_{index}", asset.key);
            out.push(contained_interaction(
                key.clone(),
                &asset.source,
                child.clone(),
            ));
            extract_inline_interactions(&key, child, &asset.source, &mut out);
        }
    }
    for asset in read_store_files(pack, UNARMED_INTERACTION_PATH)? {
        let Some(entries) = asset.value.get("Interactions").and_then(Value::as_object) else {
            continue;
        };
        for (type_name, child) in entries {
            if !child.is_object() {
                continue;
            }
            let key = format!("*{}_{type_name}", asset.key);
            out.push(contained_interaction(
                key.clone(),
                &asset.source,
                child.clone(),
            ));
            extract_inline_interactions(&key, child, &asset.source, &mut out);
        }
    }
    // `InputActionDefinition.Interactions` uses `RootInteraction.CHILD_ASSET_CODEC`
    // over an enum map. Inline roots get `*<asset>_Interactions_<trigger>` keys,
    // and their `Interactions` array children are interaction assets.
    for asset in read_store_files(pack, INPUT_ACTION_DEFINITION.path)? {
        let Some(entries) = asset.value.get("Interactions").and_then(Value::as_object) else {
            continue;
        };
        for (trigger, root) in entries {
            if !root.is_object() {
                continue;
            }
            let root_key = format!("*{}_Interactions_{trigger}", asset.key);
            let Some(children) = root.get("Interactions").and_then(Value::as_array) else {
                continue;
            };
            for (index, child) in children.iter().enumerate() {
                if !child.is_object() {
                    continue;
                }
                let key = format!("*{root_key}_Interactions_{index}");
                out.push(contained_interaction(
                    key.clone(),
                    &asset.source,
                    child.clone(),
                ));
                extract_inline_interactions(&key, child, &asset.source, &mut out);
            }
        }
    }
    Ok(out)
}

/// Register the inline **root** interactions Java creates for
/// `RootInteraction.CHILD_ASSET_CODEC` fields.
///
/// These live in the `RootInteraction` store, not the `Interaction` store. The
/// keys use the same `*<parent>_<field>` convention as the contained
/// interaction codec.
fn load_contained_root_interactions(pack: &AssetPack) -> Result<Vec<RawAsset>, AssetError> {
    let mut out = Vec::new();
    for store in [
        INTERACTION.path,
        ROOT_INTERACTION.path,
        UNARMED_INTERACTION_PATH,
    ] {
        for asset in read_store_files(pack, store)? {
            extract_inline_root_interactions(&asset.key, &asset.value, &asset.source, &mut out);
        }
    }
    for asset in load_contained_interactions(pack)? {
        extract_inline_root_interactions(&asset.key, &asset.value, &asset.source, &mut out);
    }
    // Inline roots carried by `InputActionDefinition.Interactions`.
    for asset in read_store_files(pack, INPUT_ACTION_DEFINITION.path)? {
        let Some(entries) = asset.value.get("Interactions").and_then(Value::as_object) else {
            continue;
        };
        for (trigger, root) in entries {
            if !root.is_object() {
                continue;
            }
            let key = format!("*{}_Interactions_{trigger}", asset.key);
            push_contained_root(key.clone(), &asset.source, root, &mut out);
            extract_inline_root_interactions(&key, root, &asset.source, &mut out);
        }
    }
    Ok(out)
}

fn push_contained_root(key: String, source: &str, child: &Value, out: &mut Vec<RawAsset>) {
    if !child.is_object() {
        return;
    }
    out.push(contained_interaction(key, source, child.clone()));
}

fn extract_inline_root_interactions(
    root: &str,
    value: &Value,
    source: &str,
    out: &mut Vec<RawAsset>,
) {
    if !value.is_object() {
        return;
    }
    let node_type = value
        .get("Type")
        .and_then(Value::as_str)
        .unwrap_or("Simple");
    match node_type {
        "Parallel" => {
            if let Some(children) = value.get("Interactions").and_then(Value::as_array) {
                for (index, child) in children.iter().enumerate() {
                    push_contained_root(
                        format!("*{root}_Interactions_{index}"),
                        source,
                        child,
                        out,
                    );
                }
            }
        }
        "Replace" => {
            if let Some(child) = value.get("DefaultValue") {
                push_contained_root(format!("*{root}_DefaultValue"), source, child, out);
            }
        }
        "Selector" => {
            if let Some(child) = value.get("HitEntity") {
                push_contained_root(format!("*{root}_HitEntity"), source, child, out);
            }
            if let Some(rules) = value.get("HitEntityRules").and_then(Value::as_array) {
                for (index, rule) in rules.iter().enumerate() {
                    if let Some(child) = rule.get("Next") {
                        push_contained_root(
                            format!("*{root}_HitEntityRules_{index}_Next"),
                            source,
                            child,
                            out,
                        );
                    }
                }
            }
        }
        "Repeat"
        | "DragPlaceBlock"
        | "DragEraseBlock"
        | "ExtrudePlaceBlock"
        | "SurfaceDrawPlaceBlock" => {
            if let Some(child) = value.get("ForkInteractions") {
                push_contained_root(format!("*{root}_ForkInteractions"), source, child, out);
            }
        }
        "Charging" | "Wielding" => {
            if let Some(forks) = value.get("Forks").and_then(Value::as_object) {
                for (fork, child) in forks {
                    push_contained_root(format!("*{root}_Forks_{fork}"), source, child, out);
                }
            }
        }
        _ => {}
    }
}

fn extract_inline_interactions(root: &str, value: &Value, source: &str, out: &mut Vec<RawAsset>) {
    if !value.is_object() {
        return;
    }
    let node_type = value.get("Type").and_then(Value::as_str);
    let next_is_map = matches!(node_type, Some("Charging" | "MemoriesCondition"))
        && value.get("Next").is_some_and(Value::is_object);
    for field in ["Next", "Failed"] {
        if field == "Next" && next_is_map {
            continue;
        }
        let Some(child) = value.get(field).filter(|child| child.is_object()) else {
            continue;
        };
        let key = format!("*{root}_{field}");
        out.push(contained_interaction(key.clone(), source, child.clone()));
        extract_inline_interactions(&key, child, source, out);
    }
    // Other interaction nodes use single `CHILD_ASSET_CODEC` object fields.
    // Java's `ContainedAssetCodec` names the child `*<parent>_<field>`.
    for field in [
        "Click",
        "Held",
        "Blocked",
        "GroundNext",
        "CollisionNext",
        "Forward",
        "Back",
        "Left",
        "Right",
        "ForwardLeft",
        "ForwardRight",
        "BackLeft",
        "BackRight",
        "DefaultInteractions",
        "ReplaceInteractions",
        "RetypeInteractions",
        "ExtrudeInteractions",
        "SurfaceDrawInteractions",
        "FastPlaceInteractions",
    ] {
        let Some(child) = value.get(field).filter(|child| child.is_object()) else {
            continue;
        };
        let key = format!("*{root}_{field}");
        out.push(contained_interaction(key.clone(), source, child.clone()));
        extract_inline_interactions(&key, child, source, out);
    }
    // `ChainingInteraction` uses `CHILD_ASSET_CODEC` arrays/maps for `Next` and
    // `Flags`. Java's `AssetExtraInfo.generateKey()` names the contained assets
    // `*<parent>_Next_<index>` and `*<parent>_Flags_<flag>`. Register them so the
    // encoded chaining references resolve instead of falling back to NOT_FOUND.
    if value.get("Type").and_then(Value::as_str) == Some("Chaining") {
        if let Some(children) = value.get("Next").and_then(Value::as_array) {
            for (index, child) in children.iter().enumerate() {
                if !child.is_object() {
                    continue;
                }
                let key = format!("*{root}_Next_{index}");
                out.push(contained_interaction(key.clone(), source, child.clone()));
                extract_inline_interactions(&key, child, source, out);
            }
        }
        if let Some(flags) = value.get("Flags").and_then(Value::as_object) {
            for (flag, child) in flags {
                if !child.is_object() {
                    continue;
                }
                let key = format!("*{root}_Flags_{flag}");
                out.push(contained_interaction(key.clone(), source, child.clone()));
                extract_inline_interactions(&key, child, source, out);
            }
        }
    }
    // `Charging.Next` is a float-keyed map and `MemoriesCondition.Next` is an
    // int-keyed map. Java registers each inline child as
    // `*<parent>_Next_<key>` (the map key is part of the generated asset key).
    if matches!(
        value.get("Type").and_then(Value::as_str),
        Some("Charging" | "MemoriesCondition")
    ) {
        if let Some(children) = value.get("Next").and_then(Value::as_object) {
            for (map_key, child) in children {
                if !child.is_object() {
                    continue;
                }
                let key = format!("*{root}_Next_{map_key}");
                out.push(contained_interaction(key.clone(), source, child.clone()));
                extract_inline_interactions(&key, child, source, out);
            }
        }
    }
    // Inline root objects (`HitEntity`, `DefaultValue`, `ForkInteractions`,
    // `Forks`, `HitEntityRules.Next`) also contain interaction children. They
    // are not reached by the normal `Interactions` walk because the parent is a
    // root, not an interaction, so walk their children from the generated root
    // key.
    for field in ["HitEntity", "DefaultValue", "ForkInteractions"] {
        let Some(child) = value.get(field).filter(|child| child.is_object()) else {
            continue;
        };
        let key = format!("*{root}_{field}");
        extract_inline_interactions(&key, child, source, out);
    }
    if let Some(rules) = value.get("HitEntityRules").and_then(Value::as_array) {
        for (index, rule) in rules.iter().enumerate() {
            let Some(child) = rule.get("Next").filter(|child| child.is_object()) else {
                continue;
            };
            let key = format!("*{root}_HitEntityRules_{index}_Next");
            extract_inline_interactions(&key, child, source, out);
        }
    }
    if let Some(forks) = value.get("Forks").and_then(Value::as_object) {
        for (fork, child) in forks {
            if !child.is_object() {
                continue;
            }
            let key = format!("*{root}_Forks_{fork}");
            extract_inline_interactions(&key, child, source, out);
        }
    }
    // Java's `CHILD_ASSET_CODEC_ARRAY` registers every inline element of an
    // `Interactions` array as a contained asset at any nesting depth. Without
    // these ids the encoder falls back to `NOT_FOUND` and the client cannot
    // resolve the chain.
    let Some(children) = value.get("Interactions").and_then(Value::as_array) else {
        return;
    };
    for (index, child) in children.iter().enumerate() {
        if !child.is_object() {
            continue;
        }
        let key = format!("*{root}_Interactions_{index}");
        out.push(contained_interaction(key.clone(), source, child.clone()));
        extract_inline_interactions(&key, child, source, out);
    }
}

fn contained_interaction(key: String, source: &str, value: Value) -> RawAsset {
    RawAsset {
        key,
        parent: value
            .get("Parent")
            .and_then(Value::as_str)
            .map(str::to_string),
        container_item: None,
        source: source.to_string(),
        preloaded: false,
        value,
    }
}

/// Load `MusicContainer` files plus the inline child containers Java registers
/// from `Children`, `Layers[].Container`, `AmbienceFX.MusicContainer` and
/// `Stinger.MusicContainer`.
fn load_music_containers(pack: &AssetPack) -> Result<AssetCollection<Value>, AssetError> {
    let mut preloaded = preloaded_assets_with(music_container_preloads());
    let mut loaded: HashSet<String> = preloaded
        .iter()
        .map(|asset| asset.key.to_ascii_lowercase())
        .collect();
    let files = read_store_files(pack, MUSIC_CONTAINER.path)?;
    let files = apply_preload_replacements(&mut preloaded, files);
    let mut raw = files;
    raw.extend(load_contained_music_containers(pack)?);
    let ordered = assign_phase(
        raw,
        &mut loaded,
        MissingParentPolicy::Error,
        MUSIC_CONTAINER.name,
    )?;
    let mut all = preloaded;
    all.extend(ordered);
    let resolved = resolve_assets(all, MUSIC_CONTAINER.name, MergeHook::Shallow)?;
    let records = resolved
        .into_iter()
        .enumerate()
        .map(|(index, asset)| {
            let id = i32::try_from(index).map_err(|_| AssetError::InvalidAsset {
                store: MUSIC_CONTAINER.name.to_string(),
                key: asset.raw.key.clone(),
                message: "asset id exceeds i32".to_string(),
            })?;
            Ok(AssetRecord {
                key: asset.raw.key,
                id: Some(id),
                parent: asset.raw.parent,
                source: asset.raw.source,
                preloaded: asset.raw.preloaded,
                value: asset.merged,
            })
        })
        .collect::<Result<Vec<_>, AssetError>>()?;
    AssetCollection::new(MUSIC_CONTAINER.name, records)
}

fn load_contained_music_containers(pack: &AssetPack) -> Result<Vec<RawAsset>, AssetError> {
    let mut out = Vec::new();
    for asset in read_store_files(pack, MUSIC_CONTAINER.path)? {
        extract_music_container_children(&asset.key, &asset.value, &asset.source, &mut out);
    }
    for (path, root) in [(AMBIENCE_FX.path, ""), ("Server/Audio/Stingers", "")] {
        let _ = root;
        for asset in read_store_files(pack, path)? {
            if let Some(value) = asset
                .value
                .get("MusicContainer")
                .filter(|value| value.is_object())
            {
                out.push(contained_music_container(
                    format!("*{}_MusicContainer", asset.key),
                    &asset.source,
                    value.clone(),
                ));
                extract_music_container_children(
                    &format!("*{}_MusicContainer", asset.key),
                    value,
                    &asset.source,
                    &mut out,
                );
            }
        }
    }
    Ok(out)
}

fn extract_music_container_children(
    root: &str,
    value: &Value,
    source: &str,
    out: &mut Vec<RawAsset>,
) {
    let Some(object) = value.as_object() else {
        return;
    };
    if let Some(children) = object.get("Children").and_then(Value::as_array) {
        for (index, child) in children.iter().enumerate() {
            if !child.is_object() {
                continue;
            }
            let key = format!("*{root}_Children_{index}");
            out.push(contained_music_container(
                key.clone(),
                source,
                child.clone(),
            ));
            extract_music_container_children(&key, child, source, out);
        }
    }
    if let Some(layers) = object.get("Layers").and_then(Value::as_array) {
        for (index, layer) in layers.iter().enumerate() {
            let Some(container) = layer.get("Container").filter(|value| value.is_object()) else {
                continue;
            };
            let key = format!("*{root}_Layers_{index}_Container");
            out.push(contained_music_container(
                key.clone(),
                source,
                container.clone(),
            ));
            extract_music_container_children(&key, container, source, out);
        }
    }
}

fn contained_music_container(key: String, source: &str, value: Value) -> RawAsset {
    RawAsset {
        key,
        parent: value
            .get("Parent")
            .and_then(Value::as_str)
            .map(str::to_string),
        container_item: None,
        source: source.to_string(),
        preloaded: false,
        value,
    }
}

fn load_indexed_store<T>(
    pack: &AssetPack,
    spec: &StoreSpec,
    preloads: Vec<(&'static str, Value)>,
    parse: fn(&Value) -> Result<T, String>,
) -> Result<AssetCollection<T>, AssetError> {
    load_indexed_store_with(pack, spec, preloads, parse, MergeHook::Shallow)
}

fn load_indexed_store_with<T>(
    pack: &AssetPack,
    spec: &StoreSpec,
    preloads: Vec<(&'static str, Value)>,
    parse: fn(&Value) -> Result<T, String>,
    hook: MergeHook,
) -> Result<AssetCollection<T>, AssetError> {
    let mut preloaded = preloaded_assets_with(preloads);
    let mut loaded: HashSet<String> = preloaded
        .iter()
        .map(|asset| asset.key.to_ascii_lowercase())
        .collect();
    let files = read_store_files(pack, spec.path)?;
    let files = apply_preload_replacements(&mut preloaded, files);
    let ordered = assign_phase(files, &mut loaded, MissingParentPolicy::Error, spec.name)?;
    let mut all = preloaded;
    all.extend(ordered);
    let resolved = resolve_assets(all, spec.name, hook)?;
    let records = resolved
        .into_iter()
        .enumerate()
        .map(|(index, asset)| {
            let id = i32::try_from(index).map_err(|_| AssetError::InvalidAsset {
                store: spec.name.to_string(),
                key: asset.raw.key.clone(),
                message: "asset id exceeds i32".to_string(),
            })?;
            let value = parse(&asset.merged).map_err(|message| AssetError::InvalidAsset {
                store: spec.name.to_string(),
                key: asset.raw.key.clone(),
                message,
            })?;
            Ok(AssetRecord {
                key: asset.raw.key,
                id: Some(id),
                parent: asset.raw.parent,
                source: asset.raw.source,
                preloaded: asset.raw.preloaded,
                value,
            })
        })
        .collect::<Result<Vec<_>, AssetError>>()?;
    AssetCollection::new(spec.name, records)
}

/// Load an indexed store whose files use a non-`.json` extension.
fn load_indexed_store_extension(
    pack: &AssetPack,
    spec: &StoreSpec,
    extension: &str,
) -> Result<AssetCollection<Value>, AssetError> {
    let files = read_store_files_extension(pack, spec.path, extension)?;
    let mut loaded: HashSet<String> = HashSet::new();
    let ordered = assign_phase(files, &mut loaded, MissingParentPolicy::Error, spec.name)?;
    let resolved = resolve_assets(ordered, spec.name, MergeHook::Shallow)?;
    let records = resolved
        .into_iter()
        .enumerate()
        .map(|(index, asset)| {
            let id = i32::try_from(index).map_err(|_| AssetError::InvalidAsset {
                store: spec.name.to_string(),
                key: asset.raw.key.clone(),
                message: "asset id exceeds i32".to_string(),
            })?;
            Ok(AssetRecord {
                key: asset.raw.key,
                id: Some(id),
                parent: asset.raw.parent,
                source: asset.raw.source,
                preloaded: asset.raw.preloaded,
                value: asset.merged,
            })
        })
        .collect::<Result<Vec<_>, AssetError>>()?;
    AssetCollection::new(spec.name, records)
}

fn read_store_files_extension(
    pack: &AssetPack,
    path: &str,
    extension: &str,
) -> Result<Vec<RawAsset>, AssetError> {
    let prefix = format!("{path}/");
    let suffix = format!(".{extension}");
    let mut files: Vec<String> = pack
        .list_in_storage_order()?
        .into_iter()
        .filter(|file| file.starts_with(&prefix) && file.ends_with(&suffix))
        .collect();
    files.reverse();
    let contents = pack.read_many(&files)?;
    let mut assets = Vec::with_capacity(files.len());
    for (path, bytes) in files.into_iter().zip(contents) {
        let key = path
            .rsplit('/')
            .next()
            .unwrap_or(&path)
            .strip_suffix(&suffix)
            .unwrap_or(&path)
            .to_string();
        let value: Value = serde_json::from_slice(&bytes).map_err(|source| AssetError::Json {
            key: path.clone(),
            source,
        })?;
        let parent = value
            .get("Parent")
            .and_then(Value::as_str)
            .map(str::to_string);
        assets.push(RawAsset {
            key,
            parent,
            container_item: None,
            source: path,
            preloaded: false,
            value,
        });
    }
    Ok(assets)
}

/// Load a `DefaultAssetMap` store with a typed decoder.
fn load_keyed_store<T>(
    pack: &AssetPack,
    spec: &StoreSpec,
    parse: fn(&Value) -> Result<T, String>,
) -> Result<AssetCollection<T>, AssetError> {
    let mut loaded: HashSet<String> = HashSet::new();
    let files = read_store_files(pack, spec.path)?;
    let ordered = assign_phase(files, &mut loaded, MissingParentPolicy::Error, spec.name)?;
    let resolved = resolve_assets(ordered, spec.name, MergeHook::Shallow)?;
    let records = resolved
        .into_iter()
        .map(|asset| {
            let value = parse(&asset.merged).map_err(|message| AssetError::InvalidAsset {
                store: spec.name.to_string(),
                key: asset.raw.key.clone(),
                message,
            })?;
            Ok(AssetRecord {
                key: asset.raw.key,
                id: None,
                parent: asset.raw.parent,
                source: asset.raw.source,
                preloaded: asset.raw.preloaded,
                value,
            })
        })
        .collect::<Result<Vec<_>, AssetError>>()?;
    AssetCollection::new(spec.name, records)
}

fn load_default_store(
    pack: &AssetPack,
    spec: &StoreSpec,
    preloads: Vec<(&'static str, Value)>,
) -> Result<AssetCollection<Value>, AssetError> {
    load_default_store_with(pack, spec, preloads, MergeHook::Shallow)
}

/// Load a `DefaultAssetMap` store with an explicit parent merge rule.
fn load_default_store_with(
    pack: &AssetPack,
    spec: &StoreSpec,
    preloads: Vec<(&'static str, Value)>,
    hook: MergeHook,
) -> Result<AssetCollection<Value>, AssetError> {
    let mut preloaded = preloaded_assets_with(preloads);
    let mut loaded: HashSet<String> = preloaded
        .iter()
        .map(|asset| asset.key.to_ascii_lowercase())
        .collect();
    let files = read_store_files(pack, spec.path)?;
    let files = apply_preload_replacements(&mut preloaded, files);
    let ordered = assign_phase(files, &mut loaded, MissingParentPolicy::Error, spec.name)?;
    let mut all = preloaded;
    all.extend(ordered);
    let resolved = resolve_assets(all, spec.name, hook)?;
    let records = resolved
        .into_iter()
        .map(|asset| AssetRecord {
            key: asset.raw.key,
            id: None,
            parent: asset.raw.parent,
            source: asset.raw.source,
            preloaded: asset.raw.preloaded,
            value: asset.merged,
        })
        .collect();
    AssetCollection::new(spec.name, records)
}

/// Load `ItemPlayerAnimations` files plus the assets contained in items.
fn load_item_player_animations(
    pack: &AssetPack,
    contained: &[RawAsset],
) -> Result<AssetCollection<Value>, AssetError> {
    let spec = &ITEM_PLAYER_ANIMATIONS;
    let mut loaded: HashSet<String> = HashSet::new();
    let files = read_store_files(pack, spec.path)?;
    let ordered = assign_phase(files, &mut loaded, MissingParentPolicy::Error, spec.name)?;
    let mut all = ordered;
    let contained = assign_phase(
        contained.to_vec(),
        &mut loaded,
        MissingParentPolicy::Error,
        spec.name,
    )?;
    all.extend(contained);

    let resolved = resolve_assets(
        all,
        spec.name,
        MergeHook::Custom(merge_item_player_animations),
    )?;
    let records = resolved
        .into_iter()
        .map(|asset| AssetRecord {
            key: asset.raw.key,
            id: None,
            parent: asset.raw.parent,
            source: asset.raw.source,
            preloaded: asset.raw.preloaded,
            value: asset.merged,
        })
        .collect();
    AssetCollection::new(spec.name, records)
}

/// Java `ItemPlayerAnimations.CODEC` inherits every field wholesale except
/// `Animations`, which is `MapUtil.combineUnmodifiable(parent, child)`.
fn merge_item_player_animations(parent: &mut Value, child: Value) {
    let combined = match (parent.get("Animations"), child.get("Animations")) {
        (Some(Value::Object(parent_animations)), Some(Value::Object(child_animations))) => {
            let mut animations = parent_animations.clone();
            animations.extend(child_animations.clone());
            Some(Value::Object(animations))
        }
        _ => None,
    };
    let mut merged = crate::parent::merge_shallow(parent.clone(), child);
    if let (Some(animations), Value::Object(object)) = (combined, &mut merged) {
        object.insert("Animations".to_string(), animations);
    }
    *parent = merged;
}

/// Java loads code-defined preload assets first and then lets a pack file with
/// the same (case-insensitive) key replace the asset value at the reserved
/// index. The key spelling of the preload is retained by the case-insensitive
/// map; the asset's own id comes from the file name.
fn apply_preload_replacements(preloaded: &mut [RawAsset], files: Vec<RawAsset>) -> Vec<RawAsset> {
    let mut positions: HashMap<String, usize> = preloaded
        .iter()
        .enumerate()
        .map(|(index, asset)| (asset.key.to_ascii_lowercase(), index))
        .collect();
    let mut remaining = Vec::with_capacity(files.len());
    for file in files {
        if let Some(index) = positions.remove(&file.key.to_ascii_lowercase()) {
            let slot = &mut preloaded[index];
            slot.parent = file.parent;
            slot.source = file.source;
            slot.preloaded = false;
            slot.value = file.value;
        } else {
            remaining.push(file);
        }
    }
    remaining
}

fn preloaded_assets_with(preloads: Vec<(&'static str, Value)>) -> Vec<RawAsset> {
    preloads
        .into_iter()
        .map(|(key, value)| RawAsset {
            key: key.to_string(),
            parent: None,
            container_item: None,
            source: "<preloaded>".to_string(),
            preloaded: true,
            value,
        })
        .collect()
}

/// Java `ConcurrentHashMap` spread hash.
fn chm_hash(key: &str) -> u32 {
    let mut hash: i32 = 0;
    for unit in key.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    let hash = hash as u32;
    hash ^ (hash >> 16)
}

/// Emulate Java `ConcurrentHashMap` insertion and resizing to obtain the
/// `entrySet()` iteration order Java uses for `waitingForParent`.
///
/// The table starts at 16 bins, appends new nodes to a bin's tail, and doubles
/// at 75% occupancy. `transfer` builds the split lists by *prepending* every
/// node before the final same-bit run, so a resize reverses part of each bin.
/// Reproducing that detail is what makes the two colliding `AudioCategory`
/// keys (`AudioCat_Shield`, `AudioCat_NPC_Spirit_Root`) line up with Java.
fn chm_iteration_order(keys: &[&str]) -> Vec<usize> {
    let hashes: Vec<u32> = keys.iter().map(|key| chm_hash(key)).collect();
    let mut capacity = 16usize;
    let mut bins: Vec<Vec<usize>> = vec![Vec::new(); capacity];
    let mut size = 0usize;

    for (index, hash) in hashes.iter().enumerate() {
        let slot = (*hash as usize) & (capacity - 1);
        bins[slot].push(index);
        size += 1;
        while size > capacity - capacity / 4 {
            let next_capacity = capacity << 1;
            let mut next: Vec<Vec<usize>> = vec![Vec::new(); next_capacity];
            for (slot, bin) in bins.iter().enumerate() {
                if bin.is_empty() {
                    continue;
                }
                let mask = capacity;
                let mut run_bit = hashes[bin[0]] & mask as u32;
                let mut last_run = 0usize;
                for (position, node) in bin.iter().enumerate().skip(1) {
                    let bit = hashes[*node] & mask as u32;
                    if bit != run_bit {
                        run_bit = bit;
                        last_run = position;
                    }
                }
                let mut low_list = Vec::new();
                let mut high_list = Vec::new();
                for node in &bin[..last_run] {
                    if hashes[*node] & mask as u32 == 0 {
                        low_list.push(*node);
                    } else {
                        high_list.push(*node);
                    }
                }
                low_list.reverse();
                high_list.reverse();
                if run_bit == 0 {
                    low_list.extend_from_slice(&bin[last_run..]);
                } else {
                    high_list.extend_from_slice(&bin[last_run..]);
                }
                next[slot] = low_list;
                next[slot + capacity] = high_list;
            }
            bins = next;
            capacity = next_capacity;
        }
    }

    bins.into_iter().flatten().collect()
}

/// Apply the Java `loadedAssets` / `waitingForParent` two-phase commit order.
fn assign_phase(
    raw: Vec<RawAsset>,
    loaded: &mut HashSet<String>,
    policy: MissingParentPolicy,
    store: &str,
) -> Result<Vec<RawAsset>, AssetError> {
    let mut ordered = Vec::with_capacity(raw.len());
    let mut waiting = Vec::new();
    let mut seen = HashSet::new();

    for asset in raw {
        let key = asset.key.to_ascii_lowercase();
        if !seen.insert(key.clone()) || loaded.contains(&key) {
            continue;
        }
        if asset.parent.is_none() {
            loaded.insert(key);
            ordered.push(asset);
        } else {
            waiting.push(asset);
        }
    }

    let keys: Vec<&str> = waiting.iter().map(|asset| asset.key.as_str()).collect();
    let rank: HashMap<String, usize> = chm_iteration_order(&keys)
        .into_iter()
        .enumerate()
        .map(|(position, index)| (waiting[index].key.to_ascii_lowercase(), position))
        .collect();
    while !waiting.is_empty() {
        let mut ready = Vec::new();
        for (index, asset) in waiting.iter().enumerate() {
            if asset
                .parent
                .as_ref()
                .is_some_and(|parent| loaded.contains(&parent.to_ascii_lowercase()))
            {
                ready.push(index);
            }
        }

        if ready.is_empty() {
            match policy {
                MissingParentPolicy::Error => {
                    let asset = &waiting[0];
                    return Err(AssetError::MissingAssetParent {
                        store: store.to_string(),
                        key: asset.key.clone(),
                        parent: asset.parent.clone().unwrap_or_default(),
                    });
                }
                MissingParentPolicy::Drop => break,
            }
        }

        // Java iterates ConcurrentHashMap bins in ascending slot order and the
        // nodes inside one bin in the order the table holds them (including the
        // partial reversal caused by resizes).
        let mut order: Vec<usize> = ready;
        order.sort_unstable_by_key(|index| {
            rank.get(&waiting[*index].key.to_ascii_lowercase())
                .copied()
                .unwrap_or(usize::MAX)
        });

        let mut keep = vec![true; waiting.len()];
        for index in order {
            let asset = &waiting[index];
            loaded.insert(asset.key.to_ascii_lowercase());
            ordered.push(asset.clone());
            keep[index] = false;
        }
        waiting = waiting
            .into_iter()
            .enumerate()
            .filter_map(|(index, asset)| keep[index].then_some(asset))
            .collect();
    }

    Ok(ordered)
}

fn resolve_assets(
    raw: Vec<RawAsset>,
    store: &str,
    hook: MergeHook,
) -> Result<Vec<LoadedAsset>, AssetError> {
    let mut values = HashMap::with_capacity(raw.len());
    for asset in &raw {
        let mut value = asset.value.clone();
        // The parent may come from the containing item (Java's
        // `INHERIT_ID_AND_PARENT` mode) rather than from the block's own JSON.
        // Annotate the provider document so the shared resolver follows it.
        if let (Some(parent), Value::Object(object)) = (&asset.parent, &mut value) {
            object
                .entry("Parent")
                .or_insert_with(|| Value::String(parent.clone()));
        }
        values
            .entry(asset.key.to_ascii_lowercase())
            .or_insert(value);
    }
    let provider = ValueProvider { values: &values };
    let resolver = ParentResolver::with_hook(&provider, hook);

    raw.into_iter()
        .map(|asset| {
            let merged =
                resolver
                    .resolve(&asset.key)
                    .map_err(|error| AssetError::InvalidAsset {
                        store: store.to_string(),
                        key: asset.key.clone(),
                        message: error.to_string(),
                    })?;
            Ok(LoadedAsset { raw: asset, merged })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Store specific loading and typed decoding
// ---------------------------------------------------------------------------

/// The result of loading `Item`, including the contained assets Java
/// registers while decoding items.
struct ItemLoad {
    items: AssetCollection<Value>,
    local: HashMap<String, Value>,
    contained_block_types: Vec<RawAsset>,
    contained_animations: Vec<RawAsset>,
}

fn load_items(pack: &AssetPack) -> Result<ItemLoad, AssetError> {
    let preloaded = preloaded_assets_with(item_preloads());
    let mut loaded: HashSet<String> = preloaded
        .iter()
        .map(|asset| asset.key.to_ascii_lowercase())
        .collect();
    let files = read_store_files(pack, ITEM.path)?;
    let ordered = assign_phase(files, &mut loaded, MissingParentPolicy::Error, ITEM.name)?;

    let mut all = preloaded;
    all.extend(ordered);

    // Contained item states (`State` entries) are loaded as their own assets by
    // Java's `ContainedAssetCodec` (`*<item>_State_<name>`). They may contain
    // their own block types and nested states, so expand them before resolving
    // parents and extracting blocks.
    let mut contained_block_types = Vec::new();
    let mut state_items = Vec::new();
    for asset in &all {
        extract_item_state_assets(
            &asset.value,
            &asset.key,
            &asset.source,
            &mut state_items,
            &mut contained_block_types,
        );
    }
    all.extend(state_items);

    for asset in &all {
        extract_item_block_types(
            &asset.value,
            &asset.key,
            None,
            &asset.key,
            &asset.source,
            &mut contained_block_types,
        );
    }

    // Contained animation assets are registered against the containing item
    // asset (`*<item>_PlayerAnimationsId`). Interaction-owned containment is
    // part of the Interaction store, which this registry does not load.
    let mut contained_animations = Vec::new();
    for asset in &all {
        extract_item_player_animations(asset, &mut contained_animations);
    }

    // Keep the pre-resolution documents: `Item.Quality` is a plain `append`
    // codec in Java (not inherited), and contained animation ids use the key of
    // the document that defines them.
    let local = all
        .iter()
        .map(|asset| (asset.key.to_ascii_lowercase(), asset.value.clone()))
        .collect();

    // Item fields are nested `BuilderCodec` objects whose inherited fields are
    // filled from the parent object (e.g. `TranslationProperties.Description`),
    // so item parents merge recursively while arrays are replaced.
    let resolved = resolve_assets(all, ITEM.name, MergeHook::Replace)?;
    let records = resolved
        .into_iter()
        .map(|asset| AssetRecord {
            key: asset.raw.key,
            id: None,
            parent: asset.raw.parent,
            source: asset.raw.source,
            preloaded: asset.raw.preloaded,
            value: asset.merged,
        })
        .collect();
    let items = AssetCollection::new(ITEM.name, records)?;

    Ok(ItemLoad {
        items,
        local,
        contained_block_types,
        contained_animations,
    })
}

/// Register the `ItemPlayerAnimations` object contained in an item or item
/// state. Java's `ContainedAssetCodec` generates `*<container>_<field>`.
fn extract_item_player_animations(asset: &RawAsset, out: &mut Vec<RawAsset>) {
    let Some(Value::Object(object)) = asset.value.get("PlayerAnimationsId") else {
        return;
    };
    out.push(RawAsset {
        key: format!("*{}_PlayerAnimationsId", asset.key),
        parent: object
            .get("Parent")
            .and_then(Value::as_str)
            .map(str::to_string),
        container_item: Some(asset.key.clone()),
        source: asset.source.clone(),
        preloaded: false,
        value: Value::Object(object.clone()),
    });
}

/// Expand a `State` map into Java's contained item assets.
fn extract_item_state_assets(
    item: &Value,
    key: &str,
    source: &str,
    items: &mut Vec<RawAsset>,
    blocks: &mut Vec<RawAsset>,
) {
    let Some(states) = item.get("State").and_then(Value::as_object) else {
        return;
    };
    for (state, value) in states {
        if !value.is_object() {
            continue;
        }
        let state_key = format!("*{key}_State_{state}");
        items.push(RawAsset {
            key: state_key.clone(),
            parent: Some(key.to_string()),
            container_item: None,
            source: source.to_string(),
            preloaded: false,
            value: value.clone(),
        });
        extract_item_block_types(value, &state_key, Some(key), &state_key, source, blocks);
        extract_item_state_assets(value, &state_key, source, items, blocks);
    }
}

fn load_block_types(
    pack: &AssetPack,
    contained: Vec<RawAsset>,
) -> Result<AssetCollection<BlockTypeAsset>, AssetError> {
    let preloaded = preloaded_assets_with(block_type_preloads());
    let mut loaded: HashSet<String> = preloaded
        .iter()
        .map(|asset| asset.key.to_ascii_lowercase())
        .collect();
    let files = read_store_files(pack, BLOCK_TYPE.path)?;
    let ordered = assign_phase(
        files,
        &mut loaded,
        MissingParentPolicy::Error,
        BLOCK_TYPE.name,
    )?;

    let mut all = preloaded;
    all.extend(ordered);

    // A contained block type inherits the item key as its parent only when that
    // key is itself a block type. Java explicitly falls back to a standalone
    // asset for the other case (the injected item parent is not a block key).
    let mut known: HashSet<String> = all
        .iter()
        .map(|asset| asset.key.to_ascii_lowercase())
        .collect();
    known.extend(contained.iter().map(|asset| asset.key.to_ascii_lowercase()));
    let contained: Vec<RawAsset> = contained
        .into_iter()
        .map(|mut asset| {
            if asset
                .parent
                .as_ref()
                .is_some_and(|parent| !known.contains(&parent.to_ascii_lowercase()))
            {
                asset.parent = None;
            }
            asset
        })
        .collect();

    let contained = assign_phase(
        contained,
        &mut loaded,
        MissingParentPolicy::Drop,
        BLOCK_TYPE.name,
    )?;
    all.extend(contained);

    let resolved = resolve_assets(all, BLOCK_TYPE.name, MergeHook::Shallow)?;
    let records = resolved
        .into_iter()
        .enumerate()
        .map(|(index, asset)| {
            let id = i32::try_from(index).map_err(|_| AssetError::InvalidAsset {
                store: BLOCK_TYPE.name.to_string(),
                key: asset.raw.key.clone(),
                message: "asset id exceeds i32".to_string(),
            })?;
            let value =
                parse_block_type(&asset.merged).map_err(|message| AssetError::InvalidAsset {
                    store: BLOCK_TYPE.name.to_string(),
                    key: asset.raw.key.clone(),
                    message,
                })?;
            Ok(AssetRecord {
                key: asset.raw.key,
                id: Some(id),
                parent: asset.raw.parent,
                source: asset.raw.source,
                preloaded: asset.raw.preloaded,
                value: BlockTypeAsset {
                    container_item: asset.raw.container_item,
                    ..value
                },
            })
        })
        .collect::<Result<Vec<_>, AssetError>>()?;
    AssetCollection::new(BLOCK_TYPE.name, records)
}

/// Extract the `BlockType` contained in an item, plus its nested state block
/// types and item-state block types. Keys follow Java `AssetExtraInfo`: a
/// contained asset key is `*<container>_<path>` and each nesting level adds a
/// leading `*`.
fn extract_item_block_types(
    item: &Value,
    key: &str,
    inherited_parent: Option<&str>,
    container_item: &str,
    source: &str,
    out: &mut Vec<RawAsset>,
) {
    let item_parent = item
        .get("Parent")
        .and_then(Value::as_str)
        .or(inherited_parent);

    if let Some(block_type) = item.get("BlockType").filter(|value| value.is_object()) {
        let parent = block_type
            .get("Parent")
            .and_then(Value::as_str)
            .or(item_parent)
            .map(str::to_string);
        out.push(RawAsset {
            key: key.to_string(),
            parent,
            container_item: Some(container_item.to_string()),
            source: source.to_string(),
            preloaded: false,
            value: block_type.clone(),
        });
        extract_block_type_definitions(block_type, key, container_item, source, out);
    }
}

fn extract_block_type_definitions(
    block_type: &Value,
    key: &str,
    container_item: &str,
    source: &str,
    out: &mut Vec<RawAsset>,
) {
    let Some(definitions) = block_type
        .get("State")
        .and_then(|state| state.get("Definitions"))
        .and_then(Value::as_object)
    else {
        return;
    };
    for (definition, value) in definitions {
        // A string is a reference to an existing block type, not a new asset.
        if !value.is_object() {
            continue;
        }
        let definition_key = format!("*{key}_State_Definitions_{definition}");
        let parent = value
            .get("Parent")
            .and_then(Value::as_str)
            .unwrap_or(key)
            .to_string();
        out.push(RawAsset {
            key: definition_key.clone(),
            parent: Some(parent),
            container_item: Some(container_item.to_string()),
            source: source.to_string(),
            preloaded: false,
            value: value.clone(),
        });
        extract_block_type_definitions(value, &definition_key, container_item, source, out);
    }
}

// ---------------------------------------------------------------------------
// TagPattern loading and containment extraction
// ---------------------------------------------------------------------------

fn load_tag_patterns(pack: &AssetPack) -> Result<AssetCollection<TagPatternAsset>, AssetError> {
    // Java loads the file-backed TagPatterns first (reverse zip order), then
    // the patterns contained in Fluid, AmbienceFX, MusicTransition and
    // BlockType/Item documents. The order matters: ids are assigned in load
    // order and the committed golden ids follow it.
    let mut raw = read_store_files(pack, TAG_PATTERN_STORE.path)?;
    raw.extend(load_contained_tag_patterns(pack)?);

    let records = raw
        .into_iter()
        .enumerate()
        .map(|(index, asset)| {
            let id = i32::try_from(index).map_err(|_| AssetError::InvalidAsset {
                store: TAG_PATTERN_STORE.name.to_string(),
                key: asset.key.clone(),
                message: "asset id exceeds i32".to_string(),
            })?;
            let pattern =
                parse_tag_pattern(&asset.value).map_err(|message| AssetError::InvalidAsset {
                    store: TAG_PATTERN_STORE.name.to_string(),
                    key: asset.key.clone(),
                    message,
                })?;
            Ok(AssetRecord {
                key: asset.key,
                id: Some(id),
                parent: asset.parent,
                source: asset.source,
                preloaded: asset.preloaded,
                value: TagPatternAsset {
                    pattern,
                    json: asset.value,
                },
            })
        })
        .collect::<Result<Vec<_>, AssetError>>()?;
    AssetCollection::new(TAG_PATTERN_STORE.name, records)
}

fn load_contained_tag_patterns(pack: &AssetPack) -> Result<Vec<RawAsset>, AssetError> {
    let mut out = Vec::new();
    // Build 299 Java store load order loads AmbienceFX before Fluid
    // (the 55-store HashMap order), so AmbienceFX's contained patterns receive
    // the earlier ids and Fluid's `Fire_Ticker` patterns follow them.
    out.extend(load_ambiencefx_tag_patterns(pack)?);
    out.extend(load_fluid_tag_patterns(pack)?);
    out.extend(load_store_tag_patterns(pack, MUSIC_TRANSITION_PATH)?);
    // ConnectedBlockTagShape lives inside BlockType documents, including the
    // block types contained in item documents.
    out.extend(load_store_tag_patterns(pack, BLOCK_TYPE.path)?);
    out.extend(load_store_tag_patterns(pack, ITEM.path)?);
    Ok(out)
}

fn load_fluid_tag_patterns(pack: &AssetPack) -> Result<Vec<RawAsset>, AssetError> {
    let mut groups = Vec::new();
    for asset in read_store_files(pack, FLUID.path)? {
        let mut patterns = Vec::new();
        extract_fluid_tag_patterns(&asset.key, &asset.value, &asset.source, &mut patterns);
        if !patterns.is_empty() {
            groups.push((asset.key, patterns));
        }
    }
    Ok(flatten_java_hash_map(groups))
}

fn extract_fluid_tag_patterns(key: &str, value: &Value, source: &str, out: &mut Vec<RawAsset>) {
    let Some(ticker) = value.get("Ticker").and_then(Value::as_object) else {
        return;
    };
    // Only `FireFluidTicker` declares the `TagPattern` child codec.
    if ticker.get("Type").and_then(Value::as_str) != Some("Fire") {
        return;
    }
    let Some(flammability) = ticker.get("Flammability").and_then(Value::as_array) else {
        return;
    };
    for (index, entry) in flammability.iter().enumerate() {
        let Some(pattern) = entry.get("TagPattern").filter(|value| value.is_object()) else {
            continue;
        };
        out.push(contained_tag_pattern(
            format!("*{key}_Ticker_Flammability_{index}_TagPattern"),
            source,
            pattern.clone(),
        ));
    }
}

fn load_ambiencefx_tag_patterns(pack: &AssetPack) -> Result<Vec<RawAsset>, AssetError> {
    let prefix = format!("{AMBIENCE_FX_PATH}/");
    let files: Vec<String> = pack
        .list_in_storage_order()?
        .into_iter()
        .filter(|file| file.starts_with(&prefix) && file.ends_with(".json"))
        .collect();
    let contents = pack.read_many(&files)?;

    let mut groups = Vec::new();
    for (path, bytes) in files.into_iter().zip(contents) {
        let key = asset_key(&path);
        let value: Value = serde_json::from_slice(&bytes).map_err(|source| AssetError::Json {
            key: path.clone(),
            source,
        })?;
        let mut patterns = Vec::new();
        extract_ambiencefx_tag_patterns(&key, &value, &path, &mut patterns);
        if !patterns.is_empty() {
            groups.push((key, patterns));
        }
    }
    Ok(flatten_java_hash_map(groups))
}

fn extract_ambiencefx_tag_patterns(
    key: &str,
    value: &Value,
    source: &str,
    out: &mut Vec<RawAsset>,
) {
    let Some(conditions) = value.get("Conditions").and_then(Value::as_object) else {
        return;
    };
    // `BuilderCodec` order, not JSON key order.
    for field in [
        "EnvironmentTagPattern",
        "WeatherTagPattern",
        "RoofMaterialTagPattern",
    ] {
        let Some(pattern) = conditions.get(field).filter(|value| value.is_object()) else {
            continue;
        };
        out.push(contained_tag_pattern(
            format!("*{key}_Conditions_{field}"),
            source,
            pattern.clone(),
        ));
    }
}

fn load_store_tag_patterns(pack: &AssetPack, path: &str) -> Result<Vec<RawAsset>, AssetError> {
    let mut groups = Vec::new();
    for asset in read_store_files(pack, path)? {
        let mut patterns = Vec::new();
        let mut child_path = Vec::new();
        walk_tag_patterns(
            &asset.value,
            &asset.key,
            &asset.source,
            &mut child_path,
            &mut patterns,
        );
        if !patterns.is_empty() {
            groups.push((asset.key, patterns));
        }
    }
    Ok(flatten_java_hash_map(groups))
}

fn walk_tag_patterns(
    value: &Value,
    root: &str,
    source: &str,
    path: &mut Vec<String>,
    out: &mut Vec<RawAsset>,
) {
    match value {
        Value::Object(object) => {
            for (name, child) in object {
                path.push(name.clone());
                if name == "TagPattern" && child.is_object() {
                    out.push(contained_tag_pattern(
                        format!("*{root}_{}", path.join("_")),
                        source,
                        child.clone(),
                    ));
                } else {
                    walk_tag_patterns(child, root, source, path, out);
                }
                path.pop();
            }
        }
        Value::Array(values) => {
            for (index, child) in values.iter().enumerate() {
                path.push(index.to_string());
                walk_tag_patterns(child, root, source, path, out);
                path.pop();
            }
        }
        _ => {}
    }
}

fn contained_tag_pattern(key: String, source: &str, value: Value) -> RawAsset {
    RawAsset {
        key,
        parent: None,
        container_item: None,
        source: source.to_string(),
        preloaded: false,
        value,
    }
}

/// Flatten Java `HashMap` groups in the map's iteration order.
///
/// `loadContainedAssets` groups contained assets by parent key in a `HashMap`.
/// The hash map's final iteration order is bucket order, with insertion order
/// preserved inside a bucket (no bucket is treeified at this size).
fn flatten_java_hash_map(mut groups: Vec<(String, Vec<RawAsset>)>) -> Vec<RawAsset> {
    let capacity = java_hash_map_capacity(groups.len());
    let mut order: Vec<(u32, usize)> = groups
        .iter()
        .enumerate()
        .map(|(index, (key, _))| (chm_hash(key) & (capacity - 1), index))
        .collect();
    order.sort_unstable();

    let mut out = Vec::new();
    for (_, index) in order {
        out.append(&mut groups[index].1);
    }
    out
}

fn java_hash_map_capacity(size: usize) -> u32 {
    let mut capacity = 16u32;
    while size > (capacity * 3 / 4) as usize {
        capacity <<= 1;
    }
    capacity
}

pub(crate) fn parse_tag_pattern(value: &Value) -> Result<TagPatternNode, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "TagPattern must be an object".to_string())?;
    let op = object
        .get("Op")
        .and_then(Value::as_str)
        .ok_or_else(|| "TagPattern `Op` must be a string".to_string())?;
    match op {
        "Equals" => {
            let tag = object
                .get("Tag")
                .and_then(Value::as_str)
                .ok_or_else(|| "Equals pattern requires a `Tag` string".to_string())?;
            Ok(TagPatternNode::Equals {
                tag: tag.to_string(),
            })
        }
        "And" | "Or" => {
            let patterns = object
                .get("Patterns")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("{op} pattern requires a `Patterns` array"))?;
            if patterns.is_empty() {
                return Err(format!(
                    "{op} pattern requires a non-empty `Patterns` array"
                ));
            }
            let operands = patterns
                .iter()
                .map(parse_tag_pattern)
                .collect::<Result<Vec<_>, _>>()?;
            if op == "And" {
                Ok(TagPatternNode::And { operands })
            } else {
                Ok(TagPatternNode::Or { operands })
            }
        }
        "Not" => {
            let pattern = object
                .get("Pattern")
                .ok_or_else(|| "Not pattern requires a `Pattern` object".to_string())?;
            Ok(TagPatternNode::Not {
                pattern: Box::new(parse_tag_pattern(pattern)?),
            })
        }
        other => Err(format!("unknown TagPattern `Op` `{other}`")),
    }
}

/// Java `BlockSoundSet` merges the inherited `SoundEvents` map
/// (`MapUtil.combineUnmodifiable`) instead of replacing it wholesale.
/// Java merges `Shapes` maps from parent and child (`appendInherited` with a
/// `MapCodec`), while all other fields follow the shallow asset rule.
fn merge_connected_block_rule_set(parent: &mut Value, child: Value) {
    let Value::Object(mut child) = child else {
        *parent = child;
        return;
    };
    let child_shapes = child.remove("Shapes");
    *parent = merge_shallow(parent.take(), Value::Object(child));
    let Some(child_shapes) = child_shapes else {
        return;
    };
    let Some(parent_object) = parent.as_object_mut() else {
        *parent = child_shapes;
        return;
    };
    let entry = parent_object
        .entry("Shapes")
        .or_insert_with(|| Value::Object(Default::default()));
    match (entry.as_object_mut(), child_shapes) {
        (Some(shapes), Value::Object(child_shapes)) => {
            for (key, value) in child_shapes {
                shapes.insert(key, value);
            }
        }
        (_, child_shapes) => *entry = child_shapes,
    }
}

fn merge_block_sound_set(parent: &mut Value, child: Value) {
    let parent_events = parent
        .get("SoundEvents")
        .and_then(Value::as_object)
        .cloned();
    let child_events = child.get("SoundEvents").and_then(Value::as_object).cloned();
    let merged = crate::parent::merge_shallow(std::mem::take(parent), child);
    *parent = merged;
    if let (Some(mut parent_events), Some(child_events)) = (parent_events, child_events) {
        parent_events.extend(child_events);
        if let Value::Object(object) = parent {
            object.insert("SoundEvents".to_string(), Value::Object(parent_events));
        }
    }
}

/// Java `DamageCause` uses plain `append` fields for everything except
/// `DeathMessageKey`; only that field inherits from `Parent`.
fn merge_damage_cause(parent: &mut Value, child: Value) {
    let inherited_death_message = parent
        .get("DeathMessageKey")
        .and_then(Value::as_str)
        .map(str::to_string);
    *parent = child;
    if let (Some(key), Value::Object(object)) = (inherited_death_message, parent) {
        object
            .entry("DeathMessageKey".to_string())
            .or_insert(Value::String(key));
    }
}

fn parse_key_asset(merged: &Value) -> Result<Value, String> {
    Ok(merged.clone())
}

fn parse_fluid(merged: &Value) -> Result<FluidAsset, String> {
    let max_fluid_level = match merged.get("MaxFluidLevel") {
        None | Some(Value::Null) => 8,
        Some(value) => value
            .as_i64()
            .ok_or_else(|| "MaxFluidLevel must be an integer".to_string())?,
    };
    if !(0..=15).contains(&max_fluid_level) {
        return Err(format!(
            "MaxFluidLevel {max_fluid_level} is outside Java's 0..=15 range"
        ));
    }
    Ok(FluidAsset {
        max_fluid_level: max_fluid_level as i8,
        json: merged.clone(),
    })
}

fn parse_block_type(merged: &Value) -> Result<BlockTypeAsset, String> {
    let draw_type = parse_draw_type(merged.get("DrawType"))?;
    let opacity = parse_opacity(merged.get("Opacity"))?;
    let material = parse_material(merged.get("Material"))?;
    let group = merged.get("Group").and_then(Value::as_str);
    let support = parse_support(merged.get("Support"), material, group)?;
    Ok(BlockTypeAsset {
        draw_type,
        opacity,
        material,
        support,
        container_item: None,
        json: merged.clone(),
    })
}

fn parse_draw_type(value: Option<&Value>) -> Result<DrawType, String> {
    match value {
        None | Some(Value::Null) => Ok(DrawType::Cube),
        Some(Value::String(name)) => match name.as_str() {
            "Empty" => Ok(DrawType::Empty),
            "GizmoCube" => Ok(DrawType::GizmoCube),
            "Cube" => Ok(DrawType::Cube),
            "Model" => Ok(DrawType::Model),
            "CubeWithModel" => Ok(DrawType::CubeWithModel),
            other => Err(format!("unknown DrawType `{other}`")),
        },
        Some(_) => Err("DrawType must be a string".to_string()),
    }
}

fn parse_opacity(value: Option<&Value>) -> Result<Opacity, String> {
    match value {
        None | Some(Value::Null) => Ok(Opacity::Solid),
        Some(Value::String(name)) => match name.as_str() {
            "Solid" => Ok(Opacity::Solid),
            "Semitransparent" => Ok(Opacity::Semitransparent),
            "Cutout" => Ok(Opacity::Cutout),
            "Transparent" => Ok(Opacity::Transparent),
            other => Err(format!("unknown Opacity `{other}`")),
        },
        Some(_) => Err("Opacity must be a string".to_string()),
    }
}

fn parse_material(value: Option<&Value>) -> Result<BlockMaterial, String> {
    match value {
        None | Some(Value::Null) => Ok(BlockMaterial::Empty),
        Some(Value::String(name)) => match name.as_str() {
            "Empty" => Ok(BlockMaterial::Empty),
            "Solid" => Ok(BlockMaterial::Solid),
            other => Err(format!("unknown Material `{other}`")),
        },
        Some(_) => Err("Material must be a string".to_string()),
    }
}

fn parse_support(
    value: Option<&Value>,
    material: BlockMaterial,
    group: Option<&str>,
) -> Result<Option<BlockTypeSupport>, String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        // Java `BlockType.processConfig`: plants require support below unless
        // the block is a technical block.
        if material == BlockMaterial::Empty && group != Some("@Tech") {
            return Ok(Some(BlockTypeSupport {
                faces: vec![FACE_DOWN],
                requirements: vec![SupportRequirement {
                    face: FACE_DOWN,
                    rotate: true,
                }],
            }));
        }
        return Ok(None);
    };
    let Some(map) = value.as_object() else {
        return Err("Support must be an object".to_string());
    };

    let mut faces = Vec::new();
    let mut requirements = Vec::new();
    for (name, entries) in map {
        let expanded =
            Face::expand(name).ok_or_else(|| format!("unknown Support face or alias `{name}`"))?;
        let Some(entries) = entries.as_array() else {
            return Err(format!("Support.{name} must be an array"));
        };
        for face in expanded {
            faces.push(face);
            for entry in entries {
                let rotate = entry.get("Rotate").and_then(Value::as_bool).unwrap_or(true);
                requirements.push(SupportRequirement { face, rotate });
            }
        }
    }

    Ok(Some(BlockTypeSupport {
        faces,
        requirements,
    }))
}

// ---------------------------------------------------------------------------
// Preloaded (code-defined) assets
// ---------------------------------------------------------------------------

fn block_type_preloads() -> Vec<(&'static str, Value)> {
    vec![
        (
            "Empty",
            json!({
                "DrawType": "Empty",
                "Material": "Empty",
                "Opacity": "Transparent",
                "Support": {}
            }),
        ),
        ("Unknown", json!({"DrawType": "Cube", "Material": "Solid"})),
        (
            "Debug_Cube",
            json!({
                "DrawType": "Cube",
                "Material": "Solid",
                "VariantRotation": "Debug",
                "Textures": [{
                    "Up": "BlockTextures/_Debug/Up.png",
                    "Down": "BlockTextures/_Debug/Down.png",
                    "North": "BlockTextures/_Debug/North.png",
                    "South": "BlockTextures/_Debug/South.png",
                    "East": "BlockTextures/_Debug/East.png",
                    "West": "BlockTextures/_Debug/West.png"
                }]
            }),
        ),
        (
            "Debug_Model",
            json!({
                "DrawType": "Model",
                "Material": "Empty",
                "VariantRotation": "Debug",
                "CustomModel": "Blocks/_Debug/Model.blockymodel",
                "CustomModelTexture": [{
                    "Texture": "Blocks/_Debug/Texture.png",
                    "Weight": 1
                }]
            }),
        ),
    ]
}

fn entity_stat_type_preloads() -> Vec<(&'static str, Value)> {
    vec![("Unknown", json!({}))]
}

fn weather_preloads() -> Vec<(&'static str, Value)> {
    vec![("Unknown", json!({}))]
}

fn fluid_preloads() -> Vec<(&'static str, Value)> {
    vec![("Empty", json!({})), ("Unknown", json!({}))]
}

fn block_sound_set_preloads() -> Vec<(&'static str, Value)> {
    vec![("EMPTY", json!({}))]
}

fn fluid_fx_preloads() -> Vec<(&'static str, Value)> {
    vec![("Empty", json!({}))]
}

fn sound_event_preloads() -> Vec<(&'static str, Value)> {
    vec![("EMPTY", json!({}))]
}

fn audio_state_preloads() -> Vec<(&'static str, Value)> {
    vec![("EMPTY", json!({}))]
}

fn music_container_preloads() -> Vec<(&'static str, Value)> {
    vec![("EMPTY", json!({}))]
}

/// Java `MusicTransition.EMPTY_MUSIC_TRANSITION`.
fn music_transition_preloads() -> Vec<(&'static str, Value)> {
    vec![("EMPTY", json!({}))]
}

/// Java `AmbienceFX.EMPTY` (`id = "Empty"`, reserved index 0).
fn ambience_fx_preloads() -> Vec<(&'static str, Value)> {
    vec![("Empty", json!({}))]
}

/// Java `Stinger.EMPTY_STINGER`.
fn stinger_preloads() -> Vec<(&'static str, Value)> {
    vec![("EMPTY", json!({}))]
}

/// Java `ChangeActiveSlotInteraction.DEFAULT_INTERACTION`.
fn interaction_preloads() -> Vec<(&'static str, Value)> {
    vec![("*Change_Active_Slot", json!({"Type": "Simple"}))]
}

/// Java `ChangeActiveSlotInteraction.DEFAULT_ROOT`.
fn root_interaction_preloads() -> Vec<(&'static str, Value)> {
    vec![(
        "*Default_Swap",
        json!({"Interactions": ["*Change_Active_Slot"]}),
    )]
}

/// Java `AudioCategory.PRELOAD_ORDER` (reserved indices 0-5).
fn audio_category_preloads() -> Vec<(&'static str, Value)> {
    vec![
        ("EMPTY", json!({})),
        ("AudioCat_Music", json!({})),
        ("AudioCat_Ambient", json!({})),
        ("AudioCat_SFX", json!({})),
        ("AudioCat_Voice", json!({})),
        ("AudioCat_UI", json!({})),
    ]
}

fn environment_preloads() -> Vec<(&'static str, Value)> {
    vec![("Unknown", json!({"WaterTint": "#0a3355"}))]
}

fn physical_material_preloads() -> Vec<(&'static str, Value)> {
    vec![("EMPTY", json!({}))]
}

fn block_bounding_box_preloads() -> Vec<(&'static str, Value)> {
    vec![(
        "Full",
        json!({
            "Boxes": [{
                "Min": {"X": 0.0, "Y": 0.0, "Z": 0.0},
                "Max": {"X": 1.0, "Y": 1.0, "Z": 1.0}
            }]
        }),
    )]
}

fn item_quality_preloads() -> Vec<(&'static str, Value)> {
    // Java `ItemQuality.DEFAULT_ITEM_QUALITY`.
    vec![(
        "Default",
        json!({
            "QualityValue": -1,
            "ItemTooltipTexture": "UI/ItemQualities/Tooltips/ItemTooltipDefault.png",
            "ItemTooltipArrowTexture": "UI/ItemQualities/Tooltips/ItemTooltipDefaultArrow.png",
            "SlotTexture": "UI/ItemQualities/Slots/SlotDefault.png",
            "BlockSlotTexture": "UI/ItemQualities/Slots/SlotDefault.png",
            "SpecialSlotTexture": "UI/ItemQualities/Slots/SpecialSlotDefault.png",
            "TextColor": "#c9d2dd",
            "LocalizationKey": "server.general.qualities.Default",
            "HideFromSearch": false
        }),
    )]
}

fn item_reticle_preloads() -> Vec<(&'static str, Value)> {
    // Java `ItemReticleConfig.DEFAULT`.
    vec![("Default", json!({"Base": ["UI/Reticles/Default.png"]}))]
}

fn item_preloads() -> Vec<(&'static str, Value)> {
    // Java `Item.UNKNOWN` sets `playerAnimationsId = "Item"`.
    vec![(
        "Unknown",
        json!({
            "Model": "Items/CreativeTools/EditorTool.blockymodel",
            "PlayerAnimationsId": "Item"
        }),
    )]
}
