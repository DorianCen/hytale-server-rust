# T78 — Build-299 shared-source baseline, oracle tooling and pack refresh kit

**Status:** done (session 110)
**Package:** `tools/`, docs, local Java/asset staging (no runtime feature port)
**Depends on:** none (T77 independent)
**Agent fit:** medium

## Goal

Move the Java reference baseline from archived `.hytale-source/hytale-shared-source`
(`387dc7e0a`, 2026-10-14, protocol build 258, CRC 3908406161) to
`~/Projects/hytale-shared-source` release `57ef9e20b` (2026-12-14, protocol
build 299, CRC 2063586476) without changing Rust runtime behavior yet. Make every
Java oracle path/config explicit, build the new Java oracle, record the real
delta, and stage a deterministic build-299 asset pack. `origin/pre-release`
(`fd0627922`, build 321, CRC 3515700416) is out of scope for this baseline.

## Current gaps

- `tools/java-dumper/run.sh`/`pom.xml` hard-code `.hytale-source/...` and old
  module paths (`WorldGenerator` moved to `builtin/WorldGenerator`). Because the
  dumper is one Maven project, five old-worldgen dumpers with missing imports
  (`ChunkDumper`, `ChunkPacketDumper`, `StorageDumper`, `LoaderDumper`,
  `Phase2Dumper`) block every non-worldgen dumper from compiling.
- The new checkout has no compiled Java classes/jar; the installed
  `HytaleServer.jar`/`Assets.zip` remain build 258.
- `HytaleAssets` has 131 JSON schemas (13 added, including
  `InputActionDefinition.json`), 55 stores (was 54), no `CommonAssetsIndex.hashes`,
  and `Server/World` is replaced by `Server/WorldGen/{Worlds,Zones,Biomes,Layers,CaveNodes,CaveTypes,BlockMasks,Noises,ClimateMasks,PrefabPatterns,Covers,UniquePrefabs,MaskImages}`.
- `tools/compare-java-versions.py` hides removals, schema/store counts and
  protocol counts; `tools/asset-golden-dumper/extract_stores.py` has no source
  override and omits `InputActionDefinition`; there is no deterministic pack
  builder/`CommonAssetsIndex.hashes` generator.
- Docs still pin old source/paths/counts (build 258/389 packets/120 schemas/54
  stores/old `WorldGenerator` path).

## Deliverables

- Add a source-root override (e.g. `HYTALE_JAVA_SOURCE`) to
  `tools/java-dumper/run.sh`/`pom.xml`, `tools/asset-golden-dumper/extract_stores.py`,
  `tools/java-baseline.sh` and `tools/protocol-dumper` source handling/docs; keep
  `.hytale-source` ignored. Stage `57ef9e20b` and build the new Java oracle
  (`HytaleServer/dist/HytaleServer/HytaleServer.jar` or compiled class trees)
  with JDK 25/Maven, recording exact commands/network requirements and how the
  old commit/pack remain recoverable.
- Repair `tools/java-dumper` module packaging/classpath for the new layout
  (`builtin/WorldGenerator`, new builtin/codec variants) and split/quarantine
  the five incompatible worldgen dumpers behind a profile or source set so
  non-worldgen dumpers compile and run. Full worldgen dumper port is T82.
- Update `extract_stores.py` for `57ef9e20b` and regenerate deterministic
  `tools/asset-golden-dumper/asset-stores.{json,md}` (55 stores / 131 schemas,
  `InputActionDefinition` included).
- Extend `tools/compare-java-versions.py` to report protocol settings/counts,
  changed/added/removed Server JSON, schema/store/layout deltas; rewrite
  `JAVA_VERSION_DIFF.md` for `387dc7e0a -> 57ef9e20b` (with an optional separate
  pre-release note). Update source-path/count prose in `README.md`,
  `ARCHITECTURE.md`, `PORTING.md`, `GOLDEN_DATA.md`, `TESTING.md`, `BENCHMARKS.md`,
  `CONNECTION_DEBUG.md`, `NEXT_STEPS.md`, `REMAINING.md`, task/tool READMEs.
  Leave measured golden counts to T80/T82.
