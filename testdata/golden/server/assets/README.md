# Asset-store golden data (P0 + child stores)

Reference output of the real Java CoreServer asset pipeline for the phase-2
store set: P0, P1, and the P2/P3 dependency roots that feed their indexes.
Produced by `com.hypixel.hytale.tools.golden.AssetDumper`; regenerate, never
hand-edit.

## Regenerate

Prerequisites: JDK 25, Maven 3.10+, the read-only Java source tree selected
by `HYTALE_JAVA_SOURCE` (default `.hytale-source/hytale-shared-source`; build
299 is at `~/Projects/hytale-shared-source`), and the base-game pack at
`Assets/Assets.zip` (4.0 GB for build 299, not part of the source tree).

```sh
# write the default phase-2 set into testdata/golden/server/assets/
tools/java-dumper/run-assets.sh

# write an arbitrary directory
tools/java-dumper/run-assets.sh /tmp/assets-golden

# determinism gate: two isolated runs + diff against this directory
tools/java-dumper/run-assets.sh --check

# narrower selections (for local investigation)
tools/java-dumper/run-assets.sh --priority P0 /tmp/assets-p0
tools/java-dumper/run-assets.sh --priority P0,P1 --closure /tmp/assets-p01
tools/java-dumper/run-assets.sh --stores FluidFX,ParticleSystem --closure /tmp/assets-fx
```

`ASSET_PACK=<path>` overrides the pack (relative to the repository root or
absolute). `DUMPER_PARALLELISM` defaults to `1`; the committed data is the
single-threaded decode. The dumper boots the vanilla pipeline exactly like the
registry dump: `Options.parse([])`, inert `HytaleServer`/`Universe` stubs, the
`AssetRegistryLoader` static initializer, the plugin-module stores and codec
variants, the pack's `CommonAssetsIndex.hashes`, and `Assets/Assets.zip` mounted
as a zip `FileSystem`.

### Store selection

Without a selector, the dumper emits:

- every P0 and P1 store;
- the explicit P2/P3 roots `FluidFX`, `ItemSoundSet`, `SoundEvent`,
  `TagPattern`, `ParticleSystem`, `ParticleSpawner`, `ItemReticleConfig`,
  `ItemPlayerAnimations`;
- `InputActionDefinition` (added in build 299, empty in the vanilla
  pack) and the transitive `loadsAfter` closure of those extra roots
  (`AudioCategory`, `AudioState`, for example).

`--priority P0` reproduces the old P0-only set. `--stores A,B --closure` selects
explicit stores and their `loadsAfter` dependencies. The closure follows the
`loadsAfter` edges in `tools/asset-golden-dumper/asset-stores.json`; names that
are not part of the asset-store inventory (54 stores in the archived
baseline, 55 including `InputActionDefinition` in the build-299 inventory) are
recorded as `meta.missingDependencies`, never invented.

The build-299 inventory adds the P3 `InputActionDefinition` store; the default
phase-2 selection includes it as an explicit extra root. It emits
`UpdateInputActionConfigs` (packet id 95) with a 7-byte empty payload
(`01000000000000`, SHA-256
`847b68e04850722a806bb44550e8c03218f8dfac46c78fd719ffe1303f915b60`): the store
loads 0 assets because the pack has no `Server/InputActions` directory.

## Files

