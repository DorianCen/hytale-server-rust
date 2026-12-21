# T81 — WorldGen asset-backed stores and provider loader

**Status:** done (session 110)
**Package:** `hytale-assets`, `worldgen-hytale`, `worldgen-model`,
`worldgen-cli`, `worldgen-server`, `hytale-server`, tests/docs
**Depends on:** T80
**Agent fit:** low/medium

## Goal

Replace the old folder-based worldgen loader (`Server/World/<name>/World.json`,
`Zones.json`, `Mask.png`, `testdata/Default`) with the asset-store format added
in `57ef9e20b`, and add `HytaleAssets`/legacy `Hytale` provider loading while
keeping the old fixture loadable only as an explicit pinned test fixture.

## Current gaps

- Old root `HytaleServer/WorldGenerator` (`com.hypixel.hytale.server.worldgen.*`)
  was removed; source moved to
  `HytaleServer/builtin/WorldGenerator/src/main/java/com/hypixel/hytale/builtin/worldgen/**`
  and was rewritten to an asset-store graph.
- New content: `Server/WorldGen/{Worlds,Zones,Biomes,Layers,CaveNodes,CaveTypes,BlockMasks,Noises,ClimateMasks,PrefabPatterns,Covers,UniquePrefabs}` (6,212 files, ~605k lines) plus 5 `MaskImages` PNGs and 13 new schema files (`BlockMask`, `CaveNodeAsset`, `CaveTypeAsset`, `ClimateMaskAsset`, `CoverAsset`, `NoiseAsset`, `PrefabPatternAsset`, `UniquePrefabAsset`, `WorldGenBiomeAsset`, `WorldGenLayerAsset`, `WorldGenWorldAsset`, `ZoneAsset`; `WorldGenModifier` removed).
- New provider: `HytaleAssetsWorldGenProvider` default `Config: "Default"`; legacy `Hytale` codec maps `Name -> Config` and ignores `Version`/`Path`; shipped `Instances/Defaults/Default/instance.bson` uses
  `{"Type":"HytaleAssets","Config":"Default"}`.
- Rust `worldgen-hytale` still reads old JSON folder layout and `worldgen-cli`
  hard-codes `Assets/extracted/Server/World/Default`; `hytale-server/src/generation.rs`
  ignores `WorldConfig.WorldGen` provider identity.

## Deliverables

- Add/port typed asset loaders for the 12 `WorldGen/*` stores (asset paths,
  id/name resolution, `Parent`/membership inheritance/validation, references
  to prefabs/blocks/noises/climate masks, PNG mask loading) using the new
  schemas and the refreshed pack.
- Implement `IWorldGenProvider` selection: `HytaleAssets` (Config name/default),
  legacy `Hytale` (`Name -> Config`, ignore `Version`/`Path`), `Flat`, `Void`,
  `Dummy`, `CubicTest`; add membership/inheritance validation diagnostics
  (`WorldGenCompositionException` equivalent) and deterministic errors.
- Port the worldgen document models needed for classic generation from new
  `builtin/WorldGenerator` sources: World/Zone/Biome/Layer definitions,
  BlockMasks, Covers, CaveNodes/CaveTypes, Noises, ClimateMasks, PrefabPatterns,
  UniquePrefabs; keep `builtin/HytaleGenerator` separate/out of scope (T61).
- Wire `worldgen-cli`/`hytale-server::generation` to select the provider from
  world config; default new worlds to `HytaleAssets`/`"Default"` once T82 lands
  (coordinate with T83 default-switch). Provide an explicit old-fixture mode for
  existing `testdata/Default`-based tests until T82 replaces them.
- Add parser/loader tests using small fixtures plus full-pack presence-gated
  tests; update `PORTING.md`/`ARCHITECTURE.md`/`REMAINING.md` paths and
  worldgen asset layout.

## Read first

- Java: `HytaleServer/builtin/WorldGenerator/src/main/java/com/hypixel/hytale/builtin/worldgen/**`
  (`WorldGenPlugin`, providers, asset/codec/loader classes),
  `HytaleServer/CoreServer/.../universe/world/worldgen/{IWorldGenProvider,WorldGenConfig}.java`
- Rust: `crates/worldgen-hytale/src/**`, `crates/worldgen-model/src/**`,
  `crates/worldgen-cli/src/main.rs`, `crates/worldgen-server/src/**`,
  `crates/hytale-server/src/generation.rs`, `crates/hytale-world/src/world_config.rs`
- Assets/schema: `HytaleAssets/Server/WorldGen/**`, new `HytaleAssets/Schema/WorldGen*.json`,`ZoneAsset.json`,`BlockMask.json`,`CoverAsset.json`,`NoiseAsset.json`,`PrefabPatternAsset.json`,`UniquePrefabAsset.json`,`Cave*.json`,`ClimateMaskAsset.json`

## Acceptance

