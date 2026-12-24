# Tasks — CoreServer rewrite, phase 2

Each file is a self-contained work packet for one branch/worktree. Tasks are
sized so a fast subagent can finish them without loading the whole codebase into
context. The main agent owns sequencing and shared-file edits.

## Status board

| Task | Title | Depends on | Agent fit | Status |
|---|---|---|---|---|
| [T34](T34-archive-rebaseline.md) | Archive vertical slice and re-baseline docs | T33 | high | done (session 24) |
| [T35](T35-child-store-goldens.md) | Child-store golden dumper extension | T34 | medium | done (session 25) |
| [T36](T36-block-fluid-child-stores.md) | Block/fluid child stores + packets | T35 | medium | done (session 26) |
| [T37](T37-item-child-stores.md) | Item child stores + packets | T35 | medium | done (session 26) |
| [T38](T38-tag-patterns.md) | TagPattern + `UpdateTagPatterns` | T35 | medium | done (session 26) |
| [T39](T39-asset-wiring-validation.md) | Asset wiring, config cache, `--validate-assets` | T36, T37, T38 | medium | done (session 27) |
| [T40](T40-hytale-core-runtime.md) | `hytale-core` runtime | T34 | medium | done (session 28) |
| [T41](T41-universe-world-lifecycle.md) | Universe and world lifecycle | T40 | low/medium | done (session 29) |
| [T42](T42-persistent-listener.md) | Persistent listener and multi-session runtime | T39, T41 | low/medium | done (session 30) |
| [T43](T43-world-clock-gameplay-config.md) | World clock and `GameplayConfig` | T42 | medium | done (session 31) |
| [T44](T44-self-spawn-appearance.md) | Self-spawn equipment and cosmetics | T42 | medium | done (session 32) |
| [T45](T45-other-player-tracking.md) | Other-player entity tracking and broadcast | T42, T44 | low/medium | done (session 33) |
| [T46](T46-block-place-break.md) | Block place/break | T42 | medium | done (session 34) |
| [T47](T47-disconnect-reconnect.md) | Disconnect, reconnect and session teardown | T43–T46 | medium | done (session 35) |
| [T48](T48-real-client-trace.md) | Real-client trace and v1 gate | T47 | low/medium | done (session 36) |
| [T49](T49-inventory-containers.md) | Inventory, containers and transactions | T48 | low/medium | done (session 37) |
| [T50](T50-interaction-graph.md) | Interaction graph and block interactions | T49 | low/medium | done (session 38) |
| [T51](T51-movement-physics.md) | Player movement physics and collision | T48 | low/medium | done (session 39) |
| [T52](T52-block-simulation.md) | Block simulation: ticks, fluids, support | T49, T51 | low/medium | done (session 40) |
| [T52b](T52b-fluid-ticker-parity.md) | Fluid ticker parity follow-up | T52 | medium | done (session 41) |
| [T52c](T52c-support-random-tick-parity.md) | Support/random-tick parity follow-up | T52 | medium | done (session 41) |
| [T52d](T52d-block-health-storage.md) | Block health storage and fragility | T52 | medium | done (session 41) |
| [T53](T53-entity-stats-effects-combat.md) | Entity stats, effects and combat basics | T48 | low/medium | done (session 44) |
| [T54](T54-time-weather.md) | Time and weather | T43, T48 | medium | done (session 43) |
| [T55](T55-projectiles-traversal.md) | Projectiles and traversal | T51, T53 | low/medium | done (session 45) |
| [T56](T56-prefab-runtime-entities.md) | Prefab spawner and runtime entities | T45, T50 | low/medium | done (session 46) |
| [T57](T57-ui-block-health-presentation.md) | UI basics and block-health presentation | T46, T53 | low/medium | done (session 47) |
| [T57b](T57b-presentation-followups.md) | Presentation follow-ups | T57 | low/medium | done (session 49; residual presentation gaps deferred) |
| [T58](T58-npc-core.md) | NPC core: AI, pathfinding, flocking | T48, T57b | low/medium | done (session 50) |
| [T58b](T58b-npc-builder-expressions.md) | NPC builder expressions and resolved archetypes | T58 | medium | done (session 50) |
| [T58c](T58c-npc-world-grid-group.md) | NPC world grid and group steering | T58, T58b | medium | done (session 50) |
| [T59](T59-npc-spawning-combat.md) | NPC spawning, combat and encounters | T58 | low/medium | done (sessions 51–61; T59b runtime follow-ups) |
| [T59b](T59b-npc-runtime-spawning.md) | NPC runtime, spawn positions and beacons | T59 | low/medium | done (sessions 52–62) |
| [T59c](T59c-npc-combat-encounters.md) | Combat action graph and encounters | T59, T59b | low/medium | done (session 61) |
| [T60](T60-builtin-module-runtime.md) | Builtin module runtime and selected modules | T58, T59 | low/medium | done (session 63) |
| [T60b](T60b-followup-gameplay.md) | Player combat/stats, containers, crafting, encounters, portal/ECS | T60 | low | done (session 64) |
| [T65](T65-live-auth.md) | Live OAuth/session-service authentication for release clients | T48, T42 | medium | done (session 65; asset follow-up T66) |
| [T66](T66-live-client-assets.md) | Live-client config-asset completeness | T35, T39, T60b, T65 | medium | done (session 93; release-client break/drop/pickup/place verified) |
| [T67](T67-commands.md) | Command framework and in-game commands | T42, T48 | medium | done (session 94; console, permissions, chat and targets) |
| [T67b](T67b-command-long-tail.md) | Command long tail: suggestions, runtime limits, rich chat | T67 | medium | done (session 99; arg values, runtime limits, formatted chat) |
| [T69](T69-block-placement-fidelity.md) | Block placement fidelity | T46, T50, T52, T56, T66 | low/medium | done (session 96; rotation, setblock, neighbour simulation, persistence) |
| [T69b](T69b-block-placement-followups.md) | Block placement follow-ups: connected variants, flags, block entities | T50, T66, T69 | medium/high | done (session 98; patterned/custom/stair/roof incl. valley/topper/wide, quick flags, BlockHolder components) |
| [T70](T70-multiplayer-persistence-smoke.md) | Multi-player and persistence smoke | T45, T47, T49, T56, T59b, T69 | low/medium | done (session 97; two clients, held items/NPC, reconnect and world restart) |
| [T68](T68-upstream-transport-auth-hardening.md) | Upstream transport/auth hardening | T62, T65, T66 | medium | done (session 95; TLS deny-list, channel validation, QUIC ceiling) |
| [T71](T71-interaction-long-tail.md) | Interaction long tail: next maps, place mode, sentinels | T50, T60b, T66 | medium | done (session 100; branch maps, place mode, active slot, sentinels) |
| [T72](T72-concurrent-load-generator.md) | Concurrent 10/50/100-player load generator | T63, T70 | medium | done (session 101; 10/50/100 baseline, ignored load gate) |
| [T73](T73-universe-restart-handoff.md) | Universe restart and multi-world handoff smoke | T41, T60b, T70 | low/medium | done (session 102; restart, two live worlds, portal, rejoin) |
| [T74](T74-presentation-gaps.md) | Presentation gaps: map parity, windows, particles/audio/weather | T57b, T60b, T66 | low/medium | done (session 103; map refresh, window distance, weather fields) |
| [T75](T75-player-identity-spawn-providers.md) | Per-join identity and Java spawn providers | T44, T65, T66 | medium | done (session 104; no synthetic boot player, provider spawns, per-UUID docs) |
| [T76](T76-placement-followups.md) | Placement follow-ups: mirrors, rotation RNG, component goldens | T69b, T66 | medium | blocked (session 107; mirrors/filler/yaw offset/wall regression and Java component-holder golden done; only release-client RandomRotation trace open) |
| [T77](T77-command-completion-polish.md) | Command completion polish: fuzzy ranking, history, tab completion | T67b | medium | proposed |
| [T78](T78-build299-baseline-tooling.md) | Build-299 shared-source baseline, oracle tooling and pack refresh kit | — | medium | done (session 110; oracle built, 55-store inventory, staged deterministic pack) |
| [T79](T79-protocol-build299.md) | Protocol build 299 regeneration and consumer adaptation | T78 | medium | done (session 110; build 299 IR/codecs, tests, trace fixture, mechanical consumers) |
| [T80](T80-asset-pack-refresh.md) | Asset pack refresh, build-299 schema/parser update and non-worldgen goldens | T78, T79 | low/medium | done (session 110; build-299 pack installed, 22 golden payloads + 49-packet/52-store validation, non-worldgen fixtures refreshed) |
| [T81](T81-worldgen-asset-stores.md) | WorldGen asset-backed stores and provider loader | T80 | low/medium | done (session 110; 12 Server/WorldGen store loader/validator, provider selection, explicit legacy fixture; T82 runtime/goldens) |
| [T82](T82-worldgen-runtime-fixtures.md) | WorldGenerator runtime delta and worldgen golden migration | T81, T85 | low/medium | done (session 110; cave surface tracker, work binding/prefab/reload deltas, cubic providers, asset-graph runtime, build-299 dumpers/fixtures/goldens) |
| [T83](T83-world-config-v5.md) | WorldConfig v5, 3D regions and seasonal flag | T78 | medium | done (session 113; v5 fixture + v4 migration, 3D Box regions, seasonal flag, provider/storage helpers) |
| [T84](T84-indexed-storage-299.md) | IndexedStorage build-299 compatibility and legacy component migration | T78 | medium | done (session 111; opaque section components, Tree heightmap, legacy splitter migration, build-299 fixture + reverse Java probe) |
| [T85](T85-cubic-sections-chunk-grid-wire.md) | Cubic section model, Tree heightmap and chunk-grid wire IDs | T79, T84 | low/medium | done (session 112; arbitrary-Y dynamic sections, Tree runtime, generation boundary, main-grid packet fields, build-299 chunks-pkts golden) |
| [T86](T86-workpool-scheduler.md) | WorkPool, SchedulerConfig and TaskRegistry runtime | — | medium | proposed |
| [T87](T87-chunk-grid-lifecycle.md) | Chunk-grid lifecycle, section save/unload/ticking and generation work | T85, T86 | low/medium | proposed |
| [T88](T88-bounded-chunk-grids.md) | Bounded chunk grids, attachment and client grid tracking | T79, T87 | medium | proposed |
| [T89](T89-world-map-cubic.md) | World map cubic rendering, neighbor refresh and cache/retry | T85 | medium | proposed |
| [T90](T90-world-backup-recovery.md) | Backups, world verification/recovery and failure lifecycle | T84, T87 | medium | proposed |
| [T91](T91-input-actions.md) | Server input actions end-to-end | T79, T80 | medium | proposed |
| [T92](T92-entity-stats-v2.md) | Entity stats replication v2 | T79, T80 | medium | proposed |
| [T93](T93-item-ability-tooltips.md) | Item/ability tooltips, description metadata and ability deltas | T79, T80 | medium | proposed |
| [T94](T94-inventory-hardening.md) | Inventory/item hardening: metadata, invariants, auto-refill, transactions | T79, T80 | medium | proposed |
| [T95](T95-combat-geometry.md) | Combat geometry: swept-sphere collision, projectile hit sphere, knockback | T79, T80, T92 | medium | proposed |
| [T96](T96-entity-visibility-nameplate.md) | Entity visibility filters, Targetable targeting and nameplate/name color | T79, T80 | medium | proposed |
| [T97](T97-block-fluid-delta.md) | Block simulation and fluid source-delta parity | T80, T85 | medium | proposed |
| [T98](T98-npc-spawn-delta.md) | NPC and spawn source-delta parity | T80, T85 | low/medium | proposed |
| [T99](T99-model-effect-assets.md) | Model/entity-effect/emote/particle features and Ogg validation | T79, T80, T83 | medium | proposed |
| [T100](T100-crafting-batch.md) | Crafting batch craft-all, backpack notices and bench feedback | T79, T80 | medium | proposed |
| [T101](T101-instances-portals-teleporter.md) | Instances, portals and teleporter landed-seam deltas | T79, T80, T83 | medium | proposed |
| [T102](T102-mounts-boats-anchors.md) | Mounts, boats and seat anchor-node migration | T79, T80, T93 | medium | proposed (deferred scope) |
| [T103](T103-security-access-hardening.md) | Security/access hardening: whitelist migration, auth mismatch, handler allowlists, UI depth | T79 | medium | proposed |
| [T104](T104-serverside-ui-v2.md) | Serverside UI v2 and interface packet parity | T79, T103 | medium | proposed (deferred scope) |
| [T105](T105-rocksdb-provider.md) | RocksDB chunk storage provider and migration/import | T84, T85 | medium | proposed (deferred scope) |
| [T106](T106-updater-launcher.md) | Updater launcher scripts and pre-update backup flow | T86, T90 | medium | proposed (deferred scope) |
| [T107](T107-deferred-builtin-modules.md) | Deferred builtin/adventure module source-delta refresh | T79, T80 | medium | proposed (deferred scope) |
| T61 | [Editor/builder/machinima/voice/cosmetics scope](T61-editor-builder-scope.md) | T60 | low | done (session 66) |
| T62 | [Security, fuzzing and rate limits](T62-security-fuzzing-rate-limits.md) | T48 | medium | done (session 67) |
| [T63](T63-performance-memory-soak.md) | Performance, memory and soak | T48 | medium | done (session 68) |
| T64 | [Packaging, docs and plugin/mod API](T64-packaging-docs-plugin-api.md) | T60 | medium | done (session 69) |

