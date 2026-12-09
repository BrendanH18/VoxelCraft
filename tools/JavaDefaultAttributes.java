import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.ai.attributes.Attribute;
import net.minecraft.world.entity.ai.attributes.AttributeSupplier;
import net.minecraft.world.entity.ai.attributes.DefaultAttributes;
import net.minecraft.world.entity.ai.attributes.RangedAttribute;

/**
 * Writes tests/fixtures/java/<version>/default_attributes.json: Java's attribute registry (id, default,
 * minimum and maximum, in registry order) and, for every entity type that has an attribute supplier
 * (`DefaultAttributes`), the base value of each attribute it holds.
 *
 * Run with Java 25 in a Boat sandbox, with the unpacked server's libraries and versions jars on the
 * class path: java -cp "$JARS" tools/JavaDefaultAttributes.java default_attributes.json 26.4 (the
 * version names the reference line and defaults to 26.3; v1.9 Track 4 wrote 26.4's, which adds the
 * frostbite).
 *
 * "living" names the attributes every supplier holds (`LivingEntity.createLivingAttributes`). An
 * entity's line has the other attributes it holds ("also") and the bases that differ from the
 * attribute's default ("base"), so the file stays small enough to read.
 */
public class JavaDefaultAttributes {
  static String number(double v) {
    return Double.toString(v);
  }

  @SuppressWarnings("unchecked")
  public static void main(String[] args) throws Exception {
    SharedConstants.tryDetectVersion();
    Bootstrap.bootStrap();
    StringBuilder out = new StringBuilder();
    String version = args.length > 1 ? args[1] : "26.3";
    out.append("{\n\"reference\":\"Minecraft Java Edition " + version + "\",\n\"source\":\"tools/JavaDefaultAttributes.java\",\n");
    out.append("\"attributes\":[\n");
    List<Holder<Attribute>> attributes = new ArrayList<>();
    BuiltInRegistries.ATTRIBUTE.listElements().forEach(attributes::add);
    for (int i = 0; i < attributes.size(); i++) {
      Attribute a = attributes.get(i).value();
      String id = BuiltInRegistries.ATTRIBUTE.getKey(a).getPath();
      RangedAttribute r = (RangedAttribute) a;
      out.append("{\"id\":\"").append(id).append("\",\"default\":").append(number(a.getDefaultValue()))
          .append(",\"min\":").append(number(r.getMinValue())).append(",\"max\":").append(number(r.getMaxValue()))
          .append("}").append(i + 1 < attributes.size() ? ",\n" : "\n");
    }
    List<AttributeSupplier> suppliers = new ArrayList<>();
    List<String> names = new ArrayList<>();
    for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
      if (DefaultAttributes.hasSupplier(type)) {
        suppliers.add(DefaultAttributes.getSupplier((EntityType<? extends LivingEntity>) type));
        names.add(BuiltInRegistries.ENTITY_TYPE.getKey(type).getPath());
      }
    }
    List<Holder<Attribute>> living = new ArrayList<>();
    for (Holder<Attribute> holder : attributes) {
      if (suppliers.stream().allMatch(s -> s.hasAttribute(holder))) {
        living.add(holder);
      }
    }
    List<String> livingIds = new ArrayList<>();
    for (Holder<Attribute> holder : living) {
      livingIds.add("\"" + BuiltInRegistries.ATTRIBUTE.getKey(holder.value()).getPath() + "\"");
    }
    out.append("],\n\"living\":[").append(String.join(",", livingIds)).append("],\n\"entities\":{\n");
    List<String> lines = new ArrayList<>();
    for (int i = 0; i < suppliers.size(); i++) {
      AttributeSupplier supplier = suppliers.get(i);
      List<String> also = new ArrayList<>();
      List<String> own = new ArrayList<>();
      for (Holder<Attribute> holder : attributes) {
        if (!supplier.hasAttribute(holder)) {
          continue;
        }
        String id = BuiltInRegistries.ATTRIBUTE.getKey(holder.value()).getPath();
        if (!living.contains(holder)) {
          also.add("\"" + id + "\"");
        }
        double base = supplier.getBaseValue(holder);
        if (base != holder.value().getDefaultValue()) {
          own.add("\"" + id + "\":" + number(base));
        }
      }
      lines.add("\"" + names.get(i) + "\":{\"also\":[" + String.join(",", also) + "],\"base\":{"
          + String.join(",", own) + "}}");
    }
    out.append(String.join(",\n", lines)).append("\n}\n}\n");
    Files.writeString(Path.of(args[0]), out.toString());
  }
}
