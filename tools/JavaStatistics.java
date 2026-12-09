import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.chat.Component;
import net.minecraft.server.Bootstrap;
import net.minecraft.stats.StatFormatter;
import net.minecraft.stats.Stats;
import net.minecraft.world.item.BlockItem;

/**
 * Writes tests/fixtures/java/<version>/statistics.json: the registry order of Java's items, blocks,
 * entity types and custom statistics, which the Statistics screen's rows follow, and what Java's
 * number formatters make of some values.
 *
 * Run with Java 25 in a Boat sandbox, with the unpacked server's libraries and versions jars on the
 * class path: java -cp "$JARS" tools/JavaStatistics.java statistics.json [version]. The version
 * (default 26.3) only names the reference; v1.9 Track 6 ran it against 26.4's server.
 *
 * An item is "id" without a block, "id=" with the block of the same name, or "id=block". A block is
 * "id" when its item has the same name, or "id=item".
 */
public class JavaStatistics {
  static final int[] VALUES = {
    0, 1, 5, 7, 20, 49, 50, 51, 52, 99, 100, 149, 1201, 12345, 36000, 36001, 50000, 50001, 72000, 123456,
    1234567, 1728000, 630720000, Integer.MAX_VALUE
  };
  static final StatFormatter[] FORMATTERS = {
    StatFormatter.DEFAULT, StatFormatter.DIVIDE_BY_TEN, StatFormatter.DISTANCE, StatFormatter.TIME
  };
  static final String[] NAMES = {"default", "tenths", "distance", "time"};

  static String strings(List<String> list) {
    return "[\"" + String.join("\",\"", list) + "\"]";
  }

  public static void main(String[] args) throws Exception {
    SharedConstants.tryDetectVersion();
    Bootstrap.bootStrap();
    List<String> items = new ArrayList<>();
    for (var item : BuiltInRegistries.ITEM) {
      String id = BuiltInRegistries.ITEM.getKey(item).getPath();
      if (item instanceof BlockItem b) {
        String block = BuiltInRegistries.BLOCK.getKey(b.getBlock()).getPath();
        id += "=" + (block.equals(id) ? "" : block);
      }
      items.add(id);
    }
    List<String> blocks = new ArrayList<>();
    for (var block : BuiltInRegistries.BLOCK) {
      String id = BuiltInRegistries.BLOCK.getKey(block).getPath();
      String item = BuiltInRegistries.ITEM.getKey(block.asItem()).getPath();
      blocks.add(item.equals(id) ? id : id + "=" + item);
    }
    List<String> entities = new ArrayList<>();
    for (var type : BuiltInRegistries.ENTITY_TYPE) {
      entities.add(BuiltInRegistries.ENTITY_TYPE.getKey(type).getPath() + "=" + type.getDescription().getString());
    }
    List<String> custom = new ArrayList<>();
    for (var id : BuiltInRegistries.CUSTOM_STAT) {
      String shown = Stats.CUSTOM.get(id).format(1234567);
      for (int f = 0; f < FORMATTERS.length; f++) {
        if (FORMATTERS[f].format(1234567).equals(shown)) {
          String name = Component.translatable("stat.minecraft." + id.getPath()).getString();
          custom.add(id.getPath() + "=" + NAMES[f] + "=" + name);
        }
      }
    }
    List<String> formats = new ArrayList<>();
    for (int f = 0; f < FORMATTERS.length; f++) {
      for (int value : VALUES) {
        formats.add(NAMES[f] + "=" + value + "=" + FORMATTERS[f].format(value));
      }
    }
    Files.writeString(
        Path.of(args[0]),
        "{\n\"reference\":\"Minecraft Java Edition " + (args.length > 1 ? args[1] : "26.3") + "\",\n\"source\":\"tools/JavaStatistics.java\",\n\"items\":"
            + strings(items) + ",\n\"blocks\":" + strings(blocks) + ",\n\"entities\":" + strings(entities)
            + ",\n\"custom\":" + strings(custom) + ",\n\"formats\":" + strings(formats) + "\n}\n");
  }
}
