//! `worldgen-cli` — the headless harness of the Rust Hytale world generator.
//!
//! Commands:
//!
//! * `generate` — generate a set of chunks (worker pool) and dump them as
//!   compact per-column run-length JSON.
//! * `dump-chunk` — the same for exactly one chunk (stdout by default).
//! * `render-map` — render a top-down PNG of the height / zones / biomes.
//! * `validate` — load the world and run `ValidationUtil` over every prefab /
//!   cave node (exit code 1 when invalid).
//! * `bench` — generate a grid of chunks through the worker pool and print the
//!   per-stage timing averages.
//! * `registries` — inspect a registry snapshot and compare two snapshots by
//!   name (id swaps are tolerated, structural differences fail).
//!
//! World generation selects the build-299 provider (`HytaleAssets` by default;
//! `--provider` / `--world-gen`); the archived folder-layout loader is the
//! explicit `--world <folder>` / `--legacy-fixture` mode.

use std::cell::RefCell;
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Instant;

use clap::{Args, Parser, Subcommand};
use serde_json::{json, Value};

use hytale_world::chunk::column::ChunkColumn;
use hytale_world::chunk::generation::CubicWorldGen;
use hytale_world::chunk::providers::{
    generate_legacy_column, CubicTestWorldGenProvider, DummyWorldGenProvider, FlatWorldGenProvider,
    VoidWorldGenProvider,
};
use worldgen_hytale::assets::{
    build_world_generator_with_options, RuntimeBuildOptions, WorldGenAssets,
};
use worldgen_hytale::chunk::chunk_generator::ChunkGenerator;
use worldgen_hytale::chunk::chunk_generator_resource::ChunkGeneratorResource;
use worldgen_hytale::chunk::validation_util::ValidationUtil;
use worldgen_hytale::loader::chunk_generator_json_loader::ChunkGeneratorJsonLoader;
use worldgen_hytale::world_gen::{
    generate_chunk as generate_asset_chunk, WorldGen, WorldGenOptions, WorldGenRequest,
    WorldGenService, WorldGenStats,
};
use worldgen_hytale::world_gen_config::WorldGenConfig;
use worldgen_hytale::world_gen_provider::HytaleWorldGenProvider;
use worldgen_hytale::world_gen_provider_config::WorldGenProviderConfig;
use worldgen_model::block_priority::HEIGHT;
use worldgen_model::registry::Registries;

#[derive(Parser)]
#[command(
    name = "worldgen-cli",
    version,
    about = "Headless Hytale world generator (bit-exact Rust port)"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Generate chunks and dump them as JSON.
    Generate(GenerateArgs),
    /// Generate one chunk and dump it (stdout by default).
    DumpChunk(DumpChunkArgs),
    /// Render a top-down PNG of the world.
    RenderMap(RenderMapArgs),
    /// Validate every prefab / cave node of the world.
    Validate(ValidateArgs),
    /// Benchmark the worker pool.
    Bench(BenchArgs),
    /// Inspect or compare a registry snapshot (`registries.json` schema).
    Registries(RegistriesArgs),
}

/// World generator provider selection for the CLI.
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
enum ProviderArg {
    /// Canonical build-299 asset-backed provider (`Config` selects a world).
    HytaleAssets,
    /// Legacy provider alias (`Name` maps to a world config key).
    Hytale,
    /// Synthetic flat provider.
    Flat,
    /// Synthetic void provider.
    Void,
    /// Synthetic dummy provider.
    Dummy,
    /// Synthetic cubic test provider.
    CubicTest,
}

/// The shared world-resolution arguments.
///
/// The legacy folder fixture (`testdata/legacy/build258/Default`, `World.json`) is available
/// only through the explicit `--world` / `--legacy-fixture` mode; the default
/// provider selection is the build-299 `HytaleAssets` config.
#[derive(Args, Clone)]
struct WorldArgs {
    /// Explicit archived world-gen fixture folder (`World.json`).
    #[arg(long)]
    world: Option<PathBuf>,
    /// Explicit archived fixture mode (uses `--world` or `testdata/legacy/build258/Default`).
    #[arg(long)]
    legacy_fixture: bool,
    /// Legacy provider name / `HytaleAssets` legacy `Name` mapping.
    #[arg(long, default_value = "Default")]
    name: String,
    /// Legacy fixture version (only carried/logged).
    #[arg(long, default_value = "0.0.0")]
    version: String,
    /// `HytaleAssets` `Config` world key.
    #[arg(long, default_value = "Default")]
    config: String,
    /// Provider selection (defaults to `HytaleAssets`).
    #[arg(long, value_enum)]
    provider: Option<ProviderArg>,
    /// Full `WorldConfig.WorldGen` JSON object (overrides `--provider`).
    #[arg(long)]
    world_gen: Option<String>,
    /// Asset pack (zip or extracted root) for asset-backed validation.
    #[arg(long)]
    assets_pack: Option<PathBuf>,
    /// The extracted base-game asset root (legacy prefabs / environments / tints).
    #[arg(long)]
    assets_root: Option<PathBuf>,
    /// The golden registry dump (`registries.json`).
    #[arg(long)]
    registries: Option<PathBuf>,
}

