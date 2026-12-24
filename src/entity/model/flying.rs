//! v1.14 Track 19: what flies, on Java 26.4.1's models and pictures: arrows
//! (`ArrowModel`), tridents (`TridentModel`), a llama's spit
//! (`LlamaSpitModel`); thrown items,
//! rockets and eyes of ender as the item's own model turned to the camera
//! (`ThrownItemRenderer`, `FireworkEntityRenderer`); the fishing hook and
//! experience orbs, each a picture turned to the camera
//! (`FishingHookRenderer`, `ExperienceOrbRenderer`).
//!
//! The pictures are in the mob atlas (`skins::flying`), so arrows and
//! tridents are part of its one draw. Every one of them takes the light of
//! its place ([`MobView::light`]) and stands where Java has it: its position
//! is the bottom centre of its box.

use std::f32::consts::{FRAC_PI_2, PI};

use glam::{DVec3, Mat3, Mat4, Vec3};

use super::super::draw_distance::DrawDistance;
use super::super::{Arrow, XpOrb, bobber, eye, firework, pearl, potion, thrown, trident};
use super::rig::jtex;
use super::skins::{self, Skin, blended, flying as art};
use super::*;
use crate::content::item_display;
use crate::inventory::Stack;
use crate::item::Item;
use crate::resource_pack::models::{DisplayContext, Holder, View, enter};
use crate::simulation::experience;

pub mod held_trident;
pub mod line;

/// The view what flies is drawn for.
#[derive(Clone, Copy)]
pub struct Scene<'a> {
    pub camera: DVec3,
    pub sight: MobView<'a>,
    pub view: DrawDistance,
    /// Seconds, for the flames.
    pub time: f32,
    pub alpha: f64,
}

/// What the renderers ask of an entity's type and class.
#[derive(Clone, Copy)]
struct Type {
    /// Its box, a cube's side (`EntityTypes`).
    size: f32,
    /// `getEyeHeight`, where `getPackedLightCoords` reads the light.
    eye: f32,
    /// `clientTrackingRange`, chunks.
    chunks: u8,
    reach: Reach,
    /// `shouldRenderAtSqrDistance` or `shouldRender` of its class: not in
    /// its first two ticks within 3.5 blocks of the camera, which is where
    /// it is thrown from.
    hides: bool,
    /// How much its renderer grows its box to look for it in the view
    /// (`getBoundingBoxForCulling`).
    reaches: f32,
}

/// How far off a type is drawn.
#[derive(Clone, Copy)]
enum Reach {
    /// `Entity.shouldRenderAtSqrDistance`: 64 blocks for each block of the
    /// box, times Entity Distance; an arrow's box counts ten times.
    Scaled(f64),
    /// This many blocks, whatever the options say.
    Blocks(f64),
    /// As far as the client has it (`ThrownTridentRenderer.shouldRender`).
    Tracked,
}

impl Type {
    /// Whether the client has one at `pos`, `far` from the camera, and
    /// draws it at that distance.
    fn in_range(&self, view: &DrawDistance, pos: DVec3, far: DVec3) -> bool {
        let near = match self.reach {
            Reach::Scaled(size) => view.renders(far, size),
            Reach::Blocks(blocks) => view.within(far, blocks),
            Reach::Tracked => true,
        };
        near && view.tracked(pos, self.chunks)
    }
}

const ARROW: Type = Type { size: 0.5, eye: 0.13, chunks: 4, reach: Reach::Scaled(5.0), hides: false, reaches: 0.0 };
/// Its shaft trails a block and two thirds behind its place.
const TRIDENT: Type = Type { reach: Reach::Tracked, reaches: 1.5, ..ARROW };
/// `ThrowableProjectile`: four times its box's size in blocks of 64.
const THROWN: Type = Type { size: 0.25, eye: 0.2125, chunks: 4, reach: Reach::Blocks(64.0), hides: true, reaches: 0.0 };
const SPIT: Type = Type { reach: Reach::Scaled(0.25), hides: false, ..THROWN };
/// `AbstractWindCharge`'s eyes are at its feet; only a player's hides.
const WIND: Type = Type { size: 0.3125, eye: 0.0, chunks: 4, reach: Reach::Blocks(80.0), hides: true, reaches: 0.0 };
const BREEZE_WIND: Type = Type { hides: false, ..WIND };
const ROCKET: Type = Type { hides: false, ..THROWN };
const SPAWNER: Type = Type { chunks: 8, reach: Reach::Scaled(0.25), ..ROCKET };
const HOOK: Type = ROCKET;
const ORB: Type = Type { size: 0.5, eye: 0.425, chunks: 6, reach: Reach::Scaled(0.5), hides: false, reaches: 0.0 };

