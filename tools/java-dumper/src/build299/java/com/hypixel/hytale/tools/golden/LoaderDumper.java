package com.hypixel.hytale.tools.golden;

import com.hypixel.hytale.blockmask.BlockMask;
import com.hypixel.hytale.builtin.worldgen.assets.WorldGenMembershipView;
import com.hypixel.hytale.builtin.worldgen.assets.biome.CoverAsset;
import com.hypixel.hytale.builtin.worldgen.assets.biome.WorldGenBiomeAsset;
import com.hypixel.hytale.builtin.worldgen.assets.biome.WorldGenLayerAsset;
import com.hypixel.hytale.builtin.worldgen.assets.cave.CaveConfig;
import com.hypixel.hytale.builtin.worldgen.assets.cave.CaveNodeAsset;
import com.hypixel.hytale.builtin.worldgen.assets.cave.CaveTypeAsset;
import com.hypixel.hytale.builtin.worldgen.assets.climate.ClimateMaskAsset;
import com.hypixel.hytale.builtin.worldgen.assets.membership.WorldGenMembershipSnapshot;
import com.hypixel.hytale.builtin.worldgen.assets.noise.NoiseAsset;
import com.hypixel.hytale.builtin.worldgen.assets.prefab.PrefabPatternAsset;
import com.hypixel.hytale.builtin.worldgen.assets.world.WorldGenWorldAsset;
import com.hypixel.hytale.builtin.worldgen.assets.zone.UniquePrefabAsset;
import com.hypixel.hytale.builtin.worldgen.assets.zone.ZoneAsset;
import com.hypixel.hytale.builtin.worldgen.biome.Biome;
import com.hypixel.hytale.builtin.worldgen.biome.CustomBiome;
import com.hypixel.hytale.builtin.worldgen.biome.TileBiome;
import com.hypixel.hytale.builtin.worldgen.chunk.ChunkGenerator;
import com.hypixel.hytale.builtin.worldgen.chunk.MaskProvider;
import com.hypixel.hytale.builtin.worldgen.chunk.ZoneBiomeResult;
import com.hypixel.hytale.builtin.worldgen.climate.ClimateMaskProvider;
import com.hypixel.hytale.builtin.worldgen.cave.CaveGenerator;
import com.hypixel.hytale.builtin.worldgen.cave.CaveType;
import com.hypixel.hytale.builtin.worldgen.zone.Zone;
import com.hypixel.hytale.builtin.worldgen.zone.ZoneGeneratorResult;
import com.hypixel.hytale.builtin.worldgen.zone.ZonePatternGenerator;
import com.hypixel.hytale.builtin.worldgen.zone.ZonePatternProvider;
import com.hypixel.hytale.math.vector.Transform;
import com.hypixel.hytale.server.core.asset.type.environment.config.Environment;

import java.io.IOException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.Predicate;

/**
 * Build-299 world-loader / world-graph dump. Boots the real CoreServer asset
 * pipeline with the twelve {@code Server/WorldGen} stores, captures the
 * membership snapshot, builds the real {@code HytaleAssets} Default generator
 * and records the resolved graph plus deterministic per-seed samples.
 */
final class LoaderDumper {
    static final int[] WORLD_SEEDS = {0, 1, 42, 1234567};
    static final int[][] SAMPLE_COORDS = {
        {0, 0}, {1, 0}, {-1, 1}, {7, 3},
        {-248, -616}, {1664, 1024}, {12345, -54321}, {-100000, 99999}
    };

    private static final Comparator<String> CANONICAL = String.CASE_INSENSITIVE_ORDER;

    private LoaderDumper() {
    }

