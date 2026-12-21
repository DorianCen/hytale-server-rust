//! Round-trips for non-trivial generated field shapes.
//!
//! The default-value tests in `registry.rs` cover every packet but leave
//! variable fields empty. These cases exercise the byte layouts that only
//! appear with real content: struct/map/array combinations, non-string map
//! keys, unions, bit-packed booleans, fixed arrays and JOML vectors.

use std::collections::BTreeMap;

use hytale_protocol::generated::assets::{UpdateInputActionConfigs, UpdateUnarmedInteractions};
use hytale_protocol::generated::common::{
    ActiveAnimationsUpdate, AssetIconProperties, AssetInfo, AssetPath, BlockParticleEvent,
    CalculationType, Cloud, ColorAlpha, EntityStatAddUpdate, EntityStatInitUpdate,
    EntityStatMaxUpdate, EntityStatMaximizeUpdate, EntityStatMinUpdate, EntityStatMinimizeUpdate,
    EntityStatPutModifierUpdate, EntityStatRemoveModifierUpdate, EntityStatResetUpdate,
    EntityStatSetUpdate, EntityStatUpdate, EntityStatsUpdate, InputActionConfig,
    InputActionTrigger, InputGamepadButton, InputKey, InteractionSyncData, InteractionType,
    ItemArmor, ItemBase, ItemCategory, ItemGridInfoDisplayMode, ItemLibrary, Modifier,
    MovementStates, Particle, ParticleAnimationFrame, Position, Rangeb, ResistanceModifier, Size,
    SubCategoryDefinition, SyncInteractionChain, UpdateType,
};
use hytale_protocol::generated::player::ClientInputAction;
use hytale_protocol::generated::wire::Wire;
use hytale_protocol::generated::world::{
    AddBoundedChunkGrid, RemoveChunkGrid, ServerSetBlock, SetChunk, SetColumn,
    SpawnFluidParticleSystem, UpdateBlockDamages,
};
use hytale_protocol::io::{ProtocolError, Reader, Writer};

fn roundtrip<T>(value: &T) -> T
where
    T: Wire + PartialEq + std::fmt::Debug,
{
    let mut writer = Writer::new();
    value.encode(&mut writer).expect("encode");
    assert_eq!(
        writer.len(),
        value.compute_size().expect("compute size"),
        "computed size must match encoded size"
    );

    let mut reader = Reader::new(writer.as_slice());
    let decoded = T::decode(&mut reader).expect("decode");
    assert!(reader.is_empty(), "decode must consume exactly one value");
    assert_eq!(&decoded, value);
    decoded
}

#[test]
fn bit_packed_booleans_and_nullable_structs() {
    let value = AssetInfo {
        path: Some(AssetPath {
            pack: Some("base".to_string()),
            path: Some("Server/Blocks.json".to_string()),
        }),
        old_path: None,
        is_deleted: true,
        is_new: true,
        last_modification_date: 1_700_000_000,
        last_modification_username: Some("steve".to_string()),
    };
    roundtrip(&value);
}

#[test]
fn maps_of_arrays_of_structs() {
    let mut stats = BTreeMap::new();
    stats.insert(
        7,
        vec![Modifier {
            target: Default::default(),
            calculation_type: Default::default(),
            amount: 1.5,
        }],
    );
    let mut resistance = BTreeMap::new();
    resistance.insert(
        "Physical".to_string(),
        vec![ResistanceModifier {
            calculation_type: Default::default(),
            amount: 0.25,
        }],
    );
    let armor = ItemArmor {
        armor_slot: Default::default(),
        cosmetics_to_hide: Some(vec![Default::default()]),
        stat_modifiers: Some(stats),
        base_damage_resistance: 0.5,
        damage_resistance: Some(resistance),
        damage_enhancement: None,
        damage_class_enhancement: None,
        movement_settings: None,
    };
    roundtrip(&armor);
}

#[test]
fn numeric_and_enum_map_keys() {
    let mut interactions = BTreeMap::new();
    interactions.insert(InteractionType::Primary, 3);
    interactions.insert(InteractionType::Secondary, 4);
    roundtrip(&UpdateUnarmedInteractions {
        r#type: UpdateType::Init,
        interactions: Some(interactions),
    });
}

#[test]
fn float_keyed_maps_are_ordered_pairs() {
    let cloud = Cloud {
        texture: Some("Clouds/Default".to_string()),
        speeds: Some(vec![(0.5, 1.0), (1.5, 2.0)]),
        colors: Some(vec![(0.25, ColorAlpha::default())]),
    };
    roundtrip(&cloud);
}

