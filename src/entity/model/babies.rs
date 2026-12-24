//! v1.0 gap Track 7b: Java 26.3's separate baby models (`BabyChickenModel`,
//! `BabyPigModel`, `BabyCowModel`, `BabySheepModel`, `BabyWolfModel`,
//! `BabyVillagerModel`, `BabyZombieModel` and `BabyDrownedModel`), which
//! `AgeableMobRenderer` draws at full scale instead of the adult halved:
//! big heads, short legs. The main boxes take the proportions and pivots
//! of Java's baby meshes turned onto this game's axes (x kept, y up from
//! the feet, z forward); every box's colour, texture pattern and detail is
//! this game's own, in the adults' palettes. They animate as their adults'
//! Java models do (the walk position already runs three times as fast for
//! babies). The nets for textured families are documented with their rigs.

use super::*;

/// The kinds Java 26.3 gives a baby model of its own (every baby layer in
/// `LayerDefinitions`), drawn at full scale. v1.0 gap Track 7c added the
/// other kinds' ([`super::baby_rigs`]). The ghastling
/// (`mob_skins::happy_ghast`) is scaled by 0.2375 as a whole
/// (`HappyGhastModel.BABY_TRANSFORMER`); other babies (none in Java 26.3) draw their adult halved.
pub(super) fn has_model(kind: MobKind) -> bool {
    use MobKind::*;
    matches!(
        kind,
        Chicken
            | Pig
            | Cow
            | Mooshroom
            | Sheep
            | Wolf
            | Villager
            | Zombie
            | Husk
            | Drowned
            | Frostbite
            | Armadillo
            | Axolotl
            | Bee
            | Camel
            | Cat
            | Ocelot
            | Dolphin
            | Donkey
            | Mule
            | Horse
            | SkeletonHorse
            | ZombieHorse
            | Fox
            | Goat
            | Llama
            | TraderLlama
            | Panda
            | PolarBear
            | Rabbit
            | Squid
            | GlowSquid
            | Turtle
            | Hoglin
            | Zoglin
            | Piglin
            | ZombifiedPiglin
            | Strider
            | ZombieVillager
            | Sniffer
            | Nautilus
    )
}

// ---------------------------------------------------------------- villager child

const CHILD_SKIN: Rgb = [177, 131, 101];
/// v1.0 gap Track 7e: the robe, hem, belt and legs take the villager
/// type's colours (`villager_outfit::colour`).
const CHILD_ROBE: Rgb = super::villager_outfit::ROBE;
/// `BabyVillagerModel`: an 8 x 8 x 7 head with the nose, a 4 x 5 x 3 body
/// in a robe, arms folded in front and 3-pixel legs. Box art rasterised onto
/// `BabyVillagerModel`'s 64 × 64 nets by `villager_outfit::paint_baby`.
pub(in crate::entity::model) const CHILD_BODY: &[Cuboid] = &[
    cube([-2.2, 2.0, -1.7], [2.2, 8.0, 1.7], CHILD_ROBE, 30).with(Pattern::Cloth),
    cube([-2.25, 2.0, -1.75], [2.25, 2.6, 1.75], super::villager_outfit::TRIM, 12),
    cube([-2.22, 5.0, -1.72], [2.22, 5.5, 1.72], super::villager_outfit::BELT, 10),
];
pub(in crate::entity::model) const CHILD_HEAD: &[Cuboid] = &[
    cube([-4.0, 0.0, -3.5], [4.0, 8.0, 3.5], CHILD_SKIN, 24).with(Pattern::Hide),
    cube([-1.0, 0.0, 3.5], [1.0, 2.0, 4.5], [162, 117, 86], 22).with(Pattern::Hide),
    cube([-3.0, 3.0, 3.5], [-2.0, 4.5, 3.55], [236, 232, 224], 0),
    cube([-2.0, 3.0, 3.5], [-1.0, 4.5, 3.6], [49, 103, 43], 0),
    cube([1.0, 3.0, 3.5], [2.0, 4.5, 3.6], [49, 103, 43], 0),
    cube([2.0, 3.0, 3.5], [3.0, 4.5, 3.55], [236, 232, 224], 0),
    cube([-3.0, 5.0, 3.5], [3.0, 5.6, 3.6], [62, 43, 28], 0),
];
/// The folded arms: two forearms and the bar of the sleeves across them.
pub(in crate::entity::model) const CHILD_HANDS: &[Cuboid] = &[
    cube([-1.0, -1.5, -0.15], [1.0, 2.5, 1.85], CHILD_ROBE, 28).with(Pattern::Cloth),
    cube([5.0, -1.5, -0.15], [7.0, 2.5, 1.85], CHILD_ROBE, 28).with(Pattern::Cloth),
];
pub(in crate::entity::model) const CHILD_ARM_BAR: &[Cuboid] = &[
    cube([-2.0, -1.0, -1.0], [2.0, 1.0, 1.0], CHILD_ROBE, 28).with(Pattern::Cloth),
    cube([-1.0, -1.0, 1.0], [1.0, 0.6, 1.05], CHILD_SKIN, 24),
];
pub(in crate::entity::model) const CHILD_LEG: &[Cuboid] =
    &[cube([-1.0, -2.5, -1.0], [1.0, 0.5, 1.0], super::villager_outfit::LEGS, 28).with(Pattern::Cloth)];

