import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.InputStreamReader;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.tags.BlockTags;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;

/**
 * Prints the block states that smother (`BlockState.isSuffocating` in a world with no other blocks
 * and no block entities), as JSON: a block all of whose states do maps to true, one only some of
 * whose states do to those states' properties. Blocks with none are left out.
 *
 * No data pack is loaded, so `#causes_suffocation`, the one tag `isSuffocating` reads, is bound
 * here from the jar's own `data/minecraft/tags/block`.
 *
 * With a server's jar and libraries (docs/development.md, "Java reference on Boat"):
 *   javac -cp "$CP" -d out tools/JavaSuffocation.java && java -cp "$CP:out" JavaSuffocation
 */
public class JavaSuffocation {
    static void collect(String tag, Set<String> out) throws Exception {
        String path = "/data/minecraft/tags/block/" + tag + ".json";
        try (InputStreamReader in = new InputStreamReader(Bootstrap.class.getResourceAsStream(path))) {
            JsonObject json = JsonParser.parseReader(in).getAsJsonObject();
            for (JsonElement e : json.getAsJsonArray("values")) {
                String value = e.getAsString();
                if (value.startsWith("#")) {
                    collect(value.substring(value.indexOf(':') + 1), out);
                } else {
                    out.add(value);
                }
            }
        }
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        Set<String> tagged = new TreeSet<>();
        collect("causes_suffocation", tagged);
        Method bind = Holder.Reference.class.getDeclaredMethod("bindTags", Collection.class);
        bind.setAccessible(true);
        for (String id : tagged) {
            Holder<Block> holder = BuiltInRegistries.BLOCK.get(Identifier.parse(id)).orElseThrow();
            bind.invoke(holder, List.of(BlockTags.CAUSES_SUFFOCATION));
        }
        TreeMap<String, Object> out = new TreeMap<>();
        for (Block block : BuiltInRegistries.BLOCK) {
            List<String> states = new ArrayList<>();
            int all = 0;
            for (BlockState state : block.getStateDefinition().getPossibleStates()) {
                all++;
                if (state.isSuffocating(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)) {
                    String text = state.toString();
                    int at = text.indexOf('[');
                    states.add(at < 0 ? "" : text.substring(at + 1, text.length() - 1));
                }
            }
            if (!states.isEmpty()) {
                out.put(BuiltInRegistries.BLOCK.getKey(block).getPath(), states.size() == all ? true : states);
            }
        }
        Gson gson = new GsonBuilder().disableHtmlEscaping().create();
        System.out.println("JSON" + gson.toJson(out));
    }
}