/// Where one is in the view, and its light.
#[derive(Clone, Copy)]
struct At {
    rel: Vec3,
    light: ([u8; 4], u8),
}

/// One of them as the lists have it: its last two places, how long it has
/// flown and whether it burns.
struct Flier {
    previous: DVec3,
    pos: DVec3,
    ticks: u32,
    burning: bool,
}

fn missile_type(kind: thrown::Kind) -> &'static Type {
    match kind {
        thrown::Kind::LlamaSpit => &SPIT,
        thrown::Kind::WindCharge => &WIND,
        thrown::Kind::BreezeWindCharge => &BREEZE_WIND,
        _ => &THROWN,
    }
}

impl Scene<'_> {
    /// A forced name still follows the projectile's visibility, including
    /// the two ticks hidden near the thrower.
    pub(super) fn shows_name(
        &self,
        e: &crate::entity::Entities,
        p: crate::entity::passing::Passing,
        pos: DVec3,
    ) -> bool {
        use crate::entity::passing::Passing::*;
        let (kind, ticks) = match p {
            Thrown(i) => (missile_type(e.thrown[i].kind), e.thrown[i].ticks()),
            Pearl(i) => (&THROWN, e.pearls[i].ticks()),
            Potion(i) => (&THROWN, e.potions[i].ticks()),
            Eye(i) => (&THROWN, e.eyes[i].ticks()),
            Rocket(_) => (&ROCKET, 0),
            Knot(_) => return pos.distance_squared(self.camera) < 32. * 32.,
            _ => return true,
        };
        self.in_view(pos, ticks, kind)
    }

    fn in_view(&self, pos: DVec3, ticks: u32, t: &Type) -> bool {
        let far = pos - self.camera;
        let rel = far.as_vec3();
        if !t.in_range(&self.view, pos, far)
            || self.view.fogged(rel, t.size + t.reaches)
            || t.hides && ticks < 2 && far.length_squared() < 12.25
        {
            return false;
        }
        if let Some(visible) = self.sight.visible {
            // `EntityRenderer.shouldRender` grows it by half a block more.
            let grown = t.reaches + 0.5;
            let (side, up) = (t.size * 0.5 + grown, t.size + grown);
            let (lo, hi) = (rel - Vec3::new(side, grown, side), rel + Vec3::new(side, up, side));
            if visible(lo, hi) == PoseVisibility::Culled {
                return false;
            }
        }
        true
    }

    /// Where `one` is drawn, with the flame of one that burns
    /// (`EntityRenderer.displayFireAnimation`) over its box.
    fn place(&self, one: &Flier, t: &Type, out: &mut EntityMesh) -> Option<At> {
        let pos = one.previous.lerp(one.pos, self.alpha);
        if !self.in_view(pos, one.ticks, t) {
            return None;
        }
        let rel = (pos - self.camera).as_vec3();
        let [sky, block] = self.sight.light_at(pos + DVec3::Y * f64::from(t.eye));
        if one.burning {
            flame::flame(out, rel, (t.size, t.size), self.sight.forward, sky, self.time);
        }
        // `getBlockLightLevel`: 15 for one on fire.
        Some(At { rel, light: ([sky, 0, 0, 0], if one.burning { 255 } else { block }) })
    }

    /// The visible fire flag changes the flame and its light, never the
    /// saved burn timer or the geometry copied to the outline mask.
    fn place_object(
        &self,
        mut one: Flier,
        t: &Type,
        data: crate::entity::flags::MapData,
        out: &mut EntityMesh,
    ) -> Option<At> {
        use crate::entity::flags::Flag;
        one.burning |= data.has(Flag::HasVisualFire);
        let mark = (one.burning && data.has(Flag::Glowing)).then(|| out.glow_start());
        let at = self.place(&one, t, out)?;
        if let Some(start) = mark {
            out.unoutlined_since(start);
        }
        Some(at)
    }

    /// [`Self::place`] for a wind charge: its place in the view and its
    /// light.
    pub(super) fn wind(&self, t: &thrown::Thrown, out: &mut EntityMesh) -> Option<(Vec3, ([u8; 4], u8))> {
        let one = Flier { previous: t.previous_pos, pos: t.pos, ticks: t.ticks(), burning: t.burning() };
        self.place_object(one, missile_type(t.kind), t.identity.map_data, out).map(|at| (at.rel, at.light))
    }

    /// `Camera.orientation`: right, up, and back toward the viewer.
    fn facing(&self) -> Mat3 {
        let forward = self.sight.forward.normalize_or(Vec3::NEG_Z);
        let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
        Mat3::from_cols(right, right.cross(forward), -forward)
    }
}

