# T107 — Deferred builtin/adventure module source-delta refresh

**Status:** proposed (deferred scope; only when module selection expands beyond T60)
**Package:** `hytale-npc`, `hytale-world`, `hytale-server`, `hytale-builtin`,
`hytale-interactions`, assets/tests/docs
**Depends on:** T79, T80 (T88 for grid guards when applicable)
**Agent fit:** medium

## Goal

Record and later apply build-299 source deltas for Java builtin/adventure modules
that Rust does not currently port (outside T60's selected module set). Keep the
task list complete and start any module port from build-299 behavior instead of
old sources.

## Current gaps

- **Path:** `PatrolPathMarkerEntity` -> component with v5 codec (`PathId` UUID +
  `PathName`; legacy Path v0-4), legacy path UUID migration (`pathName+worldgenId`,
  strip `~suffix`), `BindReference`, paste ordering BEFORE BuilderTools + async
  compact. Rust has only `hytale-npc/src/path.rs` follower, no marker/component.
- **TriggerVolumes:** protocol enums `TriggerVolumeCooldownMode`,
  `TriggerVolumeEntityTargetType`/`ClientRuleVolumeRule` flag classes replace
  local constants; legacy `PER_ENTITY`/`TOTAL` -> enum compatibility, TargetTypes
  set codec with Player fallback, TimeEffect `DurationSeconds` unit codec,
  main-grid guards; Rust has no runtime (only generated protocol types from T79).
- **Adventure modules:** Beds bed-exit finder/respawn-owner fixes;
  Farming `IsBlockTicking` pause/reschedule + already-fertilized failure + grid
  guards (ticking part overlap T97); Memories unknown-memory preservation;
  Objectives/NPCObjectives marker Targetable/drop/count/transaction fixes;
  NPCReputation; Wilderness markers/fit-heightmap/tracker reload; WorldEvents
  persistence moved to universe resource with `events.json` migration; Camera
  task-registry safety.
- **Small modules:** AugmentBlocks TriggerVolumeSignal/page supplier + manifest
  dependency on TriggerVolumes; Parkour Targetable wrapper; Deployables/Audio/
  Ambience/Locate chunk-grid/targetable/unit-codec adaptations.

## Deliverables

- When a module is selected/ported, start from the build-299 Java files listed
  below and implement its delta: patrol path marker component/codec/migration
  and paste ordering; TriggerVolumes new enums/back-compat/units/grid guards;
  each adventure module fix listed above with tests; small-module adaptations.
- Until selected, keep this packet as the scope/checklist and do not expand
  T60's module set; update `REMAINING.md`/manifest docs as modules land.
- If implementing shared primitives first (e.g. Targetable from T96, dynamic
  sections/grid from T85/T88, TaskRegistry from T86), document dependency links
  and add regression fixtures using refreshed pack assets.

## Read first

- Java: `HytaleServer/builtin/Path/**`,
  `HytaleServer/builtin/TriggerVolumes/**`,
  `HytaleServer/builtin/adventure/{Beds,Camera,Farming,Memories,NPCObjectives,Objectives,NPCReputation,Wilderness,WorldEvents}/**`,
  `HytaleServer/builtin/{AugmentBlocks,Parkour,Deployables,Audio,Ambience,Locate}/**`
- Rust: `crates/hytale-builtin/src/**`, `crates/hytale-npc/src/path.rs`,
  `crates/hytale-world/src/**`, `crates/hytale-server/src/world_thread.rs`,
  `crates/hytale-interactions/src/**`, `REMAINING.md` selected-module list

## Acceptance

```sh
cargo test -p hytale-builtin -p hytale-world -p hytale-server
./tools/test.sh fast
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

- When a listed module is ported, its delta has unit/fixture tests (legacy
  codec migration where applicable) and refreshed-pack coverage; unported modules
  remain explicitly listed in `REMAINING.md` rather than partially stubbed.
- No change to T60's default module selection without updating manifest/docs
  and acceptance tests.

## Notes

- `builtin/HytaleGenerator` and `WorldGenPerformance` remain separate/out of
  scope per T61; this packet is only for modules inside the Rust server's
  builtin catalog when selected.