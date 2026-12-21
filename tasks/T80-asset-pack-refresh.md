# T80 — Asset pack refresh, build-299 schema/parser update and non-worldgen golden re-baseline

**Status:** done (session 110)
**Package:** `hytale-assets`, `hytale-entities`, `hytale-world`,
`hytale-server`, `testdata/golden/server/*`, `tools/java-dumper`,
`tools/asset-golden-dumper`, docs
**Depends on:** T78, T79
**Agent fit:** low/medium

## Goal

Install/stage the build-299 asset pack and re-baseline every non-worldgen Java
asset/gameplay fixture, while updating `hytale-assets` parsing/encoding for the
new schemas, store, default values and required fields.

## Current gaps

- `Assets/extracted` and `Assets/Assets.zip` still match old `387dc7e0a`. The new
  pack has 1,448 changed, 8,075 added and 12,630 removed Server JSON files
  (`Server/Item/Items` 3,960 -> 3,973), 119 -> 131 JSON schemas, 55 stores, and
  no `Server/World` (worldgen is T81/T82).
- Hard break on refresh: new `Server/Item/Block/Particles/Water.json` contains
  `SourceGeneration`, rejected by `crates/hytale-assets/src/packets/child.rs::particle_event()`.
- New `Server/Models/Human/Player.json` animations omit Java defaults
  (`Looping=true`, `BlendingDuration=0.2`, `PassiveLoopCount=1`) that Rust
  `model_from_json` currently defaults incorrectly.
- All asset/protocol-dependent encoders and tests use build 258: 31 `Update*`
  packets lose `MaxId`, `UpdateItemCategories.item_categories` becomes required,
  `FluidFX.FogColor/FogDistance/ColorFilter`, `AmbienceFXAmbientBed.Track`,
  `AmbienceFXBlockSoundSet/PhysicalMaterial.Percent`, `ItemCategory.Id`,
  `SubCategoryDefinition.Id`, `ItemSoundSet.Id/SoundEventIndices`,
  `Particle.AnimationFrames` become required, `ParticleAnimationFrame.FrameIndex`
  is `Rangeb`; new `InputActionDefinition` store/`UpdateInputActionConfigs`
  packet 95 is absent (vanilla has no `Server/InputActions` instances, but Java
  still registers the store and emits its init packet).
- All asset goldens/index metadata (`protocolBuildNumber=258`), registries,
  entity-gameplay/fluid/block-health/block-components/player/NPC fixtures and
  hard-coded counts are stale; `run-block-components.sh` resolves the old build-258 Flatpak jar.
- `hytale-server` config burst expects 48 packets / 27-report selection and has
  no ID 95 arm; `WorldConfig` v5 fixture work belongs to T83.

## Deliverables

- Install the build-299 pack prepared in T78 (or official equivalent) as
  `Assets/Assets.zip` + `Assets/extracted` byte-consistent (sorted zip,
  `manifest.json`, `CommonAssetsIndex.hashes`), with old-pack backup and
  provenance/size recorded; clean stale `Assets/Common`/`Server`.
- Update `hytale-assets` schema/parser/encoders:
  - `InputActionDefinition` store registration and `UpdateInputActionConfigs`
    packet 95 codec/encoder (empty-store behavior matching Java; runtime handler
    is T91);
  - `BlockParticleEvent::SourceGeneration`, particle `Rangeb`, `Model`/
    `EntityEffect`/`Emote`/`ProjectileConfig`/`Item`/`ItemCategory` new fields
    and required/nullability changes, `FluidFX`/`AmbienceFX` required fields,
    Java animation defaults, and new schema fields needed by existing stores;
  - remove all obsolete `max_id` encoding/field use on the 31 packets while
    keeping `max_id` where Java retains it (`UpdateAbilityKeywords`,
    `UpdateBeamConfigs`, `UpdateInputActionConfigs`).
- Repair/run non-worldgen Java dumpers against the new source and regenerate
  deterministically:
  - `run-assets.sh --check` -> `testdata/golden/server/assets/{index.json,*.bin}`
    (55-store inventory, build 299, new packet sizes/hashes/loadFailures);
  - `registries.json` (RegistryDumper, without old worldgen dumps);
  - `run-entity-gameplay.sh --check`, `run-fluid.sh --check`,
    `run-block-health.sh --check`, `run-player-data.sh --check`,
    `run-npc.sh --check`, `run-block-components.sh --check` (build-299/source jar);
  - update asset/entity/fluid/NPC/player/block-component fixture READMEs and
    `GOLDEN_DATA.md` counts; update or document any intentionally old-pinned
    fixture (e.g. worldgen `testdata/Default` owned by T82).
