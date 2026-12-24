//! `WorldGenBiomeAsset`, layer, cover, tint, environment, water and fade
//! builders.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use procedural::json::seed_string::SeedString;
use procedural::noise::condition::{
    ConstantBlockFluidCondition, ConstantIntCondition, DefaultCoordinateCondition,
    DefaultCoordinateRndCondition, HeightCondition, IHeightThresholdInterpreter, IIntCondition,
};
use procedural::noise::property::NoiseProperty;
use procedural::noise::supplier::{DoubleRange, DoubleRangeNoiseSupplier};
use serde_json::{Map, Value};
use worldgen_model::block_key::BlockEntry;

use crate::assets::documents::{BiomeKind, LayerKind};
use crate::assets::runtime::block_mask::blocks_condition;
use crate::assets::runtime::common::{
    bad, build_block_fluid, composition, parse_hex, parse_string_array, resolve_environment,
    strip_all_color_prefixes, strip_first_color_prefix, validate_seed_indices, BuildResult, Doc,
    RangeValue, ThresholdValue,
};
use crate::assets::runtime::context::RuntimeContext;
use crate::assets::runtime::membership::PlacementOccurrence;
use crate::assets::runtime::noise::{build_noise_value, NoiseMissingStyle};
use crate::assets::runtime::prefab_pattern::{build_prefab_container_entry, build_prefab_pattern};
use crate::assets::runtime::values::{
    build_height_threshold_value, build_noise_condition_value, default_noise_condition,
};
use crate::biome::biome_interpolation::BiomeInterpolation;
use crate::biome::custom_biome::CustomBiome;
use crate::biome::custom_biome_generator::CustomBiomeGenerator;
use crate::biome::tile_biome::TileBiome;
use crate::container::cover_container::{
    CoverContainer, CoverContainerEntry, CoverContainerEntryPart,
};
use crate::container::environment_container::{
    DefaultEnvironmentContainerEntry, EnvironmentContainer, EnvironmentContainerEntry,
};
use crate::container::fade_container::FadeContainer;
use crate::container::layer_container::{
    DynamicLayer, DynamicLayerEntry, LayerContainer, StaticLayer, StaticLayerEntry,
};
use crate::container::prefab_container::{PrefabContainer, PrefabContainerEntry};
use crate::container::tint_container::{
    DefaultTintContainerEntry, TintContainer, TintContainerEntry,
};
use crate::container::water_container::{Entry as WaterEntry, WaterContainer};
use crate::util::block_fluid_entry::BlockFluidEntry;
use crate::util::condition::HashSetIntCondition;
use crate::util::constant_noise_property::default_zero;
use crate::util::noise_block_array::{Entry as NoiseBlockEntry, NoiseBlockArray};
use crate::weighted_map::{IWeightedMap, WeightedMap};

pub(crate) enum BuiltBiome {
    Tile(Rc<TileBiome>),
    Custom(Rc<CustomBiome>),
}

pub(crate) fn build_biome(
    ctx: &RuntimeContext<'_>,
    biome_key: &str,
    biome_id: i32,
    parent_seed: &SeedString,
    zone_key: &str,
    tile_ids: &HashMap<String, i32>,
) -> BuildResult<BuiltBiome> {
    let asset = ctx.assets.biomes.get(biome_key).ok_or_else(|| {
        bad(
            "WorldGenBiomeAsset",
            biome_key,
            "Biome",
            format!("Biome asset does not exist: {biome_key}"),
        )
    })?;
    let document = &asset.document;
    let doc = Doc::new(document, "WorldGenBiomeAsset", biome_key)?;
    let seed_name = doc.string_or("SeedName", "")?;
    if seed_name.is_empty() {
        return Err(doc.bad("SeedName", "Biome asset has no SeedName value"));
    }
    if let Some(retired) = &asset.retired_layer_field {
        return Err(composition(format!(
            "WG-BIOME-FIELD-RETIRED: WorldGenBiomeAsset '{biome_key}' field 'Layers.{retired}' is retired. Move each layer into a WorldGenLayerAsset under WorldGen/Layers that lists this biome in Biomes."
        )));
    }
    let seed = match asset.kind {
        BiomeKind::Tile => parent_seed.append(&format!(".TileBiome-{seed_name}")),
        BiomeKind::Custom => parent_seed.append(&format!("TileBiome-{seed_name}")),
    };

    let interpolation = match doc.raw("Interpolation") {
        Some(raw) => Rc::new(build_interpolation(ctx, raw, biome_key, zone_key)?),
        None => Rc::new(crate::biome::biome_interpolation::DEFAULT.clone()),
    };
    let custom_generator = match asset.kind {
        BiomeKind::Custom => {
            let raw = doc.raw("CustomBiomeGenerator").ok_or_else(|| {
                doc.bad(
                    "CustomBiomeGenerator",
                    "Biome asset has no CustomBiomeGenerator value",
                )
            })?;
            Some(build_custom_generator(
                ctx, raw, &seed, biome_key, tile_ids,
            )?)
        }
        BiomeKind::Tile => None,
    };
    let threshold_value = doc.raw("TerrainHeightThreshold").ok_or_else(|| {
        doc.bad(
            "TerrainHeightThreshold",
            "Biome asset has no TerrainHeightThreshold value",
        )
    })?;
    let threshold =
        build_height_threshold_value(ctx, threshold_value, &seed, "WorldGenBiomeAsset", biome_key)?;
    let covers = build_covers(ctx, &seed, biome_key)?;
    let layer_memberships = (
        ctx.memberships.static_layers.get(biome_key)?,
        ctx.memberships.dynamic_layers.get(biome_key)?,
    );
    let layers_value = doc
        .raw("Layers")
        .ok_or_else(|| doc.bad("Layers", "Biome asset has no Layers value"))?;
    let layers = build_layers(
        ctx,
        layers_value,
        &seed,
        biome_key,
        layer_memberships.0,
        layer_memberships.1,
    )?;
    let prefabs = build_prefabs(ctx, &seed, biome_key)?;
    let tint = match doc.raw("Tint") {
        Some(raw) => build_tint_value(ctx, raw, &seed, biome_key)?,
        None => build_tint_default(&seed),
    };
    let environment = match doc.raw("Environment") {
        Some(raw) => build_environment_value(ctx, raw, &seed, biome_key)?,
        None => build_environment_default(),
    };
    let water = build_water(ctx, document, &seed, biome_key)?;
    let fade = match doc.raw("Fade") {
        Some(raw) => build_fade(raw, biome_key)?,
        None => FadeContainer::new(0.0, 0.0, 0.0, 0.0, FadeContainer::NO_FADE_HEIGHTMAP),
    };
    let heightmap_noise = match doc.raw("HeightmapNoise") {
        Some(raw) => build_noise_value(
            ctx,
            raw,
            &seed,
            "WorldGenBiomeAsset",
            biome_key,
            "Noise",
            NoiseMissingStyle::Standard,
        )?,
        None => default_zero(),
    };
    let map_color = match doc.opt_string("MapColor")? {
        Some(raw) => {
            let stripped = strip_first_color_prefix(&raw);
            parse_hex(&stripped).map_err(|error| doc.bad("MapColor", error))?
        }
        None => 0xFF0000,
    };

    match asset.kind {
        BiomeKind::Tile => {
            let weight = doc.f64_or("Weight", 1.0)?;
            let size_modifier = doc.f64_or("SizeModifier", 1.0)?;
            Ok(BuiltBiome::Tile(Rc::new(TileBiome::new(
                biome_id,
                seed_name,
                interpolation,
                threshold,
                Rc::new(covers),
                Rc::new(layers),
                prefabs,
                Rc::new(tint),
                Rc::new(environment),
                Rc::new(water),
                Rc::new(fade),
                heightmap_noise,
                weight,
                size_modifier * size_modifier,
                map_color,
            ))))
        }
        BiomeKind::Custom => {
            let generator = custom_generator.ok_or_else(|| {
                doc.bad(
                    "CustomBiomeGenerator",
                    "Biome asset has no CustomBiomeGenerator value",
                )
            })?;
            Ok(BuiltBiome::Custom(Rc::new(CustomBiome::new(
                biome_id,
                seed_name,
                interpolation,
                generator,
                threshold,
                Rc::new(covers),
                Rc::new(layers),
                prefabs,
                Rc::new(tint),
                Rc::new(environment),
                Rc::new(water),
                Rc::new(fade),
                heightmap_noise,
                map_color,
            ))))
        }
    }
}

