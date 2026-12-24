// What Java 26.4.1's flat worlds of chosen layers and biomes hold (v1.14
// Tracks 14 and 15): the features each runs by step
// (`FlatLevelGeneratorSettings.adjustGenerationSettings`), how many blocks
// of each kind those leave in a square of chunks, and where the first
// structures stand. The layers, the features' placement and the features are
// the official server jar's own code, on its own chunks; no server starts and
// no structure is built. `tests/fixtures/java/26.4.1/README.md` says how it is
// run, with `JavaFlatStructures.java` beside it.
// Original code: it only calls the jar's public API and prints numbers.
import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.mojang.serialization.JsonOps;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.Map;
import java.util.TreeMap;
import java.util.function.Predicate;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderSet;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.FlatLevelSource;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.flat.FlatLevelGeneratorSettings;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;
import net.minecraft.world.level.levelgen.placement.PlacedFeature;

public class JavaFlatDecoration {
    static final LevelHeightAccessor HEIGHTS = LevelHeightAccessor.create(-64, 384);

    /** A square of chunks a feature sees as the level it is placed in. */
    static final class Land implements InvocationHandler {
        final RegistryAccess all;
        final FlatLevelSource source;
        final long seed;
        final Map<Long, ProtoChunk> chunks = new HashMap<>();
        final PalettedContainerFactory containers;
        final WorldGenLevel level;
        /** The chunk being decorated: features write into the eight round it. */
        int cx;
        int cz;

        Land(RegistryAccess all, FlatLevelSource source, long seed) {
            this.all = all;
            this.source = source;
            this.seed = seed;
            this.containers = PalettedContainerFactory.create(all);
            this.level = (WorldGenLevel) Proxy.newProxyInstance(
                Land.class.getClassLoader(), new Class<?>[] {WorldGenLevel.class}, this);
        }

        ProtoChunk chunk(int x, int z) {
            return this.chunks.computeIfAbsent((long) x << 32 | z & 0xffffffffL, key -> {
                ProtoChunk chunk =
                    new ProtoChunk(new ChunkPos(x, z), UpgradeData.EMPTY, HEIGHTS, this.containers, null);
                this.source.buildTerrain(chunk, null, null, null, null, null);
                chunk.setPersistedStatus(ChunkStatus.TERRAIN);
                return chunk;
            });
        }

        ProtoChunk at(BlockPos p) {
            return this.chunk(p.getX() >> 4, p.getZ() >> 4);
        }

        boolean writes(BlockPos p) {
            return Math.abs((p.getX() >> 4) - this.cx) <= 1 && Math.abs((p.getZ() >> 4) - this.cz) <= 1;
        }

        boolean set(BlockPos p, BlockState state, int flags) {
            if (!this.writes(p)) {
                return false;
            }
            this.at(p).setBlockState(p, state, flags);
            return true;
        }

        @Override
        @SuppressWarnings("unchecked")
        public Object invoke(Object proxy, java.lang.reflect.Method method, Object[] args) throws Throwable {
            switch (method.getName()) {
                case "getSeed":
                    return this.seed;
                case "getMinY":
                    return HEIGHTS.getMinY();
                case "registryAccess":
                    return this.all;
                case "getSeaLevel":
                    return this.source.getSeaLevel();
                case "getBiome":
                    return this.source.settings().getBiome();
                case "getBlockState":
                    return this.at((BlockPos) args[0]).getBlockState((BlockPos) args[0]);
                case "getFluidState":
                    return this.at((BlockPos) args[0]).getFluidState((BlockPos) args[0]);
                case "getBlockEntity":
                    return null;
                case "isStateAtPosition":
                    return ((Predicate<BlockState>) args[1])
                        .test(this.at((BlockPos) args[0]).getBlockState((BlockPos) args[0]));
                case "ensureCanWrite":
                    return this.writes((BlockPos) args[0]);
                case "setBlock":
                    return this.set((BlockPos) args[0], (BlockState) args[1], (int) args[2]);
                case "getChunk":
                    if (args[0] instanceof BlockPos p) {
                        return this.at(p);
                    }
                    return this.chunk((int) args[0], (int) args[1]);
                case "getHeight":
                    if (args == null || args.length == 0) {
                        return HEIGHTS.getHeight();
                    }
                    int x = (int) args[1];
                    int z = (int) args[2];
                    return this.chunk(x >> 4, z >> 4).getHeight((Heightmap.Types) args[0], x, z) + 1;
                case "scheduleTick":
                    return null;
                default:
                    if (method.isDefault()) {
                        return InvocationHandler.invokeDefault(proxy, method, args);
                    }
                    throw new UnsupportedOperationException(method.toString());
            }
        }
    }

