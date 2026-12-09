import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;

/**
 * Independent JDK oracle for v1.9 Track 1 (ice and calcite blocks): original code, behaviour data
 * only. tools/extract_java_ice_calcite_fixtures.py runs it against the pinned Java 26.4 server jar
 * (and the libraries its bundler carries) after `Bootstrap.bootStrap()`, and writes one JSON object
 * per block it names: the block's class, its default state's destroy time, explosion resistance,
 * `requiresCorrectToolForDrops`, friction, speed and jump factors, sound set, map colour and note
 * block instrument, and its state properties with their values.
 *
 * <p>Run with Java 25: java -cp "$JARS" tools/JavaIceCalciteBlocks.java out.json id,id,...
 */
public class JavaIceCalciteBlocks {
  static String quote(String s) {
    return "\"" + s.replace("\\", "\\\\").replace("\"", "\\\"") + "\"";
  }

  static String number(float f) {
    return Float.toString(f);
  }

  public static void main(String[] args) throws Exception {
    SharedConstants.tryDetectVersion();
    Bootstrap.bootStrap();
    List<String> rows = new ArrayList<>();
    for (String id : args[1].split(",")) {
      Block b = BuiltInRegistries.BLOCK.getValue(Identifier.withDefaultNamespace(id));
      if (!BuiltInRegistries.BLOCK.getKey(b).getPath().equals(id)) {
        throw new IllegalArgumentException("no block " + id);
      }
      BlockState s = b.defaultBlockState();
      List<String> props = new ArrayList<>();
      for (Property<?> p : s.getProperties()) {
        List<String> values = new ArrayList<>();
        for (Object v : p.getPossibleValues()) {
          values.add(quote(name(p, v)));
        }
        props.add(quote(p.getName()) + ": [" + String.join(", ", values) + "]");
      }
      String sound = s.getSounds().map(k -> k.identifier().getPath()).orElse("");
      rows.add(
          "  "
              + quote(id)
              + ": {\"class\": "
              + quote(b.getClass().getSimpleName())
              + ", \"destroy_time\": "
              + number(b.defaultDestroyTime())
              + ", \"explosion_resistance\": "
              + number(b.getExplosionResistance())
              + ", \"requires_correct_tool\": "
              + s.requiresCorrectToolForDrops()
              + ", \"friction\": "
              + number(b.getFriction())
              + ", \"speed_factor\": "
              + number(b.getSpeedFactor())
              + ", \"jump_factor\": "
              + number(b.getJumpFactor())
              + ", \"sound_set\": "
              + quote(sound)
              + ", \"map_color\": "
              + b.defaultMapColor().id
              + ", \"instrument\": "
              + quote(s.instrument().getSerializedName())
              + ", \"states\": "
              + b.getStateDefinition().getPossibleStates().size()
              + ", \"properties\": {"
              + String.join(", ", props)
              + "}}");
    }
    Files.writeString(Path.of(args[0]), "{\n" + String.join(",\n", rows) + "\n}\n");
  }

  @SuppressWarnings({"unchecked", "rawtypes"})
  static String name(Property p, Object v) {
    return p.getName((Comparable) v);
  }
}