/// A part whose boxes are turned by `turn`, scaled to `scale` blocks a
/// pixel, about `at`.
fn frame(turn: Mat3, at: Vec3, scale: f32) -> BoxFrame {
    let mut shade = [0; 6];
    for axis in 0..3 {
        let n = turn.col(axis);
        shade[axis * 2] = face_shade(-n);
        shade[axis * 2 + 1] = face_shade(n);
    }
    let [x, y, z] = [0, 1, 2].map(|i| turn.col(i) * scale);
    BoxFrame { rows: [[x.x, y.x, z.x, at.x], [x.y, y.y, z.y, at.y], [x.z, y.z, z.z, at.z]], shade }
}

fn textured(out: &mut EntityMesh, c: &Cuboid, skin: skins::Tex, frame: &BoxFrame, light: ([u8; 4], u8), flags: u8) {
    let Some(tex) = c.tex else { return };
    let mut b = skins::instance(c, &tex, (Skin::one(skin), None), frame, light, ([0.0; 3], 0.0));
    b.shade[7] = flags;
    skins::emit(out, b);
}

/// Java's model space (y down, z back) in a [`Cuboid`]'s: both are turned
/// half round about x.
const HALF_TURN: Mat3 = Mat3::from_cols(Vec3::X, Vec3::NEG_Y, Vec3::NEG_Z);

/// `Axis.YP.rotationDegrees(yRot - 90) * Axis.ZP.rotationDegrees(xRot)`,
/// which turns x to point along `dir` and leaves z level.
pub(in crate::entity) fn along(dir: Vec3) -> Mat3 {
    let x = dir.normalize_or(Vec3::Z);
    let level = Vec3::new(x.x, 0.0, x.z).normalize_or(Vec3::Z);
    let z = Vec3::new(-level.z, 0.0, level.x);
    Mat3::from_cols(x, z.cross(x), z)
}

// --------------------------------------------------------------- arrows

/// `ArrowModel.createBodyLayer`'s root and its `back`, scaled.
const ARROW_SCALE: f32 = 0.9;
const BACK_SCALE: f32 = 0.8;
const BACK_AT: f32 = -11.0;
/// The feathers from behind, and one side of the arrow, whose texture is
/// squeezed to four fifths of its height (`texScaleV` 0.8), so five rows
/// cover its four pixels.
static BACK: Cuboid = jtex([0.0, -2.5, -2.5], [0.0, 5.0, 5.0], [0, 0]);
static CROSS: Cuboid = {
    let mut c = jtex([-12.0, -2.0, 0.0], [16.0, 4.0, 0.0], [0, 0]);
    if let Some(t) = &mut c.tex {
        t.size[1] = 5.0;
    }
    c
};

