//! `ZoneAsset`, `UniquePrefabAsset` and unique-prefab configuration builders.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use procedural::json::seed_string::SeedString;
use procedural::noise::condition::{
    ConstantBlockFluidCondition, ConstantIntCondition, DefaultCoordinateCondition, HeightCondition,
    ICoordinateRndCondition, IIntCondition,
};
use serde_json::Value;

use crate::assets::runtime::biome::{build_biome, BuiltBiome};
use crate::assets::runtime::block_mask::{blocks_condition, replacement_condition};
use crate::assets::runtime::cave::build_cave_generator;
use crate::assets::runtime::common::{bad, resolve_environment, trunc_i32, BuildResult, Doc};
use crate::assets::runtime::context::RuntimeContext;
use crate::assets::runtime::values::{
    build_height_threshold_value, build_noise_condition_value, build_point_generator_value,
    default_noise_condition, parse_prefab_rotation_exact,
};
use crate::biome::biome_pattern_generator::BiomePatternGenerator;
use crate::biome::custom_biome::CustomBiome;
use crate::biome::tile_biome::TileBiome;
use crate::container::unique_prefab_container::UniquePrefabContainer;
use crate::loader::util::{Vector2d, Vector3d};
use crate::prefab::prefab_category::PrefabCategory;
use crate::prefab::unique::unique_prefab_configuration::UniquePrefabConfiguration;
use crate::prefab::unique::unique_prefab_generator::UniquePrefabGenerator;
use crate::util::condition::{BlockMaskCondition, HashSetIntCondition};
use crate::weighted_map::WeightedMap;
use crate::zone::discovery_config::ZoneDiscoveryConfig;
use crate::zone::zone::Zone;

pub(crate) fn build_zone(
    ctx: &RuntimeContext<'_>,
    zone_key: &str,
    zone_id: i32,
    parent_seed: &SeedString,
) -> BuildResult<Rc<Zone>> {
    let asset = ctx.assets.zones.get(zone_key).ok_or_else(|| {
        bad(
            "ZoneAsset",
            zone_key,
            "Zone",
            format!("Zone asset does not exist: {zone_key}"),
        )
    })?;
    let document = &asset.document;
    let doc = Doc::new(document, "ZoneAsset", zone_key)?;
    let biomes = ctx.memberships.biomes.biomes(zone_key)?.clone();
    let seed_name = doc.string_or("SeedName", "")?;
    if seed_name.is_empty() {
        return Err(doc.bad("SeedName", "Zone asset has no SeedName value"));
    }
    if biomes.tile.is_empty() {
        return Err(doc.bad("Biomes", "Zone asset has no tile biome references"));
    }
    validate_biome_references(&biomes, &doc)?;
    let seed = parent_seed.append(&format!(".Zone-{seed_name}"));

    let cave_generator = match doc.opt_string("CaveConfig")? {
        Some(cave_config) => {
            if !ctx.memberships.caves.parent_keys().contains(&cave_config) {
                return Err(doc.bad(
                    "CaveConfig",
                    format!(
                        "Cave configuration is absent from the membership snapshot: {cave_config}"
                    ),
                ));
            }
            Some(build_cave_generator(ctx, &cave_config, &seed, zone_key)?)
        }
        None => None,
    };

    let biome_pattern_generator = build_biomes(ctx, zone_key, &seed, &biomes)?;
    let unique_prefab_container =
        build_unique_prefab_container(ctx, zone_key, zone_id, document, &seed)?;
    let discovery = match doc.raw("Discovery") {
        Some(raw) => build_discovery(raw, zone_key)?,
        None => ZoneDiscoveryConfig::default(),
    };

    Ok(Rc::new(Zone {
        id: zone_id,
        name: seed_name,
        discovery_config: Rc::new(discovery),
        cave_generator,
        biome_pattern_generator,
        unique_prefab_container,
    }))
}

fn validate_biome_references(
    biomes: &crate::assets::runtime::membership::BiomeCollection,
    doc: &Doc<'_>,
) -> BuildResult<()> {
    let mut keys = HashSet::new();
    for occurrence in biomes.tile.iter().chain(biomes.custom.iter()) {
        if !keys.insert(occurrence.biome_key.clone()) {
            return Err(doc.bad(
                "Biomes",
                format!("Duplicate biome reference: {}", occurrence.biome_key),
            ));
        }
    }
    Ok(())
}

