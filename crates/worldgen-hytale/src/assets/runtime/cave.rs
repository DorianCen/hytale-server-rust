//! Cave configuration, cave type and cave node builders.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use hytale_math::fast_random::FastRandom;
use hytale_math::trig_math_util::DEG_TO_RAD;
use procedural::json::seed_string::SeedString;
use procedural::noise::condition::{
    ConstantBlockFluidCondition, ConstantIntCondition, DefaultCoordinateCondition,
    DefaultCoordinateRndCondition, HeightCondition, HeightThresholdCoordinateCondition,
    ICoordinateCondition, ICoordinateRndCondition, IIntCondition,
};
use procedural::noise::general_noise::InterpolationMode;
use procedural::noise::supplier::{
    ConstantDoubleCoordinateHashSupplier, DoubleRange, DoubleRangeCoordinateHashSupplier,
    IDoubleCoordinateHashSupplier, IDoubleRange, IFloatRange,
};
use serde_json::Value;

use crate::assets::runtime::block_mask::{blocks_condition, replacement_condition};
use crate::assets::runtime::common::{
    bad, build_block_fluid, json_string, parse_f64_array, resolve_environment,
    validate_optional_seed_indices, validate_seed_indices, BuildResult, Doc, RangeValue,
};
use crate::assets::runtime::context::RuntimeContext;
use crate::assets::runtime::noise::{build_noise_value, NoiseMissingStyle};
use crate::assets::runtime::values::{
    build_height_threshold_value, build_noise_condition_value, build_point_generator_value,
    default_noise_condition, parse_prefab_rotation_extended,
};
use crate::cave::cave_biome_mask_flags::{
    defaults::DEFAULT_RESULT, CONTINUE, DEFAULT_ALLOW, DEFAULT_DENY, GENERATE, POPULATE,
};
use crate::cave::cave_generator::{CaveGenerator, CaveGeneratorImpl};
use crate::cave::cave_node_type::{
    CaveNodeChildEntry, CaveNodeCoverEntry, CaveNodeCoverEntryEntry, CaveNodeCoverType,
    CaveNodeType, OrientationModifier,
};
use crate::cave::cave_prefab_placement::CavePrefabPlacement;
use crate::cave::cave_type::{CaveType, FluidLevel};
use crate::cave::cave_yaw_mode::CaveYawMode;
use crate::cave::prefab::cave_prefab_container::{
    CavePrefabConfig, CavePrefabContainer, CavePrefabEntry,
};
use crate::cave::prefab::cave_prefab_supplier::{CavePrefabKey, CavePrefabSupplier};
use crate::cave::shape::cave_node_shape_enum::CaveNodeShapeGenerator;
use crate::cave::shape::cylinder_cave_node_shape::CylinderCaveNodeShapeGenerator;
use crate::cave::shape::distorted::distorted_shapes::DistortedShapes;
use crate::cave::shape::distorted_cave_node_shape::DistortedCaveNodeShapeGenerator;
use crate::cave::shape::ellipsoid_cave_node_shape::EllipsoidCaveNodeShapeGenerator;
use crate::cave::shape::empty_line_cave_node_shape::EmptyLineCaveNodeShapeGenerator;
use crate::cave::shape::pipe_cave_node_shape::PipeCaveNodeShapeGenerator;
use crate::cave::shape::prefab_cave_node_shape::PrefabCaveNodeShapeGenerator;
use crate::cave::shape::shape_distortion::ShapeDistortion;
use crate::loader::util::Vector3d;
use crate::prefab::prefab_rotation::PrefabRotation;
use crate::util::block_fluid_entry::BlockFluidEntry;
use crate::util::condition::flag::{
    CompositeInt2Flags, FlagCondition, FlagOperator, Int2FlagsCondition,
};
use crate::util::condition::{
    FilteredBlockFluidCondition, HashSetIntCondition, RandomCoordinateCondition,
};
use crate::weighted_map::WeightedMap;

/// Adapter exposing an `IFloatRange` through the Rust `IDoubleRange` seam
/// of `CaveType.depth` (preserving the Java float random draw).
struct FloatRangeAsDouble {
    inner: Rc<dyn IFloatRange>,
}

impl IDoubleRange for FloatRangeAsDouble {
    fn get_value(&self, v: f64) -> f64 {
        self.inner.get_value(v as f32) as f64
    }

    fn get_value_random(&self, random: &mut FastRandom) -> f64 {
        self.inner.get_value_random(random) as f64
    }

    fn get_value_2d(
        &self,
        seed: i32,
        x: f64,
        y: f64,
        supplier: &dyn procedural::noise::supplier::IDoubleCoordinateSupplier2d,
    ) -> f64 {
        self.inner.get_value_2d(seed, x, y, supplier) as f64
    }

    fn get_value_3d(
        &self,
        seed: i32,
        x: f64,
        y: f64,
        z: f64,
        supplier: &dyn procedural::noise::supplier::IDoubleCoordinateSupplier3d,
    ) -> f64 {
        self.inner.get_value_3d(seed, x, y, z, supplier) as f64
    }
}

pub(crate) fn build_cave_generator(
    ctx: &RuntimeContext<'_>,
    cave_config_key: &str,
    zone_seed: &SeedString,
    zone_key: &str,
) -> BuildResult<Rc<dyn CaveGenerator>> {
    let seed = zone_seed.append(".CaveGenerator");
    let occurrences = ctx.memberships.caves.cave_types(cave_config_key)?;
    let mut cave_types = Vec::new();
    for occurrence in occurrences {
        let cave_type_asset = ctx
            .assets
            .cave_types
            .get(&occurrence.cave_type_key)
            .ok_or_else(|| {
                bad(
                    "CaveConfig",
                    cave_config_key,
                    "CaveConfig",
                    format!(
                        "Cave type asset does not exist: {}",
                        occurrence.cave_type_key
                    ),
                )
            })?;
        if !occurrence.pinned {
            if let Some(anonymous) = find_anonymous_node(ctx, cave_type_asset.entry.as_deref()) {
                let _ = anonymous;
                continue;
            }
        }
        cave_types.push(build_cave_type(
            ctx,
            &occurrence.cave_type_key,
            &cave_type_asset.document,
            &seed,
            zone_key,
        )?);
    }
    let generator = CaveGeneratorImpl::new(cave_types);
    Ok(Rc::new(generator))
}

fn find_anonymous_node(ctx: &RuntimeContext<'_>, entry: Option<&str>) -> Option<String> {
    find_anonymous_node_assets(ctx.assets, entry)
}

pub(crate) fn find_anonymous_node_assets(
    assets: &crate::assets::world_gen_assets::WorldGenAssets,
    entry: Option<&str>,
) -> Option<String> {
    let entry = entry?;
    let mut visited = HashSet::new();
    visit_anonymous_key(assets, entry, &mut visited)
}

