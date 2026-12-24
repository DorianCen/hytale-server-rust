//! `PrefabPatternAsset` and `PrefabValue` builders.

use std::rc::Rc;

use procedural::json::seed_string::SeedString;
use procedural::noise::condition::{
    ConstantBlockFluidCondition, DefaultCoordinateRndCondition, HeightCondition,
};
use serde_json::Value;

use crate::assets::runtime::block_mask::{blocks_condition, replacement_condition};
use crate::assets::runtime::common::{resolve_environment, BuildResult, Doc, RangeValue};
use crate::assets::runtime::context::RuntimeContext;
use crate::assets::runtime::values::{
    build_height_threshold_value, build_noise_condition_value, build_point_generator_value,
    default_noise_condition, parse_prefab_rotation_exact,
};
use crate::container::prefab_container::PrefabContainerEntry;
use crate::prefab::prefab_base_check::PrefabBaseCheck;
use crate::prefab::prefab_category::PrefabCategory;
use crate::prefab::prefab_pattern_generator::PrefabPatternGenerator;
use crate::prefab::prefab_supplier::WorldGenPrefabSupplier;
use crate::util::condition::BlockMaskCondition;
use crate::util::function::{
    ConstantCoordinateDoubleSupplier, ICoordinateDoubleSupplier, RandomCoordinateDoubleSupplier,
};
use crate::weighted_map::WeightedMap;

pub(crate) fn build_prefab_pattern(
    ctx: &RuntimeContext<'_>,
    pattern_key: &str,
    value: &Value,
    parent_seed: &SeedString,
) -> BuildResult<Rc<PrefabPatternGenerator>> {
    let doc = Doc::new(value, "PrefabPatternAsset", pattern_key)?;
    let seed = parent_seed.append(".PrefabPatternGenerator");

    let category = match doc.opt_string("Category")? {
        Some(category) if !category.is_empty() => {
            ctx.resolve_category(&category)?;
            PrefabCategory::none()
        }
        _ => PrefabCategory::none(),
    };
    let thresholds = match doc.raw("HeightThreshold") {
        Some(raw) => Some(build_height_threshold_value(
            ctx,
            raw,
            &seed,
            "PrefabPatternAsset",
            pattern_key,
        )?),
        None => None,
    };
    let deep_search = doc.bool_or("DeepSearch", false)?;
    if deep_search && thresholds.is_none() {
        return Err(doc.bad(
            "DeepSearch",
            "DeepSearch is enabled but HeightThreshold is not set",
        ));
    }
    let grid_value = doc.raw("GridGenerator").ok_or_else(|| {
        doc.bad(
            "GridGenerator",
            "Prefab pattern asset has no GridGenerator value",
        )
    })?;
    let grid_generator =
        build_point_generator_value(ctx, grid_value, &seed, "PrefabPatternAsset", pattern_key)?;

    let height_condition = match &thresholds {
        Some(threshold) => Rc::new(HeightCondition::new(Rc::clone(threshold)))
            as Rc<dyn procedural::noise::condition::ICoordinateRndCondition>,
        None => Rc::new(DefaultCoordinateRndCondition::True),
    };
    let mask = match doc.raw("Mask") {
        Some(raw) => replacement_condition(ctx, raw, &seed, "PrefabPatternAsset", pattern_key)?,
        None => BlockMaskCondition::new(),
    };
    let map_condition = match doc.raw("NoiseMask") {
        Some(raw) => {
            build_noise_condition_value(ctx, raw, &seed, "PrefabPatternAsset", pattern_key)?
        }
        None => default_noise_condition(),
    };
    let parent_condition = match doc.raw("ParentBlocks") {
        Some(raw) => blocks_condition(ctx, raw, "PrefabPatternAsset", pattern_key)?,
        None => Rc::new(ConstantBlockFluidCondition::True),
    };
    let rotations = match doc.raw("Rotations") {
        Some(raw) => {
            let Some(array) = raw.as_array() else {
                return Err(doc.bad("Rotations", "expected an array"));
            };
            if array.is_empty() {
                return Err(doc.bad("Rotations", "Rotations must not be empty"));
            }
            let mut rotations = Vec::with_capacity(array.len());
            for (index, item) in array.iter().enumerate() {
                let name = item
                    .as_str()
                    .ok_or_else(|| doc.bad(format!("Rotations[{index}]"), "expected a string"))?;
                rotations.push(parse_prefab_rotation_exact(
                    name,
                    &format!("Rotations[{index}]"),
                    "PrefabPatternAsset",
                    pattern_key,
                )?);
            }
            Some(rotations)
        }
        None => None,
    };
    let displacement: Rc<dyn ICoordinateDoubleSupplier> = match doc.raw("Displacement") {
        Some(raw) => {
            let range =
                RangeValue::parse(raw, true).map_err(|error| doc.bad("Displacement", error))?;
            Rc::new(RandomCoordinateDoubleSupplier::new(range.build()))
        }
        None => Rc::new(ConstantCoordinateDoubleSupplier::DEFAULT_ZERO),
    };
    let fit_heightmap = doc.bool_or("FitHeightmap", false)?;
    let on_water = doc.bool_or("OnWater", false)?;
    let submerge = doc.bool_or("Submerge", false)?;
    let max_size = doc.opt_i32("MaxSize")?.unwrap_or(crate::chunk::MAX_RADIUS);
    let exclusion_radius = doc.opt_i32("ExclusionRadius")?.unwrap_or(0);

    let mut base_checks = Vec::new();
    if let Some(raw) = doc.raw("BaseChecks") {
        let Some(array) = raw.as_array() else {
            return Err(doc.bad("BaseChecks", "expected an array"));
        };
        for (index, item) in array.iter().enumerate() {
            let item_doc = Doc::new(item, "PrefabPatternAsset", pattern_key)?;
            let base_scale =
                item_doc.f64_or("BaseScale", PrefabBaseCheck::DEFAULT_BASE_SCALE as f64)? as f32;
            let prefab_size = item_doc
                .opt_i32("PrefabSize")?
                .unwrap_or(PrefabBaseCheck::DEFAULT_PREFAB_SIZE);
            let height_tolerance = item_doc
                .opt_i32("HeightTolerance")?
                .unwrap_or(PrefabBaseCheck::DEFAULT_HEIGHT_TOLERANCE);
            if !(0.0..=1.0).contains(&base_scale) {
                return Err(doc.bad(
                    format!("BaseChecks[{index}].BaseScale"),
                    "BaseScale must be from 0 through 1",
                ));
            }
            if prefab_size <= 0 {
                return Err(doc.bad(
                    format!("BaseChecks[{index}].PrefabSize"),
                    "PrefabSize must be greater than 0",
                ));
            }
            base_checks.push(PrefabBaseCheck {
                base_scale,
                prefab_size,
                height_tolerance,
            });
        }
    }
    base_checks.sort_by_key(|check| std::cmp::Reverse(check.prefab_size));

    Ok(Rc::new(PrefabPatternGenerator::new(
        seed.hash_code(),
        category,
        Some(grid_generator),
        height_condition,
        thresholds,
        mask,
        map_condition,
        parent_condition,
        rotations,
        displacement,
        fit_heightmap,
        on_water,
        deep_search,
        submerge,
        max_size,
        exclusion_radius,
        base_checks,
    )))
}

