//! T57b: entity stat/effect config packet encoders.

use std::path::PathBuf;

use hytale_assets::{AssetPack, AssetRegistry};
use hytale_protocol::generated::assets::{
    UpdateEntityEffects, UpdateEntityStatTypes, UpdateProjectileConfigs, UpdateWeathers,
};
use hytale_protocol::generated::common::Cosmetic;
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

#[test]
fn entity_stat_and_effect_packets_decode_and_carry_the_store() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let pack = AssetPack::open(repo_root().join("Assets/Assets.zip")).expect("open the pack");
    let registry = AssetRegistry::load_phase2(&pack).expect("load phase 2");
    let config = registry.config_assets().expect("encode config assets");

    let stat_bytes = config
        .packets
        .iter()
        .find(|packet| packet.id == UpdateEntityStatTypes::ID)
        .expect("UpdateEntityStatTypes");
    let stats = UpdateEntityStatTypes::decode(&mut Reader::new(&stat_bytes.payload))
        .expect("decode stat types");
    let types = stats.types.expect("stat map");
    assert_eq!(types.len(), 13);
    let health = types
        .values()
        .find(|stat| stat.id.as_deref() == Some("Health"))
        .expect("Health stat");
    assert_eq!(health.max, 100.0);
    assert_eq!(health.value, 100.0);

    let effect_bytes = config
        .packets
        .iter()
        .find(|packet| packet.id == UpdateEntityEffects::ID)
        .expect("UpdateEntityEffects");
    let effects = UpdateEntityEffects::decode(&mut Reader::new(&effect_bytes.payload))
        .expect("decode effects");
    let effects_map = effects.entity_effects.expect("effect map");
    assert_eq!(effects_map.len(), 262);
    assert!(effects_map
        .values()
        .any(|effect| effect.id.as_deref() == Some("Burn")));

    let projectile_bytes = config
        .packets
        .iter()
        .find(|packet| packet.id == UpdateProjectileConfigs::ID)
        .expect("UpdateProjectileConfigs");
    let projectiles = UpdateProjectileConfigs::decode(&mut Reader::new(&projectile_bytes.payload))
        .expect("decode projectile configs");
    let projectiles = projectiles.configs.expect("projectile map");
    assert_eq!(projectiles.len(), 190);
    assert!(projectiles.values().any(|config| {
        config.launch_force > 0.0
            && config
                .model
                .as_ref()
                .and_then(|model| model.asset_id.as_deref())
                .is_some()
    }));

    let weather_bytes = config
        .packets
        .iter()
        .find(|packet| packet.id == UpdateWeathers::ID)
        .expect("UpdateWeathers");
    let weathers =
        UpdateWeathers::decode(&mut Reader::new(&weather_bytes.payload)).expect("decode weathers");
    let weathers = weathers.weathers.expect("weather map");
    assert!(!weathers.is_empty());
    let blood_moon = weathers
        .values()
        .find(|weather| weather.id.as_deref() == Some("Blood_Moon"))
        .expect("Blood_Moon weather");
    assert!(
        blood_moon
            .clouds
            .as_ref()
            .is_some_and(|clouds| !clouds.is_empty()),
        "cloud documents are materialized"
    );
    assert!(
        blood_moon
            .sky_top_colors
            .as_ref()
            .is_some_and(|colors| !colors.is_empty()),
        "sky colour timelines are materialized"
    );
    assert!(
        blood_moon
            .sun_scales
            .as_ref()
            .is_some_and(|scales| !scales.is_empty()),
        "sun scale timelines are materialized"
    );
    assert!(
        blood_moon
            .moon_colors
            .as_ref()
            .is_some_and(|colors| colors.iter().any(|(_, color)| color.alpha != 0)),
        "rgba() moon colours carry their alpha"
    );

    let void = weathers
        .values()
        .find(|weather| weather.id.as_deref() == Some("Void"))
        .expect("Void weather");
    let fog = void.fog_options.as_ref().expect("Void fog options");
    assert!(fog.fog_height_camera_overriden);
    assert!((fog.fog_height_camera_fixed - 0.5).abs() < 1e-6);

    let temple = weathers
        .values()
        .find(|weather| weather.id.as_deref() == Some("Forgotten_Temple"))
        .expect("Forgotten_Temple weather");
    assert!(
        temple
            .particle
            .as_ref()
            .is_some_and(|particle| particle.system_id.as_deref() == Some("Magic_Sparks_Temple_GS")),
        "weather particle documents are materialized"
    );
    assert!(
        temple
            .fog_densities
            .as_ref()
            .is_some_and(|density| !density.is_empty()),
        "fog density timelines are materialized"
    );
}