fn build_custom_generator(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    parent_seed: &SeedString,
    biome_key: &str,
    tile_ids: &HashMap<String, i32>,
) -> BuildResult<Rc<CustomBiomeGenerator>> {
    let doc = Doc::new(value, "WorldGenBiomeAsset", biome_key)?;
    let seed = parent_seed.append(".CustomBiomeGenerator");
    let noise_value = doc
        .raw("Noise")
        .ok_or_else(|| doc.bad("Noise", "Biome asset has no Noise value"))?;
    let noise = build_noise_value(
        ctx,
        noise_value,
        &seed,
        "WorldGenBiomeAsset",
        biome_key,
        "Noise",
        NoiseMissingStyle::Standard,
    )?;
    let threshold_value = doc.raw("Threshold").ok_or_else(|| {
        doc.bad(
            "CustomBiomeGenerator.Threshold",
            "Biome asset has no CustomBiomeGenerator.Threshold value",
        )
    })?;
    let threshold = ThresholdValue::parse(threshold_value)
        .map_err(|error| doc.bad("CustomBiomeGenerator.Threshold", error))?;
    let biome_mask: Rc<dyn IIntCondition> = match doc.raw("BiomeMask") {
        Some(raw) => {
            let names = parse_string_array(raw, "WorldGenBiomeAsset", biome_key, "BiomeMask")?;
            let mut ids = HashSet::new();
            for name in names {
                let id = tile_ids.get(&name).copied().unwrap_or(-1);
                if id < 0 {
                    return Err(doc.bad("Name", format!("Tile biome does not exist: {name}")));
                }
                ids.insert(id);
            }
            Rc::new(HashSetIntCondition::new(ids))
        }
        None => Rc::new(ConstantIntCondition::DEFAULT_TRUE),
    };
    let priority = doc.opt_i32("Priority")?.unwrap_or(0);
    Ok(Rc::new(CustomBiomeGenerator::new(
        noise,
        threshold.build_or_true(),
        biome_mask,
        priority,
    )))
}

fn build_interpolation(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    biome_key: &str,
    zone_key: &str,
) -> BuildResult<BiomeInterpolation> {
    let doc = Doc::new(value, "WorldGenBiomeAsset", biome_key)?;
    let default_radius = doc
        .opt_i32("DefaultRadius")?
        .unwrap_or(crate::chunk::MAX_RADIUS);
    if !(0..=crate::chunk::MAX_RADIUS).contains(&default_radius) {
        return Err(doc.bad(
            "Interpolation.Default",
            format!("Biome interpolation radius is outside the supported range: {default_radius}"),
        ));
    }
    let mut entries: Vec<(i32, i32, Vec<String>)> = Vec::new();
    let mut indices = Vec::new();
    if let Some(raw) = doc.raw("Entries") {
        let Some(array) = raw.as_array() else {
            return Err(doc.bad("Interpolation.Entries", "expected an array"));
        };
        for (index, item) in array.iter().enumerate() {
            let item_doc = Doc::new(item, "WorldGenBiomeAsset", biome_key)?;
            let seed_index = item_doc.opt_i32("SeedIndex")?.unwrap_or(-1);
            indices.push((index, seed_index));
            let mask = match item_doc.raw("Mask") {
                Some(mask_value) => parse_string_array(
                    mask_value,
                    "WorldGenBiomeAsset",
                    biome_key,
                    "Interpolation.Entries",
                )?,
                None => Vec::new(),
            };
            let radius = item_doc.opt_i32("Radius")?.unwrap_or(0);
            entries.push((seed_index, radius, mask));
        }
    }
    validate_seed_indices(&indices, "WorldGenBiomeAsset", biome_key, "Interpolation")?;
    let mut radii: HashMap<i32, i32> = HashMap::new();
    for (seed_index, radius, mask) in entries {
        let _ = seed_index;
        if radius < 0 || radius > default_radius {
            return Err(doc.bad(
                "Interpolation.Entries",
                format!(
                    "Biome interpolation entry radius is outside the supported range: {radius}"
                ),
            ));
        }
        if radius == default_radius {
            continue;
        }
        let radius2 = radius * radius;
        for rule in mask {
            for biome_id in
                ctx.resolve_biome_rule(zone_key, &rule, "WorldGenBiomeAsset", biome_key)?
            {
                if radii.contains_key(&biome_id) {
                    return Err(doc.bad(
                        "Interpolation.Entries",
                        format!("Duplicate biome in interpolation rules: {biome_id}"),
                    ));
                }
                radii.insert(biome_id, radius2);
            }
        }
    }
    Ok(BiomeInterpolation::create(default_radius, radii))
}

