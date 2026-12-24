package com.hypixel.hytale.tools.golden;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.hypixel.hytale.common.collection.Flags;
import com.hypixel.hytale.component.Holder;
import com.hypixel.hytale.math.util.ChunkUtil;
import com.hypixel.hytale.math.vector.Rotation3f;
import com.hypixel.hytale.server.core.asset.type.blocktype.config.BlockType;
import com.hypixel.hytale.server.core.asset.type.environment.config.Environment;
import com.hypixel.hytale.server.core.asset.type.fluid.Fluid;
import com.hypixel.hytale.server.core.blocktype.component.BlockPhysics;
import com.hypixel.hytale.server.core.entity.UUIDComponent;
import com.hypixel.hytale.server.core.modules.entity.component.TransformComponent;
import com.hypixel.hytale.server.core.universe.world.chunk.BlockChunk;
import com.hypixel.hytale.server.core.universe.world.chunk.BlockComponentChunk;
import com.hypixel.hytale.server.core.universe.world.chunk.ChunkColumn;
import com.hypixel.hytale.server.core.universe.world.chunk.EntityChunk;
import com.hypixel.hytale.server.core.universe.world.chunk.WorldChunk;
import com.hypixel.hytale.server.core.universe.world.chunk.heightmap.HeightmapColumn;
import com.hypixel.hytale.server.core.universe.world.chunk.heightmap.TreeHeightmap;
import com.hypixel.hytale.server.core.universe.world.chunk.palette.IntBytePalette;
import com.hypixel.hytale.server.core.universe.world.chunk.section.BlockComponentSection;
import com.hypixel.hytale.server.core.universe.world.chunk.section.BlockSection;
import com.hypixel.hytale.server.core.universe.world.chunk.section.EntitySection;
import com.hypixel.hytale.server.core.universe.world.chunk.section.EnvironmentSection;
import com.hypixel.hytale.server.core.universe.world.chunk.section.FluidSection;
import com.hypixel.hytale.server.core.universe.world.chunk.section.PendingSpawnSection;
import com.hypixel.hytale.server.core.universe.world.chunk.systems.ChunkSystems;
import com.hypixel.hytale.server.core.modules.migrations.ChunkColumnSplitterSystem;
import com.hypixel.hytale.server.core.universe.world.storage.ChunkStore;
import com.hypixel.hytale.server.core.universe.world.storage.EntityStore;
import com.hypixel.hytale.server.core.util.BsonUtil;
import com.hypixel.hytale.storage.IndexedStorageFile;
import it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap;
import org.bson.BsonBinary;
import org.bson.BsonDocument;
import org.joml.Vector3d;

import java.io.IOException;
import java.io.PrintStream;
import java.lang.reflect.Field;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.BitSet;
import java.util.List;
import java.util.UUID;

/**
 * Builds the build-299 storage fixture without the old folder-worldgen code:
 * hand-built {@code ChunkStore} holders with real component codecs, section
 * Entity/BlockComponent/PendingSpawn components and legacy column components
 * for the splitter migration oracle.
 */
public final class StorageDumper {

    private static final PrintStream REAL_ERR = System.err;
    private static final Gson GSON = new GsonBuilder().setPrettyPrinting().disableHtmlEscaping().create();
    private static final int HEIGHT_SECTIONS = 10;

    private static final UUID ENTITY_A_UUID = UUID.fromString("00000000-0000-0000-0000-0000000000a1");
    private static final UUID ENTITY_B_UUID = UUID.fromString("00000000-0000-0000-0000-0000000000b2");
    private static final UUID LEGACY_NEW_UUID = UUID.fromString("00000000-0000-0000-0000-0000000000c3");
    private static final UUID LEGACY_DUP_UUID = LEGACY_NEW_UUID;
    private static final UUID LEGACY_CONFLICT_UUID = UUID.fromString("00000000-0000-0000-0000-0000000000d4");
    private static final UUID LEGACY_SECTION2_UUID = UUID.fromString("00000000-0000-0000-0000-0000000000e5");
    private static byte[] legacyMigratedBytes;

