//! Classic 64x64 humanoid skin layout and Java's distance-driven limb animation.
//! Model pixels use +Y up, +Z forward (Java's Y/Z signs are reversed).
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::{DVec3, Mat3, Mat4, Quat, Vec3};

use super::model::{EntityVertex, cube, flying, push_cuboid_flat};
use crate::entity::model::PlayerPose;
use crate::item::Item;
use crate::player::Player;

/// Default block friction (0.6) times the 0.91 air drag Java applies to
/// `deltaMovement` at the end of a ground `travel`.

#[derive(Default, Debug)]
pub struct WalkAnimation {
    pub position: f32,
    pub speed: f32,
    pub previous_speed: f32,
    pub body_yaw: f32,
    pub walk_dist: f32,
    pub previous_walk_dist: f32,
    pub bob: f32,
    pub previous_bob: f32,
    /// Direction of the latest knockback in the Java camera frame, radians.
    pub hurt_direction: f32,
    initialized: bool,
}

impl WalkAnimation {
    /// LivingEntity.calculateEntityAnimation: displacement * 4, capped at 1;
    /// WalkAnimationState smooths speed by 0.4 per 20 Hz tick, then accumulates it.
    pub fn update(&mut self, distance: f32, dt: f32, yaw: f32, flying: bool) {
        let ticks = dt * 20.0;
        self.previous_walk_dist = self.walk_dist;
        self.walk_dist += distance * 0.6;
        self.previous_speed = self.speed;
        let target = if flying { 0.0 } else { (distance * 4.0 / ticks.max(1e-4)).min(1.0) };
        self.speed += (target - self.speed) * (1.0 - 0.6f32.powf(ticks));
        self.position += self.speed * ticks;
        if !self.initialized {
            self.body_yaw = yaw;
            self.initialized = true;
        }
        let delta = angle(yaw - self.body_yaw);
        self.body_yaw += delta * (1.0 - 0.7f32.powf(ticks));
        // Java's body/head limit keeps the head from looking through its back.
        self.body_yaw = yaw - angle(yaw - self.body_yaw).clamp(-85f32.to_radians(), 85f32.to_radians());
    }

    /// `WalkAnimationState.stop`: a rider's legs, and the dead's.
    pub fn stop(&mut self) {
        (self.position, self.speed, self.previous_speed) = (0.0, 0.0, 0.0);
    }

    /// v1.0 Track 9: `ClientAvatarState.updateBob`, from
    /// `AbstractClientPlayer.updateBob` once a tick: `target` is
    /// min(0.1, the horizontal `deltaMovement`) on the ground, alive and not
    /// swimming, otherwise 0.
    pub fn update_bob(&mut self, target: f32) {
        self.previous_bob = self.bob;
        self.bob += (target - self.bob) * 0.4;
    }

    /// `ClientAvatarState.resetBob`: riding stops the bob at once.
    pub fn reset_bob(&mut self) {
        self.previous_bob = self.bob;
        self.bob = 0.0;
    }

    pub fn sample(&self, alpha: f32) -> (f32, f32) {
        (self.position - self.speed * (1.0 - alpha), self.previous_speed + (self.speed - self.previous_speed) * alpha)
    }
}

fn angle(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

/// Java's `HumanoidModel.ArmPose` for ranged weapons.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub enum Aim {
    #[default]
    None,
    /// A bow being drawn: both arms raised toward the target.
    Bow,
    /// A crossbow being loaded, 0..1 of the way.
    CrossbowCharge(f32),
    /// A loaded crossbow held out to fire.
    CrossbowHold,
    /// v1.0 gap track 6e: a trident being charged (`THROW_TRIDENT`): the
    /// arm raised behind the head and the trident's `item/trident_throwing`
    /// display.
    Trident,
    /// v1.0 round 2 R1: a spear being charged (`ArmPose.SPEAR`,
    /// `SpearAnimations.thirdPersonHandUse`): ticks used and the spear's
    /// `KineticWeapon`.
    Spear(f32, crate::weapons::spear::Kinetic),
    /// v1.14 Track 7: a shield held up (`ArmPose.BLOCK`).
    Block,
    /// v1.14 Track 7: a spyglass at the eye (`ArmPose.SPYGLASS`).
    Spyglass,
    /// v1.14 Track 7: a goat horn being blown (`ArmPose.TOOT_HORN`).
    TootHorn,
    /// v1.14 Track 7: a brush (`ArmPose.BRUSH`) with this many ticks of its
    /// use left, which place it in its stroke.
    Brush(u32),
}

impl Aim {
    /// The item's display while it is used this way.
    fn display(self, stack: &crate::inventory::Stack) -> crate::content::item_display::Display {
        use crate::content::item_use::UseAnimation as Use;
        let (animation, remaining) = match self {
            Self::Trident => (Use::Trident, 0),
            Self::Block => (Use::Block, 0),
            Self::TootHorn => (Use::TootHorn, 0),
            Self::Brush(remaining) => (Use::Brush, remaining),
            _ => (Use::None, 0),
        };
        crate::content::item_display::in_use(stack, animation, remaining)
    }
}

/// v1.0 round 2 R1: `SpearAnimations.thirdPersonHandUse`'s arm rotation
/// (Java's x, y and z, before this model's negated y and z) for a spear
/// held `time` ticks, from the head's Java angles; `low` while gliding or
/// swimming. `UseParams.fromKineticWeapon` with `Ease`'s curves.
pub fn spear_arm(head_x: f32, head_y: f32, low: bool, time: f32, k: crate::weapons::spear::Kinetic) -> [f32; 3] {
    spear_arm_for(true, head_x, head_y, low, time, k)
}

/// v1.3 Track 3 (UX-03c): `SpearAnimations.thirdPersonHandUse` for either
/// `HumanoidArm` (`right_arm` true for `RIGHT`, false for `LEFT`).
pub fn spear_arm_for(
    right_arm: bool,
    head_x: f32,
    head_y: f32,
    low: bool,
    time: f32,
    k: crate::weapons::spear::Kinetic,
) -> [f32; 3] {
    let deg = PI / 180.0;
    let sign = if right_arm { 1.0 } else { -1.0 };
    let mut y = -0.1 * sign + head_y;
    let mut x = -FRAC_PI_2 + head_x + 0.8;
    if low {
        x -= 0.9599311;
    }
    y = deg * (y / deg).clamp(-60.0, 60.0);
    x = deg * (x / deg).clamp(-120.0, 30.0);
    let mut z = 0.0;
    if time > 0.0 {
        let p = super::spear_pose::UseParams::new(k, time);
        y += -sign * p.fast * deg * p.intensity;
        z += -sign * p.slow * deg * p.intensity * 0.5;
        x += deg
            * (-40.0 * p.raise_start + 30.0 * p.raise_middle - 20.0 * p.raise_end
                + 20.0 * p.lower
                + 10.0 * p.back
                + 0.6 * p.slow * p.intensity);
    }
    [x, y, z]
}

/// Render inputs belong to the view/player, never to a global camera.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct PlayerAppearance {
    pub held: Option<Item>,
    pub swing: f32,
    /// v1.14 Track 7: the item in use, whose ticks a resource pack's models
    /// read ([`Self::aim`] is its pose).
    pub using: Option<crate::content::item_use::Using>,
    /// v1.14 Track 7: ticks since a charged spear last hit something
    /// (`ticksSinceKineticHitFeedback`), which jolts it in the hand.
    pub since_hit: Option<f32>,
    pub hurt: bool,
    /// Skin is hidden; equipped armor and the held item remain visible.
    pub invisible: bool,
    /// v1.14 Track 9: a spectator, whom only another one sees: a faint head
    /// and nothing it wears or holds (`PlayerModel.setupAnim`,
    /// `AvatarRenderer.shouldRenderLayers`).
    pub ghost: bool,
    /// Seconds since death; absent for a living player.
    pub death: Option<f32>,
    pub alpha: f32,
    /// Helmet, chest, leggings, boots.
    pub armor: [Option<super::armor::Worn>; 4],
    /// Animated compass or clock layer, when `held` is one of those, or a
    /// drawn bow's or crossbow's pulling sprite (v1.1 Track 7).
    pub held_icon: Option<u16>,
    /// v1.1 Track 7: the off-hand's drawn bow's or crossbow's pulling
    /// sprite.
    pub off_icon: Option<u16>,
    /// Pose-bearing statue block model from the complete held stack.
    pub held_statue: Option<crate::world::block::Block>,
    /// The held stack's `minecraft:dye` icon tint (a dyed or leather item);
    /// `None` falls back to the item's undyed tint.
    pub held_tint: Option<[u8; 3]>,
    /// v1.0 gap track 6c: the whole held stack, when known (its glint,
    /// banner patterns and 3D model); `None` draws `held` as a plain stack.
    pub held_stack: Option<crate::inventory::Stack>,
    /// v1.0 final track F1: the off-hand stack, held in the left hand
    /// (`ItemInHandLayer` with `HumanoidArm.LEFT`).
    pub off_stack: Option<crate::inventory::Stack>,
    pub aim: Aim,
    /// v1.2 Track 7 (UX-03c): `aim` is the off-hand's (a bow or crossbow
    /// drawn from it, a charged crossbow held there, a trident charged
    /// there), as `AvatarRenderer.getArmPose` gives each hand its own.
    pub aim_off: bool,
    /// v1.2 Track 7 (UX-03c): the swing is the off-hand's
    /// (`currentSwing.hand()`), so the off arm swings.
    pub swing_off: bool,
    /// v0.15 Track D: under Glowing, outlined through walls.
    pub glowing: bool,
    /// v1.6 Track 5: the outline's colour, the player's team colour
    /// (`getTeamColor`); `None` is white.
    pub outline: Option<[u8; 3]>,
    /// v0.16 Track B: an elytra is worn (its wings are drawn).
    pub elytra: bool,
    /// v1.0 gap Track 8d: on fire (`displayFireAnimation`, which a
    /// spectator never is): Java's flame is drawn over the player's box.
    pub burning: bool,
    /// The camera's look, which the flame faces (`Vec3::ZERO`: toward the
    /// camera's position instead).
    pub view: Vec3,
    /// v1.0 R17b: the skin's outer layers shown (Skin Customization).
    pub model_parts: ModelParts,
    /// v1.0 R17c: Main Hand is Left (`Player.getMainArm`): the held item,
    /// its poses and the attack swing are the left arm's, the off-hand's
    /// stack the right's.
    pub left_handed: bool,
    /// R11f: the parrots on the left and right shoulders, by variant
    /// (`ParrotOnShoulderLayer`).
    pub shoulders: [Option<u8>; 2],
    /// v1.1 Track 5 (PRO-06): a head, skull or pumpkin in the head slot, drawn by
    /// `CustomHeadLayer` (shown on an invisible player too).
    pub head: Option<crate::inventory::Stack>,
    /// v1.5 Track 6 (DEF-04): the player's skin: its layer of the entity
    /// texture array and arm model.
    pub skin: SkinRef,
}

/// v1.5 Track 6 (DEF-04): where a player's skin is drawn from: `layer` 0 is
/// the game's own default skin, [`SKIN_SLOT_LAYER`] onward the custom skins
/// in view; `slim` draws `PlayerModel`'s slim arms.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkinRef {
    pub layer: u16,
    pub slim: bool,
}

/// v1.5 Track 6 (DEF-04): the entity texture array's custom skin layers,
/// after the armor's; [`SKIN_SLOTS`] distinct skins draw at once
/// (more fall back to the default skin, keeping their arm model).
pub const SKIN_SLOT_LAYER: u16 = crate::entity::armor::ARRAY_LAYERS as u16;
pub const SKIN_SLOTS: u16 = 16;

/// v1.5 Track 6 (DEF-04): `PlayerModel.createMesh(slim)`'s arms for the
/// right (`left` false) or left arm `arm`, as posed for the classic model:
/// slim arms are 3 pixels wide (the right one's box `addBox(-2, -2, -2, 3,
/// 12, 4)`, the left's `addBox(-1, -2, -2, 3, 12, 4)`) on the classic arms'
/// pivots (`PartPose.offset(∓5, 2, 0)` in Java 26.3; older versions hung
/// them half a pixel lower, at 2.5).
pub(crate) fn slim_arm(mut arm: Limb, left: bool) -> Limb {
    if left {
        arm.max[0] = 2.0;
    } else {
        arm.min[0] = -2.0;
    }
    arm
}

