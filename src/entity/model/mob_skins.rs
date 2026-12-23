//! v1.10 Track 4: textured mobs, round 3. More kinds move from coloured
//! boxes onto the textured mob renderer ([`super::skins`]), one kind at a
//! time: each is Java 26.4's own model (its `LayerDefinition`'s part tree,
//! boxes, pivots and `texOffs`) posed by its `setupAnim`, and drawn from a
//! texture of this game's own art painted here onto Java's nets.
//!
//! - [`camel`]: the camel and camel husk on `AdultCamelModel`, posed by
//!   `CamelModel`'s keyframes, with `CamelSaddleModel`'s saddle, bridle and
//!   reins; the calf (`BabyCamelModel`) textured on its own rig.
//! - [`gear`]: the nautilus's saddle and armor (`NautilusSaddleModel`,
//!   `NautilusArmorModel`).
//! - [`farm`]: the pig (each climate variant, the cold pig's coat, the
//!   saddle) and the piglet.
//! - [`pasture`]: the cattle, sheep and chickens, with their climate
//!   forms, young, head attachments and wool layers.
//! - [`undead`]: skeleton and zombie variants, including the layered
//!   rags, moss, ice and kelp.
//! - [`hostile`]: the creeper and the spider and cave spider (with the
//!   spider's glowing eyes).
//! - [`equine`] (v1.12 Track 4): the horse, donkey, mule, skeleton horse
//!   and zombie horse and their foals, with markings, saddles, chests and
//!   horse armor.
//! - [`llama`] (v1.12 Track 4): the llama and trader llama and their
//!   crias, with chests, carpets and the trader's decor.
//!
//! v1.12 Track 3 adds the Nether's and the End's mobs:
//!
//! - [`ender`]: the enderman (its eyes layer, its jaw) and the endermite.
//! - [`fire_mobs`]: the blaze, the ghast (its shooting face) and the magma
//!   cube.
//! - [`piglin`]: the piglin, piglin brute and zombified piglin, and the
//!   piglin and zombified piglin babies.
//! - [`hoglin`]: the hoglin and zoglin and their young.
//! - [`strider`]: the strider (warm and cold, its saddle) and its young.
//!
//! v1.14 Track 10 adds the golems, the witch and the illagers:
//!
//! - [`golems`]: the iron golem (its cracks, its poppy) and the snow golem
//!   (its pumpkin).
//! - [`copper_golem`]: the copper golem in its four weathering stages,
//!   with its glowing eyes and keyframes.
//! - [`witch`]: the witch, her nose and her potion.
//! - [`illagers`]: the pillager, vindicator, evoker and illusioner.
//! - [`vex`]: the vex, calm and charging.
//! - [`ravager`]: the ravager.
//! - [`fangs`]: the evoker's fangs.
//!
//! v1.14 Track 11 adds the monsters and bosses, from Java 26.4.1:
//!
//! - [`cubes`]: the slime and the sulfur cube, and the squash and stretch
//!   they share with the magma cube.
//! - [`silverfish`], [`phantom`], [`guardian`] (and the elder guardian),
//!   [`creaking`].
//! - [`shulker`], in its seventeen colours, and its bullet.
//! - [`breeze`], [`warden`] and [`wither`], with the layers Java blends over
//!   them ([`blended_layers`]).
//! - [`dragon`]: the Ender Dragon, drawn by `dragon_model`.
//!
//! v1.14 Track 12 adds the land and air mobs, their textures listed in
//! [`skins::land_air`]:
//!
//! - [`feline`]: the eleven cats, their kittens and collars, the ocelot.
//! - [`fox`], [`goat`], [`polar_bear`], [`panda`], [`armadillo`],
//!   [`sniffer`]: each with its young.
//! - [`parrot`], [`bat`], [`bee`] (and its stinger), [`allay`].
//! - [`happy_ghast`]: the ghast, the ghastling, the harnesses, goggles and
//!   ropes.
//! - [`wolf_armor`]: the scutes, dye and cracks over the wolf.
//!
//! v1.14 Track 13 adds the water mobs and the things that aren't mobs:
//!
//! - [`fish`]: the cod, the salmon, the tropical fish's two bodies and
//!   their patterns, the pufferfish's three models and the tadpole.
//! - [`squid`], [`dolphin`], [`axolotl`], [`turtle`]: those mobs and their
//!   young. [`frog`]: the frog's three climates.
//! - [`boats`]: the boats and rafts, with and without a chest.
//! - [`cushion`]: the cushion in the sixteen dyes.
//!
//! v1.14 Track 19 adds what rolls, hangs and stands: [`carts`], the end
//! [`crystal`], the armor [`stand`] and the lead's knot, and the
//! [`paintings`] with the item frames' backs.
//!
//! Every texture is painted procedurally ([`paint_bones`]): each texel takes
//! its colour from where it lies on the model at rest (which part and box,
//! how high, how far forward, which way its face looks). Only which faces of
//! Java's textures are see-through was measured in round three (per-face
//! opaque fractions). Newer layers use original cutouts. No Mojang
//! texture is used.

