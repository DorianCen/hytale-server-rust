package com.hypixel.hytale.tools.golden;

import com.hypixel.hytale.builtin.worldgen.assets.climate.ClimateMaskAsset;
import com.hypixel.hytale.builtin.worldgen.assets.world.WorldGenWorldAsset;
import com.hypixel.hytale.builtin.worldgen.chunk.ChunkGenerator;
import com.hypixel.hytale.builtin.worldgen.chunk.MaskProvider;
import com.hypixel.hytale.builtin.worldgen.climate.ClimateColor;
import com.hypixel.hytale.builtin.worldgen.climate.ClimateGraph;
import com.hypixel.hytale.builtin.worldgen.climate.ClimateMaskProvider;
import com.hypixel.hytale.builtin.worldgen.climate.ClimateNoise;
import com.hypixel.hytale.builtin.worldgen.climate.ClimatePoint;
import com.hypixel.hytale.builtin.worldgen.climate.ClimateType;
import com.hypixel.hytale.builtin.worldgen.climate.UniqueClimateGenerator;
import com.hypixel.hytale.builtin.worldgen.zone.Zone;
import com.hypixel.hytale.builtin.worldgen.zone.ZonePatternGenerator;
import com.hypixel.hytale.builtin.worldgen.zone.ZonePatternProvider;
import com.hypixel.hytale.procedurallib.NoiseFunction;
import com.hypixel.hytale.procedurallib.logic.ConstantNoise;
import com.hypixel.hytale.procedurallib.logic.GridNoise;
import com.hypixel.hytale.procedurallib.logic.PointNoise;
import com.hypixel.hytale.procedurallib.logic.SimplexNoise;
import com.hypixel.hytale.procedurallib.property.BlendNoiseProperty;
import com.hypixel.hytale.procedurallib.property.DistortedNoiseProperty;
import com.hypixel.hytale.procedurallib.property.FractalNoiseProperty;
import com.hypixel.hytale.procedurallib.property.NoiseProperty;
import com.hypixel.hytale.procedurallib.property.NormalizeNoiseProperty;
import com.hypixel.hytale.procedurallib.property.OffsetNoiseProperty;
import com.hypixel.hytale.procedurallib.property.ScaleNoiseProperty;
import com.hypixel.hytale.procedurallib.property.SingleNoiseProperty;
import com.hypixel.hytale.procedurallib.property.SumNoiseProperty;
import com.hypixel.hytale.procedurallib.random.CoordinateRandomizer;
import com.hypixel.hytale.procedurallib.random.ICoordinateRandomizer;

import org.joml.Vector2i;

import java.io.IOException;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * Build-299 Phase-2 golden dumps: the world mask ({@code zoom}) and the
 * procedural climate mask ({@code climate}) of the asset-backed Default world.
 *
 * <p>Both are produced through the real build-299 generator
 * ({@code HytaleAssetsWorldGenProvider("Default")}) loaded from the
 * {@code Server/WorldGen} asset stores over {@code Assets/Assets.zip}; the
 * world config ({@code WorldGenWorldAsset}) selects the
 * {@code ClimateMaskAsset} {@code Continents}. The graph/noise/randomizer
 * construction is dumped alongside the sampled outputs so the Rust port can
 * compare bit-exact masks and climate samples without the legacy
 * {@code World.json}/{@code Mask.json} folder loader.
 *
 * <p>Floating-point values are Java {@code Double.toHexString} strings.
 */
final class Phase2Dumper {

    /** Fixed world seeds used by both dumps. */
    static final int[] WORLD_SEEDS = {0, 1, 42, 1234567};

    /** World coordinates sampled by the zoom dump (special values). */
    static final int[] ZOOM_SPECIAL_COORDS = {-1000, -333, 0, 333, 1000};
    /** Size of the square block grid around the origin sampled by the zoom dump. */
    static final int ZOOM_GRID_SIZE = 16;
    /** Distance between two grid samples (blocks). */
    static final double ZOOM_GRID_STEP = 32.0;
    /** First grid sample (blocks). */
    static final double ZOOM_GRID_START = -240.0;

