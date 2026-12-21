//! Golden parity for `UpdateBlockTypes` (40) and `UpdateItems` (54).
//!
//! Block ids are Rust-owned, so the block payload cannot be byte-compared with
//! Java. Instead this test decodes `BlockType.bin` with the generated codec and
//! compares every implemented field by asset key, normalizing the references
//! whose ids are Rust-owned. Item keys are strings, so the same approach covers
//! the item payload.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use hytale_assets::packets::INTERACTION_NOT_FOUND;
use hytale_assets::{AssetPack, AssetRegistry, TagRegistry};
use hytale_protocol::generated::assets::{
    UpdateAbilityKeywords, UpdateAmbienceFX, UpdateAudioCategories, UpdateAudioStates,
    UpdateBeamConfigs, UpdateBlockBreakingDecals, UpdateBlockGroups, UpdateBlockHitboxes,
    UpdateBlockParticleSets, UpdateBlockSets, UpdateBlockSoundSets, UpdateBlockTypes,
    UpdateConnectedBlockRuleSets, UpdateEntityEffects, UpdateEntityStatTypes,
    UpdateEntityUIComponents, UpdateEnvironments, UpdateEqualizerEffects,
    UpdateFieldcraftCategories, UpdateFluidFX, UpdateFluids, UpdateHitboxCollisionConfig,
    UpdateInputActionConfigs, UpdateInteractions, UpdateItemCategories, UpdateItemPlayerAnimations,
    UpdateItemQualities, UpdateItemReticles, UpdateItemSoundSets, UpdateItems, UpdateModelvfxs,
    UpdateMusicContainers, UpdateMusicTransitions, UpdateParticleSpawners, UpdateParticleSystems,
    UpdatePhysicalMaterials, UpdateProjectileConfigs, UpdateRecipes, UpdateRepulsionConfig,
    UpdateResourceTypes, UpdateReverbEffects, UpdateRootInteractions, UpdateSoundEvents,
    UpdateSoundSets, UpdateStingers, UpdateTagPatterns, UpdateTrails, UpdateUnarmedInteractions,
    UpdateWeathers,
};
use hytale_protocol::generated::common::{
    BenchType, BlockNeighbor, BlockParticleEvent, BlockType, ConnectedBlockShape,
    ConnectedBlockUpdateMode, DestinationAlign, FadeCurve, Interaction as ProtocolInteraction,
    InteractionType, MusicContainer as ProtocolMusicContainer, RandomMode,
    RequiredBlockFaceSupport, SyncPoint, UpdateType,
};
use hytale_protocol::generated::wire::{Packet, Wire};
use hytale_protocol::io::Reader;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn assets_available() -> bool {
    if matches!(
        std::env::var("HYTALE_TEST_ASSETS").as_deref(),
        Ok("0" | "false" | "off")
    ) {
        return false;
    }
    repo_root().join("Assets/Assets.zip").is_file()
}

fn load() -> (AssetRegistry, Vec<hytale_assets::AssetPacket>) {
    let pack = AssetPack::open(repo_root().join("Assets/Assets.zip")).expect("open the pack");
    let registry = AssetRegistry::load_phase2(&pack).expect("load phase 2");
    let config = registry.config_assets().expect("encode config assets");
    (registry, config.packets)
}

fn golden<T: Wire>(store: &str) -> T {
    let bytes =
        std::fs::read(repo_root().join(format!("testdata/golden/server/assets/{store}.bin")))
            .expect("read the golden payload");
    T::decode(&mut Reader::new(&bytes)).expect("decode the golden payload")
}

fn normalized_support(
    mut support: Option<BTreeMap<BlockNeighbor, Vec<RequiredBlockFaceSupport>>>,
) -> Option<BTreeMap<BlockNeighbor, Vec<RequiredBlockFaceSupport>>> {
    if let Some(map) = &mut support {
        for entries in map.values_mut() {
            for entry in entries {
                // Block/fluid/tag ids are Rust-owned; the face structure and
                // match flags are the golden-checked part.
                entry.block_type_id = 0;
                entry.fluid_id = 0;
                entry.tag_index = 0;
            }
        }
    }
    support
}

fn packet(packets: &[hytale_assets::AssetPacket], id: u32) -> &hytale_assets::AssetPacket {
    packets
        .iter()
        .find(|packet| packet.id == id)
        .unwrap_or_else(|| panic!("missing config packet {id}"))
}

#[test]
fn config_packets_are_sent_in_dependency_order() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (_, packets) = load();
    let ids: Vec<u32> = packets.iter().map(|packet| packet.id).collect();
    assert_eq!(
        ids,
        vec![
            UpdateBlockHitboxes::ID,
            UpdatePhysicalMaterials::ID,
            UpdateSoundEvents::ID,
            UpdateBlockSoundSets::ID,
            UpdateFluidFX::ID,
            UpdateFluids::ID,
            UpdateEnvironments::ID,
            UpdateTagPatterns::ID,
            UpdateBlockTypes::ID,
            UpdateBlockParticleSets::ID,
            UpdateBlockBreakingDecals::ID,
            UpdateItemSoundSets::ID,
            UpdateItemQualities::ID,
            UpdateItemReticles::ID,
            UpdateItemCategories::ID,
            UpdateItemPlayerAnimations::ID,
            UpdateEntityStatTypes::ID,
            UpdateEntityEffects::ID,
            UpdateProjectileConfigs::ID,
            UpdateWeathers::ID,
            UpdateItems::ID,
            UpdateBlockSets::ID,
            UpdateBlockGroups::ID,
            UpdateTrails::ID,
            UpdateParticleSystems::ID,
            UpdateParticleSpawners::ID,
            UpdateModelvfxs::ID,
            UpdateFieldcraftCategories::ID,
            UpdateResourceTypes::ID,
            UpdateRecipes::ID,
            UpdateAmbienceFX::ID,
            UpdateInteractions::ID,
            UpdateRootInteractions::ID,
            UpdateInputActionConfigs::ID,
            UpdateUnarmedInteractions::ID,
            UpdateEntityUIComponents::ID,
            UpdateHitboxCollisionConfig::ID,
            UpdateRepulsionConfig::ID,
            UpdateSoundSets::ID,
            UpdateAudioCategories::ID,
            UpdateReverbEffects::ID,
            UpdateEqualizerEffects::ID,
            UpdateMusicContainers::ID,
            UpdateAudioStates::ID,
            UpdateConnectedBlockRuleSets::ID,
            UpdateMusicTransitions::ID,
            UpdateStingers::ID,
            UpdateBeamConfigs::ID,
            UpdateAbilityKeywords::ID,
        ]
    );
    assert_eq!(packet(&packets, UpdateTagPatterns::ID).store, "TagPattern");
    assert_eq!(packet(&packets, UpdateBlockTypes::ID).store, "BlockType");
    assert_eq!(packet(&packets, UpdateItems::ID).store, "Item");
}

/// Release clients reject `WorldLoadFinished` unless every one of these asset
/// types was initialized, even for stores this port sends empty.
#[test]
fn release_required_asset_types_are_all_initialized() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (_, packets) = load();
    let ids: BTreeSet<u32> = packets.iter().map(|packet| packet.id).collect();
    for id in [
        UpdateAbilityKeywords::ID,
        UpdateAmbienceFX::ID,
        UpdateAudioCategories::ID,
        UpdateAudioStates::ID,
        UpdateBeamConfigs::ID,
        UpdateBlockSets::ID,
        UpdateConnectedBlockRuleSets::ID,
        UpdateEntityUIComponents::ID,
        UpdateEqualizerEffects::ID,
        UpdateFieldcraftCategories::ID,
        UpdateHitboxCollisionConfig::ID,
        UpdateInputActionConfigs::ID,
        UpdateInteractions::ID,
        UpdateModelvfxs::ID,
        UpdateMusicContainers::ID,
        UpdateMusicTransitions::ID,
        UpdateParticleSpawners::ID,
        UpdateParticleSystems::ID,
        UpdateRecipes::ID,
        UpdateRepulsionConfig::ID,
        UpdateResourceTypes::ID,
        UpdateReverbEffects::ID,
        UpdateRootInteractions::ID,
        UpdateSoundSets::ID,
        UpdateStingers::ID,
        UpdateTrails::ID,
        UpdateUnarmedInteractions::ID,
    ] {
        assert!(ids.contains(&id), "missing required asset type packet {id}");
    }

    // Regression: the release client null-references an empty asset store if
    // its collection is encoded as null. Every required collection must be an
    // explicit empty map/vector.
    let block_sets = UpdateBlockSets::decode(&mut Reader::new(
        &packet(&packets, UpdateBlockSets::ID).payload,
    ))
    .expect("decode UpdateBlockSets");
    assert_eq!(block_sets.r#type, UpdateType::Init);
    assert!(block_sets
        .block_sets
        .as_ref()
        .is_some_and(|sets| !sets.is_empty()));

    let particles = UpdateParticleSystems::decode(&mut Reader::new(
        &packet(&packets, UpdateParticleSystems::ID).payload,
    ))
    .expect("decode UpdateParticleSystems");
    assert!(particles
        .particle_systems
        .as_ref()
        .is_some_and(|systems| !systems.is_empty()));
    assert_eq!(particles.removed_particle_systems, None);

    let recipes = UpdateRecipes::decode(&mut Reader::new(
        &packet(&packets, UpdateRecipes::ID).payload,
    ))
    .expect("decode UpdateRecipes");
    assert!(recipes
        .recipes
        .as_ref()
        .is_some_and(|recipes| !recipes.is_empty()));
    assert_eq!(recipes.removed_recipes, None);

    // Sound events reference AudioCategory/AudioState ids, so those stores
    // must contain the real (preloaded) entries rather than an empty map.
    let categories = UpdateAudioCategories::decode(&mut Reader::new(
        &packet(&packets, UpdateAudioCategories::ID).payload,
    ))
    .expect("decode UpdateAudioCategories");
    let categories = categories.categories.expect("categories");
    assert!(
        categories.contains_key(&0),
        "the EMPTY category preload is missing"
    );
    assert!(categories.len() > 1, "only the preload category was sent");

    let states = UpdateAudioStates::decode(&mut Reader::new(
        &packet(&packets, UpdateAudioStates::ID).payload,
    ))
    .expect("decode UpdateAudioStates");
    let states = states.audio_states.expect("audio states");
    assert!(
        states.contains_key(&0),
        "the EMPTY audio-state preload is missing"
    );
    assert!(states.len() > 1, "only the preload audio state was sent");
}

