//! `ClimateMaskAsset` builder.

use std::rc::Rc;

use procedural::json::seed_string::SeedString;
use procedural::noise::cell::evaluator::jitter_point_evaluator::JitterPointEvaluator;
use procedural::noise::cell::evaluator::normal_point_evaluator::NormalPointEvaluator;
use procedural::noise::cell::grid_cell_distance_function::GridCellDistanceFunction;
use procedural::noise::cell::jitter::{CellJitter, ConstantCellJitter};
use procedural::noise::random::empty_randomizer;
use serde_json::Value;

use crate::assets::runtime::common::{
    bad, materialize_hash, parse_hex, strip_all_color_prefixes, BuildResult, Doc,
};
use crate::assets::runtime::context::RuntimeContext;
use crate::assets::runtime::noise::{
    build_noise_value, build_prefab_coordinate_randomizer, NoiseMissingStyle,
};
use crate::climate::climate_color::ClimateColor;
use crate::climate::climate_graph::{ClimateGraph, FadeMode, RESOLUTION};
use crate::climate::climate_mask_provider::ClimateMaskProvider;
use crate::climate::climate_noise::{ClimateNoise, Grid, Thresholds};
use crate::climate::climate_point::ClimatePoint;
use crate::climate::climate_search::{
    Range as ClimateRange, Rule as ClimateRule, DEFAULT_RADIUS, STEP_SIZE,
};
use crate::climate::climate_type::ClimateType;
use crate::climate::direct_grid::direct_grid;
use crate::climate::unique_climate_generator::{Entry as UniqueEntry, UniqueClimateGenerator};
use procedural::noise::support::Vector2i;

pub(crate) fn build_climate_mask(
    ctx: &RuntimeContext<'_>,
    key: &str,
    value: &Value,
    parent_seed: &SeedString,
) -> BuildResult<Rc<ClimateMaskProvider>> {
    let doc = Doc::new(value, "ClimateMaskAsset", key)?;
    let seed = parent_seed.clone();

    let randomizer = match doc.raw("Randomizer") {
        Some(raw) => build_prefab_coordinate_randomizer(ctx, raw, &seed, "ClimateMaskAsset", key)?,
        None => empty_randomizer(),
    };

    let Some(noise_value) = doc.raw("Noise") else {
        return Err(doc.bad("Noise", "ClimateMask asset has no Noise value"));
    };
    let noise = build_climate_noise(ctx, noise_value, &seed, key)?;

    let Some(climate_value) = doc.raw("Climate") else {
        return Err(doc.bad("Climate", "ClimateMask asset has no Climate value"));
    };
    let graph = build_climate_graph(climate_value, key)?;

    let mut entries = Vec::new();
    if let Some(unique_value) = doc.raw("UniqueZones") {
        let Some(array) = unique_value.as_array() else {
            return Err(doc.bad("UniqueZones", "expected an array"));
        };
        for (index, item) in array.iter().enumerate() {
            entries.push(build_unique_zone(item, key, index)?);
        }
    }
    let unique_generator = if entries.is_empty() {
        UniqueClimateGenerator::empty()
    } else {
        UniqueClimateGenerator::from_entries(entries)
    };

    Ok(Rc::new(ClimateMaskProvider::new(
        randomizer,
        Rc::new(noise),
        Rc::new(graph),
        Rc::new(unique_generator),
    )))
}

