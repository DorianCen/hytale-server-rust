# Porting conventions — CoreServer rewrite

Read this before writing any Rust for the server. The goal is **observable
parity** with the Java server, not a line-by-line translation. Worldgen has its
own archived conventions in [`done/PORTING.md`](done/world-generation/PORTING.md); they still
apply to the existing crates.

---

## 1. Source roots

Java reference sources are read-only and live under the shared-source
checkout selected by `HYTALE_JAVA_SOURCE` (default: the archived
`.hytale-source/hytale-shared-source`, commit `387dc7e0a`, 2026-10-14, protocol
build 258; build 299 checkout: `~/Projects/hytale-shared-source`, commit
`57ef9e20b`, 2026-12-14):

The current protocol fixtures/generated Rust, non-worldgen asset/gameplay
goldens and build-299 worldgen goldens (`zoom`, `climate`, `loader`, `chunks`,
render PNGs) are from build 299 (`57ef9e20b`, installed build-299 `Assets/`);
the archived checkout remains the reference only for the explicitly versioned
legacy folder fixture and its goldens under `testdata/legacy/build258/`.

```text
<java-source>/HytaleServer/
  CoreServer/src/main/java/com/hypixel/hytale/**
  AssetStore/src/main/java/com/hypixel/hytale/assetstore/**
  Codec/src/main/java/com/hypixel/hytale/codec/**
  Component/src/main/java/com/hypixel/hytale/component/**
  Common/src/main/java/com/hypixel/hytale/common/**
  Event/src/main/java/com/hypixel/hytale/event/**
  Logger/src/main/java/com/hypixel/hytale/logger/**
  Metrics/src/main/java/com/hypixel/hytale/metrics/**
  Registry/src/main/java/com/hypixel/hytale/registry/**
  Storage/src/main/java/com/hypixel/hytale/storage/**
  Protocol/target/generated-sources/java/com/hypixel/hytale/protocol/**
  Protocol/src/main/java/com/hypixel/hytale/protocol/io/**
  WorldGenerator/src/main/java/com/hypixel/hytale/**    # archived 387dc7e0a only
  builtin/WorldGenerator/src/main/java/com/hypixel/hytale/builtin/worldgen/**  # build 299
  builtin/**                 # post-v1
  NPC/**                     # post-v1
```

Asset schemas are under `<java-source>/HytaleAssets/Schema/` (119 JSON
schemas in the archived baseline, 131 in build 299). Build 299 replaces
`Server/World/**` with the asset-store-based `Server/WorldGen/**` corpus
(12 stores + `MaskImages`: 6,212 files). T81 adds the separate typed loader
in `crates/worldgen-hytale/src/assets/` (`WorldGenAssets`): store keys are file
stems, `Parent` resolves per store (with Java's same-key `SeedName` overlay
rule), membership/reference diagnostics match the Java `WG-*` vocabulary, and
PNG mask resources resolve under `Server/WorldGen/MaskImages`. T82 adds the
asset-backed runtime (`build_world_generator`, `HytaleAssetsWorldGenProvider`
staged candidate build/install/rollback and reload coordination), the build-299
runtime deltas (cave surface height tracking, generator work binding/prefab
cache, `BlockPopulator` static-layer fix, default spawn-provider fallback) and
the cubic boundary providers (Flat/Void/Dummy/CubicTest section generation and
surface-top prediction). The legacy folder loader (`ChunkGeneratorJsonLoader` /
`HytaleWorldGenProvider` over `testdata/legacy/build258/Default`) is an explicit
fixture mode only; the small build-299 fixture is `testdata/WorldGen/`.
`WorldGenProviderConfig` selects `HytaleAssets` (`Config`, default `"Default"`),
legacy `Hytale` (`Name -> Config`, retired `Version`/`Path` ignored), `Flat`,
`Void`, `Dummy` and `CubicTest`; an omitted `Type` defaults to
`HytaleAssets`. Content is
under `Assets/` (git-ignored, several GB); the deterministic build-299 pack
staging workflow is `tools/build-asset-pack.py` -> `target/assets-build299/`
(T78).

