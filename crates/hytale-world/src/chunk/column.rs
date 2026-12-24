//! Runtime chunk column.
//!
//! A column owns lazily allocated 32³ sections keyed by arbitrary section Y
//! (negative/outside the legacy range included) plus the column-level tint,
//! environment base values, heightmap and chunk flags. Legacy 0..10 worlds are
//! a compatibility subset of the same model. It is the only place where
//! `worldgen_model::GeneratedChunk` is converted into runtime state.

use std::collections::{BTreeMap, BTreeSet};

use bson::Document;
use hytale_math::chunk_util::{SIZE, SIZE_BLOCKS};

/// Legacy full column height in blocks (10 sections × 32).
const HEIGHT: i32 = SECTION_COUNT as i32 * SIZE;

use worldgen_model::chunk::{GeneratedChunk, ENVIRONMENT_UNKNOWN_ID};
use worldgen_model::registry::Registries;

use crate::chunk::palette::Palette;
use crate::chunk::section::{BlockHealthSection, BlockSection, EnvironmentSection, FluidSection};
use crate::chunk::tint::TintPalette;

/// Number of 32³ sections in a legacy full-height column.
///
/// The runtime model is unbounded (`ChunkColumn::section_ys`); this constant
/// only describes the compatibility range used by legacy `IndexedStorage`
/// saves and the legacy generator buffer.
pub const SECTION_COUNT: usize = 10;
/// Number of column entries (`SIZE * SIZE`).
pub const COLUMN_COUNT: usize = (SIZE * SIZE) as usize;
/// Number of block entries in the legacy full-height generator buffer
/// (`SIZE * SIZE * HEIGHT`).
pub const BLOCK_COUNT: usize = (SIZE * SIZE * HEIGHT) as usize;

/// One section's block, fluid and environment components.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChunkSection {
    /// Block/filler/rotation palettes, ticking and light.
    pub block: BlockSection,
    /// Fluid palette and levels.
    pub fluid: FluidSection,
    /// Vertical environment runs.
    pub environment: EnvironmentSection,
    /// Per-block damage and fragility.
    pub health: BlockHealthSection,
}

/// Chunk flags mirrored from Java's `ChunkFlag`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChunkFlags {
    /// Chunk was newly generated.
    pub newly_generated: bool,
    /// Chunk has a column record on disk.
    pub on_disk: bool,
    /// Chunk came from a pre-split-column format and needs a full rewrite.
    pub needs_format_rewrite: bool,
    /// Chunk has unsaved changes.
    pub needs_saving: bool,
}

/// BSON section component bits tracked for decoded/stored sections.
pub const SECTION_COMPONENT_BLOCK: u8 = 1 << 0;
pub const SECTION_COMPONENT_FLUID: u8 = 1 << 1;
pub const SECTION_COMPONENT_ENVIRONMENT: u8 = 1 << 2;
pub const SECTION_COMPONENT_HEALTH: u8 = 1 << 3;
pub(crate) const SECTION_COMPONENTS_LEGACY: u8 =
    SECTION_COMPONENT_BLOCK | SECTION_COMPONENT_FLUID | SECTION_COMPONENT_ENVIRONMENT;

/// Java `HeightmapColumn.NO_HEIGHT` — no opaque block was found in a column.
pub const NO_HEIGHT: i32 = i32::MIN;

/// Java `TreeHeightmap.CODEC` fields plus in-memory occupancy tracking for one
/// column.
///
/// `top_values` and `collision_tops` are the persisted 32x32 column aggregates.
/// The estimate fields are `BitSet.toLongArray()` words; an empty vector is
/// omitted from BSON just like Java's `BitSet.isEmpty() ? null : ...` getter.
/// Runtime occupancy (`sections`, predictions, pending resolves and install
/// top-move spans) is deliberately excluded from equality: codec round-trips
/// compare the persisted shape while the tree is rebuilt as sections install.
#[derive(Debug, Clone)]
pub struct TreeHeightmap {
    /// Highest opaque block per column (`TopValues`).
    pub top_values: Vec<i32>,
    /// Highest colliding block per column (`CollisionTops`).
    pub collision_tops: Vec<i32>,
    /// Columns with conservative opacity estimates (`EstimatedTops`).
    pub estimated_tops: Vec<i64>,
    /// Columns with conservative collision estimates (`EstimatedCollisionTops`).
    pub estimated_collision_tops: Vec<i64>,
    runtime: TreeRuntime,
}

impl PartialEq for TreeHeightmap {
    fn eq(&self, other: &Self) -> bool {
        self.top_values == other.top_values
            && self.collision_tops == other.collision_tops
            && self.estimated_tops == other.estimated_tops
            && self.estimated_collision_tops == other.estimated_collision_tops
    }
}

impl Eq for TreeHeightmap {}

#[derive(Debug, Clone, Default)]
struct TreeRuntime {
    /// Per-section occupancy planes keyed by section Y. Plane 0 is collision,
    /// plane 1 opacity; each column stores a 32-bit local-Y mask.
    sections: BTreeMap<i32, SectionOcc>,
    unloaded: BTreeSet<i32>,
    predictions: Option<Vec<i32>>,
    pending_resolve: Vec<i64>,
    changed_columns: Vec<i64>,
    install_move_min: Option<i32>,
    install_move_max: Option<i32>,
    install_to_or_from_empty: bool,
    skeleton_loaded: bool,
}

#[derive(Debug, Clone)]
struct SectionOcc {
    collision: Vec<u32>,
    opacity: Vec<u32>,
}

/// A contiguous section-Y range whose opacity top moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectionSpan {
    /// Lowest section Y affected.
    pub from_section: i32,
    /// Highest section Y affected.
    pub to_section: i32,
    /// Whether a top moved to or from [`NO_HEIGHT`].
    pub to_or_from_empty: bool,
}

impl TreeHeightmap {
    /// Create the default all-[`NO_HEIGHT`] tree heightmap.
    pub fn new() -> Self {
        Self {
            top_values: vec![NO_HEIGHT; COLUMN_COUNT],
            collision_tops: vec![NO_HEIGHT; COLUMN_COUNT],
            estimated_tops: Vec::new(),
            estimated_collision_tops: Vec::new(),
            runtime: TreeRuntime {
                skeleton_loaded: true,
                ..TreeRuntime::default()
            },
        }
    }

    /// Build the persisted shape decoded from a BSON `Tree` document.
    ///
    /// The runtime occupancy is empty until sections install; persisted tops
    /// stay authoritative until then.
    pub(crate) fn from_persisted(
        top_values: Vec<i32>,
        collision_tops: Vec<i32>,
        estimated_tops: Vec<i64>,
        estimated_collision_tops: Vec<i64>,
    ) -> Self {
        Self {
            top_values,
            collision_tops,
            estimated_tops,
            estimated_collision_tops,
            runtime: TreeRuntime::default(),
        }
    }