Task files for T43–T107 are created when their milestone starts; the milestone
scope is in [`../plan.md`](../plan.md). T71–T75 (sessions 100–104) are done,
T76 (session 107) is partially landed and blocked only on a client
`RandomRotation` trace; the canonical Java component-holder golden now exists.
The `proposed` T77 packet is ready to start. T65 closed live authentication; T66
completed the real-client asset/interaction follow-up (session 93): the
unmodified release client joins, moves, breaks blocks, picks up drops and
places blocks. Sessions 70–93 landed the item/block encoders, the release-client
join fixes, the full interaction variant audit, item icons, drops/pickup, block
groups (`UpdateBlockGroups`) and placement-chain reconciliation. T61 records the
editor/builder/machinima/voice/cosmetics scope: only cosmetic appearance
passthrough is in scope, editor clients are refused in every auth mode, and
`builtin/HytaleGenerator` stays a separate engine project. T62 lands the
session abuse limits (payload/rate/view/queue ceilings), duplicate-identity
refusal, deterministic protocol/asset fuzz targets and the `tools/security.sh`
dependency/fuzz gate. T63 publishes the release performance/memory baseline
for boot, assets, config cache, tick, chunk stream and save, adds the
1,000-cycle join/edit/save soak with an RSS ceiling, and records Java
boot/validation comparisons via `tools/java-baseline.sh`. T64 lands the
reproducible release archive, systemd deployment docs, the compiled-in Rust
plugin API/migration guide and the asset-mod merge workflow; Java plugin jars
and dynamic/Rust plugin loading remain explicitly out of scope. T52b–T52d closed the parity gaps
recorded by T52 in session 41. T53's gameplay core, Java entity-gameplay
fixture and T54's time/weather core are landed; T55 adds the projectile core
and traversal seam; T56 lands prefab entities/block components and the
persisted runtime entity store; T57 lands block-health replication, runtime entity spawns and
world-map basics. T57b is the M5 presentation follow-up: partial-hit block
interaction, entity lifecycle/metadata, the stat/effect/projectile/weather
config packets, map images/discovery and the minimal HUD/window packets. Its
second slice lands chunk map images and container windows; T60b later closes
bench crafting windows and container transactions. T57b is done; residual
map-image refresh/byte-parity, window distance validation and particle/audio/
weather presentation gaps are deferred with the owning systems. T58
(NPC core) starts M6 after T57b; its first slice lands the role/flock catalogs,
Java direction tables, block-grid A*, path following, pursue/evade/rotate
steering and view-cone perception; T58b resolves the builder expression subset
and reference templates so all roles become usable archetypes; T58c adds
real-world walk/fly planning and group steering. T58 is done with the builder
graph and full motion-controller probes deferred to T59/T60. T59's first slice
lands the world spawn configuration/gates, weighted selection, role combat
profiles, damage ranges and a scripted NPC actor; the live runtime/spawn
position search are T59b; the encounter/action-graph layers are T59c (done). T59b's
first slice adds the live WorldThread NPC store, spawn/despawn/damage/tick
commands, persistence and session target publication; the second adds
movement-mode spawn-position search, environment/role selection and the
density/expected-count controller; the third adds automatic population ticks
through `set_npc_spawn_targets`/`tick_npc_spawns`; a fourth adds loaded-section
environment segment counting for population targets; a fifth resolves the real
`SpawnBlockSet` catalog to allowed floors; a sixth resolves `SpawnFluidTag`
through the fluid tag index, a seventh evaluates config `LightRanges` and an
eighth loads the beacon/spawn-marker catalogs with weighted selection and
ISO-8601 cooldowns; a ninth adds `--spawn-npc` to `world-boot`/`serve`; and
the final slice adds automatic environment enumeration, spawn suppression,
live marker/beacon controllers with persisted cooldowns, `--auto-population`
and the client-bot spawn/chase/despawn scenario. T60 lands the Rust-native
builtin module runtime (`hytale-builtin`) with the eight selected manifests,
feature-gated lifecycle ordering, runtime switches and the
`--module`/`--disable-module`/`--list-modules` CLI; disabled simulation, NPC,
encounter and weather modules do no world-thread work. T60b closes the first
gameplay follow-up slice: player health/stat replication, container
`MoveItemStack` transactions, bench windows and recipe delivery, encounter
spawn/particle/sound execution, portal/instance catalog plans and the NPC
builder/ECS storage seam. T67 (done, session 94) replaces the empty
`hytale-commands` stub with the tokenizer/registry/permission/dispatch
framework, inbound `ChatMessage` handling, `CommandTreeSync` and the core
built-ins (`help`, `tp`, `give`, `gamemode`, `save`, `stop`, `who`, `say`,
`kick`, `world`, ...). Session 94 adds the `hytale-core` permission registry
(`--op`/groups/wildcards), the stdin console, plain-chat broadcast,
cross-session player-name targets and live world switching. T67b (done, session
99) closes the command long tail: dynamic argument-value suggestions with
`argTypeId`/`ArgValuesRequest` responses and cache invalidation, runtime
`maxplayers`/`maxviewradius` changes, and formatted chat. The advanced Java
debug/editor/builder command set remains out of scope. T68 (done, session 95)
adds the Java-compatible outbound TLS SPKI deny-list (replacing `ureq` with a
small rustls client), packet channel validation on the default/chunk streams,
and the 1452-byte QUIC endpoint payload ceiling. T69 (done, session 96) preserves
the client block rotation through storage/broadcast/acks, adds the
`/setblock` admin path, and proves neighbour-driven falling/support plus
rotation persistence. T69b (done, session 98) adds server-side patterned, CustomTemplate fence/wall and Stair/Roof connected-block variants, the creative quick-retype/replace/no-physics flags and placement-created block-entity components. T70 (done, session 97) adds the two-client held-item/NPC visibility, save/reconnect and world-restart persistence smoke.