- Define and implement a deterministic pack build workflow from the new
  `HytaleAssets` tree: sorted zip, `manifest.json`, generated
  `CommonAssetsIndex.hashes` (`<sha256> <Common-relative path>`, sorted, one per
  file), extraction layout matching `Assets/extracted`, provenance recorded.
  Use an official build-299 pack instead if one becomes available. Stage it
  behind a non-default path until T79/T80 land; document/clean the stale partial
  `Assets/Common` and `Assets/Server` copies.
- Centralize duplicated protocol constants (client-bot defaults, trace header,
  generated settings) and add `protocol-dumper --check`/stable `meta.source`
  normalization if low cost.

## Read first

- `tools/java-dumper/{run.sh,pom.xml,run-*.sh}` and
  `tools/java-dumper/src/main/java/com/hypixel/hytale/tools/golden/*.java`
- `tools/asset-golden-dumper/extract_stores.py`,
  `tools/compare-java-versions.py`, `tools/java-baseline.sh`,
  `tools/protocol-dumper/README.md`
- `JAVA_VERSION_DIFF.md`, `GOLDEN_DATA.md`, `TESTING.md`, `README.md`,
  `ARCHITECTURE.md`, `PORTING.md`
- Java new source: `HytaleServer/pom.xml`,
  `HytaleServer/builtin/WorldGenerator/pom.xml`,
  `HytaleServer/CoreServer/src/main/java/com/hypixel/hytale/server/core/asset/AssetRegistryLoader.java`,
  `HytaleAssets/Schema/`

## Acceptance

```sh
cargo test -p protocol-dumper
python3 tools/asset-golden-dumper/extract_stores.py --source ~/Projects/hytale-shared-source
python3 tools/compare-java-versions.py .hytale-source/hytale-shared-source ~/Projects/hytale-shared-source Assets/extracted
./tools/test.sh fast
```

- New Java source builds a usable oracle jar/classes; non-worldgen Java dumpers
  compile (or the split/profile is documented and verified).
- 55-store inventory reproduces deterministically; `compare-java-versions.py`
  reports build 299 with changed/added/removed counts; no stale old-pin docs
  outside historical `PORTING_HISTORY.md`, `done/` and old task records.
- Staged pack has deterministic contents, `manifest.json` and generated
  `CommonAssetsIndex.hashes`; old pack backup/rollback path is documented.
- `./tools/test.sh fast` and existing fmt/clippy gates remain green.

## Landed (session 110)

- **Oracle build and source override:** built the build-299 tree with
  `(cd ~/Projects/hytale-shared-source/HytaleServer && mvn -DskipTests package)`
  (offline failed only on uncached `maven-jar-plugin:3.5.1`; online succeeded
  in 1:21) producing `dist/HytaleServer/HytaleServer.jar` (122 MB, 40,877
  entries) and populated module class trees. `HYTALE_JAVA_SOURCE` / `--source`
  now select the checkout in `tools/java-dumper/run.sh`,
  `tools/asset-golden-dumper/extract_stores.py`, `tools/compare-java-versions.py`,
  `tools/java-baseline.sh`, `tools/protocol-dumper` and docs; archived
  `.hytale-source/hytale-shared-source` remains the default and rollback.
- **Java dumper split:** moved `ChunkDumper`, `ChunkPacketDumper`, `ChunkProbe`,
  `LoaderDumper`, `Phase2Dumper`, `StorageDumper` to
  `tools/java-dumper/src/worldgen/java/` behind `-Pworldgen`; extracted
  `JsonWriter`; `GoldenDumper` reflectively calls worldgen dumpers only when
  compiled/available (old source auto-selects `-Pworldgen`, build 299 writes the
  five non-worldgen JSONs and skips `zoom/climate/loader/chunks` until T82);
  `WorldConfigDumper` bridges both 2D/3D region APIs; new module jars
  (`Quiche`, `RocksDb`, `WorldEvents`) were added to `run.sh` packaging/CP.
  `mvn -o -f tools/java-dumper/pom.xml clean compile` passes against build 299;
  runtime smoke passed for `run.sh`, AssetDumper P0, EntityGameplay, Fluid,
  BlockHealth, NPC, WorldPlayer and WorldConfig dumpers.
