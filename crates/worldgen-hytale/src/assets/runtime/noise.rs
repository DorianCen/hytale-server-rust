//! `NoiseAsset` / coordinate-randomizer value builders.

use std::path::Path;
use std::rc::Rc;

use hytale_math::trig_math_util::DEG_TO_RAD;
use procedural::json::noise_function_json_loader::NoiseFunctionJsonLoader;
use procedural::json::seed_string::SeedString;
use procedural::noise::function::NoiseFunction;
use procedural::noise::property::blend_noise_property::BlendNoiseProperty;
use procedural::noise::property::curve_noise_property::{power_curve, CurveNoiseProperty};
use procedural::noise::property::distorted_noise_property::DistortedNoiseProperty;
use procedural::noise::property::fractal_noise_property::{FractalMode, FractalNoiseProperty};
use procedural::noise::property::gradient_noise_property::{GradientMode, GradientNoiseProperty};
use procedural::noise::property::invert_noise_property::InvertNoiseProperty;
use procedural::noise::property::max_noise_property::MaxNoiseProperty;
use procedural::noise::property::min_noise_property::MinNoiseProperty;
use procedural::noise::property::multiply_noise_property::MultiplyNoiseProperty;
use procedural::noise::property::noise_formula_property::NoiseFormula;
use procedural::noise::property::normalize_noise_property::NormalizeNoiseProperty;
use procedural::noise::property::offset_noise_property::OffsetNoiseProperty;
use procedural::noise::property::rotate_noise_property::RotateNoiseProperty;
use procedural::noise::property::scale_noise_property::ScaleNoiseProperty;
use procedural::noise::property::single_noise_property::SingleNoiseProperty;
use procedural::noise::property::sum_noise_property::{SumNoiseProperty, SumNoisePropertyEntry};
use procedural::noise::property::NoiseProperty;
use procedural::noise::random::{
    empty_randomizer, AmplitudeNoiseProperty, CoordinateOriginRotator, CoordinateRandomizer,
    CoordinateRotator, ICoordinateRandomizer, RotatedCoordinateRandomizer,
};
use serde_json::{Map, Value};

use crate::assets::runtime::common::{
    bad, composition, enum_value, materialize_hash, parse_f64_array, parse_range_field,
    BuildResult, Doc,
};
use crate::assets::runtime::context::RuntimeContext;

const LEAF_TYPES: [&str; 11] = [
    "CELL",
    "CONSTANT",
    "DISTANCE",
    "GRID",
    "PERLIN",
    "OLD_SIMPLEX",
    "POINT",
    "SIMPLEX",
    "VALUE",
    "MESH",
    "BRANCH",
];

const ALL_KINDS: [&str; 25] = [
    "MAX",
    "MIN",
    "SUM",
    "SCALE",
    "FORMULA",
    "MULTIPLY",
    "DISTORTED",
    "NORMALIZE",
    "INVERT",
    "OFFSET",
    "ROTATE",
    "GRADIENT",
    "CURVE",
    "BLEND",
    "CELL",
    "CONSTANT",
    "DISTANCE",
    "GRID",
    "PERLIN",
    "OLD_SIMPLEX",
    "POINT",
    "SIMPLEX",
    "VALUE",
    "MESH",
    "BRANCH",
];

