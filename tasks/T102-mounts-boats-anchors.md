# T102 — Mounts, boats and seat anchor-node migration

**Status:** proposed (deferred scope; `REMAINING.md` defers full world mounts/vehicles)
**Package:** `hytale-entities`, `hytale-server`, `hytale-assets`,
`hytale-interactions`, tests/docs
**Depends on:** T79, T80, T93
**Agent fit:** medium

## Goal

Prepare/implement the build-299 mount/vehicle and seat model deltas on the
existing rider/seat seam: anchor-node names, `MovementControllerType`, boat
component/interaction, dismount rename and rider/state handling.

## Current gaps

- Java replaced `MountController`/`BlockMountType` with `MovementControllerType`
  (Default/Glider/Mount/Seat/Bed/Minecart/Boat/Passenger); `MountedUpdate` and
  `BlockMount` lose type fields; `MountNPC(293)` loses AnchorX/Y/Z and gains
  nullable `AnchorNodeName`; `MountedComponent` gains `seatIndex`, `anchorNodeName`,
  `movementControllerType`, block/passenger flags; `MountedByComponent` seat
  helpers; `NPCMountComponent` stores `OriginalRole`/`AnchorNodeName`; protocol
  `DismountNPC` -> `Dismount`.
- New `builtin/Mounts/vehicle/{BoatComponent,BoatConstants,BoatSystems,MinecartComponent}.java`,
  `SpawnBoatInteraction`, `OnBoatHit` (3 hits in 10s), duplicate seat guard,
  driver dismount state reset, passenger movement/state ignore, boat head
  rotation, `TeleportRiderWithMount`; `MountGamePacketHandler` handles
  `Dismount`.
- Rust only has rider/seat seam in `crates/hytale-entities/src/movement.rs`
  with movement controller placeholders; no world mounts/vehicles/seat packets
  or boat behavior; asset `MountInteraction`/`AnchorNodeNames` not modeled.

## Deliverables

- Extend mount/seat data model to new controller types, seat index, anchor node
  names, original role; decode/encode `MountNPC`/`MountedUpdate`/`Dismount` and
  mount interaction asset fields (`AnchorNodeNames`, `MovementControllerType`,
  `SpawnBoat`, `AnchorNodeName`) from refreshed pack.
- Implement/port seat rules, duplicate seat guard, driver dismount state reset,
  passenger state/movement ignore, rider teleport-with-mount, block/boat
  movement-controller behavior (buoyancy/gravity/hit limits as scoped), and
  `OnBoatHit` where vehicle entities are enabled; wire NPC role mount/anchor
  restore if NPC mount runtime is in scope.
- Tests for mount codec/seat guard/state handling/interaction encoding; if full
  world vehicles remain deferred, land data-model/asset/protocol parity and
  document the exact deferred runtime pieces rather than claiming completion.

## Read first

- Java: `HytaleServer/builtin/Mounts/**` (vehicle Boat/Minecart, MountSystems,
  `MountGamePacketHandler`, interactions, `OnBoatHit`),
  `HytaleServer/CoreServer/.../modules/entity/...` mount components/systems,
  `HytaleAssets/Schema/common.json` (`MountInteraction`, `MountedUpdate`,
  `MovementControllerType`)
- Rust: `crates/hytale-entities/src/movement.rs`,
  `crates/hytale-server/src/{session.rs,world_thread.rs}`,
  `crates/hytale-assets/src/registry.rs`, protocol mount structs

## Acceptance

```sh
cargo test -p hytale-entities -p hytale-assets -p hytale-server
./tools/test.sh fast
cargo clippy -p hytale-assets -p hytale-entities -p hytale-server --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Mount/seat/controller/anchor asset and packet fields round-trip/encode; seat
  guard/dispatch behavior matches Java for the landed seam.
- Any deferred boat/world-mount runtime behavior is listed explicitly with
  tests skipped/ignored by the existing absence gates, not silently stubbed.

## Notes

- T93 covers ability/mount interaction schema pieces shared with item assets.
- This task may be reduced to model/codec parity if mounts remain out of v1
  gameplay scope; keep the final report honest about runtime coverage.