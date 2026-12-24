# Testing tiers

`cargo test --workspace` is the correctness gate, not the inner loop. Most of
its wall time is asset-backed integration tests that load `Assets/Assets.zip`
and boot a `WorldThread`/world generator. Use the tiers below while developing.

## Commands

```sh
./tools/test.sh unit          # in-crate unit tests, no asset pack
./tools/test.sh fast          # unit + integration, asset-backed tests skipped
./tools/test.sh integration   # all non-E2E integration tests
./tools/test.sh assets        # fast asset/golden packages
./tools/test.sh slow          # worldgen/world-boot/server generation suites
./tools/test.sh e2e           # ignored loopback/auth/trace tests, serial
./tools/test.sh all           # full workspace gate
HYTALE_FUZZ_ITERATIONS=100000 ./tools/security.sh  # fuzz budget + dependency audit
tools/perf.sh                 # release perf probe + join/edit/save soak
tools/java-baseline.sh        # Java CoreServer boot/validation comparison
tools/release.sh              # reproducible release archive + checksum
```

Extra arguments are forwarded to cargo:

```sh
./tools/test.sh unit -- --nocapture
./tools/test.sh e2e -- --nocapture
```

`tools/security.sh` is the T62 abuse gate: it runs the protocol and asset fuzz
targets at `HYTALE_FUZZ_ITERATIONS` (default 100,000), verifies `Cargo.lock`,
prints duplicate dependencies and runs `cargo audit`/`cargo deny` when
installed. The fuzz targets also run as ordinary tests in the `fast`/`assets`
tiers with a 10,000-iteration budget.

`tools/perf.sh` is the T63 performance gate. It runs the release probe
(`hytale-server --example perf`) and the release soak
(`HYTALE_SOAK_CYCLES`, default 100), writing metrics and environment metadata
under `target/perf/`. The soak grows resident memory by no more than
`HYTALE_SOAK_RSS_LIMIT_MIB` (default 64 MiB).

`tools/java-baseline.sh` expects a shared-source Java checkout and a built
`HytaleServer.jar`. `HYTALE_JAVA_SOURCE` selects the checkout (default: archived
`.hytale-source/hytale-shared-source`, build 258; for build 299 use
`~/Projects/hytale-shared-source`). It records Java asset validation and
offline boot timings/peak RSS under `target/perf/`.

`tools/release.sh` builds the release binaries, stages the docs/deployment unit
and writes a deterministic `dist/hytale-server-<version>-<target>.tar.gz` plus a
SHA-256 checksum. Running it twice on the same checkout must produce the same
archive hash; CI enforces that.

## What each tier means

| Tier | Contents | Assets / network |
|---|---|---|
| `unit` | `#[cfg(test)]` modules in every crate (`cargo test --workspace --lib`) | No real asset pack |
| `fast` | unit tests plus non-E2E integration tests, with asset-backed tests skipped | No |
| `integration` | every non-`#[ignore]` integration test | Yes, when available |
| `assets` | fast asset/golden packages: `hytale-assets`, `hytale-entities`, `hytale-interactions`, `hytale-npc`, `hytale-world` | Yes |
| `slow` | worldgen generation and world-boot suites: `worldgen-hytale`, `worldgen-cli`, `worldgen-server`, `hytale-server` | Yes |
| `e2e` | the `#[ignore]`d QUIC loopback, auth join, bot and trace-replay tests, one test thread | Yes + loopback UDP |
| `all` | the current release gate (`cargo test --workspace`) | Yes |

`integration` is the combined non-E2E gate (roughly `assets + slow`); use the
split tiers when you only need one side. `HYTALE_TEST_ASSETS=0` makes
asset-backed tests return early instead of loading the pack. `fast` forces
that; the other tiers default it to `1`, but keep an explicit value if you set
one:

```sh
HYTALE_TEST_ASSETS=0 ./tools/test.sh integration
```

Tests that need an unavailable asset pack also skip (the existing
`assets_available()` convention), so CI without the pack remains green. These
skips are early returns, so libtest still counts them as passed; run with
`-- --nocapture` to see the skip messages.

### Shared asset context

The default `Assets/` pack is the build-299 pack installed in T80 (the old
build-258 pack is archived under `target/assets-archive-build258/`, with
provenance in `target/assets-build299/provenance.json`).
`tools/build-asset-pack.py` reproduces new packs deterministically; see
`JAVA_VERSION_DIFF.md` and `GOLDEN_DATA.md`. T82 migrated the worldgen
fixtures and dumpers to build 299:

- The build-299 Java dumpers (`Phase2Dumper`, `LoaderDumper`, `ChunkDumper`)
  live in `tools/java-dumper/src/build299/java/` alongside T84/T85's
  `StorageDumper`/`ChunkPacketDumper`; `tools/java-dumper/check.sh` passes and
  regenerates `testdata/golden/{zoom,climate,loader,chunks}.json` from the
  build-299 asset graph. `chunks-pkts/` is the build-299 T85 fixture.
- New golden gates: `crates/worldgen-hytale/tests/golden.rs` (build-299
  zoom/climate/registries), `chunks_golden.rs` (9 build-299 chunks / 9,216
  columns), `loader_golden_build299.rs` (graph + per-seed samples),
  `world_gen_runtime.rs` (synthetic/zip/Default/Flat/Void runtime builds,
  staged reload/rollback) and `crates/worldgen-cli/tests/render_golden.rs`
  (build-299 Default render PNGs).