/// v1.0 R17b: Java's `PlayerModelPart` mask, the Skin Customization
/// toggles: which of the skin's outer layers the model draws. Bits as
/// Java's (`getMask`), all shown by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelParts(pub u8);

impl ModelParts {
    pub const CAPE: u8 = 1 << 0;
    pub const JACKET: u8 = 1 << 1;
    pub const LEFT_SLEEVE: u8 = 1 << 2;
    pub const RIGHT_SLEEVE: u8 = 1 << 3;
    pub const LEFT_PANTS_LEG: u8 = 1 << 4;
    pub const RIGHT_PANTS_LEG: u8 = 1 << 5;
    pub const HAT: u8 = 1 << 6;
    pub const ALL: ModelParts = ModelParts(0x7F);
    /// Java's parts in its order (`PlayerModelPart.values()`), with their
    /// `options.txt` ids (`modelPart_<id>`) and labels.
    pub const JAVA: [(u8, &'static str, &'static str); 7] = [
        (Self::CAPE, "cape", "Cape"),
        (Self::JACKET, "jacket", "Jacket"),
        (Self::LEFT_SLEEVE, "left_sleeve", "Left Sleeve"),
        (Self::RIGHT_SLEEVE, "right_sleeve", "Right Sleeve"),
        (Self::LEFT_PANTS_LEG, "left_pants_leg", "Left Pants Leg"),
        (Self::RIGHT_PANTS_LEG, "right_pants_leg", "Right Pants Leg"),
        (Self::HAT, "hat", "Hat"),
    ];
    /// The outer layer of each of [`pose`]'s six parts: head, body, right
    /// arm, left arm, right leg, left leg.
    const OUTER: [u8; 6] =
        [Self::HAT, Self::JACKET, Self::RIGHT_SLEEVE, Self::LEFT_SLEEVE, Self::RIGHT_PANTS_LEG, Self::LEFT_PANTS_LEG];

    pub fn shows(self, part: u8) -> bool {
        self.0 & part != 0
    }

    pub fn set(&mut self, part: u8, on: bool) {
        if on {
            self.0 |= part;
        } else {
            self.0 &= !part;
        }
    }
}

impl Default for ModelParts {
    fn default() -> Self {
        Self::ALL
    }
}

const PLAYER_SCALE: f32 = 0.9375;
const UNTINTED: [u8; 4] = [255, 255, 255, 0];
/// `LivingEntityRenderer`'s colour for a body only this viewer can see
/// (654311423): a skin with an alpha is blended at it.
const GHOST: [u8; 4] = [255, 255, 255, 38];

/// v1.0 gap track 6c: `ItemInHandLayer`'s right-hand grip on an arm with
/// `pivot` and `rot` (in this model's frame, pixels), as a matrix from the
/// held item's model space (a block is 0..1) to camera-relative blocks,
/// before the item's display transform: `translateToHand`, then a turn of
/// -90 degrees about x and 180 about y and Java's offset of (1, 2, -10)
/// sixteenths, or (0, 1, -4.5) for a baby model (`useBabyOffset`). Java's
/// model frame is this one turned half about x (y down, back toward +Z).
pub(crate) fn third_person_hand(pivot: Vec3, rot: Quat, origin: Vec3, body: Quat, scale: f32, baby: bool) -> Mat4 {
    let offset = if baby { Vec3::new(0.0, 1.0, -4.5) } else { Vec3::new(1.0, 2.0, -10.0) };
    Mat4::from_translation(origin)
        * Mat4::from_quat(body)
        * Mat4::from_scale(Vec3::splat(scale / 16.0))
        * Mat4::from_translation(pivot)
        * Mat4::from_quat(rot)
        * Mat4::from_rotation_x(PI)
        * Mat4::from_scale(Vec3::splat(16.0))
        * Mat4::from_rotation_x(-FRAC_PI_2)
        * Mat4::from_rotation_y(PI)
        * Mat4::from_translation(offset / 16.0)
}

/// v1.0 gap track 6d: `ItemInHandLayer`'s chain after a model's
/// `translateToHand`, given that hand as a matrix from this model's frame
/// (pixels) to camera-relative blocks: half a turn about x into Java's
/// frame, -90 degrees about x, 180 about y and the adult offset of (1, 2,
/// -10) sixteenths, from the held item's model space.
pub(crate) fn item_in_hand_layer(hand: Mat4) -> Mat4 {
    hand * Mat4::from_rotation_x(PI)
        * Mat4::from_scale(Vec3::splat(16.0))
        * Mat4::from_rotation_x(-FRAC_PI_2)
        * Mat4::from_rotation_y(PI)
        * Mat4::from_translation(Vec3::new(1.0, 2.0, -10.0) / 16.0)
}

/// v1.0 gap track 6c: `stack` held in the third-person right hand `hand`
/// ([`third_person_hand`]): its model placed with Java's
/// `thirdperson_righthand` display transform, for the renderer's item model
/// pass to draw with the glint and translucency (`light` is the holder's
/// sky and block light, 0..1).
pub(crate) fn held_item(
    stack: crate::inventory::Stack,
    hand: Mat4,
    light: (f32, f32),
    block: Option<crate::world::block::Block>,
    icon: Option<u16>,
    tint: Option<[u8; 3]>,
    view: crate::resource_pack::models::View,
) -> super::model::HeldItemModel {
    let _view = crate::resource_pack::models::enter(view);
    let display = crate::content::item_display::held(&stack);
    let transform = hand * crate::content::item_display::Context::ThirdPersonRightHand.matrix(&display);
    super::model::HeldItemModel { stack, transform, sky_light: light.0, block_light: light.1, block, icon, tint, view }
}

/// v1.8 Track 3: the view of a stack in a player's hand seen from outside
/// (`ItemInHandLayer`): the hand's side, the player's main arm, and
/// how long the stack has been used, if it is the one in use.
fn hand_view(appearance: &PlayerAppearance, left: bool, off: bool) -> crate::resource_pack::models::View {
    use crate::resource_pack::models::{DisplayContext, Holder, View};
    let mut view = View::new(DisplayContext::hand(false, left), Holder::Living).of("player");
    view.left_handed = appearance.left_handed;
    view.using = appearance.using.filter(|u| u.off == off).map(|u| (u.ticks, u.remaining()));
    view
}

impl PlayerAppearance {
    /// The swing under way is a spear's jab (`SwingAnimationType.STAB`).
    fn swing_is_stab(&self) -> bool {
        let item = if self.swing_off { self.off_stack.map(|s| s.item) } else { self.held };
        item.is_some_and(crate::weapons::is_spear)
    }

    /// v1.14 Track 7: `ItemInHandLayer`'s own movement of a spear in the
    /// main or (`off`) off-hand: its jab, and its charge while it is used.
    fn spear_in_hand(&self, off: bool, item: Item) -> Mat4 {
        use super::spear_pose as spear;
        let swings = self.swing > 0.0 && self.swing_off == off;
        let jab = if swings && self.swing_is_stab() { spear::third_person_attack(self.swing) } else { Mat4::IDENTITY };
        let charge = match self.aim {
            Aim::Spear(held, k) if self.aim_off == off && crate::weapons::is_spear(item) => {
                spear::third_person_use(k, held, if swings { self.swing } else { 0.0 }, self.since_hit)
            }
            _ => Mat4::IDENTITY,
        };
        jab * charge
    }

    /// The using hand (`off`) looks through a spyglass and doesn't swing:
    /// the glass is drawn at the eye, not in the hand. Another item with its
    /// animation stays in the hand (`PlayerItemInHandLayer.heldOnHead`).
    fn glass_at_eye(&self, off: bool) -> bool {
        let item = if off { self.off_stack.map(|s| s.item) } else { self.held };
        self.aim == Aim::Spyglass && self.aim_off == off && item == Some(Item::SPYGLASS) && self.swing < 1.0e-5
    }
}

/// v1.14 Track 7: `PlayerItemInHandLayer.renderItemHeldToEye`: a spyglass
/// in use, from the head turned no further than 30 degrees up,
/// 2.5 pixels toward the arm that holds it.
fn at_the_eye(head: &Limb, pitch: f32, yaw: f32, left: bool, origin: Vec3, body: Quat) -> Mat4 {
    let head_x = (-pitch).clamp(-PI / 6.0, FRAC_PI_2);
    Mat4::from_translation(origin)
        * Mat4::from_quat(body)
        * Mat4::from_scale(Vec3::splat(PLAYER_SCALE / 16.0))
        * Mat4::from_translation(head.pivot)
        * Mat4::from_quat(Quat::from_rotation_y(yaw) * Quat::from_rotation_x(head_x))
        // Into Java's frame: y down, the face toward -Z.
        * Mat4::from_rotation_x(PI)
        * Mat4::from_scale(Vec3::splat(16.0))
        * Mat4::from_translation(Vec3::new(0.0, -0.25, 0.0))
        * Mat4::from_rotation_y(PI)
        * Mat4::from_scale(Vec3::new(0.625, -0.625, -0.625))
        * Mat4::from_translation(Vec3::new(if left { -2.5 } else { 2.5 } / 16.0, -0.0625, 0.0))
        * crate::content::item_display::SPYGLASS_AT_EYE.matrix()
        * Mat4::from_translation(Vec3::splat(-0.5))
}

#[derive(Clone, Copy)]
pub(crate) struct Limb {
    pub pivot: Vec3,
    pub rot: Quat,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub uv: [f32; 2],
}

fn limb(pivot: [f32; 3], min: [f32; 3], max: [f32; 3], uv: [f32; 2], rot: Quat) -> Limb {
    Limb { pivot: Vec3::from_array(pivot), min, max, uv, rot }
}