    static String dumpLoader(Path worldDir, Path repoRoot) throws IOException {
        WorldGenSupport.boot(repoRoot);
        final ChunkGenerator generator = WorldGenSupport.createDefaultGenerator();
        try {
            final WorldGenMembershipSnapshot snapshot = WorldGenMembershipSnapshot.capture();
            final WorldGenWorldAsset worldAsset = snapshot.resolveWorld("Default");
            final JsonWriter w = new JsonWriter();
            w.beginObject();

            w.name("meta");
            w.beginObject();
            w.name("class").value("com.hypixel.hytale.builtin.worldgen.HytaleAssetsWorldGenProvider");
            w.name("format").value("integers/booleans are JSON numbers, doubles are Java Double.toHexString strings, "
                + "floats are Java Float.toHexString strings, asset keys are sorted by canonical key");
            w.name("source").value("build-299 Server/WorldGen asset graph loaded by RegistryDumper + "
                + "WorldGenStoresBootstrap from Assets/Assets.zip; provider HytaleAssets Config \"Default\"");
            w.name("provider").value("HytaleAssets");
            w.name("config").value("Default");
            w.name("seeds").rawArray(joinInts(WORLD_SEEDS));
            w.name("sampleCoords").rawArray(coordPairs(SAMPLE_COORDS));
            w.name("deterministic").value("no timestamps are written; asset keys/memberships/samples are sorted deterministically");
            w.name("javaVersion").value(System.getProperty("java.version"));
            w.endObject();

            final ZonePatternProvider zoneProvider = generator.getZonePatternProvider();
            final MaskProvider maskProvider = zoneProvider.getMaskProvider();

            w.name("providerMetadata");
            w.beginObject();
            w.name("id").value("HytaleAssets");
            w.name("config").value("Default");
            w.name("maskProviderClass").value(maskProvider.getClass().getName());
            w.name("maskKind").value(maskProvider instanceof ClimateMaskProvider ? "ClimateMask" : maskProvider.getClass().getSimpleName());
            if (worldAsset != null) {
                w.name("world");
                w.beginObject();
                w.name("id").value(worldAsset.getId());
                w.name("width").value(worldAsset.getWidth());
                w.name("height").value(worldAsset.getHeight());
                w.name("offsetX").value(worldAsset.getOffsetX());
                w.name("offsetY").value(worldAsset.getOffsetY());
                w.endObject();
            }
            w.name("worldGenProviders");
            w.beginObject();
            w.name("HytaleAssets").value("asset-backed WorldGenWorld provider (Config selects a WorldGenWorld asset; default Default)");
            w.name("Hytale").value("legacy Hytale provider ID mapping Name to Config; same HytaleAssetsWorldGenProvider class");
            w.name("Flat").value("CoreServer flat cubic provider (Tint, Layers)");
            w.name("Void").value("CoreServer void cubic provider (Tint, Environment)");
            w.name("Dummy").value("CoreServer dummy cubic provider (single Unknown block layer)");
            w.name("CubicTest").value("CoreServer cubic section provider (test regions/layers/prefabs)");
            w.endObject();
            w.endObject();

            // --- captured asset graph ------------------------------------
            w.name("statistics");
            writeStatistics(w, snapshot.statistics());

            w.name("assets");
            w.beginObject();
            writeInventory(w, "worlds", snapshot.worlds(), key -> WorldGenWorldAsset.ASSET_MAP.getPath(key) != null);
            writeInventory(w, "zones", snapshot.zones(), key -> ZoneAsset.ASSET_MAP.getPath(key) != null);
            writeInventory(w, "biomes", snapshot.biomes(), key -> WorldGenBiomeAsset.ASSET_MAP.getPath(key) != null);
            writeInventory(w, "caveConfigs", snapshot.caveConfigs(), null);
            writeInventory(w, "caveTypes", snapshot.caveTypes(), key -> CaveTypeAsset.ASSET_MAP.getPath(key) != null);
            writeInventory(w, "caveNodes", snapshot.caveNodes(), key -> CaveNodeAsset.ASSET_MAP.getPath(key) != null);
            writeInventory(w, "noises", snapshot.noises(), key -> NoiseAsset.ASSET_MAP.getPath(key) != null);
            writeInventory(w, "blockMasks", snapshot.blockMasks(), key -> BlockMask.ASSET_MAP.getPath(key) != null);
            writeInventory(w, "prefabPatterns", snapshot.prefabPatterns(), key -> PrefabPatternAsset.ASSET_MAP.getPath(key) != null);
            writeInventory(w, "climateMasks", snapshot.climateMasks(), key -> ClimateMaskAsset.ASSET_MAP.getPath(key) != null);
            writeInventory(w, "covers", snapshot.covers(), key -> CoverAsset.ASSET_MAP.getPath(key) != null);
            writeInventory(w, "uniquePrefabs", snapshot.uniquePrefabs(), key -> UniquePrefabAsset.ASSET_MAP.getPath(key) != null);
            writeInventory(w, "layers", snapshot.layers(), key -> WorldGenLayerAsset.ASSET_MAP.getPath(key) != null);
            w.endObject();

            writeMemberships(w, snapshot);

            // --- built Default generator graph ---------------------------
            w.name("graph");
            w.beginObject();
            w.name("class").value("com.hypixel.hytale.builtin.worldgen.chunk.ChunkGenerator");
            w.name("zoneCount").value(zoneProvider.getZones().length);
            w.name("maxExtent").value(zoneProvider.getMaxExtent());
            w.name("zones");
            w.beginArray();
            for (Zone zone : zoneProvider.getZones()) {
                w.beginObject();
                w.name("id").value(zone.id());
                w.name("name").value(zone.name());
                final var discovery = zone.discoveryConfig();
                w.name("discovery");
                w.beginObject();
                w.name("display").value(discovery.display());
                w.name("zone").value(discovery.zone());
                w.name("major").value(discovery.major());
                w.name("duration").value(WorldGenSupport.hexFloat(discovery.duration()));
                w.name("fadeInDuration").value(WorldGenSupport.hexFloat(discovery.fadeInDuration()));
                w.name("fadeOutDuration").value(WorldGenSupport.hexFloat(discovery.fadeOutDuration()));
                w.endObject();

                w.name("caveTypes");
                final CaveGenerator caveGenerator = zone.caveGenerator();
                if (caveGenerator == null) {
                    w.rawArray("");
                } else {
                    final StringBuilder caveTypes = new StringBuilder();
                    for (int i = 0; i < caveGenerator.getCaveTypes().length; i++) {
                        if (i > 0) caveTypes.append(',');
                        final CaveType caveType = caveGenerator.getCaveTypes()[i];
                        caveTypes.append("{\"name\":").append(JsonWriter.quoteString(caveType.getName()))
                            .append(",\"environment\":").append(caveType.getEnvironment())
                            .append(",\"surfaceLimited\":").append(caveType.isSurfaceLimited())
                            .append(",\"submerge\":").append(caveType.isSubmerge())
                            .append(",\"maximumSize\":").append(JsonWriter.quoteString(WorldGenSupport.hex(caveType.getMaximumSize())))
                            .append('}');
                    }
                    w.rawArray(caveTypes.toString());
                }

                w.name("biomes");
                w.beginArray();
                for (Biome biome : zone.biomePatternGenerator().getBiomes()) {
                    w.beginObject();
                    w.name("id").value(biome.getId());
                    w.name("name").value(biome.getName());
                    w.name("kind").value(biome instanceof CustomBiome ? "CUSTOM" : biome instanceof TileBiome ? "TILE" : "BIOME");
                    w.name("mapColor").value(biome.getMapColor());
                    if (biome instanceof TileBiome tile) {
                        w.name("weight").value(tile.getWeight());
                        w.name("sizeModifier").value(tile.getSizeModifier());
                    }
                    w.endObject();
                }
                w.endArray();
                w.endObject();
            }
            w.endArray();
            w.endObject();

            // --- per-seed runtime samples --------------------------------
            w.name("seeds");
            w.beginObject();
            for (int seed : WORLD_SEEDS) {
                w.name(Integer.toString(seed));
                w.beginObject();
                w.name("seed").value(seed);

                final ZonePatternGenerator seedGenerator = generator.getZonePatternGenerator(seed);
                w.name("uniqueZones").rawArray(describeUniqueZones(seedGenerator.getUniqueZones()));

                w.name("spawnPoints");
                w.beginArray();
                final Transform[] spawnPoints = generator.getSpawnPoints(seed);
                for (Transform transform : spawnPoints) {
                    final var pos = transform.getPosition();
                    final var rot = transform.getRotation();
                    w.beginObject();
                    w.name("x").value(WorldGenSupport.hex(pos.x));
                    w.name("y").value(WorldGenSupport.hex(pos.y));
                    w.name("z").value(WorldGenSupport.hex(pos.z));
                    w.name("yaw").value(WorldGenSupport.hexFloat(rot.y()));
                    w.name("pitch").value(WorldGenSupport.hexFloat(rot.x()));
                    w.name("roll").value(WorldGenSupport.hexFloat(rot.z()));
                    w.endObject();
                }
                w.endArray();

                w.name("uniquePrefabs");
                w.beginArray();
                for (var entry : generator.getUniquePrefabs(seed)) {
                    w.beginObject();
                    w.name("name").value(entry.getName());
                    final var pos = entry.getPosition();
                    w.name("x").value(pos.x);
                    w.name("y").value(pos.y);
                    w.name("z").value(pos.z);
                    w.name("spawnLocation").value(entry.isSpawnLocation());
                    w.name("fitHeightmap").value(entry.isFitHeightmap());
                    w.name("submerge").value(entry.isSubmerge());
                    w.name("lowX").value(entry.getLowBoundX());
                    w.name("lowY").value(entry.getLowBoundY());
                    w.name("lowZ").value(entry.getLowBoundZ());
                    w.name("highX").value(entry.getHighBoundX());
                    w.name("highY").value(entry.getHighBoundY());
                    w.name("highZ").value(entry.getHighBoundZ());
                    w.endObject();
                }
                w.endArray();

                w.name("samples");
                w.beginArray();
                for (int[] coord : SAMPLE_COORDS) {
                    final int x = coord[0];
                    final int z = coord[1];
                    final ZoneBiomeResult result = generator.getZoneBiomeResultAt(seed, x, z);
                    final ZoneGeneratorResult zoneResult = result.getZoneResult();
                    final Zone zone = zoneResult.getZone();
                    final Biome biome = result.getBiome();
                    final int height = generator.getHeight(seed, x, z);
                    final int tint = biome.getTintContainer().getTintColorAt(seed, x, z);
                    final int environmentId = biome.getEnvironmentContainer().getEnvironmentAt(seed, x, z);
                    final Environment environment = Environment.getAssetMap().getAsset(environmentId);
                    w.beginObject();
                    w.name("x").value(x);
                    w.name("z").value(z);
                    w.name("zoneId").value(zone.id());
                    w.name("zoneName").value(zone.name());
                    w.name("borderDistance").value(zoneResult.getBorderDistance());
                    w.name("biomeId").value(biome.getId());
                    w.name("biomeName").value(biome.getName());
                    w.name("biomeKind").value(biome instanceof CustomBiome ? "CUSTOM" : biome instanceof TileBiome ? "TILE" : "BIOME");
                    w.name("height").value(height);
                    w.name("heightmapNoise").value(result.getHeightmapNoise());
                    w.name("heightThresholdContext").value(result.getHeightThresholdContext());
                    w.name("tint").value(tint);
                    w.name("environmentId").value(environmentId);
                    w.name("environmentName").value(environment == null ? null : environment.getId());
                    w.endObject();
                }
                w.endArray();
                w.endObject();
            }
            w.endObject();

            w.endObject();
            return w.toString();
        } catch (Exception e) {
            throw new IOException("Failed to dump build-299 world loader graph", e);
        } finally {
            generator.shutdown();
        }
    }

