# Server golden fixtures

Fixtures produced by the Java oracle tools for the CoreServer rewrite. They are
read-only inputs to Rust tests; regenerate with the tool named in each
subdirectory, never by hand. Protocol (T79) and non-worldgen asset/gameplay
fixtures (T80) are build 299 (`57ef9e20b`, CRC `2063586476`) against the
installed `Assets/` build-299 pack. The build-299 packet fixture (`chunks-pkts/`)
was regenerated in T85, and T82 regenerated the top-level worldgen goldens
from the build-299 `Server/WorldGen` asset graph; the archived folder fixture
and its old goldens are explicitly versioned under `testdata/legacy/build258/`
for the legacy tests. `world-config/` has the T83 build-299 v5 fixture plus
the archived v4 migration fixture; `storage/` has the T84 build-299
component/migration fixture.

| Directory | Producer | Status |
|---|---|---|
| `protocol/` | `tools/protocol-dumper` + `tools/protocol-gen` | build 299 regenerated (T79/session 110): inventory, connection IR, full `protocol.json` + generated Rust |
| `assets/` | `tools/java-dumper/run-assets.sh` | session 2; build 299 re-baseline in T80: phase-2 store init packets + 55-store and packet index |
| `chunks-pkts/` | `tools/java-dumper/run-chunks.sh` | T85 build-299 regeneration: synthetic legacy `0..9` + cubic `-2/12` sections, 38 `SetColumn`/`SetChunkTintmap`/`SetChunkHeightmap`/`SetChunk`/`SetChunkEnvironments`/`SetFluids` payloads with main grid id `0`; manifest carries the exact state for the Rust gate |
| `storage/` | `tools/java-dumper/run-storage.sh` | session 6: archived `java-world` region/BSON fixture; T84 build-299 `java-world-299` adds section Entity/BlockComponent/PendingSpawn, Tree heightmap and Java splitter migration output; `run-save-check.sh` reverse fixture gate; block-health section re-baselined in T80 (byte-identical) |
| `world-config/` | `tools/java-dumper/run-world-config.sh` | session 9; T83 build-299 v5 document (3D boxes, seasonal flag) plus archived v4 migration fixture |
| `player-data/` | `tools/java-dumper/run-player-data.sh` | session 10: real Java `EntityStore` player holder; T80 `--check` byte-identical |
| `fluid/` | `tools/java-dumper/run-fluid.sh` | session 41; build 299 refreshed in T80 (21 fluids, deterministic probes) |
| `entity/` | `tools/java-dumper/run-entity-gameplay.sh` | session 44/45; build 299 refreshed in T80: real Java `EntityStatType` (13)/`EntityEffect` (262)/`DamageCause` (20) ids/fields plus legacy `Projectile` (87) and `ProjectileConfig` (190) maps |
| `npc/` | `tools/java-dumper/run-npc.sh` | session 50: Java `SearchDirections`, steering-force outputs and view-cone results; T80 `--check` byte-identical |
| `trace/` | `hytale-server serve --trace` (`hytale-net::trace`) | session 36: normalized v1 lifecycle packet ids/channels/order/hashes + real-client capture runbook; refreshed in T79/T80 (270 records, 49-packet config burst) |

Keep fast fixtures committed. Full-pack runs belong behind an environment
variable or a separate script, never in the default `cargo test` path.
