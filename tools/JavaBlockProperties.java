import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.TreeSet;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;

/**
 * Query every Java 26.4.1 block state in an empty level. Only properties that change one of the
 * answers are needed to identify a state. Group blocks with the same answers, sorted by first id.
 * Run on the voxelcraft-javaref snapshot with the unpacked server and libraries on the classpath:
 *   java -cp "$CP" JavaBlockProperties.java block_properties.json
 */
public class JavaBlockProperties {
    static List<Object> facts(BlockState state) {
        var level = EmptyBlockGetter.INSTANCE;
        var pos = BlockPos.ZERO;
        return List.of(state.getMapColor(level, pos).id, state.isRedstoneConductor(level, pos),
                       state.getLightEmission());
    }

    static <T extends Comparable<T>> String value(BlockState s, Property<T> key) {
        return key.getName() + "=" + key.getName(s.getValue(key));
    }

    record Group(String instrument, Map<String, List<Object>> states) {}

    static Group group(Block block) {
        var states = block.getStateDefinition().getPossibleStates();
        var instrument = block.defaultBlockState().instrument();
        var keys = block.getStateDefinition().getProperties().stream()
            .filter(k -> states.stream().anyMatch(s -> !facts(s).equals(facts(s.cycle(k)))))
            .toList();
        var table = new TreeMap<String, List<Object>>();
        for (var s : states) {
            String key = String.join(",", keys.stream().map(k -> value(s, k)).toList());
            var facts = facts(s);
            var previous = table.put(key, facts);
            if (s.instrument() != instrument || (previous != null && !previous.equals(facts))) {
                throw new IllegalStateException("unrepresented state " + s);
            }
        }
        return new Group(instrument.getSerializedName(), table);
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        String version = SharedConstants.getCurrentVersion().id();
        if (!version.equals("26.4.1")) {
            throw new IllegalArgumentException("expected the Java 26.4.1 server, got " + version);
        }
        Bootstrap.bootStrap();
        var grouped = new HashMap<Group, List<String>>();
        var above = new TreeSet<String>();
        int count = 0;
        for (var block : BuiltInRegistries.BLOCK) {
            String id = BuiltInRegistries.BLOCK.getKey(block).getPath();
            var group = group(block);
            grouped.computeIfAbsent(group, k -> new ArrayList<>()).add(id);
            count += block.getStateDefinition().getPossibleStates().size();
            if (block.defaultBlockState().instrument().worksAboveNoteBlock()) {
                above.add(group.instrument());
            }
        }
        Gson gson = new GsonBuilder().disableHtmlEscaping().create();
        var rows = new TreeMap<String, String>();
        grouped.forEach((group, blocks) -> {
            blocks.sort(null);
            var row = gson.toJsonTree(group).getAsJsonObject();
            row.add("blocks", gson.toJsonTree(blocks));
            rows.put(blocks.getFirst(), gson.toJson(row));
        });
        String json = """
            {
              "reference": "Java 26.4.1 BlockState, tools/JavaBlockProperties.java",
              "state_count": %d,
              "works_above_note_block": %s,
              "fields": ["map_color", "redstone_conductor", "light_emission"],
              "groups": [
                %s
              ]
            }
            """.formatted(count, gson.toJson(above), String.join(",\n    ", rows.values()));
        Files.writeString(Path.of(args[0]), json);
    }
}
