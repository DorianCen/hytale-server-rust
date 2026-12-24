//! Shared parsing, seed and registry helpers for the asset-backed runtime
//! builders (T82).

use std::collections::HashSet;
use std::rc::Rc;

use procedural::json::seed_string::SeedString;
use procedural::noise::condition::{
    DoubleThresholdCondition, DoubleThresholdMultiple, DoubleThresholdSingle, IDoubleCondition,
    IDoubleThreshold, SingleDoubleCondition,
};
use procedural::noise::supplier::{DoubleRange, FloatRange, IDoubleRange, IFloatRange};
use serde_json::{Map, Value};
use worldgen_model::block_key::BlockEntry;
use worldgen_model::chunk::ENVIRONMENT_NOT_SET;
use worldgen_model::registry::Registries;

use crate::assets::diagnostics::{WorldGenAssetError, WorldGenDiagnostics};
use crate::util::block_fluid_entry::BlockFluidEntry;

pub(crate) type BuildResult<T> = Result<T, WorldGenAssetError>;

pub(crate) fn display_key(key: &str) -> &str {
    if key.is_empty() {
        "<inline>"
    } else {
        key
    }
}

/// A `WorldGenAssetDiagnostics.invalid(...).forAsset(...)` error.
pub(crate) fn bad(
    asset_type: &'static str,
    key: &str,
    field: impl Into<String>,
    message: impl Into<String>,
) -> WorldGenAssetError {
    WorldGenAssetError::Invalid {
        message: format!(
            "WG-ASSET-INVALID: {asset_type} '{}' field '{}': {}",
            display_key(key),
            field.into(),
            message.into()
        ),
        diagnostics: WorldGenDiagnostics::new(),
    }
}

/// A `WorldGenCompositionException` message.
pub(crate) fn composition(message: impl Into<String>) -> WorldGenAssetError {
    WorldGenAssetError::Invalid {
        message: message.into(),
        diagnostics: WorldGenDiagnostics::new(),
    }
}

pub(crate) fn at_field(outer: &str, inner: &str) -> String {
    let base = outer.split('[').next().unwrap_or(outer);
    if inner == base {
        outer.to_string()
    } else if let Some(rest) = inner.strip_prefix(&format!("{base}.")) {
        format!("{outer}.{rest}")
    } else {
        format!("{outer}.{inner}")
    }
}

/// Field access wrapper that carries the Java asset type/key context.
pub(crate) struct Doc<'a> {
    pub map: &'a Map<String, Value>,
    pub asset_type: &'static str,
    pub key: String,
}

impl<'a> Doc<'a> {
    pub fn new(value: &'a Value, asset_type: &'static str, key: &str) -> BuildResult<Self> {
        let map = value
            .as_object()
            .ok_or_else(|| bad(asset_type, key, "document", "expected a JSON object"))?;
        Ok(Self {
            map,
            asset_type,
            key: key.to_string(),
        })
    }

    pub fn from_map(map: &'a Map<String, Value>, asset_type: &'static str, key: &str) -> Self {
        Self {
            map,
            asset_type,
            key: key.to_string(),
        }
    }

    pub fn bad(&self, field: impl Into<String>, message: impl Into<String>) -> WorldGenAssetError {
        bad(self.asset_type, &self.key, field, message)
    }

    pub fn raw(&self, field: &str) -> Option<&'a Value> {
        self.map.get(field).filter(|value| !value.is_null())
    }

    pub fn opt_string(&self, field: &str) -> BuildResult<Option<String>> {
        match self.map.get(field) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            Some(_) => Err(self.bad(field, "expected a string")),
        }
    }

    pub fn string_or(&self, field: &str, default: &str) -> BuildResult<String> {
        Ok(self
            .opt_string(field)?
            .unwrap_or_else(|| default.to_string()))
    }

    pub fn opt_f64(&self, field: &str) -> BuildResult<Option<f64>> {
        match self.map.get(field) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_f64()
                .map(Some)
                .ok_or_else(|| self.bad(field, "expected a number")),
        }
    }

    pub fn f64_or(&self, field: &str, default: f64) -> BuildResult<f64> {
        Ok(self.opt_f64(field)?.unwrap_or(default))
    }

    pub fn opt_i32(&self, field: &str) -> BuildResult<Option<i32>> {
        match self.map.get(field) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => trunc_i32(value)
                .map(Some)
                .ok_or_else(|| self.bad(field, "expected an integer")),
        }
    }

    pub fn opt_i64(&self, field: &str) -> BuildResult<Option<i64>> {
        match self.map.get(field) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => trunc_i64(value)
                .map(Some)
                .ok_or_else(|| self.bad(field, "expected an integer")),
        }
    }

    pub fn opt_bool(&self, field: &str) -> BuildResult<Option<bool>> {
        match self.map.get(field) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bool(value)) => Ok(Some(*value)),
            Some(_) => Err(self.bad(field, "expected a boolean")),
        }
    }

    pub fn bool_or(&self, field: &str, default: bool) -> BuildResult<bool> {
        Ok(self.opt_bool(field)?.unwrap_or(default))
    }

    pub fn array(&self, field: &str) -> BuildResult<Option<&'a Vec<Value>>> {
        match self.map.get(field) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Array(values)) => Ok(Some(values)),
            Some(_) => Err(self.bad(field, "expected an array")),
        }
    }
}