/// `ArrowModel` at `origin`, its x along `turn`'s first column, `scale`
/// blocks a pixel: the back plane and the two crossed planes.
pub(in crate::entity) fn arrow(
    out: &mut EntityMesh,
    sheet: skins::Tex,
    origin: Vec3,
    turn: Mat3,
    scale: f32,
    light: ([u8; 4], u8),
) {
    // An eighth, then a quarter turn more, about its length.
    const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let (y, z) = (turn.y_axis, turn.z_axis);
    let eighth = Mat3::from_cols(turn.x_axis, (y + z) * H, (z - y) * H);
    let quarter = Mat3::from_cols(turn.x_axis, eighth.z_axis, -eighth.y_axis);
    let s = scale * ARROW_SCALE;
    let back = frame(eighth * HALF_TURN, origin + turn.x_axis * (BACK_AT * s), s * BACK_SCALE);
    textured(out, &BACK, sheet, &back, light, skins::ONE_SIDED);
    for turn in [eighth, quarter] {
        textured(out, &CROSS, sheet, &frame(turn * HALF_TURN, origin, s), light, skins::ONE_SIDED);
    }
}

/// How many planes [`arrow`] draws.
pub const ARROW_BOXES: usize = 3;

/// `ArrowModel.setupAnim`: an arrow that has just hit shivers, `shake`
/// ticks before it is still.
fn shiver(shake: f32) -> f32 {
    if shake > 0.0 { (-(shake * 3.0).sin() * shake).to_radians() } else { 0.0 }
}

/// `ArrowRenderer` with `TippableArrowRenderer`'s and
/// `SpectralArrowRenderer`'s pictures. Java 26.4.1 tints no arrow in the
/// world ([`Arrow::looks_tipped`]).
pub fn build_arrows(arrows: &[Arrow], scene: &Scene<'_>, out: &mut EntityMesh) {
    for a in arrows {
        let sunk = a.sunk();
        // In the tick it hit, it came from the air.
        let was = if a.previous_pos == a.pos { sunk } else { DVec3::ZERO };
        let one = Flier {
            previous: a.previous_pos - was,
            pos: a.pos - sunk,
            ticks: 2,
            burning: a.burning() || a.map_data.has(crate::entity::flags::Flag::HasVisualFire),
        };
        let Some(at) = scene.place(&one, &ARROW, out) else { continue };
        let sheet = if a.spectral {
            art::ARROW_SPECTRAL
        } else if a.looks_tipped() {
            art::ARROW_TIPPED
        } else {
            art::ARROW
        };
        let turn = along(a.facing(scene.alpha as f32));
        let shake = a.shake - scene.alpha as f32;
        let turn = if shake > 0.0 { turn * Mat3::from_rotation_z(shiver(shake)) } else { turn };
        let mark = out.glow_start().in_color(out.outline_of(a.uuid));
        arrow(out, sheet, at.rel, turn, 1.0 / 16.0, at.light);
        out.glow_end(mark, a.map_data.has(crate::entity::flags::Flag::Glowing));
    }
}

/// `TridentModel.createLayer`: the pole, then on it the crossbar and the
/// three prongs, the right one's net mirrored. Java turns it to fly along
/// -y.
static TRIDENT_MODEL: [Cuboid; 5] = [
    jtex([-0.5, 2.0, -0.5], [1.0, 25.0, 1.0], [0, 6]),
    jtex([-1.5, 0.0, -0.5], [3.0, 2.0, 1.0], [4, 0]),
    jtex([-2.5, -3.0, -0.5], [1.0, 4.0, 1.0], [4, 3]),
    jtex([-0.5, -4.0, -0.5], [1.0, 4.0, 1.0], [0, 0]),
    jtex([1.5, -3.0, -0.5], [1.0, 4.0, 1.0], [4, 3]).mirrored(),
];