## Build-299 source upgrade (filed session 110)

The archived reference `.hytale-source/hytale-shared-source` (`387dc7e0a`,
2026-10-14, protocol build 258, CRC 3908406161) was compared with
`~/Projects/hytale-shared-source` release `57ef9e20b` (2026-12-14, protocol
build 299, CRC 2063586476). `origin/pre-release` (`fd0627922`, build 321) is
newer and explicitly out of scope for this baseline. The delta is not
content-only: the wire protocol is incompatible (389 -> 395 packets,
`EntityStatUpdate` becomes a 10-subtype union, chunk-grid network IDs on 20
chunk/block packets, `MovementStates` 4 -> 5 bytes, 31 asset `Update*` packets
lose `MaxId`, +7 added, -1 removed and 3 renamed/repurposed packets), assets grow to 131 JSON schemas /
55 stores with `Server/World` replaced by `Server/WorldGen` (6,212 files),
`WorldConfig` is v5, and CoreServer adds input actions, WorkPool/scheduler,
chunk-grid lifecycle + bounded grids, cubic sections/storage migrations,
entity stats/visibility/combat/fluid changes, and a rewritten
`builtin/WorldGenerator`. T78–T107 above capture the upgrade. T78 is done
(session 110: oracle/tooling/55-store inventory + staged deterministic pack)
and T79 is done (session 110: build-299 protocol IR/codecs, tests, trace fixture
and mechanical consumers), T80 is done (build-299 pack/non-worldgen goldens),
T81 is done (12-store `Server/WorldGen` loader/validator, provider
selection and explicit legacy fixture mode), T82 is done (asset-backed runtime,
runtime deltas, cubic providers and build-299 worldgen dumpers/fixtures/goldens),
T83 is done (WorldConfig v5, 3D Box regions, seasonal flag, v4 migration and
provider/storage identity helpers), T84 is done (opaque section
components, Tree heightmap, legacy column migration and build-299
IndexedStorage fixture/reverse Java probe), and T85 is done (arbitrary-Y
dynamic section model, Tree heightmap runtime, generation boundary types,
main-grid wire fields and regenerated build-299 chunk-packet golden) before the
remaining feature tasks;
T102/T104–T107 are optional or deferred scope and remain clearly marked. T76
and T77 stay independent.

