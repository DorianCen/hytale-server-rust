//! Build-299 synthetic cubic providers: Flat, Void, Dummy and CubicTest.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use hytale_world::chunk::column::{
    ChunkColumn, NO_HEIGHT, SECTION_COMPONENT_BLOCK, SECTION_COMPONENT_ENVIRONMENT,
    SECTION_COMPONENT_FLUID,
};
use hytale_world::chunk::generation::{
    ColumnHolder, CubicWorldGen, GenerationContext, SectionHolder, WorkItem,
};
use hytale_world::chunk::providers::{
    generate_column_with_sections, CubicTestWorldGenProvider, CubicWorldGenExt,
    DummyWorldGenProvider, FlatLayer, FlatWorldGenProvider, VoidWorldGenProvider,
    DEFAULT_TINT_ARGB, UNKNOWN_BLOCK_ID,
};
use hytale_world::chunk::section::BlockSection;
use hytale_world::player_data::Position;
use hytale_world::spawn::SpawnProvider;
use hytale_world::world_config::WorldUuid;
use worldgen_hytale::world_gen_provider_config::{
    CubicTestWorldGenProviderConfig, FlatLayerConfig, FlatWorldGenProviderConfig,
    VoidWorldGenProviderConfig,
};
use worldgen_model::registry::Registries;

fn registries() -> &'static Registries {
    static REGISTRIES: OnceLock<Registries> = OnceLock::new();
    REGISTRIES.get_or_init(Registries::load)
}

fn block_id(name: &str) -> i32 {
    registries()
        .blocks
        .index_of(name)
        .unwrap_or_else(|| panic!("missing block {name}"))
}

fn cubic_config() -> CubicTestWorldGenProviderConfig {
    CubicTestWorldGenProviderConfig {
        environment: Some("Default".to_string()),
        fill_block_type: Some("Rock_Stone".to_string()),
        spawn_block_type: Some("Soil_Grass".to_string()),
        hills_block_type: Some("Rock_Sandstone".to_string()),
        default_block_type: Some("Rock_Chalk".to_string()),
        islands_ground_block_type: Some("Soil_Mud".to_string()),
        islands_block_type: Some("Rock_Gem_Emerald".to_string()),
        canyon_block_type: Some("Rock_Bedrock".to_string()),
        caves_block_type: Some("Rock_Slate".to_string()),
        water_floor_block_type: Some("Debug_Cube".to_string()),
        stairs_block_type: Some("Debug_Test_Block".to_string()),
        tower_block_type: Some("Debug_Model".to_string()),
        tower_accent_block_type: Some("Wood_Oak_Trunk".to_string()),
        water_fluid_type: Some("Water_Source".to_string()),
        ..CubicTestWorldGenProviderConfig::default()
    }
}

fn cubic_provider() -> CubicTestWorldGenProvider {
    CubicTestWorldGenProvider::from_config(&cubic_config(), registries()).expect("cubic provider")
}

fn column_index(x: i32, z: i32) -> usize {
    hytale_math::chunk_util::index_column(x, z) as usize
}

fn temp_dir(name: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "hytale-cubic-providers-{}-{nonce}-{name}",
        std::process::id()
    ))
}

fn section_holder(
    generator: &impl CubicWorldGen,
    column: &ChunkColumn,
    chunk_x: i32,
    section_y: i32,
    chunk_z: i32,
) -> SectionHolder {
    let context = GenerationContext::new(column);
    generator
        .generate_section(0, chunk_x, section_y, chunk_z, &context)
        .into_result()
        .expect("section holder")
}