- Run the packet trace refresh once the new server/pack boots and update trace
  README/assertions; update hard-coded fixture/test counts across
  `hytale-assets/tests/*`, `hytale-entities/tests/entity_gameplay.rs`,
  `hytale-server/tests/asset_validation.rs`, `hytale-world`/`hytale-inventory`
  asset-backed tests; keep `--validate-assets` clean and record new config
  packet count/order.

## Read first

- `crates/hytale-assets/src/{registry.rs,packets/mod.rs,packets/child.rs,packets/item.rs,packets/block_type.rs,packets/tag_pattern.rs}`
- `crates/hytale-assets/tests/*`, `crates/hytale-server/src/asset_validation.rs`,
  `tools/java-dumper/run-{assets,entity-gameplay,fluid,block-health,block-components,player-data,npc}.sh`
- Java new source: `.../asset/type/**`, `.../asset/AssetRegistryLoader.java`,
  `HytaleAssets/Schema/*.json`, `HytaleServer/Protocol/target/generated-sources/.../AssetPackets.java`
- `testdata/golden/server/assets/README.md`, `GOLDEN_DATA.md`, `TESTING.md`

## Acceptance

```sh
./tools/test.sh assets
./tools/test.sh fast
cargo test -p hytale-assets -p hytale-entities
cargo test -p hytale-server --lib
cargo test -p hytale-server --test asset_validation
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

- All non-worldgen Java dumps reproduce committed fixtures under `--check`;
  `index.json` records build 299/CRC 2063586476 and 55-store inventory.
- New pack validates (`--validate-assets` 0 failures) and config burst encodes
  in Java order with the expected store/packet counts; animation defaults and
  `SourceGeneration` parse correctly.
- No build-258 `max_id` misuse remains; required-field changes compile and have
  field-level/golden tests. Tests that still require old `testdata/Default`
  worldgen are explicitly listed as T82-blocked rather than silently failing.

## Notes

- Coupled with T79: committed asset `.bin` payloads use the new wire layout, so
  land/verify T79+T80 together.
- Do not invent new asset values; if Java emits an empty `InputAction` init
  packet with no documents, record that in fixture metadata.

## Completion notes (session 110)

- **Pack:** installed the T78 deterministic build-299 pack as the default
  `Assets/Assets.zip` (4,015,233,787 B, SHA-256
  `d9e220e2a7c275acb2ecf2d3300c970971f5525e416dfdb977e3b1d9e47b62de`,
  64,486 zip entries) + `Assets/extracted`; old `387dc7e0a`/build-258 pack
  archived in `target/assets-archive-build258/` with `README.txt`; provenance
  retained at `target/assets-build299/provenance.json`; stale
  `Assets/Common`/`Assets/Server` copies absent.
- **hytale-assets:** added `InputActionDefinition` store
  (`Server/InputActions`, `input_action_definitions`) and
  `UpdateInputActionConfigs` (95) encoder (7-byte empty init packet, Java
  `maxId=0`; runtime handler is T91); `BlockParticleEvent::SourceGeneration`;
  Player animation defaults (`Looping=true`, `BlendingDuration=0.2`,
  `PassiveLoopCount=1`, `SoundEventId` resolution,
  `NextAnimationDelay`); `EntityEffect.ModelAttachments/CosmeticsToHide`;
  `ProjectileConfig.HitSphere/HitBoxScale/MinimumHitBoxDimension` + Java
  defaults; Item defaults (`EffectsTooltip`/`DescriptionValues` None,
  non-null builder Id); required/nullability updates for ItemCategory,
  ItemSoundSet and particle `Rangeb`; ItemReticleConfig server-event tags now
  share the global `TagRegistry` (593 tags); removed `max_id` from the 31
  packets that lost it, retaining it only on `UpdateBeamConfigs`,
  `UpdateAbilityKeywords` and `UpdateInputActionConfigs`. New
  `tests/input_action_packets.rs` plus field/golden regressions for
  SourceGeneration, animation defaults, EntityEffect and Projectile fields.
- **Non-worldgen Java goldens:** `run-assets.sh --check` reproduces
  `testdata/golden/server/assets` byte-for-byte (two runs identical):
  `index.json` records `protocolBuildNumber=299`, `protocolCrc=2063586476`,
  `inventoryStoreCount=55`, 27 selected phase-2 stores and 22 payloads
  (13,243,396 B; `InputActionDefinition.bin` = 7 B, SHA-256
  `847b68e04850722a806bb44550e8c03218f8dfac46c78fd719ffe1303f915b60`). `registries.json` re-baselined (6159 blocks, 21
  fluids, 135 environments); entity fixture (13 stats, 262 effects, 20 damage
  causes, 87 legacy projectiles, 190 projectile configs); fluid tickers
  (deterministic probe order, new `Water_*_NoRegen` lava collisions);
  `run-entity-gameplay.sh --check`, `run-fluid.sh --check`,
  `run-block-health.sh --check`, `run-player-data.sh --check`,
  `run-npc.sh --check` and `run-block-components.sh --check` all pass
  against `HYTALE_JAVA_SOURCE=~/Projects/hytale-shared-source`; block-health,
  block-components, player-data and NPC fixtures stayed byte-identical.
  Fixture READMEs and `GOLDEN_DATA.md`/docs updated.
- **Server/config burst:** `--validate-assets` reports 52 stores, 49 config
  packets, 593 tags (0..592), 24,869 checked references and 0 failures. Packet
  95 is sent after `UpdateRootInteractions` (67) and before
  `UpdateUnarmedInteractions` (68); store counts updated (Item 4021,
  EntityEffect 262, Projectile 87, ProjectileConfig 190, TagPattern 197,
  InputActionDefinition 0). `world_thread.rs`, `asset_validation.rs` and
  client-bot's join/config recognition updated to the full 49-packet burst.
- **Trace:** `HYTALE_UPDATE_TRACE=1 cargo test -p client-bot --test trace_gate
  -- --ignored` refreshed `testdata/golden/server/trace/v1-lifecycle.jsonl`
  (270 records) including packet 95; `trace_fixture` and `trace_gate`
  assertions plus trace README updated.
- **T82-blocked:** `crates/hytale-world/tests/chunk_packets_golden.rs` skips
  with an explicit `T82-blocked` message when the archived
  `Assets/extracted/Server/World/Default` tree is absent, and
  `crates/worldgen-hytale/tests/loader_golden_dump.rs` skips with a
  `T82-blocked` message while `loader.json` still embeds build-258 ids
  (Cold_Barren filling 2619→2631, Rock_Stone 1527→1528). Fast-tier worldgen
  loader tests updated to the refreshed build-299 registry ids
  (Rock_Stone 1528, Rock_Bedrock 449). Worldgen dumpers/fixtures
  (`zoom/climate/loader/chunks`, `chunks-pkts`, slow `testdata/Default`
  suites) remain the archived baseline for T82.

## Verification (session 110)

```sh
HYTALE_JAVA_SOURCE=$HOME/Projects/hytale-shared-source tools/java-dumper/run-assets.sh --check
HYTALE_JAVA_SOURCE=$HOME/Projects/hytale-shared-source tools/java-dumper/run-{entity-gameplay,fluid,block-health,player-data,npc,block-components}.sh --check
cargo run -q -p hytale-server -- --validate-assets
# stores 52, config packets 49 (95 after 67, before 68), tags 593, failures 0
HYTALE_TEST_RUNNER=cargo ./tools/test.sh assets
# 401 passed, 0 failed (plain cargo runner; nextest spawns one pack-loading process per test)
./tools/test.sh fast
# 1715 passed, 36 skipped
cargo test -p hytale-assets -p hytale-entities
# exit 0 (126 passed across test binaries)
cargo test -p hytale-server --lib
# 62 passed
cargo test -p hytale-server --test asset_validation
# 2 passed
HYTALE_TEST_ASSETS=1 cargo test -p client-bot --test auth_join -- --ignored
# 2 passed (updated 49-packet config burst order)
cargo test -p client-bot --test trace_fixture
# 2 passed
HYTALE_TEST_ASSETS=1 cargo test -p client-bot --test trace_gate -- --ignored
# 1 passed (committed trace matches fresh run)
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
git diff --check
```