#[test]
fn block_type_packet_matches_the_java_golden() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();
    let tags = TagRegistry::from_assets(&registry);

    let encoded = packet(&packets, UpdateBlockTypes::ID);
    let decoded =
        UpdateBlockTypes::decode(&mut Reader::new(&encoded.payload)).expect("decode blocks");
    assert!(decoded.update_block_textures);
    assert!(decoded.update_model_textures);
    assert!(decoded.update_models);
    assert!(decoded.update_map_geometry);

    let actual = decoded.block_types.expect("block map");
    assert_eq!(actual.len(), registry.block_types.len());

    let golden: UpdateBlockTypes = golden("BlockType");
    let golden = golden.block_types.expect("golden block map");
    let golden_by_name: BTreeMap<&str, &BlockType> = golden
        .values()
        .filter_map(|block| block.name.as_deref().map(|name| (name, block)))
        .collect();

    let mut checked = 0usize;
    for block in actual.values() {
        let name = block.name.as_deref().expect("block name");
        let Some(expected) = golden_by_name.get(name) else {
            // Rust keeps a few assets the canonical Java dump could not decode.
            continue;
        };
        checked += 1;

        assert_eq!(block.item, expected.item, "{name}: item");
        assert_eq!(
            block.interactions.is_some(),
            expected.interactions.is_some(),
            "{name}: interactions presence"
        );
        assert_eq!(block.unknown, expected.unknown, "{name}: unknown");
        assert_eq!(block.draw_type, expected.draw_type, "{name}: drawType");
        assert_eq!(block.material, expected.material, "{name}: material");
        assert_eq!(block.opacity, expected.opacity, "{name}: opacity");
        assert_eq!(
            block.shader_effect, expected.shader_effect,
            "{name}: shaderEffect"
        );
        assert_eq!(block.hitbox, expected.hitbox, "{name}: hitbox");
        assert_eq!(
            block.interaction_hitbox, expected.interaction_hitbox,
            "{name}: interactionHitbox"
        );
        assert_eq!(
            block.model_scale, expected.model_scale,
            "{name}: modelScale"
        );
        assert_eq!(
            block.model_animation, expected.model_animation,
            "{name}: modelAnimation"
        );
        assert_eq!(
            block.model_animation_speed, expected.model_animation_speed,
            "{name}: modelAnimationSpeed"
        );
        assert_eq!(block.looping, expected.looping, "{name}: looping");
        assert_eq!(
            block.max_support_distance, expected.max_support_distance,
            "{name}: maxSupportDistance"
        );
        assert_eq!(
            block.block_supports_required_for, expected.block_supports_required_for,
            "{name}: supportsRequiredFor"
        );
        assert_eq!(
            block.requires_alpha_blending, expected.requires_alpha_blending,
            "{name}: requiresAlphaBlending"
        );
        assert_eq!(
            block.cube_side_mask_texture, expected.cube_side_mask_texture,
            "{name}: cubeSideMaskTexture"
        );
        assert_eq!(
            block.cube_shading_mode, expected.cube_shading_mode,
            "{name}: cubeShadingMode"
        );
        assert_eq!(
            block.random_rotation, expected.random_rotation,
            "{name}: randomRotation"
        );
        assert_eq!(
            block.rotation_yaw_placement_offset, expected.rotation_yaw_placement_offset,
            "{name}: rotationYawPlacementOffset"
        );
        assert_eq!(
            block.physical_material_index, expected.physical_material_index,
            "{name}: physicalMaterialIndex"
        );
        assert_eq!(
            block.block_sound_set_index, expected.block_sound_set_index,
            "{name}: blockSoundSetIndex"
        );
        assert_eq!(
            block.sound_occlusion_opacity, expected.sound_occlusion_opacity,
            "{name}: soundOcclusionOpacity"
        );
        assert_eq!(
            block.block_breaking_decal_id, expected.block_breaking_decal_id,
            "{name}: blockBreakingDecalId"
        );
        assert_eq!(block.light, expected.light, "{name}: light");
        assert_eq!(block.tint, expected.tint, "{name}: tint");
        assert_eq!(
            block.movement_settings, expected.movement_settings,
            "{name}: movementSettings"
        );
        assert_eq!(block.gathering, expected.gathering, "{name}: gathering");
        assert_eq!(block.rail, expected.rail, "{name}: rail");
        assert_eq!(
            block.ignore_support_when_placed, expected.ignore_support_when_placed,
            "{name}: ignoreSupportWhenPlaced"
        );
        assert_eq!(
            normalized_support(block.support.clone()),
            normalized_support(expected.support.clone()),
            "{name}: support"
        );
        // `supporting` inherited from an already-processed parent differs for a
        // handful of blocks (the parent's processed map is inherited), so the
        // full value is compared on representative blocks below.

        assert!(
            block.tag_indexes.is_some(),
            "{name}: tagIndexes must not be null"
        );

        for index in block.tag_indexes.as_deref().unwrap_or_default() {
            assert!(
                tags.map().values().any(|value| value == index),
                "{name}: tag index {index} is missing from ServerTags"
            );
        }
        if block.transition_to_tag != i32::MIN {
            assert!(
                tags.map()
                    .values()
                    .any(|value| value == &block.transition_to_tag),
                "{name}: transition tag {} is missing from ServerTags",
                block.transition_to_tag
            );
        }
    }
    assert_eq!(checked, 6159);
    assert!(
        actual.values().all(|block| block.interactions.is_some()),
        "every block must carry a non-null interactions map"
    );

    // Representative blocks whose inherited assets are fully resolved match
    // every emitted field, including the ones skipped above.
    for name in ["Rock_Stone", "Soil_Grass", "Fluid_Water"] {
        let block = actual
            .values()
            .find(|block| block.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("missing block `{name}`"));
        let expected = golden_by_name.get(name).expect("golden block");
        assert_eq!(block.model, expected.model, "{name}: model");
        assert_eq!(
            block.model_texture, expected.model_texture,
            "{name}: modelTexture"
        );
        assert_eq!(
            block.cube_textures, expected.cube_textures,
            "{name}: cubeTextures"
        );
        assert_eq!(
            block.particle_color, expected.particle_color,
            "{name}: particleColor"
        );
        assert_eq!(
            block.texture_computed_color, expected.texture_computed_color,
            "{name}: textureComputedColor"
        );
        assert_eq!(
            block.block_particle_set_id, expected.block_particle_set_id,
            "{name}: blockParticleSetId"
        );
        assert_eq!(block.biome_tint, expected.biome_tint, "{name}: biomeTint");
        assert_eq!(
            block.variant_rotation, expected.variant_rotation,
            "{name}: variantRotation"
        );
        assert_eq!(
            block.interaction_hint, expected.interaction_hint,
            "{name}: interactionHint"
        );
        assert_eq!(block.supporting, expected.supporting, "{name}: supporting");
        assert_eq!(
            block.placement_settings.is_some(),
            expected.placement_settings.is_some(),
            "{name}: placementSettings presence"
        );
        assert_eq!(
            block.conditional_sounds.is_some(),
            expected.conditional_sounds.is_some(),
            "{name}: conditionalSounds presence"
        );
        assert_eq!(
            block.states.is_some(),
            expected.states.is_some(),
            "{name}: states presence"
        );
        assert_eq!(
            block.bench.is_some(),
            expected.bench.is_some(),
            "{name}: bench presence"
        );
    }
}

/// Every live item carries a materialized tag-index list, like Java.
#[test]
fn item_tag_indexes_are_materialized() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (_, packets) = load();
    let decoded = hytale_protocol::generated::assets::UpdateItems::decode(&mut Reader::new(
        &packet(
            &packets,
            hytale_protocol::generated::assets::UpdateItems::ID,
        )
        .payload,
    ))
    .expect("decode items");
    let items = decoded.items.expect("item map");
    assert!(!items.is_empty());
    assert!(
        items.values().all(|item| item.tag_indexes.is_some()),
        "every item must carry a non-null tagIndexes list"
    );
}