#[test]
fn flat_provider_defaults_layers_environment_and_validation() {
    let parsed =
        FlatWorldGenProvider::from_config(&FlatWorldGenProviderConfig::default(), registries())
            .expect("default flat provider");
    assert_eq!(parsed.tint(), DEFAULT_TINT_ARGB);
    assert_eq!(parsed.surface_top(), 0);
    assert_eq!(parsed.layers().len(), 1);
    assert_eq!(parsed.layers()[0].from, 0);
    assert_eq!(parsed.layers()[0].to, 1);
    assert_eq!(parsed.layers()[0].block_id, block_id("Soil_Grass"));
    assert_eq!(parsed.layers()[0].environment_id, 0);

    let holder = parsed
        .generate_column(42, 0, 0, 0)
        .into_result()
        .expect("flat column holder");
    let mut column = ChunkColumn::new(0, 0);
    holder.apply_to(&mut column);
    for (x, z) in [(0, 0), (7, 19), (31, 31)] {
        assert_eq!(column.tint(x, z), DEFAULT_TINT_ARGB);
    }

    let section0 = column_holder_section(&parsed, &column, 0, 0, 0);
    assert!(section0.newly_generated());
    assert!(section0.pending_spawn());
    assert_eq!(section0.component_mask(), SECTION_COMPONENT_BLOCK);
    let grass = block_id("Soil_Grass");
    for (x, z) in [(0, 0), (13, 27), (31, 31)] {
        assert_eq!(section0.section().block.get_block(x, 0, z), grass);
        assert_eq!(section0.section().block.get_block(x, 1, z), 0);
    }
    let section1 = column_holder_section(&parsed, &column, 0, 1, 0);
    assert_eq!(section1.component_mask(), SECTION_COMPONENT_BLOCK);
    assert_eq!(section1.section().block.get_block(0, 0, 0), 0);

    let tops = parsed.predict_surface_tops(42, 0, 0);
    assert_eq!(tops.len(), 1024);
    assert!(tops.iter().all(|&top| top == 0));

    // Custom layers: negative section, overwrite order, multi-run environment.
    let config = FlatWorldGenProviderConfig {
        tint: Some("#5b9e28".to_string()),
        layers: vec![
            FlatLayerConfig {
                from: -64,
                to: 0,
                block_type: Some("Rock_Stone".to_string()),
                environment: Some("Default".to_string()),
            },
            FlatLayerConfig {
                from: 0,
                to: 1,
                block_type: Some("Soil_Grass".to_string()),
                environment: None,
            },
            FlatLayerConfig {
                from: 1,
                to: 2,
                block_type: None,
                environment: Some("Default".to_string()),
            },
        ],
    };
    let custom = FlatWorldGenProvider::from_config(&config, registries()).expect("custom flat");
    assert_eq!(custom.tint(), 0xFF5B_9E28u32 as i32);
    assert_eq!(custom.surface_top(), 0);

    let context_column = ChunkColumn::new(0, 0);
    let negative = section_holder(&custom, &context_column, 0, -2, 0);
    assert_eq!(
        negative.component_mask(),
        SECTION_COMPONENT_BLOCK | SECTION_COMPONENT_ENVIRONMENT
    );
    assert_eq!(
        negative.section().block.get_block(9, 0, 9),
        block_id("Rock_Stone")
    );
    assert!(negative.section().environment.is_uniform());
    assert_eq!(
        negative.section().environment.uniform_value(),
        Some(registries().environments.index_of("Default").unwrap())
    );

    let mixed = section_holder(&custom, &context_column, 0, 0, 0);
    assert_eq!(
        mixed.component_mask(),
        SECTION_COMPONENT_BLOCK | SECTION_COMPONENT_ENVIRONMENT
    );
    assert!(!mixed.section().environment.is_uniform());
    assert_eq!(mixed.section().environment.get(4, 0, 7), 0);
    assert_eq!(
        mixed.section().environment.get(4, 1, 7),
        registries().environments.index_of("Default").unwrap()
    );
    assert_eq!(mixed.section().environment.get(4, 2, 7), 0);
    assert_eq!(
        mixed.section().block.get_block(4, 0, 7),
        block_id("Soil_Grass")
    );
    assert_eq!(mixed.section().block.get_block(4, 1, 7), 0);

    // Resolved constructor and errors mirror Java WorldGenLoadException text.
    let direct = FlatWorldGenProvider::new(
        0x1122_3344,
        vec![FlatLayer {
            from: 5,
            to: 7,
            block_id: block_id("Rock_Stone"),
            environment_id: 0,
        }],
        registries(),
    )
    .expect("direct flat");
    assert_eq!(direct.surface_top(), 6);

    let unknown_block = FlatWorldGenProviderConfig {
        tint: None,
        layers: vec![FlatLayerConfig {
            from: 0,
            to: 1,
            block_type: Some("No_Such_Block".to_string()),
            environment: None,
        }],
    };
    assert_eq!(
        FlatWorldGenProvider::from_config(&unknown_block, registries())
            .expect_err("unknown block")
            .to_string(),
        "Unknown key! No_Such_Block"
    );
    let unknown_environment = FlatWorldGenProviderConfig {
        tint: None,
        layers: vec![FlatLayerConfig {
            from: 0,
            to: 1,
            block_type: None,
            environment: Some("No_Such_Environment".to_string()),
        }],
    };
    assert_eq!(
        FlatWorldGenProvider::from_config(&unknown_environment, registries())
            .expect_err("unknown environment")
            .to_string(),
        "Unknown key! No_Such_Environment"
    );
    let bad_range = FlatWorldGenProviderConfig {
        tint: None,
        layers: vec![FlatLayerConfig {
            from: 2,
            to: 2,
            block_type: None,
            environment: None,
        }],
    };
    assert!(FlatWorldGenProvider::from_config(&bad_range, registries())
        .expect_err("bad range")
        .to_string()
        .contains("'To' must be greater than 'From'"));

    let rgb = FlatWorldGenProviderConfig {
        tint: Some("rgb(1, 2, 3)".to_string()),
        layers: vec![FlatLayerConfig {
            from: 0,
            to: 1,
            block_type: Some("Soil_Grass".to_string()),
            environment: None,
        }],
    };
    let rgb = FlatWorldGenProvider::from_config(&rgb, registries()).expect("rgb flat");
    assert_eq!(rgb.tint(), 0xFF01_0203u32 as i32);
    let bad_color = FlatWorldGenProviderConfig {
        tint: Some("not-a-color".to_string()),
        layers: vec![FlatLayerConfig {
            from: 0,
            to: 1,
            block_type: None,
            environment: None,
        }],
    };
    assert!(FlatWorldGenProvider::from_config(&bad_color, registries())
        .expect_err("bad color")
        .to_string()
        .contains("Invalid color format"));
}

fn column_holder_section(
    generator: &impl CubicWorldGen,
    column: &ChunkColumn,
    chunk_x: i32,
    section_y: i32,
    chunk_z: i32,
) -> SectionHolder {
    section_holder(generator, column, chunk_x, section_y, chunk_z)
}

