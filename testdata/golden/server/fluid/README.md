# Fluid ticker oracle

`fluid-tickers.json` is written by `tools/java-dumper/run-fluid.sh` from the
real CoreServer asset pipeline (`FluidTickerProbe`).

It records, for 4 representative real-pack blocks, the Java
`FluidTicker.blocksFluidFrom(block, rotation 0, dx, dz, filler 0)` result, and
for 9 P0 fluids the decoded ticker class, `FlowRate`, `CanDemote`,
`SupportedBy`, `SpreadFluid`, `Collisions` and `Flammability` rules.

In build 299 the `Lava` and `Lava_Source` tickers also collide with the new
`Water_NoRegen` and `Water_Source_NoRegen` fluids. `FluidTickerProbe` writes
the four direction probes in a fixed order so two runs are byte-identical.

Regenerate and verify:

```sh
tools/java-dumper/run-fluid.sh target/fluid-probe
tools/java-dumper/run-fluid.sh --check
```

`tests/fluid_simulation.rs` and `crates/hytale-world/tests/simulation.rs` use
this fixture for the Rust `blocksFluidFrom`/ticker parser tests. The world-level
scenarios (waterlogging, conversion, finite drain, fire burn) are exercised
against the same real assets in `crates/hytale-world/tests/fluid_simulation.rs`.