Never copy Java files into the repository. Port behavior, cite the source path
in a `// Ported from:` comment.

---

## 2. Golden-first rule

A port is not done until it matches one of:

- a Java-produced golden fixture under `testdata/golden/`,
- a Java unit-test assertion,
- a packet trace captured from the Java server or a real client.

Do not invent expected bytes. If no oracle exists, write the Java-side dumper or
test first, then port. See [`GOLDEN_DATA.md`](GOLDEN_DATA.md).

---

## 3. Numeric and semantic fidelity

- Java `double` → `f64`, Java `float` → `f32`. Never change precision.
- Java `int`/`long` → `i32`/`i64` with wrapping arithmetic where Java overflows.
  Use `wrapping_add`/`wrapping_mul` in code that can overflow in debug builds.
- Java `>>>` → logical shift via `((x as u32) >> n) as i32`.
- Java `Math.*` → the same operation. If Java uses a custom approximation, port
  the approximation.
- Java `Random`/`FastRandom` → port the exact LCG; do not substitute `rand`.
- Integer division and `%` truncate toward zero in both languages; use
  `rem_euclid` only where Java uses `floorMod`.
- Java `char` is UTF-16; Hytale protocol strings are UTF-8 or ASCII with explicit
  bounds. Do not assume `len()` in bytes equals `len()` in Java chars.

For the server, “exact” also applies to:

- packet field order, offsets, nullability bits, and bounds;
- section palette byte layouts;
- BSON field names and value types;
- asset index assignment within the Rust pipeline;
- world tick ordering where observable by clients.

---

## 4. Protocol rules

- Generated files are **write-only**. Edit the IR or generator, rerun it, commit
  both. Do not hand-patch generated Rust.
- `protocol.json` is the contract. Any parser change must regenerate and pass the
  full golden suite.
- Keep `ProtocolSettings` (CRC, version, build) generated from the Java source.
- Add a round-trip test for every new packet family; add byte-level tests for
  packets used in the join path.
- Reject invalid frames early: negative/oversized length, unknown id, wrong
  direction/channel, oversized payload.
- Treat all client input as untrusted. Bound every string and array before
  allocation.
- Chunk frames go through `hytale-net::chunk_stream`. The writer opens the
  server→client uni stream; the reader validates the registry id/max size and
  decompresses packets whose registry entry is compressed. Do not read raw
  chunk frames in the connection state machine.
- All build-299 world-facing chunk/block/height/fluid/animation/damage packets
  carry `chunkGridNetworkId = 0` (main grid); main-grid particles/sounds leave
  `attachedChunkGridNetworkId` unset. `JoinWorld` has no min/max section Y.
- The exact Java channel/stream mapping is not confirmed yet; keep it isolated
  in `chunk_stream` so a packet trace can correct it without touching packet
  construction.
- The connection task streams views through `chunk_streamer::send_view` (tick
  the world queue, then send the loaded view nearest-first) and
  `send_updates` (forward later `ChunkLoaded`/`ChunkUnloaded` events). Do not
  tick or read chunks from the network task directly.
- Connection control packets use `hytale-net::frame_stream`; the setup stream is
  the client-opened bidirectional stream. Keep the state transitions in
  `hytale-server::session` and preserve the Java order:
  - insecure: `RequestInsecurePlayerOptions` before `InsecurePlayerOptions`,
    setup only after `ConnectAccept`;
  - authenticated: `AuthGrant` → `AuthToken` → `ServerAuthToken`, with the
    `cnf.x5t#S256` check against the mTLS certificate and matching
    identity/access claims;
  - both: assets only after `WorldSettings`, chunks only after
    `SetupFinalize`, and `JoinWorld` only after `ClearChunks`.
- Authentication tokens are EdDSA JWTs. Validate algorithm, signature, issuer,
  audience, `exp`/`nbf`/`iat` with the Java 300-second skew, scope, UUID subject
  and certificate binding. Never accept a token without `cnf.x5t#S256`; the
  local authority is a test/private-server seam, not a reason to weaken the
  claim checks.
