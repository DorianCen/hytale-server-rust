//! `WorldGenWorldAsset.build` — assemble the runtime `ChunkGenerator`.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use hytale_math::fast_random::FastRandom;
use procedural::json::seed_string::SeedString;
use procedural::noise::random::empty_randomizer;
use worldgen_model::registry::Registries;

use crate::assets::runtime::cave::find_anonymous_node_in_config;
use crate::assets::runtime::climate::build_climate_mask;
use crate::assets::runtime::common::{bad, composition, BuildResult};
use crate::assets::runtime::context::{PrefabRuntime, RuntimeContext};
use crate::assets::runtime::membership::{
    BiomeCollection, BiomeOccurrence, Memberships, ZoneWorldMembership,
};
use crate::assets::runtime::noise::build_prefab_coordinate_randomizer;
use crate::assets::runtime::values::build_point_generator_value;
use crate::assets::runtime::zone::build_zone;
use crate::assets::runtime::{BuiltWorldGen, RuntimeBuildOptions};
use crate::assets::world_gen_assets::MaskImage;
use crate::assets::world_gen_assets::WorldGenAssets;
use crate::chunk::chunk_generator::ChunkGenerator;
use crate::chunk::mask_provider::MaskProvider;
use crate::climate::climate_color::ClimateColor;
use crate::climate::climate_graph::ClimateGraph;
use crate::climate::climate_mask_provider::ClimateMaskProvider;
use crate::weighted_map::{IWeightedMap, WeightedMap};
use crate::zone::unique::UniqueEntry;
use crate::zone::zone::Zone;
use crate::zone::zone_color_mapping::ZoneColorMapping;
use crate::zone::zone_pattern_provider::ZonePatternProvider;
use crate::zoom::fuzzy_zoom::FuzzyZoom;
use crate::zoom::pixel_provider::PixelProvider;

