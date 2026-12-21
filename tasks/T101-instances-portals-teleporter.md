# T101 — Instances, portals and teleporter landed-seam deltas

**Status:** proposed (filed session 110)
**Package:** `hytale-world`, `hytale-server`, tests/docs
**Depends on:** T79, T80, T83
**Agent fit:** medium

## Goal

Apply build-299 deltas to the landed Rust portal/instance/teleporter seams:
safer transfers/spawn search, portal removal timer, seasonal setting
propagation, teleporter warp versioning/orphan cleanup and instance migration
hooks.

## Current gaps

- Instances: `transferToLoadingInstance` returns a future completing once player
  joined or fallback world ready (Rust transfer is synchronous/eventual);
  instance world copies `SeasonalModelAttachmentsEnabled` (T83 flag); load for
  edit rejects immutable asset paths; removal/teleport use task registry/world
  execute; `InstanceMigrateCommand` adds in-place storage migration/RocksDB
  upgrade; timeout codecs use seconds.
- Teleporter: new `Warp.Version = 1`, volatile transform/setTransform,
  legacy warp offset/fix helpers, `OrphanedTeleporterWarps` removes warp
  entities without matching teleporter on chunk-section preload (EARLY event);
  `TeleporterInteraction` skips mounted players; warp command strips quotes/
  rejects blank; placement bounds use `isInsideChunkSection`.
- Portals: `PortalRemovalCondition` timer starts on `PlayerReadyEvent` and
  checks remaining time directly; `PortalSpawnFinder` rewritten (30 attempts,
  heightmap/collision top search, safe loaded column/section hold, chunk-safe
  bounds); `PortalDeviceSummonPage` follows.
- Rust has portal/instance catalog + transfer (`hytale-world/src/instance.rs`,
  `universe_runtime.rs`, `tests/portal_transfer.rs`) but no warp marker/orphan
  cleanup, portal removal timer enforcement, spawn finder, seasonal copy, or
  immutable-asset-edit guard.

## Deliverables

- Instance transfer future/completion + fallback behavior; copy seasonal
  attachment flag into instance worlds; reject load-for-edit of immutable asset
  paths; wire removal/migration hooks (RocksDB migration body can defer to
  T105); adapt timeout units/codecs.
- Portal behavior: removal timer from PlayerReady/remaining-time enforcement;
  safer `PortalSpawnFinder` equivalent with loaded column/section holds and
  30-attempt height/collision search; summon page-related conditions; maintain
  existing portal transfer/return tests.
- Teleporter warp model v1 + legacy offsets/fix, orphan warp cleanup hook on
  section preload, mounted-player skip, command arg quote/blank validation and
  section bounds fix; tests for warp migration/orphan cleanup/transfer/timer/
  spawn search; update docs.

## Read first

- Java: `HytaleServer/builtin/Instances/**`,
  `HytaleServer/builtin/Teleport/**`,
  `HytaleServer/builtin/adventure/Portals/**`,
  `HytaleServer/builtin/adventure/Teleporter/**`
- Rust: `crates/hytale-world/src/instance.rs`,
  `crates/hytale-server/src/{universe_runtime.rs,world_thread.rs,session.rs}`,
  `crates/hytale-server/tests/portal_transfer.rs`,
  `crates/hytale-world/src/world_config.rs`

## Acceptance

```sh
cargo test -p hytale-world -p hytale-server
cargo test -p hytale-server --test portal_transfer
cargo test -p client-bot --test portal_session -- --ignored  # if assets available
./tools/test.sh fast
cargo clippy -p hytale-world -p hytale-server --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Portal transfer/return/timer/spawn-finder tests pass with new loaded-section
  holds; instance seasonal/immutable guards covered; teleporter warp
  migration/orphan cleanup/mounted skip tests pass.
- Existing universe restart/portal loopbacks remain green; migration command
  explicitly reports T105 dependency until RocksDB lands.

## Notes

- Adventure modules Beds/Farming/Memories/Objectives/Wilderness/WorldEvents are
  out of scope here; see T107 deferred module refresh.