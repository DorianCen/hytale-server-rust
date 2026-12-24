package com.hypixel.hytale.tools.golden;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.hypixel.hytale.math.util.ChunkUtil;
import com.hypixel.hytale.protocol.CachedPacket;
import com.hypixel.hytale.protocol.ToClientPacket;
import com.hypixel.hytale.protocol.packets.world.SetChunkHeightmap;
import com.hypixel.hytale.server.core.asset.type.environment.config.Environment;
import com.hypixel.hytale.server.core.universe.world.chunk.BlockChunk;
import com.hypixel.hytale.server.core.universe.world.chunk.heightmap.HeightmapColumn;
import com.hypixel.hytale.server.core.universe.world.chunk.heightmap.TreeHeightmap;
import com.hypixel.hytale.server.core.universe.world.chunk.palette.IntBytePalette;
import com.hypixel.hytale.server.core.universe.world.chunk.section.BlockSection;
import com.hypixel.hytale.server.core.universe.world.chunk.section.EnvironmentSection;
import com.hypixel.hytale.server.core.universe.world.chunk.section.FluidSection;

import java.io.IOException;
import java.io.PrintStream;
import java.lang.foreign.MemorySegment;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CompletableFuture;

/**
 * Build-299 chunk-packet oracle.
 *
 * <p>Builds deterministic synthetic chunk states (including negative and
 * above-legacy section Y) and serializes the real CoreServer packet builders
 * with the main chunk grid id ({@code 0}). Every payload is produced by the
 * packet object itself:
 *
 * <pre>{@code
 * byte[] payload = new byte[packet.computeSize()];
 * packet.serialize(MemorySegment.ofArray(payload), 0);
 * }</pre>
 *
 * <p>The manifest carries the exact synthetic state (tint, heightmap, per
 * section blocks/fluids/environments) so the Rust golden test can reconstruct
 * the same runtime column without the old folder-worldgen APIs.
 */
public final class ChunkPacketDumper {
    private static final int MAIN_GRID = 0;
    private static final PrintStream REAL_ERR = System.err;
    private static final Gson GSON = new GsonBuilder().setPrettyPrinting().disableHtmlEscaping().create();

    private ChunkPacketDumper() {
    }

    public static void main(String[] args) {
        try {
            run(args);
        } catch (Throwable t) {
            REAL_ERR.println("ChunkPacketDumper failed:");
            t.printStackTrace(REAL_ERR);
            System.exit(1);
        }
    }

    private static void run(String[] args) throws Exception {
        if (args.length < 1) {
            REAL_ERR.println("usage: ChunkPacketDumper <output-directory> [world-directory] [repo-root]");
            System.exit(2);
        }
        final Path outDir = Path.of(args[0]).toAbsolutePath().normalize();
        final Path repoRoot = args.length >= 3
            ? Path.of(args[2]).toAbsolutePath().normalize()
            : Path.of("").toAbsolutePath().normalize();
        final Path assetRoot = repoRoot.resolve("Assets/extracted").normalize();

        RegistryDumper.boot(repoRoot);
        ChunkStoreBootstrap.stubAssetModule(assetRoot, repoRoot);
        ChunkStoreBootstrap.registerChunkComponents();
        ChunkStoreBootstrap.registerEntityComponents();

        final int defaultEnv = Environment.getAssetMap().getIndex("Default");
        final int altEnv = Environment.getAssetMap().getIndex("Env_Zone1_Plains");
        if (defaultEnv < 0 || altEnv < 0) {
            throw new IOException("Default / Env_Zone1_Plains environment assets are missing");
        }

        Files.createDirectories(outDir);
        removeStalePayloads(outDir);

        final JsonObject root = new JsonObject();
        root.addProperty("seed", 0);
        root.add("meta", meta());

        final JsonArray chunks = new JsonArray();
        chunks.add(dumpChunk(outDir, buildChunk(0, 0, defaultEnv, altEnv)));
        chunks.add(dumpChunk(outDir, buildChunk(4, -5, defaultEnv, altEnv)));
        root.add("chunks", chunks);

        final JsonArray notAtInit = new JsonArray();
        notAtInit.add(notSent("SetChunkTintmap",
            "WorldNotificationHandler.updateChunkTints sends tint updates after changes"));
        notAtInit.add(notSent("SetChunkHeightmap",
            "HeightmapSystems.ReplicateChanges sends heightmap updates after top changes"));
        notAtInit.add(notSent("SetFluids",
            "ChunkSystems.ReplicateChanges sends fluid updates; non-empty sections are captured"));
        root.add("packetsNotSentAtInit", notAtInit);

        Files.writeString(outDir.resolve("manifest.json"), GSON.toJson(root) + "\n", StandardCharsets.UTF_8);
        System.out.printf("ChunkPacketDumper: %d chunks -> %s%n", 2, outDir);
    }

