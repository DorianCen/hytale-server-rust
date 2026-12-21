# T105 — RocksDB chunk storage provider and migration/import

**Status:** proposed (optional/deferred scope; `REMAINING.md` defers RocksDB, default remains Hytale IndexedStorage)
**Package:** `hytale-world`, `hytale-storage`, `hytale-server`, tests/tools
**Depends on:** T84, T85
**Agent fit:** medium

## Goal

Support Java `ChunkStorage.Type="RocksDb"` worlds (read/write/import) and refuse
destructive fallback when unsupported; match build-299 schema and legacy
conversion.

## Current gaps

- Rust has no RocksDB provider/dispatch; opening a RocksDb world currently
  generates/writes `chunks/` IndexedStorage and ignores `db/` data.
- New Java provider schema at `<world>/db`: column families `default`, `chunks`,
  `sections`, `entity_members`, `entities`, `block_components`,
  `heightmap_nodes`, `heightmap_internals`; per-entity membership rows replace/
  rewrite legacy `entity_sections`; BSON holder/key layouts; Tree heightmap
  rows (`heightmap_nodes` leaf 1+96*8 bytes, internals skeleton); `RocksDbRecoveryLoader`/
  `ChunkStorageMigration`/backup integration; `IChunkStorageProvider.CODEC`
  now points at RocksDb while `DefaultChunkStorageProvider` remains Hytale.
- No provider-selection validation/refusal and no Java-created RocksDB fixture/
  probe.

## Deliverables

- Implement storage provider selection from `WorldConfig.ChunkStorage.Type`:
  `Hytale` IndexedStorage, `RocksDb`, `Migration`, `Empty` handling; unsupported
  types produce explicit errors and never write IndexedStorage over `db/`; keep
  Rust-created world default Hytale.
- Implement RocksDB provider (or documented read-only importer if native crate
  violates offline/static build constraints): open/create column families, exact
  key/BSON layouts, read legacy `entity_sections` and rewrite `entity_members`
  on writable open, column/section/entity membership/block component/heightmap
  read/write/delete APIs, atomic batches, flush/close/recovery, Tree heightmap
  row support.
- Integrate import/migration and backup/recovery hooks (T84/T90) and provider
  selection UI/config; add fixture/probe tests (Java-created DB + Rust round-trip
  or documented schema assertions/probe script if native unavailable); explicit
  read-only/detection tests.

## Read first

- Java: `.../storage/provider/{RocksDbChunkStorageProvider,RocksDbRecoveryLoader,IChunkStorageProvider,ChunkStorageMigration}.java`,
  `.../util/backup/WorldBackup.java`, `.../universe/world/WorldConfig.java`,
  `.../storage/ChunkStore.java`
- Rust: `crates/hytale-world/src/chunk/{storage.rs,column.rs}`,
  `crates/hytale-world/src/world.rs`, `crates/hytale-world/src/world_config.rs`,
  `crates/hytale-server/src/{world_thread.rs,world_config_tool.rs}`,
  `crates/hytale-storage/src/**`

## Acceptance

```sh
cargo test -p hytale-world
./tools/test.sh fast
cargo clippy -p hytale-world --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Provider dispatch selects/refuses correctly; provider schema/fixture round-trip
  preserves columns/sections/entity membership/block components/heightmaps and
  converts legacy `entity_sections`.
- If native RocksDB is rejected for build constraints, a documented read-only
  importer still reads Java DBs and direct-write refusal is covered by tests.

## Notes

- Existing `REMAINING.md` defers RocksDB; keep this packet optional unless
  real deployments use `Type: RocksDb`.