fn build_covers(
    ctx: &RuntimeContext<'_>,
    biome_seed: &SeedString,
    biome_key: &str,
) -> BuildResult<CoverContainer> {
    let occurrences = ctx.memberships.covers.get(biome_key)?;
    let mut entries = Vec::with_capacity(occurrences.len());
    for occurrence in occurrences {
        entries.push(build_cover_entry(
            ctx,
            occurrence,
            &biome_seed.append(&occurrence.seed_suffix()),
            biome_key,
        )?);
    }
    Ok(CoverContainer::new(entries))
}

fn build_cover_entry(
    ctx: &RuntimeContext<'_>,
    occurrence: &PlacementOccurrence,
    parent_seed: &SeedString,
    biome_key: &str,
) -> BuildResult<CoverContainerEntry> {
    let doc = Doc::new(&occurrence.document, "WorldGenBiomeAsset", biome_key)?;
    let seed = parent_seed.append(".CoverContainerEntry");
    let blocks = doc.array("Blocks")?.cloned().unwrap_or_default();
    let mut indices = Vec::with_capacity(blocks.len());
    for (index, item) in blocks.iter().enumerate() {
        let item_doc = Doc::new(item, "WorldGenBiomeAsset", biome_key)?;
        let seed_index = item_doc.opt_i32("SeedIndex")?.unwrap_or(-1);
        indices.push((index, seed_index));
    }
    validate_seed_indices(&indices, "WorldGenBiomeAsset", biome_key, "Cover block")?;
    if blocks.is_empty() {
        return Err(doc.bad("Cover", "Cover has no block entries"));
    }
    let mut builder = WeightedMap::<CoverContainerEntryPart>::builder();
    for item in &blocks {
        let item_doc = Doc::new(item, "WorldGenBiomeAsset", biome_key)?;
        let block = item_doc.opt_string("Block")?;
        let fluid = item_doc.opt_string("Fluid")?;
        let entry = build_block_fluid(
            &ctx.registries,
            block.as_deref(),
            fluid.as_deref(),
            true,
            "WorldGenBiomeAsset",
            biome_key,
        )?;
        let offset = item_doc.opt_i32("Offset")?.unwrap_or(0);
        let weight = item_doc.f64_or("Weight", 1.0)?;
        builder.put(CoverContainerEntryPart::new(entry, offset), weight);
    }
    let map_condition = match doc.raw("NoiseMask") {
        Some(raw) => build_noise_condition_value(ctx, raw, &seed, "WorldGenBiomeAsset", biome_key)?,
        None => default_noise_condition(),
    };
    let height_condition = match doc.raw("HeightThreshold") {
        Some(raw) => Rc::new(HeightCondition::new(build_height_threshold_value(
            ctx,
            raw,
            &seed,
            "WorldGenBiomeAsset",
            biome_key,
        )?)) as Rc<dyn procedural::noise::condition::ICoordinateRndCondition>,
        None => Rc::new(DefaultCoordinateRndCondition::True),
    };
    let parent_condition = match doc.raw("Parent") {
        Some(raw) => blocks_condition(ctx, raw, "WorldGenBiomeAsset", biome_key)?,
        None => Rc::new(ConstantBlockFluidCondition::True),
    };
    let density = doc.f64_or("Density", 1.0)?;
    let on_water = doc.bool_or("OnWater", false)?;
    Ok(CoverContainerEntry::new(
        Rc::new(builder.build()),
        map_condition,
        height_condition,
        parent_condition,
        density,
        on_water,
    ))
}

fn build_layers(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    biome_seed: &SeedString,
    biome_key: &str,
    static_occurrences: &[PlacementOccurrence],
    dynamic_occurrences: &[PlacementOccurrence],
) -> BuildResult<LayerContainer> {
    let doc = Doc::new(value, "WorldGenBiomeAsset", biome_key)?;
    let seed = biome_seed.append(".LayerContainer");
    let default_block = doc.string_or("Default", "")?;
    let filling = ctx
        .registries
        .blocks
        .index_of(&default_block)
        .ok_or_else(|| {
            doc.bad(
                "Default",
                format!("Default layer block does not exist: {default_block}"),
            )
        })?;
    let environment = doc.opt_string("Environment")?;
    let filling_environment = resolve_environment(
        &ctx.registries,
        environment.as_deref(),
        "WorldGenBiomeAsset",
        biome_key,
        "Environment",
    )?;
    let mut static_layers = Vec::with_capacity(static_occurrences.len());
    for occurrence in static_occurrences {
        let layer_seed = seed.append(&occurrence.seed_suffix());
        static_layers.push(build_static_layer(ctx, &occurrence.child_key, &layer_seed)?);
    }
    let mut dynamic_layers = Vec::with_capacity(dynamic_occurrences.len());
    for occurrence in dynamic_occurrences {
        let layer_seed = seed.append(&occurrence.seed_suffix());
        dynamic_layers.push(build_dynamic_layer(
            ctx,
            &occurrence.child_key,
            &layer_seed,
        )?);
    }
    Ok(LayerContainer::new(
        filling,
        filling_environment,
        static_layers,
        dynamic_layers,
    ))
}