#[test]
fn item_packet_matches_the_java_golden() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();
    let tags = TagRegistry::from_assets(&registry);

    let encoded = packet(&packets, UpdateItems::ID);
    let decoded = UpdateItems::decode(&mut Reader::new(&encoded.payload)).expect("decode items");
    assert!(decoded.update_models);
    assert!(decoded.update_icons);
    assert!(decoded.removed_items.is_none());

    let actual = decoded.items.expect("item map");
    assert_eq!(actual.len(), registry.items.len());

    let golden_packet: UpdateItems = golden("Item");
    let golden_items = golden_packet.items.expect("golden item map");
    assert_eq!(golden_items.len(), 3984);

    let actual_block_names: BTreeMap<i32, String> = registry
        .block_types
        .iter()
        .filter_map(|block| Some((block.id?, block.key.clone())))
        .collect();
    let golden_block_names: BTreeMap<i32, String> = {
        let block_golden: UpdateBlockTypes = golden("BlockType");
        block_golden
            .block_types
            .expect("golden blocks")
            .into_iter()
            .filter_map(|(id, block)| Some((id, block.name?)))
            .collect()
    };

    let mut checked = 0usize;
    for (key, expected) in &golden_items {
        let item = actual
            .get(key)
            .unwrap_or_else(|| panic!("missing Java item `{key}`"));
        checked += 1;

        assert_eq!(item.id, expected.id, "{key}: id");
        assert_eq!(item.model, expected.model, "{key}: model");
        assert_eq!(item.scale, expected.scale, "{key}: scale");
        assert_eq!(item.texture, expected.texture, "{key}: texture");
        assert_eq!(item.animation, expected.animation, "{key}: animation");
        assert_eq!(
            item.use_player_animations, expected.use_player_animations,
            "{key}: usePlayerAnimations"
        );
        assert_eq!(item.max_stack, expected.max_stack, "{key}: maxStack");
        assert_eq!(item.icon, expected.icon, "{key}: icon");
        assert_eq!(
            item.icon_properties, expected.icon_properties,
            "{key}: iconProperties"
        );
        assert_eq!(
            item.translation_properties, expected.translation_properties,
            "{key}: translationProperties"
        );
        assert_eq!(item.item_level, expected.item_level, "{key}: itemLevel");
        assert_eq!(
            item.resource_types, expected.resource_types,
            "{key}: resourceTypes"
        );
        assert_eq!(item.consumable, expected.consumable, "{key}: consumable");
        assert_eq!(item.variant, expected.variant, "{key}: variant");
        assert_eq!(item.set, expected.set, "{key}: set");
        assert_eq!(item.categories, expected.categories, "{key}: categories");
        assert_eq!(
            item.sub_category, expected.sub_category,
            "{key}: subCategory"
        );
        assert_eq!(item.particles, expected.particles, "{key}: particles");
        assert_eq!(
            item.first_person_particles, expected.first_person_particles,
            "{key}: firstPersonParticles"
        );
        assert_eq!(item.light, expected.light, "{key}: light");
        assert_eq!(item.durability, expected.durability, "{key}: durability");
        assert_eq!(
            item.interaction_config, expected.interaction_config,
            "{key}: interactionConfig"
        );
        assert_eq!(
            item.dropped_item_animation, expected.dropped_item_animation,
            "{key}: droppedItemAnimation"
        );
        assert_eq!(
            item.clips_geometry, expected.clips_geometry,
            "{key}: clipsGeometry"
        );
        assert_eq!(
            item.render_deployable_preview, expected.render_deployable_preview,
            "{key}: renderDeployablePreview"
        );
        // Nested item trees are presence-checked: Java sends the object when
        // the asset declares it and omits it otherwise. Deep values are
        // covered by the per-field regressions below.
        assert_eq!(item.tool.is_some(), expected.tool.is_some(), "{key}: tool");
        assert_eq!(
            item.weapon.is_some(),
            expected.weapon.is_some(),
            "{key}: weapon"
        );
        assert_eq!(
            item.armor.is_some(),
            expected.armor.is_some(),
            "{key}: armor"
        );
        assert_eq!(
            item.glider_config.is_some(),
            expected.glider_config.is_some(),
            "{key}: gliderConfig"
        );
        assert_eq!(
            item.block_selector_tool.is_some(),
            expected.block_selector_tool.is_some(),
            "{key}: blockSelectorTool"
        );
        assert_eq!(
            item.builder_tool_data.is_some(),
            expected.builder_tool_data.is_some(),
            "{key}: builderToolData"
        );
        assert_eq!(
            item.trails.is_some(),
            expected.trails.is_some(),
            "{key}: trails"
        );
        assert_eq!(
            item.item_appearance_conditions.is_some(),
            expected.item_appearance_conditions.is_some(),
            "{key}: itemAppearanceConditions"
        );
        assert_eq!(
            item.hud_ui.is_some(),
            expected.hud_ui.is_some(),
            "{key}: hudUI"
        );
        assert_eq!(
            item.ability.is_some(),
            expected.ability.is_some(),
            "{key}: ability"
        );

        // The one allowed block-id difference is the Java dump's failed
        // `ExamplePrefabPlacementBlock_Tree`, which Java maps to `Unknown`.
        if key != "ExamplePrefabPlacementBlock_Tree" {
            assert_eq!(
                actual_block_names.get(&item.block_id),
                golden_block_names.get(&expected.block_id),
                "{key}: blockId"
            );
        }

        for index in item.tag_indexes.as_deref().unwrap_or_default() {
            assert!(
                tags.map().values().any(|value| value == index),
                "{key}: tag index {index} is missing from ServerTags"
            );
        }
    }
    assert_eq!(checked, 3984);

    // Representative items exercise the nested defaults emitted by the encoder.
    let rock = actual.get("Rock_Stone").expect("Rock_Stone");
    let expected = golden_items.get("Rock_Stone").expect("golden Rock_Stone");
    assert_eq!(rock.utility, expected.utility);
    assert_eq!(rock.item_entity, expected.item_entity);
    assert_eq!(rock.player_animations_id, expected.player_animations_id);
    assert_eq!(
        rock.block_id,
        actual_block_names
            .iter()
            .find(|(_, name)| *name == "Rock_Stone")
            .map(|(id, _)| *id)
            .unwrap()
    );
}

#[test]
fn item_map_key_order_is_sorted() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (_, packets) = load();
    let encoded = packet(&packets, UpdateItems::ID);
    let decoded = UpdateItems::decode(&mut Reader::new(&encoded.payload)).expect("decode items");
    let keys: Vec<String> = decoded.items.expect("item map").into_keys().collect();
    let sorted: Vec<String> = {
        let mut keys = keys.clone();
        keys.sort();
        keys
    };
    assert_eq!(keys, sorted);
    let unique: BTreeSet<&String> = keys.iter().collect();
    assert_eq!(unique.len(), keys.len());
}

#[test]
fn item_packet_has_java_key_coverage() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();
    let decoded = UpdateItems::decode(&mut Reader::new(&packet(&packets, UpdateItems::ID).payload))
        .expect("decode items");
    let actual = decoded.items.expect("item map");

    let golden: UpdateItems = golden("Item");
    let golden = golden.items.expect("golden item map");
    let missing: Vec<&String> = golden
        .keys()
        .filter(|key| !actual.contains_key(*key))
        .collect();
    assert!(missing.is_empty(), "missing Java item keys: {missing:?}");

    // Rust also keeps the assets the canonical Java dump failed to decode.
    let extra: Vec<&String> = actual
        .keys()
        .filter(|key| !golden.contains_key(*key))
        .collect();
    assert_eq!(extra.len(), registry.items.len() - golden.len());
}

/// T66: every item icon path the client receives must resolve through the
/// streamed common-asset index. A missing icon aborts the client's whole icon
/// atlas preparation (`Failed to prepare the item icon atlas`).
#[test]
fn item_icons_resolve_in_common_assets() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let pack = AssetPack::open(repo_root().join("Assets/Assets.zip")).expect("open the pack");
    let registry = AssetRegistry::load_phase2(&pack).expect("load phase 2");
    let config = registry.config_assets().expect("encode config assets");
    let decoded = UpdateItems::decode(&mut Reader::new(
        &packet(&config.packets, UpdateItems::ID).payload,
    ))
    .expect("decode items");
    let actual = decoded.items.expect("item map");
    let common = hytale_assets::CommonAssetRegistry::load(&pack).expect("common assets");

    let mut missing_icon = Vec::new();
    let mut unresolved_icon = Vec::new();
    for (key, item) in &actual {
        match item.icon.as_deref() {
            Some(icon) if common.get_by_name(icon).is_none() => {
                unresolved_icon.push((key.clone(), icon.to_string()));
            }
            Some(_) => {}
            None => missing_icon.push(key.clone()),
        }
    }
    assert!(
        unresolved_icon.is_empty(),
        "item icons missing from the common asset index: {unresolved_icon:?}"
    );
    // Java `Item.UNKNOWN` also has no icon; the client renders the default
    // texture for it. Every other item must carry an atlas icon.
    assert_eq!(missing_icon, ["Unknown"], "items without an icon");
    let golden_items: UpdateItems = golden("Item");
    assert!(
        golden_items
            .items
            .expect("golden item map")
            .get("Unknown")
            .is_some_and(|item| item.icon.is_none()),
        "Java's Unknown item unexpectedly carries an icon"
    );
}

