# T79 — Protocol build 299 regeneration and consumer adaptation

**Status:** done (session 110)
**Package:** `hytale-protocol`, `hytale-assets`, `hytale-world`,
`hytale-server`, `hytale-net`, `tools/client-bot`, `testdata/golden/server/protocol`, docs
**Depends on:** T78
**Agent fit:** medium

## Goal

Replace the build-258 wire pin with shared-source build 299 (`57ef9e20b`,
CRC `2063586476`, 395 packets / 466 declared structs / 186 declared enums) by
regenerating the protocol IR and Rust codecs, updating mechanical consumers and
restoring a compiling workspace. New feature semantics beyond compile/round-trip
needs belong to the follow-up tasks.

## Current gaps

- Protocol is **not wire-compatible** with build 258: build/CRC changed,
  `EntityStatUpdate` became a 10-subtype union (`EntityStatOp` removed),
  `MovementStates` grew 4->5 bytes, `chunkGridNetworkId` was added to 20
  chunk/block/height/fluid/animation/damage packets, `AttachedChunkGridNetworkId`
  to particles/3D sound, `JoinWorld` dropped min/max section Y, `MountNPC`
  anchors became `AnchorNodeName`, 31 asset `Update*` packets lost `MaxId`,
  `SyncInteractionChain`/`InteractionChainData`/`SyncData` grew fields, and
  several structs/fields changed required/nullable status.
- Packet set: +7 (`UpdateInputActionConfigs` 95 compressed,
  `AddBoundedChunkGrid` 124 Chunks, `RemoveChunkGrid` 125 Chunks,
  `ClientInputAction` 126 ToServer, `SpawnFluidParticleSystem` 186,
  `RegisterServersideGlobalResources` 237,
  `UnregisterServersideGlobalResources` 265), -1 (`ApplyKnockback` 164),
  renames/repurposes (`ExecuteServersidePageCommand` 206 ->
  `NotifyServersideUIPropertyChanged`, `ExecuteServersideHudCommand` 207 ->
  `ExecuteServersideUICommand`, `DismountNPC` 294 -> `Dismount`).
- Committed IR/generated Rust/tests/client-bot/trace fixture pin build 258 and
  old types; `hytale-assets` (~49 compile errors), `hytale-world` chunk packet
  builders, `hytale-server` session/player/world literals and `client-bot` fail
  against regenerated code.
- `protocol-dumper`/`protocol-gen` already parse/generate the new source without
  tool changes (verified read-only: 395/480/181 IR; 23 files).

## Deliverables

- Regenerate with the new source:
  - `protocol-dumper inventory/connection/all` into
    `testdata/golden/server/protocol/{inventory,connection,protocol}.json`
    (inventory 395 packets / 464 parsed structs / 181 parsed enums / 23 other /
    1063 total; `protocol.json` 395/480/181; use portable `meta.source`).
  - `protocol-gen all --ir testdata/golden/server/protocol/protocol.json --out crates/hytale-protocol/src/generated`;
    verify `protocol-gen --check`. Generated files remain write-only.
- Update `crates/hytale-protocol/tests/{registry,full,fuzz_decoder,connection}.rs`
  counts/settings/sample initializers and add round-trip/depth tests for the new
  union/structs/inputs; update `README.md`/fixture README counts/paths.
- Update `tools/client-bot/src/lib.rs` defaults to CRC `206_358_6476` / build
  `299`, README/trace tests, and regenerate the trace fixture later with the
  build-299 server/pack flow (coordinate T80; never hand-edit hashes).
- Adapt all mechanical workspace compile breaks while preserving behavior:
  removed/renamed packets, `EntityStatUpdate` union construction, 31 asset
  encoders dropping `max_id`, `ItemCategory`/`ItemSoundSet`/`FluidFX`/`AmbienceFX*`
  required fields, `ParticleAnimationFrame` `Rangeb`, `Particle.AnimationFrames`
  required map, chunk-grid IDs (`0` for main grid), `JoinWorld`, `ServerMessage`,
  `UpdateKnownRecipes`, `UpdateTime`, `UpdateBossBar.progress`,
  `ClientTeleport.is_mounted_teleport`, `SyncPlayerPreferences.auto_refill_hotbar`,
  `ServerPlayerListPlayer.name_color`, `NameplateUpdate.color`,
  `SyncInteractionChain` input-action fields, `ServerSetBlock/Fluid`, etc.