fn build_climate_noise(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    seed: &SeedString,
    key: &str,
) -> BuildResult<ClimateNoise> {
    let doc = Doc::new(value, "ClimateMaskAsset", key)?;
    let grid = match doc.raw("Grid") {
        Some(grid_value) => {
            let grid_doc = Doc::new(grid_value, "ClimateMaskAsset", key)?;
            let seed_value = materialize_hash(seed, grid_doc.opt_string("Seed")?.as_deref());
            let scale = grid_doc.f64_or("Scale", 1.0)?;
            let jitter = grid_doc.f64_or("Jitter", 0.8)?;
            let cell_jitter = CellJitter::Constant(ConstantCellJitter::new(jitter, jitter, jitter));
            Grid::new(
                seed_value,
                scale,
                GridCellDistanceFunction::distance_function(),
                Rc::new(JitterPointEvaluator::new(
                    NormalPointEvaluator::euclidean(),
                    cell_jitter,
                )),
            )
        }
        None => Grid::new(0, 1.0, direct_grid(), NormalPointEvaluator::euclidean()),
    };
    let Some(thresholds_value) = doc.raw("Thresholds") else {
        return Err(doc.bad(
            "Noise.Thresholds",
            "ClimateMask asset has no Noise.Thresholds value",
        ));
    };
    let thresholds_doc = Doc::new(thresholds_value, "ClimateMaskAsset", key)?;
    let thresholds = Thresholds::new(
        thresholds_doc.f64_or("Land", Thresholds::LAND_DEFAULT)?,
        thresholds_doc.f64_or("Island", Thresholds::ISLAND_DEFAULT)?,
        thresholds_doc.f64_or("BeachSize", Thresholds::BEACH_SIZE_DEFAULT)?,
        thresholds_doc.f64_or("ShallowOceanSize", Thresholds::SHALLOW_OCEAN_SIZE_DEFAULT)?,
    );
    let Some(continent_value) = doc.raw("Continent") else {
        return Err(doc.bad("Noise", "Noise asset does not exist: "));
    };
    let continent = build_noise_value(
        ctx,
        continent_value,
        seed,
        "ClimateMaskAsset",
        key,
        "Noise",
        NoiseMissingStyle::Climate,
    )?;
    let Some(temperature_value) = doc.raw("Temperature") else {
        return Err(doc.bad("Noise", "Noise asset does not exist: "));
    };
    let temperature = build_noise_value(
        ctx,
        temperature_value,
        seed,
        "ClimateMaskAsset",
        key,
        "Noise",
        NoiseMissingStyle::Climate,
    )?;
    let Some(intensity_value) = doc.raw("Intensity") else {
        return Err(doc.bad("Noise", "Noise asset does not exist: "));
    };
    let intensity = build_noise_value(
        ctx,
        intensity_value,
        seed,
        "ClimateMaskAsset",
        key,
        "Noise",
        NoiseMissingStyle::Climate,
    )?;
    Ok(ClimateNoise::new(
        grid,
        continent,
        temperature,
        intensity,
        thresholds,
    ))
}

fn parse_color_doc(doc: &Doc<'_>, field: &str, default: i32) -> BuildResult<i32> {
    let Some(raw) = doc.opt_string(field)? else {
        return Ok(default);
    };
    let stripped = strip_all_color_prefixes(&raw);
    let color = parse_hex(&stripped).map_err(|error| doc.bad(field, error))?;
    Ok(color & 0xFFFFFF)
}

fn build_climate_color(
    value: Option<&Value>,
    key: &str,
    parent: Option<&ClimateColor>,
) -> BuildResult<ClimateColor> {
    let Some(value) = value else {
        return Ok(ClimateColor::new(
            ClimateColor::UNSET,
            parent.map(|p| p.shore).unwrap_or(ClimateColor::UNSET),
            parent.map(|p| p.ocean).unwrap_or(ClimateColor::UNSET),
            parent
                .map(|p| p.shallow_ocean)
                .unwrap_or(ClimateColor::UNSET),
        ));
    };
    let doc = Doc::new(value, "ClimateMaskAsset", key)?;
    Ok(ClimateColor::new(
        parse_color_doc(&doc, "Land", ClimateColor::UNSET)?,
        parse_color_doc(
            &doc,
            "Shore",
            parent.map(|p| p.shore).unwrap_or(ClimateColor::UNSET),
        )?,
        parse_color_doc(
            &doc,
            "Ocean",
            parent.map(|p| p.ocean).unwrap_or(ClimateColor::UNSET),
        )?,
        parse_color_doc(
            &doc,
            "ShallowOcean",
            parent
                .map(|p| p.shallow_ocean)
                .unwrap_or(ClimateColor::UNSET),
        )?,
    ))
}

fn build_climate_graph(value: &Value, key: &str) -> BuildResult<ClimateGraph> {
    let doc = Doc::new(value, "ClimateMaskAsset", key)?;
    let fade_mode_text = doc.string_or("FadeMode", "CHILDREN")?;
    let fade_mode = match fade_mode_text.as_str() {
        "PARENTS" => FadeMode::Parents,
        "CHILDREN" => FadeMode::Children,
        other => {
            return Err(doc.bad(
                "FadeMode",
                format!("Unsupported value '{other}'. Expected one of [PARENTS, CHILDREN]."),
            ))
        }
    };
    let fade_radius = doc.f64_or("FadeRadius", 50.0)?;
    let fade_distance = doc.f64_or("FadeDistance", 100.0)?;
    let mut parents = Vec::new();
    if let Some(climates) = doc.raw("Climates") {
        let Some(array) = climates.as_array() else {
            return Err(doc.bad("Climates", "expected an array"));
        };
        for (index, item) in array.iter().enumerate() {
            parents.push(build_climate_type(item, key, None, 0, index)?);
        }
    }
    Ok(ClimateGraph::new(
        RESOLUTION,
        parents,
        fade_mode,
        fade_radius,
        fade_distance,
    ))
}

