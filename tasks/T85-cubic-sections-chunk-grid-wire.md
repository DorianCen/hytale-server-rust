# T85 — Cubic section model, Tree heightmap runtime and chunk-grid wire IDs

**Status:** proposed (filed session 110)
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