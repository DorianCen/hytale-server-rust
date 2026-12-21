//! `InputActionDefinition` store and `UpdateInputActionConfigs` (95) tests.
//!
//! The vanilla pack has no `Server/InputActions` documents, but Java still
//! registers the store and sends an empty init packet with `maxId = 0`. A
//! synthetic pack exercises the field mapping, root-interaction indexes, the
//! 128-byte wire limit and manifest pack name.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use hytale_assets::{AssetPack, AssetRegistry};
use hytale_protocol::generated::assets::UpdateInputActionConfigs;
use hytale_protocol::generated::common::{
    InputActionTrigger, InputGamepadButton, InputKey, UpdateType,
};
use hytale_protocol::generated::wire::{Packet, Wire};
use hytale_protocol::io::Reader;
use serde_json::json;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct TempPack(PathBuf);

impl Drop for TempPack {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_file(root: &Path, relative: &str, content: &serde_json::Value) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
    std::fs::write(path, serde_json::to_vec(content).expect("encode json")).expect("write file");
}

fn minimal_pack(name: &str, actions: &[(&str, serde_json::Value)], root_setup: bool) -> TempPack {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "hytale-input-actions-{}-{nonce}-{name}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).expect("create pack root");
    write_file(
        &root,
        "manifest.json",
        &json!({"Group": "Test", "Name": "TestPack"}),
    );
    write_file(
        &root,
        "Server/Models/Human/Player.json",
        &json!({"Model": "Characters/Player.blockymodel", "AnimationSets": {}}),
    );
    if root_setup {
        write_file(
            &root,
            "Server/Item/RootInteractions/Root_Test.json",
            &json!({"Interactions": []}),
        );
    }
    for (key, value) in actions {
        write_file(&root, &format!("Server/InputActions/{key}.json"), value);
    }
    TempPack(root)
}

fn decode(packet: &hytale_assets::AssetPacket) -> UpdateInputActionConfigs {
    assert_eq!(packet.id, UpdateInputActionConfigs::ID);
    assert_eq!(packet.store, "InputActionDefinition");
    UpdateInputActionConfigs::decode(&mut Reader::new(&packet.payload))
        .expect("decode UpdateInputActionConfigs")
}

#[test]
fn empty_store_emits_the_java_empty_init_packet() {
    let pack_dir = minimal_pack("empty", &[], false);
    let pack = AssetPack::open(&pack_dir.0).expect("open pack");
    let registry = AssetRegistry::load_phase2(&pack).expect("load phase 2");
    assert!(registry.input_action_definitions.is_empty());

    let packet = registry
        .input_action_configs_packet()
        .expect("encode InputActionDefinition");
    let decoded = decode(&packet);
    assert_eq!(decoded.r#type, UpdateType::Init);
    assert_eq!(decoded.max_id, 0);
    assert_eq!(decoded.input_actions, Some(Default::default()));
    assert_eq!(packet.payload.len(), 7);

    // Byte parity with the Java AssetDumper fixture once committed.
    let golden = repo_root().join("testdata/golden/server/assets/InputActionDefinition.bin");
    if golden.is_file() {
        assert_eq!(
            packet.payload,
            std::fs::read(golden).expect("read golden"),
            "empty InputAction init payload differs from Java"
        );
    }

    // P0 leaves the store empty like the other phase-2 stores.
    let p0 = AssetRegistry::load_p0(&pack).expect("load P0");
    assert!(p0.input_action_definitions.is_empty());
}

#[test]
fn action_fields_map_to_the_input_action_config() {
    let actions = vec![
        (
            "Alpha",
            json!({
                "Name": "server.test.throw.name",
                "Description": "server.test.throw.desc",
                "Scancode": "Q",
                "Ctrl": true,
                "Shift": true,
                "GamepadButton": "South",
                "Interactions": {"Started": "Root_Test"}
            }),
        ),
        (
            // 129 UTF-8 bytes: Java drops this config from the wire but keeps
            // the asset's index reserved in maxId.
            "Beta",
            json!({
                "Name": "x".repeat(129),
                "Keycode": "E"
            }),
        ),
    ];
    let pack_dir = minimal_pack("fields", &actions, true);
    let pack = AssetPack::open(&pack_dir.0).expect("open pack");
    let registry = AssetRegistry::load_phase2(&pack).expect("load phase 2");
    assert_eq!(registry.input_action_definitions.len(), 2);

    let packet = registry
        .input_action_configs_packet()
        .expect("encode InputActionDefinition");
    let decoded = decode(&packet);
    assert_eq!(decoded.r#type, UpdateType::Init);
    assert_eq!(decoded.max_id, 2);
    let configs = decoded.input_actions.expect("input action map");
    assert_eq!(configs.len(), 1, "the overlong config is skipped");

    let alpha_id = registry
        .input_action_definitions
        .id_of("Alpha")
        .expect("Alpha id");
    let root_index = registry
        .root_interactions
        .id_of("Root_Test")
        .expect("Root_Test id");
    let config = configs.get(&alpha_id).expect("Alpha config");
    assert_eq!(config.id.as_deref(), Some("Alpha"));
    assert_eq!(
        config.setting_name_loc_key.as_deref(),
        Some("server.test.throw.name")
    );
    assert_eq!(
        config.setting_description_loc_key.as_deref(),
        Some("server.test.throw.desc")
    );
    assert_eq!(config.pack_name.as_deref(), Some("TestPack"));
    assert_eq!(config.scancode, Some(InputKey::Q));
    assert_eq!(config.keycode, None);
    assert_eq!(config.gamepad_button, Some(InputGamepadButton::South));
    assert_eq!(config.modifiers, 1 | 4);
    assert_eq!(
        config.interactions,
        Some(
            [(InputActionTrigger::Started, root_index)]
                .into_iter()
                .collect()
        )
    );
}