fn build_static_layer(
    ctx: &RuntimeContext<'_>,
    layer_key: &str,
    parent_seed: &SeedString,
) -> BuildResult<Rc<StaticLayer>> {
    let asset = ctx.assets.layers.get(layer_key).ok_or_else(|| {
        bad(
            "WorldGenLayerAsset",
            layer_key,
            "Layer",
            format!("Layer asset does not exist: {layer_key}"),
        )
    })?;
    if asset.kind != LayerKind::Static {
        return Err(bad(
            "WorldGenLayerAsset",
            layer_key,
            "Type",
            format!("Layer asset is not a static layer: {layer_key}"),
        ));
    }
    let doc = Doc::new(&asset.document, "WorldGenLayerAsset", layer_key)?;
    let seed = parent_seed.append(".StaticLayer");
    let direct_entry = doc.bool_or("DirectEntry", false)?;
    let entries = doc.array("Entries")?.cloned().unwrap_or_default();
    let mut indices = Vec::with_capacity(entries.len());
    for (index, item) in entries.iter().enumerate() {
        let item_doc = Doc::new(item, "WorldGenLayerAsset", layer_key)?;
        let seed_index = item_doc.opt_i32("SeedIndex")?.unwrap_or(-1);
        indices.push((index, seed_index));
    }
    validate_seed_indices(
        &indices,
        "WorldGenLayerAsset",
        layer_key,
        "Static layer entry",
    )?;
    if direct_entry && entries.len() != 1 {
        return Err(doc.bad("Direct", "Direct static layers must have one entry"));
    }
    let mut built = Vec::with_capacity(entries.len());
    for (index, item) in entries.iter().enumerate() {
        let seed_index = indices[index].1;
        let entry_seed = if direct_entry {
            seed.clone()
        } else {
            seed.append(&format!("-{seed_index}"))
        };
        built.push(Rc::new(build_static_layer_entry(
            ctx,
            item,
            &entry_seed,
            layer_key,
        )?));
    }
    let map_condition = match doc.raw("NoiseMask") {
        Some(raw) => build_noise_condition_value(ctx, raw, &seed, "WorldGenLayerAsset", layer_key)?,
        None => default_noise_condition(),
    };
    let environment = doc.opt_string("Environment")?;
    let environment_id = resolve_environment(
        &ctx.registries,
        environment.as_deref(),
        "WorldGenLayerAsset",
        layer_key,
        "Environment",
    )?;
    Ok(Rc::new(StaticLayer::new(
        built,
        map_condition,
        environment_id,
    )))
}

fn build_static_layer_entry(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    parent_seed: &SeedString,
    layer_key: &str,
) -> BuildResult<StaticLayerEntry> {
    let doc = Doc::new(value, "WorldGenLayerAsset", layer_key)?;
    let seed = parent_seed
        .append(".StaticLayerEntry")
        .append(".LayerEntry");
    let min_value = doc.raw("Min").ok_or_else(|| {
        doc.bad(
            "Static layer Min",
            "Biome asset has no Static layer Min value",
        )
    })?;
    let min_range = RangeValue::parse(min_value, true)
        .map_err(|error| doc.bad("Static layer Min", error))?
        .build();
    let min_noise = match doc.raw("MinNoise") {
        Some(raw) => build_noise_value(
            ctx,
            raw,
            &seed,
            "WorldGenLayerAsset",
            layer_key,
            "Noise",
            NoiseMissingStyle::Standard,
        )?,
        None => default_zero(),
    };
    let max_value = doc.raw("Max").ok_or_else(|| {
        doc.bad(
            "Static layer Max",
            "Biome asset has no Static layer Max value",
        )
    })?;
    let max_range = RangeValue::parse(max_value, true)
        .map_err(|error| doc.bad("Static layer Max", error))?
        .build();
    let max_noise = match doc.raw("MaxNoise") {
        Some(raw) => build_noise_value(
            ctx,
            raw,
            &seed,
            "WorldGenLayerAsset",
            layer_key,
            "Noise",
            NoiseMissingStyle::Standard,
        )?,
        None => default_zero(),
    };
    let blocks = match doc.raw("Blocks") {
        Some(raw) => Rc::new(build_noise_block_array(
            ctx,
            raw,
            &seed,
            "WorldGenLayerAsset",
            layer_key,
        )?),
        None => Rc::new(NoiseBlockArray::empty()),
    };
    let map_condition = match doc.raw("NoiseMask") {
        Some(raw) => build_noise_condition_value(ctx, raw, &seed, "WorldGenLayerAsset", layer_key)?,
        None => default_noise_condition(),
    };
    let min_supplier: Rc<dyn procedural::noise::supplier::IDoubleCoordinateSupplier> =
        Rc::new(DoubleRangeNoiseSupplier {
            range: min_range,
            noise_property: min_noise,
        });
    let max_supplier: Rc<dyn procedural::noise::supplier::IDoubleCoordinateSupplier> =
        Rc::new(DoubleRangeNoiseSupplier {
            range: max_range,
            noise_property: max_noise,
        });
    Ok(StaticLayerEntry::new(
        blocks,
        map_condition,
        min_supplier,
        max_supplier,
    ))
}