    /** Size of the climate sample grid (per side). */
    static final int CLIMATE_GRID_SIZE = 16;
    /** First climate sample (blocks). */
    static final double CLIMATE_GRID_START = -2048.0;
    /** Distance between two climate samples (blocks). */
    static final double CLIMATE_GRID_STEP = 256.0;

    private Phase2Dumper() {
    }

    // ------------------------------------------------------------------
    // Zoom (mask) dump
    // ------------------------------------------------------------------

    static String dumpZoom(Path worldDir) throws IOException {
        final Path repoRoot = WorldGenSupport.repoRoot(worldDir);
        WorldGenSupport.boot(repoRoot);
        final ChunkGenerator generator = WorldGenSupport.createDefaultGenerator();
        try {
            final ZonePatternProvider zoneProvider = generator.getZonePatternProvider();
            final MaskProvider baseMask = zoneProvider.getMaskProvider();
            final WorldGenWorldAsset worldAsset = WorldGenWorldAsset.ASSET_MAP.getAsset("Default");

            final JsonWriter w = new JsonWriter();
            w.beginObject();
            w.name("class").value("com.hypixel.hytale.builtin.worldgen.chunk.MaskProvider / ClimateMaskProvider");
            w.name("format").value("floating-point values are Java hex strings (Double.toHexString); "
                + "mask pixel values are 24-bit RGB integers");
            w.name("source").value("Server/WorldGen asset graph (Worlds/Default.json -> ClimateMasks/Continents.json) "
                + "through HytaleAssetsWorldGenProvider(\"Default\")");
            w.name("seedsNote").value("the provider builds the world graph with the constant SeedString(\"ChunkGenerator\"); "
                + "the world seed int is passed to the runtime mask/noise sampling calls");

            w.name("construction");
            w.beginObject();
            w.name("provider").rawObject("{\"type\":\"HytaleAssets\",\"config\":\"Default\"}");
            if (worldAsset != null) {
                w.name("worldAsset").rawObject("{\"id\":" + JsonWriter.quoteString(worldAsset.getId())
                    + ",\"width\":" + worldAsset.getWidth()
                    + ",\"height\":" + worldAsset.getHeight()
                    + ",\"offsetX\":" + worldAsset.getOffsetX()
                    + ",\"offsetY\":" + worldAsset.getOffsetY() + "}");
            }
            w.name("mask");
            w.beginObject();
            w.name("kind").value(baseMask instanceof ClimateMaskProvider ? "CLIMATE_MASK" : baseMask.getClass().getName());
            w.name("providerClass").value(baseMask.getClass().getName());
            w.name("climateMaskAssets").rawArray(quotedKeys(ClimateMaskAsset.ASSET_MAP.getAssetMap().keySet()));
            if (baseMask instanceof ClimateMaskProvider climateMask) {
                w.name("randomizer").rawObject(describeRandomizer(climateMask.getRandomizer()));
                w.name("uniqueZoneEntries").rawArray(describeUniqueZoneEntries(climateMask.getUniqueZoneEntries()));
                w.name("noiseThresholds").rawObject(describeThresholds(climateMask.getNoise().thresholds));
                w.name("noiseGrid").rawObject(describeClimateGrid(climateMask.getNoise().grid));
            }
            w.name("note").value("in build 299 the Default world selects the ClimateMask asset directly; "
                + "there is no rasterised continent mask image and no per-seed mask construction");
            w.endObject();
            w.name("randomizerConstruction");
            w.beginObject();
            w.name("note").value("the mask randomizer is built once from SeedString(\"ChunkGenerator\") and is seed-independent");
            if (baseMask instanceof ClimateMaskProvider climateMask) {
                w.name("value").rawObject(describeRandomizer(climateMask.getRandomizer()));
            }
            w.endObject();
            w.endObject();

            w.name("grid");
            w.beginObject();
            w.name("note").value("the world coordinates sampled for every seed; the mask is sampled at the "
                + "warped coordinates (rx, rz) exactly like ZonePatternGenerator.generate does");
            w.name("coordinates").rawArray(sampleCoordinates());
            w.endObject();

            w.name("seeds");
            w.beginObject();
            for (int seed : WORLD_SEEDS) {
                final ZonePatternGenerator seedGenerator = generator.getZonePatternGenerator(seed);
                final MaskProvider mask = (MaskProvider) WorldGenSupport.field(seedGenerator, "maskProvider");

                w.name(Integer.toString(seed));
                w.beginObject();

                final StringBuilder getX = new StringBuilder();
                final StringBuilder getY = new StringBuilder();
                final StringBuilder maskOut = new StringBuilder();
                final StringBuilder distance = new StringBuilder();
                final StringBuilder distanceRaw = new StringBuilder();
                final StringBuilder inBounds = new StringBuilder();

                for (double[] c : sampleCoordinateList()) {
                    final double x = c[0];
                    final double z = c[1];
                    final double rx = mask.getX(seed, x, z);
                    final double rz = mask.getY(seed, x, z);
                    final int pixel = mask.get(seed, rx, rz) & 0xFFFFFF;
                    final boolean bounds = mask.inBounds(rx, rz);
                    final double raw = mask.distance(rx, rz);

                    append(getX, JsonWriter.quoteString(hex(rx)));
                    append(getY, JsonWriter.quoteString(hex(rz)));
                    append(maskOut, Integer.toString(pixel));
                    append(distance, JsonWriter.quoteString(bounds ? hex(raw) : hex(Double.POSITIVE_INFINITY)));
                    append(distanceRaw, JsonWriter.quoteString(hex(raw)));
                    append(inBounds, Boolean.toString(bounds));
                }

                w.name("getX").rawArray(getX.toString());
                w.name("getY").rawArray(getY.toString());
                w.name("mask").rawArray(maskOut.toString());
                w.name("distance").rawArray(distance.toString());
                w.name("distanceRaw").rawArray(distanceRaw.toString());
                w.name("inBounds").rawArray(inBounds.toString());
                w.name("uniqueZones").rawArray(describeUniqueZones(seedGenerator.getUniqueZones()));
                w.endObject();
            }
            w.endObject();
            w.endObject();
            return w.toString();
        } finally {
            generator.shutdown();
        }
    }

