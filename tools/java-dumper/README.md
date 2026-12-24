# java-dumper

Standalone Maven project that emits deterministic golden data from the original Java
Hytale world-generation code. See [`../../testdata/golden/README.md`](../../testdata/golden/README.md)
for the format and the porting contract.

## How it works

The Java sources under the shared-source checkout selected by
`HYTALE_JAVA_SOURCE` are read-only reference material (default: the archived
`.hytale-source/hytale-shared-source` checkout, `387dc7e0a`/build 258; for the
build-299 checkout use `HYTALE_JAVA_SOURCE=~/Projects/hytale-shared-source`).
`run.sh` locates the worldgen module at `WorldGenerator` in the archived tree
and `builtin/WorldGenerator` in build 299. Instead of a parent-reactor
dependency, [`run.sh`](run.sh):

1. packages each upstream `target/classes` tree into `lib/hytale-<Module>.jar`
   (Maven's `system` scope requires a file, not a directory);
2. compiles this project against those jars plus `gson` and `joml`;
3. runs `com.hypixel.hytale.tools.golden.GoldenDumper` with `testdata/golden/` as its
   output directory.

If an upstream `target/classes` tree is missing, the script compiles that module first
via `mvn -pl <Module> -am compile`. For the build-299 tree the oracle jar can be
built (online on a fresh Maven cache) with
`(cd "$HYTALE_JAVA_SOURCE/HytaleServer" && mvn -DskipTests package)`;
it produces `dist/HytaleServer/HytaleServer.jar`.

The **registry dump** additionally boots the real CoreServer asset pipeline, so the
upstream `CoreServer` module (and its dependencies `AssetStore`, `Codec`, `Common`,
`Component`, `Protocol`, `Logger`, `Event`, `SneakyThrow`, `Registry`, `Storage`,
`Unsafe`, `FunctionalInterfaces`, `Metrics`, the vendored `ConcurrentFastUtil`, and
build-299's `libs/Quiche`, `libs/RocksDb` and `builtin/adventure/WorldEvents`) plus
the built-in plugins that register the block tick / farming codec variants
(`builtin/BlockTick`, `builtin/RandomTick`, `builtin/FallingBlocks`,
`builtin/adventure/Farming`, `builtin/adventure/WorldLocationCondition`) are packaged
into jars as well.

The build-299 worldgen dumpers (`Phase2Dumper`, `LoaderDumper`, `ChunkDumper`,
`WorldGenSupport`, plus the T84/T85 `ChunkPacketDumper` and `StorageDumper`) live
in `src/build299/java/` and are compiled with `-Pbuild299` (auto-selected by
`run.sh` for `builtin/WorldGenerator`). `Phase2Dumper`, `LoaderDumper` and
`ChunkDumper` implement the asset-graph `zoom.json`, `climate.json`,
`loader.json` and `chunks.json` dumps through
`HytaleAssetsWorldGenProvider("Default")`; `WorldGenStoresBootstrap` registers
all twelve `Server/WorldGen` stores during the shared `RegistryDumper.boot`.
`run.sh` defaults the build-299 world directory to `testdata/WorldGen` (the
6,199-JSON + 5-PNG Default-closure fixture) while the Java oracle itself always reads
the full `Assets/Assets.zip` + `Assets/extracted` pack. See
`testdata/golden/README.md` for exact provenance (source commit
`57ef9e20b47be7c890c0044e8c8b646c3873c9f1`), output sizes and schemas.

The old folder-worldgen dumpers (`ChunkDumper`, `ChunkPacketDumper`, `ChunkProbe`,
`LoaderDumper`, `Phase2Dumper`, legacy `StorageDumper`) remain in the separate
source set `src/worldgen/java/` because they depend on the archived JSON-loader
APIs. They are compiled with `-Pworldgen` (auto-selected by `run.sh` when pointing
at the archived checkout) and consume the versioned
`testdata/legacy/build258/Default` fixture. Override the enabled worldgen dumps
with `DUMPER_WITH_WORLDGEN=1` or `DUMPER_WITH_WORLDGEN=0` if needed.

## Run

```sh
tools/java-dumper/run.sh            # writes testdata/golden/
tools/java-dumper/run.sh /tmp/dump  # writes an arbitrary directory
```

Requires JDK 25 and Maven 3.10+. The build tries `mvn -o` first and falls back to an
online build if the local repository is incomplete. A module whose class tree
still contains an Eclipse "Unresolved compilation problem" stub (for example
after a partially failed upstream build) is deleted and recompiled before it is
packaged.

The registry dump needs the base-game asset pack at `Assets/Assets.zip` (the script
resolves it relative to the repository root — the pack is not part of the source tree).
`GoldenDumper` writes `registries.json` before the world-mask dumps because the asset
store iteration order depends on class-initialization order; moving it later changes
block ids and invalidates the committed chunk goldens.

## Asset-store dump (P0 + child stores)

`AssetDumper` reuses the registry boot and writes the phase-2 asset packets to
`testdata/golden/server/assets/`:

```sh
tools/java-dumper/run-assets.sh                     # default phase-2 set
tools/java-dumper/run-assets.sh /tmp/assets-golden   # arbitrary output directory
tools/java-dumper/run-assets.sh --check             # two isolated runs + diff

# narrower selections
tools/java-dumper/run-assets.sh --priority P0 /tmp/assets-p0
tools/java-dumper/run-assets.sh --priority P0,P1 --closure /tmp/assets-p01
tools/java-dumper/run-assets.sh --stores FluidFX,ParticleSystem --closure /tmp/assets-fx
```

`ASSET_PACK=<path>` overrides the pack (relative to the repository root or
absolute). See
[`../asset-golden-dumper/README.md`](../asset-golden-dumper/README.md) and
[`../../testdata/golden/server/assets/README.md`](../../testdata/golden/server/assets/README.md)
for the default selection, schema, sizes, known gaps and the deterministic
map-order canonicalization.

## Entity gameplay dump

`EntityGameplayDumper` boots the same real asset pipeline and writes the loaded
`EntityStatType`, `EntityEffect`, `DamageCause`, legacy `Projectile` and
new-style `ProjectileConfig` stores with their ids/keys and the gameplay-core
fields to `testdata/golden/server/entity/entity-gameplay.json`:

```sh
tools/java-dumper/run-entity-gameplay.sh                     # committed fixture
tools/java-dumper/run-entity-gameplay.sh /tmp/entity-golden   # arbitrary output directory
tools/java-dumper/run-entity-gameplay.sh --check              # two isolated runs + diff
```

The dump opts into the entity-condition and projectile-physics codec variants
so `Health`/`Stamina`, all 262 effects and the 190 `ProjectileConfig` assets
decode. The P0 asset dump deliberately keeps the previous boot, because
registering them would load more contained interactions/items and change the
committed P0 payloads. See
[`../../testdata/golden/server/entity/README.md`](../../testdata/golden/server/entity/README.md).

## Chunk-packet dump

`run-chunks.sh` selects the build-299 `ChunkPacketDumper` in
`src/build299/java/` for a build-299 checkout (including the default
`~/Projects/hytale-shared-source` when present) and the archived old-worldgen
`src/worldgen/java/.../ChunkPacketDumper.java` only for an explicit archived
`HYTALE_JAVA_SOURCE`. The build-299 dumper constructs deterministic synthetic
chunk states — chunk `(0,0)` with legacy sections `0..9`, chunk `(4,-5)` with
sections `-2, 0, 3, 12` — and writes real Java `SetColumn`, `SetChunkTintmap`,
`SetChunkHeightmap`, per-section `SetChunk`/`SetChunkEnvironments` and
non-empty `SetFluids` payloads with main chunk grid network id `0`. It calls the
real builders (`BlockSection.getCachedChunkPacket(groupId, x, y, z)`,
`BlockChunk.getCachedColumnPacket/getCachedTintsPacket`,
`EnvironmentSection.getCachedPacket`, `FluidSection.getCachedPacket` and
`new SetChunkHeightmap`). The manifest records the exact tint/heightmap/section
state used by the Rust gate.

```sh
tools/java-dumper/run-chunks.sh                     # write testdata/golden/server/chunks-pkts/
tools/java-dumper/run-chunks.sh /tmp/chunks-golden   # arbitrary output directory
tools/java-dumper/run-chunks.sh --check             # two isolated runs + diff
```

See
[`../../testdata/golden/server/chunks-pkts/README.md`](../../testdata/golden/server/chunks-pkts/README.md)
for the manifest schema, packet list and `sentAtInit` semantics.

## World-storage dump

`run-storage.sh` selects `StorageDumper` and its fixture from the source checkout:

- build-299 (`builtin/WorldGenerator`, or `HYTALE_JAVA_SOURCE=~/Projects/hytale-shared-source`
  by default when that checkout exists): `src/build299/java/.../StorageDumper.java`
  hand-builds `ChunkStore` holders with the real component codecs and writes
  `testdata/golden/server/storage/java-world-299/` (modern chunk with section
  `Entity`/`BlockComponent`/`PendingSpawn` and Tree heightmap; legacy chunk with
  `EnvironmentChunk`/`EntityChunk`/`BlockComponentChunk` plus Java splitter
  migration output `expected/legacy-migrated.bson`).
- archived checkout (explicit `HYTALE_JAVA_SOURCE=.hytale-source/...`): the
  old-worldgen `src/worldgen/java/.../StorageDumper.java` writes the archived
  `testdata/golden/server/storage/java-world/` fixture.

```sh
tools/java-dumper/run-storage.sh                       # write the selected fixture
tools/java-dumper/run-storage.sh /tmp/storage-golden   # arbitrary output directory
tools/java-dumper/run-storage.sh --check               # two isolated runs + diff
```

See
[`../../testdata/golden/server/storage/README.md`](../../testdata/golden/server/storage/README.md)
for both fixture layouts and the Rust gates.

## Rust save reload check

`WorldStorageProbe` is the reverse storage gate: it reads a **Rust-written**
region with the real Java `IndexedStorageFile`, `BsonUtil.readFromBuffer`,
`ChunkStore.REGISTRY`, `ChunkColumn`/`BlockSection` and `BlockType` asset map,
then checks one block by name.

```sh
rm -rf target/headless-smoke
cargo run -q -p hytale-server -- headless --save target/headless-smoke --chunk 4,-5
cargo run -q -p hytale-server -- load-chunk --save target/headless-smoke --chunk 4,-5 \
    --set-block 129,250,-159,4
tools/java-dumper/run-reload-check.sh target/headless-smoke 4 -5 129 250 -159 Debug_Test_Block
```

The script prints `java reload check: ok` and exits non-zero when the region,
the blob, the component or the expected block name is wrong. An optional
8th argument `modern` or `legacy` re-serializes the loaded holder and also
checks the preserved section `Entity`/`BlockComponent`/`PendingSpawn`/Tree
heightmap components (and that migrated legacy keys are gone).
`run-save-check.sh` with no arguments runs the complete reverse fixture gate:
Rust rewrites both `java-world-299` chunks, then Java reloads and checks them.
It writes no fixture; the check runs against a fresh temporary save.
`WorldStorageProbe` and `StorageDumper` share `ChunkStoreBootstrap`, which
installs the minimal `AssetModule`/`LegacyModule`/`EntityModule` stubs and
registers the real chunk/entity components on `ChunkStore.REGISTRY` /
`EntityStore.REGISTRY` (including build-299 `PendingSpawn`).

`run.sh` forwards `DUMPER_EXTRA_ARGS` to the entry point, so wrapper scripts can
pass tool-specific arguments without a new run script.

## World config dump and probe

`WorldConfigDumper` writes the per-world `config.json` with the real build-299
`WorldConfig` codec (version 5) and boots the asset stores its static
initialiser needs. The golden contains 3D `Box` chunk regions and
`IsSeasonalModelAttachmentsEnabled=false`; the previous v4 document remains
committed as `config-v4.json` for the Rust migration gate (the v5 Java codec
only writes version 5). The `probe` mode is the reverse gate: it loads a
Rust-written config with the real codec and checks Version 5, the seasonal flag,
the 3D region boxes and the expected fields.

```sh
tools/java-dumper/run-world-config.sh                       # write testdata/golden/server/world-config/
tools/java-dumper/run-world-config.sh /tmp/world-config     # arbitrary output directory
tools/java-dumper/run-world-config.sh --check               # two isolated runs + diff

cargo run -q -p hytale-server -- world-config \
    --input testdata/golden/server/world-config/config.json --save target/world-config-smoke
tools/java-dumper/run-world-config.sh --probe target/world-config-smoke/config.json
```

The dumper registers the provider codecs that `Universe` normally installs
(Global spawn, Void world gen, Disabled world map, default chunk/resource
storage). The probe strips `GameplayConfig` before the codec decode because this
harness cannot load the gameplay-config assets; the key is checked from the
parsed document instead. See
[`../../testdata/golden/server/world-config/README.md`](../../testdata/golden/server/world-config/README.md).

## Player data dump and probe

`WorldPlayerDumper` writes a real `EntityStore` holder document with the same
path `DiskPlayerStorageProvider` uses (`EntityStore.REGISTRY.serialize` +
`BsonUtil.writeDocument`). The `probe` mode is the reverse gate: it deserializes
a Rust-written player file with the real registry and checks the core
components.

```sh
tools/java-dumper/run-player-data.sh                    # write testdata/golden/server/player-data/
tools/java-dumper/run-player-data.sh /tmp/player-data   # arbitrary output directory
tools/java-dumper/run-player-data.sh --check            # two isolated runs + diff

cargo run -q -p hytale-server -- player-data \
    --input testdata/golden/server/player-data/12345678-1234-5678-9abc-def012345678.json \
    --save target/player-smoke
tools/java-dumper/run-player-data.sh --probe \
    target/player-smoke/players/12345678-1234-5678-9abc-def012345678.json
```

The dumper registers the `EntityModule.setup()` ids for the ported core set
(`UUID`, `Transform`, `WorldGenId`). Unknown components are preserved by the Rust
holder, so a full Java player save round-trips before the gameplay component
codecs land. See
[`../../testdata/golden/server/player-data/README.md`](../../testdata/golden/server/player-data/README.md).

## Whole-save check

`run-save-check.sh` runs the config, player and chunk probes against one
Rust-written save:

```sh
tools/java-dumper/run-save-check.sh target/save-smoke 4 -5 129 250 -159 Debug_Test_Block
```

It uses `config.json`, the first `players/*.json` and the region file for the
given chunk. The Rust side is `WorldSave` / `hytale-server world-boot`.

## Live registry snapshot

`RegistrySnapshot` writes the block / fluid / environment maps of the
**currently loaded** JVM in the same schema as `registries.json`. A server
calls it after its asset load (including mods):

```java
RegistrySnapshot.write(Path.of("run/worldgen-registries.json"));
```

The class reads the static CoreServer maps; it does not boot anything. For a
standalone exercise of the writer (booting the stubs first):

```sh
DUMPER_MAIN=com.hypixel.hytale.tools.golden.RegistrySnapshot \
  tools/java-dumper/run.sh /tmp/live-registries
```

See [`../../done/LIVE_SNAPSHOT.md`](../../done/LIVE_SNAPSHOT.md) for the full
integration and validation workflow (`worldgen-cli registries --compare`).

## Determinism check

```sh
tools/java-dumper/check.sh
```

Runs `run.sh` twice into isolated temporary directories, fails on any diff,
and then diffs the fresh output against the committed `testdata/golden/` so a
stale or hand-edited golden file is caught. This is the gate referenced in
`NEXT_STEPS.md` and `ARCHITECTURE.md` §6.

The canonical dump runs the asset pipeline with `common.parallelism=1`
(`DUMPER_PARALLELISM=1`, the default). The build-299 chunk dump uses the
vanilla provider seed label `SeedString("ChunkGenerator")`; the archived
folder-worldgen chunk dumper additionally accepts
`DUMPER_LOADER_SEED=<label>` (e.g. to reproduce the earlier per-seed
convention). `run.sh` accepts `DUMPER_PARALLELISM=<n>` for the
registry-order investigation: with parallel decode, a few sibling block ids
(and `Lava`/`Tar`) swap between runs — see the `meta` block of
`registries.json` and `REMAINING.md` §6.

## Layout

- `pom.xml` – build and dependencies.
- `run.sh` – build + run entry point.
- `run-assets.sh` – build + run entry point for the asset-store dump
  (wraps `run.sh` with `AssetDumper`; `--check` runs the determinism gate;
  `--priority`/`--stores`/`--closure` select a subset).
- `run-chunks.sh` – build + run entry point for the chunk-packet dump
  (wraps `run.sh` with `ChunkPacketDumper`; `--check` runs the determinism gate
  and selects the build-299 synthetic fixture or archived old-worldgen fixture
  from the source checkout).
- `run-storage.sh` – build + run entry point for the Java world-storage dump
  (wraps `run.sh` with `StorageDumper`; `--check` runs the determinism gate and
  selects `java-world-299` for a build-299 checkout or `java-world` for the
  archived checkout).
- `run-reload-check.sh` – build + run entry point for the reverse storage gate
  (wraps `run.sh` with `WorldStorageProbe`; optional `modern|legacy` component
  check; no fixture is written).
- `run-world-config.sh` – build + run entry point for the world config fixture
  and probe (wraps `run.sh` with `WorldConfigDumper`; `--check` runs the
  determinism gate).
- `run-player-data.sh` – build + run entry point for the player holder fixture
  and probe (wraps `run.sh` with `WorldPlayerDumper`; `--check` runs the
  determinism gate).
- `run-save-check.sh` – whole-save/reverse gate: with no arguments it rewrites
  both build-299 storage fixture chunks through Rust and verifies Java decodes
  and re-serializes their components; with a save directory it runs the config,
  player and chunk probes against one save (no fixture is written).
- `src/main/java/com/hypixel/hytale/tools/golden/GoldenDumper.java` – the dumper
  (math/noise dumps).
- `src/build299/java/com/hypixel/hytale/tools/golden/Phase2Dumper.java` – the
  build-299 Phase-2 dumps (`zoom.json`, `climate.json`): the Default world
  climate mask and climate graph/noise from `Server/WorldGen/Worlds/Default.json`
  + `ClimateMasks/Continents.json`.
- `src/build299/java/com/hypixel/hytale/tools/golden/WorldGenStoresBootstrap.java`
  – registers the twelve `Server/WorldGen` asset stores for the shared
  `RegistryDumper.boot` (including the minimal `TaskRegistry` stub).
- `src/build299/java/com/hypixel/hytale/tools/golden/WorldGenSupport.java` – shared
  build-299 worldgen boot (`RegistryDumper.boot`, `AssetModule`/chunk component
  stubs), `HytaleAssetsWorldGenProvider` construction and `WorkItem` runner.
- `src/build299/java/com/hypixel/hytale/tools/golden/LoaderDumper.java` – the
  build-299 `loader.json`: `WorldGenMembershipSnapshot` asset inventory,
  statistics and memberships, provider metadata, built generator graph and
  per-seed unique-zone/spawn/unique-prefab/zone-biome-height-tint-environment
  samples.
- `src/build299/java/com/hypixel/hytale/tools/golden/ChunkDumper.java` – the
  build-299 `chunks.json`: seeds `0/1/42` × chunks `(0,0),(4,-5),(-27,8)`
  through the real `ChunkGeneratorExecution`, column run-length encoded with
  tint/biome/zone/environment/block/fluid/priority and debug references.
- `src/worldgen/java/com/hypixel/hytale/tools/golden/Phase2Dumper.java`,
  `LoaderDumper.java`, `ChunkDumper.java` – the archived build-258 folder
  dumpers, used only with `-Pworldgen` and `testdata/legacy/build258/Default`.
- `src/main/java/com/hypixel/hytale/tools/golden/RegistryDumper.java` – the registry
  dump (`registries.json`): the real block / fluid / environment registries of the
  base-game asset pack, produced by running the vanilla CoreServer asset pipeline
  (`AssetRegistryLoader`) over `Assets/Assets.zip`.
- `src/main/java/com/hypixel/hytale/tools/golden/AssetDumper.java` – the
  asset-store dump (`testdata/golden/server/assets/`): the real
  `generateInitPacket` payloads (uncompressed, unframed) and the key/id index,
  booting the same pipeline as `RegistryDumper`. The default set is P0 + P1 +
  the child-store dependency roots (including `InputActionDefinition`); the
  `loadsAfter` closure is included, and `--priority`/`--stores`/`--closure`
  narrow it.
- `src/build299/java/com/hypixel/hytale/tools/golden/ChunkPacketDumper.java` –
  the build-299 chunk-packet dump (`testdata/golden/server/chunks-pkts/`):
  deterministic synthetic legacy `0..9` + arbitrary cubic-Y sections, real
  Java packet builders carrying main grid id `0`, and manifest state for the
  Rust golden test. The archived old-worldgen equivalent stays in
  `src/worldgen/java/.../ChunkPacketDumper.java` for the pre-build-299 checkout.
- `src/build299/java/com/hypixel/hytale/tools/golden/StorageDumper.java` – the
  build-299 Java world save (`testdata/golden/server/storage/java-world-299/`):
  hand-built `ChunkStore` holders with section `Entity`/`BlockComponent`/
  `PendingSpawn`, Tree heightmap, legacy column components and Java splitter
  migrated output. The archived pre-build-299 equivalent stays in
  `src/worldgen/java/.../StorageDumper.java` for `java-world/`.
- `src/main/java/com/hypixel/hytale/tools/golden/WorldStorageProbe.java` – the
  Rust save reload check: deserializes a Rust-written region with the real
  Java chunk codecs, resolves one block through the `BlockType` map, and with
  an optional mode re-serializes the holder to check the opaque components,
  Tree heightmap and removed legacy keys.
- `src/main/java/com/hypixel/hytale/tools/golden/WorldConfigDumper.java` – the
  world config fixture writer and reverse probe: real build-299 `WorldConfig.CODEC`
  v5 save/load (3D boxes, seasonal flag) plus the expected-field checks.
- `src/main/java/com/hypixel/hytale/tools/golden/WorldPlayerDumper.java` – the
  player holder fixture writer and reverse probe: real `EntityStore.REGISTRY`
  serialization plus the core-component checks.
- `src/main/java/com/hypixel/hytale/tools/golden/ChunkStoreBootstrap.java` –
  shared minimal `AssetModule`/`LegacyModule` boot and `ChunkStore` component
  registration used by `StorageDumper` and `WorldStorageProbe`.
- `src/main/java/com/hypixel/hytale/tools/golden/NpcDumper.java` – the NPC
  navigation/steering/expression/damage fixture
  (`testdata/golden/server/npc/npc.json`): the real `SearchDirections` tables
  (via reflection), pursue/evade/rotate steering outputs,
  `NPCPhysicsMath.isInViewCone` results, `Expression`/`StdScope` outputs and
  `DamageCalculator.computeDamageRange` cases.
- `lib/` and `target/` – generated build output, not source.

The upstream `ProceduralLibrary`/`WorldGenerator` classes reference `fastutil` and
`sentry`; both are resolved from the local Maven repository and added to the runtime
classpath by `run.sh`.