/// v1.3 Track 1: `BabyVillagerModel.createBodyModel`'s boxes with their
/// `texOffs` (64 × 64).
pub(in crate::entity::model) const BV_BODY: &[Cuboid] =
    &[super::rig::jtex([-2.0, -2.75, -1.5], [4.0, 5.0, 3.0], [0, 15])];
pub(in crate::entity::model) const BV_ROBE: &[Cuboid] =
    &[super::rig::jtexg([-2.5, -8.0, -1.5], [4.0, 6.0, 3.0], 0.2, [16, 21])];
pub(in crate::entity::model) const BV_RIGHT_LEG: &[Cuboid] =
    &[super::rig::jtex([-1.0, -0.5, -1.0], [2.0, 3.0, 2.0], [8, 23])];
pub(in crate::entity::model) const BV_LEFT_LEG: &[Cuboid] =
    &[super::rig::jtex([-1.0, -0.5, -1.0], [2.0, 3.0, 2.0], [0, 23])];
pub(in crate::entity::model) const BV_HEAD: &[Cuboid] =
    &[super::rig::jtex([-4.0, -8.0, -3.5], [8.0, 8.0, 7.0], [0, 0])];
pub(in crate::entity::model) const BV_NOSE: &[Cuboid] =
    &[super::rig::jtex([-1.0, 0.0, -0.5], [2.0, 2.0, 1.0], [23, 0])];
pub(in crate::entity::model) const BV_HAT: &[Cuboid] =
    &[super::rig::jtexg([-4.0, -4.0, -3.5], [8.0, 8.0, 7.0], 0.3, [0, 30])];
pub(in crate::entity::model) const BV_RIM: &[Cuboid] =
    &[super::rig::jtex([-7.0, -0.5, -6.0], [14.0, 1.0, 12.0], [0, 45])];
pub(in crate::entity::model) const BV_HANDS: &[Cuboid] = &[
    super::rig::jtex([-1.0, -2.4925, -1.8401], [2.0, 4.0, 2.0], [36, 15]),
    super::rig::jtex([5.0, -2.4925, -1.8401], [2.0, 4.0, 2.0], [16, 15]),
];
pub(in crate::entity::model) const BV_ARM_BAR: &[Cuboid] =
    &[super::rig::jtex([-2.0, -0.9924, -0.9825], [4.0, 2.0, 2.0], [24, 17])];

/// The head part index in [`BABY_VILLAGER_BONES`] (kept at 3).
pub(super) const CHILD_HEAD_PART: usize = 3;
const BV_RIGHT_LEG_PART: usize = 1;
const BV_LEFT_LEG_PART: usize = 2;
const BV_ARMS_PART: usize = 4;
const BV_NOSE_PART: usize = 8;
const BV_HAT_PART: usize = 9;
const BV_RIM_PART: usize = 10;

static BABY_VILLAGER_BONES: &[super::rig::Bone] = &[
    super::rig::bone(BV_BODY, super::rig::ROOT, [0.0, 18.75, 0.0], [0.0; 3]),
    super::rig::bone(BV_RIGHT_LEG, super::rig::ROOT, [-1.0, 21.5, 0.0], [0.0; 3]),
    super::rig::bone(BV_LEFT_LEG, super::rig::ROOT, [1.0, 21.5, 0.0], [0.0; 3]),
    super::rig::bone(BV_HEAD, super::rig::ROOT, [0.0, 16.0, 0.0], [0.0; 3]),
    super::rig::bone(&[], super::rig::ROOT, [0.0, 17.5, 0.0], [0.0; 3]),
    super::rig::bone(BV_HANDS, BV_ARMS_PART as u8, [-3.0, 1.4025, -0.9599], [-std::f32::consts::FRAC_PI_3, 0.0, 0.0]),
    super::rig::bone(BV_ARM_BAR, BV_ARMS_PART as u8, [0.0, 0.9024, -1.8175], [-std::f32::consts::FRAC_PI_3, 0.0, 0.0]),
    super::rig::bone(BV_ROBE, super::rig::ROOT, [0.5, 24.0, 0.0], [0.0; 3]),
    super::rig::bone(BV_NOSE, CHILD_HEAD_PART as u8, [0.0, -2.0, -4.0], [0.0; 3]),
    super::rig::bone(BV_HAT, CHILD_HEAD_PART as u8, [0.0, -4.0, 0.0], [0.0; 3]),
    super::rig::bone(BV_RIM, CHILD_HEAD_PART as u8, [0.0, -4.5, 0.0], [0.0; 3]),
];

