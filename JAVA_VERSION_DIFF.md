# Java shared-source delta — 2026-10-14 → 2026-12-14 (build 258 → 299)

**Status:** refreshed 2026-12-21 (T78/T79, session 110)
**Question:** does the newer Java shared source change the protocol, assets or
runtime behavior that the Rust server ports?

## Inputs

| Input | Path | Commit | Date |
|---|---|---|---|
| Archived reference (old asset/worldgen goldens + rollback) | `.hytale-source/hytale-shared-source` | `387dc7e0a` | 2026-10-14 |
| New release reference (build 299) | `~/Projects/hytale-shared-source` (branch `release`) | `57ef9e20b` | 2026-12-14 |
| Newer pre-release branch (out of scope for this baseline) | `origin/pre-release` in the same checkout | `fd0627922` | 2026-12-17 |
| Rust asset pack (default, T80-installed) | `Assets/extracted` / `Assets/Assets.zip` | built from `57ef9e20b` (T78 builder) | 2026-12-21 |
| Archived old pack (rollback) | `target/assets-archive-build258/` | matches `387dc7e0a` | 2026-10-14 |
| Pack provenance | `target/assets-build299/provenance.json` | commit/counts/hashes | 2026-12-21 |

The archived checkout stays under `.hytale-source/` for the old goldens and
rollback. Tools select the new checkout with `HYTALE_JAVA_SOURCE` (for example
`HYTALE_JAVA_SOURCE=~/Projects/hytale-shared-source`) or `--source`. The
pre-release branch is already at build 321 / CRC `3515700416`; it is **not**
part of this release-to-release baseline and must not be mixed into the
build-299 protocol/asset regeneration.

Reproduce the comparison:

```sh
tools/compare-java-versions.py \
  .hytale-source/hytale-shared-source \
  ~/Projects/hytale-shared-source \
  Assets/extracted
```

Use `--all` to print every changed/added/removed path instead of the sample.

## Result 1 — the wire protocol is incompatible with build 258

```text
protocol-version.json: old crc=3908406161 build=258; new crc=2063586476 build=299; identical=False
ProtocolSettings:
  crc: 3908406161 -> 2063586476
  version: 3 -> 3
  build: 258 -> 299
  packets: 389 -> 395
  structs: 445 -> 466
  enums: 177 -> 186
  max_packet_size: 1677721600 -> 1677721600
Protocol: files 883 vs 913; changed 148; left-only 4; right-only 34
```

- T79 regenerated the Rust codecs, protocol fixtures and protocol tests to
  build 299 (`CRC = 2063586476`, `BUILD_NUMBER = 299`) and adapted consumers
  mechanically. The previous build-258 pin (`CRC = -386561135`) was replaced;
  wire layouts changed, so this was not a drop-in client bump. New packet
  semantics remain follow-ups (T85/T88/T91/T92/T96/T103/T104).
- Packet set changes (395 total):
  - added `UpdateInputActionConfigs` (95, compressed), `AddBoundedChunkGrid`
    (124, `Chunks`), `RemoveChunkGrid` (125, `Chunks`), `ClientInputAction`
    (126, ToServer), `SpawnFluidParticleSystem` (186),
    `RegisterServersideGlobalResources` (237),
    `UnregisterServersideGlobalResources` (265);
  - removed `ApplyKnockback` (164);
  - renamed/repurposed `ExecuteServersidePageCommand` (206) →
    `NotifyServersideUIPropertyChanged`, `ExecuteServersideHudCommand` (207) →
    `ExecuteServersideUICommand`, `DismountNPC` (294) → `Dismount`.
