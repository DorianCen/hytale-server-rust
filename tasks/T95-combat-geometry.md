# T95 — Combat geometry: swept-sphere collision, projectile hit sphere and knockback rotation

**Status:** proposed (filed session 110)
**Package:** `hytale-interactions`, `hytale-entities`, `hytale-world`,
`hytale-server`, `hytale-assets`, tests/docs
**Depends on:** T79, T80, T92
**Agent fit:** medium

## Goal

Port build-299 combat hit/knockback geometry: swept-sphere vs AABB/yaw-rotated
detail boxes, projectile `HitSphere`/`HitBoxScale`/`MinimumHitBoxDimension`,
angled/radial knockback and rotation-reference rules, and the removal of
server-side knockback prediction.

## Current gaps

- No `SweptSphereMath`, sphere entity collision, or rotated detail-box sweep in
  Rust; entity collision filter semantics differ (`Intangible` vs legacy
  collidable).
- `crates/hytale-entities/src/projectile.rs` uses legacy AABB/R/H only; no hit
  sphere/scale-around-center/hitbox override/component; asset `ProjectileConfig`
  encoder lacks new fields.
- `crates/hytale-interactions/src/combat.rs` knockback lacks `AngledKnockback`,
  `RadialKnockback`, `AngleReference`, double `Duration`, force validation and
  source/head rotation selection; `DamageEntityInteraction` stat-less sequential
  hit rule and explosion fallback (forward not up) not mirrored.
- Old server-side `KnockbackSimulation`/`KnockbackPredictionSystems` deleted in
  Java; Rust sends velocity immediately (verify parity with new `KnockbackSystems`).

## Deliverables

- Port `SweptSphereMath` (AABB and yaw-rotated AABB, entry/exit fractions,
  rounded edges/corners, start-inside/parallel epsilon) with numeric tests.
- Add entity sphere sweep and rotated detail-box hit selection; align entity
  hit filter (`Intangible`, projectile/passthrough/dead rules); expose detail
  name/contact position for damage targeting.
- Projectile: parse/encode `HitSphere`, `HitBoxScale`, `MinimumHitBoxDimension`;
  implement `ProjectileHitBoxMath.scaleAroundCenter`, model bounding-box override
  and `HitSphere` component; use sphere test for entity hits when configured
  (block collisions stay AABB); update `UpdateProjectileConfigs` encoder/tests.
- Knockback: implement new angled/radial types, angle reference/source-head
  rotation fallbacks, double duration, force validation/deprecation behavior;
  pass both rotations from damage/explosion callers; implement stat-less target
  sequential-hit rule; test explosion fallback/velocity paths.

## Read first

- Java: `.../modules/collision/{SweptSphereMath,EntityCollisionProvider,EntityRefCollisionProvider}.java`,
  `.../modules/projectile/{ProjectileModule,component/HitSphere,config/{HitSphereConfig,ProjectileConfig,ProjectileHitBoxMath},system/StandardPhysicsTickSystem}.java`,
  `.../interaction/config/server/combat/{Knockback,AngledKnockback,RadialKnockback,ForceKnockback,DirectionalKnockback,PointKnockback}.java`,
  `.../server/DamageEntityInteraction.java`,
  `.../entity/{ExplosionUtils,knockback/KnockbackSystems}.java`
- Rust: `crates/hytale-interactions/src/combat.rs`,
  `crates/hytale-entities/src/{projectile.rs,damage.rs}`,
  `crates/hytale-world/src/collision.rs`,
  `crates/hytale-server/src/{player_gameplay.rs,world_thread.rs}`,
  `crates/hytale-assets/src/packets/mod.rs`

## Acceptance

```sh
cargo test -p hytale-interactions -p hytale-entities -p hytale-world -p hytale-assets -p hytale-server
./tools/test.sh fast
cargo clippy -p hytale-interactions -p hytale-entities -p hytale-world -p hytale-assets -p hytale-server --all-targets -- -D warnings
cargo fmt --all -- --check
```

- Sweep/rotated-box cases and projectile config scale/clamp/encode tests match
  Java; entity hits switch to sphere when configured.
- Knockback vectors/fallback rotations/force validation/explosion fallback match
  Java fixtures; existing projectile/combat/interaction tests adapted and green.

## Notes

- `ApplyKnockback` packet is removed in build 299; ensure no stale sender.