#[derive(Default)]
pub(crate) struct NoiseBuildState {
    references: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoiseMissingStyle {
    Standard,
    Climate,
}

/// Java `NoiseAsset.build` (top-level call from another asset type).
pub(crate) fn build_noise_value(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    seed: &SeedString,
    asset_type: &'static str,
    asset_key: &str,
    field: &str,
    missing_style: NoiseMissingStyle,
) -> BuildResult<Rc<dyn NoiseProperty>> {
    match value {
        Value::String(id) => {
            let Some(asset) = ctx.assets.noises.get(id) else {
                let message = match missing_style {
                    NoiseMissingStyle::Standard => format!("Noise asset does not exist: {id}"),
                    NoiseMissingStyle::Climate => format!("No Noise asset with id {id}"),
                };
                return Err(bad(asset_type, asset_key, field, message));
            };
            let mut state = NoiseBuildState::default();
            build_noise_asset_doc(&asset.document, seed, &mut state, ctx, id)
        }
        _ => {
            let mut state = NoiseBuildState::default();
            build_noise_asset_doc(value, seed, &mut state, ctx, "")
        }
    }
}

fn build_noise_reference_value(
    value: &Value,
    seed: &SeedString,
    state: &mut NoiseBuildState,
    ctx: &RuntimeContext<'_>,
    current_key: &str,
    field: &str,
) -> BuildResult<Rc<dyn NoiseProperty>> {
    match value {
        Value::String(id) => {
            if state.references.iter().any(|reference| reference == id) {
                let mut chain = state.references.join(" -> ");
                if !chain.is_empty() {
                    chain.push_str(" -> ");
                }
                chain.push_str(id);
                return Err(composition(format!(
                    "WG-NOISE-REFERENCE-CYCLE: Noise reference cycle {chain}. Generator build is refused."
                )));
            }
            if state.references.len() >= 128 {
                return Err(composition(format!(
                    "WG-NOISE-REFERENCE-DEPTH: Noise references exceed 128 entries at '{id}'. Generator build is refused."
                )));
            }
            state.references.push(id.clone());
            let result = match ctx.assets.noises.get(id) {
                None => Err(bad(
                    "NoiseAsset",
                    current_key,
                    field,
                    format!("Noise asset does not exist: {id}"),
                )),
                Some(asset) => build_noise_asset_doc(&asset.document, seed, state, ctx, id),
            };
            state.references.pop();
            result
        }
        _ => build_noise_asset_doc(value, seed, state, ctx, ""),
    }
}

fn required_noise_refs<'a>(
    doc: &Doc<'_>,
    raw_doc: &'a Value,
) -> BuildResult<(Vec<&'a Value>, bool)> {
    let Some(map) = raw_doc.as_object() else {
        return Err(doc.bad("document", "expected a JSON object"));
    };
    let Some(value) = map.get("Noise").filter(|value| !value.is_null()) else {
        return Err(doc.bad("Noise", "Noise asset has no Noise value"));
    };
    if let Some(array) = value.as_array() {
        Ok((array.iter().collect(), true))
    } else {
        Ok((vec![value], false))
    }
}

fn build_indexed_noise(
    raw_doc: &Value,
    build_seed: &SeedString,
    state: &mut NoiseBuildState,
    ctx: &RuntimeContext<'_>,
    key: &str,
) -> BuildResult<Vec<Rc<dyn NoiseProperty>>> {
    let doc = Doc::new(raw_doc, "NoiseAsset", key)?;
    let (references, is_array) = required_noise_refs(&doc, raw_doc)?;
    if !is_array {
        return Ok(Vec::new());
    }
    let mut properties = Vec::with_capacity(references.len());
    for (index, reference) in references.into_iter().enumerate() {
        let child_seed = build_seed.append(&format!("-#{index}"));
        properties.push(build_noise_reference_value(
            reference,
            &child_seed,
            state,
            ctx,
            key,
            &format!("Noise[{index}]"),
        )?);
    }
    Ok(properties)
}

fn build_repeated_noise(
    raw_doc: &Value,
    build_seed: &SeedString,
    state: &mut NoiseBuildState,
    ctx: &RuntimeContext<'_>,
    key: &str,
) -> BuildResult<Vec<Rc<dyn NoiseProperty>>> {
    let doc = Doc::new(raw_doc, "NoiseAsset", key)?;
    let (references, _) = required_noise_refs(&doc, raw_doc)?;
    let mut properties = Vec::with_capacity(references.len());
    for (index, reference) in references.into_iter().enumerate() {
        properties.push(build_noise_reference_value(
            reference,
            build_seed,
            state,
            ctx,
            key,
            &format!("Noise[{index}]"),
        )?);
    }
    Ok(properties)
}

fn build_single_noise(
    raw_doc: &Value,
    build_seed: &SeedString,
    state: &mut NoiseBuildState,
    ctx: &RuntimeContext<'_>,
    key: &str,
) -> BuildResult<Rc<dyn NoiseProperty>> {
    let doc = Doc::new(raw_doc, "NoiseAsset", key)?;
    let (references, is_array) = required_noise_refs(&doc, raw_doc)?;
    if is_array || references.len() != 1 {
        return Err(doc.bad("Noise", "Noise must be a single value"));
    }
    build_noise_reference_value(references[0], build_seed, state, ctx, key, "Noise")
}