- Update protocol-related docs (`ARCHITECTURE.md`, `GOLDEN_DATA.md`,
  `README.md`, `PORTING.md`) and leave explicit hand-off notes for feature tasks
  (T85/T88/T91/T92/T96/T99/T103/T104). Do not add empty fake behavior for new
  packets unless needed to compile/validate.
- Keep `assets` golden payloads/build-codec coupling in mind: do not merge T79
  alone with stale build-258 `.bin` fixtures; land/coordinate with T80.

## Read first

- New source: `Protocol/protocol-version.json`, `Protocol/Hytale.Protocol/**`,
  `HytaleServer/Protocol/target/generated-sources/java/com/hypixel/hytale/protocol/**`
  (tracked upstream), `HytaleServer/Protocol/src/main/java/com/hypixel/hytale/protocol/io/**`
- Rust: `tools/protocol-dumper/`, `tools/protocol-gen/`,
  `testdata/golden/server/protocol/`, `crates/hytale-protocol/`,
  `crates/hytale-server/src/{session.rs,players.rs,player_gameplay.rs,world_thread.rs,session.rs}`,
  `crates/hytale-assets/src/packets/`, `crates/hytale-world/src/chunk/{packet,stream}.rs`,
  `tools/client-bot/src/lib.rs`

## Acceptance