use glam::Vec3;

use super::rig::{Bone, Rig};
use super::skins::{self, Image, Rgba, Tex, hash, shade};
use super::*;

pub(super) mod allay;
pub(super) mod armadillo;
pub(super) mod axolotl;
pub(super) mod bat;
pub(super) mod bee;
pub(super) mod boats;
pub(super) mod breeze;
mod brush;
pub(super) mod camel;
pub(super) mod carts;
pub(super) mod copper_golem;
pub(super) mod creaking;
pub(super) mod crystal;
pub(super) mod cubes;
pub(super) mod cushion;
pub(super) mod dolphin;
pub(super) mod dragon;
pub(super) mod ender;
pub(super) mod equine;
pub(super) mod fangs;
pub(super) mod farm;
pub(super) mod feline;
pub(super) mod fire_mobs;
pub(super) mod fish;
pub(super) mod fox;
pub(super) mod frog;
pub(super) mod gear;
pub(super) mod goat;
pub(super) mod golems;
pub(super) mod guardian;
pub(super) mod happy_ghast;
pub(super) mod hoglin;
pub(super) mod hostile;
pub(super) mod illagers;
#[cfg(test)]
mod land_air_tests;
pub(super) mod llama;
pub(super) mod paintings;
pub(super) mod panda;
pub(super) mod parrot;
pub(super) mod pasture;
pub(super) mod phantom;
pub(super) mod piglin;
pub(super) mod polar_bear;
pub(super) mod projectiles;
pub(super) mod ravager;
#[cfg(test)]
mod standing_tests;
// The headless build has no PNG writer.
#[cfg(all(test, feature = "client"))]
mod sheet;
pub(super) mod shulker;
pub(super) mod silverfish;
pub(super) mod sniffer;
pub(super) mod squid;
pub(super) mod stand;
pub(super) mod strider;
pub(super) mod turtle;
pub(super) mod undead;
pub(super) mod vex;
pub(super) mod warden;
pub(super) mod witch;
pub(super) mod wither;
pub(super) mod wolf_armor;

/// One texel being painted: where it lies on the model at rest (pixels, y up
/// from the feet, z forward, +x the mob's left).
#[derive(Clone, Copy, Debug)]
pub(super) struct At {
    /// The bone (its index in the rig's table) and the box within it.
    pub bone: usize,
    pub cube: usize,
    /// The texel's centre and its face's outward normal.
    pub p: Vec3,
    pub n: Vec3,
    /// The point as fractions of the box's extent on each model axis
    /// (0 at -x, the bottom and the back).
    pub f: Vec3,
    /// The box's net size (its `addBox` size, before any deformation) on
    /// each model axis, so whole texels count from its edges.
    pub size: Vec3,
    /// The texel in the texture, for grain.
    pub texel: [i32; 2],
    /// v1.14 Track 13: the texel's place on the box itself, whatever turn
    /// its part has at rest: whole texels from the box's right side (-x),
    /// down from its top and back from its front.
    pub cell: [i32; 3],
    /// The box's own face it lies on: [`RIGHT`], [`LEFT`], [`BOTTOM`],
    /// [`TOP`], [`BACK`] or [`FRONT`].
    pub on: usize,
}

/// The faces of a box, as [`At::on`] counts them.
pub(super) const RIGHT: usize = 0;
pub(super) const LEFT: usize = 1;
pub(super) const BOTTOM: usize = 2;
pub(super) const TOP: usize = 3;
pub(super) const BACK: usize = 4;
pub(super) const FRONT: usize = 5;

impl At {
    pub fn top(&self) -> bool {
        self.n.y > 0.5
    }
    pub fn bottom(&self) -> bool {
        self.n.y < -0.5
    }
    pub fn front(&self) -> bool {
        self.n.z > 0.5
    }
    pub fn back(&self) -> bool {
        self.n.z < -0.5
    }
    pub fn side(&self) -> bool {
        self.n.x.abs() > 0.5
    }
    /// Whole texels down from the box's top.
    pub fn row(&self) -> i32 {
        ((1.0 - self.f.y) * self.size.y - 1e-3).floor() as i32
    }
    /// Whole texels back from the box's front.
    pub fn depth(&self) -> i32 {
        ((1.0 - self.f.z) * self.size.z - 1e-3).floor() as i32
    }
    /// Whole texels from the box's right side (-x, the mob's right).
    pub fn col(&self) -> i32 {
        (self.f.x * self.size.x - 1e-3).floor() as i32
    }
    /// Whole texels in from the nearer side (x).
    pub fn inset(&self) -> i32 {
        self.col().min((self.size.x.round() as i32) - 1 - self.col())
    }
    /// A grain in `0..1` for this texel.
    pub fn noise(&self, seed: u32) -> f32 {
        hash(self.texel[0], self.texel[1], seed)
    }
    /// v1.14 Track 13: soft blotches in `0..1`, about `size` pixels across,
    /// that run on round the box's edges and from one part to the next.
    pub fn cloud(&self, size: f32, seed: u32) -> f32 {
        let q = self.p / size;
        let (base, t) = (q.floor(), q - q.floor());
        let t = t * t * (Vec3::splat(3.0) - 2.0 * t);
        (0..8).fold(0.0, |sum, i| {
            let step = Vec3::new((i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2) as f32);
            let w = Vec3::ONE - step + (2.0 * step - Vec3::ONE) * t;
            let c = (base + step).as_ivec3();
            sum + w.x * w.y * w.z * hash(c.x + 57 * c.z, c.y, seed)
        })
    }
}