- A view change cancels queued loads and unloads chunks outside the view; the
  client gets one `UnloadChunk` per chunk. Do not add section/`ClearChunks`
  variants without a Java trace showing when the server sends them.
- The `Game` loop owns the persistent `Chunks` stream: do not finish it after
  the initial snapshot. Tick `WorldThread` and forward `ChunkLoaded`/
  `ChunkUnloaded` events; `ClientMovement.absolutePosition` updates the view
  chunk and must go through `WorldThread::set_view`, never touch loaded chunks
  directly.
- After `ClientReady(readyForGameplay)` send `ClientTeleport` for the saved
  transform. `ClientMovement` positions go through
  `hytale-entities::movement` + `WorldThread::resolve_movement`: reject
  non-finite values (Java `ValidateUtil`), count finite world/step-bound
  violations, resolve solid-block collision (Y→X→Z + one-block step) and send a
  correction `ClientTeleport` only when the target changed. A free target must
  stay bit-for-bit identical; never re-send a normal walk. Full teleport-ack
  tracking and speed anti-cheat are T62.
- Projectile flight is server-side deterministic in
  `hytale-entities::projectile`: real legacy `Projectile` assets, Java launch
  offset/angle math, a gravity/terminal-speed cap, swept block/entity boxes and
  the T53 damage handoff. Do not invent projectile spawn packets; T57 adds the
  presentation layer and `UpdateProjectileConfigs`.
- Slide/roll/mantle are server-side models of client movement states, gated by
  the selected `MovementConfig` speeds/windows. Keep them deterministic and
  free of wall-clock reads; mount entities are T58/T59.

---

## 5. Asset rules

- Do not port the Java `Codec` library. Use the JSON schemas (119 in the
  archived baseline, 131 in build 299), an intermediate JSON/BSON value, and
  serde types.
- Resolve `Parent` before typed decoding. Preserve per-store merge rules; a
  generic “deep merge” is wrong for stores that append/replace differently.
- Keep asset ids deterministic. Assign once, record the registry snapshot, use
  the same ids for worldgen, packets, and storage.
- Asset packet encoders must match Java byte-for-byte for the default pack.
  Serialize protocol maps in ascending integer-key order (`AssetDumper`
  canonicalizes them before writing the goldens) and cast Java doubles to
  `f32` only where the packet field is `float` (for example `Hitbox`).
- Two categories are deliberately Rust-owned because Java assigns them from
  schedule/implementation order: block/item contained ids and the global tag
  indexes. Tag indexes are assigned once by `TagRegistry`, used by every asset
  packet, and published in `ServerTags`; never mix Java and Rust indexes.
  Goldens validate every non-owned field, and decode/size checks validate the
  owned ones.
- Validation mode must fail closed: unknown parent, cycle, missing required
  field, out-of-range index, duplicate key.
- Do not read the 3.7 GB pack in unit tests. Use tiny fixtures; reserve full-pack
  tests for the golden suite.
- Common assets are indexed by `CommonAssetsIndex.hashes` at the pack root.
  Advertise hash/name pairs in `WorldSettings.requiredAssets`, stream only the
  hashes the client requests, split blobs at Java `MAX_FRAME` (2,621,440 bytes),
  and verify SHA-256 before sending. Unknown hashes are a protocol error.
  `AssetPart` payloads are raw bytes on the wire; the generated `i8` array is a
  bit-preserving representation only.

---

## 6. Storage rules

- `IndexedStorageFile` must match the Java header, blob index table, segment
  chain, and zstd payloads exactly.
- Chunk BSON uses the Java component names and `Data` byte arrays. Section
  storage writes block, fluid and environment palette keys as asset names, not
  runtime ids, and uses big-endian keys for fillers. The chunk holder codec lives
  in `hytale-world::chunk::storage`.