fn build_dynamic_layer(
    ctx: &RuntimeContext<'_>,
    layer_key: &str,
    parent_seed: &SeedString,
) -> BuildResult<Rc<DynamicLayer>> {
    let asset = ctx.assets.layers.get(layer_key).ok_or_else(|| {
        bad(
            "WorldGenLayerAsset",
            layer_key,
            "Layer",
            format!("Layer asset does not exist: {layer_key}"),
        )
    })?;
    if asset.kind != LayerKind::Dynamic {
        return Err(bad(
            "WorldGenLayerAsset",
            layer_key,
            "Type",
            format!("Layer asset is not a dynamic layer: {layer_key}"),
        ));
    }
    let doc = Doc::new(&asset.document, "WorldGenLayerAsset", layer_key)?;
    let seed = parent_seed.append(".DynamicLayer");
    let direct_entry = doc.bool_or("DirectEntry", false)?;
    let entries = doc.array("Entries")?.cloned().unwrap_or_default();
    let mut indices = Vec::with_capacity(entries.len());
    for (index, item) in entries.iter().enumerate() {
        let item_doc = Doc::new(item, "WorldGenLayerAsset", layer_key)?;
        let seed_index = item_doc.opt_i32("SeedIndex")?.unwrap_or(-1);
        indices.push((index, seed_index));
    }
    validate_seed_indices(
        &indices,
        "WorldGenLayerAsset",
        layer_key,
        "Dynamic layer entry",
    )?;
    if direct_entry && entries.len() != 1 {
        return Err(doc.bad("Direct", "Direct dynamic layers must have one entry"));
    }
    let mut built = Vec::with_capacity(entries.len());
    for (index, item) in entries.iter().enumerate() {
        let seed_index = indices[index].1;
        let entry_seed = if direct_entry {
            seed.clone()
        } else {
            seed.append(&format!("-{seed_index}"))
        };
        built.push(Rc::new(build_dynamic_layer_entry(
            ctx,
            item,
            &entry_seed,
            layer_key,
        )?));
    }
    let map_condition = match doc.raw("NoiseMask") {
        Some(raw) => build_noise_condition_value(ctx, raw, &seed, "WorldGenLayerAsset", layer_key)?,
        None => default_noise_condition(),
    };
    let environment = doc.opt_string("Environment")?;
    let environment_id = resolve_environment(
        &ctx.registries,
        environment.as_deref(),
        "WorldGenLayerAsset",
        layer_key,
        "Environment",
    )?;
    let offset_supplier: Rc<dyn procedural::noise::supplier::IDoubleCoordinateSupplier> =
        if let Some(offset_value) = doc.raw("Offset") {
            let offset_range = RangeValue::parse(offset_value, true)
                .map_err(|error| doc.bad("Offset", error))?
                .build();
            let offset_noise = match doc.raw("OffsetNoise") {
                Some(raw) => build_noise_value(
                    ctx,
                    raw,
                    &seed,
                    "WorldGenLayerAsset",
                    layer_key,
                    "Noise",
                    NoiseMissingStyle::Standard,
                )?,
                None => default_zero(),
            };
            Rc::new(DoubleRangeNoiseSupplier {
                range: offset_range,
                noise_property: offset_noise,
            })
        } else {
            Rc::new(DoubleRangeNoiseSupplier {
                range: Rc::new(DoubleRange::ZERO),
                noise_property: default_zero(),
            })
        };
    Ok(Rc::new(DynamicLayer::new(
        built,
        map_condition,
        environment_id,
        offset_supplier,
    )))
}

fn build_dynamic_layer_entry(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    parent_seed: &SeedString,
    layer_key: &str,
) -> BuildResult<DynamicLayerEntry> {
    let doc = Doc::new(value, "WorldGenLayerAsset", layer_key)?;
    let seed = parent_seed.append(".LayerEntry");
    let blocks = match doc.raw("Blocks") {
        Some(raw) => Rc::new(build_noise_block_array(
            ctx,
            raw,
            &seed,
            "WorldGenLayerAsset",
            layer_key,
        )?),
        None => Rc::new(NoiseBlockArray::empty()),
    };
    let map_condition = match doc.raw("NoiseMask") {
        Some(raw) => build_noise_condition_value(ctx, raw, &seed, "WorldGenLayerAsset", layer_key)?,
        None => default_noise_condition(),
    };
    Ok(DynamicLayerEntry::new(blocks, map_condition))
}

fn build_noise_block_array(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    parent_seed: &SeedString,
    asset_type: &'static str,
    layer_key: &str,
) -> BuildResult<NoiseBlockArray> {
    let doc = Doc::new(value, asset_type, layer_key)?;
    let seed = parent_seed.append(".NoiseBlockArray");
    let direct_entry = doc.bool_or("DirectEntry", false)?;
    let entries = doc.array("Entries")?.cloned().unwrap_or_default();
    let mut indices = Vec::with_capacity(entries.len());
    for (index, item) in entries.iter().enumerate() {
        let item_doc = Doc::new(item, asset_type, layer_key)?;
        let seed_index = item_doc.opt_i32("SeedIndex")?.unwrap_or(-1);
        indices.push((index, seed_index));
    }
    validate_seed_indices(&indices, asset_type, layer_key, "Noise block")?;
    if direct_entry && entries.len() != 1 {
        return Err(doc.bad("Direct", "Direct noise block arrays must have one entry"));
    }
    let mut built = Vec::with_capacity(entries.len());
    for (index, item) in entries.iter().enumerate() {
        let seed_index = indices[index].1;
        let entry_seed = if direct_entry {
            seed.clone()
        } else {
            seed.append(&format!("-{seed_index}"))
        };
        built.push(build_noise_block_entry(
            ctx,
            item,
            &entry_seed.append(".Entry"),
            asset_type,
            layer_key,
        )?);
    }
    Ok(NoiseBlockArray::new(built))
}

fn build_noise_block_entry(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    seed: &SeedString,
    asset_type: &'static str,
    layer_key: &str,
) -> BuildResult<NoiseBlockEntry> {
    let doc = Doc::new(value, asset_type, layer_key)?;
    let block_name = doc.string_or("Block", "")?;
    let block_entry = resolve_noise_block(&ctx.registries, &block_name, asset_type, layer_key)?;
    let repeat_value = match doc.raw("Repeat") {
        Some(raw) => RangeValue::parse(raw, true).map_err(|error| doc.bad("Repeat", error))?,
        None => RangeValue::single(1.0),
    };
    let repetitions = repeat_value.build();
    let noise = match doc.raw("RepeatNoise") {
        Some(raw) => build_noise_value(
            ctx,
            raw,
            seed,
            asset_type,
            layer_key,
            "Noise",
            NoiseMissingStyle::Standard,
        )?,
        None => default_zero(),
    };
    Ok(NoiseBlockEntry::new(
        block_name,
        block_entry,
        repetitions,
        noise,
    ))
}

