# T104 — Serverside UI v2 and interface packet parity

**Status:** proposed (deferred scope; Java labels preview "not ready for production", `REMAINING.md` defers full UI)
**Package:** `hytale-server`, `hytale-protocol` (consumer), `hytale-assets`
(if UI resources), docs
**Depends on:** T79, T103
**Agent fit:** medium

## Goal

Track the build-299 serverside UI preview changes and interface packet field
deltas without silently claiming full UI support. Implement safe handling/rejection
for new inbound UI packets and wire field parity for existing UI/bossbar/debug
producers; expand to full UI only if product scope changes.

## Current gaps

- Protocol replaced `ExecuteServersidePageCommand` 206 with
  `NotifyServersideUIPropertyChanged` (kind, id, propertyName<=128,
  context<=128, newValue: UIDataValue?) and `ExecuteServersideHudCommand` 207
  with `ExecuteServersideUICommand` (kind UISurfaceKind Page/Hud); added
  `RegisterServersideGlobalResources` 237 / `UnregisterServersideGlobalResources`
  265; `UIObjectDataValue` gains nullable property-change context; nullable
  XAML `FilePath`/required DataContext; `UpdateBossBar.Progress` optional float;
  `ServerMessage.Message` and `UpdateKnownRecipes.Known` become required;
  `DisplayDebug.Text` max 4096 UTF-8.
- Java preview adds `UITypeRegistry`/`UITypeRegistration`, `GlobalResourceRegistry`/
  `UIGlobalResourceRegistry`/`UIGlobalResourceRegistration`, UI page/HUD
  property-change handling, nullable XAML DataTemplate fallback, nested/list/
  color/enum unboxing, demo types/command, global resource send on join/broadcast
  unregister (not shutdown). Rust has no UI host/pages/HUD beyond minimal
  packets; `REMAINING.md` section 5 defers UI.
- `UpdateBossBar.progress` and `DisplayDebug.Text` field changes need wiring/
  validation in existing encounter/debug producers; new inbound UI packets must
  not be ignored unsafely.

## Deliverables

- Encode new interface fields for existing producers: boss bar progress (0..1),
  debug text 4096-byte validation, required message/known-recipe shapes, any
  UIObjectDataValue/InitServersideUICommand fields touched by existing tests.
- Handle new inbound UI packets safely (validate kind/string bounds/UIDataValue
  recursion via T103; respond or reject consistently with out-of-scope feature
  policy); document exact supported/rejected behavior.
- If expanding UI preview: implement UI type/global-resource registries (resource
  paths validation, join send, unregister broadcast, lifecycle), UI surface
  page/HUD property-change contexts and nullable XAML path/DataContext fallback,
  UI value unboxing, demo command/types; tests for send/unregister/lifecycle and
  state updates. If deferred, explicitly list the deferred pieces in
  `REMAINING.md` and keep handlers safe.
- Tests for packet field parity, validation bounds, safe inbound handling;
  update docs/task notes.

## Read first

- Java: `.../modules/ui/{UIModule,UITypeRegistry,UITypeRegistration,GlobalResourceRegistry,UIGlobalResourceRegistry,UIGlobalResourceRegistration,UISurface,UIPage,UIHudWidget,UIDataValues}.java`,
  `.../entity/.../{HudManager,PageManager}.java`,
  `.../io/handlers/game/GamePacketHandler.java`,
  protocol `Packets/Interface/InterfacePackets.cs`
- Rust: `crates/hytale-protocol/src/generated/interface_.rs`,
  `crates/hytale-server/src/{session.rs,players.rs,world_thread.rs,player_gameplay.rs}`,
  `REMAINING.md` section 5

## Acceptance

```sh
cargo test -p hytale-server -p hytale-protocol
./tools/test.sh fast
cargo clippy -p hytale-server -p hytale-protocol --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Existing bossbar/debug/message/recipe packets encode build-299 fields with
  bounds/validation tests; new inbound UI packets are handled/rejected safely
  and covered by tests (no panic/desync).
- Any UI preview feature implemented has lifecycle/global-resource/property
  tests; if deferred, docs clearly state scope and behavior.

## Notes

- Do not claim full serverside UI parity without a UI host; Java marks this
  preview not production-ready.