/// `ThrownTridentRenderer`: the model along the flight, glinting when the
/// trident does. It doesn't shiver as an arrow does.
pub fn build_tridents(tridents: &[trident::Trident], scene: &Scene<'_>, out: &mut EntityMesh) {
    for t in tridents {
        let one = Flier {
            previous: t.previous_pos,
            pos: t.pos,
            ticks: 2,
            burning: t.burning() || t.map_data.has(crate::entity::flags::Flag::HasVisualFire),
        };
        let Some(at) = scene.place(&one, &TRIDENT, out) else { continue };
        let turn = along(t.facing(scene.alpha as f32));
        // `Axis.ZP.rotationDegrees(xRot + 90)`.
        let turn = Mat3::from_cols(turn.y_axis, -turn.x_axis, turn.z_axis) * HALF_TURN;
        let frame = frame(turn, at.rel, 1.0 / 16.0);
        let glint = if t.foil() { skins::GLINT } else { 0 };
        let mark = out.glow_start().in_color(out.outline_of(t.uuid));
        for c in &TRIDENT_MODEL {
            textured(out, c, art::TRIDENT, &frame, at.light, glint);
        }
        out.glow_end(mark, t.map_data.has(crate::entity::flags::Flag::Glowing));
    }
}

// --------------------------------------------------------- thrown items

/// A stack turned to the camera, and how its model lies in that.
#[derive(Clone, Copy)]
struct Sprite {
    stack: Stack,
    view: View,
    ground: Mat4,
}

impl Sprite {
    /// `ItemDisplayContext.GROUND` for the entity `id`, as a resource pack's
    /// or the game's own model has it.
    fn new(stack: Stack, id: &'static str) -> Self {
        let view = View::new(DisplayContext::Ground, Holder::Thing).of(id);
        let _view = enter(view);
        Self { stack, view, ground: item_display::Context::Ground.matrix(&item_display::drawn(&stack)) }
    }

    fn draw(&self, out: &mut EntityMesh, at: &At, turn: Mat4) {
        out.push_held(HeldItemModel {
            stack: self.stack,
            transform: Mat4::from_translation(at.rel) * turn * self.ground,
            sky_light: f32::from(at.light.0[0]) / 255.0,
            block_light: f32::from(at.light.1) / 255.0,
            block: None,
            icon: None,
            tint: None,
            view: self.view,
        });
    }
}

/// The last sprite made, kept for the next of the same stack.
#[derive(Default)]
struct Sprites(Option<Sprite>);

impl Sprites {
    fn of(&mut self, stack: Stack, id: &'static str) -> &Sprite {
        if self.0.is_none_or(|s| s.stack != stack) {
            self.0 = None;
        }
        self.0.get_or_insert_with(|| Sprite::new(stack, id))
    }
}

/// The item a thrown thing of this kind shows, `None` for those with a
/// model.
pub fn thrown_item(kind: thrown::Kind) -> Option<Item> {
    use thrown::Kind as K;
    Some(match kind {
        K::Snowball => Item::SNOWBALL,
        K::Egg => Item::EGG,
        K::BlueEgg => crate::content::farm_variant::BLUE_EGG,
        K::BrownEgg => crate::content::farm_variant::BROWN_EGG,
        K::ExperienceBottle => Item::EXPERIENCE_BOTTLE,
        K::IceBall => crate::content::ice_ball::ICE_BALL,
        K::LlamaSpit | K::WindCharge | K::BreezeWindCharge => return None,
    })
}

/// Snowballs, eggs, bottles o' enchanting and ice balls
/// (`ThrownItemRenderer`), and a llama's spit.
pub fn build_thrown(thrown: &[thrown::Thrown], scene: &Scene<'_>, out: &mut EntityMesh) {
    let facing = Mat4::from_mat3(scene.facing());
    let mut sprites = Sprites::default();
    for t in thrown {
        let one = Flier { previous: t.previous_pos, pos: t.pos, ticks: t.ticks(), burning: t.burning() };
        if matches!(t.kind, thrown::Kind::WindCharge | thrown::Kind::BreezeWindCharge) {
            continue; // build_wind_charges
        }
        let Some(at) = scene.place_object(one, missile_type(t.kind), t.identity.map_data, out) else { continue };
        match thrown_item(t.kind) {
            Some(item) => {
                let stack = t.own.unwrap_or_else(|| Stack::new(item, 1));
                sprites.of(stack, t.kind.java_id()).draw(out, &at, facing);
            }
            None => spit(out, &at, t.facing(scene.alpha as f32)),
        }
    }
}

