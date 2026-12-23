import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.StringJoiner;
import java.util.TreeMap;
import net.minecraft.client.model.geom.LayerDefinitions;
import net.minecraft.client.model.geom.ModelLayerLocation;
import net.minecraft.client.model.geom.PartPose;
import net.minecraft.client.model.geom.builders.CubeDeformation;
import net.minecraft.client.model.geom.builders.LayerDefinition;
import net.minecraft.client.model.geom.builders.MeshDefinition;
import net.minecraft.client.model.geom.builders.PartDefinition;
import org.joml.Vector3fc;

/**
 * The boxes of the client's own entity models: for each model layer named on
 * the command line, its texture size and every part with its PartPose and its
 * boxes, each as [origin, size, deformation, texOffs, mirrored]. Numbers only.
 *
 * <p>Compile and run it against the client jar and the libraries beside it, on
 * a sandbox started from the voxelcraft-javaref snapshot:
 * {@code java -cp ... JavaModelLayers OUTPUT.json allay#main cat#main ...}
 */
public final class JavaModelLayers {
    private static Object field(Object owner, String name) throws ReflectiveOperationException {
        Field field = owner.getClass().getDeclaredField(name);
        field.setAccessible(true);
        return field.get(owner);
    }

    private static String number(float value) {
        return value == Math.rint(value) ? Integer.toString((int) value) : Float.toString(value);
    }

    private static String list(float... values) {
        StringJoiner out = new StringJoiner(",", "[", "]");
        for (float value : values) {
            out.add(number(value));
        }
        return out.toString();
    }

    private static String list(Vector3fc value) {
        return list(value.x(), value.y(), value.z());
    }

    private static String box(Object cube) throws ReflectiveOperationException {
        CubeDeformation grow = (CubeDeformation) field(cube, "grow");
        Object uv = field(cube, "texCoord");
        return "["
            + String.join(
                ",",
                list((Vector3fc) field(cube, "origin")),
                list((Vector3fc) field(cube, "dimensions")),
                list((float) field(grow, "growX"), (float) field(grow, "growY"), (float) field(grow, "growZ")),
                list((float) field(uv, "u"), (float) field(uv, "v")),
                field(cube, "mirror").toString())
            + "]";
    }

    private static void parts(StringJoiner out, String path, PartDefinition part) throws ReflectiveOperationException {
        PartPose pose = (PartPose) field(part, "partPose");
        StringJoiner boxes = new StringJoiner(",", "[", "]");
        for (Object cube : (List<?>) field(part, "cubes")) {
            boxes.add(box(cube));
        }
        out.add(
            "    {\"part\":\"" + path + "\",\"at\":" + list(pose.x(), pose.y(), pose.z())
                + ",\"rot\":" + list(pose.xRot(), pose.yRot(), pose.zRot())
                + ",\"scale\":" + list(pose.xScale(), pose.yScale(), pose.zScale())
                + ",\"boxes\":" + boxes + "}");
        TreeMap<String, PartDefinition> children = new TreeMap<>();
        for (Map.Entry<String, PartDefinition> child : part.getChildren()) {
            children.put(child.getKey(), child.getValue());
        }
        for (Map.Entry<String, PartDefinition> child : children.entrySet()) {
            parts(out, path.isEmpty() ? child.getKey() : path + "/" + child.getKey(), child.getValue());
        }
    }

    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        TreeMap<String, LayerDefinition> all = new TreeMap<>();
        for (Map.Entry<ModelLayerLocation, LayerDefinition> e : LayerDefinitions.createRoots().entrySet()) {
            all.put(e.getKey().toString().replace("minecraft:", ""), e.getValue());
        }
        StringJoiner out = new StringJoiner(",\n", "{\n", "\n}\n");
        for (int i = 1; i < args.length; i++) {
            LayerDefinition layer = all.get(args[i]);
            if (layer == null) {
                throw new IllegalArgumentException("no model layer " + args[i]);
            }
            Object sheet = field(layer, "material");
            StringJoiner parts = new StringJoiner(",\n");
            parts(parts, "", ((MeshDefinition) field(layer, "mesh")).getRoot());
            out.add(
                "  \"" + args[i] + "\": {\"size\": [" + field(sheet, "xTexSize") + ", " + field(sheet, "yTexSize")
                    + "], \"parts\": [\n" + parts + "\n  ]}");
        }
        Files.writeString(Path.of(args[0]), out.toString());
    }
}
