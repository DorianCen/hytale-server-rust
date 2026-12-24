package com.hypixel.hytale.tools.golden;

import com.hypixel.hytale.assetstore.AssetPack;
import com.hypixel.hytale.common.plugin.PluginManifest;
import com.hypixel.hytale.component.ComponentRegistry;
import com.hypixel.hytale.component.ComponentType;
import com.hypixel.hytale.server.core.entity.UUIDComponent;
import com.hypixel.hytale.server.core.modules.entity.EntityModule;
import com.hypixel.hytale.server.core.modules.entity.component.TransformComponent;
import com.hypixel.hytale.server.core.universe.world.chunk.BlockChunk;
import com.hypixel.hytale.server.core.universe.world.chunk.BlockComponentChunk;
import com.hypixel.hytale.server.core.universe.world.chunk.ChunkColumn;
import com.hypixel.hytale.server.core.universe.world.chunk.EntityChunk;
import com.hypixel.hytale.server.core.universe.world.chunk.WorldChunk;
import com.hypixel.hytale.server.core.universe.world.chunk.environment.EnvironmentChunk;
import com.hypixel.hytale.server.core.universe.world.chunk.heightmap.HeightmapColumn;
import com.hypixel.hytale.server.core.universe.world.chunk.heightmap.IHeightmap;
import com.hypixel.hytale.server.core.universe.world.chunk.section.BlockSection;
import com.hypixel.hytale.server.core.universe.world.chunk.section.ChunkSection;
import com.hypixel.hytale.server.core.universe.world.chunk.section.EnvironmentSection;
import com.hypixel.hytale.server.core.universe.world.chunk.section.FluidSection;
import com.hypixel.hytale.server.core.universe.world.storage.ChunkStore;
import com.hypixel.hytale.server.core.universe.world.storage.EntityStore;
import com.hypixel.hytale.server.core.blocktype.component.BlockPhysics;

import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Method;
import java.nio.file.Path;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;

/**
 * Shared boot for the storage tools: the minimal {@code AssetModule} and
 * {@code LegacyModule} singletons plus the chunk component registrations.
 *
 * <p>The tools do not start a full server; they install the same component ids
 * as {@code LegacyModule.setup()} so the real {@code ChunkStore.REGISTRY} codec
 * can serialize and deserialize chunk holder documents.
 */
final class ChunkStoreBootstrap {

    private static boolean assetModuleStubbed;
    private static boolean legacyModuleStubbed;
    private static ComponentType<EntityStore, UUIDComponent> uuidComponentType;
    private static ComponentType<EntityStore, TransformComponent> transformComponentType;

    private ChunkStoreBootstrap() {
    }

    static void stubAssetModule(Path assetRoot, Path repoRoot) throws Exception {
        if (assetModuleStubbed) {
            return;
        }
        final Class<?> moduleClass = Class.forName("com.hypixel.hytale.server.core.asset.AssetModule");
        final Object module = allocateInstance(moduleClass);
        setStaticField(moduleClass, "instance", module);

        final AssetPack pack = new AssetPack(
            repoRoot.resolve("Assets/Assets.zip"),
            "Assets",
            assetRoot,
            /* fileSystem = */ null,
            /* isImmutable = */ true,
            new PluginManifest(),
            AssetPack.PackSource.CLI);
        final Field packsField = moduleClass.getDeclaredField("assetPacks");
        packsField.setAccessible(true);
        packsField.set(module, new CopyOnWriteArrayList<>(List.of(pack)));

        assetModuleStubbed = true;
    }