/// Head, torso, right arm, left arm, right leg, left leg. Overlays/armor
/// copy these transforms so they cannot lag behind an attack or sneak pose.
pub(super) fn pose(player: &Player, appearance: &PlayerAppearance, time: f32) -> [Limb; 6] {
    let (position, mut amount) = player.animation.sample(appearance.alpha);
    // v0.16 Track B: `speedValue` damps the limbs of a fast glide.
    if player.fall_flying {
        let speed = (player.vel / 20.0).length_squared() as f32 / 0.2;
        amount /= (speed * speed * speed).max(1.0);
    }
    let phase = position * 0.6662;
    // Java's riding pose turns the arms before the item poses, which halve
    // it or put their own in its place.
    let riding = player.vehicle.is_some();
    let ride = if riding { -PI / 5.0 } else { 0.0 };
    let walk_right = (phase + PI).cos() * amount + ride;
    let walk_left = phase.cos() * amount + ride;
    // v1.0 R17c: the poses below are worked out for the main arm (`main`)
    // and the other one as Java's `poseRightArm` does for a right-handed
    // player; a left-handed one (`poseLeftArm`, `isRightHanded` false)
    // is their mirror, with the head's turn mirrored going in and the
    // arms swapped and their turns mirrored coming out. The walk swing
    // stays each arm's own.
    let lh = appearance.left_handed;
    let (main_walk, other_walk) = if lh { (walk_left, walk_right) } else { (walk_right, walk_left) };
    let mut main = main_walk;
    let mut other = other_walk;
    // v1.2 Track 7 (UX-03c): each hand's `ArmPose` as `AvatarRenderer.getArmPose`
    // gives it: the use pose (`aim`) is the hand that uses it (the off-hand
    // when `aim_off`); a two-handed main pose leaves the off-hand `ITEM` (or
    // `EMPTY`); then `HumanoidModel.setupAnim` poses the using hand first (or,
    // using nothing, the off-hand unless its pose is two-handed) and the
    // other only if the first doesn't `affectsOffhandPose`.
    let two_handed = |a: Aim| matches!(a, Aim::Bow | Aim::CrossbowCharge(_) | Aim::CrossbowHold);
    let affects_other = |a: Aim| matches!(a, Aim::Bow | Aim::CrossbowCharge(_) | Aim::CrossbowHold | Aim::Trident);
    // `HumanoidMobRenderer.usesSpearPose`: a spear at rest is held as one
    // about to be charged.
    let rest = |item: Option<Item>| {
        item.and_then(crate::weapons::spear_tier)
            .map_or(Aim::None, |tier| Aim::Spear(0.0, crate::weapons::spear::kinetic(tier)))
    };
    let (resting, off_resting) = (rest(appearance.held), rest(appearance.off_stack.map(|s| s.item)));
    // A charged crossbow is held out from the off-hand while the main hand
    // uses something of one arm's pose, or eats, and nothing swings.
    let crossbow = appearance.off_stack.is_some_and(|s| s.item == Item::CHARGED_CROSSBOW) && appearance.swing <= 0.0;
    let off_resting = if crossbow { Aim::CrossbowHold } else { off_resting };
    let (main_aim, off_aim) =
        if appearance.aim_off { (resting, appearance.aim) } else { (appearance.aim, off_resting) };
    let main_aim = if main_aim == Aim::None { resting } else { main_aim };
    let off_aim = if two_handed(main_aim) { Aim::None } else { off_aim };
    // The other poses touch their own arm alone, so whichever is posed
    // first makes no difference for them.
    let using = |a: Aim| matches!(a, Aim::Bow | Aim::CrossbowCharge(_) | Aim::Trident);
    let off_first = if using(main_aim) {
        false
    } else if using(off_aim) {
        true
    } else {
        !two_handed(off_aim)
    };
    let (pose_main, pose_off) =
        if off_first { (!affects_other(off_aim), true) } else { (true, !affects_other(main_aim)) };
    // Posed last, a pose of both arms takes the main one too.
    let pose_main = pose_main && !(pose_off && affects_other(off_aim));
    // `ITEM`: half the walk swing, a tenth of a turn up.
    if pose_main && main_aim == Aim::None && appearance.held.is_some() {
        main = main * 0.5 - PI / 10.0;
    }
    if pose_off && off_aim == Aim::None && appearance.off_stack.is_some() {
        other = other * 0.5 - PI / 10.0;
    }
    // Java's ranged arm poses (`HumanoidModel.poseRightArm` and `AnimationUtils`),
    // with its Y rotations negated for this model's flipped axes.
    let head_yaw = angle(player.animation.body_yaw - player.yaw) * if lh { -1.0 } else { 1.0 };
    let (mut main_yaw, mut other_yaw) = (None, None);
    let (mut main_spear_z, mut off_spear_z) = (0.0, 0.0);
    // `head.xRot`, down positive: a glider's head is held back.
    let head_x = if player.fall_flying { -std::f32::consts::FRAC_PI_4 } else { -player.pitch };
    let crouch = !riding && player.pose == PlayerPose::Crouching;
    // v1.14 Track 7: `poseBlockingArm` and the spyglass, horn and brush
    // cases of `poseRightArm` (`side` 1) and `poseLeftArm` (-1): the arm's
    // pitch from its walk swing, and this model's turn.
    let held_up = |aim: Aim, walk: f32, side: f32| match aim {
        Aim::Block => Some((
            walk * 0.5 - 0.942_477_9 + head_x.clamp(-4.0 * PI / 9.0, 0.436_332_32),
            side * PI / 6.0 + head_yaw.clamp(-PI / 6.0, PI / 6.0),
        )),
        Aim::Spyglass => Some((
            (head_x - 1.919_862_2 - if crouch { PI / 12.0 } else { 0.0 }).clamp(-2.4, 3.3),
            head_yaw + side * PI / 12.0,
        )),
        Aim::TootHorn => Some((head_x.clamp(-1.2, 1.2) - 1.483_529_8, head_yaw + side * PI / 6.0)),
        Aim::Brush(_) => Some((walk * 0.5 - PI / 5.0, 0.0)),
        _ => None,
    };
    // v1.2 Track 7: an off-hand use pose is `poseLeftArm`'s for a
    // right-handed player (each mirrored with the arms for a left-handed one).
    match if pose_off { off_aim } else { Aim::None } {
        Aim::Bow => {
            (main, other) = (-FRAC_PI_2 - player.pitch, -FRAC_PI_2 - player.pitch);
            (main_yaw, other_yaw) = (Some(0.5 + head_yaw), Some(-0.1 + head_yaw));
        }
        Aim::CrossbowCharge(done) => {
            other = -0.97079635;
            main = -0.97079635 + (-FRAC_PI_2 + 0.97079635) * done;
            (main_yaw, other_yaw) = (Some(0.4 + (0.85 - 0.4) * done), Some(-0.8));
        }
        Aim::CrossbowHold => {
            (main, other) = (-1.5 - player.pitch, -FRAC_PI_2 - player.pitch + 0.1);
            (main_yaw, other_yaw) = (Some(0.6 + head_yaw), Some(-0.3 + head_yaw));
        }
        Aim::Trident => {
            other = other_walk * 0.5 - PI;
            other_yaw = Some(0.0);
        }
        // v1.3 Track 3 (UX-03c): `SpearAnimations.thirdPersonHandUse` for the
        // off-hand (`HumanoidArm.LEFT` when right-handed, mirrored when left).
        Aim::Spear(time, kinetic) => {
            let low = player.fall_flying || player.swim_amount > 0.0;
            let [x, y, z] = spear_arm_for(false, -player.pitch, -head_yaw, low, time, kinetic);
            other = x;
            other_yaw = Some(-y);
            off_spear_z = -z;
        }
        aim => {
            if let Some((pitch, yaw)) = held_up(aim, other_walk, -1.0) {
                (other, other_yaw) = (pitch, Some(yaw));
            }
        }
    }
    match if pose_main { main_aim } else { Aim::None } {
        Aim::Bow => {
            (main, other) = (-FRAC_PI_2 - player.pitch, -FRAC_PI_2 - player.pitch);
            (main_yaw, other_yaw) = (Some(0.1 + head_yaw), Some(-0.5 + head_yaw));
        }
        Aim::CrossbowCharge(done) => {
            main = -0.97079635;
            other = -0.97079635 + (-FRAC_PI_2 + 0.97079635) * done;
            (main_yaw, other_yaw) = (Some(0.8), Some(-(0.4 + (0.85 - 0.4) * done)));
        }
        Aim::CrossbowHold => {
            (main, other) = (-FRAC_PI_2 - player.pitch + 0.1, -1.5 - player.pitch);
            (main_yaw, other_yaw) = (Some(0.3 + head_yaw), Some(-0.6 + head_yaw));
        }
        // `HumanoidModel.poseRightArm`'s `THROW_TRIDENT`, in place of the
        // held item's pose: half the walk swing, a half turn back.
        Aim::Trident => {
            main = main_walk * 0.5 - PI;
            main_yaw = Some(0.0);
        }
        // v1.0 round 2 R1: `ArmPose.SPEAR` (Java's head angles are this
        // model's pitch and head yaw negated, and its y and z turn the
        // other way here).
        Aim::Spear(time, kinetic) => {
            let low = player.fall_flying || player.swim_amount > 0.0;
            let [x, y, z] = spear_arm(-player.pitch, -head_yaw, low, time, kinetic);
            main = x;
            main_yaw = Some(-y);
            main_spear_z = -z;
        }
        aim => {
            if let Some((pitch, yaw)) = held_up(aim, main_walk, 1.0) {
                (main, main_yaw) = (pitch, Some(yaw));
            }
        }
    }
    let mirror = |yaw: Option<f32>| if lh { yaw.map(|y| -y) } else { yaw };
    let (mut right_arm, mut left_arm, right_yaw, left_yaw, right_z, left_z) = if lh {
        (other, main, mirror(other_yaw), mirror(main_yaw), -off_spear_z, -main_spear_z)
    } else {
        (main, other, main_yaw, other_yaw, main_spear_z, off_spear_z)
    };
    // `setupAttackAnimation` on the attack arm (`currentSwing`'s hand: the
    // main one, or v1.2 Track 7 the off-hand's when it swung): the body
    // turns the other way for a left arm, and Java adds the body's turn to
    // the left arm's pitch whichever arm swings.
    let swing_left = lh != appearance.swing_off;
    let attack = appearance.swing.clamp(0.0, 1.0);
    let turn = (attack.sqrt() * TAU).sin() * 0.2 * if swing_left { -1.0 } else { 1.0 };
    let ease = 1.0 - (1.0 - attack).powi(4);
    // v1.14 Track 7: a spear jabs (`SwingAnimationType.STAB`,
    // `thirdPersonAttackHand`): its arm alone moves, back and forward.
    let stab = attack > 0.0 && appearance.swing_is_stab();
    let hit = if stab {
        -super::spear_pose::third_person_attack_arm(attack)
    } else {
        (ease * PI).sin() * 1.2 + (attack * PI).sin() * (player.pitch + 0.7) * 0.75
    };
    if swing_left {
        left_arm -= hit;
    } else {
        right_arm -= hit;
    }
    let (arm_turn, across) = if stab { (0.0, 0.0) } else { (turn, (attack * PI).sin() * 0.4) };
    left_arm += arm_turn;
    let (right_attack, left_attack) = if swing_left { (0.0, across) } else { (across, 0.0) };
    let (right_turn, left_turn) = if swing_left { (arm_turn, arm_turn * 3.0) } else { (arm_turn * 3.0, arm_turn) };
    let swim = if riding { 0. } else { player.swim_amount };
    if crouch {
        right_arm += 0.4;
        left_arm += 0.4;
    }
    // v1.14 Track 7: `setupSwimAnimation`'s strokes: none while an item is in
    // use, nor by an arm that swings or holds a spear.
    if swim > 0.0 && appearance.using.is_none() {
        let strokes = |aim: Aim, off: bool| {
            let busy = matches!(aim, Aim::Spear(..)) || attack > 0.0 && appearance.swing_off == off;
            if busy { 0.0 } else { swim }
        };
        let (main_swim, other_swim) = (strokes(main_aim, false), strokes(off_aim, true));
        let (right_swim, left_swim) = if lh { (other_swim, main_swim) } else { (main_swim, other_swim) };
        let cycle = (time * 20.0) % 26.0;
        let stroke = if cycle < 14.0 {
            (cycle / 14.0).powi(2)
        } else if cycle < 22.0 {
            (cycle - 14.0) / 8.0
        } else {
            1.0 - (cycle - 22.0) / 4.0
        };
        let blend = |from: f32, to: f32, amount: f32| from + (to - from) * amount;
        right_arm = blend(right_arm, FRAC_PI_2 * stroke, right_swim);
        left_arm = blend(left_arm, FRAC_PI_2 * stroke, left_swim);
        right_arm = blend(right_arm, 0.3 * (phase + PI).cos(), right_swim);
        left_arm = blend(left_arm, 0.3 * phase.cos(), left_swim);
    }
    let ticks = time * 20.0;
    let idle_x = (ticks * 0.067).sin() * 0.05;
    let idle_z = (ticks * 0.09).cos() * 0.05 + 0.05;
    // A spyglass is held still at the eye: no `bobModelPart` for its arm.
    let still = |aim: Aim| if aim == Aim::Spyglass { 0.0 } else { 1.0 };
    let (main_idle, other_idle) = (still(main_aim), still(off_aim));
    let (right_idle, left_idle) = if lh { (other_idle, main_idle) } else { (main_idle, other_idle) };
    let arm_y = if crouch { 18.8 } else { 22.0 };
    let head_y = if crouch { 19.8 } else { 24.0 };
    let (leg_y, leg_z) = if swim > 0.5 {
        (12.0, 0.0)
    } else if crouch {
        (11.8, -4.0)
    } else {
        (12.0, 0.0)
    };
    let body_tilt = if swim > 0.5 { -FRAC_PI_2 + player.pitch } else { 0.0 };
    let rx = Quat::from_rotation_x;
    let ry = Quat::from_rotation_y;
    let rz = Quat::from_rotation_z;
    [
        limb(
            [0.0, head_y, 0.0],
            [-4.0, 0.0, -4.0],
            [4.0, 8.0, 4.0],
            [0.0, 0.0],
            // v0.16 Track B: a gliding head looks 45 degrees up from the body.
            // v1.0 round 2 R1: a sleeper's head lies straight (`xRot` 0).
            if player.pose == PlayerPose::Sleeping {
                Quat::IDENTITY
            } else {
                ry(angle(player.animation.body_yaw - player.yaw))
                    * rx(if player.fall_flying { -std::f32::consts::FRAC_PI_4 } else { -player.pitch })
            },
        ),
        limb(
            [0.0, if crouch { 20.8 } else { 24.0 }, 0.0],
            [-4.0, -12.0, -2.0],
            [4.0, 0.0, 2.0],
            [16.0, 16.0],
            ry(turn) * rx(if crouch { 0.5 } else { 0.0 } + body_tilt),
        ),
        limb(
            [-turn.cos() * 5.0, arm_y, -turn.sin() * 5.0],
            [-3.0, -10.0, -2.0],
            [1.0, 2.0, 2.0],
            [40.0, 16.0],
            ry(right_yaw.unwrap_or(0.0) + right_turn)
                * rx(right_arm + idle_x * right_idle)
                * rz(-right_attack + idle_z * right_idle + right_z),
        ),
        limb(
            [turn.cos() * 5.0, arm_y, turn.sin() * 5.0],
            [-1.0, -10.0, -2.0],
            [3.0, 2.0, 2.0],
            [32.0, 48.0],
            ry(left_yaw.unwrap_or(0.0) + left_turn)
                * rx(left_arm - idle_x * left_idle)
                * rz(-left_attack - idle_z * left_idle + left_z),
        ),
        limb(
            [-1.9, leg_y, leg_z],
            [-2.0, -12.0, -2.0],
            [2.0, 0.0, 2.0],
            [0.0, 16.0],
            rx(if riding { -1.4137167 } else { phase.cos() * 1.4 * amount })
                * ry(if riding { std::f32::consts::PI / 10. } else { 0.005 })
                * rz(if riding { 0.07853982 } else { 0.005 }),
        ),
        limb(
            [1.9, leg_y, leg_z],
            [-2.0, -12.0, -2.0],
            [2.0, 0.0, 2.0],
            [16.0, 48.0],
            rx(if riding { -1.4137167 } else { (phase + PI).cos() * 1.4 * amount })
                * ry(if riding { -std::f32::consts::PI / 10. } else { -0.005 })
                * rz(if riding { -0.07853982 } else { -0.005 }),
        ),
    ]
}

