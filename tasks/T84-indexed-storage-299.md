# T84 — IndexedStorage build-299 compatibility and legacy chunk-component migration

**Status:** done (session 111)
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

## Completion notes (session 111)

- **Opaque BSON preservation and Tree heightmap:** `ChunkColumn` now retains
  the original stored BSON document (root + section components) and the
  section-component presence masks; unknown column/section components and
  fields round-trip field-faithfully, including section `Entity`,
  `BlockComponent` and `PendingSpawn`. `Heightmap::Tree` decodes/encodes
  `TopValues`, `CollisionTops`, `EstimatedTops` and
  `EstimatedCollisionTops` with Java's 1024-column normalization and trimmed
  `BitSet.toLongArray` words (empty estimates omit the fields); legacy remains
  the default for non-cubic columns and unsupported backend documents are
  preserved as `Heightmap::Raw`. `BlockChunk` v4 and `BlockSection` v7
  layouts are unchanged; the fixtures gate those version bytes and light data.
- **Legacy column migration:** `ChunkCodec::decode_at` migrates
  `EnvironmentChunk` (BE mapping/runs + Java `EnvironmentColumnSlicer` over
  sections 0..9, keeping deserialized existing sections), `EntityChunk`
  (Transform Y section placement, UUID/section conflict dedupe with
  deterministic fallback ids, preserving raw holders), and
  `BlockComponentChunk` (9-bit Y mask 511, section-local short index, existing
  `BlockComponent` key wins); `BlockHealthChunk` continues migrating into
  `BlockHealthSection`. Migrated legacy root keys are omitted on rewrite and
  `needs_format_rewrite` is exposed. Read-only storage load leaves the region
  file byte-identical; `World::load_chunk` marks the migrated column dirty and
  clears the flag like Java's add-to-store hook, and only an explicit save
  rewrites it.
- **Build-299 Java oracle and fixtures:** added the build299 profile/source set
  (`src/build299/java/.../StorageDumper.java`) using hand-built
  `ChunkStore` holders with real codecs (no old worldgen API), registered
  legacy/entity/PendingSpawn components in `ChunkStoreBootstrap`, and kept the
  old `StorageDumper`/archived `java-world/` regression fixture. The new
  `testdata/golden/server/storage/java-world-299/` fixture contains a modern
  chunk `(2,3)` (section `Entity` x2, `BlockComponent` key 5350,
  `PendingSpawn`, Tree heightmap) and legacy chunk `(-3,2)` (Environment/
  Entity/BlockComponent conflicts + duplicates) plus
  `expected/legacy-migrated.bson` generated by the real Java
  `MigrateEnvironmentChunk` / `MigrateEntityChunk` /
  `MigrateBlockComponentChunk` splitter systems.
- **Reverse probe and tools:** `WorldStorageProbe` now registers EntityModule
  components and has an optional `modern|legacy` round-trip component check;
  `run-save-check.sh` with no arguments runs the full reverse fixture gate
  (Rust rewrites both fixture chunks via `load-chunk`, Java decodes and
  re-serializes them and checks components/blocks). `run-storage.sh` selects
  the build-299 fixture for a build-299 checkout and the archived fixture for
  the old checkout; docs updated in `GOLDEN_DATA.md`, `ARCHITECTURE.md`,
  `PORTING.md`, `tools/java-dumper/README.md` and the storage fixtures READMEs.
- **Tests:** `chunk_storage.rs` covers the modern fixture round-trip/version
  checks, legacy output vs Java expected document + splitter rules, unknown
  components/unsupported heightmap raw round-trip, and Tree estimate field
  presence; `world_storage.rs` covers read-only load/no-write, pending rewrite
  flag, explicit save rewrite and legacy-key removal.

## Verification (session 111)

```sh
cargo test -p hytale-world --test chunk_storage --test world_storage
# 6 passed + 6 passed
cargo test -p hytale-world
# all green
./tools/test.sh fast
# 1736 passed, 36 skipped
tools/java-dumper/run-storage.sh --check
# deterministic; testdata/golden/server/storage/java-world-299 matches a fresh dump
tools/java-dumper/run-save-check.sh
# Rust rewrites modern/legacy fixture chunks; Java reload + component checks pass
cargo clippy -p hytale-world --all-targets -- -D warnings
cargo fmt --all -- --check
git diff --check
```