- Wire-breaking layout/field changes:
  - `EntityStatUpdate` became a union with 10 subtypes
    (`Init/PutModifier/RemoveModifier/Add/Set/Min/Max/Minimize/Maximize/Reset`);
    `EntityStatOp` was removed;
  - `chunkGridNetworkId:int` was added to 20 chunk/block/height/fluid/animation/
    damage packets and `AttachedChunkGridNetworkId:int?` to particle/3D-sound
    packets; `JoinWorld` lost `MinSectionY`/`MaxSectionY`;
  - `MovementStates` grew from 4 to 5 bytes (`Passenger`, `TurningLeft`,
    `TurningRight`), shifting `ClientMovement`/`MovementStatesUpdate`/
    `MountMovement`;
  - 31 asset `Update*` packets lost `MaxId`; `UpdateItemCategories` became
    non-nullable; many fields changed required/nullable status;
  - `MountNPC` anchors became `AnchorNodeName`; `MountedUpdate`/`BlockMount`
    replaced `MountController`/`BlockMountType` with `MovementControllerType`;
  - `SyncInteractionChain` gained nullable `InputActionId`/`InputActionTrigger`;
    interaction chain structs gained grid IDs;
  - model/effect/emote/particle/projectile/item/ability structures gained
    `BlockCollisionEffects`, `ConditionalAttachments`, `ItemAttachments`,
    `HitSphere`/`HitBoxScale`/`MinimumHitBoxDimension`, `DescriptionValues`,
    `ItemEffectsTooltip`, etc.;
  - `NameplateUpdate.Color`, `ServerPlayerListPlayer.NameColor`,
    `UpdateBossBar.Progress`, `PlayerInputActionEvent` fields,
    `SyncPlayerPreferences.AutoRefillHotbar`, `ClientTeleport.IsMountedTeleport`
    and `DisplayDebug.Text` (4096-byte limit) were added;
  - UI packets were replaced/unified and serverside global-resource packets
    added (Java marks this preview feature not production-ready).
- No protocol channel or stream type was added/removed. Java IO adds
  `ConnectionHandler.handlesPacket(int)` pre-buffer/pre-decompression checks,
  `StreamPriority`, and arm64 zstd natives; Rust transport handler allowlists
  are tracked in **T103**.
- Protocol tooling handles the new source shape: `protocol-dumper` and
  `protocol-gen` regenerate 395 packets / 480 IR structs / 181 IR enums without
  parser changes. T79 completed the mechanical consumer adaptation; T80
  re-baselined the asset golden `.bin` payloads and non-worldgen fixtures
  against the installed build-299 pack.

## Result 2 — assets, schemas and stores changed substantially

```text
HytaleAssets/Schema JSON: files 119 vs 131; changed 32; added 13; removed 1
Asset stores: registrations 54 vs 55; changed 0; added 1; removed 0
Server JSON old -> new: changed 1448; added 8075; removed 12630
Rust Server JSON vs old: common 36498; same 36498; different 0
Rust Server JSON vs new: common 23868; same 22420; different 1448; new-only 8075
```

- Schema files: +13 (`BlockMask`, `CaveNodeAsset`, `CaveTypeAsset`,
  `ClimateMaskAsset`, `CoverAsset`, `InputActionDefinition`, `NoiseAsset`,
  `PrefabPatternAsset`, `UniquePrefabAsset`, `WorldGenBiomeAsset`,
  `WorldGenLayerAsset`, `WorldGenWorldAsset`, `ZoneAsset`), −1
  (`WorldGenModifier`), 32 modified (including `common.json`, `Item`,
  `EntityEffect`, `ModelAsset`, `ProjectileConfig`, `FluidFX`,
  `BlockParticleSet`, `Interaction`, `InstanceConfig`, `EmoteAsset`,
  `CraftingRecipe`, `MovementConfig`, `SpawnMarker`, `WorldEventAsset`).
- Store inventory grows from 54 to 55 with `InputActionDefinition` (path
  `InputActions`, `IndexedLookupTableAssetMap`, `InputActionPacketGenerator`,
  `loadsAfter` `RootInteraction`); 40 stores have packet generators (was 39).
  Vanilla has no `Server/InputActions` instances yet, but Java emits the empty
  config init packet.
- Server layout: `Server/World` (12,145 files) is removed and replaced by
  `Server/WorldGen` (6,212 files: Worlds, Zones, Biomes, Layers, CaveNodes,
  CaveTypes, BlockMasks, Noises, ClimateMasks, PrefabPatterns, Covers,
  UniquePrefabs, MaskImages). `Server/Prefabs` 9,408 → 10,089,
  `Server/Item` 7,731 → 7,772 (items 3,960 → 3,973), `HytaleGenerator` 351 → 771,
  `Instances` 413 → 477, `NPC` 1,860 → 1,861, `Particles` 3,356 → 3,398.
  Overall `HytaleAssets`: Common 28,473 → 28,851, Cosmetics 85 → 103,
  Server 40,177 → 35,534, Schema 122 → 134 files.