    /// Highest opaque block Y for one column.
    pub fn top(&self, x: i32, z: i32) -> Option<i32> {
        if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) {
            return None;
        }
        self.top_values
            .get(column_index(x, z))
            .copied()
            .filter(|height| *height != NO_HEIGHT)
    }

    /// Raw opacity top (may be [`NO_HEIGHT`]).
    pub fn top_value(&self, x: i32, z: i32) -> i32 {
        if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) {
            return NO_HEIGHT;
        }
        self.top_values
            .get(column_index(x, z))
            .copied()
            .unwrap_or(NO_HEIGHT)
    }

    /// Raw collision top (may be [`NO_HEIGHT`]).
    pub fn collision_top(&self, x: i32, z: i32) -> i32 {
        if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) {
            return NO_HEIGHT;
        }
        self.collision_tops
            .get(column_index(x, z))
            .copied()
            .unwrap_or(NO_HEIGHT)
    }

    /// Whether the column's opacity top is a conservative estimate.
    pub fn is_estimated(&self, x: i32, z: i32) -> bool {
        if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) {
            return false;
        }
        bit_get(&self.estimated_tops, column_index(x, z))
    }

    /// Whether the column's collision top is a conservative estimate.
    pub fn is_collision_estimated(&self, x: i32, z: i32) -> bool {
        if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) {
            return false;
        }
        bit_get(&self.estimated_collision_tops, column_index(x, z))
    }

    /// Directly install one column's top (and estimate bit).
    pub fn set_top(&mut self, x: i32, z: i32, top: i32, estimated: bool) {
        if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) {
            return;
        }
        let column = column_index(x, z);
        let before = self.top_values[column];
        self.top_values[column] = top;
        set_bit(&mut self.estimated_tops, column, estimated);
        if estimated {
            set_bit(&mut self.runtime.pending_resolve, column, true);
        }
        if before != top {
            set_bit(&mut self.runtime.changed_columns, column, true);
        }
    }

    /// Directly install one column's collision top (and estimate bit).
    pub fn set_collision_top(&mut self, x: i32, z: i32, top: i32, estimated: bool) {
        if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) {
            return;
        }
        let column = column_index(x, z);
        self.collision_tops[column] = top;
        set_bit(&mut self.estimated_collision_tops, column, estimated);
    }

    /// Seed worldgen surface predictions (columns whose surface is above the
    /// currently generated range). Predictions are superseded as the section
    /// containing the predicted top is generated/loaded.
    pub fn seed_predictions(&mut self, surface_tops: &[i32]) {
        let mut predictions = vec![NO_HEIGHT; COLUMN_COUNT];
        for (index, value) in surface_tops.iter().copied().take(COLUMN_COUNT).enumerate() {
            predictions[index] = value;
        }
        self.runtime.predictions = Some(predictions);
        for column in 0..COLUMN_COUNT {
            let occupancy = self.resolve_known_top(column, false);
            // A decoded tree has persisted tops but no resident occupancy yet;
            // keep those persisted tops as the conservative base instead of
            // dropping them to NO_HEIGHT.
            let occupancy = if !self.runtime.skeleton_loaded {
                self.top_values[column].max(occupancy)
            } else {
                occupancy
            };
            let prediction = self
                .runtime
                .predictions
                .as_ref()
                .map(|values| values[column])
                .unwrap_or(NO_HEIGHT);
            let top = if prediction > occupancy {
                prediction
            } else {
                occupancy
            };
            self.top_values[column] = top;
            set_bit(&mut self.estimated_tops, column, false);
            set_bit(&mut self.runtime.pending_resolve, column, false);
        }
        self.runtime.skeleton_loaded = true;
    }

    /// Derive one section's occupancy from a `BlockSection` and install it.
    ///
    /// `classifier` returns `(collides, opaque)` for a block id.
    pub fn on_section_generated<F>(
        &mut self,
        section_y: i32,
        section: &BlockSection,
        classifier: F,
    ) -> Option<SectionSpan>
    where
        F: Fn(i32) -> (bool, bool),
    {
        let occ = build_section_occ(section, &classifier);
        self.install_section_occ(section_y, occ)
    }

    /// As [`Self::on_section_generated`] for a disk-loaded section.
    pub fn on_section_loaded<F>(
        &mut self,
        section_y: i32,
        section: &BlockSection,
        classifier: F,
    ) -> Option<SectionSpan>
    where
        F: Fn(i32) -> (bool, bool),
    {
        self.on_section_generated(section_y, section, classifier)
    }

    fn install_section_occ(&mut self, section_y: i32, occ: SectionOcc) -> Option<SectionSpan> {
        self.runtime.sections.insert(section_y, occ);
        self.runtime.unloaded.remove(&section_y);
        if self.runtime.skeleton_loaded {
            self.drop_predictions_in_section(section_y);
        }
        let before = self.top_values.clone();
        let collision_before = self.collision_tops.clone();
        if self.runtime.skeleton_loaded {
            self.recompute_exact();
        } else {
            self.propagate_section(section_y);
            self.runtime.skeleton_loaded = true;
        }
        let mut span: Option<SectionSpan> = None;
        for column in 0..COLUMN_COUNT {
            let old = before[column];
            let new = self.top_values[column];
            if old != new {
                self.note_install_move(old, new);
                let sy_old = if old == NO_HEIGHT {
                    section_y
                } else {
                    old >> 5
                };
                let sy_new = if new == NO_HEIGHT {
                    section_y
                } else {
                    new >> 5
                };
                let (from, to) = (sy_old.min(sy_new), sy_old.max(sy_new));
                let empty = old == NO_HEIGHT || new == NO_HEIGHT;
                span = Some(match span {
                    Some(prev) => SectionSpan {
                        from_section: prev.from_section.min(from),
                        to_section: prev.to_section.max(to),
                        to_or_from_empty: prev.to_or_from_empty || empty,
                    },
                    None => SectionSpan {
                        from_section: from,
                        to_section: to,
                        to_or_from_empty: empty,
                    },
                });
            }
        }
        for (old, new) in collision_before.iter().zip(&self.collision_tops) {
            if old != new {
                let sy_old = if *old == NO_HEIGHT {
                    section_y
                } else {
                    *old >> 5
                };
                let sy_new = if *new == NO_HEIGHT {
                    section_y
                } else {
                    *new >> 5
                };
                let (from, to) = (sy_old.min(sy_new), sy_old.max(sy_new));
                let empty = *old == NO_HEIGHT || *new == NO_HEIGHT;
                span = Some(match span {
                    Some(prev) => SectionSpan {
                        from_section: prev.from_section.min(from),
                        to_section: prev.to_section.max(to),
                        to_or_from_empty: prev.to_or_from_empty || empty,
                    },
                    None => SectionSpan {
                        from_section: from,
                        to_section: to,
                        to_or_from_empty: empty,
                    },
                });
            }
        }
        span
    }

    fn propagate_section(&mut self, section_y: i32) {
        let base = section_y * SIZE;
        let Some(occ) = self.runtime.sections.get(&section_y).cloned() else {
            return;
        };
        for column in 0..COLUMN_COUNT {
            let current = self.top_values[column];
            let local = local_top(occ.opacity.get(column).copied().unwrap_or(0));
            if let Some(local) = local {
                let candidate = base + local;
                if current == NO_HEIGHT
                    || current >> 5 < section_y
                    || (current >> 5 == section_y && current < candidate)
                {
                    self.top_values[column] = candidate;
                    set_bit(&mut self.estimated_tops, column, false);
                    set_bit(&mut self.runtime.pending_resolve, column, false);
                }
            } else if current != NO_HEIGHT && current >> 5 == section_y {
                let next = self.resolve_known_top(column, false);
                self.top_values[column] = next;
                let estimated = !self.runtime.skeleton_loaded && next == NO_HEIGHT;
                set_bit(&mut self.estimated_tops, column, estimated);
                set_bit(&mut self.runtime.pending_resolve, column, estimated);
            }
            let collision_current = self.collision_tops[column];
            let local = local_top(occ.collision.get(column).copied().unwrap_or(0));
            if let Some(local) = local {
                let candidate = base + local;
                if collision_current == NO_HEIGHT
                    || collision_current >> 5 < section_y
                    || (collision_current >> 5 == section_y && collision_current < candidate)
                {
                    self.collision_tops[column] = candidate;
                    set_bit(&mut self.estimated_collision_tops, column, false);
                }
            } else if collision_current != NO_HEIGHT && collision_current >> 5 == section_y {
                let next = self.resolve_known_top(column, true);
                self.collision_tops[column] = next;
                let estimated = !self.runtime.skeleton_loaded && next == NO_HEIGHT;
                set_bit(&mut self.estimated_collision_tops, column, estimated);
            }
        }
    }

    /// Update the two per-block occupancy planes after one block edit.
    ///
    /// Returns the column's opacity top before and after the edit.
    pub fn on_block_changed(
        &mut self,
        section_y: i32,
        x: i32,
        y: i32,
        z: i32,
        collides: bool,
        opaque: bool,
    ) -> (i32, i32) {
        if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) {
            return (NO_HEIGHT, NO_HEIGHT);
        }
        let column = column_index(x, z);
        let bit = 1u32 << (y & (SIZE - 1));
        let occ = self
            .runtime
            .sections
            .entry(section_y)
            .or_insert_with(empty_section_occ);
        let collision = &mut occ.collision[column];
        let before = *collision;
        *collision = if collides {
            *collision | bit
        } else {
            *collision & !bit
        };
        let mut planes_changed = *collision != before;
        let opacity = &mut occ.opacity[column];
        let before = *opacity;
        *opacity = if opaque {
            *opacity | bit
        } else {
            *opacity & !bit
        };
        planes_changed |= *opacity != before;

        let old_top = self.top_values[column];
        if planes_changed {
            let new_top = self.resolve_known_top(column, false);
            let new_collision = self.resolve_known_top(column, true);
            self.top_values[column] = new_top;
            self.collision_tops[column] = new_collision;
            set_bit(&mut self.estimated_tops, column, false);
            set_bit(&mut self.estimated_collision_tops, column, false);
            set_bit(&mut self.runtime.pending_resolve, column, false);
            if old_top != new_top {
                set_bit(&mut self.runtime.changed_columns, column, true);
                self.note_install_move(old_top, new_top);
            }
        } else if bit_get(&self.estimated_tops, column) {
            set_bit(&mut self.runtime.pending_resolve, column, true);
        }
        (old_top, self.top_values[column])
    }

    /// Recompute both aggregate planes from resident section occupancy.
    pub fn recompute_tops(&mut self) {
        let before = self.top_values.clone();
        let collision_before = self.collision_tops.clone();
        self.recompute_exact();
        for column in 0..COLUMN_COUNT {
            if before[column] != self.top_values[column] {
                self.note_install_move(before[column], self.top_values[column]);
            }
            if collision_before[column] != self.collision_tops[column] {
                set_bit(&mut self.runtime.changed_columns, column, true);
            }
        }
    }

    fn recompute_exact(&mut self) {
        for column in 0..COLUMN_COUNT {
            let occupancy_top = self.resolve_known_top(column, false);
            let prediction = self
                .runtime
                .predictions
                .as_ref()
                .map(|values| values[column])
                .unwrap_or(NO_HEIGHT);
            let top = if prediction > occupancy_top {
                prediction
            } else {
                occupancy_top
            };
            self.top_values[column] = top;
            set_bit(&mut self.estimated_tops, column, false);
            set_bit(&mut self.runtime.pending_resolve, column, false);
            self.collision_tops[column] = self.resolve_known_top(column, true);
            set_bit(&mut self.estimated_collision_tops, column, false);
        }
    }

    /// Rebuild the runtime occupancy and tops from all supplied sections.
    pub fn rebuild_from_sections<'a, I, F>(
        &mut self,
        sections: I,
        classifier: F,
    ) -> Option<SectionSpan>
    where
        I: IntoIterator<Item = (i32, &'a BlockSection)>,
        F: Fn(i32) -> (bool, bool),
    {
        let before = self.top_values.clone();
        self.runtime.sections.clear();
        self.runtime.unloaded.clear();
        for (section_y, section) in sections {
            let occ = build_section_occ(section, &classifier);
            self.runtime.sections.insert(section_y, occ);
        }
        self.runtime.skeleton_loaded = true;
        self.recompute_exact();
        let mut span: Option<SectionSpan> = None;
        for column in 0..COLUMN_COUNT {
            let old = before[column];
            let new = self.top_values[column];
            if old != new {
                self.note_install_move(old, new);
                let sy_old = if old == NO_HEIGHT { 0 } else { old >> 5 };
                let sy_new = if new == NO_HEIGHT { 0 } else { new >> 5 };
                let (from, to) = (sy_old.min(sy_new), sy_old.max(sy_new));
                let empty = old == NO_HEIGHT || new == NO_HEIGHT;
                span = Some(match span {
                    Some(prev) => SectionSpan {
                        from_section: prev.from_section.min(from),
                        to_section: prev.to_section.max(to),
                        to_or_from_empty: prev.to_or_from_empty || empty,
                    },
                    None => SectionSpan {
                        from_section: from,
                        to_section: to,
                        to_or_from_empty: empty,
                    },
                });
            }
        }
        span
    }

    /// Mark a section as unloaded. Occupancy knowledge is retained alongside
    /// the persisted aggregates until the section installs again.
    pub fn unload_section(&mut self, section_y: i32) {
        self.runtime.unloaded.insert(section_y);
    }

    /// Whether a section currently holds resident occupancy.
    pub fn has_section(&self, section_y: i32) -> bool {
        self.runtime.sections.contains_key(&section_y)
            && !self.runtime.unloaded.contains(&section_y)
    }

    /// Whether any column has a queued exact resolve.
    pub fn has_pending_resolves(&self) -> bool {
        self.runtime.pending_resolve.iter().any(|word| *word != 0)
    }

    /// Number of columns queued for an exact resolve.
    pub fn pending_resolve_count(&self) -> usize {
        self.runtime
            .pending_resolve
            .iter()
            .map(|word| word.count_ones() as usize)
            .sum()
    }

    /// Columns changed since the last drain.
    pub fn drain_changed_columns(&mut self) -> Vec<usize> {
        fn drain(words: &mut Vec<i64>) -> Vec<usize> {
            let words = std::mem::take(words);
            let mut out = Vec::new();
            for (word_index, word) in words.iter().enumerate() {
                let mut value = *word as u64;
                while value != 0 {
                    let bit = value.trailing_zeros() as usize;
                    out.push(word_index * 64 + bit);
                    value &= value - 1;
                }
            }
            out
        }
        drain(&mut self.runtime.changed_columns)
    }

    /// Drain pending resolve column indexes.
    pub fn drain_pending_resolves(&mut self) -> Vec<usize> {
        let words = std::mem::take(&mut self.runtime.pending_resolve);
        let mut out = Vec::new();
        for (word_index, word) in words.iter().enumerate() {
            let mut value = *word as u64;
            while value != 0 {
                let bit = value.trailing_zeros() as usize;
                out.push(word_index * 64 + bit);
                value &= value - 1;
            }
        }
        out
    }

    /// Queue specific columns for an exact resolve.
    pub fn mark_pending_resolves(&mut self, columns: &[usize]) {
        for &column in columns {
            set_bit(&mut self.runtime.pending_resolve, column, true);
        }
    }

    /// Take and clear the section span moved by section installs.
    pub fn drain_install_top_moves(&mut self) -> Option<SectionSpan> {
        let from = self.runtime.install_move_min.take()?;
        let to = self.runtime.install_move_max.take().unwrap_or(from);
        let to_or_from_empty = std::mem::take(&mut self.runtime.install_to_or_from_empty);
        Some(SectionSpan {
            from_section: from,
            to_section: to,
            to_or_from_empty,
        })
    }

    fn drop_predictions_in_section(&mut self, section_y: i32) {
        let Some(predictions) = self.runtime.predictions.as_mut() else {
            return;
        };
        let mut any_remaining = false;
        for prediction in predictions.iter_mut() {
            if *prediction == NO_HEIGHT {
                continue;
            }
            if *prediction >> 5 == section_y {
                *prediction = NO_HEIGHT;
            } else {
                any_remaining = true;
            }
        }
        if !any_remaining {
            self.runtime.predictions = None;
        }
    }

    fn resolve_known_top(&self, column: usize, collision: bool) -> i32 {
        for (&section_y, occ) in self.runtime.sections.iter().rev() {
            let mask = if collision {
                occ.collision.get(column).copied().unwrap_or(0)
            } else {
                occ.opacity.get(column).copied().unwrap_or(0)
            };
            if let Some(local) = local_top(mask) {
                return section_y * SIZE + local;
            }
        }
        NO_HEIGHT
    }

    fn note_install_move(&mut self, old: i32, new: i32) {
        let sy_old = if old == NO_HEIGHT { 0 } else { old >> 5 };
        let sy_new = if new == NO_HEIGHT { 0 } else { new >> 5 };
        let from = sy_old.min(sy_new);
        let to = sy_old.max(sy_new);
        self.runtime.install_move_min = Some(
            self.runtime
                .install_move_min
                .map_or(from, |value| value.min(from)),
        );
        self.runtime.install_move_max = Some(
            self.runtime
                .install_move_max
                .map_or(to, |value| value.max(to)),
        );
        if old == NO_HEIGHT || new == NO_HEIGHT {
            self.runtime.install_to_or_from_empty = true;
        }
    }

    /// Whether the runtime skeleton is authoritative.
    pub fn is_skeleton_loaded(&self) -> bool {
        self.runtime.skeleton_loaded
    }
}

