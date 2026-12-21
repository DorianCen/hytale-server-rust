//! Full-protocol registry and round-trip gate.
//!
//! `registry.rs` is generated from `protocol.json`; these tests make sure the
//! table is complete, ids are unique, every family can round-trip a default
//! value, and the frame header checks reject mismatched traffic.

use hytale_protocol::generated::assets::UpdateInputActionConfigs;
use hytale_protocol::generated::connection::Connect;
use hytale_protocol::generated::interaction::Dismount;
use hytale_protocol::generated::interface_::{
    ExecuteServersideUICommand, NotifyServersideUIPropertyChanged,
    RegisterServersideGlobalResources, UnregisterServersideGlobalResources,
};
use hytale_protocol::generated::player::ClientInputAction;
use hytale_protocol::generated::registry::{
    check_all_samples, check_family_samples, packet_info, settings, validate_packet, PACKETS,
};
use hytale_protocol::generated::wire::{NetworkChannel, Packet, PacketDirection};
use hytale_protocol::generated::world::{
    AddBoundedChunkGrid, RemoveChunkGrid, SpawnFluidParticleSystem,
};
use hytale_protocol::io::ProtocolError;

#[test]
fn registry_has_every_packet_with_unique_ascending_ids() {
    assert_eq!(PACKETS.len(), 395);
    assert_eq!(PACKETS.len(), settings::PACKET_COUNT);

    let mut previous = None;
    for info in PACKETS {
        if let Some(previous) = previous {
            assert!(
                info.id > previous,
                "packet ids must be sorted and unique: {} then {}",
                previous,
                info.id
            );
        }
        previous = Some(info.id);
        assert!(!info.name.is_empty());
    }

    let families = [
        "asseteditor",
        "assets",
        "auth",
        "buildertools",
        "camera",
        "connection",
        "entities",
        "interaction",
        "interface_",
        "inventory",
        "machinima",
        "player",
        "serveraccess",
        "setup",
        "stream",
        "voice",
        "window",
        "world",
        "worldmap",
    ];
    let seen: std::collections::BTreeSet<&str> = PACKETS.iter().map(|info| info.family).collect();
    assert_eq!(seen.len(), families.len());
    for family in families {
        assert!(seen.contains(family), "missing packet family {family}");
    }
}

#[test]
fn one_default_packet_round_trips_per_family() {
    check_family_samples().expect("every packet family must round-trip");
}

#[test]
fn every_packet_round_trips_with_its_default_value() {
    check_all_samples().expect("every generated packet must round-trip");
}

#[test]
fn protocol_settings_match_the_java_constants() {
    assert_eq!(settings::CRC, 2_063_586_476);
    assert_eq!(settings::VERSION, 3);
    assert_eq!(settings::BUILD_NUMBER, 299);
    assert_eq!(settings::PACKET_COUNT, 395);
    assert_eq!(settings::STRUCT_COUNT, 466);
    assert_eq!(settings::ENUM_COUNT, 186);
    assert_eq!(settings::MAX_PACKET_SIZE, 1_677_721_600);
}