/// The baby model's parts, or `None` for a kind drawn as its adult halved.
pub(super) fn pose(m: &Mob, time: f32, alpha: f32) -> Option<Parts> {
    if !has_model(m.kind) {
        return None;
    }
    // Humanoid walk: `cos(pos * 0.6662) * 1.4 * speed`.
    let swing = walk_cos(m) * motion::LEG_SWING;
    use super::baby_rigs as b;
    Some(match m.kind {
        // v1.0 gap Track 7c.
        // v1.12 Track 3: `BabyHoglinModel`, textured.
        MobKind::Hoglin | MobKind::Zoglin => super::mob_skins::hoglin::hoglin(m, true),
        MobKind::Goat => super::mob_skins::goat::goat(m, true),
        MobKind::PolarBear => super::mob_skins::polar_bear::polar_bear(m, alpha, true),
        MobKind::Panda => super::mob_skins::panda::panda(m, time, alpha, true),
        // v1.12 Track 4: textured (`BabyLlamaModel`, `BabyHorseModel`,
        // `BabyDonkeyModel`).
        MobKind::Llama | MobKind::TraderLlama => super::mob_skins::llama::baby(m),
        MobKind::Camel => b::camel::pose(m, alpha),
        MobKind::Fox => b::fox::pose(m, time, alpha),
        MobKind::Cat | MobKind::Ocelot => b::feline::pose(m, alpha),
        MobKind::Rabbit => b::rabbit::pose(m, alpha),
        MobKind::Horse | MobKind::SkeletonHorse | MobKind::ZombieHorse | MobKind::Donkey | MobKind::Mule => {
            super::mob_skins::equine::baby(m, time, alpha)
        }
        // v1.14 Track 13: `BabyTurtleModel`, `BabyAxolotlModel`,
        // `SquidModel`'s baby layer and `BabyDolphinModel`, textured.
        MobKind::Turtle | MobKind::Axolotl | MobKind::Squid | MobKind::GlowSquid | MobKind::Dolphin => {
            super::water_mobs::pose(m, time, alpha)
        }
        MobKind::Bee => super::mob_skins::bee::bee(m, time, alpha, true),
        MobKind::Armadillo => b::armadillo::pose(m, alpha),
        // v1.12 Track 3: `BabyPiglinModel` and `BabyStriderModel`, textured.
        MobKind::Piglin | MobKind::ZombifiedPiglin => super::mob_skins::piglin::piglin(m, time, true),
        MobKind::Strider => super::mob_skins::strider::strider(m, time, true),
        MobKind::ZombieVillager => b::zombie_villager::pose(m, time),
        MobKind::Sniffer => b::snifflet::pose(m, alpha),
        MobKind::Nautilus => b::nautilus::pose(m, time),
        MobKind::Chicken => super::mob_skins::pasture::chicken(m, alpha, true),
        // v1.10 Track 4: `BabyPigModel`, textured.
        MobKind::Pig => super::mob_skins::farm::piglet(m),
        MobKind::Cow | MobKind::Mooshroom => super::mob_skins::pasture::cow(m, true),
        MobKind::Sheep => super::mob_skins::pasture::sheep(m, alpha, true),
        // v1.5 Track 1: `BabyWolfModel`, textured with its coat.
        MobKind::Wolf => super::wolf::baby(m),
        MobKind::Villager => {
            // v1.3 Track 1: textured `BabyVillagerModel`: legs at half stride;
            // the arms stay folded; the head looks or shakes while unhappy.
            let mut r = super::rig::Rig::new(BABY_VILLAGER_BONES);
            r.rot[CHILD_HEAD_PART] = super::villager_outfit::head_rotation(m, time);
            r.x_rot(BV_RIGHT_LEG_PART, swing * 0.5);
            r.x_rot(BV_LEFT_LEG_PART, -swing * 0.5);
            let mut p = r.parts();
            let (head_skin, skin) = super::villager_outfit::skins_for_baby(m, false);
            p.skin_all(skin);
            for i in [CHILD_HEAD_PART, BV_NOSE_PART, BV_HAT_PART, BV_RIM_PART] {
                p.data[i].skin = head_skin;
            }
            let head = p[CHILD_HEAD_PART];
            super::villager_outfit::dress_baby_standoff(m, &mut p, head);
            p
        }
        MobKind::Zombie | MobKind::Husk | MobKind::Drowned | MobKind::Frostbite => {
            super::mob_skins::undead::pose(m, time, alpha, true)
        }
        _ => unreachable!("has_model must name only posed babies"),
    })
}

/// v1.0 gap Track 7b: the scale a baby humanoid's held item is drawn at.
pub(super) const BODY_ARMOR: f32 = 0.5;

/// v1.0 second gap round R6c: Java's baby armor mesh
/// (`HumanoidModel.createBabyArmorMesh`) for each worn slot
/// (`BABY_ARMOR_PARTS_PER_SLOT`): the head; the body and arms; the waist
/// and legs; the feet.
pub(super) struct BabyArmor {
    head: [BabyPiece; 1],
    chest: [BabyPiece; 3],
    legs: [BabyPiece; 3],
    feet: [BabyPiece; 2],
}

