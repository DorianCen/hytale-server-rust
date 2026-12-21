# T97 — Block simulation and fluid source-delta parity

**Status:** proposed (filed session 110)
**Package:** `hytale-world`, `hytale-server`, tests/docs
**Depends on:** T80, T85
**Agent fit:** medium

## Goal

Close build-299 block-ticking and fluid deltas: `IsBlockTicking` pause gates,
new fluid ticker footprint/draining/source-generation/break-tag/boundary
settling and fluid save-dirty/view updates.

## Current gaps

- `WorldConfig.is_block_ticking` exists in Rust but `simulation.rs`/`world_thread`
  never gate scheduled/random/fluid/farming ticking on `IsBlockTicking=false`;
  Java `BlockTick`/`RandomTick`/`Farming` use `BlockSection.holdTicking()` and
  skip random ticks (farming reschedules/catches up).
- `builtin/Fluid`: per-section generated neighbour boundary settling
  (`SettleGeneratedBoundaries`, 400 tick limit), bitmask `discoverFluids`,
  save-dirty marking on fluid change, fluid packet grid fields/lighting/world-map
  refresh hook, no chunk-column preload batch; Rust lacks these and notes
  partial-hitbox face coverage/source generation unsupported.
- Fluid ticker rules new in build 299: `FluidTicker.BreakBlockTag` breaks matching
  blocks via environment break event/natural removal; `DefaultFluidTicker.CanGenerateSources`
  generates source after >=2 supporting side neighbours when not falling;
  footprint coverage from block hitboxes for `canFluidFall`/`canPlaceFluidInside`;
  falling fluid drains faster; `setTicking` routing/neighbour section fixes.
- Rust fluid simulation tests are old-pack fixtures; asset fields decode came in
  T80/T99.

## Deliverables

- Port `IsBlockTicking=false` semantics across scheduled ticks, random ticks,
  fluid tickers, farming/pause gates and world-thread dispatch; add tests for
  hold/release tick counters/random skip/resume behavior.
- Implement fluid ticker deltas: `BreakBlockTag` block removal/event path,
  `CanGenerateSources` source creation + particles, partial-hitbox footprint
  coverage for flow/placement/drain, faster falling drain, ticker inheritance/
  disabled-ticker edge fixes, `setTicking` routing.
- Implement generated-boundary settle (max 400 ticks), bitmask fluid discovery,
  save-dirty marking on fluid mutation, packet/lighting/map refresh hooks
  (coordinate T85/T89); remove pre-load batching assumptions.
- Tests with refreshed real pack and deterministic unit cases for source
  generation, break tags, footprint/drain, generated boundaries/discovery/save
  dirty, block-ticking pause; existing fluid/simulation tests green.

## Read first

- Java: `HytaleServer/CoreServer/src/main/java/com/hypixel/hytale/server/core/asset/type/fluid/{FluidTicker,DefaultFluidTicker,FiniteFluidTicker,FireFluidTicker}.java`,
  `HytaleServer/builtin/Fluid/**`,
  `HytaleServer/builtin/{BlockTick,RandomTick,Farming}/**`,
  `.../world/chunk/section/{BlockSection,FluidSection}.java`,
  `.../modules/blockhealth/BlockHealthSystems.java` (grid hooks if relevant)
- Rust: `crates/hytale-world/src/simulation.rs`,
  `crates/hytale-world/src/chunk/{column.rs,section/*}`,
  `crates/hytale-world/src/world_config.rs`,
  `crates/hytale-server/src/{world_thread.rs,mod.rs}`,
  `crates/hytale-world/tests/fluid_simulation.rs`

## Acceptance

```sh
cargo test -p hytale-world -p hytale-server
./tools/test.sh fast
cargo clippy -p hytale-world -p hytale-server --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Pause/resume tick tests prove `IsBlockTicking` gates all affected systems.
- Fluid source generation/break tags/footprint/draining/generated-boundary
  discovery/save-dirty tests pass with refreshed pack; existing fluid tests
  updated/preserved.
- No fluid mutation bypasses dirty save marking or view refresh hooks.

## Notes

- World-map refresh hook coordinates with T89; chunk-grid packet IDs T85.