    // ------------------------------------------------------------------
    // Climate dump
    // ------------------------------------------------------------------

    static String dumpClimate(Path worldDir) throws IOException {
        final Path repoRoot = WorldGenSupport.repoRoot(worldDir);
        WorldGenSupport.boot(repoRoot);
        final ChunkGenerator generator = WorldGenSupport.createDefaultGenerator();
        try {
            final ZonePatternProvider zoneProvider = generator.getZonePatternProvider();
            final MaskProvider baseMask = zoneProvider.getMaskProvider();
            if (!(baseMask instanceof ClimateMaskProvider climateMask)) {
                throw new IOException("Default world mask is not a ClimateMaskProvider: " + baseMask.getClass().getName());
            }
            final ClimateNoise noise = climateMask.getNoise();
            final ClimateGraph graph = climateMask.getGraph();

            final JsonWriter w = new JsonWriter();
            w.beginObject();
            w.name("class").value("com.hypixel.hytale.builtin.worldgen.climate.ClimateGraph / ClimateNoise");
            w.name("format").value("floating-point values are Java hex strings (Double.toHexString); "
                + "the table/fade maps are flat row-major arrays (index = y * width + x)");
            w.name("source").value("Server/WorldGen asset graph (ClimateMasks/Continents.json) through "
                + "HytaleAssetsWorldGenProvider(\"Default\")");

            w.name("construction");
            w.beginObject();
            w.name("graph");
            w.beginObject();
            w.name("resolution").value(ClimateGraph.RESOLUTION);
            w.name("fadeMode").value(graph.fadeMode().name());
            w.name("fadeRadius").value(graph.fadeRadius());
            w.name("fadeDistance").value(graph.fadeDistance());
            final ClimateType[] parents = graph.getParents();
            final StringBuilder climates = new StringBuilder();
            for (int i = 0; i < parents.length; i++) {
                if (i > 0) climates.append(',');
                climates.append(describeClimateType(parents[i]));
            }
            w.name("climates").rawArray(climates.toString());
            w.endObject();
            w.endObject();

            w.name("graph");
            w.beginObject();
            w.name("tableNote").value("climate type ids (the table index of the climate type tree)");
            final StringBuilder tableOut = new StringBuilder();
            for (int y = 0; y < graph.getTable().height; y++) {
                for (int x = 0; x < graph.getTable().width; x++) {
                    if (y > 0 || x > 0) tableOut.append(',');
                    tableOut.append(graph.getTable().at(x, y));
                }
            }
            w.name("table").rawArray(tableOut.toString());

            w.name("fadeNote").value("raw distance-transform values (fade * fadeDistance is the scaled value)");
            final StringBuilder fadeOut = new StringBuilder();
            for (int y = 0; y < graph.getFade().height; y++) {
                for (int x = 0; x < graph.getFade().width; x++) {
                    if (y > 0 || x > 0) fadeOut.append(',');
                    fadeOut.append(JsonWriter.quoteString(hex(graph.getFade().at(x, y))));
                }
            }
            w.name("fade").rawArray(fadeOut.toString());
            w.endObject();

            w.name("noise");
            w.beginObject();
            w.name("randomizer").rawObject(describeRandomizer(climateMask.getRandomizer()));
            w.name("grid");
            w.beginObject();
            w.name("size").value(CLIMATE_GRID_SIZE);
            w.name("start").value(CLIMATE_GRID_START);
            w.name("step").value(CLIMATE_GRID_STEP);
            w.name("layout").value("values[z][x]");
            w.endObject();

            w.name("seeds");
            w.beginObject();
            for (int seed : WORLD_SEEDS) {
                final ClimateNoise.Buffer buffer = new ClimateNoise.Buffer();

                w.name(Integer.toString(seed));
                w.beginObject();

                w.name("construction");
                w.beginObject();
                w.name("grid").rawObject(describeClimateGrid(noise.grid));
                w.name("thresholds").rawObject(describeThresholds(noise.thresholds));
                w.name("continent").rawObject(describeNoiseProperty(noise.continent));
                w.name("temperature").rawObject(describeNoiseProperty(noise.temperature));
                w.name("intensity").rawObject(describeNoiseProperty(noise.intensity));
                w.endObject();

                final StringBuilder ids = new StringBuilder();
                final StringBuilder continent = new StringBuilder();
                final StringBuilder temperature = new StringBuilder();
                final StringBuilder intensity = new StringBuilder();
                final StringBuilder fade = new StringBuilder();

                for (int j = 0; j < CLIMATE_GRID_SIZE; j++) {
                    for (int i = 0; i < CLIMATE_GRID_SIZE; i++) {
                        final double x = CLIMATE_GRID_START + i * CLIMATE_GRID_STEP;
                        final double y = CLIMATE_GRID_START + j * CLIMATE_GRID_STEP;
                        final int id = noise.generate(seed, x, y, buffer, graph);
                        if (j > 0 || i > 0) {
                            ids.append(',');
                            continent.append(',');
                            temperature.append(',');
                            intensity.append(',');
                            fade.append(',');
                        }
                        ids.append(id);
                        continent.append(JsonWriter.quoteString(hex(buffer.continent)));
                        temperature.append(JsonWriter.quoteString(hex(buffer.temperature)));
                        intensity.append(JsonWriter.quoteString(hex(buffer.intensity)));
                        fade.append(JsonWriter.quoteString(hex(buffer.fade)));
                    }
                }

                w.name("id").rawArray(ids.toString());
                w.name("continent").rawArray(continent.toString());
                w.name("temperature").rawArray(temperature.toString());
                w.name("intensity").rawArray(intensity.toString());
                w.name("fade").rawArray(fade.toString());
                w.endObject();
            }
            w.endObject();
            w.endObject();
            w.endObject();
            return w.toString();
        } finally {
            generator.shutdown();
        }
    }

