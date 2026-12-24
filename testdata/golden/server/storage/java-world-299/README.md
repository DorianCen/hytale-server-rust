# Build-299 Java world storage fixture

Produced by the build-299 `StorageDumper`
(`tools/java-dumper/src/build299/java/com/hypixel/hytale/tools/golden/StorageDumper.java`)
via `tools/java-dumper/run-storage.sh`. Do not edit these files by hand.

The dump uses hand-built `ChunkStore` holders serialized through the real
build-299 component codecs (no old folder-worldgen API):

- `chunks/0.0.region.bin`: modern chunk `(2,3)` at blob 98. All ten sections
  carry `Block` (v7), `Fluid` and `Environment` components; section 2 has an
  `Entity` component with two UUID/Transform holders, section 4 has a
  `BlockComponent` (`Blocks` key `5350`) with a `BlockPhysics` holder,
  section 5 has `PendingSpawn`, and `HeightmapColumn` stores a `Tree`
  heightmap with `TopValues`, `CollisionTops`, `EstimatedTops` and
  `EstimatedCollisionTops`. `BlockChunk` is v4 with deterministic tint.
- `chunks/-1.0.region.bin`: legacy migration chunk `(-3,2)` at blob 93. It
  includes `EnvironmentChunk` (big-endian run data), `EntityChunk` (duplicate
  and existing-section conflict UUIDs) and `BlockComponentChunk` (new and
  existing-section conflict packed block indexes); section 0 has a deserialized
  `Environment` component while sections 1-9 omit `Environment`.
- `expected/legacy-migrated.bson`: the legacy blob loaded with
  `ChunkStore.REGISTRY.deserialize`, migrated by the real Java
  `ChunkSystems.MigrateEnvironmentChunk`, `MigrateEntityChunk` and
  `MigrateBlockComponentChunk` splitter systems, and re-serialized. This is
  the migration expectation used by
  `crates/hytale-world/tests/chunk_storage.rs`.
- `manifest.json`: producer metadata, chunk coordinates, region names, blob
  indexes, document sizes and the component expectations.

Regenerate and verify determinism:

```sh
tools/java-dumper/run-storage.sh
tools/java-dumper/run-storage.sh --check
```

`run-storage.sh` chooses this fixture for a build-299 source checkout
(`builtin/WorldGenerator`) and the archived `java-world/` fixture for the old
`WorldGenerator` layout. The reverse gate
`tools/java-dumper/run-save-check.sh` (no arguments) loads both regions with
Rust, rewrites a modern component chunk and a migrated legacy chunk, then has
Java deserialize and re-serialize the Rust-written save with the component
checks enabled.