impl Default for TreeHeightmap {
    fn default() -> Self {
        Self::new()
    }
}

fn empty_section_occ() -> SectionOcc {
    SectionOcc {
        collision: vec![0; COLUMN_COUNT],
        opacity: vec![0; COLUMN_COUNT],
    }
}

fn build_section_occ<F>(section: &BlockSection, classifier: F) -> SectionOcc
where
    F: Fn(i32) -> (bool, bool),
{
    let mut occ = empty_section_occ();
    for local_y in 0..SIZE {
        let bit = 1u32 << local_y;
        for z in 0..SIZE {
            for x in 0..SIZE {
                let block_id = section.get_block(x, local_y, z);
                if block_id == 0 {
                    continue;
                }
                let (collides, opaque) = classifier(block_id);
                let column = column_index(x, z);
                if collides {
                    occ.collision[column] |= bit;
                }
                if opaque {
                    occ.opacity[column] |= bit;
                }
            }
        }
    }
    occ
}

#[inline]
fn local_top(mask: u32) -> Option<i32> {
    if mask == 0 {
        None
    } else {
        Some(31 - mask.leading_zeros() as i32)
    }
}

fn bit_get(words: &[i64], bit: usize) -> bool {
    words
        .get(bit / 64)
        .is_some_and(|word| (*word as u64) & (1u64 << (bit % 64)) != 0)
}

