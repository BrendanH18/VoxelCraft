// v1.4 Track 4 (DEF-02): which cells of a desert pyramid's cellar Java 26.3
// turns to suspicious sand, printed by the official server's own classes for
// seed 12345: `DesertPyramidStructure.afterPlace`'s shuffle of the 83
// potential cells and its `nextInt(5, 8)` from the piece's centre, and
// `DesertPyramidPiece.placeCollapsedRoof`'s cell.
// `world::temples::scattered::tests::pyramid_sand_draws_match_java` pins the
// output. Compile and run against the verified jar and its bundled libraries
// with JDK 25, as tools/JavaScatteredRandoms.java:
//   javac -cp "$CP" tools/JavaPyramidSand.java && java -cp "$CP:tools" JavaPyramidSand
// Original code: it only calls the jar's public API; nothing is copied.
import it.unimi.dsi.fastutil.objects.ObjectArrayList;
import net.minecraft.core.BlockPos;
import net.minecraft.util.RandomSource;
import net.minecraft.util.Util;

public class JavaPyramidSand {
    public static void main(String[] a) {
        long seed = 12345L;
        for (int[] c : new int[][]{{10, 71, 10}, {-1270, 68, 4314}, {805, 79, -2998}}) {
            BlockPos at = new BlockPos(c[0], c[1], c[2]);
            ObjectArrayList<Integer> cells = new ObjectArrayList<>();
            for (int i = 0; i < 83; i++) cells.add(i);
            RandomSource r = RandomSource.createThreadLocalInstance(seed).forkPositional().at(at);
            Util.shuffle(cells, r);
            int n = Math.min(83, r.nextInt(5, 8));
            RandomSource roof = RandomSource.createThreadLocalInstance(seed).forkPositional().at(at);
            System.out.println("sand " + at.toShortString() + " " + n + " " + cells.subList(0, n)
                + " roof " + roof.nextIntBetweenInclusive(14, 18) + " " + roof.nextIntBetweenInclusive(11, 15)
                + " seed " + at.asLong());
        }
    }
}
