//! World-thread view changes: demand ticks, unloads and events.

use std::path::PathBuf;

use hytale_protocol::generated::common::ArmorVisibilityOption;
use hytale_protocol::generated::wire::NetworkChannel;
use hytale_server::{PlaceBlockOptions, WorldEvent, WorldThread, WorldThreadOptions};
use hytale_world::chunk::stream::DEFAULT_COMPRESSION_LEVEL;
use hytale_world::world_clock::parse_iso8601;
use hytale_world::world_config::{WorldConfig, WorldUuid};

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

fn temp_dir(name: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "hytale-world-thread-{}-{nonce}-{name}",
        std::process::id()
    ))
}

#[test]
fn an_extracted_asset_pack_can_boot_a_world() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }

    let save_dir = temp_dir("directory-pack");
    let pack = repo_root().join("Assets/extracted");
    let (thread, start) =
        hytale_server::WorldThread::spawn(hytale_server::WorldThreadOptions::with_defaults(
            hytale_server::GeneratorOptions {
                assets_pack: pack.clone(),
                assets_root: pack,
                world_dir: repo_root().join("testdata/legacy/build258/Default"),
                workers: 1,
            },
            save_dir.clone(),
        ))
        .expect("the extracted directory pack boots");
    assert_eq!(start.initial_loads, 1);
    thread.shutdown().expect("shutdown");
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn config_assets_are_cached_per_world() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }

    let save_dir = temp_dir("config-cache");
    let options = WorldThreadOptions::with_defaults(
        hytale_server::GeneratorOptions {
            assets_pack: repo_root().join("Assets/Assets.zip"),
            assets_root: repo_root().join("Assets/extracted"),
            world_dir: repo_root().join("testdata/legacy/build258/Default"),
            workers: 1,
        },
        save_dir.clone(),
    );
    let (thread, _start) = WorldThread::spawn(options).expect("spawn the world thread");

    let first = thread.config_asset_packets().expect("first config burst");
    let second = thread.config_asset_packets().expect("second config burst");
    assert!(
        std::sync::Arc::ptr_eq(&first, &second),
        "sessions must share one encoded ConfigAssets"
    );
    let ids: Vec<u32> = first.packets.iter().map(|packet| packet.id).collect();
    assert_eq!(
        ids,
        vec![
            41, 87, 65, 42, 63, 83, 61, 84, 40, 44, 45, 43, 55, 57, 56, 52, 72, 51, 85, 47, 54, 46,
            78, 48, 49, 50, 53, 58, 59, 60, 62, 66, 67, 95, 68, 73, 74, 75, 79, 80, 81, 82, 88, 89,
            90, 91, 92, 93, 94,
        ]
    );
    assert!(!first.tags.is_empty());

    thread.shutdown().expect("shutdown");
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn revealed_map_markers_persist_with_the_player() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let save_dir = temp_dir("revealed-markers");
    let options = WorldThreadOptions::with_defaults(
        hytale_server::GeneratorOptions {
            assets_pack: repo_root().join("Assets/Assets.zip"),
            assets_root: repo_root().join("Assets/extracted"),
            world_dir: repo_root().join("testdata/legacy/build258/Default"),
            workers: 1,
        },
        save_dir.clone(),
    );
    let (thread, start) = WorldThread::spawn(options).expect("spawn the world thread");
    let uuid = start.player_uuid.parse().expect("player uuid");
    let markers = std::collections::BTreeSet::from(["block:4:201:4".to_string()]);
    thread
        .save_player_revealed_markers(uuid, markers.clone())
        .expect("save markers");
    assert_eq!(
        thread
            .player_snapshot(uuid)
            .expect("player snapshot")
            .revealed_markers,
        markers
    );
    thread.shutdown().expect("shutdown");

    let (thread, _) = WorldThread::spawn(WorldThreadOptions::with_defaults(
        hytale_server::GeneratorOptions {
            assets_pack: repo_root().join("Assets/Assets.zip"),
            assets_root: repo_root().join("Assets/extracted"),
            world_dir: repo_root().join("testdata/legacy/build258/Default"),
            workers: 1,
        },
        save_dir.clone(),
    ))
    .expect("reopen the world thread");
    assert_eq!(
        thread
            .player_snapshot(uuid)
            .expect("player snapshot")
            .revealed_markers,
        markers
    );
    thread.shutdown().expect("shutdown");
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn block_health_load_and_delta_packets_use_absolute_health() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let save_dir = temp_dir("block-health-packets");
    let options = WorldThreadOptions::with_defaults(
        hytale_server::GeneratorOptions {
            assets_pack: repo_root().join("Assets/Assets.zip"),
            assets_root: repo_root().join("Assets/extracted"),
            world_dir: repo_root().join("testdata/legacy/build258/Default"),
            workers: 1,
        },
        save_dir.clone(),
    );
    let (thread, _start) = WorldThread::spawn(options).expect("spawn the world thread");
    thread.load_chunk(0, 0).expect("load the chunk");
    let stone = thread
        .block_id_for_item("Rock_Stone")
        .expect("block lookup")
        .expect("Rock_Stone block");
    thread.set_block(4, 200, 4, stone).expect("place stone");
    assert!((thread.damage_block(4, 200, 4, 0.25).expect("damage") - 0.75).abs() < 1e-6);

    let load = thread
        .block_damage_packets(Some((0, 0)))
        .expect("load packets");
    let hytale_server::BlockDamagePacket::Single(packet) = &load[0] else {
        panic!("one damaged block must use UpdateBlockDamage");
    };
    assert_eq!(
        (
            packet.block_position.x,
            packet.block_position.y,
            packet.block_position.z,
        ),
        (4, 200, 4)
    );
    assert!((packet.damage - 0.75).abs() < 1e-6);
    assert_eq!(packet.delta, 0.0);

    let deltas = thread
        .block_damage_packets_for_deltas(&[hytale_world::simulation::BlockHealthDelta {
            x: 4,
            y: 200,
            z: 4,
            delta: -0.25,
        }])
        .expect("delta packets");
    let hytale_server::BlockDamagePacket::Single(packet) = &deltas[0] else {
        panic!("one delta must use UpdateBlockDamage");
    };
    assert!((packet.damage - 0.75).abs() < 1e-6);
    assert!((packet.delta + 0.25).abs() < 1e-6);

    thread.set_block(4, 200, 4, 0).expect("remove stone");
    assert!(thread
        .block_damage_packets(Some((0, 0)))
        .expect("cleared packets")
        .is_empty());

    thread.shutdown().expect("shutdown");
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn ticks_the_view_and_unloads_chunks_that_leave_it() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }

    let save_dir = temp_dir("view");
    let options = WorldThreadOptions::with_defaults(
        hytale_server::GeneratorOptions {
            assets_pack: repo_root().join("Assets/Assets.zip"),
            assets_root: repo_root().join("Assets/extracted"),
            world_dir: repo_root().join("testdata/legacy/build258/Default"),
            workers: 1,
        },
        save_dir.clone(),
    );
    // Defaults: radius 0 around the player chunk, one chunk per tick.
    let (thread, start) = WorldThread::spawn(options).expect("spawn the world thread");
    assert_eq!(start.initial_loads, 1);

    let mut generated = 0;
    loop {
        let tick = thread.tick().expect("tick");
        generated += tick.generated;
        if tick.remaining == 0 {
            break;
        }
    }
    assert_eq!(generated, 1);
    assert_eq!(
        thread.try_event(),
        Some(WorldEvent::ChunkLoaded {
            x: start.player_chunk.0,
            z: start.player_chunk.1,
            generated: true,
        })
    );

    // The connection task turns the event into this batch and writes the
    // frames to the chunk stream.
    let batch = thread
        .chunk_packets(start.player_chunk.0, start.player_chunk.1, false)
        .expect("encode the chunk packets");
    assert_eq!((batch.x, batch.z), start.player_chunk);
    assert!(!batch.packets.is_empty());
    assert!(batch
        .packets
        .iter()
        .all(|packet| packet.channel == NetworkChannel::Chunks));
    let frames = batch
        .frames(DEFAULT_COMPRESSION_LEVEL)
        .expect("frame the batch");
    assert_eq!(frames.len(), batch.packets.len());
    assert!(frames.iter().all(|frame| frame.len() > 8));

    // Move one chunk away: the old chunk leaves the view and is saved/unloaded,
    // and the new center is queued instead.
    let view = thread
        .set_view(start.player_chunk.0 + 1, start.player_chunk.1, 0)
        .expect("set view");
    assert_eq!(view.queued, 1);
    assert_eq!(view.unloaded, 1);

    let tick = thread.tick().expect("tick the new view");
    assert_eq!(tick.generated, 1);
    assert_eq!(tick.remaining, 0);

    let mut unloaded = false;
    let mut loaded_new = false;
    while let Some(event) = thread.try_event() {
        match event {
            WorldEvent::ChunkUnloaded { x, z } => {
                unloaded = true;
                assert_eq!((x, z), start.player_chunk);
            }
            WorldEvent::ChunkLoaded { x, z, generated } => {
                assert!(generated);
                if (x, z) == (start.player_chunk.0 + 1, start.player_chunk.1) {
                    loaded_new = true;
                }
            }
        }
    }
    assert!(unloaded);
    assert!(loaded_new);

    assert!(thread.shutdown().expect("shutdown") >= 1);
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn saved_equipment_loads_and_unknown_items_fall_back() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }

    let save_dir = temp_dir("equipment");
    let players_dir = save_dir.join("players");
    std::fs::create_dir_all(&players_dir).expect("create players directory");
    let source = std::fs::read_to_string(
        repo_root()
            .join("testdata/golden/server/player-data/22345678-1234-5678-9abc-def012345678.json"),
    )
    .expect("read the Java equipment fixture")
    .replace("Weapon_Longsword_Adamantite", "Missing_Hotbar_Item")
    .replace("Armor_Adamantite_Chest", "Missing_Armor_Item");
    std::fs::write(
        players_dir.join("22345678-1234-5678-9abc-def012345678.json"),
        source,
    )
    .expect("write the player save");

    let options = WorldThreadOptions::with_defaults(
        hytale_server::GeneratorOptions {
            assets_pack: repo_root().join("Assets/Assets.zip"),
            assets_root: repo_root().join("Assets/extracted"),
            world_dir: repo_root().join("testdata/legacy/build258/Default"),
            workers: 1,
        },
        save_dir.clone(),
    );
    let (thread, start) = WorldThread::spawn(options).expect("spawn the world thread");
    assert_eq!(start.player_uuid, "22345678-1234-5678-9abc-def012345678");

    let appearance = thread.player_appearance().expect("player appearance");
    let model = appearance.model.expect("saved model");
    assert_eq!(model.id, "Player");
    assert_eq!(model.scale, 1.0);
    assert_eq!(
        appearance.armor[0].as_deref(),
        Some("Armor_Adamantite_Head")
    );
    assert_eq!(appearance.armor[1], None, "unknown armor id must fall back");
    assert_eq!(
        appearance.armor[2].as_deref(),
        Some("Armor_Adamantite_Hands")
    );
    assert_eq!(
        appearance.armor[3].as_deref(),
        Some("Armor_Adamantite_Legs")
    );
    assert_eq!(
        appearance.right_hand, None,
        "unknown hotbar item must fall back"
    );
    assert_eq!(appearance.left_hand.as_deref(), Some("Potion_Health"));

    thread.shutdown().expect("shutdown");
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn block_edits_resolve_items_and_survive_save_reload() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }

    let save_dir = temp_dir("block-edit");
    let options = || {
        WorldThreadOptions::with_defaults(
            hytale_server::GeneratorOptions {
                assets_pack: repo_root().join("Assets/Assets.zip"),
                assets_root: repo_root().join("Assets/extracted"),
                world_dir: repo_root().join("testdata/legacy/build258/Default"),
                workers: 1,
            },
            save_dir.clone(),
        )
    };
    let (thread, start) = WorldThread::spawn(options()).expect("spawn the world thread");
    while thread.tick().expect("tick").remaining > 0 {}

    let rock = thread
        .block_id_for_item("Rock_Stone")
        .expect("resolve Rock_Stone")
        .expect("Rock_Stone is a block item");
    assert!(rock > 0);
    assert_eq!(
        thread
            .block_id_for_item("Weapon_Longsword_Adamantite")
            .expect("resolve sword"),
        None,
        "non-block items must not place a block"
    );
    assert_eq!(
        thread
            .block_id_for_item("Definitely_Not_An_Item")
            .expect("resolve unknown item"),
        None
    );

    let (x, y, z) = (
        start.player_chunk.0 * 32 + 8,
        200,
        start.player_chunk.1 * 32 + 8,
    );
    assert_eq!(thread.get_block(x, y, z).expect("read before"), Some(0));
    assert_eq!(
        thread.place_block(x, y, z, rock).expect("place the block"),
        Some((0, rock))
    );
    assert_eq!(thread.get_block(x, y, z).expect("read after"), Some(rock));
    assert!(thread.save().expect("save") >= 1);
    thread.shutdown().expect("shutdown");

    let (thread, _start) = WorldThread::spawn(options()).expect("respawn the world thread");
    while thread.tick().expect("tick").remaining > 0 {}
    assert_eq!(
        thread.get_block(x, y, z).expect("read reloaded"),
        Some(rock),
        "block edit must survive save/reload"
    );
    thread.shutdown().expect("shutdown");
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn registered_views_share_chunks_and_release_them_on_teardown() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }

    let save_dir = temp_dir("registered-views");
    let options = WorldThreadOptions::with_defaults(
        hytale_server::GeneratorOptions {
            assets_pack: repo_root().join("Assets/Assets.zip"),
            assets_root: repo_root().join("Assets/extracted"),
            world_dir: repo_root().join("testdata/legacy/build258/Default"),
            workers: 1,
        },
        save_dir.clone(),
    );
    let (thread, start) = WorldThread::spawn(options).expect("spawn the world thread");
    let shared = (start.player_chunk.0 + 5, start.player_chunk.1 + 5);

    // The first session view replaces the startup base view.
    let first = thread
        .add_view(shared.0, shared.1, 0)
        .expect("register first view");
    let second = thread
        .add_view(shared.0, shared.1, 0)
        .expect("register second view");
    while thread.tick().expect("tick").remaining > 0 {}
    assert!(thread
        .loaded_chunks()
        .expect("loaded chunks")
        .contains(&shared));

    // One viewer leaving keeps terrain its peer still needs.
    let report = thread.remove_view(first).expect("remove first view");
    assert_eq!(report.unloaded, 0);
    assert!(thread
        .loaded_chunks()
        .expect("loaded chunks")
        .contains(&shared));

    // The last viewer releases it.
    let report = thread.remove_view(second).expect("remove second view");
    assert_eq!(report.unloaded, 1);
    assert!(!thread
        .loaded_chunks()
        .expect("loaded chunks")
        .contains(&shared));

    thread.shutdown().expect("shutdown");
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn player_snapshot_round_trips_a_session_transform() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }

    let save_dir = temp_dir("player-snapshot");
    let options = || {
        WorldThreadOptions::with_defaults(
            hytale_server::GeneratorOptions {
                assets_pack: repo_root().join("Assets/Assets.zip"),
                assets_root: repo_root().join("Assets/extracted"),
                world_dir: repo_root().join("testdata/legacy/build258/Default"),
                workers: 1,
            },
            save_dir.clone(),
        )
    };
    let uuid: WorldUuid = "12345678-1234-5678-9abc-def012345678"
        .parse()
        .expect("player UUID");
    let transform = hytale_world::player_data::PlayerTransform::new(
        hytale_world::player_data::Position {
            x: 41.5,
            y: 200.0,
            z: -17.25,
        },
        hytale_world::player_data::Rotation {
            pitch: 0.25,
            yaw: 1.5,
            roll: 0.0,
        },
    );

    let (thread, _start) = WorldThread::spawn(options()).expect("spawn the world thread");
    let initial = thread.player_snapshot(uuid).expect("initial snapshot");
    assert_eq!(
        thread.player_snapshot(uuid).expect("second snapshot"),
        initial
    );
    let mut inventory = initial.inventory.clone();
    inventory
        .hotbar
        .container
        .set_slot(
            0,
            Some(
                hytale_inventory::ItemStack::from_fields(
                    "Rock_Stone",
                    5,
                    0.0,
                    0.0,
                    None,
                    None,
                    false,
                )
                .expect("inventory stack"),
            ),
        )
        .expect("set hotbar");
    thread
        .save_player_state(uuid, transform, inventory.clone())
        .expect("save player state");
    thread.save_player_health(uuid, 37.5).expect("save health");
    let mut crafting = hytale_world::crafting::CraftingKnowledge::default();
    crafting.learn("Armor_Bronze_Chest");
    crafting.memories_level = 2;
    crafting.bench_tiers.insert("Armor_Bench".to_string(), 3);
    crafting.augment_tags.insert("goblin_lab_power".to_string());
    thread
        .save_player_crafting(uuid, &crafting)
        .expect("save crafting knowledge");
    let saved = thread.player_snapshot(uuid).expect("saved snapshot");
    assert_eq!(saved.transform, transform);
    assert_eq!(saved.inventory, inventory);
    assert_eq!(saved.health, Some(37.5));
    assert_eq!(saved.crafting, crafting);
    thread.shutdown().expect("shutdown");

    let (thread, _start) = WorldThread::spawn(options()).expect("respawn the world thread");
    let reloaded = thread.player_snapshot(uuid).expect("reloaded snapshot");
    assert_eq!(
        reloaded.transform, transform,
        "the session transform must survive a world restart"
    );
    assert_eq!(
        reloaded.inventory, inventory,
        "the session inventory must survive a world restart"
    );
    assert_eq!(
        reloaded.health,
        Some(37.5),
        "the session health must survive a world restart"
    );
    assert_eq!(
        reloaded.crafting, crafting,
        "crafting knowledge must survive a world restart"
    );
    thread.shutdown().expect("shutdown");
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn creative_world_config_reaches_the_join_report_and_flight() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }

    let save_dir = temp_dir("creative-mode");
    let mut config = WorldConfig::new(WorldUuid::derive(0, "CreativeMode"), 0, None);
    config.game_mode = Some("Creative".to_string());
    config
        .save(WorldConfig::path_in(&save_dir))
        .expect("write creative config");

    let (thread, start) = WorldThread::spawn(WorldThreadOptions::with_defaults(
        hytale_server::GeneratorOptions {
            assets_pack: repo_root().join("Assets/Assets.zip"),
            assets_root: repo_root().join("Assets/extracted"),
            world_dir: repo_root().join("testdata/legacy/build258/Default"),
            workers: 1,
        },
        save_dir.clone(),
    ))
    .expect("spawn the world thread");

    assert_eq!(
        start.game_mode,
        hytale_protocol::generated::common::GameMode::Creative,
        "the session join must send the world's configured game mode"
    );
    assert_eq!(
        thread.movement_settings().expect("movement settings").fly,
        hytale_protocol::generated::common::FlyMode::Allowed,
        "creative must derive fly=Allowed like MovementManager.resetFly"
    );

    thread.shutdown().expect("shutdown");
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn world_clock_progresses_pauses_and_survives_save_reload() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }

    let save_dir = temp_dir("clock");
    let mut config = WorldConfig::new(WorldUuid::derive(0, "ClockTest"), 0, None);
    config.daytime_duration_seconds = Some(100);
    config.nighttime_duration_seconds = Some(100);
    config
        .save(WorldConfig::path_in(&save_dir))
        .expect("write config overrides");

    let options = || {
        WorldThreadOptions::with_defaults(
            hytale_server::GeneratorOptions {
                assets_pack: repo_root().join("Assets/Assets.zip"),
                assets_root: repo_root().join("Assets/extracted"),
                world_dir: repo_root().join("testdata/legacy/build258/Default"),
                workers: 1,
            },
            save_dir.clone(),
        )
    };
    let (thread, _start) = WorldThread::spawn(options()).expect("spawn the world thread");

    // Overrides win over the GameplayConfig durations.
    let initial = thread.world_time().expect("initial time");
    assert_eq!(initial.daytime_duration_seconds, 100);
    assert_eq!(initial.nighttime_duration_seconds, 100);
    assert_eq!(initial.total_moon_phases, 5);
    assert!(!initial.time_paused);
    let expected_initial = parse_iso8601("0001-01-01T05:30:00Z").expect("default instant");
    assert!(
        (initial.game_time_seconds - expected_initial.seconds).abs() <= 1,
        "expected the Java 05:30 default, got {initial:?}"
    );

    // The join packet comes from `Server/GameplayConfigs/Default.json` (the
    // asset itself fails Java validation, so this also covers the internal
    // reader) with Java's default flags.
    let gameplay = thread.gameplay_config().expect("gameplay config");
    assert!(gameplay.world_config.allow_block_breaking);
    assert!(gameplay.world_config.allow_block_gathering);
    assert!(gameplay.world_config.allow_block_placement);
    assert!(gameplay.combat_config.display_health_bars);
    assert!(gameplay.combat_config.display_combat_text);
    assert_eq!(
        gameplay.player_config.armor_visibility_option,
        ArmorVisibilityOption::All
    );

    // 200 real seconds is one full day/night cycle, i.e. 86,400 game seconds.
    let advanced = thread.advance_time(200.0).expect("advance time");
    let elapsed = advanced.game_time_seconds - initial.game_time_seconds;
    assert!(
        (86_398..=86_400).contains(&elapsed),
        "expected one game day, got {elapsed}s"
    );

    // Pausing freezes the clock; saving then reloading restores the exact
    // paused instant and the duration overrides.
    let paused = thread.set_time_paused(true).expect("pause time");
    assert!(paused.time_paused);
    assert!(thread.advance_time(60.0).expect("paused advance") == paused);
    assert!(thread.save().is_ok());
    let saved = thread.world_time().expect("saved state");
    assert_eq!(saved, paused);
    thread.shutdown().expect("shutdown");

    let (thread, _start) = WorldThread::spawn(options()).expect("respawn the world thread");
    let reloaded = thread.world_time().expect("reloaded time");
    assert_eq!(reloaded, saved);
    assert!(reloaded.time_paused);

    // Resuming continues from the same instant.
    let resumed = thread.set_time_paused(false).expect("resume time");
    assert!(!resumed.time_paused);
    assert_eq!(
        (resumed.game_time_seconds, resumed.game_time_nanos),
        (saved.game_time_seconds, saved.game_time_nanos)
    );
    let moved = thread.advance_time(1.0).expect("advance after resume");
    assert!(moved.game_time_seconds > resumed.game_time_seconds);

    thread.shutdown().expect("shutdown");
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn map_chunk_images_follow_loaded_chunks() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let save_dir = temp_dir("map-images");
    let options = WorldThreadOptions::with_defaults(
        hytale_server::GeneratorOptions {
            assets_pack: repo_root().join("Assets/Assets.zip"),
            assets_root: repo_root().join("Assets/extracted"),
            world_dir: repo_root().join("testdata/legacy/build258/Default"),
            workers: 1,
        },
        save_dir.clone(),
    );
    let (thread, _start) = WorldThread::spawn(options).expect("spawn the world thread");
    thread.load_chunk(0, 0).expect("load the chunk");

    let image = thread
        .map_chunk_image(0, 0)
        .expect("map image")
        .expect("loaded chunk image");
    assert_eq!(image.width, 96);
    assert_eq!(image.height, 96);
    let palette = image.palette.as_ref().expect("palette");
    assert!(!palette.is_empty());
    assert!(
        palette.iter().any(|color| color & 0xFF != 0),
        "terrain must produce at least one opaque pixel"
    );
    assert!(image
        .packed_indices
        .as_ref()
        .is_some_and(|indices| !indices.is_empty()));

    let cached = thread
        .map_chunk_image(0, 0)
        .expect("cached map image")
        .expect("cached image");
    assert_eq!(cached, image);

    assert!(thread
        .map_chunk_image(1000, 1000)
        .expect("unloaded chunk")
        .is_none());

    thread.shutdown().expect("shutdown");
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn block_containers_open_with_their_block_capacity() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let save_dir = temp_dir("block-containers");
    let options = WorldThreadOptions::with_defaults(
        hytale_server::GeneratorOptions {
            assets_pack: repo_root().join("Assets/Assets.zip"),
            assets_root: repo_root().join("Assets/extracted"),
            world_dir: repo_root().join("testdata/legacy/build258/Default"),
            workers: 1,
        },
        save_dir.clone(),
    );
    let (thread, _start) = WorldThread::spawn(options).expect("spawn the world thread");
    thread.load_chunk(0, 0).expect("load the chunk");
    let chest = thread
        .block_id_for_item("Furniture_Crude_Chest_Large")
        .expect("block lookup")
        .expect("chest block");
    thread.set_block(4, 200, 4, chest).expect("place chest");
    let assets = thread.asset_registry().expect("asset registry");
    let bench = assets
        .block_types
        .get("Bench_Alchemy")
        .expect("Bench_Alchemy block type");
    assert!(
        bench
            .value
            .json
            .get("Bench")
            .is_some_and(serde_json::Value::is_object),
        "the merged block type exposes its bench document"
    );

    let open = thread
        .open_block_container(4, 200, 4)
        .expect("open container")
        .expect("chest container");
    assert_eq!(open.block_item_id, "Furniture_Crude_Chest_Large");
    assert_eq!(open.capacity, 36);
    assert_eq!(open.section.capacity, 36);
    assert!(open.section.items.is_none() || open.section.items.as_ref().unwrap().is_empty());

    let mut container = thread
        .block_container(4, 200, 4)
        .expect("container")
        .expect("chest container");
    container
        .set_slot(
            0,
            Some(
                hytale_inventory::ItemStack::from_fields(
                    "Rock_Stone",
                    5,
                    0.0,
                    0.0,
                    None,
                    None,
                    false,
                )
                .expect("stack"),
            ),
        )
        .expect("set slot");
    thread
        .set_block_container(4, 200, 4, container)
        .expect("replace container");
    let moved = thread
        .block_container(4, 200, 4)
        .expect("container")
        .expect("chest container");
    assert_eq!(
        moved
            .get_slot(0)
            .expect("slot")
            .map(|stack| (stack.item_id.as_str(), stack.quantity)),
        Some(("Rock_Stone", 5))
    );

    thread.set_block(4, 200, 4, 0).expect("remove chest");
    assert!(thread
        .open_block_container(4, 200, 4)
        .expect("removed container")
        .is_none());

    thread.shutdown().expect("shutdown");
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn server_placements_apply_yaw_offset_and_keep_client_rotation() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let save_dir = temp_dir("placement-rotation");
    let options = || {
        WorldThreadOptions::with_defaults(
            hytale_server::GeneratorOptions {
                assets_pack: repo_root().join("Assets/Assets.zip"),
                assets_root: repo_root().join("Assets/extracted"),
                world_dir: repo_root().join("testdata/legacy/build258/Default"),
                workers: 1,
            },
            save_dir.clone(),
        )
    };
    let (thread, start) = WorldThread::spawn(options()).expect("spawn the world thread");
    while thread.tick().expect("tick").remaining > 0 {}
    let base_x = start.player_chunk.0 * 32 + 8;
    let base_z = start.player_chunk.1 * 32 + 8;
    let y = 200;

    // Furniture_Goblin_Brazier carries RotationYawPlacementOffset=TwoSeventy.
    let brazier = thread
        .block_type_id("Furniture_Goblin_Brazier")
        .expect("resolve brazier")
        .expect("brazier block");
    thread
        .set_block(base_x, y, base_z, 0)
        .expect("clear brazier target");
    assert!(thread
        .place_block_with_options(base_x, y, base_z, brazier, PlaceBlockOptions::new(0))
        .expect("server-authored brazier placement")
        .is_some());
    assert_eq!(
        thread
            .block_rotation(base_x, y, base_z)
            .expect("brazier rotation"),
        Some(3),
        "the server applies the block type's 270-degree yaw offset"
    );

    // A client-provided rotation is authoritative and must not be offset again.
    thread
        .set_block(base_x, y, base_z, 0)
        .expect("clear brazier target");
    let mut client_rotation = PlaceBlockOptions::new(1);
    client_rotation.client_rotation = true;
    assert!(thread
        .place_block_with_options(base_x, y, base_z, brazier, client_rotation)
        .expect("client-authored brazier placement")
        .is_some());
    assert_eq!(
        thread
            .block_rotation(base_x, y, base_z)
            .expect("client rotation"),
        Some(1),
        "interactive placements keep the client's final rotation"
    );

    // Deco_Bone_Pile uses RandomRotation=YawStep1. That selection belongs to
    // the client renderer; the server must not guess it without a release
    // client trace, so a server-authored placement keeps the requested tuple.
    let bones = thread
        .block_type_id("Deco_Bone_Pile")
        .expect("resolve bone pile")
        .expect("bone pile block");
    let (bone_x, bone_z) = (base_x + 2, base_z + 2);
    thread
        .set_block(bone_x, y, bone_z, 0)
        .expect("clear bone target");
    assert!(thread
        .place_block_with_options(bone_x, y, bone_z, bones, PlaceBlockOptions::new(0))
        .expect("bone placement")
        .is_some());
    assert_eq!(
        thread
            .block_rotation(bone_x, y, bone_z)
            .expect("bone rotation"),
        Some(0),
        "RandomRotation selection is blocked on a client trace"
    );

    thread.shutdown().expect("shutdown");
    std::fs::remove_dir_all(save_dir).ok();
}