#[test]
fn arrays_of_maps() {
    let mut first = BTreeMap::new();
    first.insert(1, "one".to_string());
    first.insert(2, "two".to_string());
    let library = ItemLibrary {
        items: None,
        block_map: Some(vec![BTreeMap::new(), first]),
    };
    roundtrip(&library);
}

#[test]
fn fixed_array_and_variable_byte_array() {
    let mut heightmap = vec![0i32; 1024];
    heightmap[0] = 64;
    heightmap[1023] = -1;
    let column = SetColumn {
        chunk_grid_network_id: 7,
        x: 4,
        z: -5,
        heightmap,
        tintmap: vec![1, 2, 3, 4],
    };
    let decoded = roundtrip(&column);
    assert_eq!(decoded.chunk_grid_network_id, 7);
}

#[test]
fn arrays_with_nullable_elements_round_trip() {
    fn roundtrip_wire<T>(value: &T) -> T
    where
        T: Wire + PartialEq + std::fmt::Debug,
    {
        let mut writer = Writer::new();
        value.encode(&mut writer).expect("encode");
        let mut reader = Reader::new(writer.as_slice());
        let decoded = T::decode(&mut reader).expect("decode");
        assert!(reader.is_empty(), "decode must consume exactly one value");
        assert_eq!(&decoded, value);
        decoded
    }

    let chain = SyncInteractionChain {
        interaction_data: Some(vec![
            Some(InteractionSyncData::default()),
            None,
            Some(InteractionSyncData::default()),
        ]),
        ..Default::default()
    };
    let mut writer = Writer::new();
    chain.encode(&mut writer).expect("encode chain");
    // Fixed block (65) + array length (1) + presence bitfield (1) + two
    // non-null InteractionSyncData fixed blocks (2 * 169).
    assert_eq!(writer.len(), 65 + 1 + 1 + 2 * 169);
    assert_eq!(writer.as_slice()[66], 0b0000_0101);
    roundtrip_wire(&chain);

    let animations = ActiveAnimationsUpdate {
        active_animations: vec![Some("Idle".to_string()), None, Some("Walk".to_string())],
    };
    let mut writer = Writer::new();
    animations.encode(&mut writer).expect("encode animations");
    // Length (1) + presence bitfield (1) + "Idle" (5) + "Walk" (5).
    assert_eq!(writer.len(), 1 + 1 + 5 + 5);
    assert_eq!(writer.as_slice()[1], 0b0000_0101);
    roundtrip_wire(&animations);
}

#[test]
fn entity_stat_update_union_round_trips_all_variants() {
    let mut init_modifiers = BTreeMap::new();
    init_modifiers.insert(
        "base".to_string(),
        Modifier {
            target: Default::default(),
            calculation_type: CalculationType::Multiplicative,
            amount: 1.5,
        },
    );
    let variants = [
        EntityStatUpdate::EntityStatInitUpdate(EntityStatInitUpdate {
            predictable: true,
            value: 100.0,
            modifiers: init_modifiers,
        }),
        EntityStatUpdate::EntityStatPutModifierUpdate(EntityStatPutModifierUpdate {
            predictable: true,
            key: "rage".to_string(),
            modifier: Modifier {
                target: Default::default(),
                calculation_type: CalculationType::Additive,
                amount: 12.25,
            },
        }),
        EntityStatUpdate::EntityStatRemoveModifierUpdate(EntityStatRemoveModifierUpdate {
            predictable: true,
            key: "rage".to_string(),
        }),
        EntityStatUpdate::EntityStatAddUpdate(EntityStatAddUpdate {
            predictable: false,
            amount: -5.5,
        }),
        EntityStatUpdate::EntityStatSetUpdate(EntityStatSetUpdate {
            predictable: true,
            value: 42.0,
        }),
        EntityStatUpdate::EntityStatMinimizeUpdate(EntityStatMinimizeUpdate { predictable: true }),
        EntityStatUpdate::EntityStatMaximizeUpdate(EntityStatMaximizeUpdate { predictable: true }),
        EntityStatUpdate::EntityStatResetUpdate(EntityStatResetUpdate { predictable: false }),
        EntityStatUpdate::EntityStatMinUpdate(EntityStatMinUpdate {
            predictable: true,
            value: 0.5,
        }),
        EntityStatUpdate::EntityStatMaxUpdate(EntityStatMaxUpdate {
            predictable: false,
            value: 200.0,
        }),
    ];

    for (index, variant) in variants.iter().enumerate() {
        assert_eq!(variant.type_id(), index as u32);
        let mut writer = Writer::new();
        variant.encode(&mut writer).expect("encode stat update");
        assert_eq!(
            writer.len(),
            variant.compute_size().expect("compute stat update size")
        );
        assert_eq!(writer.as_slice()[0], index as u8);
        let mut reader = Reader::new(writer.as_slice());
        let decoded = EntityStatUpdate::decode(&mut reader).expect("decode stat update");
        assert!(reader.is_empty());
        assert_eq!(&decoded, variant);
    }

    let mut updates = BTreeMap::new();
    updates.insert(3, variants.into_iter().collect());
    roundtrip(&EntityStatsUpdate {
        entity_stat_updates: updates,
    });

    assert!(matches!(
        EntityStatUpdate::decode(&mut Reader::new(&[10])),
        Err(ProtocolError::InvalidEnum {
            type_name: "EntityStatUpdate",
            value: 10
        })
    ));
}