fn visit_anonymous_key(
    assets: &crate::assets::world_gen_assets::WorldGenAssets,
    key: &str,
    visited: &mut HashSet<String>,
) -> Option<String> {
    if !visited.insert(key.to_string()) {
        return None;
    }
    let asset = assets.cave_nodes.get(key)?;
    let name = asset.seed_name.as_deref().unwrap_or("");
    if name.is_empty() {
        return Some(key.to_string());
    }
    visit_anonymous_children(assets, &asset.document, visited)
}

fn visit_anonymous_children(
    assets: &crate::assets::world_gen_assets::WorldGenAssets,
    document: &Value,
    visited: &mut HashSet<String>,
) -> Option<String> {
    let children = document.get("Children").and_then(Value::as_array)?;
    for child in children {
        let Some(nodes) = child.get("Node").and_then(Value::as_array) else {
            continue;
        };
        for node in nodes {
            match node {
                Value::String(key) => {
                    if let Some(found) = visit_anonymous_key(assets, key, visited) {
                        return Some(found);
                    }
                }
                Value::Object(_) => {
                    if let Some(found) = visit_anonymous_inline(assets, node, visited) {
                        return Some(found);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn visit_anonymous_inline(
    assets: &crate::assets::world_gen_assets::WorldGenAssets,
    document: &Value,
    visited: &mut HashSet<String>,
) -> Option<String> {
    let name = document
        .get("SeedName")
        .and_then(Value::as_str)
        .unwrap_or("");
    if name.is_empty() {
        return Some("<inline>".to_string());
    }
    visit_anonymous_children(assets, document, visited)
}

pub(crate) fn find_anonymous_node_in_config(
    assets: &crate::assets::world_gen_assets::WorldGenAssets,
    memberships: &crate::assets::runtime::membership::Memberships,
    cave_config_key: &str,
) -> Option<String> {
    let occurrences = memberships.caves.cave_types(cave_config_key).ok()?;
    for occurrence in occurrences {
        let Some(asset) = assets.cave_types.get(&occurrence.cave_type_key) else {
            continue;
        };
        if let Some(anonymous) = find_anonymous_node_assets(assets, asset.entry.as_deref()) {
            return Some(anonymous);
        }
    }
    None
}

fn build_cave_type(
    ctx: &RuntimeContext<'_>,
    cave_type_key: &str,
    value: &Value,
    generator_seed: &SeedString,
    zone_key: &str,
) -> BuildResult<Rc<CaveType>> {
    let doc = Doc::new(value, "CaveTypeAsset", cave_type_key)?;
    let name = doc.string_or("Name", "")?;
    if name.is_empty() {
        return Err(doc.bad("Name", "Cave type has no Name value"));
    }
    let seed_name = doc.string_or("SeedName", "")?;
    if seed_name.is_empty() {
        return Err(doc.bad("SeedName", "Cave type has no SeedName value"));
    }
    let entry = doc.string_or("Entry", "")?;
    if entry.is_empty() {
        return Err(doc.bad("Entry", "Cave type has no Entry value"));
    }
    let seed = generator_seed
        .append(&format!("-{}", json_string(&seed_name)))
        .append(".CaveType");
    let entry_points_value = doc
        .raw("EntryPoints")
        .ok_or_else(|| doc.bad("EntryPoints", "Cave type has no EntryPoints value"))?;
    let points = build_point_generator_value(
        ctx,
        entry_points_value,
        &seed,
        "CaveTypeAsset",
        cave_type_key,
    )?;

    let mut session = CaveBuildSession {
        ctx,
        zone_key,
        cave_type_key,
        cave_type_seed: seed.clone(),
        nodes: HashMap::new(),
        inline_counter: 0,
    };
    let entry_node = session.build(&entry, "CaveType#")?;

    let yaw = match doc.raw("Yaw") {
        Some(raw) => {
            let range = RangeValue::parse(raw, true).map_err(|error| doc.bad("Yaw", error))?;
            range
                .build_float(-180.0, 180.0, |value| value * DEG_TO_RAD as f64)
                .map_err(|error| doc.bad("Yaw", error))?
        }
        None => RangeValue {
            values: Vec::new(),
            thresholds: Vec::new(),
            threshold_range: false,
        }
        .build_float(-180.0, 180.0, |value| value * DEG_TO_RAD as f64)
        .expect("default yaw range"),
    };
    let pitch = match doc.raw("Pitch") {
        Some(raw) => {
            let range = RangeValue::parse(raw, true).map_err(|error| doc.bad("Pitch", error))?;
            range
                .build_float(-15.0, -15.0, |value| value * DEG_TO_RAD as f64)
                .map_err(|error| doc.bad("Pitch", error))?
        }
        None => RangeValue::single(-15.0)
            .build_float(-15.0, -15.0, |value| value * DEG_TO_RAD as f64)
            .expect("constant float range"),
    };
    let depth = match doc.raw("Depth") {
        Some(raw) => {
            let range = RangeValue::parse(raw, true).map_err(|error| doc.bad("Depth", error))?;
            range
                .build_float(80.0, 80.0, |value| value)
                .map_err(|error| doc.bad("Depth", error))?
        }
        None => RangeValue::single(80.0)
            .build_float(80.0, 80.0, |value| value)
            .expect("constant float range"),
    };
    let depth: Rc<dyn IDoubleRange> = Rc::new(FloatRangeAsDouble { inner: depth });

    let height_radius_value = doc.raw("HeightRadiusFactor").ok_or_else(|| {
        doc.bad(
            "HeightRadiusFactor",
            "Cave type has no HeightRadiusFactor value",
        )
    })?;
    let height_factors = build_height_threshold_value(
        ctx,
        height_radius_value,
        &seed,
        "CaveTypeAsset",
        cave_type_key,
    )?;
    let biome_mask: Rc<dyn Int2FlagsCondition> = match doc.raw("BiomeMask") {
        Some(raw) => build_cave_biome_mask(ctx, raw, &seed, zone_key, cave_type_key)?,
        None => Rc::new(DEFAULT_ALLOW),
    };
    let block_mask = match doc.raw("BlockMask") {
        Some(raw) => replacement_condition(ctx, raw, &seed, "CaveTypeAsset", cave_type_key)?,
        None => crate::util::condition::BlockMaskCondition::new(),
    };
    let map_condition = match doc.raw("NoiseMask") {
        Some(raw) => build_noise_condition_value(ctx, raw, &seed, "CaveTypeAsset", cave_type_key)?,
        None => default_noise_condition(),
    };
    let height_condition: Rc<dyn ICoordinateCondition> = match doc.raw("HeightThreshold") {
        Some(raw) => Rc::new(HeightThresholdCoordinateCondition::new(
            build_height_threshold_value(ctx, raw, &seed, "CaveTypeAsset", cave_type_key)?,
        )),
        None => Rc::new(DefaultCoordinateCondition::True),
    };
    let fixed_entry_height: Option<Rc<dyn IDoubleRange>> = match doc.raw("FixedEntryHeight") {
        Some(raw) => {
            let range =
                RangeValue::parse(raw, true).map_err(|error| doc.bad("FixedEntryHeight", error))?;
            Some(range.build_with_defaults(0.0, 0.0))
        }
        None => None,
    };
    let fixed_entry_height_noise = match doc.raw("FixedEntryHeightNoise") {
        Some(raw) => build_noise_value(
            ctx,
            raw,
            &seed,
            "CaveTypeAsset",
            cave_type_key,
            "Noise",
            NoiseMissingStyle::Standard,
        )?,
        None => crate::util::constant_noise_property::default_zero(),
    };
    let fluid_level = match doc.raw("FluidLevel") {
        Some(raw) => build_fluid_level(ctx, raw, cave_type_key)?,
        None => FluidLevel::EMPTY,
    };
    let environment_key = doc.opt_string("Environment")?;
    let environment = resolve_environment(
        &ctx.registries,
        environment_key.as_deref(),
        "CaveTypeAsset",
        cave_type_key,
        "Environment",
    )?;
    let surface_limited = doc.bool_or("SurfaceLimited", true)?;
    let submerge = doc.bool_or("Submerge", false)?;
    let maximum_size = match doc.opt_i64("MaximumSize")? {
        Some(value) => value as f64,
        None => hytale_math::math_util::fast_floor_f64(points.get_interval()) as f64,
    };

    Ok(Rc::new(CaveType::new(
        name,
        entry_node,
        yaw,
        pitch,
        depth,
        height_factors,
        points,
        biome_mask,
        block_mask,
        map_condition,
        height_condition,
        fixed_entry_height,
        Some(fixed_entry_height_noise),
        fluid_level,
        environment,
        surface_limited,
        submerge,
        maximum_size,
    )))
}

fn build_fluid_level(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    cave_type_key: &str,
) -> BuildResult<FluidLevel> {
    let doc = Doc::new(value, "CaveTypeAsset", cave_type_key)?;
    let block = doc.opt_string("Block")?;
    let fluid = doc.opt_string("Fluid")?;
    if block.is_none() && fluid.is_none() {
        return Err(doc.bad("FluidLevel", "FluidLevel has no Block or Fluid value"));
    }
    let entry = build_block_fluid(
        &ctx.registries,
        block.as_deref(),
        fluid.as_deref(),
        false,
        "CaveTypeAsset",
        cave_type_key,
    )?;
    let height = doc.opt_i32("Height")?.unwrap_or(0);
    Ok(FluidLevel::new(entry, height))
}

fn build_cave_biome_mask(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    seed: &SeedString,
    zone_key: &str,
    cave_type_key: &str,
) -> BuildResult<Rc<dyn Int2FlagsCondition>> {
    let doc = Doc::new(value, "CaveTypeAsset", cave_type_key)?;
    let _ = seed;
    let generate =
        build_biome_mask_condition(ctx, &doc, "Generate", doc.raw("Generate"), zone_key)?;
    if matches!(generate, BuiltBiomeMask::Constant(false)) {
        return Ok(Rc::new(DEFAULT_DENY));
    }
    let populate =
        build_biome_mask_condition(ctx, &doc, "Populate", doc.raw("Populate"), zone_key)?;
    if matches!(generate, BuiltBiomeMask::Constant(true))
        && matches!(populate, BuiltBiomeMask::Constant(true))
    {
        return Ok(Rc::new(DEFAULT_ALLOW));
    }
    let mut default_result = DEFAULT_RESULT;
    if doc.bool_or("Terminate", false)? {
        default_result ^= CONTINUE;
    }
    let generate_condition = generate.into_condition();
    let populate_condition = populate.into_condition();
    Ok(Rc::new(CompositeInt2Flags::new(
        default_result,
        vec![
            FlagCondition::new(generate_condition, FlagOperator::Or, GENERATE),
            FlagCondition::new(populate_condition, FlagOperator::Or, POPULATE),
        ],
    )))
}

enum BuiltBiomeMask {
    Constant(bool),
    Set(Rc<dyn IIntCondition>),
}

impl BuiltBiomeMask {
    fn into_condition(self) -> Rc<dyn IIntCondition> {
        match self {
            Self::Constant(true) => Rc::new(ConstantIntCondition::DEFAULT_TRUE),
            Self::Constant(false) => Rc::new(ConstantIntCondition::DEFAULT_FALSE),
            Self::Set(condition) => condition,
        }
    }
}

fn build_biome_mask_condition(
    ctx: &RuntimeContext<'_>,
    doc: &Doc<'_>,
    field: &str,
    value: Option<&Value>,
    zone_key: &str,
) -> BuildResult<BuiltBiomeMask> {
    let Some(value) = value else {
        return Ok(BuiltBiomeMask::Constant(true));
    };
    let Some(array) = value.as_array() else {
        return Err(doc.bad(field, "expected an array"));
    };
    if array.is_empty() {
        return Ok(BuiltBiomeMask::Constant(true));
    }
    let mut ids = HashSet::new();
    for item in array {
        let rule = item
            .as_str()
            .ok_or_else(|| doc.bad(field, "expected an array of strings"))?;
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
        Ok(BuiltBiomeMask::Constant(true))
    } else {
        Ok(BuiltBiomeMask::Set(Rc::new(HashSetIntCondition::new(ids))))
    }
}

struct CaveBuildSession<'a, 'b> {
    ctx: &'a RuntimeContext<'b>,
    zone_key: &'a str,
    cave_type_key: &'a str,
    cave_type_seed: SeedString,
    nodes: HashMap<String, Rc<CaveNodeType>>,
    inline_counter: usize,
}

impl<'a, 'b> CaveBuildSession<'a, 'b> {
    fn build_child(&mut self, key: &str) -> BuildResult<Rc<CaveNodeType>> {
        self.build(key, "ChildCaveType#")
    }

    fn build(&mut self, key: &str, prefix: &str) -> BuildResult<Rc<CaveNodeType>> {
        if let Some(existing) = self.nodes.get(key) {
            return Ok(Rc::clone(existing));
        }
        let asset = self.ctx.assets.cave_nodes.get(key).ok_or_else(|| {
            bad(
                "CaveTypeAsset",
                self.cave_type_key,
                "Children.Node",
                format!("Cave node asset does not exist: {key}"),
            )
        })?;
        let name = match asset.seed_name.as_deref() {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => self.ctx.get_unique_name(prefix),
        };
        let node_seed = self.cave_type_seed.append(&format!(".CaveNodeType-{name}"));
        let node_type = build_cave_node(self, key, &asset.document, name, &node_seed)?;
        Ok(node_type)
    }

    fn build_inline_child(&mut self, value: &Value) -> BuildResult<Rc<CaveNodeType>> {
        let doc = Doc::new(value, "CaveNodeAsset", "<inline>")?;
        let name = match doc.opt_string("SeedName")? {
            Some(name) if !name.is_empty() => name,
            _ => self.ctx.get_unique_name("ChildCaveType#"),
        };
        let node_seed = self.cave_type_seed.append(&format!(".CaveNodeType-{name}"));
        self.inline_counter += 1;
        let synthetic_key = format!("<inline#{}>", self.inline_counter);
        build_cave_node(self, &synthetic_key, value, name, &node_seed)
    }
}

fn build_cave_node(
    session: &mut CaveBuildSession<'_, '_>,
    node_key: &str,
    value: &Value,
    name: String,
    node_seed: &SeedString,
) -> BuildResult<Rc<CaveNodeType>> {
    let doc = Doc::new(value, "CaveNodeAsset", node_key)?;
    let prefab_container = match doc.raw("Prefabs") {
        Some(raw) => Some(Rc::new(build_cave_prefab_container(
            session,
            raw,
            &node_seed.append(".CavePrefabContainer"),
            node_key,
        )?)),
        None => None,
    };
    let fillings = build_cave_fillings(session.ctx, &doc, node_key)?;
    let node_type_str = doc.string_or("Type", "")?;
    let shape_generator = build_cave_shape(session, &doc, node_key, node_seed, &node_type_str)?;
    let height_condition: Rc<dyn ICoordinateCondition> = match doc.raw("HeightThreshold") {
        Some(raw) => Rc::new(HeightThresholdCoordinateCondition::new(
            build_height_threshold_value(session.ctx, raw, node_seed, "CaveNodeAsset", node_key)?,
        )),
        None => Rc::new(DefaultCoordinateCondition::True),
    };
    let children_count_bounds = match doc.raw("ChildCountBounds") {
        Some(raw) => {
            let range =
                RangeValue::parse(raw, true).map_err(|error| doc.bad("ChildCountBounds", error))?;
            Some(range.build_with_defaults(0.0, 0.0))
        }
        None => None,
    };
    let covers = build_cave_covers(session, &doc, node_seed, node_key)?;
    let priority = doc.opt_i32("Priority")?.unwrap_or(0);
    let environment_key = doc.opt_string("Environment")?;
    let environment = resolve_environment(
        &session.ctx.registries,
        environment_key.as_deref(),
        "CaveNodeAsset",
        node_key,
        "Environment",
    )?;

    let node_type = Rc::new(CaveNodeType::new(
        name,
        prefab_container,
        fillings,
        shape_generator,
        height_condition,
        children_count_bounds,
        covers,
        priority,
        environment,
    ));
    session
        .nodes
        .insert(node_key.to_string(), Rc::clone(&node_type));
    let children = build_cave_children(session, &doc, node_seed, node_key)?;
    node_type.set_children(children);
    Ok(node_type)
}

fn build_cave_fillings(
    ctx: &RuntimeContext<'_>,
    doc: &Doc<'_>,
    node_key: &str,
) -> BuildResult<Rc<dyn crate::weighted_map::IWeightedMap<BlockFluidEntry>>> {
    let mut builder = WeightedMap::<BlockFluidEntry>::builder();
    match doc.raw("Filling") {
        None => {
            builder.put(BlockFluidEntry::EMPTY, 1.0);
        }
        Some(raw) => {
            let (blocks, weights) = parse_filling(raw, node_key)?;
            for (index, block) in blocks.iter().enumerate() {
                let entry = build_cave_block_value(ctx, block, node_key)?;
                builder.put(entry, weights[index]);
            }
        }
    }
    Ok(Rc::new(builder.build()))
}

fn parse_filling(value: &Value, node_key: &str) -> BuildResult<(Vec<CaveBlockSpec>, Vec<f64>)> {
    match value {
        Value::String(block) => Ok((
            vec![CaveBlockSpec {
                block: Some(block.clone()),
                fluid: None,
            }],
            vec![1.0],
        )),
        Value::Array(items) => {
            let mut blocks = Vec::with_capacity(items.len());
            for item in items {
                blocks.push(parse_cave_block_spec(item, node_key)?);
            }
            let weights = vec![1.0; blocks.len()];
            Ok((blocks, weights))
        }
        Value::Object(_) => {
            let doc = Doc::new(value, "CaveNodeAsset", node_key)?;
            let Some(types) = doc.raw("Types") else {
                return Err(doc.bad("Filling", "Weighted Filling has no Types array"));
            };
            let Some(weights_value) = doc.raw("Weight") else {
                return Err(doc.bad("Filling", "Weighted Filling has no Weight array"));
            };
            let Some(types_array) = types.as_array() else {
                return Err(doc.bad("Filling", "expected an array"));
            };
            let mut blocks = Vec::with_capacity(types_array.len());
            for item in types_array {
                blocks.push(parse_cave_block_spec(item, node_key)?);
            }
            let weights = parse_f64_array(weights_value, "CaveNodeAsset", node_key, "Weight")?;
            if blocks.len() != weights.len() {
                return Err(doc.bad(
                    "Filling",
                    "Filling Types and Weight must have equal lengths",
                ));
            }
            Ok((blocks, weights))
        }
        _ => Err(bad(
            "CaveNodeAsset",
            node_key,
            "Filling",
            "Filling must be a string, array, or weighted object",
        )),
    }
}

struct CaveBlockSpec {
    block: Option<String>,
    fluid: Option<String>,
}

fn parse_cave_block_spec(value: &Value, node_key: &str) -> BuildResult<CaveBlockSpec> {
    match value {
        Value::String(block) => Ok(CaveBlockSpec {
            block: Some(block.clone()),
            fluid: None,
        }),
        Value::Object(_) => {
            let doc = Doc::new(value, "CaveNodeAsset", node_key)?;
            Ok(CaveBlockSpec {
                block: doc.opt_string("Block")?,
                fluid: doc.opt_string("Fluid")?,
            })
        }
        _ => Err(bad(
            "CaveNodeAsset",
            node_key,
            "Filling",
            "Cave filling block must be a string or object",
        )),
    }
}

fn build_cave_block_value(
    ctx: &RuntimeContext<'_>,
    spec: &CaveBlockSpec,
    node_key: &str,
) -> BuildResult<BlockFluidEntry> {
    build_block_fluid(
        &ctx.registries,
        spec.block.as_deref(),
        spec.fluid.as_deref(),
        false,
        "CaveNodeAsset",
        node_key,
    )
}

fn build_cave_prefab_container(
    session: &mut CaveBuildSession<'_, '_>,
    value: &Value,
    parent_seed: &SeedString,
    node_key: &str,
) -> BuildResult<CavePrefabContainer> {
    let doc = Doc::new(value, "CaveNodeAsset", node_key)?;
    let entries = doc.array("Entries")?.cloned().unwrap_or_default();
    let mut indices = Vec::with_capacity(entries.len());
    for (index, item) in entries.iter().enumerate() {
        let item_doc = Doc::new(item, "CaveNodeAsset", node_key)?;
        let seed_index = item_doc.opt_i32("SeedIndex")?.unwrap_or(-1);
        indices.push((index, seed_index));
    }
    validate_seed_indices(&indices, "CaveNodeAsset", node_key, "Cave prefab")?;
    let seed = parent_seed.clone();
    let mut built = Vec::with_capacity(entries.len());
    for (index, item) in entries.iter().enumerate() {
        let entry_seed = seed.append(&format!("-{}", indices[index].1));
        built.push(build_cave_prefab_entry(
            session,
            item,
            &entry_seed,
            node_key,
        )?);
    }
    Ok(CavePrefabContainer::new(built))
}

fn build_cave_prefab_entry(
    session: &mut CaveBuildSession<'_, '_>,
    value: &Value,
    parent_seed: &SeedString,
    node_key: &str,
) -> BuildResult<CavePrefabEntry> {
    let ctx = session.ctx;
    let doc = Doc::new(value, "CaveNodeAsset", node_key)?;
    let seed = parent_seed.append(".CavePrefabEntry");
    let prefab_values = doc.array("Prefab")?.cloned().unwrap_or_default();
    let prefabs: Vec<String> = prefab_values
        .iter()
        .map(|item| {
            item.as_str()
                .map(ToOwned::to_owned)
                .ok_or_else(|| doc.bad("Prefabs.Prefab", "expected an array of strings"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let weights = match doc.raw("Weight") {
        Some(raw) => Some(parse_f64_array(
            raw,
            "CaveNodeAsset",
            node_key,
            "Prefabs.Weight",
        )?),
        None => None,
    };
    if let Some(weights) = &weights {
        if weights.len() != prefabs.len() {
            return Err(doc.bad(
                "Prefabs.Weight",
                "Cave prefab Prefab and Weight must have equal lengths",
            ));
        }
    }
    let mut builder = WeightedMap::<CavePrefabKey>::builder();
    for (index, prefab) in prefabs.iter().enumerate() {
        let suppliers = ctx.resolve_prefabs(prefab, "CaveNodeAsset", node_key)?;
        if suppliers.is_empty() {
            return Err(doc.bad("Prefab", format!("Prefab does not resolve: {prefab}")));
        }
        let entry_weight = match &weights {
            None => 1.0,
            Some(weights) => weights[index] / suppliers.len() as f64,
        };
        for supplier in suppliers {
            let key = CavePrefabKey::new(Rc::new(supplier) as Rc<dyn CavePrefabSupplier>);
            builder.put(key, entry_weight);
        }
    }
    if prefabs.is_empty() {
        return Err(doc.bad("Prefabs.Prefab", "Cave prefab entry has no prefabs"));
    }
    let config_value = doc.raw("Config").ok_or_else(|| {
        doc.bad(
            "Prefabs.Config",
            "Cave node asset has no Prefabs.Config value",
        )
    })?;
    let config = build_cave_prefab_config(ctx, config_value, &seed, node_key, session.zone_key)?;
    Ok(CavePrefabEntry::new(Rc::new(builder.build()), config))
}

fn build_cave_prefab_config(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    parent_seed: &SeedString,
    node_key: &str,
    zone_key: &str,
) -> BuildResult<CavePrefabConfig> {
    let doc = Doc::new(value, "CaveNodeAsset", node_key)?;
    let seed = parent_seed.append(".CavePrefabConfig");
    let rotations = match doc.raw("Rotations") {
        Some(raw) => crate::assets::runtime::values::parse_prefab_rotations(
            raw,
            "Prefabs.Rotations",
            "CaveNodeAsset",
            node_key,
            "Cave prefab Rotations must not be empty",
        )?,
        None => PrefabRotation::VALUES.to_vec(),
    };
    let placement_text = doc.string_or("Placement", "DEFAULT")?;
    let placement = match placement_text.as_str() {
        "CEILING" => CavePrefabPlacement::Ceiling,
        "FLOOR" => CavePrefabPlacement::Floor,
        "DEFAULT" => CavePrefabPlacement::Default,
        other => {
            return Err(doc.bad(
                "Placement",
                format!("Unsupported value '{other}'. Expected one of [CEILING, FLOOR, DEFAULT]."),
            ))
        }
    };
    let biome_mask: Rc<dyn IIntCondition> = match doc.raw("BiomeMask") {
        Some(raw) => {
            let array = raw
                .as_array()
                .ok_or_else(|| doc.bad("BiomeMask", "expected an array"))?;
            if array.is_empty() {
                Rc::new(ConstantIntCondition::DEFAULT_TRUE)
            } else {
                let mut ids = HashSet::new();
                for item in array {
                    let rule = item
                        .as_str()
                        .ok_or_else(|| doc.bad("BiomeMask", "expected an array of strings"))?;
                    let resolved =
                        ctx.resolve_biome_rule(zone_key, rule, doc.asset_type, &doc.key)?;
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
        }
        None => Rc::new(ConstantIntCondition::DEFAULT_TRUE),
    };
    let block_mask = match doc.raw("Mask") {
        Some(raw) => replacement_condition(ctx, raw, &seed, "CaveNodeAsset", node_key)?,
        None => crate::util::condition::BlockMaskCondition::new(),
    };
    let iterations = match doc.raw("Iterations") {
        Some(raw) => {
            let range =
                RangeValue::parse(raw, true).map_err(|error| doc.bad("Iterations", error))?;
            range.build_with_defaults(5.0, 5.0)
        }
        None => RangeValue::single(5.0).build_as_double(),
    };
    let displacement: Rc<dyn IDoubleCoordinateHashSupplier> = match doc.raw("Displacement") {
        Some(raw) => {
            let range =
                RangeValue::parse(raw, true).map_err(|error| doc.bad("Displacement", error))?;
            Rc::new(DoubleRangeCoordinateHashSupplier::new(
                range.build_with_defaults(0.0, 0.0),
            ))
        }
        None => Rc::new(ConstantDoubleCoordinateHashSupplier::ZERO),
    };
    let mask_condition = match doc.raw("NoiseMask") {
        Some(raw) => build_noise_condition_value(ctx, raw, &seed, "CaveNodeAsset", node_key)?,
        None => default_noise_condition(),
    };
    let height_condition: Rc<dyn ICoordinateRndCondition> = match doc.raw("HeightThreshold") {
        Some(raw) => Rc::new(HeightCondition::new(build_height_threshold_value(
            ctx,
            raw,
            &seed,
            "CaveNodeAsset",
            node_key,
        )?)),
        None => Rc::new(DefaultCoordinateRndCondition::True),
    };
    Ok(CavePrefabConfig::new(
        rotations,
        placement,
        biome_mask,
        block_mask,
        iterations,
        displacement,
        mask_condition,
        height_condition,
    ))
}

fn build_cave_covers(
    session: &mut CaveBuildSession<'_, '_>,
    doc: &Doc<'_>,
    node_seed: &SeedString,
    node_key: &str,
) -> BuildResult<Vec<CaveNodeCoverEntry>> {
    let _ = session;
    let Some(covers_value) = doc.raw("Covers") else {
        return Ok(Vec::new());
    };
    let Some(array) = covers_value.as_array() else {
        return Err(doc.bad("Covers", "expected an array"));
    };
    let mut indices = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        let item_doc = Doc::new(item, "CaveNodeAsset", node_key)?;
        let seed_index = item_doc.opt_i32("SeedIndex")?;
        indices.push((index, seed_index));
    }
    validate_optional_seed_indices(&indices, "CaveNodeAsset", node_key, "Cave cover")?;
    let ctx = session.ctx;
    let mut built = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        let cover_doc = Doc::new(item, "CaveNodeAsset", node_key)?;
        let indexed_seed = match indices[index].1 {
            Some(seed_index) => node_seed.append(&format!("-cover#{seed_index}")),
            None => node_seed.clone(),
        };
        let seed = indexed_seed.append(".CaveNodeCoverEntry");
        let blocks_value = cover_doc.array("Blocks")?.cloned().unwrap_or_default();
        if blocks_value.is_empty() {
            return Err(cover_doc.bad(
                format!("Covers[{index}].Blocks"),
                "Cave cover has no blocks",
            ));
        }
        let mut builder = WeightedMap::<CaveNodeCoverEntryEntry>::builder();
        for (block_index, item) in blocks_value.iter().enumerate() {
            let block_doc = Doc::new(item, "CaveNodeAsset", node_key)?;
            let block = block_doc.opt_string("Block")?;
            let fluid = block_doc.opt_string("Fluid")?;
            let entry = build_block_fluid(
                &ctx.registries,
                block.as_deref(),
                fluid.as_deref(),
                false,
                "CaveNodeAsset",
                node_key,
            )?;
            let weight = block_doc.f64_or("Weight", 1.0)?;
            let offset = block_doc.opt_i32("Offset")?.unwrap_or(0);
            let _ = block_index;
            builder.put(CaveNodeCoverEntryEntry::new(entry, offset), weight);
        }
        let height_condition: Rc<dyn ICoordinateRndCondition> =
            match cover_doc.raw("HeightThreshold") {
                Some(raw) => Rc::new(HeightCondition::new(build_height_threshold_value(
                    ctx,
                    raw,
                    &seed,
                    "CaveNodeAsset",
                    node_key,
                )?)),
                None => Rc::new(DefaultCoordinateRndCondition::True),
            };
        let map_condition = match cover_doc.raw("NoiseMask") {
            Some(raw) => build_noise_condition_value(ctx, raw, &seed, "CaveNodeAsset", node_key)?,
            None => default_noise_condition(),
        };
        let density = cover_doc.f64_or("Density", 1.0)?;
        let density_condition: Rc<dyn ICoordinateCondition> = if density == 1.0 {
            Rc::new(DefaultCoordinateCondition::True)
        } else {
            Rc::new(RandomCoordinateCondition::new(density))
        };
        let parent_condition: Rc<dyn procedural::noise::condition::IBlockFluidCondition> =
            match cover_doc.raw("Parent") {
                Some(raw) => blocks_condition(ctx, raw, "CaveNodeAsset", node_key)?,
                None => Rc::new(FilteredBlockFluidCondition::with_block_id(
                    0,
                    Rc::new(ConstantBlockFluidCondition::True),
                )),
            };
        let anchor_type_text = cover_doc.opt_string("AnchorType")?;
        let cover_type = match anchor_type_text.as_deref() {
            None | Some("FLOOR") => CaveNodeCoverType::Floor,
            Some("CEILING") => CaveNodeCoverType::Ceiling,
            Some(other) => {
                return Err(cover_doc.bad(
                    "AnchorType",
                    format!("Unsupported value '{other}'. Expected one of [FLOOR, CEILING]."),
                ))
            }
        };
        built.push(CaveNodeCoverEntry::new(
            Rc::new(builder.build()),
            height_condition,
            map_condition,
            density_condition,
            parent_condition,
            cover_type,
        ));
    }
    Ok(built)
}

fn build_cave_children(
    session: &mut CaveBuildSession<'_, '_>,
    doc: &Doc<'_>,
    node_seed: &SeedString,
    node_key: &str,
) -> BuildResult<Vec<CaveNodeChildEntry>> {
    let Some(children_value) = doc.raw("Children") else {
        return Ok(Vec::new());
    };
    let Some(array) = children_value.as_array() else {
        return Err(doc.bad("Children", "expected an array"));
    };
    let mut indices = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        let item_doc = Doc::new(item, "CaveNodeAsset", node_key)?;
        let seed_index = item_doc.opt_i32("SeedIndex")?.unwrap_or(-1);
        indices.push((index, seed_index));
    }
    validate_seed_indices(&indices, "CaveNodeAsset", node_key, "Cave child")?;
    let mut built = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        let seed = node_seed.append(&format!(".Child-{}", indices[index].1));
        built.push(build_cave_child_entry(session, item, &seed, node_key)?);
    }
    Ok(built)
}

fn build_cave_child_entry(
    session: &mut CaveBuildSession<'_, '_>,
    value: &Value,
    _parent_seed: &SeedString,
    node_key: &str,
) -> BuildResult<CaveNodeChildEntry> {
    let doc = Doc::new(value, "CaveNodeAsset", node_key)?;
    let nodes_value = doc
        .raw("Node")
        .ok_or_else(|| doc.bad("Children.Node", "Cave child has no nodes"))?;
    enum NodeSpec {
        Key(String),
        Inline(Value),
    }
    let node_specs: Vec<NodeSpec> = match nodes_value {
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::String(text) => Ok(NodeSpec::Key(text.clone())),
                Value::Object(_) => Ok(NodeSpec::Inline(item.clone())),
                _ => Err(doc.bad(
                    "Children.Node",
                    "expected an array of strings or cave node objects",
                )),
            })
            .collect::<Result<Vec<_>, _>>()?,
        Value::String(text) => vec![NodeSpec::Key(text.clone())],
        _ => {
            return Err(doc.bad(
                "Children.Node",
                "expected an array of strings or cave node objects",
            ))
        }
    };
    if node_specs.is_empty() {
        return Err(doc.bad("Children.Node", "Cave child has no nodes"));
    }
    let weights = match doc.raw("Weights") {
        Some(raw) => Some(parse_f64_array(
            raw,
            "CaveNodeAsset",
            node_key,
            "Children.Weights",
        )?),
        None => None,
    };
    if let Some(weights) = &weights {
        if weights.len() != node_specs.len() {
            return Err(doc.bad(
                "Children.Weights",
                "Cave child Node and Weights must have equal lengths",
            ));
        }
    }
    let mut node_builder = WeightedMap::<Rc<CaveNodeType>>::builder();
    for (index, spec) in node_specs.iter().enumerate() {
        let node_type = match spec {
            NodeSpec::Key(key) => session.build_child(key)?,
            NodeSpec::Inline(value) => session.build_inline_child(value)?,
        };
        let weight = weights
            .as_ref()
            .map(|weights| weights[index])
            .unwrap_or(1.0);
        node_builder.put(node_type, weight);
    }
    let anchor = parse_vector(doc.raw("Anchor"), "Anchor", "CaveNodeAsset", node_key)?;
    let offset = parse_vector(doc.raw("Offset"), "Offset", "CaveNodeAsset", node_key)?;
    let rotations = match doc.raw("Rotation") {
        Some(raw) => {
            let array = raw
                .as_array()
                .ok_or_else(|| doc.bad("Children.Rotation", "expected an array"))?;
            if array.is_empty() {
                return Err(doc.bad("Children.Rotation", "Cave child Rotation must not be empty"));
            }
            let mut rotations = Vec::with_capacity(array.len());
            for item in array {
                let name = item
                    .as_str()
                    .ok_or_else(|| doc.bad("Children.Rotation", "expected a string"))?;
                rotations.push(parse_prefab_rotation_extended(
                    name,
                    "Children.Rotation",
                    "CaveNodeAsset",
                    node_key,
                )?);
            }
            rotations
        }
        None => vec![PrefabRotation::Rotation0],
    };
    let children_limit: Option<Rc<dyn IDoubleRange>> = match doc.raw("ChildrenLimit") {
        Some(raw) => {
            let range =
                RangeValue::parse(raw, true).map_err(|error| doc.bad("ChildrenLimit", error))?;
            Some(range.build_with_defaults(0.0, 0.0))
        }
        None => None,
    };
    let repeat = match doc.raw("Repeat") {
        Some(raw) => {
            let range = RangeValue::parse(raw, true).map_err(|error| doc.bad("Repeat", error))?;
            range.build_with_defaults(0.0, 0.0)
        }
        None => Rc::new(DoubleRange::constant(1.0)),
    };
    let pitch_modifier = build_orientation_modifier(&doc, "PitchAdd", "PitchSet", node_key)?;
    let yaw_modifier = build_orientation_modifier(&doc, "YawAdd", "YawSet", node_key)?;
    let chance = doc.f64_or("Chance", 1.0)?;
    let yaw_mode_text = doc.string_or("YawMode", "NODE")?;
    let yaw_mode = match yaw_mode_text.as_str() {
        "NODE" => CaveYawMode::Node,
        "SUM" => CaveYawMode::Sum,
        "PREFAB" => CaveYawMode::Prefab,
        other => {
            return Err(doc.bad(
                "YawMode",
                format!("Unsupported value '{other}'. Expected one of [NODE, SUM, PREFAB]."),
            ))
        }
    };
    Ok(CaveNodeChildEntry::new(
        Rc::new(node_builder.build()),
        Vector3d::new(anchor[0], anchor[1], anchor[2]),
        Vector3d::new(offset[0], offset[1], offset[2]),
        rotations,
        children_limit,
        repeat,
        pitch_modifier,
        yaw_modifier,
        chance,
        yaw_mode,
    ))
}

fn parse_vector(
    value: Option<&Value>,
    field: &str,
    asset_type: &'static str,
    node_key: &str,
) -> BuildResult<[f64; 3]> {
    let Some(value) = value else {
        return Ok([0.0, 0.0, 0.0]);
    };
    let numbers = parse_f64_array(value, asset_type, node_key, field)?;
    if numbers.len() != 3 {
        return Err(bad(
            asset_type,
            node_key,
            field,
            format!("{field} must contain three numbers"),
        ));
    }
    Ok([numbers[0], numbers[1], numbers[2]])
}

fn build_orientation_modifier(
    doc: &Doc<'_>,
    add_field: &str,
    set_field: &str,
    node_key: &str,
) -> BuildResult<OrientationModifier> {
    if let Some(raw) = doc.raw(add_field) {
        let range = RangeValue::parse(raw, true)
            .map_err(|error| doc.bad(add_field, error))?
            .build_float(0.0, 0.0, |value| value * DEG_TO_RAD as f64)
            .map_err(|error| doc.bad(add_field, error))?;
        return Ok(Rc::new(move |current: f32, random: &mut FastRandom| {
            current + range.get_value_random(random)
        }));
    }
    if let Some(raw) = doc.raw(set_field) {
        let range = RangeValue::parse(raw, true)
            .map_err(|error| doc.bad(set_field, error))?
            .build_float(0.0, 0.0, |value| value * DEG_TO_RAD as f64)
            .map_err(|error| doc.bad(set_field, error))?;
        let _ = node_key;
        return Ok(Rc::new(move |_current: f32, random: &mut FastRandom| {
            range.get_value_random(random)
        }));
    }
    Ok(Rc::new(|current: f32, _random: &mut FastRandom| current))
}

fn build_cave_shape(
    session: &mut CaveBuildSession<'_, '_>,
    doc: &Doc<'_>,
    node_key: &str,
    node_seed: &SeedString,
    kind: &str,
) -> BuildResult<Rc<dyn CaveNodeShapeGenerator>> {
    let ctx = session.ctx;
    match kind {
        "PIPE" | "CYLINDER" => {
            let suffix = if kind == "PIPE" {
                ".PipeCaveNodeShapeGenerator"
            } else {
                ".CylinderCaveNodeShapeGenerator"
            };
            let seed = node_seed.append(suffix);
            let radius = match doc.raw("Radius") {
                Some(raw) => RangeValue::parse(raw, true)
                    .map_err(|error| doc.bad("Radius", error))?
                    .build_with_defaults(3.0, 3.0),
                None => RangeValue::single(3.0).build_as_double(),
            };
            let middle_radius = match doc.raw("MiddleRadius") {
                Some(raw) => Some(
                    RangeValue::parse(raw, true)
                        .map_err(|error| doc.bad("MiddleRadius", error))?
                        .build_with_defaults(0.0, 0.0),
                ),
                None => None,
            };
            let length = match doc.raw("Length") {
                Some(raw) => RangeValue::parse(raw, true)
                    .map_err(|error| doc.bad("Length", error))?
                    .build_with_defaults(5.0, 15.0),
                None => RangeValue {
                    values: Vec::new(),
                    thresholds: Vec::new(),
                    threshold_range: false,
                }
                .build_with_defaults(5.0, 15.0),
            };
            let inherit = doc.bool_or("InheritParentRadius", true)?;
            let _ = seed;
            if kind == "PIPE" {
                Ok(Rc::new(PipeCaveNodeShapeGenerator::new(
                    radius,
                    middle_radius,
                    length,
                    inherit,
                )))
            } else {
                Ok(Rc::new(CylinderCaveNodeShapeGenerator::new(
                    radius,
                    middle_radius,
                    length,
                    inherit,
                )))
            }
        }
        "PREFAB" => {
            let seed = node_seed.append(".PrefabCaveNodeShapeGenerator");
            let prefab_values = doc.array("Prefab")?.cloned().unwrap_or_default();
            let mut suppliers: Vec<Rc<dyn CavePrefabSupplier>> = Vec::new();
            for item in prefab_values {
                let key = item
                    .as_str()
                    .ok_or_else(|| doc.bad("Prefab", "expected an array of strings"))?;
                let resolved = ctx.resolve_prefabs(key, "CaveNodeAsset", node_key)?;
                for supplier in resolved {
                    suppliers.push(Rc::new(supplier));
                }
            }
            if suppliers.is_empty() {
                return Err(doc.bad("Prefab", "Prefab cave node has no resolved prefabs"));
            }
            let mask = match doc.raw("Mask") {
                Some(raw) => replacement_condition(ctx, raw, &seed, "CaveNodeAsset", node_key)?,
                None => crate::util::condition::BlockMaskCondition::new(),
            };
            Ok(Rc::new(PrefabCaveNodeShapeGenerator::new(suppliers, mask)))
        }
        "EMPTY_LINE" => {
            let seed = node_seed.append(".EmptyLineCaveNodeShapeGenerator");
            let _ = seed;
            let length = match doc.raw("Length") {
                Some(raw) => RangeValue::parse(raw, true)
                    .map_err(|error| doc.bad("Length", error))?
                    .build_with_defaults(0.0, 0.0),
                None => RangeValue::single(0.0).build_as_double(),
            };
            Ok(Rc::new(EmptyLineCaveNodeShapeGenerator::new(length)))
        }
        "ELLIPSOID" => {
            let seed = node_seed.append(".EllipsoidCaveNodeShapeGenerator");
            let _ = seed;
            if let Some(raw) = doc.raw("Radius") {
                let built = RangeValue::parse(raw, true)
                    .map_err(|error| doc.bad("Radius", error))?
                    .build_with_defaults(5.0, 5.0);
                return Ok(Rc::new(EllipsoidCaveNodeShapeGenerator::new(
                    Rc::clone(&built),
                    Rc::clone(&built),
                    built,
                )));
            }
            let radius_x = match doc.raw("RadiusX") {
                Some(raw) => RangeValue::parse(raw, true)
                    .map_err(|error| doc.bad("RadiusX", error))?
                    .build_with_defaults(5.0, 5.0),
                None => return Err(doc.bad("RadiusX", "Cave node asset has no RadiusX value")),
            };
            let radius_y = match doc.raw("RadiusY") {
                Some(raw) => RangeValue::parse(raw, true)
                    .map_err(|error| doc.bad("RadiusY", error))?
                    .build_with_defaults(5.0, 5.0),
                None => return Err(doc.bad("RadiusY", "Cave node asset has no RadiusY value")),
            };
            let radius_z = match doc.raw("RadiusZ") {
                Some(raw) => RangeValue::parse(raw, true)
                    .map_err(|error| doc.bad("RadiusZ", error))?
                    .build_with_defaults(5.0, 5.0),
                None => return Err(doc.bad("RadiusZ", "Cave node asset has no RadiusZ value")),
            };
            Ok(Rc::new(EllipsoidCaveNodeShapeGenerator::new(
                radius_x, radius_y, radius_z,
            )))
        }
        "DISTORTED" => {
            let seed = node_seed.append(".DistortedCaveNodeShape");
            let factory = match doc.opt_string("Shape")? {
                Some(name) => DistortedShapes::get_by_name(&name).ok_or_else(|| {
                    doc.bad(
                        "Distorted",
                        format!("Distorted cave shape does not exist: {name}"),
                    )
                })?,
                None => DistortedShapes::get_default(),
            };
            let parse_default =
                |field: &str, min: f64, max: f64| -> BuildResult<Option<Rc<dyn IDoubleRange>>> {
                    match doc.raw(field) {
                        Some(raw) => Ok(Some(
                            RangeValue::parse(raw, true)
                                .map_err(|error| doc.bad(field, error))?
                                .build_with_defaults(min, max),
                        )),
                        None => Ok(None),
                    }
                };
            let width = match doc.raw("RadiusX") {
                Some(raw) => RangeValue::parse(raw, true)
                    .map_err(|error| doc.bad("RadiusX", error))?
                    .build_with_defaults(3.0, 3.0),
                None => match parse_default("Width", 3.0, 3.0)? {
                    Some(range) => range,
                    None => RangeValue::single(3.0).build_as_double(),
                },
            };
            let height = match doc.raw("RadiusY") {
                Some(raw) => RangeValue::parse(raw, true)
                    .map_err(|error| doc.bad("RadiusY", error))?
                    .build_with_defaults(3.0, 3.0),
                None => match parse_default("Height", 3.0, 3.0)? {
                    Some(range) => range,
                    None => RangeValue::single(3.0).build_as_double(),
                },
            };
            let length = match doc.raw("RadiusZ") {
                Some(raw) => Some(
                    RangeValue::parse(raw, true)
                        .map_err(|error| doc.bad("RadiusZ", error))?
                        .build_with_defaults(3.0, 3.0),
                ),
                None => parse_default("Length", 5.0, 15.0)?,
            };
            let middle_width = parse_default("MiddleWidth", 0.0, 0.0)?;
            let middle_height = parse_default("MiddleHeight", 0.0, 0.0)?;
            let inherit = doc.bool_or("InheritParentRadius", true)?;
            let distortion = match doc.raw("Distortion") {
                Some(raw) => build_shape_distortion(ctx, raw, &seed, node_key)?,
                None => ShapeDistortion::default(),
            };
            let interpolation = match doc.opt_string("Interpolation")? {
                None => InterpolationMode::Linear,
                Some(name) => match name.as_str() {
                    "LINEAR" => InterpolationMode::Linear,
                    "HERMITE" => InterpolationMode::Hermite,
                    "QUINTIC" => InterpolationMode::Quintic,
                    other => {
                        return Err(doc.bad(
                            "Interpolation",
                            format!(
                                "Unsupported value '{other}'. Expected one of [LINEAR, HERMITE, QUINTIC]."
                            ),
                        ))
                    }
                },
            };
            Ok(Rc::new(DistortedCaveNodeShapeGenerator::new(
                factory,
                width,
                height,
                middle_width,
                middle_height,
                length,
                inherit,
                distortion,
                Some(interpolation),
            )))
        }
        other => Err(doc.bad("Type", format!("Unsupported cave node Type '{other}'."))),
    }
}

fn build_shape_distortion(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    parent_seed: &SeedString,
    node_key: &str,
) -> BuildResult<ShapeDistortion> {
    let doc = Doc::new(value, "CaveNodeAsset", node_key)?;
    let seed = parent_seed.append(".ShapeDistortion");
    let width = match doc.raw("Width") {
        Some(raw) => Some(build_noise_value(
            ctx,
            raw,
            &seed,
            "CaveNodeAsset",
            node_key,
            "Noise",
            NoiseMissingStyle::Standard,
        )?),
        None => None,
    };
    let floor = match doc.raw("Floor") {
        Some(raw) => Some(build_noise_value(
            ctx,
            raw,
            &seed,
            "CaveNodeAsset",
            node_key,
            "Noise",
            NoiseMissingStyle::Standard,
        )?),
        None => None,
    };
    let ceiling = match doc.raw("Ceiling") {
        Some(raw) => Some(build_noise_value(
            ctx,
            raw,
            &seed,
            "CaveNodeAsset",
            node_key,
            "Noise",
            NoiseMissingStyle::Standard,
        )?),
        None => None,
    };
    Ok(ShapeDistortion::of(width, floor, ceiling))
}
