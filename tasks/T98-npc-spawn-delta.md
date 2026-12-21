# T98 — NPC and spawn source-delta parity

**Status:** proposed (filed session 110)
**Package:** `hytale-npc`, `hytale-world`, `hytale-server`, `hytale-assets`
(NPC schema), tests/docs
**Depends on:** T80, T85
**Agent fit:** low/medium

## Goal

Mirror build-299 NPC/spawn behavior on landed Rust seams: component/legacy
identity migration, unclamped Y, environment run cursor/recount, beacon/marker
component lifecycle/suppression safety and time/interaction deltas.

## Current gaps

- Java split `NPCEntity` into `NPCComponent` plus deprecated compatibility
  `NPCEntity`; legacy holder `DisplayName`/`UUID`/`Inventory`/`AlarmStore`/
  `WorldGenId`/`FromWorldGen` migrate into components, display name marks Dirty,
  sensor scope binds entity ref. Rust uses JSON `Npc` sidecars with no legacy
  migration/Dirty semantics.
- Movement/spawn vertical bounds are now unclamped (`+-Infinity`) in Java; Rust
  still assumes legacy 10-section/0..320 bounds and lacks decision-maker
  last-used world `Instant` (ms precision) semantics.
- Spawn system: beacons/markers become components with legacy UUID migration/
  implicit components, exhausted manual beacon removal, tracked-position cache
  rebuild/clear unspawnable, duplicate-suppression tolerance, environment run
  cursor across loaded sections + recount queue; Rust uses JSON maps and old
  environment segment counting without cursor/recount queue.
- NPC schema changes (`Other.json` `NPC:Damage` `IncludeDoT`; `NPC:Mount`
  anchor X/Y/Z -> `AnchorNodeName`) and `ContextualUseNPC` server wait/main-grid
  guards not mirrored; flock is rename-only.

## Deliverables

- Implement NPC component data/migration parity where Rust owns stored NPC data:
  handle legacy fields (UUID/display name/inventory/alarm/worldgen ids) on load
  without data loss; maintain display-name dirty/update behavior; entity-scope
  sensor binding equivalent.
- Match unclamped Y spawn/movement/search behavior using T85 dynamic-Y world
  model; decision-maker/state/combat time base uses world clock instant with
  null/future -> +infinity and ms precision; `ContextualUseNPC` waits for server
  data where applicable; guard non-main grid interactions (coordinate T88).
- Implement spawn controller deltas: environment run cursor/environment recount
  queue across loaded sections, beacon/marker component lifecycle (legacy UUID
  migration, implicit components, exhausted beacon removal, dirty persistence),
  tracked-position cache rebuild/clear, safer duplicate suppression.
- Decode/handle new NPC schema fields (`IncludeDoT`, `AnchorNodeName`) and tests
  for legacy migration, unclamped spawn/movement, run cursor/recount, beacon
  exhaustion/removal, suppression safety, time base. Keep existing NPC/spawn/
  scenario tests green.

## Read first

- Java: `HytaleServer/NPC/src/main/java/com/hypixel/hytale/server/npc/{components/NPCComponent,entities/NPCEntity,NPCPlugin,systems/NPCSystems}.java`,
  `.../role/support/{EntityScope,EntitySupport,DisplayNameSupport}.java`,
  `.../decisionmaker/**`, `.../movement/controllers/{MotionControllerWalk,MotionControllerBase}.java`,
  `.../corecomponents/**`, `.../spawning/**`, `.../flock/**`,
  `HytaleAssets/Schema/other.json`
- Rust: `crates/hytale-npc/src/{combat.rs,ecs.rs,builder.rs,path.rs,motion.rs,spawn.rs,spawn_special.rs,spawn_position.rs,spawn_suppression.rs,encounter.rs,blackboard.rs,expr.rs}`,
  `crates/hytale-world/src/world.rs`,
  `crates/hytale-server/src/world_thread.rs`

## Acceptance

```sh
cargo test -p hytale-npc -p hytale-world -p hytale-server --lib
cargo test -p client-bot --test npc_scenario -- --ignored  # if assets available
./tools/test.sh fast
cargo clippy -p hytale-npc -p hytale-world -p hytale-server --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Tests cover legacy NPC field migration, unclamped Y spawn/move, environment
  run cursor/recount, beacon/marker migration/removal/cache rebuild, duplicate
  suppression and time-base semantics.
- New NPC schema fields parse; existing NPC spawning/combat/encounter tests stay
  green; any unported NPC builder/blackboard gaps explicitly listed.

## Notes

- `NPCComponent` rename affects many Java files but rarely behavior; focus on
  observable persistence/spawn/movement/time/interaction deltas.
- Flock type renames need only regression coverage.