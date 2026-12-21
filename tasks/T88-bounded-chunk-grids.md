# T88 — Bounded chunk grids, attachment, ChunkTracker and client grid tracking

**Status:** proposed (filed session 110)
**Package:** `hytale-world`, `hytale-server`, `hytale-protocol` (coordinate),
`tools/client-bot`, tests/docs
**Depends on:** T79, T87
**Agent fit:** medium

## Goal

Implement the new multi-grid/bounded-grid surface: grid identity/network IDs and
bounds, entity `ChunkGridAttachment`, viewer `ChunkTracker` tracking and
`AddBoundedChunkGrid`/`RemoveChunkGrid` packets, within the documented
limitations (Java marks extra grids incomplete).

## Current gaps

- Rust has one global main grid (`networkId 0`), no grid bounds/attachment
  hierarchy or per-player tracked bounded grids/packets; all world packets use
  implicit grid 0.
- Java `ChunkTracker` tracks bounded grids (max 32 per player), validates bounds
  1..4 per axis, requests sections/lit/absent data per grid, sends
  `AddBoundedChunkGrid` (chunkGridNetworkId, xSize/ySize/zSize,
  attachedEntityNetworkId, localPivotPoint) and `RemoveChunkGrid`, and routes
  `isLoaded(ChunkGrid,...)` / `SET_TICKING` flags per grid.
- Java `ChunkGridAttachment`/`ChunkGridAttachmentSystems` offer entity-owned
  grids to viewers, clean up on removal and remove grids when attachments go;
  docs warn extra grids are not fully supported yet.

## Deliverables

- Add grid identity/bounds model (main ID 0, bounded IDs from counter starting
  at 1, sizes 1..4 per axis, pivot) and owner/parent relationship for grid-owned
  columns/sections; implement attachment component/systems (attach/remove/viewer
  offers/detach cleanup) with safe storage/save policy for bounded grids.
- Extend server tracker/session: track up to 32 bounded grids per player, send
  `AddBoundedChunkGrid`/`RemoveChunkGrid`, load/unload columns/sections in grid
  scope, send per-grid `SetAbsentChunks`/heightmap/chunk packets with correct
  network ID, route membership visibility/entrance; enforce limits and document
  incomplete areas.
- Add unit/packet tests for IDs/bounds/tracking limits/removal cleanup; add
  client-bot scenario/trace if fixture entity can attach a grid, otherwise
  synthetic stream tests. Verify all chunk/block broadcasts still use main ID 0.

## Read first

- Java: `.../modules/entity/chunkgrid/{ChunkGridAttachment,ChunkGridAttachmentSystems}.java`,
  `.../modules/entity/player/ChunkTracker.java` (`TrackedBoundedChunkGrid`, sync/load methods),
  `.../storage/{ChunkGrid,ChunkGridBounds,ChunkStore}.java`,
  generated `AddBoundedChunkGrid.java`/`RemoveChunkGrid.java` in new checkout
- Rust: `crates/hytale-server/src/{players.rs,session.rs,chunk_streamer.rs}`,
  `crates/hytale-world/src/world.rs`, `crates/hytale-world/src/chunk/stream.rs`,
  `tools/client-bot/`

## Acceptance

```sh
cargo test -p hytale-world -p hytale-server --lib
./tools/test.sh fast
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Bounded grid IDs/bounds/attachments/tracker limit/cleanup tests pass; clients
  receive add/remove packets and per-grid data with correct network IDs.
- Main-grid behavior remains byte-compatible with T87/T85 tests; Java's
  unsupported-grid limitations are documented rather than silently diverging.

## Notes

- World map/tracker grid interactions may follow T89 if needed; keep bounded-grid
  scope conservative.