    private static void writeStatistics(JsonWriter w, WorldGenMembershipSnapshot.Statistics s) {
        w.beginObject();
        w.name("worlds").value(s.worlds());
        w.name("zones").value(s.zones());
        w.name("biomes").value(s.biomes());
        w.name("caveConfigs").value(s.caveConfigs());
        w.name("caveTypes").value(s.caveTypes());
        w.name("caveNodes").value(s.caveNodes());
        w.name("noises").value(s.noises());
        w.name("blockMasks").value(s.blockMasks());
        w.name("prefabPatterns").value(s.prefabPatterns());
        w.name("climateMasks").value(s.climateMasks());
        w.name("covers").value(s.covers());
        w.name("uniquePrefabs").value(s.uniquePrefabs());
        w.name("layers").value(s.layers());
        w.name("coverMemberships").value(s.coverMemberships());
        w.name("prefabMemberships").value(s.prefabMemberships());
        w.name("uniquePrefabMemberships").value(s.uniquePrefabMemberships());
        w.name("layerMemberships").value(s.layerMemberships());
        w.name("zoneMemberships").value(s.zoneMemberships());
        w.name("activeZoneMemberships").value(s.activeZoneMemberships());
        w.name("colorClaims").value(s.colorClaims());
        w.name("uniqueRules").value(s.uniqueRules());
        w.name("biomeMemberships").value(s.biomeMemberships());
        w.name("caveTypeMemberships").value(s.caveTypeMemberships());
        w.name("rootAssetReferences").value(s.rootAssetReferences());
        w.name("assetReferences").value(s.assetReferences());
        w.name("membershipRecords").value(s.membershipRecords());
        w.endObject();
    }