/// v1.0 round 2 R1: Java's `Ry(sleepDirectionToRotation) * Rz(90) * Ry(270)`
/// in this model's axes: the model's up (+Y) along `along` (the bed's foot
/// to head) and its face (+Z) up.
fn sleeping_rotation(along: Vec3) -> Quat {
    let along = along.normalize_or(Vec3::X);
    Quat::from_mat3(&glam::Mat3::from_cols(along.cross(Vec3::Y), along, Vec3::Y))
}

/// One texture-mapped box, as triangles (its faces are painted per vertex below).
/// `material`: 1 = procedural skin atlas; 2 = existing block/item atlas.
#[allow(clippy::too_many_arguments)]
pub(crate) fn textured_box(
    out: &mut Vec<EntityVertex>,
    p: &Limb,
    inflation: f32,
    origin: Vec3,
    body: Quat,
    light: ([u8; 4], u8),
    material: u8,
    layer: u16,
    scale: f32,
    tint: [u8; 4],
) {
    textured_box_grown(out, p, [inflation; 3], false, origin, body, light, material, layer, scale, tint);
}

/// [`textured_box`] grown by its own amount along each axis (Java's
/// `CubeDeformation(growX, growY, growZ)`), the UV net still the box's
/// own size, and with `mirror` the texture mirrored as Java's
/// `CubeListBuilder.mirror()` mirrors it (the side faces' rectangles
/// swapped and every face's u turned round) (v1.0 second gap round R6c).
#[allow(clippy::too_many_arguments)]
pub(crate) fn textured_box_grown(
    out: &mut Vec<EntityVertex>,
    p: &Limb,
    grow: [f32; 3],
    mirror: bool,
    origin: Vec3,
    body: Quat,
    light: ([u8; 4], u8),
    material: u8,
    layer: u16,
    scale: f32,
    tint: [u8; 4],
) {
    let c = cube(std::array::from_fn(|i| p.min[i] - grow[i]), std::array::from_fn(|i| p.max[i] + grow[i]), [255; 3], 0);
    let start = out.len();
    push_cuboid_flat(
        out,
        &c,
        &|v| origin + body * (p.pivot + p.rot * v) * (scale / 16.0),
        body * p.rot,
        light,
        ([0.0; 3], 0.0),
        0.0,
    );
    let [w, h, d] = std::array::from_fn(|i| p.max[i] - p.min[i]);
    let [u, v] = p.uv;
    // Java's cuboid UV net: right/front/left/back around a top/bottom strip.
    let (west, east) = if mirror { (1, 0) } else { (0, 1) };
    let sides = [[u + d + w, v + d, d, h], [u, v + d, d, h]];
    let rects = [
        sides[west],
        sides[east],
        [u + d, v, w, d],
        [u + d + w, v, w, d],
        [u + d + w + d, v + d, w, h],
        [u + d, v + d, w, h],
    ];
    for (face, vertices) in out[start..].as_chunks_mut::<6>().0.iter_mut().enumerate() {
        let axis = face / 2;
        let positive = face % 2 == 1;
        let order = if positive {
            [(0., 0.), (1., 0.), (1., 1.), (0., 0.), (1., 1.), (0., 1.)]
        } else {
            [(0., 0.), (1., 1.), (1., 0.), (0., 0.), (0., 1.), (1., 1.)]
        };
        // rects use -X,+X,+Y,-Y,-Z,+Z order.
        let rect = rects[match axis {
            0 => usize::from(positive),
            1 => {
                if positive {
                    2
                } else {
                    3
                }
            }
            _ => {
                if positive {
                    5
                } else {
                    4
                }
            }
        }];
        for (vertex, (a, b)) in vertices.iter_mut().zip(order) {
            let (x, y) = match axis {
                0 => (b, 1.0 - a),
                1 => (a, b),
                _ => (if positive { a } else { 1.0 - a }, 1.0 - b),
            };
            let x = if mirror { 1.0 - x } else { x };
            vertex.uv = if material == 2 { [x, y] } else { [rect[0] + x * rect[2], rect[1] + y * rect[3]] };
            vertex.color = tint;
            vertex.torch[1] = material;
            vertex.torch[2] = layer as u8;
            vertex.torch[3] = (layer >> 8) as u8;
        }
    }
}

pub fn build_player(
    player: &Player,
    position: DVec3,
    camera: DVec3,
    lighting: (f32, f32),
    time: f32,
    appearance: PlayerAppearance,
    out: &mut super::model::EntityMesh,
) {
    // `EntityRenderer.getBlockLightLevel`: what burns is lit fully.
    let lighting = (lighting.0, if appearance.burning { 1.0 } else { lighting.1 });
    let mut origin = (position - camera).as_vec3();
    let fall = appearance.death.map_or(0.0, |t| (((t * 20.0 - 1.0).max(0.0) / 20.0 * 1.6).sqrt()).min(1.0) * FRAC_PI_2);
    let mut body = Quat::from_rotation_y(FRAC_PI_2 - player.animation.body_yaw) * Quat::from_rotation_z(fall);
    if player.pose == PlayerPose::Sleeping && appearance.death.is_none() {
        // v1.0 round 2 R1: `LivingEntityRenderer.submit` and `setupRotations`
        // for `Pose.SLEEPING`: lying on the back, head toward the bed's head,
        // the feet moved back by the standing eye height less 0.1.
        let (sin, cos) = player.animation.body_yaw.sin_cos();
        let along = player.bed_facing.map_or(Vec3::new(cos, 0.0, sin), |f| f.offset().as_vec3());
        if player.bed_facing.is_some() {
            origin -= along * (PlayerPose::STANDING_EYE as f32 - 0.1);
        }
        body = sleeping_rotation(along);
    }
    // v0.16 Track B: `AvatarRenderer.setupRotations` while gliding: the body
    // tips toward the look (scaled in over the first ten ticks) and rolls
    // toward the turn between motion and look.
    if player.fall_flying {
        let ticks = player.fall_fly_ticks as f32 + appearance.alpha;
        let scale = (ticks * ticks / 100.0).clamp(0.0, 1.0);
        body *= Quat::from_rotation_x(scale * (-FRAC_PI_2 + player.pitch));
        let look = player.look_angle();
        let motion = player.vel;
        let (m, l) = (motion.with_y(0.0), look.with_y(0.0));
        if m.length_squared() > 1.0e-5 * 400.0 && l.length_squared() > 1.0e-5 {
            let dot = m.normalize().dot(l.normalize());
            let sign = motion.x * look.z - motion.z * look.x;
            let roll = (sign.signum() * dot.abs().min(1.0).acos()) as f32;
            body *= Quat::from_rotation_y(-roll);
        }
    }
    // v1.0 round 2 R1: `setupRotations` for `isAutoSpinAttack` (Riptide):
    // the body tips along the look and turns 75 degrees a tick about its
    // length (this model's y rotations are Java's negated).
    if player.spin_attack && appearance.death.is_none() && player.pose != PlayerPose::Sleeping {
        body *=
            Quat::from_rotation_x(-FRAC_PI_2 + player.pitch) * Quat::from_rotation_y((time * 20.0 * 75.0).to_radians());
    }
    let light = (
        [(lighting.0.clamp(0.0, 1.0) * 255.0) as u8, 0, if appearance.hurt { 255 } else { 0 }, 0],
        (lighting.1.clamp(0.0, 1.0) * 255.0) as u8,
    );
    // v1.0 gap Track 8d: `EntityRenderDispatcher.submit`'s flame over the
    // player's box for its pose (standing, crouching, swimming), in block
    // light 15 and the player's sky light, invisible or not.
    if appearance.burning {
        let shape = player.collision_shape();
        let size = (shape.half_width as f32 * 2.0, shape.height as f32);
        let forward = if appearance.view == Vec3::ZERO { origin } else { appearance.view };
        super::model::flame(out, origin, size, forward, light.0[0], time);
    }
    let parts = pose(player, &appearance, time);
    // v1.5 Track 6 (DEF-04): the skin's own arms (slim or classic); armor
    // keeps `HumanoidArmorLayer`'s classic model.
    let skin = appearance.skin;
    let skinned = if skin.slim {
        let mut slim = parts;
        slim[2] = slim_arm(parts[2], false);
        slim[3] = slim_arm(parts[3], true);
        slim
    } else {
        parts
    };
    const OVERLAYS: [[f32; 2]; 6] = [[32., 0.], [16., 32.], [40., 32.], [48., 48.], [0., 32.], [0., 48.]];
    if appearance.ghost {
        let out = out.translucent_mut();
        let head = skinned[0];
        textured_box(out, &head, 0.0, origin, body, light, 1, skin.layer, PLAYER_SCALE, GHOST);
        if appearance.model_parts.shows(ModelParts::OUTER[0]) {
            let hat = Limb { uv: OVERLAYS[0], ..head };
            textured_box(out, &hat, 0.5, origin, body, light, 1, skin.layer, PLAYER_SCALE, GHOST);
        }
        return;
    }
    for (i, p) in skinned.iter().enumerate().filter(|_| !appearance.invisible) {
        textured_box(out, p, 0.0, origin, body, light, 1, skin.layer, PLAYER_SCALE, UNTINTED);
        // v1.0 R17b: Skin Customization hides an outer layer.
        if !appearance.model_parts.shows(ModelParts::OUTER[i]) {
            continue;
        }
        let mut overlay = *p;
        overlay.uv = OVERLAYS[i];
        let grow = if i == 0 { 0.5 } else { 0.25 };
        textured_box(out, &overlay, grow, origin, body, light, 1, skin.layer, PLAYER_SCALE, UNTINTED);
    }
    draw_armor(out, &parts, &appearance.armor, origin, body, PLAYER_SCALE, light);
    // v1.1 Track 5 (PRO-06): `AvatarRenderer`'s `CustomHeadLayer`.
    if let Some(stack) = super::model::worn_head::worn_item(appearance.head) {
        let (head, t) = (&parts[0], super::model::worn_head::Transforms::DEFAULT);
        super::model::worn_head::draw(out, head.pivot, head.rot, stack, origin, body, PLAYER_SCALE, lighting, t);
    }
    // R18: `ArrowLayer` and `BeeStingerLayer`, drawn on an invisible player too.
    draw_stuck(out, player.stuck, &parts, origin, body, light);
    shoulder_parrots(player, position, camera, lighting, &appearance, body, out);
    if appearance.elytra {
        let top = if player.crouching { 21.0 } else { 24.0 };
        draw_wings(out, player.elytra_rotation(appearance.alpha), top, PLAYER_SCALE, origin, body, light);
    }
    // v1.0 R17c: the main hand's arm is the left one for a left-handed
    // player, the off-hand's the right one. v1.5 Track 6 (DEF-04):
    // `PlayerModel.translateToHand` moves a slim arm's grip half a pixel
    // out (x + 0.5 on the right arm, - 0.5 on the left).
    let grip = |arm: Limb, left: bool| {
        if skin.slim { Limb { pivot: arm.pivot + Vec3::X * if left { -0.5 } else { 0.5 }, ..arm } } else { arm }
    };
    let (right, left) = (grip(skinned[2], false), grip(skinned[3], true));
    let (main_arm, off_arm) = if appearance.left_handed { (left, right) } else { (right, left) };
    // A movement worked out for the right hand, for the `left` one.
    let sided = |m: Mat4, left: bool| {
        let mirror = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        if left { mirror * m * mirror } else { m }
    };
    let at_eye = |left: bool| {
        let yaw = angle(player.animation.body_yaw - player.yaw);
        at_the_eye(&parts[0], if player.fall_flying { FRAC_PI_2 / 2.0 } else { player.pitch }, yaw, left, origin, body)
    };
    if let Some(item) = appearance.held {
        // v1.0 gap track 6c: the item's own model (a block's boxes, a 3D
        // item mesh or the extruded sprite) with its third-person display
        // transform, drawn by the item model pass.
        let stack = appearance.held_stack.filter(|s| s.item == item).unwrap_or(crate::inventory::Stack::new(item, 1));
        let left = appearance.left_handed;
        let hand = third_person_hand(main_arm.pivot, main_arm.rot, origin, body, PLAYER_SCALE, false)
            * if left { Mat4::from_translation(Vec3::new(-2.0, 0.0, 0.0) / 16.0) } else { Mat4::IDENTITY };
        let view = hand_view(&appearance, left, false);
        let _view = crate::resource_pack::models::enter(view);
        let mut model =
            held_item(stack, hand, lighting, appearance.held_statue, appearance.held_icon, appearance.held_tint, view);
        // v1.0 gap track 6e: Java's trident item definition switches to
        // `item/trident_throwing` while it is used (`minecraft:using_item`);
        // v1.14 Track 7: the shield's, horn's and brush's likewise.
        let aim = if appearance.aim_off { Aim::None } else { appearance.aim };
        model.transform =
            hand * sided(appearance.spear_in_hand(false, item), left) * hand_display(&aim.display(&stack), left);
        if appearance.glass_at_eye(false) {
            model.transform = at_eye(left);
        }
        out.push_held(model);
    }
    if let Some(stack) = appearance.off_stack {
        // v1.0 final track F1: the left arm's grip, Java's offset of
        // (-1, 2, -10) sixteenths, and the left hand's display transform:
        // the right one's mirror (`ItemTransform.apply` with `leftHand`).
        // A left-handed player holds it in the right hand.
        let left = !appearance.left_handed;
        let view = hand_view(&appearance, left, true);
        let _view = crate::resource_pack::models::enter(view);
        let hand = third_person_hand(off_arm.pivot, off_arm.rot, origin, body, PLAYER_SCALE, false)
            * if left { Mat4::from_translation(Vec3::new(-2.0, 0.0, 0.0) / 16.0) } else { Mat4::IDENTITY };
        // v1.2 Track 7: a trident charged in the off-hand is its throwing model.
        let aim = if appearance.aim_off { appearance.aim } else { Aim::None };
        let transform = if appearance.glass_at_eye(true) {
            at_eye(left)
        } else {
            hand * sided(appearance.spear_in_hand(true, stack.item), left) * hand_display(&aim.display(&stack), left)
        };
        let block = crate::world::copper_golem_statue::item_model(stack);
        let tint = crate::inventory::components::icon_tint(&stack);
        out.push_held(super::model::HeldItemModel {
            stack,
            transform,
            sky_light: lighting.0,
            block_light: lighting.1,
            block,
            icon: appearance.off_icon,
            tint,
            view,
        });
    }
}