#[test]
fn default_player_model_carries_eye_height_and_animations() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let pack = AssetPack::open(repo_root().join("Assets/Assets.zip")).expect("open the pack");
    let registry = AssetRegistry::load_phase2(&pack).expect("load phase 2");
    let model = registry.player_model.expect("default player model");
    assert_eq!(model.asset_id.as_deref(), Some("Player"));
    assert_eq!(model.path.as_deref(), Some("Characters/Player.blockymodel"));
    assert!(model.eye_height > 0.0, "eye height drives the camera");
    assert!(model.hitbox.is_some());
    let camera = model.camera.expect("first-person camera offset");
    let offset = camera.position_offset.expect("camera position offset");
    assert!(offset.z > 0.0, "first-person camera sits behind the eyes");
    assert!(model
        .detail_boxes
        .as_ref()
        .is_some_and(|boxes| { boxes.contains_key("Head") && boxes.contains_key("Body") }));
    assert!(model
        .attachments
        .as_ref()
        .is_some_and(|items| !items.is_empty()));
    let animation_sets = model.animation_sets.expect("animation sets");
    assert!(animation_sets.contains_key("StepRun"));

    // Build 299 Player.json omits the Java Animation field defaults.
    let idle = animation_sets
        .get("Idle")
        .and_then(|set| set.animations.as_deref())
        .and_then(|animations| animations.first())
        .expect("Idle animation");
    assert!(idle.looping, "Animation.looping defaults to true");
    assert!(
        (idle.blending_duration - 0.2).abs() < 1e-6,
        "Animation.blendingDuration defaults to 0.2: {}",
        idle.blending_duration
    );
    assert_eq!(idle.passive_loop_count, 1);
    assert_eq!(idle.speed, 0.5);
    assert_eq!(idle.weight, 1.0);

    let jump = animation_sets
        .get("Jump")
        .and_then(|set| set.animations.as_deref())
        .and_then(|animations| animations.first())
        .expect("Jump animation");
    assert!(!jump.looping);
    assert!((jump.blending_duration - 0.1).abs() < 1e-6);
    assert_eq!(jump.passive_loop_count, 1);
    assert_eq!(
        jump.sound_event_index,
        registry
            .sound_events
            .id_of("SFX_Player_Jump")
            .expect("SFX_Player_Jump sound event")
    );
}

#[test]
fn build299_effect_and_projectile_fields_are_encoded() {
    if !assets_available() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let pack = AssetPack::open(repo_root().join("Assets/Assets.zip")).expect("open the pack");
    let registry = AssetRegistry::load_phase2(&pack).expect("load phase 2");
    let config = registry.config_assets().expect("encode config assets");

    let effect_bytes = config
        .packets
        .iter()
        .find(|packet| packet.id == UpdateEntityEffects::ID)
        .expect("UpdateEntityEffects");
    let effects = UpdateEntityEffects::decode(&mut Reader::new(&effect_bytes.payload))
        .expect("decode effects")
        .entity_effects
        .expect("effect map");
    let attachment_test = effects
        .values()
        .find(|effect| effect.id.as_deref() == Some("Attachment_Test"))
        .expect("Attachment_Test effect");
    let attachments = attachment_test
        .model_attachments
        .as_ref()
        .expect("ModelAttachments");
    assert_eq!(attachments.len(), 2);
    assert_eq!(
        attachments[0].model.as_deref(),
        Some("Cosmetics/Head/Horns_Large.blockymodel")
    );
    assert_eq!(
        attachments[1].model.as_deref(),
        Some("Cosmetics/Capes/Cape_BatWings.blockymodel")
    );
    assert_eq!(
        attachment_test.cosmetics_to_hide.as_deref(),
        Some(&[Cosmetic::HeadAccessory, Cosmetic::Cape][..])
    );

    let projectile_bytes = config
        .packets
        .iter()
        .find(|packet| packet.id == UpdateProjectileConfigs::ID)
        .expect("UpdateProjectileConfigs");
    let projectiles = UpdateProjectileConfigs::decode(&mut Reader::new(&projectile_bytes.payload))
        .expect("decode projectile configs")
        .configs
        .expect("projectile map");
    let wind_strike = projectiles
        .get("Projectile_Config_Ability_WindStrike")
        .expect("WindStrike projectile config");
    let hit_sphere = wind_strike.hit_sphere.as_ref().expect("HitSphere");
    assert!((hit_sphere.radius - 1.2).abs() < 1e-9);
    assert!((wind_strike.hit_box_scale - 0.1).abs() < 1e-6);
    assert!((wind_strike.minimum_hit_box_dimension - 0.2).abs() < 1e-6);
    // Java field defaults when `RotateSpawnOffsetByPitch/Yaw` are omitted.
    assert!(wind_strike.rotate_spawn_offset_by_pitch);
    assert!(wind_strike.rotate_spawn_offset_by_yaw);
    assert_eq!(wind_strike.launch_force, 14.0);
    let default_config = projectiles
        .values()
        .find(|config| config.hit_sphere.is_none())
        .expect("config without HitSphere");
    assert_eq!(default_config.hit_box_scale, 1.0);
    assert_eq!(default_config.minimum_hit_box_dimension, 0.0);
}