```sh
cargo test -p worldgen-hytale -p worldgen-model -p worldgen-cli
cargo test -p hytale-server --lib
./tools/test.sh fast
cargo clippy -p worldgen-hytale -p worldgen-model -p worldgen-cli -p hytale-server --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Loader resolves all 12 stores from a refreshed pack, validates missing/
  cyclic/unknown references, and loads the default world/zones/biomes/layers.
- Provider selection handles `HytaleAssets` Config and legacy `Hytale` Name
  mapping plus Flat/Void/Dummy/CubicTest; CLI/server no longer hard-code the
  old `Server/World/Default` path.
- Old `testdata/Default` path is explicit legacy/test-only; no regression in
  existing worldgen unit tests.

## Notes

- Runtime generation behavior, cave surface tracking and golden regeneration
  are T82; storage/section interfaces are T84/T85.

## Completion notes (session 110)

- **12-store loader/validator (`worldgen-hytale::assets`):**
  `WorldGenAssets::load`/`load_pack` reads `Server/WorldGen/{BlockMasks,
  Noises,ClimateMasks,PrefabPatterns,Covers,UniquePrefabs,Layers,Biomes,
  CaveNodes,CaveTypes,Zones,Worlds}` from directory or zip `AssetPack` VFS
  (6207 JSON assets + 5 `MaskImages` PNGs = the 6,212-file corpus; zip and
  extracted load identically). Keys are file stems; per-store `Parent`
  inheritance uses array-replacing recursive merge, the same-key `SeedName`
  overlay rule, and deterministic `WG-ASSET-MISSING-PARENT` /
  `WG-ASSET-PARENT-CYCLE` errors. Typed document models cover all 12 stores
  with resolved `document` payloads for T82.
- **Membership/reference diagnostics:** `WorldGenAssets::validate` checks
  membership missing/case-collision/duplicate/pin/order rules (`WG-MEMBER-*`),
  zone colors/unique rules (`WG-COLOR-*`, `WG-UNIQUE-*`), retired world/biome
  fields (`WG-WORLD-FIELD-RETIRED`, `WG-BIOME-FIELD-RETIRED`), cave-node child
  edges (`WG-ASSET-REFERENCE-MISSING`), prefab selections against
  `Server/Prefabs`, block/fluid/environment names against `Registries`,
  BlockMask/Noise/ClimateMask/CaveType/CaveNode references, noise cycles/depth
  (`WG-NOISE-REFERENCE-CYCLE`/`DEPTH`), and unsupported authored prefab
  categories (`WG-PREFAB-CATEGORY-UNSUPPORTED`). The refreshed pack validates
  with 0 errors (4 `WG-MEMBER-DUPLICATE` warnings for authored duplicate
  memberships).
- **Default world resolution:** `WorldGenAssets::default_world()` resolves the
  `Default` world to 28 ordered zones, 270 biomes, 290 layers, 1,171 covers,
  422 prefab patterns, 2 unique prefabs and 124 cave types/28 cave configs;
  `Flat`/`Void`/other worlds resolve too, and missing worlds produce the Java
  exact-case suggestion error. `load_mask_image` enforces traversal rejection,
  PNG decoding and Java's 4096-dimension / 8,388,608-pixel limits (including
  palette PNG `Default_Old.png`).
- **Provider selection:** `world_gen_provider_config::WorldGenProviderConfig`
  parses `WorldGen` objects: `HytaleAssets` (`Config`, default `"Default"`,
  rejects retired `Path`/`Name`, blank/null Config), legacy `Hytale`
  (`Name -> Config`, retired `Version`/`Path` ignored), `Flat` (default tint /
  `0..1` Soil_Grass layer, ranges/environment/block validation), `Void`
  (default env `"Default"`), `Dummy`, and `CubicTest` (all fields/defaults and
  validation errors matching Java). Omitted `Type` defaults to `HytaleAssets`.
- **CLI/server wiring:** `worldgen-cli` drops the old
  `Assets/extracted/Server/World/Default` default path and gains
  `--provider`/`--config`/`--world-gen`/`--assets-pack` plus explicit
  `--legacy-fixture`/`--world` mode; `validate` validates the 12 stores and
  resolves the selected world (`6207 assets loaded; world 'Default' resolves
  28 zones, 270 biomes, 290 layers, 1171 covers, 422 prefab patterns, 124 cave
  types`). `hytale-server::generation::WorldGenerator::open_with_provider`
  selects the provider config; `WorldThread::start` reads
  `WorldConfig.WorldGen` and routes legacy `Hytale` configs with an explicit
  `World.json` fixture folder through the legacy loader, while explicit
  `HytaleAssets` validates/loads the 12-store snapshot and reports the T82
  runtime boundary. `world_config` defaults stay v4-compatible for T83.
- **Explicit legacy fixture / T82-blocked:** `testdata/Default` remains
  loadable only via `ChunkGeneratorJsonLoader`/`HytaleWorldGenProvider` and the
  explicit CLI/server legacy mode. `chunks_golden.rs` now skips with an explicit
  `T82-blocked` message when build-299 registries are active (like
  `loader_golden_dump.rs`); `render_golden` continues to pass via `--world`.
  Docs updated in `PORTING.md`, `ARCHITECTURE.md`, `REMAINING.md`,
  `TESTING.md`, `JAVA_VERSION_DIFF.md`.

## Verification (session 110)

```sh
cargo test -p worldgen-hytale -p worldgen-model -p worldgen-cli
# all green (worldgen-hytale lib 693; 9 world_gen_assets store/fixture tests + 5 provider tests; worldgen-model 41; worldgen-cli 5)
cargo test -p hytale-server --lib
# 63 passed
HYTALE_TEST_ASSETS=1 HYTALE_SHARED_ASSETS=1 cargo test -p hytale-server --test world_thread config_assets_are_cached_per_world
# 1 passed (WorldConfig.WorldGen -> provider selection with explicit legacy fixture fallback)
./tools/test.sh fast
# 1731 passed, 36 skipped
cargo run -p worldgen-cli --bin worldgen-cli -- validate --provider hytale-assets --assets-pack Assets/extracted
# valid: 6207 assets loaded; world 'Default' resolves 28 zones, 270 biomes, 290 layers, 1171 covers, 422 prefab patterns, 124 cave types (4 warnings)
cargo clippy -p worldgen-hytale -p worldgen-model -p worldgen-cli -p hytale-server --all-targets -- -D warnings
cargo fmt --all -- --check
git diff --check
```