| File | Contents | Size |
|---|---|---:|
| `index.json` | meta + per-store keys, numeric ids, counts, packet metadata | 1,409,150 B |
| `BlockBoundingBoxes.bin` | `UpdateBlockHitboxes` init payload | 12,075 B |
| `BlockType.bin` | `UpdateBlockTypes` init payload | 5,909,028 B |
| `Environment.bin` | `UpdateEnvironments` init payload | 7,510 B |
| `Fluid.bin` | `UpdateFluids` init payload | 6,175 B |
| `Item.bin` | `UpdateItems` init payload | 2,651,099 B |
| `PhysicalMaterial.bin` | `UpdatePhysicalMaterials` init payload | 321 B |
| `BlockBreakingDecal.bin` | `UpdateBlockBreakingDecals` init payload | 1,253 B |
| `BlockParticleSet.bin` | `UpdateBlockParticleSets` init payload | 5,147 B |
| `BlockSoundSet.bin` | `UpdateBlockSoundSets` init payload | 3,108 B |
| `ItemCategory.bin` | `UpdateItemCategories` init payload | 6,569 B |
| `ItemQuality.bin` | `UpdateItemQualities` init payload | 3,541 B |
| `AudioCategory.bin` | `UpdateAudioCategories` init payload | 6,140 B |
| `AudioState.bin` | `UpdateAudioStates` init payload | 1,374 B |
| `FluidFX.bin` | `UpdateFluidFX` init payload | 422 B |
| `ItemSoundSet.bin` | `UpdateItemSoundSets` init payload | 1,489 B |
| `ParticleSpawner.bin` | `UpdateParticleSpawners` init payload | 1,809,878 B |
| `ParticleSystem.bin` | `UpdateParticleSystems` init payload | 523,142 B |
| `SoundEvent.bin` | `UpdateSoundEvents` init payload | 768,720 B |
| `TagPattern.bin` | `UpdateTagPatterns` init payload | 7,303 B |
| `ItemPlayerAnimations.bin` | `UpdateItemPlayerAnimations` init payload | 1,518,341 B |
| `ItemReticleConfig.bin` | `UpdateItemReticles` init payload | 754 B |
| `InputActionDefinition.bin` | `UpdateInputActionConfigs` empty init payload | 7 B |

Total: 13,243,396 B of payloads (12.6 MiB) plus the 1.4 MiB index.
`BlockTypeListAsset`, `PrefabListAsset`, `GameplayConfig` and `ModelAsset` have
no packet generator in the Java server, so they only appear in `index.json`.
`BlockSet` has a generator, but it needs a server module that the asset-only boot
does not install; its index entry records `packetError` and has no `.bin`.

Build 299 (`protocolBuildNumber=299`, `protocolCrc=2063586476`) re-baselined
all 22 packet payloads (including the empty `InputActionDefinition` packet). Key loaded counts: 6,159 block types, 21 fluids, 135
environments, 3,984 items, 197 tag patterns, 181 player animations, 2,470
particle spawners, 802 particle systems, 1,577 sound events, 36 item sound
sets, 58 block sound sets and 5 fluid FX. The committed hashes follow the
canonical single-worker output and reproduce byte-for-byte under `--check`.

## Payload format

`<Store>.bin` is the **exact uncompressed packet payload** of
`packetGenerator.generateInitPacket(assetMap, assets)`:

```java
Packet packet = generator.generateInitPacket(assetMap, assets);
byte[] payload = new byte[packet.computeSize()];
packet.serialize(MemorySegment.ofArray(payload), 0);
```

There is **no framing** (no packet-id/length header) and **no zstd
compression**. `packetId` / `packetSize` in `index.json` come from the packet
object (`packet.getId()` / `packet.computeSize()`). To frame it like the server,
prefix the 8-byte frame header and apply the packet's `IS_COMPRESSED` policy.

### Deterministic map order

The vanilla generators build several protocol dictionaries with **enum keys**
in fastutil hash maps (e.g. `ItemBase.interactions` keyed by `InteractionType`,
`BlockType.support` keyed by `BlockNeighbor`). An enum's `hashCode` is its
identity hash, so their iteration order differs between JVM runs. Before
serialization the dumper walks the generated `com.hypixel.hytale.protocol`
object graph and replaces every `java.util.Map` with a `LinkedHashMap` sorted by
a deterministic key order (enum: class name then ordinal; number: numeric;
string: lexicographic). The **entries and values are unchanged** — only the
dictionary order is canonicalized — and `computeSize`/`serialize` are still the
packet object's own path. Without this step `BlockType.bin` and `Item.bin`
differ between runs.

## index.json schema

```text
meta:
  producer, inventory, inventoryStoreCount, storeFilter, selectedStoreCount, pack, packFormat,
  packKey, protocolVersion, protocolCrc, protocolBuildNumber, parallelism,
  boot, payload, indexOrder, missingPackets, packetErrors,
  missingDependencies, loadFailures, deterministic
stores[]:                       (in selected-store inventory order)
  store, class, path, map, keyType, priority, packKey
  count                         loaded asset count (includes preloaded assets)
  maxId                         next index of indexed maps (absent for DefaultAssetMap)
  ids                           { key: numeric id }, sorted by key (indexed maps only)
  keys                          sorted key array
  packetGenerator, packetClass, packetId, packetSize
  bin, sha256                   empty for stores without a packet generator
  packetError                   only when the generator needs an un-booted server module
  loadFailures                  only when decode failures were recorded
```