fn build_biomes(
    ctx: &RuntimeContext<'_>,
    zone_key: &str,
    seed: &SeedString,
    biomes: &crate::assets::runtime::membership::BiomeCollection,
) -> BuildResult<Rc<BiomePatternGenerator>> {
    let mut tile_builder = WeightedMap::<Rc<TileBiome>>::builder();
    let mut tile_ids: HashMap<String, i32> = HashMap::new();
    for occurrence in &biomes.tile {
        let biome_asset = ctx
            .assets
            .biomes
            .get(&occurrence.biome_key)
            .ok_or_else(|| {
                bad(
                    "ZoneAsset",
                    zone_key,
                    "Biomes",
                    format!("Biome asset does not exist: {}", occurrence.biome_key),
                )
            })?;
        if biome_asset.kind != crate::assets::documents::BiomeKind::Tile {
            return Err(bad(
                "ZoneAsset",
                zone_key,
                "Biomes",
                format!(
                    "Tile biome membership references a non-tile biome: {}",
                    occurrence.biome_key
                ),
            ));
        }
        let biome_id = ctx.biome_id(zone_key, &occurrence.biome_key)?;
        let built = build_biome(
            ctx,
            &occurrence.biome_key,
            biome_id,
            seed,
            zone_key,
            &tile_ids,
        )?;
        let BuiltBiome::Tile(tile) = built else {
            return Err(bad(
                "ZoneAsset",
                zone_key,
                "Biomes",
                format!(
                    "Tile biome membership references a non-tile biome: {}",
                    occurrence.biome_key
                ),
            ));
        };
        let weight = tile.get_weight();
        tile_builder.put(Rc::clone(&tile), weight);
        let seed_name = biome_asset.seed_name.clone();
        if tile_ids.insert(seed_name.clone(), biome_id).is_some() {
            return Err(bad(
                "ZoneAsset",
                zone_key,
                "Biomes.SeedName",
                format!("Duplicate tile biome SeedName: {seed_name}"),
            ));
        }
    }
    let built_tiles = Rc::new(tile_builder.build());

    let mut custom = Vec::with_capacity(biomes.custom.len());
    for occurrence in &biomes.custom {
        let biome_asset = ctx
            .assets
            .biomes
            .get(&occurrence.biome_key)
            .ok_or_else(|| {
                bad(
                    "ZoneAsset",
                    zone_key,
                    "Biomes",
                    format!("Biome asset does not exist: {}", occurrence.biome_key),
                )
            })?;
        if biome_asset.kind != crate::assets::documents::BiomeKind::Custom {
            return Err(bad(
                "ZoneAsset",
                zone_key,
                "Biomes",
                format!(
                    "Custom biome membership references a non-custom biome: {}",
                    occurrence.biome_key
                ),
            ));
        }
        let biome_id = ctx.biome_id(zone_key, &occurrence.biome_key)?;
        let built = build_biome(
            ctx,
            &occurrence.biome_key,
            biome_id,
            seed,
            zone_key,
            &tile_ids,
        )?;
        let BuiltBiome::Custom(custom_biome) = built else {
            return Err(bad(
                "ZoneAsset",
                zone_key,
                "Biomes",
                format!(
                    "Custom biome membership references a non-custom biome: {}",
                    occurrence.biome_key
                ),
            ));
        };
        custom.push((custom_biome, occurrence.membership_rank));
    }
    custom.sort_by(|left, right| {
        right
            .0
            .get_custom_biome_generator()
            .get_priority()
            .cmp(&left.0.get_custom_biome_generator().get_priority())
            .then_with(|| left.1.cmp(&right.1))
    });
    let custom_biomes: Vec<Rc<CustomBiome>> = custom.into_iter().map(|(biome, _)| biome).collect();

    let biome_generator = ctx
        .assets
        .zones
        .get(zone_key)
        .and_then(|zone| zone.biome_generator.as_ref())
        .ok_or_else(|| {
            bad(
                "ZoneAsset",
                zone_key,
                "BiomeGenerator",
                "Zone asset has no BiomeGenerator value",
            )
        })?;
    let grid_generator = biome_generator
        .get("GridGenerator")
        .filter(|value| !value.is_null())
        .ok_or_else(|| {
            bad(
                "ZoneAsset",
                zone_key,
                "BiomeGenerator.GridGenerator",
                "Zone asset has no BiomeGenerator.GridGenerator value",
            )
        })?;
    let pattern_seed = seed.append(".BiomePatternGenerator");
    let point_generator =
        build_point_generator_value(ctx, grid_generator, &pattern_seed, "ZoneAsset", zone_key)?;
    Ok(Rc::new(BiomePatternGenerator::new(
        point_generator,
        built_tiles,
        custom_biomes,
    )))
}

