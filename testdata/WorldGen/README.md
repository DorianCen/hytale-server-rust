# Build-299 Server/WorldGen fixture

Small build-299 fixture for the default-referenced closure of
`Server/WorldGen/Worlds/Default.json`.

- Source: `Assets/extracted/Server/WorldGen` from the installed build-299
  asset pack (`Assets/Assets.zip`, 4,015,233,787 bytes), extracted from
  `~/Projects/hytale-shared-source` at commit
  `57ef9e20b47be7c890c0044e8c8b646c3873c9f1` (2026-12-14).
- Content: 6,199 JSON files + 5 mask PNGs (11,660,062 bytes of JSON text,
  29M on disk): 6 worlds (the Default closure plus the five other
  `Worlds/*.json` needed to resolve zone `Worlds` memberships), 28 zones,
  270 biomes, 290 layers, 1,171 covers, 422 prefab patterns, 2 unique
  prefabs, 223 noise roots, 418 block masks, 124 cave types, 3,244
  cave-node roots, 1 climate mask (`Continents`) and the five `MaskImages`
  PNGs referenced by the other worlds. Excluded: the four zones/biomes used
  only by those worlds and all `Server/Prefabs` files (prefab references
  require the full asset pack).
- Generation: copied from the Java `WorldGenAssetUsage.referenced` closure
  of `new HytaleAssetsWorldGenProvider("Default").buildCandidate(snapshot)`
  while loading the full pack, plus the extra world assets and mask PNGs
  above; `WorldGenAssets::validate(Some(registries))` reports only the
  missing-prefab diagnostics, which the CLI/server filter when an external
  `--assets-root` prefab store is supplied.
- The Java golden dumpers read the full `Assets/Assets.zip` +
  `Assets/extracted` pack; this directory is the Rust-side fixture. Generate
  through it with
  `worldgen-cli generate --assets-pack testdata/WorldGen --assets-root Assets/extracted`;
  its chunk output is byte-identical to the full installed-pack run.
- The archived build-258 folder fixture lives at
  `testdata/legacy/build258/Default`.