/// `c` with a short-fur grain (streaks down the texture).
pub(super) fn fur(c: Rgb, at: &At, amount: f32) -> Rgba {
    let [x, y] = at.texel;
    shade(c, 1.0 - amount * 0.5 + hash(x, y / 2 + x * 7, 0x51F) * amount)
}

/// `c` with an even grain.
pub(super) fn speckle(c: Rgb, at: &At, amount: f32) -> Rgba {
    shade(c, 1.0 + (at.noise(0x5EC) - 0.5) * 2.0 * amount)
}

/// Mixes `a` toward `b` by `k`.
pub(super) fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    std::array::from_fn(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * k.clamp(0.0, 1.0)).round() as u8)
}

/// Paints every textured box of the rig `bones` at rest: `f` gives each
/// texel's colour, or `None` to leave it see-through. A texel already
/// painted (a net two boxes share) keeps its colour.
pub(super) fn paint_bones(img: &mut Image, bones: &'static [Bone], mut f: impl FnMut(&At) -> Option<Rgba>) {
    let parts = Rig::new(bones).parts();
    let mut parts = parts.iter();
    for (bone, b) in bones.iter().enumerate() {
        if b.boxes.is_empty() {
            continue;
        }
        let part = parts.next().expect("a part for every bone with boxes");
        for (cube, cuboid) in b.boxes.iter().enumerate() {
            let Some(tex) = cuboid.tex else { continue };
            let to_model = |v: Vec3| part.pivot + part.rot * (part.stretch * v);
            let (min, max) = (Vec3::from_array(cuboid.min), Vec3::from_array(cuboid.max));
            let (lo, hi) = (0..8)
                .map(|i| {
                    to_model(Vec3::new(
                        if i & 1 == 0 { min.x } else { max.x },
                        if i & 2 == 0 { min.y } else { max.y },
                        if i & 4 == 0 { min.z } else { max.z },
                    ))
                })
                .fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), q| (lo.min(q), hi.max(q)));
            let size = (hi - lo).max(Vec3::splat(1e-3));
            // The net's own size turned onto the model's axes (a grown box
            // keeps its net's texel count).
            let turn = glam::Mat3::from_quat(part.rot) * part.stretch;
            let net = Vec3::from_array(tex.size);
            let texels = Vec3::from_array(std::array::from_fn(|i| {
                (0..3).map(|j| turn.col(j)[i].abs() * net[j]).sum::<f32>().max(1e-3)
            }));
            for (face, mut texel, q) in skins::texels(cuboid, &tex) {
                if tex.wrap > 0 {
                    texel[0] = texel[0].rem_euclid(i32::from(tex.wrap));
                }
                if img.get(texel[0], texel[1])[3] != 0 {
                    continue;
                }
                let mut n = Vec3::ZERO;
                n[face / 2] = if face % 2 == 1 { 1.0 } else { -1.0 };
                let p = to_model(q);
                let cell = {
                    let t = (q - min) / (max - min).max(Vec3::splat(1e-6));
                    let whole = |t: f32, n: f32| (t * n).floor().clamp(0.0, (n - 1.0).max(0.0)) as i32;
                    [whole(t.x, net.x), whole(1.0 - t.y, net.y), whole(1.0 - t.z, net.z)]
                };
                let n = part.rot * n;
                let at = At { bone, cube, p, n, f: (p - lo) / size, size: texels, texel, cell, on: face };
                if let Some(c) = f(&at) {
                    img.set(texel[0], texel[1], c);
                }
            }
        }
    }
}