/// Thrown ender pearls (`ThrownItemRenderer`).
pub fn build_pearls(pearls: &[pearl::Pearl], scene: &Scene<'_>, out: &mut EntityMesh) {
    let facing = Mat4::from_mat3(scene.facing());
    let mut sprites = Sprites::default();
    for p in pearls {
        let one = Flier { previous: p.previous_pos, pos: p.pos, ticks: p.ticks(), burning: p.burning() };
        if let Some(at) = scene.place_object(one, &THROWN, p.identity.map_data, out) {
            sprites.of(p.shown(), "ender_pearl").draw(out, &at, facing);
        }
    }
}

/// Splash and lingering potions (`ThrownItemRenderer`), the liquid in its
/// colour.
pub fn build_potions(potions: &[potion::ThrownPotion], scene: &Scene<'_>, out: &mut EntityMesh) {
    let facing = Mat4::from_mat3(scene.facing());
    let mut sprites = Sprites::default();
    for p in potions {
        let one = Flier { previous: p.previous_pos, pos: p.pos, ticks: p.ticks(), burning: p.burning() };
        if let Some(at) = scene.place_object(one, &THROWN, p.identity.map_data, out) {
            let id = if p.lingering { "lingering_potion" } else { "splash_potion" };
            sprites.of(p.shown(), id).draw(out, &at, facing);
        }
    }
}

/// Eyes of ender (`ThrownItemRenderer` at full brightness: block light 15).
pub fn build_eyes(eyes: &[eye::EnderEye], scene: &Scene<'_>, out: &mut EntityMesh) {
    let facing = Mat4::from_mat3(scene.facing());
    let mut sprites = Sprites::default();
    for e in eyes {
        let one = Flier { previous: e.previous_pos, pos: e.pos, ticks: e.ticks(), burning: false };
        if let Some(mut at) = scene.place_object(one, &THROWN, e.identity.map_data, out) {
            at.light.1 = 255;
            sprites.of(e.shown(), "eye_of_ender").draw(out, &at, facing);
        }
    }
}

/// `FireworkEntityRenderer`: the rocket's item turned to the camera, or,
/// one a crossbow or dispenser shot, laid over on its back in the camera's
/// frame. One a glider holds isn't drawn.
pub fn build_fireworks(rockets: &[firework::Rocket], scene: &Scene<'_>, out: &mut EntityMesh) {
    let facing = Mat4::from_mat3(scene.facing());
    let shot = facing * Mat4::from_rotation_z(PI) * Mat4::from_rotation_y(PI) * Mat4::from_rotation_x(FRAC_PI_2);
    let mut sprites = Sprites::default();
    for r in rockets.iter().filter(|r| r.attached.is_none()) {
        let one = Flier { previous: r.previous_pos, pos: r.pos, ticks: 2, burning: r.burning() };
        if let Some(at) = scene.place_object(one, &ROCKET, r.identity.map_data, out) {
            let turn = if r.shot_at_angle { shot } else { facing };
            sprites.of(r.shown(), "firework_rocket").draw(out, &at, turn);
        }
    }
}

/// Depth of the ground model used to space flat copies in a stack.
/// Ordinary block models use their unit cube, sprites are 1/16 deep.
fn stack_depth(sprite: &Sprite) -> f32 {
    let _view = enter(sprite.view);
    if let Some(mesh) = crate::content::item_models::mesh(&sprite.stack) {
        let z = mesh.placed(item_display::Context::Ground).flat_map(|q| q.corners.map(|p| p.z));
        let (lo, hi) = z.fold((f32::MAX, f32::MIN), |(lo, hi), z| (lo.min(z), hi.max(z)));
        return (hi - lo).max(0.);
    }
    let thickness = if crate::item::drawn_3d(&sprite.stack) { 1. } else { 1. / 16. };
    let m = sprite.ground;
    m.x_axis.z.abs() + m.y_axis.z.abs() + m.z_axis.z.abs() * thickness
}

