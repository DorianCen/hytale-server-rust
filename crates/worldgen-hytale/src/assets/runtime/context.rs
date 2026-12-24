//! Build context shared by the asset-graph runtime builders.

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use worldgen_model::registry::Registries;

use crate::assets::runtime::common::{bad, composition, BuildResult};
use crate::assets::runtime::membership::Memberships;
use crate::assets::runtime::RuntimeBuildOptions;
use crate::assets::world_gen_assets::WorldGenAssets;
use crate::loader::world_gen_prefab_loader::WorldGenPrefabLoader;
use crate::prefab::prefab_store::PrefabStore;
use crate::prefab::prefab_store_root::PrefabStoreRoot;
use crate::prefab::prefab_supplier::WorldGenPrefabSupplier;

pub(crate) struct PrefabRuntime {
    pub store: Rc<PrefabStore>,
    pub loader: Rc<WorldGenPrefabLoader>,
    #[allow(dead_code)]
    pub extracted_root: Option<PathBuf>,
}

impl PrefabRuntime {
    pub fn new(
        assets: &WorldGenAssets,
        registries: &Rc<Registries>,
        options: &RuntimeBuildOptions,
    ) -> BuildResult<Self> {
        let (effective_root, extracted_root) = match &options.assets_root {
            Some(root) => (root.clone(), None),
            None if !assets.pack().is_zip() => (assets.pack().path().to_path_buf(), None),
            None => {
                let sibling_extracted = assets
                    .pack()
                    .path()
                    .parent()
                    .map(|parent| parent.join("extracted"))
                    .filter(|root| root.join("Server").join("Prefabs").is_dir());
                if let Some(root) = sibling_extracted {
                    (root, None)
                } else {
                    let root = extract_zip_prefabs(assets)?;
                    (root.clone(), Some(root))
                }
            }
        };
        let loader = Rc::new(WorldGenPrefabLoader::new(
            PrefabStoreRoot::Assets,
            &effective_root,
            &effective_root,
            Rc::clone(registries),
        ));
        let store = Rc::clone(loader.get_prefab_store());
        Ok(Self {
            store,
            loader,
            extracted_root,
        })
    }

    pub fn resolve(
        &self,
        key: &str,
        asset_type: &'static str,
        asset_key: &str,
    ) -> BuildResult<Vec<WorldGenPrefabSupplier>> {
        let root = self.store.get_root_folder();
        if let Err(error) = PrefabStore::validate_prefab_key(root, key) {
            let message = error
                .split("field 'Prefabs': ")
                .nth(1)
                .unwrap_or("Invalid prefab resource path")
                .to_string();
            return Err(bad(asset_type, asset_key, "Prefabs", message));
        }
        let paths = self.store.resolve(key);
        if paths.is_empty() {
            return Err(bad(
                asset_type,
                asset_key,
                "Prefabs",
                format!("Prefab selection does not exist: {key}"),
            ));
        }
        Ok(paths
            .iter()
            .map(|path| WorldGenPrefabSupplier::new(Rc::clone(&self.store), key, path.clone()))
            .collect())
    }
}

fn extract_zip_prefabs(assets: &WorldGenAssets) -> BuildResult<PathBuf> {
    let pack = assets.pack();
    let mut hasher = DefaultHasher::new();
    pack.path().to_string_lossy().hash(&mut hasher);
    let hash = hasher.finish();
    let base = Path::new("/tmp/opencode");
    let parent = if base.is_dir() {
        base.to_path_buf()
    } else {
        std::env::temp_dir()
    };
    let root = parent.join(format!("hytale-worldgen-prefabs-{hash:016x}"));
    std::fs::create_dir_all(&root).map_err(|error| {
        composition(format!(
            "Could not prepare prefab directory {}: {error}",
            root.display()
        ))
    })?;
    let paths: Vec<String> = assets.prefab_files().to_vec();
    const BATCH: usize = 128;
    for batch in paths.chunks(BATCH) {
        let contents = pack.read_many(batch).map_err(|error| {
            composition(format!(
                "Unable to read prefab files from asset pack: {error}"
            ))
        })?;
        for (path, bytes) in batch.iter().zip(contents) {
            let target = root.join(path);
            if target
                .metadata()
                .is_ok_and(|metadata| metadata.len() == bytes.len() as u64)
            {
                continue;
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|error| {
                    composition(format!(
                        "Could not create prefab directory {}: {error}",
                        parent.display()
                    ))
                })?;
            }
            std::fs::write(&target, bytes).map_err(|error| {
                composition(format!(
                    "Could not extract prefab file {}: {error}",
                    target.display()
                ))
            })?;
        }
    }
    Ok(root)
}

pub(crate) struct RuntimeContext<'a> {
    pub assets: &'a WorldGenAssets,
    pub registries: Rc<Registries>,
    pub prefabs: PrefabRuntime,
    pub memberships: Memberships,
    zone_keys_by_name: HashMap<String, String>,
    biome_ids: HashMap<(String, String), i32>,
    active_zone_keys: HashSet<String>,
    unique_names: RefCell<HashMap<String, i32>>,
}

impl<'a> RuntimeContext<'a> {
    pub fn new(
        assets: &'a WorldGenAssets,
        registries: Rc<Registries>,
        prefabs: PrefabRuntime,
        memberships: Memberships,
    ) -> Self {
        Self {
            assets,
            registries,
            prefabs,
            memberships,
            zone_keys_by_name: HashMap::new(),
            biome_ids: HashMap::new(),
            active_zone_keys: HashSet::new(),
            unique_names: RefCell::new(HashMap::new()),
        }
    }

