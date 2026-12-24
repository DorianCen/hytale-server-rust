//! Shared value builders: height thresholds, point generators, noise
//! conditions and rotations.

use std::rc::Rc;

use procedural::json::seed_string::SeedString;
use procedural::noise::cell::distance_calculation_mode::DistanceCalculationMode;
use procedural::noise::cell::evaluator::skip_cell_point_evaluator::{
    SkipCellMode, DEFAULT_NO_SKIP,
};
use procedural::noise::cell::grid_cell_distance_function::GridCellDistanceFunction;
use procedural::noise::cell::hex_cell_distance_function::HexCellDistanceFunction;
use procedural::noise::cell::jitter::CellJitter;
use procedural::noise::condition::{
    BasicHeightThresholdInterpreter, DefaultCoordinateCondition, DoubleThresholdCondition,
    ICoordinateCondition, IHeightThresholdInterpreter, NoiseHeightThresholdInterpreter,
    NoiseMaskCondition,
};
use procedural::noise::point::{
    DistortedPointGenerator, IPointGenerator, OffsetPointGenerator, PointGenerator,
    ScaledPointGenerator,
};
use procedural::noise::supplier::IDoubleRange;
use serde_json::Value;

use crate::assets::runtime::common::{
    bad, enum_value, materialize_hash, parse_f32_array, parse_i32_array, validate_seed_indices,
    BuildResult, Doc, RangeValue, ThresholdValue,
};
use crate::assets::runtime::context::RuntimeContext;
use crate::assets::runtime::noise::{
    build_noise_value, build_prefab_coordinate_randomizer, build_rotation_from_doc,
    NoiseMissingStyle,
};
use crate::prefab::prefab_rotation::PrefabRotation;

/// Java `HeightThresholdValue` dispatch (`Basic` / `Noise`).
pub(crate) fn build_height_threshold_value(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    seed: &SeedString,
    asset_type: &'static str,
    asset_key: &str,
) -> BuildResult<Rc<dyn IHeightThresholdInterpreter>> {
    let doc = Doc::new(value, asset_type, asset_key)?;
    let kind = doc.string_or("Type", "")?;
    match kind.as_str() {
        "Basic" => {
            let Some(positions_value) = doc.raw("Positions") else {
                return Err(doc.bad("Positions", format!("{asset_type} has no Positions value")));
            };
            let positions = parse_i32_array(positions_value, asset_type, asset_key, "Positions")?;
            let Some(values_value) = doc.raw("Values") else {
                return Err(doc.bad("Values", format!("{asset_type} has no Values value")));
            };
            let values = parse_f32_array(values_value, asset_type, asset_key, "Values")?;
            Ok(Rc::new(BasicHeightThresholdInterpreter::new(
                &positions,
                &values,
                worldgen_model::block_priority::HEIGHT,
            )))
        }
        "Noise" => {
            let noise_seed = seed
                .append(".HeightThresholdInterpreter")
                .append(".NoiseHeightThresholdInterpreter");
            let Some(noise_value) = doc.raw("Noise") else {
                return Err(doc.bad("Noise", format!("{asset_type} has no Noise value")));
            };
            let noise = build_noise_value(
                ctx,
                noise_value,
                &noise_seed,
                asset_type,
                asset_key,
                "Noise",
                NoiseMissingStyle::Standard,
            )?;
            let Some(keys_value) = doc.raw("Keys") else {
                return Err(doc.bad("Keys", format!("{asset_type} has no Keys value")));
            };
            let keys = parse_f32_array(keys_value, asset_type, asset_key, "Keys")?;
            let Some(thresholds_value) = doc.raw("Thresholds") else {
                return Err(doc.bad(
                    "Thresholds",
                    format!("{asset_type} has no Thresholds value"),
                ));
            };
            let Some(threshold_values) = thresholds_value.as_array() else {
                return Err(doc.bad("Thresholds", "expected an array"));
            };
            if keys.len() != threshold_values.len() {
                return Err(doc.bad(
                    "HeightThreshold.Thresholds",
                    "Height threshold Keys and Thresholds must have equal lengths",
                ));
            }
            let mut indices = Vec::with_capacity(threshold_values.len());
            let mut child_values = Vec::with_capacity(threshold_values.len());
            for (index, threshold_value) in threshold_values.iter().enumerate() {
                let threshold_doc = Doc::new(threshold_value, asset_type, asset_key)?;
                let seed_index = threshold_doc.opt_i32("SeedIndex")?.unwrap_or(-1);
                indices.push((index, seed_index));
                let Some(child) = threshold_doc.raw("Threshold") else {
                    return Err(threshold_doc.bad(
                        "HeightThreshold.Threshold",
                        format!("{asset_type} has no HeightThreshold.Threshold value"),
                    ));
                };
                child_values.push((seed_index, child.clone()));
            }
            validate_seed_indices(&indices, asset_type, asset_key, "Height threshold")?;
            let mut children = Vec::with_capacity(child_values.len());
            for (seed_index, child) in child_values {
                let child_seed = noise_seed.append(&format!("-{seed_index}"));
                children.push(build_height_threshold_value(
                    ctx,
                    &child,
                    &child_seed,
                    asset_type,
                    asset_key,
                )?);
            }
            Ok(Rc::new(NoiseHeightThresholdInterpreter::new(
                noise, keys, children,
            )))
        }
        other => Err(doc.bad(
            "Type",
            format!("Unsupported value '{other}'. Expected one of [Basic, Noise]."),
        )),
    }
}