impl WorldArgs {
    fn legacy_requested(&self) -> bool {
        self.world.is_some() || self.legacy_fixture
    }

    fn config(&self) -> Result<WorldGenConfig, String> {
        if !self.legacy_requested() {
            return Err(
                "the legacy folder loader needs --legacy-fixture or --world <folder>; omit both to use the selected build-299 provider (`HytaleAssets` by default)"
                    .to_string(),
            );
        }
        let default_path = self.world.clone().unwrap_or_else(legacy_fixture_world_path);
        let provider = HytaleWorldGenProvider {
            name: self.name.clone(),
            version: worldgen_hytale::world_gen_provider::Semver::parse(&self.version)
                .map_err(|error| error.message)?,
            path: None,
        };
        let path = provider
            .resolve_path(&default_path)
            .map_err(|error| error.message)?;
        Ok(WorldGenConfig::new(
            path,
            self.name.clone(),
            self.version.clone(),
        ))
    }

    fn loader(&self) -> Result<ChunkGeneratorJsonLoader, String> {
        let config = self.config()?;
        let mut loader = ChunkGeneratorJsonLoader::new(procedural_seed_label(), config);
        if let Some(assets_root) = &self.assets_root {
            loader = loader.with_assets_root(assets_root);
        }
        if let Some(registries) = &self.registries {
            loader = loader.with_registries_path(registries);
        }
        Ok(loader)
    }

    fn service_options(&self, workers: usize) -> WorldGenOptions {
        WorldGenOptions {
            workers,
            seed_label: "ChunkGenerator".to_string(),
            assets_root: self.assets_root.clone(),
            registries_path: self.registries.clone(),
            registries: None,
        }
    }

    fn provider_config(&self) -> Result<WorldGenProviderConfig, String> {
        if let Some(raw) = &self.world_gen {
            let value: Value = serde_json::from_str(raw)
                .map_err(|error| format!("invalid --world-gen JSON: {error}"))?;
            return WorldGenProviderConfig::from_world_gen(&value).map_err(|error| error.message);
        }
        if let Some(provider) = self.provider {
            if matches!(provider, ProviderArg::Hytale) {
                if !self.config.is_empty() && self.config != "Default" && self.name == "Default" {
                    let value = json!({"Type": "Hytale", "Name": self.config});
                    return WorldGenProviderConfig::from_world_gen(&value)
                        .map_err(|error| error.message);
                }
                let value = json!({"Type": "Hytale", "Name": self.name, "Version": self.version});
                return WorldGenProviderConfig::from_world_gen(&value)
                    .map_err(|error| error.message);
            }
            let type_id = match provider {
                ProviderArg::HytaleAssets => "HytaleAssets",
                ProviderArg::Flat => "Flat",
                ProviderArg::Void => "Void",
                ProviderArg::Dummy => "Dummy",
                ProviderArg::CubicTest => "CubicTest",
                ProviderArg::Hytale => unreachable!(),
            };
            let value = if matches!(provider, ProviderArg::HytaleAssets) {
                json!({"Type": type_id, "Config": self.config})
            } else {
                json!({"Type": type_id})
            };
            return WorldGenProviderConfig::from_world_gen(&value).map_err(|error| error.message);
        }
        Ok(WorldGenProviderConfig::default())
    }

    fn assets_pack_path(&self) -> Result<PathBuf, String> {
        if let Some(path) = &self.assets_pack {
            return Ok(path.clone());
        }
        if let Some(root) = &self.assets_root {
            return Ok(root.clone());
        }
        let zip = PathBuf::from("Assets/Assets.zip");
        if zip.is_file() {
            return Ok(zip);
        }
        let extracted = PathBuf::from("Assets/extracted");
        if extracted.is_dir() {
            return Ok(extracted);
        }
        Err("no asset pack found; pass --assets-pack <Assets.zip|extracted-root>".to_string())
    }
}

fn procedural_seed_label() -> procedural::json::SeedString {
    procedural::json::SeedString::new("ChunkGenerator")
}

/// The explicit archived folder fixture used only with `--legacy-fixture`.
fn legacy_fixture_world_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/legacy/build258/Default")
}
fn load_world_registries(world: &WorldArgs) -> Result<Registries, String> {
    match &world.registries {
        Some(path) => {
            Registries::load_from(path).map_err(|error| format!("{}: {error}", path.display()))
        }
        None => Ok(Registries::load()),
    }
}

fn default_assets_root(world: &WorldArgs) -> Option<PathBuf> {
    if let Some(root) = &world.assets_root {
        return Some(root.clone());
    }
    let extracted = PathBuf::from("Assets/extracted");
    extracted
        .join("Server")
        .join("Prefabs")
        .is_dir()
        .then_some(extracted)
}