/// T66: previously-empty stores now carry the real asset data instead of a
/// placeholder map. Counts are derived from the same registry the packets are
/// built from, so the gate fails if a loader regression empties one.
#[test]
fn simple_config_stores_are_no_longer_placeholders() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();

    let decode = |id: u32| -> Vec<u8> { packet(&packets, id).payload.clone() };
    let sound_sets: UpdateSoundSets =
        UpdateSoundSets::decode(&mut Reader::new(&decode(UpdateSoundSets::ID)))
            .expect("decode sound sets");
    assert_eq!(
        sound_sets.sound_sets.as_ref().map(BTreeMap::len),
        Some(registry.sound_sets.len())
    );
    assert!(sound_sets
        .sound_sets
        .as_ref()
        .is_some_and(|sets| sets.values().any(|set| set.sounds.is_some())));

    let resource_types: UpdateResourceTypes =
        UpdateResourceTypes::decode(&mut Reader::new(&decode(UpdateResourceTypes::ID)))
            .expect("decode resource types");
    assert_eq!(
        resource_types.resource_types.as_ref().map(BTreeMap::len),
        Some(registry.resource_types.len())
    );

    let fieldcraft: UpdateFieldcraftCategories = UpdateFieldcraftCategories::decode(
        &mut Reader::new(&decode(UpdateFieldcraftCategories::ID)),
    )
    .expect("decode fieldcraft");
    assert_eq!(
        fieldcraft.item_categories.as_ref().map(Vec::len),
        Some(registry.fieldcraft_categories.len())
    );

    let reverb: UpdateReverbEffects =
        UpdateReverbEffects::decode(&mut Reader::new(&decode(UpdateReverbEffects::ID)))
            .expect("decode reverb");
    assert_eq!(
        reverb.effects.as_ref().map(BTreeMap::len),
        Some(registry.reverb_effects.len())
    );
    assert!(reverb
        .effects
        .as_ref()
        .is_some_and(|effects| !effects.is_empty()));

    let equalizer: UpdateEqualizerEffects =
        UpdateEqualizerEffects::decode(&mut Reader::new(&decode(UpdateEqualizerEffects::ID)))
            .expect("decode equalizer");
    assert_eq!(
        equalizer.effects.as_ref().map(BTreeMap::len),
        Some(registry.equalizer_effects.len())
    );
    assert!(equalizer
        .effects
        .as_ref()
        .is_some_and(|effects| !effects.is_empty()));

    let beams: UpdateBeamConfigs =
        UpdateBeamConfigs::decode(&mut Reader::new(&decode(UpdateBeamConfigs::ID)))
            .expect("decode beams");
    assert_eq!(
        beams.beam_configs.as_ref().map(BTreeMap::len),
        Some(registry.beams.len())
    );
    assert!(beams
        .beam_configs
        .as_ref()
        .is_some_and(|configs| !configs.is_empty()));

    let hitboxes: UpdateHitboxCollisionConfig = UpdateHitboxCollisionConfig::decode(
        &mut Reader::new(&decode(UpdateHitboxCollisionConfig::ID)),
    )
    .expect("decode hitbox collision");
    assert_eq!(
        hitboxes
            .hitbox_collision_configs
            .as_ref()
            .map(BTreeMap::len),
        Some(registry.hitbox_collision_configs.len())
    );

    let repulsion: UpdateRepulsionConfig =
        UpdateRepulsionConfig::decode(&mut Reader::new(&decode(UpdateRepulsionConfig::ID)))
            .expect("decode repulsion");
    assert_eq!(
        repulsion.repulsion_configs.as_ref().map(BTreeMap::len),
        Some(registry.repulsion_configs.len())
    );

    let block_sets: UpdateBlockSets =
        UpdateBlockSets::decode(&mut Reader::new(&decode(UpdateBlockSets::ID)))
            .expect("decode block sets");
    assert_eq!(
        block_sets.block_sets.as_ref().map(BTreeMap::len),
        Some(registry.block_sets.len())
    );
    assert!(block_sets.block_sets.as_ref().is_some_and(|sets| sets
        .values()
        .any(|set| set.blocks.as_ref().is_some_and(|blocks| !blocks.is_empty()))));

    let entity_ui: UpdateEntityUIComponents =
        UpdateEntityUIComponents::decode(&mut Reader::new(&decode(UpdateEntityUIComponents::ID)))
            .expect("decode entity UI");
    assert_eq!(
        entity_ui.components.as_ref().map(BTreeMap::len),
        Some(registry.entity_ui_components.len())
    );
    assert!(entity_ui
        .components
        .as_ref()
        .is_some_and(|components| !components.is_empty()));

    let model_vfxs: UpdateModelvfxs =
        UpdateModelvfxs::decode(&mut Reader::new(&decode(UpdateModelvfxs::ID)))
            .expect("decode model vfx");
    assert_eq!(
        model_vfxs.model_vf_xs.as_ref().map(BTreeMap::len),
        Some(registry.model_vfxs.len())
    );
    assert!(model_vfxs
        .model_vf_xs
        .as_ref()
        .is_some_and(|effects| !effects.is_empty()));

    let trails: UpdateTrails =
        UpdateTrails::decode(&mut Reader::new(&decode(UpdateTrails::ID))).expect("decode trails");
    assert_eq!(
        trails.trails.as_ref().map(BTreeMap::len),
        Some(registry.trails.len())
    );
    assert!(trails
        .trails
        .as_ref()
        .is_some_and(|trails| !trails.is_empty()));

    let keywords: UpdateAbilityKeywords =
        UpdateAbilityKeywords::decode(&mut Reader::new(&decode(UpdateAbilityKeywords::ID)))
            .expect("decode ability keywords");
    assert_eq!(
        keywords.ability_keywords.as_ref().map(BTreeMap::len),
        Some(registry.ability_keywords.len())
    );
    assert!(keywords
        .ability_keywords
        .as_ref()
        .is_some_and(|keywords| !keywords.is_empty()));
}

/// T66: every item tree Java materializes should be present for the same
/// asset keys. Counts mirror the T66 gap inventory.
#[test]
fn item_nested_trees_have_the_expected_presence() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (_, packets) = load();
    let decoded = UpdateItems::decode(&mut Reader::new(&packet(&packets, UpdateItems::ID).payload))
        .expect("decode items");
    let items = decoded.items.expect("item map");
    let count = |f: fn(&hytale_protocol::generated::common::ItemBase) -> bool| {
        items.values().filter(|item| f(item)).count()
    };
    let counts = (
        count(|item| item.tool.is_some()),
        count(|item| item.weapon.is_some()),
        count(|item| item.armor.is_some()),
        count(|item| item.glider_config.is_some()),
        count(|item| item.block_selector_tool.is_some()),
        count(|item| item.builder_tool_data.is_some()),
        count(|item| item.trails.is_some()),
        count(|item| item.item_appearance_conditions.is_some()),
        count(|item| item.hud_ui.is_some()),
        count(|item| item.ability.is_some()),
    );
    assert_eq!(counts, (37, 272, 122, 2, 2, 39, 5, 117, 26, 24));
}

/// T66: the particle stores are not Rust-id-dependent, so the Rust payload can
/// be byte-compared with the Java dump once map ordering is canonicalized.
#[test]
fn particle_packets_match_the_java_golden() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (_, packets) = load();
    for (id, store) in [
        (UpdateParticleSystems::ID, "ParticleSystem"),
        (UpdateParticleSpawners::ID, "ParticleSpawner"),
    ] {
        let expected =
            std::fs::read(repo_root().join(format!("testdata/golden/server/assets/{store}.bin")))
                .expect("read the golden payload");
        assert_eq!(
            packet(&packets, id).payload,
            expected,
            "{store} packet differs from the Java golden"
        );
    }
}

/// T66: the particle packets carry real data: every system has spawners and
/// every spawner has a particle definition, with counts matching the registry.
#[test]
fn particle_stores_are_materialized() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();

    let systems: UpdateParticleSystems = UpdateParticleSystems::decode(&mut Reader::new(
        &packet(&packets, UpdateParticleSystems::ID).payload,
    ))
    .expect("decode particle systems");
    let systems = systems.particle_systems.expect("particle system map");
    assert_eq!(systems.len(), registry.particle_systems.len());
    assert!(systems.values().all(|system| system
        .spawners
        .as_ref()
        .is_some_and(|spawners| !spawners.is_empty())));

    let spawners: UpdateParticleSpawners = UpdateParticleSpawners::decode(&mut Reader::new(
        &packet(&packets, UpdateParticleSpawners::ID).payload,
    ))
    .expect("decode particle spawners");
    let spawners = spawners.particle_spawners.expect("particle spawner map");
    assert_eq!(spawners.len(), registry.particle_spawners.len());
    assert!(spawners.values().all(|spawner| spawner.particle.is_some()));
    assert!(spawners.values().any(|spawner| spawner
        .particle
        .as_ref()
        .is_some_and(|particle| !particle.animation_frames.is_empty())));

    // Build 299: `Water.json` uses the new `SourceGeneration` particle event.
    let sets: UpdateBlockParticleSets = UpdateBlockParticleSets::decode(&mut Reader::new(
        &packet(&packets, UpdateBlockParticleSets::ID).payload,
    ))
    .expect("decode block particle sets");
    let sets = sets.block_particle_sets.expect("particle set map");
    let water = sets.get("Water").expect("Water particle set");
    assert_eq!(
        water
            .particle_system_ids
            .as_ref()
            .and_then(|map| map.get(&BlockParticleEvent::SourceGeneration))
            .map(String::as_str),
        Some("Splash_Source")
    );
}