fn build_unique_prefab_container(
    ctx: &RuntimeContext<'_>,
    zone_key: &str,
    zone_id: i32,
    _zone_document: &Value,
    zone_seed: &SeedString,
) -> BuildResult<Rc<UniquePrefabContainer>> {
    let occurrences = ctx.memberships.unique_prefabs.get(zone_key)?;
    let container_seed = zone_seed.append(".UniquePrefabContainer");
    let mut generators = Vec::with_capacity(occurrences.len());
    for occurrence in occurrences {
        let generator_seed = container_seed.append(&occurrence.seed_suffix());
        generators.push(build_unique_prefab_generator(
            ctx,
            occurrence,
            &generator_seed,
            zone_key,
            zone_id,
        )?);
    }
    Ok(Rc::new(UniquePrefabContainer::new(
        container_seed.hash_code(),
        generators,
    )))
}

fn build_unique_prefab_generator(
    ctx: &RuntimeContext<'_>,
    occurrence: &crate::assets::runtime::membership::PlacementOccurrence,
    parent_seed: &SeedString,
    zone_key: &str,
    zone_id: i32,
) -> BuildResult<UniquePrefabGenerator> {
    let doc = Doc::new(&occurrence.document, "ZoneAsset", zone_key)?;
    let seed = parent_seed.append(".UniquePrefabGenerator");
    let category = match doc.opt_string("Category")? {
        Some(category) if !category.is_empty() => {
            ctx.resolve_category(&category)?;
            PrefabCategory::unique()
        }
        _ => PrefabCategory::unique(),
    };
    let prefab_values = doc.array("Prefabs")?.cloned().unwrap_or_default();
    let mut builder =
        WeightedMap::<crate::prefab::prefab_supplier::WorldGenPrefabSupplier>::builder();
    for item in &prefab_values {
        let item_doc = Doc::new(item, "ZoneAsset", zone_key)?;
        let prefab_id = item_doc.opt_string("Prefab")?.unwrap_or_default();
        let weight = item_doc.f64_or("Weight", 1.0)?;
        let suppliers = ctx.resolve_prefabs(&prefab_id, "ZoneAsset", zone_key)?;
        if suppliers.is_empty() {
            return Err(doc.bad(
                "Prefab",
                format!("Prefab reference has no values: {prefab_id}"),
            ));
        }
        let supplier_weight = weight / suppliers.len() as f64;
        for supplier in suppliers {
            builder.put(supplier, supplier_weight);
        }
    }
    if builder.size() == 0 {
        return Err(doc.bad("Unique", "Unique prefab has no prefab values"));
    }
    let name = doc
        .opt_string("Name")?
        .unwrap_or_else(|| "NO_NAME_GIVEN".to_string());
    let config_value = doc.raw("Config").ok_or_else(|| {
        doc.bad(
            "Unique prefab Config",
            "Zone asset has no Unique prefab Config value",
        )
    })?;
    let config = build_unique_prefab_configuration(ctx, config_value, &seed, zone_key)?;
    Ok(UniquePrefabGenerator::new(
        name,
        category,
        Rc::new(builder.build()),
        config,
        zone_id,
    ))
}