    private static JsonObject meta() {
        JsonObject meta = new JsonObject();
        meta.addProperty("producer", "com.hypixel.hytale.tools.golden.ChunkPacketDumper");
        meta.addProperty("source", "hand-built build-299 chunk sections; synthetic cubic Y/legacy 0..9 coverage");
        meta.addProperty("payload", "exact uncompressed, unframed payload of each real packet object: byte[computeSize()] filled by serialize(MemorySegment, 0)");
        meta.addProperty("packetOrder", "per chunk: SetColumn, SetChunkTintmap, SetChunkHeightmap, then per section (ascending Y): SetChunk, SetChunkEnvironments, SetFluids when non-empty");
        meta.addProperty("sentAtInit", "true for the initial load query systems (SetColumn, SetChunk, SetChunkEnvironments); other captured packet types are marked false");
        meta.addProperty("stateSchema", "tint is 1024 i32 in indexColumn order; heightmap is 1024 i32 Tree topValues; section y is section Y and blocks/fluids/environment overrides use local y 0..31");
        meta.addProperty("deterministic", "fixed coordinates/state; no timestamps and no absolute paths");
        return meta;
    }

    private static final class SectionSpec {
        final int y;
        final BlockSection block = new BlockSection();
        final FluidSection fluid = new FluidSection();
        final EnvironmentSection environment;
        final int uniformEnvironment;
        final JsonArray blocks = new JsonArray();
        final JsonArray fluids = new JsonArray();
        final JsonArray environmentOverrides = new JsonArray();

        SectionSpec(int y, int uniformEnvironment) {
            this.y = y;
            this.uniformEnvironment = uniformEnvironment;
            this.environment = new EnvironmentSection(uniformEnvironment);
        }

        void block(int x, int y, int z, int blockId, int rotation, int filler) {
            if (!block.set(x, y, z, blockId, rotation, filler)) {
                throw new IllegalStateException("block set did not change " + x + "," + y + "," + z);
            }
            JsonArray entry = new JsonArray();
            entry.add(x);
            entry.add(y);
            entry.add(z);
            entry.add(blockId);
            entry.add(rotation);
            entry.add(filler);
            blocks.add(entry);
        }

        void fluid(int x, int y, int z, int fluidId, int level) {
            if (!fluid.setFluid(x, y, z, fluidId, (byte) level)) {
                throw new IllegalStateException("fluid set did not change " + x + "," + y + "," + z);
            }
            JsonArray entry = new JsonArray();
            entry.add(x);
            entry.add(y);
            entry.add(z);
            entry.add(fluidId);
            entry.add(level);
            fluids.add(entry);
        }

        void env(int x, int y, int z, int environmentId) {
            if (!environment.set(x, y, z, environmentId)) {
                throw new IllegalStateException("environment set did not change " + x + "," + y + "," + z);
            }
            JsonArray entry = new JsonArray();
            entry.add(x);
            entry.add(y);
            entry.add(z);
            entry.add(environmentId);
            environmentOverrides.add(entry);
        }

        JsonObject toManifest() {
            JsonObject object = new JsonObject();
            object.addProperty("y", y);
            object.addProperty("uniformEnvironment", uniformEnvironment);
            object.add("blocks", blocks);
            object.add("fluids", fluids);
            object.add("environmentOverrides", environmentOverrides);
            return object;
        }
    }

    private static final class ChunkSpec {
        final int x;
        final int z;
        final IntBytePalette tint = new IntBytePalette();
        final int[] tintTable = new int[ChunkUtil.SIZE_2];
        final int[] heightmap = new int[ChunkUtil.SIZE_2];
        final List<SectionSpec> sections = new ArrayList<>();

        ChunkSpec(int x, int z) {
            this.x = x;
            this.z = z;
            for (int lx = 0; lx < ChunkUtil.SIZE; lx++) {
                for (int lz = 0; lz < ChunkUtil.SIZE; lz++) {
                    int color = 0x102030 + ((lx * 31 + lz * 17) & 0xFF);
                    tint.set(lx, lz, color);
                    tintTable[ChunkUtil.indexColumn(lx, lz)] = tint.get(lx, lz);
                }
            }
            for (int i = 0; i < ChunkUtil.SIZE_2; i++) {
                heightmap[i] = (i * 7 + 11 + x * 3 + z * 5) % 320;
            }
            heightmap[0] = 0;
            heightmap[1023] = 42;
        }

