# Protocol golden fixtures

Produced by `tools/protocol-dumper` from the generated Java protocol sources.
Do not edit these files by hand. The checked-in fixtures are build 299
(`57ef9e20b`, CRC `2063586476`).

| File | Command | Contents |
|---|---|---|
| `inventory.json` | `protocol-dumper inventory --source <protocol-dir> --out inventory.json` | every generated class with kind, packet id, direction, channel, compression flag, and size constants |
| `connection.json` | `protocol-dumper connection --source <.../packets/connection> --out connection.json` | field-level IR for the 8 connection packets, 5 enums, and the reachable struct/union closure |
| `protocol.json` | `protocol-dumper all --source <protocol-dir> --out protocol.json` | field-level IR for all 395 packets, 480 struct/union entries, 181 top-level enums, plus `ProtocolSettings` |

Regenerate:

```sh
# Archived build-258 checkout:
PROTOCOL=.hytale-source/hytale-shared-source/HytaleServer/Protocol/target/generated-sources/java/com/hypixel/hytale/protocol
cargo run -p protocol-dumper -- inventory --source "$PROTOCOL" --out testdata/golden/server/protocol/inventory.json
cargo run -p protocol-dumper -- connection --source "$PROTOCOL/packets/connection" --out testdata/golden/server/protocol/connection.json
cargo run -p protocol-dumper -- all --source "$PROTOCOL" --out testdata/golden/server/protocol/protocol.json

# Build 299 (current): either pass a checkout root/protocol dir to --source or set HYTALE_JAVA_SOURCE
HYTALE_JAVA_SOURCE=~/Projects/hytale-shared-source \
  cargo run -p protocol-dumper -- inventory --out testdata/golden/server/protocol/inventory.json
HYTALE_JAVA_SOURCE=~/Projects/hytale-shared-source \
  cargo run -p protocol-dumper -- connection --out testdata/golden/server/protocol/connection.json
HYTALE_JAVA_SOURCE=~/Projects/hytale-shared-source \
  cargo run -p protocol-dumper -- all --out testdata/golden/server/protocol/protocol.json
HYTALE_JAVA_SOURCE=~/Projects/hytale-shared-source \
  cargo run -p protocol-dumper -- all --out testdata/golden/server/protocol/protocol.json --check
```

Without `--source`, the dumper uses `HYTALE_JAVA_SOURCE` (defaulting to the
archived checkout). `--check` verifies an existing fixture byte-for-byte
instead of rewriting it. `meta.source` normalizes absolute paths to a stable
`HytaleServer/...` suffix so fixtures never embed host directories.

## Inventory counts

`inventory.json` parses **395 packets**, matching `ProtocolSettings.PACKET_COUNT`.
The source tree contains 464 concrete `struct` classes, 23 `other` declarations
(interfaces, abstract polymorphic bases/unions, constant/registry/flag helpers)
and 181 top-level enums; `ProtocolSettings` declares 466 structs and 186 enums.
The delta is recorded in `meta.discrepancies` rather than hidden:

- the 23 `other` entries include the 15 non-packet union/polymorphic base or
  interface declarations that `all` also emits as struct entries
  (`EntityStatUpdate`, `UIDataValue`, `ServersideUICommand`,
  `AssetEditorWorkspaceWindow`, `WindowAction`, `Interaction`,
  `MusicContainer`, `Selector`, `MapMarkerComponent`, `ParamValue`,
  `ComponentUpdate`, `BreakShape`, `ConnectedBlockRule`, `ConnectedBlockRuleSet`,
  `ConnectedBlockShape`), plus constant/flag/registry helpers
  (`CameraSequenceFlags`, `ClientRuleVolumeRule`, `DebugFlags`,
  `InputKeyModifiers`, `ModelTransformFields`, `PacketRegistry`,
  `ProtocolSettings`, `TriggerVolumeEntityTargetType`);
- `all` emits **480** struct entries: 464 concrete struct classes, the 15
  non-packet base/interface declarations above, and the `CameraShakeEffect`
  packet, which is also used as a nested field type. The Java `STRUCT_COUNT`
  counts those declarations differently; the Rust registry does not depend on
  the declared number. The enum delta is nested/flag helper declarations
  counted by `ProtocolSettings` but parsed as helpers rather than top-level
  enums.

No packet is silently skipped; all 395 are present in `classes` and
`protocol.json`.

## Connection IR

`connection.json` is the contract for T04 codegen. `Connect` carries the
validated constants (`PACKET_ID=0`, fixed block 30, variable block 46, four
variable fields) and the exact declared field order:

```text
protocolCrc, protocolBuildNumber, clientVersion, clientType,
identityToken, language, referralData, referralSource
```

Variable offset slots are emitted for multi-field variable blocks (`Connect`,
`InsecurePlayerOptions`) and omitted for the single-field `ServerDisconnect`,
matching the generated Java serializer.

## Full-protocol IR

`protocol.json` is the full field-level contract. It includes every packet,
every concrete struct, every union base and subtype, every enum, inherited
fields flattened onto their concrete subtypes, fixed and variable field
offsets, nullable bits, fixed/variable strings, arrays and maps (including
non-string keys), bit-packed booleans, fixed arrays and JOML vector fields.
`settings` carries the `ProtocolSettings` constants.

## Generated sources

`protocol-gen all` consumes `protocol.json` and writes one module per packet
family, `common.rs` (all structs/unions/enums), `wire.rs` (traits and vector
helpers) and `registry.rs` (395 entries plus `ProtocolSettings`):

```sh
cargo run -p protocol-gen -- all --ir testdata/golden/server/protocol/protocol.json --out crates/hytale-protocol/src/generated
cargo run -p protocol-gen -- --check
```

`--check` regenerates, formats with the toolchain `rustfmt`, and diffs. The
checked-in generated files are write-only; edit the dumper or generator instead.
The connection-only mode is retained for bisecting parser changes:

```sh
cargo run -p protocol-gen -- connection --ir testdata/golden/server/protocol/connection.json --out crates/hytale-protocol/src/generated
```