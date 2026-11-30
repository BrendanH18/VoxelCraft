// R8 (2026-11-29): the random sources VoxelCraft's generation 7 scattered
// structures draw from, printed by the official Java 26.3 server's own
// classes for seed 12345: `worldgen_region_random` at three chunk corners
// (WorldGenRegion.getRandom), the decoration random of three structures
// (ChunkGenerator.applyBiomeDecoration's setDecorationSeed and
// setFeatureSeed) and the large-feature random (Structure.GenerationContext
// .makeRandom). `world::temples::scattered::tests::random_sources_match_java`
// pins the output. Compile and run against the verified jar and its bundled
// libraries with JDK 25:
//   javac -cp "$CP" tools/JavaScatteredRandoms.java && java -cp "$CP:tools" JavaScatteredRandoms
// Original code: it only calls the jar's public API; nothing is copied.
import net.minecraft.world.level.levelgen.*;
import net.minecraft.util.RandomSource;

public class JavaScatteredRandoms {
    public static void main(String[] a) {
        long seed = 12345L;
        // WorldGenRegion.getRandom(): RandomState's factory for worldgen_region_random at a chunk corner.
        PositionalRandomFactory world = new XoroshiroRandomSource(seed).forkPositional();
        PositionalRandomFactory region = world.fromHashOf("minecraft:worldgen_region_random").forkPositional();
        for (int[] c : new int[][]{{0, 0}, {-3, 7}, {12, -5}}) {
            RandomSource r = region.at(c[0] * 16, 0, c[1] * 16);
            StringBuilder sb = new StringBuilder("region " + c[0] + " " + c[1] + " " + r.nextBoolean());
            for (int i = 0; i < 3; i++) sb.append(" ").append(r.nextFloat());
            System.out.println(sb);
        }
        // ChunkGenerator.applyBiomeDecoration's random for a structure at index/step.
        for (int[] c : new int[][]{{0, 0, 22}, {-3, 7, 19}, {12, -5, 38}}) {
            WorldgenRandom r = new WorldgenRandom(new XoroshiroRandomSource(RandomSupport.generateUniqueSeed()));
            long deco = r.setDecorationSeed(seed, c[0] * 16, c[1] * 16);
            r.setFeatureSeed(deco, c[2], 4);
            System.out.println("deco " + c[0] + " " + c[1] + " " + c[2] + " " + r.nextFloat() + " " + r.nextInt(3) + " " + r.nextLong());
        }
        // Structure.GenerationContext.makeRandom then getRandomHorizontalDirection / igloo draws.
        for (int[] c : new int[][]{{0, 0}, {-3, 7}, {12, -5}}) {
            WorldgenRandom r = new WorldgenRandom(new LegacyRandomSource(0L));
            r.setLargeFeatureSeed(seed, c[0], c[1]);
            System.out.println("large " + c[0] + " " + c[1] + " " + r.nextInt(4) + " " + r.nextDouble() + " " + r.nextInt(8));
        }
    }
}
