import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.BiFunction;
import net.minecraft.SharedConstants;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Mirror;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;

/**
 * Writes tests/fixtures/java/26.3/block_transforms.json: for every 26.3 block whose states rotate or
 * mirror (`BlockState.rotate` and `BlockState.mirror`, which `/place template` applies to a
 * template's blocks), which of VoxelCraft's property rules (`commands::template`) gives Java's
 * result for every state of the block:
 *
 * <ul>
 *   <li>rotate "generic": a horizontal `facing` turns, `axis` x and z swap on a quarter turn,
 *       `rotation` (0-15) turns by four a quarter, the `north`/`east`/`south`/`west` properties
 *       turn round, and a rail `shape` or a jigsaw's `orientation` turns its directions;
 *   <li>mirror "generic": the same with `Mirror.mirror` (`axis` stays); "stairs": `StairBlock`'s
 *       rule (a facing across the mirror turns round, left and right shapes swap; front-back keeps
 *       inner shapes); "door": the facing's mirror and the hinge's other side.
 * </ul>
 *
 * A block left out keeps its state. A block no rule matches is listed under "unmatched" with the
 * transform, and keeps its state in VoxelCraft (the record names them).
 *
 * <p>Run with Java 25 in a Boat sandbox, with the unpacked 26.3 server's libraries and versions jars
 * on the class path: java -cp "$JARS" tools/JavaBlockTransforms.java block_transforms.json
 */
public class JavaBlockTransforms {
  static final Direction[] SIDES = {Direction.NORTH, Direction.EAST, Direction.SOUTH, Direction.WEST};

  static Map<String, String> values(BlockState s) {
    Map<String, String> out = new HashMap<>();
    for (Property<?> p : s.getProperties()) {
      out.put(p.getName(), name(s, p));
    }
    return out;
  }

  static <T extends Comparable<T>> String name(BlockState s, Property<T> p) {
    return p.getName(s.getValue(p));
  }

  static Direction horizontal(String v) {
    for (Direction d : SIDES) {
      if (d.getSerializedName().equals(v)) {
        return d;
      }
    }
    return null;
  }

  /** A word-wise turn of a value made of direction names ("north_east", "ascending_west"). */
  static String words(String v, java.util.function.Function<Direction, Direction> f) {
    String[] parts = v.split("_");
    for (int i = 0; i < parts.length; i++) {
      Direction d = horizontal(parts[i]);
      if (d == null && (parts[i].equals("up") || parts[i].equals("down"))) {
        continue;
      }
      if (d != null) {
        parts[i] = f.apply(d).getSerializedName();
      }
    }
    return String.join("_", parts);
  }

  /** `RailShape`'s names: north_south, east_west, then north or south before east or west. */
  static String railShape(String v, java.util.function.Function<Direction, Direction> f) {
    String turned = words(v, f);
    if (turned.startsWith("ascending_")) {
      return turned;
    }
    String[] p = turned.split("_");
    if (p.length != 2) {
      return turned;
    }
    boolean aZ = p[0].equals("north") || p[0].equals("south");
    boolean bZ = p[1].equals("north") || p[1].equals("south");
    if (aZ && bZ) {
      return "north_south";
    }
    if (!aZ && !bZ) {
      return "east_west";
    }
    return aZ ? p[0] + "_" + p[1] : p[1] + "_" + p[0];
  }

  static Map<String, String> generic(Map<String, String> in, java.util.function.Function<Direction, Direction> f, java.util.function.IntUnaryOperator turn16, boolean quarter) {
    Map<String, String> out = new HashMap<>(in);
    for (Map.Entry<String, String> e : in.entrySet()) {
      String k = e.getKey();
      String v = e.getValue();
      Direction d = horizontal(v);
      switch (k) {
        case "facing" -> {
          if (d != null) {
            out.put(k, f.apply(d).getSerializedName());
          }
        }
        case "axis" -> {
          if (quarter && v.equals("x")) {
            out.put(k, "z");
          } else if (quarter && v.equals("z")) {
            out.put(k, "x");
          }
        }
        case "rotation" -> out.put(k, Integer.toString(turn16.applyAsInt(Integer.parseInt(v))));
        case "shape" -> {
          if (!v.contains("left") && !v.contains("right") && !v.equals("straight")) {
            out.put(k, railShape(v, f));
          }
        }
        case "orientation" -> out.put(k, words(v, f));
        default -> {
          Direction side = horizontal(k);
          if (side != null) {
            out.put(f.apply(side).getSerializedName(), v);
          }
        }
      }
    }
    return out;
  }

  static Map<String, String> rotate(Map<String, String> in, Rotation r) {
    boolean quarter = r == Rotation.CLOCKWISE_90 || r == Rotation.COUNTERCLOCKWISE_90;
    return generic(in, r::rotate, v -> r.rotate(v, 16), quarter);
  }

