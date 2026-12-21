# client-bot

Minimal scripted Hytale client. It generates a self-signed client certificate,
connects over QUIC with ALPN `hytale/3`, sends one framed `Connect`, and logs
the framed packets the server sends until it disconnects or the timeout fires.

```sh
cargo run -p client-bot -- --host 127.0.0.1:5520
cargo run -p client-bot -- --dry-run
```

Defaults are derived from the generated `ProtocolSettings` constants
(currently build 299: `PROTOCOL_CRC = 2063586476`, `PROTOCOL_BUILD_NUMBER =
299`; client type `Game`, language `en-US`), so a protocol regeneration updates
the bot automatically without a second literal. `--token` adds a raw identity
token; use `--auth-join` for the full authenticated flow.

`--dry-run` prints the Connect payload and frame bytes without creating a
socket. The mock-server test is `#[ignore]`d because it binds loopback UDP:

```sh
cargo test -p client-bot -- --ignored
```

Exit code 0 means a clean disconnect or timeout, 1 means a protocol/transport
error.

## Chunk stream receiver

`client_bot::receive_chunk_stream(&ClientSession)` accepts the server's
`Chunks` uni stream, reads it to FIN, and returns `ChunkPacketSummary` values for
`SetColumn`, `SetChunkTintmap`, `SetChunk`, `SetChunkEnvironments` and
`SetFluids` (decoded with the generated protocol types). The loopback test:

```sh
cargo test -p client-bot --test chunk_stream -- --ignored
```

`--chunks` attaches the receiver to a live server. With the transport demo:

```sh
# terminal 1
cargo run -p hytale-server -- chunk-serve \
    --save target/chunk-serve-smoke --bind 127.0.0.1:5521 --view-radius 0
# terminal 2
cargo run -p client-bot -- --host 127.0.0.1:5521 --chunks --timeout 60
```

It prints one `ChunkPacketSummary` per packet and exits 0 when the stream
finishes. With `chunk-serve --move-demo` it prints 43 summaries: the initial
21-packet chunk, one `Unload { x, z }`, and the moved-to chunk (21 packets).

## Dev join

`--dev-join` performs the insecure-mode join and then receives the chunk stream:

```sh
# terminal 1
cargo run -p hytale-server -- chunk-serve --handshake \
    --save target/dev-join-smoke --bind 127.0.0.1:5523 --view-radius 0
# terminal 2
cargo run -p client-bot -- --host 127.0.0.1:5523 --dev-join \
    --view-radius 0 --timeout 60
```

The bot sends `Connect`, answers `RequestInsecurePlayerOptions` with
`InsecurePlayerOptions`, requests no common assets, and sends `SetupFinalize`
after `WorldLoadFinished`. It then `ClearChunks`/`JoinWorld` handshakes with
`ClientReady`, receives the player list entry and self entity spawn, prints the
handshake packet ids, the Game state and the 21 chunk summaries.

## Authenticated join

`--auth-join` runs the local EdDSA flow: it signs a certificate-bound identity
token, answers `AuthGrant` with a matching access token, accepts
`ServerAuthToken`, requests the advertised common assets and verifies every
blob's SHA-256. Use the PKCS#8 key printed by the server:

```sh
# terminal 1 — prints a generated key when --auth-key is omitted
cargo run -p hytale-server -- chunk-serve --handshake --auth-mode local \
    --save target/auth-join-smoke --bind 127.0.0.1:5531 --view-radius 0
# terminal 2
cargo run -p client-bot -- --host 127.0.0.1:5531 --auth-join \
    --auth-key "<pkcs8 base64 from the server>" --username AuthBot \
    --view-radius 0 --asset-limit 2 --move-chunk 1,0 --timeout 60
```