/// The third-person display transform from an item's model space: the
/// right hand's (`thirdperson_righthand`), or for the left hand its mirror
/// (`ItemTransform.apply` with `leftHand`), so the item keeps its own
/// handedness.
pub(crate) fn hand_display(display: &crate::content::item_display::Display, left: bool) -> Mat4 {
    use crate::content::item_display::Context;
    if !left {
        return Context::ThirdPersonRightHand.matrix(display);
    }
    let mirror = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
    // v1.2 Track 7 (PRO-07): the model's own `thirdperson_lefthand` (the
    // trident's), else the right hand's.
    mirror
        * crate::content::item_display::left_hand(display, Context::ThirdPersonRightHand).matrix()
        * mirror
        * Mat4::from_translation(Vec3::splat(-0.5))
}

/// R18: `PlayerModel.bodyParts` in Java's order (head, body, left arm,
/// right arm, left leg, right leg): each part's place in [`pose`]'s array
/// and its one cube in Java's model space (y down, back +Z; this model's
/// y and z are Java's negated).
const STUCK_PARTS: [(usize, [f32; 3], [f32; 3]); 6] = [
    (0, [-4.0, -8.0, -4.0], [4.0, 0.0, 4.0]),
    (1, [-4.0, 0.0, -2.0], [4.0, 12.0, 2.0]),
    (3, [-1.0, -2.0, -2.0], [3.0, 10.0, 2.0]),
    (2, [-3.0, -2.0, -2.0], [1.0, 10.0, 2.0]),
    (5, [-2.0, 0.0, -2.0], [2.0, 12.0, 2.0]),
    (4, [-2.0, 0.0, -2.0], [2.0, 12.0, 2.0]),
];

/// R18: where `StuckInBodyLayer.submit` puts `count` items for the entity
/// `seed`: for each, a random part ([`STUCK_PARTS`]) and its cube
/// (`getRandomBodyPart`, `getRandomCube`), a random point in it (on the
/// surface for stingers: one axis snapped to the far face or the middle,
/// `snapToFace`), pointing at the cube's centre. Returns the part's index
/// in [`pose`]'s array, and the point and direction in this model's space.
pub(crate) fn stuck_placements(seed: i64, count: i32, on_surface: bool) -> Vec<(usize, Vec3, Vec3)> {
    let mut random = crate::enchant::JavaRandom::new(seed);
    (0..count.clamp(0, 64))
        .map(|_| {
            let (part, min, max) = STUCK_PARTS[random.next_bounded(6) as usize];
            // The part's only cube.
            random.next_bounded(1);
            let mut mid = [random.next_float(), random.next_float(), random.next_float()];
            if on_surface {
                let plane = random.next_bounded(3) as usize;
                mid[plane] = if mid[plane] > 0.5 { 1.0 } else { 0.5 };
            }
            let at: [f32; 3] = std::array::from_fn(|i| min[i] + mid[i] * (max[i] - min[i]));
            let toward: [f32; 3] = std::array::from_fn(|i| -(mid[i] * 2.0 - 1.0));
            (part, Vec3::new(at[0], -at[1], -at[2]), Vec3::new(toward[0], -toward[1], -toward[2]))
        })
        .collect()
}

/// R18: `ArrowLayer` and `BeeStingerLayer` (`StuckInBodyLayer`): the
/// player's stuck arrows inside its cubes and stingers on them, each
/// pointing in toward its cube's centre, moving with its part.
fn draw_stuck(
    out: &mut super::model::EntityMesh,
    stuck: crate::player::StuckInBody,
    parts: &[Limb; 6],
    origin: Vec3,
    body: Quat,
    light: ([u8; 4], u8),
) {
    let s = PLAYER_SCALE / 16.0;
    for (count, stinger) in [(stuck.arrows, false), (stuck.stingers, true)] {
        for (part, at, toward) in stuck_placements(stuck.seed, count, stinger) {
            let p = &parts[part];
            let point = origin + body * (p.pivot + p.rot * at) * s;
            if stinger {
                let turn = body * p.rot * Quat::from_rotation_arc(Vec3::Z, toward.normalize_or(Vec3::Z));
                super::model::bee_stinger(out, point, turn, s, light);
                continue;
            }
            // v1.14 Track 19: `ArrowModel` with the plain arrow's picture,
            // turned as a flying one is but in Java's model space.
            let java = Mat3::from_diagonal(Vec3::new(1.0, -1.0, -1.0));
            let turn = Mat3::from_quat(body * p.rot) * java * flying::along(java * toward);
            flying::arrow(out, super::model::skins::flying::ARROW, point, turn, s, light);
        }
    }
}

/// v0.16 Track B: `WingsLayer` with `ElytraModel`: two 10x20x2 wings
/// (inflated by one) hinged at the shoulders behind the body, turned by
/// `ElytraAnimationState`, mirrored across the body, in the original wing
/// texture (`content::elytra::WING_TEX`). `top` is the shoulders' height in
/// the model's pixels.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_wings(
    out: &mut Vec<EntityVertex>,
    [x, y, z]: [f32; 3],
    top: f32,
    scale: f32,
    origin: Vec3,
    body: Quat,
    light: ([u8; 4], u8),
) {
    // Java's model y points down and its back is +Z; this model's y is up
    // and its back -Z, which turns rotations about y and z around.
    let left = limb(
        [5.0, top, 0.0],
        [-10.0, -20.0, -4.0],
        [0.0, 0.0, -2.0],
        [0.0, 0.0],
        Quat::from_rotation_z(-z) * Quat::from_rotation_y(-y) * Quat::from_rotation_x(x),
    );
    let right = limb(
        [-5.0, top, 0.0],
        [0.0, -20.0, -4.0],
        [10.0, 0.0, -2.0],
        [0.0, 0.0],
        Quat::from_rotation_z(z) * Quat::from_rotation_y(y) * Quat::from_rotation_x(x),
    );
    for wing in [left, right] {
        textured_box(out, &wing, 1.0, origin, body, light, 2, crate::content::elytra::WING_TEX, scale, UNTINTED);
    }
}

/// HumanoidArmorLayer part order: head, body, right arm, left arm, right leg, left leg.
/// Outer pieces inflate by 1; leggings by 0.5. Leather draws an undyed trim just outside.
/// R11f: `ParrotOnShoulderLayer`: each shoulder's parrot in
/// `ParrotModel.Pose.ON_SHOULDER`, 0.4 to the side and 1.5 up (1.3
/// crouching) in the player's model space, so at its scale (0.9375), turned
/// with the body, its head with the player's and its tail with the
/// player's walk.
fn shoulder_parrots(
    player: &Player,
    position: DVec3,
    camera: DVec3,
    lighting: (f32, f32),
    appearance: &PlayerAppearance,
    body: Quat,
    out: &mut super::model::EntityMesh,
) {
    let crouch = player.pose == PlayerPose::Crouching;
    for (side, variant) in appearance.shoulders.into_iter().enumerate() {
        let Some(variant) = variant else { continue };
        // The left shoulder is this model's +x.
        let x = if side == 0 { 0.4 } else { -0.4 } * 16.0;
        let local = Vec3::new(x, if crouch { 20.8 } else { 24.0 }, 0.0) * (PLAYER_SCALE / 16.0);
        let feet = position + (body * local).as_dvec3();
        let mut m = super::Mob::new(super::MobKind::Parrot, feet, player.animation.body_yaw);
        m.previous_pos = feet;
        m.on_ground = true;
        m.head_yaw = angle(player.yaw - player.animation.body_yaw);
        m.head_pitch = player.pitch;
        m.limb_phase = player.animation.position;
        m.limb_amp = player.animation.speed;
        m.sky_light = lighting.0;
        m.block_light = lighting.1;
        if let Some(a) = m.animal.as_mut() {
            a.variant = variant;
            a.perched = Some(side as u8);
        }
        let sight = super::model::MobView::attached(appearance.view);
        super::model::build(std::slice::from_ref(&m), camera, sight, 512.0, 1.0, out);
    }
}