enum ActiveProvider {
    Asset {
        generator: Rc<ChunkGenerator>,
        registries: Rc<Registries>,
        resource: Box<RefCell<ChunkGeneratorResource>>,
    },
    Synthetic(Box<dyn CubicWorldGen>),
}

impl ActiveProvider {
    fn generate_json(&self, seed: i32, chunk_x: i32, chunk_z: i32) -> Result<Value, String> {
        match self {
            Self::Asset {
                generator,
                registries,
                resource,
            } => {
                let mut resource = resource.borrow_mut();
                let result = generate_asset_chunk(
                    generator,
                    Rc::clone(registries),
                    &mut resource,
                    &WorldGenRequest::new(seed, chunk_x, chunk_z),
                )
                .map_err(|error| error.to_string())?;
                Ok(chunk_json(&result.chunk))
            }
            Self::Synthetic(provider) => {
                let column = generate_legacy_column(provider.as_ref(), seed, chunk_x, chunk_z)
                    .ok_or_else(|| "the synthetic provider returned no column".to_string())?;
                Ok(column_json(&column))
            }
        }
    }
}

fn active_provider(world: &WorldArgs) -> Result<ActiveProvider, String> {
    let provider = world.provider_config()?;
    let registries = Rc::new(load_world_registries(world)?);
    match &provider {
        WorldGenProviderConfig::HytaleAssets(_) | WorldGenProviderConfig::HytaleLegacy(_) => {
            let pack = world.assets_pack_path()?;
            let assets = WorldGenAssets::load(&pack).map_err(|error| error.to_string())?;
            let diagnostics = assets.validate(Some(&registries));
            if !diagnostics.is_valid() {
                let external_prefabs = default_assets_root(world)
                    .is_some_and(|root| root.join("Server").join("Prefabs").is_dir());
                let errors: Vec<String> = diagnostics
                    .errors()
                    .filter(|issue| {
                        !(external_prefabs && issue.message.contains("missing prefab selection"))
                    })
                    .map(ToString::to_string)
                    .collect();
                if !errors.is_empty() {
                    return Err(errors.join("; "));
                }
            }
            let mut options = RuntimeBuildOptions::default();
            if let Some(root) = default_assets_root(world) {
                if root.join("Server").join("Prefabs").is_dir() {
                    options.assets_root = Some(root);
                }
            }
            let world_key = provider.world_asset_key().unwrap_or("Default");
            let built = build_world_generator_with_options(
                &assets,
                Rc::clone(&registries),
                world_key,
                options,
            )
            .map_err(|error| error.to_string())?;
            Ok(ActiveProvider::Asset {
                generator: built.generator,
                registries: built.registries,
                resource: Box::new(RefCell::new(ChunkGeneratorResource::new())),
            })
        }
        _ => {
            provider
                .validate(Some(&registries))
                .map_err(|error| error.message)?;
            let generator: Box<dyn CubicWorldGen> = match &provider {
                WorldGenProviderConfig::Flat(flat) => Box::new(
                    FlatWorldGenProvider::from_config(flat, &registries)
                        .map_err(|error| error.to_string())?,
                ),
                WorldGenProviderConfig::Void(void) => Box::new(
                    VoidWorldGenProvider::from_config(void, &registries)
                        .map_err(|error| error.to_string())?,
                ),
                WorldGenProviderConfig::Dummy => Box::new(DummyWorldGenProvider::new()),
                WorldGenProviderConfig::CubicTest(cubic) => {
                    let built = if cubic.prefab_paths.is_empty() {
                        CubicTestWorldGenProvider::from_config(cubic, &registries)
                    } else {
                        let root = default_assets_root(world).ok_or_else(|| {
                            "CubicTest prefabs require --assets-root or Assets/extracted"
                                .to_string()
                        })?;
                        CubicTestWorldGenProvider::from_config_with_assets_root(
                            cubic,
                            &registries,
                            &root,
                        )
                    }
                    .map_err(|error| error.to_string())?;
                    Box::new(built)
                }
                _ => unreachable!(),
            };
            Ok(ActiveProvider::Synthetic(generator))
        }
    }
}

// ---------------------------------------------------------------------------
// generate / dump-chunk
// ---------------------------------------------------------------------------

#[derive(Args)]
struct GenerateArgs {
    #[command(flatten)]
    world: WorldArgs,
    /// The world seed.
    #[arg(long, default_value_t = 0)]
    seed: i32,
    /// A chunk coordinate `x,z` (repeatable).
    #[arg(long = "chunk", value_parser = parse_chunk, required = true)]
    chunks: Vec<(i32, i32)>,
    /// The worker-pool size.
    #[arg(long, default_value_t = 1)]
    workers: usize,
    /// Output file (stdout when omitted).
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Args)]
struct DumpChunkArgs {
    #[command(flatten)]
    world: WorldArgs,
    /// The world seed.
    #[arg(long, default_value_t = 0)]
    seed: i32,
    /// The chunk coordinate `x,z`.
    #[arg(long, value_parser = parse_chunk, required = true)]
    chunk: (i32, i32),
    /// Output file (stdout when omitted).
    #[arg(long)]
    out: Option<PathBuf>,
}

