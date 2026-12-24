//! `BlockMaskResolver` port: `Blocks` selections and `Replacement` rule sets.

use std::collections::HashMap;
use std::rc::Rc;

use procedural::json::seed_string::SeedString;
use procedural::noise::condition::IBlockFluidCondition;
use serde_json::{Map, Value};
use worldgen_model::registry::Registries;

use crate::assets::runtime::common::{at_field, bad, build_block_fluid, BuildResult, Doc};
use crate::assets::runtime::context::RuntimeContext;
use crate::util::block_fluid_entry::BlockFluidEntry;
use crate::util::condition::{BlockMaskCondition, HashSetBlockFluidCondition, Mask, MaskEntry};
use crate::util::resolved_block_array::ResolvedBlockArray;
use hytale_math::math_util;

fn resolve_document<'a>(ctx: &'a RuntimeContext<'_>, value: &'a Value) -> Option<&'a Value> {
    match value {
        Value::String(key) => ctx.assets.block_masks.get(key).map(|asset| &asset.document),
        Value::Object(_) => Some(value),
        _ => None,
    }
}

fn key_label(value: &Value) -> String {
    match value {
        Value::String(key) => key.clone(),
        _ => "<inline>".to_string(),
    }
}

/// Java `BlockMaskResolver.blocks(key, resolver)`.
pub(crate) fn blocks_condition(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    asset_type: &'static str,
    asset_key: &str,
) -> BuildResult<Rc<dyn IBlockFluidCondition>> {
    let label = key_label(value);
    let Some(document) = resolve_document(ctx, value) else {
        return Err(bad(
            asset_type,
            asset_key,
            "Block",
            format!("Block selection does not exist: {label}"),
        ));
    };
    let doc = Doc::new(document, asset_type, asset_key)?;
    if doc.string_or("Type", "")? != "Blocks" {
        return Err(doc.bad("Block", format!("Block selection does not exist: {label}")));
    }
    let Some(blocks_value) = doc.raw("Blocks") else {
        return Err(doc.bad("Blocks", "expected an array"));
    };
    let resolved = build_resolved_blocks(&doc, blocks_value, ctx)?;
    Ok(Rc::new(HashSetBlockFluidCondition::new(
        resolved.get_entry_set().clone(),
    )))
}

/// Java `BlockMaskResolver.replacement(key, seed, context)`.
pub(crate) fn replacement_condition(
    ctx: &RuntimeContext<'_>,
    value: &Value,
    seed: &SeedString,
    asset_type: &'static str,
    asset_key: &str,
) -> BuildResult<BlockMaskCondition> {
    let _ = seed;
    let label = key_label(value);
    let Some(document) = resolve_document(ctx, value) else {
        return Err(bad(
            asset_type,
            asset_key,
            "Mask",
            format!("Replacement block mask does not exist: {label}"),
        ));
    };
    let doc = Doc::new(document, asset_type, asset_key)?;
    if doc.string_or("Type", "")? != "Replacement" {
        return Err(doc.bad(
            "Mask",
            format!("Replacement block mask does not exist: {label}"),
        ));
    }
    let map = document.as_object().expect("checked by Doc::new");
    let default_mask = match map.get("Default").filter(|value| !value.is_null()) {
        None => Mask::new_match_empty(true, Vec::new()),
        Some(value) => {
            let rules = parse_rules(&doc, value, "Default")?;
            Mask::new(build_mask_rules(&doc, ctx, &rules)?)
        }
    };
    let mut specific_masks: HashMap<i64, Mask> = HashMap::new();
    if let Some(specific_value) = map.get("Specific").filter(|value| !value.is_null()) {
        let Some(specific_array) = specific_value.as_array() else {
            return Err(doc.bad("Specific", "expected an array"));
        };
        for (index, item) in specific_array.iter().enumerate() {
            let item_doc = Doc::new(item, asset_type, asset_key)?;
            let Some(blocks_value) = item_doc.raw("Blocks") else {
                return Err(item_doc.bad(
                    at_field(&format!("Specific[{index}]"), "Blocks"),
                    "expected an array",
                ));
            };
            let resolved_blocks = build_resolved_blocks(&item_doc, blocks_value, ctx)?;
            let Some(rule_value) = item_doc.raw("Rule") else {
                return Err(item_doc.bad(
                    at_field(&format!("Specific[{index}]"), "Rule"),
                    "expected an array",
                ));
            };
            let rules = parse_rules(&item_doc, rule_value, "Rule")?;
            let mask = Mask::new(build_mask_rules(&item_doc, ctx, &rules)?);
            for block in resolved_blocks.get_entries() {
                let Some(block_name) = ctx.registries.blocks.name(block.block_id) else {
                    return Err(item_doc.bad(
                        "Block",
                        format!("Specific mask block does not exist: {}", block.block_id),
                    ));
                };
                let sub_keys = ctx.registries.blocks.sub_keys(block_name);
                for block_key in sub_keys {
                    let Some(sub_index) = ctx.registries.blocks.index_of(&block_key) else {
                        return Err(
                            item_doc.bad("Block", format!("Block does not exist: {block_key}"))
                        );
                    };
                    specific_masks.insert(
                        math_util::pack_long(sub_index, block.fluid_id),
                        mask.clone(),
                    );
                }
            }
        }
    }
    let mut condition = BlockMaskCondition::new();
    condition.set(default_mask, specific_masks);
    Ok(condition)
}