    private static void writeInventory(JsonWriter w, String name, Map<String, ?> assets,
                                       Predicate<String> rootFilter) {
        w.name(name);
        w.beginObject();
        final List<String> keys = new ArrayList<>(assets.keySet());
        keys.sort(CANONICAL);
        if (rootFilter != null) keys.removeIf(key -> !rootFilter.test(key));
        w.name("count").value(keys.size());
        w.name("effectiveCount").value(assets.size());
        w.name("keys");
        w.beginArray();
        for (String key : keys) w.value(key);
        w.endArray();
        w.endObject();
    }

    private static void writeMemberships(JsonWriter w, WorldGenMembershipSnapshot snapshot) throws Exception {
        w.name("memberships");
        w.beginObject();

        final Map<String, List<WorldGenMembershipView.ZoneWorldMembership>> zoneMemberships =
            snapshot.zoneMembershipsByWorld();
        w.name("worlds");
        w.beginObject();
        for (String worldKey : sorted(zoneMemberships.keySet())) {
            w.name(worldKey);
            w.beginObject();
            w.name("zones");
            w.beginArray();
            for (var zone : zoneMemberships.get(worldKey)) {
                w.beginObject();
                w.name("zoneKey").value(zone.zoneKey());
                w.name("pinned").value(zone.pinned());
                w.name("dormant").value(zone.dormant());
                w.name("convertedOrder").value(zone.convertedOrder());
                w.name("sourceIndex").value(zone.sourceIndex());
                w.name("colors");
                w.beginArray();
                for (var claim : zone.colors()) {
                    w.beginObject();
                    w.name("color").value(claim.color());
                    w.name("rgb").value(claim.rgb());
                    w.name("pinned").value(claim.pinned());
                    w.name("convertedRank").value(claim.convertedRank());
                    w.name("sourceIndex").value(claim.sourceIndex());
                    w.endObject();
                }
                w.endArray();
                w.name("uniqueRules");
                w.beginArray();
                for (var rule : zone.uniqueRules()) {
                    w.beginObject();
                    w.name("color").value(rule.color());
                    w.name("rgb").value(rule.rgb());
                    w.name("parentColors");
                    w.beginArray();
                    for (String color : rule.parentColors()) w.value(color);
                    w.endArray();
                    w.name("parentRgbs");
                    w.beginArray();
                    for (Integer rgb : rule.parentRgbs()) w.value(rgb);
                    w.endArray();
                    w.name("radius").value(rule.radius());
                    w.name("padding").value(rule.padding());
                    w.name("pinned").value(rule.pinned());
                    w.name("convertedRank").value(rule.convertedRank());
                    w.name("sourceIndex").value(rule.sourceIndex());
                    w.endObject();
                }
                w.endArray();
                w.endObject();
            }
            w.endArray();
            w.endObject();
        }
        w.endObject();

        final Map<String, WorldGenMembershipView.BiomeCollection> biomeMemberships =
            snapshot.biomeMembershipsByZone();
        w.name("zones");
        w.beginObject();
        for (String zoneKey : sorted(biomeMemberships.keySet())) {
            final var collection = biomeMemberships.get(zoneKey);
            w.name(zoneKey);
            w.beginObject();
            w.name("tile");
            writeBiomeOccurrences(w, collection.tile());
            w.name("custom");
            writeBiomeOccurrences(w, collection.custom());
            w.endObject();
        }
        w.endObject();

        final Map<String, List<WorldGenMembershipView.CaveTypeOccurrence>> caveMemberships =
            snapshot.caveTypeMembershipsByConfig();
        w.name("caveConfigs");
        w.beginObject();
        for (String caveConfigKey : sorted(caveMemberships.keySet())) {
            w.name(caveConfigKey);
            w.beginArray();
            for (var occurrence : caveMemberships.get(caveConfigKey)) {
                w.beginObject();
                w.name("caveTypeKey").value(occurrence.caveTypeKey());
                w.name("pinned").value(occurrence.pinned());
                w.name("convertedOrder").value(occurrence.convertedOrder());
                w.name("membershipRank").value(occurrence.membershipRank());
                w.endObject();
            }
            w.endArray();
        }
        w.endObject();

        w.name("placementCounts");
        w.beginObject();
        final Map<String, java.util.List<WorldGenMembershipView.PlacementOccurrence<com.hypixel.hytale.builtin.worldgen.assets.biome.CoverBiomeMembership>>> coversByBiome =
            snapshot.coverMembershipsByBiome();
        w.name("coversByBiome");
        w.beginObject();
        for (String key : sorted(coversByBiome.keySet())) w.name(key).value(coversByBiome.get(key).size());
        w.endObject();
        final Map<String, java.util.List<WorldGenMembershipView.PlacementOccurrence<com.hypixel.hytale.builtin.worldgen.assets.prefab.PrefabBiomeMembership>>> prefabsByBiome =
            snapshot.prefabMembershipsByBiome();
        w.name("prefabPatternsByBiome");
        w.beginObject();
        for (String key : sorted(prefabsByBiome.keySet())) w.name(key).value(prefabsByBiome.get(key).size());
        w.endObject();
        final Map<String, java.util.List<WorldGenMembershipView.PlacementOccurrence<com.hypixel.hytale.builtin.worldgen.assets.zone.UniquePrefabZoneMembership>>> uniqueByZone =
            snapshot.uniquePrefabMembershipsByZone();
        w.name("uniquePrefabsByZone");
        w.beginObject();
        for (String key : sorted(uniqueByZone.keySet())) w.name(key).value(uniqueByZone.get(key).size());
        w.endObject();
        w.name("layersByBiome");
        w.beginObject();
        final Map<String, WorldGenMembershipView.LayerCollection> layers = snapshot.layerMembershipsByBiome();
        for (String biomeKey : sorted(layers.keySet())) {
            final var collection = layers.get(biomeKey);
            w.name(biomeKey);
            w.beginObject();
            w.name("static").value(collection.staticLayers().size());
            w.name("dynamic").value(collection.dynamicLayers().size());
            w.endObject();
        }
        w.endObject();
        w.endObject();

        w.endObject();
    }