pub(crate) fn trunc_i32(value: &Value) -> Option<i32> {
    if let Some(integer) = value.as_i64() {
        Some(integer as i32)
    } else if let Some(unsigned) = value.as_u64() {
        Some(unsigned as i32)
    } else {
        value.as_f64().map(|number| number as i32)
    }
}

pub(crate) fn trunc_i64(value: &Value) -> Option<i64> {
    if let Some(integer) = value.as_i64() {
        Some(integer)
    } else if let Some(unsigned) = value.as_u64() {
        Some(unsigned as i64)
    } else {
        value.as_f64().map(|number| number as i64)
    }
}

pub(crate) fn parse_f64_array(
    value: &Value,
    asset_type: &'static str,
    key: &str,
    field: &str,
) -> BuildResult<Vec<f64>> {
    let array = value
        .as_array()
        .ok_or_else(|| bad(asset_type, key, field, "expected an array of numbers"))?;
    let mut out = Vec::with_capacity(array.len());
    for item in array {
        out.push(
            item.as_f64()
                .ok_or_else(|| bad(asset_type, key, field, "expected an array of numbers"))?,
        );
    }
    Ok(out)
}

pub(crate) fn parse_f32_array(
    value: &Value,
    asset_type: &'static str,
    key: &str,
    field: &str,
) -> BuildResult<Vec<f32>> {
    Ok(parse_f64_array(value, asset_type, key, field)?
        .into_iter()
        .map(|number| number as f32)
        .collect())
}

pub(crate) fn parse_i32_array(
    value: &Value,
    asset_type: &'static str,
    key: &str,
    field: &str,
) -> BuildResult<Vec<i32>> {
    let array = value
        .as_array()
        .ok_or_else(|| bad(asset_type, key, field, "expected an array of integers"))?;
    let mut out = Vec::with_capacity(array.len());
    for item in array {
        out.push(
            trunc_i32(item)
                .ok_or_else(|| bad(asset_type, key, field, "expected an array of integers"))?,
        );
    }
    Ok(out)
}

pub(crate) fn parse_string_array(
    value: &Value,
    asset_type: &'static str,
    key: &str,
    field: &str,
) -> BuildResult<Vec<String>> {
    let array = value
        .as_array()
        .ok_or_else(|| bad(asset_type, key, field, "expected an array of strings"))?;
    let mut out = Vec::with_capacity(array.len());
    for item in array {
        out.push(
            item.as_str()
                .ok_or_else(|| bad(asset_type, key, field, "expected an array of strings"))?
                .to_string(),
        );
    }
    Ok(out)
}

/// Java `NoiseValueCodecs.RangeValue` / `BiomeValueCodecs.RangeValue` /
/// `PrefabPatternAsset.RangeValue` / `CaveValueCodecs.RangeValue`.
#[derive(Clone, Debug)]
pub(crate) struct RangeValue {
    pub values: Vec<f64>,
    pub thresholds: Vec<f64>,
    pub threshold_range: bool,
}

