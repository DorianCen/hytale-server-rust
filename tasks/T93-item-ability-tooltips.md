# T93 — Item/ability tooltips, description metadata and ability interaction deltas

**Status:** proposed (filed session 110)
**Package:** `hytale-assets`, `hytale-interactions`, `hytale-entities`,
`hytale-server`, tests/docs
**Depends on:** T79, T80
**Agent fit:** medium

## Goal

Bring item asset encoding and ability/effect description data to build-299
parity: new item fields, `ItemEffectsTooltip` collector/encoding,
`DescriptionExporter/Sink` values, ability description values and ability
interaction schema changes.

## Current gaps

- `crates/hytale-assets/src/packets/item.rs` hardcodes `pullback_config: None`,
  lacks `effects_tooltip` and ability `description_values`; new Item fields
  `PullbackConfig`, `ClipsGeometry`, `RenderDeployablePreview`, `HudUI`,
  `DisplayEntityStatsHUD`, `DropOnDeath`, `EffectsTooltip` need parse/encode.
- No `ItemEffectsTooltipCollector` (chain walk depth 64/cycle guard, dedupe,
  localization params `value/interval/durationClockStyle/durationSeconds/total`,
  cooldown from `TriggerCooldownInteraction`), no `DescriptionExporter/Sink`
  for DamageEntity/AOECircle/ApplyEffect/Select/EntityEffect values.
- `ApplyEffectInteraction` adds `TooltipKey`/`TooltipParamPrefix`, duration
  attribute multiplies authored/asset duration (ignored for infinite); tooltip
  params; ability fields `AbilityEffects` rename, `SpawnMode`, `ForkProjectile`,
  projectile scale validation, launcher `Ref`.
- `ItemCategory` lacks Java unique-id validation/non-null checks/child sort
  (Order, nulls last); `ItemDrop`/`MaterialQuantity` validators absent; no
  ability runtime description collector (builtin/Abilities) in Rust.
- `ItemAbility.DescriptionValues` and `ItemEffectsTooltip` are new protocol
  structs; `ItemAbility` grows var field/offset.

## Deliverables

- Decode/validate/encode new item fields, `ItemEffectsTooltip` (effects +
  cooldownS), `ItemAbility.DescriptionValues` (`AbilityDescriptionValue`:
  attribute/value/scaling), `ItemCategory`/`SubCategoryDefinition` IDs,
  `ItemDrop`/`MaterialQuantity` validation hooks.
- Implement item/ability tooltip collector + description exporter/sink path
  with cycle/depth/dedupe tests and localization parameter formatting; wire
  `ApplyEffectInteraction` tooltip fields/duration attribute semantics and
  ability interaction fields (`AbilityEffects`, `SpawnMode`, `ForkProjectile`,
  scale validation) decode/behavior where Rust interacts/executes effects.
- Add field/golden tests against refreshed pack and representative items
  (consumables, ability items, new tooltip/drop fields); keep unknown/optional
  behavior safe; update `hytale-assets` encoder, `hytale-interactions` executor
  and any effect application paths/tests.

## Read first

- Java: `.../asset/type/item/config/effectsTooltip/*`,
  `.../asset/type/item/config/{Item,ItemCategory,CoreItemAbility,SupportItemAbility,ItemDrop}.java`,
  `.../modules/item/ItemModule.java`,
  `.../modules/interaction/interaction/config/data/{DescriptionExporter,DescriptionSink}.java`,
  `.../none/simple/ApplyEffectInteraction.java`,
  `.../server/DamageEntityInteraction.java`,
  `.../selector/AOECircleSelector.java`, `.../none/SelectInteraction.java`,
  `.../asset/type/entityeffect/config/EntityEffect.java`,
  `HytaleServer/builtin/Abilities/**`
- Rust: `crates/hytale-assets/src/packets/{item.rs,mod.rs}`,
  `crates/hytale-interactions/src/{catalog,executor,combat}.rs`,
  `crates/hytale-entities/src/effects.rs`,
  `crates/hytale-server/src/{player_gameplay.rs,world_thread.rs}`

## Acceptance

```sh
cargo test -p hytale-assets -p hytale-interactions -p hytale-entities -p hytale-server
./tools/test.sh fast
cargo clippy -p hytale-assets -p hytale-interactions -p hytale-entities -p hytale-server --all-targets -- -D warnings
cargo fmt --all -- --check
```

- New item/ability/tooltip fields round-trip/encode with field-level fixture
  parity; collector messages/params/cooldown match Java for representative
  chains with cycle/depth tests.
- `DurationAttribute` multiplies finite durations (including asset fallback) and
  leaves infinite unchanged; `ItemCategory` rejects duplicate IDs and sorts
  consistently.
- Existing item/interaction/effect tests stay green; `--validate-assets` clean.

## Notes

- Builtin ability runtime is partial/deferred in Rust; implement reusable
  exporter/collector and wire available paths, documenting any builtin-only gap.