        SectionSpec section(int y, int uniformEnvironment) {
            SectionSpec spec = new SectionSpec(y, uniformEnvironment);
            sections.add(spec);
            return spec;
        }
    }

    private static ChunkSpec buildChunk(int x, int z, int defaultEnv, int altEnv) {
        ChunkSpec chunk = new ChunkSpec(x, z);
        if (x == 0 && z == 0) {
            for (int y = 0; y < ChunkUtil.HEIGHT_SECTIONS; y++) {
                SectionSpec section = chunk.section(y, y == 1 ? altEnv : defaultEnv);
                if (y == 0) {
                    section.block(1, 2, 3, 101, 1, 2);
                    section.block(7, 10, 12, 102, 0, 0);
                    section.fluid(1, 2, 3, 5, 7);
                    section.env(4, 5, 6, altEnv);
                } else if (y == 3) {
                    section.block(2, 3, 4, 103, 2, 5);
                    section.fluid(2, 3, 4, 6, 3);
                } else if (y == 9) {
                    section.block(31, 31, 31, 104, 0, 0);
                } else if (y == 1) {
                    section.env(0, 0, 0, defaultEnv);
                    section.env(3, 4, 5, defaultEnv);
                }
            }
        } else {
            SectionSpec negative = chunk.section(-2, defaultEnv);
            negative.block(1, 5, 2, 201, 1, 3);
            negative.fluid(1, 5, 2, 7, 5);
            negative.env(3, 7, 4, altEnv);

            chunk.section(0, defaultEnv);

            SectionSpec three = chunk.section(3, altEnv);
            three.block(4, 9, 6, 202, 0, 0);

            SectionSpec high = chunk.section(12, defaultEnv);
            high.block(9, 1, 10, 203, 2, 4);
            high.fluid(9, 1, 10, 8, 9);
            high.env(12, 13, 14, altEnv);
        }
        return chunk;
    }

    private static JsonObject dumpChunk(Path outDir, ChunkSpec spec) throws Exception {
        BlockChunk blockChunk = new BlockChunk(spec.tint);
        TreeHeightmap tree = new TreeHeightmap();
        setField(tree, "topValues", spec.heightmap);
        HeightmapColumn heightmap = new HeightmapColumn(tree);
        heightmap.load(spec.x, spec.z);

        final Path chunkDir = outDir.resolve(spec.x + "_" + spec.z);
        Files.createDirectories(chunkDir);

        JsonArray packets = new JsonArray();
        long bytes = 0;

        CachedPacket<?> column = await(invokeColumnPacket(blockChunk, spec.x, spec.z, heightmap));
        bytes += writePacket(chunkDir, "SetColumn", columnXZ(spec.x, spec.z), column, packets, true);

        CachedPacket<?> tints = blockChunk.getCachedTintsPacket(MAIN_GRID, spec.x, spec.z).join();
        bytes += writePacket(chunkDir, "SetChunkTintmap", columnXZ(spec.x, spec.z), tints, packets, false);

        SetChunkHeightmap heightmapPacket = new SetChunkHeightmap(
            MAIN_GRID, spec.x, spec.z, heightmap.serializeToInts());
        bytes += writePacket(chunkDir, "SetChunkHeightmap", columnXZ(spec.x, spec.z), heightmapPacket, packets, false);

        List<SectionSpec> ordered = new ArrayList<>(spec.sections);
        ordered.sort((a, b) -> Integer.compare(a.y, b.y));
        for (SectionSpec section : ordered) {
            CachedPacket<?> setChunk =
                section.block.getCachedChunkPacket(MAIN_GRID, spec.x, section.y, spec.z).join();
            bytes += writePacket(chunkDir, "SetChunk",
                sectionXyz(spec.x, section.y, spec.z), setChunk, packets, true);

            CachedPacket<?> setEnv =
                section.environment.getCachedPacket(MAIN_GRID, spec.x, section.y, spec.z).join();
            bytes += writePacket(chunkDir, "SetChunkEnvironments",
                sectionXyz(spec.x, section.y, spec.z), setEnv, packets, true);

            if (!section.fluid.isEmpty()) {
                section.fluid.load(spec.x, section.y, spec.z);
                CachedPacket<?> setFluids = section.fluid.getCachedPacket(MAIN_GRID).join();
                bytes += writePacket(chunkDir, "SetFluids",
                    sectionXyz(spec.x, section.y, spec.z), setFluids, packets, false);
            }
        }

        JsonObject entry = new JsonObject();
        JsonArray coord = new JsonArray();
        coord.add(spec.x);
        coord.add(spec.z);
        entry.add("chunk", coord);
        JsonObject state = new JsonObject();
        state.add("tint", intArray(spec.tintTable));
        state.add("heightmap", intArray(spec.heightmap));
        JsonArray sections = new JsonArray();
        for (SectionSpec section : spec.sections) {
            sections.add(section.toManifest());
        }
        state.add("sections", sections);
        entry.add("state", state);
        entry.add("packets", packets);
        System.out.printf("ChunkPacketDumper: chunk (%d,%d) %d packets, %d payload bytes%n",
            spec.x, spec.z, packets.size(), bytes);
        return entry;
    }

