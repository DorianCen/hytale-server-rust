# T85 — Cubic section model, Tree heightmap runtime and chunk-grid wire IDs

**Status:** done (session 112)
**Package:** `hytale-world`, `hytale-server`, `hytale-math`, `hytale-protocol`
(coordinate), `testdata/golden/server/chunks-pkts`, docs
**Depends on:** T79, T84
**Agent fit:** low/medium

## Goal

Replace the fixed 10-section column model with arbitrary-Y cubic section storage
and runtime support, add Tree heightmap runtime representation, and propagate
the new main chunk-grid network ID/fields through world/chunk packets.

## Current gaps

- `ChunkColumn` is `[Option<Box<ChunkSection>>; 10]` with fixed `SECTION_COUNT=10`
  and `section_index` 0..9; block/fluid/environment/simulation/stream/storage
  and heightmap code assumes Y 0..320. `Heightmap::Tree` is a placeholder and
  `Tree` codec is rejected.
- Build-299 packets add required `chunkGridNetworkId` to 20 chunk/block/height/
  fluid/animation/damage packets (`SetChunk`/`SetColumn`/`SetChunkHeightmap`/
  `SetChunkTintmap`/`SetChunkEnvironments`/`UnloadChunk`/`SetFluids`/
  `UnloadSection`/`ServerSetBlock(s)`/`ServerSetFluid(s)`/`UpdateBlockDamage(s)`/
  `SetBlockMusicEmitter`/`SetAbsentChunks`/`UnloadChunks`/`ServerSetHeight(s)`/
  `SetBlockAnimationSpeeds`) and optional `AttachedChunkGridNetworkId` on
  particles/3D sound; `JoinWorld` loses `MinSectionY`/`MaxSectionY`. Rust still
  sends old shapes.
- No section-generation boundary matching `IWorldGen.Cubic.generate(seed,x,y,z,GenerationContext)`
  / `WorkItem<Holder<ChunkStore>>` / `GenerationContext` column component reads
  / `PendingSpawnSection`; needed by T82/T87.

## Deliverables

- Refactor runtime column/section model to dynamic Y sections (including
  negative/arbitrary Y for cubic worlds, columns tracking lowest/highest loaded
  section Y) while preserving a compatibility path for legacy 10-section
  IndexedStorage non-cubic saves; update palette/lighting/simulation/block
  operations/environment/fluid/heightmap/stream/packet builders and world-thread
  APIs for dynamic sections.
- Update world-facing packets after T79: pass main grid ID `0` on all
  chunk/block/height/fluid/animation/damage packets and `SetBlock`s; leave
  `AttachedChunkGridNetworkId` unset for main-grid particles/sounds as Java does;
  remove `JoinWorld.min_section_y`/`max_section_y`; adjust stream/chunk packet
  tests and regenerate `testdata/golden/server/chunks-pkts` with Java oracle
  (coordinate T82/T84).
- Implement Tree heightmap runtime model (top values, collision/estimated tops,
  install top-move tracking/rebuild skeleton as far as needed for cubic worlds),
  wire codec from T84, and keep legacy heightmap behavior for legacy worlds.
- Add section-generation boundary types/interfaces for T82/T87: generation
  context column reads, section generation returning a work item/holder,
  tint-only column holder, surface-top prediction, newly-generated/
  `PendingSpawnSection` marker handling; Flat/Void/Dummy/CubicTest compatibility
  is T82.
- Tests: arbitrary/negative Y section load/save/packet round-trip, Tree codec,
  dynamic chunk stream/golden packets on build 299, legacy 0..9 fixture
  unchanged; clippy/fmt.

## Read first

- Java: `.../universe/world/chunk/column/{ChunkColumn,BlockChunk,WorldChunk}.java`,
  `.../chunk/section/*`, `.../chunk/heightmap/{HeightmapColumn,TreeHeightmap,IHeightmap}.java`,
  `.../world/worldgen/{IWorldGen,GenerationContext,GeneratedChunk}.java`,
  `.../storage/{ChunkGrid,IChunkLoader,IChunkSaver}.java`,
  `HytaleServer/Math/.../ChunkUtil.java`
- Rust: `crates/hytale-world/src/chunk/{column.rs,storage.rs,packet.rs,stream.rs,section/*}`,
  `crates/hytale-world/src/{world.rs,simulation.rs}`,
  `crates/hytale-server/src/{chunk_streamer.rs,session.rs,headless.rs,world_thread.rs}`,
  `crates/hytale-math/src/chunk_util.rs`,
  `testdata/golden/server/chunks-pkts/`
- New generated packet classes:
  `HytaleServer/Protocol/target/generated-sources/java/com/hypixel/hytale/protocol/packets/world/*`
  (read-only; protocol owner regenerates)

## Acceptance