pub(crate) fn build(
    assets: &WorldGenAssets,
    registries: Rc<Registries>,
    world_key: &str,
    options: RuntimeBuildOptions,
) -> BuildResult<BuiltWorldGen> {
    if world_key.trim().is_empty() {
        return Err(composition(
            "HytaleAssets Config must not be null or blank.",
        ));
    }
    let Some(world_asset) = assets.worlds.get(world_key) else {
        let hint = assets
            .suggest_world_key(world_key)
            .map(|suggested| format!(" Config keys use exact case. Did you mean '{suggested}'?"))
            .unwrap_or_default();
        return Err(composition(format!(
            "WorldGenWorld asset '{world_key}' was not found for the HytaleAssets provider.{hint}"
        )));
    };
    let prefabs = PrefabRuntime::new(assets, &registries, &options)?;
    let memberships = Memberships::build(assets);
    let base_seed = SeedString::new("ChunkGenerator");

    let active_zones = active_zone_memberships(assets, &memberships, world_key)?;
    let mut ctx = RuntimeContext::new(assets, Rc::clone(&registries), prefabs, memberships);
    let selected_mask = select_mask(assets, world_key, world_asset, &base_seed)?;
    let (mask_provider, climate_provider, climate_unique_zone_names) =
        build_mask(&ctx, &base_seed, world_key, world_asset, selected_mask)?;

    if let Some(retired) = &world_asset.retired_field {
        return Err(composition(format!(
            "WG-WORLD-FIELD-RETIRED: WorldGenWorldAsset '{world_key}' field '{retired}' is retired. Remove ContentConfig and PrefabStore. Prefabs use the asset store; masks use explicit resource paths."
        )));
    }

    // collectIds
    let mut zone_keys_by_name: HashMap<String, String> = HashMap::new();
    for membership in &active_zones {
        let zone_asset = assets.zones.get(&membership.zone_key).ok_or_else(|| {
            bad(
                "WorldGenWorldAsset",
                world_key,
                "Zone",
                format!("Zone asset does not exist: {}", membership.zone_key),
            )
        })?;
        if zone_keys_by_name
            .insert(zone_asset.seed_name.clone(), membership.zone_key.clone())
            .is_some()
        {
            return Err(bad(
                "WorldGenWorldAsset",
                world_key,
                "Zones.SeedName",
                format!("Duplicate zone SeedName: {}", zone_asset.seed_name),
            ));
        }
    }
    let mut biome_ids: HashMap<(String, String), i32> = HashMap::new();
    let mut next_biome_id = 0i32;
    let mut biomes_by_zone: HashMap<String, BiomeCollection> = HashMap::new();
    for membership in &active_zones {
        let biomes = ctx.memberships.biomes.biomes(&membership.zone_key)?.clone();
        biomes_by_zone.insert(membership.zone_key.clone(), biomes);
    }
    for membership in &active_zones {
        if !membership.pinned {
            continue;
        }
        let biomes = biomes_by_zone
            .get(&membership.zone_key)
            .expect("biomes were collected");
        next_biome_id = allocate_biomes(
            &mut biome_ids,
            &membership.zone_key,
            &biomes.tile,
            true,
            next_biome_id,
            world_key,
        )?;
        next_biome_id = allocate_biomes(
            &mut biome_ids,
            &membership.zone_key,
            &biomes.custom,
            true,
            next_biome_id,
            world_key,
        )?;
    }
    for membership in &active_zones {
        if !membership.pinned {
            continue;
        }
        let biomes = biomes_by_zone
            .get(&membership.zone_key)
            .expect("biomes were collected");
        next_biome_id = allocate_biomes(
            &mut biome_ids,
            &membership.zone_key,
            &biomes.tile,
            false,
            next_biome_id,
            world_key,
        )?;
        next_biome_id = allocate_biomes(
            &mut biome_ids,
            &membership.zone_key,
            &biomes.custom,
            false,
            next_biome_id,
            world_key,
        )?;
    }
    for membership in &active_zones {
        if membership.pinned {
            continue;
        }
        let biomes = biomes_by_zone
            .get(&membership.zone_key)
            .expect("biomes were collected");
        next_biome_id = allocate_biomes(
            &mut biome_ids,
            &membership.zone_key,
            &biomes.tile,
            true,
            next_biome_id,
            world_key,
        )?;
        next_biome_id = allocate_biomes(
            &mut biome_ids,
            &membership.zone_key,
            &biomes.tile,
            false,
            next_biome_id,
            world_key,
        )?;
        next_biome_id = allocate_biomes(
            &mut biome_ids,
            &membership.zone_key,
            &biomes.custom,
            true,
            next_biome_id,
            world_key,
        )?;
        next_biome_id = allocate_biomes(
            &mut biome_ids,
            &membership.zone_key,
            &biomes.custom,
            false,
            next_biome_id,
            world_key,
        )?;
    }
    let active_zone_keys = active_zones
        .iter()
        .map(|membership| membership.zone_key.clone())
        .collect();
    ctx.set_world_ids(zone_keys_by_name, biome_ids, active_zone_keys);

    let zones_seed = base_seed.append(".Zones");
    let mut built_zones: Vec<Rc<Zone>> = Vec::with_capacity(active_zones.len());
    let mut zones_by_key: HashMap<String, Rc<Zone>> = HashMap::new();
    let mut zones_by_name: HashMap<String, Rc<Zone>> = HashMap::new();
    for (index, membership) in active_zones.iter().enumerate() {
        let zone_asset = ctx.assets.zones.get(&membership.zone_key).ok_or_else(|| {
            bad(
                "WorldGenWorldAsset",
                world_key,
                "Zone",
                format!("Zone asset does not exist: {}", membership.zone_key),
            )
        })?;
        let built = build_zone(&ctx, &membership.zone_key, index as i32, &zones_seed)?;
        if zones_by_name
            .insert(zone_asset.seed_name.clone(), Rc::clone(&built))
            .is_some()
        {
            return Err(bad(
                "WorldGenWorldAsset",
                world_key,
                "Zones.SeedName",
                format!("Duplicate zone SeedName: {}", zone_asset.seed_name),
            ));
        }
        zones_by_key.insert(membership.zone_key.clone(), Rc::clone(&built));
        built_zones.push(built);
    }

    let mapping = build_mapping(&ctx, world_key, &zones_by_key)?;
    let unique_candidates = match (&mask_provider, climate_provider.as_ref()) {
        (MaskProvider::Climate(_), Some(provider)) => {
            for zone_name in &climate_unique_zone_names {
                if !zones_by_name.contains_key(zone_name) {
                    return Err(composition(format!("Could not find zone: {zone_name}")));
                }
            }
            provider.get_unique_zone_candidates(&zones_by_name)
        }
        (MaskProvider::Image(_), _) => {
            ensure_image_mask_integrity(world_key, &mask_provider, &mapping)?;
            let mut entries = Vec::new();
            for rule in ctx.memberships.zones.unique_rules(world_key)? {
                let Some(zone) = zones_by_key.get(&rule.zone_key) else {
                    continue;
                };
                entries.push(UniqueEntry::new(
                    Rc::clone(zone),
                    rule.rgb,
                    rule.parent_rgbs.clone(),
                    rule.radius,
                    rule.padding,
                ));
            }
            mask_provider.generate_unique_zone_candidates(&entries, 100)
        }
        _ => Vec::new(),
    };
    if let (MaskProvider::Climate(_), Some(provider)) = (&mask_provider, climate_provider.as_ref())
    {
        ensure_climate_mask_integrity(world_key, provider.get_graph(), &mapping)?;
    }

    let zone_pattern_value = world_asset.zone_pattern.as_ref().ok_or_else(|| {
        bad(
            "WorldGenWorldAsset",
            world_key,
            "ZonePattern",
            "World asset has no ZonePattern value",
        )
    })?;
    let point_generator = build_point_generator_value(
        &ctx,
        zone_pattern_value,
        &base_seed.append(".ZonePatternGenerator"),
        "WorldGenWorldAsset",
        world_key,
    )?;
    let provider = ZonePatternProvider::new(
        point_generator,
        built_zones,
        unique_candidates,
        mask_provider,
        mapping,
    );
    let prefab_loader = Rc::clone(&ctx.prefabs.loader);
    let generator = ChunkGenerator::new_with_prefab_loader(
        provider,
        None,
        Some(Rc::clone(&registries)),
        Rc::clone(&prefab_loader),
    );
    let resolved_world = assets.resolve_world(world_key)?;
    Ok(BuiltWorldGen {
        generator,
        world: resolved_world,
        registries,
        prefab_loader,
        world_key: world_key.to_string(),
    })
}

