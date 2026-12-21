# T91 — Server input actions end-to-end

**Status:** proposed (filed session 110)
**Package:** `hytale-assets`, `hytale-interactions`, `hytale-server`, `hytale-protocol`
(consumer), `tools/client-bot`, docs
**Depends on:** T79, T80
**Agent fit:** medium

## Goal

Port the new server input-action subsystem: `Server/InputActions`
`InputActionDefinition` store, packet 95 config generation, `ClientInputAction`
handler semantics, `ServerInputAction` interaction roots/priorities and chain
fields, plus event/hook coverage.

## Current gaps

- New Java files absent in Rust: `asset/type/inputaction/InputActionDefinition.java`,
  `InputActionPacketGenerator.java`, `io/handlers/game/InputActionPacketHandler.java`,
  `event/events/player/PlayerInputActionEvent.java`.
- `InputActionDefinition`: required non-empty `Name`, optional `Description`,
  `Scancode` XOR `Keycode` (not both), Ctrl/Alt/Shift booleans, `GamepadButton`,
  `Interactions` map `Started/Completed/Canceled -> RootInteraction` validated
  against root IDs; store path `Server/InputActions`, registered after
  `RootInteraction`/`BlockBoundingBoxes`.
- Packet 95 `UpdateInputActionConfigs` (ToClient Default compressed, keeps
  `MaxId`): pack name from manifest, reject configs whose id/translation keys/pack
  name exceed 128 UTF-8 bytes, removed/unknown entries serialize empty config;
  vanilla has no `Server/InputActions` instances but Java still emits init packet.
- Handler `ClientInputAction` (126): validates action, unknown ignored for
  Started, game-mode override-all suppresses Started, dedupes held actions,
  60 Started/sec limit, Completed/Canceled only after Started; dispatches
  event. Rust has no handler/store/event.
- `InteractionType.ServerInputAction = 28` and `Priorities.ServerInputAction`
  added in assets/interaction rules; `SyncInteractionChain` gains nullable
  `InputActionId` + `InputActionTrigger`; chain data/sync gain
  `ChunkGridNetworkId`; Rust interaction enum/executor has no input-action root
  or chain fields (chain grid validation coordinates T85/T88).

## Deliverables

- Add `InputActionDefinition` asset store/typing/validation and
  `UpdateInputActionConfigs` encoder/ordering/extraction (coordinate T80 asset
  pipeline; ensure 55-store inventory/config burst includes ID 95 even when
  empty) with unit tests for XOR validation, root-id refs, 128-byte skip rules
  and empty/removed placeholders.
- Implement `ClientInputAction` packet handler with all rate/held/override/
  release/unknown rules and `PlayerInputActionEvent` equivalent hook; wire into
  session/server handler registry. Add interaction root resolution for
  `ServerInputAction` trigger/action-id, priorities/rules decode, chain sync
  fields, and reject/cancel unknown or non-main-grid chain interactions without
  desync.
- Add tests: store/config packet packet-golden or round-trip on refreshed pack;
  handler edge cases; trigger-specific root lookup and chain sync encoding;
  client-bot scenario if feasible. Update docs/task notes.

## Read first

- Java: `HytaleServer/CoreServer/src/main/java/com/hypixel/hytale/server/core/asset/type/inputaction/{InputActionDefinition,InputActionPacketGenerator}.java`,
  `.../io/handlers/game/InputActionPacketHandler.java`,
  `.../event/events/player/PlayerInputActionEvent.java`,
  `.../entity/{InteractionContext,InteractionManager}.java`,
  `.../io/ServerManager.java`, `.../asset/AssetRegistryLoader.java`
- Protocol: `InputActionConfig`, `InputActionTrigger`, `InputKey`, `InputKeyModifiers`,
  `ClientInputAction`, `UpdateInputActionConfigs`
- Rust: `crates/hytale-assets/src/{registry.rs,packets/*}`,
  `crates/hytale-interactions/src/{catalog,executor,combat}.rs`,
  `crates/hytale-server/src/{session.rs,world_thread.rs}`,
  `crates/hytale-protocol/src/generated/*`, `tools/client-bot/`

## Acceptance

```sh
cargo test -p hytale-assets -p hytale-interactions -p hytale-server
cargo test -p client-bot --test commands -- --ignored  # or new input-action test
./tools/test.sh fast
cargo clippy -p hytale-assets -p hytale-interactions -p hytale-server --all-targets -- -D warnings
cargo fmt --all -- --check
```

- InputAction store configs emit in Java-compatible order/limits and skip rules;
  handler rate/held/override/release/unknown cases match Java unit tests.
- `ServerInputAction` selects trigger-specific root and carries fields on sync;
  unknown/non-main-grid chain interactions cancel safely.
- No regression in existing interaction/config-burst tests.

## Notes

- Vanilla content has schema but no `Server/InputActions` JSON; do not invent
  assets, test empty-store Java behavior explicitly.