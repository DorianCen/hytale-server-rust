package com.hypixel.hytale.tools.golden;

import com.hypixel.hytale.builtin.worldgen.HytaleAssetsWorldGenProvider;
import com.hypixel.hytale.builtin.worldgen.chunk.ChunkGenerator;
import com.hypixel.hytale.server.core.universe.world.worldgen.GeneratedChunk;
import com.hypixel.hytale.server.core.work.WorkItem;

import java.io.IOException;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.nio.file.Path;

/** Shared build-299 worldgen dumper bootstrap (asset stores + chunk component registry + provider). */
final class WorldGenSupport {
    static final String PROPERTY_REPO_ROOT = "hytale.dumper.repoRoot";

    private WorldGenSupport() {
    }

    static Path repoRoot(Path worldDir) {
        final String property = System.getProperty(PROPERTY_REPO_ROOT);
        if (property != null && !property.isBlank()) {
            return Path.of(property).toAbsolutePath().normalize();
        }
        final Path absoluteWorld = worldDir.toAbsolutePath().normalize();
        // Default invocation: <repo>/testdata/WorldGen -> <repo>.
        final Path parent = absoluteWorld.getParent();
        return parent == null ? absoluteWorld : parent.getParent() == null ? parent : parent.getParent();
    }

    /** Boots the CoreServer asset pipeline and the chunk component registry used by the generator. */
    static Path boot(Path repoRoot) throws IOException {
        RegistryDumper.boot(repoRoot);
        try {
            ChunkStoreBootstrap.stubAssetModule(repoRoot.resolve("Assets/extracted").normalize(), repoRoot);
            ChunkStoreBootstrap.registerChunkComponents();
        } catch (Exception e) {
            throw new IOException("Failed to install the build-299 worldgen bootstrap", e);
        }
        return repoRoot;
    }

    static ChunkGenerator createGenerator(String config) throws IOException {
        try {
            return (ChunkGenerator) new HytaleAssetsWorldGenProvider(config).getGenerator();
        } catch (Exception e) {
            throw new IOException("Failed to build the HytaleAssets WorldGen generator '" + config + "'", e);
        }
    }

    static ChunkGenerator createDefaultGenerator() throws IOException {
        return createGenerator(HytaleAssetsWorldGenProvider.DEFAULT_CONFIG);
    }

    /**
     * Runs a WorkItem on the calling thread without submitting it to the work pool.
     * Used for generators whose public API returns WorkItem (WorkItem.run is protected).
     */
    static <T> T runWorkItem(WorkItem<T> item) throws Exception {
        if (item == null) return null;
        Method run = null;
        for (Class<?> clazz = item.getClass(); clazz != null && run == null; clazz = clazz.getSuperclass()) {
            try {
                run = clazz.getDeclaredMethod("run");
            } catch (NoSuchMethodException ignored) {
                // keep walking
            }
        }
        if (run == null) {
            throw new IllegalStateException("No WorkItem.run method on " + item.getClass().getName());
        }
        run.setAccessible(true);
        try {
            @SuppressWarnings("unchecked")
            final T result = (T) run.invoke(item);
            return result;
        } catch (InvocationTargetException e) {
            final Throwable cause = e.getCause();
            if (cause instanceof Exception exception) throw exception;
            if (cause instanceof Error error) throw error;
            throw e;
        }
    }

    static GeneratedChunk generateChunk(ChunkGenerator generator, int seed, int chunkX, int chunkZ) throws Exception {
        final long index = com.hypixel.hytale.math.util.ChunkUtil.indexChunk(chunkX, chunkZ);
        return runWorkItem(generator.generate(seed, index, chunkX, chunkZ));
    }

    /** Reads a named field through the class hierarchy (used for protected/private debug values). */
    static Object field(Object target, String name) {
        Class<?> clazz = target.getClass();
        while (clazz != null) {
            try {
                final Field field = clazz.getDeclaredField(name);
                field.setAccessible(true);
                return field.get(target);
            } catch (NoSuchFieldException ignored) {
                clazz = clazz.getSuperclass();
            } catch (IllegalAccessException e) {
                throw new IllegalStateException("Cannot read field " + name, e);
            }
        }
        throw new IllegalStateException("No field '" + name + "' on " + target.getClass().getName());
    }

    static String hex(double value) {
        return Double.toHexString(value);
    }

    static String hexFloat(float value) {
        return Float.toHexString(value);
    }
}
