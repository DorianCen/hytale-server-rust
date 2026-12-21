# Block-component holder golden

`hunt-site.json` is the real Java `ChunkStore.REGISTRY.serialize` output for the
`Hunt_Trap` block-component holder in
`Assets/extracted/Server/Prefabs/Hunt/Generic/Site.prefab.json`.

The prefab deserializer used by the chunk goldens deliberately skips block
component holders. `tools/java-dumper/run-block-components.sh` compiles a small
dumper against `HytaleServer.jar`, registers the real `BlockMapMarker`
component codec and deserializes/reserializes the prefab `components` document
through the canonical registry.

Regenerate and verify:

```sh
tools/java-dumper/run-block-components.sh
tools/java-dumper/run-block-components.sh --check
```

`HYTALE_SERVER_JAR` overrides the jar. Otherwise the script prefers the
build-299 source oracle at
`$HYTALE_JAVA_SOURCE/HytaleServer/dist/HytaleServer/HytaleServer.jar` when
`HYTALE_JAVA_SOURCE` is set, then falls back to the Flatpak release jar. The
build-299 re-baseline left `hunt-site.json` byte-identical. The Rust consumer is
`crates/hytale-server/tests/prefab.rs`; it asserts the persisted opaque
`BlockHolder` document equals this golden verbatim.