- The shared-source tree does not contain `CommonAssetsIndex.hashes`. T78 adds
  `tools/build-asset-pack.py` to generate a deterministic stored zip + extracted
  tree + sorted `<sha256> <Common-relative path>` hash index + `manifest.json`;
  the staged build-299 pack is `target/assets-build299/` (64,484 pack files,
  28,851 Common hashes, 64,486 zip entries, 4,015,233,787 bytes, zip SHA-256
  `d9e220e2a7c275acb2ecf2d3300c970971f5525e416dfdb977e3b1d9e47b62de`).
  T80 installed that pack as the default `Assets/Assets.zip` and
  `Assets/extracted`; the old pack is archived in
  `target/assets-archive-build258/` for rollback. Re-running
  `compare-java-versions.py` after installation reports
  `Rust Server JSON vs new: common 31943; same 31943; different 0; rust-only 0`.
- Rust parser gaps addressed by T80:
  `Server/Item/Block/Particles/Water.json` uses
  `BlockParticleEvent.SourceGeneration`, previously rejected by
  `hytale-assets::packets::child`; `Player.json` animation defaults also changed
  (`Looping=true`, `BlendingDuration=0.2`, `PassiveLoopCount=1`).
- New content exercises `EntityEffect.ModelAttachments/CosmeticsToHide`
  (`Attachment_Test.json`), `ProjectileConfig.HitSphere/HitBoxScale/
  MinimumHitBoxDimension` (`WindStrike`), `ModelAsset.BlockCollisionEffects`
  (`Boat.json`) and `ConditionalAttachments` (six seasonal/intelligent models).
- Stale partial `Assets/Common` and `Assets/Server` copies were verified
  byte-identical to `Assets/extracted/{Common,Server}` and removed in T78.

## Result 3 — server code deltas and Rust impact

The Java source delta (586 CoreServer changes, 159 NPC changes, 747 builtin
changes) is a major update, not content-only. T78 only stages tooling/oracle
baselines; the port work is split across tasks T78–T107 on
[`tasks/README.md`](tasks/README.md):

| Area | Key Java change | Task |
|---|---|---|
| Tooling/oracle | source-root override, Java oracle build, quarantined old worldgen dumpers, pack builder, comparison/store scripts, docs | T78 |
| Protocol | build 299 regeneration, 7 added / 1 removed / 3 renamed packets, union/field changes, consumer adaptation | T79 |
| Assets/goldens | new pack, 131 schemas/55 stores, `InputActionDefinition`, `SourceGeneration`, required fields/defaults, golden refresh | T80 (done) |
| Worldgen | old folder loader replaced by 12 `Server/WorldGen` asset stores + rewritten `builtin/WorldGenerator`, cave surface/work items/reload/goldens | T81 and T82 (done: 12-store loader/validator, provider selection, asset-graph runtime, runtime deltas, build-299 goldens) |
| World config | `WorldConfig` v5, 3D `Box` regions, `IsSeasonalModelAttachmentsEnabled`, provider identity | T83 (done: v5 fixture, v4 migration, helpers) |
| Storage | section `Entity`/`BlockComponent`/`PendingSpawn`, legacy column-component splitter migration, Tree heightmap codec | T84 |
| Chunk model/grids | arbitrary-Y cubic sections, `chunkGridNetworkId`, chunk-grid lifecycle, WorkPool/scheduler, bounded grids/`ChunkTracker`, cubic map images, backups/verify/recovery | T85–T90 |
| Gameplay/network | input actions, polymorphic entity stats, item/ability tooltips, inventory metadata/auto-refill, swept-sphere/`HitSphere`/knockback, visibility/`Targetable`/name colors, fluid ticker/source generation, NPC/spawn deltas, crafting batch, instances/portals/teleporter, security/whitelist hardening | T91–T101, T103 |
| Model/effects | conditional/seasonal attachments, block collision effects, entity-effect/emote/particle fields, Ogg Vorbis validation | T99 |
| Deferred/optional | mounts/boats, serverside UI v2, RocksDB provider, updater/launcher flow, unported builtin/adventure modules | T102, T104–T107 |

