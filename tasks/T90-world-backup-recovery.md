# T90 — Backups, world verification/recovery and failure lifecycle

**Status:** proposed (filed session 110)
**Package:** `hytale-world`, `hytale-server`, CLI, tests/docs
**Depends on:** T84, T87
**Agent fit:** medium

## Goal

Port build-299 backup/verification/recovery and world failure/shutdown behavior:
migration backups, verify-worlds cubic coverage, recovery/fallback loaders, world
failure propagation and safe async stop/removal semantics.

## Current gaps

- Rust has no `WorldBackup.createStorageMigrationBackup`/`BackupUtil` zip with
  config replacement/comment/prefix, no zip `BackupChunkLoader` supporting
  `chunks/*`/`db/*` and legacy backslash extraction, no verify-worlds section
  coverage/recovery/regeneration flow, and no per-world `WorldFailureException`/
  storage-full/corrupt failure messaging.
- New shutdown reason `STORAGE_MIGRATION_ERROR=12`, async `stopIndividualWorldAsync`/
  `stopForShutdown`/`whenStopped`, config save 10 s timeout/save chain, world
  remove wait up to 90 s with deletion retry on next boot, and `TickingThread`
  stop/shutdown-hook-once semantics are not mirrored.
- No `--verify-worlds` CLI/section progress/messages.

## Deliverables

- Implement backup utilities and storage-migration backup zip (timestamped
  `migration/<timestamp>_<world>.zip`, entries relative to universe/world,
  config.json replaced with previous `ChunkStorage`, zip comment, skip `LOCK`),
  wire backup before storage migration/provider changes.
- Port `BackupChunkLoader` behavior (`worlds/<rel>/chunks/*` + `db/*`, legacy
  backslash zip temp extraction, cubic section iteration, newest-first loader
  selection) and `Universe.verifyWorld`/recovery: column+section verification,
  recovery modes (regenerate/backup/delete/ignore as Java), flush/cleanup even
  on failures, progress messaging, `--verify-worlds` CLI.
- Add `WorldFailureException` handling (storage full/corrupt keys/messages),
  propagate to universe/config, shutdown reason/exit code 12, world tick failure,
  async stop/wait for players/worlds with timeout semantics, dedup world removal
  and deletion retry next boot; coordinate save-chain/config timeout with T86.
- Tests: backup zip structure/content/config replacement; backup loader round-trip;
  verify-worlds columns+sections + recovery modes + progress; failure wrap/exit
  codes; remove/delete retry; existing persistence/restart tests green.

## Read first

- Java: `.../util/backup/{WorldBackup,BackupUtil}.java`,
  `.../storage/provider/{BackupChunkLoader,ChunkStorageMigration,RocksDbRecoveryLoader}.java`,
  `.../universe/{Universe,world/World,world/WorldFailureException}.java`,
  `.../ShutdownReason.java`, `.../config/HytaleServerConfig.java` (save chain),
  `.../world/system/WorldCrashRecoveryHandler.java`,
  `.../util/thread/TickingThread.java`
- Rust: `crates/hytale-world/src/{world.rs,world_config.rs}`,
  `crates/hytale-server/src/{universe_runtime.rs,world_thread.rs,main.rs}`,
  `crates/hytale-world/src/chunk/storage.rs`

## Acceptance

```sh
cargo test -p hytale-world -p hytale-server
./tools/test.sh fast
cargo clippy -p hytale-world -p hytale-server --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Backup/restore/verify/recovery tests cover zip layout, cubic sections,
  failure cleanup, CLI verify-worlds behavior and failure exit codes.
- If a RocksDB-specific recovery path needs T105, keep explicit refusal/error
  behavior until that lands and document the handoff.

## Notes

- Updater pre-update backup flow is T106; RocksDB provider schema is T105.