Numeric ids are the ids of the store's `AssetMap` (`BlockTypeAssetMap` /
`IndexedLookupTableAssetMap`), i.e. the ids the server sends. They match
`../registries.json` exactly for the P0 stores (6159 blocks, 21 fluids, 135
environments).

## Known gaps (recorded in `index.json`)

The boot is the same canonical one as the registry dump, so it inherits its
gaps:

- `PrefabListAsset` fails to decode: `PrefabReference.processPrefabPath` calls
  `PrefabStore.getAssetPrefabsPath()` → `AssetModule.getBaseAssetPack()`, and
  the dumper does not boot `AssetModule`, so every list throws
  `NullPointerException: Cannot invoke "AssetModule.getBaseAssetPack()" because
  the return value of "AssetModule.get()" is null`. Consequently the one block
  type that references such a list (`ExamplePrefabPlacementBlock_Tree`) is
  missing from `BlockType` (as in `registries.json`). The store count is 0.
- `GameplayConfig` count is 0: its `Default` asset fails validation because
  `CameraEffects.DamageEffects` references `Damage_Fall`, and the camera-effect
  child store is not registered in the canonical boot.
- `BlockSet` (80 assets) has no payload: `BlockSetPacketGenerator` calls
  `BlockSetModule.getInstance().getBlockSets()`, and the asset-only boot does
  not install that module. The index entry is complete and carries
  `packetError`.
- Interaction/camera child stores report decode failures because their plugin
  codec variants are not registered; `Fluid` reports three failed child
  interactions and `ModelAsset` (340 loaded) carries 166 decode failures.
- 37 `Item` assets fail to decode for the same reason (their interaction
  references are unresolved); the item packet contains the 3984 loaded items
  (3,973 pack JSON files minus 37 failures plus 48 preloaded state assets).

`loadFailures.failedPaths` are relative to the pack root; no absolute path or
timestamp is written anywhere.

## Rust consumers

- `crates/hytale-assets/tests/registry.rs` checks the file-backed store ids and
  block semantics against `index.json` / `registries.json`.
- `crates/hytale-assets/tests/asset_packets.rs` encodes
  `PhysicalMaterial.bin` and `BlockBoundingBoxes.bin` from the real registry and
  compares them byte-for-byte. Maps use ascending integer keys, matching
  `AssetDumper.canonicalizeMaps`; `Hitbox` components are double→float.
- The same test encodes `Environment.bin` and `Fluid.bin` and compares every
  field except the Rust-owned tag arrays, including `fluidParticles`,
  `fluidFXIndex` and `blockSoundSetIndex`. Java's tag indexes are global across
  all stores (54 in the archived baseline); the Rust registry assigns its own
  deterministic indexes and publishes them in `ServerTags`, so tag arrays
  intentionally differ.
- `crates/hytale-assets/tests/block_item_packets.rs` decodes `BlockType.bin` and
  `Item.bin` and compares the implemented fields by block name/item key. Block
  ids, group ids and tag indexes are Rust-owned, so id references are
  normalized through the Rust registries; the item map uses string keys and is
  compared directly (`blockId` by block name). `blockSoundSetIndex` is compared
  against the child store.
- `crates/hytale-assets/tests/child_store_packets.rs` decodes every new
  child-store payload and verifies each `index.json` size/hash against the
  committed file.
- `child_store_golden.rs`, `item_child_store_packets.rs` and
  `tag_pattern_packets.rs` byte-compare the ten block/fluid/item child packets,
  check the store counts/ids against `index.json`, verify all 3,984 item fields,
  and prove `UpdateTagPatterns` + `ServerTags` consistency.
- `crates/hytale-server/tests/asset_validation.rs` runs the same live-registry
  validation as `hytale-server --validate-assets`: all 49 config packets from
  the 52 validated stores decode in dependency order, encode deterministically,
  and every asset tag index resolves in `ServerTags`.