impl RangeValue {
    pub fn parse(value: &Value, check_equal_lengths: bool) -> Result<Self, String> {
        if value.is_number() {
            return Ok(Self::single(value.as_f64().expect("checked number")));
        }
        if let Some(array) = value.as_array() {
            if array.len() != 1 && array.len() != 2 {
                return Err("Range arrays must contain one or two numbers".to_string());
            }
            let mut values = Vec::with_capacity(array.len());
            for item in array {
                values.push(
                    item.as_f64().ok_or_else(|| {
                        "Range arrays must contain one or two numbers".to_string()
                    })?,
                );
            }
            return Ok(Self {
                values,
                thresholds: Vec::new(),
                threshold_range: false,
            });
        }
        let Some(document) = value.as_object() else {
            return Err("Range must be a number, number array, or object".to_string());
        };
        if document.contains_key("Thresholds") && document.contains_key("Values") {
            let thresholds = document
                .get("Thresholds")
                .and_then(Value::as_array)
                .ok_or_else(|| "Range Thresholds must be an array".to_string())?
                .iter()
                .map(|item| {
                    item.as_f64()
                        .ok_or_else(|| "Range Thresholds must contain numbers".to_string())
                })
                .collect::<Result<Vec<_>, _>>()?;
            let values = document
                .get("Values")
                .and_then(Value::as_array)
                .ok_or_else(|| "Range Values must be an array".to_string())?
                .iter()
                .map(|item| {
                    item.as_f64()
                        .ok_or_else(|| "Range Values must contain numbers".to_string())
                })
                .collect::<Result<Vec<_>, _>>()?;
            if check_equal_lengths && thresholds.len() != values.len() {
                return Err("Range Thresholds and Values must have equal lengths".to_string());
            }
            return Ok(Self {
                values,
                thresholds,
                threshold_range: true,
            });
        }
        if !document.contains_key("Min") {
            return Err("Range has no Min value".to_string());
        }
        if !document.contains_key("Max") {
            return Err("Range has no Max value".to_string());
        }
        let min = document
            .get("Min")
            .and_then(Value::as_f64)
            .ok_or_else(|| "Range Min must be a number".to_string())?;
        let max = document
            .get("Max")
            .and_then(Value::as_f64)
            .ok_or_else(|| "Range Max must be a number".to_string())?;
        Ok(Self {
            values: vec![min, max],
            thresholds: Vec::new(),
            threshold_range: false,
        })
    }

    pub fn single(value: f64) -> Self {
        Self {
            values: vec![value],
            thresholds: Vec::new(),
            threshold_range: false,
        }
    }

    pub fn first(&self) -> f64 {
        self.values.first().copied().unwrap_or(0.0)
    }

    pub fn build(&self) -> Rc<dyn IDoubleRange> {
        if self.threshold_range {
            return Rc::new(DoubleRange::multiple(
                self.thresholds.clone(),
                self.values.clone(),
            ));
        }
        match self.values.len() {
            0 => Rc::new(DoubleRange::constant(0.0)),
            1 => Rc::new(DoubleRange::constant(self.values[0])),
            _ => Rc::new(DoubleRange::normal(self.values[0], self.values[1])),
        }
    }

    pub fn build_with_defaults(&self, default_min: f64, default_max: f64) -> Rc<dyn IDoubleRange> {
        if self.values.is_empty() && !self.threshold_range {
            if default_min == default_max {
                return Rc::new(DoubleRange::constant(default_min));
            }
            return Rc::new(DoubleRange::normal(default_min, default_max));
        }
        self.build()
    }

    pub fn build_as_double(&self) -> Rc<dyn IDoubleRange> {
        self.build()
    }

    pub fn build_float(
        &self,
        default_min: f32,
        default_max: f32,
        mapper: impl Fn(f64) -> f64,
    ) -> Result<Rc<dyn IFloatRange>, String> {
        if self.threshold_range {
            return Err("Float ranges do not support threshold values".to_string());
        }
        if self.values.is_empty() {
            let min = mapper(default_min as f64) as f32;
            let max = mapper(default_max as f64) as f32;
            if default_min == default_max {
                return Ok(Rc::new(FloatRange::constant(min)));
            }
            return Ok(Rc::new(FloatRange::normal(min, max)));
        }
        if self.values.len() == 1 {
            let value = mapper(self.values[0] as f32 as f64) as f32;
            return Ok(Rc::new(FloatRange::constant(value)));
        }
        let min = mapper(self.values[0] as f32 as f64) as f32;
        let max = mapper(self.values[1] as f32 as f64) as f32;
        Ok(Rc::new(FloatRange::normal(min, max)))
    }
}

/// Java `NoiseValueCodecs.ThresholdValue` / `BiomeValueCodecs.ThresholdValue`
/// / `PrefabPatternAsset.ThresholdValue`.
#[derive(Clone, Debug)]
pub(crate) struct ThresholdValue {
    pub entries: Vec<[f64; 2]>,
}