pub(crate) fn draw_armor(
    out: &mut Vec<EntityVertex>,
    parts: &[Limb; 6],
    worn: &[Option<super::armor::Worn>; 4],
    origin: Vec3,
    body: Quat,
    scale: f32,
    light: ([u8; 4], u8),
) {
    for (slot, piece) in worn.iter().enumerate() {
        let Some(piece) = *piece else { continue };
        let (indices, inflation, inner): (&[usize], f32, bool) = match slot {
            0 => (&[0], 1.0, false),
            1 => (&[1, 2, 3], 1.0, false),
            2 => (&[1, 4, 5], 0.5, true),
            _ => (&[4, 5], 1.0, false),
        };
        let paint = |out: &mut Vec<EntityVertex>, extra: f32, layer: u16, tint: [u8; 4]| {
            for &i in indices {
                textured_box(out, &parts[i], inflation + extra, origin, body, light, 3, layer, scale, tint);
            }
        };
        paint(out, 0.0, super::armor::layer(piece.kind, inner), super::armor::tint(&piece, false));
        if piece.kind == super::armor::ArmorKind::Leather {
            paint(out, 0.08, super::armor::leather_overlay(inner), super::armor::tint(&piece, true));
        }
        // v0.15 Track D: the armor trim, just outside the armor.
        if let Some((pattern, colour)) = piece.trim {
            paint(out, 0.04, super::armor::trim_layer(pattern, inner), super::armor::trim_tint(colour));
        }
    }
}

/// v1.0 second gap round R6c: one cuboid of Java's baby armor mesh
/// (`HumanoidModel.createBabyArmorMesh`), posed, with its deformation:
/// the slot's (`BABY_OUTER_ARMOR_DEFORMATION` or the inner one, the legs'
/// and waist's `extend(-0.1)`).
#[derive(Clone, Copy)]
pub(crate) struct BabyPiece {
    pub limb: Limb,
    pub grow: [f32; 3],
    /// Java's `mirror()` (the left foot).
    pub mirror: bool,
}

/// R6c: `HumanoidArmorLayer` on a baby (`LayerType.HUMANOID_BABY`): each
/// worn slot's cuboids of the baby armor mesh (`BABY_ARMOR_PARTS_PER_SLOT`:
/// the head; the body and arms; the waist and legs; the feet), all from
/// the material's one `humanoid_baby` sheet, leather's dyed with its
/// overlay over it. Trims are not drawn on babies (`EquipmentLayerRenderer`:
/// `hasTrim` is false for `HUMANOID_BABY`), so an enchanted piece always
/// glints.
pub(crate) fn draw_baby_armor(
    out: &mut Vec<EntityVertex>,
    slots: &[&[BabyPiece]; 4],
    worn: &[Option<super::armor::Worn>; 4],
    origin: Vec3,
    body: Quat,
    scale: f32,
    light: ([u8; 4], u8),
) {
    for (pieces, piece) in slots.iter().zip(worn) {
        let Some(piece) = *piece else { continue };
        let paint = |out: &mut Vec<EntityVertex>, extra: f32, layer: u16, tint: [u8; 4]| {
            for b in *pieces {
                let grow = b.grow.map(|g| g + extra);
                textured_box_grown(out, &b.limb, grow, b.mirror, origin, body, light, 3, layer, scale, tint);
            }
        };
        paint(out, 0.0, super::armor::baby_layer(piece.kind), super::armor::tint(&piece, false));
        if piece.kind == super::armor::ArmorKind::Leather {
            paint(out, 0.04, super::armor::baby_leather_overlay(), super::armor::tint(&piece, true));
        }
    }
}

/// Original default skin, authored procedurally in Java's 64x64 layout.
/// All overlays are cutouts, so bare hands/face never become opaque shells.
/// v1.2 Track 7 (GEN-06): the skin ([`skin_pixels`]) in the block texture
/// array, for the first-person arms: its 64 × 64 cut into sixteen 16 × 16
/// tiles, row by row, at layers 4732..4748 (Track 7's v1.2 reservation).
/// Every face of the arms and sleeves lies inside one tile.
pub const SKIN_TILES: u16 = 4732;
pub const SKIN_TILES_END: u16 = SKIN_TILES + 16;
const _: () = assert!(SKIN_TILES >= 4732 && SKIN_TILES_END <= 4800);

/// The texel at (`x`, `y`) of skin tile layer `layer`.
pub fn skin_tile_pixel(layer: u16, x: usize, y: usize) -> [u8; 4] {
    static SKIN: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let skin = SKIN.get_or_init(skin_pixels);
    skin_tile_texel(skin, usize::from(layer.saturating_sub(SKIN_TILES)), x, y)
}

/// v1.5 Track 6 (DEF-04): the texel at (`x`, `y`) of tile `tile` (0..16,
/// row by row) of the 64 × 64 RGBA skin `skin`, for a player's own skin in
/// those layers.
pub fn skin_tile_texel(skin: &[u8], tile: usize, x: usize, y: usize) -> [u8; 4] {
    let tile = tile.min(15);
    let (sx, sy) = ((tile % 4) * 16 + x.min(15), (tile / 4) * 16 + y.min(15));
    let i = (sy * 64 + sx) * 4;
    skin.get(i..i + 4).map_or([0; 4], |t| [t[0], t[1], t[2], t[3]])
}