fn parse_formula(value: &str, field: &str, key: &str) -> BuildResult<NoiseFormula> {
    let names = [
        "NORMAL",
        "INVERTED",
        "SQUARED",
        "INVERTED_SQUARED",
        "SQRT",
        "INVERTED_SQRT",
        "RIDGED",
        "INVERTED_RIDGED",
        "RIDGED_SQRT",
        "INVERTED_RIDGED_SQRT",
        "RIDGED_FIX",
        "INVERTED_RIDGED_FIX",
        "RIDGED_SQRT_FIX",
        "INVERTED_RIDGED_SQRT_FIX",
        "RIDGED_SQUARED_FIX",
        "INVERTED_RIDGED_SQUARED_FIX",
    ];
    let variants = [
        NoiseFormula::Normal,
        NoiseFormula::Inverted,
        NoiseFormula::Squared,
        NoiseFormula::InvertedSquared,
        NoiseFormula::Sqrt,
        NoiseFormula::InvertedSqrt,
        NoiseFormula::Ridged,
        NoiseFormula::InvertedRidged,
        NoiseFormula::RidgedSqrt,
        NoiseFormula::InvertedRidgedSqrt,
        NoiseFormula::RidgedFix,
        NoiseFormula::InvertedRidgedFix,
        NoiseFormula::RidgedSqrtFix,
        NoiseFormula::InvertedRidgedSqrtFix,
        NoiseFormula::RidgedSquaredFix,
        NoiseFormula::InvertedRidgedSquaredFix,
    ];
    enum_value(value, field, &names, &variants, "NoiseAsset", key)
}

fn parse_fractal_mode(value: &str, field: &str, key: &str) -> BuildResult<FractalMode> {
    enum_value(
        value,
        field,
        &["FBM", "BILLOW", "MULTI_RIGID", "OLDSCHOOL", "MIN", "MAX"],
        &[
            FractalMode::Fbm,
            FractalMode::Billow,
            FractalMode::MultiRigid,
            FractalMode::Oldschool,
            FractalMode::Min,
            FractalMode::Max,
        ],
        "NoiseAsset",
        key,
    )
}

fn parse_gradient_mode(value: &str, field: &str, key: &str) -> BuildResult<GradientMode> {
    enum_value(
        value,
        field,
        &["MAGNITUDE", "ANGLE", "ANGLE_ABS"],
        &[
            GradientMode::Magnitude,
            GradientMode::Angle,
            GradientMode::AngleAbs,
        ],
        "NoiseAsset",
        key,
    )
}

pub(crate) enum BuiltRotation {
    None,
    Plain(CoordinateRotator),
    Origin(CoordinateOriginRotator),
}

impl BuiltRotation {
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    pub fn matrix_rotator(&self) -> CoordinateRotator {
        match self {
            Self::None => CoordinateRotator::none(),
            Self::Plain(rotator) => rotator.clone(),
            Self::Origin(rotator) => rotator.base.clone(),
        }
    }

    pub fn into_randomizer(self) -> Rc<dyn ICoordinateRandomizer> {
        match self {
            Self::None => empty_randomizer(),
            Self::Plain(rotator) => Rc::new(rotator),
            Self::Origin(rotator) => Rc::new(rotator),
        }
    }
}

pub(crate) fn build_rotation(
    pitch: f64,
    yaw: f64,
    origin_x: f64,
    origin_y: f64,
    origin_z: f64,
) -> BuiltRotation {
    let pitch_radians = pitch * DEG_TO_RAD as f64;
    let yaw_radians = yaw * DEG_TO_RAD as f64;
    if pitch_radians == 0.0 && yaw_radians == 0.0 {
        return BuiltRotation::None;
    }
    if origin_x == 0.0 && origin_y == 0.0 && origin_z == 0.0 {
        return BuiltRotation::Plain(CoordinateRotator::new(pitch_radians, yaw_radians));
    }
    BuiltRotation::Origin(CoordinateOriginRotator::new(
        pitch_radians,
        yaw_radians,
        origin_x,
        origin_y,
        origin_z,
    ))
}

pub(crate) fn build_rotation_from_doc(
    doc: &Doc<'_>,
    field_prefix: &str,
) -> BuildResult<BuiltRotation> {
    let pitch = doc.f64_or("Pitch", 0.0)?;
    let yaw = doc.f64_or("Yaw", 0.0)?;
    let origin_x = doc.f64_or("OriginX", 0.0)?;
    let origin_y = doc.f64_or("OriginY", 0.0)?;
    let origin_z = doc.f64_or("OriginZ", 0.0)?;
    let _ = field_prefix;
    Ok(build_rotation(pitch, yaw, origin_x, origin_y, origin_z))
}