fn set_bit(words: &mut Vec<i64>, bit: usize, value: bool) {
    let word_index = bit / 64;
    if word_index >= words.len() {
        if !value {
            return;
        }
        words.resize(word_index + 1, 0);
    }
    let mask = 1u64 << (bit % 64);
    let word = &mut words[word_index];
    if value {
        *word |= mask as i64;
    } else {
        *word &= !(mask as i64);
    }
    while words.last() == Some(&0) {
        words.pop();
    }
}

/// The persisted heightmap backend of one column.
///
/// The legacy backend stores one `int` per column in memory (`serializeToInts`
/// widens the persisted `short`), so the height can be [`NO_HEIGHT`].
#[derive(Debug, Clone, PartialEq)]
pub enum Heightmap {
    /// Legacy per-column top (Java `LegacyHeightmap`) — highest non-transparent
    /// block y, or [`NO_HEIGHT`].
    Legacy(Vec<i32>),
    /// Cubic tree heightmap (Java `TreeHeightmap`) with the persisted codec fields.
    Tree(TreeHeightmap),
    /// An unsupported heightmap backend document preserved verbatim.
    Raw(Document),
}

impl Default for Heightmap {
    fn default() -> Self {
        Self::Legacy(vec![NO_HEIGHT; COLUMN_COUNT])
    }
}