```sh
cargo test -p hytale-world -p hytale-math -p hytale-protocol
cargo test -p hytale-server --lib
./tools/test.sh fast
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Legacy 0..9 worlds still load/encode; arbitrary-Y sections survive
  load/save/packet round-trip; Tree heightmap decode/encode/runtime works.
- Chunk/block packets use main grid ID 0 and new fields; `JoinWorld` no longer
  sends min/max section Y; regenerated chunk-packet goldens pass.
- No fixed 10-section assumption remains in changed dynamic paths; T82/T87
  interfaces compile.

## Notes

- Multi-grid lifecycle/bounded grids are T87/T88; this task owns only the
  single-main-grid wire fields and cubic storage/runtime foundation.

## Completion notes (session 112)

- **Dynamic arbitrary-Y sections:** `ChunkColumn` now stores sections and
  component masks in `BTreeMap<i32, _>` keyed by section Y, with
  `section_at[_mut]`, `section_ys`, `iter_sections[_mut]`,
  `lowest_section_y`/`highest_section_y` and pending-spawn section tracking;
  block/local indexing uses `y >> 5` / `y & 31` for negative Ys. Legacy
  `SECTION_COUNT = 10` remains the compatibility range for legacy streaming and
  `GeneratedChunk` conversion; compatibility encoding keeps ten
  `ChunkColumn.Sections` entries while out-of-range/negative sections round-trip
  in the `ChunkColumn.CubicSections` map extension. Palette/lighting/block/
  fluid/environment/simulation/world/server path loops now iterate allocated
  sections or dynamic Ys (scheduled/random ticks, fire/fluid vertical bounds,
  highest non-air, headless/world-tool verification).
- **Tree heightmap runtime:** `TreeHeightmap` keeps the persisted `TopValues`,
  `CollisionTops`, `EstimatedTops`, `EstimatedCollisionTops` shape (codec
  equality only compares persisted fields) plus runtime per-section occupancy
  planes, top/collision resolution, block-edit updates, section
  generated/loaded installs with top-move `SectionSpan` tracking, predictions,
  estimate bits/pending resolves, rebuild-from-sections and unload markers.
  `Heightmap::serialize_to_ints` now returns Tree tops too, so
  `SetColumn`/`SetChunkHeightmap` work for both backends; Legacy behavior is
  unchanged.
- **Build-299 wire fields:** chunk/packet builders pass
  `ChunkColumn::MAIN_CHUNK_GRID_NETWORK_ID` (`0`) on `SetColumn`,
  `SetChunkTintmap`, `SetChunk`, `SetChunkEnvironments`, `SetFluids` and the
  new `SetChunkHeightmap` builder; stream batches cover legacy 0..9 or cubic
  allocated Ys in ascending order and `SetAbsentChunks`/`UnloadChunk` carry 0.
  Server `ServerSetBlock`/`ServerSetFluid`/damage/particles already pass
  grid id 0 / leave attached grid id unset from T79; `JoinWorld` has no
  min/max section Y.
- **Generation boundary:** new `hytale-world::chunk::generation` module adds
  `CubicWorldGen`, `GenerationContext` (typed `ColumnComponent` reads + opaque
  raw component access), `WorkItem` with cancellation, tint-only `ColumnHolder`
  (`GeneratedColumn` alias), `SectionHolder` with
  pending-spawn/newly-generated markers and installation, and surface-top
  prediction/`NO_HEIGHT` conventions for T82/T87.
- **Java oracle/fixture:** added build-299
  `src/build299/java/.../ChunkPacketDumper.java` and updated
  `run-chunks.sh` source/fixture selection. Regenerated
  `testdata/golden/server/chunks-pkts/` using real build-299 packet builders:
  38 packets across chunk `(0,0)` (legacy sections 0..9) and `(4,-5)`
  (sections -2, 0, 3, 12), including `SetChunkHeightmap`, with the exact
  synthetic state in `manifest.json` for the Rust golden test. Legacy T84
  storage fixtures and Java migration probe stay green.
- **Tests/docs:** added `crates/hytale-world/tests/cubic_sections.rs`
  (arbitrary/negative-Y storage, Tree runtime, generation boundary, packet
  round-trip/main grid id), rewrote `chunk_packets_golden.rs` to reconstruct
  state from the build-299 manifest and compare all 38 payloads (no asset pack
  needed), updated `ARCHITECTURE.md`, `GOLDEN_DATA.md`, `PORTING.md`,
  `tasks/README.md`, `tools/java-dumper/README.md`, and golden/storage fixture
  READMEs.

## Verification (session 112)

```sh
cargo test -p hytale-world -p hytale-math -p hytale-protocol
# all green (incl. cubic_sections 4 passed, chunk_packets_golden 1 passed)
cargo test -p hytale-server --lib
# 63 passed
./tools/test.sh fast
# 1740 passed, 36 skipped
tools/java-dumper/run-chunks.sh --check
# deterministic; chunks-pkts matches a fresh dump (25 + 13 packets)
tools/java-dumper/run-storage.sh --check
# deterministic; java-world-299 matches a fresh dump
tools/java-dumper/run-save-check.sh
# Rust rewrite + Java reload/component checks (modern/legacy) pass
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```