    static JsonArray steps(RegistryAccess all, FlatLevelGeneratorSettings settings) {
        var names = all.lookupOrThrow(Registries.PLACED_FEATURE);
        JsonArray steps = new JsonArray();
        for (HolderSet<PlacedFeature> step : settings.adjustGenerationSettings(settings.getBiome()).features()) {
            JsonArray list = new JsonArray();
            for (Holder<PlacedFeature> feature : step) {
                // `fill_layer`'s placed features have no name of their own.
                var key = names.getKey(feature.value());
                list.add(key == null ? "fill_layer" : key.getPath());
            }
            steps.add(list);
        }
        return steps;
    }

    /** The blocks the features of `across` chunks each way change, by kind. */
    static JsonObject decorate(RegistryAccess all, FlatLevelGeneratorSettings settings, long seed, int across) {
        FlatLevelSource source = new FlatLevelSource(settings);
        source.validate();
        Land land = new Land(all, source, seed);
        var steps = source.getBiomeGenerationSettings(settings.getBiome()).features();
        FeaturePlacer placer = new FeaturePlacer(land.level, source);
        for (land.cz = 0; land.cz < across; land.cz++) {
            for (land.cx = 0; land.cx < across; land.cx++) {
                BlockPos origin = new BlockPos(land.cx * 16, HEIGHTS.getMinY(), land.cz * 16);
                WorldgenRandom random = new WorldgenRandom(new XoroshiroRandomSource(seed));
                long own = random.setDecorationSeed(seed, origin.getX(), origin.getZ());
                for (int step = 0; step < steps.size(); step++) {
                    int index = 0;
                    for (Holder<PlacedFeature> feature : steps.get(step)) {
                        random.setFeatureSeed(own, index++, step);
                        placer.placeWithBiomeCheck(feature.value(), random, origin);
                    }
                }
            }
        }
        var layers = settings.getLayers();
        Map<String, Integer> changed = new TreeMap<>();
        BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
        for (ProtoChunk chunk : land.chunks.values()) {
            for (int y = HEIGHTS.getMinY(); y <= HEIGHTS.getMaxY(); y++) {
                int layer = y - HEIGHTS.getMinY();
                BlockState was = layer < layers.size() ? layers.get(layer) : null;
                for (int i = 0; i < 256; i++) {
                    p.set(chunk.getPos().getMinBlockX() + (i & 15), y, chunk.getPos().getMinBlockZ() + (i >> 4));
                    BlockState now = chunk.getBlockState(p);
                    if (was == null ? !now.isAir() : now != was) {
                        changed.merge(BuiltInRegistries.BLOCK.getKey(now.getBlock()).getPath(), 1, Integer::sum);
                    }
                }
            }
        }
        JsonObject out = new JsonObject();
        changed.forEach(out::addProperty);
        return out;
    }

    /** Arguments: a JSON file of flat worlds by name, chunks across, seeds. */
    public static void main(String[] args) throws Exception {
        var loaded = JavaFlatStructures.load();
        RegistryAccess all = loaded.all();
        var ops = all.createSerializationContext(JsonOps.INSTANCE);
        JsonObject worlds = JsonParser.parseString(Files.readString(Path.of(args[0]))).getAsJsonObject();
        int across = Integer.parseInt(args[1]);
        JsonObject out = new JsonObject();
        for (Map.Entry<String, JsonElement> world : worlds.entrySet()) {
            java.util.function.Supplier<FlatLevelGeneratorSettings> settings = () ->
                FlatLevelGeneratorSettings.CODEC.parse(ops, world.getValue()).getOrThrow();
            JsonObject one = new JsonObject();
            one.add("settings", world.getValue());
            one.add("steps", steps(all, settings.get()));
            JsonObject starts = new JsonObject();
            for (int i = 2; i < args.length; i++) {
                starts.add(args[i], JavaFlatStructures.starts(loaded, settings.get(), Long.parseLong(args[i])));
            }
            one.add("starts", starts);
            if (across > 0) {
                one.addProperty("chunks", across * across);
                one.add("changed", decorate(all, settings.get(), Long.parseLong(args[2]), across));
            }
            out.add(world.getKey(), one);
            System.err.println(world.getKey());
        }
        System.out.println("JSON " + new GsonBuilder().create().toJson(out));
        System.exit(0);
    }
}
