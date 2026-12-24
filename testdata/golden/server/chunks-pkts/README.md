# Java chunk-packet golden data

Reference network payloads produced by the build-299
`com.hypixel.hytale.tools.golden.ChunkPacketDumper`
(`tools/java-dumper/src/build299/java/.../ChunkPacketDumper.java`). This is the
network counterpart of the chunk storage/codec fixtures. Regenerate, never
hand-edit.

The dumper builds deterministic synthetic runtime chunk states (no old
folder-worldgen API) and calls the real CoreServer packet builders:

```java
getCachedColumnPacket(0, x, z, heightmap)
getCachedTintsPacket(0, x, z)
blockSection.getCachedChunkPacket(0, x, y, z)
environmentSection.getCachedPacket(0, x, y, z)
fluidSection.getCachedPacket(0)
new SetChunkHeightmap(0, x, z, heightmap.serializeToInts())
```

Every payload is produced by the packet object itself:

```java
byte[] payload = new byte[packet.computeSize()];
packet.serialize(MemorySegment.ofArray(payload), 0);
```

There is **no framing** (no packet id/length header) and **no zstd
compression**. The manifest carries the packet id, size, file name, the exact
synthetic state (tint, Tree heightmap tops and per-section blocks/fluids/
environments) and each packet's `sentAtInit` flag.

## Regenerate

Prerequisites: JDK 25, Maven 3.10+, a build-299 Java source tree under
`~/Projects/hytale-shared-source` (or explicit `HYTALE_JAVA_SOURCE`) and the
installed build-299 pack at `Assets/Assets.zip` + `Assets/extracted/`.

```sh
# write testdata/golden/server/chunks-pkts/
tools/java-dumper/run-chunks.sh

# write an arbitrary directory
tools/java-dumper/run-chunks.sh /tmp/chunks-golden

# determinism gate: two isolated runs + diff against this directory
tools/java-dumper/run-chunks.sh --check
```

`run-chunks.sh` selects the build-299 `src/build299/java/...` source set by
default when that checkout exists; run it with `DUMPER_PARALLELISM=1` (the
script forces this) for the canonical asset-decode order.

## Coverage

| Chunk | Sections | Contents |
|---|---|---|
| `(0,0)` | `0..9` | legacy full-column range: section 0 has blocks/fluid/environment overrides, section 1 has non-uniform environment runs, section 3 has block/fluid, section 9 has a top block, other sections are all-air with uniform environments |
| `(4,-5)` | `-2, 0, 3, 12` | cubic arbitrary-Y coverage: negative section `-2` and above-legacy section `12` carry blocks/fluids/environment overrides; section 0 is data-less air; section 3 has a block |

Every chunk emits, in manifest order:

1. `SetColumn` (`heightmap` = Tree `topValues`, tint palette), `sentAtInit: true`
2. `SetChunkTintmap`, `sentAtInit: false`
3. `SetChunkHeightmap`, `sentAtInit: false`
4. per section (ascending section Y): `SetChunk`, `sentAtInit: true`;
   `SetChunkEnvironments`, `sentAtInit: true`; `SetFluids` when the section
   holds fluid, `sentAtInit: false`

Total: **38 packets, 395,485 payload bytes** across both chunks (manifest
84,825 B). Every packet carries the main chunk grid network id `0`.

## Files

```text
manifest.json
0_0/SetColumn_0_0.bin
0_0/SetChunkTintmap_0_0.bin
0_0/SetChunkHeightmap_0_0.bin
0_0/SetChunk_0_<sectionY>_0.bin
0_0/SetChunkEnvironments_0_<sectionY>_0.bin
0_0/SetFluids_0_<sectionY>_0.bin
4_-5/...                         (same names; section Ys -2, 0, 3, 12)
```

Negative coordinates and section Ys are kept verbatim in directory/file names
(`4_-5/SetChunk_4_-2_-5.bin`).

## manifest.json schema

```text
seed                         0
meta
  producer                   ChunkPacketDumper
  source                     hand-built build-299 chunk sections; synthetic
                             cubic Y + legacy 0..9 coverage
  payload                    computeSize + serialize, uncompressed, unframed
  packetOrder                per chunk: SetColumn, SetChunkTintmap,
                             SetChunkHeightmap, then per section (ascending Y):
                             SetChunk, SetChunkEnvironments, SetFluids
  sentAtInit                 initial load query subset
  stateSchema                tint/heightmap 1024 entries in indexColumn order;
                             section y is section Y; block/fluid/environment
                             rows use section-local y 0..31
  deterministic              fixed coordinates/state, no timestamps/paths
chunks[]                     (fixed order: (0,0), (4,-5))
  chunk                      [x, z]
  state
    tint                     1024 i32 tint palette values
    heightmap                1024 i32 Tree topValues
    sections[]               { y, uniformEnvironment, blocks[], fluids[],
                               environmentOverrides[] }
  packets[]                  (stable order described above)
    name                     SetChunk | SetColumn | SetChunkTintmap |
                             SetChunkHeightmap | SetChunkEnvironments |
                             SetFluids
    id                       packet id (131, 138, 133, 132, 134, 136)
    file                     relative path to the .bin
    size                     payload byte length
    sentAtInit               true for the initial chunk/section load set
    section                  [sectionX, sectionY, sectionZ] (section packets only)
packetsNotSentAtInit[]       packet types captured from the same chunk state but
                             not part of CoreServer's initial load query set
```

## `sentAtInit` and packet builders

| Packet | Builder | Sent at init? |
|---|---|---|
| `SetColumn` (138) | `BlockChunk.getCachedColumnPacket(0, x, z, heightmap)` | yes |
| `SetChunk` (131) | `BlockSection.getCachedChunkPacket(0, x, y, z)` | yes (per section) |
| `SetChunkEnvironments` (134) | `EnvironmentSection.getCachedPacket(0, x, y, z)` | yes (per section) |
| `SetChunkTintmap` (133) | `BlockChunk.getCachedTintsPacket(0, x, z)` | no — `WorldNotificationHandler.updateChunkTints` |
| `SetChunkHeightmap` (132) | `HeightmapSystems.ReplicateChanges` | no — heightmap updates |
| `SetFluids` (136) | `FluidSection.getCachedPacket(0)` | no — `ChunkSystems.ReplicateChanges` |

`SetChunkTintmap`, `SetChunkHeightmap` and `SetFluids` are real Java payloads
for the same chunk state, but their manifest entries say `sentAtInit: false`
and `packetsNotSentAtInit` records why they are not part of the first send.

## Determinism

`tools/java-dumper/run-chunks.sh --check` runs the dumper twice into isolated
temporary directories, diffs the two trees, then diffs the result against this
directory. Sources of variation are pinned: fixed synthetic states, no asset
reload timing in the printed JSON, deterministic section order and no
timestamps or absolute paths.

## Rust gate

`crates/hytale-world/tests/chunk_packets_golden.rs` reads each chunk's
`synthetic state` from the manifest, reconstructs the runtime `ChunkColumn`
(tint palette, Tree heightmap, arbitrary-Y sections) and compares every
packet encoded by the generated Rust protocol types byte-for-byte with the
committed `.bin` payloads. It also checks that `ChunkPacketBatch::full` carries
the manifest packets (minus the standalone heightmap update) in order and that
`initial` is exactly the `sentAtInit` subset. The test needs no asset pack.