- The archived folder fixture moved to `testdata/legacy/build258/Default` and
  its old Java goldens to `testdata/legacy/build258/golden/`; the explicit
  legacy folder-loader tests read those versioned files (including the
  build-258 registries dump where their pinned ids require it). The small
  build-299 fixture lives at `testdata/WorldGen/` (Default closure + worlds +
  MaskImages; prefabs come from `Assets/extracted`).
- `--world <folder>` / `--legacy-fixture` remains the explicit archived folder
  mode; the default CLI/server path uses the selected build-299 provider
  (`HytaleAssets`/`Hytale`/`Flat`/`Void`/`Dummy`/`CubicTest`).

The build-299 `Server/WorldGen` stores can be validated without a legacy world
folder:

```sh
cargo run -p worldgen-cli --bin worldgen-cli -- validate \
    --provider hytale-assets --assets-pack Assets/extracted
# 6207 assets loaded; world 'Default' resolves 28 zones, 270 biomes, 290 layers ...
```

Generation works through the same provider selection:

```sh
cargo run -p worldgen-cli --bin worldgen-cli -- generate \
    --seed 0 --chunk 0,0 --out /tmp/worldgen.json
cargo run -p worldgen-cli --bin worldgen-cli -- generate \
    --provider flat --seed 0 --chunk 0,0 --out /tmp/flat.json
# the small fixture is accepted when prefabs come from the extracted pack:
cargo run -p worldgen-cli --bin worldgen-cli -- generate \
    --assets-pack testdata/WorldGen --assets-root Assets/extracted \
    --seed 0 --chunk 0,0 --out /tmp/fixture.json
```

`--world-gen '{"Type":"HytaleAssets","Config":"Default"}'` selects any provider
config; `--provider hytale` maps `Name -> Config`; `--provider flat|void|dummy|cubic-test`
selects the synthetic providers. `--world <folder>` / `--legacy-fixture` is the
explicit archived `testdata/legacy/build258/Default` folder mode.

`tools/test.sh` sets `HYTALE_SHARED_ASSETS=1`. The first `WorldGenerator` in a
test process decodes the phase-2 registry, interaction catalog and config
burst once; later worlds in the same test binary reuse them. This is the
largest win for suites that boot several `WorldThread`s.

```sh
HYTALE_SHARED_ASSETS=0 cargo test -p hytale-server --test world_thread  # per-world path
HYTALE_SHARED_ASSETS=1 cargo test -p hytale-server --test world_thread  # shared path
```

Measured locally: `cargo test -p hytale-server` dropped from ~457 s to ~349 s
with sharing enabled. The setting is opt-in for normal runs, so production
behavior is unchanged.

## Measured baseline (local, debug profile)

These are whole-package runs from this workspace, not a full `cargo test
--workspace` sample:

| Command | Wall time |
|---|---|
| `./tools/test.sh unit` | ~1 s |
| `./tools/test.sh fast` (plain cargo) | ~16–21 s |
| `./tools/test.sh fast` (nextest) | ~8 s test time |
| `cargo test -p client-bot` (E2E ignored) | ~3 s |
| `cargo test -p hytale-assets` | ~97 s |
| `cargo test -p hytale-world` | ~78 s |
| `cargo test -p worldgen-cli` | ~106 s |
| `cargo test -p worldgen-hytale` | ~275 s |
| `cargo test -p hytale-server` | ~457 s |
| `HYTALE_SHARED_ASSETS=1 cargo test -p hytale-server` | ~349 s |
| `./tools/test.sh assets` (nextest, fast asset/golden) | ~4.5 min |
| `./tools/test.sh slow` (nextest, worldgen/world-boot) | ~12 min |

The full `cargo test --workspace` is the sum of the remaining asset-backed
suites plus build time, which is why it is unsuitable as an inner loop. The
asset-backed side is now split: `assets` is the quick packet/golden validation
(~4.5 min), and `slow` is the worldgen generation/world-boot gate (~12 min).
The latter still contains genuinely expensive generation tests; it is a
pre-merge/release check, not the daily edit/build loop.

The dominant costs are repeated full asset-registry loads/repeated
`WorldThread`/world-generator boots, and the genuinely expensive worldgen
generation tests. `fast` avoids the former and skips the latter.

## E2E tests

E2E tests are already `#[ignore]`d. They remain compiled by `cargo test`, but
only run with `--ignored`:

```sh
./tools/test.sh e2e
# equivalent to:
cargo test --workspace -- --ignored --test-threads=1
```

The serial thread count is intentional: the loopback tests bind UDP ports and
several boot full worlds.

## cargo-nextest (optional, auto-detected)

`cargo-nextest` runs test *binaries* in parallel (plain `cargo test` runs them
sequentially) and can enforce per-test timeouts. `tools/test.sh` auto-detects
it; plain cargo is the fallback.

```sh
cargo install cargo-nextest --locked
./tools/test.sh fast          # uses nextest automatically
HYTALE_TEST_RUNNER=cargo ./tools/test.sh fast   # force plain cargo
```

The `unit`, `fast`, `integration`, `assets` and `e2e` tiers map to the profiles
in [`.config/nextest.toml`](.config/nextest.toml). `all` deliberately stays on
`cargo test` because nextest does not run doc tests.

## CI

CI runs the quick tier (`./tools/test.sh fast`). Without the asset pack most
asset-backed tests would skip anyway; `fast` makes that explicit and keeps the
job fast even if a runner ever has the pack. A future split can add:

1. asset/golden job on a runner with the pack (`./tools/test.sh assets`);
2. serial E2E job for trusted branches/nightly (`./tools/test.sh e2e`).
