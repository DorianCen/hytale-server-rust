# T96 — Entity visibility filters, Targetable targeting and nameplate/name color

**Status:** proposed (filed session 110)
**Package:** `hytale-server`, `hytale-entities`, `hytale-world`, `hytale-commands`
(only in-scope surfaces), tests/docs
**Depends on:** T79, T80
**Agent fit:** medium

## Goal

Match new entity visibility/targeting/nameplate behavior in Rust's server model:
pluggable visibility filters, scalable visibility grid semantics, `Targetable`
targeting helpers used by existing commands/systems, and nameplate/player-list
colors.

## Current gaps

- `players.rs::recompute_visibility` is a simple per-player loop; no
  `VisibilityGrid` cell/LOD semantics, `EntityVisibilityFilter` hook, per-entity
  visibility slots or spectator/hidden-player/adventure hide rules.
- No `Targetable` component/spatial index/`TargetUtil` helpers
  (`getTargetableEntitiesInSphere/InBox`, `getTargetVisibleEntity`) or
  `EnsureTargetableSystem`; radius-based entity/debug commands are not mirrored
  (keep T61 creator-tool scope boundaries).
- Rust nameplate is raw component/text; missing `Nameplate.Color`,
  `NameColor` presets (11 RGB constants), color propagation to `NameplateUpdate`
  and `ServerPlayerListPlayer.nameColor`, and list rebroadcast on color change.

## Deliverables

- Nameplate/name color: add color to player/runtime nameplate model, parse
  `Nameplate.Color` from assets/prefabs/NPCs, encode `NameplateUpdate.color` and
  `ServerPlayerListPlayer.nameColor`, expose `NameColor` preset helpers, and
  rebroadcast list entry when color changes; tests for packet fields/change.
- Visibility: implement filter equivalents (hidden players unless markers,
  spectator/adventure/LOD rules) on Rust player/runtime entity registry, with a
  pluggable trait/hook; optionally add cell-grid/bitset diff if scale requires
  it while preserving enter/leave semantics and LOD rules. Ensure entity tracking
  still respects view distance/chunk views.
- Targeting: add `Targetable` marker/component persistence, targetable spatial/
  list lookup helpers, `EnsureTargetable` behavior where applicable; wire into
  existing damage/target/command paths without expanding T61 scope. Tests for
  filters, target sphere/box/visible queries, hidden/spectator/adventure/LOD,
  name color encode/rebroadcast.
- Update docs/task notes; keep existing >player tracking/entity tests green.

## Read first

- Java: `.../modules/entity/tracker/{VisibilityGrid,EntityVisibilityFilter,EntityTrackerSystems}.java`,
  `.../modules/entity/component/Targetable.java`,
  `.../modules/entity/system/{EnsureTargetableSystem,TargetableSpatialSystem}.java`,
  `.../modules/entity/EntityModule.java`, `.../util/TargetUtil.java`,
  `.../entity/nameplate/{NameColor,Nameplate,NameplateSystems}.java`,
  `.../modules/serverplayerlist/*`, `.../modules/entity/player/PlayerSystems.java`
- Rust: `crates/hytale-server/src/{players.rs,session.rs,world_thread.rs}`,
  `crates/hytale-entities/src/**`, `crates/hytale-commands/src/**`,
  `crates/hytale-world/src/**`

## Acceptance

```sh
cargo test -p hytale-server -p hytale-entities
./tools/test.sh fast
cargo clippy -p hytale-server -p hytale-entities -p hytale-commands --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Nameplate/list color packets encode and rebroadcast correctly; presets match
  Java RGB values.
- Visibility filter and Targetable lookup tests cover hide/spectator/adventure/
  LOD and sphere/box/visible queries; existing tracker/player tests stay green.
- No out-of-scope creator/debug command expansion; documented if a command is
  deferred.

## Notes

- `ChunkGridAttachment` visibility integration belongs to T88; map tracker
  visibility to T89 if needed.