- Both heightmap backends decode/encode: `Legacy` (`ShortBytePalette`) and
  `Tree` (`TopValues`, `CollisionTops`, `EstimatedTops`,
  `EstimatedCollisionTops`); unsupported backend documents round-trip as raw.
  The Tree runtime maintains top/collision occupancy, estimate bits, pending
  resolves and install top-move spans as sections install/edit; `serializeToInts`
  works for both backends and `SetColumn`/`SetChunkHeightmap` carry the tops.
- The runtime `ChunkColumn` keys sections by arbitrary section Y (`BTreeMap`)
  and tracks lowest/highest loaded Y. Legacy `0..9` stays in the Java-compatible
  `ChunkColumn.Sections` array; out-of-range sections use the Rust
  `CubicSections` extension and legacy non-cubic bytes/fixtures must not change.
- Section generation uses `hytale-world::chunk::generation` (`CubicWorldGen`,
  `GenerationContext`, `WorkItem`, tint-only `ColumnHolder`, `SectionHolder`
  with pending-spawn/newly-generated markers and surface-top predictions) rather
  than reviving the old generated-column API.
- Opaque/unknown column and section BSON components and fields round-trip
  field-faithfully. Legacy `EnvironmentChunk`, `EntityChunk`,
  `BlockComponentChunk` and `BlockHealthChunk` migrate on load into section
  components using Java's conflict/dedupe rules; `needs_format_rewrite` is
  exposed and migrated keys are omitted only when the column is rewritten.
- Never silently migrate or rewrite a world on load. Read-only mode must not
  create files, locks, or indexes; a read-only open leaves legacy region bytes
  untouched until an explicit writable save.
- Atomicity: write blob, update index, flush in the same order as Java. Test
  crash/recovery behavior.
- Java-written worlds are the compatibility gate. Do not declare storage done
  based only on Rust round-trips. The committed
  `testdata/golden/server/storage/java-world/` (archived) and
  `testdata/golden/server/storage/java-world-299/` (build-299 components and
  migration) fixtures are the read gates;
  `tools/java-dumper/run-reload-check.sh` / `run-save-check.sh` are the
  Rust-write → Java-read gates. Both must stay green when the chunk storage
  layout changes.
- Runtime save paths go through `hytale-world::world` (`World`/`WorldStorage`).
  Loaded chunks are only written when dirty, and the codec is always bound to the
  server's own asset registry.
- World metadata goes through `hytale-world::world_config`. Keep unknown
  `config.json` fields when re-saving, use Java's extended-JSON UUID shape, and
  keep provider sections opaque until their provider systems are ported.
- Player saves go through `hytale-world::player_data`. Keep the
  `{"Components": ...}` holder shape, type only components the server owns, and
  preserve every other component verbatim until its system is ported.
- Block health/fragility belongs in the per-section `BlockHealthSection` BSON
  component, not a transient simulation map. T52d implements the v0 codec and
  the legacy `BlockHealthChunk` migration; an empty section must not gain a
  component that Java would not write.
- A bootable save is a `hytale-world::world::WorldSave`: `config.json`,
  `players/` and `chunks/` belong together. Save dirty chunks through its
  `World`, then the config/player documents; do not write the three parts from
  unrelated code paths.
- Missing chunks go through `WorldSave::ensure_chunks`; generation is supplied by
  `hytale-server::generation::WorldGenerator`. Do not add a second worldgen boot
  for a new command.
- Worldgen seed arithmetic follows Java `int`: use `wrapping_add`/`wrapping_mul`
  for seed offsets. A checked add is a debug-only panic that release would hide.

---

## 7. Chunk rules

- `worldgen-model::GeneratedChunk` is the generation buffer. Do not add storage
  or network concerns to it.
- Runtime `ChunkColumn`/sections own palettes, lighting, heightmaps, entities,
  and block components.
- `from_generated_chunk` is a one-way copy at the generation boundary.
- Section serialization is shared between network and storage; one implementation,
  two consumers.
- Chunk network output goes through `chunk::stream` (`ChunkPacketBatch`): Java
  join order is `SetColumn`, then per section `SetChunk` +
  `SetChunkEnvironments`; tint/fluid packets are update-only. Do not hand-order
  packets in the connection task.