#[test]
fn void_provider_tint_default_environment_and_predictions() {
    let default_void =
        VoidWorldGenProvider::from_config(&VoidWorldGenProviderConfig::default(), registries())
            .expect("default void");
    assert_eq!(default_void.tint(), 0);
    assert_eq!(
        default_void.environment_id(),
        registries().environments.index_of("Default").unwrap()
    );

    let holder = default_void
        .generate_column(7, 0, 0, 0)
        .into_result()
        .expect("void column holder");
    let mut column = ChunkColumn::new(0, 0);
    holder.apply_to(&mut column);
    assert_eq!(column.tint(0, 0), 0);
    assert_eq!(column.tint(31, 31), 0);

    for y in [-5, 0, 42] {
        let section = section_holder(&default_void, &column, 0, y, 0);
        assert!(section.newly_generated());
        assert!(section.pending_spawn());
        assert_eq!(
            section.component_mask(),
            SECTION_COMPONENT_BLOCK | SECTION_COMPONENT_ENVIRONMENT
        );
        assert!(section.section().block.is_solid_air());
        assert!(section.section().fluid.is_empty());
        assert!(section.section().environment.is_uniform());
        assert_eq!(
            section.section().environment.uniform_value(),
            Some(registries().environments.index_of("Default").unwrap())
        );
    }

    let tops = default_void.predict_surface_tops(7, 0, 0);
    assert_eq!(tops, vec![NO_HEIGHT; 1024]);

    let custom = VoidWorldGenProvider::from_config(
        &VoidWorldGenProviderConfig {
            tint: Some("rgb(1,2,3)".to_string()),
            environment: Some("Env_Void".to_string()),
        },
        registries(),
    )
    .expect("custom void");
    assert_eq!(custom.tint(), 0xFF01_0203u32 as i32);
    assert_eq!(
        custom.environment_id(),
        registries().environments.index_of("Env_Void").unwrap()
    );
    let section = section_holder(&custom, &column, 0, 0, 0);
    assert_eq!(
        section.section().environment.uniform_value(),
        Some(registries().environments.index_of("Env_Void").unwrap())
    );

    let unknown = VoidWorldGenProvider::from_config(
        &VoidWorldGenProviderConfig {
            tint: None,
            environment: Some("No_Such_Environment".to_string()),
        },
        registries(),
    )
    .expect_err("unknown environment");
    assert_eq!(unknown.to_string(), "Unknown key! No_Such_Environment");

    let unknown_env = VoidWorldGenProvider::new(0x0102_0304, 0);
    let section = section_holder(&unknown_env, &column, 0, 0, 0);
    // Environment id 0 is Environment.UNKNOWN_ID: Java omits the component.
    assert_eq!(section.component_mask(), SECTION_COMPONENT_BLOCK);
}

#[test]
fn dummy_provider_places_unknown_blocks_at_y_zero() {
    let dummy = DummyWorldGenProvider::new();
    let holder = dummy
        .generate_column(1, 0, 0, 0)
        .into_result()
        .expect("dummy column holder");
    let mut column = ChunkColumn::new(0, 0);
    holder.apply_to(&mut column);
    assert_eq!(column.tint(0, 0), 0);
    assert_eq!(column.tint(17, 23), 0);

    let section0 = section_holder(&dummy, &column, 0, 0, 0);
    assert!(section0.newly_generated());
    assert!(section0.pending_spawn());
    assert_eq!(section0.component_mask(), SECTION_COMPONENT_BLOCK);
    for (x, z) in [(0, 0), (11, 29), (31, 31)] {
        assert_eq!(
            section0.section().block.get_block(x, 0, z),
            UNKNOWN_BLOCK_ID
        );
        assert_eq!(section0.section().block.get_block(x, 1, z), 0);
    }
    assert_eq!(UNKNOWN_BLOCK_ID, 1);
    for y in [1, -1, 12] {
        let section = section_holder(&dummy, &column, 0, y, 0);
        assert_eq!(section.component_mask(), SECTION_COMPONENT_BLOCK);
        assert!(section.section().block.is_solid_air());
        assert!(section.newly_generated());
    }

    let tops = dummy.predict_surface_tops(1, 0, 0);
    assert_eq!(tops, vec![0; 1024]);
}

#[test]
fn synthetic_provider_spawn_points_and_default_providers() {
    let flat =
        FlatWorldGenProvider::from_config(&FlatWorldGenProviderConfig::default(), registries())
            .expect("flat");
    let void =
        VoidWorldGenProvider::from_config(&VoidWorldGenProviderConfig::default(), registries())
            .expect("void");
    let dummy = DummyWorldGenProvider::new();
    let cubic = cubic_provider();

    let flat_points = flat.spawn_points(123);
    assert_eq!(flat_points.len(), 1);
    assert_eq!(
        flat_points[0].position,
        Position {
            x: 0.0,
            y: 81.0,
            z: 0.0
        }
    );
    assert_eq!(flat_points[0].rotation.yaw, 0.0);
    assert_eq!(
        flat.default_spawn_provider(123),
        SpawnProvider::FitToHeightMap(Box::new(SpawnProvider::Individual(flat_points)))
    );

    for points in [void.spawn_points(4), dummy.spawn_points(4)] {
        assert_eq!(points.len(), 1);
        assert_eq!(
            points[0].position,
            Position {
                x: 0.0,
                y: 1.0,
                z: 0.0
            }
        );
    }
    assert_eq!(
        void.default_spawn_provider(4),
        SpawnProvider::FitToHeightMap(Box::new(SpawnProvider::Individual(void.spawn_points(4))))
    );
    assert_eq!(
        dummy.default_spawn_provider(4),
        SpawnProvider::FitToHeightMap(Box::new(SpawnProvider::Individual(dummy.spawn_points(4))))
    );

    let cubic_points = cubic.spawn_points(99);
    assert_eq!(cubic_points.len(), 1);
    assert_eq!(
        cubic_points[0].position,
        Position {
            x: 0.5,
            y: 161.0,
            z: 0.5
        }
    );
    let cubic_provider_spawn = cubic.default_spawn_provider(99);
    assert_eq!(
        cubic_provider_spawn,
        SpawnProvider::Individual(cubic_points.clone())
    );
    assert!(!matches!(
        cubic_provider_spawn,
        SpawnProvider::FitToHeightMap(_)
    ));

    let uuid: WorldUuid = "00000000-0000-0000-0000-000000000001"
        .parse()
        .expect("uuid");
    let fitted = flat
        .default_spawn_provider(123)
        .resolve_for(uuid, |_, _| Some(90))
        .expect("fitted spawn");
    assert_eq!(
        fitted.position,
        Position {
            x: 0.0,
            y: 91.0,
            z: 0.0
        }
    );
    let individual = cubic
        .default_spawn_provider(99)
        .resolve_for(uuid, |_, _| Some(500))
        .expect("individual spawn");
    assert_eq!(
        individual.position,
        Position {
            x: 0.5,
            y: 161.0,
            z: 0.5
        }
    );

    // Custom spawn Y is reflected in both points and default provider.
    let mut config = cubic_config();
    config.spawn_y = 240;
    let custom = CubicTestWorldGenProvider::from_config(&config, registries()).expect("custom");
    assert_eq!(custom.spawn_y(), 240);
    assert_eq!(
        custom.spawn_points(0)[0].position,
        Position {
            x: 0.5,
            y: 241.0,
            z: 0.5
        }
    );
}