`--asset-limit N` requests only the first `N` advertised assets (omit it to
request all 28k+/45 MB). `--auth-issuer`/`--auth-audience` must match the
server. The config asset burst includes all 49 packets in Java dependency
order (hitboxes, physical materials, sound events/sets, FluidFX, fluids,
environments, tag patterns, block types, block decals/particles, item stores,
entity stores, projectile configs/weathers, block/item/interaction/audio/visual
asset stores, the new empty `UpdateInputActionConfigs` packet 95 after
`UpdateRootInteractions` and the beam/ability-keyword stores) with the matching
`ServerTags` map. After the initial
snapshot the bot sends `ClientReady(readyForGameplay)`, receives
`ClientTeleport`, and (with `--move-chunk x,z`) sends a `ClientMovement`
teleport ack + position so the server streams the unload/new-chunk batch. It
prints the token exchange, per-asset hashes/bytes, config packet ids, the Game
state, the initial chunk summaries and the view-update packets. The loopback
test is `#[ignore]`d:

```sh
cargo test -p client-bot --test auth_join -- --ignored
```

## Concurrent load harness

`--load` starts an embedded loopback listener and drives N deterministic bots
through the dev join, a move/chat/place/break/save window and a graceful
disconnect. It writes a JSON report (join-latency p50/p95/max, accepted/rejected
sessions, duplicate logins, chunk packets/frames/bytes, view changes, unloads,
block edits, world ticks, RSS, queue overflow/rate-limit/idle-timeout counts)
under `target/perf/`:

```sh
# Short smoke (also the ignored test gate)
cargo run --release -p client-bot -- --load --players 10 --load-window 3

# Documented manual baselines (the wider stagger avoids an asset-burst tail)
cargo run --release -p client-bot -- --load --players 50  --stagger-ms 100 --load-window 15
cargo run --release -p client-bot -- --load --players 100 --stagger-ms 200 --load-window 45
```

`--report <path>` overrides the report location, `--stagger-ms` controls the
gap between joins, `--universe <dir>` reuses a universe root, and
`--assets-pack`/`--assets-root`/`--world-dir` override the embedded listener
inputs. `--external --host <addr>` runs the same bots against an already-running
`serve` listener; in that mode the report omits the server-side counters and RSS.

The cheap ignored gate defaults to 10 bots and accepts `HYTALE_LOAD_PLAYERS`:

```sh
cargo test -p client-bot --test load -- --ignored
HYTALE_LOAD_PLAYERS=50 cargo test -p client-bot --test load -- --ignored --nocapture
```

## Persistent multi-session listener

`hytale-server serve` keeps one QUIC listener and one universe/world thread
alive for the process lifetime. Each connection gets an independent session;
the listener enforces a connection limit, an idle timeout, and graceful
shutdown. `client-bot` can drive it directly:

```sh
# terminal 1
cargo run -p hytale-server -- serve --universe target/universe \
    --bind 127.0.0.1:5520 --view-radius 0
# terminal 2 (repeat in another terminal for a second player)
cargo run -p client-bot -- --host 127.0.0.1:5520 --dev-join \
    --view-radius 0 --timeout 60
```

The concurrent disconnect/rejoin loopback test is `#[ignore]`d:

```sh
cargo test -p client-bot --test multi_join -- --ignored
```

## Multi-player and persistence smoke

`multiplayer_persistence` joins two clients through one shared
`PlayerRegistry`, checks mutual held-item and shared NPC visibility, observes
peer edits and disconnects, restores inventory/transform on reconnect, and then
restarts the same world save. The fresh post-restart join receives the restored
player and chunk snapshot, while the test verifies the persisted blocks, player
documents and NPC directly through the world thread:

```sh
cargo test -p client-bot --test multiplayer_persistence -- --ignored
```

## Packet trace gate

The server can capture a JSONL packet trace without storing raw payloads:

```sh
cargo run -p hytale-server -- serve --universe target/universe \
  --bind 127.0.0.1:5520 --view-radius 0 --trace target/trace/v1.jsonl
```

The fast fixture check runs in the default suite:

```sh
cargo test -p client-bot --test trace_fixture
```

The live lifecycle replay (join → move → edit → disconnect → reconnect) is
`#[ignore]`d because it needs the pack and loopback UDP:

```sh
cargo test -p client-bot --test trace_gate -- --ignored
HYTALE_UPDATE_TRACE=1 cargo test -p client-bot --test trace_gate -- --ignored
```

See `testdata/golden/server/trace/README.md` for the format and the real-client
capture runbook.