    // ------------------------------------------------------------------
    // Helpers
    // ------------------------------------------------------------------

    private static String describeThresholds(ClimateNoise.Thresholds thresholds) {
        return "{\"land\":" + JsonWriter.quoteString(hex(thresholds.land))
            + ",\"island\":" + JsonWriter.quoteString(hex(thresholds.island))
            + ",\"beachSize\":" + JsonWriter.quoteString(hex(thresholds.beachSize))
            + ",\"shallowOceanSize\":" + JsonWriter.quoteString(hex(thresholds.shallowOceanSize))
            + "}";
    }

    private static String describeClimateGrid(ClimateNoise.Grid grid) {
        return "{\"seedOffset\":" + grid.seedOffset
            + ",\"scale\":" + JsonWriter.quoteString(hex(grid.scale))
            + ",\"gridKind\":" + JsonWriter.quoteString(grid.grid.getClass().getSimpleName())
            + ",\"evaluator\":" + JsonWriter.quoteString(grid.evaluator.getClass().getName()) + "}";
    }

    private static String describeUniqueZoneEntries(UniqueClimateGenerator.Entry[] entries) {
        final StringBuilder out = new StringBuilder();
        for (int i = 0; i < entries.length; i++) {
            if (i > 0) out.append(',');
            final UniqueClimateGenerator.Entry entry = entries[i];
            out.append("{\"zone\":").append(JsonWriter.quoteString(entry.zone()));
            out.append(",\"parent\":").append(JsonWriter.quoteString(entry.parent()));
            out.append(",\"color\":").append(entry.color());
            out.append(",\"radius\":").append(entry.radius());
            out.append(",\"origin\":[").append(entry.origin().x).append(',').append(entry.origin().y).append(']');
            out.append(",\"minDistance\":").append(entry.minDistance());
            out.append(",\"maxDistance\":").append(entry.maxDistance());
            final var rule = entry.rule();
            out.append(",\"rule\":{");
            out.append("\"continent\":").append(describeRange(rule.continent));
            out.append(",\"temperature\":").append(describeRange(rule.temperature));
            out.append(",\"intensity\":").append(describeRange(rule.intensity));
            out.append(",\"fade\":").append(describeRange(rule.fade));
            out.append("}}");
        }
        return out.toString();
    }