impl Heightmap {
    /// Java `IHeightmap.serializeToInts()` — one `int` per column in
    /// `z * SIZE + x` order (`ChunkUtil.indexColumn`).
    ///
    /// Both `LegacyHeightmap` and `TreeHeightmap` return their per-column top
    /// array (Tree returns `topValues`); only an unsupported raw backend has no
    /// int form.
    pub fn serialize_to_ints(&self) -> Option<Vec<i32>> {
        match self {
            Self::Legacy(heights) => Some(heights.clone()),
            Self::Tree(tree) => Some(tree.top_values.clone()),
            Self::Raw(_) => None,
        }
    }

    /// One column's height (`NO_HEIGHT` filtered to `None`) or out-of-range.
    pub fn height(&self, x: i32, z: i32) -> Option<i32> {
        if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) {
            return None;
        }
        match self {
            Self::Legacy(heights) => heights
                .get(column_index(x, z))
                .copied()
                .filter(|height| *height != NO_HEIGHT),
            Self::Tree(tree) => tree.top(x, z),
            Self::Raw(_) => None,
        }
    }

    /// Highest colliding block Y (tree backend) or the legacy opacity top.
    pub fn collision_height(&self, x: i32, z: i32) -> Option<i32> {
        if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) {
            return None;
        }
        match self {
            Self::Tree(tree) => {
                let top = tree.collision_top(x, z);
                (top != NO_HEIGHT).then_some(top)
            }
            Self::Legacy(_) | Self::Raw(_) => self.height(x, z),
        }
    }

    /// Seed cubic worldgen surface predictions (no-op on legacy/raw).
    pub fn seed_predictions(&mut self, surface_tops: &[i32]) {
        if let Self::Tree(tree) = self {
            tree.seed_predictions(surface_tops);
        }
    }

    /// Update the cubic tree heightmap after a classified block edit.
    pub fn on_block_changed(
        &mut self,
        section_y: i32,
        x: i32,
        y: i32,
        z: i32,
        collides: bool,
        opaque: bool,
    ) -> Option<(i32, i32)> {
        match self {
            Self::Tree(tree) => Some(tree.on_block_changed(section_y, x, y, z, collides, opaque)),
            Self::Legacy(_) | Self::Raw(_) => None,
        }
    }

    /// Whether this heightmap is the cubic Tree backend.
    pub fn is_tree(&self) -> bool {
        matches!(self, Self::Tree(_))
    }
}

/// A runtime chunk column.
///
/// Sections live in a `BTreeMap` keyed by section Y so cubic columns can hold
/// negative or arbitrarily high sections. `lowest_section_y` /
/// `highest_section_y` track the currently loaded range.
#[derive(Debug, Clone, PartialEq)]
pub struct ChunkColumn {
    index: i64,
    x: i32,
    z: i32,
    sections: BTreeMap<i32, Box<ChunkSection>>,
    tint: TintPalette,
    environment_column: Vec<i32>,
    heightmap: Heightmap,
    flags: ChunkFlags,
    needs_physics: bool,
    /// Original stored BSON root document, kept so opaque column/section
    /// components and unsupported fields round-trip field-faithfully.
    raw_document: Option<Document>,
    /// Legacy root component keys migrated during load; omitted on rewrite.
    migrated_legacy_keys: BTreeSet<String>,
    /// Which typed standard components each section holder materializes.
    section_components: BTreeMap<i32, u8>,
    /// Sections carrying Java `PendingSpawnSection`.
    pending_spawn_sections: BTreeSet<i32>,
}

impl ChunkColumn {
    /// Create an empty column at `(x, z)`.
    pub fn new(x: i32, z: i32) -> Self {
        Self {
            index: hytale_math::chunk_util::index_chunk(x, z),
            x,
            z,
            sections: BTreeMap::new(),
            tint: TintPalette::new(),
            environment_column: vec![ENVIRONMENT_UNKNOWN_ID; COLUMN_COUNT],
            heightmap: Heightmap::default(),
            flags: ChunkFlags::default(),
            needs_physics: true,
            raw_document: None,
            migrated_legacy_keys: BTreeSet::new(),
            section_components: BTreeMap::new(),
            pending_spawn_sections: BTreeSet::new(),
        }
    }

    /// Column x coordinate.
    pub const fn x(&self) -> i32 {
        self.x
    }

    /// Column z coordinate.
    pub const fn z(&self) -> i32 {
        self.z
    }

    /// Packed chunk index.
    pub const fn index(&self) -> i64 {
        self.index
    }

    /// Chunk flags.
    pub const fn flags(&self) -> ChunkFlags {
        self.flags
    }

    /// Mutable chunk flags.
    pub fn flags_mut(&mut self) -> &mut ChunkFlags {
        &mut self.flags
    }

    /// The original stored BSON document, when this column was decoded from
    /// storage, retained for opaque component preservation and read-only
    /// inspection of pending legacy migration.
    pub fn raw_storage_document(&self) -> Option<&Document> {
        self.raw_document.as_ref()
    }

    /// Legacy root component names that migration moved into section
    /// components; the next rewrite omits them.
    pub fn migrated_legacy_keys(&self) -> &BTreeSet<String> {
        &self.migrated_legacy_keys
    }

    /// Attach the original stored BSON document.
    pub(crate) fn set_raw_document(&mut self, document: Document) {
        self.raw_document = Some(document);
    }

    /// Mark a legacy root component as migrated (omitted on rewrite).
    pub(crate) fn mark_legacy_migrated(&mut self, key: &str) {
        self.migrated_legacy_keys.insert(key.to_string());
    }

    /// Which typed components are materialized for a section Y.
    ///
    /// Fresh columns default to the legacy Block/Fluid/Environment set. A
    /// decoded column inherits only the masks recorded by its stored holder.
    pub(crate) fn section_component_mask(&self, section_y: i32) -> u8 {
        self.section_components
            .get(&section_y)
            .copied()
            .unwrap_or_else(|| {
                if self.raw_document.is_some() {
                    0
                } else {
                    SECTION_COMPONENTS_LEGACY
                }
            })
    }

    /// Replace one section's materialized component mask.
    pub(crate) fn set_section_component_mask(&mut self, section_y: i32, mask: u8) {
        if mask == 0 && self.raw_document.is_none() {
            self.section_components
                .insert(section_y, SECTION_COMPONENTS_LEGACY);
        } else {
            self.section_components.insert(section_y, mask);
        }
    }

    /// Clear every decoded section component mask (used before reading sections).
    pub(crate) fn clear_section_component_masks(&mut self) {
        self.section_components.clear();
    }