    private static final int MODERN_CHUNK_X = 2;
    private static final int MODERN_CHUNK_Z = 3;
    private static final int LEGACY_CHUNK_X = -3;
    private static final int LEGACY_CHUNK_Z = 2;

    private StorageDumper() {
    }

    public static void main(String[] args) {
        try {
            run(args);
        } catch (Throwable t) {
            REAL_ERR.println("StorageDumper failed:");
            t.printStackTrace(REAL_ERR);
            System.exit(1);
        }
    }

    private static void run(String[] args) throws Exception {
        if (args.length < 1) {
            REAL_ERR.println("usage: StorageDumper <output-directory> [repo-root]");
            System.exit(2);
        }
        final Path outDir = Path.of(args[0]).toAbsolutePath().normalize();
        final Path repoRoot = args.length >= 3
            ? Path.of(args[2]).toAbsolutePath().normalize()
            : (args.length >= 2 ? Path.of(args[1]).toAbsolutePath().normalize()
                : Path.of("").toAbsolutePath().normalize());
        final Path assetRoot = repoRoot.resolve("Assets/extracted").normalize();

        RegistryDumper.boot(repoRoot);
        ChunkStoreBootstrap.stubAssetModule(assetRoot, repoRoot);
        ChunkStoreBootstrap.registerChunkComponents();
        ChunkStoreBootstrap.registerEntityComponents();

        final int defaultEnv = Environment.getAssetMap().getIndex("Default");
        final int altEnv = Environment.getAssetMap().getIndex("Env_Zone1_Plains");
        final int rockStone = BlockType.getAssetMap().getIndex("Rock_Stone");
        final int water = Fluid.getAssetMap().getIndex("Water_Source");

        Files.createDirectories(outDir.resolve("chunks"));
        Files.createDirectories(outDir.resolve("expected"));
        clearRegions(outDir.resolve("chunks"));

        final byte[] modernBytes = buildModernChunk(rockStone, water, defaultEnv);
        final byte[] legacyBytes = buildLegacyChunk(rockStone, water, defaultEnv, altEnv);
        legacyMigratedBytes = buildExpectedMigrated(legacyBytes);
        Files.write(outDir.resolve("expected/legacy-migrated.bson"), legacyMigratedBytes);

        final JsonObject manifest = new JsonObject();
        manifest.addProperty("seed", 0);
        final JsonObject meta = new JsonObject();
        meta.addProperty("producer", "com.hypixel.hytale.tools.golden.StorageDumper");
        meta.addProperty("source", "hand-built build-299 ChunkStore holders with real component codecs");
        meta.addProperty("layout", "chunks/<regionX>.<regionZ>.region.bin; blob index ChunkUtil.indexColumn(chunkX & 31, chunkZ & 31)");
        meta.addProperty("payload", "ChunkStore.REGISTRY.serialize(holder) written through BsonUtil.writeToBytes");
        meta.addProperty("components", "Block/Fluid/Environment sections, Entity, BlockComponent, PendingSpawn, Tree heightmap");
        meta.addProperty("deterministic", "fixed coordinates/components/UUIDs; no timestamps and no absolute paths");
        manifest.add("meta", meta);

        final JsonArray chunks = new JsonArray();
        chunks.add(writeRegionAndEntry(outDir, modernBytes, MODERN_CHUNK_X, MODERN_CHUNK_Z,
            modernEntry(modernBytes.length)));
        final JsonObject legacyEntry = legacyEntry(legacyBytes.length);
        chunks.add(writeRegionAndEntry(outDir, legacyBytes, LEGACY_CHUNK_X, LEGACY_CHUNK_Z, legacyEntry));
        manifest.add("chunks", chunks);

        final JsonObject modern = new JsonObject();
        modern.addProperty("chunkFile", "modern");
        modern.addProperty("chunkX", MODERN_CHUNK_X);
        modern.addProperty("chunkZ", MODERN_CHUNK_Z);
        modern.addProperty("entitySectionY", 2);
        modern.addProperty("entityAUuid", ENTITY_A_UUID.toString());
        modern.addProperty("entityBUuid", ENTITY_B_UUID.toString());
        modern.addProperty("blockComponentSectionY", 4);
        modern.addProperty("blockComponentLocalIndex", 5350);
        modern.addProperty("pendingSpawnSectionY", 5);
        modern.addProperty("treeTop0", 10);
        modern.addProperty("treeTop1023", 17);
        modern.addProperty("treeCollision0", 11);
        modern.addProperty("treeEstimatedBit0", 0);
        modern.addProperty("treeEstimatedBit1023", 1023);
        manifest.add("modern", modern);

        final JsonObject legacy = new JsonObject();
        legacy.addProperty("chunkX", LEGACY_CHUNK_X);
        legacy.addProperty("chunkZ", LEGACY_CHUNK_Z);
        legacy.addProperty("migrated", "expected/legacy-migrated.bson");
        legacy.addProperty("migratedBytes", legacyMigratedBytes.length);
        legacy.addProperty("conflictEntitySectionY", 1);
        legacy.addProperty("newEntityUuid", LEGACY_NEW_UUID.toString());
        legacy.addProperty("conflictEntityUuid", LEGACY_CONFLICT_UUID.toString());
        legacy.addProperty("section2EntityUuid", LEGACY_SECTION2_UUID.toString());
        legacy.addProperty("blockComponentSectionY", 1);
        legacy.addProperty("newBlockComponentLocalIndex", 13575);
        legacy.addProperty("conflictBlockComponentLocalIndex", 4293);
        legacy.addProperty("existingEnvironmentSectionY", 0);
        legacy.addProperty("existingEnvironmentIndex", altEnv);
        legacy.addProperty("slicedEnvironmentSectionY", 1);
        legacy.addProperty("slicedEnvironmentIndex0", altEnv);
        legacy.addProperty("slicedEnvironmentIndex24", defaultEnv);
        manifest.add("legacy", legacy);

        Files.writeString(outDir.resolve("manifest.json"), GSON.toJson(manifest) + "\n", StandardCharsets.UTF_8);
        System.out.printf("StorageDumper: modern (%d,%d) %d bytes, legacy (%d,%d) %d bytes -> %s%n",
            MODERN_CHUNK_X, MODERN_CHUNK_Z, modernBytes.length,
            LEGACY_CHUNK_X, LEGACY_CHUNK_Z, legacyBytes.length, outDir);
    }