    private static void setField(Object target, String name, Object value) throws Exception {
        final Field field = target.getClass().getDeclaredField(name);
        field.setAccessible(true);
        field.set(target, value);
    }

    @SuppressWarnings("unchecked")
    private static CompletableFuture<? extends CachedPacket<?>> invokeColumnPacket(
        BlockChunk blockChunk, int x, int z, HeightmapColumn heightmap) {
        try {
            final Method method = BlockChunk.class.getDeclaredMethod(
                "getCachedColumnPacket", int.class, int.class, int.class, HeightmapColumn.class);
            method.setAccessible(true);
            return (CompletableFuture<? extends CachedPacket<?>>) method.invoke(
                blockChunk, MAIN_GRID, x, z, heightmap);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("failed to invoke BlockChunk.getCachedColumnPacket", e);
        }
    }

    private static CachedPacket<?> await(CompletableFuture<? extends CachedPacket<?>> future) {
        return future.join();
    }

    private static long writePacket(Path chunkDir, String packetName, JsonArray coordinates,
                                    ToClientPacket packet, JsonArray packets, boolean sentAtInit)
        throws IOException {
        final String suffix = "_" + coordinates.get(0).getAsInt()
            + "_" + coordinates.get(1).getAsInt();
        final String baseName = coordinates.size() == 2
            ? packetName + suffix
            : packetName + suffix + "_" + coordinates.get(2).getAsInt();
        final String file = chunkDir.getFileName() + "/" + baseName + ".bin";

        final byte[] payload = serialize(packet);
        Files.write(chunkDir.resolve(baseName + ".bin"), payload);

        JsonObject entry = new JsonObject();
        entry.addProperty("name", packetName);
        entry.addProperty("id", packet.getId());
        entry.addProperty("file", file);
        entry.addProperty("size", payload.length);
        entry.addProperty("sentAtInit", sentAtInit);
        if (coordinates.size() == 3) {
            entry.add("section", coordinates);
        }
        packets.add(entry);
        return payload.length;
    }

    private static byte[] serialize(ToClientPacket packet) {
        final int size = packet.computeSize();
        final byte[] payload = new byte[size];
        final int written = packet.serialize(MemorySegment.ofArray(payload), 0);
        if (written != size) {
            throw new IllegalStateException(packet.getClass().getSimpleName() + ": serialize wrote "
                + written + " bytes but computeSize() returned " + size);
        }
        return payload;
    }

    private static JsonArray columnXZ(int x, int z) {
        JsonArray array = new JsonArray(2);
        array.add(x);
        array.add(z);
        return array;
    }

    private static JsonArray sectionXyz(int x, int y, int z) {
        JsonArray array = new JsonArray(3);
        array.add(x);
        array.add(y);
        array.add(z);
        return array;
    }

    private static JsonArray intArray(int[] values) {
        JsonArray array = new JsonArray(values.length);
        for (int value : values) {
            array.add(value);
        }
        return array;
    }

    private static JsonObject notSent(String name, String reason) {
        JsonObject entry = new JsonObject();
        entry.addProperty("name", name);
        entry.addProperty("reason", reason);
        return entry;
    }

    private static void removeStalePayloads(Path outDir) throws IOException {
        try (var stream = Files.list(outDir)) {
            for (Path path : stream.toList()) {
                final String name = path.getFileName().toString();
                if (Files.isDirectory(path) && name.matches("-?\\d+_-?\\d+")) {
                    deleteRecursively(path);
                } else if (name.endsWith(".bin")) {
                    Files.delete(path);
                }
            }
        }
    }

    private static void deleteRecursively(Path dir) throws IOException {
        try (var stream = Files.list(dir)) {
            for (Path path : stream.toList()) {
                if (Files.isDirectory(path)) {
                    deleteRecursively(path);
                } else {
                    Files.delete(path);
                }
            }
        }
        Files.delete(dir);
    }
}