impl BabyArmor {
    pub(super) fn slots(&self) -> [&[BabyPiece]; 4] {
        [&self.head, &self.chest, &self.legs, &self.feet]
    }
}

use crate::entity::player_model::{BabyPiece, Limb};

/// The Java pivots of a baby's posed parts (body, left and right leg, left
/// and right arm, head), as their models place them.
const BABY_ZOMBIE_PIVOTS: [[f32; 3]; 6] =
    [[0.0, 17.5, 0.0], [1.0, 20.0, 0.0], [-1.0, 20.0, 0.0], [3.0, 15.5, 0.0], [-3.0, 15.5, 0.0], [0.0, 15.25, 0.0]];
const BABY_ZOMBIE_VILLAGER_PIVOTS: [[f32; 3]; 6] =
    [[0.0, 18.75, 0.0], [1.0, 21.5, 0.0], [-1.0, 21.5, 0.0], [3.0, 15.5, 0.0], [-3.0, 15.5, 0.0], [0.0, 16.0, 0.0]];
const BABY_PIGLIN_PIVOTS: [[f32; 3]; 6] =
    [[0.0, 18.0, -0.5], [1.5, 20.0, 0.0], [-1.5, 20.0, 0.0], [4.0, 15.0, 0.0], [-4.0, 15.0, 0.0], [0.0, 15.0, 0.0]];