    private static String describeRange(com.hypixel.hytale.builtin.worldgen.climate.ClimateSearch.Range range) {
        return "{\"value\":" + JsonWriter.quoteString(hex(range.value))
            + ",\"radius\":" + JsonWriter.quoteString(hex(range.radius))
            + ",\"weight\":" + JsonWriter.quoteString(hex(range.weight)) + "}";
    }

    private static String describeUniqueZones(Zone.Unique[] uniqueZones) {
        final StringBuilder out = new StringBuilder();
        for (int i = 0; i < uniqueZones.length; i++) {
            if (i > 0) out.append(',');
            final Zone.Unique unique = uniqueZones[i];
            final Vector2i pos = unique.getPosition();
            out.append("{\"zoneId\":").append(unique.zone().id());
            out.append(",\"zoneName\":").append(JsonWriter.quoteString(unique.zone().name()));
            out.append(",\"x\":").append(pos.x).append(",\"z\":").append(pos.y).append('}');
        }
        return out.toString();
    }

    private static String quotedKeys(java.util.Set<String> keys) {
        final List<String> sorted = new ArrayList<>(keys);
        sorted.sort(String.CASE_INSENSITIVE_ORDER);
        final StringBuilder out = new StringBuilder();
        for (int i = 0; i < sorted.size(); i++) {
            if (i > 0) out.append(',');
            out.append(JsonWriter.quoteString(sorted.get(i)));
        }
        return out.toString();
    }