/// Weighted prefab mapper shared by the biome prefab container and unique
/// prefab builders. Java `PrefabValue.build`.
pub(crate) fn build_prefab_container_entry(
    ctx: &RuntimeContext<'_>,
    membership: &Value,
    _parent_seed: &SeedString,
    pattern: Rc<PrefabPatternGenerator>,
    biome_key: &str,
) -> BuildResult<Rc<PrefabContainerEntry>> {
    let doc = Doc::new(membership, "WorldGenBiomeAsset", biome_key)?;
    let Some(prefabs_value) = doc.raw("Prefabs") else {
        return Err(doc.bad("Prefabs", "Biome asset has no Prefabs value"));
    };
    let Some(prefabs_array) = prefabs_value.as_array() else {
        return Err(doc.bad("Prefabs", "expected an array"));
    };
    let mut indices = Vec::with_capacity(prefabs_array.len());
    for (index, item) in prefabs_array.iter().enumerate() {
        let item_doc = Doc::new(item, "WorldGenBiomeAsset", biome_key)?;
        let seed_index = item_doc.opt_i32("SeedIndex")?;
        indices.push((index, seed_index));
    }
    crate::assets::runtime::common::validate_optional_seed_indices(
        &indices,
        "WorldGenBiomeAsset",
        biome_key,
        "Weighted prefab",
    )?;

    let mut builder = WeightedMap::<WorldGenPrefabSupplier>::builder();
    for item in prefabs_array {
        let item_doc = Doc::new(item, "WorldGenBiomeAsset", biome_key)?;
        let prefab_id = item_doc.opt_string("Prefab")?.unwrap_or_default();
        let weight = item_doc.opt_f64("Weight")?;
        let suppliers = ctx.resolve_prefabs(&prefab_id, "WorldGenBiomeAsset", biome_key)?;
        if suppliers.is_empty() {
            continue;
        }
        let supplier_weight = match weight {
            None => 1.0,
            Some(weight) => weight / suppliers.len() as f64,
        };
        for supplier in suppliers {
            builder.put(supplier, supplier_weight);
        }
    }
    if builder.size() == 0 {
        return Err(doc.bad("Prefab", "Prefab entry resolves no prefab resources"));
    }
    let environment = doc.opt_string("Environment")?;
    let environment_id = resolve_environment(
        &ctx.registries,
        environment.as_deref(),
        "WorldGenBiomeAsset",
        biome_key,
        "Environment",
    )?;
    Ok(Rc::new(PrefabContainerEntry::new(
        Rc::new(builder.build()),
        pattern,
        environment_id,
    )))
}