fn build_resolved_blocks(
    doc: &Doc<'_>,
    value: &Value,
    ctx: &RuntimeContext<'_>,
) -> BuildResult<ResolvedBlockArray> {
    let Some(array) = value.as_array() else {
        return Err(doc.bad("Blocks", "expected an array"));
    };
    let mut entries = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        let item_doc = Doc::new(item, doc.asset_type, &doc.key)?;
        let block = item_doc.opt_string("Block")?;
        let fluid = item_doc.opt_string("Fluid")?;
        let entry = build_block_fluid(
            &ctx.registries,
            block.as_deref(),
            fluid.as_deref(),
            true,
            doc.asset_type,
            &at_field(&format!("Blocks[{index}]"), "Block"),
        )?;
        entries.push(entry);
    }
    Ok(ResolvedBlockArray::new(entries))
}

struct Rule {
    block: Option<String>,
    fluid: Option<String>,
    wildcard: bool,
    replace: bool,
}

fn parse_rules(doc: &Doc<'_>, value: &Value, field: &str) -> BuildResult<Vec<Rule>> {
    let Some(array) = value.as_array() else {
        return Err(doc.bad(field, "expected an array"));
    };
    let mut rules = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        let item_doc = Doc::new(item, doc.asset_type, &doc.key)?;
        let rule = Rule {
            block: item_doc.opt_string("Block")?,
            fluid: item_doc.opt_string("Fluid")?,
            wildcard: item_doc.bool_or("Wildcard", false)?,
            replace: item_doc.bool_or("Replace", true)?,
        };
        if !rule.wildcard && rule.block.is_none() && rule.fluid.is_none() {
            return Err(doc.bad(
                format!("{field}[{index}]"),
                "Block mask entry must have Block, Fluid, or Wildcard",
            ));
        }
        rules.push(rule);
    }
    Ok(rules)
}

fn build_mask_rules(
    doc: &Doc<'_>,
    ctx: &RuntimeContext<'_>,
    rules: &[Rule],
) -> BuildResult<Vec<MaskEntry>> {
    let mut entries: Vec<Option<MaskEntry>> = vec![None; rules.len()];
    let mut head = 0usize;
    let mut tail = rules.len();
    for rule in rules {
        if rule.wildcard {
            if tail < entries.len() {
                let copied: Vec<Option<MaskEntry>> = entries[tail..].to_vec();
                for (offset, value) in copied.into_iter().enumerate() {
                    entries[tail - 1 + offset] = value;
                }
            }
            let last = entries.len() - 1;
            entries[last] = Some(if rule.replace {
                MaskEntry::wildcard_true()
            } else {
                MaskEntry::wildcard_false()
            });
            tail -= 1;
            continue;
        }
        let entry = build_variant_mask_entry(doc, ctx, rule)?;
        entries[head] = Some(entry);
        head += 1;
    }
    Ok(entries
        .into_iter()
        .map(|entry| entry.unwrap_or_else(MaskEntry::default_entry))
        .collect())
}

fn build_variant_mask_entry(
    doc: &Doc<'_>,
    ctx: &RuntimeContext<'_>,
    rule: &Rule,
) -> BuildResult<MaskEntry> {
    let mut resolved: Vec<BlockFluidEntry> = Vec::new();
    let mut fluid_id = 0;
    if let Some(fluid) = &rule.fluid {
        fluid_id = ctx
            .registries
            .fluids
            .index_of(fluid)
            .ok_or_else(|| doc.bad("Fluid", format!("Fluid does not exist: {fluid}")))?;
    }
    if let Some(block) = &rule.block {
        if ctx.registries.blocks.index_of(block).is_none() {
            return Err(doc.bad("Block", format!("Block does not exist: {block}")));
        }
        for block_key in ctx.registries.blocks.sub_keys(block) {
            let Some(index) = ctx.registries.blocks.index_of(&block_key) else {
                return Err(doc.bad("Block", format!("Block does not exist: {block_key}")));
            };
            resolved.push(BlockFluidEntry::new(index, 0, fluid_id));
        }
    } else if rule.fluid.is_some() {
        resolved.push(BlockFluidEntry::new(0, 0, fluid_id));
    } else {
        return Err(doc.bad("Mask", "Mask rule must have Block, Fluid, or Wildcard"));
    }
    let mut entry = MaskEntry::new(false, rule.replace);
    entry.set(ResolvedBlockArray::new(resolved), rule.replace);
    Ok(entry)
}

#[allow(dead_code)]
fn unused_registries(_: &Registries, _: &Map<String, Value>) {}