#[test]
fn cubic_test_config_validation_and_resolution() {
    let base = cubic_config();
    let provider = CubicTestWorldGenProvider::from_config(&base, registries()).expect("valid");
    assert_eq!(provider.tint(), DEFAULT_TINT_ARGB);
    assert_eq!(
        provider.environment_id(),
        registries().environments.index_of("Default").unwrap()
    );
    assert_eq!(provider.spawn_y(), 160);
    assert_eq!(
        provider.water_fluid_level(),
        registries()
            .fluids
            .get_max_fluid_level(registries().fluids.index_of("Water_Source").unwrap())
    );

    let missing_block = |field: &str, config: &mut CubicTestWorldGenProviderConfig| match field {
        "FillBlockType" => config.fill_block_type = None,
        "SpawnBlockType" => config.spawn_block_type = None,
        "HillsBlockType" => config.hills_block_type = None,
        "DefaultBlockType" => config.default_block_type = None,
        "IslandsGroundBlockType" => config.islands_ground_block_type = None,
        "IslandsBlockType" => config.islands_block_type = None,
        "CanyonBlockType" => config.canyon_block_type = None,
        "CavesBlockType" => config.caves_block_type = None,
        "WaterFloorBlockType" => config.water_floor_block_type = None,
        "StairsBlockType" => config.stairs_block_type = None,
        "TowerBlockType" => config.tower_block_type = None,
        "TowerAccentBlockType" => config.tower_accent_block_type = None,
        _ => panic!("unknown field"),
    };
    for field in [
        "FillBlockType",
        "SpawnBlockType",
        "HillsBlockType",
        "DefaultBlockType",
        "IslandsGroundBlockType",
        "IslandsBlockType",
        "CanyonBlockType",
        "CavesBlockType",
        "WaterFloorBlockType",
        "StairsBlockType",
        "TowerBlockType",
        "TowerAccentBlockType",
    ] {
        let mut config = base.clone();
        missing_block(field, &mut config);
        let error = CubicTestWorldGenProvider::from_config(&config, registries())
            .expect_err("missing block field");
        assert_eq!(error.to_string(), format!("{field} must be set."));
    }

    let mut config = base.clone();
    config.fill_block_type = Some("No_Such_Block".to_string());
    assert_eq!(
        CubicTestWorldGenProvider::from_config(&config, registries())
            .expect_err("unknown block")
            .to_string(),
        "Unknown FillBlockType: No_Such_Block"
    );

    let mut config = base.clone();
    config.environment = Some("No_Such_Environment".to_string());
    assert_eq!(
        CubicTestWorldGenProvider::from_config(&config, registries())
            .expect_err("unknown environment")
            .to_string(),
        "Unknown environment: No_Such_Environment"
    );

    let mut config = base.clone();
    config.water_fluid_type = None;
    assert_eq!(
        CubicTestWorldGenProvider::from_config(&config, registries())
            .expect_err("missing fluid")
            .to_string(),
        "WaterFluidType must be set."
    );
    let mut config = base.clone();
    config.water_fluid_type = Some("No_Such_Fluid".to_string());
    assert_eq!(
        CubicTestWorldGenProvider::from_config(&config, registries())
            .expect_err("unknown fluid")
            .to_string(),
        "Unknown WaterFluidType: No_Such_Fluid"
    );

    let mut config = base.clone();
    config.prefab_cell_size = 0;
    assert_eq!(
        CubicTestWorldGenProvider::from_config(&config, registries())
            .expect_err("cell size")
            .to_string(),
        "PrefabCellSize must be positive, got 0"
    );
    let mut config = base.clone();
    config.max_prefab_extent = -1;
    assert_eq!(
        CubicTestWorldGenProvider::from_config(&config, registries())
            .expect_err("extent")
            .to_string(),
        "MaxPrefabExtent must be non-negative, got -1"
    );
    let mut config = base.clone();
    config.prefab_density = 1.5;
    assert!(
        CubicTestWorldGenProvider::from_config(&config, registries())
            .expect_err("density")
            .to_string()
            .contains("PrefabDensity must be in [0, 1]")
    );

    let mut config = base.clone();
    config.prefab_paths = vec!["Test.Prefab".to_string()];
    let error = CubicTestWorldGenProvider::from_config(&config, registries())
        .expect_err("prefab root required");
    assert!(error.to_string().contains("require a prefab root"));
    let error = CubicTestWorldGenProvider::from_config_with_prefab_root(
        &config,
        registries(),
        &PathBuf::from("/definitely/missing/prefabs"),
    )
    .expect_err("missing prefab");
    assert_eq!(error.to_string(), "Failed to load prefab Test.Prefab");

    // Environment None keeps the environment component absent.
    let mut config = base;
    config.environment = None;
    let no_env = CubicTestWorldGenProvider::from_config(&config, registries()).expect("no env");
    assert_eq!(no_env.environment_id(), 0);
    let column = ChunkColumn::new(0, 0);
    let section = section_holder(&no_env, &column, 0, 0, 0);
    assert_eq!(section.component_mask(), SECTION_COMPONENT_BLOCK);

    assert_eq!(
        hytale_world::chunk::providers::parse_color_argb("#abc"),
        Some(0xFFAA_BBCCu32 as i32)
    );
    assert_eq!(
        hytale_world::chunk::providers::parse_color_argb(" #123456 "),
        Some(0xFF12_3456u32 as i32)
    );
    assert_eq!(
        hytale_world::chunk::providers::parse_color_argb("rgb( 91 , 158 , 40 )"),
        Some(DEFAULT_TINT_ARGB)
    );
    assert_eq!(
        hytale_world::chunk::providers::parse_color_argb("rgb(300,0,0)"),
        Some(0xFF2C_0000u32 as i32)
    );
    assert_eq!(
        hytale_world::chunk::providers::parse_color_argb("#12"),
        None
    );
}