/// R6c: the baby armor on a baby's posed parts, for the babies Java gives
/// it (`ZOMBIE_BABY_ARMOR`, `HUSK_BABY_ARMOR`, `DROWNED_BABY_ARMOR` and
/// `ZOMBIE_VILLAGER_BABY_ARMOR` with `BABY_OUTER_ARMOR_DEFORMATION`
/// (-0.1, 0.5, 0.3) and the inner (-0.1, 0.3, 0.3); `PIGLIN_BABY_ARMOR` and
/// `ZOMBIFIED_PIGLIN_BABY_ARMOR` with 0.7 and the arms moved by
/// `BABY_PIGLIN_ARMOR_ARM_OFFSET`). Each cuboid turns with the part it
/// belongs to (the feet with their legs; the waist hangs from the model
/// root, as Java's) about the armor mesh's own pivot.
pub(super) fn baby_armor(kind: MobKind, parts: &Parts) -> Option<BabyArmor> {
    let (pivots, outer, inner, arm_offset) = match kind {
        MobKind::Zombie | MobKind::Husk | MobKind::Drowned | MobKind::Frostbite => {
            (&BABY_ZOMBIE_PIVOTS, [-0.1, 0.5, 0.3], [-0.1, 0.3, 0.3], [0.0, 0.0])
        }
        MobKind::ZombieVillager => (&BABY_ZOMBIE_VILLAGER_PIVOTS, [-0.1, 0.5, 0.3], [-0.1, 0.3, 0.3], [0.0, 0.0]),
        MobKind::Piglin | MobKind::ZombifiedPiglin => (&BABY_PIGLIN_PIVOTS, [0.7; 3], [0.7; 3], [0.5, -0.5]),
        _ => return None,
    };
    if parts.len() < 6 {
        return None;
    }
    let ext = |g: [f32; 3]| g.map(|v| v - 0.1);
    let root = parts.root;
    // A cuboid at Java's `origin`/`size` on the armor part at Java pivot
    // `at`, turning with posed part `driver`.
    let piece =
        |driver: usize, at: [f32; 3], origin: [f32; 3], size: [f32; 3], uv: [f32; 2], grow: [f32; 3], turns: bool| {
            let p = &parts[driver];
            let d = pivots[driver];
            let offset = Vec3::new(at[0] - d[0], -(at[1] - d[1]), -(at[2] - d[2]));
            BabyPiece {
                limb: Limb {
                    pivot: p.pivot + root * offset,
                    rot: if turns { p.rot } else { root },
                    min: [origin[0], -(origin[1] + size[1]), -(origin[2] + size[2])],
                    max: [origin[0] + size[0], -origin[1], -origin[2]],
                    uv,
                },
                grow,
                mirror: false,
            }
        };
    let [ax, ay] = arm_offset;
    let leg = [3.0, 4.0, 3.0];
    let foot = [3.0, 1.0, 3.0];
    Some(BabyArmor {
        head: [piece(5, [0.0, 15.0, 0.0], [-4.5, -7.0, -4.5], [9.0, 8.0, 8.0], [0.0, 0.0], outer, true)],
        chest: [
            piece(0, [0.0, 18.0, 0.0], [-3.0, -3.0, -1.5], [6.0, 5.0, 3.0], [0.0, 17.0], outer, true),
            piece(4, [-3.5 - ax, 15.5 + ay, 0.0], [-1.0, 0.0, -1.53], [2.0, 5.0, 3.0], [30.0, 25.0], outer, true),
            piece(3, [3.5 + ax, 15.5 + ay, 0.0], [-1.0, 0.0, -1.53], [2.0, 5.0, 3.0], [30.0, 17.0], outer, true),
        ],
        legs: [
            piece(0, [0.0, 19.0, 0.0], [-3.0, -1.2, -1.49], [5.9, 2.0, 2.9], [0.0, 36.0], ext(inner), false),
            piece(1, [1.5, 20.0, 0.5], [-2.0, -0.2, -2.0], leg, [18.0, 24.0], ext(inner), true),
            piece(2, [-1.5, 20.0, 0.5], [-1.0, -0.2, -2.0], leg, [18.0, 17.0], ext(inner), true),
        ],
        // Java names the foot under the left leg `right_foot` (and the
        // other `left_foot`, mirrored).
        feet: [
            piece(1, [1.5, 20.0, 0.5], [-2.0, 2.9, -2.0], foot, [0.0, 25.0], outer, true),
            BabyPiece {
                mirror: true,
                ..piece(2, [-1.5, 20.0, 0.5], [-1.0, 2.9, -2.0], foot, [0.0, 29.0], outer, true)
            },
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(m: &Mob) -> (Vec3, Vec3) {
        let mut out = EntityMesh::flat();
        build(std::slice::from_ref(m), DVec3::new(0.0, 64.0, 0.0), Vec3::X, 100.0, 1.0, &mut out);
        out.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), v| {
            let p = Vec3::from_array(v.pos);
            (lo.min(p), hi.max(p))
        })
    }

    /// The babies draw their own models at full scale, standing on the
    /// ground (a squid calf hangs below its feet, as Java's does; a bee
    /// hovers; an axolotl's idle keyframes settle it), smaller than their
    /// adults though Java's big-headed foals and kits stand about as tall.
    #[test]
    fn babies_draw_their_own_models_on_the_ground() {
        let mut wrong = Vec::new();
        for kind in MobKind::ALL.into_iter().filter(|&k| has_model(k)) {
            let mut m = Mob::new(kind, DVec3::new(10.0, 64.0, 0.0), 0.0);
            m.baby = true;
            m.age = crate::entity::animals::BABY_AGE;
            let (lo, hi) = bounds(&m);
            let height = hi.y - lo.y;
            let adult = kind.shape().height as f32;
            let off_ground = matches!(kind, MobKind::Squid | MobKind::GlowSquid | MobKind::Bee | MobKind::Axolotl);
            // (Java's baby turtle stands a tenth of a pixel up; the squid
            // calf's tentacles reach a block.)
            let tall = (adult * 1.2).max(if off_ground { 1.1 } else { 0.9 });
            let hem = if kind == MobKind::Drowned { 0.25 / 16. } else { 0. };
            if (!off_ground && (lo.y + hem).abs() > 0.01) || !(height > adult * 0.25 && height < tall) {
                wrong.push(format!("{kind:?}: feet {:.3}, {height:.3} high vs adult {adult:.3}", lo.y));
            }
            let parts = pose(&m, 0.0, 1.0).unwrap();
            assert!(parts.len() >= 2, "{kind:?}");
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// A baby zombie's sword hand is its right (on -X), like the adult's.
    #[test]
    fn a_baby_zombie_holds_with_its_right_hand() {
        let m = {
            let mut m = Mob::new(MobKind::Zombie, DVec3::ZERO, 0.0);
            m.baby = true;
            m
        };
        let p = pose(&m, 0.0, 1.0).unwrap();
        assert!(p[4].pivot.x < 0.0 && p[3].pivot.x > 0.0);
    }

    fn baby(kind: MobKind) -> Mob {
        let mut m = Mob::new(kind, DVec3::new(10.0, 64.0, 0.0), 0.0);
        m.baby = true;
        m.age = crate::entity::animals::BABY_AGE;
        m
    }

    fn pivots(m: &Mob, alpha: f32) -> Vec<(Vec3, Quat)> {
        pose(m, 0.0, alpha).unwrap().iter().map(|p| (p.pivot, p.rot)).collect()
    }

    /// v1.0 gap Track 7d: the camel calf's idle keyframes (ears and tail)
    /// run from its idle state, which `tick_anim` starts and restarts.
    #[test]
    fn a_camel_calf_flicks_its_ears_while_idle() {
        let mut m = baby(MobKind::Camel);
        let still = pivots(&m, 0.0);
        m.tick_anim(DVec3::ZERO);
        assert!(m.anim.idle_start.is_some());
        m.tick_count += 53;
        assert_ne!(pivots(&m, 0.0), still);
    }

    /// v1.0 gap Track 7d: hidden in its shell the armadillo pup shows the
    /// ball, its head and front legs (tucked by the keyframes), not its
    /// body's own box, hind legs or tail; a peek moves the head out.
    #[test]
    fn an_armadillo_pup_rolls_up_and_peeks() {
        use crate::entity::armadillo as a;
        let mut m = baby(MobKind::Armadillo);
        let open = pose(&m, 0.0, 0.0).unwrap().len();
        let s = m.armadillo.as_mut().unwrap();
        (s.pose, s.pose_ticks) = (a::SCARED, 20);
        let p = pose(&m, 0.0, 0.0).unwrap();
        // Body, tail and two hind legs go; the ball comes.
        assert_eq!(p.len(), open - 4 + 1, "{open}");
        let rest = pivots(&m, 0.0);
        m.armadillo.as_mut().unwrap().peeking = 30;
        assert_ne!(pivots(&m, 0.0), rest, "peeking");
        let s = m.armadillo.as_mut().unwrap();
        (s.pose, s.pose_ticks, s.peeking) = (a::ROLLING, 2, 0);
        let rolling = pivots(&m, 0.0);
        m.armadillo.as_mut().unwrap().pose = a::IDLE;
        assert_ne!(pivots(&m, 0.0), rolling, "the roll-up runs");
    }

    /// v1.0 gap Track 7d: the snifflet runs the sniffer's own keyframes
    /// (`SnifferModel` draws it): digging lowers it, and Java never scales
    /// its head (`SniffletModel`'s `BABY_TRANSFORM` isn't used in 26.3).
    #[test]
    fn a_snifflet_digs_with_the_sniffer_s_keyframes() {
        let mut m = baby(MobKind::Sniffer);
        let p = pose(&m, 0.0, 0.0).unwrap();
        assert!(p.iter().all(|p| p.stretch == Mat3::IDENTITY));
        let idle = pivots(&m, 0.0);
        let s = m.sniffer.as_mut().unwrap();
        (s.pose, s.elapsed) = (crate::entity::sniffer::DIGGING, 40);
        assert_ne!(pivots(&m, 0.0), idle);
    }

    /// v1.0 gap Track 7d: the baby layers Track 7c left out: a horse foal's
    /// markings, the trader cria's blanket and the zombie villager cub's
    /// armor. v1.12 Track 4: the markings are a layer of the foal's
    /// texture (`HorseMarkingLayer`'s `*_baby` sheets) and the trader
    /// cria's decor covers its head and body.
    #[test]
    fn foal_markings_the_trader_cria_s_blanket_and_the_cub_s_armor() {
        use super::super::skins::{self, Skin};
        let mut foal = baby(MobKind::Horse);
        let s = foal.mount.as_mut().unwrap();
        (s.variant, s.marking) = (0, 0);
        let plain = pose(&foal, 0.0, 0.0).unwrap();
        assert!(plain.iter().all(|p| p.skin == Skin::one(skins::HORSE_BABY)));
        for marking in 1..=4 {
            foal.mount.as_mut().unwrap().marking = marking;
            let marked = pose(&foal, 0.0, 0.0).unwrap();
            assert_eq!(marked.len(), plain.len(), "marking {marking}");
            let want =
                Skin::layers(&[Some(skins::HORSE_BABY), Some(skins::HORSE_MARKINGS_BABY + u16::from(marking) - 1)]);
            assert!(marked.iter().all(|p| p.skin == want), "marking {marking}");
        }
        let wild = pose(&baby(MobKind::Llama), 0.0, 0.0).unwrap().len();
        assert_eq!(pose(&baby(MobKind::TraderLlama), 0.0, 0.0).unwrap().len(), wild + 2);
        let mut cub = baby(MobKind::ZombieVillager);
        let (_, bare) = bounds_and_count(&cub);
        cub.equipment.wear_set(crate::entity::armor::ArmorKind::Iron, false);
        let ((lo, hi), worn) = bounds_and_count(&cub);
        assert!(worn > bare, "{worn} vs {bare}");
        // The armor stays on the cub: about as tall as it, its boots at its
        // feet.
        assert!(lo.y > -0.03 && hi.y < 1.2, "{lo} {hi}");
    }

    /// v1.0 second gap round R6c: the babies that wear armor wear Java's
    /// baby armor mesh (`HumanoidModel.createBabyArmorMesh`): nine cuboids
    /// for a full set, each of Java's size and texture offset with its
    /// slot's deformation, on the armor mesh's pivots (a baby zombie's
    /// helmet a quarter pixel above its head's pivot, a baby piglin's arms
    /// on its own), drawn from the material's `humanoid_baby` sheet (and
    /// leather's overlay), never the adult sheets or a trim.
    #[test]
    fn babies_wear_javas_baby_armor_mesh() {
        use crate::entity::armor::{ArmorKind, baby_layer, baby_leather_overlay};
        for kind in [
            MobKind::Zombie,
            MobKind::Husk,
            MobKind::Drowned,
            MobKind::Frostbite,
            MobKind::ZombieVillager,
            MobKind::Piglin,
            MobKind::ZombifiedPiglin,
        ] {
            let mut m = baby(kind);
            let parts = pose(&m, 0.0, 0.0).unwrap();
            let armor = baby_armor(kind, &parts).unwrap_or_else(|| panic!("{kind:?}"));
            let [head, chest, legs, feet] = armor.slots();
            assert_eq!([head.len(), chest.len(), legs.len(), feet.len()], [1, 3, 3, 2]);
            let piglin = matches!(kind, MobKind::Piglin | MobKind::ZombifiedPiglin);
            let (outer, inner) = if piglin { ([0.7; 3], [0.6; 3]) } else { ([-0.1, 0.5, 0.3], [-0.2, 0.2, 0.2]) };
            let size = |b: &crate::entity::player_model::BabyPiece| {
                let l = b.limb;
                [l.max[0] - l.min[0], l.max[1] - l.min[1], l.max[2] - l.min[2]]
            };
            assert_eq!(size(&head[0]), [9.0, 8.0, 8.0]);
            assert_eq!(head[0].limb.uv, [0.0, 0.0]);
            assert_eq!(head[0].grow, outer, "{kind:?}");
            assert_eq!(size(&chest[0]), [6.0, 5.0, 3.0]);
            assert!(chest.iter().all(|b| b.grow == outer));
            let waist = size(&legs[0]);
            assert!((waist[0] - 5.9).abs() < 1e-5 && (waist[2] - 2.9).abs() < 1e-5, "{waist:?}");
            for b in legs {
                assert!(b.grow.iter().zip(inner).all(|(a, e)| (a - e).abs() < 1e-5), "{kind:?} {:?}", b.grow);
            }
            assert_eq!(feet.iter().map(|b| b.limb.uv).collect::<Vec<_>>(), [[0.0, 25.0], [0.0, 29.0]]);
            assert!(feet.iter().all(|b| b.grow == outer && size(b) == [3.0, 1.0, 3.0]));
            assert_eq!(feet.iter().map(|b| b.mirror).collect::<Vec<_>>(), [false, true], "Java mirrors the left foot");
            // Java's pivots: a baby zombie's helmet a quarter pixel above
            // its head's; a baby piglin's arms on its own.
            if kind == MobKind::Zombie {
                assert!((head[0].limb.pivot - (parts[5].pivot + Vec3::new(0.0, 0.25, 0.0))).length() < 1e-4);
            }
            if piglin {
                assert!((chest[1].limb.pivot - parts[4].pivot).length() < 1e-4, "{kind:?} right arm");
                assert!((chest[2].limb.pivot - parts[3].pivot).length() < 1e-4, "{kind:?} left arm");
            }

            // Drawn from the baby sheets: 36 vertices a cuboid.
            let layer = |v: &crate::entity::model::EntityVertex| u16::from(v.torch[2]) | u16::from(v.torch[3]) << 8;
            let drawn = |m: &Mob| {
                let mut out = EntityMesh::flat();
                build(std::slice::from_ref(m), DVec3::new(0.0, 64.0, 0.0), Vec3::X, 100.0, 1.0, &mut out);
                let armor_layers = 1..crate::entity::armor::ARRAY_LAYERS as u16;
                out.iter()
                    .filter(|v| v.torch[1] == 3)
                    .map(layer)
                    .filter(|l| armor_layers.contains(l))
                    .collect::<Vec<u16>>()
            };
            m.equipment.wear_set(ArmorKind::Iron, false);
            let iron = drawn(&m);
            assert_eq!(iron.len(), 9 * 36, "{kind:?}");
            assert!(iron.iter().all(|&l| l == baby_layer(ArmorKind::Iron)), "{kind:?}");
            m.equipment.wear_set(ArmorKind::Leather, false);
            let leather = drawn(&m);
            assert_eq!(leather.iter().filter(|&&l| l == baby_layer(ArmorKind::Leather)).count(), 9 * 36);
            assert_eq!(leather.iter().filter(|&&l| l == baby_leather_overlay()).count(), 9 * 36);
            let ((lo, hi), _) = bounds_and_count(&m);
            assert!(lo.y > -0.05 && hi.y < 1.2, "{kind:?}: {lo} {hi}");
        }
    }

    fn bounds_and_count(m: &Mob) -> ((Vec3, Vec3), usize) {
        let mut out = EntityMesh::flat();
        build(std::slice::from_ref(m), DVec3::new(0.0, 64.0, 0.0), Vec3::X, 100.0, 1.0, &mut out);
        let n = out.iter().count();
        (bounds(m), n)
    }

    /// v1.3 Track 1: `BabyRabbitModel` (32 × 32) and
    /// `NautilusModel.createBabyBodyLayer` (64 × 64) draw from the mob atlas
    /// with Java's `texOffs`, white splotched / Toast coat markings on kits,
    /// and cut-outs on the baby nautilus.
    #[test]
    fn baby_rabbit_and_nautilus_are_textured_models() {
        use super::skins::{self, Face, TexBox};
        // BabyRabbitModel nets.
        let r_java: [([f32; 3], [i16; 2]); 9] = [
            ([4.0, 3.0, 6.0], [0, 8]),
            ([3.0, 3.0, 3.0], [0, 21]),
            ([5.0, 4.0, 4.0], [0, 0]),
            ([2.0, 4.0, 1.0], [24, 0]),
            ([2.0, 4.0, 1.0], [18, 0]),
            ([1.0, 3.0, 1.0], [14, 8]),
            ([1.0, 3.0, 1.0], [18, 8]),
            ([2.0, 1.0, 3.0], [0, 17]),
            ([2.0, 1.0, 3.0], [10, 17]),
        ];
        for (i, (s, uv)) in r_java.iter().enumerate() {
            assert_eq!(
                super::baby_rigs::rabbit::NETS[i],
                TexBox { uv: *uv, size: *s, mirror: false, wrap: 0 },
                "rabbit {i}"
            );
        }
        let mut kit = Mob::new(MobKind::Rabbit, DVec3::new(3.0, 64.0, 0.0), 0.0);
        kit.baby = true;
        kit.age = crate::entity::animals::BABY_AGE;
        for v in 0..6u8 {
            kit.set_rabbit_variant(v);
            assert_eq!(super::baby_rigs::rabbit::texture(&kit), skins::RABBIT_BABY + u16::from(v));
        }
        kit.set_rabbit_variant(crate::entity::mob::rabbit_evil());
        assert_eq!(super::baby_rigs::rabbit::texture(&kit), skins::RABBIT_EVIL_BABY);
        kit.name = crate::inventory::StackName::new("Toast").unwrap();
        assert_eq!(super::baby_rigs::rabbit::texture(&kit), skins::RABBIT_TOAST_BABY);
        kit.name = crate::inventory::StackName::default();
        let mut out = EntityMesh::flat();
        build(std::slice::from_ref(&kit), DVec3::new(0.0, 64.0, 0.0), Vec3::X, 100.0, 1.0, &mut out);
        assert!(!out.is_empty() && out.iter().all(|v| v.torch[1] == skins::SKIN_MATERIAL));
        // White splotched kit has dark patches; Toast kit has both black and white.
        let all = skins::textures();
        let splotched = &all[usize::from(skins::RABBIT_BABY + 3)];
        let plain_white = &all[usize::from(skins::RABBIT_BABY + 1)];
        let dark = |img: &skins::Image| img.px.iter().filter(|p| p[3] != 0 && p[0] < 80).count();
        assert!(dark(splotched) > dark(plain_white) + 10, "splotched kit has dark patches");
        let toast = &all[usize::from(skins::RABBIT_TOAST_BABY)];
        assert!(toast.px.iter().any(|p| p[3] != 0 && p[0] > 200) && toast.px.iter().any(|p| p[3] != 0 && p[0] < 60));

        // Baby nautilus nets and cut-outs.
        let n_java: [([f32; 3], [i16; 2]); 8] = [
            ([7.0, 4.0, 7.0], [0, 0]),
            ([7.0, 4.0, 9.0], [0, 11]),
            ([7.0, 4.0, 0.0], [23, 11]),
            ([5.0, 4.0, 7.0], [0, 24]),
            ([5.0, 4.0, 0.0], [0, 35]),
            ([5.0, 2.0, 2.0], [24, 24]),
            ([3.0, 2.0, 2.0], [24, 32]),
            ([5.0, 2.0, 2.0], [24, 28]),
        ];
        for (i, (s, uv)) in n_java.iter().enumerate() {
            assert_eq!(
                super::baby_rigs::nautilus::NETS[i],
                TexBox { uv: *uv, size: *s, mirror: false, wrap: 0 },
                "naut {i}"
            );
        }
        let mut bn = Mob::new(MobKind::Nautilus, DVec3::new(3.0, 64.0, 0.0), 0.0);
        bn.baby = true;
        bn.age = crate::entity::animals::BABY_AGE;
        let mut out = EntityMesh::flat();
        build(std::slice::from_ref(&bn), DVec3::new(0.0, 64.0, 0.0), Vec3::X, 100.0, 1.0, &mut out);
        assert!(!out.is_empty() && out.iter().all(|v| v.torch[1] == skins::SKIN_MATERIAL));
        let nb_img = &all[usize::from(skins::NAUTILUS_BABY)];
        let frac = |net: usize, face: Face| {
            let [x, y, w, h] = skins::rect(face, &super::baby_rigs::nautilus::NETS[net]).map(|v| v as i32);
            let n =
                (0..h).flat_map(|dy| (0..w).map(move |dx| nb_img.get(x + dx, y + dy)[3] != 0)).filter(|&b| b).count();
            n as f32 / (w * h).max(1) as f32
        };
        assert_eq!(frac(1, Face::Down), 0.0, "lower shell open on top");
        assert_eq!(frac(1, Face::South), 0.0, "lower shell open behind");
        assert_eq!(frac(3, Face::North), 0.0, "body open at ends");
    }
}