    private static List<double[]> sampleCoordinateList() {
        final List<double[]> coords = new ArrayList<>();
        for (double x : ZOOM_SPECIAL_COORDS) {
            for (double z : ZOOM_SPECIAL_COORDS) {
                coords.add(new double[]{x, z});
            }
        }
        for (int i = 0; i < ZOOM_GRID_SIZE; i++) {
            final double x = ZOOM_GRID_START + i * ZOOM_GRID_STEP;
            for (int j = 0; j < ZOOM_GRID_SIZE; j++) {
                final double z = ZOOM_GRID_START + j * ZOOM_GRID_STEP;
                coords.add(new double[]{x, z});
            }
        }
        return coords;
    }

    private static String sampleCoordinates() {
        final StringBuilder out = new StringBuilder();
        boolean first = true;
        for (double[] c : sampleCoordinateList()) {
            if (!first) out.append(',');
            first = false;
            out.append('[').append(JsonWriter.quoteString(hex(c[0]))).append(',')
                .append(JsonWriter.quoteString(hex(c[1]))).append(']');
        }
        return out.toString();
    }

    private static void append(StringBuilder sb, String value) {
        if (sb.length() > 0) sb.append(',');
        sb.append(value);
    }

    private static String hex(double value) {
        return Double.toHexString(value);
    }

    // ------------------------------------------------------------------
    // Construction description (reflection based)
    // ------------------------------------------------------------------

    private static String describeClimateType(ClimateType type) {
        final StringBuilder sb = new StringBuilder();
        sb.append('{');
        sb.append("\"name\":").append(JsonWriter.quoteString(type.name));
        sb.append(",\"color\":").append(describeClimateColor(type.color));
        sb.append(",\"island\":").append(describeClimateColor(type.island));
        sb.append(",\"points\":[");
        for (int i = 0; i < type.points.length; i++) {
            if (i > 0) sb.append(',');
            final ClimatePoint point = type.points[i];
            sb.append("{\"temperature\":").append(JsonWriter.quoteString(hex(point.temperature)));
            sb.append(",\"intensity\":").append(JsonWriter.quoteString(hex(point.intensity)));
            sb.append(",\"modifier\":").append(JsonWriter.quoteString(hex(point.modifier))).append('}');
        }
        sb.append(']');
        sb.append(",\"children\":[");
        for (int i = 0; i < type.children.length; i++) {
            if (i > 0) sb.append(',');
            sb.append(describeClimateType(type.children[i]));
        }
        sb.append("]}");
        return sb.toString();
    }

    private static String describeClimateColor(ClimateColor color) {
        return "{\"land\":" + color.land
            + ",\"shore\":" + color.shore
            + ",\"ocean\":" + color.ocean
            + ",\"shallowOcean\":" + color.shallowOcean + '}';
    }

    private static String describeRandomizer(ICoordinateRandomizer randomizer) {
        if (!(randomizer instanceof CoordinateRandomizer coordinateRandomizer)) {
            return "{\"kind\":\"" + JsonWriter.quoteString(randomizer.getClass().getSimpleName()) + "\"}";
        }

        return "{\"kind\":\"COORDINATE_RANDOMIZER\""
            + ",\"x\":" + describeGenerators(coordinateRandomizer.getXNoise())
            + ",\"y\":" + describeGenerators(coordinateRandomizer.getYNoise())
            + ",\"z\":" + describeGenerators(coordinateRandomizer.getZNoise())
            + '}';
    }