/// Paints one mob texture (any index from [`skins::CAMEL`] on).
pub(super) fn paint(t: Tex, img: &mut Image) {
    if skins::golems_illagers::contains(t) {
        match t {
            skins::IRON_GOLEM..=skins::SNOW_GOLEM => golems::paint(t, img),
            skins::COPPER_GOLEM..skins::WITCH => copper_golem::paint(t, img),
            skins::WITCH => witch::paint(img),
            skins::PILLAGER..=skins::ILLUSIONER => illagers::paint(t, img),
            skins::VEX | skins::VEX_CHARGING => vex::paint(t, img),
            skins::RAVAGER => ravager::paint(img),
            _ => fangs::paint(img),
        }
    } else if skins::is_monster(t) {
        match t {
            skins::SLIME..=skins::SULFUR_CUBE_INNER_SMALL => cubes::paint(t, img),
            skins::SILVERFISH => silverfish::paint(img),
            skins::PHANTOM | skins::PHANTOM_EYES => phantom::paint(t, img),
            skins::GUARDIAN | skins::GUARDIAN_ELDER => guardian::paint(t, img),
            skins::SHULKER..=skins::SHULKER_SPARK => shulker::paint(t, img),
            skins::BREEZE..=skins::BREEZE_WIND => breeze::paint(t, img),
            skins::CREAKING | skins::CREAKING_EYES => creaking::paint(t, img),
            skins::WARDEN..skins::WITHER => warden::paint(t, img),
            skins::WITHER..=skins::WITHER_ARMOR => wither::paint(t, img),
            _ => dragon::paint(t, img),
        }
    } else if skins::land_air::contains(t) {
        paint_land_air(t, img);
    } else if skins::water::has(t) {
        match t {
            skins::COD..skins::SQUID => fish::paint(t, img),
            skins::SQUID..skins::DOLPHIN => squid::paint(t, img),
            skins::DOLPHIN..skins::AXOLOTL => dolphin::paint(t, img),
            skins::AXOLOTL..skins::TURTLE => axolotl::paint(t, img),
            skins::TURTLE..skins::FROG => turtle::paint(t, img),
            skins::FROG..skins::BOAT => frog::paint(t, img),
            skins::BOAT..skins::CUSHION => boats::paint(t, img),
            _ => cushion::paint(t, img),
        }
    } else if skins::projectiles::has(t) {
        projectiles::paint(t, img);
    } else if skins::standing::has(t) {
        paint_standing(t, img);
    } else if (skins::ENDERMAN..=skins::STRIDER_COLD_BABY).contains(&t) {
        match t {
            skins::ENDERMAN..=skins::ENDERMITE => ender::paint(t, img),
            skins::BLAZE..=skins::MAGMA_CUBE => fire_mobs::paint(t, img),
            skins::PIGLIN..=skins::ZOMBIFIED_PIGLIN_BABY => piglin::paint(t, img),
            skins::HOGLIN..=skins::ZOGLIN_BABY => hoglin::paint(t, img),
            _ => strider::paint(t, img),
        }
    } else if (skins::HORSE..skins::LLAMA).contains(&t) {
        equine::paint(t, img);
    } else if (skins::LLAMA..=skins::TRADER_LLAMA_BABY).contains(&t) {
        llama::paint(t, img);
    } else if t >= skins::SKELETON {
        undead::paint(t, img);
    } else if t >= skins::COW {
        pasture::paint(t, img);
    } else if t < skins::NAUTILUS_SADDLE || t == skins::CAMEL_BABY {
        camel::paint(t, img);
    } else if t < skins::CAMEL_BABY {
        gear::paint(t, img);
    } else if (skins::CREEPER..=skins::SPIDER_EYES).contains(&t) {
        hostile::paint(t, img);
    } else {
        farm::paint(t, img);
    }
}

/// Whether `boxes` are an eyes layer: drawn at full brightness, and seen on
/// an invisible mob.
pub(super) fn eyes(boxes: &[Cuboid]) -> bool {
    [ender::ENDERMAN_EYE_BOXES, hostile::SPIDER_EYE_BOXES, phantom::EYE_BOXES, creaking::EYE_BOXES, breeze::EYE_BOXES]
        .iter()
        .any(|&e| std::ptr::eq(boxes, e))
}

/// v1.14 Track 11: the layers Java blends over `m`'s body: a slime's or
/// sulfur cube's shell, a breeze's wind, a warden's glowing layers and a
/// wither's armour; and (Track 19) a charged creeper's, and the see-through
/// boxes of an allay and a vex. `draw` takes each part and what to draw its
/// boxes with.
pub(super) fn blended_layers(
    m: &Mob,
    posed: &Parts,
    time: f32,
    alpha: f32,
    draw: &mut dyn FnMut(&Part, &skins::blended::Blend),
) {
    match m.kind {
        MobKind::Slime | MobKind::SulfurCube => cubes::shell(m, posed, draw),
        MobKind::Breeze => breeze::wind(m, time, alpha, draw),
        MobKind::Warden => warden::glow(m, posed, time, alpha, draw),
        MobKind::Wither => wither::armor(m, posed, time, draw),
        MobKind::Creeper => hostile::power(m, posed, time, draw),
        MobKind::Allay | MobKind::Vex => sheer(m, posed, draw),
        _ => {}
    }
}

/// v1.14 Track 19: how many of a part's `boxes`, from the first, are drawn
/// solid. The rest are the ones an allay's and a vex's textures let light
/// through (`entityTranslucent`): the robe, the tail and the allay's wings.
pub(super) fn solid_boxes(m: &Mob, boxes: &[Cuboid]) -> usize {
    match m.kind {
        MobKind::Allay | MobKind::Vex => {
            let is = |b: &[Cuboid]| std::ptr::eq(boxes, b);
            if is(allay::TORSO_BOXES) || is(vex::V_BODY) {
                1
            } else if is(allay::WING) {
                0
            } else {
                boxes.len()
            }
        }
        _ => boxes.len(),
    }
}