    /// Mark one typed component present on a decoded/mutated section.
    pub(crate) fn mark_section_component(&mut self, y: i32, mask: u8) {
        let section_y = y >> hytale_math::chunk_util::BITS;
        let current = self
            .section_components
            .get(&section_y)
            .copied()
            .unwrap_or(0);
        self.section_components.insert(section_y, current | mask);
    }

    /// Heightmap.
    pub const fn heightmap(&self) -> &Heightmap {
        &self.heightmap
    }

    /// Mutable heightmap.
    pub fn heightmap_mut(&mut self) -> &mut Heightmap {
        &mut self.heightmap
    }

    /// Replace the heightmap.
    pub fn set_heightmap(&mut self, heightmap: Heightmap) {
        self.heightmap = heightmap;
    }

    /// Section Y containing block Y (floor division by 32).
    #[inline]
    pub const fn section_y_of(y: i32) -> i32 {
        y >> hytale_math::chunk_util::BITS
    }

    /// Section at block coordinate `y`'s section, if allocated.
    pub fn section(&self, y: i32) -> Option<&ChunkSection> {
        self.section_at(Self::section_y_of(y))
    }

    /// Mutable section at block coordinate `y`'s section, if allocated.
    pub fn section_mut(&mut self, y: i32) -> Option<&mut ChunkSection> {
        self.section_at_mut(Self::section_y_of(y))
    }

    /// Section at section Y, if allocated.
    pub fn section_at(&self, section_y: i32) -> Option<&ChunkSection> {
        self.sections.get(&section_y).map(Box::as_ref)
    }

    /// Mutable section at section Y, if allocated.
    pub fn section_at_mut(&mut self, section_y: i32) -> Option<&mut ChunkSection> {
        self.sections.get_mut(&section_y).map(Box::as_mut)
    }