#[test]
fn cubic_test_spawn_platform_and_prediction() {
    let provider = cubic_provider();
    let holder = provider
        .generate_column(0, 0, 0, 0)
        .into_result()
        .expect("column holder");
    let mut column = ChunkColumn::new(0, 0);
    holder.apply_to(&mut column);
    assert_eq!(column.tint(0, 0), DEFAULT_TINT_ARGB);
    assert_eq!(column.tint(31, 31), DEFAULT_TINT_ARGB);

    let tops = provider.predict_surface_tops(3, 0, 0);
    assert_eq!(tops.len(), 1024);
    assert!(tops.iter().all(|&top| top == 160));

    let spawn = block_id("Soil_Grass");
    let fill = block_id("Rock_Stone");
    let section5 = section_holder(&provider, &column, 0, 5, 0);
    assert_eq!(
        section5.component_mask(),
        SECTION_COMPONENT_BLOCK | SECTION_COMPONENT_ENVIRONMENT
    );
    assert!(section5.newly_generated());
    assert!(section5.pending_spawn());
    assert_eq!(section5.section().block.get_block(0, 0, 0), spawn);
    assert_eq!(section5.section().block.get_block(31, 1, 31), 0);
    assert_eq!(
        section5.section().environment.uniform_value(),
        Some(registries().environments.index_of("Default").unwrap())
    );

    let section4 = section_holder(&provider, &column, 0, 4, 0);
    assert_eq!(section4.section().block.get_block(5, 31, 9), fill);
    assert_eq!(section4.section().block.get_block(5, 29, 9), fill);
    assert_eq!(section4.section().block.get_block(5, 28, 9), 0);
    let section0 = section_holder(&provider, &column, 0, 0, 0);
    assert!(section0.section().block.is_solid_air());
}