fn active_zone_memberships(
    assets: &WorldGenAssets,
    memberships: &Memberships,
    world_key: &str,
) -> BuildResult<Vec<ZoneWorldMembership>> {
    let zones = memberships.zones.zones(world_key)?;
    let mut active = Vec::new();
    for membership in zones {
        if membership.dormant() {
            continue;
        }
        let zone_asset = assets.zones.get(&membership.zone_key).ok_or_else(|| {
            bad(
                "WorldGenWorldAsset",
                world_key,
                "Zone",
                format!("Zone asset does not exist: {}", membership.zone_key),
            )
        })?;
        if !membership.pinned {
            if let Some(cave_config) = &zone_asset.cave_config {
                if !cave_config.is_empty() {
                    if let Some(anonymous) =
                        find_anonymous_node_in_config(assets, memberships, cave_config)
                    {
                        let _ = anonymous;
                        continue;
                    }
                }
            }
        }
        active.push(membership.clone());
    }
    if active.is_empty() {
        return Err(bad(
            "WorldGenWorldAsset",
            world_key,
            "World",
            "World asset has no active zone memberships",
        ));
    }
    Ok(active)
}

fn allocate_biomes(
    biome_ids: &mut HashMap<(String, String), i32>,
    zone_key: &str,
    biomes: &[BiomeOccurrence],
    pinned: bool,
    mut next_id: i32,
    world_key: &str,
) -> BuildResult<i32> {
    for biome in biomes {
        if biome.pinned != pinned {
            continue;
        }
        let key = (zone_key.to_string(), biome.biome_key.clone());
        if biome_ids.insert(key, next_id).is_some() {
            return Err(bad(
                "WorldGenWorldAsset",
                world_key,
                "Biomes",
                format!("Duplicate biome occurrence: {zone_key}/{}", biome.biome_key),
            ));
        }
        next_id += 1;
    }
    Ok(next_id)
}

