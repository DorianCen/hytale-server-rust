//! Build-299 Java golden parity for generated chunks.
//!
//! Reference: testdata/golden/chunks.json, produced by the build-299
//! ChunkDumper from HytaleAssetsWorldGenProvider("Default"):
//! seeds 0/1/42 x chunks (0,0), (4,-5), (-27,8) through the real asset-graph
//! runtime (9 chunks / 9,216 columns).

use std::path::PathBuf;
use std::rc::Rc;

use serde_json::Value;
use std::collections::HashMap;
use worldgen_hytale::assets::{build_world_generator, WorldGenAssets};
use worldgen_hytale::biome::biome::Biome as _;
use worldgen_hytale::chunk::chunk_generator_execution::ChunkGeneratorExecution;
use worldgen_hytale::chunk::chunk_generator_resource::ChunkGeneratorResource;
use worldgen_model::block_priority::HEIGHT;
use worldgen_model::registry::Registries;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn assets_enabled() -> bool {
    !matches!(
        std::env::var("HYTALE_TEST_ASSETS").as_deref(),
        Ok("0" | "false" | "off")
    )
}

fn java_hex_double(text: &str) -> f64 {
    match text {
        "Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        "NaN" => return f64::NAN,
        _ => {}
    }
    let (negative, body) = text
        .strip_prefix('-')
        .map(|rest| (true, rest))
        .unwrap_or((false, text));
    let body = body.strip_prefix("0x").unwrap_or(body);
    let (mantissa, exponent) = match body.split_once('p') {
        Some((m, e)) => (m, e.parse::<i32>().expect("hex exponent")),
        None => (body, 0),
    };
    let (whole, frac) = match mantissa.split_once('.') {
        Some((w, f)) => (w, f),
        None => (mantissa, ""),
    };
    let mut value = u64::from_str_radix(whole, 16).expect("hex whole") as f64;
    let mut place = 1.0 / 16.0;
    for ch in frac.chars() {
        let digit = ch.to_digit(16).expect("hex digit") as f64;
        value += digit * place;
        place /= 16.0;
    }
    let result = value * 2f64.powi(exponent);
    if negative {
        -result
    } else {
        result
    }
}

fn encode_rust_column(
    execution: &ChunkGeneratorExecution,
    x: i32,
    z: i32,
) -> (Vec<Vec<i64>>, Vec<Vec<i64>>) {
    use worldgen_model::chunk::{block_index, ENVIRONMENT_NOT_SET};
    let chunk = execution.get_chunk();
    let priority = execution.get_priority_chunk();
    let column = ((x & 31) | ((z & 31) << 5)) as usize;
    let mut runs: Vec<Vec<i64>> = Vec::new();
    for y in 0..HEIGHT {
        let v = [
            chunk.get_block(x, y, z) as i64,
            chunk.get_rotation_index(x, y, z) as i64,
            chunk.get_filler(x, y, z) as i64,
            chunk.get_fluid_id(x, y, z) as i64,
            chunk.get_fluid_level(x, y, z) as i64,
            (priority.get(x, y, z) as i32 & 0xFF) as i64,
        ];
        match runs.last_mut() {
            Some(last) if last[2..] == v[..] && last[1] + 1 == y as i64 => {}
            _ => {
                let mut run = vec![y as i64, y as i64];
                run.extend_from_slice(&v);
                runs.push(run);
            }
        }
        if let Some(last) = runs.last_mut() {
            last[1] = y as i64;
        }
    }
    let mut env_runs: Vec<Vec<i64>> = Vec::new();
    for y in 0..HEIGHT {
        let index = block_index(x, y, z) as usize;
        let over = chunk.environment()[index];
        let env = (if over == ENVIRONMENT_NOT_SET {
            chunk.environment_column()[column]
        } else {
            over
        }) as i64;
        match env_runs.last_mut() {
            Some(last) if last[2] == env => {}
            _ => env_runs.push(vec![y as i64, y as i64, env]),
        }
        if let Some(last) = env_runs.last_mut() {
            last[1] = y as i64;
        }
    }
    (runs, env_runs)
}

