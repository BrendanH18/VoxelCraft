// Independent JDK oracle for the v1.0 second gap round's building-block track
// (R4): original code, behaviour data only.
// tools/extract_java_building_block_fixtures.py compiles it against the
// pinned Java 26.3 server jar (and the libraries its bundler carries) and
// runs it after `Bootstrap.bootStrap()`. It prints one JSON object per line:
//
// - `fire`: every registered block's `FireBlock` ignite and burn odds (the
//   maps `FireBlock.bootStrap` fills, read through `getIgniteOdds` and
//   `getBurnOdds` on the default state, and on the waterlogged state when the
//   block has one), and `BlockStateBase.ignitedByLava()`;
// - `water`: whether the block's states carry `WATERLOGGED`, and whether the
//   block is a `SimpleWaterloggedBlock`, `BucketPickup` or
//   `LiquidBlockContainer`;
// - `connect`: for every block, which sides an oak fence, a nether brick
//   fence, a cobblestone wall and a glass pane join it on, as
//   `FenceBlock.connectsTo`, `WallBlock.connectsTo` and
//   `IronBarsBlock.attachsTo` decide with the neighbour's
//   `isFaceSturdy(EmptyBlockGetter, pos, toward the connector)`. Each mask
//   has bit 0 for a neighbour north of the connector, then east, south and
//   west. When the masks depend on the neighbour's state, the line names the
//   fewest properties that determine them and gives the masks per value.
import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Set;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import net.minecraft.core.Holder;
import net.minecraft.core.Registry;
import net.minecraft.resources.Identifier;
import net.minecraft.tags.TagKey;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.BucketPickup;
import net.minecraft.world.level.block.FenceBlock;
import net.minecraft.world.level.block.FireBlock;
import net.minecraft.world.level.block.IronBarsBlock;
import net.minecraft.world.level.block.LiquidBlockContainer;
import net.minecraft.world.level.block.SimpleWaterloggedBlock;
import net.minecraft.world.level.block.WallBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
import net.minecraft.world.level.block.state.properties.Property;

public class JavaBuildingBlockVectors {
    static final Direction[] SIDES = {Direction.NORTH, Direction.EAST, Direction.SOUTH, Direction.WEST};

    static String name(Block block) {
        return BuiltInRegistries.BLOCK.getKey(block).getPath();
    }

    static Map<String, JsonObject> readTags(ZipFile jar, String kind) throws Exception {
        Map<String, JsonObject> tags = new HashMap<>();
        String prefix = "data/minecraft/tags/" + kind + "/";
        for (ZipEntry entry : java.util.Collections.list(jar.entries())) {
            String n = entry.getName();
            if (n.startsWith(prefix) && n.endsWith(".json")) {
                try (InputStream in = jar.getInputStream(entry)) {
                    tags.put(n.substring(prefix.length(), n.length() - 5),
                        JsonParser.parseReader(new InputStreamReader(in, StandardCharsets.UTF_8)).getAsJsonObject());
                }
            }
        }
        return tags;
    }

    static Set<String> members(Map<String, JsonObject> tags, String name, Map<String, Set<String>> done) {
        Set<String> cached = done.get(name);
        if (cached != null) {
            return cached;
        }
        Set<String> out = new HashSet<>();
        for (var value : tags.get(name).getAsJsonArray("values")) {
            String id = value.isJsonObject() ? value.getAsJsonObject().get("id").getAsString() : value.getAsString();
            if (id.startsWith("#minecraft:")) {
                out.addAll(members(tags, id.substring("#minecraft:".length()), done));
            } else {
                out.add(id.substring("minecraft:".length()));
            }
        }
        done.put(name, out);
        return out;
    }

    static <T> void bindTags(String kind, Registry<T> registry) throws Exception {
        java.net.URI jarUri = Blocks.class.getProtectionDomain().getCodeSource().getLocation().toURI();
        Map<String, Set<TagKey<T>>> byElement = new HashMap<>();
        try (ZipFile jar = new ZipFile(new java.io.File(jarUri))) {
            Map<String, JsonObject> tags = readTags(jar, kind);
            Map<String, Set<String>> done = new HashMap<>();
            for (String tag : tags.keySet()) {
                TagKey<T> key = TagKey.create(registry.key(), Identifier.withDefaultNamespace(tag));
                for (String element : members(tags, tag, done)) {
                    byElement.computeIfAbsent(element, e -> new HashSet<>()).add(key);
                }
            }
        }
        Method bind = Holder.Reference.class.getDeclaredMethod("bindTags", java.util.Collection.class);
        bind.setAccessible(true);
        for (T element : registry) {
            Holder.Reference<T> holder = registry.get(registry.getResourceKey(element).get()).get();
            bind.invoke(holder, byElement.getOrDefault(registry.getKey(element).getPath(), Set.of()));
        }
    }

    static Method wallConnects;