/// `OminousItemSpawnerRenderer` submits the ground model at full light,
/// turning 40 degrees per tick and growing over its first 50 ticks.
pub fn build_spawners(spawners: &[crate::entity::trial::ItemSpawner], scene: &Scene<'_>, out: &mut EntityMesh) {
    let mut sprites = Sprites::default();
    for s in spawners {
        let one = Flier { previous: s.pos, pos: s.pos, ticks: s.age, burning: false };
        let Some(mut at) = scene.place_object(one, &SPAWNER, s.identity.map_data, out) else { continue };
        let Some(item) = s.item else { continue };
        at.light = ([255, 0, 0, 0], 255);
        let age = f64::from(s.age) + scene.alpha;
        let scale = (age / 50.).min(1.) as f32;
        if scale <= 0. {
            continue;
        }
        let angle = (age * 40.).rem_euclid(360.).to_radians() as f32;
        let turn = Mat4::from_rotation_y(angle) * Mat4::from_scale(Vec3::splat(scale));
        let sprite = sprites.of(item, "ominous_item_spawner");
        let copies = match item.count {
            0 | 1 => 1,
            2..=16 => 2,
            17..=32 => 3,
            33..=48 => 4,
            _ => 5,
        };
        // ItemEntityRenderer.submitMultipleFromCount. The seed uses
        // this game's own item registry number and damage value.
        let depth = if copies > 1 { stack_depth(sprite) } else { 0. };
        let flat = depth <= 1. / 16.;
        let mut rng = crate::enchant::JavaRandom::new(i64::from(item.item.0) + i64::from(item.damage));
        let mut spread = || (rng.next_float() * 2. - 1.) * 0.15;
        for i in 0..copies {
            let mut offset = Vec3::ZERO;
            if i > 0 {
                offset = Vec3::new(spread(), spread(), 0.);
                if flat {
                    offset *= 0.5;
                } else {
                    offset.z = spread();
                }
            }
            if flat {
                offset.z = (i as f32 - (copies - 1) as f32 / 2.) * depth * 1.5;
            }
            sprite.draw(out, &at, turn * Mat4::from_translation(offset));
        }
    }
}

// ----------------------------------------------------------------- spit

/// `LlamaSpitModel.createBodyLayer`: seven cubes of one net, a cross
/// without the arms' other halves.
static SPIT_MODEL: [Cuboid; 7] = {
    const S: [f32; 3] = [2.0; 3];
    [
        jtex([-4.0, 0.0, 0.0], S, [0, 0]),
        jtex([0.0, -4.0, 0.0], S, [0, 0]),
        jtex([0.0, 0.0, -4.0], S, [0, 0]),
        jtex([0.0, 0.0, 0.0], S, [0, 0]),
        jtex([2.0, 0.0, 0.0], S, [0, 0]),
        jtex([0.0, 2.0, 0.0], S, [0, 0]),
        jtex([0.0, 0.0, 2.0], S, [0, 0]),
    ]
};

/// `LlamaSpitRenderer`: 0.15 up, along its flight.
fn spit(out: &mut EntityMesh, at: &At, dir: Vec3) {
    let frame = frame(along(dir) * HALF_TURN, at.rel + Vec3::Y * 0.15, 1.0 / 16.0);
    for c in &SPIT_MODEL {
        textured(out, c, art::LLAMA_SPIT, &frame, at.light, 0);
    }
}

// ------------------------------------------------- pictures: hook and orb

/// A rectangle of the atlas facing the viewer: `lo` to `hi` along `facing`'s
/// right and up from `at`, showing the `size` texels at `uv` of `tex`. Its
/// shade is that of a surface whose normal is the camera's up, as Java's
/// `setNormal(pose, 0, 1, 0)` gives it.
struct Picture {
    tex: skins::Tex,
    uv: [f32; 2],
    size: f32,
    lo: [f32; 2],
    hi: [f32; 2],
}