    private static byte[] buildModernChunk(int rockStone, int water, int defaultEnv) throws Exception {
        final Holder<ChunkStore>[] sections = new Holder[HEIGHT_SECTIONS];
        for (int y = 0; y < HEIGHT_SECTIONS; y++) {
            sections[y] = standardSection(rockStone, water, defaultEnv, y == 0, true);
        }
        final EntitySection entitySection = new EntitySection();
        entitySection.addEntityHolder(entityHolder(ENTITY_A_UUID, 3.5, 70.25, 4.5));
        entitySection.addEntityHolder(entityHolder(ENTITY_B_UUID, 5.5, 80.0, 6.5));
        sections[2].putComponent(EntitySection.getComponentType(), entitySection);

        final Holder<ChunkStore> blockHolder = ChunkStore.REGISTRY.newHolder();
        final BlockPhysics blockPhysics = new BlockPhysics();
        blockPhysics.set(0, 9);
        blockHolder.addComponent(BlockPhysics.getComponentType(), blockPhysics);
        final BlockComponentSection blockComponentSection = new BlockComponentSection();
        blockComponentSection.addBlockHolder((short) 5350, blockHolder);
        sections[4].putComponent(BlockComponentSection.getComponentType(), blockComponentSection);
        sections[5].putComponent(PendingSpawnSection.getComponentType(), PendingSpawnSection.INSTANCE);

        final TreeHeightmap tree = new TreeHeightmap();
        final int[] tops = new int[ChunkUtil.SIZE_2];
        final int[] collisions = new int[ChunkUtil.SIZE_2];
        for (int i = 0; i < tops.length; i++) {
            tops[i] = i == 0 ? 10 : (i == 1023 ? 17 : (i % 320));
            collisions[i] = i == 0 ? 11 : ((i + 7) % 320);
        }
        setField(tree, "topValues", tops);
        setField(tree, "collisionTops", collisions);
        final BitSet estimated = (BitSet) getField(tree, "estimatedTops");
        estimated.set(0);
        estimated.set(1023);
        final BitSet estimatedCollision = (BitSet) getField(tree, "estimatedCollisionTops");
        estimatedCollision.set(5);
        estimatedCollision.set(900);

        return serializeChunk(MODERN_CHUNK_X, MODERN_CHUNK_Z, sections, new HeightmapColumn(tree),
            null, null, null);
    }