  static Map<String, String> mirror(Map<String, String> in, Mirror m) {
    return generic(in, m::mirror, v -> m.mirror(v, 16), false);
  }

  static Map<String, String> stairs(Map<String, String> in, Mirror m) {
    Map<String, String> out = new HashMap<>(in);
    Direction d = horizontal(in.get("facing"));
    if (d == null) {
      return out;
    }
    boolean across = (m == Mirror.LEFT_RIGHT && d.getAxis() == Direction.Axis.Z) || (m == Mirror.FRONT_BACK && d.getAxis() == Direction.Axis.X);
    if (!across) {
      return out;
    }
    out.put("facing", d.getOpposite().getSerializedName());
    String shape = in.get("shape");
    String swapped = switch (shape) {
      case "outer_left" -> "outer_right";
      case "outer_right" -> "outer_left";
      case "inner_left" -> m == Mirror.LEFT_RIGHT ? "inner_right" : "inner_left";
      case "inner_right" -> m == Mirror.LEFT_RIGHT ? "inner_left" : "inner_right";
      default -> shape;
    };
    out.put("shape", swapped);
    return out;
  }

  static Map<String, String> door(Map<String, String> in, Mirror m) {
    Map<String, String> out = mirror(in, m);
    if (m != Mirror.NONE) {
      out.put("hinge", in.get("hinge").equals("left") ? "right" : "left");
    }
    return out;
  }

  static boolean all(Block b, java.util.function.Function<BlockState, BlockState> java, java.util.function.Function<Map<String, String>, Map<String, String>> ours) {
    for (BlockState s : b.getStateDefinition().getPossibleStates()) {
      if (!values(java.apply(s)).equals(ours.apply(values(s)))) {
        return false;
      }
    }
    return true;
  }

  static boolean unchanged(Block b, java.util.function.Function<BlockState, BlockState> java) {
    return all(b, java, m -> m);
  }

  public static void main(String[] args) throws Exception {
    SharedConstants.tryDetectVersion();
    Bootstrap.bootStrap();
    StringBuilder out = new StringBuilder();
    out.append("{\n\"reference\":\"Minecraft Java Edition 26.3\",\n\"source\":\"tools/JavaBlockTransforms.java\",\n\"blocks\":{\n");
    List<String> lines = new ArrayList<>();
    List<String> unmatched = new ArrayList<>();
    Rotation[] turns = {Rotation.CLOCKWISE_90, Rotation.CLOCKWISE_180, Rotation.COUNTERCLOCKWISE_90};
    Mirror[] mirrors = {Mirror.LEFT_RIGHT, Mirror.FRONT_BACK};
    for (Block b : BuiltInRegistries.BLOCK) {
      String id = BuiltInRegistries.BLOCK.getKey(b).getPath();
      String rotate = "none";
      boolean rotates = false;
      boolean rotateGeneric = true;
      for (Rotation r : turns) {
        rotates |= !unchanged(b, s -> s.rotate(r));
        rotateGeneric &= all(b, s -> s.rotate(r), m -> rotate(m, r));
      }
      if (rotates) {
        if (rotateGeneric) {
          rotate = "generic";
        } else {
          unmatched.add("\"" + id + " rotate\"");
        }
      }
      String mirror = "none";
      boolean mirrors_ = false;
      for (Mirror m : mirrors) {
        mirrors_ |= !unchanged(b, s -> s.mirror(m));
      }
      if (mirrors_) {
        String found = null;
        Map<String, BiFunction<Map<String, String>, Mirror, Map<String, String>>> rules = new java.util.LinkedHashMap<>();
        rules.put("generic", JavaBlockTransforms::mirror);
        rules.put("stairs", JavaBlockTransforms::stairs);
        rules.put("door", JavaBlockTransforms::door);
        for (Map.Entry<String, BiFunction<Map<String, String>, Mirror, Map<String, String>>> rule : rules.entrySet()) {
          boolean ok = true;
          for (Mirror m : mirrors) {
            try {
              ok &= all(b, s -> s.mirror(m), v -> rule.getValue().apply(v, m));
            } catch (RuntimeException e) {
              ok = false;
            }
          }
          if (ok) {
            found = rule.getKey();
            break;
          }
        }
        if (found == null) {
          unmatched.add("\"" + id + " mirror\"");
        } else {
          mirror = found;
        }
      }
      if (!rotate.equals("none") || !mirror.equals("none")) {
        lines.add("\"" + id + "\":[\"" + rotate + "\",\"" + mirror + "\"]");
      }
    }
    out.append(String.join(",\n", lines)).append("\n},\n\"unmatched\":[").append(String.join(",", unmatched)).append("]\n}\n");
    Files.writeString(Path.of(args[0]), out.toString());
    System.out.println(lines.size() + " blocks, unmatched " + unmatched);
  }
}
