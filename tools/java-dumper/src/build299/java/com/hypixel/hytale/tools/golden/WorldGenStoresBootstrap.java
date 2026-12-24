package com.hypixel.hytale.tools.golden;

import com.hypixel.hytale.assetstore.AssetRegistry;
import com.hypixel.hytale.assetstore.map.DefaultAssetMap;
import com.hypixel.hytale.blockmask.BlockMask;
import com.hypixel.hytale.builtin.worldgen.assets.biome.CoverAsset;
import com.hypixel.hytale.builtin.worldgen.assets.biome.WorldGenBiomeAsset;
import com.hypixel.hytale.builtin.worldgen.assets.biome.WorldGenLayerAsset;
import com.hypixel.hytale.builtin.worldgen.assets.cave.CaveNodeAsset;
import com.hypixel.hytale.builtin.worldgen.assets.cave.CaveTypeAsset;
import com.hypixel.hytale.builtin.worldgen.assets.climate.ClimateMaskAsset;
import com.hypixel.hytale.builtin.worldgen.assets.noise.NoiseAsset;
import com.hypixel.hytale.builtin.worldgen.assets.prefab.PrefabPatternAsset;
import com.hypixel.hytale.builtin.worldgen.assets.world.WorldGenWorldAsset;
import com.hypixel.hytale.builtin.worldgen.assets.zone.UniquePrefabAsset;
import com.hypixel.hytale.builtin.worldgen.assets.zone.ZoneAsset;
import com.hypixel.hytale.logger.HytaleLogger;
import com.hypixel.hytale.server.core.HytaleServer;
import com.hypixel.hytale.server.core.asset.HytaleAssetStore;
import com.hypixel.hytale.server.core.task.TaskRegistry;
import java.util.concurrent.CopyOnWriteArrayList;

/** Registers the twelve build-299 {@code Server/WorldGen} asset stores for the dumper's RegistryDumper boot. */
public final class WorldGenStoresBootstrap {
    private WorldGenStoresBootstrap() {}

    private static void installTaskRegistry() throws Exception {
        final var serverClass = HytaleServer.class;
        final var instanceField = serverClass.getDeclaredField("instance");
        instanceField.setAccessible(true);
        final Object server = instanceField.get(null);
        final var taskRegistryField = serverClass.getDeclaredField("taskRegistry");
        taskRegistryField.setAccessible(true);
        final var schedulerPool = TaskRegistry.newScheduler(1);
        final var registry = new TaskRegistry(
            new CopyOnWriteArrayList<>(),
            () -> true,
            null,
            HytaleLogger.forEnclosingClass(),
            () -> schedulerPool);
        taskRegistryField.set(server, registry);
    }

