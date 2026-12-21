# T103 — Security and access hardening for build 299

**Status:** proposed (filed session 110)
**Package:** `hytale-auth`, `hytale-core`, `hytale-net`, `hytale-server`,
`hytale-protocol` (consumers), tests/docs
**Depends on:** T79
**Agent fit:** medium

## Goal

Close security/access-control deltas in build 299: whitelist group lock/unlock
and `permissions.json` migration, JWT certificate-mismatch handling, packet
handler allowlists before buffering/decompression, and UI recursion/depth
hardening.

## Current gaps

- Access control: Java whitelist is now permissions group `hytale:Whitelist`
  holding `hytale.server.join`; `whitelist lock/unlock` commands toggle group
  permission; join provider returns locked message; `permissions.json` v1
  migration moves per-user join grants to the group (preserving deny edges) and
  writes back on load; provider `getUsersInGroup`/`removeAllUsersFromGroup`/
  `addUserToGroup` (merges default group). Rust has in-memory operators only,
  no whitelist/file/commands/join gate.
- Auth: Java distinguishes certificate binding `MATCH/MISMATCH/UNVERIFIABLE`;
  mismatch disconnects with `client.general.disconnect.connectionIntercepted`.
  Rust `hytale-auth` exposes generic `CertificateBinding` error/session reject.
- Transport: new `ConnectionHandler.handlesPacket(int)` allowlist is checked by
  frame header before payload buffering/decompression; Initial/Setup/Handshake/
  Password/Generic/Stream handlers close on unhandled IDs; `PacketDecoder`
  checks channel/handler before buffering. Rust `FrameReader`/`ChunkStreamReader`
  reject unknown IDs/channels but do not enforce per-session allowed packet IDs
  before payload allocation/decompression, and session loops ignore unexpected
  IDs instead of closing.
- Protocol IO: `ReadCursor.MAX_NESTING_DEPTH = 32`; new recursive UI union
  `UIDataValue`/new inbound packets need depth/decoder fuzz coverage.

## Deliverables

- Access control: implement permissions file v1 load/migration/write-back, group
  model (`getUsersInGroup`, remove-all, add-to-group merge defaults), whitelist
  group join gate + lock/unlock commands and messages; tests for v0->v1
  migration preserving allow/deny/operators and lock/unlock behavior.
- Auth: distinguish certificate mismatch vs unverifiable in token validation and
  session disconnect (exact Java message key), tests for mismatch/unverifiable
  paths; keep existing TLS deny-list/JWT checks intact.
- Transport: implement per-stage allowed packet ID allowlist/direction/channel
  checks from frame header before buffering/decompression for Default/Chunks/
  WorldMap streams; close connection on unhandled packets (match Java handler
  tables); tests for wrong-stage/channel/direction/unknown IDs, oversized
  payloads and existing loops.
- Decoder hardening: enforce nesting depth 32 for recursive UI/BSON-like decoder
  paths, add fuzz cases for `ClientInputAction`, `ExecuteServersideUICommand`,
  `NotifyServersideUIPropertyChanged`, `SyncInteractionChains`/`UIDataValue`;
  update fuzz targets/docs.

## Read first

- Java: `.../permissions/**`, `.../modules/accesscontrol/**`,
  `.../auth/{CertificateUtil,JWTValidator,ServerAuthManager}.java`,
  `.../auth/oauth/OAuthClient.java`,
  `HytaleServer/Protocol/src/main/java/com/hypixel/hytale/protocol/io/{ConnectionHandler,netty/PacketDecoder}.java`,
  `.../io/handlers/{InitialPacketHandler,SetupPacketHandler,GenericPacketHandler}.java`,
  `.../io/handlers/login/{HandshakeHandler,PasswordPacketHandler}.java`,
  `.../protocol/io/ReadCursor.java`
- Rust: `crates/hytale-auth/src/**`, `crates/hytale-core/src/{permissions.rs,config.rs}`,
  `crates/hytale-net/src/{frame_stream.rs,chunk_stream.rs}`,
  `crates/hytale-server/src/{session.rs,serve.rs}`,
  `crates/hytale-commands/src/{builtins.rs,registry.rs}`,
  `crates/hytale-protocol/tests/fuzz_decoder.rs`

## Acceptance

```sh
cargo test -p hytale-auth -p hytale-core -p hytale-net -p hytale-server -p hytale-commands
cargo test -p hytale-protocol
./tools/test.sh fast
./tools/security.sh
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Permission file migration/whitelist lock/unlock/join gate tests pass, with
  deny edges preserved and write-back stable.
- Auth mismatch yields distinct disconnect key; transport rejects invalid
  stage/direction/channel/unknown packets before payload allocation and closes;
  nesting depth/fuzz tests pass.
- Existing security/auth/session loopback tests stay green.

## Notes

- UI v2 feature handling is T104; this task only adds depth/decoder hardening
  and safe rejection.