- **Store inventory:** `extract_stores.py` now accepts `--source`/`--check`
  and regenerated `asset-stores.{json,md}` for build 299: **55 stores / 131
  schemas** (40 packet generators), adding `InputActionDefinition` (path
  `InputActions`, packet `InputActionPacketGenerator`, `loadsAfter`
  `RootInteraction`).
- **Comparison/docs:** extended `compare-java-versions.py` to report protocol
  settings/counts, schema/store/layout deltas and Server JSON
  changed/added/removed counts (plus `--all`); rewrote `JAVA_VERSION_DIFF.md`
  for `387dc7e0a -> 57ef9e20b` and updated source/count prose in
  `README.md`, `ARCHITECTURE.md`, `PORTING.md`, `GOLDEN_DATA.md`,
  `TESTING.md`, `BENCHMARKS.md`, `CONNECTION_DEBUG.md`, `NEXT_STEPS.md`,
  `REMAINING.md`, tool READMEs and fixture notes.
- **Deterministic pack builder:** added `tools/build-asset-pack.py` and staged
  `target/assets-build299/` (not default): `extracted/` (64,486 files including
  `CommonAssetsIndex.hashes` with 28,851 sorted `<sha256> <Common-relative path>`
  lines + copied `manifest.json`), `Assets.zip` (64,486 stored entries sorted,
  1980-01-01 timestamps, 0644 Unix mode, 4,015,233,787 bytes, SHA-256
  `d9e220e2a7c275acb2ecf2d3300c970971f5525e416dfdb977e3b1d9e47b62de`) and
  `provenance.json` (source commit/counts/hashes). A full second build produced
  byte-identical `Assets.zip` (`cmp` passed). Removed stale partial
  `Assets/Common` and `Assets/Server`, after verifying all files were exact
  duplicates of `Assets/extracted/{Common,Server}`; the old default
  `Assets/Assets.zip` + `Assets/extracted` remain untouched for rollback/T80.
- **Protocol/trace pin centralization:** `client-bot` defaults now derive from
  `hytale_protocol::generated::registry::settings`; `trace_fixture` asserts
  against the same generated settings; `protocol-dumper` supports optional
  `--source` (checkout root or protocol dir), `--check`, and normalized
  cross-checkout `meta.source`. Added Rust regression tests for path
  normalization and fixture check/mismatch.

## Verification (session 110)

```sh
(cd ~/Projects/hytale-shared-source/HytaleServer && mvn -DskipTests package)
# BUILD SUCCESS, 105 reactor projects, HytaleServer.jar 122 MB / 40877 entries
mvn -o -f tools/java-dumper/pom.xml compile
# EXIT 0 (15 main source files); old source -Pworldgen temp compile EXIT 0
HYTALE_JAVA_SOURCE=~/Projects/hytale-shared-source tools/java-dumper/run.sh /tmp/opencode/t78-runsh-new
# EXIT 0; wrote fastrandom/hashutil/mathutil/noise/registries.json; skipped worldgen 4
python3 tools/asset-golden-dumper/extract_stores.py --source ~/Projects/hytale-shared-source --check
# up to date: 55 stores (40 packet generators), 131 schemas
python3 tools/compare-java-versions.py .hytale-source/hytale-shared-source ~/Projects/hytale-shared-source Assets/extracted
# exit 0; protocol 258 -> 299, changed 148, Server JSON 1448/8075/12630
python3 tools/build-asset-pack.py --source ~/Projects/hytale-shared-source --out target/assets-build299
# second full build to temp: ZIP_IDENTICAL; zipSha256 matches provenance
cargo test -p protocol-dumper
# 8 tests passed (lib 3 + connection 2 + inventory 2 + json_check 1)
cargo test -p client-bot --test trace_fixture
# 2 passed
./tools/test.sh fast
# 1699 passed, 36 skipped
cargo clippy --workspace --all-targets -- -D warnings
# clean (only existing manifest unused-dependency warnings)
cargo fmt --all -- --check
# clean
```

## Notes

- Do not regenerate committed golden payloads or generated Rust here.
- JDK 25.0.4 and Maven 3.10.2 are installed; the new oracle build needed the
  network once to cache `maven-jar-plugin:3.5.1` (34 downloads). No build-299
  client or release jar exists locally beyond the source-built oracle jar.
- Next baseline tasks are T79 (protocol build 299) and T80 (asset pack +
  golden re-baseline), which should land together.