Notable non-protocol behavior changes worth calling out:

- New `Server/InputActions` store, `ClientInputAction` handler rate/held/override
  rules, `InteractionType.ServerInputAction`, and interaction/variable chain
  fields (**T91**).
- `EntityStatUpdate` union + `EntityStatMap` merge/triple/death-gating rules
  (**T92**).
- New item/ability tooltip collectors/exporters and ability interaction fields
  (**T93**), item metadata validation/auto-refill/backpack notices (**T94**).
- Swept-sphere/rotated detail-box collision, projectile hit spheres, angled/
  radial knockback and removal of server-side knockback prediction (**T95**).
- `VisibilityGrid`/`EntityVisibilityFilter`/`Targetable` and nameplate/name
  colors (**T96**).
- Fluid `BreakBlockTag`/`CanGenerateSources`/partial-hitbox footprints, generated
  boundary settling, save-dirty and `IsBlockTicking` pause gates (**T97**).
- `NPCEntity` → `NPCComponent` split with legacy migration, unclamped Y,
  environment run cursor/recount queue, component beacons/markers (**T98**).
- Whitelist as permissions group `hytale:Whitelist` with lock/unlock commands and
  `permissions.json` v1 migration; certificate-binding mismatch distinction;
  handler packet allowlists (**T103**).
- WorldGen source moved to `builtin/WorldGenerator`; the old
  `testdata/legacy/build258/Default` folder layout is no longer generated by the new source.

## Tooling baseline status (T78)

- `tools/java-dumper/run.sh`, `tools/java-baseline.sh`,
  `tools/asset-golden-dumper/extract_stores.py`, `tools/compare-java-versions.py`
  and `tools/protocol-dumper` honor `HYTALE_JAVA_SOURCE` / `--source` without
  touching the archived checkout.
- `tools/build-asset-pack.py` builds the deterministic staged pack described
  above; `target/assets-build299/provenance.json` records the source commit and
  hashes. The old `Assets/Assets.zip` match to old fixtures is the rollback.
- The build-299 Java oracle was built at
  `~/Projects/hytale-shared-source/HytaleServer/dist/HytaleServer/HytaleServer.jar`
  (122 MB; offline Maven failed on an uncached `maven-jar-plugin:3.5.1`, online
  `mvn -DskipTests package` succeeded). Non-worldgen Java dumpers compile
  against the new source; the old folder-worldgen dumpers are quarantined in
  `tools/java-dumper/src/worldgen/java/` behind `-Pworldgen` for the archived
  checkout; T82 added the asset-graph equivalents in `src/build299/java/`
  (the archived checkout still selects the old profile automatically). `WorldConfigDumper` compiles against both trees via a
  reflective 2D→3D Box bridge; T83 regenerated the committed world config golden
  as Version 5 (3D boxes + seasonal flag) and kept the v4 document as the
  migration fixture `config-v4.json`.
- T79 (protocol build 299) is done: protocol IR/generated Rust, protocol
  tests, client-bot defaults, mechanical consumers and the regenerated trace
  fixture are updated. T80 (asset pack + non-worldgen asset/gameplay goldens)
  installed the build-299 pack and replaced the stale build-258 asset packet
  binaries plus registries/entity/fluid/NPC/player/block-component fixtures
  (55-store inventory in the index). T81 landed the 12-store
  `Server/WorldGen` loader/validator and provider selection; T82 landed the
  asset-backed runtime, cubic providers, runtime deltas, build-299 worldgen
  dumpers and regenerated goldens, while the old
  `testdata/legacy/build258/Default` folder layout and its old goldens remain
  explicitly versioned legacy fixtures. T83 moved `WorldConfig` to v5 (3D
  block-coordinate Box regions with inclusive max corners, seasonal model
  attachment flag, v0-v4 migration and WorldGen/ChunkStorage identity helpers),
  refreshed the Java v5 golden and kept the v4 migration fixture.
