# T82 — WorldGenerator runtime delta and worldgen golden migration

**Status:** done (session 110; runtime deltas, asset-graph runtime, cubic providers, build-299 worldgen dumpers/fixtures/goldens)
**Package:** `worldgen-hytale`, `worldgen-model`, `worldgen-cli`,
`worldgen-server`, `hytale-server`, `hytale-world`, `tools/java-dumper`, `testdata`, docs
**Depends on:** T81, T85
**Agent fit:** low/medium

## Goal

Match the rewritten `builtin/WorldGenerator` runtime and restore real
worldgen/chunk-generation fixtures for build 299: section generation work,
cave surface height tracking, generator work binding, prefab/asset reload, and
the new asset-backed oracle for worldgen dumpers.

## Current gaps

- New runtime pieces absent in Rust: `CaveSurfaceHeightTracker`, generator work
  binding/`callBound`/metrics integration, prefab key validation/cache behavior,
  asset generator reload/validation diagnostics, `BlockPopulator` fix.
- `IWorldGen.Cubic.generateColumn/generate` return
  `WorkItem<Holder<ChunkStore>>`; `GeneratedColumn` was removed and
  `GenerationContext` provides column component reads and section generation;
  Flat/Void/Dummy/CubicTest now implement Cubic section generation. This spans
  `worldgen-model`, `worldgen-hytale` and T85's section model.
- Old worldgen Java dumpers (`ChunkDumper`, `ChunkPacketDumper`, `StorageDumper`,
  `LoaderDumper`, `Phase2Dumper`) import removed old classes and write
  `Server/World/Default`; `testdata/Default` (12,104 files) is the old layout.
- Worldgen goldens (`testdata/golden/{loader,zoom,climate,chunks}.json`,
  chunks-pkts/render fixtures) are pinned to the old layout/source; worldgen
  Java oracle cannot regenerate them until ported.

## Deliverables

- Port runtime deltas: cave surface height tracker, generator work binding and
  timing collectors (with T86 WorkPool hooks), prefab key validation/cache,
  asset generator reload coordinator, `BlockPopulator`/prefab loading fixes,
  `StagedWorldGenProvider` candidate install/rollback ownership semantics and
  default spawn-provider fallback.
- Adapt column/section generation to T85 interfaces: `WorkItem`-style result
  and cancellation, `GenerationContext` column component reads, per-section
  `BlockSection`/`EnvironmentSection` generation, `PendingSpawnSection` marker
  handling, tint-only column holder and `predictSurfaceTops`; keep Flat/Void/Dummy/
  CubicTest providers working in cubic worlds.
- Port worldgen/storage Java dumpers to the new asset-graph APIs and
  `Server/WorldGen` fixture format; replace `testdata/Default` with a small
  build-299 fixture (or versioned equivalent) and regenerate `loader.json`,
  `zoom.json`, `climate.json`, `chunks.json`, render PNGs and related checks
  with `tools/java-dumper --check`; coordinate chunk-packet/storage goldens with
  T84/T85 owners. Do not hand-edit bytes; record determinism commands/provenance.
- Update `worldgen-cli`/`hytale-server` defaults and docs (`GOLDEN_DATA.md`,
  `PORTING.md`, `ARCHITECTURE.md`, `BENCHMARKS.md` worldgen rows) and tests.

## Read first

- Java: `HytaleServer/builtin/WorldGenerator/src/main/java/com/hypixel/hytale/builtin/worldgen/**`
  (runtime/providers/storage/prefab/cave surface/reload),
  `HytaleServer/CoreServer/.../universe/world/worldgen/{IWorldGen,GenerationContext,WorldGenCompositionException,provider/StagedWorldGenProvider}.java`
- Rust: `crates/worldgen-hytale/src/**`, `crates/worldgen-model/src/**`,
  `crates/worldgen-cli/src/**`, `crates/worldgen-server/src/**`,
  `crates/hytale-server/src/{generation.rs,world_boot.rs}`,
  `crates/hytale-world/src/world.rs`, `tools/java-dumper/run.sh`,
  `tools/java-dumper/src/main/java/com/hypixel/hytale/tools/golden/{ChunkDumper,ChunkPacketDumper,StorageDumper,LoaderDumper,Phase2Dumper}.java`

## Acceptance

```sh
cargo test -p worldgen-hytale -p worldgen-model -p worldgen-cli -p worldgen-server
cargo test -p hytale-world -p hytale-server --lib
./tools/test.sh slow
tools/java-dumper/check.sh  # with ported worldgen dumpers
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

- New Java worldgen dumpers reproduce committed fixtures deterministically;
  old `testdata/Default` path is gone or explicitly versioned.
- Rust generates a small world from `Server/WorldGen` through provider selection,
  section generation, prefab/cave/climate paths and matches regenerated
  fixtures/goldens; generator install/reload/rollback behaves like Java.
- Existing non-worldgen server/world tests and T85 section tests stay green;
  document any intentional deviation.

## Notes

- Split into Java-oracle vs Rust-runtime slices if scope exceeds ~200k tokens.
- Chunk storage/BSON fixtures belong to T84; cubic section/packet fixtures to T85.
- Completed implementation: `CaveSurfaceHeightTracker` + execution/cave hooks;
  `BlockPopulator` static-layer `continue` fix; `ChunkGeneratorExecution.get_height`
  fallback; generator work binding/cache eviction/generating counters; prefab key
  validation/cache reset; `StagedWorldGenProvider` candidate install/epoch/rollback
  and `AssetGeneratorReloadCoordinator`; synthetic Flat/Void/Dummy/CubicTest
  section providers and spawn points/fallbacks; `assets::runtime` build299 graph
  builder matching build-299 chunks (0/9216 columns), loader graph/samples and
  zoom/climate goldens; build-299 Java dumpers and regenerated goldens.
- Fixture migration: old folder fixture and old goldens explicitly versioned
  under `testdata/legacy/build258/{Default,golden}`; small build-299 fixture at
  `testdata/WorldGen/` (Default closure + six worlds + mask PNGs; prefabs from
  `Assets/extracted`). Legacy folder-loader tests still run against the
  versioned fixture/goldens; default CLI/server provider selection runs the
  build-299 asset/synthetic providers.
- Server boot regression fix: spawn search and provider height fitting discard
  temporary generated chunks (`World::discard_chunk`) so the initial view plan,
  load/generate/save counts and persisted region contents stay exact; tests
  editing chunk (0,0) load it explicitly.