/// T66: the music-transition store is materialized from real assets, including
/// Java's preloaded `EMPTY` entry and the container-index expansion.
#[test]
fn music_transitions_are_materialized() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();
    let decoded: UpdateMusicTransitions = UpdateMusicTransitions::decode(&mut Reader::new(
        &packet(&packets, UpdateMusicTransitions::ID).payload,
    ))
    .expect("decode music transitions");
    assert_eq!(decoded.r#type, UpdateType::Init);
    assert_eq!(
        decoded.music_transitions.as_ref().map(BTreeMap::len),
        Some(registry.music_transitions.len())
    );

    let transitions = decoded.music_transitions.expect("transition map");
    assert_eq!(transitions.len(), 6);
    assert!(transitions
        .values()
        .all(|transition| transition.id.is_some()));

    let empty = transitions.get(&0).expect("EMPTY at index 0");
    assert_eq!(empty.id.as_deref(), Some("EMPTY"));
    assert_eq!(empty.from_container_indices, None);
    assert_eq!(empty.to_container_indices, None);
    assert_eq!(empty.specificity, 0);
    assert_eq!(empty.align, DestinationAlign::EntryMarker);
    assert_eq!(empty.fade_in_curve, FadeCurve::EqualPowerSine);
    assert_eq!(empty.fade_out_curve, FadeCurve::EqualPowerSine);

    let transition = transitions
        .values()
        .find(|transition| transition.id.as_deref() == Some("MT_Z1D_Goblin_Boss_Phase2_Interlude"))
        .expect("the Phase2 interlude transition");
    let from = registry
        .music_containers
        .id_of("Track_Z1D_Goblin_Boss_Phase2")
        .expect("from container");
    let to = registry
        .music_containers
        .id_of("Track_Z1D_Goblin_Boss_Interlude")
        .expect("to container");
    assert_eq!(transition.from_container_indices, Some(vec![from]));
    assert_eq!(transition.to_container_indices, Some(vec![to]));
    let exit = transition.exit_at.as_ref().expect("ExitAt");
    assert_eq!(exit.point, SyncPoint::NextBar);
    assert_eq!(transition.align, DestinationAlign::EntryMarker);
    assert_eq!(
        transition.fade_out_duration.as_ref().map(|d| d.beats),
        Some(1.0)
    );
    assert_eq!(
        transition.fade_out_delay.as_ref().map(|d| d.beats),
        Some(1.5)
    );
    assert_eq!(
        transition.fade_in_duration.as_ref().map(|d| d.ms),
        Some(0.0)
    );
    assert_eq!(transition.priority, 40);
    assert_eq!(transition.specificity, 8);
}

/// T66: connected-block rule sets carry their shapes and patterns, including
/// the shapes inherited from `SimplePipe`.
#[test]
fn connected_block_rule_sets_are_materialized() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();
    let decoded: UpdateConnectedBlockRuleSets = UpdateConnectedBlockRuleSets::decode(
        &mut Reader::new(&packet(&packets, UpdateConnectedBlockRuleSets::ID).payload),
    )
    .expect("decode connected block rule sets");
    assert_eq!(decoded.r#type, UpdateType::Init);
    let rule_sets = decoded.rule_sets.expect("rule set map");
    assert_eq!(rule_sets.len(), registry.connected_block_rule_sets.len());
    assert_eq!(rule_sets.len(), 6);

    let simple = rule_sets.get("SimplePipe").expect("SimplePipe");
    assert_eq!(simple.id, "SimplePipe");
    assert_eq!(
        simple.update_mode,
        ConnectedBlockUpdateMode::UpdatePlaceUpdate
    );
    let shapes = simple.shapes.as_ref().expect("SimplePipe shapes");
    assert_eq!(shapes.len(), 2);
    match shapes.get("Straight").expect("Straight shape") {
        ConnectedBlockShape::TemplatedConnectedBlockShape(shape) => {
            assert_eq!(shape.template_id.as_deref(), Some("Straight"));
            assert_eq!(
                shape
                    .face_tags
                    .as_ref()
                    .and_then(|tags| tags.up.as_ref())
                    .map(Vec::len),
                Some(1)
            );
        }
        other => panic!("Straight should be templated, got {other:?}"),
    }
    let patterns = simple.patterns.as_ref().expect("SimplePipe patterns");
    assert_eq!(patterns.len(), 2);
    assert_eq!(patterns[0].output_shape_id, "Straight");
    assert_eq!(
        patterns[0].rotations.as_deref(),
        Some(&[0, 8, 4, 5, 6, 7][..])
    );
    assert!(patterns[0].rule.is_some());
    assert_eq!(patterns[1].output_shape_id, "Corner");

    let metal = rule_sets.get("MetalSimplePipe").expect("MetalSimplePipe");
    let metal_shapes = metal.shapes.as_ref().expect("Metal shapes");
    assert!(metal_shapes.contains_key("Straight"));
    assert!(metal_shapes.contains_key("Corner"));
    assert!(metal_shapes.contains_key("Chimney"));
    assert_eq!(metal.patterns.as_ref().map(Vec::len), Some(2));

    let large = rule_sets
        .get("LargeMetalSimplePipe")
        .expect("LargeMetalSimplePipe");
    let large_shapes = large.shapes.as_ref().expect("Large shapes");
    assert!(large_shapes.contains_key("Mouthpiece"));
    match large_shapes.get("Corner").expect("Large Corner") {
        ConnectedBlockShape::TemplatedConnectedBlockShape(shape) => {
            assert_eq!(shape.relative_rotation_index, 8);
            assert_eq!(shape.template_id.as_deref(), Some("Corner"));
        }
        other => panic!("Large Corner should be templated, got {other:?}"),
    }
}

/// T66: ambience assets carry their conditions, sounds, beds, effects and
/// state writes instead of an empty placeholder map.
#[test]
fn ambience_fx_is_materialized() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();
    let decoded: UpdateAmbienceFX = UpdateAmbienceFX::decode(&mut Reader::new(
        &packet(&packets, UpdateAmbienceFX::ID).payload,
    ))
    .expect("decode ambience");
    assert_eq!(decoded.r#type, UpdateType::Init);
    let ambience = decoded.ambience_fx.expect("ambience map");
    assert_eq!(ambience.len(), registry.ambience_fxs.len());
    assert_eq!(ambience.len(), 233);
    assert_eq!(
        ambience.get(&0).and_then(|value| value.id.as_deref()),
        Some("Empty")
    );
    assert!(ambience.values().all(|value| value.id.is_some()));

    let room = ambience
        .values()
        .find(|value| value.id.as_deref() == Some("AmbFX_Room"))
        .expect("AmbFX_Room");
    let conditions = room.conditions.as_ref().expect("room conditions");
    assert_eq!(
        conditions.walls,
        hytale_protocol::generated::common::Rangeb { min: 0, max: 4 }
    );
    assert!(conditions
        .surface_physical_materials
        .as_ref()
        .is_some_and(|materials| materials.len() == 4));
    assert!(conditions.surface_physical_materials_match_any);
    assert_eq!(
        conditions.weather_tag_pattern_index,
        registry
            .tag_patterns
            .id_of("Not_Void_Tier3")
            .expect("room weather pattern")
    );

    let bed = room.ambient_bed.as_ref().expect("room ambient bed");
    assert!(bed.track.ends_with("Room_Tone_Generic_Loop_Stereo_01.ogg"));
    assert!(
        (bed.volume - 0.158_489).abs() < 0.001,
        "volume: {}",
        bed.volume
    );
    assert!(room
        .blocked_ambience_fx_indices
        .as_ref()
        .is_some_and(|indices| indices.len() == 5));

    let lava = ambience
        .values()
        .find(|value| value.id.as_deref() == Some("Emit_Fluid_Lava"))
        .expect("Emit_Fluid_Lava");
    let sound = lava
        .sounds
        .as_ref()
        .and_then(|sounds| sounds.first())
        .expect("lava sound");
    assert_eq!(
        sound.sound_event_index,
        registry
            .sound_events
            .id_of("SFX_Env_Emit_Fluid_Lava")
            .unwrap()
    );
    assert_eq!(sound.radius.min, 0);
    assert_eq!(sound.radius.max, 15);
    assert_eq!(
        sound.play3_d,
        hytale_protocol::generated::common::AmbienceFXSoundPlay3D::LocationName
    );
    assert_eq!(
        sound.block_sound_set_index,
        registry.block_sound_sets.id_of("Lava").unwrap()
    );

    let forest = ambience
        .values()
        .find(|value| value.id.as_deref() == Some("Emit_Zone1_Forest_Autumn_Day"))
        .expect("forest emitter");
    let conditions = forest.conditions.as_ref().expect("forest conditions");
    assert_eq!(conditions.day_time.min, 5.0);
    assert_eq!(conditions.day_time.max, 19.0);
    assert_eq!(conditions.sun_light_level.min, 10);
    assert_eq!(conditions.sun_light_level.max, 15);
    assert_eq!(
        conditions.environment_tag_pattern_index,
        registry
            .tag_patterns
            .id_of("*Emit_Zone1_Forest_Autumn_Day_Conditions_EnvironmentTagPattern")
            .unwrap()
    );

    assert!(ambience.values().any(|value| value.set_states.is_some()));
    assert!(ambience.values().any(|value| value.sound_effect.is_some()));
    assert!(ambience.values().any(|value| value.sounds.is_some()));
}

