# T100 — Crafting batch craft-all, backpack notices and bench feedback

**Status:** proposed (filed session 110)
**Package:** `hytale-world`, `hytale-server`, `hytale-assets`, tests/docs
**Depends on:** T79, T80
**Agent fit:** medium

## Goal

Mirror the new `builtin/Crafting` behavior for landed Rust crafting and bench
seams: instant craft-all batching, overflow limits, backpack notifications/logs,
bench tier-upgrade feedback and chunk-grid container guards.

## Current gaps

- Rust `crates/hytale-server/src/session.rs` `CraftQueue` consumes the entire
  requested quantity up front and grants all outputs after
  `time_seconds * quantity`; Java `CraftingManager.startCrafts` batches instant
  recipes (`timeSeconds <= 0`) up to remaining quantity and
  `getOutputBatchLimit` (int-overflow guard), counts single-input material limit
  and removes inputs once; timed recipes still start one craft at a time.
- New `giveOutput` notifies/logs when outputs go to backpack (quantity detail);
  Rust has no backpack notification path.
- Bench/chunk-grid access now uses stored `ChunkGrid`; container lookup refuses
  non-main grid; `BenchBlock.refreshGrantedAugmentTags` main-grid guard; bench
  tier-upgrade plays sound; `Open*Bench*Interaction` passes grid. Rust bench
  windows exist but lack new guards/feedback.

## Deliverables

- Rework Rust craft queue to match Java semantics: instant batch craft-all with
  overflow cap and input consumption once; timed recipes one craft at a time
  with correct remaining quantity/queue timing/cancel/refund behavior; bench
  timing/queue semantics parity.
- Notify/log backpack output quantity (`server.general.addedToBackpack` as Java
  emits); emit bench tier-upgrade sound event when configured; enforce main-grid
  container/bench lookup and augment-tag guards (coordinate T88 grid API).
- Tests: instant craft-all multiple outputs/overflow/material limits; timed
  multi-craft queue; inputs removed once; cancellation/refund; backpack notify
  detail; bench upgrade sound/guard; existing crafting/bench tests green on
  refreshed pack.

## Read first

- Java: `HytaleServer/builtin/Crafting/src/main/java/com/hypixel/hytale/builtin/crafting/component/CraftingManager.java`,
  `.../interactions/bench/**`, `.../components/BenchBlock.java`,
  `.../Open*Bench*Interaction.java`, crafting packet/asset codecs
- Rust: `crates/hytale-server/src/session.rs` (`CraftQueue`, `begin_craft`,
  `tick_crafts`, `plan_recipe`), `crates/hytale-world/src/crafting.rs`,
  `crates/hytale-world/src/instance.rs`/bench helpers,
  `crates/hytale-assets/src/registry.rs` (recipes)

## Acceptance

```sh
cargo test -p hytale-server -p hytale-world
./tools/test.sh fast
cargo clippy -p hytale-server -p hytale-world --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Instant craft-all yields all outputs in one tick with input removed once and
  respects int-overflow/material limits; timed recipes preserve per-craft
  timing/queue semantics.
- Backpack notification + bench upgrade sound and main-grid guards covered by
  tests; existing bench/transaction tests stay green.

## Notes

- Uses T88 grid identity only for main-grid restriction; no extra-grid crafting.