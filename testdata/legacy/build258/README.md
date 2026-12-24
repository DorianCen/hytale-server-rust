# Archived build-258 worldgen baseline (explicit legacy fixture)

This directory versions the pre-T82 folder-worldgen fixture and Java goldens:

- `Default/` — the `387dc7e0a`/build-258 folder world (12,104 files, 55M on
  disk), moved verbatim from the former `testdata/Default/` path.
- `golden/` — the archived build-258 worldgen goldens
  (`zoom/climate/loader/chunks/registries`), copied verbatim from the
  pre-T82 git history for the legacy folder-loader tests.

Use this directory only through the explicit legacy fixture mode
(`--world testdata/legacy/build258/Default`, `--legacy-fixture`, or the
legacy loader tests). The active build-299 goldens are in `testdata/golden/`,
the small build-299 `Server/WorldGen` fixture is `testdata/WorldGen/`, and the
build-299 source/asset provenance is recorded in `testdata/golden/README.md`.