/// T66: music containers carry the folder assets plus the inline child
/// containers Java registers from `Children`/`Layers`, and `Stinger` resolves
/// its container index into that map.
#[test]
fn music_containers_and_stingers_are_materialized() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();
    let decoded: UpdateMusicContainers = UpdateMusicContainers::decode(&mut Reader::new(
        &packet(&packets, UpdateMusicContainers::ID).payload,
    ))
    .expect("decode music containers");
    assert_eq!(decoded.r#type, UpdateType::Init);
    let containers = decoded.music_containers.expect("container map");
    assert_eq!(containers.len(), registry.music_containers.len());
    assert_eq!(containers.len(), 674);
    assert_eq!(
        containers.get(&0).and_then(|value| match value {
            ProtocolMusicContainer::SingleTrackMusicContainer(container) => {
                container.track.as_deref()
            }
            _ => None,
        }),
        None
    );

    let mut singles = 0;
    let mut segments = 0;
    let mut randoms = 0;
    let mut sequences = 0;
    let mut horizontals = 0;
    for container in containers.values() {
        match container {
            ProtocolMusicContainer::SingleTrackMusicContainer(_) => singles += 1,
            ProtocolMusicContainer::SegmentMusicContainer(_) => segments += 1,
            ProtocolMusicContainer::RandomMusicContainer(_) => randoms += 1,
            ProtocolMusicContainer::SequenceMusicContainer(_) => sequences += 1,
            ProtocolMusicContainer::HorizontalMusicContainer(_) => horizontals += 1,
        }
    }
    assert!(singles >= 300, "single-track containers: {singles}");
    assert!(segments >= 27, "segment containers: {segments}");
    assert!(randoms >= 19, "random containers: {randoms}");
    assert!(sequences >= 5, "sequence containers: {sequences}");
    assert!(horizontals >= 3, "horizontal containers: {horizontals}");

    let deepworks = containers
        .values()
        .find_map(|container| match container {
            ProtocolMusicContainer::SegmentMusicContainer(segment)
                if segment.name_translation_key.as_deref()
                    == Some("server_no_translation.music.Track_Z1D_The_Deepworks.name") =>
            {
                Some(segment)
            }
            _ => None,
        })
        .expect("Track_Z1D_The_Deepworks segment");
    assert_eq!(deepworks.layers.as_ref().map(Vec::len), Some(2));
    assert_eq!(deepworks.stingers.as_ref().map(Vec::len), Some(2));
    let tempo = deepworks.tempo.as_ref().expect("Deepworks tempo");
    assert_eq!(tempo.bpm, 120.0);
    assert_eq!(tempo.beats_per_bar, 4);
    for layer in deepworks.layers.as_ref().unwrap() {
        let child = containers
            .get(&layer.container_index)
            .expect("layer container index");
        match child {
            ProtocolMusicContainer::SingleTrackMusicContainer(single) => {
                assert!(single.track.is_some());
            }
            _ => panic!("Deepworks layers must resolve to single-track children"),
        }
    }

    let fallback = containers
        .values()
        .find_map(|container| match container {
            ProtocolMusicContainer::RandomMusicContainer(random)
                if random.children.as_ref().map(Vec::len) == Some(11) =>
            {
                Some(random)
            }
            _ => None,
        })
        .expect("MC_Fallback_Overground random playlist");
    assert_eq!(fallback.mode, RandomMode::Random);
    assert_eq!(fallback.avoid_repeat_count, 4);

    let forgotten = containers
        .values()
        .find_map(|container| match container {
            ProtocolMusicContainer::SequenceMusicContainer(sequence)
                if sequence.name_translation_key.as_deref()
                    == Some("server_no_translation.music.Track_Forgotten_Temple.name") =>
            {
                Some(sequence)
            }
            _ => None,
        })
        .expect("Track_Forgotten_Temple sequence");
    for child in forgotten.children.as_ref().unwrap() {
        assert!(
            matches!(
                containers.get(child),
                Some(ProtocolMusicContainer::SegmentMusicContainer(_))
            ),
            "sequence child {child} must be a segment"
        );
    }

    let horizontal = containers
        .values()
        .find_map(|container| match container {
            ProtocolMusicContainer::HorizontalMusicContainer(horizontal)
                if horizontal.name_translation_key.as_deref()
                    == Some("server_no_translation.music.Track_The_Void_Stirs.name") =>
            {
                Some(horizontal)
            }
            _ => None,
        })
        .expect("horizontal container");
    assert!(!horizontal.phase_value_indices.as_ref().unwrap().is_empty());

    let stingers: UpdateStingers = UpdateStingers::decode(&mut Reader::new(
        &packet(&packets, UpdateStingers::ID).payload,
    ))
    .expect("decode stingers");
    let stingers = stingers.stingers.expect("stinger map");
    assert_eq!(stingers.len(), 3);
    assert!(stingers.values().all(|stinger| {
        stinger.music_container_index >= 0
            && containers.contains_key(&stinger.music_container_index)
    }));
    for stinger in stingers.values().skip(1) {
        assert_ne!(stinger.music_container_index, 0);
        match containers
            .get(&stinger.music_container_index)
            .expect("stinger container")
        {
            ProtocolMusicContainer::SingleTrackMusicContainer(single) => {
                assert!(single
                    .track
                    .as_deref()
                    .is_some_and(|track| track.contains("Stinger")));
            }
            _ => panic!("stinger content must be a single-track container"),
        }
    }

    let ambient: UpdateAmbienceFX = UpdateAmbienceFX::decode(&mut Reader::new(
        &packet(&packets, UpdateAmbienceFX::ID).payload,
    ))
    .expect("decode ambience");
    let ambient = ambient.ambience_fx.expect("ambience map");
    let creative = ambient
        .values()
        .find(|value| value.id.as_deref() == Some("Mus_CreativeHub"))
        .expect("Mus_CreativeHub");
    assert_ne!(creative.music_container_index, 0);
    assert!(
        containers.contains_key(&creative.music_container_index),
        "inline AmbienceFX music container must resolve"
    );
}

/// T66: standalone crafting recipes are sent in the config burst instead of an
/// empty init placeholder.
#[test]
fn recipes_are_materialized() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();
    let decoded: UpdateRecipes = UpdateRecipes::decode(&mut Reader::new(
        &packet(&packets, UpdateRecipes::ID).payload,
    ))
    .expect("decode recipes");
    assert_eq!(decoded.r#type, UpdateType::Init);
    assert_eq!(decoded.removed_recipes, None);
    let recipes = decoded.recipes.expect("recipe map");
    assert_eq!(recipes.len(), registry.recipes.len());
    assert_eq!(recipes.len(), 410);
    assert!(recipes.values().all(|recipe| recipe.id.is_some()));
    assert!(
        recipes
            .values()
            .filter(|recipe| recipe.outputs.is_some())
            .count()
            > 400
    );

    let recipe = recipes
        .get("Salvage_Plant_Flower_Common_Blue")
        .expect("salvage flower recipe");
    assert_eq!(
        recipe.id.as_deref(),
        Some("Salvage_Plant_Flower_Common_Blue")
    );
    let input = recipe
        .inputs
        .as_ref()
        .and_then(|inputs| inputs.first())
        .expect("input");
    assert_eq!(input.item_id.as_deref(), Some("Plant_Flower_Common_Blue"));
    assert_eq!(input.quantity, 1);
    let primary = recipe.primary_output.as_ref().expect("primary output");
    assert_eq!(primary.item_id.as_deref(), Some("Plant_Petals_Blue"));
    assert_eq!(primary.quantity, 4);
    let outputs = recipe.outputs.as_ref().expect("outputs");
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].item_id.as_deref(), Some("Plant_Petals_Blue"));
    assert_eq!(outputs[0].quantity, 4);
    let bench = recipe
        .bench_requirement
        .as_ref()
        .and_then(|requirements| requirements.first())
        .expect("bench requirement");
    assert_eq!(bench.r#type, BenchType::Processing);
    assert_eq!(bench.id, "Salvagebench");
    assert_eq!(recipe.time_seconds, 0.5);
    assert!(!recipe.knowledge_required);
}