    private static byte[] buildLegacyChunk(int rockStone, int water, int defaultEnv, int altEnv) throws Exception {
        final Holder<ChunkStore>[] sections = new Holder[HEIGHT_SECTIONS];
        sections[0] = standardSection(rockStone, water, altEnv, false, true);
        for (int y = 1; y < HEIGHT_SECTIONS; y++) {
            sections[y] = standardSection(rockStone, water, defaultEnv, false, false);
        }

        final EntitySection existingEntities = new EntitySection();
        existingEntities.addEntityHolder(entityHolder(LEGACY_CONFLICT_UUID, 25.0, 40.0, 25.0));
        sections[1].putComponent(EntitySection.getComponentType(), existingEntities);

        final Holder<ChunkStore> existingBlockHolder = ChunkStore.REGISTRY.newHolder();
        final BlockPhysics existingBlock = new BlockPhysics();
        existingBlock.set(0, 15);
        existingBlockHolder.addComponent(BlockPhysics.getComponentType(), existingBlock);
        final BlockComponentSection existingBlockComponents = new BlockComponentSection();
        existingBlockComponents.addBlockHolder((short) 4293, existingBlockHolder);
        sections[1].putComponent(BlockComponentSection.getComponentType(), existingBlockComponents);

        final List<Holder<EntityStore>> legacyEntities = new ArrayList<>();
        legacyEntities.add(entityHolder(LEGACY_NEW_UUID, 10.0, 45.0, 10.0));
        legacyEntities.add(entityHolder(LEGACY_DUP_UUID, 11.0, 47.0, 11.0));
        legacyEntities.add(entityHolder(LEGACY_CONFLICT_UUID, 25.0, 40.0, 25.0));
        legacyEntities.add(entityHolder(LEGACY_SECTION2_UUID, 12.0, 70.0, 12.0));

        final Int2ObjectOpenHashMap<Holder<ChunkStore>> legacyBlockComponents = new Int2ObjectOpenHashMap<>();
        final Holder<ChunkStore> newBlockHolder = ChunkStore.REGISTRY.newHolder();
        final BlockPhysics newBlock = new BlockPhysics();
        newBlock.set(0, 3);
        newBlockHolder.addComponent(BlockPhysics.getComponentType(), newBlock);
        legacyBlockComponents.put((45 << 10) | (8 << 5) | 7, newBlockHolder);
        final Holder<ChunkStore> conflictBlockHolder = ChunkStore.REGISTRY.newHolder();
        final BlockPhysics conflictBlock = new BlockPhysics();
        conflictBlock.set(0, 3);
        conflictBlockHolder.addComponent(BlockPhysics.getComponentType(), conflictBlock);
        legacyBlockComponents.put((36 << 10) | (6 << 5) | 5, conflictBlockHolder);

        final byte[] legacyEnvData = legacyEnvironmentData();
        return serializeChunk(LEGACY_CHUNK_X, LEGACY_CHUNK_Z, sections,
            new HeightmapColumn(new com.hypixel.hytale.server.core.universe.world.chunk.heightmap.LegacyHeightmap()),
            new EntityChunk(legacyEntities),
            new BlockComponentChunk(legacyBlockComponents), legacyEnvData);
    }