    public static void registerStores() throws Exception {
        installTaskRegistry();
        BlockMask.registerCodecs();
        AssetRegistry.register(HytaleAssetStore.builder(BlockMask.class, BlockMask.ASSET_MAP)
            .setCodec(BlockMask.CODEC)
            .setPath("WorldGen/BlockMasks")
            .setExtension(".json")
            .setIdProvider(BlockMask.class)
            .setKeyFunction(BlockMask::getId)
            .build());

        NoiseAsset.registerCodecs();
        AssetRegistry.register(HytaleAssetStore.builder(NoiseAsset.class, NoiseAsset.ASSET_MAP)
            .setCodec(NoiseAsset.CODEC)
            .setPath("WorldGen/Noises")
            .setExtension(".json")
            .setIdProvider(NoiseAsset.class)
            .setKeyFunction(NoiseAsset::getId)
            .build());

        AssetRegistry.register(HytaleAssetStore.builder(ClimateMaskAsset.class, ClimateMaskAsset.ASSET_MAP)
            .setCodec(ClimateMaskAsset.CODEC)
            .setPath("WorldGen/ClimateMasks")
            .setExtension(".json")
            .setIdProvider(ClimateMaskAsset.class)
            .setKeyFunction(ClimateMaskAsset::getId)
            .loadsAfter(NoiseAsset.class)
            .build());

        AssetRegistry.register(HytaleAssetStore.builder(PrefabPatternAsset.class, PrefabPatternAsset.ASSET_MAP)
            .setCodec(PrefabPatternAsset.CODEC)
            .setPath("WorldGen/PrefabPatterns")
            .setExtension(".json")
            .setIdProvider(PrefabPatternAsset.class)
            .setKeyFunction(PrefabPatternAsset::getId)
            .loadsAfter(BlockMask.class)
            .loadsAfter(NoiseAsset.class)
            .build());

        AssetRegistry.register(HytaleAssetStore.builder(CoverAsset.class, CoverAsset.ASSET_MAP)
            .setCodec(CoverAsset.CODEC)
            .setPath("WorldGen/Covers")
            .setExtension(".json")
            .setIdProvider(CoverAsset.class)
            .setKeyFunction(CoverAsset::getId)
            .loadsAfter(NoiseAsset.class)
            .build());

        AssetRegistry.register(HytaleAssetStore.builder(UniquePrefabAsset.class, UniquePrefabAsset.ASSET_MAP)
            .setCodec(UniquePrefabAsset.CODEC)
            .setPath("WorldGen/UniquePrefabs")
            .setExtension(".json")
            .setIdProvider(UniquePrefabAsset.class)
            .setKeyFunction(UniquePrefabAsset::getId)
            .loadsAfter(NoiseAsset.class)
            .build());

        WorldGenLayerAsset.registerCodecs();
        AssetRegistry.register(HytaleAssetStore.builder(WorldGenLayerAsset.class, WorldGenLayerAsset.ASSET_MAP)
            .setCodec(WorldGenLayerAsset.CODEC)
            .setPath("WorldGen/Layers")
            .setExtension(".json")
            .setIdProvider(WorldGenLayerAsset.class)
            .setKeyFunction(WorldGenLayerAsset::getId)
            .loadsAfter(NoiseAsset.class)
            .build());

        WorldGenBiomeAsset.registerCodecs();
        AssetRegistry.register(HytaleAssetStore.builder(WorldGenBiomeAsset.class, WorldGenBiomeAsset.ASSET_MAP)
            .setCodec(WorldGenBiomeAsset.CODEC)
            .setPath("WorldGen/Biomes")
            .setExtension(".json")
            .setIdProvider(WorldGenBiomeAsset.class)
            .setKeyFunction(WorldGenBiomeAsset::getId)
            .loadsAfter(BlockMask.class)
            .loadsAfter(NoiseAsset.class)
            .loadsAfter(PrefabPatternAsset.class)
            .build());

        CaveNodeAsset.registerCodecs();
        AssetRegistry.register(HytaleAssetStore.builder(CaveNodeAsset.class, CaveNodeAsset.ASSET_MAP)
            .setCodec(CaveNodeAsset.CODEC)
            .setPath("WorldGen/CaveNodes")
            .setExtension(".json")
            .setIdProvider(CaveNodeAsset.class)
            .setKeyFunction(CaveNodeAsset::getId)
            .loadsAfter(BlockMask.class)
            .loadsAfter(NoiseAsset.class)
            .build());

        AssetRegistry.register(HytaleAssetStore.builder(CaveTypeAsset.class, CaveTypeAsset.ASSET_MAP)
            .setCodec(CaveTypeAsset.CODEC)
            .setPath("WorldGen/CaveTypes")
            .setExtension(".json")
            .setIdProvider(CaveTypeAsset.class)
            .setKeyFunction(CaveTypeAsset::getId)
            .loadsAfter(BlockMask.class)
            .loadsAfter(NoiseAsset.class)
            .loadsAfter(CaveNodeAsset.class)
            .build());

        AssetRegistry.register(HytaleAssetStore.builder(ZoneAsset.class, ZoneAsset.ASSET_MAP)
            .setCodec(ZoneAsset.CODEC)
            .setPath("WorldGen/Zones")
            .setExtension(".json")
            .setIdProvider(ZoneAsset.class)
            .setKeyFunction(ZoneAsset::getId)
            .loadsAfter(BlockMask.class)
            .loadsAfter(WorldGenBiomeAsset.class)
            .loadsAfter(CaveTypeAsset.class)
            .build());

        AssetRegistry.register(HytaleAssetStore.builder(WorldGenWorldAsset.class, WorldGenWorldAsset.ASSET_MAP)
            .setCodec(WorldGenWorldAsset.CODEC)
            .setPath("WorldGen/Worlds")
            .setExtension(".json")
            .setIdProvider(WorldGenWorldAsset.class)
            .setKeyFunction(WorldGenWorldAsset::getId)
            .loadsAfter(ZoneAsset.class)
            .loadsAfter(ClimateMaskAsset.class)
            .build());

        // Keep DefaultAssetMap import referenced for older javac lint cleanliness.
        @SuppressWarnings("unused")
        Class<?> unused = DefaultAssetMap.class;
    }
}