/// Draws those, mixed by their texture's alpha.
fn sheer(m: &Mob, posed: &Parts, draw: &mut dyn FnMut(&Part, &skins::blended::Blend)) {
    use skins::blended::{Blend, Mode};
    for p in posed.iter() {
        let boxes = &p.boxes[solid_boxes(m, p.boxes)..];
        if !boxes.is_empty() {
            draw(&Part { boxes, ..*p }, &Blend::new(p.skin.0[0], Mode::Mix));
        }
    }
}

/// `texel` with `alpha` of it there.
fn sheer_texel(texel: Rgba, alpha: u8) -> Rgba {
    [texel[0], texel[1], texel[2], alpha]
}

/// What dyes the layer [`skins::land_air::tint_layers`] names: a cat's
/// collar, or a wolf's dyed armour.
pub(super) fn layer_dye(m: &Mob) -> Rgb {
    match m.kind {
        MobKind::Wolf => wolf_armor::dye(m),
        _ => m.animal.as_ref().map_or([255; 3], |a| a.collar.rgb()),
    }
}

/// Paints one of the land and air mobs' textures.
fn paint_land_air(t: Tex, img: &mut Image) {
    use skins::land_air as la;
    match t {
        t if t < la::FOX => feline::paint(t, img),
        t if t < la::PARROT => fox::paint(t, img),
        t if t < la::GOAT => parrot::paint(t, img),
        t if t < la::BEE => goat::paint(t, img),
        t if t < la::BAT => bee::paint(t, img),
        la::BAT => bat::paint(t, img),
        t if t < la::PANDA => polar_bear::paint(t, img),
        t if t < la::ARMADILLO => panda::paint(t, img),
        t if t < la::ALLAY => armadillo::paint(t, img),
        la::ALLAY => allay::paint(t, img),
        t if t < la::HAPPY_GHAST => sniffer::paint(t, img),
        t if t < la::WOLF_ARMOR => happy_ghast::paint(t, img),
        _ => wolf_armor::paint(t, img),
    }
}

/// v1.14 Track 19: paints one of the textures of what rolls, hangs and
/// stands.
fn paint_standing(t: Tex, img: &mut Image) {
    match t {
        skins::MINECART => carts::paint(img),
        skins::END_CRYSTAL | skins::END_CRYSTAL_BEAM => crystal::paint(t, img),
        skins::ARMOR_STAND | skins::LEAD_KNOT => stand::paint(t, img),
        skins::CREEPER_ARMOR => hostile::paint_armor(img),
        skins::GUARDIAN_BEAM => guardian::paint_beam(img),
        skins::ENCHANTING_TABLE_BOOK => super::lectern_book::paint(img),
        _ => paintings::paint(t, img),
    }
}

/// v1.14 Track 13: the textures of the water mobs, boats and cushions, each
/// with the bones it is drawn on.
#[cfg(test)]
pub(super) fn water_rigs() -> Vec<(Tex, &'static [Bone])> {
    use skins::*;
    let mut out = vec![
        (COD, fish::COD_BONES),
        (SALMON, fish::SALMON_BONES),
        (PUFFERFISH, fish::PUFFER_SMALL_BONES),
        (PUFFERFISH, fish::PUFFER_MID_BONES),
        (PUFFERFISH, fish::PUFFER_BIG_BONES),
        (TROPICAL_A, fish::TROPICAL_A_BONES),
        (TROPICAL_B, fish::TROPICAL_B_BONES),
        (TADPOLE, fish::TADPOLE_BONES),
        (SQUID, squid::SQUID_BONES),
        (GLOW_SQUID, squid::SQUID_BONES),
        (SQUID_BABY, squid::SQUID_BABY_BONES),
        (GLOW_SQUID_BABY, squid::SQUID_BABY_BONES),
        (DOLPHIN, dolphin::DOLPHIN_BONES),
        (DOLPHIN_BABY, dolphin::DOLPHIN_BABY_BONES),
        (TURTLE, turtle::TURTLE_BONES),
        (TURTLE_BABY, turtle::TURTLE_BABY_BONES),
    ];
    out.extend((0..6).map(|i| (TROPICAL_A_PATTERN + i, fish::TROPICAL_A_PATTERN_BONES)));
    out.extend((0..6).map(|i| (TROPICAL_B_PATTERN + i, fish::TROPICAL_B_PATTERN_BONES)));
    out.extend((0..5).map(|i| (AXOLOTL + i, axolotl::AXOLOTL_BONES)));
    out.extend((0..5).map(|i| (AXOLOTL_BABY + i, axolotl::AXOLOTL_BABY_BONES)));
    out.extend((0..3).map(|i| (FROG + i, frog::FROG_BONES)));
    for wood in 0..water::WOODS.len() as u8 {
        out.push((BOAT + Tex::from(wood), boats::bones(wood, false)));
        out.push((CHEST_BOAT + Tex::from(wood), boats::bones(wood, true)));
    }
    out.extend((0..16).map(|i| (CUSHION + i, cushion::CUSHION_BONES)));
    out
}

