# T106 — Updater launcher scripts and pre-update backup flow

**Status:** proposed (optional/deferred scope; `REMAINING.md` defers update checks)
**Package:** `hytale-core`, `hytale-server`, `build/`, docs
**Depends on:** T86, T90
**Agent fit:** medium

## Goal

Port the new launcher/updater integration if update parity is desired: embedded
start scripts detection/install, atomic staging/update apply, pre-update backup
and update commands/config.

## Current gaps

- New `core/update/LauncherScript` embeds `build/start.sh`/`start.bat`
  (`hytale-launcher-version: 1`, legacy hashes), detects
  `MISSING/LAUNCHER/OTHER`, installs atomically preserving perms/executable,
  detects running server via parent process/env.
- `UpdateService` downloads/extracts to `staging.partial`, atomically renames to
  `staging`, `backupBeforeApply` copies jar/aot/Assets.zip/Licenses/optional
  universe backup/config (`config.json`, `permissions.json`, `bans.json`,
  `whitelist.json`).
- `UpdateModule` uses `TaskRegistry`, auto-applies only when launched by script,
  pre-update backup/recheck; `UpdateSetupCommand` mode arg/install scripts/force;
  `UpdateApplyCommand`; `UpdateConfig.CheckIntervalSeconds` default 3600; scripts
  restart on exit code 8 and default `--backup` args.
- Rust has no updater/service/commands/scripts.

## Deliverables

- Add embedded launcher scripts/version state/detection/atomic install/perm
  preservation/restart behavior matching Java; update `build/start.*`/
  `PACKAGING.md` if included.
- Implement update config/service/module/commands: staging partial->final atomic
  rename, download/extract validation, pre-update backup (reuse T90 backup
  util), auto-apply guard only for script-launched servers, mode/interval
  behavior, task scheduling via T86, exit code 8/update restart flow and
  operator messages.
- Tests for launcher state/install/perms, staging atomicity, backup contents,
  mode/interval config, command flow, restart/exit handling; document security/
  operational assumptions and keep update disabled/deferred by default unless
  configured.

## Read first

- Java: `.../update/{LauncherScript,UpdateService,UpdateConfig,UpdateModule}.java`,
  `.../command/commands/update/{UpdateSetupCommand,UpdateApplyCommand}.java`,
  `build/start.sh`, `build/start.bat`, `HytaleServer.java` update wiring
- Rust: `crates/hytale-core/src/{config.rs,tasks.rs}`,
  `crates/hytale-server/src/{main.rs,serve.rs,headless.rs}`,
  `crates/hytale-commands/src/**`, `build/`, `deploy/`, `PACKAGING.md`

## Acceptance

```sh
cargo test -p hytale-core -p hytale-server -p hytale-commands
./tools/test.sh fast
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Launcher detection/install/perms/state tests pass with temp directories;
  staging/apply/backup atomicity and content tests pass; auto-apply cannot run
  when not launch-script-owned; config/commands/restart flow covered.
- If scope is deferred, document that update checks remain out of scope in
  `REMAINING.md` rather than partially claiming support.

## Notes

- Optional; no effect on server/world save format. Requires T90 backup utilities
  and T86 task scheduler ownership semantics.