/// T66: the interaction and root-interaction ID graph is streamed instead of
/// empty init maps. Node bodies are the structurally valid base form; the
/// type-specific interaction payloads remain a follow-up.
#[test]
fn interaction_graph_is_materialized() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();

    let decoded: UpdateInteractions = UpdateInteractions::decode(&mut Reader::new(
        &packet(&packets, UpdateInteractions::ID).payload,
    ))
    .expect("decode interactions");
    assert_eq!(decoded.r#type, UpdateType::Init);
    let interactions = decoded.interactions.expect("interaction map");
    assert_eq!(interactions.len(), registry.interactions.len());
    assert!(interactions.len() > 2000);
    let root_ids: std::collections::BTreeSet<i32> = UpdateRootInteractions::decode(
        &mut Reader::new(&packet(&packets, UpdateRootInteractions::ID).payload),
    )
    .expect("decode roots")
    .interactions
    .expect("root map")
    .keys()
    .copied()
    .collect();
    let mut simples = 0;
    let mut damage = 0;
    let mut serials = 0;
    let mut selectors = 0;
    let mut stats_conditions = 0;
    let mut chargings = 0;
    let mut wieldings = 0;
    let mut parallels = 0;
    let mut conditions = 0;
    let mut projectiles = 0;
    let mut effect_conditions = 0;
    let mut block_conditions = 0;
    let mut repeats = 0;
    let mut remove_entities = 0;
    let mut place_blocks = 0;
    let mut trigger_cooldowns = 0;
    let mut durability_conditions = 0;
    let mut use_blocks = 0;
    let mut change_stats = 0;
    let mut change_states = 0;
    let mut apply_effects = 0;
    let mut change_blocks = 0;
    let mut grounded_conditions = 0;
    let mut memories_conditions = 0;
    let mut clear_effects = 0;
    let mut break_blocks = 0;
    let mut first_clicks = 0;
    let mut modify_inventories = 0;
    let mut apply_forces = 0;
    let mut use_entities = 0;
    let mut movement_conditions = 0;
    let mut drag_places = 0;
    let mut extrude_places = 0;
    let mut surface_draws = 0;
    let mut replacements = 0;
    let mut active_slots = 0;
    for (index, interaction) in &interactions {
        match interaction {
            ProtocolInteraction::SimpleInteraction(simple) => {
                simples += 1;
                assert!(
                    simple.next == INTERACTION_NOT_FOUND || interactions.contains_key(&simple.next),
                    "interaction {index} next {} is dangling",
                    simple.next
                );
                assert!(
                    simple.failed == INTERACTION_NOT_FOUND
                        || interactions.contains_key(&simple.failed),
                    "interaction {index} failed {} is dangling",
                    simple.failed
                );
            }
            ProtocolInteraction::DamageEntityInteraction(_) => damage += 1,
            ProtocolInteraction::SerialInteraction(serial) => {
                serials += 1;
                assert!(!serial.serial_interactions.is_empty());
                assert!(serial.serial_interactions.iter().all(|next| {
                    *next == INTERACTION_NOT_FOUND || interactions.contains_key(next)
                }));
            }
            ProtocolInteraction::SelectInteraction(selector) => {
                selectors += 1;
                assert!(
                    selector.hit_entity == INTERACTION_NOT_FOUND
                        || root_ids.contains(&selector.hit_entity),
                    "selector {index} hit entity {} is not a root interaction",
                    selector.hit_entity
                );
            }
            ProtocolInteraction::StatsConditionInteraction(_) => stats_conditions += 1,
            ProtocolInteraction::ChargingInteraction(charging) => {
                chargings += 1;
                assert!(charging.mouse_sensitivity_adjustment_target >= 0.0);
                if let Some(forks) = &charging.forks {
                    assert!(forks
                        .values()
                        .all(|next| *next == INTERACTION_NOT_FOUND || root_ids.contains(next)));
                }
            }
            ProtocolInteraction::WieldingInteraction(wielding) => {
                wieldings += 1;
                if let Some(forks) = &wielding.forks {
                    assert!(forks
                        .values()
                        .all(|next| *next == INTERACTION_NOT_FOUND || root_ids.contains(next)));
                }
            }
            ProtocolInteraction::ParallelInteraction(parallel) => {
                parallels += 1;
                assert!(!parallel.next.is_empty());
                assert!(parallel
                    .next
                    .iter()
                    .all(|next| *next == INTERACTION_NOT_FOUND || root_ids.contains(next)));
            }
            ProtocolInteraction::ConditionInteraction(_) => conditions += 1,
            ProtocolInteraction::ProjectileInteraction(projectile) => {
                projectiles += 1;
                assert!(projectile.config_id.is_some());
            }
            ProtocolInteraction::EffectConditionInteraction(_) => effect_conditions += 1,
            ProtocolInteraction::BlockConditionInteraction(_) => block_conditions += 1,
            ProtocolInteraction::RepeatInteraction(repeat) => {
                repeats += 1;
                assert_ne!(repeat.repeat, 0);
                assert!(
                    repeat.fork_interactions == INTERACTION_NOT_FOUND
                        || root_ids.contains(&repeat.fork_interactions),
                    "repeat {index} fork {} is not a root interaction",
                    repeat.fork_interactions
                );
            }
            ProtocolInteraction::RemoveEntityInteraction(_) => remove_entities += 1,
            ProtocolInteraction::PlaceBlockInteraction(place) => {
                place_blocks += 1;
                // `CarryPlaceBlockInteraction` uses `-1` to mean "the carried
                // block" instead of a block type id.
                assert!(
                    place.block_id >= -1,
                    "place block id {} is neither a block id nor the carry sentinel",
                    place.block_id
                );
            }
            ProtocolInteraction::TriggerCooldownInteraction(trigger) => {
                trigger_cooldowns += 1;
                assert!(trigger.use_ability_cooldown || trigger.cooldown.is_some());
            }
            ProtocolInteraction::DurabilityConditionInteraction(_) => durability_conditions += 1,
            ProtocolInteraction::UseBlockInteraction(_) => use_blocks += 1,
            ProtocolInteraction::ChangeStatInteraction(_) => change_stats += 1,
            ProtocolInteraction::ChangeStateInteraction(_) => change_states += 1,
            ProtocolInteraction::ApplyEffectInteraction(_) => apply_effects += 1,
            ProtocolInteraction::ChangeBlockInteraction(_) => change_blocks += 1,
            ProtocolInteraction::GroundedConditionInteraction(_) => grounded_conditions += 1,
            ProtocolInteraction::MemoriesConditionInteraction(_) => memories_conditions += 1,
            ProtocolInteraction::ClearEntityEffectInteraction(_) => clear_effects += 1,
            ProtocolInteraction::BreakBlockInteraction(_) => break_blocks += 1,
            ProtocolInteraction::FirstClickInteraction(_) => first_clicks += 1,
            ProtocolInteraction::ModifyInventoryInteraction(_) => modify_inventories += 1,
            ProtocolInteraction::ApplyForceInteraction(_) => apply_forces += 1,
            ProtocolInteraction::UseEntityInteraction(_) => use_entities += 1,
            ProtocolInteraction::MovementConditionInteraction(_) => movement_conditions += 1,
            ProtocolInteraction::DragPlaceBlockInteraction(place) => {
                drag_places += 1;
                assert!(
                    place.fork_interactions == INTERACTION_NOT_FOUND
                        || root_ids.contains(&place.fork_interactions),
                    "drag place {index} fork {} is not a root interaction",
                    place.fork_interactions
                );
            }
            ProtocolInteraction::ExtrudePlaceBlockInteraction(place) => {
                extrude_places += 1;
                assert!(
                    place.fork_interactions == INTERACTION_NOT_FOUND
                        || root_ids.contains(&place.fork_interactions)
                );
            }
            ProtocolInteraction::SurfaceDrawPlaceBlockInteraction(place) => {
                surface_draws += 1;
                assert!(
                    place.fork_interactions == INTERACTION_NOT_FOUND
                        || root_ids.contains(&place.fork_interactions)
                );
            }
            ProtocolInteraction::ReplaceInteraction(replace) => {
                replacements += 1;
                assert!(
                    replace.default_value == INTERACTION_NOT_FOUND
                        || root_ids.contains(&replace.default_value),
                    "replace {index} default {} is not a root interaction",
                    replace.default_value
                );
            }
            ProtocolInteraction::ChangeActiveSlotInteraction(_) => active_slots += 1,
            _ => {}
        }
    }
    assert!(simples > 300, "simple: {simples}");
    assert!(damage >= 140, "damage: {damage}");
    assert!(serials >= 100, "serial: {serials}");
    assert!(selectors >= 70, "selector: {selectors}");
    assert!(
        stats_conditions >= 60,
        "stats conditions: {stats_conditions}"
    );
    assert!(chargings >= 25, "charging: {chargings}");
    assert!(wieldings >= 25, "wielding: {wieldings}");
    assert!(parallels >= 25, "parallel: {parallels}");
    assert!(conditions >= 25, "conditions: {conditions}");
    assert!(projectiles >= 20, "projectiles: {projectiles}");
    assert!(
        effect_conditions >= 10,
        "effect conditions: {effect_conditions}"
    );
    assert!(
        block_conditions >= 10,
        "block conditions: {block_conditions}"
    );
    assert!(repeats >= 10, "repeats: {repeats}");
    assert!(remove_entities >= 10, "remove entities: {remove_entities}");
    assert!(place_blocks >= 5, "place blocks: {place_blocks}");
    assert!(
        trigger_cooldowns >= 5,
        "trigger cooldowns: {trigger_cooldowns}"
    );
    assert!(
        durability_conditions >= 5,
        "durability conditions: {durability_conditions}"
    );
    assert!(use_blocks >= 5, "use blocks: {use_blocks}");
    assert!(change_stats >= 3, "change stats: {change_stats}");
    assert!(change_states >= 3, "change states: {change_states}");
    assert!(apply_effects >= 3, "apply effects: {apply_effects}");
    assert!(change_blocks >= 2, "change blocks: {change_blocks}");
    assert!(
        grounded_conditions >= 1,
        "grounded conditions: {grounded_conditions}"
    );
    assert!(
        memories_conditions >= 1,
        "memories conditions: {memories_conditions}"
    );
    assert!(clear_effects >= 1, "clear effects: {clear_effects}");
    assert!(break_blocks >= 1, "break blocks: {break_blocks}");
    assert!(first_clicks >= 1, "first clicks: {first_clicks}");
    assert!(
        modify_inventories >= 5,
        "modify inventory: {modify_inventories}"
    );
    assert!(apply_forces >= 10, "apply force: {apply_forces}");
    assert!(use_entities >= 1, "use entity: {use_entities}");
    assert!(
        movement_conditions >= 1,
        "movement conditions: {movement_conditions}"
    );
    assert!(drag_places >= 1, "drag place: {drag_places}");
    assert!(extrude_places >= 1, "extrude place: {extrude_places}");
    assert!(surface_draws >= 1, "surface draw: {surface_draws}");
    assert!(replacements >= 1, "replacements: {replacements}");
    assert!(active_slots >= 1, "active slots: {active_slots}");

    let roots: UpdateRootInteractions = UpdateRootInteractions::decode(&mut Reader::new(
        &packet(&packets, UpdateRootInteractions::ID).payload,
    ))
    .expect("decode roots");
    let roots = roots.interactions.expect("root map");
    assert_eq!(roots.len(), registry.root_interactions.len());
    assert_eq!(
        roots.get(&0).and_then(|root| root.id.as_deref()),
        Some("*Default_Swap")
    );
    for root in roots.values() {
        assert!(root.id.is_some());
        assert!(!root.interactions.is_empty());
        assert!(root
            .interactions
            .iter()
            .all(|index| *index == INTERACTION_NOT_FOUND || interactions.contains_key(index)));
    }

    let chain_hook = roots
        .values()
        .find(|root| root.id.as_deref() == Some("Root_Ability_ChainHook"))
        .expect("Root_Ability_ChainHook");
    assert_eq!(chain_hook.interactions.len(), 1);
    let first = registry
        .interactions
        .get_by_id(chain_hook.interactions[0])
        .expect("chain hook interaction");
    assert_eq!(first.key, "Ability_ChainHook_Cast");

    let unarmed: UpdateUnarmedInteractions = UpdateUnarmedInteractions::decode(&mut Reader::new(
        &packet(&packets, UpdateUnarmedInteractions::ID).payload,
    ))
    .expect("decode unarmed interactions");
    let unarmed = unarmed.interactions.expect("unarmed map");
    assert_eq!(unarmed.get(&InteractionType::SwapFrom), Some(&0));
}