pub fn skin_pixels() -> Vec<u8> {
    let mut pixels = vec![0u8; 64 * 64 * 4];
    let mut paint = |uv: [usize; 2], size: [usize; 3], kind: u8, overlay: bool| {
        let [w, h, d] = size;
        let faces = [
            [uv[0] + d, uv[1], w, d],
            [uv[0] + d + w, uv[1], w, d],
            [uv[0], uv[1] + d, d, h],
            [uv[0] + d, uv[1] + d, w, h],
            [uv[0] + d + w, uv[1] + d, d, h],
            [uv[0] + 2 * d + w, uv[1] + d, w, h],
        ];
        for (face, [u, v, width, height]) in faces.into_iter().enumerate() {
            // The second is the lower end: the chin, a palm or a sole.
            let end = face == 1;
            for y in 0..height {
                for x in 0..width {
                    let mut color = match kind {
                        0 => {
                            if face == 0 || face == 5 || (y < 2 && !end) {
                                [66, 43, 31]
                            } else {
                                [184, 129, 91]
                            }
                        }
                        1 => [34, 143, 159],
                        2 => {
                            if y < 4 && !end {
                                [34, 143, 159]
                            } else {
                                [184, 129, 91]
                            }
                        }
                        _ => {
                            if y >= height - 2 || end {
                                [64, 57, 48]
                            } else {
                                [48, 58, 112]
                            }
                        }
                    };
                    if kind == 0 && face == 3 {
                        if y == 4 && (x == 1 || x == 6) {
                            color = [230, 228, 218];
                        }
                        if y == 4 && (x == 2 || x == 5) {
                            color = [57, 75, 111];
                        }
                        if y == 6 && (2..6).contains(&x) {
                            color = [110, 64, 44];
                        }
                    }
                    let visible = !overlay
                        || match kind {
                            0 => face == 0 || face == 5 || (y == 0 && !end),
                            1 => y == height - 1 || (face == 3 && (x == 0 || x == width - 1)),
                            2 => y == 3 && face > 1,
                            _ => y == height - 3 && face > 1,
                        };
                    if !visible {
                        continue;
                    }
                    let n = ((x * 13 + y * 7 + face * 17) % 7) as i16 - 3;
                    let i = ((v + y) * 64 + u + x) * 4;
                    for c in 0..3 {
                        pixels[i + c] = (color[c] as i16 + n).clamp(0, 255) as u8;
                    }
                    pixels[i + 3] = 255;
                }
            }
        }
    };
    for (uv, size, kind) in [
        ([0, 0], [8, 8, 8], 0),
        ([16, 16], [8, 12, 4], 1),
        ([40, 16], [4, 12, 4], 2),
        ([32, 48], [4, 12, 4], 2),
        ([0, 16], [4, 12, 4], 3),
        ([16, 48], [4, 12, 4], 3),
    ] {
        paint(uv, size, kind, false);
    }
    for (uv, size, kind) in [
        ([32, 0], [8, 8, 8], 0),
        ([16, 32], [8, 12, 4], 1),
        ([40, 32], [4, 12, 4], 2),
        ([48, 48], [4, 12, 4], 2),
        ([0, 32], [4, 12, 4], 3),
        ([0, 48], [4, 12, 4], 3),
    ] {
        paint(uv, size, kind, true);
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The default skin's sleeves stop above the hands and its trousers
    /// above the boots: a palm and the chin are skin, a sole is boot, and
    /// none has a band of the outer layer across it.
    #[test]
    fn the_default_skins_palms_are_bare_and_its_soles_boots() {
        let skin = skin_pixels();
        // A net's lower end, `n` pixels square.
        let end = |[u, v]: [usize; 2], n: usize| -> Vec<[i32; 4]> {
            let at = |i: usize| ((v + i / n) * 64 + u + 2 * n + i % n) * 4;
            (0..n * n).map(|i| [0, 1, 2, 3].map(|c| i32::from(skin[at(i) + c]))).collect()
        };
        let (bare, boot) = ([184, 129, 91], [64, 57, 48]);
        for (base, outer, n, colour) in [
            ([0, 0], [32, 0], 8, bare),
            ([40, 16], [40, 32], 4, bare),
            ([32, 48], [48, 48], 4, bare),
            ([0, 16], [0, 32], 4, boot),
            ([16, 48], [0, 48], 4, boot),
        ] {
            for p in end(base, n) {
                assert!((0..3).all(|c| (p[c] - colour[c]).abs() <= 3) && p[3] == 255, "{base:?}: {p:?}");
            }
            assert!(end(outer, n).iter().all(|p| p[3] == 0), "{outer:?}");
            // Nor has a shoulder or a hip, whose end is just before it.
            let upper = end([outer[0] - n, outer[1]], n);
            assert!(n == 8 || upper.iter().all(|p| p[3] == 0), "{outer:?}");
        }
    }
    #[test]
    fn walk_uses_distance_and_java_tick_smoothing() {
        let mut w = WalkAnimation::default();
        w.update(0.2, 0.05, 0., false);
        assert!((w.speed - 0.32).abs() < 1e-6);
        assert!((w.position - 0.32).abs() < 1e-6);
        assert!((w.walk_dist - 0.12).abs() < 1e-6);
        w.update(0., 0.05, 0., false);
        assert!((w.speed - 0.192).abs() < 1e-6);
    }
    /// `ClientAvatarState.updateBob` eases 0.4 of the way each tick, and
    /// `resetBob` drops it at once, keeping the old value to interpolate from.
    #[test]
    fn bob_eases_toward_its_target_and_resets_when_riding() {
        let mut w = WalkAnimation::default();
        w.update_bob(0.1);
        assert!((w.bob - 0.04).abs() < 1e-6);
        w.update_bob(0.1);
        assert!((w.bob - 0.064).abs() < 1e-6 && (w.previous_bob - 0.04).abs() < 1e-6);
        w.reset_bob();
        assert_eq!((w.previous_bob, w.bob), (0.064, 0.0));
    }
    /// Java's bow and crossbow arm poses raise both arms forward and bring the
    /// hands toward the centre line (the screenshot of the held crossbow agrees).
    #[test]
    fn ranged_weapon_poses_raise_both_arms_toward_the_centre() {
        let p = Player::new(DVec3::ZERO);
        let toward_front = |aim: Aim| {
            let parts = pose(&p, &PlayerAppearance { alpha: 1., aim, ..Default::default() }, 0.);
            (parts[2].rot * Vec3::NEG_Y, parts[3].rot * Vec3::NEG_Y)
        };
        let (idle_right, idle_left) = toward_front(Aim::None);
        assert!(idle_right.z.abs() < 0.2 && idle_left.z.abs() < 0.2, "arms hang at rest");
        for (aim, forward) in [(Aim::Bow, 0.8), (Aim::CrossbowHold, 0.7), (Aim::CrossbowCharge(1.0), 0.45)] {
            let (right, left) = toward_front(aim);
            assert!(right.z > forward && left.z > forward, "{aim:?}: {right} {left}");
            // The right arm hangs at -x, so pointing at +x is toward the centre.
            assert!(right.x > 0.0 && left.x < 0.0, "{aim:?}: {right} {left}");
        }
        // Loading raises the off hand from 0.97 rad to level and across the body as it completes.
        let low = toward_front(Aim::CrossbowCharge(0.0)).1;
        let done = toward_front(Aim::CrossbowCharge(1.0)).1;
        assert!(low.y < -0.3 && done.y.abs() < 0.05 && done.x < low.x, "{low} {done}");
    }
    /// `HumanoidModel.setupSwimAnimation`: nobody strokes while using an
    /// item, and an arm that swings leaves the stroke to the other.
    #[test]
    fn a_swimmer_holds_up_what_it_uses() {
        use crate::content::item_use::{LONGEST, UseAnimation, Using};
        let still = Player::new(DVec3::ZERO);
        let mut swimmer = Player::new(DVec3::ZERO);
        swimmer.swim_amount = 1.0;
        let arms = |p: &Player, look: &PlayerAppearance| {
            let parts = pose(p, look, 0.3);
            [parts[2].rot, parts[3].rot]
        };
        for (held, aim) in [
            (Item::SHIELD, Aim::Block),
            (Item::BOW, Aim::Bow),
            (Item::SPYGLASS, Aim::Spyglass),
            (crate::weapons::TRIDENT, Aim::Trident),
            (Item::BREAD, Aim::None),
        ] {
            let using = Using { animation: UseAnimation::of(held), off: false, ticks: 10, duration: LONGEST };
            let look = PlayerAppearance { alpha: 1., held: Some(held), aim, using: Some(using), ..Default::default() };
            assert_eq!(arms(&still, &look), arms(&swimmer, &look), "{held:?}");
        }
        let idle = PlayerAppearance { alpha: 1., ..Default::default() };
        let (dry, wet) = (arms(&still, &idle), arms(&swimmer, &idle));
        assert!(dry[0] != wet[0] && dry[1] != wet[1], "both stroke");
        let hitting = PlayerAppearance { swing: 0.5, ..idle };
        let (dry, wet) = (arms(&still, &hitting), arms(&swimmer, &hitting));
        assert!(dry[0] == wet[0] && dry[1] != wet[1], "the other strokes");
    }
    /// v1.2 Track 7 (UX-03c): the off-hand's poses are `poseLeftArm`'s for a
    /// right-handed player, the same as a left-handed player's main hand:
    /// a bow drawn, a crossbow loading or held out, a trident charged, a
    /// held item (`ITEM`) and the attack swing, with the head turned.
    #[test]
    fn off_hand_poses_and_swings_match_a_left_handed_main_hand() {
        let mut p = Player::new(DVec3::ZERO);
        p.pitch = 0.3;
        p.yaw = 0.2;
        p.animation.body_yaw = -0.1;
        let stick = Some(crate::inventory::Stack::new(crate::item::Item::STICK, 1));
        let arms = |a: PlayerAppearance| {
            let parts = pose(&p, &PlayerAppearance { alpha: 1.0, ..a }, 0.0);
            (parts[2].rot, parts[3].rot, parts[2].pivot, parts[3].pivot)
        };
        let same = |a: (Quat, Quat, Vec3, Vec3), b: (Quat, Quat, Vec3, Vec3), what: &str| {
            assert!(a.0.abs_diff_eq(b.0, 1e-5) && a.1.abs_diff_eq(b.1, 1e-5), "{what}: {a:?} {b:?}");
            assert!(a.2.abs_diff_eq(b.2, 1e-4) && a.3.abs_diff_eq(b.3, 1e-4), "{what}: {a:?} {b:?}");
        };
        for aim in [Aim::Bow, Aim::CrossbowCharge(0.4), Aim::CrossbowHold, Aim::Trident] {
            let off = arms(PlayerAppearance { aim, aim_off: true, off_stack: stick, ..Default::default() });
            let left = arms(PlayerAppearance {
                aim,
                left_handed: true,
                held: Some(crate::item::Item::STICK),
                ..Default::default()
            });
            same(off, left, &format!("{aim:?}"));
        }
        let off = arms(PlayerAppearance { off_stack: stick, ..Default::default() });
        let left =
            arms(PlayerAppearance { held: Some(crate::item::Item::STICK), left_handed: true, ..Default::default() });
        same(off, left, "ITEM");
        let bare = arms(PlayerAppearance::default());
        assert!(!off.1.abs_diff_eq(bare.1, 1e-4), "an off-hand item poses the left arm");
        for swing in [0.2, 0.5, 0.8] {
            let off = arms(PlayerAppearance { swing, swing_off: true, ..Default::default() });
            let left = arms(PlayerAppearance { swing, left_handed: true, ..Default::default() });
            same(off, left, "swing");
        }
        // A trident charged in the main hand leaves the off arm unposed
        // (`THROW_TRIDENT` affects the off-hand pose).
        let trident = arms(PlayerAppearance { aim: Aim::Trident, off_stack: stick, ..Default::default() });
        let alone = arms(PlayerAppearance { aim: Aim::Trident, ..Default::default() });
        same(trident, alone, "THROW_TRIDENT");
    }
    /// `AvatarRenderer.getArmPose` and `HumanoidModel.setupAnim`: a charged
    /// crossbow in the off-hand is held out while the main hand raises a
    /// shield, looks through a spyglass, blows a horn or eats, and takes
    /// both arms as it does alone. A charged trident, a drawn bow and a
    /// crossbow in the main hand keep their own pose, and so does a swing.
    #[test]
    fn an_off_hand_crossbow_is_held_out_beside_a_shield() {
        use crate::inventory::Stack;
        let mut p = Player::new(DVec3::ZERO);
        p.pitch = 0.3;
        let crossbow = Some(Stack::new(Item::CHARGED_CROSSBOW, 1));
        let arms = |held: Option<Item>, aim: Aim, off_stack: Option<Stack>, swing: f32| {
            let look = PlayerAppearance { alpha: 1.0, held, aim, off_stack, swing, ..Default::default() };
            let parts = pose(&p, &look, 0.0);
            [parts[2].rot, parts[3].rot]
        };
        let alone = arms(None, Aim::None, crossbow, 0.0);
        let out = |[right, left]: [Quat; 2]| [right, left].iter().all(|r| (*r * Vec3::NEG_Y).z > 0.7);
        assert!(out(alone), "held out alone: {alone:?}");
        let spear = Item(crate::weapons::SPEAR_FIRST);
        let kinetic = crate::weapons::spear::kinetic(crate::weapons::spear_tier(spear).unwrap());
        for (held, aim) in [
            (Item::SHIELD, Aim::Block),
            (Item::SPYGLASS, Aim::Spyglass),
            (Item::GOAT_HORN, Aim::TootHorn),
            (Item::BREAD, Aim::None),
            (spear, Aim::Spear(10.0, kinetic)),
            (spear, Aim::None),
        ] {
            let [right, left] = arms(Some(held), aim, crossbow, 0.0);
            assert_eq!(left, alone[1], "{held:?}");
            // An arm with a spyglass doesn't sway with the others.
            assert!(right.angle_between(alone[0]) < 0.12, "{held:?}: {right} by {}", alone[0]);
        }
        for (held, aim) in [
            (crate::weapons::TRIDENT, Aim::Trident),
            (Item::BOW, Aim::Bow),
            (Item::CROSSBOW, Aim::CrossbowCharge(0.5)),
            (Item::CHARGED_CROSSBOW, Aim::CrossbowHold),
        ] {
            assert_eq!(arms(Some(held), aim, crossbow, 0.0), arms(Some(held), aim, None, 0.0), "{held:?}");
        }
        let stick = Some(Stack::new(Item::STICK, 1));
        assert_eq!(arms(None, Aim::None, crossbow, 0.5), arms(None, Aim::None, stick, 0.5), "a swing lowers it");
    }

    /// R11f: `ParrotOnShoulderLayer` draws a parrot on each shoulder held,
    /// a shoulder's width apart and up at the shoulders' height.
    #[test]
    fn shoulder_parrots_are_drawn_on_the_shoulders() {
        let p = Player::new(DVec3::ZERO);
        let camera = DVec3::new(4.0, 1.5, 0.0);
        let bare = PlayerAppearance { alpha: 1.0, view: Vec3::NEG_X, ..Default::default() };
        let mut plain = super::super::model::EntityMesh::flat();
        build_player(&p, DVec3::ZERO, camera, (1.0, 0.0), 0.0, bare, &mut plain);
        let mut both = super::super::model::EntityMesh::flat();
        let held = PlayerAppearance { shoulders: [Some(0), Some(3)], ..bare };
        build_player(&p, DVec3::ZERO, camera, (1.0, 0.0), 0.0, held, &mut both);
        let extra: Vec<Vec3> = both.iter().skip(plain.iter().count()).map(|v| Vec3::from_array(v.pos)).collect();
        assert!(!extra.is_empty(), "no parrots drawn");
        let lo = extra.iter().fold(Vec3::splat(f32::MAX), |a, b| a.min(*b));
        let hi = extra.iter().fold(Vec3::splat(f32::MIN), |a, b| a.max(*b));
        // Camera-relative: the shoulders are 1.5 * 0.9375 up, 0.4 * 0.9375
        // to each side; each parrot is about half a block tall.
        let up = 1.5 * 0.9375 - camera.y as f32;
        assert!((lo.y - up).abs() < 0.1 && hi.y - lo.y > 0.4, "{lo} {hi}");
        assert!(hi.z - lo.z > 0.7, "both sides: {lo} {hi}");
        // The player can be behind the eye and still cast into the view.
        let mut away = super::super::model::EntityMesh::flat();
        let turned = PlayerAppearance { view: Vec3::X, ..held };
        build_player(&p, DVec3::ZERO, camera, (1.0, 0.0), 0.0, turned, &mut away);
        assert_eq!(away.len(), both.len());
    }
    #[test]
    fn opposing_limbs_and_sneak_pivots_match_java() {
        let mut p = Player::new(DVec3::ZERO);
        p.animation.speed = 1.;
        p.animation.position = 0.;
        let a = PlayerAppearance { alpha: 1., ..Default::default() };
        let parts = pose(&p, &a, 0.);
        assert!((parts[4].rot * Vec3::NEG_Y).z < -0.9);
        assert!((parts[5].rot * Vec3::NEG_Y).z > 0.9);
        assert_eq!(parts[0].pivot.y, 24.);
        p.pose = PlayerPose::Crouching;
        let parts = pose(&p, &a, 0.);
        assert_eq!(parts[0].pivot.y, 19.8);
        assert_eq!(parts[4].pivot.z, -4.);
    }
    #[test]
    fn outer_armor_sits_one_pixel_outside_leggings() {
        let body = limb([0.; 3], [-4., -12., -2.], [4., 0., 2.], [16., 16.], Quat::IDENTITY);
        let parts = [body; 6];
        let mut worn = [None; 4];
        worn[1] = Some(crate::entity::armor::Worn {
            kind: crate::entity::armor::ArmorKind::Iron,
            glint: false,
            dye: None,
            trim: None,
        });
        worn[2] = Some(crate::entity::armor::Worn {
            kind: crate::entity::armor::ArmorKind::Iron,
            glint: true,
            dye: None,
            trim: None,
        });
        let mut out = Vec::new();
        draw_armor(&mut out, &parts, &worn, Vec3::ZERO, Quat::IDENTITY, 1.0, ([255, 0, 0, 0], 0));
        let extent = |inner: bool| {
            out.iter()
                .filter(|v| v.torch[1] == 3 && (v.torch[2].is_multiple_of(2) == inner))
                .map(|v| v.pos[0])
                .fold(0.0f32, f32::max)
        };
        assert!((extent(false) - 5.0 / 16.0).abs() < 1e-5);
        assert!((extent(true) - 4.5 / 16.0).abs() < 1e-5);
        assert!(out.iter().any(|v| v.color[3] == 255));
    }

    /// R18: `StuckInBodyLayer`'s placements follow Java's random: a part
    /// (`nextInt(6)`), its cube (`nextInt(1)`), three floats, and for a
    /// stinger a face (`nextInt(3)`); arrows point in toward the cube's
    /// centre, and stuck items add geometry that moves with their part.
    #[test]
    fn stuck_arrows_and_stingers_are_placed_as_java_places_them() {
        let mut r = crate::enchant::JavaRandom::new(42);
        let part = r.next_bounded(6) as usize;
        r.next_bounded(1);
        let mid = [r.next_float(), r.next_float(), r.next_float()];
        let placed = stuck_placements(42, 3, false);
        assert_eq!(placed.len(), 3);
        let (vc, min, max) = STUCK_PARTS[part];
        assert_eq!(placed[0].0, vc);
        let x = min[0] + mid[0] * (max[0] - min[0]);
        assert!((placed[0].1.x - x).abs() < 1e-5 && (placed[0].2.x - (1.0 - 2.0 * mid[0])).abs() < 1e-5);
        assert_eq!(placed, stuck_placements(42, 3, false), "the same seed places them the same way");
        // Stingers: one axis at the far face (1) or the middle (0.5).
        for (part, at, toward) in stuck_placements(7, 20, true) {
            let (_, min, max) = STUCK_PARTS.iter().copied().find(|s| s.0 == part).unwrap();
            let java = [at.x, -at.y, -at.z];
            let snapped = (0..3).any(|i| {
                let f = (java[i] - min[i]) / (max[i] - min[i]);
                (f - 1.0).abs() < 1e-5 || (f - 0.5).abs() < 1e-5
            });
            assert!(snapped && toward.is_finite(), "{at} {toward}");
        }
        let mesh = |stuck: crate::player::StuckInBody| {
            let mut p = Player::new(DVec3::ZERO);
            p.stuck = stuck;
            let mut out = crate::entity::model::EntityMesh::flat();
            let look = PlayerAppearance { alpha: 1.0, invisible: true, ..Default::default() };
            build_player(&p, DVec3::ZERO, DVec3::new(0.0, 1.0, -4.0), (1.0, 0.0), 0.0, look, &mut out);
            out.len()
        };
        let none = mesh(Default::default());
        let arrows = mesh(crate::player::StuckInBody { arrows: 2, ..Default::default() });
        let stingers = mesh(crate::player::StuckInBody { stingers: 2, ..Default::default() });
        assert_eq!(arrows - none, 2 * flying::ARROW_BOXES * 36, "drawn on an invisible player too");
        // `BeeStingerModel`: two crossed planes, each a box of the texture.
        assert_eq!(stingers - none, 2 * 2 * 36);
    }

    /// v1.0 R17b: Skin Customization: each part's outer layer is a box of
    /// its own, left out when its toggle is off; the cape's bit changes
    /// nothing (the skin has no cape).
    #[test]
    fn skin_customization_hides_outer_layers() {
        let p = Player::new(DVec3::ZERO);
        let mesh = |parts: ModelParts| {
            let mut out = crate::entity::model::EntityMesh::flat();
            let look = PlayerAppearance { alpha: 1.0, model_parts: parts, ..Default::default() };
            build_player(&p, DVec3::ZERO, DVec3::new(0.0, 1.0, -4.0), (1.0, 0.0), 0.0, look, &mut out);
            out.len()
        };
        let all = mesh(ModelParts::default());
        assert_eq!(all, mesh(ModelParts::ALL));
        let bare = mesh(ModelParts(ModelParts::CAPE));
        assert_eq!(bare, mesh(ModelParts(0)), "no cape to hide");
        for (bit, id, _) in ModelParts::JAVA.into_iter().skip(1) {
            let mut parts = ModelParts::ALL;
            parts.set(bit, false);
            assert_eq!(6 * (all - mesh(parts)), all - bare, "{id}");
        }
    }

    /// v1.5 Track 6 (DEF-04): the skin is drawn from its own layer, and
    /// slim arms (`PlayerModel.createMesh(true)`) are 3 pixels wide with
    /// their UV nets 14 pixels across instead of 16 (the right arm's and
    /// sleeve's from u 40 to 54, the left's from 32 to 46 and 48 to 62), on
    /// the classic arms' pivots; nothing else changes.
    #[test]
    fn slim_arms_use_javas_three_pixel_boxes_and_nets() {
        let p = Player::new(DVec3::ZERO);
        let mesh = |skin: SkinRef| {
            let mut out = crate::entity::model::EntityMesh::flat();
            let look = PlayerAppearance { alpha: 1.0, skin, ..Default::default() };
            build_player(&p, DVec3::ZERO, DVec3::new(0.0, 1.0, -4.0), (1.0, 0.0), 0.0, look, &mut out);
            out.iter().filter(|v| v.torch[1] == 1).copied().collect::<Vec<_>>()
        };
        let layer = SKIN_SLOT_LAYER + 3;
        let classic = mesh(SkinRef { layer, slim: false });
        let slim = mesh(SkinRef { layer, slim: true });
        assert_eq!(classic.len(), slim.len(), "the same boxes");
        for v in classic.iter().chain(&slim) {
            assert_eq!(u16::from_le_bytes([v.torch[2], v.torch[3]]), layer);
        }
        // The widest u of each arm net (u from `lo`, v strictly inside
        // `rows`: the hat's and left sleeve's nets touch its edges).
        let max_u = |verts: &[EntityVertex], lo: f32, rows: std::ops::Range<f32>| {
            verts
                .iter()
                .filter(|v| v.uv[0] >= lo && v.uv[0] <= lo + 16.0 && v.uv[1] > rows.start && v.uv[1] < rows.end)
                .map(|v| v.uv[0])
                .fold(0.0f32, f32::max)
        };
        for (lo, rows, net) in [(40.0, 16.0..32.0, "right arm"), (40.0, 32.0..48.0, "right sleeve")] {
            assert_eq!(max_u(&classic, lo, rows.clone()), lo + 16.0, "{net}");
            assert_eq!(max_u(&slim, lo, rows), lo + 14.0, "{net}");
        }
        // The left arm's net (32, 48) and its sleeve's (48, 48) share rows.
        let left = |verts: &[EntityVertex]| {
            verts.iter().filter(|v| v.uv[1] >= 48.0 && v.uv[0] >= 32.0).map(|v| v.uv[0]).fold(0.0f32, f32::max)
        };
        assert_eq!((left(&classic), left(&slim)), (64.0, 62.0));
        // The default skin is layer 0.
        assert!(mesh(SkinRef::default()).iter().all(|v| v.torch[2] == 0 && v.torch[3] == 0));
        // The arms' own boxes: 3 pixels wide on the classic pivots; the
        // head, body and legs are the classic model's.
        let parts = pose(&p, &PlayerAppearance { alpha: 1.0, ..Default::default() }, 0.0);
        let (right, left) = (slim_arm(parts[2], false), slim_arm(parts[3], true));
        assert_eq!((right.min[0], right.max[0], left.min[0], left.max[0]), (-2.0, 1.0, -1.0, 2.0));
        assert_eq!((right.pivot, left.pivot), (parts[2].pivot, parts[3].pivot));
        assert_eq!(left.uv, parts[3].uv);
    }

    #[test]
    fn skin_has_a_face_and_transparent_overlays() {
        let skin = skin_pixels();
        assert_eq!(skin.len(), 64 * 64 * 4);
        assert_eq!(skin[(12 * 64 + 10) * 4 + 3], 255);
        assert_eq!(skin[(12 * 64 + 42) * 4 + 3], 0);
    }
}

#[cfg(test)]
mod spear_pose_tests {
    use super::*;

    /// v1.0 round 2 R1: `SpearAnimations.thirdPersonHandUse`: the arm points
    /// 0.8 below straight ahead and 0.1 inward, then the raise (-40, +30
    /// and -20 degrees over the delay) lifts it; gliding lowers it.
    #[test]
    fn a_charging_spear_raises_the_arm_as_java_does() {
        let k = crate::weapons::spear::kinetic(crate::item::Tier::Iron);
        let [x, y, z] = spear_arm(0.0, 0.0, false, 0.0, k);
        assert!((x - (-FRAC_PI_2 + 0.8)).abs() < 1e-6 && (y + 0.1).abs() < 1e-6 && z == 0.0);
        // Raised over the delay (-40 + 30 - 20 degrees, give or take the
        // sway and lowering that may overlap the delay's end).
        let raised = spear_arm(0.0, 0.0, false, k.delay_ticks as f32, k)[0];
        assert!(raised < x - 10.0_f32.to_radians(), "{raised} {x}");
        let low = spear_arm(0.0, 0.0, true, 0.0, k)[0];
        assert!((low - (x - 0.9599311)).abs() < 1e-6);
        // The clamps: no more than 60 degrees aside or 120 up.
        let [x, y, _] = spear_arm(-3.0, 3.0, false, 0.0, k);
        assert!((y - 60.0_f32.to_radians()).abs() < 1e-5 && (x + 120.0_f32.to_radians()).abs() < 1e-5);
    }

    /// v1.3 Track 3 (UX-03c): an off-hand spear uses `SpearAnimations.thirdPersonHandUse`
    /// with `HumanoidArm.LEFT` (mirrored for a left-handed player).
    #[test]
    fn an_off_hand_spear_charges_the_off_arm() {
        let k = crate::weapons::spear::kinetic(crate::item::Tier::Iron);
        let right = spear_arm_for(true, 0.0, 0.0, false, 15.0, k);
        let left = spear_arm_for(false, 0.0, 0.0, false, 15.0, k);
        assert!((right[0] - left[0]).abs() < 1e-6, "same pitch");
        assert!((right[1] + left[1]).abs() < 1e-6, "mirrored yaw");
        assert!((right[2] + left[2]).abs() < 1e-6, "mirrored roll");

        let p = Player::new(DVec3::ZERO);
        let parts_main = pose(&p, &PlayerAppearance { aim: Aim::Spear(15.0, k), ..Default::default() }, 0.0);
        let parts_off =
            pose(&p, &PlayerAppearance { aim: Aim::Spear(15.0, k), aim_off: true, ..Default::default() }, 0.0);
        // Right arm is parts[2], left arm is parts[3].
        assert!((parts_main[2].rot.x - parts_off[3].rot.x).abs() < 1e-6, "off-hand arm pitch matches");
        assert!((parts_main[2].rot.y + parts_off[3].rot.y).abs() < 1e-6, "off-hand arm yaw mirrors");
        assert!((parts_main[2].rot.z + parts_off[3].rot.z).abs() < 1e-6, "off-hand arm roll mirrors");
    }

    /// `PlayerItemInHandLayer` holds only a spyglass to the eye
    /// (`heldOnHead`); the arm goes up for any item with its animation.
    #[test]
    fn only_a_spyglass_is_drawn_at_the_eye() {
        let stack = |item| Some(crate::inventory::Stack::new(item, 1));
        for (item, at_eye) in [(Item::SPYGLASS, true), (Item::STICK, false)] {
            let main = PlayerAppearance { aim: Aim::Spyglass, held: Some(item), ..Default::default() };
            assert_eq!((main.glass_at_eye(false), main.glass_at_eye(true)), (at_eye, false), "{item:?}");
            let off =
                PlayerAppearance { aim: Aim::Spyglass, aim_off: true, off_stack: stack(item), ..Default::default() };
            assert_eq!((off.glass_at_eye(false), off.glass_at_eye(true)), (false, at_eye), "{item:?}");
        }
    }
}