#[test]
fn build_299_packet_set_changes_are_registered() {
    let expected = [
        (
            95,
            UpdateInputActionConfigs::ID,
            "UpdateInputActionConfigs",
            "assets",
            PacketDirection::ToClient,
            NetworkChannel::Default,
            true,
        ),
        (
            124,
            AddBoundedChunkGrid::ID,
            "AddBoundedChunkGrid",
            "world",
            PacketDirection::ToClient,
            NetworkChannel::Chunks,
            false,
        ),
        (
            125,
            RemoveChunkGrid::ID,
            "RemoveChunkGrid",
            "world",
            PacketDirection::ToClient,
            NetworkChannel::Chunks,
            false,
        ),
        (
            126,
            ClientInputAction::ID,
            "ClientInputAction",
            "player",
            PacketDirection::ToServer,
            NetworkChannel::Default,
            false,
        ),
        (
            186,
            SpawnFluidParticleSystem::ID,
            "SpawnFluidParticleSystem",
            "world",
            PacketDirection::ToClient,
            NetworkChannel::Default,
            false,
        ),
        (
            237,
            RegisterServersideGlobalResources::ID,
            "RegisterServersideGlobalResources",
            "interface_",
            PacketDirection::ToClient,
            NetworkChannel::Default,
            false,
        ),
        (
            265,
            UnregisterServersideGlobalResources::ID,
            "UnregisterServersideGlobalResources",
            "interface_",
            PacketDirection::ToClient,
            NetworkChannel::Default,
            false,
        ),
    ];
    for (id, constant_id, name, family, direction, channel, compressed) in expected {
        assert_eq!(constant_id, id, "constant id for {name}");
        let info = packet_info(id).unwrap_or_else(|| panic!("{name} is registered"));
        assert_eq!(info.id, id);
        assert_eq!(info.name, name);
        assert_eq!(info.family, family);
        assert_eq!(info.direction, direction);
        assert_eq!(info.channel, channel);
        assert_eq!(info.compressed, compressed);
    }

    let renamed = [
        (
            206,
            NotifyServersideUIPropertyChanged::ID,
            "NotifyServersideUIPropertyChanged",
            PacketDirection::ToServer,
        ),
        (
            207,
            ExecuteServersideUICommand::ID,
            "ExecuteServersideUICommand",
            PacketDirection::ToServer,
        ),
        (294, Dismount::ID, "Dismount", PacketDirection::Both),
    ];
    for (id, constant_id, name, direction) in renamed {
        assert_eq!(constant_id, id, "constant id for {name}");
        let info = packet_info(id).unwrap_or_else(|| panic!("{name} is registered"));
        assert_eq!(info.name, name);
        assert_eq!(info.direction, direction);
        assert_eq!(info.channel, NetworkChannel::Default);
        assert!(!info.compressed);
    }

    assert!(packet_info(164).is_none(), "ApplyKnockback id was removed");
    assert!(matches!(
        validate_packet(164, PacketDirection::ToClient, NetworkChannel::Default, 0),
        Err(ProtocolError::UnknownPacket { packet_id: 164 })
    ));
    for removed in [
        "ApplyKnockback",
        "ExecuteServersidePageCommand",
        "ExecuteServersideHudCommand",
        "DismountNPC",
    ] {
        assert!(
            PACKETS.iter().all(|info| info.name != removed),
            "{removed} should no longer be registered"
        );
    }

    assert!(validate_packet(
        AddBoundedChunkGrid::ID,
        PacketDirection::ToClient,
        NetworkChannel::Chunks,
        23
    )
    .is_ok());
    assert!(matches!(
        validate_packet(
            AddBoundedChunkGrid::ID,
            PacketDirection::ToClient,
            NetworkChannel::Default,
            0
        ),
        Err(ProtocolError::WrongChannel { .. })
    ));
    assert!(validate_packet(
        RemoveChunkGrid::ID,
        PacketDirection::ToClient,
        NetworkChannel::Chunks,
        4
    )
    .is_ok());
    assert!(matches!(
        validate_packet(
            ClientInputAction::ID,
            PacketDirection::ToClient,
            NetworkChannel::Default,
            0
        ),
        Err(ProtocolError::WrongDirection { .. })
    ));
    assert!(validate_packet(
        ClientInputAction::ID,
        PacketDirection::ToServer,
        NetworkChannel::Default,
        0
    )
    .is_ok());
}

#[test]
fn packet_lookup_and_header_validation() {
    let info = packet_info(Connect::ID).expect("Connect is registered");
    assert_eq!(info.name, "Connect");
    assert_eq!(info.direction, PacketDirection::ToServer);
    assert_eq!(info.channel, NetworkChannel::Default);
    assert!(!info.compressed);

    assert!(matches!(
        validate_packet(9_999, PacketDirection::ToServer, NetworkChannel::Default, 0),
        Err(ProtocolError::UnknownPacket { packet_id: 9_999 })
    ));
    assert!(matches!(
        validate_packet(
            Connect::ID,
            PacketDirection::ToClient,
            NetworkChannel::Default,
            32
        ),
        Err(ProtocolError::WrongDirection { .. })
    ));
    assert!(matches!(
        validate_packet(
            Connect::ID,
            PacketDirection::ToServer,
            NetworkChannel::Chunks,
            32
        ),
        Err(ProtocolError::WrongChannel { .. })
    ));
    assert!(matches!(
        validate_packet(
            Connect::ID,
            PacketDirection::ToServer,
            NetworkChannel::Default,
            usize::MAX
        ),
        Err(ProtocolError::PayloadTooLarge { .. })
    ));
    assert!(validate_packet(
        Connect::ID,
        PacketDirection::ToServer,
        NetworkChannel::Default,
        32
    )
    .is_ok());
}
