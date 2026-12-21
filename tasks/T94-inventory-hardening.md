# T94 — Inventory/item hardening: metadata validation, stack invariants, auto-refill and transactions

**Status:** proposed (filed session 110)
**Package:** `hytale-inventory`, `hytale-server`, `hytale-commands`,
`hytale-assets`, tests/docs
**Depends on:** T79, T80
**Agent fit:** medium

## Goal

Close build-299 inventory/item deltas: `ItemMetadataValidation` depth/typed
codecs, `ItemStack` invariants/copy semantics, `GiveCommand`/drop/material
quantity validation, `AutoRefillHotbar` behavior, backpack pickup notices and
`MoveTransaction.wasSlotModified` parity.

## Current gaps

- Rust item metadata is opaque `serde_json::Value`; no JSON depth <=64 check or
  typed validation for `AdventureMetadata.Ephemeral`, `ItemDisplayMetadata`,
  `CapturedEntity` client shape; setter/merge paths don't validate.
- `ItemStack` copy constructor/transient flags, quantity >0 and valid-key
  invariants need parity audit; `GiveCommand` lacks quantity/metadata validation;
  `ItemDrop`/`MaterialQuantity` validators absent.
- `session.rs` reads only `place_mode` from `SyncPlayerPreferences`; new
  `auto_refill_hotbar` (default true) ignored. No `InventoryUtils.refillEmptySlot`
  (empty slot, storage then backpack, equivalent type, needed quantity) after
  held-item consumption in place/ModifyInventory flows.
- Pickup notifications lack backpack quantity detail/logging; `MoveTransaction.wasSlotModified`
  Java fix (direction-dependent) may not be mirrored.

## Deliverables

- Add metadata validation helper (depth 64, typed key codecs, nested depth-1)
  and apply at asset load (`ItemDrop`, `MaterialQuantity`), stack construction/
  set/merge and `give` builtin; expose Java-matching rejection errors.
- Add quantity >0 validation to `GiveCommand`/serverside variants if present.
- Implement `auto_refill_hotbar` state from `SyncPlayerPreferences` (default
  true) and `refill_empty_slot` behavior after consumption; keep held-item
  packets/inventory sync consistent; include backpack amount in pickup
  notification/log paths.
- Audit/fix `ItemStack` copy/transient/quantity/valid-key invariants and
  `MoveTransaction.wasSlotModified` semantics in Rust transactions.
- Tests: nested/typed metadata accept/reject; Give validation; stack
  invariants/copy; auto-refill storage/backpack + preference off/on; pickup
  quantity; move direction cases; existing inventory/window tests green.

## Read first

- Java: `.../inventory/{ItemMetadataValidation,ItemStack,InventoryUtils,MaterialQuantity}.java`,
  `.../inventory/transaction/MoveTransaction.java`,
  `.../asset/type/item/config/ItemDrop.java`,
  `.../command/commands/player/inventory/GiveCommand.java`,
  `.../io/handlers/game/GamePacketHandler.java`,
  `.../modules/entity/player/{PlayerSettings,PlayerItemEntityPickupSystem}.java`,
  `.../interaction/.../{PlaceBlockInteraction,ModifyInventoryInteraction}.java`,
  `.../entity/{ItemUtils,entities/Player}.java`
- Rust: `crates/hytale-inventory/src/{item_stack.rs,container.rs,player.rs}`,
  `crates/hytale-commands/src/builtins.rs`,
  `crates/hytale-server/src/{session.rs,players.rs}`,
  `crates/hytale-assets/src/packets/item.rs`

## Acceptance

```sh
cargo test -p hytale-inventory -p hytale-commands -p hytale-server
./tools/test.sh fast
cargo clippy -p hytale-inventory -p hytale-commands -p hytale-server --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Metadata >64/malformed typed metadata rejected at same boundaries as Java;
  `ItemStack` invariants and copy semantics have direct tests.
- Auto-refill moves matching items storage->backpack only when enabled/target
  empty and preserves authoritative held-item packets; pickup notice includes
  correct quantity; move transaction direction cases match Java.
- Existing inventory/container/bench tests stay green.

## Notes

- `SyncPlayerPreferences.auto_refill_hotbar` protocol field comes from T79;
  asset validation of item metadata coordinates with T93/T80.