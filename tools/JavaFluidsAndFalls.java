import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.InputStreamReader;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.tags.BlockTags;
import net.minecraft.tags.TagKey;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.context.DirectionalPlaceContext;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.FallingBlock;
import net.minecraft.world.level.block.LiquidBlockContainer;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;
import net.minecraft.world.level.material.FlowingFluid;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.shapes.CollisionContext;
import net.minecraft.world.phys.shapes.VoxelShape;

/**
 * Prints what a fluid and a falling block do at every block state, as Java's own classes answer it,
 * in a world with no other blocks:
 *
 * <ul>
 *   <li>`washed`: flowing fluid may enter the state's cell and destroys it: in
 *       `#washed_away_by_fluids` and no `LiquidBlockContainer` (`FlowingFluid.canHoldAnyFluid` and
 *       `canHoldSpecificFluid`). For those, `closed` names the sides `FlowingFluid.canPassThroughWall`
 *       doesn't let fluid in or out by ("in down" is fluid that falls into it).
 *   <li>`bucket`: a bucket of either fluid may destroy it (`BlockState.canBeReplaced(Fluid)`).
 *   <li>`free`: sand over it starts to fall (`FallingBlock.isFree`).
 *   <li>`gives_way`: a falling block may take its cell (`canBeReplaced` of the context
 *       `FallingBlockEntity.tick` builds).
 *   <li>`rest`: how high over the bottom of its cell a falling block that comes from above rests, in
 *       sixteenths, or none when it falls through.
 * </ul>
 *
 * A block's states are named by the properties that make a difference, and blocks that answer alike
 * stand together. No data pack is loaded: the two tags these ask are bound from the jar's own data.
 *
 * With a server's jar and libraries (docs/development.md, "Java reference on Boat"):
 *   javac -cp "$CP" -d out tools/JavaFluidsAndFalls.java && java -cp "$CP:out" JavaFluidsAndFalls
 */
public class JavaFluidsAndFalls {
    /** A level that holds one block, for the context a falling block asks with. Never constructed. */
    static final class One extends ServerLevel {
        BlockState state;

        One() {
            super(null, null, null, null, null, null, null, false);
        }

        @Override
        public BlockState getBlockState(BlockPos pos) {
            return state;
        }
    }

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

    static Method passes;

    static boolean passes(Direction to, BlockState from, BlockState into) throws Exception {
        BlockGetter empty = EmptyBlockGetter.INSTANCE;
        BlockPos at = BlockPos.ZERO;
        return (boolean) passes.invoke(null, to, empty, at, from, at.relative(to), into);
    }

    static String facts(BlockState state, One level) throws Exception {
        List<String> out = new ArrayList<>();
        boolean container = state.getBlock() instanceof LiquidBlockContainer;
        if (state.is(BlockTags.WASHED_AWAY_BY_FLUIDS) && !container && !state.isAir() && !state.liquid()) {
            out.add("washed");
            BlockState air = Blocks.AIR.defaultBlockState();
            for (Direction to : Direction.values()) {
                if (to != Direction.UP && !passes(to, air, state)) {
                    out.add("closed in " + to.getName());
                }
                if (to != Direction.UP && !passes(to, state, air)) {
                    out.add("closed out " + to.getName());
                }
            }
        }
        if (container) {
            out.add("container");
        }
        if (state.canBeReplaced(Fluids.WATER) != state.canBeReplaced(Fluids.LAVA)) {
            throw new IllegalStateException("fluids differ at " + state);
        }
        if (state.canBeReplaced(Fluids.WATER)) {
            out.add("bucket");
        }
        if (FallingBlock.isFree(state)) {
            out.add("free");
        }
        level.state = state;
        BlockPos at = BlockPos.ZERO;
        if (state.canBeReplaced(new DirectionalPlaceContext(level, at, Direction.DOWN, ItemStack.EMPTY, Direction.UP))) {
            out.add("gives_way");
        }
        // `PowderSnowBlock.getCollisionShape` holds a falling block up at its whole height, and
        // `ScaffoldingBlock` whoever comes from above. The others don't ask who it is.
        CollisionContext above = CollisionContext.positionContext(8);
        VoxelShape shape = state.getCollisionShape(EmptyBlockGetter.INSTANCE, at, above);
        double rest = state.is(Blocks.POWDER_SNOW) ? 1 : -1;
        for (AABB box : shape.toAabbs()) {
            // The 0.98 wide box, centred on the cell.
            if (box.minX < 0.99 && box.maxX > 0.01 && box.minZ < 0.99 && box.maxZ > 0.01) {
                rest = Math.max(rest, box.maxY);
            }
        }
        if (rest > 0) {
            double sixteenths = rest * 16;
            out.add("rest " + (sixteenths == Math.rint(sixteenths) ? String.valueOf((int) sixteenths) : String.valueOf(sixteenths)));
        }
        return String.join(", ", out);
    }