impl ThresholdValue {
    pub fn parse(value: &Value) -> Result<Self, String> {
        if let Some(number) = value.as_f64() {
            return Ok(Self {
                entries: vec![[0.0, number]],
            });
        }
        let Some(array) = value.as_array() else {
            return Err("Threshold must be a number or array".to_string());
        };
        if array.is_empty() {
            return Err("Threshold arrays must not be empty".to_string());
        }
        if !array[0].is_array() {
            if array.len() != 2 {
                return Err("Threshold arrays must contain two numbers".to_string());
            }
            let min = array[0]
                .as_f64()
                .ok_or_else(|| "Threshold arrays must contain two numbers".to_string())?;
            let max = array[1]
                .as_f64()
                .ok_or_else(|| "Threshold arrays must contain two numbers".to_string())?;
            return Ok(Self {
                entries: vec![[min, max]],
            });
        }
        let mut entries = Vec::with_capacity(array.len());
        for entry in array {
            let pair = entry
                .as_array()
                .ok_or_else(|| "Each threshold entry must contain two numbers".to_string())?;
            if pair.len() != 2 {
                return Err("Each threshold entry must contain two numbers".to_string());
            }
            let min = pair[0]
                .as_f64()
                .ok_or_else(|| "Each threshold entry must contain two numbers".to_string())?;
            let max = pair[1]
                .as_f64()
                .ok_or_else(|| "Each threshold entry must contain two numbers".to_string())?;
            entries.push([min, max]);
        }
        Ok(Self { entries })
    }

    pub fn build(&self) -> Rc<dyn IDoubleThreshold> {
        if self.entries.len() == 1 {
            let entry = self.entries[0];
            return Rc::new(DoubleThresholdSingle::new(entry[0], entry[1]));
        }
        Rc::new(DoubleThresholdMultiple::new(
            self.entries
                .iter()
                .map(|entry| DoubleThresholdSingle::new(entry[0], entry[1]))
                .collect(),
        ))
    }

    pub fn build_or_true(&self) -> Rc<dyn IDoubleThreshold> {
        if self.entries.is_empty() {
            return Rc::new(
                procedural::noise::condition::DefaultDoubleThresholdCondition::DEFAULT_TRUE,
            );
        }
        self.build()
    }
}

/// Java `...ConditionValue`.
#[derive(Clone, Debug)]
pub(crate) struct ConditionValue {
    pub single: f64,
    pub threshold: Option<ThresholdValue>,
    pub single_value: bool,
}

impl ConditionValue {
    pub fn parse(value: &Value) -> Result<Self, String> {
        if let Some(number) = value.as_f64() {
            return Ok(Self {
                single: number,
                threshold: None,
                single_value: true,
            });
        }
        if let Some(array) = value.as_array() {
            if array.len() == 1 {
                if let Some(number) = array[0].as_f64() {
                    return Ok(Self {
                        single: number,
                        threshold: None,
                        single_value: true,
                    });
                }
            }
        }
        Ok(Self {
            single: 0.0,
            threshold: Some(ThresholdValue::parse(value)?),
            single_value: false,
        })
    }

    pub fn build(&self) -> Rc<dyn IDoubleCondition> {
        if self.single_value {
            return Rc::new(SingleDoubleCondition::new(self.single));
        }
        let threshold = self
            .threshold
            .as_ref()
            .map(ThresholdValue::build_or_true)
            .unwrap_or_else(|| {
                Rc::new(procedural::noise::condition::DefaultDoubleThresholdCondition::DEFAULT_TRUE)
            });
        Rc::new(DoubleThresholdCondition::new(threshold))
    }
}

/// Java `SeedString.materializeHash(String)`.
pub(crate) fn materialize_hash(seed: &SeedString, explicit: Option<&str>) -> i32 {
    match explicit {
        Some(value) => seed.append_to_original(value).hash_code(),
        None => seed.hash_code(),
    }
}

/// Java `WorldGenAssetDiagnostics.enumValue(type, value, field)`.
pub(crate) fn enum_value<T: Copy>(
    value: &str,
    field: &str,
    names: &[&str],
    variants: &[T],
    asset_type: &'static str,
    key: &str,
) -> BuildResult<T> {
    if let Some(index) = names.iter().position(|name| *name == value) {
        return Ok(variants[index]);
    }
    Err(bad(
        asset_type,
        key,
        field,
        format!(
            "Unsupported value '{value}'. Expected one of [{}].",
            names.join(", ")
        ),
    ))
}

pub(crate) fn parse_hex(value: &str) -> Result<i32, String> {
    i32::from_str_radix(value, 16)
        .map_err(|_| format!("Expected a hexadecimal color, got '{value}'."))
}

pub(crate) fn parse_hex_color_6(value: &str) -> Option<(i32, String)> {
    let bytes = value.as_bytes();
    if bytes.len() != 7 || bytes[0] != b'#' {
        return None;
    }
    if !bytes[1..].iter().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = i32::from_str_radix(&value[1..], 16).ok()?;
    Some((rgb, format!("#{:06x}", rgb)))
}

pub(crate) fn normalize_color_text(rgb: i32) -> String {
    format!("#{:06x}", rgb)
}