    private static void writeBiomeOccurrences(JsonWriter w, List<WorldGenMembershipView.BiomeOccurrence> occurrences) {
        w.beginArray();
        for (var occurrence : occurrences) {
            w.beginObject();
            w.name("biomeKey").value(occurrence.biomeKey());
            w.name("seedName").value(occurrence.biome().getSeedName());
            w.name("pinned").value(occurrence.pinned());
            w.name("convertedOrder").value(occurrence.convertedOrder());
            w.name("membershipRank").value(occurrence.membershipRank());
            w.endObject();
        }
        w.endArray();
    }

    private static String describeUniqueZones(Zone.Unique[] uniqueZones) {
        final StringBuilder out = new StringBuilder();
        for (int i = 0; i < uniqueZones.length; i++) {
            if (i > 0) out.append(',');
            final Zone.Unique unique = uniqueZones[i];
            final var pos = unique.getPosition();
            out.append("{\"zoneId\":").append(unique.zone().id());
            out.append(",\"zoneName\":").append(JsonWriter.quoteString(unique.zone().name()));
            out.append(",\"x\":").append(pos.x).append(",\"z\":").append(pos.y).append('}');
        }
        return out.toString();
    }

    private static List<String> sorted(Set<String> keys) {
        final List<String> list = new ArrayList<>(keys);
        list.sort(CANONICAL);
        return list;
    }

    private static String joinInts(int[] values) {
        final StringBuilder sb = new StringBuilder();
        for (int i = 0; i < values.length; i++) {
            if (i > 0) sb.append(',');
            sb.append(values[i]);
        }
        return sb.toString();
    }

    private static String coordPairs(int[][] pairs) {
        final StringBuilder sb = new StringBuilder();
        for (int i = 0; i < pairs.length; i++) {
            if (i > 0) sb.append(',');
            sb.append('[').append(pairs[i][0]).append(',').append(pairs[i][1]).append(']');
        }
        return sb.toString();
    }
}