#[test]
fn default_world_matches_java_golden_chunks() {
    let root = repo_root().join("Assets/extracted");
    let golden_path = repo_root().join("testdata/golden/chunks.json");
    if !assets_enabled() || !root.is_dir() || !golden_path.is_file() {
        eprintln!("the base-game asset pack is not available — the test is skipped");
        return;
    }
    let assets = WorldGenAssets::load(&root).expect("load worldgen stores");
    let registries = Rc::new(Registries::load());
    let built = build_world_generator(&assets, Rc::clone(&registries), "Default")
        .expect("build Default runtime generator");
    let dump: Value =
        serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("read golden"))
            .expect("parse golden");
    let mut palettes: HashMap<&str, HashMap<i32, String>> = HashMap::new();
    for name in ["biomes", "zones", "blocks", "fluids", "environments"] {
        let mut map = HashMap::new();
        for (id, value) in dump["palettes"][name].as_object().expect("palette") {
            map.insert(
                id.parse::<i32>().expect("id"),
                value.as_str().unwrap_or("").to_string(),
            );
        }
        palettes.insert(name, map);
    }
    let chunks = dump["chunks"].as_array().expect("chunks");
    assert_eq!(chunks.len(), 9);
    let mut failures: Vec<String> = Vec::new();
    let mut total_columns = 0usize;
    let mut diff_columns = 0usize;
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    let mut block_priority_hist = std::collections::BTreeMap::<i64, usize>::new();
    let mut block_detail: Vec<String> = Vec::new();
    let mut env_detail: Vec<String> = Vec::new();
    let push_failure = |counts: &mut std::collections::BTreeMap<String, usize>,
                        kind: &str,
                        message: String,
                        failures: &mut Vec<String>| {
        *counts.entry(kind.to_string()).or_default() += 1;
        if failures.len() < 30 {
            failures.push(format!("[{kind}] {message}"));
        }
    };
    for entry in chunks {
        let seed = entry["seed"].as_i64().expect("seed") as i32;
        let chunk_x = entry["x"].as_i64().expect("x") as i32;
        let chunk_z = entry["z"].as_i64().expect("z") as i32;
        let chunk = worldgen_model::chunk::GeneratedChunk::with_coordinates(
            hytale_math::chunk_util::index_chunk(chunk_x, chunk_z),
            chunk_x,
            chunk_z,
        );
        let mut execution = ChunkGeneratorExecution::with_registry(
            seed,
            Rc::clone(&built.generator),
            chunk,
            Rc::clone(&registries),
        );
        let mut resource = ChunkGeneratorResource::new();
        execution.execute(seed, &mut resource);
        let defs = entry["columnDefs"].as_array().expect("defs");
        let cols = entry["cols"].as_array().expect("cols");
        let mut chunk_diffs = 0usize;
        for x in 0..32i32 {
            for z in 0..32i32 {
                total_columns += 1;
                let def_index = cols[((x & 31) | ((z & 31) << 5)) as usize]
                    .as_u64()
                    .expect("col") as usize;
                let def = defs[def_index].as_array().expect("def");
                let mut column_diff = false;
                let golden_tint = def[0].as_i64().expect("tint");
                let rust_tint =
                    execution.get_chunk().tint()[((x & 31) | ((z & 31) << 5)) as usize] as i64;
                if rust_tint != golden_tint {
                    column_diff = true;
                    push_failure(&mut counts, "tint", format!("seed {seed} ({chunk_x},{chunk_z}) ({x},{z}) {rust_tint} != {golden_tint}"), &mut failures);
                }
                let golden_biome_id = def[1].as_i64().expect("biome") as i32;
                let golden_zone_id = def[2].as_i64().expect("zone") as i32;
                let world_x = (chunk_x << 5) | x;
                let world_z = (chunk_z << 5) | z;
                let zbr = built
                    .generator
                    .get_zone_biome_result_at(seed, world_x, world_z);
                let rust_biome = zbr.get_biome().map(|b| b.get_name().to_string());
                let rust_zone = zbr
                    .get_zone_result()
                    .and_then(|r| r.get_zone().map(|z| z.name.clone()));
                let golden_biome = palettes["biomes"].get(&golden_biome_id).cloned();
                let golden_zone = palettes["zones"].get(&golden_zone_id).cloned();
                if rust_biome != golden_biome {
                    column_diff = true;
                    push_failure(&mut counts, "biome", format!("seed {seed} ({chunk_x},{chunk_z}) ({x},{z}) {rust_biome:?} != {golden_biome:?}"), &mut failures);
                }
                if rust_zone != golden_zone {
                    column_diff = true;
                    push_failure(&mut counts, "zone", format!("seed {seed} ({chunk_x},{chunk_z}) ({x},{z}) {rust_zone:?} != {golden_zone:?}"), &mut failures);
                }
                let rust_raw_tint = zbr
                    .get_biome()
                    .map(|b| {
                        b.get_tint_container()
                            .get_tint_color_at(seed, world_x, world_z)
                    })
                    .unwrap_or(0) as i64;
                let golden_raw_tint = def[13].as_i64().expect("raw tint");
                if rust_raw_tint != golden_raw_tint {
                    column_diff = true;
                    push_failure(&mut counts, "raw_tint", format!("seed {seed} ({chunk_x},{chunk_z}) ({x},{z}) {rust_raw_tint} != {golden_raw_tint}"), &mut failures);
                }
                let rust_parent = zbr
                    .get_zone_result()
                    .and_then(|r| r.get_zone())
                    .and_then(|zone| {
                        zone.biome_pattern_generator
                            .get_biome(seed, world_x, world_z)
                    })
                    .map(|b| b.get_name().to_string());
                let golden_parent_id = def[5].as_i64().expect("parent") as i32;
                let golden_parent = palettes["biomes"].get(&golden_parent_id).cloned();
                if rust_parent != golden_parent {
                    column_diff = true;
                    push_failure(&mut counts, "parent", format!("seed {seed} ({chunk_x},{chunk_z}) ({x},{z}) {rust_parent:?} != {golden_parent:?}"), &mut failures);
                }
                let rust_biome_index = zbr.get_zone_result().and_then(|r| r.get_zone()).map(|z| {
                    z.biome_pattern_generator
                        .get_biome_index(seed, world_x, world_z)
                });
                let golden_biome_index = java_hex_double(def[7].as_str().expect("biomeIndex"));
                if let Some(value) = rust_biome_index {
                    if value.to_bits() != golden_biome_index.to_bits() {
                        column_diff = true;
                        push_failure(&mut counts, "biome_index", format!("seed {seed} ({chunk_x},{chunk_z}) ({x},{z}) {value} != {golden_biome_index}"), &mut failures);
                    }
                }
                let rust_cell = zbr.get_zone_result().and_then(|r| r.get_zone()).map(|z| {
                    z.biome_pattern_generator
                        .get_biome_cell(seed, world_x, world_z)
                });
                let golden_cell = (
                    def[8].as_i64().expect("ix") as i32,
                    def[9].as_i64().expect("iy") as i32,
                );
                if let Some(cell) = rust_cell {
                    if cell != golden_cell {
                        column_diff = true;
                        push_failure(&mut counts, "cell", format!("seed {seed} ({chunk_x},{chunk_z}) ({x},{z}) {cell:?} != {golden_cell:?}"), &mut failures);
                    }
                }
                if let Some((_, _, distance, point_x, point_y)) = zbr
                    .get_zone_result()
                    .and_then(|result| result.get_zone())
                    .map(|zone| {
                        zone.biome_pattern_generator
                            .get_biome_point_debug(seed, world_x, world_z)
                    })
                {
                    let golden_distance = def[10].as_f64().expect("distance");
                    let golden_point_x = def[11].as_f64().expect("point x");
                    let golden_point_y = def[12].as_f64().expect("point y");
                    if (distance - golden_distance).abs() > 1e-9 * distance.abs().max(1.0)
                        || (point_x - golden_point_x).abs() > 1e-9 * point_x.abs().max(1.0)
                        || (point_y - golden_point_y).abs() > 1e-9 * point_y.abs().max(1.0)
                    {
                        column_diff = true;
                        push_failure(&mut counts, "point", format!("seed {seed} ({chunk_x},{chunk_z}) ({x},{z}) ({distance},{point_x},{point_y}) != ({golden_distance},{golden_point_x},{golden_point_y})"), &mut failures);
                    }
                }
                let (rust_runs, rust_env) = encode_rust_column(&execution, x, z);
                let golden_env: Vec<Vec<i64>> = def[3]
                    .as_array()
                    .expect("env")
                    .iter()
                    .filter_map(|run| {
                        let run = run.as_array().expect("env run");
                        let min = run[0].as_i64().expect("min");
                        let max = run[1].as_i64().expect("max");
                        (max >= min).then(|| vec![min, max, run[2].as_i64().expect("env")])
                    })
                    .collect();
                if rust_env != golden_env {
                    column_diff = true;
                    push_failure(&mut counts, "env", format!("seed {seed} ({chunk_x},{chunk_z}) ({x},{z}) {rust_env:?} != {golden_env:?}"), &mut failures);
                    if env_detail.len() < 8 {
                        env_detail.push(format!("seed {seed} ({chunk_x},{chunk_z}) ({x},{z}): rust={rust_env:?} golden={golden_env:?}"));
                    }
                }
                let golden_runs: Vec<Vec<i64>> = def[4]
                    .as_array()
                    .expect("blocks")
                    .iter()
                    .map(|run| {
                        run.as_array()
                            .expect("block run")
                            .iter()
                            .map(|v| v.as_i64().expect("v"))
                            .collect()
                    })
                    .collect();
                if rust_runs != golden_runs {
                    column_diff = true;
                    push_failure(
                        &mut counts,
                        "blocks",
                        format!("seed {seed} ({chunk_x},{chunk_z}) ({x},{z}) diff"),
                        &mut failures,
                    );
                    let expand = |runs: &[Vec<i64>]| {
                        let mut states = vec![[0i64; 6]; HEIGHT as usize];
                        for run in runs {
                            let start = run[0].max(0) as usize;
                            let end = run[1].min(HEIGHT as i64 - 1).max(0) as usize;
                            for state in states.iter_mut().take(end + 1).skip(start) {
                                state.copy_from_slice(&run[2..8]);
                            }
                        }
                        states
                    };
                    let rs = expand(&rust_runs);
                    let gs = expand(&golden_runs);
                    let mut first_y = None;
                    let mut diff_ys = 0usize;
                    for y in 0..HEIGHT as usize {
                        if rs[y] != gs[y] {
                            diff_ys += 1;
                            if first_y.is_none() {
                                first_y = Some(y);
                            }
                            let p = rs[y][5] & 0xF;
                            *block_priority_hist.entry(p).or_default() += 1;
                        }
                    }
                    if block_detail.len() < 8 {
                        let y = first_y.unwrap_or(0);
                        let block_name = |blocks: &HashMap<i32, String>, id: i64| {
                            blocks
                                .get(&(id as i32))
                                .cloned()
                                .unwrap_or_else(|| id.to_string())
                        };
                        let fluid_name = |fluids: &HashMap<i32, String>, id: i64| {
                            fluids
                                .get(&(id as i32))
                                .cloned()
                                .unwrap_or_else(|| id.to_string())
                        };
                        block_detail.push(format!(
                            "seed {seed} ({chunk_x},{chunk_z}) ({x},{z}) diff_ys={diff_ys} first_y={y}\n  rust  y={y}: block={} rot={} filler={} fluid={} level={} prio={}\n  golden y={y}: block={} rot={} filler={} fluid={} level={} prio={}\n  rust runs near: {:?}\n  gold runs near: {:?}",
                            block_name(&palettes["blocks"], rs[y][0]), rs[y][1], rs[y][2], fluid_name(&palettes["fluids"], rs[y][3]), rs[y][4], rs[y][5],
                            block_name(&palettes["blocks"], gs[y][0]), gs[y][1], gs[y][2], fluid_name(&palettes["fluids"], gs[y][3]), gs[y][4], gs[y][5],
                            rust_runs.iter().filter(|r| r[1] >= y as i64 - 2 && r[0] <= y as i64 + 2).collect::<Vec<_>>(),
                            golden_runs.iter().filter(|r| r[1] >= y as i64 - 2 && r[0] <= y as i64 + 2).collect::<Vec<_>>()));
                    }
                }
                if column_diff {
                    diff_columns += 1;
                    chunk_diffs += 1;
                }
            }
        }
        eprintln!("chunk seed {seed} ({chunk_x},{chunk_z}): {chunk_diffs} differing columns");
    }
    eprintln!("total {diff_columns}/{total_columns} differing; counts={counts:?}; diff-y priority hist={block_priority_hist:?}");
    for detail in &env_detail {
        eprintln!("ENV {detail}");
    }
    for detail in &block_detail {
        eprintln!("BLOCK {detail}");
    }
    for failure in &failures {
        eprintln!("{failure}");
    }
    assert_eq!(diff_columns, 0);
}