fn build_climate_type(
    value: &Value,
    key: &str,
    parent: Option<&ClimateType>,
    depth: usize,
    index: usize,
) -> BuildResult<Rc<ClimateType>> {
    if depth >= 64 {
        return Err(bad(
            "ClimateMaskAsset",
            key,
            "Climate.Climates",
            "ClimateMask ClimateType Children exceed the maximum depth of 64 during decode.",
        ));
    }
    let doc = Doc::new(value, "ClimateMaskAsset", key)?;
    let _ = index;
    let name = doc.string_or("Name", "")?;
    let color = build_climate_color(doc.raw("Color"), key, parent.map(|p| &p.color))?;
    let island = match doc.raw("Island") {
        Some(island_value) => {
            build_climate_color(Some(island_value), key, parent.map(|p| &p.island))?
        }
        None => color,
    };
    let mut points = Vec::new();
    if let Some(points_value) = doc.raw("Points") {
        let Some(array) = points_value.as_array() else {
            return Err(doc.bad("Points", "expected an array"));
        };
        for (point_index, item) in array.iter().enumerate() {
            let point_doc = Doc::new(item, "ClimateMaskAsset", key)?;
            let temperature = point_doc.f64_or("Temperature", 0.5)?;
            let intensity = point_doc.f64_or("Intensity", 0.5)?;
            let modifier = point_doc.f64_or("Modifier", 1.0)?;
            let _ = point_index;
            points.push(ClimatePoint::with_modifier(
                temperature,
                intensity,
                modifier,
            ));
        }
    }
    let child_parent = ClimateType::new(name.clone(), color, island, points.clone(), Vec::new());
    let mut children = Vec::new();
    if let Some(children_value) = doc.raw("Children") {
        let Some(array) = children_value.as_array() else {
            return Err(doc.bad("Children", "expected an array"));
        };
        for (child_index, item) in array.iter().enumerate() {
            children.push(build_climate_type(
                item,
                key,
                Some(&child_parent),
                depth + 1,
                child_index,
            )?);
        }
    }
    Ok(Rc::new(ClimateType::new(
        name, color, island, points, children,
    )))
}

fn build_unique_zone(value: &Value, key: &str, index: usize) -> BuildResult<UniqueEntry> {
    let doc = Doc::new(value, "ClimateMaskAsset", key)?;
    let name = doc.string_or("Name", "")?;
    let parent = doc.string_or("Parent", "")?;
    let Some(raw_color) = doc.opt_string("Color")? else {
        return Err(doc.bad("Color", "ClimateMask asset has no Color value"));
    };
    let color = parse_hex(&strip_all_color_prefixes(&raw_color))
        .map_err(|error| doc.bad("Color", error))?
        & 0xFFFFFF;
    let radius = doc.opt_i32("Radius")?.unwrap_or(8);
    let origin_x = doc.opt_i32("OriginX")?.unwrap_or(8);
    let origin_y = doc.opt_i32("OriginY")?.unwrap_or(8);
    let min_distance = doc.opt_i32("MinDistance")?.unwrap_or(STEP_SIZE);
    let distance = doc.opt_i32("Distance")?.unwrap_or(DEFAULT_RADIUS);
    let Some(rule_value) = doc.raw("Rule") else {
        return Err(doc.bad(
            "UniqueZones.Rule",
            "ClimateMask asset has no UniqueZones.Rule value",
        ));
    };
    let _ = index;
    let rule = build_climate_rule(rule_value, key)?;
    Ok(UniqueEntry {
        zone: name,
        parent,
        color,
        radius,
        origin: Vector2i {
            x: origin_x,
            y: origin_y,
        },
        min_distance,
        max_distance: distance,
        rule,
    })
}

fn build_climate_rule(value: &Value, key: &str) -> BuildResult<ClimateRule> {
    let doc = Doc::new(value, "ClimateMaskAsset", key)?;
    let build_range = |field: &str| -> BuildResult<ClimateRange> {
        let Some(raw) = doc.raw(field) else {
            return Ok(ClimateRange::DEFAULT);
        };
        let range_doc = Doc::new(raw, "ClimateMaskAsset", key)?;
        let Some(target) = range_doc.opt_f64("Target")? else {
            return Err(range_doc.bad("Target", "Climate range has no Target value"));
        };
        let Some(radius) = range_doc.opt_f64("Radius")? else {
            return Err(range_doc.bad("Radius", "Climate range has no Radius value"));
        };
        let Some(weight) = range_doc.opt_f64("Weight")? else {
            return Err(range_doc.bad("Weight", "Climate range has no Weight value"));
        };
        Ok(ClimateRange::new(target, radius, weight))
    };
    Ok(ClimateRule::new(
        build_range("Continent")?,
        build_range("Temperature")?,
        build_range("Intensity")?,
        build_range("Fade")?,
    ))
}