fn build_unique_prefab_configuration(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    parent_seed: &SeedString,
    zone_key: &str,
) -> BuildResult<UniquePrefabConfiguration> {
    let doc = Doc::new(value, "ZoneAsset", zone_key)?;
    let _ = parent_seed;
    let height_condition: Option<Rc<dyn ICoordinateRndCondition>> = match doc.raw("HeightThreshold")
    {
        Some(raw) => Some(Rc::new(HeightCondition::new(build_height_threshold_value(
            ctx,
            raw,
            parent_seed,
            "ZoneAsset",
            zone_key,
        )?))),
        None => None,
    };
    let placement_configuration = match doc.raw("Mask") {
        Some(raw) => replacement_condition(ctx, raw, parent_seed, "ZoneAsset", zone_key)?,
        None => BlockMaskCondition::new(),
    };
    let rotations = match doc.raw("Rotations") {
        Some(raw) => {
            let array = raw
                .as_array()
                .ok_or_else(|| doc.bad("Rotations", "expected an array"))?;
            let mut rotations = Vec::with_capacity(array.len());
            for item in array {
                let name = item
                    .as_str()
                    .ok_or_else(|| doc.bad("Rotations", "expected a string"))?;
                rotations.push(parse_prefab_rotation_exact(
                    name,
                    "Rotations",
                    "ZoneAsset",
                    zone_key,
                )?);
            }
            Some(rotations)
        }
        None => None,
    };
    let biome_mask: Rc<dyn IIntCondition> = match doc.raw("BiomeMask") {
        Some(raw) => {
            let array = raw
                .as_array()
                .ok_or_else(|| doc.bad("BiomeMask", "expected an array"))?;
            let mut ids = HashSet::new();
            for item in array {
                let rule = item
                    .as_str()
                    .ok_or_else(|| doc.bad("BiomeMask", "expected an array of strings"))?;
                let resolved = ctx.resolve_biome_rule(zone_key, rule, doc.asset_type, &doc.key)?;
                if resolved.is_empty() {
                    return Err(doc.bad(
                        "BiomeMask",
                        format!("Biome rule does not match any biome: {rule}"),
                    ));
                }
                for id in resolved {
                    if id >= 0 {
                        ids.insert(id);
                    }
                }
            }
            if ids.is_empty() {
                Rc::new(ConstantIntCondition::DEFAULT_TRUE)
            } else {
                Rc::new(HashSetIntCondition::new(ids))
            }
        }
        None => Rc::new(ConstantIntCondition::DEFAULT_TRUE),
    };
    let map_condition = match doc.raw("NoiseMask") {
        Some(raw) => build_noise_condition_value(ctx, raw, parent_seed, "ZoneAsset", zone_key)?,
        None => default_noise_condition(),
    };
    let parent = match doc.raw("ParentBlocks") {
        Some(raw) => blocks_condition(ctx, raw, "ZoneAsset", zone_key)?,
        None => Rc::new(ConstantBlockFluidCondition::True),
    };
    let anchor_value = doc.raw("Anchor").ok_or_else(|| {
        doc.bad(
            "Unique prefab Anchor",
            "Zone asset has no Unique prefab Anchor value",
        )
    })?;
    let anchor_doc = Doc::new(anchor_value, "ZoneAsset", zone_key)?;
    let anchor = Vector2d::new(anchor_doc.f64_or("X", 0.0)?, anchor_doc.f64_or("Y", 0.0)?);
    let spawn_offset = match doc.raw("SpawnOffset") {
        Some(raw) => {
            let offset_doc = Doc::new(raw, "ZoneAsset", zone_key)?;
            Vector3d::new(
                offset_doc.f64_or("X", 0.0)?,
                offset_doc.f64_or("Y", 0.0)?,
                offset_doc.f64_or("Z", 0.0)?,
            )
        }
        None => Vector3d::new(0.0, -5000.0, 0.0),
    };
    let max_distance = doc.f64_or("MaxDistance", 100.0)?;
    let fit_heightmap = doc.bool_or("FitHeightmap", false)?;
    let submerge = doc.bool_or("Submerge", false)?;
    let on_water = doc.bool_or("OnWater", false)?;
    let environment_key = doc.opt_string("Environment")?;
    let environment_id = resolve_environment(
        &ctx.registries,
        environment_key.as_deref(),
        "ZoneAsset",
        zone_key,
        "Environment",
    )?;
    let max_attempts = doc.opt_i32("MaxAttempts")?.unwrap_or(5000);
    let exclusion_radius = doc.f64_or("ExclusionRadius", 50.0)?;
    let is_spawn = doc.bool_or("IsSpawn", false)?;
    let border_exclusion = doc.f64_or("BorderExclusion", 25.0)?;
    let show_on_map = doc.bool_or("ShowOnMap", false)?;
    Ok(UniquePrefabConfiguration::new(
        height_condition,
        placement_configuration,
        rotations,
        biome_mask,
        map_condition,
        parent,
        anchor,
        spawn_offset,
        max_distance,
        fit_heightmap,
        submerge,
        on_water,
        environment_id,
        max_attempts,
        exclusion_radius,
        is_spawn,
        border_exclusion,
        show_on_map,
    ))
}

fn build_discovery(value: &Value, zone_key: &str) -> BuildResult<ZoneDiscoveryConfig> {
    let doc = Doc::new(value, "ZoneAsset", zone_key)?;
    let _ = trunc_i32;
    let display = doc.opt_bool("Display")?;
    let zone_name = doc.opt_string("ZoneName")?;
    let sound_event_id = doc.opt_string("SoundEventId")?;
    let icon = doc.opt_string("Icon")?;
    let major = doc.opt_bool("Major")?;
    let duration = doc.opt_f64("Duration")?.map(|value| value as f32);
    let fade_in_duration = doc.opt_f64("FadeInDuration")?.map(|value| value as f32);
    let fade_out_duration = doc.opt_f64("FadeOutDuration")?.map(|value| value as f32);
    Ok(ZoneDiscoveryConfig::of(
        display,
        zone_name,
        sound_event_id,
        icon,
        major,
        duration,
        fade_in_duration,
        fade_out_duration,
    ))
}

#[allow(dead_code)]
fn _unused(_: Option<&DefaultCoordinateCondition>) {}