- Frame compression uses the packet's `COMPRESSED` flag and Java `PacketIO`'s
  zstd default (level 3) unless a task documents another level.
- Palette selection must be deterministic and match Java's thresholds. A
  different palette type is a different byte stream even if the logical blocks
  match.
- Block simulation runs on the world thread (`BlockSimulation::tick`) and only
  emits `BlockChange`/`FluidChange` values; the session broadcasts them through
  the player queues. Do not mutate chunks from network/command threads.
  `BlockSection.tick_requests` and the transient support values must never
  enter the section/chunk BSON layout. Block health/fragility is stored only
  through the section's Java `BlockHealthSection` component.

---

## 8. ECS and threading rules

- Use `bevy_ecs` for entities; use the custom chunk store for chunks.
  `hytale-entities::{stats,effects,damage}` are deterministic Rust-native
  gameplay components: preserve Java clamping/overlap/resistance behavior, not
  the Java ECS/component API.
- All world state is mutated on the world thread. Async tasks send messages;
  they do not touch `Store`/`World` directly.
- `WorldThread` owns the demand queue: change the view with `SetView`, process a
  bounded number of chunks per `Tick`, and consume `WorldEvent::ChunkLoaded`
  for streaming. Do not load/generate chunks from the network or command threads.
- A view change must cancel queued loads outside the new view and unload chunks
  that left it; `World::unload_chunk` saves dirty chunks first.
- No blocking I/O on the world thread. Storage and generation complete
  asynchronously and are installed on the tick. (Current `WorldThread` still
  generates synchronously per tick; move it to completion messages when the live
  loop lands.)
- Use `Arc` for immutable registries/assets; avoid global locks in hot paths.
- Do not promise Java `Holder`/`Ref`/`ComponentRegistry` API parity. Preserve
  behavior, expose Rust-native APIs.

---

## 9. Code style

- Rust 2021, `cargo fmt`, `cargo clippy --all-targets -- -D warnings`.
- `thiserror` for library errors; no `anyhow` in library crates.
- `tracing` for logs; no `println!` in library code.
- No `unsafe` unless the task explicitly requires FFI and documents the safety
  argument.
- Public APIs are deterministic and allocation-light in hot paths.
- Keep modules small and named after the Java class/package they replace where a
  direct mapping exists; cite the source path.
- New dependencies go in `[workspace.dependencies]` first.

---

## 10. Subagent task rules

Tasks are in [`tasks/`](tasks/README.md). To keep a task inside a 200k context
and safe to run in parallel:

- **One task, one branch/worktree.** Do not edit files owned by another task.
- **Read only the files listed in the task.** If the task needs a broad search,
  use `rg`/`find` and read the matches, not the whole tree.
- **Bounded outputs.** Each task names its files and acceptance tests. Do not
  refactor neighboring code.
- **No generated-code hand edits.** No editing `Cargo.lock` by hand.
- **Stop at the acceptance criteria.** Report follow-ups instead of expanding
  scope.
- **Run the gate** for the touched crate:
  `cargo test -p <crate>`, `cargo clippy -p <crate> --all-targets -- -D warnings`,
  `cargo fmt -p <crate> -- --check` (or `--all` for workspace tasks).
- **Report** what changed, what was verified, and what is still open. Update
  [`PORTING_HISTORY.md`](PORTING_HISTORY.md) only for landed work.

Tasks marked **high** are suitable for fast/cheap subagents: isolated files,
clear inputs, small output. Tasks marked **medium** need a careful agent that can
read one Java class or a generated packet family. Tasks marked **low** should be
done by the main agent or a stronger model.

---

## 11. Definition of done

For every task:

1. Code compiles with zero warnings.
2. New behavior has a unit test or golden test.
3. No existing worldgen golden regressed.
4. Generated artifacts are reproducible (`protocol-gen --check` where relevant).
5. Public APIs are documented with `///`.
6. The task file’s acceptance section is satisfied.
7. `PORTING_HISTORY.md` is updated only when the work is merged.