fn build_offset_noise(
    doc: &Doc<'_>,
    property: Rc<dyn NoiseProperty>,
) -> BuildResult<Rc<dyn NoiseProperty>> {
    let common = doc.f64_or("Offset", 0.0)?;
    let offset_x = doc.f64_or("OffsetX", common)?;
    let offset_y = doc.f64_or("OffsetY", common)?;
    let offset_z = doc.f64_or("OffsetZ", common)?;
    Ok(Rc::new(OffsetNoiseProperty::new(
        property, offset_x, offset_y, offset_z,
    )))
}

fn build_noise_asset_doc(
    value: &Value,
    parent_seed: &SeedString,
    state: &mut NoiseBuildState,
    ctx: &RuntimeContext<'_>,
    key: &str,
) -> BuildResult<Rc<dyn NoiseProperty>> {
    let doc = Doc::new(value, "NoiseAsset", key)?;
    let kind = doc.opt_string("Type")?.unwrap_or_default();
    if kind.is_empty() {
        return Err(doc.bad("Type", "Noise asset has no Type value"));
    }
    if !ALL_KINDS.contains(&kind.as_str()) {
        return Err(doc.bad(
            "Type",
            format!(
                "Unsupported value '{kind}'. Expected one of [{}].",
                ALL_KINDS.join(", ")
            ),
        ));
    }
    let build_seed = parent_seed.append(".NoiseProperty");
    let mut property: Rc<dyn NoiseProperty> = match kind.as_str() {
        "MAX" => Rc::new(MaxNoiseProperty::new(build_indexed_noise(
            value,
            &build_seed,
            state,
            ctx,
            key,
        )?)),
        "MIN" => Rc::new(MinNoiseProperty::new(build_indexed_noise(
            value,
            &build_seed,
            state,
            ctx,
            key,
        )?)),
        "MULTIPLY" => Rc::new(MultiplyNoiseProperty::new(build_indexed_noise(
            value,
            &build_seed,
            state,
            ctx,
            key,
        )?)),
        "SUM" => {
            let children = build_indexed_noise(value, &build_seed, state, ctx, key)?;
            let Some(factors_value) = doc.raw("Factors") else {
                return Err(doc.bad("Factors", "Noise asset has no Factors value"));
            };
            let factors = parse_f64_array(factors_value, "NoiseAsset", key, "Factors")?;
            if factors.len() < children.len() {
                return Err(doc.bad(
                    format!("Factors[{}]", factors.len()),
                    "Each noise operand requires a corresponding factor",
                ));
            }
            let entries = children
                .into_iter()
                .enumerate()
                .map(|(index, child)| SumNoisePropertyEntry::new(child, factors[index]))
                .collect();
            Rc::new(SumNoiseProperty::new(entries))
        }
        "SCALE" => {
            let child = build_single_noise(value, &build_seed, state, ctx, key)?;
            let scale = doc
                .opt_f64("Scale")?
                .ok_or_else(|| doc.bad("Scale", "Noise asset has no Scale value"))?;
            Rc::new(ScaleNoiseProperty::uniform(child, scale))
        }
        "FORMULA" => {
            let child = build_single_noise(value, &build_seed, state, ctx, key)?;
            let formula_text = doc
                .opt_string("Formula")?
                .ok_or_else(|| doc.bad("Formula", "Noise asset has no Formula value"))?;
            let formula = parse_formula(&formula_text, "Formula", key)?;
            Rc::new(NoiseFormulaPropertyWrapper::with_enum(child, formula))
        }
        "DISTORTED" => {
            let child = build_single_noise(value, &build_seed, state, ctx, key)?;
            let Some(randomizer_value) = doc.raw("Randomizer").cloned() else {
                return Err(doc.bad("Randomizer", "Noise asset has no Randomizer value"));
            };
            let randomizer =
                build_noise_coordinate_randomizer(ctx, &randomizer_value, &build_seed, state, key)?;
            Rc::new(DistortedNoiseProperty::new(child, randomizer))
        }
        "NORMALIZE" => {
            let child = build_single_noise(value, &build_seed, state, ctx, key)?;
            let Some(range) = parse_range_field(&doc, "Range", true)? else {
                return Err(doc.bad("Range", "Noise asset has no Range value"));
            };
            let built = range.build();
            Rc::new(NormalizeNoiseProperty::new(
                child,
                built.get_value(0.0),
                built.get_value(1.0) - built.get_value(0.0),
            ))
        }
        "INVERT" => {
            let child = build_single_noise(value, &build_seed, state, ctx, key)?;
            Rc::new(InvertNoiseProperty::new(child))
        }
        "OFFSET" => {
            let child = build_single_noise(value, &build_seed, state, ctx, key)?;
            build_offset_noise(&doc, child)?
        }
        "ROTATE" => {
            let child = build_single_noise(value, &build_seed, state, ctx, key)?;
            let Some(rotate_value) = doc.raw("Rotate") else {
                return Err(doc.bad("Rotate", "Noise asset has no Rotate value"));
            };
            let rotate_doc = Doc::new(rotate_value, "NoiseAsset", key)?;
            let rotation = build_rotation_from_doc(&rotate_doc, "Rotate")?;
            Rc::new(RotateNoiseProperty::with_rotator(
                child,
                rotation.matrix_rotator(),
            ))
        }
        "GRADIENT" => {
            let child = build_single_noise(value, &build_seed, state, ctx, key)?;
            let mode_text = doc.string_or("Mode", "MAGNITUDE")?;
            let mode = parse_gradient_mode(&mode_text, "Mode", key)?;
            let distance = doc.f64_or("Distance", 5.0)?;
            let normalize = match parse_range_field(&doc, "Normalize", false)? {
                Some(range) => range.first(),
                None => 0.1,
            };
            Rc::new(GradientNoiseProperty::new(child, mode, distance, normalize))
        }
        "CURVE" => {
            let child = build_single_noise(value, &build_seed, state, ctx, key)?;
            let a = doc.f64_or("A", 2.0)?;
            let b = doc.f64_or("B", -2.0)?;
            Rc::new(CurveNoiseProperty::new(child, power_curve(a, b)))
        }
        "BLEND" => {
            let alpha_value = doc
                .raw("Alpha")
                .ok_or_else(|| doc.bad("Alpha", "Noise asset has no Alpha value"))?;
            let alpha =
                build_noise_reference_value(alpha_value, &build_seed, state, ctx, key, "Alpha")?;
            let children = build_repeated_noise(value, &build_seed, state, ctx, key)?;
            let Some(thresholds_value) = doc.raw("Thresholds") else {
                return Err(doc.bad("Thresholds", "Noise asset has no Thresholds value"));
            };
            let thresholds = parse_f64_array(thresholds_value, "NoiseAsset", key, "Thresholds")?;
            if children.len() != thresholds.len() {
                return Err(doc.bad(
                    "Thresholds",
                    "Number of noises must match number of thresholds",
                ));
            }
            let mut previous = f64::NEG_INFINITY;
            for (index, threshold) in thresholds.iter().enumerate() {
                if !threshold.is_finite() || *threshold <= previous {
                    return Err(doc.bad(
                        format!("Thresholds[{index}]"),
                        "Thresholds must be finite and strictly increasing",
                    ));
                }
                previous = *threshold;
            }
            Rc::new(BlendNoiseProperty::new(alpha, children, thresholds))
        }
        kind if LEAF_TYPES.contains(&kind) => {
            build_leaf_property(value, &doc, &build_seed, state, ctx, key, kind)?
        }
        _ => unreachable!("kind was validated against ALL_KINDS"),
    };

    // The trailing generic wrappers, in Java's exact order.
    if kind != "FORMULA" {
        if let Some(formula_text) = doc.opt_string("Formula")? {
            let formula = parse_formula(&formula_text, "Formula", key)?;
            property = Rc::new(NoiseFormulaPropertyWrapper::with_enum(property, formula));
        }
    }
    if kind != "CURVE" {
        if let Some(curve_value) = doc.raw("Curve") {
            let curve_doc = Doc::new(curve_value, "NoiseAsset", key)?;
            let a = curve_doc.f64_or("A", 2.0)?;
            let b = curve_doc.f64_or("B", -2.0)?;
            property = Rc::new(CurveNoiseProperty::new(property, power_curve(a, b)));
        }
    }
    if kind != "SCALE" {
        if let Some(scale) = doc.opt_f64("Scale")? {
            property = Rc::new(ScaleNoiseProperty::uniform(property, scale));
        }
    }
    if kind != "NORMALIZE" && kind != "GRADIENT" {
        if let Some(range) = parse_range_field(&doc, "Normalize", true)? {
            let built = range.build();
            property = Rc::new(NormalizeNoiseProperty::new(
                property,
                built.get_value(0.0),
                built.get_value(1.0) - built.get_value(0.0),
            ));
        }
    }
    if kind != "OFFSET"
        && (doc.raw("Offset").is_some()
            || doc.raw("OffsetX").is_some()
            || doc.raw("OffsetY").is_some()
            || doc.raw("OffsetZ").is_some())
    {
        property = build_offset_noise(&doc, property)?;
    }
    if kind != "ROTATE" && (doc.raw("Pitch").is_some() || doc.raw("Yaw").is_some()) {
        let rotation = build_rotation_from_doc(&doc, "")?;
        property = Rc::new(RotateNoiseProperty::with_rotator(
            property,
            rotation.matrix_rotator(),
        ));
    }
    if kind != "GRADIENT" {
        if let Some(gradient_value) = doc.raw("Gradient") {
            let gradient_doc = Doc::new(gradient_value, "NoiseAsset", key)?;
            let mode_text = gradient_doc.string_or("Mode", "MAGNITUDE")?;
            let mode = parse_gradient_mode(&mode_text, "Mode", key)?;
            let distance = gradient_doc.f64_or("Distance", 5.0)?;
            let normalize = gradient_doc.f64_or("Normalize", 0.1)?;
            property = Rc::new(GradientNoiseProperty::new(
                property, mode, distance, normalize,
            ));
        }
    }
    Ok(property)
}