fn parse_chunk(value: &str) -> Result<(i32, i32), String> {
    let (x, z) = value
        .split_once(',')
        .ok_or_else(|| format!("expected `x,z`, got `{value}`"))?;
    Ok((
        x.trim()
            .parse()
            .map_err(|_| format!("invalid chunk x: {x}"))?,
        z.trim()
            .parse()
            .map_err(|_| format!("invalid chunk z: {z}"))?,
    ))
}

fn run_generate(args: &GenerateArgs) -> Result<(), String> {
    let mut chunks = Vec::with_capacity(args.chunks.len());
    if args.world.legacy_requested() {
        let config = args.world.config()?;
        let service = WorldGenService::new(config, args.world.service_options(args.workers.max(1)))
            .map_err(|error| error.to_string())?;
        for &(chunk_x, chunk_z) in &args.chunks {
            let result = service
                .generate(WorldGenRequest::new(args.seed, chunk_x, chunk_z))
                .map_err(|error| error.to_string())?;
            chunks.push(chunk_json(&result.chunk));
        }
        service.shutdown();
    } else {
        let provider = active_provider(&args.world)?;
        for &(chunk_x, chunk_z) in &args.chunks {
            chunks.push(provider.generate_json(args.seed, chunk_x, chunk_z)?);
        }
    }

    let document = json!({
        "seed": args.seed,
        "height": HEIGHT,
        "chunks": chunks,
    });
    write_json(document, args.out.as_deref())
}

fn run_dump_chunk(args: &DumpChunkArgs) -> Result<(), String> {
    let generate = GenerateArgs {
        world: args.world.clone(),
        seed: args.seed,
        chunks: vec![args.chunk],
        workers: 1,
        out: args.out.clone(),
    };
    run_generate(&generate)
}

/// The compact per-column run-length encoding of a generated chunk (the same
/// tuple as the golden `chunks.json`).
fn chunk_json(chunk: &worldgen_model::chunk::GeneratedChunk) -> Value {
    let mut columns: Vec<Value> = vec![Value::Null; 1024];
    for x in 0..32 {
        for z in 0..32 {
            let mut runs: Vec<Vec<i64>> = Vec::new();
            for y in 0..HEIGHT {
                let state = [
                    chunk.get_block(x, y, z) as i64,
                    chunk.get_rotation_index(x, y, z) as i64,
                    chunk.get_filler(x, y, z) as i64,
                    chunk.get_fluid_id(x, y, z) as i64,
                    chunk.get_fluid_level(x, y, z) as i64,
                ];
                match runs.last_mut() {
                    Some(last) if last[2..] == state[..] && last[1] + 1 == y as i64 => {}
                    _ => {
                        let mut run = vec![y as i64, y as i64];
                        run.extend_from_slice(&state);
                        runs.push(run);
                    }
                }
                if let Some(last) = runs.last_mut() {
                    last[1] = y as i64;
                }
            }
            // `ChunkUtil.indexColumn(x, z) = (z << 5) | x` — the golden dump
            // order (the x/z fields make the column self-describing anyway).
            columns[((z << 5) | x) as usize] =
                json!({ "x": x, "z": z, "tint": chunk.get_tint(x, z), "runs": runs });
        }
    }
    json!({
        "x": chunk.get_x(),
        "z": chunk.get_z(),
        "index": chunk.get_index(),
        "columns": columns,
        "columnOrder": "ChunkUtil.indexColumn(x, z) = (z << 5) | x",
        "runFormat": "[yStart, yEnd, blockId, rotation, filler, fluidId, fluidLevel]",
    })
}

/// The compact per-column run-length encoding of a runtime column.
fn column_json(column: &ChunkColumn) -> Value {
    let mut columns: Vec<Value> = vec![Value::Null; 1024];
    for x in 0..32 {
        for z in 0..32 {
            let mut runs: Vec<Vec<i64>> = Vec::new();
            for y in 0..HEIGHT {
                let state = [
                    column.get_block(x, y, z) as i64,
                    column.get_rotation(x, y, z) as i64,
                    column.get_filler(x, y, z) as i64,
                    column.get_fluid_id(x, y, z) as i64,
                    column.get_fluid_level(x, y, z) as i64,
                ];
                match runs.last_mut() {
                    Some(last) if last[2..] == state[..] && last[1] + 1 == y as i64 => {}
                    _ => {
                        let mut run = vec![y as i64, y as i64];
                        run.extend_from_slice(&state);
                        runs.push(run);
                    }
                }
                if let Some(last) = runs.last_mut() {
                    last[1] = y as i64;
                }
            }
            columns[((z << 5) | x) as usize] = json!({
                "x": x,
                "z": z,
                "tint": column.tint(x, z),
                "runs": runs
            });
        }
    }
    json!({
        "x": column.x(),
        "z": column.z(),
        "index": hytale_math::chunk_util::index_chunk(column.x(), column.z()),
        "columns": columns,
        "columnOrder": "ChunkUtil.indexColumn(x, z) = (z << 5) | x",
        "runFormat": "[yStart, yEnd, blockId, rotation, filler, fluidId, fluidLevel]",
    })
}

