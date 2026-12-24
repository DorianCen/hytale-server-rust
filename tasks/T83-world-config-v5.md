# T83 — WorldConfig v5, 3D regions and seasonal flag

**Status:** done (session 113; v5 config, 3D regions, seasonal flag, v4 migration, provider/storage helpers)
**Package:** `hytale-world`, `hytale-server`, `tools/java-dumper`,
`testdata/golden/server/world-config`, docs
**Depends on:** T78
**Agent fit:** medium

## Goal

Load/save Java `57ef9e20b` `WorldConfig` v5 faithfully, migrate v4 configs,
expose 3D pregenerate/keep-loaded regions and the seasonal model attachment
flag, and keep provider identity handling compatible with the new defaults.

## Current gaps

- Rust `crates/hytale-world/src/world_config.rs` writes `Version: 4` with 2D
  `Box2d` `PregenerateRegion`/`KeepLoadedRegion`; Java v5 uses 3D `Box`
  (`{"Min":{"X","Y","Z"},"Max":{...}}`) in section/block coordinates, migrating
  v4 Y range to 0..319. Java `Guid` accepts inclusive max per new semantics.
- Missing `IsSeasonalModelAttachmentsEnabled` (default true); no validated
  daytime/nighttime duration ranges; new worldgen provider default is
  `HytaleAssets`/`Config: "Default"` with legacy `Hytale` codec mapping
  Name->Config and ignoring Version/Path; shipped default instance uses that.
- Test golden `testdata/golden/server/world-config/config.json` is v4/2D and
  `WorldConfigDumper` references old `server.worldgen` provider imports.
- `crates/hytale-server/src/world_config_tool.rs` and tests assume v4 fields.

## Deliverables

- Add `Vector3d`/`Box3` serde types matching Java 3D JSON; read v0-v4 configs
  (including legacy top-level `PregenerateRegion`) converting Z/Y to the v5
  3D box with Y 0..319; write `Version: 5` with 3D boxes; preserve unknown
  fields and field names.
- Add `is_seasonal_model_attachments_enabled` (Java name, default true), time
  bounds validation/clamping where Java validates (no rejection of existing
  valid v4 configs), and provider/config helpers for `WorldGen`
  (`HytaleAssets` Config / legacy `Hytale` Name / Flat/Void/Dummy/CubicTest)
  and `ChunkStorage.Type` (`Hytale`, `RocksDb`, `Migration`, `Empty`). Keep
  Rust-created worlds explicitly `Hytale` unless/until T105 lands; coordinate
  default WorldGen switch with T81/T82.
- Update/extend `WorldConfigDumper`/`run-world-config.sh` for v5 with a
  build-299 fixture containing 3D boxes + seasonal flag; keep a v4 migration
  fixture; update `testdata/golden/server/world-config/README.md` and
  `crates/hytale-world/tests/world_config.rs` + server config tool tests.
- Document region coordinate semantics/inclusivity in code comments and docs.

## Read first

- Java: `HytaleServer/CoreServer/src/main/java/com/hypixel/hytale/server/core/universe/world/WorldConfig.java`,
  `.../core/codec/ShapeCodecs.java`,
  `.../core/universe/world/worldgen/{IWorldGenProvider,WorldGenConfig}.java`,
  `.../modules/LegacyModule.java`,
  `HytaleServer/builtin/WorldGenerator/src/main/java/com/hypixel/hytale/builtin/worldgen/WorldGenPlugin.java`,
  `HytaleAssets/Server/Instances/Defaults/Default/instance.bson`
- Rust: `crates/hytale-world/src/world_config.rs`,
  `crates/hytale-server/src/world_config_tool.rs`,
  `crates/hytale-world/tests/world_config.rs`,
  `tools/java-dumper/src/main/java/com/hypixel/hytale/tools/golden/WorldConfigDumper.java`

## Acceptance

```sh
cargo test -p hytale-world --test world_config
cargo test -p hytale-server --lib world_config
tools/java-dumper/run-world-config.sh --check
./tools/test.sh fast
cargo clippy -p hytale-world -p hytale-server --all-targets -- -D warnings
cargo fmt --all -- --check
```

- v4 and v5 fixtures both load; v4 region converts to Y 0..319; v5 round-trips
  field-faithfully with unknown fields preserved; new seasonal flag defaults
  true and persists.
- Provider/storage identity helpers parse new and legacy forms; v5 Java fixture
  reproduces byte-for-byte under `--check`.
- Documentation notes v4 read migration vs v5 write behavior.

## Completion notes

- `WorldConfig` loads v0-v4 and writes v5: 2D `Box2D` chunk regions and the
  deprecated top-level `PregenerateRegion` migrate to 3D `Box3` at Y 0..319,
  axes normalize, v1-3 `SpawnPoint` maps to Global, and unknown fields are
  preserved (including nested `ChunkConfig` fields). Duration overrides clamp to
  Java's `1..=MAX_DURATION_SECONDS` range; `IsSeasonalModelAttachmentsEnabled`
  defaults true. Rust-created worlds default to `HytaleAssets`/`Config:
  Default` with explicit `ChunkStorage.Type: Hytale`.
- `WorldConfig::world_gen_provider()` and `ChunkStorageType` helpers decode
  canonical/legacy WorldGen and Hytale/RocksDb/Migration/Empty storage ids.
- `WorldConfigDumper` now writes the build-299 v5 fixture (3D boxes, seasonal
  false) and probes Version 5, boxes and seasonal field; `config-v4.json` keeps
  the archived v4 migration input. `run-world-config.sh --check` is
  deterministic and matches the committed v5 document.