/// T66 crash guard: the code-defined `Debug_Model` and `Debug_Cube` blocks are
/// always present in `UpdateBlockTypes`; the client dereferences their model
/// and face textures while preparing block types.
#[test]
fn debug_block_preloads_carry_models_and_textures() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();
    let decoded = UpdateBlockTypes::decode(&mut Reader::new(
        &packet(&packets, UpdateBlockTypes::ID).payload,
    ))
    .expect("decode UpdateBlockTypes");
    let blocks = decoded.block_types.expect("block map");

    let debug_model_id = registry
        .block_types
        .id_of("Debug_Model")
        .expect("Debug_Model id");
    let debug_model = blocks.get(&debug_model_id).expect("Debug_Model entry");
    assert_eq!(debug_model.name.as_deref(), Some("Debug_Model"));
    assert_eq!(
        debug_model.model.as_deref(),
        Some("Blocks/_Debug/Model.blockymodel")
    );
    assert_eq!(
        debug_model
            .model_texture
            .as_ref()
            .and_then(|textures| textures.first())
            .and_then(|texture| texture.texture.as_deref()),
        Some("Blocks/_Debug/Texture.png")
    );

    let debug_cube_id = registry
        .block_types
        .id_of("Debug_Cube")
        .expect("Debug_Cube id");
    let debug_cube = blocks.get(&debug_cube_id).expect("Debug_Cube entry");
    let textures = debug_cube
        .cube_textures
        .as_ref()
        .and_then(|textures| textures.first())
        .expect("Debug_Cube textures");
    assert_eq!(textures.top.as_deref(), Some("BlockTextures/_Debug/Up.png"));
    assert_eq!(
        textures.bottom.as_deref(),
        Some("BlockTextures/_Debug/Down.png")
    );
}

/// The release client dereferences `Weather.Fog` while cloning the weather
/// store on `WorldLoadFinished`. Java always sends `NearFar(fogDistance[0],
/// fogDistance[1])`, defaulting to `{-96, 1024}`, so every entry must carry it.
#[test]
fn weather_fog_is_always_sent() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();
    let decoded: UpdateWeathers = UpdateWeathers::decode(&mut Reader::new(
        &packet(&packets, UpdateWeathers::ID).payload,
    ))
    .expect("decode weathers");
    let weathers = decoded.weathers.expect("weather map");
    assert_eq!(weathers.len(), registry.weathers.len());
    for (id, weather) in &weathers {
        let fog = weather
            .fog
            .as_ref()
            .unwrap_or_else(|| panic!("weather {id} has no fog"));
        assert!(fog.near.is_finite() && fog.far.is_finite());
    }

    let fog_of = |key: &str| {
        let id = registry
            .weathers
            .id_of(key)
            .unwrap_or_else(|| panic!("weather `{key}` id"));
        weathers[&id].fog.clone().expect("fog")
    };
    // `Creative_Hub` has no `FogDistance` of its own and inherits
    // `Forgotten_Temple`'s value.
    let creative = fog_of("Creative_Hub");
    assert_eq!((creative.near, creative.far), (-32.0, 512.0));
    // An explicitly configured default.
    let blood_moon = fog_of("Blood_Moon");
    assert_eq!((blood_moon.near, blood_moon.far), (-96.0, 1024.0));
    // A configured non-default range.
    let temple = fog_of("Forgotten_Temple");
    assert_eq!((temple.near, temple.far), (-32.0, 512.0));
}

#[test]
fn block_type_interactions_stay_separate_from_item_interactions() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();
    let types: UpdateBlockTypes = UpdateBlockTypes::decode(&mut Reader::new(
        &packet(&packets, UpdateBlockTypes::ID).payload,
    ))
    .expect("decode block types");
    let types = types.block_types.expect("block type map");
    let crystal_id = registry
        .block_types
        .id_of("Rock_Crystal_Yellow_Small")
        .expect("crystal block id");
    // Java's `BlockType` document has no `Interactions` here; the crystal's
    // `Secondary = Lantern_Yellow` lives on the item, which is where the client
    // reads it from. Copying it into the block type made plants use
    // `Block_Primary` instead of the unarmed chain.
    assert_eq!(
        types[&crystal_id].interactions,
        Some(BTreeMap::new()),
        "block type interactions must match the Java golden"
    );

    for key in ["Plant_Reeds_Marsh", "Plant_Reeds_Wet"] {
        let block_id = registry.block_types.id_of(key).expect("reeds block id");
        assert_eq!(
            types[&block_id].interactions,
            Some(BTreeMap::new()),
            "`{key}` must not inherit the item-level `Block_Primary` interaction"
        );
    }
}

/// Java `Item.processConfig` merges the item's own `Interactions`, the unarmed
/// interactions for its `PlayerAnimationsId`, and the default `Empty` map.
/// Missing that merge left block items without their primary/pick roots and
/// made the client abort its item cache while preparing them.
#[test]
fn items_merge_unarmed_interactions_like_java() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();
    let items: UpdateItems =
        UpdateItems::decode(&mut Reader::new(&packet(&packets, UpdateItems::ID).payload))
            .expect("decode items");
    let items = items.items.expect("item map");
    let roots: UpdateRootInteractions = UpdateRootInteractions::decode(&mut Reader::new(
        &packet(&packets, UpdateRootInteractions::ID).payload,
    ))
    .expect("decode root interactions");
    let roots = roots.interactions.expect("root interaction map");

    // `Block_Spawner_Block` has no own `Interactions`; Java fills the Block
    // unarmed map (Primary/Secondary) and the default Empty map.
    let spawner = &items["Block_Spawner_Block"];
    let interactions = spawner.interactions.as_ref().expect("interactions map");
    for interaction_type in [
        InteractionType::Primary,
        InteractionType::Secondary,
        InteractionType::Ability3,
        InteractionType::Use,
        InteractionType::Pick,
        InteractionType::SwapFrom,
    ] {
        assert!(
            interactions.contains_key(&interaction_type),
            "Block_Spawner_Block is missing {interaction_type:?}"
        );
    }

    // The crystal's own Secondary interaction wins over the unarmed fallback.
    let crystal = &items["Rock_Crystal_Yellow_Small"];
    let secondary = crystal
        .interactions
        .as_ref()
        .expect("crystal interactions")
        .get(&InteractionType::Secondary)
        .expect("crystal Secondary");
    assert_eq!(
        registry.root_interactions.id_of("Lantern_Yellow"),
        Some(*secondary)
    );

    // Every item interaction reference must resolve to a root interaction.
    for (key, item) in &items {
        let Some(interactions) = &item.interactions else {
            continue;
        };
        for (interaction_type, root) in interactions {
            assert!(
                *root == INTERACTION_NOT_FOUND || roots.contains_key(root),
                "item {key} {interaction_type:?} references missing root {root}"
            );
        }
    }
}

/// Java `BuilderTool.toPacket` always sends the args array (empty when the
/// tool has none). A null array made the client's item/icon preparation
/// dereference null and abort its whole item cache.
#[test]
fn builder_tools_always_send_their_args_array() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (_, packets) = load();
    let items: UpdateItems =
        UpdateItems::decode(&mut Reader::new(&packet(&packets, UpdateItems::ID).payload))
            .expect("decode items");
    let items = items.items.expect("item map");
    let mut tools = 0;
    for (key, item) in &items {
        let Some(tool) = &item.builder_tool_data else {
            continue;
        };
        tools += 1;
        assert!(
            tool.args.is_some(),
            "{key}: builder tool args must be a (possibly empty) array"
        );
    }
    assert!(tools > 0, "expected builder tools in the item packet");
}

/// Java `BlockGroup.toPacket` sends the group's raw `Blocks` names. The client
/// resolves a held block item's group through this store; a missing
/// `UpdateBlockGroups` packet left it null and crashed on the first block item
/// added to the hotbar.
#[test]
fn block_group_packet_matches_the_asset_pack() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let (registry, packets) = load();
    let decoded: UpdateBlockGroups = UpdateBlockGroups::decode(&mut Reader::new(
        &packet(&packets, UpdateBlockGroups::ID).payload,
    ))
    .expect("decode block groups");
    assert_eq!(decoded.r#type, UpdateType::Init);
    let groups = decoded.groups.expect("block group map");
    assert_eq!(groups.len(), registry.block_groups.len());
    assert!(!groups.is_empty());

    let aqua = groups
        .get("FullBlocks_Aqua")
        .expect("FullBlocks_Aqua group");
    assert_eq!(
        aqua.names.as_deref(),
        Some(&["Rock_Aqua".to_string(), "Rock_Aqua_Cobble".to_string()][..])
    );
    let ledgestone = groups
        .get("FullBlocks_Ledgestone")
        .expect("FullBlocks_Ledgestone group");
    assert_eq!(
        ledgestone.names.as_deref(),
        Some(&["Rock_Ledge".to_string()][..])
    );

    // Group entries are raw block keys, exactly like Java's
    // `BlockGroup.toPacket`; a few legacy keys (`Rock_Ledge`) no longer have a
    // block type, so presence is not required.
    for (key, group) in &groups {
        assert!(
            group.names.is_some(),
            "group `{key}` names must be an array"
        );
    }
}
