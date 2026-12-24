# Tools

Helper tooling for the Rust server, Java golden oracle and protocol/asset
pipelines. All Java reference sources are read-only; select the checkout with
`HYTALE_JAVA_SOURCE` (default: archived
`.hytale-source/hytale-shared-source`, commit `387dc7e0a` / build 258; build-299
release checkout: `~/Projects/hytale-shared-source`, commit `57ef9e20b`).

## Source and comparison

- `compare-java-versions.py OLD_ROOT NEW_ROOT [RUST_ASSET_ROOT] [--all]` —
  protocol settings/counts and files, schema/store inventory deltas, asset
  layout, Rust pack match, and Server JSON changed/added/removed counts
  (add `--all` for every path).
- `asset-golden-dumper/extract_stores.py [--source PATH] [--check]` — extract
  the `AssetRegistryLoader.java` store inventory to `asset-stores.{json,md}`.
  Build 299: 55 stores / 131 schemas (`InputActionDefinition` added); archived
  baseline: 54 stores / 119 schemas.
- `java-baseline.sh` — Java validation/boot baseline; honors
  `HYTALE_JAVA_SOURCE`, `HYTALE_JAVA_JAR`, `HYTALE_JAVA_ASSETS`,
  `HYTALE_JAVA_ASSETS_ZIP`.

## Protocol pipeline

- `protocol-dumper` (Rust crate) parses generated Java protocol sources into
  IR (`inventory`, `connection`, `all`). `--source` is optional (uses
  `HYTALE_JAVA_SOURCE` or the archived checkout) and accepts either a generated
  protocol directory or a shared-source checkout root; `--check` verifies an
  existing fixture instead of writing it. `meta.source` is normalized so
  fixtures stay portable.
- `protocol-gen` consumes `testdata/golden/server/protocol/protocol.json` and
  emits `crates/hytale-protocol/src/generated/**`; run `--check` for staleness.

## Java golden dumper

- `java-dumper/run.sh` packages compiled upstream module classes into
  `java-dumper/lib/` and runs the dumper entry point. Set `HYTALE_JAVA_SOURCE`
  to switch checkouts; `WorldGenerator` resolves from the archived layout and
  from `builtin/WorldGenerator` for build 299. See
  [`java-dumper/README.md`](java-dumper/README.md).
- Non-worldgen entry points: `run-assets.sh`, `run-entity-gameplay.sh`,
  `run-fluid.sh`, `run-block-health.sh`, `run-block-components.sh`,
  `run-world-config.sh`, `run-player-data.sh`, `run-npc.sh`.
- T78 moved the archived folder-worldgen dumpers to
  `java-dumper/src/worldgen/java/` (legacy `-Pworldgen` profile); T82 added the
  build-299 asset-graph dumpers under `java-dumper/src/build299/java/`
  (`Phase2Dumper`, `LoaderDumper`, `ChunkDumper`, `WorldGenSupport`), and
  regenerated `zoom/climate/loader/chunks` deterministically with `check.sh`.
  T80/T84/T85 refreshed the non-worldgen asset/gameplay/storage/chunk-packet
  fixtures.

## Deterministic asset-pack builder

`build-asset-pack.py` builds a new pack from a shared-source `HytaleAssets`
tree, always staging to a non-default output directory:

```sh
tools/build-asset-pack.py \
  --source ~/Projects/hytale-shared-source \
  --out target/assets-build299
```

Outputs:

```text
target/assets-build299/extracted/       directory pack (Common/ Cosmetics/ Server/ + manifest.json + CommonAssetsIndex.hashes)
target/assets-build299/Assets.zip       deterministic stored zip (sorted entries, fixed 1980-01-01 timestamp, 0644 Unix mode)
target/assets-build299/provenance.json  source commit, counts, hashes, zip size/sha
```

`CommonAssetsIndex.hashes` contains sorted `<sha256> <Common-relative path>`
lines (one per non-hidden Common file); `manifest.json` is copied from the
source tree. Hidden files and the root `Schema/`/README metadata are not packed,
matching the existing pack layout. T80 installed the build-299 pack as the
default `Assets/Assets.zip` and `Assets/extracted`; the old build-258 pack is
archived under `target/assets-archive-build258/` for rollback and the
build-299 provenance remains at `target/assets-build299/provenance.json`.

The stale partial `Assets/Common` and `Assets/Server` copies from earlier manual
extractions were exact duplicates of `Assets/extracted/{Common,Server}` and
were removed in T78 (verified byte-identical before deletion).