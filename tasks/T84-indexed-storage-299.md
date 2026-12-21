# T84 — IndexedStorage build-299 compatibility and legacy chunk-component migration

**Status:** proposed (filed session 110)
**Package:** `hytale-world`, `hytale-storage` (if helper), `tools/java-dumper`,
`testdata/golden/server/storage`, docs
**Depends on:** T78
**Agent fit:** medium

## Goal

Read and round-trip build-299 Hytale IndexedStorage worlds without dropping new
per-section components or legacy data, and migrate legacy column components like
Java `ChunkColumnSplitterSystem`.

## Current gaps

- `crates/hytale-world/src/chunk/storage.rs` decodes only `BlockChunk`,
  `ChunkColumn.Sections[Block/Fluid/Environment/BlockHealthSection]`,
  `HeightmapColumn` legacy and `BlockHealthChunk`; re-encode drops unknown/extra
  components and cannot encode section `Entity`, `BlockComponent`,
  `PendingSpawn` or `Tree` heightmaps.
- No loader equivalent of `ChunkColumnSplitterSystem` /
  `ChunkSystems.Migrate{Environment,Entity,BlockComponent}Chunk`: legacy
  `EnvironmentChunk`, `EntityChunk`, `BlockComponentChunk` column components are
  ignored on load and lost on save.
- Runtime sidecar JSON (`entities.json`, `block-components.json`) is invisible
  to Java; we must at least preserve Java-owned components and never silently
  delete data.
- Existing storage golden/probe tooling references old `server.worldgen` classes
  and old jars; no build-299 fixture covers new section components or legacy
  migration.

## Deliverables

- Add opaque/raw BSON component preservation for column and section holders:
  unknown component keys/values round-trip field-faithfully (including
  `Entity`, `BlockComponent`, `PendingSpawn`, legacy column components, `Tree`
  heightmap raw fields) even before typed runtime models exist.
- Implement splitter-equivalent migration on load/rewrite:
  - `EnvironmentChunk` -> per-section `Environment` at Y 0..9 where absent;
  - `EntityChunk` -> section `Entity` at entity Y (parse Transform/UUID, dedupe
    deterministic ids), preserving full values;
  - `BlockComponentChunk` -> section `BlockComponent` at section index using
    packed-block-index decode, keep existing section entry on conflict;
  - emit Java-equivalent rewrite/save semantics so migrated output has section
    components and no legacy column keys; retain legacy data read-only until
    rewritten.
- Support `HeightmapColumn` `Id="Tree"` codec fields (`TopValues`,
  `CollisionTops`, `EstimatedTops`, `EstimatedCollisionTops`) decode/encode;
  keep legacy default for non-cubic worlds; preserve unsupported raw forms.
- Keep `BlockChunk` v4 / `BlockSection` v7 / `ChunkLightData` layouts unchanged
  and assert against fixtures.
- Update/build Java storage dumper/probe against `57ef9e20b` and emit a
  build-299 IndexedStorage fixture containing section `Entity`,
  `BlockComponent`, `PendingSpawn` and a legacy-migration case; add reverse
  probe proving Java loads Rust-written worlds (`run-save-check.sh` path).
- Tests: old fixture regression; new fixture decode/encode preserving opaque
  components; each legacy migration case with conflicts/dedupe; Java read-back.

## Read first

- Java: `.../universe/world/storage/{BufferChunkLoader,BufferChunkSaver}.java`,
  `.../modules/migrations/{ChunkColumnSplitterSystem,ChunkMigrations,MigrationModule}.java`,
  `.../chunk/systems/ChunkSystems.java` (MigrateEnvironmentChunk/MigrateEntityChunk/MigrateBlockComponentChunk),
  `.../chunk/section/{EntitySection,BlockComponentSection,PendingSpawnSection}.java`,
  `.../chunk/column/{ChunkColumn,BlockChunk,WorldChunk}.java`,
  `.../chunk/heightmap/{HeightmapColumn,TreeHeightmap,IHeightmap}.java`
- Rust: `crates/hytale-world/src/chunk/{storage.rs,column.rs}`,
  `crates/hytale-world/src/world.rs`,
  `crates/hytale-world/tests/{chunk_storage,world_storage}.rs`,
  `tools/java-dumper/src/main/java/com/hypixel/hytale/tools/golden/{StorageDumper,WorldStorageProbe}.java`,
  `tools/java-dumper/run-storage.sh`, `run-save-check.sh`

## Acceptance

```sh
cargo test -p hytale-world --test chunk_storage --test world_storage
./tools/test.sh fast
tools/java-dumper/run-storage.sh --check
tools/java-dumper/run-save-check.sh
cargo clippy -p hytale-world --all-targets -- -D warnings
cargo fmt --all -- --check
```

- New build-299 fixture decodes and re-encodes with all components preserved;
  legacy splitter migration matches Java and removes legacy keys on rewrite;
  Java probe reads the Rust-written save; old fixture still passes.

## Notes

- Runtime behavior of cubic sections/Tree heightmap is T85; RocksDB is T105.
- Do not silently rewrite a world on read-only open; expose pending rewrite/migrate
  decisions as Java does.