/// `HumanoidModel`'s limbs on a rig whose first five bones are the body,
/// left leg, right leg, left arm and right arm (Java's order): the body's
/// twist, the legs' swing, the arms' turns, and the arms' pivots carried
/// round by the twist (`setupAttackAnimation`).
pub(super) fn humanoid_limbs(r: &mut Rig, h: &Humanoid) {
    r.y_rot(0, h.body_y);
    r.x_rot(1, h.left_leg);
    r.x_rot(2, h.right_leg);
    let (sin, cos) = h.body_y.sin_cos();
    for (i, arm) in [(3, h.left_arm), (4, h.right_arm)] {
        let x = r.at[i][0];
        r.at[i][0] = x * cos;
        r.at[i][2] = -x * sin;
        r.rot[i] = [arm.x, arm.y, arm.z];
    }
}

/// Which face of box `c`'s net a texel lies on, and its column and row
/// within that face (from the face's top left in the texture). Boxes
/// turned at rest paint by this, as the turn makes their model-space
/// normals ambiguous.
pub(super) fn net_face(c: &Cuboid, texel: [i32; 2]) -> (skins::Face, i32, i32) {
    use skins::Face;
    let tex = c.tex.expect("a textured box");
    for face in [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South] {
        let [x, y, w, h] = skins::rect(face, &tex).map(|v| v as i32);
        if (x..x + w).contains(&texel[0]) && (y..y + h).contains(&texel[1]) {
            return (face, texel[0] - x, texel[1] - y);
        }
    }
    unreachable!("texel {texel:?} is on the net")
}

/// How many texels of a side face lie below this one, counting row by row
/// up from the bottom (across the box's width, or its depth on the
/// sides).
pub(super) fn from_bottom(at: &At) -> i32 {
    let rows = at.size.y.round() as i32;
    let (across, c) =
        if at.side() { (at.size.z.round() as i32, at.depth()) } else { (at.size.x.round() as i32, at.col()) };
    (rows - 1 - at.row()) * across + c
}

/// v1.14 Track 10: a posed part's frame as Java's render layers see it
/// after `translateAndRotate`: blocks from the part's pivot, y down and z
/// back (`origin`, `body` and `scale` as [`super::build`] places the
/// model).
pub(super) fn java_frame(part: &Part, origin: Vec3, body: Quat, scale: f32) -> glam::Mat4 {
    use glam::Mat4;
    Mat4::from_translation(origin)
        * Mat4::from_quat(body)
        * Mat4::from_scale(Vec3::splat(scale / 16.0))
        * Mat4::from_translation(part.pivot)
        * Mat4::from_quat(part.rot)
        * Mat4::from_rotation_x(std::f32::consts::PI)
        * Mat4::from_scale(Vec3::splat(16.0))
}

/// v1.14 Track 10: `ItemInHandLayer`'s chain from the hand a model's
/// `translateToHand` leaves (a [`java_frame`], turned as the model turns
/// it) to the held item's model space: -90 degrees about x, 180 about y
/// and the adult offset of (1, 2, -10) sixteenths.
pub(super) fn in_hand(hand: glam::Mat4) -> glam::Mat4 {
    use glam::Mat4;
    hand * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)
        * Mat4::from_rotation_y(std::f32::consts::PI)
        * Mat4::from_translation(Vec3::new(1.0, 2.0, -10.0) / 16.0)
}

/// v1.14 Track 10: a block a mob shows as a block (a golem's pumpkin, poppy
/// or rod decoration, what a sulfur cube or an enderman holds): Java's
/// `BlockModelRenderState`, as a mooshroom's mushrooms are.
pub(super) fn push_block(
    block: crate::world::block::Block,
    transform: glam::Mat4,
    light: ([u8; 4], u8),
    overlay: Overlay,
    out: &mut EntityMesh,
) {
    out.push_block(PlacedBlock {
        block,
        transform,
        sky_light: f32::from(light.0[0]) / 255.0,
        block_light: f32::from(light.1) / 255.0,
        overlay,
    });
}

/// The red a block takes from a mob lit as `light` that is hurt
/// (`getOverlayCoords(state, 0)`).
pub(super) fn hurt(light: [u8; 4]) -> Overlay {
    if light[2] > 0 { Overlay::Hurt } else { Overlay::None }
}

/// v1.14 Track 10: the kinds whose mesh `LayerDefinitions` scales by the
/// villagers' 0.9375 (`villagerLikeScale`): grown villagers and traders,
/// the witch and the illagers.
pub(super) fn villager_like(kind: MobKind) -> bool {
    use MobKind::*;
    matches!(kind, Villager | WanderingTrader | Witch | Pillager | Vindicator | Evoker | Illusioner)
}