    /** The properties of `block` that change what `facts` says, and its answer for each of their values. */
    static TreeMap<String, String> table(Block block, One level) throws Exception {
        Map<BlockState, String> facts = new java.util.LinkedHashMap<>();
        for (BlockState state : block.getStateDefinition().getPossibleStates()) {
            facts.put(state, facts(state, level));
        }
        List<Property<?>> kept = new ArrayList<>(block.getStateDefinition().getProperties());
        for (Property<?> property : List.copyOf(kept)) {
            List<Property<?>> fewer = new ArrayList<>(kept);
            fewer.remove(property);
            Map<String, String> seen = new TreeMap<>();
            boolean same = true;
            for (var e : facts.entrySet()) {
                String was = seen.put(name(e.getKey(), fewer), e.getValue());
                same &= was == null || was.equals(e.getValue());
            }
            if (same) {
                kept = fewer;
            }
        }
        TreeMap<String, String> out = new TreeMap<>();
        for (var e : facts.entrySet()) {
            out.put(name(e.getKey(), kept), e.getValue());
        }
        return out;
    }

    static <T extends Comparable<T>> String value(BlockState state, Property<T> property) {
        return property.getName() + "=" + property.getName(state.getValue(property));
    }

    static String name(BlockState state, List<Property<?>> properties) {
        List<String> out = new ArrayList<>();
        for (Property<?> property : properties) {
            out.add(value(state, property));
        }
        return String.join(",", out);
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        Method bind = Holder.Reference.class.getDeclaredMethod("bindTags", Collection.class);
        bind.setAccessible(true);
        Map<String, Set<TagKey<Block>>> tags = new TreeMap<>();
        for (TagKey<Block> tag : List.of(BlockTags.WASHED_AWAY_BY_FLUIDS, BlockTags.FIRE)) {
            Set<String> ids = new TreeSet<>();
            collect(tag.location().getPath(), ids);
            for (String id : ids) {
                tags.computeIfAbsent(id, k -> new HashSet<>()).add(tag);
            }
        }
        for (Block block : BuiltInRegistries.BLOCK) {
            Identifier id = BuiltInRegistries.BLOCK.getKey(block);
            bind.invoke(BuiltInRegistries.BLOCK.get(id).orElseThrow(), tags.getOrDefault(id.toString(), Set.of()));
        }
        for (Method m : FlowingFluid.class.getDeclaredMethods()) {
            if (m.getName().equals("canPassThroughWall")) {
                passes = m;
                m.setAccessible(true);
            }
        }
        Field unsafe = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
        unsafe.setAccessible(true);
        One level = (One) ((sun.misc.Unsafe) unsafe.get(null)).allocateInstance(One.class);

        Map<TreeMap<String, String>, List<String>> alike = new java.util.HashMap<>();
        for (Block block : BuiltInRegistries.BLOCK) {
            alike.computeIfAbsent(table(block, level), k -> new ArrayList<>()).add(BuiltInRegistries.BLOCK.getKey(block).getPath());
        }
        List<Map<String, Object>> groups = new ArrayList<>();
        for (var e : alike.entrySet()) {
            e.getValue().sort(null);
            groups.add(new java.util.LinkedHashMap<>(Map.of("blocks", e.getValue())));
            groups.getLast().put("states", e.getKey());
        }
        groups.sort(java.util.Comparator.comparing(g -> ((List<?>) g.get("blocks")).get(0).toString()));
        Gson gson = new GsonBuilder().disableHtmlEscaping().create();
        System.out.println("JSON" + gson.toJson(groups));
    }
}