#[test]
fn input_action_configs_round_trip_with_keys_and_trigger_maps() {
    let mut trigger_map = BTreeMap::new();
    trigger_map.insert(InputActionTrigger::Started, 101);
    trigger_map.insert(InputActionTrigger::Completed, 102);
    let mut actions = BTreeMap::new();
    actions.insert(
        1,
        InputActionConfig {
            id: Some("forward".to_string()),
            setting_name_loc_key: Some("controls.forward".to_string()),
            setting_description_loc_key: Some("controls.forward.desc".to_string()),
            pack_name: Some("Hytale".to_string()),
            scancode: Some(InputKey::W),
            keycode: Some(InputKey::Up),
            modifiers: 2,
            gamepad_button: Some(InputGamepadButton::North),
            interactions: Some(trigger_map),
        },
    );
    actions.insert(2, InputActionConfig::default());

    let value = UpdateInputActionConfigs {
        r#type: UpdateType::AddOrUpdate,
        max_id: 2,
        input_actions: Some(actions),
    };
    let decoded = roundtrip(&value);
    assert_eq!(decoded.r#type, UpdateType::AddOrUpdate);
    assert_eq!(decoded.max_id, 2);
    let decoded_actions = decoded.input_actions.expect("input actions");
    assert_eq!(decoded_actions.len(), 2);
    let first = decoded_actions.get(&1).expect("first action");
    assert_eq!(first.id.as_deref(), Some("forward"));
    assert_eq!(first.scancode, Some(InputKey::W));
    assert_eq!(first.keycode, Some(InputKey::Up));
    assert_eq!(first.modifiers, 2);
    assert_eq!(first.gamepad_button, Some(InputGamepadButton::North));
    assert_eq!(
        first
            .interactions
            .as_ref()
            .expect("interactions")
            .get(&InputActionTrigger::Completed),
        Some(&102)
    );
    assert_eq!(decoded_actions.get(&2), Some(&InputActionConfig::default()));

    roundtrip(&UpdateInputActionConfigs {
        r#type: UpdateType::Init,
        max_id: 0,
        input_actions: None,
    });

    assert_eq!(InputKey::W.value(), 22);
    assert_eq!(InputKey::from_value(22).expect("key W"), InputKey::W);
    assert!(InputKey::from_value(999).is_err());
}

#[test]
fn client_input_action_round_trips_all_triggers() {
    for trigger in [
        InputActionTrigger::Started,
        InputActionTrigger::Completed,
        InputActionTrigger::Canceled,
    ] {
        let value = ClientInputAction {
            action_id: "jump".to_string(),
            trigger,
        };
        let decoded = roundtrip(&value);
        assert_eq!(decoded.action_id, "jump");
        assert_eq!(decoded.trigger, trigger);
    }
}

#[test]
fn chunk_grid_packets_round_trip_and_carry_grid_ids() {
    let add = AddBoundedChunkGrid {
        chunk_grid_network_id: 4242,
        x_size: 8,
        y_size: 4,
        z_size: 2,
        attached_entity_network_id: 77,
        local_pivot_point: hytale_protocol::generated::wire::Vector3f {
            x: 1.5,
            y: 2.5,
            z: 3.5,
        },
    };
    let mut writer = Writer::new();
    add.encode(&mut writer).expect("encode add grid");
    assert_eq!(writer.len(), 23);
    assert_eq!(&writer.as_slice()[..4], &4242i32.to_le_bytes());
    let decoded = roundtrip(&add);
    assert_eq!(decoded.chunk_grid_network_id, 4242);
    assert_eq!(decoded.x_size, 8);
    assert_eq!(decoded.attached_entity_network_id, 77);

    let remove = RemoveChunkGrid {
        chunk_grid_network_id: 4242,
    };
    let mut writer = Writer::new();
    remove.encode(&mut writer).expect("encode remove grid");
    assert_eq!(writer.len(), 4);
    assert_eq!(writer.as_slice(), &4242i32.to_le_bytes());
    assert_eq!(roundtrip(&remove).chunk_grid_network_id, 4242);

    let chunk = SetChunk {
        chunk_grid_network_id: 4242,
        x: 1,
        y: -2,
        z: 3,
        local_light: Some(vec![-1, 0, 1]),
        global_light: None,
        data: Some(vec![7, 8, 9]),
    };
    let decoded = roundtrip(&chunk);
    assert_eq!(decoded.chunk_grid_network_id, 4242);
    assert_eq!(decoded.data, Some(vec![7, 8, 9]));

    let block = ServerSetBlock {
        chunk_grid_network_id: 4242,
        x: 1,
        y: 2,
        z: 3,
        block_id: 99,
        filler: 4,
        rotation: 5,
    };
    let decoded = roundtrip(&block);
    assert_eq!(decoded.chunk_grid_network_id, 4242);

    let damages = UpdateBlockDamages {
        chunk_grid_network_id: 4242,
        x: 1,
        y: 2,
        z: 3,
        cmds: Vec::new(),
    };
    let decoded = roundtrip(&damages);
    assert_eq!(decoded.chunk_grid_network_id, 4242);
}

#[test]
fn movement_states_uses_five_bytes_with_new_flags() {
    let states = MovementStates {
        passenger: true,
        turning_left: true,
        turning_right: true,
        extra_jumps_used: 3,
        ..Default::default()
    };
    let mut writer = Writer::new();
    states.encode(&mut writer).expect("encode movement states");
    assert_eq!(writer.as_slice(), [0u8, 0, 0x80, 0x03, 3]);
    let decoded = roundtrip(&states);
    assert!(decoded.passenger);
    assert!(decoded.turning_left);
    assert!(decoded.turning_right);
    assert_eq!(decoded.extra_jumps_used, 3);

    let default_states = MovementStates::default();
    let mut writer = Writer::new();
    default_states
        .encode(&mut writer)
        .expect("encode default movement states");
    assert_eq!(writer.as_slice(), [0u8; 5]);
    roundtrip(&default_states);
}

#[test]
fn spawn_fluid_particle_system_round_trips_with_optional_position() {
    let value = SpawnFluidParticleSystem {
        fluid_id: 1001,
        particle_type: BlockParticleEvent::Break,
        position: Some(Position {
            x: 1.5,
            y: 64.25,
            z: -3.5,
        }),
    };
    let mut writer = Writer::new();
    value.encode(&mut writer).expect("encode fluid particles");
    assert_eq!(writer.len(), 30);
    let decoded = roundtrip(&value);
    assert_eq!(decoded.fluid_id, 1001);
    assert_eq!(decoded.particle_type, BlockParticleEvent::Break);
    assert_eq!(decoded.position.expect("position").y, 64.25);

    let none = SpawnFluidParticleSystem {
        fluid_id: 2,
        particle_type: BlockParticleEvent::Walk,
        position: None,
    };
    let mut writer = Writer::new();
    none.encode(&mut writer).expect("encode without position");
    assert_eq!(writer.len(), 30);
    roundtrip(&none);
}

#[test]
fn sync_interaction_chain_input_action_fields_round_trip() {
    let chain = SyncInteractionChain {
        input_action_id: Some("jump".to_string()),
        input_action_trigger: InputActionTrigger::Started,
        interaction_data: Some(vec![Some(InteractionSyncData {
            chunk_grid_network_id: 7,
            ..Default::default()
        })]),
        ..Default::default()
    };
    let decoded = roundtrip(&chain);
    assert_eq!(decoded.input_action_id.as_deref(), Some("jump"));
    assert_eq!(decoded.input_action_trigger, InputActionTrigger::Started);
    let data = decoded.interaction_data.expect("interaction data");
    assert_eq!(
        data[0]
            .as_ref()
            .expect("interaction sync data")
            .chunk_grid_network_id,
        7
    );
}

#[test]
fn item_base_required_and_nullable_fields_round_trip() {
    let mut interactions = BTreeMap::new();
    interactions.insert(InteractionType::Primary, 12);
    interactions.insert(InteractionType::Secondary, 13);
    let value = ItemBase {
        id: Some("hytale:sword".to_string()),
        model: Some("Items/Sword".to_string()),
        scale: 1.25,
        texture: Some("Items/Sword.png".to_string()),
        animation: Some("Idle".to_string()),
        player_animations_id: Some("Sword".to_string()),
        use_player_animations: true,
        max_stack: 1,
        reticle_index: 2,
        icon: Some("Icons/Sword.png".to_string()),
        item_level: 10,
        quality_index: 3,
        variant: true,
        categories: Some(vec!["weapons".to_string(), "swords".to_string()]),
        sub_category: Some("one_handed".to_string()),
        durability: 150.5,
        sound_event_index: 7,
        item_sound_set_index: 2,
        interactions: Some(interactions),
        tag_indexes: Some(vec![1, 2, 3]),
        display_entity_stats_hud: Some(vec![0, 4]),
        clips_geometry: true,
        render_deployable_preview: true,
        ..Default::default()
    };
    let decoded = roundtrip(&value);
    assert_eq!(decoded.id.as_deref(), Some("hytale:sword"));
    assert_eq!(decoded.model.as_deref(), Some("Items/Sword"));
    assert_eq!(decoded.max_stack, 1);
    assert_eq!(decoded.categories.as_ref().map(Vec::len), Some(2));
    assert_eq!(decoded.tag_indexes, Some(vec![1, 2, 3]));
    assert_eq!(decoded.display_entity_stats_hud, Some(vec![0, 4]));
    assert!(decoded.clips_geometry);
    assert!(decoded.render_deployable_preview);
}

#[test]
fn item_category_nested_entries_round_trip() {
    let category = ItemCategory {
        id: "weapons".to_string(),
        name: Some("Weapons".to_string()),
        icon: Some("Icons/Weapons.png".to_string()),
        order: 4,
        info_display_mode: ItemGridInfoDisplayMode::Adjacent,
        children: Some(vec![ItemCategory {
            id: "swords".to_string(),
            name: Some("Swords".to_string()),
            order: 1,
            info_display_mode: ItemGridInfoDisplayMode::Tooltip,
            ..Default::default()
        }]),
        sub_categories: Some(vec![SubCategoryDefinition {
            id: "two_handed".to_string(),
            name: Some("Two Handed".to_string()),
            description: Some("Heavy blades".to_string()),
            order: 2,
        }]),
    };
    let decoded = roundtrip(&category);
    assert_eq!(decoded.id, "weapons");
    assert_eq!(decoded.order, 4);
    assert_eq!(decoded.info_display_mode, ItemGridInfoDisplayMode::Adjacent);
    let children = decoded.children.expect("children");
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].id, "swords");
    let sub_categories = decoded.sub_categories.expect("sub categories");
    assert_eq!(sub_categories.len(), 1);
    assert_eq!(sub_categories[0].id, "two_handed");
}

