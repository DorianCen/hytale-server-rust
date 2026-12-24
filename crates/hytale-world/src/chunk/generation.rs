//! Section-generation boundary types for cubic worlds.
//!
//! Mirrors the build-299 CoreServer seams used by `worldgen-hytale` and the
//! chunk-grid lifecycle:
//!
//! * [`CubicWorldGen`] is the Rust counterpart of `IWorldGen.Cubic`
//!   (`generateColumn`, per-section `generate(seed, x, y, z, context)` and
//!   `predictSurfaceTops`). Results carry a cooperative cancellation flag in a
//!   [`WorkItem`] whose result may be absent (Java's `null` chunk/section).
//! * [`GenerationContext`] gives a section generator read access to the owning
//!   column, including known [`ColumnComponent`]s and opaque raw components.
//! * [`ColumnHolder`] is the tint-only column holder produced by
//!   `generateColumn`; [`SectionHolder`] carries one generated section's
//!   components plus the `PendingSpawnSection`/newly-generated markers.
//!
//! The concrete Flat/Void/Dummy/CubicTest providers and the real worldgen
//! implementation live behind this boundary (T82), while the chunk-grid
//! lifecycle consumes it (T87).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use bson::Bson;

use crate::chunk::column::{
    ChunkColumn, ChunkFlags, ChunkSection, Heightmap, TreeHeightmap, COLUMN_COUNT, NO_HEIGHT,
    SECTION_COMPONENTS_LEGACY,
};
use crate::chunk::section::{BlockSection, EnvironmentSection, FluidSection};
use crate::chunk::tint::TintPalette;

/// A cooperative cancellation flag plus optional result, mirroring Java
/// `WorkItem<T>`.
///
/// `completed(value)` is the fast path; `none()` models Java's completed-null
/// result (the generator reports "nothing exists here", e.g. the edge of a
/// generated world). The flag is shared with whoever holds a clone so a queued
/// request can be cancelled while the generator runs.
#[derive(Debug, Clone)]
pub struct WorkItem<T> {
    result: Option<T>,
    cancelled: Arc<AtomicBool>,
}