    /// The four connectors' masks for `neighbour`, packed 4 bits each:
    /// oak fence, nether brick fence, cobblestone wall, glass pane.
    static int masks(BlockState neighbour) throws Exception {
        FenceBlock oak = (FenceBlock) Blocks.OAK_FENCE;
        FenceBlock nether = (FenceBlock) Blocks.NETHER_BRICK_FENCE;
        WallBlock wall = (WallBlock) Blocks.COBBLESTONE_WALL;
        IronBarsBlock pane = (IronBarsBlock) Blocks.GLASS_PANE;
        int out = 0;
        for (int i = 0; i < 4; i++) {
            // The neighbour lies on side SIDES[i] of the connector, so the
            // face it shows the connector points the opposite way.
            Direction toward = SIDES[i].getOpposite();
            boolean sturdy = neighbour.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, toward);
            if (oak.connectsTo(neighbour, sturdy, toward)) out |= 1 << i;
            if (nether.connectsTo(neighbour, sturdy, toward)) out |= 1 << (4 + i);
            if ((Boolean) wallConnects.invoke(wall, neighbour, sturdy, toward)) out |= 1 << (8 + i);
            if (pane.attachsTo(neighbour, sturdy)) out |= 1 << (12 + i);
        }
        return out;
    }

    static JsonArray unpack(int v) {
        JsonArray a = new JsonArray();
        for (int k = 0; k < 4; k++) a.add((v >> (4 * k)) & 15);
        return a;
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    static String key(BlockState state, List<Property<?>> props) {
        StringBuilder sb = new StringBuilder();
        for (Property p : props) {
            if (sb.length() > 0) sb.append(',');
            sb.append(p.getName()).append('=').append(p.getName(state.getValue(p)));
        }
        return sb.toString();
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        // Bootstrap leaves tags unbound; fences and walls test theirs
        // (`#fences`, `#wooden_fences`, `#walls`), so bind the jar's.
        bindTags("block", BuiltInRegistries.BLOCK);
        wallConnects = WallBlock.class.getDeclaredMethod("connectsTo", BlockState.class, boolean.class, Direction.class);
        wallConnects.setAccessible(true);
        FireBlock fire = (FireBlock) Blocks.FIRE;
        Method ignite = FireBlock.class.getDeclaredMethod("getIgniteOdds", BlockState.class);
        Method burn = FireBlock.class.getDeclaredMethod("getBurnOdds", BlockState.class);
        ignite.setAccessible(true);
        burn.setAccessible(true);
        int blocks = 0;
        for (Block block : BuiltInRegistries.BLOCK) {
            blocks++;
            BlockState state = block.defaultBlockState();
            boolean wet = state.hasProperty(BlockStateProperties.WATERLOGGED);

            JsonObject f = new JsonObject();
            f.addProperty("type", "fire");
            f.addProperty("block", name(block));
            f.addProperty("ignite", (Integer) ignite.invoke(fire, state));
            f.addProperty("burn", (Integer) burn.invoke(fire, state));
            f.addProperty("lava", state.ignitedByLava());
            if (wet) {
                BlockState w = state.setValue(BlockStateProperties.WATERLOGGED, true);
                f.addProperty("wet_ignite", (Integer) ignite.invoke(fire, w));
                f.addProperty("wet_burn", (Integer) burn.invoke(fire, w));
            }
            System.out.println(f);

            JsonObject water = new JsonObject();
            water.addProperty("type", "water");
            water.addProperty("block", name(block));
            water.addProperty("waterlogged", wet);
            water.addProperty("simple_waterlogged", block instanceof SimpleWaterloggedBlock);
            water.addProperty("bucket_pickup", block instanceof BucketPickup);
            water.addProperty("liquid_container", block instanceof LiquidBlockContainer);
            System.out.println(water);

            List<BlockState> states = block.getStateDefinition().getPossibleStates();
            Map<BlockState, Integer> values = new LinkedHashMap<>();
            for (BlockState s : states) values.put(s, masks(s));
            JsonObject c = new JsonObject();
            c.addProperty("type", "connect");
            c.addProperty("block", name(block));
            if (values.values().stream().distinct().count() == 1) {
                c.add("all", unpack(values.get(state)));
            } else {
                List<Property<?>> all = new ArrayList<>(block.getStateDefinition().getProperties());
                List<Property<?>> chosen = null;
                for (int size = 1; size <= all.size() && chosen == null; size++) {
                    for (int bits = 0; bits < (1 << all.size()) && chosen == null; bits++) {
                        if (Integer.bitCount(bits) != size) continue;
                        List<Property<?>> subset = new ArrayList<>();
                        for (int i = 0; i < all.size(); i++) if ((bits & (1 << i)) != 0) subset.add(all.get(i));
                        Map<String, Integer> seen = new LinkedHashMap<>();
                        boolean ok = true;
                        for (Map.Entry<BlockState, Integer> e : values.entrySet()) {
                            Integer old = seen.putIfAbsent(key(e.getKey(), subset), e.getValue());
                            if (old != null && !old.equals(e.getValue())) {
                                ok = false;
                                break;
                            }
                        }
                        if (ok) chosen = subset;
                    }
                }
                JsonArray names = new JsonArray();
                for (Property<?> p : chosen) names.add(p.getName());
                c.add("props", names);
                JsonObject cases = new JsonObject();
                for (Map.Entry<BlockState, Integer> e : values.entrySet()) {
                    cases.add(key(e.getKey(), chosen), unpack(e.getValue()));
                }
                c.add("cases", cases);
            }
            System.out.println(c);
        }
        JsonObject summary = new JsonObject();
        summary.addProperty("type", "summary");
        summary.addProperty("blocks", blocks);
        System.out.println(summary);
    }
}
