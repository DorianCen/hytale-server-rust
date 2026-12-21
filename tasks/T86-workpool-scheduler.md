# T86 — WorkPool, SchedulerConfig and TaskRegistry runtime

**Status:** proposed (filed session 110)
**Package:** `hytale-core`, `hytale-server`, docs/metrics/commands
**Depends on:** none (integration hooks with T87)
**Agent fit:** medium

## Goal

Port the new heavy-work scheduling and owned task scheduling architecture:
WorkPool buckets/bands/shares/weights/scopes, `PlayerProximity` priorities,
`WorkPoolConfig`/`SchedulerConfig`, `TaskRegistry` ownership and the new
`TickingThread` stop/shutdown semantics.

## Current gaps

- Rust `hytale-core/src/tasks.rs` is a Tokio `TaskScheduler` (JoinSet + shutdown
  token) with no scheduled/delayed/periodic owner registry, executor handoff or
  virtual-thread-equivalent timer pool.
- No `WorkPool`: Java defaults include Default weight 1 / Chunks weight 2,
  bands `URGENT/HIGH/NORMAL/LOW`, band shares (dedicated 1/0.8/0.8/0.8; singleplayer
  LOW 0.25; Apple singleplayer NORMAL 0.6), worker count clamps, 50 ms priority
  refresh, 5 s low-wait promotion, serial keys, `runParts`, cancel/drop/close/
  closeNow scopes, weighted round-robin/service accounting, idle worker timeout.
- Rust `hytale-core/src/config.rs` lacks new `WorkPool`/`Scheduler` server config
  sections; world thread demand queue is synchronous/fixed-per-tick; server
  threads lack `stopAsync`/shutdown-hook-once/abandon-timeout behavior.
- No `PlayerProximity` priority/band mapping (forced/out-of-view/no-player/
  squared block distance thresholds).

## Deliverables

- Implement WorkPool semantics in Rust with equivalent observable ordering,
  weights/shares/bands, priority refresh/cancel/serial-key exclusion, scopes and
  metrics; `PlayerProximity` priority and band mapping constants.
- Model `WorkPoolConfig` (`MaxThreads`, `BandShares`, `BucketWeights`, clamp/
  profiles/apply/reset) and `SchedulerConfig` (`MaxThreads` default 256) in the
  Rust config layer (document mapping to Java Server/config.json or typed
  equivalent), CLI/server flags where appropriate, optional `/workpool` command
  support if commands owner agrees.
- Implement owned task scheduler/registry equivalent: once/fixed-rate/fixed-delay,
  executor handoff without overlap, cancel semantics, rejection when owner
  closed, pruning, shutdown cancel/await; adapt `TickingThread` equivalent
  stop/stopAsync/abandon semantics for server/world threads and shutdown ordering.
- Provide hooks for generation requests/chunk scopes (T87 integrates them):
  priority refresh from nearest players, still-needed cancellation, close scope
  on world stop; keep existing Tokio scheduler API/tests compatible.
- Unit tests for weights/bands/round-robin/serial keys/cancel/close/low-wait/
  worker clamps/config profiles, task timer/handoff/rejection/cancel/shutdown.

## Read first

- Java: `HytaleServer/CoreServer/src/main/java/com/hypixel/hytale/server/core/work/{WorkPool,WorkQueue,WorkBucket,WorkBand,WorkItem,WorkScope,PlayerProximity,PartGroup}.java`,
  `.../config/{WorkPoolConfig,SchedulerConfig}.java`,
  `.../task/TaskRegistry.java`, `.../util/thread/TickingThread.java`,
  `.../HytaleServer.java`, `.../plugin/{PluginBase,PluginWorkScope}.java`,
  `.../command/commands/server/WorkPoolCommand.java`
- Rust: `crates/hytale-core/src/{tasks.rs,config.rs,modules.rs}`,
  `crates/hytale-server/src/{serve.rs,world_thread.rs,universe_runtime.rs,generation.rs}`

## Acceptance

```sh
cargo test -p hytale-core
cargo test -p hytale-server --lib
./tools/test.sh fast
cargo clippy -p hytale-core -p hytale-server --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Scheduler/WorkPool unit tests cover every algorithm invariant above; config
  defaults/clamps/round-trip match Java; no regressions in existing scheduler
  tests.
- World/server stop paths honor cancellation/timeout hooks without double
  shutdown; documentation records any Tokio-vs-virtual-thread deviation.

## Notes

- Chunk-grid generation lifecycle integration is T87.
- Updater tasks/monitoring using TaskRegistry are T106 if implemented.