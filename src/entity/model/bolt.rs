//! v1.14 Track 19: lightning as Java 26.4.1's `LightningBoltRenderer` draws
//! it: a trunk of eight straight runs from 128 blocks up down to where it
//! struck and two short branches off its top, each four boxes of added
//! light, one round the other.

use super::*;
use crate::enchant::JavaRandom;
use crate::entity::lightning::Bolt;

/// Java's (0.45, 0.45, 0.5).
const LIGHT: [u8; 3] = [115, 115, 128];
/// Each box's alpha, from the innermost out. Java gives all four 0.3 and
/// adds them to the colour on the screen, so where all four lie over each
/// other it is brighter by half of white. Added as light, the same four
/// steps, over a storm's dark sky, take more of it the further in they are.
const ALPHAS: [u8; 4] = [255, 233, 199, 159];
/// How many runs [`runs`] gives for each box: the trunk's and two branches'.
const RUNS: usize = 8 + 3 + 3;

pub fn build_lightning(bolts: &[Bolt], camera: DVec3, out: &mut EntityMesh) {
    for b in bolts.iter().filter(|b| b.visible()) {
        let base = (b.pos - camera).as_vec3();
        for (i, (a, r0, c, r1)) in runs(b.seed).enumerate() {
            run(base + a, r0, base + c, r1, ALPHAS[i / RUNS], out);
        }
    }
}

/// Every run of the bolt: its lower end and half its width there, its upper
/// end and its half width there, in blocks from where it struck.
fn runs(seed: u64) -> impl Iterator<Item = (Vec3, f32, Vec3, f32)> {
    let step = |random: &mut JavaRandom, reach: i32| {
        let x = random.next_bounded(reach * 2 + 1) - reach;
        (x as f32, (random.next_bounded(reach * 2 + 1) - reach) as f32)
    };
    // Where the trunk is at the top of each run, counted from the sky down.
    let mut random = JavaRandom::new(seed as i64);
    let (mut tops, mut foot) = ([(0.0, 0.0); 8], (0.0f32, 0.0f32));
    for top in tops.iter_mut().rev() {
        *top = foot;
        let (x, z) = step(&mut random, 5);
        foot = (foot.0 + x, foot.1 + z);
    }
    (0..4).flat_map(move |layer| {
        let mut random = JavaRandom::new(seed as i64);
        (0..3usize).flat_map(move |branch| {
            let (start, trunk) = (7 - branch, branch == 0);
            let end = if trunk { 0 } else { start - 2 };
            let mut at = (tops[start].0 - foot.0, tops[start].1 - foot.1);
            let mut found = [None; 8];
            for segment in (end..=start).rev() {
                let above = at;
                let (x, z) = step(&mut random, if trunk { 5 } else { 15 });
                at = (at.0 + x, at.1 + z);
                let width = 0.1 + layer as f32 * 0.2;
                let grown = |n: f32| if trunk { width * (n * 0.1 + 1.0) } else { width };
                let n = segment as f32;
                found[segment] = Some((
                    Vec3::new(at.0, n * 16.0, at.1),
                    grown(n - 1.0),
                    Vec3::new(above.0, (n + 1.0) * 16.0, above.1),
                    grown(n),
                ));
            }
            found.into_iter().rev().flatten()
        })
    })
}

/// The four sides of one run that face the camera (the origin).
fn run(low: Vec3, r0: f32, high: Vec3, r1: f32, alpha: u8, out: &mut EntityMesh) {
    let light = [LIGHT[0], LIGHT[1], LIGHT[2], alpha];
    for [(rx, rz), (lx, lz)] in
        [[(-1.0, -1.0), (1.0, -1.0)], [(1.0, -1.0), (1.0, 1.0)], [(1.0, 1.0), (-1.0, 1.0)], [(-1.0, 1.0), (-1.0, -1.0)]]
    {
        let at = |p: Vec3, r: f32, x: f32, z: f32| (p + Vec3::new(x * r, 0.0, z * r), light);
        let [a, b, c, d] = [at(low, r0, rx, rz), at(high, r1, rx, rz), at(high, r1, lx, lz), at(low, r0, lx, lz)];
        if (b.0 - a.0).cross(c.0 - a.0).dot(a.0) < 0.0 {
            skins::blended::ray(out, [a, b, c]);
            skins::blended::ray(out, [a, c, d]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The trunk's eight runs join from the sky to the strike, the branches
    /// leave it at the tops of its seventh and sixth, and each layer round
    /// it follows the same path, 0.4 wider.
    #[test]
    fn a_bolt_is_javas_trunk_and_two_branches() {
        for seed in [0, 7, u64::MAX, 0x1234_5678_9ABC_DEF0] {
            let all = runs(seed).collect::<Vec<_>>();
            assert_eq!(all.len(), 4 * RUNS);
            let trunk = &all[..8];
            assert_eq!(trunk[0].2, Vec3::new(trunk[0].2.x, 128.0, trunk[0].2.z));
            assert!(trunk.windows(2).all(|w| w[0].0 == w[1].2), "each run starts where the last ends");
            assert_eq!(trunk[7].0, Vec3::ZERO, "it strikes its own place");
            assert_eq!(all[8].2, trunk[1].2, "a branch leaves the trunk at 112");
            assert_eq!(all[11].2, trunk[2].2, "and another at 96");
            assert_eq!((all[8].1, all[8].3), (0.1, 0.1), "branches keep their width");
            for (inner, outer) in all.iter().zip(&all[RUNS..]) {
                assert_eq!((inner.0, inner.2), (outer.0, outer.2));
                assert!(outer.1 > inner.1);
            }
            assert!((trunk[0].3 - 0.17).abs() < 1e-6 && (trunk[7].1 - 0.09).abs() < 1e-6);
        }
    }

    /// Added light alone, each side drawn toward the camera.
    #[test]
    fn a_bolt_is_drawn_in_added_light() {
        let mut e = crate::entity::Entities::new(1);
        e.summon_lightning(DVec3::new(20.0, 64.0, 5.0), true);
        let mut out = EntityMesh::default();
        build_lightning(&e.lightning, DVec3::new(0.0, 66.0, 0.0), &mut out);
        assert!(out.is_empty() && out.boxes().is_empty());
        let verts = out.translucent();
        assert!(!verts.is_empty() && verts.len() < 4 * RUNS * 4 * 6, "only the sides that show");
        assert!(verts.iter().all(|v| v.torch[1] == skins::blended::BLENDED_MATERIAL && v.color[..3] == LIGHT));
        let alphas = verts.iter().map(|v| v.color[3]).collect::<std::collections::BTreeSet<_>>();
        assert!(alphas.iter().rev().eq(&ALPHAS), "each box its own, the innermost most");
        let near = verts.iter().map(|v| (Vec3::from_array(v.pos) - Vec3::new(20.0, -2.0, 5.0)).length());
        assert!(near.fold(f32::MAX, f32::min) < 1.0);
    }
}