#[test]
fn cubic_test_regions_cover_negative_sections_tower_water_and_caves() {
    let provider = cubic_provider();
    let fill = block_id("Rock_Stone");
    let canyon_block = block_id("Rock_Bedrock");
    let islands_ground = block_id("Soil_Mud");
    let islands_block = block_id("Rock_Gem_Emerald");
    let tower = block_id("Debug_Model");
    let tower_accent = block_id("Wood_Oak_Trunk");
    let water_floor = block_id("Debug_Cube");
    let water_fluid = registries().fluids.index_of("Water_Source").unwrap();
    let water_level = provider.water_fluid_level();
    let caves_block = block_id("Rock_Slate");

    // --- Canyon: deep negative sections, surface at -1024 + hill noise ---
    {
        let (cx, cz) = (-9, 0);
        let tops = provider.predict_surface_tops(1, cx, cz);
        let column = ChunkColumn::new(cx, cz);
        for (lx, lz) in [(0, 0), (17, 9), (31, 31)] {
            let surf = tops[column_index(lx, lz)];
            assert!((-1088..=-960).contains(&surf), "canyon surf {surf}");
            let section_y = surf >> 5;
            let holder = section_holder(&provider, &column, cx, section_y, cz);
            let local_y = surf & 31;
            assert_eq!(
                holder.section().block.get_block(lx, local_y, lz),
                canyon_block
            );
            if local_y > 0 {
                assert_eq!(holder.section().block.get_block(lx, local_y - 1, lz), fill);
            }
            // The crust is 24 blocks thick: just below it is air.
            let crust_bottom = surf - 23;
            let bottom_section = crust_bottom >> 5;
            let bottom_holder = section_holder(&provider, &column, cx, bottom_section, cz);
            let bottom_y = crust_bottom & 31;
            assert_eq!(
                bottom_holder.section().block.get_block(lx, bottom_y, lz),
                fill
            );
            if bottom_y > 0 {
                assert_eq!(
                    bottom_holder
                        .section()
                        .block
                        .get_block(lx, bottom_y - 1, lz),
                    0
                );
            }
        }
        let section = section_holder(&provider, &column, cx, -33, cz);
        assert_eq!(
            section.component_mask(),
            SECTION_COMPONENT_BLOCK | SECTION_COMPONENT_ENVIRONMENT
        );
        let below = section_holder(&provider, &column, cx, -34, cz);
        assert!(below.section().block.is_solid_air());

        // Helper range around the negative surface sections.
        let built = provider
            .generate_cubic_column(1, cx, cz, -34, -32)
            .expect("canyon cubic column");
        assert_eq!(built.section_ys().collect::<Vec<_>>(), vec![-34, -33, -32]);
        assert_eq!(built.tint(0, 0), DEFAULT_TINT_ARGB);
        assert!(built.has_pending_spawn(-33));
        assert_eq!(
            built.section_at(-33).expect("section -33").block,
            section_holder(&provider, &ChunkColumn::new(cx, cz), cx, -33, cz)
                .into_section()
                .block
        );
    }

    // --- Islands: low ground plus floating orbs high overhead ---
    {
        let (cx, cz) = (2, 10);
        let tops = provider.predict_surface_tops(2, cx, cz);
        let column = ChunkColumn::new(cx, cz);
        assert!(tops.contains(&64));
        let (orb_col, orb_top) = tops
            .iter()
            .copied()
            .enumerate()
            .find(|(_, top)| *top > 64)
            .expect("an island orb column");
        let orb_x = (orb_col as i32) & 31;
        let orb_z = (orb_col as i32) >> 5;
        assert!(orb_top >= 512);
        let orb_section = orb_top >> 5;
        let orb_holder = section_holder(&provider, &column, cx, orb_section, cz);
        let orb_y = orb_top & 31;
        assert_eq!(
            orb_holder.section().block.get_block(orb_x, orb_y, orb_z),
            islands_block
        );
        if orb_y < 31 {
            assert_eq!(
                orb_holder
                    .section()
                    .block
                    .get_block(orb_x, orb_y + 1, orb_z),
                0
            );
        }
        // The orb's predicted top equals its generated opaque top.
        let mut rebuilt = ColumnHolder::uniform_tint(DEFAULT_TINT_ARGB).into_column(cx, cz);
        for section_y in 0..=orb_section {
            let holder = section_holder(&provider, &column, cx, section_y, cz);
            holder.install_into(&mut rebuilt, section_y);
        }
        assert_eq!(rebuilt.get_block(orb_x, orb_top, orb_z), islands_block);
        assert_eq!(rebuilt.get_block(orb_x, orb_top + 1, orb_z), 0);

        let ground = section_holder(&provider, &column, cx, 2, cz);
        assert_eq!(ground.section().block.get_block(0, 0, 0), islands_ground);
        assert_eq!(ground.section().block.get_block(0, 1, 0), 0);
        for (lx, lz) in [(0, 0), (orb_x, orb_z)] {
            if tops[column_index(lx, lz)] == 64 {
                assert_eq!(ground.section().block.get_block(lx, 0, lz), islands_ground);
            }
        }
        // Check one non-orb column's low ground.
        let (flat_col, _) = tops
            .iter()
            .copied()
            .enumerate()
            .find(|(_, top)| *top == 64)
            .expect("a low-ground column");
        let flat_x = (flat_col as i32) & 31;
        let flat_z = (flat_col as i32) >> 5;
        assert_eq!(
            ground.section().block.get_block(flat_x, 0, flat_z),
            islands_ground
        );
        assert_eq!(ground.section().block.get_block(flat_x, 1, flat_z), 0);
        assert_eq!(
            section_holder(&provider, &column, cx, 1, cz)
                .section()
                .block
                .get_block(flat_x, 31, flat_z),
            fill
        );
    }

    // --- Tower: hollow walls rise forever, helix alternates two colours ---
    {
        let (cx, cz) = (-16, 16);
        let tops = provider.predict_surface_tops(3, cx, cz);
        let wall_col = column_index(14, 0); // world x = -512 + 14, z = 512
        let interior_col = column_index(0, 0);
        let outside_col = column_index(16, 0);
        assert_eq!(tops[wall_col], NO_HEIGHT);
        assert_eq!(tops[column_index(0, 14)], NO_HEIGHT);
        assert_eq!(tops[interior_col], 128);
        assert_eq!(tops[outside_col], 128);
        assert!(tops.iter().filter(|&&top| top == NO_HEIGHT).count() > 0);

        let column = ChunkColumn::new(cx, cz);
        let high = section_holder(&provider, &column, cx, 10, cz);
        let mut seen_tower = false;
        let mut seen_accent = false;
        for y in 0..32 {
            let id = high.section().block.get_block(14, y, 0);
            assert!(
                id == tower || id == tower_accent,
                "wall block {id} at y {y}"
            );
            seen_tower |= id == tower;
            seen_accent |= id == tower_accent;
        }
        assert!(seen_tower && seen_accent, "helix must expose both colours");
        assert_eq!(high.section().block.get_block(0, 0, 0), 0);
        assert_eq!(high.section().block.get_block(16, 0, 0), 0);

        let ground = section_holder(&provider, &column, cx, 4, cz);
        assert_eq!(ground.section().block.get_block(0, 0, 0), tower);
        assert_eq!(ground.section().block.get_block(0, 1, 0), 0);
        let wall_at_ground = ground.section().block.get_block(14, 1, 0);
        assert!(wall_at_ground == tower || wall_at_ground == tower_accent);
    }

    // --- Water: fluid fills from above the basin floor to WATER_LEVEL ---
    {
        let (cx, cz) = (8, 8);
        let tops = provider.predict_surface_tops(4, cx, cz);
        let surf = tops[0];
        assert!((100..=124).contains(&surf), "water floor {surf}");
        let column = ChunkColumn::new(cx, cz);
        let section_y = surf >> 5;
        let holder = section_holder(&provider, &column, cx, section_y, cz);
        assert_eq!(
            holder.component_mask(),
            SECTION_COMPONENT_BLOCK | SECTION_COMPONENT_FLUID | SECTION_COMPONENT_ENVIRONMENT
        );
        let local_surf = surf & 31;
        assert_eq!(
            holder.section().block.get_block(0, local_surf, 0),
            water_floor
        );
        if local_surf > 0 {
            assert_eq!(holder.section().block.get_block(0, local_surf - 1, 0), fill);
        }
        if local_surf + 1 < 32 {
            assert_eq!(
                holder.section().fluid.get_fluid_id_at(0, local_surf + 1, 0),
                water_fluid
            );
            assert_eq!(
                holder
                    .section()
                    .fluid
                    .get_fluid_level_at(0, local_surf + 1, 0),
                water_level
            );
        }
        assert_eq!(
            holder.section().fluid.get_fluid_id_at(0, 31, 0),
            water_fluid
        );
        let level4 = section_holder(&provider, &column, cx, 4, cz);
        assert_eq!(
            level4.component_mask(),
            SECTION_COMPONENT_BLOCK | SECTION_COMPONENT_FLUID | SECTION_COMPONENT_ENVIRONMENT
        );
        assert_eq!(level4.section().block.get_block(0, 0, 0), 0);
        assert_eq!(level4.section().fluid.get_fluid_id_at(0, 0, 0), water_fluid);
        assert_eq!(
            level4.section().fluid.get_fluid_level_at(0, 0, 0),
            water_level
        );
        assert_eq!(level4.section().fluid.get_fluid_id_at(0, 1, 0), 0);
        let dry = section_holder(&provider, &column, cx, 5, cz);
        assert_eq!(
            dry.component_mask(),
            SECTION_COMPONENT_BLOCK | SECTION_COMPONENT_ENVIRONMENT
        );
        assert!(dry.section().block.is_solid_air());
        assert!(dry.section().fluid.is_empty());
    }

    // --- Caves: rolling surface, top two blocks intact, interior carved ---
    {
        let (cx, cz) = (0, -9);
        let tops = provider.predict_surface_tops(5, cx, cz);
        let surf = tops[0];
        assert!((70..=190).contains(&surf));
        let column = ChunkColumn::new(cx, cz);
        let section_y = surf >> 5;
        let holder = section_holder(&provider, &column, cx, section_y, cz);
        let local_surf = surf & 31;
        assert_eq!(
            holder.section().block.get_block(0, local_surf, 0),
            caves_block
        );
        if local_surf > 0 {
            assert_eq!(holder.section().block.get_block(0, local_surf - 1, 0), fill);
        }
        // Scan the lower sections for carved cells below the intact surface.
        let mut air_below = 0usize;
        let mut solid_below = 0usize;
        for lower_y in [1, 2, 3] {
            let lower = section_holder(&provider, &column, cx, lower_y, cz);
            let start_y = lower_y << 5;
            for lz in 0..32 {
                for lx in 0..32 {
                    let predicted = tops[column_index(lx, lz)];
                    for ly in 0..32 {
                        let world_y = start_y + ly;
                        if world_y >= predicted - 1 || world_y <= predicted - 24 {
                            continue;
                        }
                        let id = lower.section().block.get_block(lx, ly, lz);
                        if id == 0 {
                            air_below += 1;
                        } else if id == fill {
                            solid_below += 1;
                        }
                    }
                }
            }
        }
        assert!(air_below > 0, "caves must carve interior air");
        assert!(solid_below > 0, "caves retain solid fill");
    }

    // --- Staircase: per-chunk steps, prediction is NO_HEIGHT ---
    {
        let (cx, cz) = (-9, -9);
        let tops = provider.predict_surface_tops(6, cx, cz);
        assert!(tops.iter().all(|&top| top == NO_HEIGHT));
        assert_eq!((-9i32).rem_euclid(16), 7, "stair chunk phase sanity");
        let surf = 96 + 24 * (-9i32).rem_euclid(16);
        assert_eq!(surf, 264);
        let column = ChunkColumn::new(cx, cz);
        let section = section_holder(&provider, &column, cx, 8, cz);
        let stairs = block_id("Debug_Test_Block");
        assert_eq!(section.section().block.get_block(0, 8, 0), stairs);
        assert_eq!(section.section().block.get_block(31, 8, 31), stairs);
        assert_eq!(section.section().block.get_block(0, 7, 0), fill);
        assert_eq!(section.section().block.get_block(0, 0, 0), fill);
        assert_eq!(section.section().block.get_block(0, 9, 0), 0);
        let lower = section_holder(&provider, &column, cx, 7, cz);
        // world y 240 is just below the 24-block crust (241..264 solid).
        assert_eq!(lower.section().block.get_block(0, 16, 0), 0);
        assert_eq!(lower.section().block.get_block(0, 17, 0), fill);
    }

    // --- Hills and default rolling terrain ---
    {
        for ((cx, cz), name) in [((8, 0), "Rock_Sandstone"), ((24, 0), "Rock_Chalk")] {
            let tops = provider.predict_surface_tops(7, cx, cz);
            assert!(tops.iter().all(|&top| (60..=200).contains(&top)));
            let surf = tops[0];
            let column = ChunkColumn::new(cx, cz);
            let holder = section_holder(&provider, &column, cx, surf >> 5, cz);
            let local_y = surf & 31;
            assert_eq!(
                holder.section().block.get_block(0, local_y, 0),
                block_id(name)
            );
            if local_y > 0 {
                assert_eq!(holder.section().block.get_block(0, local_y - 1, 0), fill);
            }
            if local_y < 31 {
                assert_eq!(holder.section().block.get_block(0, local_y + 1, 0), 0);
            }
        }
    }
}