// Alias avoids a long import conflict with the wrapper type name.
use procedural::noise::property::noise_formula_property::NoiseFormulaProperty as NoiseFormulaPropertyWrapper;

fn build_leaf_property(
    raw_doc: &Value,
    doc: &Doc<'_>,
    build_seed: &SeedString,
    state: &mut NoiseBuildState,
    ctx: &RuntimeContext<'_>,
    key: &str,
    kind: &str,
) -> BuildResult<Rc<dyn NoiseProperty>> {
    let legacy = legacy_noise_value(raw_doc, state, ctx, key)?;
    let function: Rc<dyn NoiseFunction> =
        NoiseFunctionJsonLoader::new(build_seed.clone(), Path::new("."), Some(legacy)).load();
    let seed_value = materialize_hash(build_seed, doc.opt_string("Seed")?.as_deref());
    if let Some(octaves) = doc.opt_i32("Octaves")? {
        let mode_text = doc.string_or("FractalMode", "FBM")?;
        let mode = parse_fractal_mode(&mode_text, "FractalMode", key)?;
        let lacunarity = doc.f64_or("Lacunarity", 2.0)?;
        let persistence = doc.f64_or("Persistence", 0.5)?;
        Ok(Rc::new(FractalNoiseProperty::new(
            seed_value,
            function,
            mode,
            octaves,
            lacunarity,
            persistence,
        )))
    } else {
        if kind.is_empty() {
            return Err(doc.bad("Type", "Noise asset has no Type value"));
        }
        Ok(Rc::new(SingleNoiseProperty::new(seed_value, function)))
    }
}

