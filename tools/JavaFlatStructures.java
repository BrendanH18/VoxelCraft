// Where a Superflat world's structures stand (v1.14 Track 14), read by
// running the official Java 26.4.1 server's own code: its data loaded as a
// server loads it, `FlatLevelSource.createState` for each preset, and
// `StructureSet.tryGenerateStartInChunk` in every chunk the placement gives.
// Prints JSON: `tests/fixtures/java/26.4.1/README.md` says how it is run.
// Original code: it only calls the jar's public API and prints positions.
import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.mojang.datafixers.util.Pair;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.stream.Stream;
import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.Registry;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.RegistryLayer;
import net.minecraft.server.WorldLoader;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.CloseableResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldDataConfiguration;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.levelgen.FlatLevelSource;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.flat.FlatLevelGeneratorPreset;
import net.minecraft.world.level.levelgen.flat.FlatLevelGeneratorSettings;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.structure.StructurePiece;
import net.minecraft.world.level.levelgen.structure.StructureSet;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.placement.ConcentricRingsStructurePlacement;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import net.minecraft.world.level.storage.LevelStorageSource;

public class JavaFlatStructures {
    /** Java chunks searched each way from the origin, and starts kept of each set. */
    static final int RADIUS = 64;
    static final int KEEP = 4;
    static final int RINGS = 10;

    static JsonArray ints(int... values) {
        JsonArray out = new JsonArray();
        for (int v : values) {
            out.add(v);
        }
        return out;
    }

    /** The jar's data, as a server loads it. */
    record Loaded(RegistryAccess all, StructureTemplateManager templates) {}

    static Loaded load() throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var packs = new WorldLoader.PackConfig(
            ServerPacksSource.createVanillaTrustedRepository(), WorldDataConfiguration.DEFAULT, false, true);
        Pair<WorldDataConfiguration, CloseableResourceManager> opened = packs.createResourceManager();
        CloseableResourceManager resources = opened.getSecond();
        var layers = RegistryLayer.createRegistryAccess();
        List<Registry.PendingTags<?>> tags =
            TagLoader.loadTagsForExistingRegistries(resources, layers.getLayer(RegistryLayer.STATIC));
        RegistryAccess.Frozen loading = layers.getAccessForLoading(RegistryLayer.WORLD);
        List<HolderLookup.RegistryLookup<?>> context = TagLoader.buildUpdatedLookups(loading, tags);
        RegistryAccess.Frozen world =
            RegistryDataLoader.load(resources, context, RegistryDataLoader.WORLD_REGISTRIES, Runnable::run).join();
        tags.forEach(Registry.PendingTags::apply);
        RegistryAccess all = new RegistryAccess.ImmutableRegistryAccess(
            Stream.concat(layers.getLayer(RegistryLayer.STATIC).registries(), world.registries()));

        var folder = Files.createTempDirectory("flat");
        var templates = new StructureTemplateManager(resources, LevelStorageSource.createDefault(folder).createAccess("w"),
            DataFixers.getDataFixer(), all.lookupOrThrow(Registries.BLOCK));
        return new Loaded(all, templates);
    }

    /** The first starts of every structure set a flat world of `settings` has. */
    static JsonObject starts(Loaded loaded, FlatLevelGeneratorSettings settings, long seed) {
        RegistryAccess all = loaded.all();
        LevelHeightAccessor heights = LevelHeightAccessor.create(-64, 384);
        FlatLevelSource source = new FlatLevelSource(settings);
        // Takes the thin layers out of the land, as opening a world does
        // before its first structure is placed.
        source.validate();
        RandomState random = RandomState.createForGenerator(all.lookupOrThrow(Registries.NOISE), seed, source, heights);
        ChunkGeneratorStructureState state =
            source.createState(all.lookupOrThrow(Registries.STRUCTURE_SET), random, seed);
        state.ensureStructuresGenerated();
        JsonObject sets = new JsonObject();
        for (Holder<StructureSet> set : state.possibleStructureSets()) {
            List<ChunkPos> chunks = new ArrayList<>();
            JsonObject entry = new JsonObject();
            if (set.value().placement() instanceof ConcentricRingsStructurePlacement rings) {
                JsonArray all_rings = new JsonArray();
                for (ChunkPos c : state.getRingPositionsFor(rings).subList(0, RINGS)) {
                    all_rings.add(ints(c.x(), c.z()));
                    chunks.add(c);
                }
                entry.add("rings", all_rings);
            } else {
                for (int z = -RADIUS; z <= RADIUS; z++) {
                    for (int x = -RADIUS; x <= RADIUS; x++) {
                        if (set.value().placement().isStructureChunk(state, x, z)) {
                            chunks.add(new ChunkPos(x, z));
                        }
                    }
                }
                chunks.sort(Comparator.comparingLong(c -> (long) c.x() * c.x() + (long) c.z() * c.z()));
            }
            JsonArray starts = new JsonArray();
            var sampler = random.createClimateSampler(
                net.minecraft.world.level.levelgen.densityfunction.SamplerContext.builder().enableCaches().build());
            for (ChunkPos c : chunks) {
                StructureStart start = set.value().tryGenerateStartInChunk(
                    source, all, state, c, heights, loaded.templates(), Level.OVERWORLD, sampler);
                if (start == null) {
                    continue;
                }
                // The pieces' own box: the start's is 12 wider where the land would adapt.
                BoundingBox b = BoundingBox.encapsulatingBoxes(
                    start.getPieces().stream().map(StructurePiece::getBoundingBox).toList()).orElseThrow();
                JsonObject one = new JsonObject();
                one.addProperty("structure", all.lookupOrThrow(Registries.STRUCTURE)
                    .getKey(start.getStructure()).getPath());
                one.add("chunk", ints(c.x(), c.z()));
                one.add("box", ints(b.minX(), b.minY(), b.minZ(), b.maxX(), b.maxY(), b.maxZ()));
                one.addProperty("pieces", start.getPieces().size());
                starts.add(one);
                if (starts.size() == KEEP) {
                    break;
                }
            }
            entry.add("starts", starts);
            sets.add(set.unwrapKey().orElseThrow().identifier().getPath(), entry);
        }
        return sets;
    }

    public static void main(String[] args) throws Exception {
        Loaded loaded = load();
        RegistryAccess all = loaded.all();
        JsonObject out = new JsonObject();
        for (String arg : args) {
            long seed = Long.parseLong(arg);
            JsonObject bySeed = new JsonObject();
            for (Holder.Reference<FlatLevelGeneratorPreset> preset
                : all.lookupOrThrow(Registries.FLAT_LEVEL_GENERATOR_PRESET).listElements().toList()) {
                bySeed.add(preset.key().identifier().getPath(), starts(loaded, preset.value().settings(), seed));
            }
            out.add(arg, bySeed);
        }
        System.out.println("JSON " + new GsonBuilder().create().toJson(out));
        System.exit(0);
    }
}