/// Java `Pattern.compile("0x|#").matcher(value).replaceFirst("")`.
pub(crate) fn strip_first_color_prefix(value: &str) -> String {
    let hash = value.find('#');
    let prefix = value.find("0x");
    let (start, len) = match (hash, prefix) {
        (Some(h), Some(p)) if p < h => (p, 2),
        (Some(h), _) => (h, 1),
        (None, Some(p)) => (p, 2),
        (None, None) => return value.to_string(),
    };
    let mut out = String::with_capacity(value.len());
    out.push_str(&value[..start]);
    out.push_str(&value[start + len..]);
    out
}

/// Java `value.replace("#", "").replace("0x", "")`.
pub(crate) fn strip_all_color_prefixes(value: &str) -> String {
    value.replace('#', "").replace("0x", "")
}

pub(crate) fn parse_range_field(
    doc: &Doc<'_>,
    field: &str,
    check_equal_lengths: bool,
) -> BuildResult<Option<RangeValue>> {
    let Some(value) = doc.raw(field) else {
        return Ok(None);
    };
    RangeValue::parse(value, check_equal_lengths)
        .map(Some)
        .map_err(|error| doc.bad(field, error))
}

pub(crate) fn resolve_environment(
    registries: &Registries,
    name: Option<&str>,
    asset_type: &'static str,
    key: &str,
    field: &str,
) -> BuildResult<i32> {
    let Some(name) = name else {
        return Ok(ENVIRONMENT_NOT_SET);
    };
    registries.environments.index_of(name).ok_or_else(|| {
        bad(
            asset_type,
            key,
            field,
            format!("Environment does not exist: {name}"),
        )
    })
}

pub(crate) fn build_block_fluid(
    registries: &Registries,
    block: Option<&str>,
    fluid: Option<&str>,
    require_one: bool,
    asset_type: &'static str,
    key: &str,
) -> BuildResult<BlockFluidEntry> {
    let mut block_id = 0;
    let mut rotation = 0;
    let mut fluid_id = 0;
    if let Some(block) = block {
        let entry = BlockEntry::decode(block);
        block_id = registries
            .blocks
            .index_of(&entry.block_type_key)
            .ok_or_else(|| {
                bad(
                    asset_type,
                    key,
                    "Block",
                    format!("Block does not exist: {block}"),
                )
            })?;
        rotation = entry.rotation;
    }
    if let Some(fluid) = fluid {
        fluid_id = registries.fluids.index_of(fluid).ok_or_else(|| {
            bad(
                asset_type,
                key,
                "Fluid",
                format!("Fluid does not exist: {fluid}"),
            )
        })?;
    }
    if require_one && block.is_none() && fluid.is_none() {
        return Err(bad(
            asset_type,
            key,
            "Block",
            "Block entry must have Block or Fluid",
        ));
    }
    Ok(BlockFluidEntry::new(block_id, rotation, fluid_id))
}

/// Java `WorldGenBiomeAsset.validateSeedIndices(IndexedValue[], name)`.
pub(crate) fn validate_seed_indices(
    indices: &[(usize, i32)],
    asset_type: &'static str,
    key: &str,
    name: &str,
) -> BuildResult<()> {
    let mut seen = HashSet::new();
    for (i, index) in indices {
        let field = format!("{name}[{i}].SeedIndex");
        if *index < 0 {
            return Err(bad(
                asset_type,
                key,
                field,
                format!("{name} SeedIndex must be nonnegative"),
            ));
        }
        if !seen.insert(*index) {
            return Err(bad(
                asset_type,
                key,
                field,
                format!("{name} SeedIndex values must be unique: {index}"),
            ));
        }
    }
    Ok(())
}

pub(crate) fn validate_optional_seed_indices(
    indices: &[(usize, Option<i32>)],
    asset_type: &'static str,
    key: &str,
    name: &str,
) -> BuildResult<()> {
    let mut seen = HashSet::new();
    for (i, index) in indices {
        let Some(index) = index else { continue };
        let field = format!("{name}[{i}].SeedIndex");
        if *index < 0 {
            return Err(bad(
                asset_type,
                key,
                field,
                format!("{name} SeedIndex must be nonnegative"),
            ));
        }
        if !seen.insert(*index) {
            return Err(bad(
                asset_type,
                key,
                field,
                format!("{name} SeedIndex values must be unique: {index}"),
            ));
        }
    }
    Ok(())
}

/// Java `CaveTypeAsset.jsonString(String)`.
pub(crate) fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Java `String.length()` (UTF-16 code units).
pub(crate) fn java_length(value: &str) -> usize {
    value.encode_utf16().count()
}