/// v1.14 Track 10: what the golems, the witch and the vex carry, each on
/// its own layer: a copper golem's cargo and rod decoration, an iron
/// golem's poppy, a snow golem's pumpkin, a
/// witch's potion and a vex's sword. `place` is the model's origin, turn
/// and scale; `hidden` is whether the body is invisible and the outline's
/// colour when it glows.
pub(super) fn held(
    m: &Mob,
    posed: &Parts,
    place: (Vec3, Quat, f32),
    light: ([u8; 4], u8),
    hidden: (bool, Option<Rgb>),
    out: &mut EntityMesh,
) {
    let (origin, body, scale) = place;
    match m.kind {
        MobKind::CopperGolem => copper_golem::held(m, posed, origin, body, scale, light, out),
        MobKind::Witch => witch::held(m, posed, origin, body, scale, light, out),
        MobKind::Vex => vex::held(m, posed, origin, body, scale, light, out),
        MobKind::IronGolem if m.offer_flower_tick() > 0 => {
            golems::flower(java_frame(&posed[golems::RIGHT_ARM], origin, body, scale), light, out);
        }
        MobKind::SnowGolem if !m.sheared => {
            let head = &posed[golems::SNOW_HEAD];
            // `SnowGolemHeadLayer`: an invisible golem's shows only as its
            // outline, when it glows.
            if !hidden.0 {
                golems::pumpkin(java_frame(head, origin, body, scale), light, out);
            }
            if let Some(rgb) = hidden.1 {
                let mark = out.glow_start().in_color(rgb);
                let at = |v: Vec3| origin + body * (head.pivot + head.rot * v) * scale / 16.0;
                push_cuboid(out, &golems::PUMPKIN_OUTLINE, &at, body * head.rot, light, (FIRE, 0.0), 0.0);
                out.glow_only(mark);
            }
        }
        _ => {}
    }
}