#[test]
fn helpers_generate_columns_and_match_per_section_generation() {
    let flat =
        FlatWorldGenProvider::from_config(&FlatWorldGenProviderConfig::default(), registries())
            .expect("flat");
    let void =
        VoidWorldGenProvider::from_config(&VoidWorldGenProviderConfig::default(), registries())
            .expect("void");
    let dummy = DummyWorldGenProvider;
    let cubic = cubic_provider();

    let providers: Vec<(&str, &dyn CubicWorldGen)> = vec![
        ("flat", &flat),
        ("void", &void),
        ("dummy", &dummy),
        ("cubic", &cubic),
    ];
    for (name, provider) in providers {
        let full = provider
            .generate_legacy_column(9, 1, -2)
            .unwrap_or_else(|| panic!("{name} legacy column"));
        assert_eq!(full.x(), 1);
        assert_eq!(full.z(), -2);
        assert!(full.flags().newly_generated);
        assert!(full.flags().needs_saving);
        assert_eq!(
            full.section_ys().collect::<Vec<_>>(),
            (0..10).collect::<Vec<_>>()
        );
        for section_y in 0..10 {
            assert!(full.has_pending_spawn(section_y));
        }

        // Same sections when generated independently through the context seam.
        let mut independent = provider
            .generate_column(9, hytale_math::chunk_util::index_chunk(1, -2), 1, -2)
            .into_result()
            .expect("column holder")
            .into_column(1, -2);
        for section_y in 0..10 {
            let item = {
                let context = GenerationContext::new(&independent);
                provider.generate_section(9, 1, section_y, -2, &context)
            };
            if let Some(holder) = item.into_result() {
                holder.install_into(&mut independent, section_y);
            }
        }
        assert_eq!(full, independent, "{name} helper and per-section differ");
        assert_eq!(full.tint(0, 0), provider_tint(provider, 9, 1, -2));
    }

    // Explicit section list and cancellation/none handling.
    let partial =
        generate_column_with_sections(&cubic, 0, 0, 0, [-1, 5, 20]).expect("explicit sections");
    assert_eq!(partial.section_ys().collect::<Vec<_>>(), vec![-1, 5, 20]);

    struct SparseGen;
    impl CubicWorldGen for SparseGen {
        fn generate_column(
            &self,
            _seed: i32,
            _index: i64,
            _x: i32,
            _z: i32,
        ) -> WorkItem<ColumnHolder> {
            WorkItem::completed(ColumnHolder::uniform_tint(0x1122_3344))
        }

        fn generate_section(
            &self,
            _seed: i32,
            x: i32,
            y: i32,
            z: i32,
            _context: &GenerationContext<'_>,
        ) -> WorkItem<SectionHolder> {
            if y == 2 {
                return WorkItem::none();
            }
            if y == 99 {
                return WorkItem::cancelled();
            }
            let mut block = BlockSection::new();
            block.set_block(x, 0, z, 7, 0, 0).expect("set block");
            WorkItem::completed(
                SectionHolder::from_block_section(block)
                    .with_component_mask(SECTION_COMPONENT_BLOCK)
                    .generated(),
            )
        }
    }

    let sparse = SparseGen;
    let column = sparse
        .generate_legacy_column(0, 0, 0)
        .expect("sparse column");
    assert_eq!(
        column.section_ys().collect::<Vec<_>>(),
        vec![0, 1, 3, 4, 5, 6, 7, 8, 9]
    );
    assert_eq!(column.tint(0, 0), 0x1122_3344);
    assert!(generate_column_with_sections(&sparse, 0, 0, 0, [1, 99]).is_none());
    assert!(
        generate_column_with_sections(&sparse, 0, 0, 0, []).is_some(),
        "empty section range still applies the column holder"
    );
}