    private static String describeGenerators(CoordinateRandomizer.AmplitudeNoiseProperty[] generators) {
        final StringBuilder out = new StringBuilder("[");
        for (int i = 0; i < generators.length; i++) {
            if (i > 0) out.append(',');
            out.append("{\"amplitude\":").append(JsonWriter.quoteString(hex(generators[i].getAmplitude())));
            out.append(",\"property\":").append(describeNoiseProperty(generators[i].getProperty()));
            out.append('}');
        }
        return out.append(']').toString();
    }

    private static String describeNoiseProperty(NoiseProperty property) {
        final StringBuilder sb = new StringBuilder();
        if (property instanceof SingleNoiseProperty single) {
            sb.append("{\"kind\":\"SINGLE\",\"seedOffset\":").append(single.getSeedOffset());
            sb.append(",\"function\":").append(describeNoiseFunction(single.getFunction())).append('}');
        } else if (property instanceof FractalNoiseProperty fractal) {
            sb.append("{\"kind\":\"FRACTAL\",\"seedOffset\":").append(fractal.getSeedOffset());
            sb.append(",\"mode\":").append(JsonWriter.quoteString(fractalMode(fractal)));
            sb.append(",\"octaves\":").append(fractal.getOctaves());
            sb.append(",\"lacunarity\":").append(JsonWriter.quoteString(hex(fractal.getLacunarity())));
            sb.append(",\"persistence\":").append(JsonWriter.quoteString(hex(fractal.getPersistence())));
            sb.append(",\"function\":").append(describeNoiseFunction(fractal.getFunction())).append('}');
        } else if (property instanceof NormalizeNoiseProperty normalize) {
            sb.append("{\"kind\":\"NORMALIZE\"");
            sb.append(",\"min\":").append(JsonWriter.quoteString(hex(normalize.getMin())));
            sb.append(",\"range\":").append(JsonWriter.quoteString(hex(normalize.getRange())));
            sb.append(",\"noise\":").append(describeNoiseProperty(normalize.getNoiseProperty())).append('}');
        } else if (property instanceof ScaleNoiseProperty scale) {
            sb.append("{\"kind\":\"SCALE\"");
            sb.append(",\"scaleX\":").append(JsonWriter.quoteString(hex(scale.getScaleX())));
            sb.append(",\"scaleY\":").append(JsonWriter.quoteString(hex(scale.getScaleY())));
            sb.append(",\"scaleZ\":").append(JsonWriter.quoteString(hex(scale.getScaleZ())));
            sb.append(",\"noise\":").append(describeNoiseProperty(scale.getNoiseProperty())).append('}');
        } else if (property instanceof OffsetNoiseProperty offset) {
            sb.append("{\"kind\":\"OFFSET\"");
            sb.append(",\"offsetX\":").append(JsonWriter.quoteString(hex(offset.getOffsetX())));
            sb.append(",\"offsetY\":").append(JsonWriter.quoteString(hex(offset.getOffsetY())));
            sb.append(",\"offsetZ\":").append(JsonWriter.quoteString(hex(offset.getOffsetZ())));
            sb.append(",\"noise\":").append(describeNoiseProperty(offset.getNoiseProperty())).append('}');
        } else if (property instanceof DistortedNoiseProperty distorted) {
            sb.append("{\"kind\":\"DISTORTED\"");
            sb.append(",\"noise\":").append(describeNoiseProperty(distorted.getNoiseProperty()));
            sb.append(",\"randomizer\":").append(describeRandomizer(distorted.getRandomizer())).append('}');
        } else if (property instanceof BlendNoiseProperty blend) {
            sb.append("{\"kind\":\"BLEND\"");
            sb.append(",\"alpha\":").append(describeNoiseProperty((NoiseProperty) field(blend, "alpha")));
            final NoiseProperty[] noises = (NoiseProperty[]) field(blend, "noises");
            sb.append(",\"noises\":[");
            for (int i = 0; i < noises.length; i++) {
                if (i > 0) sb.append(',');
                sb.append(describeNoiseProperty(noises[i]));
            }
            sb.append(']');
            final double[] thresholds = (double[]) field(blend, "thresholds");
            sb.append(",\"thresholds\":[");
            for (int i = 0; i < thresholds.length; i++) {
                if (i > 0) sb.append(',');
                sb.append(JsonWriter.quoteString(hex(thresholds[i])));
            }
            sb.append("]}");
        } else if (property instanceof SumNoiseProperty sum) {
            sb.append("{\"kind\":\"SUM\",\"entries\":[");
            final SumNoiseProperty.Entry[] entries = sum.getEntries();
            for (int i = 0; i < entries.length; i++) {
                if (i > 0) sb.append(',');
                sb.append("{\"factor\":").append(JsonWriter.quoteString(hex(entries[i].getFactor())));
                sb.append(",\"noise\":").append(describeNoiseProperty(entries[i].getNoiseProperty())).append('}');
            }
            sb.append("]}");
        } else {
            throw new IllegalStateException("Unsupported noise property: " + property.getClass().getName());
        }
        return sb.toString();
    }