    pub fn set_world_ids(
        &mut self,
        zone_keys_by_name: HashMap<String, String>,
        biome_ids: HashMap<(String, String), i32>,
        active_zone_keys: HashSet<String>,
    ) {
        self.zone_keys_by_name = zone_keys_by_name;
        self.biome_ids = biome_ids;
        self.active_zone_keys = active_zone_keys;
    }

    pub fn get_unique_name(&self, prefix: &str) -> String {
        let mut names = self.unique_names.borrow_mut();
        let value = names.get(prefix).copied().unwrap_or(0);
        names.insert(prefix.to_string(), value + 1);
        format!("{prefix}{value}")
    }

    pub fn resolve_prefabs(
        &self,
        key: &str,
        asset_type: &'static str,
        asset_key: &str,
    ) -> BuildResult<Vec<WorldGenPrefabSupplier>> {
        self.prefabs.resolve(key, asset_type, asset_key)
    }

    pub fn resolve_category(&self, key: &str) -> BuildResult<()> {
        Err(composition(format!(
            "WG-PREFAB-CATEGORY-UNSUPPORTED: Asset-backed world generation cannot resolve prefab Category '{key}'. Remove Category from the authored WorldGen asset."
        )))
    }

    pub fn biome_id(&self, zone_key: &str, biome_key: &str) -> BuildResult<i32> {
        self.biome_ids
            .get(&(zone_key.to_string(), biome_key.to_string()))
            .copied()
            .ok_or_else(|| {
                bad(
                    "ZoneAsset",
                    zone_key,
                    "BiomeMask",
                    format!("Biome key does not belong to the world: {biome_key}"),
                )
            })
    }

    /// Java `WorldGenWorldAsset.resolveBiomeRule(IdContext, ownerZoneKey,
    /// rule)`.
    pub fn resolve_biome_rule(
        &self,
        owner_zone_key: &str,
        rule: &str,
        asset_type: &'static str,
        asset_key: &str,
    ) -> BuildResult<Vec<i32>> {
        let zone_marker = rule.find('.').map(|index| index as i32).unwrap_or(-1);
        let type_marker = rule.find('#').map(|index| index as i32).unwrap_or(-1);
        let target_zone_key = if zone_marker > 0 {
            let zone_name = &rule[..zone_marker as usize];
            match self.zone_keys_by_name.get(zone_name) {
                Some(key) => key.clone(),
                None => {
                    return Err(bad(
                        asset_type,
                        asset_key,
                        "BiomeMask",
                        format!("Biome rule references an unknown zone: {rule}"),
                    ))
                }
            }
        } else {
            owner_zone_key.to_string()
        };
        if !self.active_zone_keys.contains(&target_zone_key) {
            return Err(bad(
                asset_type,
                asset_key,
                "BiomeMask",
                format!("Biome rule references an inactive zone: {rule}"),
            ));
        }
        let collection = self.memberships.biomes.biomes(&target_zone_key)?;
        let name_start = (zone_marker + 1) as usize;
        let name_end = if type_marker > zone_marker {
            type_marker as usize
        } else {
            rule.len()
        };
        let biome_name = if name_start == name_end {
            "*"
        } else {
            &rule[name_start..name_end]
        };
        let kind = if type_marker < 0 {
            None
        } else {
            Some(&rule[type_marker as usize + 1..])
        };
        let mut values = Vec::new();
        if kind.is_none() || kind == Some("Tile") {
            collect_biome_ids(
                self,
                &target_zone_key,
                &collection.tile,
                biome_name,
                asset_type,
                asset_key,
                &mut values,
            )?;
        }
        if kind.is_none() || kind == Some("Custom") {
            collect_biome_ids(
                self,
                &target_zone_key,
                &collection.custom,
                biome_name,
                asset_type,
                asset_key,
                &mut values,
            )?;
        }
        if let Some(kind) = kind {
            if kind != "Tile" && kind != "Custom" {
                return Err(bad(
                    asset_type,
                    asset_key,
                    "BiomeMask",
                    format!("Biome rule has an invalid type: {rule}"),
                ));
            }
        }
        Ok(values)
    }
}

fn collect_biome_ids(
    ctx: &RuntimeContext<'_>,
    zone_key: &str,
    biomes: &[crate::assets::runtime::membership::BiomeOccurrence],
    name: &str,
    asset_type: &'static str,
    asset_key: &str,
    values: &mut Vec<i32>,
) -> BuildResult<()> {
    for biome in biomes {
        let seed_name = ctx
            .assets
            .biomes
            .get(&biome.biome_key)
            .map(|asset| asset.seed_name.as_str())
            .unwrap_or("");
        if name == "*" || name == seed_name {
            let id = ctx
                .biome_ids
                .get(&(zone_key.to_string(), biome.biome_key.clone()))
                .copied()
                .ok_or_else(|| {
                    bad(
                        asset_type,
                        asset_key,
                        "Biome",
                        format!(
                            "Biome occurrence has no world ID: {zone_key}/{}",
                            biome.biome_key
                        ),
                    )
                })?;
            values.push(id);
        }
    }
    Ok(())
}