fn resolve_noise_block(
    registries: &worldgen_model::registry::Registries,
    value: &str,
    asset_type: &'static str,
    layer_key: &str,
) -> BuildResult<BlockFluidEntry> {
    if let Some(fluid) = value.strip_prefix("fluid#") {
        let fluid_id = registries.fluids.index_of(fluid).ok_or_else(|| {
            bad(
                asset_type,
                layer_key,
                "Fluid",
                format!("Fluid does not exist: {fluid}"),
            )
        })?;
        return Ok(BlockFluidEntry::new(0, 0, fluid_id));
    }
    let entry = BlockEntry::decode(value);
    let block_id = registries
        .blocks
        .index_of(&entry.block_type_key)
        .ok_or_else(|| {
            bad(
                asset_type,
                layer_key,
                "Block",
                format!("Block does not exist: {value}"),
            )
        })?;
    Ok(BlockFluidEntry::new(block_id, entry.rotation, 0))
}

fn build_prefabs(
    ctx: &RuntimeContext<'_>,
    biome_seed: &SeedString,
    biome_key: &str,
) -> BuildResult<Option<Rc<PrefabContainer>>> {
    let occurrences = ctx.memberships.prefab_patterns.get(biome_key)?;
    if occurrences.is_empty() {
        return Ok(None);
    }
    let container_seed = biome_seed.append(".PrefabContainer");
    let mut entries: Vec<Rc<PrefabContainerEntry>> = Vec::with_capacity(occurrences.len());
    for occurrence in occurrences {
        let pattern_asset = ctx
            .assets
            .prefab_patterns
            .get(&occurrence.child_key)
            .ok_or_else(|| {
                bad(
                    "WorldGenBiomeAsset",
                    biome_key,
                    "PrefabPattern",
                    format!(
                        "PrefabPattern asset does not exist: {}",
                        occurrence.child_key
                    ),
                )
            })?;
        let entry_seed = container_seed.append(&occurrence.seed_suffix());
        let pattern_seed = entry_seed.append(".PrefabContainerEntry");
        let pattern = build_prefab_pattern(
            ctx,
            &occurrence.child_key,
            &pattern_asset.document,
            &pattern_seed,
        )?;
        entries.push(build_prefab_container_entry(
            ctx,
            &occurrence.document,
            &entry_seed,
            pattern,
            biome_key,
        )?);
    }
    Ok(Some(Rc::new(PrefabContainer::new(entries))))
}

fn build_tint_default_entry(noise: Rc<dyn NoiseProperty>) -> DefaultTintContainerEntry {
    let mut builder = WeightedMap::<i32>::builder();
    builder.put(0xFF0000, 1.0);
    DefaultTintContainerEntry::new(Rc::new(builder.build()), noise)
}

fn build_tint_default(seed: &SeedString) -> TintContainer {
    let _ = seed;
    TintContainer::new(build_tint_default_entry(default_zero()), Vec::new())
}

fn build_color_map(
    doc: &Doc<'_>,
    value: &Value,
    biome_key: &str,
) -> BuildResult<Rc<dyn IWeightedMap<i32>>> {
    let Some(array) = value.as_array() else {
        return Err(doc.bad("Values", "expected an array"));
    };
    let mut indices = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        let item_doc = Doc::new(item, "WorldGenBiomeAsset", biome_key)?;
        let seed_index = item_doc.opt_i32("SeedIndex")?.unwrap_or(-1);
        indices.push((index, seed_index));
    }
    validate_seed_indices(&indices, "WorldGenBiomeAsset", biome_key, "Tint color")?;
    if array.is_empty() {
        return Err(doc.bad("Tint", "Tint has no color values"));
    }
    let mut builder = WeightedMap::<i32>::builder();
    for item in array {
        let item_doc = Doc::new(item, "WorldGenBiomeAsset", biome_key)?;
        let Some(raw) = item_doc.opt_string("Color")? else {
            return Err(item_doc.bad("Color", "Biome asset has no Color value"));
        };
        let stripped = strip_all_color_prefixes(&raw);
        let color = parse_hex(&stripped).map_err(|error| item_doc.bad("Color", error))? & 0xFFFFFF;
        let weight = item_doc.f64_or("Weight", 1.0)?;
        builder.put(color, weight);
    }
    Ok(Rc::new(builder.build()))
}

