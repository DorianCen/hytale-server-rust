# T92 — Entity stats replication v2

**Status:** proposed (filed session 110)
**Package:** `hytale-entities`, `hytale-server`, `hytale-assets`,
`hytale-protocol` (consumer), tests/docs
**Depends on:** T79, T80
**Agent fit:** medium

## Goal

Port build-299 polymorphic `EntityStatUpdate` wire/domain behavior and
`EntityStatMap` merge/death semantics used for player and NPC replication.

## Current gaps

- Rust `crates/hytale-entities/src/stats.rs` uses old `StatOp` +
  `StatUpdate { op, before, value }`; no `PutModifier`/`RemoveModifier`/`Min`/
  `Max` variants, no predictable/shared split, no self-value triples
  (before/result/min), no Java merge rules.
- `hytale-server/src/{player_gameplay.rs,players.rs,session.rs,world_thread.rs}`
  build old flat `EntityStatUpdate` with `EntityStatOp` (removed in build 299).
- Death logic lacks Java `canCauseDeath(update, previous, result, min)` gating
  and `EntityStatType` finite/min<=max validation.
- New protocol union `EntityStatUpdate` has 10 subtypes:
  Init(value, modifiers), PutModifier(key, modifier), RemoveModifier(key),
  Add(amount), Set(value), Minimize, Maximize, Reset, Min(value), Max(value),
  each with `predictable`; old `EntityStatOp` removed.

## Deliverables

- Model Rust update enum/variants mirroring protocol subtypes with predictable
  flags and value/result/min tracking; update encoding/decoding tests for all
  variants.
- Port `EntityStatMap` merge algorithm exactly: Init collapse; Add merges only
  same-sign non-predictable; Set converts to Add; Min/Max not merged; modifiers
  never merge; Minimize/Maximize/Reset replace non-Init; predictable not merged;
  shared update splitting/copy semantics; self-value triples.
- Port `canCauseDeath` death gating (only health-decreasing updates;
  compare result against effective min) and `EntityStatType` validation
  (finite min/max, min<=max) in asset loading; add tests for Add negative/zero,
  Set/Min/Max <= min, modifier lowering, non-lethal updates.
- Update player/NPC replication paths (`player_gameplay.rs`, `players.rs`,
  `session.rs`, `world_thread.rs`, tests) to new variants; keep existing
  health/effects/respawn behavior green.

## Read first

- Java: `.../modules/entitystats/{EntityStatMap,EntityStatsSystems}.java`,
  `.../modules/entitystats/asset/EntityStatType.java`,
  `.../asset/type/entityeffect/config/EntityEffect.java`,
  protocol `EntityStat*Update.java` in new checkout
- Rust: `crates/hytale-entities/src/{stats.rs,damage.rs,effects.rs}`,
  `crates/hytale-server/src/{player_gameplay.rs,players.rs,session.rs,world_thread.rs}`,
  `crates/hytale-assets/src/packets/*`, `crates/hytale-protocol/tests/*`

## Acceptance

```sh
cargo test -p hytale-entities -p hytale-server
cargo test -p hytale-assets
./tools/test.sh fast
cargo clippy -p hytale-entities -p hytale-server --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Every update variant and merge/no-merge rule has matching tests; shared stat
  updates split and encode like Java.
- Death triggers only on health-decreasing updates and clamps to effective min;
  invalid stat type bounds rejected at asset load.
- Existing damage/respawn/effect tests updated and green; NPC stat snapshots
  carry correct triples/updates.

## Notes

- Protocol layout is T79; this task owns domain semantics and packet construction.