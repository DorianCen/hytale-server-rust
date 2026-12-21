# T89 — World map cubic rendering, neighbor refresh and cache/retry

**Status:** proposed (filed session 110)
**Package:** `hytale-server`, `hytale-world`, tests/docs
**Depends on:** T85
**Agent fit:** medium

## Goal

Match build-299 world map generation/refresh behavior: async image cache,
neighbor-aware refresh handler, tracker batching/retries, cubic/no-fixed-Y image
building and map marker resource safety.

## Current gaps

- Rust `crates/hytale-server/src/map_image.rs` assumes fixed `COLUMN_HEIGHT=320`,
  legacy heightmap only, scans fixed height; no neighbor tile shading refresh.
- No `WorldMapImageCache`, `WorldMapRefreshHandler` (1 s coalescing, 256
  refreshes/tick, changed/heightmap queues, invalidate-on-render rules,
  tracked-chunk filter) or `WorldMapImageTracker` (batched 64-image dispatch/
  MAX_FRAME budget, request slots, reload queue, failure discard after 3,
  unload outside view, 4096 scan budget).
- `session.rs`/`world_thread` keep ad-hoc map image map; no async cache/retry
  semantics; map marker resource lacks Java locking/copy semantics.

## Deliverables

- Implement cubic-capable `ImageBuilder` equivalent: no fixed Y, surface descent
  sections (16) from heightmap upper bound, fluid scan 9 sections above,
  fetch rounds 25 / `POLL_STILL_NEEDED` cancel, opacity/missing-neighbor
  NO_HEIGHT semantics, missing block/env transparency, keep 96x96 palette output
  contract; use T85 Tree/Legacy heightmap correctly.
- Port cache/refresh/tracker behavior: `WorldMapImageCache`, refresh handler
  coalescing/dirty queues/neighbor heightmap mask/invalidation ordering/tracked
  filter, tracker batching/retry limits/reload queue/unload/view refresh, map
  settings/send ordering; preserve update pace/behavior of T74 where unchanged.
- Add marker resource locking/copy/immutability semantics needed for marker
  replacement/discovery; keep wire format unchanged.
- Tests: cubic/no-height/void/missing-neighbor image cases, neighbor shading
  refresh on edit/heightmap move, cache failure retry/discard, batch limits,
  unload outside view; regenerate/compare any Java map image fixture if possible
  (do not invent goldens).

## Read first

- Java: `.../universe/world/worldmap/{WorldMapManager,WorldMap,WorldMapImageCache,WorldMapRefreshHandler,provider/chunk/ImageBuilder}.java`,
  `.../modules/entity/tracker/WorldMapImageTracker.java`,
  `.../modules/entity/tracker/WorldMapTracker.java`,
  `.../blockmapmarkers/BlockMapMarkersResource.java`
- Rust: `crates/hytale-server/src/{map_image.rs,session.rs,world_thread.rs}`,
  `crates/hytale-world/src/{world.rs,chunk/heightmap.rs}`

## Acceptance

```sh
cargo test -p hytale-server --lib
cargo test -p client-bot --test block_interactions -- --ignored  # map refresh path
./tools/test.sh fast
cargo clippy -p hytale-server -p hytale-world --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Tests cover cubic rendering, neighbor refresh/coalescing, retry/discard,
  batch budgets, tracked-only filtering and view unloads.
- Existing T74 map refresh/view tests pass; no fixed 320-height assumption in
  map image path; wire image/marker format unchanged.

## Notes

- If Java cannot produce a byte golden yet, document negative result and keep
  deterministic sample assertions (golden-first rule).