fn expand_noise_child(
    value: &Value,
    state: &mut NoiseBuildState,
    ctx: &RuntimeContext<'_>,
    key: &str,
) -> BuildResult<Value> {
    match value {
        Value::String(id) => {
            if state.references.iter().any(|reference| reference == id) {
                let mut chain = state.references.join(" -> ");
                if !chain.is_empty() {
                    chain.push_str(" -> ");
                }
                chain.push_str(id);
                return Err(composition(format!(
                    "WG-NOISE-REFERENCE-CYCLE: Noise reference cycle {chain}. Generator build is refused."
                )));
            }
            if state.references.len() >= 128 {
                return Err(composition(format!(
                    "WG-NOISE-REFERENCE-DEPTH: Noise references exceed 128 entries at '{id}'. Generator build is refused."
                )));
            }
            state.references.push(id.clone());
            let result = match ctx.assets.noises.get(id) {
                None => Err(bad(
                    "NoiseAsset",
                    key,
                    "Noise",
                    format!("Noise asset does not exist: {id}"),
                )),
                Some(asset) => legacy_noise_value(&asset.document, state, ctx, id),
            };
            state.references.pop();
            result
        }
        Value::Array(values) => {
            let mut out = Vec::with_capacity(values.len());
            for item in values {
                out.push(expand_noise_child(item, state, ctx, key)?);
            }
            Ok(Value::Array(out))
        }
        Value::Object(_) => legacy_noise_value(value, state, ctx, key),
        other => Ok(other.clone()),
    }
}