fn write_json(document: Value, out: Option<&Path>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&document).map_err(|error| error.to_string())?;
    match out {
        Some(path) => std::fs::write(path, text)
            .map_err(|error| format!("could not write {}: {error}", path.display())),
        None => {
            println!("{text}");
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------------
// render-map
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, clap::ValueEnum)]
enum MapMode {
    Height,
    Zone,
    Biome,
}

#[derive(Args)]
struct RenderMapArgs {
    #[command(flatten)]
    world: WorldArgs,
    /// The world seed.
    #[arg(long, default_value_t = 0)]
    seed: i32,
    /// The centre block coordinate `x,z`.
    #[arg(long, value_parser = parse_chunk, default_value = "0,0")]
    center: (i32, i32),
    /// The image size in pixels.
    #[arg(long, default_value_t = 256)]
    size: u32,
    /// The blocks per pixel.
    #[arg(long, default_value_t = 1)]
    scale: i32,
    /// What to render.
    #[arg(long, value_enum, default_value_t = MapMode::Height)]
    mode: MapMode,
    /// The output PNG.
    #[arg(long, default_value = "map.png")]
    out: PathBuf,
}

fn run_render_map(args: &RenderMapArgs) -> Result<(), String> {
    let legacy_generator = if args.world.legacy_requested() {
        Some(args.world.loader()?.load())
    } else {
        None
    };
    let active = if legacy_generator.is_none() {
        Some(active_provider(&args.world)?)
    } else {
        None
    };
    let size = args.size.max(1);
    let scale = args.scale.max(1);
    let half = (size as i32 * scale) / 2;
    let origin_x = args.center.0 - half;
    let origin_z = args.center.1 - half;

    let mut pixels = Vec::with_capacity((size * size * 3) as usize);
    for py in 0..size {
        for px in 0..size {
            let x = origin_x + px as i32 * scale;
            let z = origin_z + py as i32 * scale;
            let rgb = if let Some(generator) = &legacy_generator {
                match args.mode {
                    MapMode::Height => height_color(generator.get_height(args.seed, x, z)),
                    MapMode::Zone => {
                        let result = generator.get_zone_biome_result_at(args.seed, x, z);
                        let name = result
                            .get_zone_result()
                            .and_then(|zone| zone.get_zone().map(|zone| zone.name.clone()))
                            .unwrap_or_default();
                        name_color(&name, 0)
                    }
                    MapMode::Biome => {
                        let result = generator.get_zone_biome_result_at(args.seed, x, z);
                        let name = result
                            .get_biome()
                            .map(|biome| biome.get_name().to_string())
                            .unwrap_or_default();
                        name_color(&name, 0)
                    }
                }
            } else {
                let provider = active.as_ref().expect("active provider");
                match provider {
                    ActiveProvider::Asset { generator, .. } => match args.mode {
                        MapMode::Height => height_color(generator.get_height(args.seed, x, z)),
                        MapMode::Zone => {
                            let result = generator.get_zone_biome_result_at(args.seed, x, z);
                            let name = result
                                .get_zone_result()
                                .and_then(|zone| zone.get_zone().map(|zone| zone.name.clone()))
                                .unwrap_or_default();
                            name_color(&name, 0)
                        }
                        MapMode::Biome => {
                            let result = generator.get_zone_biome_result_at(args.seed, x, z);
                            let name = result
                                .get_biome()
                                .map(|biome| biome.get_name().to_string())
                                .unwrap_or_default();
                            name_color(&name, 0)
                        }
                    },
                    ActiveProvider::Synthetic(provider) => {
                        let cx = x >> 5;
                        let cz = z >> 5;
                        let column = generate_legacy_column(provider.as_ref(), args.seed, cx, cz)
                            .ok_or_else(|| {
                            "the synthetic provider returned no column".to_string()
                        })?;
                        let lx = x & 31;
                        let lz = z & 31;
                        match args.mode {
                            MapMode::Height => {
                                let mut top = 0;
                                for y in 0..HEIGHT {
                                    if column.get_block(lx, y, lz) != 0 {
                                        top = y;
                                    }
                                }
                                height_color(top)
                            }
                            MapMode::Zone | MapMode::Biome => name_color("Synthetic", 0),
                        }
                    }
                }
            };
            pixels.extend_from_slice(&rgb);
        }
    }

    let file = File::create(&args.out)
        .map_err(|error| format!("could not create {}: {error}", args.out.display()))?;
    let writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, size, size);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
    writer
        .write_image_data(&pixels)
        .map_err(|error| error.to_string())?;
    eprintln!(
        "wrote {} ({}×{} px, {} blocks/px, center {},{})",
        args.out.display(),
        size,
        size,
        scale,
        args.center.0,
        args.center.1
    );
    Ok(())
}

