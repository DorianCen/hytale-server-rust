# T99 — Model/entity-effect/emote/particle features and Ogg validation

**Status:** proposed (filed session 110)
**Package:** `hytale-assets`, `hytale-server`, `hytale-entities`,
`hytale-world`, tests/docs
**Depends on:** T79, T80, T83
**Agent fit:** medium

## Goal

Encode/validate new model/effect/emote/particle asset fields and Ogg Vorbis
validation so refreshed pack content is preserved and invalid audio is rejected
like Java.

## Current gaps

- Model asset/packet lacks `BlockCollisionEffects` (target node, radius,
  position offset, contact rules with particle/sound ids) and
  `ConditionalAttachments` (conditions, weighted attachments, Disabled,
  inherited map merge, `SeasonalCondition` `MM-dd` wrap/timezone/today override,
  gated by `WorldConfig.IsSeasonalModelAttachmentsEnabled`), plus
  `ModelReference.ConditionalAttachments` and scaling/refresh behavior.
- `EntityEffect` lacks `ModelAttachments` and `CosmeticsToHide`; `UpdateEntityEffects`
  must stop writing `maxId` (T79 does compile adaptation; this task maps fields).
- `EmoteAsset.ItemAttachments`/`ProtocolEmote.ItemAttachments` not modeled;
  `ParticleAnimationFrame.FrameIndex` `Rangeb`/unsigned byte and particle
  required animation map need correct encoding beyond compile; `FluidTicker`
  `CanGenerateSources`/`BreakBlockTag` parsed into behavior hooks.
- No strict Ogg Vorbis header/CRC/block-size validation/cache keyed by content;
  `SoundEventLayer` `OGG_VORBIS` validator absent; malformed audio not rejected
  by `--validate-assets`.
- New content examples: `Models/Vehicles/Boat.json` block collision effects,
  6 Christmas/Intelligent models conditional attachments,
  `Entity/Effects/Tests/Attachment_Test.json` model attachments/cosmetics,
  new `SourceGeneration` particle event (T80/T97).

## Deliverables

- Model: parse/encode `BlockCollisionEffects` and `ConditionalAttachments`;
  implement merge/inheritance/Disabled/weighted selection and `SeasonalCondition`
  evaluation (date wrap, timezone, override, world flag); scale effects/
  attachments; expose refresh hook for entity add/model change where Rust
  runtime models update; update player/runtime model packet construction/tests.
- EntityEffect/Emote/Particle/Fluid: encode new fields and `Update*` payloads
  consistently; parse/serialize `ItemAttachments`, `Rangeb` frame index required
  particle animation frames, fluid ticker fields; field-level tests.
- Ogg Vorbis validation: implement Java `OggVorbisInfoCache`/`SoundFileValidators`
  checks (first 58-byte page, Vorbis ID header/framing, channels/sample rate/
  block sizes, CRC/block-size rules) with content-hash cache; apply to
  `SoundEventLayer`/channel/sample validators; tests with valid/invalid
  synthetic Ogg fixtures and refreshed pack validation.
- Update asset validation output/docs and tests; keep `--validate-assets` clean.

## Read first

- Java: `.../asset/type/model/config/{BlockCollisionEffect,ConditionalModelAttachments,Model,ModelAsset,ModelReference,condition/*}.java`,
  `.../universe/world/WorldConfig.java` (seasonal flag),
  `.../asset/type/entityeffect/config/EntityEffect.java`,
  `.../cosmetics/{EmoteAsset,EmoteItemAttachment}.java`,
  `.../asset/type/particle/config/ParticleAnimationFrame.java`,
  `.../asset/type/fluid/{FluidTicker,DefaultFluidTicker}.java`,
  `.../asset/common/{OggVorbisInfoCache,InvalidOggFileException,SoundFileValidators}.java`,
  `.../asset/type/soundevent/config/SoundEventLayer.java`
- Rust: `crates/hytale-assets/src/{registry.rs,packets/mod.rs,common.rs}`,
  `crates/hytale-entities/src/effects.rs`,
  `crates/hytale-world/src/{world_config.rs,simulation.rs}`,
  `crates/hytale-server/src/{players.rs,asset_validation.rs}`

## Acceptance

```sh
cargo test -p hytale-assets -p hytale-entities -p hytale-world -p hytale-server
./tools/test.sh fast
cargo clippy -p hytale-assets -p hytale-entities -p hytale-world -p hytale-server --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Model packets include scaled block collision effects and active conditional
  attachments; seasonal wrap/timezone/flag/disabled cases tested.
- EntityEffect/Emote/Particle/Fluid fields round-trip/encode; no removed maxId
  fields remain.
- Malformed Ogg Vorbis rejected with descriptive errors; valid refreshed pack
  sound sets validate; `--validate-assets` reports 0 failures.

## Notes

- Fluid ticker behavior execution is T97; `WorldConfig` flag is T83; static asset
  encoders may be shared with T80, coordinate ownership to avoid duplicate edits.