/// The part drawing `boxes`, by its boxes.
pub(super) fn find(p: &Parts, boxes: &'static [Cuboid]) -> Option<usize> {
    p.iter().position(|q| std::ptr::eq(q.boxes, boxes))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Every round 3 texture paints something, and none is a copy of
    /// another.
    #[test]
    fn every_texture_from_round_three_on_is_painted_and_its_own() {
        let all = skins::textures();
        let mut seen = std::collections::HashSet::new();
        for t in skins::CAMEL..skins::COUNT as Tex {
            let img = &all[usize::from(t)];
            assert_eq!([img.w, img.h], skins::size(t), "{}", skins::java_path(t));
            assert!(img.px.iter().any(|p| p[3] != 0), "{} is empty", skins::java_path(t));
            assert!(seen.insert(img.px.clone()), "{} repeats another texture", skins::java_path(t));
        }
        assert_eq!(skins::java_path(skins::CAMEL_HUSK_SADDLE), "equipment/camel_husk_saddle/saddle");
        assert_eq!(skins::java_path(skins::NAUTILUS_ARMOR + 4), "equipment/nautilus_body/netherite");
        assert_eq!(skins::java_path(skins::PIG + 2), "pig/pig_cold");
        assert_eq!(skins::java_path(skins::PIG_BABY), "pig/pig_temperate_baby");
        assert_eq!(skins::java_path(skins::SPIDER_EYES), "spider/spider_eyes");
    }

    /// The fraction of a box face's texels that are opaque in texture `t`.
    pub fn opaque(t: Tex, c: &Cuboid, face: skins::Face) -> f32 {
        let [ox, oy] = skins::ORIGINS[usize::from(t)].map(i32::from);
        let tex = c.tex.expect("a textured box");
        let [x, y, w, h] = skins::rect(face, &tex).map(|v| v as i32);
        let mut n = 0;
        for yy in y..y + h {
            for xx in x..x + w {
                n += i32::from(skins::atlas_texel(ox + xx, oy + yy)[3] > 25);
            }
        }
        n as f32 / (w * h).max(1) as f32
    }

    /// Every box of `bones` carries a net, and matches Java's numbers
    /// `(origin, size, texOffs)` box by box (this game's axes from Java's).
    pub fn assert_nets(bones: &[Bone], java: &[([f32; 3], [f32; 3], [i16; 2])]) {
        let boxes: Vec<&Cuboid> = bones.iter().flat_map(|b| b.boxes.iter()).collect();
        assert_eq!(boxes.len(), java.len(), "box count");
        for (c, &(o, s, uv)) in boxes.iter().zip(java) {
            let tex = c.tex.expect("textured");
            assert_eq!((tex.uv, tex.size), (uv, s), "{o:?}");
            // `jbox` (a grown box keeps its net's size and its centre).
            let want = super::super::rig::jbox(o, s, [0; 3], 0);
            for k in 0..3 {
                let (a, b) = ((c.min[k] + c.max[k]) / 2.0, (want.min[k] + want.max[k]) / 2.0);
                assert!((a - b).abs() < 1e-3, "{o:?} {s:?}: centre {k}");
            }
        }
    }

    /// One of Java's parts: its parent's place in the table ([`ROOT`] for
    /// the root), its `PartPose` offset and rotation, and its boxes
    /// `(origin, size, texOffs, CubeDeformation, mirror)`.
    pub type JavaPart<'a> = (u8, [f32; 3], [f32; 3], &'a [JavaBox]);
    pub type JavaBox = ([f32; 3], [f32; 3], [i16; 2], f32, bool);

    /// `bones` is Java's part tree: every part's parent, offset and turn,
    /// and every box's place, size, growth, net and mirroring.
    pub fn assert_model(bones: &[Bone], java: &[JavaPart]) {
        assert_eq!(bones.len(), java.len(), "part count");
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);
        for (i, (b, &(parent, at, rot, boxes))) in bones.iter().zip(java).enumerate() {
            assert_eq!(b.parent, parent, "part {i}'s parent");
            assert!(near(b.at, at), "part {i}: at {:?}, not {at:?}", b.at);
            assert!(near(b.rot, rot), "part {i}: turned {:?}, not {rot:?}", b.rot);
            let nets: Vec<_> = boxes.iter().map(|&(o, s, uv, ..)| (o, s, uv)).collect();
            assert_nets(std::slice::from_ref(b), &nets);
            for (c, &(o, size, _, grown, mirrored)) in b.boxes.iter().zip(boxes) {
                assert_eq!(c.tex.unwrap().mirror, mirrored, "part {i} {o:?}: mirrored");
                let wide: [f32; 3] = std::array::from_fn(|k| c.max[k] - c.min[k]);
                assert!(near(wide, size.map(|s| s + 2.0 * grown)), "part {i} {o:?}: {wide:?} across");
            }
        }
    }

    /// Every face of every box of `bones` with any area has texels in `t`,
    /// but for the `(part, box, face)`s Java leaves clear.
    pub fn assert_painted(t: Tex, bones: &[Bone], clear: &[(usize, usize, skins::Face)]) {
        use skins::Face::*;
        for (i, b) in bones.iter().enumerate() {
            for (j, c) in b.boxes.iter().enumerate() {
                for face in [Down, Up, West, North, East, South] {
                    let [_, _, w, h] = skins::rect(face, &c.tex.unwrap());
                    if w * h > 0.0 {
                        let bare = clear.contains(&(i, j, face));
                        let got = opaque(t, c, face);
                        assert_eq!(got == 0.0, bare, "{} part {i} box {j} {face:?}: {got}", skins::java_path(t));
                    }
                }
            }
        }
    }

    /// A mesh of `m` alone, seen from outside, and how each held item lies
    /// in it.
    pub fn mesh(m: &Mob) -> EntityMesh {
        let mut out = EntityMesh::default();
        assert_eq!(build(std::slice::from_ref(m), glam::DVec3::NEG_X * 8.0, Vec3::X, 100.0, 1.0, &mut out), 1);
        out
    }

    /// Where a held item's own point `p` lies, in pixels from the mob's
    /// feet: ahead of it, up, and to its left.
    pub fn held_at(item: &HeldItemModel, p: Vec3) -> Vec3 {
        in_pixels(item.transform, p)
    }

    /// [`held_at`] for a block it shows.
    pub fn placed_at(block: &PlacedBlock, p: Vec3) -> Vec3 {
        in_pixels(block.transform, p)
    }

    fn in_pixels(at: glam::Mat4, p: Vec3) -> Vec3 {
        let v = (at.transform_point3(p) - Vec3::X * 8.0) * 16.0;
        Vec3::new(v.x, v.y, -v.z)
    }

    /// A part's turn is Java's `(xRot, yRot, zRot)`.
    #[track_caller]
    pub fn assert_turn(p: &Part, java: [f32; 3]) {
        let want = super::super::rig::java_quat(java);
        assert!(p.rot.dot(want).abs() > 1.0 - 1e-5, "{} is not {java:?}", p.rot);
    }

    /// Java's eyes layers take no overlay (`EyesLayer`, `BreezeEyesLayer`
    /// and the `eyes` pipeline the creaking's use): a struck mob's body
    /// turns red and its eyes go on glowing in their own colour.
    #[test]
    fn eyes_keep_their_colour_while_the_body_reddens() {
        use MobKind as K;
        for kind in [K::Phantom, K::Spider, K::CaveSpider, K::Enderman, K::Breeze, K::Creaking] {
            let mut m = Mob::new(kind, DVec3::ZERO, 0.0);
            m.hurt = 0.5;
            if let Some(s) = &mut m.creaking {
                s.active = true;
            }
            let mut out = EntityMesh::default();
            build(std::slice::from_ref(&m), DVec3::new(-4.0, 0.0, 0.0), Vec3::X, 64.0, 1.0, &mut out);
            let (eyes, body): (Vec<&skins::SkinnedBox>, Vec<_>) = out.skinned().iter().partition(|b| b.light[3] == 255);
            assert!(!eyes.is_empty() && !body.is_empty(), "{kind:?}: {} eyes", eyes.len());
            assert!(eyes.iter().all(|b| b.light[2] == 0), "{kind:?}'s eyes redden");
            assert!(body.iter().all(|b| b.light[2] == 255), "{kind:?}'s body doesn't");
        }
    }
}