fn legacy_randomizer(
    value: &Value,
    state: &mut NoiseBuildState,
    ctx: &RuntimeContext<'_>,
    key: &str,
) -> BuildResult<Value> {
    let Some(map) = value.as_object() else {
        return Ok(value.clone());
    };
    let mut out = map.clone();
    if let Some(generators) = map.get("Generators").and_then(Value::as_array) {
        let mut transformed = Vec::with_capacity(generators.len());
        for generator in generators {
            let Some(generator_map) = generator.as_object() else {
                transformed.push(generator.clone());
                continue;
            };
            let Some(noise) = generator_map.get("Noise") else {
                transformed.push(generator.clone());
                continue;
            };
            let expanded = expand_noise_child(noise, state, ctx, key)?;
            let Value::Object(noise_map) = expanded else {
                return Err(bad(
                    "NoiseAsset",
                    key,
                    "Noise",
                    "Randomizer generator Noise must be a noise asset or object",
                ));
            };
            let mut flat = noise_map;
            if let Some(amplitude) = generator_map.get("Amplitude") {
                flat.insert("Amplitude".to_string(), amplitude.clone());
            }
            transformed.push(Value::Object(flat));
        }
        out.insert("Generators".to_string(), Value::Array(transformed));
    }
    Ok(Value::Object(out))
}

/// Converts a new-format noise document into the legacy inline JSON accepted
/// by the ported procedural leaf loaders (leaf `Type` -> `NoiseType`,
/// expanded asset references and flattened randomizer generators).
fn legacy_noise_value(
    value: &Value,
    state: &mut NoiseBuildState,
    ctx: &RuntimeContext<'_>,
    key: &str,
) -> BuildResult<Value> {
    let Some(map) = value.as_object() else {
        return Ok(value.clone());
    };
    let leaf_type = map
        .get("Type")
        .and_then(Value::as_str)
        .filter(|kind| LEAF_TYPES.contains(kind))
        .map(ToOwned::to_owned);
    let mut out = Map::new();
    for (field, child) in map {
        match field.as_str() {
            "Type" if leaf_type.is_some() => {
                out.insert(
                    "NoiseType".to_string(),
                    Value::String(leaf_type.clone().unwrap_or_default()),
                );
            }
            "Noise" | "Alpha" | "NoiseLookup" => {
                out.insert(field.clone(), expand_noise_child(child, state, ctx, key)?);
            }
            "Randomizer" => {
                out.insert(field.clone(), legacy_randomizer(child, state, ctx, key)?);
            }
            _ => {
                out.insert(field.clone(), child.clone());
            }
        }
    }
    Ok(Value::Object(out))
}

fn build_noise_coordinate_randomizer(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    seed: &SeedString,
    state: &mut NoiseBuildState,
    key: &str,
) -> BuildResult<Rc<dyn ICoordinateRandomizer>> {
    let value = value.as_object().ok_or_else(|| {
        bad(
            "NoiseAsset",
            key,
            "Randomizer",
            "Randomizer must be an object",
        )
    })?;
    let doc = Doc::from_map(value, "NoiseAsset", key);
    let generators = doc.array("Generators")?.cloned().unwrap_or_default();
    let build_generators = |ctx: &RuntimeContext<'_>,
                            state: &mut NoiseBuildState,
                            suffix: &str|
     -> BuildResult<Vec<AmplitudeNoiseProperty>> {
        let mut out = Vec::with_capacity(generators.len());
        for (index, generator) in generators.iter().enumerate() {
            let generator_doc = Doc::new(generator, "NoiseAsset", key)?;
            let Some(noise_value) = generator_doc.raw("Noise") else {
                return Err(generator_doc.bad("Noise", "Noise asset has no Noise value"));
            };
            let generator_seed = seed.alternate_original(&suffix.replace("%s", &index.to_string()));
            let property = build_noise_reference_value(
                noise_value,
                &generator_seed,
                state,
                ctx,
                key,
                "Noise",
            )?;
            let amplitude = generator_doc.opt_f64("Amplitude")?.ok_or_else(|| {
                generator_doc.bad("Amplitude", "Noise asset has no Amplitude value")
            })?;
            out.push(AmplitudeNoiseProperty::new(property, amplitude));
        }
        Ok(out)
    };

    // The closure above borrows generators immutably; rebuild it per axis to
    // satisfy the mutable state borrow.
    let mut axes = Vec::with_capacity(3);
    for suffix in [".X-Noise#%s", ".Y-Noise#%s", ".Z-Noise#%s"] {
        let mut out = Vec::with_capacity(generators.len());
        for (index, generator) in generators.iter().enumerate() {
            let generator_doc = Doc::new(generator, "NoiseAsset", key)?;
            let Some(noise_value) = generator_doc.raw("Noise") else {
                return Err(generator_doc.bad("Noise", "Noise asset has no Noise value"));
            };
            let generator_seed = seed.alternate_original(&suffix.replace("%s", &index.to_string()));
            let property = build_noise_reference_value(
                noise_value,
                &generator_seed,
                state,
                ctx,
                key,
                "Noise",
            )?;
            let amplitude = generator_doc.opt_f64("Amplitude")?.ok_or_else(|| {
                generator_doc.bad("Amplitude", "Noise asset has no Amplitude value")
            })?;
            out.push(AmplitudeNoiseProperty::new(property, amplitude));
        }
        axes.push(out);
    }
    let _ = build_generators;
    let mut x = axes.remove(0);
    let mut y = axes.remove(0);
    let z = axes.remove(0);
    let _ = (&mut x, &mut y);
    let mut result: Rc<dyn ICoordinateRandomizer> = Rc::new(CoordinateRandomizer::new(x, y, z));
    if let Some(rotate_value) = doc.raw("Rotate") {
        let rotate_doc = Doc::new(rotate_value, "NoiseAsset", key)?;
        let rotation = build_rotation_from_doc(&rotate_doc, "Rotate")?;
        if !rotation.is_none() {
            result = Rc::new(RotatedCoordinateRandomizer::new(
                result,
                rotation.matrix_rotator(),
            ));
        }
    }
    Ok(result)
}