#[test]
fn placement_flags_preserve_shape_and_block_components() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let save_dir = temp_dir("placement-flags");
    let options = || {
        WorldThreadOptions::with_defaults(
            hytale_server::GeneratorOptions {
                assets_pack: repo_root().join("Assets/Assets.zip"),
                assets_root: repo_root().join("Assets/extracted"),
                world_dir: repo_root().join("testdata/legacy/build258/Default"),
                workers: 1,
            },
            save_dir.clone(),
        )
    };
    let (thread, start) = WorldThread::spawn(options()).expect("spawn the world thread");
    while thread.tick().expect("tick").remaining > 0 {}
    let (x, y, z) = (
        start.player_chunk.0 * 32 + 8,
        200,
        start.player_chunk.1 * 32 + 8,
    );
    let old_corner = thread
        .block_type_id("Metal_Goblin_Iron_Pipe_Large_Corner")
        .expect("resolve old corner")
        .expect("old corner block");
    let new_base = thread
        .block_type_id("Metal_Orbis_Copper_Pipe_Large")
        .expect("resolve new base")
        .expect("new base block");
    let new_corner = thread
        .block_type_id("Metal_Orbis_Copper_Pipe_Large_Corner")
        .expect("resolve new corner")
        .expect("new corner block");

    thread
        .set_block_rotated(x, y, z, old_corner, 2)
        .expect("place the old corner variant");
    let mut quick_retype = PlaceBlockOptions::new(0);
    quick_retype.quick_retype = true;
    assert_eq!(
        thread
            .place_block_with_options(x, y, z, new_base, quick_retype)
            .expect("quick retype"),
        Some((old_corner, new_corner)),
        "quick retype keeps the corner shape while changing the material"
    );
    assert_eq!(
        thread.block_rotation(x, y, z).expect("rotation"),
        Some(2),
        "quick retype keeps the existing rotation"
    );
    let stone = thread
        .block_type_id("Rock_Stone")
        .expect("resolve stone")
        .expect("stone block");
    let old_base = thread
        .block_type_id("Metal_Goblin_Iron_Pipe_Large")
        .expect("resolve old base")
        .expect("old base block");
    let mut quick_replace = PlaceBlockOptions::new(5);
    quick_replace.quick_replace = true;
    assert_eq!(
        thread
            .place_block_with_options(x, y, z, old_base, quick_replace)
            .expect("quick replace"),
        Some((new_corner, old_corner)),
        "quick replace overwrites the occupied target and keeps its corner shape"
    );
    assert_eq!(
        thread.block_rotation(x, y, z).expect("rotation"),
        Some(2),
        "quick replace keeps the replaced block's rotation"
    );

    let components = serde_json::json!({
        "Components": {
            "BlockMapMarker": {"Id": "t69b-marker", "Discoverable": true},
            "TestState": {"Value": 7}
        }
    });
    let (cx, cz) = (x + 2, z + 2);
    thread
        .set_block(cx, y, cz, 0)
        .expect("clear component target");
    let mut with_components = PlaceBlockOptions::new(0);
    with_components.block_components = Some(components.clone());
    assert!(thread
        .place_block_with_options(cx, y, cz, stone, with_components)
        .expect("place with components")
        .is_some());
    assert_eq!(
        thread
            .block_component(cx, y, cz)
            .expect("read component")
            .expect("placement component")
            .components,
        components,
        "the Java BlockHolder document is stored with the placed block"
    );

    let falling = thread
        .block_type_id("Debug_Falling_Barrel")
        .expect("resolve falling block")
        .expect("falling block");
    let (fx, fz) = (x + 4, z + 4);
    thread
        .set_block(fx, y, fz, 0)
        .expect("clear falling target");
    let mut no_physics = PlaceBlockOptions::new(0);
    no_physics.no_physics = true;
    assert!(thread
        .place_block_with_options(fx, y, fz, falling, no_physics)
        .expect("no-physics placement")
        .is_some());
    for _ in 0..20 {
        thread.simulate(0.05).expect("simulate no-physics block");
    }
    assert_eq!(
        thread.get_block(fx, y, fz).expect("read no-physics block"),
        Some(falling),
        "noPhysics suppresses the scheduled support/falling pass"
    );
    thread.set_block(fx, y, fz, 0).expect("clear barrel");
    assert!(thread
        .place_block_rotated(fx, y, fz, falling, 0)
        .expect("normal placement")
        .is_some());
    for _ in 0..20 {
        thread.simulate(0.05).expect("simulate normal block");
    }
    assert_ne!(
        thread.get_block(fx, y, fz).expect("read normal block"),
        Some(falling),
        "a normal placement still schedules the support/falling pass"
    );

    thread.shutdown().expect("shutdown");
    let (thread, _) = WorldThread::spawn(options()).expect("respawn the world thread");
    while thread.tick().expect("tick").remaining > 0 {}
    assert_eq!(
        thread
            .block_component(cx, y, cz)
            .expect("read reloaded component")
            .expect("reloaded placement component")
            .components,
        components,
        "placement-created block components survive save/reload"
    );
    thread.shutdown().expect("shutdown");
    std::fs::remove_dir_all(save_dir).ok();
}