fn build_tint_value(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    biome_seed: &SeedString,
    biome_key: &str,
) -> BuildResult<TintContainer> {
    let doc = Doc::new(value, "WorldGenBiomeAsset", biome_key)?;
    let seed = biome_seed.append(".TintContainer");
    let entries_source = doc.array("Entries")?.cloned().unwrap_or_default();
    let mut indices = Vec::with_capacity(entries_source.len());
    for (index, item) in entries_source.iter().enumerate() {
        let item_doc = Doc::new(item, "WorldGenBiomeAsset", biome_key)?;
        let seed_index = item_doc.opt_i32("SeedIndex")?.unwrap_or(-1);
        indices.push((index, seed_index));
    }
    validate_seed_indices(&indices, "WorldGenBiomeAsset", biome_key, "Tint")?;
    let mut built = Vec::with_capacity(entries_source.len());
    for (index, item) in entries_source.iter().enumerate() {
        let entry_doc = Doc::new(item, "WorldGenBiomeAsset", biome_key)?;
        let seed_index = indices[index].1;
        let entry_seed = seed
            .append(&format!("-{seed_index}"))
            .append(".TintContainerEntry");
        let Some(values_value) = entry_doc.raw("Values") else {
            return Err(entry_doc.bad("Tint", "Tint has no color values"));
        };
        let mapping = build_color_map(&entry_doc, values_value, biome_key)?;
        let values_len = values_value.as_array().map(Vec::len).unwrap_or(0);
        let property = if values_len > 1 {
            let noise_value = entry_doc.raw("Noise").ok_or_else(|| {
                entry_doc.bad("Tint.Noise", "Biome asset has no Tint.Noise value")
            })?;
            build_noise_value(
                ctx,
                noise_value,
                &entry_seed,
                "WorldGenBiomeAsset",
                biome_key,
                "Noise",
                NoiseMissingStyle::Standard,
            )?
        } else {
            default_zero()
        };
        let consult = match entry_doc.raw("NoiseMask") {
            Some(raw) => {
                build_noise_condition_value(ctx, raw, &entry_seed, "WorldGenBiomeAsset", biome_key)?
            }
            None => default_noise_condition(),
        };
        built.push(TintContainerEntry::new(mapping, property, consult));
    }
    let default_entry = match doc.raw("Default") {
        Some(default_value) => {
            let default_doc = Doc::new(default_value, "WorldGenBiomeAsset", biome_key)?;
            let default_seed = seed
                .append(".DefaultTintContainerEntry")
                .append(".TintContainerEntry");
            let Some(values_value) = default_doc.raw("Values") else {
                return Err(default_doc.bad("Tint", "Tint has no color values"));
            };
            let mapping = build_color_map(&default_doc, values_value, biome_key)?;
            let values_len = values_value.as_array().map(Vec::len).unwrap_or(0);
            let property = if values_len > 1 {
                let noise_value = default_doc.raw("Noise").ok_or_else(|| {
                    default_doc.bad(
                        "Tint.Default.Noise",
                        "Biome asset has no Tint.Default.Noise value",
                    )
                })?;
                build_noise_value(
                    ctx,
                    noise_value,
                    &default_seed,
                    "WorldGenBiomeAsset",
                    biome_key,
                    "Noise",
                    NoiseMissingStyle::Standard,
                )?
            } else {
                default_zero()
            };
            DefaultTintContainerEntry::new(mapping, property)
        }
        None => build_tint_default_entry(default_zero()),
    };
    Ok(TintContainer::new(default_entry, built))
}

fn build_environment_map(
    ctx: &RuntimeContext<'_>,
    doc: &Doc<'_>,
    value: &Value,
    biome_key: &str,
) -> BuildResult<Rc<dyn IWeightedMap<i32>>> {
    let Some(array) = value.as_array() else {
        return Err(doc.bad("Values", "expected an array"));
    };
    let mut indices = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        let item_doc = Doc::new(item, "WorldGenBiomeAsset", biome_key)?;
        let seed_index = item_doc.opt_i32("SeedIndex")?.unwrap_or(-1);
        indices.push((index, seed_index));
    }
    validate_seed_indices(
        &indices,
        "WorldGenBiomeAsset",
        biome_key,
        "Environment value",
    )?;
    if array.is_empty() {
        return Err(doc.bad("Environment", "Environment has no values"));
    }
    let mut builder = WeightedMap::<i32>::builder();
    for item in array {
        let item_doc = Doc::new(item, "WorldGenBiomeAsset", biome_key)?;
        let Some(name) = item_doc.opt_string("Name")? else {
            return Err(item_doc.bad("Name", "Biome asset has no Name value"));
        };
        let index =
            ctx.registries.environments.index_of(&name).ok_or_else(|| {
                doc.bad("Environment", format!("Environment does not exist: {name}"))
            })?;
        let weight = item_doc.f64_or("Weight", 1.0)?;
        builder.put(index, weight);
    }
    Ok(Rc::new(builder.build()))
}

fn build_environment_default() -> EnvironmentContainer {
    let mut builder = WeightedMap::<i32>::builder();
    builder.put(0, 1.0);
    EnvironmentContainer::new(
        DefaultEnvironmentContainerEntry::new(Rc::new(builder.build()), default_zero()),
        Vec::new(),
    )
}

fn build_environment_value(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    biome_seed: &SeedString,
    biome_key: &str,
) -> BuildResult<EnvironmentContainer> {
    let doc = Doc::new(value, "WorldGenBiomeAsset", biome_key)?;
    let entries_source = doc.array("Entries")?.cloned().unwrap_or_default();
    let mut indices = Vec::with_capacity(entries_source.len());
    for (index, item) in entries_source.iter().enumerate() {
        let item_doc = Doc::new(item, "WorldGenBiomeAsset", biome_key)?;
        let seed_index = item_doc.opt_i32("SeedIndex")?.unwrap_or(-1);
        indices.push((index, seed_index));
    }
    validate_seed_indices(&indices, "WorldGenBiomeAsset", biome_key, "Environment")?;
    let mut built = Vec::with_capacity(entries_source.len());
    for (index, item) in entries_source.iter().enumerate() {
        let entry_doc = Doc::new(item, "WorldGenBiomeAsset", biome_key)?;
        let seed_index = indices[index].1;
        let entry_seed = biome_seed
            .append(&format!("-{seed_index}"))
            .append(".EnvironmentContainer");
        let Some(values_value) = entry_doc.raw("Values") else {
            return Err(entry_doc.bad("Environment", "Environment has no values"));
        };
        let mapping = build_environment_map(ctx, &entry_doc, values_value, biome_key)?;
        let values_len = values_value.as_array().map(Vec::len).unwrap_or(0);
        let property = if values_len > 1 {
            let noise_value = entry_doc.raw("Noise").ok_or_else(|| {
                entry_doc.bad(
                    "Environment.Noise",
                    "Biome asset has no Environment.Noise value",
                )
            })?;
            build_noise_value(
                ctx,
                noise_value,
                &entry_seed,
                "WorldGenBiomeAsset",
                biome_key,
                "Noise",
                NoiseMissingStyle::Standard,
            )?
        } else {
            default_zero()
        };
        let consult = match entry_doc.raw("NoiseMask") {
            Some(raw) => {
                build_noise_condition_value(ctx, raw, &entry_seed, "WorldGenBiomeAsset", biome_key)?
            }
            None => default_noise_condition(),
        };
        built.push(EnvironmentContainerEntry::new(mapping, property, consult));
    }
    let default_entry = match doc.raw("Default") {
        Some(default_value) => {
            let default_doc = Doc::new(default_value, "WorldGenBiomeAsset", biome_key)?;
            let default_seed = biome_seed.append(".EnvironmentContainer");
            let Some(values_value) = default_doc.raw("Values") else {
                return Err(default_doc.bad("Environment", "Environment has no values"));
            };
            let mapping = build_environment_map(ctx, &default_doc, values_value, biome_key)?;
            let values_len = values_value.as_array().map(Vec::len).unwrap_or(0);
            let property = if values_len > 1 {
                let noise_value = default_doc.raw("Noise").ok_or_else(|| {
                    default_doc.bad(
                        "Environment.Default.Noise",
                        "Biome asset has no Environment.Default.Noise value",
                    )
                })?;
                build_noise_value(
                    ctx,
                    noise_value,
                    &default_seed,
                    "WorldGenBiomeAsset",
                    biome_key,
                    "Noise",
                    NoiseMissingStyle::Standard,
                )?
            } else {
                default_zero()
            };
            DefaultEnvironmentContainerEntry::new(mapping, property)
        }
        None => {
            let mut builder = WeightedMap::<i32>::builder();
            builder.put(0, 1.0);
            DefaultEnvironmentContainerEntry::new(Rc::new(builder.build()), default_zero())
        }
    };
    Ok(EnvironmentContainer::new(default_entry, built))
}