/// Java `PointGeneratorValue.build`.
pub(crate) fn build_point_generator_value(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    build_seed: &SeedString,
    asset_type: &'static str,
    asset_key: &str,
) -> BuildResult<Rc<dyn IPointGenerator>> {
    let doc = Doc::new(value, asset_type, asset_key)?;
    let cell_type = doc.string_or("CellType", "SQUARE")?;
    let distance_function: Rc<
        dyn procedural::noise::cell::cell_distance_function::CellDistanceFunction,
    > = match cell_type.as_str() {
        "SQUARE" => GridCellDistanceFunction::distance_function(),
        "HEX" => HexCellDistanceFunction::distance_function(),
        other => {
            return Err(doc.bad(
                "CellType",
                format!("Unsupported value '{other}'. Expected one of [SQUARE, HEX]."),
            ))
        }
    };

    let mut density = None;
    if let Some(density_value) = doc.raw("Density") {
        let threshold =
            ThresholdValue::parse(density_value).map_err(|error| doc.bad("Density", error))?;
        density = Some(
            Rc::new(DoubleThresholdCondition::new(threshold.build_or_true()))
                as Rc<dyn procedural::noise::condition::IDoubleCondition>,
        );
    }
    let mut distance_modifier: Option<Rc<dyn IDoubleRange>> = None;
    if let Some(range_value) = doc.raw("DistanceRange") {
        let range = RangeValue::parse(range_value, true)
            .map_err(|error| doc.bad("DistanceRange", error))?;
        distance_modifier = Some(range.build());
    }
    let distance_mode_text = doc.string_or("DistanceMode", "EUCLIDEAN")?;
    let distance_mode: DistanceCalculationMode = enum_value(
        &distance_mode_text,
        "DistanceMode",
        &["EUCLIDEAN", "MANHATTAN", "NATURAL", "MAX"],
        &[
            DistanceCalculationMode::Euclidean,
            DistanceCalculationMode::Manhattan,
            DistanceCalculationMode::Natural,
            DistanceCalculationMode::Max,
        ],
        asset_type,
        asset_key,
    )?;
    let skip_count = doc.opt_i32("Skip")?.unwrap_or(DEFAULT_NO_SKIP);
    let skip_mode_text = doc.string_or("SkipMode", "CHECKERBOARD")?;
    let skip_mode: SkipCellMode = enum_value(
        &skip_mode_text,
        "SkipMode",
        &["CHECKERBOARD", "GRID"],
        &[SkipCellMode::Checkerboard, SkipCellMode::Grid],
        asset_type,
        asset_key,
    )?;
    let common_jitter = doc.f64_or("Jitter", 1.0)?;
    let jitter_x = doc.f64_or("JitterX", common_jitter)?;
    let jitter_y = doc.f64_or("JitterY", common_jitter)?;
    let jitter_z = doc.f64_or("JitterZ", common_jitter)?;
    let evaluator = procedural::json::point_evaluator_json_loader::point_evaluator_of_skippable(
        Rc::new(distance_mode),
        density,
        distance_modifier,
        skip_count,
        skip_mode,
        CellJitter::of(jitter_x, jitter_y, jitter_z),
    );
    let seed_value = materialize_hash(build_seed, doc.opt_string("Seed")?.as_deref());
    let point_generator = PointGenerator::new(seed_value, distance_function, evaluator);
    let mut result: Rc<dyn IPointGenerator> = if let Some(scale) = doc.opt_f64("Scale")? {
        Rc::new(ScaledPointGenerator::new(point_generator, scale))
    } else {
        Rc::new(point_generator)
    };
    if let Some(randomizer_value) = doc.raw("Randomizer") {
        let randomizer = build_prefab_coordinate_randomizer(
            ctx,
            randomizer_value,
            build_seed,
            asset_type,
            asset_key,
        )?;
        result = Rc::new(DistortedPointGenerator::new(result, randomizer));
    }
    if doc.raw("Offset").is_some()
        || doc.raw("OffsetX").is_some()
        || doc.raw("OffsetY").is_some()
        || doc.raw("OffsetZ").is_some()
    {
        let common = doc.f64_or("Offset", 0.0)?;
        let offset_x = doc.f64_or("OffsetX", common)?;
        let offset_y = doc.f64_or("OffsetY", common)?;
        let offset_z = doc.f64_or("OffsetZ", common)?;
        result = Rc::new(OffsetPointGenerator::new(
            result, offset_x, offset_y, offset_z,
        ));
    }
    if let Some(rotate_value) = doc.raw("Rotate") {
        let rotate_doc = Doc::new(rotate_value, asset_type, asset_key)?;
        let rotation = build_rotation_from_doc(&rotate_doc, "Rotate")?;
        if !rotation.is_none() {
            result = Rc::new(DistortedPointGenerator::new(
                result,
                rotation.into_randomizer(),
            ));
        }
    }
    Ok(result)
}

