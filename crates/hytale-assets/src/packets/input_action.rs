//! `UpdateInputActionConfigs` (id 95) encoder.
//!
//! Mirrors Java `InputActionDefinition.toPacket` and
//! `InputActionPacketGenerator.toConfigs`. The vanilla pack has no
//! `Server/InputActions` documents, but Java still registers the store and
//! sends an init packet with an empty map and `maxId = 0`. Mod packs can add
//! rebound actions; configs whose id, translation keys or pack name exceed 128
//! UTF-8 bytes are skipped on the wire, matching Java.

use std::collections::BTreeMap;

use hytale_protocol::generated::assets::UpdateInputActionConfigs;
use hytale_protocol::generated::common::{
    InputActionConfig, InputActionTrigger, InputGamepadButton, InputKey, UpdateType,
};
use serde_json::Value;

use crate::packets::{invalid, next_id, AssetPacket, Result};
use crate::registry::AssetRegistry;

/// Java `InputActionPacketGenerator.MAX_TEXT_BYTES`.
const MAX_TEXT_BYTES: usize = 128;

/// Java `InputKeyModifiers` bits.
const MODIFIER_CTRL: i8 = 1;
const MODIFIER_ALT: i8 = 2;
const MODIFIER_SHIFT: i8 = 4;

impl AssetRegistry {
    /// `UpdateInputActionConfigs` (id 95) from the `InputActionDefinition`
    /// store.
    pub fn input_action_configs_packet(&self) -> Result<AssetPacket> {
        let mut configs = BTreeMap::new();
        for record in self.input_action_definitions.iter() {
            let id = record
                .id
                .ok_or_else(|| crate::packets::AssetPacketError::MissingId {
                    store: "InputActionDefinition",
                    key: record.key.clone(),
                })?;
            let config = self.input_action_config(&record.key, &record.value)?;
            if !fits_on_wire(&config) {
                continue;
            }
            configs.insert(id, config);
        }
        let packet = UpdateInputActionConfigs {
            r#type: UpdateType::Init,
            max_id: next_id(&self.input_action_definitions, "InputActionDefinition")?,
            input_actions: Some(configs),
        };
        AssetPacket::encode("InputActionDefinition", &packet)
    }

    fn input_action_config(&self, key: &str, json: &Value) -> Result<InputActionConfig> {
        let scancode = match json.get("Scancode") {
            None | Some(Value::Null) => None,
            Some(Value::String(name)) => Some(input_key(name).ok_or_else(|| {
                invalid(
                    "InputActionDefinition",
                    key,
                    format!("unknown InputKey `{name}` in Scancode"),
                )
            })?),
            Some(_) => {
                return Err(invalid(
                    "InputActionDefinition",
                    key,
                    "Scancode must be a string",
                ))
            }
        };
        let keycode = match json.get("Keycode") {
            None | Some(Value::Null) => None,
            Some(Value::String(name)) => Some(input_key(name).ok_or_else(|| {
                invalid(
                    "InputActionDefinition",
                    key,
                    format!("unknown InputKey `{name}` in Keycode"),
                )
            })?),
            Some(_) => {
                return Err(invalid(
                    "InputActionDefinition",
                    key,
                    "Keycode must be a string",
                ))
            }
        };
        let gamepad_button = match json.get("GamepadButton") {
            None | Some(Value::Null) => None,
            Some(Value::String(name)) => Some(input_gamepad_button(name).ok_or_else(|| {
                invalid(
                    "InputActionDefinition",
                    key,
                    format!("unknown InputGamepadButton `{name}`"),
                )
            })?),
            Some(_) => {
                return Err(invalid(
                    "InputActionDefinition",
                    key,
                    "GamepadButton must be a string",
                ))
            }
        };
        let mut modifiers = 0i8;
        if json.get("Ctrl").and_then(Value::as_bool).unwrap_or(false) {
            modifiers |= MODIFIER_CTRL;
        }
        if json.get("Alt").and_then(Value::as_bool).unwrap_or(false) {
            modifiers |= MODIFIER_ALT;
        }
        if json.get("Shift").and_then(Value::as_bool).unwrap_or(false) {
            modifiers |= MODIFIER_SHIFT;
        }
        let interactions = match json.get("Interactions") {
            Some(Value::Object(entries)) if !entries.is_empty() => {
                let mut resolved = BTreeMap::new();
                for (trigger_name, value) in entries {
                    let trigger = input_action_trigger(trigger_name).ok_or_else(|| {
                        invalid(
                            "InputActionDefinition",
                            key,
                            format!("unknown InputActionTrigger `{trigger_name}`"),
                        )
                    })?;
                    let root_key = match value {
                        Value::String(reference) => reference.clone(),
                        Value::Object(_) => format!("*{key}_Interactions_{trigger_name}"),
                        _ => {
                            return Err(invalid(
                                "InputActionDefinition",
                                key,
                                format!("Interactions.{trigger_name} must be a string or object"),
                            ))
                        }
                    };
                    if let Some(index) = self.root_interactions.id_of(&root_key) {
                        resolved.insert(trigger, index);
                    }
                }
                Some(resolved)
            }
            Some(Value::Null) | None => None,
            Some(Value::Object(_)) => None,
            Some(_) => {
                return Err(invalid(
                    "InputActionDefinition",
                    key,
                    "Interactions must be an object",
                ))
            }
        };
        Ok(InputActionConfig {
            id: Some(key.to_string()),
            setting_name_loc_key: string(json, "Name"),
            setting_description_loc_key: string(json, "Description"),
            pack_name: Some(self.pack_name().to_string()),
            scancode,
            keycode,
            modifiers,
            gamepad_button,
            interactions,
        })
    }
}

