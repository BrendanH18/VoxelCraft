// Trace walking mobs tick by tick on the vanilla Java 26.3 server.
//
// Run by tools/extract_java_ground_walk_fixtures.py, which puts the
// unpacked official server jar and its libraries on the class path. This
// starts the dedicated server in this JVM, freezes its tick, builds each
// scene of the spec (argument 1) in the overworld, spawns the scene's mob
// with no goals, starts its navigation with `PathNavigation.moveTo` and
// then ticks only that mob (`ServerLevel.tickNonPassenger`), printing one
// JSON line per scene: the path's nodes and, after each tick, the mob's
// position, motion, yaw, ground and collision flags and its move control's
// wanted position. Every number is the server's own double (floats are
// widened), so the fixture keeps Java's exact values.
//
// Original VoxelCraft code (MIT OR Apache-2.0); nothing here is copied from
// the game.

import com.google.gson.Gson;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.atomic.AtomicReference;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.ai.goal.GoalSelector;
import net.minecraft.world.entity.ai.control.MoveControl;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.pathfinder.Path;
import net.minecraft.world.phys.Vec3;

public final class GroundWalkTrace {
    private GroundWalkTrace() {}

    public static void main(String[] args) throws Exception {
        JsonArray scenes = JsonParser.parseString(Files.readString(java.nio.file.Path.of(args[0]))).getAsJsonArray();
        Thread boot = new Thread(() -> {
            try {
                net.minecraft.server.Main.main(new String[] {"--nogui"});
            } catch (Exception e) {
                e.printStackTrace();
                System.exit(2);
            }
        }, "trace boot");
        boot.start();
        MinecraftServer server = findServer();
        while (!server.isReady() || server.getTickCount() < 5) {
            Thread.sleep(100);
        }
        List<String> out = new ArrayList<>();
        server.submit(() -> {
            server.tickRateManager().setFrozen(true);
            for (JsonElement scene : scenes) {
                out.add(run(server.overworld(), scene.getAsJsonObject()));
            }
        }).join();
        for (String line : out) {
            System.out.println("TRACE " + line);
        }
        System.out.flush();
        Runtime.getRuntime().halt(0);
    }

    /** The server the boot thread spun up: `MinecraftServer.spin` hands
     * its "Server thread" a task holding the server's reference. */
    private static MinecraftServer findServer() throws Exception {
        for (int attempt = 0; attempt < 6000; attempt++) {
            for (Thread t : Thread.getAllStackTraces().keySet()) {
                if (!"Server thread".equals(t.getName())) {
                    continue;
                }
                Object task = threadTask(t);
                for (Field f : task.getClass().getDeclaredFields()) {
                    f.setAccessible(true);
                    if (f.get(task) instanceof AtomicReference<?> ref && ref.get() instanceof MinecraftServer s) {
                        return s;
                    }
                }
            }
            Thread.sleep(100);
        }
        throw new IllegalStateException("no server thread");
    }

    private static Object threadTask(Thread t) throws Exception {
        try {
            Field holder = Thread.class.getDeclaredField("holder");
            holder.setAccessible(true);
            Object h = holder.get(t);
            Field task = h.getClass().getDeclaredField("task");
            task.setAccessible(true);
            return task.get(h);
        } catch (NoSuchFieldException e) {
            Field target = Thread.class.getDeclaredField("target");
            target.setAccessible(true);
            return target.get(t);
        }
    }

    private static BlockState block(String id) {
        return BuiltInRegistries.BLOCK.getValue(Identifier.parse(id)).defaultBlockState();
    }

    private static BlockPos pos(JsonArray a) {
        return new BlockPos(a.get(0).getAsInt(), a.get(1).getAsInt(), a.get(2).getAsInt());
    }

    private static List<Double> vec(Vec3 v) {
        return List.of(v.x, v.y, v.z);
    }