/// Java `CoordinateRandomizerValue.build` (the prefab/world/climate value).
pub(crate) fn build_prefab_coordinate_randomizer(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    seed: &SeedString,
    asset_type: &'static str,
    asset_key: &str,
) -> BuildResult<Rc<dyn ICoordinateRandomizer>> {
    let doc = Doc::new(value, asset_type, asset_key)?;
    let Some(generators_value) = doc.raw("Generators") else {
        return Err(doc.bad(
            "Generators",
            format!("{asset_type} has no Generators value"),
        ));
    };
    let Some(generators) = generators_value.as_array() else {
        return Err(doc.bad("Generators", "expected an array"));
    };
    let mut parsed = Vec::with_capacity(generators.len());
    let mut indices = Vec::with_capacity(generators.len());
    for (index, generator) in generators.iter().enumerate() {
        let gen_doc = Doc::new(generator, asset_type, asset_key)?;
        let seed_index = gen_doc.opt_i32("SeedIndex")?.unwrap_or(-1);
        indices.push((index, seed_index));
        let Some(noise) = gen_doc.raw("Noise") else {
            return Err(gen_doc.bad("Noise", format!("{asset_type} has no Noise value")));
        };
        let amplitude = gen_doc.opt_f64("Amplitude")?.ok_or_else(|| {
            gen_doc.bad("Amplitude", format!("{asset_type} has no Amplitude value"))
        })?;
        parsed.push((seed_index, noise.clone(), amplitude));
    }
    crate::assets::runtime::common::validate_seed_indices(
        &indices,
        asset_type,
        asset_key,
        "Randomizer",
    )?;

    let mut axes = Vec::with_capacity(3);
    for suffix in [".X-Noise#%s", ".Y-Noise#%s", ".Z-Noise#%s"] {
        let mut out = Vec::with_capacity(parsed.len());
        for (seed_index, noise, amplitude) in &parsed {
            let noise_seed =
                seed.alternate_original(&suffix.replace("%s", &seed_index.to_string()));
            let property = build_noise_value(
                ctx,
                noise,
                &noise_seed,
                asset_type,
                asset_key,
                "Noise",
                NoiseMissingStyle::Standard,
            )?;
            out.push(AmplitudeNoiseProperty::new(property, *amplitude));
        }
        axes.push(out);
    }
    let x = axes.remove(0);
    let y = axes.remove(0);
    let z = axes.remove(0);
    let mut result: Rc<dyn ICoordinateRandomizer> = Rc::new(CoordinateRandomizer::new(x, y, z));
    if let Some(rotate_value) = doc.raw("Rotate") {
        let rotate_doc = Doc::new(rotate_value, asset_type, asset_key)?;
        let rotation = build_rotation_from_doc(&rotate_doc, "Rotate")?;
        if !rotation.is_none() {
            result = Rc::new(RotatedCoordinateRandomizer::new(
                result,
                rotation.matrix_rotator(),
            ));
        }
    }
    Ok(result)
}