## Rules

1. **One task per branch/worktree.** Never edit files owned by another task.
2. **Shared files are coordinated.** `Cargo.toml`, `Cargo.lock`, `plan.md`,
   `NEXT_STEPS.md`, `ARCHITECTURE.md` and this board are main-agent-owned unless
   the task explicitly lists them.
3. **Read only what the task lists.** Use `rg`/`find` for discovery, then read
   the matches. Do not open thousands of generated Java files.
4. **Golden-first.** If the task needs expected bytes and no fixture exists, stop
   and extend the Java dumper instead of inventing values.
5. **Generated code is write-only.** Edit the IR/generator, rerun, commit both.
6. **No broad refactors.** Finish the acceptance section; report follow-ups.
7. **Gate before handoff:**

   ```sh
   ./tools/test.sh fast
   cargo test -p <crate>
   cargo clippy -p <crate> --all-targets -- -D warnings
   cargo fmt -p <crate> -- --check
   ```

   For workspace-level tasks use `./tools/test.sh all` (the full asset-backed
   workspace gate) instead of `cargo test --workspace`. See
   [`../TESTING.md`](../TESTING.md) for the fast `assets`, slow `slow` and
   serial E2E tiers.
8. **Report:** files changed, commands run, results, deviations, follow-ups.
9. **Do not touch `done/`** except broken-link fixes; it is the archive.

## Subagent sizing guide

- **high**: isolated files, no Java reading beyond one small class, no network.
- **medium**: one Java class/generator or a bounded format port.
- **low**: multi-crate integration, TLS/QUIC behaviour, or debugging against a
  real client. Use the main agent or a stronger model.

If a task exceeds ~200k tokens of reading, split it. The task must name the
exact files so the subagent never has to guess.