    /// Allocated section Ys in ascending order.
    pub fn section_ys(&self) -> impl Iterator<Item = i32> + '_ {
        self.sections.keys().copied()
    }

    /// Allocated sections in ascending section Y order.
    pub fn sections(&self) -> impl Iterator<Item = &ChunkSection> {
        self.sections.values().map(Box::as_ref)
    }

    /// Mutable allocated sections in ascending section Y order.
    pub fn sections_mut(&mut self) -> impl Iterator<Item = &mut ChunkSection> {
        self.sections.values_mut().map(Box::as_mut)
    }

    /// Allocated sections with their section Y in ascending order.
    pub fn iter_sections(&self) -> impl DoubleEndedIterator<Item = (i32, &ChunkSection)> + '_ {
        self.sections
            .iter()
            .map(|(section_y, section)| (*section_y, section.as_ref()))
    }

    /// Mutable allocated sections with their section Y in ascending order.
    pub fn iter_sections_mut(
        &mut self,
    ) -> impl DoubleEndedIterator<Item = (i32, &mut ChunkSection)> + '_ {
        self.sections
            .iter_mut()
            .map(|(section_y, section)| (*section_y, section.as_mut()))
    }

    /// Lowest loaded section Y, if any.
    pub fn lowest_section_y(&self) -> Option<i32> {
        self.sections.keys().next().copied()
    }

    /// Highest loaded section Y, if any.
    pub fn highest_section_y(&self) -> Option<i32> {
        self.sections.keys().next_back().copied()
    }

    /// Pending-spawn sections.
    pub fn pending_spawn_sections(&self) -> &BTreeSet<i32> {
        &self.pending_spawn_sections
    }

    /// Whether a section still carries `PendingSpawnSection`.
    pub fn has_pending_spawn(&self, section_y: i32) -> bool {
        self.pending_spawn_sections.contains(&section_y)
    }

    /// Mark a section as pending spawn.
    pub fn mark_pending_spawn(&mut self, section_y: i32) {
        self.pending_spawn_sections.insert(section_y);
    }

    /// Clear a section's pending-spawn marker, returning whether it was set.
    pub fn clear_pending_spawn(&mut self, section_y: i32) -> bool {
        self.pending_spawn_sections.remove(&section_y)
    }

    /// Allocate section Y if needed, materializing the standard legacy
    /// components for fresh columns.
    pub fn ensure_section_at(&mut self, section_y: i32) -> &mut ChunkSection {
        let current = self
            .section_components
            .get(&section_y)
            .copied()
            .unwrap_or(0);
        if current == 0 && self.raw_document.is_none() {
            self.section_components
                .insert(section_y, SECTION_COMPONENTS_LEGACY);
        } else if current == 0 {
            self.section_components.insert(section_y, 0);
        }
        self.sections
            .entry(section_y)
            .or_insert_with(|| Box::new(ChunkSection::default()))
    }

    /// Allocate the section containing block coordinate `y` if needed.
    ///
    /// Public allocation materializes the standard section components, matching
    /// the default encoded holder for newly created sections.
    pub fn ensure_section(&mut self, y: i32) -> &mut ChunkSection {
        self.ensure_section_at(Self::section_y_of(y))
    }

    /// Allocate a section Y without changing its stored component mask (decode
    /// path).
    pub(crate) fn ensure_section_at_raw(&mut self, section_y: i32) -> &mut ChunkSection {
        self.sections
            .entry(section_y)
            .or_insert_with(|| Box::new(ChunkSection::default()))
    }

    /// Allocate a section without changing its stored component mask (decode path).
    pub(crate) fn ensure_section_raw(&mut self, y: i32) -> &mut ChunkSection {
        self.ensure_section_at_raw(Self::section_y_of(y))
    }
    /// Replace a section Y with an explicit runtime section without changing
    /// its stored component mask.
    pub(crate) fn set_section_at_raw(&mut self, section_y: i32, section: ChunkSection) {
        self.sections.insert(section_y, Box::new(section));
    }

    /// True when the section holding block coordinate `y` is allocated.
    pub fn has_section(&self, y: i32) -> bool {
        self.sections.contains_key(&Self::section_y_of(y))
    }

    /// True when section Y is allocated.
    pub fn has_section_at(&self, section_y: i32) -> bool {
        self.sections.contains_key(&section_y)
    }

    /// Section Ys that a chunk packet batch should cover.
    ///
    /// Legacy (non-cubic) columns cover the compatibility range 0..10 even for
    /// absent sections, matching CoreServer's `EnsureSection` packet behavior.
    /// Cubic/tree columns send their allocated sections only (including
    /// negative and above-legacy Ys).
    pub fn packet_section_ys(&self) -> Vec<i32> {
        let mut ys: BTreeSet<i32> = self.sections.keys().copied().collect();
        if !self.heightmap.is_tree() {
            for section_y in 0..SECTION_COUNT as i32 {
                ys.insert(section_y);
            }
        }
        ys.into_iter().collect()
    }

    /// Rebuild a cubic Tree heightmap from every allocated section.
    ///
    /// Returns whether the heightmap was a Tree backend. `classifier` maps a
    /// block id to `(collides, opaque)`.
    pub fn rebuild_tree_heightmap<F>(&mut self, classifier: F) -> bool
    where
        F: Fn(i32) -> (bool, bool),
    {
        let Heightmap::Tree(tree) = &mut self.heightmap else {
            return false;
        };
        let sections: Vec<(i32, &BlockSection)> = self
            .sections
            .iter()
            .map(|(section_y, section)| (*section_y, &section.block))
            .collect();
        tree.rebuild_from_sections(sections, classifier);
        true
    }

    /// Update a cubic Tree heightmap after a classified block edit.
    pub fn update_tree_heightmap_block(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        collides: bool,
        opaque: bool,
    ) -> Option<(i32, i32)> {
        let section_y = Self::section_y_of(y);
        self.heightmap
            .on_block_changed(section_y, x, y, z, collides, opaque)
    }

    /// Seed a cubic Tree heightmap's worldgen surface predictions.
    pub fn seed_heightmap_predictions(&mut self, surface_tops: &[i32]) {
        self.heightmap.seed_predictions(surface_tops);
    }

    /// Java `BlockChunk.getTint(int x, int z)`.
    pub fn tint(&self, x: i32, z: i32) -> i32 {
        self.tint.get(x, z)
    }

    /// Java `BlockChunk.setTint(int x, int z, int tint)`.
    pub fn set_tint(&mut self, x: i32, z: i32, tint: i32) {
        if self.tint.get(x, z) != tint {
            self.tint.set(x, z, tint);
            self.flags.needs_saving = true;
        }
    }

    /// The serialized Java `IntBytePalette` form embedded in `SetColumn` and
    /// `SetChunkTintmap`.
    pub fn tint_bytes(&self) -> Vec<u8> {
        self.tint.serialize()
    }

    /// The tint palette.
    pub const fn tint_palette(&self) -> &TintPalette {
        &self.tint
    }

    /// Replace the tint palette (used when loading a stored column).
    pub fn set_tint_palette(&mut self, tint: TintPalette) {
        self.tint = tint;
    }

    /// Java `BlockChunk.needsPhysics`.
    pub const fn needs_physics(&self) -> bool {
        self.needs_physics
    }

    /// Set Java `BlockChunk.needsPhysics`.
    pub fn set_needs_physics(&mut self, needs_physics: bool) {
        self.needs_physics = needs_physics;
    }

    /// Java `BlockChunk.getEnvironmentColumn(int x, int z)` equivalent.
    pub fn environment_column(&self, x: i32, z: i32) -> i32 {
        self.environment_column[column_index(x, z)]
    }

    /// Replace one column environment and clear per-block overrides.
    pub fn set_environment_column(&mut self, x: i32, z: i32, environment: i32) {
        self.environment_column[column_index(x, z)] = environment;
        let section_ys: Vec<i32> = self.sections.keys().copied().collect();
        for section_y in section_ys {
            if let Some(section) = self.sections.get_mut(&section_y) {
                section.environment.set_column(x, z, environment);
            }
            let mask = self
                .section_components
                .get(&section_y)
                .copied()
                .unwrap_or(0);
            self.section_components
                .insert(section_y, mask | SECTION_COMPONENT_ENVIRONMENT);
        }
    }

    /// Java `BlockChunk.getBlock(int x, int y, int z)` / `BlockSection.get`.
    pub fn get_block(&self, x: i32, y: i32, z: i32) -> i32 {
        self.section(y)
            .map(|section| section.block.get_block(x, y & (SIZE - 1), z))
            .unwrap_or(0)
    }

    /// Java `BlockSection.getFiller`.
    pub fn get_filler(&self, x: i32, y: i32, z: i32) -> i32 {
        self.section(y)
            .map(|section| section.block.get_filler_at(x, y & (SIZE - 1), z))
            .unwrap_or(0)
    }

    /// Java `BlockSection.getRotationIndex`.
    pub fn get_rotation(&self, x: i32, y: i32, z: i32) -> i32 {
        self.section(y)
            .map(|section| section.block.get_rotation_index_at(x, y & (SIZE - 1), z))
            .unwrap_or(0)
    }

    /// Set one block; allocates the section on first write.
    pub fn set_block(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        block_id: i32,
        rotation: i32,
        filler: i32,
    ) -> crate::chunk::section::Result<bool> {
        self.mark_section_component(y, SECTION_COMPONENT_BLOCK);
        let section = self.ensure_section_raw(y);
        let changed = section
            .block
            .set_block(x, y & (SIZE - 1), z, block_id, rotation, filler)?;
        if changed {
            section
                .health
                .clear_health(hytale_math::chunk_util::index_block(x, y & (SIZE - 1), z) as u16);
            self.flags.needs_saving = true;
        }
        Ok(changed)
    }

    /// Get a fluid id.
    pub fn get_fluid_id(&self, x: i32, y: i32, z: i32) -> i32 {
        self.section(y)
            .map(|section| section.fluid.get_fluid_id_at(x, y & (SIZE - 1), z))
            .unwrap_or(0)
    }

    /// Get a fluid level.
    pub fn get_fluid_level(&self, x: i32, y: i32, z: i32) -> i8 {
        self.section(y)
            .map(|section| section.fluid.get_fluid_level_at(x, y & (SIZE - 1), z))
            .unwrap_or(0)
    }

    /// Set one fluid; allocates the section on first write.
    pub fn set_fluid(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        fluid_id: i32,
        level: i8,
    ) -> crate::chunk::section::Result<bool> {
        self.mark_section_component(y, SECTION_COMPONENT_FLUID);
        let section = self.ensure_section_raw(y);
        let changed = section
            .fluid
            .set_fluid_at(x, y & (SIZE - 1), z, fluid_id, level)?;
        if changed {
            self.flags.needs_saving = true;
        }
        Ok(changed)
    }

    /// Get the effective environment at a block.
    pub fn get_environment(&self, x: i32, y: i32, z: i32) -> i32 {
        self.section(y)
            .map(|section| section.environment.get(x, y & (SIZE - 1), z))
            .unwrap_or_else(|| self.environment_column(x, z))
    }

    /// Set one block environment; allocates the section on first write.
    pub fn set_environment(&mut self, x: i32, y: i32, z: i32, environment: i32) -> bool {
        self.mark_section_component(y, SECTION_COMPONENT_ENVIRONMENT);
        let section = self.ensure_section_raw(y);
        let changed = section.environment.set(x, y & (SIZE - 1), z, environment);
        if changed {
            self.flags.needs_saving = true;
        }
        changed
    }

    /// Convert a generated chunk into the runtime model.
    ///
    /// Sections are allocated only when they contain block, fluid, environment
    /// or non-default rotation/filler data. Every value present in
    /// `GeneratedChunk` is copied; tint and the environment base columns are
    /// column-level fields.
    ///
    /// The legacy heightmap is left at [`NO_HEIGHT`] because computing it needs
    /// the block opacity assets; use
    /// [`ChunkColumn::from_generated_chunk_with_registries`] when the registries
    /// are available (the packet and storage paths always should be).
    pub fn from_generated_chunk(generated: &GeneratedChunk) -> crate::chunk::section::Result<Self> {
        Self::convert_generated(generated, None)
    }

    /// Convert a generated chunk and compute the Java `LegacyHeightmap`.
    ///
    /// The heightmap is the highest non-transparent block in each column
    /// (Java `HeightmapColumn.onSectionGenerated` fed by
    /// `GetOpacity.FROM_SECTION`): block id 0 and ids missing from the block
    /// registry are transparent.
    pub fn from_generated_chunk_with_registries(
        generated: &GeneratedChunk,
        registries: &Registries,
    ) -> crate::chunk::section::Result<Self> {
        Self::convert_generated(generated, Some(registries))
    }

    fn convert_generated(
        generated: &GeneratedChunk,
        registries: Option<&Registries>,
    ) -> crate::chunk::section::Result<Self> {
        let blocks = generated.blocks();
        let rotations = generated.rotation();
        let fillers = generated.filler();
        let fluids = generated.fluid();
        let levels = generated.fluid_level();
        let environments = generated.environment();
        let tint = generated.tint();
        let environment_column = generated.environment_column();
        if blocks.len() != BLOCK_COUNT
            || rotations.len() != BLOCK_COUNT
            || fillers.len() != BLOCK_COUNT
            || fluids.len() != BLOCK_COUNT
            || levels.len() != BLOCK_COUNT
            || environments.len() != BLOCK_COUNT
        {
            return Err(crate::chunk::section::SectionError::InvalidData(
                "generated chunk block arrays have the wrong length",
            ));
        }
        if tint.len() != COLUMN_COUNT || environment_column.len() != COLUMN_COUNT {
            return Err(crate::chunk::section::SectionError::InvalidData(
                "generated chunk column arrays have the wrong length",
            ));
        }

        let mut column = Self::new(generated.get_x(), generated.get_z());
        column.index = generated.get_index();
        // Java's generator sets the tint in `x`-major, `z`-minor order; the
        // palette's key insertion order is part of the packet bytes.
        for x in 0..SIZE {
            for z in 0..SIZE {
                column.tint.set(x, z, tint[column_index(x, z)]);
            }
        }
        column
            .environment_column
            .copy_from_slice(environment_column);
        column.flags.newly_generated = true;
        if let Some(registries) = registries {
            column.heightmap = Heightmap::Legacy(legacy_heightmap(generated, registries));
        }

        for section_index in 0..SECTION_COUNT {
            let start = section_index * SIZE_BLOCKS as usize;
            let end = start + SIZE_BLOCKS as usize;
            let needs_section = blocks[start..end].iter().any(|value| *value != 0)
                || rotations[start..end].iter().any(|value| *value != 0)
                || fillers[start..end].iter().any(|value| *value != 0)
                || fluids[start..end].iter().any(|value| *value != 0)
                || levels[start..end].iter().any(|value| *value != 0)
                || environments[start..end]
                    .iter()
                    .any(|value| *value != i32::MIN)
                || environment_column
                    .iter()
                    .any(|value| *value != ENVIRONMENT_UNKNOWN_ID);
            if !needs_section {
                continue;
            }
            // Java `GeneratedChunkSection.toChunkSection`: the block palette is
            // built from the run-count map (fastutil iteration order), while
            // filler/rotation palettes keep the internal ids the live
            // generation `set` calls handed out (first-use order).
            let block_palette = Palette::from_generated_ids(&blocks[start..end])?;
            let filler_palette = Palette::from_ids_with_order(
                &fillers[start..end],
                generated.filler_first_use(section_index as i32),
            )?;
            let rotation_palette = Palette::from_ids_with_order(
                &rotations[start..end],
                generated.rotation_first_use(section_index as i32),
            )?;
            let section = column
                .sections
                .entry(section_index as i32)
                .or_insert_with(|| {
                    Box::new(ChunkSection {
                        block: BlockSection::from_palettes(
                            block_palette,
                            filler_palette,
                            rotation_palette,
                        ),
                        ..ChunkSection::default()
                    })
                });

            for index in start..end {
                let local = index - start;
                section
                    .fluid
                    .set_fluid(local, fluids[index], levels[index])?;
            }

            let first_environment = (start..end)
                .map(|index| {
                    let local = index - start;
                    let x = (local & (SIZE as usize - 1)) as i32;
                    let z = ((local >> 5) & (SIZE as usize - 1)) as i32;
                    let y = (local >> 10) as i32;
                    generated.get_environment(x, section_index as i32 * SIZE + y, z)
                })
                .next()
                .unwrap_or(ENVIRONMENT_UNKNOWN_ID);
            section.environment.set_uniform(first_environment);
            for index in start..end {
                let local = index - start;
                let x = (local & (SIZE as usize - 1)) as i32;
                let z = ((local >> 5) & (SIZE as usize - 1)) as i32;
                let y = (local >> 10) as i32;
                let environment = generated.get_environment(x, section_index as i32 * SIZE + y, z);
                if environment != first_environment {
                    section.environment.set(x, y, z, environment);
                }
            }
            column
                .section_components
                .insert(section_index as i32, SECTION_COMPONENTS_LEGACY);
        }
        Ok(column)
    }
}

/// Java `LegacyHeightmap.onSectionGenerated` for every section, collapsed to
/// the equivalent topmost-non-transparent scan per column.
///
/// `GetOpacity.FROM_SECTION` treats block id 0 and ids missing from the block
/// map as `Opacity.Transparent`.
fn legacy_heightmap(generated: &GeneratedChunk, registries: &Registries) -> Vec<i32> {
    let mut heights = vec![NO_HEIGHT; COLUMN_COUNT];
    for z in 0..SIZE {
        for x in 0..SIZE {
            let mut height = NO_HEIGHT;
            for y in (0..HEIGHT).rev() {
                let block_id = generated.get_block(x, y, z);
                if block_id == 0 {
                    continue;
                }
                let opaque = registries
                    .blocks
                    .get(block_id)
                    .is_some_and(|block| !block.opacity.is_transparent());
                if opaque {
                    height = y;
                    break;
                }
            }
            heights[column_index(x, z)] = height;
        }
    }
    heights
}

#[inline]
fn column_index(x: i32, z: i32) -> usize {
    hytale_math::chunk_util::index_column(x, z) as usize
}