fn build_water(
    ctx: &RuntimeContext<'_>,
    biome_document: &Value,
    biome_seed: &SeedString,
    biome_key: &str,
) -> BuildResult<WaterContainer> {
    let doc = Doc::new(biome_document, "WorldGenBiomeAsset", biome_key)?;
    let water_values = doc.array("Water")?.cloned().unwrap_or_default();
    let mut indices = Vec::with_capacity(water_values.len());
    for (index, item) in water_values.iter().enumerate() {
        let item_doc = Doc::new(item, "WorldGenBiomeAsset", biome_key)?;
        let seed_index = item_doc.opt_i32("SeedIndex")?.unwrap_or(-1);
        indices.push((index, seed_index));
    }
    validate_seed_indices(&indices, "WorldGenBiomeAsset", biome_key, "Water")?;
    let container_seed = biome_seed.append(".WaterContainer");
    let mut entries = Vec::with_capacity(water_values.len());
    for (index, item) in water_values.iter().enumerate() {
        let water_doc = Doc::new(item, "WorldGenBiomeAsset", biome_key)?;
        let seed_index = indices[index].1;
        let direct_entry = water_doc.bool_or("DirectEntry", false)?;
        let seed = if direct_entry {
            container_seed.clone()
        } else {
            container_seed
                .append(&format!("-{seed_index}"))
                .append(".Entry")
        };
        let fluid = water_doc.opt_string("Fluid")?;
        let block = water_doc.opt_string("Block")?;
        let mut block_id = 0;
        let mut fluid_id = 0;
        if let Some(fluid) = fluid {
            fluid_id =
                ctx.registries.fluids.index_of(&fluid).ok_or_else(|| {
                    water_doc.bad("Fluid", format!("Fluid does not exist: {fluid}"))
                })?;
        } else if let Some(block) = block {
            block_id =
                ctx.registries.blocks.index_of(&block).ok_or_else(|| {
                    water_doc.bad("Block", format!("Block does not exist: {block}"))
                })?;
        } else {
            return Err(water_doc.bad("Water", "Water entry has no Block or Fluid"));
        }
        let min_range = match water_doc.raw("Min") {
            Some(raw) => RangeValue::parse(raw, true)
                .map_err(|error| water_doc.bad("Min", error))?
                .build(),
            None => RangeValue::single(0.0).build(),
        };
        let min_noise = match water_doc.raw("MinNoise") {
            Some(raw) => build_noise_value(
                ctx,
                raw,
                &seed,
                "WorldGenBiomeAsset",
                biome_key,
                "Noise",
                NoiseMissingStyle::Standard,
            )?,
            None => default_zero(),
        };
        let max_value = water_doc
            .raw("Max")
            .ok_or_else(|| water_doc.bad("Water.Max", "Biome asset has no Water.Max value"))?;
        let max_range = RangeValue::parse(max_value, true)
            .map_err(|error| water_doc.bad("Water.Max", error))?
            .build();
        let max_noise = match water_doc.raw("MaxNoise") {
            Some(raw) => build_noise_value(
                ctx,
                raw,
                &seed,
                "WorldGenBiomeAsset",
                biome_key,
                "Noise",
                NoiseMissingStyle::Standard,
            )?,
            None => default_zero(),
        };
        let mask = match water_doc.raw("NoiseMask") {
            Some(raw) => {
                build_noise_condition_value(ctx, raw, &seed, "WorldGenBiomeAsset", biome_key)?
            }
            None => Rc::new(DefaultCoordinateCondition::True),
        };
        entries.push(WaterEntry::new(
            block_id,
            fluid_id,
            Rc::new(DoubleRangeNoiseSupplier {
                range: min_range,
                noise_property: min_noise,
            }),
            Rc::new(DoubleRangeNoiseSupplier {
                range: max_range,
                noise_property: max_noise,
            }),
            mask,
        ));
    }
    Ok(WaterContainer::new(entries))
}

fn build_fade(value: &Value, biome_key: &str) -> BuildResult<FadeContainer> {
    let doc = Doc::new(value, "WorldGenBiomeAsset", biome_key)?;
    let fade_start = doc.f64_or("FadeStart", 0.0)?;
    let fade_length = doc.f64_or("FadeLength", 0.0)?;
    let terrain_start = doc.f64_or("TerrainStart", 0.0)?;
    let terrain_length = doc.f64_or("TerrainLength", 0.0)?;
    let fade_heightmap = doc
        .opt_f64("FadeHeightmap")?
        .unwrap_or(FadeContainer::NO_FADE_HEIGHTMAP);
    Ok(FadeContainer::new(
        fade_start,
        fade_length,
        terrain_start,
        terrain_length,
        fade_heightmap,
    ))
}

#[allow(dead_code)]
fn _unused(_: Option<&Map<String, Value>>, _: Option<&dyn IHeightThresholdInterpreter>) {}