```sh
cargo run -p protocol-gen -- --check
cargo test -p protocol-dumper -p hytale-protocol
cargo check --workspace
cargo test -p client-bot --test trace_fixture
./tools/test.sh fast
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Generated code matches the new IR; settings assert CRC `206_358_6476`, build
  `299`, packet count `395`, declared struct `466`, enum `186`.
- Workspace compiles; protocol tests/round-trips for changed/new types pass;
  client-bot reports new constants; fixture regeneration is deterministic.
- No old build-258/CRC assertions remain outside historical fixtures/task notes.

## Landed (session 110)

- **Protocol IR and generated Rust:** regenerated `testdata/golden/server/protocol/{inventory,connection,protocol}.json`
  from `~/Projects/hytale-shared-source` (`57ef9e20b`, build 299, CRC
  `2063586476`; normalized `meta.source` = `HytaleServer/...`). Counts:
  `protocol.json` 395 packets / 480 structs / 181 enums; `inventory.json`
  395 packets / 464 parsed structs / 181 parsed enums / 23 other / 1,063 total
  (declared 466 structs / 186 enums); `connection.json` 8 packets / 5 enums.
  Regenerated all 23 files in `crates/hytale-protocol/src/generated/**`;
  `protocol-gen --check` passes.
- **Protocol tests:** `tests/registry.rs` settings/counts and build-299 packet
  add/remove/rename assertions (95/124/125/126/186/237/265; removed 164;
  repurposed 206/207/294); `tests/full.rs` fixes and round-trip coverage for
  all 10 `EntityStatUpdate` subtypes, `InputActionConfig`/`UpdateInputActionConfigs`,
  `ClientInputAction`, chunk-grid IDs and `AddBoundedChunkGrid`/`RemoveChunkGrid`,
  5-byte `MovementStates`, `SpawnFluidParticleSystem`, interaction-chain
  input-action fields, required `ItemBase`/`ItemCategory`/`Particle` shapes and
  `Rangeb` particle frames; `tests/fuzz_decoder.rs` covers the new inbound
  packets/nested `UIDataValue`; `tests/connection.rs` sample build is 299.
- **Consumer adaptation (mechanical only):**
  - `hytale-assets`: removed `max_id` from the 31 packets that dropped it (kept
    where still declared), required-field unwraps/defaults, new fields
    (`effects_tooltip`, `description_values`, `EntityEffect.model_attachments`/
    `cosmetics_to_hide`, `ProjectileConfig` hit-box fields) defaulted safely,
    `Rangeb` conversion, tests compile; stale asset-golden decode test is gated
    with the other asset tests (`HYTALE_TEST_ASSETS=0`) until T80.
  - `hytale-world`: main chunk-grid ID `0` on `SetColumn`/`SetChunk`/
    `SetChunkTintmap`/`SetChunkEnvironments`/`SetFluids`/`SetAbsentChunks`/
    `UnloadChunk` packet builders.
  - `hytale-server`: `EntityStatUpdate` union mapping (`Init/Add/Set/Minimize/
    Maximize/Reset`), required/optional/nullability and new fields across
    session/players/world_thread (`JoinWorld`, `UpdateTime`, `ServerMessage`,
    `UpdateKnownRecipes`, `UpdateBossBar.progress`, `ClientTeleport`,
    `ServerPlayerListPlayer`, `NameplateUpdate`, `SyncInteractionChain`,
    chunk-grid IDs, attached grid IDs). Tests adapted; no feature semantics
    added.
  - `client-bot`: build-299 defaults already derive from generated settings,
    updated new-field literals and MESSAGE/UpdateTime/block-damage decoding;
    regenerated `testdata/golden/server/trace/v1-lifecycle.jsonl` through the
    live trace gate at build 299 (267 records; header CRC `2063586476`/build
    `299`), never hand-edited hashes. Normalized trace fixtures now zero/omit
    `ts_ms` so committed output is deterministic; `trace_gate` edits stay in
    the preloaded spawn chunk (-1,-1) at view radius 0 (avoids racing the
    world-thread view change after T75 spawn-provider parity).
- **Docs/hand-offs:** updated `README.md`, `ARCHITECTURE.md`, `GOLDEN_DATA.md`,
  `PORTING.md`, `JAVA_VERSION_DIFF.md`, `NEXT_STEPS.md`,
  `testdata/golden/server/README.md`, protocol/trace READMEs and client-bot
  README. Asset `.bin`/worldgen fixtures remain archived build-258 data for
  T80/T82.

### Hand-off notes for feature tasks

- **T85/T88:** chunk-grid IDs are encoded as main-grid `0`; attached grid IDs
  are `None`. No cubic-section or bounded-grid semantics were added.
- **T91:** `SyncInteractionChain` acks use `input_action_id: None` +
  `InputActionTrigger::Started`; `UpdateInputActionConfigs`/`ClientInputAction`
  are generated and fuzz-covered only; store/packet runtime is T91.
- **T92:** `StatUpdate` maps mechanically to init/add/set/minimize/maximize/reset
  union variants with `predictable: false`; modifier updates, merge/death rules
  and triples remain T92.
- **T96:** nameplate/player-list colors remain `None`.
- **T99:** new model/effect/emote/item/projectile fields are compiled with safe
  defaults; real parsing/encoding/validation is T80/T93/T95/T99.
- **T103/T104:** no `handlesPacket` IO allowlist or UI v2 behavior was added;
  new packets/fields are wire-compatible only.
- **T102:** mounted teleport flag stays `false`.

## Verification (session 110)

```sh
cargo run -p protocol-gen -- --check
# generated sources are up to date
cargo test -p protocol-dumper -p hytale-protocol
# protocol-dumper 8 passed; hytale-protocol 46 passed (2 unit, 7 connection,
# 18 full, 2 fuzz, 11 io, 6 registry)
cargo check --workspace --all-targets
# exit 0 (only pre-existing manifest unused-dependency warnings)
cargo test -p client-bot --test trace_fixture
# 2 passed (build-299 header fixture, no ts_ms)
HYTALE_UPDATE_TRACE=1 cargo test -p client-bot --test trace_gate -- --ignored
# passed; updated 267 records
./tools/test.sh fast
# 1711 passed, 36 skipped
cargo clippy --workspace --all-targets -- -D warnings
# exit 0
cargo fmt --all -- --check
# clean
```

- Asset-gated `cargo test -p hytale-assets` fails only on stale build-258
  golden `.bin` decoding until T80 regenerates them with the build-299 pack;
  fast tier passes.

## Notes

- Pre-release `fd0627922` (build 321) must not be mixed into this regeneration.
- New `handlesPacket` IO prechecks and new inbound packet semantics are T103/
  T104/T91; protocol layout only here.