    private static Holder<ChunkStore> standardSection(int rockStone, int water, int envId,
                                                       boolean populate, boolean includeEnvironment) {
        final Holder<ChunkStore> section = ChunkStore.REGISTRY.newHolder();
        final BlockSection blocks = new BlockSection();
        if (populate) {
            blocks.set(2, 3, 4, rockStone, 0, 0);
        }
        section.putComponent(BlockSection.getComponentType(), blocks);
        final FluidSection fluid = new FluidSection();
        if (populate) {
            fluid.setFluid(1, 2, 3, water, (byte) 4);
        }
        section.putComponent(FluidSection.getComponentType(), fluid);
        if (includeEnvironment) {
            section.putComponent(EnvironmentSection.getComponentType(), new EnvironmentSection(envId));
        }
        return section;
    }

    private static Holder<EntityStore> entityHolder(UUID uuid, double x, double y, double z) {
        final Holder<EntityStore> holder = EntityStore.REGISTRY.newHolder();
        holder.addComponent(ChunkStoreBootstrap.uuidType(), new UUIDComponent(uuid));
        holder.addComponent(ChunkStoreBootstrap.transformType(),
            new TransformComponent(new Vector3d(x, y, z), new Rotation3f(0.0f, 0.0f, 0.0f)));
        return holder;
    }

    private static byte[] legacyEnvironmentData() {
        final ByteBuffer buffer = ByteBuffer.allocate(64 * 1024).order(ByteOrder.BIG_ENDIAN);
        buffer.putInt(2);
        buffer.putInt(1);
        writeLegacyUtf(buffer, "Default");
        buffer.putInt(2);
        writeLegacyUtf(buffer, "Env_Zone1_Plains");
        for (int column = 0; column < ChunkUtil.SIZE_2; column++) {
            buffer.putInt(2);
            buffer.putInt(20);
            buffer.putInt(55);
            buffer.putInt(1);
            buffer.putInt(2);
            buffer.putInt(1);
        }
        final byte[] result = new byte[buffer.position()];
        buffer.flip();
        buffer.get(result);
        return result;
    }

    private static void writeLegacyUtf(ByteBuffer buffer, String value) {
        final byte[] bytes = value.getBytes(StandardCharsets.UTF_8);
        buffer.putShort((short) bytes.length);
        buffer.put(bytes);
    }

    private static byte[] serializeChunk(int chunkX, int chunkZ, Holder<ChunkStore>[] sections,
                                         HeightmapColumn heightmap, EntityChunk entityChunk,
                                         BlockComponentChunk blockComponentChunk,
                                         byte[] environmentChunkData) throws Exception {
        final Holder<ChunkStore> holder = ChunkStore.REGISTRY.newHolder();
        final WorldChunk worldChunk = new WorldChunk(new Flags<>(), chunkX, chunkZ);
        holder.putComponent(WorldChunk.getComponentType(), worldChunk);
        final BlockChunk blockChunk = new BlockChunk(new IntBytePalette());
        holder.putComponent(BlockChunk.getComponentType(), blockChunk);
        blockChunk.setTint(worldChunk, 3, 5, 0x12345678);
        holder.putComponent(ChunkColumn.getComponentType(), new ChunkColumn(sections));
        holder.putComponent(HeightmapColumn.getComponentType(), heightmap);
        if (entityChunk != null) {
            holder.putComponent(EntityChunk.getComponentType(), entityChunk);
        }
        if (blockComponentChunk != null) {
            holder.putComponent(BlockComponentChunk.getComponentType(), blockComponentChunk);
        }

        final BsonDocument document = ChunkStore.REGISTRY.serialize(holder);
        if (environmentChunkData != null) {
            final BsonDocument components = document.getDocument("Components");
            components.put("EnvironmentChunk", new BsonDocument("Data", new BsonBinary(environmentChunkData)));
        }
        return BsonUtil.writeToBytes(document);
    }