    private static String describeNoiseFunction(NoiseFunction function) {
        final StringBuilder sb = new StringBuilder();
        if (function instanceof SimplexNoise) {
            sb.append("{\"kind\":\"SIMPLEX\"}");
        } else if (function instanceof ConstantNoise constant) {
            sb.append("{\"kind\":\"CONSTANT\",\"value\":").append(JsonWriter.quoteString(hex(constant.getValue()))).append('}');
        } else if (function instanceof PointNoise point) {
            sb.append("{\"kind\":\"POINT\"");
            sb.append(",\"x\":").append(JsonWriter.quoteString(hex((double) field(point, "x"))));
            sb.append(",\"y\":").append(JsonWriter.quoteString(hex((double) field(point, "y"))));
            sb.append(",\"z\":").append(JsonWriter.quoteString(hex((double) field(point, "z"))));
            sb.append(",\"innerRadius2\":").append(JsonWriter.quoteString(hex((double) field(point, "innerRadius2"))));
            sb.append(",\"outerRadius2\":").append(JsonWriter.quoteString(hex((double) field(point, "outerRadius2"))));
            sb.append('}');
        } else if (function instanceof GridNoise grid) {
            sb.append("{\"kind\":\"GRID\"");
            sb.append(",\"thicknessX\":").append(JsonWriter.quoteString(hex((double) field(grid, "thicknessX"))));
            sb.append(",\"thicknessY\":").append(JsonWriter.quoteString(hex((double) field(grid, "thicknessY"))));
            sb.append(",\"thicknessZ\":").append(JsonWriter.quoteString(hex((double) field(grid, "thicknessZ"))));
            sb.append('}');
        } else {
            throw new IllegalStateException("Unsupported noise function: " + function.getClass().getName());
        }
        return sb.toString();
    }

    /** Java {@code FractalNoiseProperty.FractalMode} of a fractal property. */
    private static String fractalMode(FractalNoiseProperty fractal) {
        final Object function = field(fractal, "fractalFunction");
        try {
            // The enum constants use anonymous classes, so the mode is resolved
            // by identity against FractalMode#getFunction().
            final Method getter = FractalNoiseProperty.FractalMode.class.getMethod("getFunction");
            for (FractalNoiseProperty.FractalMode mode : FractalNoiseProperty.FractalMode.values()) {
                if (getter.invoke(mode) == function) {
                    return mode.name();
                }
            }
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Cannot resolve the fractal mode", e);
        }
        throw new IllegalStateException("Unknown fractal mode: " + function.getClass().getName());
    }

    /** Reads a (possibly inherited) field through reflection. */
    private static Object field(Object target, String name) {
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
}