fn height_color(height: i32) -> [u8; 3] {
    // Java `ChunkUtil.HEIGHT` is 320: a simple elevation ramp (sea level 64).
    let value = (height.clamp(0, HEIGHT) as f32 / HEIGHT as f32 * 255.0) as u8;
    [value, value, value]
}

/// A stable pseudo-random colour per zone/biome name.
fn name_color(name: &str, salt: u8) -> [u8; 3] {
    let hash = procedural::json::seed_string::java_string_hash_code(name) as u32;
    [
        ((hash & 0xFF) as u8).wrapping_add(salt),
        (((hash >> 8) & 0xFF) as u8).wrapping_add(salt),
        (((hash >> 16) & 0xFF) as u8).wrapping_add(salt),
    ]
}

// ---------------------------------------------------------------------------
// validate
// ---------------------------------------------------------------------------

#[derive(Args)]
struct ValidateArgs {
    #[command(flatten)]
    world: WorldArgs,
}

fn run_validate(args: &ValidateArgs) -> Result<(), String> {
    if args.world.legacy_requested() {
        let generator = args.world.loader()?.load();
        let invalid = ValidationUtil::is_invalid(generator.get_zone_pattern_provider());
        if invalid {
            eprintln!("INVALID: the world contains a broken prefab / cave node");
            return Err(String::new());
        }
        println!("valid: every prefab and cave node resolved (legacy folder fixture)");
        return Ok(());
    }
    let provider = args.world.provider_config()?;
    provider.validate(None).map_err(|error| error.message)?;
    if let Some(world_key) = provider.world_asset_key() {
        let pack_path = args.world.assets_pack_path()?;
        let assets = WorldGenAssets::load(&pack_path).map_err(|error| error.to_string())?;
        let registries = match &args.world.registries {
            Some(path) => Some(Registries::load_from(path).map_err(|error| error.to_string())?),
            None => None,
        };
        let diagnostics = assets.validate(registries.as_ref());
        if !diagnostics.is_valid() {
            let external_prefabs = default_assets_root(&args.world)
                .is_some_and(|root| root.join("Server").join("Prefabs").is_dir());
            let mut errors = Vec::new();
            for issue in diagnostics.errors() {
                if external_prefabs && issue.message.contains("missing prefab selection") {
                    continue;
                }
                eprintln!("{issue}");
                errors.push(issue);
            }
            if !errors.is_empty() {
                return Err("world generation asset validation failed".to_string());
            }
        }
        let world = assets
            .resolve_world(world_key)
            .map_err(|error| error.to_string())?;
        println!(
            "valid: {} assets loaded; world '{}' resolves {} zones, {} biomes, {} layers, {} covers, {} prefab patterns, {} cave types ({} warnings)",
            assets.counts().total(),
            world.key,
            world.zones.len(),
            world.biomes.len(),
            world.layers.len(),
            world.covers.len(),
            world.prefab_patterns.len(),
            world.cave_types.len(),
            diagnostics.warnings().count()
        );
    } else {
        println!("valid: provider '{}' config accepted", provider.type_id());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// bench
// ---------------------------------------------------------------------------

#[derive(Args)]
struct BenchArgs {
    #[command(flatten)]
    world: WorldArgs,
    /// The world seed.
    #[arg(long, default_value_t = 0)]
    seed: i32,
    /// The first chunk coordinate `x,z`.
    #[arg(long, value_parser = parse_chunk, default_value = "0,0")]
    start: (i32, i32),
    /// The number of chunks (a square grid around `--start`). Use at least
    /// ~32 chunks per worker: smaller grids are dominated by the per-worker
    /// prefab/cave cache warm-up (see BENCHMARKS.md).
    #[arg(long, default_value_t = 16)]
    chunks: usize,
    /// The worker-pool size (defaults to the Java `POOL_SIZE`).
    #[arg(long)]
    workers: Option<usize>,
}

fn run_bench(args: &BenchArgs) -> Result<(), String> {
    let workers = args
        .workers
        .unwrap_or_else(worldgen_hytale::world_gen::default_worker_count);
    let side = (args.chunks as f64).sqrt().ceil() as i32;
    let started = Instant::now();
    let mut totals = worldgen_hytale::chunk::chunk_generator_execution::StageTimings::default();
    let mut done = 0usize;
    if args.world.legacy_requested() {
        let config = args.world.config()?;
        let service = WorldGenService::new(config, args.world.service_options(workers))
            .map_err(|error| error.to_string())?;
        for index in 0..args.chunks {
            let chunk_x = args.start.0 + index as i32 % side;
            let chunk_z = args.start.1 + index as i32 / side;
            let result = service
                .generate(WorldGenRequest::new(args.seed, chunk_x, chunk_z))
                .map_err(|error| error.to_string())?;
            let timings = result.timings;
            totals.tint_nanos += timings.tint_nanos;
            totals.environment_nanos += timings.environment_nanos;
            totals.blocks_nanos += timings.blocks_nanos;
            totals.caves_nanos += timings.caves_nanos;
            totals.prefabs_nanos += timings.prefabs_nanos;
            totals.water_nanos += timings.water_nanos;
            totals.total_nanos += timings.total_nanos;
            done += 1;
        }
        service.shutdown();
    } else {
        let provider = active_provider(&args.world)?;
        for index in 0..args.chunks {
            let chunk_x = args.start.0 + index as i32 % side;
            let chunk_z = args.start.1 + index as i32 / side;
            let chunk_start = Instant::now();
            let _ = provider.generate_json(args.seed, chunk_x, chunk_z)?;
            totals.total_nanos += chunk_start.elapsed().as_nanos() as u64;
            done += 1;
        }
    }
    let elapsed = started.elapsed();

    let divisor = done.max(1) as f64;
    let average = |nanos: u64| nanos as f64 * 1.0e-9 / divisor;
    let stats = WorldGenStats {
        chunks: done as u64,
        chunk_seconds: average(totals.total_nanos),
        tint_seconds: average(totals.tint_nanos),
        environment_seconds: average(totals.environment_nanos),
        blocks_seconds: average(totals.blocks_nanos),
        caves_seconds: average(totals.caves_nanos),
        prefabs_seconds: average(totals.prefabs_nanos),
        water_seconds: average(totals.water_nanos),
        ..Default::default()
    };
    let report = json!({
        "workers": workers,
        "chunks": done,
        "wall_seconds": elapsed.as_secs_f64(),
        "chunks_per_second": done as f64 / elapsed.as_secs_f64().max(f64::MIN_POSITIVE),
        "avg_seconds": {
            "total": stats.chunk_seconds,
            "tint": stats.tint_seconds,
            "environment": stats.environment_seconds,
            "blocks": stats.blocks_seconds,
            "caves": stats.caves_seconds,
            "prefabs": stats.prefabs_seconds,
            "water": stats.water_seconds,
        }
    });
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    Ok(())
}

// ---------------------------------------------------------------------------
// registries
// ---------------------------------------------------------------------------

#[derive(Args)]
struct RegistriesArgs {
    /// The snapshot to inspect (the `registries.json` schema).
    #[arg(long)]
    path: PathBuf,
    /// A second snapshot to compare against (e.g.
    /// `testdata/golden/registries.json`). Id swaps are reported but do not
    /// fail: the vanilla asset pipeline assigns sibling ids in
    /// decode-scheduling order. Name-set or block/fluid metadata differences
    /// do fail.
    #[arg(long)]
    compare: Option<PathBuf>,
}

fn run_registries(args: &RegistriesArgs) -> Result<(), String> {
    let registries = load_registries(&args.path)?;
    let (blocks, fluids, environments) = count_registries(&registries);
    println!(
        "{}: {blocks} blocks, {fluids} fluids, {environments} environments",
        args.path.display()
    );

    if let Some(compare_path) = &args.compare {
        let reference = load_registries(compare_path)?;
        let (ref_blocks, ref_fluids, ref_environments) = count_registries(&reference);
        println!(
            "{}: {ref_blocks} blocks, {ref_fluids} fluids, {ref_environments} environments",
            compare_path.display()
        );
        let structural = compare_registries(&registries, &reference, compare_path);
        if structural {
            return Err("the snapshots differ structurally (see above)".to_string());
        }
        println!("structurally identical (names and block/fluid metadata match)");
    }
    Ok(())
}

fn load_registries(path: &Path) -> Result<Registries, String> {
    Registries::load_from(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn count_registries(registries: &Registries) -> (usize, usize, usize) {
    let blocks = registries.blocks.assets().iter().flatten().count();
    let fluids = (0..registries.fluids.len() as i32)
        .filter(|index| registries.fluids.name(*index).is_some())
        .count();
    let environments = registries
        .environments
        .names()
        .iter()
        .filter(|n| !n.is_empty())
        .count();
    (blocks, fluids, environments)
}

/// Compares two snapshots by name. Returns `true` when the name sets or the
/// observable block/fluid metadata differ (id swaps alone are not structural).
fn compare_registries(left: &Registries, right: &Registries, right_path: &Path) -> bool {
    let mut structural = false;

    // --- blocks ----------------------------------------------------------
    let left_blocks: std::collections::HashMap<
        &str,
        (i32, &worldgen_model::registry::BlockTypeInfo),
    > = (0..left.blocks.len() as i32)
        .filter_map(|index| {
            left.blocks
                .name(index)
                .map(|name| (name, (index, left.blocks.get(index).unwrap())))
        })
        .collect();
    let right_blocks: std::collections::HashMap<
        &str,
        (i32, &worldgen_model::registry::BlockTypeInfo),
    > = (0..right.blocks.len() as i32)
        .filter_map(|index| {
            right
                .blocks
                .name(index)
                .map(|name| (name, (index, right.blocks.get(index).unwrap())))
        })
        .collect();

    let mut missing = 0usize;
    let mut extra = 0usize;
    let mut id_swaps = 0usize;
    let mut metadata = 0usize;
    for (name, (left_index, left_info)) in &left_blocks {
        match right_blocks.get(name) {
            None => {
                extra += 1;
                if extra <= 10 {
                    println!("only in the first snapshot: block '{name}' (id {left_index})");
                }
            }
            Some((right_index, right_info)) => {
                if left_index != right_index {
                    id_swaps += 1;
                }
                if left_info != right_info {
                    metadata += 1;
                    if metadata <= 10 {
                        println!(
                            "block metadata differs: '{name}' (first: {left_info:?}, {}: {right_info:?})",
                            right_path.display()
                        );
                    }
                }
            }
        }
    }
    for name in right_blocks.keys() {
        if !left_blocks.contains_key(name) {
            missing += 1;
            if missing <= 10 {
                println!("only in {}: block '{name}'", right_path.display());
            }
        }
    }
    println!(
        "blocks: {id_swaps} id swaps, {metadata} metadata differences, {extra} only in the first file, {missing} only in {}",
        right_path.display()
    );
    // Extra blocks in the first snapshot are fine (mods); missing ones mean a
    // different block set.
    structural |= metadata > 0 || missing > 0;

    // --- fluids ----------------------------------------------------------
    let left_fluids: std::collections::HashMap<&str, (i32, i8)> = (0..left.fluids.len() as i32)
        .filter_map(|index| {
            left.fluids
                .name(index)
                .map(|name| (name, (index, left.fluids.get_max_fluid_level(index))))
        })
        .collect();
    let right_fluids: std::collections::HashMap<&str, (i32, i8)> = (0..right.fluids.len() as i32)
        .filter_map(|index| {
            right
                .fluids
                .name(index)
                .map(|name| (name, (index, right.fluids.get_max_fluid_level(index))))
        })
        .collect();
    let mut fluid_swaps = 0usize;
    let mut fluid_metadata = 0usize;
    let mut fluid_missing = 0usize;
    let mut fluid_extra = 0usize;
    for (name, (left_index, left_level)) in &left_fluids {
        match right_fluids.get(name) {
            None => {
                fluid_extra += 1;
                println!("only in the first snapshot: fluid '{name}'");
            }
            Some((right_index, right_level)) => {
                if left_index != right_index {
                    fluid_swaps += 1;
                }
                if left_level != right_level {
                    fluid_metadata += 1;
                    println!(
                        "fluid '{name}': maxFluidLevel {left_level} vs {right_level} ({})",
                        right_path.display()
                    );
                }
            }
        }
    }
    for name in right_fluids.keys() {
        if !left_fluids.contains_key(name) {
            fluid_missing += 1;
            println!("only in {}: fluid '{name}'", right_path.display());
        }
    }
    println!(
        "fluids: {fluid_swaps} id swaps, {fluid_metadata} max-level differences, {fluid_extra} only in the first snapshot, {fluid_missing} only in {}",
        right_path.display()
    );
    structural |= fluid_metadata > 0 || fluid_missing > 0;

    // --- environments ----------------------------------------------------
    let left_envs: std::collections::HashMap<&str, i32> = left
        .environments
        .names()
        .iter()
        .enumerate()
        .filter(|(_, name)| !name.is_empty())
        .map(|(index, name)| (name.as_str(), index as i32))
        .collect();
    let right_envs: std::collections::HashMap<&str, i32> = right
        .environments
        .names()
        .iter()
        .enumerate()
        .filter(|(_, name)| !name.is_empty())
        .map(|(index, name)| (name.as_str(), index as i32))
        .collect();
    let mut env_swaps = 0usize;
    let mut env_missing = 0usize;
    let mut env_extra = 0usize;
    for (name, left_index) in &left_envs {
        match right_envs.get(name) {
            None => {
                env_extra += 1;
                println!("only in the first snapshot: environment '{name}'");
            }
            Some(right_index) if left_index != right_index => env_swaps += 1,
            Some(_) => {}
        }
    }
    for name in right_envs.keys() {
        if !left_envs.contains_key(name) {
            env_missing += 1;
            println!("only in {}: environment '{name}'", right_path.display());
        }
    }
    println!(
        "environments: {env_swaps} id swaps, {env_extra} only in the first snapshot, {env_missing} only in {}",
        right_path.display()
    );
    structural |= env_missing > 0;

    structural
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match &cli.command {
        Command::Generate(args) => run_generate(args),
        Command::DumpChunk(args) => run_dump_chunk(args),
        Command::RenderMap(args) => run_render_map(args),
        Command::Validate(args) => run_validate(args),
        Command::Bench(args) => run_bench(args),
        Command::Registries(args) => run_registries(args),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            if !message.is_empty() {
                eprintln!("error: {message}");
            }
            ExitCode::FAILURE
        }
    }
}