    private static byte[] buildExpectedMigrated(byte[] legacyBytes) throws Exception {
        final BsonDocument document = BsonUtil.readFromBuffer(ByteBuffer.wrap(legacyBytes));
        final Holder<ChunkStore> holder = ChunkStore.REGISTRY.deserialize(document);
        final ChunkColumn column = holder.getComponent(ChunkColumn.getComponentType());
        final Holder<ChunkStore>[] stash = column.getSectionHolders();
        final List<ChunkColumnSplitterSystem> systems = List.of(
            new ChunkSystems.MigrateEnvironmentChunk(),
            new ChunkSystems.MigrateEntityChunk(),
            new ChunkSystems.MigrateBlockComponentChunk());
        for (final ChunkColumnSplitterSystem system : systems) {
            system.migrate(holder, sectionY -> sectionY >= 0 && sectionY < stash.length ? stash[sectionY] : null);
        }
        final BsonDocument migrated = ChunkStore.REGISTRY.serialize(holder);
        return BsonUtil.writeToBytes(migrated);
    }

    private static JsonObject modernEntry(int bytes) {
        final JsonObject entry = baseEntry(MODERN_CHUNK_X, MODERN_CHUNK_Z, bytes);
        entry.addProperty("kind", "modern");
        entry.addProperty("heightmap", "Tree");
        return entry;
    }

    private static JsonObject legacyEntry(int bytes) {
        final JsonObject entry = baseEntry(LEGACY_CHUNK_X, LEGACY_CHUNK_Z, bytes);
        entry.addProperty("kind", "legacy");
        entry.addProperty("migrated", "expected/legacy-migrated.bson");
        return entry;
    }

    private static JsonObject baseEntry(int chunkX, int chunkZ, int bytes) {
        final JsonObject entry = new JsonObject();
        final JsonArray coord = new JsonArray();
        coord.add(chunkX);
        coord.add(chunkZ);
        entry.add("chunk", coord);
        entry.addProperty("region", (chunkX >> 5) + "." + (chunkZ >> 5) + ".region.bin");
        entry.addProperty("index", ChunkUtil.indexColumn(chunkX & 31, chunkZ & 31));
        entry.addProperty("documentBytes", bytes);
        return entry;
    }

    private static JsonObject writeRegionAndEntry(Path outDir, byte[] bytes, int chunkX, int chunkZ, JsonObject entry) throws IOException {
        final Path regionFile = outDir.resolve("chunks").resolve((chunkX >> 5) + "." + (chunkZ >> 5) + ".region.bin");
        final int blobIndex = ChunkUtil.indexColumn(chunkX & 31, chunkZ & 31);
        try (IndexedStorageFile file = IndexedStorageFile.open(regionFile,
            StandardOpenOption.CREATE, StandardOpenOption.READ, StandardOpenOption.WRITE)) {
            file.setCompressionLevel(3);
            file.writeBlob(blobIndex, ByteBuffer.wrap(bytes));
            file.force(false);
        }
        return entry;
    }

    private static void clearRegions(Path chunksDir) throws IOException {
        try (var stream = Files.list(chunksDir)) {
            for (final Path path : stream.toList()) {
                if (path.getFileName().toString().endsWith(".region.bin")) {
                    Files.delete(path);
                }
            }
        }
    }

    private static void setField(Object target, String name, Object value) throws Exception {
        final Field field = target.getClass().getDeclaredField(name);
        field.setAccessible(true);
        field.set(target, value);
    }

    private static Object getField(Object target, String name) throws Exception {
        final Field field = target.getClass().getDeclaredField(name);
        field.setAccessible(true);
        return field.get(target);
    }
}