fn select_mask(
    assets: &WorldGenAssets,
    world_key: &str,
    world_asset: &crate::assets::documents::WorldGenWorldAsset,
    seed: &SeedString,
) -> BuildResult<usize> {
    let _ = assets;
    if world_asset.masks.is_empty() {
        return Err(bad(
            "WorldGenWorldAsset",
            world_key,
            "Masks",
            "World asset has no Masks values",
        ));
    }
    let mut builder = WeightedMap::<usize>::builder();
    for (index, mask) in world_asset.masks.iter().enumerate() {
        if mask
            .document
            .get("Mask")
            .filter(|value| !value.is_null())
            .is_none()
        {
            return Err(bad(
                "WorldGenWorldAsset",
                world_key,
                "Masks.Mask",
                "World asset has no Masks.Mask value",
            ));
        }
        builder.put(index, mask.weight);
    }
    let map = builder.build();
    let mut random = FastRandom::new(seed.hash_code() as i64);
    map.get_random(&mut random).copied().ok_or_else(|| {
        bad(
            "WorldGenWorldAsset",
            world_key,
            "Masks",
            "World asset has no Masks values",
        )
    })
}

type MaskBuildResult = (MaskProvider, Option<Rc<ClimateMaskProvider>>, Vec<String>);

fn build_mask(
    ctx: &RuntimeContext<'_>,
    seed: &SeedString,
    world_key: &str,
    world_asset: &crate::assets::documents::WorldGenWorldAsset,
    selected: usize,
) -> BuildResult<MaskBuildResult> {
    let mask = world_asset
        .masks
        .get(selected)
        .expect("selected mask index is valid");
    let mask_type = mask.mask_type.as_deref().unwrap_or("");
    match mask_type {
        "Image" => {
            let resource = mask.resource.clone().unwrap_or_default();
            let image = ctx.assets.load_mask_image(&resource).map_err(|error| {
                if let crate::assets::WorldGenAssetError::InvalidAsset { message, .. } = error {
                    bad("WorldGenWorldAsset", world_key, "Masks.Resource", message)
                } else {
                    error
                }
            })?;
            let pixels = pixel_provider_from_mask_image(&image).map_err(|message| {
                bad("WorldGenWorldAsset", world_key, "Masks.Resource", message)
            })?;
            let mask_seed = seed.append(".MaskProvider");
            let randomizer = match world_asset.randomizer.as_ref() {
                Some(raw) => build_prefab_coordinate_randomizer(
                    ctx,
                    raw,
                    &mask_seed,
                    "WorldGenWorldAsset",
                    world_key,
                )?,
                None => empty_randomizer(),
            };
            let fuzzy = FuzzyZoom::new(
                randomizer,
                pixels,
                world_asset.width as f64 / image.width as f64,
                world_asset.height as f64 / image.height as f64,
                world_asset.offset_x,
                world_asset.offset_y,
            );
            Ok((MaskProvider::new(fuzzy), None, Vec::new()))
        }
        "ClimateMask" => {
            let asset_key = mask.asset.clone().unwrap_or_default();
            let climate_asset = ctx.assets.climate_masks.get(&asset_key).ok_or_else(|| {
                bad(
                    "WorldGenWorldAsset",
                    world_key,
                    "ClimateMask",
                    format!("ClimateMask asset does not exist: {asset_key}"),
                )
            })?;
            let provider = build_climate_mask(ctx, &asset_key, &climate_asset.document, seed)?;
            let unique_names = climate_unique_zone_names(&climate_asset.document);
            let mask_provider = MaskProvider::climate(Rc::clone(&provider));
            Ok((mask_provider, Some(provider), unique_names))
        }
        other => Err(bad(
            "WorldGenWorldAsset",
            world_key,
            "Masks.Mask",
            format!("Unsupported value '{other}'. Expected one of [Image, ClimateMask]."),
        )),
    }
}