/// Java `NoiseConditionValue.build`.
pub(crate) fn build_noise_condition_value(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    parent_seed: &SeedString,
    asset_type: &'static str,
    asset_key: &str,
) -> BuildResult<Rc<dyn ICoordinateCondition>> {
    let doc = Doc::new(value, asset_type, asset_key)?;
    let seed = parent_seed.append(".NoiseMaskCondition");
    let Some(noise_value) = doc.raw("Noise") else {
        return Err(doc.bad("Noise", format!("{asset_type} has no Noise value")));
    };
    let property = build_noise_value(
        ctx,
        noise_value,
        &seed,
        asset_type,
        asset_key,
        "Noise",
        NoiseMissingStyle::Standard,
    )?;
    let Some(threshold_value) = doc.raw("Threshold") else {
        return Err(doc.bad(
            "NoiseMask.Threshold",
            "Prefab pattern asset has no NoiseMask.Threshold value",
        ));
    };
    let condition_value = crate::assets::runtime::common::ConditionValue::parse(threshold_value)
        .map_err(|error| doc.bad("NoiseMask.Threshold", error))?;
    let condition = condition_value.build();
    Ok(Rc::new(NoiseMaskCondition::new(property, condition)))
}

pub(crate) fn default_noise_condition() -> Rc<dyn ICoordinateCondition> {
    Rc::new(DefaultCoordinateCondition::True)
}

/// Java `PrefabRotation.valueOf(String)` (exact `ROTATION_*` names).
pub(crate) fn parse_prefab_rotation_exact(
    value: &str,
    field: &str,
    asset_type: &'static str,
    asset_key: &str,
) -> BuildResult<PrefabRotation> {
    enum_value(
        value,
        field,
        &["ROTATION_0", "ROTATION_90", "ROTATION_180", "ROTATION_270"],
        &[
            PrefabRotation::Rotation0,
            PrefabRotation::Rotation90,
            PrefabRotation::Rotation180,
            PrefabRotation::Rotation270,
        ],
        asset_type,
        asset_key,
    )
}

/// Java `PrefabRotation.valueOfExtended(String)`.
pub(crate) fn parse_prefab_rotation_extended(
    value: &str,
    field: &str,
    asset_type: &'static str,
    asset_key: &str,
) -> BuildResult<PrefabRotation> {
    let name = if value.starts_with(PrefabRotation::PREFIX) {
        value.to_string()
    } else {
        format!("{}{}", PrefabRotation::PREFIX, value)
    };
    PrefabRotation::VALUES
        .into_iter()
        .find(|rotation| rotation.name() == name)
        .ok_or_else(|| {
            bad(
                asset_type,
                asset_key,
                field,
                format!(
                    "No enum constant com.hypixel.hytale.server.core.prefab.PrefabRotation.{name}"
                ),
            )
        })
}

/// Parses a required `PrefabRotation[]` field.
pub(crate) fn parse_prefab_rotations(
    value: &Value,
    field: &str,
    asset_type: &'static str,
    asset_key: &str,
    empty_message: &str,
) -> BuildResult<Vec<PrefabRotation>> {
    let Some(array) = value.as_array() else {
        return Err(bad(asset_type, asset_key, field, "expected an array"));
    };
    if array.is_empty() {
        return Err(bad(asset_type, asset_key, field, empty_message));
    }
    let mut rotations = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        let name = item.as_str().ok_or_else(|| {
            bad(
                asset_type,
                asset_key,
                format!("{field}[{index}]"),
                "expected a string",
            )
        })?;
        rotations.push(parse_prefab_rotation_exact(
            name,
            &format!("{field}[{index}]"),
            asset_type,
            asset_key,
        )?);
    }
    Ok(rotations)
}