impl<T> WorkItem<T> {
    /// A synchronously completed work item with a result.
    pub fn completed(value: T) -> Self {
        Self {
            result: Some(value),
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    /// A synchronously completed work item with a null (`None`) result.
    pub fn none() -> Self {
        Self {
            result: None,
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    /// A work item from an optional result.
    pub fn from_option(result: Option<T>) -> Self {
        Self {
            result,
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    /// An already-cancelled work item with no result.
    pub fn cancelled() -> Self {
        Self {
            result: None,
            cancelled: Arc::new(AtomicBool::new(true)),
        }
    }

    /// Whether the item was cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    /// Request cancellation (idempotent; shared across clones).
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    /// The result, when the item completed with one.
    pub fn result(&self) -> Option<&T> {
        self.result.as_ref()
    }

    /// Consume the item and return its result.
    pub fn into_result(self) -> Option<T> {
        self.result
    }
}

impl<T> From<Option<T>> for WorkItem<T> {
    fn from(value: Option<T>) -> Self {
        Self::from_option(value)
    }
}

/// One generated section's components and lifecycle markers, analogous to a
/// `Holder<ChunkStore>` returned by a section generator.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionHolder {
    section: ChunkSection,
    component_mask: u8,
    pending_spawn: bool,
    newly_generated: bool,
}

impl Default for SectionHolder {
    fn default() -> Self {
        Self::empty()
    }
}

impl SectionHolder {
    /// A holder carrying all standard legacy components with an empty section.
    pub fn new(section: ChunkSection) -> Self {
        Self {
            section,
            component_mask: SECTION_COMPONENTS_LEGACY,
            pending_spawn: false,
            newly_generated: false,
        }
    }

    /// An empty holder whose standard section components are materialized.
    pub fn empty() -> Self {
        Self::new(ChunkSection::default())
    }

    /// A holder carrying only the generated block section.
    pub fn from_block_section(block: BlockSection) -> Self {
        Self {
            section: ChunkSection {
                block,
                ..ChunkSection::default()
            },
            component_mask: crate::chunk::column::SECTION_COMPONENT_BLOCK,
            pending_spawn: false,
            newly_generated: false,
        }
    }

    /// A holder with explicit block, fluid and environment components.
    pub fn from_components(
        block: BlockSection,
        fluid: FluidSection,
        environment: EnvironmentSection,
    ) -> Self {
        Self::new(ChunkSection {
            block,
            fluid,
            environment,
            ..ChunkSection::default()
        })
    }

    /// The typed section components.
    pub fn section(&self) -> &ChunkSection {
        &self.section
    }

    /// Mutable typed section components.
    pub fn section_mut(&mut self) -> &mut ChunkSection {
        &mut self.section
    }

    /// Consume the holder and return the typed section.
    pub fn into_section(self) -> ChunkSection {
        self.section
    }

    /// The component presence mask written when installed.
    pub fn component_mask(&self) -> u8 {
        self.component_mask
    }

    /// Replace the component presence mask.
    pub fn with_component_mask(mut self, mask: u8) -> Self {
        self.component_mask = mask;
        self
    }

    /// Set or clear the `PendingSpawnSection` marker.
    pub fn with_pending_spawn(mut self, pending: bool) -> Self {
        self.pending_spawn = pending;
        self
    }

    /// Whether this holder carries `PendingSpawnSection`.
    pub fn pending_spawn(&self) -> bool {
        self.pending_spawn
    }

    /// Mark this holder as freshly generated (sets `ChunkFlag.NEWLY_GENERATED`
    /// and the pending-spawn marker like the cubic generation path).
    pub fn generated(mut self) -> Self {
        self.newly_generated = true;
        self.pending_spawn = true;
        self
    }

    /// Whether the holder came from fresh section generation.
    pub fn newly_generated(&self) -> bool {
        self.newly_generated
    }

    /// Install this holder into `column` at `section_y`.
    ///
    /// Applies the component presence mask, records the pending-spawn marker
    /// and marks the column `newly_generated` for freshly generated holders.
    pub fn install_into(self, column: &mut ChunkColumn, section_y: i32) {
        let mask = if self.component_mask == 0 {
            SECTION_COMPONENTS_LEGACY
        } else {
            self.component_mask
        };
        column.set_section_component_mask(section_y, mask);
        column.set_section_at_raw(section_y, self.section);
        if self.pending_spawn {
            column.mark_pending_spawn(section_y);
        }
        if self.newly_generated {
            column.flags_mut().newly_generated = true;
        }
        column.flags_mut().needs_saving = true;
    }
}

/// A tint-only column holder returned by `IWorldGen.Cubic.generateColumn`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColumnHolder {
    tint: TintPalette,
}

/// Alias matching the Java `GeneratedColumn` seam name.
pub type GeneratedColumn = ColumnHolder;

impl ColumnHolder {
    /// An empty tint holder.
    pub fn new() -> Self {
        Self::default()
    }

    /// A holder wrapping an explicit tint palette.
    pub fn from_tint(tint: TintPalette) -> Self {
        Self { tint }
    }

    /// A holder with one uniform tint color across all columns.
    pub fn uniform_tint(tint: i32) -> Self {
        let mut palette = TintPalette::new();
        for x in 0..32 {
            for z in 0..32 {
                palette.set(x, z, tint);
            }
        }
        Self { tint: palette }
    }

    /// The tint palette.
    pub fn tint(&self) -> &TintPalette {
        &self.tint
    }

    /// Mutable tint palette.
    pub fn tint_mut(&mut self) -> &mut TintPalette {
        &mut self.tint
    }

    /// Consume the holder and return its palette.
    pub fn into_tint(self) -> TintPalette {
        self.tint
    }

    /// Apply the tint to an existing runtime column.
    pub fn apply_to(&self, column: &mut ChunkColumn) {
        column.set_tint_palette(self.tint.clone());
    }

    /// Build a new runtime column from this holder at `(x, z)`.
    pub fn into_column(self, x: i32, z: i32) -> ChunkColumn {
        let mut column = ChunkColumn::new(x, z);
        column.set_tint_palette(self.tint);
        column.flags_mut().newly_generated = true;
        column
    }
}

/// A typed column component readable through [`GenerationContext`].
///
/// Mirrors Java `GenerationContext.getColumnComponent(ComponentType)`: the
/// value is snapshotted for the read, so a concurrent column edit can be
/// observed between reads, never as a torn value.
pub trait ColumnComponent: Sized {
    /// Read the component from `column`, if present.
    fn from_column(column: &ChunkColumn) -> Option<Self>;
}

impl ColumnComponent for TintPalette {
    fn from_column(column: &ChunkColumn) -> Option<Self> {
        Some(column.tint_palette().clone())
    }
}

impl ColumnComponent for ChunkFlags {
    fn from_column(column: &ChunkColumn) -> Option<Self> {
        Some(column.flags())
    }
}

impl ColumnComponent for Heightmap {
    fn from_column(column: &ChunkColumn) -> Option<Self> {
        Some(column.heightmap().clone())
    }
}

impl ColumnComponent for TreeHeightmap {
    fn from_column(column: &ChunkColumn) -> Option<Self> {
        match column.heightmap() {
            Heightmap::Tree(tree) => Some(tree.clone()),
            _ => None,
        }
    }
}

/// Read-only access to the column containing a section being generated.
#[derive(Debug, Clone, Copy)]
pub struct GenerationContext<'a> {
    column: &'a ChunkColumn,
}

impl<'a> GenerationContext<'a> {
    /// Bind a context to the owning column.
    pub fn new(column: &'a ChunkColumn) -> Self {
        Self { column }
    }

    /// The owning column.
    pub fn column(&self) -> &'a ChunkColumn {
        self.column
    }

    /// Read a known typed column component.
    pub fn get_column_component<T: ColumnComponent>(&self) -> Option<T> {
        T::from_column(self.column)
    }

    /// Read an opaque column component document by Java component id.
    pub fn raw_component(&self, component_id: &str) -> Option<&Bson> {
        self.column
            .raw_storage_document()?
            .get_document("Components")
            .ok()?
            .get(component_id)
    }

    /// Run an arbitrary read against the column snapshot.
    pub fn read<T>(&self, read: impl FnOnce(&ChunkColumn) -> T) -> T {
        read(self.column)
    }

    /// Highest opaque block Y in a column (heightmap lookup).
    pub fn height(&self, x: i32, z: i32) -> Option<i32> {
        self.column.heightmap().height(x, z)
    }

    /// Whether a section is marked pending spawn.
    pub fn has_pending_spawn(&self, section_y: i32) -> bool {
        self.column.has_pending_spawn(section_y)
    }
}

/// Rust counterpart of `IWorldGen.Cubic`.
///
/// Implementors produce the column-level holder (tint), per-section holders
/// (which may return [`WorkItem::none`] for an absent section) and surface-top
/// predictions in [`crate::chunk::column::COLUMN_COUNT`] order (missing tops
/// use [`NO_HEIGHT`]).
pub trait CubicWorldGen {
    /// Generate the column-level data (`IWorldGen.Cubic.generateColumn`).
    fn generate_column(&self, seed: i32, index: i64, x: i32, z: i32) -> WorkItem<ColumnHolder>;

    /// Generate one 32³ section (`IWorldGen.Cubic.generate`).
    fn generate_section(
        &self,
        seed: i32,
        x: i32,
        y: i32,
        z: i32,
        context: &GenerationContext<'_>,
    ) -> WorkItem<SectionHolder>;

    /// Predict per-column surface tops in `ChunkUtil.indexColumn` order.
    fn predict_surface_tops(&self, _seed: i32, _chunk_x: i32, _chunk_z: i32) -> Vec<i32> {
        vec![NO_HEIGHT; COLUMN_COUNT]
    }

    /// Shut down generator resources (`IWorldGen.shutdown`).
    fn shutdown(&self) {}
}