fn climate_unique_zone_names(document: &serde_json::Value) -> Vec<String> {
    let mut names = Vec::new();
    let Some(array) = document
        .get("UniqueZones")
        .and_then(serde_json::Value::as_array)
    else {
        return names;
    };
    for item in array {
        let name = item
            .get("Name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string();
        names.push(name);
    }
    names
}

fn pixel_provider_from_mask_image(image: &MaskImage) -> Result<PixelProvider, String> {
    let width = image.width as usize;
    let height = image.height as usize;
    let sample_count = width
        .checked_mul(height)
        .ok_or_else(|| "Mask image dimensions overflow".to_string())?;
    if sample_count == 0 || !image.pixels.len().is_multiple_of(sample_count) {
        return Err("Mask image pixel buffer size does not match its dimensions".to_string());
    }
    let channels = image.pixels.len() / sample_count;
    if !(1..=4).contains(&channels) {
        return Err(format!("Unsupported mask image channel count: {channels}"));
    }
    let pixels = image.pixels.clone();
    Ok(PixelProvider::from_rgb_image(width, height, move |x, y| {
        let index = (y * width + x) * channels;
        match channels {
            1 => {
                let gray = pixels[index] as i32;
                (gray << 16) | (gray << 8) | gray
            }
            2 => {
                let gray = pixels[index] as i32;
                (gray << 16) | (gray << 8) | gray
            }
            3 => {
                let r = pixels[index] as i32;
                let g = pixels[index + 1] as i32;
                let b = pixels[index + 2] as i32;
                (r << 16) | (g << 8) | b
            }
            _ => {
                let r = pixels[index] as i32;
                let g = pixels[index + 1] as i32;
                let b = pixels[index + 2] as i32;
                (r << 16) | (g << 8) | b
            }
        }
    }))
}

fn build_mapping(
    ctx: &RuntimeContext<'_>,
    world_key: &str,
    zones_by_key: &HashMap<String, Rc<Zone>>,
) -> BuildResult<ZoneColorMapping> {
    let claims = ctx.memberships.zones.color_claims(world_key)?;
    let mut claims_by_color: BTreeMap<i32, Vec<Rc<Zone>>> = BTreeMap::new();
    for claim in claims {
        let Some(zone) = zones_by_key.get(&claim.zone_key) else {
            continue;
        };
        claims_by_color
            .entry(claim.rgb)
            .or_default()
            .push(Rc::clone(zone));
    }
    let mut mapping = ZoneColorMapping::new();
    for (rgb, zones) in claims_by_color {
        mapping.add_zones(rgb, zones);
    }
    Ok(mapping)
}

fn require_claim(world_key: &str, rgb: i32, mapping: &ZoneColorMapping) -> BuildResult<()> {
    if mapping.get(rgb).is_some() {
        return Ok(());
    }
    Err(composition(format!(
        "WG-COLOR-UNCLAIMED: World '{world_key}' selected mask emits color '#{:06x}' but no active zone claims it. Generator build is refused to preserve legacy behavior.",
        rgb as u32
    )))
}

fn validate_mapping(
    world_key: &str,
    color: &ClimateColor,
    mapping: &ZoneColorMapping,
) -> BuildResult<()> {
    require_claim(world_key, color.land, mapping)?;
    require_claim(world_key, color.shore, mapping)?;
    require_claim(world_key, color.ocean, mapping)?;
    require_claim(world_key, color.shallow_ocean, mapping)?;
    Ok(())
}

fn ensure_climate_mask_integrity(
    world_key: &str,
    graph: &ClimateGraph,
    mapping: &ZoneColorMapping,
) -> BuildResult<()> {
    for parent in graph.get_parents() {
        if parent.children.is_empty() {
            validate_mapping(world_key, &parent.color, mapping)?;
            validate_mapping(world_key, &parent.island, mapping)?;
        } else {
            for child in &parent.children {
                validate_mapping(world_key, &child.color, mapping)?;
                validate_mapping(world_key, &child.island, mapping)?;
            }
        }
    }
    Ok(())
}

fn ensure_image_mask_integrity(
    world_key: &str,
    provider: &MaskProvider,
    mapping: &ZoneColorMapping,
) -> BuildResult<()> {
    let fuzzy = provider.get_fuzzy_zoom();
    let colors = fuzzy.get_exact_zoom().get_distance_provider().get_colors();
    for rgb in colors {
        require_claim(world_key, *rgb, mapping)?;
    }
    Ok(())
}