    private static String run(ServerLevel level, JsonObject scene) {
        try {
            return trace(level, scene);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    private static String trace(ServerLevel level, JsonObject scene) throws ReflectiveOperationException {
        // Load and clear the scene's area, then lay its blocks (no updates,
        // no neighbour shape changes: flags 2 | 16).
        JsonArray area = scene.getAsJsonArray("area");
        BlockPos lo = pos(area.get(0).getAsJsonArray());
        BlockPos hi = pos(area.get(1).getAsJsonArray());
        for (int cx = lo.getX() >> 4; cx <= hi.getX() >> 4; cx++) {
            for (int cz = lo.getZ() >> 4; cz <= hi.getZ() >> 4; cz++) {
                level.setChunkForced(cx, cz, true);
                level.getChunk(cx, cz);
            }
        }
        BlockState air = block("minecraft:air");
        for (BlockPos p : BlockPos.betweenClosed(lo, hi)) {
            level.setBlock(p, air, 2 | 16, 0);
        }
        for (JsonElement e : scene.getAsJsonArray("fills")) {
            JsonArray fill = e.getAsJsonArray();
            BlockState state = block(fill.get(0).getAsString());
            for (BlockPos p : BlockPos.betweenClosed(pos(fill.get(1).getAsJsonArray()), pos(fill.get(2).getAsJsonArray()))) {
                level.setBlock(p, state, 2 | 16, 0);
            }
        }
        EntityType<?> type = BuiltInRegistries.ENTITY_TYPE.getValue(Identifier.parse(scene.get("kind").getAsString()));
        Mob mob = (Mob) type.create(level, EntitySpawnReason.COMMAND);
        JsonArray start = scene.getAsJsonArray("pos");
        mob.snapTo(start.get(0).getAsDouble(), start.get(1).getAsDouble(), start.get(2).getAsDouble(),
            scene.get("yrot").getAsFloat(), 0.0F);
        level.addFreshEntity(mob);
        for (String name : new String[] {"goalSelector", "targetSelector"}) {
            Field f = Mob.class.getDeclaredField(name);
            f.setAccessible(true);
            ((GoalSelector) f.get(mob)).removeAllGoals(goal -> true);
        }
        mob.setOnGround(scene.has("on_ground") ? scene.get("on_ground").getAsBoolean() : true);
        Field jumping = LivingEntity.class.getDeclaredField("jumping");
        jumping.setAccessible(true);

        Map<String, Object> result = new LinkedHashMap<>();
        result.put("name", scene.get("name").getAsString());
        List<Object> ticks = new ArrayList<>();
        List<Object> path = new ArrayList<>();
        int count = scene.get("ticks").getAsInt();
        for (int tick = 0; tick < count; tick++) {
            for (JsonElement e : scene.has("events") ? scene.getAsJsonArray("events") : new JsonArray()) {
                JsonObject ev = e.getAsJsonObject();
                if (ev.get("tick").getAsInt() != tick) {
                    continue;
                }
                switch (ev.get("do").getAsString()) {
                    case "move_to" -> {
                        JsonArray to = ev.getAsJsonArray("to");
                        mob.getNavigation().moveTo(to.get(0).getAsDouble(), to.get(1).getAsDouble(),
                            to.get(2).getAsDouble(), ev.get("speed").getAsDouble());
                        Path p = mob.getNavigation().getPath();
                        path.clear();
                        if (p != null) {
                            for (int i = 0; i < p.getNodeCount(); i++) {
                                BlockPos n = p.getNodePos(i);
                                path.add(List.of(n.getX(), n.getY(), n.getZ()));
                            }
                        }
                    }
                    case "knockback" -> mob.knockback(ev.get("power").getAsDouble(), ev.get("x").getAsDouble(),
                        ev.get("z").getAsDouble(), null, 0.0F);
                    case "motion" -> {
                        JsonArray m = ev.getAsJsonArray("motion");
                        mob.setDeltaMovement(m.get(0).getAsDouble(), m.get(1).getAsDouble(), m.get(2).getAsDouble());
                    }
                    case "stop" -> mob.getNavigation().stop();
                    default -> throw new IllegalArgumentException(ev.toString());
                }
            }
            Vec3 before = mob.getDeltaMovement();
            level.tickNonPassenger(mob);
            MoveControl<?> control = mob.getMoveControl();
            Map<String, Object> t = new LinkedHashMap<>();
            t.put("motion_in", vec(before));
            t.put("pos", vec(mob.position()));
            t.put("motion", vec(mob.getDeltaMovement()));
            t.put("yrot", (double) mob.getYRot());
            t.put("on_ground", mob.onGround());
            t.put("horizontal_collision", mob.horizontalCollision);
            t.put("zza", (double) mob.zza);
            t.put("speed", (double) mob.getSpeed());
            t.put("jumping", jumping.getBoolean(mob));
            t.put("wanted", List.of(control.getWantedX(), control.getWantedY(), control.getWantedZ()));
            t.put("path_index", mob.getNavigation().getPath() == null ? -1 : mob.getNavigation().getPath().getNextNodeIndex());
            ticks.add(t);
        }
        result.put("path", path);
        result.put("ticks", ticks);
        mob.discard();
        return new Gson().toJson(result);
    }
}