fn input_action_trigger(name: &str) -> Option<InputActionTrigger> {
    Some(match name {
        "Started" => InputActionTrigger::Started,
        "Completed" => InputActionTrigger::Completed,
        "Canceled" => InputActionTrigger::Canceled,
        _ => return None,
    })
}

fn string(json: &Value, name: &str) -> Option<String> {
    json.get(name)
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

/// Java `InputActionPacketGenerator.fitsOnWire`.
fn fits_on_wire(config: &InputActionConfig) -> bool {
    let fits = |value: Option<&str>| value.is_none_or(|text| text.len() <= MAX_TEXT_BYTES);
    fits(config.id.as_deref())
        && fits(config.setting_name_loc_key.as_deref())
        && fits(config.setting_description_loc_key.as_deref())
        && fits(config.pack_name.as_deref())
}

fn input_key(name: &str) -> Option<InputKey> {
    Some(match name {
        "A" => InputKey::A,
        "B" => InputKey::B,
        "C" => InputKey::C,
        "D" => InputKey::D,
        "E" => InputKey::E,
        "F" => InputKey::F,
        "G" => InputKey::G,
        "H" => InputKey::H,
        "I" => InputKey::I,
        "J" => InputKey::J,
        "K" => InputKey::K,
        "L" => InputKey::L,
        "M" => InputKey::M,
        "N" => InputKey::N,
        "O" => InputKey::O,
        "P" => InputKey::P,
        "Q" => InputKey::Q,
        "R" => InputKey::R,
        "S" => InputKey::S,
        "T" => InputKey::T,
        "U" => InputKey::U,
        "V" => InputKey::V,
        "W" => InputKey::W,
        "X" => InputKey::X,
        "Y" => InputKey::Y,
        "Z" => InputKey::Z,
        "Number1" => InputKey::Number1,
        "Number2" => InputKey::Number2,
        "Number3" => InputKey::Number3,
        "Number4" => InputKey::Number4,
        "Number5" => InputKey::Number5,
        "Number6" => InputKey::Number6,
        "Number7" => InputKey::Number7,
        "Number8" => InputKey::Number8,
        "Number9" => InputKey::Number9,
        "Number0" => InputKey::Number0,
        "Return" => InputKey::Return,
        "Backspace" => InputKey::Backspace,
        "Tab" => InputKey::Tab,
        "Space" => InputKey::Space,
        "Minus" => InputKey::Minus,
        "Equals" => InputKey::Equals,
        "LeftBracket" => InputKey::LeftBracket,
        "RightBracket" => InputKey::RightBracket,
        "Backslash" => InputKey::Backslash,
        "Semicolon" => InputKey::Semicolon,
        "Apostrophe" => InputKey::Apostrophe,
        "Comma" => InputKey::Comma,
        "Period" => InputKey::Period,
        "CapsLock" => InputKey::CapsLock,
        "F1" => InputKey::F1,
        "F2" => InputKey::F2,
        "F3" => InputKey::F3,
        "F4" => InputKey::F4,
        "F5" => InputKey::F5,
        "F6" => InputKey::F6,
        "F7" => InputKey::F7,
        "F8" => InputKey::F8,
        "F9" => InputKey::F9,
        "F10" => InputKey::F10,
        "F11" => InputKey::F11,
        "F12" => InputKey::F12,
        "Insert" => InputKey::Insert,
        "Home" => InputKey::Home,
        "PageUp" => InputKey::PageUp,
        "Delete" => InputKey::Delete,
        "End" => InputKey::End,
        "PageDown" => InputKey::PageDown,
        "Right" => InputKey::Right,
        "Left" => InputKey::Left,
        "Down" => InputKey::Down,
        "Up" => InputKey::Up,
        "NumLockClear" => InputKey::NumLockClear,
        "KpDivide" => InputKey::KpDivide,
        "KpMultiply" => InputKey::KpMultiply,
        "KpMinus" => InputKey::KpMinus,
        "KpPlus" => InputKey::KpPlus,
        "KpEnter" => InputKey::KpEnter,
        "Kp1" => InputKey::Kp1,
        "Kp2" => InputKey::Kp2,
        "Kp3" => InputKey::Kp3,
        "Kp4" => InputKey::Kp4,
        "Kp5" => InputKey::Kp5,
        "Kp6" => InputKey::Kp6,
        "Kp7" => InputKey::Kp7,
        "Kp8" => InputKey::Kp8,
        "Kp9" => InputKey::Kp9,
        "Kp0" => InputKey::Kp0,
        "KpPeriod" => InputKey::KpPeriod,
        "LCtrl" => InputKey::LCtrl,
        "LShift" => InputKey::LShift,
        "LAlt" => InputKey::LAlt,
        "LGui" => InputKey::LGui,
        "RCtrl" => InputKey::RCtrl,
        "RShift" => InputKey::RShift,
        "RAlt" => InputKey::RAlt,
        "RGui" => InputKey::RGui,
        _ => return None,
    })
}

fn input_gamepad_button(name: &str) -> Option<InputGamepadButton> {
    Some(match name {
        "South" => InputGamepadButton::South,
        "East" => InputGamepadButton::East,
        "West" => InputGamepadButton::West,
        "North" => InputGamepadButton::North,
        "Back" => InputGamepadButton::Back,
        "Guide" => InputGamepadButton::Guide,
        "Start" => InputGamepadButton::Start,
        "LeftStick" => InputGamepadButton::LeftStick,
        "RightStick" => InputGamepadButton::RightStick,
        "LeftShoulder" => InputGamepadButton::LeftShoulder,
        "RightShoulder" => InputGamepadButton::RightShoulder,
        "DpadUp" => InputGamepadButton::DpadUp,
        "DpadDown" => InputGamepadButton::DpadDown,
        "DpadLeft" => InputGamepadButton::DpadLeft,
        "DpadRight" => InputGamepadButton::DpadRight,
        "Misc1" => InputGamepadButton::Misc1,
        "RightPaddle1" => InputGamepadButton::RightPaddle1,
        "LeftPaddle1" => InputGamepadButton::LeftPaddle1,
        "RightPaddle2" => InputGamepadButton::RightPaddle2,
        "LeftPaddle2" => InputGamepadButton::LeftPaddle2,
        "Touchpad" => InputGamepadButton::Touchpad,
        _ => return None,
    })
}
