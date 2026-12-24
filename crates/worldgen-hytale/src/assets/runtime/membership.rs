//! Runtime membership views mirroring Java's
//! `WorldGenMembershipView` family: pin/order sorting, dormant memberships,
//! colour claims and unique rules.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::Value;

use crate::assets::documents::{BiomeKind, MembershipReference};
use crate::assets::runtime::common::{composition, parse_hex_color_6, trunc_i32, BuildResult};
use crate::assets::world_gen_assets::WorldGenAssets;

/// Java `WorldGenMembershipView.CANONICAL_KEY_ORDER` (unsigned UTF-8 bytes).
fn canonical_cmp(left: &str, right: &str) -> Ordering {
    left.as_bytes().cmp(right.as_bytes())
}

fn canonical_parent(authored: &str, canonical_parents: &[String]) -> Option<String> {
    for canonical in canonical_parents {
        if canonical == authored {
            return Some(canonical.clone());
        }
    }
    for canonical in canonical_parents {
        if canonical.eq_ignore_ascii_case(authored) {
            return Some(canonical.clone());
        }
    }
    None
}

fn membership_order(document: &Value) -> Option<i32> {
    document
        .get("Order")
        .filter(|value| !value.is_null())
        .and_then(trunc_i32)
}

fn membership_converted_pin(document: &Value) -> bool {
    document
        .get("ConvertedPin")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn membership_seed_index(document: &Value) -> Option<i32> {
    document
        .get("SeedIndex")
        .filter(|value| !value.is_null())
        .and_then(trunc_i32)
}

fn raw_membership_fields(membership: &MembershipReference) -> (Option<i32>, bool, Option<i32>) {
    let order = membership_order(&membership.document);
    let converted_pin = membership_converted_pin(&membership.document);
    let seed_index = membership_seed_index(&membership.document);
    (order, converted_pin, seed_index)
}

/// One resolved placement occurrence in Java `PlacementOccurrence<T>`.
#[derive(Clone, Debug)]
pub(crate) struct PlacementOccurrence {
    pub child_key: String,
    pub document: Value,
    pub order: Option<i32>,
    pub seed_index: Option<i32>,
    pub source_index: usize,
    pub pinned: bool,
}

impl PlacementOccurrence {
    pub fn seed_index_value(&self) -> i32 {
        self.seed_index.unwrap_or(-1)
    }

    pub fn seed_suffix(&self) -> String {
        if self.pinned {
            format!("-{}", self.seed_index_value())
        } else {
            format!(
                ".Member-{}:{}-{}",
                crate::assets::runtime::common::java_length(&self.child_key),
                self.child_key,
                self.source_index
            )
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PlacementIndex {
    occurrences: HashMap<String, Vec<PlacementOccurrence>>,
    invalid: HashMap<String, String>,
}

pub(crate) struct PlacementInput {
    pub child_key: String,
    pub parent: String,
    pub document: Value,
    pub order: Option<i32>,
    pub converted_pin: bool,
    pub seed_index: Option<i32>,
    pub source_index: usize,
}

impl PlacementIndex {
    pub fn build(
        surface: &str,
        parent_keys: &BTreeSet<String>,
        mut inputs: Vec<PlacementInput>,
        warnings: &mut Vec<String>,
    ) -> Self {
        let canonical_parents: Vec<String> = parent_keys.iter().cloned().collect();
        let parent_set: HashSet<&str> = canonical_parents.iter().map(String::as_str).collect();
        inputs.sort_by(|left, right| canonical_cmp(&left.child_key, &right.child_key));

        let mut candidates: BTreeMap<String, Vec<PlacementOccurrence>> = BTreeMap::new();
        for parent in &canonical_parents {
            candidates.insert(parent.clone(), Vec::new());
        }
        for input in inputs {
            let parent = input.parent.as_str();
            if !parent_set.contains(parent) {
                if let Some(canonical) = canonical_parent(parent, &canonical_parents) {
                    warnings.push(format!(
                        "WG-MEMBER-CASE-COLLISION: {surface} key '{parent}' differs only by case from canonical key '{canonical}'. Membership is skipped."
                    ));
                } else {
                    warnings.push(format!(
                        "WG-MEMBER-MISSING-PARENT: {surface} child '{}' references missing parent '{parent}'. Membership is skipped.",
                        input.child_key
                    ));
                }
                continue;
            }
            if input.converted_pin {
                if input.order.is_none()
                    || input.order.unwrap_or(-1) < 0
                    || input.seed_index.is_none()
                    || input.seed_index.unwrap_or(-1) < 0
                {
                    warnings.push(format!(
                        "WG-MEMBER-PIN-INVALID: {surface} child '{}' parent '{parent}' requires nonnegative Order and SeedIndex with ConvertedPin. Membership is skipped.",
                        input.child_key
                    ));
                    continue;
                }
            } else if input.order.is_some() || input.seed_index.is_some() {
                warnings.push(format!(
                    "WG-MEMBER-NATIVE-ORDER: {surface} child '{}' parent '{parent}' sets converter-only Order or SeedIndex without ConvertedPin. Values are ignored and the membership is ordered as native.",
                    input.child_key
                ));
            }
            let pinned = input.converted_pin;
            let occurrence = PlacementOccurrence {
                child_key: input.child_key,
                document: input.document,
                order: input.order,
                seed_index: input.seed_index,
                source_index: input.source_index,
                pinned,
            };
            if let Some(list) = candidates.get_mut(parent) {
                list.push(occurrence);
            }
        }

        let mut occurrences = HashMap::new();
        let mut invalid = HashMap::new();
        for parent in &canonical_parents {
            let mut values = candidates.remove(parent).unwrap_or_default();
            let mut orders: HashMap<i32, usize> = HashMap::new();
            let mut seeds: HashMap<i32, usize> = HashMap::new();
            for (index, value) in values.iter().enumerate() {
                if !value.pinned {
                    continue;
                }
                let order = value.order.unwrap_or(0);
                if let Some(previous) = orders.insert(order, index) {
                    let message = format!(
                        "WG-MEMBER-ORDER-COLLISION: {surface} parent '{parent}' has converter Order {order} on children '{}' and '{}'. The parent collection is invalid.",
                        values[previous].child_key, value.child_key
                    );
                    warnings.push(message.clone());
                    invalid.entry(parent.clone()).or_insert(message);
                }
                let seed = value.seed_index_value();
                if let Some(previous) = seeds.insert(seed, index) {
                    let message = format!(
                        "WG-MEMBER-SEED-COLLISION: {surface} parent '{parent}' has converter SeedIndex {seed} on children '{}' and '{}'. The parent collection is invalid.",
                        values[previous].child_key, value.child_key
                    );
                    warnings.push(message.clone());
                    invalid.entry(parent.clone()).or_insert(message);
                }
            }
            if invalid.contains_key(parent) {
                continue;
            }
            values.sort_by(|left, right| {
                (!left.pinned)
                    .cmp(&(!right.pinned))
                    .then_with(|| {
                        let left_order = if left.pinned {
                            left.order.unwrap_or(0)
                        } else {
                            0
                        };
                        let right_order = if right.pinned {
                            right.order.unwrap_or(0)
                        } else {
                            0
                        };
                        left_order.cmp(&right_order)
                    })
                    .then_with(|| canonical_cmp(&left.child_key, &right.child_key))
                    .then_with(|| left.source_index.cmp(&right.source_index))
            });
            occurrences.insert(parent.clone(), values);
        }
        Self {
            occurrences,
            invalid,
        }
    }

    pub fn get(&self, parent: &str) -> BuildResult<&[PlacementOccurrence]> {
        if let Some(failure) = self.invalid.get(parent) {
            return Err(composition(failure.clone()));
        }
        Ok(self
            .occurrences
            .get(parent)
            .map(Vec::as_slice)
            .unwrap_or(&[]))
    }
}

/// Java `WorldGenMembershipView.BiomeOccurrence`.
#[derive(Clone, Debug)]
pub(crate) struct BiomeOccurrence {
    #[allow(dead_code)]
    pub zone_key: String,
    pub biome_key: String,
    pub pinned: bool,
    #[allow(dead_code)]
    pub converted_order: Option<i32>,
    pub membership_rank: i32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct BiomeCollection {
    pub tile: Vec<BiomeOccurrence>,
    pub custom: Vec<BiomeOccurrence>,
}

static EMPTY_BIOME_COLLECTION: BiomeCollection = BiomeCollection {
    tile: Vec::new(),
    custom: Vec::new(),
};

pub(crate) struct BiomeMembershipView {
    collections: HashMap<String, BiomeCollection>,
    invalid: HashMap<String, String>,
}

impl BiomeMembershipView {
    pub fn build(assets: &WorldGenAssets, warnings: &mut Vec<String>) -> Self {
        let canonical_parents: Vec<String> = assets.zones.keys().cloned().collect();
        let mut candidates: BTreeMap<String, Vec<Candidate>> = BTreeMap::new();
        for parent in &canonical_parents {
            candidates.insert(parent.clone(), Vec::new());
        }

        let children = assets.biomes.iter().collect::<Vec<_>>();
        for (child_key, biome) in children {
            let mut groups: Vec<(String, Vec<&MembershipReference>)> = Vec::new();
            for membership in &biome.zones {
                if let Some((_, list)) = groups
                    .iter_mut()
                    .find(|(parent, _)| parent == &membership.target)
                {
                    list.push(membership);
                } else {
                    groups.push((membership.target.clone(), vec![membership]));
                }
            }
            for (authored_parent, memberships) in groups {
                if memberships.len() > 1 {
                    warnings.push(format!(
                        "WG-MEMBER-DUPLICATE: Biome child '{child_key}' declares parent '{authored_parent}' more than once. All duplicate memberships are skipped."
                    ));
                    continue;
                }
                let Some(canonical) = canonical_parent(&authored_parent, &canonical_parents) else {
                    warnings.push(format!(
                        "WG-MEMBER-MISSING-PARENT: Biome child '{child_key}' references missing parent '{authored_parent}'. Membership is skipped."
                    ));
                    continue;
                };
                if canonical != authored_parent {
                    warnings.push(format!(
                        "WG-MEMBER-CASE-COLLISION: Biome key '{authored_parent}' differs only by case from canonical key '{canonical}'. Membership is skipped."
                    ));
                    continue;
                }
                let membership = memberships[0];
                let order = membership_order(&membership.document);
                let converted_pin = membership_converted_pin(&membership.document);
                if converted_pin {
                    if order.is_none() || order.unwrap_or(-1) < 0 {
                        warnings.push(format!(
                            "WG-MEMBER-PIN-INVALID: Biome child '{child_key}' parent '{authored_parent}' has ConvertedPin without a nonnegative Order. Membership is skipped."
                        ));
                        continue;
                    }
                    candidates
                        .get_mut(&canonical)
                        .expect("canonical parent was inserted")
                        .push(Candidate {
                            child_key: child_key.to_string(),
                            kind: biome.kind,
                            pinned: true,
                            order,
                        });
                    continue;
                }
                if order.is_some() {
                    warnings.push(format!(
                        "WG-MEMBER-NATIVE-ORDER: Biome child '{child_key}' parent '{authored_parent}' sets converter-only Order without ConvertedPin. Order is ignored and the membership is ordered as native."
                    ));
                }
                candidates
                    .get_mut(&canonical)
                    .expect("canonical parent was inserted")
                    .push(Candidate {
                        child_key: child_key.to_string(),
                        kind: biome.kind,
                        pinned: false,
                        order: None,
                    });
            }
        }

        let mut collections = HashMap::new();
        let mut invalid = HashMap::new();
        for parent in &canonical_parents {
            let candidates = candidates.remove(parent).unwrap_or_default();
            let mut pinned_by_order: BTreeMap<i32, Vec<&Candidate>> = BTreeMap::new();
            for candidate in &candidates {
                if candidate.pinned {
                    pinned_by_order
                        .entry(candidate.order.unwrap_or(0))
                        .or_default()
                        .push(candidate);
                }
            }
            let mut failure = None;
            for (order, collisions) in &pinned_by_order {
                if collisions.len() < 2 {
                    continue;
                }
                let mut sorted = collisions.clone();
                sorted.sort_by(|left, right| canonical_cmp(&left.child_key, &right.child_key));
                let message = format!(
                    "WG-MEMBER-ORDER-COLLISION: Biome parent '{parent}' has converter Order {order} on children '{}' and '{}'. The parent collection is invalid.",
                    sorted[0].child_key, sorted[1].child_key
                );
                warnings.push(message.clone());
                if failure.is_none() {
                    failure = Some(message);
                }
            }
            if let Some(failure) = failure {
                invalid.insert(parent.clone(), failure);
                continue;
            }
            let tile = order_biomes(&candidates, BiomeKind::Tile, parent);
            let custom = order_biomes(&candidates, BiomeKind::Custom, parent);
            collections.insert(parent.clone(), BiomeCollection { tile, custom });
        }
        Self {
            collections,
            invalid,
        }
    }

    pub fn biomes(&self, zone_key: &str) -> BuildResult<&BiomeCollection> {
        if let Some(failure) = self.invalid.get(zone_key) {
            return Err(composition(failure.clone()));
        }
        Ok(self
            .collections
            .get(zone_key)
            .unwrap_or(&EMPTY_BIOME_COLLECTION))
    }
}

struct Candidate {
    child_key: String,
    kind: BiomeKind,
    pinned: bool,
    order: Option<i32>,
}

fn order_biomes(candidates: &[Candidate], kind: BiomeKind, parent: &str) -> Vec<BiomeOccurrence> {
    let mut pinned: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| candidate.pinned && candidate.kind == kind)
        .collect();
    pinned.sort_by(|left, right| {
        left.order
            .unwrap_or(0)
            .cmp(&right.order.unwrap_or(0))
            .then_with(|| canonical_cmp(&left.child_key, &right.child_key))
    });
    let mut native: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| !candidate.pinned && candidate.kind == kind)
        .collect();
    native.sort_by(|left, right| canonical_cmp(&left.child_key, &right.child_key));
    let mut ordered = Vec::with_capacity(pinned.len() + native.len());
    ordered.extend(pinned);
    ordered.extend(native);
    ordered
        .into_iter()
        .enumerate()
        .map(|(index, candidate)| BiomeOccurrence {
            zone_key: parent.to_string(),
            biome_key: candidate.child_key.clone(),
            pinned: candidate.pinned,
            converted_order: candidate.order,
            membership_rank: index as i32,
        })
        .collect()
}

/// Java `WorldGenMembershipView.CaveTypeOccurrence`.
#[derive(Clone, Debug)]
pub(crate) struct CaveTypeOccurrence {
    #[allow(dead_code)]
    pub cave_config_key: String,
    pub cave_type_key: String,
    pub pinned: bool,
    #[allow(dead_code)]
    pub converted_order: Option<i32>,
    #[allow(dead_code)]
    pub membership_rank: i32,
}

pub(crate) struct CaveMembershipView {
    collections: HashMap<String, Vec<CaveTypeOccurrence>>,
    invalid: HashMap<String, String>,
    parent_keys: BTreeSet<String>,
}

impl CaveMembershipView {
    pub fn build(assets: &WorldGenAssets, warnings: &mut Vec<String>) -> Self {
        let mut parent_keys_set: BTreeSet<String> = BTreeSet::new();
        for zone in assets.zones.values() {
            if let Some(key) = &zone.cave_config {
                if !key.is_empty() {
                    parent_keys_set.insert(key.clone());
                }
            }
        }
        for cave_type in assets.cave_types.values() {
            for membership in &cave_type.cave_configs {
                if !membership.target.is_empty() {
                    parent_keys_set.insert(membership.target.clone());
                }
            }
        }
        let canonical_parents: Vec<String> = parent_keys_set.iter().cloned().collect();
        let mut candidates: BTreeMap<String, Vec<CaveCandidate>> = BTreeMap::new();
        for parent in &canonical_parents {
            candidates.insert(parent.clone(), Vec::new());
        }

        let children: Vec<(&String, &crate::assets::documents::CaveTypeAsset)> =
            assets.cave_types.iter().collect();
        let mut membership_counts: HashMap<(String, String), usize> = HashMap::new();
        for (child_key, cave_type) in &children {
            for membership in &cave_type.cave_configs {
                *membership_counts
                    .entry(((*child_key).clone(), membership.target.clone()))
                    .or_insert(0) += 1;
            }
        }
        let duplicate_memberships: HashSet<(String, String)> = membership_counts
            .into_iter()
            .filter(|(_, count)| *count > 1)
            .map(|(key, _)| key)
            .collect();
        let mut reported_duplicates: HashSet<(String, String)> = HashSet::new();

        for (child_key, cave_type) in children {
            let mut groups: Vec<(String, Vec<&MembershipReference>)> = Vec::new();
            for membership in &cave_type.cave_configs {
                if let Some((_, list)) = groups
                    .iter_mut()
                    .find(|(parent, _)| parent == &membership.target)
                {
                    list.push(membership);
                } else {
                    groups.push((membership.target.clone(), vec![membership]));
                }
            }
            for (authored_parent, memberships) in groups {
                let membership_key = (child_key.clone(), authored_parent.clone());
                if duplicate_memberships.contains(&membership_key) {
                    if reported_duplicates.insert(membership_key) {
                        warnings.push(format!(
                            "WG-MEMBER-DUPLICATE: CaveType.CaveConfigs child '{child_key}' declares parent '{authored_parent}' more than once. All duplicate memberships are skipped."
                        ));
                    }
                    continue;
                }
                let Some(canonical) = canonical_parent(&authored_parent, &canonical_parents) else {
                    warnings.push(format!(
                        "WG-MEMBER-MISSING-PARENT: CaveType.CaveConfigs child '{child_key}' references missing parent '{authored_parent}'. Membership is skipped."
                    ));
                    continue;
                };
                if canonical != authored_parent {
                    warnings.push(format!(
                        "WG-MEMBER-CASE-COLLISION: CaveType.CaveConfigs key '{authored_parent}' differs only by case from canonical key '{canonical}'. Membership is skipped."
                    ));
                    continue;
                }
                let membership = memberships[0];
                let order = membership_order(&membership.document);
                let converted_pin = membership_converted_pin(&membership.document);
                if converted_pin {
                    if order.is_none() || order.unwrap_or(-1) < 0 {
                        warnings.push(format!(
                            "WG-MEMBER-PIN-INVALID: CaveType.CaveConfigs child '{child_key}' parent '{authored_parent}' has ConvertedPin without a nonnegative Order. Membership is skipped."
                        ));
                        continue;
                    }
                    candidates
                        .get_mut(&canonical)
                        .expect("canonical parent was inserted")
                        .push(CaveCandidate {
                            child_key: child_key.clone(),
                            pinned: true,
                            order,
                        });
                    continue;
                }
                if order.is_some() {
                    warnings.push(format!(
                        "WG-MEMBER-NATIVE-ORDER: CaveType.CaveConfigs child '{child_key}' parent '{authored_parent}' sets converter-only Order without ConvertedPin. Order is ignored and the membership is ordered as native."
                    ));
                }
                candidates
                    .get_mut(&canonical)
                    .expect("canonical parent was inserted")
                    .push(CaveCandidate {
                        child_key: child_key.clone(),
                        pinned: false,
                        order: None,
                    });
            }
        }

        let mut collections = HashMap::new();
        let mut invalid = HashMap::new();
        for parent in &canonical_parents {
            let values = candidates.remove(parent).unwrap_or_default();
            let mut pinned_by_order: BTreeMap<i32, Vec<&CaveCandidate>> = BTreeMap::new();
            for candidate in &values {
                if candidate.pinned {
                    pinned_by_order
                        .entry(candidate.order.unwrap_or(0))
                        .or_default()
                        .push(candidate);
                }
            }
            let mut failure = None;
            for (order, collisions) in &pinned_by_order {
                if collisions.len() < 2 {
                    continue;
                }
                let mut sorted = collisions.clone();
                sorted.sort_by(|left, right| canonical_cmp(&left.child_key, &right.child_key));
                let message = format!(
                    "WG-MEMBER-ORDER-COLLISION: CaveType.CaveConfigs parent '{parent}' has converter Order {order} on children '{}' and '{}'. The parent collection is invalid.",
                    sorted[0].child_key, sorted[1].child_key
                );
                warnings.push(message.clone());
                if failure.is_none() {
                    failure = Some(message);
                }
            }
            if let Some(failure) = failure {
                invalid.insert(parent.clone(), failure);
                continue;
            }
            let mut pinned: Vec<&CaveCandidate> =
                values.iter().filter(|candidate| candidate.pinned).collect();
            pinned.sort_by(|left, right| {
                left.order
                    .unwrap_or(0)
                    .cmp(&right.order.unwrap_or(0))
                    .then_with(|| canonical_cmp(&left.child_key, &right.child_key))
            });
            let mut native: Vec<&CaveCandidate> = values
                .iter()
                .filter(|candidate| !candidate.pinned)
                .collect();
            native.sort_by(|left, right| canonical_cmp(&left.child_key, &right.child_key));
            let mut ordered = Vec::with_capacity(pinned.len() + native.len());
            ordered.extend(pinned);
            ordered.extend(native);
            let occurrences: Vec<CaveTypeOccurrence> = ordered
                .into_iter()
                .enumerate()
                .map(|(index, candidate)| CaveTypeOccurrence {
                    cave_config_key: parent.clone(),
                    cave_type_key: candidate.child_key.clone(),
                    pinned: candidate.pinned,
                    converted_order: candidate.order,
                    membership_rank: index as i32,
                })
                .collect();
            collections.insert(parent.clone(), occurrences);
        }
        Self {
            collections,
            invalid,
            parent_keys: parent_keys_set,
        }
    }

    pub fn cave_types(&self, cave_config_key: &str) -> BuildResult<&[CaveTypeOccurrence]> {
        if let Some(failure) = self.invalid.get(cave_config_key) {
            return Err(composition(failure.clone()));
        }
        Ok(self
            .collections
            .get(cave_config_key)
            .map(Vec::as_slice)
            .unwrap_or(&[]))
    }

    pub fn parent_keys(&self) -> &BTreeSet<String> {
        &self.parent_keys
    }
}

struct CaveCandidate {
    child_key: String,
    pinned: bool,
    order: Option<i32>,
}

// The two Candidate structs above share the same shape but keep distinct
// names in the Java source; keep the cave variant separate for clarity.

/// Java `WorldGenMembershipView.ZoneColorClaim`.
#[derive(Clone, Debug)]
pub(crate) struct ZoneColorClaim {
    pub zone_key: String,
    #[allow(dead_code)]
    pub world_key: String,
    #[allow(dead_code)]
    pub color: String,
    pub rgb: i32,
    pub pinned: bool,
    pub converted_rank: Option<i32>,
    pub source_index: usize,
}

/// Java `WorldGenMembershipView.ZoneUniqueRule`.
#[derive(Clone, Debug)]
pub(crate) struct ZoneUniqueRule {
    pub zone_key: String,
    #[allow(dead_code)]
    pub world_key: String,
    #[allow(dead_code)]
    pub color: String,
    pub rgb: i32,
    #[allow(dead_code)]
    pub parent_colors: Vec<String>,
    pub parent_rgbs: Vec<i32>,
    pub radius: i32,
    pub padding: i32,
    pub pinned: bool,
    pub converted_rank: Option<i32>,
    pub source_index: usize,
}

/// Java `WorldGenMembershipView.ZoneWorldMembership`.
#[derive(Clone, Debug)]
pub(crate) struct ZoneWorldMembership {
    pub zone_key: String,
    pub world_key: String,
    pub pinned: bool,
    pub converted_order: Option<i32>,
    pub colors: Vec<ZoneColorClaim>,
    pub unique_rules: Vec<ZoneUniqueRule>,
    pub source_index: usize,
}

impl ZoneWorldMembership {
    pub fn dormant(&self) -> bool {
        self.colors.is_empty() && self.unique_rules.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ZoneWorldCollection {
    pub zones: Vec<ZoneWorldMembership>,
    pub color_claims: Vec<ZoneColorClaim>,
    pub unique_rules: Vec<ZoneUniqueRule>,
}

pub(crate) struct ZoneMembershipView {
    collections: HashMap<String, ZoneWorldCollection>,
    invalid: HashMap<String, String>,
}

impl ZoneMembershipView {
    pub fn build(assets: &WorldGenAssets, warnings: &mut Vec<String>) -> Self {
        let canonical_parents: Vec<String> = assets.worlds.keys().cloned().collect();
        let mut candidates: BTreeMap<String, Vec<ZoneWorldMembership>> = BTreeMap::new();
        for parent in &canonical_parents {
            candidates.insert(parent.clone(), Vec::new());
        }

        for (zone_key, zone) in &assets.zones {
            for membership in
                resolve_zone_memberships(zone_key, &zone.worlds, &canonical_parents, warnings)
            {
                if let Some(list) = candidates.get_mut(&membership.world_key) {
                    list.push(membership);
                }
            }
        }

        let mut collections = HashMap::new();
        let mut invalid = HashMap::new();
        for world in &canonical_parents {
            let values = candidates.remove(world).unwrap_or_default();
            let mut first_failure = member_collision(world, &values, warnings);
            let mut claims_by_color: BTreeMap<i32, Vec<ZoneColorClaim>> = BTreeMap::new();
            let mut all_rules = Vec::new();
            for candidate in &values {
                for claim in &candidate.colors {
                    claims_by_color
                        .entry(claim.rgb)
                        .or_default()
                        .push(claim.clone());
                }
                all_rules.extend(candidate.unique_rules.iter().cloned());
            }

            let mut ordered_claims = Vec::new();
            for (rgb, mut claims) in claims_by_color {
                let failure = color_collision(world, rgb, &claims, warnings);
                if first_failure.is_none() && failure.is_some() {
                    first_failure = failure;
                }
                claims.sort_by(|left, right| {
                    compare_pins(
                        left.converted_rank,
                        left.pinned,
                        &left.zone_key,
                        left.source_index,
                        right.converted_rank,
                        right.pinned,
                        &right.zone_key,
                        right.source_index,
                    )
                });
                ordered_claims.extend(claims);
            }
            let unique_failure = unique_collision(world, &all_rules, warnings);
            if first_failure.is_none() && unique_failure.is_some() {
                first_failure = unique_failure;
            }
            if let Some(failure) = first_failure {
                invalid.insert(world.clone(), failure);
                continue;
            }
            let mut ordered_zones = values;
            ordered_zones.sort_by(|left, right| {
                compare_pins(
                    left.converted_order,
                    left.pinned,
                    &left.zone_key,
                    left.source_index,
                    right.converted_order,
                    right.pinned,
                    &right.zone_key,
                    right.source_index,
                )
            });
            all_rules.sort_by(|left, right| {
                compare_pins(
                    left.converted_rank,
                    left.pinned,
                    &left.zone_key,
                    left.source_index,
                    right.converted_rank,
                    right.pinned,
                    &right.zone_key,
                    right.source_index,
                )
            });
            collections.insert(
                world.clone(),
                ZoneWorldCollection {
                    zones: ordered_zones,
                    color_claims: ordered_claims,
                    unique_rules: all_rules,
                },
            );
        }
        Self {
            collections,
            invalid,
        }
    }

    fn require_valid(&self, world_key: &str) -> BuildResult<()> {
        if let Some(failure) = self.invalid.get(world_key) {
            return Err(composition(failure.clone()));
        }
        Ok(())
    }

    pub fn zones(&self, world_key: &str) -> BuildResult<&[ZoneWorldMembership]> {
        self.require_valid(world_key)?;
        Ok(self
            .collections
            .get(world_key)
            .map(|collection| collection.zones.as_slice())
            .unwrap_or(&[]))
    }

    pub fn color_claims(&self, world_key: &str) -> BuildResult<&[ZoneColorClaim]> {
        self.require_valid(world_key)?;
        Ok(self
            .collections
            .get(world_key)
            .map(|collection| collection.color_claims.as_slice())
            .unwrap_or(&[]))
    }

    pub fn unique_rules(&self, world_key: &str) -> BuildResult<&[ZoneUniqueRule]> {
        self.require_valid(world_key)?;
        Ok(self
            .collections
            .get(world_key)
            .map(|collection| collection.unique_rules.as_slice())
            .unwrap_or(&[]))
    }
}

#[allow(clippy::too_many_arguments)]
fn compare_pins(
    left_pin: Option<i32>,
    left_converted: bool,
    left_key: &str,
    left_index: usize,
    right_pin: Option<i32>,
    right_converted: bool,
    right_key: &str,
    right_index: usize,
) -> Ordering {
    if left_converted != right_converted {
        return if left_converted {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    if left_converted {
        let pin = left_pin.unwrap_or(0).cmp(&right_pin.unwrap_or(0));
        if pin != Ordering::Equal {
            return pin;
        }
    }
    let key = canonical_cmp(left_key, right_key);
    if key != Ordering::Equal {
        return key;
    }
    left_index.cmp(&right_index)
}

fn parse_zone_color(value: Option<&Value>) -> Option<(i32, String)> {
    let Value::String(raw) = value? else {
        return None;
    };
    parse_hex_color_6(raw)
}

fn color_raw_text(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "null".to_string(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

fn invalid_color_warning(
    zone_key: &str,
    world: &str,
    field: &str,
    value: Option<&Value>,
) -> String {
    format!(
        "WG-COLOR-INVALID: Zone '{zone_key}' world '{world}' field '{field}' has invalid six-digit color '{}'. Containing row is skipped.",
        color_raw_text(value)
    )
}

struct PinClassification {
    value: Option<i32>,
    converted_pin: bool,
}

fn classify_pin(
    value: Option<i32>,
    converted_pin: bool,
    native_warning: &str,
    invalid_warning: &str,
    warnings: &mut Vec<String>,
) -> Option<PinClassification> {
    if !converted_pin {
        if value.is_some() {
            warnings.push(native_warning.to_string());
        }
        return Some(PinClassification {
            value: None,
            converted_pin: false,
        });
    }
    if value.is_none_or(|value| value < 0) {
        warnings.push(invalid_warning.to_string());
        return None;
    }
    Some(PinClassification {
        value,
        converted_pin: true,
    })
}

fn resolve_zone_memberships(
    zone_key: &str,
    memberships: &[MembershipReference],
    canonical_parents: &[String],
    warnings: &mut Vec<String>,
) -> Vec<ZoneWorldMembership> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for membership in memberships {
        if let Some(world) = membership.document.get("World").and_then(Value::as_str) {
            *counts.entry(world.to_string()).or_insert(0) += 1;
        }
    }
    let duplicates: HashSet<String> = counts
        .into_iter()
        .filter(|(_, count)| *count > 1)
        .map(|(world, _)| world)
        .collect();
    let mut reported_duplicates: HashSet<String> = HashSet::new();
    let mut resolved = Vec::new();
    for (source_index, membership) in memberships.iter().enumerate() {
        let authored_world = membership
            .document
            .get("World")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        if let Some(world) = &authored_world {
            if duplicates.contains(world) {
                if reported_duplicates.insert(world.clone()) {
                    warnings.push(format!(
                        "WG-MEMBER-DUPLICATE: Zone child '{zone_key}' declares parent '{world}' more than once. All duplicate memberships are skipped."
                    ));
                }
                continue;
            }
        }
        let lookup_key = authored_world.as_deref().unwrap_or("");
        let Some(canonical_world) = canonical_parent(lookup_key, canonical_parents) else {
            warnings.push(format!(
                "WG-MEMBER-MISSING-PARENT: Zone child '{zone_key}' references missing parent '{lookup_key}'. Membership is skipped."
            ));
            continue;
        };
        if canonical_world != lookup_key {
            warnings.push(format!(
                "WG-MEMBER-CASE-COLLISION: Zone key '{lookup_key}' differs only by case from canonical key '{canonical_world}'. Membership is skipped."
            ));
            continue;
        }
        let order_value = membership_order(&membership.document);
        let converted_pin = membership_converted_pin(&membership.document);
        let native_warning = format!(
            "WG-MEMBER-NATIVE-ORDER: Zone child '{zone_key}' parent '{canonical_world}' sets converter-only Order without ConvertedPin. Order is ignored and the membership is ordered as native."
        );
        let invalid_warning = format!(
            "WG-MEMBER-PIN-INVALID: Zone child '{zone_key}' parent '{canonical_world}' has ConvertedPin without a nonnegative Order. Membership is skipped."
        );
        let Some(order) = classify_pin(
            order_value,
            converted_pin,
            &native_warning,
            &invalid_warning,
            warnings,
        ) else {
            continue;
        };
        let Some(colors) = resolve_colors(
            zone_key,
            &canonical_world,
            membership.document.get("Colors"),
            warnings,
        ) else {
            continue;
        };
        let rules = resolve_unique_rules(
            zone_key,
            &canonical_world,
            membership.document.get("UniqueZones"),
            warnings,
        );
        resolved.push(ZoneWorldMembership {
            zone_key: zone_key.to_string(),
            world_key: canonical_world,
            pinned: order.converted_pin,
            converted_order: order.value,
            colors,
            unique_rules: rules,
            source_index,
        });
    }
    resolved
}

fn resolve_colors(
    zone_key: &str,
    world: &str,
    values: Option<&Value>,
    warnings: &mut Vec<String>,
) -> Option<Vec<ZoneColorClaim>> {
    let Some(array) = values.and_then(Value::as_array) else {
        return Some(Vec::new());
    };
    let mut parsed: Vec<Option<(i32, String)>> = vec![None; array.len()];
    let mut counts: Vec<(i32, usize)> = Vec::new();
    for (index, value) in array.iter().enumerate() {
        if value.get("Color").is_none() && value.is_null() {
            continue;
        }
        let raw = value.get("Color");
        let Some(parsed_color) = parse_zone_color(raw) else {
            warnings.push(invalid_color_warning(
                zone_key,
                world,
                &format!("Colors[{index}].Color"),
                raw,
            ));
            continue;
        };
        parsed[index] = Some(parsed_color.clone());
        if let Some((_, count)) = counts.iter_mut().find(|(rgb, _)| *rgb == parsed_color.0) {
            *count += 1;
        } else {
            counts.push((parsed_color.0, 1));
        }
    }
    let mut duplicate = false;
    for (rgb, count) in &counts {
        if *count < 2 {
            continue;
        }
        duplicate = true;
        warnings.push(format!(
            "WG-COLOR-DUPLICATE: World '{world}' zone '{zone_key}' claims color '{}' more than once. The membership is skipped.",
            crate::assets::runtime::common::normalize_color_text(*rgb)
        ));
    }
    if duplicate {
        return None;
    }
    let mut claims = Vec::new();
    for (index, value) in array.iter().enumerate() {
        let Some((rgb, text)) = parsed[index].clone() else {
            continue;
        };
        let rank_value = value
            .get("Rank")
            .filter(|v| !v.is_null())
            .and_then(trunc_i32);
        let converted_pin = value
            .get("ConvertedPin")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let native_warning = format!(
            "WG-COLOR-NATIVE-RANK: Zone '{zone_key}' world '{world}' color '{text}' sets converter-only Rank without ConvertedPin. Rank is ignored and the claim is ordered as native."
        );
        let invalid_warning = format!(
            "WG-COLOR-PIN-INVALID: Zone '{zone_key}' world '{world}' color '{text}' has ConvertedPin without a nonnegative Rank. Claim is skipped."
        );
        let Some(rank) = classify_pin(
            rank_value,
            converted_pin,
            &native_warning,
            &invalid_warning,
            warnings,
        ) else {
            continue;
        };
        claims.push(ZoneColorClaim {
            zone_key: zone_key.to_string(),
            world_key: world.to_string(),
            color: text,
            rgb,
            pinned: rank.converted_pin,
            converted_rank: rank.value,
            source_index: index,
        });
    }
    Some(claims)
}

fn resolve_unique_rules(
    zone_key: &str,
    world: &str,
    values: Option<&Value>,
    warnings: &mut Vec<String>,
) -> Vec<ZoneUniqueRule> {
    let Some(array) = values.and_then(Value::as_array) else {
        return Vec::new();
    };
    struct ParsedRule {
        color: (i32, String),
        parents: Vec<(i32, String)>,
    }
    #[derive(PartialEq, Eq)]
    struct UniqueIdentity {
        rgb: i32,
        parent_rgbs: Vec<i32>,
        radius: i32,
        padding: i32,
    }
    let mut parsed: Vec<Option<ParsedRule>> = Vec::with_capacity(array.len());
    let mut occurrences: Vec<(UniqueIdentity, Vec<usize>)> = Vec::new();
    for (index, value) in array.iter().enumerate() {
        if value.is_null() {
            parsed.push(None);
            continue;
        }
        let raw_color = value.get("Color");
        let Some(color) = parse_zone_color(raw_color) else {
            warnings.push(invalid_color_warning(
                zone_key,
                world,
                &format!("UniqueZones[{index}].Color"),
                raw_color,
            ));
            parsed.push(None);
            continue;
        };
        let mut parents = Vec::new();
        let mut valid = true;
        if let Some(parent_values) = value.get("ParentColors").and_then(Value::as_array) {
            for (j, raw_parent) in parent_values.iter().enumerate() {
                let Some(parent) = parse_zone_color(Some(raw_parent)) else {
                    warnings.push(invalid_color_warning(
                        zone_key,
                        world,
                        &format!("UniqueZones[{index}].ParentColors[{j}]"),
                        Some(raw_parent),
                    ));
                    valid = false;
                    break;
                };
                parents.push(parent);
            }
        }
        if !valid {
            parsed.push(None);
            continue;
        }
        let radius = value
            .get("Radius")
            .filter(|v| !v.is_null())
            .and_then(trunc_i32)
            .unwrap_or(1);
        let padding = value
            .get("Padding")
            .filter(|v| !v.is_null())
            .and_then(trunc_i32)
            .unwrap_or(0);
        let identity = UniqueIdentity {
            rgb: color.0,
            parent_rgbs: parents.iter().map(|parent| parent.0).collect(),
            radius,
            padding,
        };
        if let Some((_, indexes)) = occurrences
            .iter_mut()
            .find(|(existing, _)| *existing == identity)
        {
            indexes.push(index);
        } else {
            occurrences.push((identity, vec![index]));
        }
        parsed.push(Some(ParsedRule { color, parents }));
    }

    let mut duplicates = HashSet::new();
    for (_, indexes) in &occurrences {
        if indexes.len() < 2 {
            continue;
        }
        for index in indexes {
            duplicates.insert(*index);
        }
        warnings.push(format!(
            "WG-UNIQUE-DUPLICATE: Zone '{zone_key}' world '{world}' repeats the same unique-placement rule. All exact duplicates are skipped."
        ));
    }

    let mut rules = Vec::new();
    for (index, value) in array.iter().enumerate() {
        let Some(rule) = parsed[index].as_ref() else {
            continue;
        };
        if duplicates.contains(&index) || value.is_null() {
            continue;
        }
        let rank_value = value
            .get("Rank")
            .filter(|v| !v.is_null())
            .and_then(trunc_i32);
        let converted_pin = value
            .get("ConvertedPin")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let native_warning = format!(
            "WG-UNIQUE-NATIVE-RANK: Zone '{zone_key}' world '{world}' unique rule {index} sets converter-only Rank without ConvertedPin. Rank is ignored and the rule is ordered as native."
        );
        let invalid_warning = format!(
            "WG-UNIQUE-PIN-INVALID: Zone '{zone_key}' world '{world}' unique rule {index} has ConvertedPin without a nonnegative Rank. Rule is skipped."
        );
        let Some(rank) = classify_pin(
            rank_value,
            converted_pin,
            &native_warning,
            &invalid_warning,
            warnings,
        ) else {
            continue;
        };
        let radius = value
            .get("Radius")
            .filter(|v| !v.is_null())
            .and_then(trunc_i32)
            .unwrap_or(1);
        let padding = value
            .get("Padding")
            .filter(|v| !v.is_null())
            .and_then(trunc_i32)
            .unwrap_or(0);
        rules.push(ZoneUniqueRule {
            zone_key: zone_key.to_string(),
            world_key: world.to_string(),
            color: rule.color.1.clone(),
            rgb: rule.color.0,
            parent_colors: rule.parents.iter().map(|p| p.1.clone()).collect(),
            parent_rgbs: rule.parents.iter().map(|p| p.0).collect(),
            radius,
            padding,
            pinned: rank.converted_pin,
            converted_rank: rank.value,
            source_index: index,
        });
    }
    rules
}

fn member_collision(
    world: &str,
    memberships: &[ZoneWorldMembership],
    warnings: &mut Vec<String>,
) -> Option<String> {
    let mut pins: BTreeMap<i32, Vec<&ZoneWorldMembership>> = BTreeMap::new();
    for membership in memberships {
        if membership.pinned {
            pins.entry(membership.converted_order.unwrap_or(0))
                .or_default()
                .push(membership);
        }
    }
    let mut first_failure = None;
    for (order, collisions) in pins {
        if collisions.len() < 2 {
            continue;
        }
        let mut sorted = collisions;
        sorted.sort_by(|left, right| canonical_cmp(&left.zone_key, &right.zone_key));
        let message = format!(
            "WG-MEMBER-ORDER-COLLISION: Zone parent '{world}' has converter Order {order} on children '{}' and '{}'. The parent collection is invalid.",
            sorted[0].zone_key, sorted[1].zone_key
        );
        warnings.push(message.clone());
        if first_failure.is_none() {
            first_failure = Some(message);
        }
    }
    first_failure
}

fn color_collision(
    world: &str,
    rgb: i32,
    claims: &[ZoneColorClaim],
    warnings: &mut Vec<String>,
) -> Option<String> {
    let mut pins: BTreeMap<i32, Vec<&ZoneColorClaim>> = BTreeMap::new();
    for claim in claims {
        if claim.pinned {
            pins.entry(claim.converted_rank.unwrap_or(0))
                .or_default()
                .push(claim);
        }
    }
    let mut first_failure = None;
    for (rank, collisions) in pins {
        if collisions.len() < 2 {
            continue;
        }
        let mut sorted = collisions;
        sorted.sort_by(|left, right| canonical_cmp(&left.zone_key, &right.zone_key));
        let message = format!(
            "WG-COLOR-RANK-COLLISION: World '{world}' color '{}' has converter Rank {rank} on zones '{}' and '{}'. The color mapping is invalid.",
            crate::assets::runtime::common::normalize_color_text(rgb),
            sorted[0].zone_key,
            sorted[1].zone_key
        );
        warnings.push(message.clone());
        if first_failure.is_none() {
            first_failure = Some(message);
        }
    }
    first_failure
}

fn unique_collision(
    world: &str,
    rules: &[ZoneUniqueRule],
    warnings: &mut Vec<String>,
) -> Option<String> {
    let mut pins: BTreeMap<i32, Vec<&ZoneUniqueRule>> = BTreeMap::new();
    for rule in rules {
        if rule.pinned {
            pins.entry(rule.converted_rank.unwrap_or(0))
                .or_default()
                .push(rule);
        }
    }
    let mut first_failure = None;
    for (rank, collisions) in pins {
        if collisions.len() < 2 {
            continue;
        }
        let mut sorted = collisions;
        sorted.sort_by(|left, right| {
            compare_pins(
                left.converted_rank,
                left.pinned,
                &left.zone_key,
                left.source_index,
                right.converted_rank,
                right.pinned,
                &right.zone_key,
                right.source_index,
            )
        });
        let message = format!(
            "WG-UNIQUE-RANK-COLLISION: World '{world}' has converter unique-rule Rank {rank} on '{}' and '{}'. The unique-rule sequence is invalid.",
            sorted[0].zone_key, sorted[1].zone_key
        );
        warnings.push(message.clone());
        if first_failure.is_none() {
            first_failure = Some(message);
        }
    }
    first_failure
}

/// All membership views of one world build.
pub(crate) struct Memberships {
    pub biomes: BiomeMembershipView,
    pub caves: CaveMembershipView,
    pub zones: ZoneMembershipView,
    pub covers: PlacementIndex,
    pub prefab_patterns: PlacementIndex,
    pub unique_prefabs: PlacementIndex,
    pub static_layers: PlacementIndex,
    pub dynamic_layers: PlacementIndex,
    #[allow(dead_code)]
    pub warnings: Vec<String>,
}

impl Memberships {
    pub fn build(assets: &WorldGenAssets) -> Self {
        let mut warnings = Vec::new();
        let biomes = BiomeMembershipView::build(assets, &mut warnings);
        let caves = CaveMembershipView::build(assets, &mut warnings);
        let zones = ZoneMembershipView::build(assets, &mut warnings);

        let biome_keys: BTreeSet<String> = assets.biomes.keys().cloned().collect();
        let zone_keys: BTreeSet<String> = assets.zones.keys().cloned().collect();

        let covers = PlacementIndex::build(
            "Cover.Biomes",
            &biome_keys,
            collect_placement_inputs(assets.covers.iter(), |cover| &cover.biomes),
            &mut warnings,
        );
        let prefab_patterns = PlacementIndex::build(
            "PrefabPattern.Biomes",
            &biome_keys,
            collect_placement_inputs(assets.prefab_patterns.iter(), |pattern| &pattern.biomes),
            &mut warnings,
        );
        let unique_prefabs = PlacementIndex::build(
            "UniquePrefab.Zones",
            &zone_keys,
            collect_placement_inputs(assets.unique_prefabs.iter(), |unique| &unique.zones),
            &mut warnings,
        );

        let mut static_inputs = Vec::new();
        let mut dynamic_inputs = Vec::new();
        for (key, layer) in &assets.layers {
            match layer.kind {
                crate::assets::documents::LayerKind::Static => {
                    append_placement_inputs(key, &layer.biomes, &mut static_inputs);
                }
                crate::assets::documents::LayerKind::Dynamic => {
                    append_placement_inputs(key, &layer.biomes, &mut dynamic_inputs);
                }
            }
        }
        let static_layers = PlacementIndex::build(
            "Layer.Static.Biomes",
            &biome_keys,
            static_inputs,
            &mut warnings,
        );
        let dynamic_layers = PlacementIndex::build(
            "Layer.Dynamic.Biomes",
            &biome_keys,
            dynamic_inputs,
            &mut warnings,
        );

        Self {
            biomes,
            caves,
            zones,
            covers,
            prefab_patterns,
            unique_prefabs,
            static_layers,
            dynamic_layers,
            warnings,
        }
    }
}

fn collect_placement_inputs<'a, T, F>(
    iter: impl Iterator<Item = (&'a String, &'a T)>,
    memberships: F,
) -> Vec<PlacementInput>
where
    T: 'a,
    F: Fn(&'a T) -> &'a Vec<MembershipReference>,
{
    let mut inputs = Vec::new();
    for (key, asset) in iter {
        append_placement_inputs(key, memberships(asset), &mut inputs);
    }
    inputs
}

fn append_placement_inputs(
    child_key: &str,
    memberships: &[MembershipReference],
    out: &mut Vec<PlacementInput>,
) {
    for (source_index, membership) in memberships.iter().enumerate() {
        let (order, converted_pin, seed_index) = raw_membership_fields(membership);
        out.push(PlacementInput {
            child_key: child_key.to_string(),
            parent: membership.target.clone(),
            document: membership.document.clone(),
            order,
            converted_pin,
            seed_index,
            source_index,
        });
    }
}