fn provider_tint(provider: &dyn CubicWorldGen, seed: i32, chunk_x: i32, chunk_z: i32) -> i32 {
    let holder = provider
        .generate_column(
            seed,
            hytale_math::chunk_util::index_chunk(chunk_x, chunk_z),
            chunk_x,
            chunk_z,
        )
        .into_result()
        .expect("column holder");
    holder.tint().get(0, 0)
}

#[test]
fn cubic_test_prefabs_load_from_assets_root_and_place_deterministically() {
    let root = temp_dir("prefabs");
    let prefab_dir = root.join("Server").join("Prefabs").join("Test");
    std::fs::create_dir_all(&prefab_dir).expect("create prefab dir");
    let prefab_path = prefab_dir.join("Single.prefab.json");
    let json = serde_json::json!({
        "version": 8,
        "blockIdVersion": 1,
        "anchorX": 0,
        "anchorY": 0,
        "anchorZ": 0,
        "blocks": [
            {"x": 0, "y": 0, "z": 0, "name": "Rock_Sandstone"}
        ]
    });
    std::fs::write(
        &prefab_path,
        serde_json::to_vec(&json).expect("serialize prefab"),
    )
    .expect("write prefab");

    let mut config = cubic_config();
    config.prefab_paths = vec!["Test.Single".to_string()];
    config.prefab_cell_size = 32;
    config.max_prefab_extent = 0;
    config.prefab_density = 1.0;

    let provider =
        CubicTestWorldGenProvider::from_config_with_assets_root(&config, registries(), &root)
            .expect("prefab provider");
    let column = ChunkColumn::new(0, 0);
    let first = section_holder(&provider, &column, 0, 0, 0);
    let second = section_holder(&provider, &column, 0, 0, 0);
    assert_eq!(first, second, "prefab placement is deterministic");

    let rock = block_id("Rock_Sandstone");
    let mut placed = Vec::new();
    for y in 0..32 {
        for z in 0..32 {
            for x in 0..32 {
                let id = first.section().block.get_block(x, y, z);
                if id != 0 {
                    placed.push((x, y, z, id));
                }
            }
        }
    }
    assert_eq!(placed.len(), 1, "one prefab block in this section");
    assert_eq!(placed[0].3, rock);
    assert!(
        (0..32).contains(&placed[0].0)
            && (0..32).contains(&placed[0].1)
            && (0..32).contains(&placed[0].2)
    );

    // Loading through an explicit prefab root (not assets root) also works.
    let prefab_root = root.join("Server").join("Prefabs");
    CubicTestWorldGenProvider::from_config_with_prefab_root(&config, registries(), &prefab_root)
        .expect("direct prefab root");

    let mut bad = config.clone();
    bad.prefab_paths = vec!["Test.Missing".to_string()];
    assert_eq!(
        CubicTestWorldGenProvider::from_config_with_assets_root(&bad, registries(), &root)
            .expect_err("missing prefab")
            .to_string(),
        "Failed to load prefab Test.Missing"
    );
    let mut traversal = config;
    traversal.prefab_paths = vec!["../Escape".to_string()];
    assert!(CubicTestWorldGenProvider::from_config_with_assets_root(
        &traversal,
        registries(),
        &root
    )
    .is_err());

    std::fs::remove_dir_all(root).ok();
}