fn picture(p: &Picture, facing: &Mat3, at: Vec3, light: [u8; 4], color: [u8; 4], torch: [u8; 4]) -> [EntityVertex; 6] {
    let [ox, oy] = skins::ORIGINS[usize::from(p.tex)].map(f32::from);
    // Kept off the texels past the picture's far edges.
    let far = p.size - 1e-3;
    corner_order(true).map(|(a, b)| {
        let x = p.lo[0] + (p.hi[0] - p.lo[0]) * a;
        let y = p.lo[1] + (p.hi[1] - p.lo[1]) * b;
        EntityVertex {
            pos: (at + facing.x_axis * x + facing.y_axis * y).to_array(),
            uv: [ox + p.uv[0] + far * a, oy + p.uv[1] + far * (1.0 - b)],
            color,
            light: [light[0], face_shade(facing.y_axis), light[2], light[3]],
            torch,
        }
    })
}

/// `FishingHookRenderer`'s picture: half a block square about the hook. The
/// line to the rod is [`line::build`]'s.
pub fn build_bobbers(bobbers: &[bobber::Bobber], scene: &Scene<'_>, out: &mut EntityMesh) {
    let facing = scene.facing();
    let hook = Picture { tex: art::FISHING_HOOK, uv: [0.0; 2], size: 8.0, lo: [-0.25; 2], hi: [0.25; 2] };
    for b in bobbers {
        let one = Flier { previous: b.previous_pos, pos: b.pos, ticks: 2, burning: b.burning() };
        if let Some(at) = scene.place(&one, &HOOK, out) {
            let torch = [at.light.1, skins::SKIN_MATERIAL, 0, CAMERA_UP];
            out.verts.extend(picture(&hook, &facing, at.rel, at.light.0, [255, 255, 255, 0], torch));
        }
    }
}

/// `ExperienceOrbRenderer.extractRenderState`'s colour, `age` ticks old:
/// red and a little blue rise and fall, green stays.
pub fn orb_colour(age: f32) -> [u8; 3] {
    let wave = |phase: f32| (age / 2.0 + phase).sin() + 1.0;
    let channel = |v: f32| (v * 255.0) as u8;
    [channel(wave(0.0) * 0.5), 255, channel(wave(PI * 4.0 / 3.0) * 0.1)]
}

/// `ExperienceOrbRenderer`: a picture for each of `ExperienceOrb.getIcon`'s
/// eleven sizes, 0.3 of a block across, half see-through, 7 levels of
/// block light brighter than its place.
pub fn build_orbs(orbs: &[XpOrb], scene: &Scene<'_>, out: &mut EntityMesh) {
    let facing = scene.facing();
    for o in orbs {
        let one = Flier {
            previous: o.previous_pos,
            pos: o.pos,
            ticks: 2,
            burning: o.map_data.has(crate::entity::flags::Flag::HasVisualFire),
        };
        let Some(at) = scene.place(&one, &ORB, out) else { continue };
        let icon = experience::orb_icon(o.value) as usize;
        let cell = Picture {
            tex: art::EXPERIENCE_ORB,
            uv: [(icon % 4 * 16) as f32, (icon / 4 * 16) as f32],
            size: 16.0,
            lo: [-0.15, -0.075],
            hi: [0.15, 0.225],
        };
        let [r, g, b] = orb_colour(o.ticks as f32 + scene.alpha as f32);
        let torch = at.light.1.saturating_add(7 * 17);
        let torch = [torch, blended::BLENDED_MATERIAL, blended::Mode::Mix as u8, CAMERA_UP];
        let quad = picture(&cell, &facing, at.rel + Vec3::Y * 0.1, at.light.0, [r, g, b, ORB_ALPHA], torch);
        let mark = out.glow_start().in_color(out.outline_of(o.uuid));
        out.translucent_mut().extend(quad);
        out.glow_end(mark, o.map_data.has(crate::entity::flags::Flag::Glowing));
    }
}

/// `ExperienceOrbRenderer.vertex`'s alpha.
const ORB_ALPHA: u8 = 128;