    static void registerChunkComponents() throws Exception {
        if (legacyModuleStubbed) {
            return;
        }
        final Class<?> moduleClass = Class.forName("com.hypixel.hytale.server.core.modules.LegacyModule");
        final Object module = allocateInstance(moduleClass);
        setStaticField(moduleClass, "instance", module);

        final ComponentRegistry<ChunkStore> registry = ChunkStore.REGISTRY;
        setField(module, "worldChunkComponentType",
            registry.registerComponent(WorldChunk.class, "WorldChunk", WorldChunk.CODEC));
        setField(module, "blockChunkComponentType",
            registry.registerComponent(BlockChunk.class, "BlockChunk", BlockChunk.CODEC));
        setField(module, "entityChunkComponentType",
            registry.registerComponent(EntityChunk.class, "EntityChunk", EntityChunk.CODEC));
        setField(module, "blockComponentChunkComponentType",
            registry.registerComponent(BlockComponentChunk.class, "BlockComponentChunk", BlockComponentChunk.CODEC));
        setField(module, "environmentChunkComponentType",
            registry.registerComponent(EnvironmentChunk.class, "EnvironmentChunk", EnvironmentChunk.CODEC));
        setField(module, "chunkColumnComponentType",
            registry.registerComponent(ChunkColumn.class, "ChunkColumn", ChunkColumn.CODEC));
        setField(module, "heightmapColumnComponentType",
            registry.registerComponent(HeightmapColumn.class, "HeightmapColumn", HeightmapColumn.CODEC));
        IHeightmap.CODEC.register("Legacy",
            com.hypixel.hytale.server.core.universe.world.chunk.heightmap.LegacyHeightmap.class,
            com.hypixel.hytale.server.core.universe.world.chunk.heightmap.LegacyHeightmap.CODEC);
        IHeightmap.CODEC.register("Tree",
            com.hypixel.hytale.server.core.universe.world.chunk.heightmap.TreeHeightmap.class,
            com.hypixel.hytale.server.core.universe.world.chunk.heightmap.TreeHeightmap.CODEC);
        setField(module, "chunkSectionComponentType",
            registry.registerComponent(ChunkSection.class, "ChunkSection", ChunkSection.CODEC));
        setField(module, "blockSectionComponentType",
            registry.registerComponent(BlockSection.class, "Block", BlockSection.CODEC));
        setField(module, "fluidSectionComponentType",
            registry.registerComponent(FluidSection.class, "Fluid", FluidSection.CODEC));
        setField(module, "environmentSectionComponentType",
            registry.registerComponent(EnvironmentSection.class, "Environment", EnvironmentSection.CODEC));
        setField(module, "blockComponentSectionComponentType",
            registry.registerComponent(
                com.hypixel.hytale.server.core.universe.world.chunk.section.BlockComponentSection.class,
                "BlockComponent",
                com.hypixel.hytale.server.core.universe.world.chunk.section.BlockComponentSection.CODEC));
        setField(module, "entitySectionComponentType",
            registry.registerComponent(
                com.hypixel.hytale.server.core.universe.world.chunk.section.EntitySection.class,
                "Entity",
                com.hypixel.hytale.server.core.universe.world.chunk.section.EntitySection.CODEC));
        registerPendingSpawn(registry, module);

        final Class<?> blockTypeModuleClass =
            Class.forName("com.hypixel.hytale.server.core.blocktype.BlockTypeModule");
        final Object blockTypeModule = allocateInstance(blockTypeModuleClass);
        setStaticField(blockTypeModuleClass, "instance", blockTypeModule);
        setField(blockTypeModule, "blockPhysicsComponentType",
            registry.registerComponent(BlockPhysics.class, "BlockPhysics", BlockPhysics.CODEC));

        legacyModuleStubbed = true;
    }

    /** Register the build-299 {@code PendingSpawn} component when that checkout has it. */
    private static void registerPendingSpawn(ComponentRegistry<ChunkStore> registry, Object module) throws Exception {
        final Class<?> pendingClass;
        try {
            pendingClass = Class.forName(
                "com.hypixel.hytale.server.core.universe.world.chunk.section.PendingSpawnSection");
        } catch (ClassNotFoundException ignored) {
            return;
        }
        final Object codec = pendingClass.getField("CODEC").get(null);
        final Method register = java.util.Arrays.stream(registry.getClass().getMethods())
            .filter(method -> method.getName().equals("registerComponent")
                && method.getParameterCount() == 3
                && method.getParameterTypes()[0] == Class.class
                && method.getParameterTypes()[1] == String.class)
            .findFirst()
            .orElseThrow();
        final Object componentType = register.invoke(registry, pendingClass, "PendingSpawn", codec);
        setField(module, "pendingSpawnSectionComponentType", componentType);
    }

    /** Populate the stubbed {@code EntityModule} component types used by entity holders. */
    static void registerEntityComponents() throws Exception {
        if (uuidComponentType != null) {
            return;
        }
        final Class<?> moduleClass = Class.forName(
            "com.hypixel.hytale.server.core.modules.entity.EntityModule");
        final Object module = allocateInstance(moduleClass);
        setStaticField(moduleClass, "instance", module);
        uuidComponentType = EntityStore.REGISTRY.registerComponent(
            UUIDComponent.class, "UUID", UUIDComponent.CODEC);
        transformComponentType = EntityStore.REGISTRY.registerComponent(
            TransformComponent.class, "Transform", TransformComponent.CODEC);
        setField(module, "uuidComponentType", uuidComponentType);
        setField(module, "transformComponentType", transformComponentType);
    }

    static ComponentType<EntityStore, UUIDComponent> uuidType() {
        if (uuidComponentType == null) {
            throw new IllegalStateException("entity components are not registered");
        }
        return uuidComponentType;
    }

    static ComponentType<EntityStore, TransformComponent> transformType() {
        if (transformComponentType == null) {
            throw new IllegalStateException("entity components are not registered");
        }
        return transformComponentType;
    }

    private static Object allocateInstance(Class<?> clazz) throws Exception {
        final Class<?> unsafeClass = Class.forName("sun.misc.Unsafe");
        final Field theUnsafe = unsafeClass.getDeclaredField("theUnsafe");
        theUnsafe.setAccessible(true);
        final Object unsafe = theUnsafe.get(null);
        final Method allocateInstance = unsafeClass.getMethod("allocateInstance", Class.class);
        return allocateInstance.invoke(unsafe, clazz);
    }

    private static void setStaticField(Class<?> clazz, String name, Object value) throws Exception {
        final Field field = clazz.getDeclaredField(name);
        field.setAccessible(true);
        field.set(null, value);
    }

    private static void setField(Object target, String name, Object value) throws Exception {
        final Field field = target.getClass().getDeclaredField(name);
        field.setAccessible(true);
        field.set(target, value);
    }
}
