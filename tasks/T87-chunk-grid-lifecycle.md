# T87 — Chunk-grid lifecycle, section save/unload/ticking and generation work

**Status:** proposed (filed session 110)
**Package:** `hytale-world`, `hytale-server`, `worldgen-server` boundary, tests
**Depends on:** T85, T86
**Agent fit:** low/medium

## Goal

Match new CoreServer main-grid chunk lifecycle: per-column/section load state,
arbitrary-section generation/cache/absent tracking/backoff, independent
per-section save/unload/ticking, 3D keep-loaded/pregenerate regions and
WorkPool-backed generation priorities/cancellation.

## Current gaps

- Rust world thread loads/generates whole columns synchronously; fixed chunk map
  and section arrays; no section-level lifecycle, absent markers, failure
  backoff, still-needed gates, 3D keep-loaded/pre-generate regions, section
  ticking count or independent column/section save queues.
- No `GetChunkFlags` equivalents (`NO_LOAD`, `NO_GENERATE`, `SET_TICKING`,
  `BYPASS_LOADED`, `POLL_STILL_NEEDED`, `HIGH_PRIORITY`, `NO_SET_TICKING_SYNC`),
  `StillNeededGate`, `ViewSphere` absent-Y keep-alive, or backoff 1 ms -> 10 s.
- `WorldPregenerateSystem`/`SectionUnloadingSystem`/`SectionTickingSystems`
  behavior is absent (section unload checks 3D keep-loaded region, HOT/COLD
  visibility/timers, needsSaving stops ticking, NOT_LOADED/unload handling).

## Deliverables

- Implement main-grid chunk-store lifecycle: per-column/section load state
  maps, load/save through T84/T85 storage, holder -> legacy split/migrate ->
  section install; `GetChunkFlags`-equivalent API; absent-section recording with
  expiry/keep-alive driven by player view spheres and still-needed gates; failed
  generation backoff 1 ms doubling to 10 s; column unload only when no loaded
  sections/save pending; section save/unload independently for cubic worlds while
  preserving legacy column saving.
- Implement section ticking accounting and unload rules (`HOT` reset,
  `COLD`/keep-loaded/timer behavior, `needsSaving` stops ticking, 3D
  keep-loaded check), `WorldPregenerateSystem` iterative section pre-generation
  over inclusive 3D Box with bounded in-flight work and error logging, and
  kill-plane/arbitrary-Y entity/spawn guards where applicable.
- Integrate generation requests with T86 WorkPool `Chunks` scope and T82
  `GenerationContext` boundary: column/section `WorkItem` result/cancel/finalize,
  `PlayerProximity` priority refresh, still-needed cancellation, scope close on
  world stop, `PendingSpawnSection`/newly-generated handling.
- Tests: section load/unload/tick/save lifecycle, absent no-repeat/keepalive,
  backoff, 3D pregen/keep-loaded bounds, column-not-unloaded-with-section,
  priority/cancel integration; existing world boot/persistence tests green.

## Read first

- Java: `.../universe/world/storage/{ChunkGrid,ChunkStore}.java`,
  `.../storage/component/{SectionTickingSystems,ChunkSavingSystems,ChunkUnloadingSystem,SectionSavingSystem,SectionUnloadingSystem}.java`,
  `.../world/system/WorldPregenerateSystem.java`, `.../work/PlayerProximity.java`,
  `.../world/chunk/{WorldChunk,BlockChunk}.java`,
  `.../chunk/section/{PendingSpawnSection,ChunkSection}.java`,
  `.../storage/{GenerationRequests,StillNeededGate,ViewSphere}.java`
- Rust: `crates/hytale-world/src/{world.rs,chunk/column.rs,chunk/storage.rs}`,
  `crates/hytale-server/src/{world_thread.rs,generation.rs,world_boot.rs,universe_runtime.rs}`

## Acceptance

```sh
cargo test -p hytale-world
cargo test -p hytale-server --lib
./tools/test.sh fast
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Lifecycle tests cover arbitrary Y, absent/backoff/keep-alive, 3D regions,
  per-section save/unload/ticking, WorkPool priority/cancellation.
- Existing world boot/save/reload, chunk stream and persistence tests pass;
  deviates only where documented.

## Notes

- Bounded extra grids are T88; RocksDB provider is T105; world map refresh hooks
  are T89.