#[test]
fn particle_animation_frames_map_is_always_encoded() {
    let mut frames = BTreeMap::new();
    frames.insert(
        0,
        ParticleAnimationFrame {
            frame_index: Some(Rangeb { min: 0, max: 3 }),
            opacity: 1.0,
            ..Default::default()
        },
    );
    frames.insert(1, ParticleAnimationFrame::default());
    let particle = Particle {
        texture_path: Some("Particles/smoke.png".to_string()),
        frame_size: Some(Size {
            width: 32,
            height: 64,
        }),
        initial_animation_frame: Some(ParticleAnimationFrame {
            frame_index: Some(Rangeb { min: 1, max: 2 }),
            opacity: 0.5,
            ..Default::default()
        }),
        animation_frames: frames,
        ..Default::default()
    };
    let decoded = roundtrip(&particle);
    assert_eq!(decoded.texture_path.as_deref(), Some("Particles/smoke.png"));
    assert_eq!(decoded.animation_frames.len(), 2);
    assert!(decoded.animation_frames[&0].frame_index.is_some());

    let empty = Particle::default();
    let mut writer = Writer::new();
    empty.encode(&mut writer).expect("encode empty particle");
    assert_eq!(writer.len(), 145 + 1);
    assert_eq!(&writer.as_slice()[141..145], &0i32.to_le_bytes());
    roundtrip(&empty);
}

#[test]
fn joml_vectors_are_three_and_two_float_components() {
    let value = AssetIconProperties {
        scale: 1.0,
        translation: Some(hytale_protocol::generated::wire::Vector2f { x: 1.0, y: 2.0 }),
        rotation: Some(hytale_protocol::generated::wire::Vector3f {
            x: 3.0,
            y: 4.0,
            z: 5.0,
        }),
    };
    roundtrip(&value);
}
