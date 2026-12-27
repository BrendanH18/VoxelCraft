//! First-person player: Java's movement, collision and camera orientation.
//!
//! [`Player::tick`] runs one 20 Hz tick of Java 26.3's `LocalPlayer.aiStep`,
//! `LivingEntity.travel` and `Entity.move` (see [`travel`]). Velocity is
//! kept in blocks per second (Java's `deltaMovement` times 20).

pub(crate) mod fluid;
pub mod soul_speed;
pub(crate) mod travel;

pub use fluid::{FluidCell, FluidContact, fluid_at};
pub use travel::{bounciness, fall_distance_reduction, friction};

use glam::{DVec3, IVec3, Vec3};

use crate::entity::model::PlayerPose;
use crate::physics::{self, Shape};
use crate::world::World;
use crate::world::block::Block;

pub const EYE_HEIGHT: f64 = PlayerPose::STANDING_EYE;
pub const HALF_WIDTH: f64 = PlayerPose::HALF_WIDTH;
pub const HEIGHT: f64 = PlayerPose::STANDING_HEIGHT;
/// The player's `STEP_HEIGHT` attribute (0.6), widened from Java's float.
pub const STEP_HEIGHT: f64 = 0.6_f32 as f64;
pub const SHAPE: Shape = Shape::new(HALF_WIDTH, HEIGHT);

/// One tick of held controls, as Java's `ClientInput` sees them.
#[derive(Default, Clone, Copy)]
pub struct MoveInput {
    /// Forward (+) or back (-), -1..=1.
    pub forward: f64,
    /// Right (+) or left (-), -1..=1.
    pub right: f64,
    pub jump: bool,
    /// The sneak key (Java's `isShiftKeyDown`): crouch, descend while flying,
    /// sink in water, and use a block's secondary action.
    pub descend: bool,
    /// The sprint key. Sprinting itself is the latched [`Player::sprinting`].
    pub sprint: bool,
    /// Using an item that slows the player (eating, drinking, drawing a bow):
    /// Java's 0.2 input factor and no sprinting.
    pub using_item: bool,
    /// Hunger at 6 or less (survival) or blindness: Java's
    /// `isSprintingPossible` is false and any sprint stops.
    pub sprint_blocked: bool,
}

/// The camera's pitch limit in radians (89°). Java allows 90°, but the view
/// matrix needs a forward vector that is not straight up or down.
pub const PITCH_LIMIT: f32 = 1.5533;

pub struct Player {
    /// Distance-driven render animation, shared by host, controllers and CLI players.
    pub animation: crate::entity::player_model::WalkAnimation,
    /// Feet position (bottom centre of the bounding box).
    pub pos: DVec3,
    /// Blocks per second (Java's `deltaMovement` times 20).
    pub vel: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
    pub flying: bool,
    /// Creative mode: flight allowed.
    pub can_fly: bool,
    /// Spectator mode: movement ignores block collision.
    pub noclip: bool,
    /// Touching water (Java `isInWater`).
    pub in_water: bool,
    /// Java Entity.shared flag 4: sprint-swim while submerged.
    pub swimming: bool,
    /// Java's latched sprint flag (`isSprinting`).
    pub sprinting: bool,
    /// Java `LocalPlayer.crouching`: slow, with the crouching pose.
    pub crouching: bool,
    /// Collision-resolved pose (Player.updatePlayerPose).
    pub pose: PlayerPose,
    /// HumanoidModel.swimAmount, 0..1.
    pub swim_amount: f32,
    /// Previous tick's eye-in-water (Entity.wasEyeInWater).
    pub(crate) eye_was_in_water: bool,
    /// Jumped off the ground during the last tick (hunger).
    pub jumped: bool,
    /// On a ladder, vine or scaffolding (`onClimbable`): falls are broken.
    pub climbing: bool,
    /// v1.0 final F8: `LivingEntity.lastClimbablePos`, the cell `onClimbable`
    /// last found, forgotten once standing on the ground. Not saved (nor is
    /// Java's).
    pub last_climbable: Option<glam::IVec3>,
    /// Stuck in a cobweb, berry bush or powder snow (`makeStuckInBlock`): falls are broken.
    pub in_web: bool,
    /// Java HoneyBlock.entityInside reset fall distance this tick.
    pub honey_sliding: bool,
    /// Landed on honey this tick (sound and ten block particles).
    pub honey_landed: bool,
    /// v1.14 Track 8: `ServerPlayer.spawnExtraParticlesOnFall`: a mace's
    /// smash on something standing, until the landing. Not saved.
    pub smash_dust: bool,
    /// Bounced off a slime block or bed this tick (`restituteMovementAfterCollisions`).
    pub bounced: bool,
    /// The sneak key is held (Java `isShiftKeyDown`).
    pub sneaking: bool,
    /// Java powder-snow contacts (previous contact is used for climbing).
    pub in_powder_snow: bool,
    pub was_in_powder_snow: bool,
    pub leather_boots: bool,
    pub freeze_immune: bool,
    /// Java `getPercentFrozen` for the frost `ADD_VALUE` speed modifier
    /// (`LivingEntity.tryAddFrost`); zero while standing on air.
    pub frozen_fraction: f32,
    /// Status effects on movement (see [`Player::apply_effects`]).
    modifiers: Modifiers,
    /// v1.7 Track 6: `/attribute`'s changes to `movement_speed`: the base,
    /// the summed `add_value`s and `add_multiplied_base`s and the product
    /// of one plus each `add_multiplied_total` (exact, as each kind sums or
    /// multiplies in Java); `None` while unchanged.
    pub speed_attribute: Option<[f64; 4]>,
    /// v1.8 Track 6: the other attributes the body reads, where
    /// `/attribute` changed them.
    pub attrs: BodyAttributes,
    /// v1.8 Track 6: while `/spectate` watches an entity, its eye height,
    /// so the view is from its eyes (`Camera.setup` on the camera entity).
    pub spectated_eye: Option<f64>,
    /// v1.14 Track 9: the yaw and pitch a tick ago while it sees through
    /// another entity, for [`Player::view_forward`].
    pub spectated_from: Option<[f32; 2]>,
    /// v1.14 leftovers: how the player it sees through is moving and what
    /// that player uses, for the field of view.
    pub spectated_player: Option<crate::camera::SeenPlayer>,
    /// v1.14 Track 9: `Abilities.flyingSpeed`, which a spectator's mouse
    /// wheel changes until the game mode or the level does.
    pub fly_speed: f32,
    /// v1.0 Track 5: the worn boots' Soul Speed (see [`soul_speed`]).
    pub soul: soul_speed::SoulSpeed,
    /// Minecart this player is riding.
    pub vehicle: Option<u32>,
    /// v1.0 R15b (ENV-01b): `LocalPlayer.handsBusy`, set each ride tick
    /// while steering a boat with any movement key down: no attacks, block
    /// breaking or uses start, and the first-person hands go down. Not saved.
    pub hands_busy: bool,
    /// v0.16 Track B: gliding on elytra (`isFallFlying`, shared flag 7).
    pub fall_flying: bool,
    /// v1.0 round 2 R1: in a bed (`isSleeping`), set by the session; the
    /// pose becomes `SLEEPING`.
    pub sleeping: bool,
    /// v1.0 round 2 R1: `getBedOrientation`, the bed's foot-to-head facing
    /// while sleeping in a whole bed, for the camera and the model.
    pub bed_facing: Option<crate::world::block::Facing>,
    /// v1.0 round 2 R1: Riptide's spin (`isAutoSpinAttack`), set by the
    /// session; the pose becomes `SPIN_ATTACK`.
    pub spin_attack: bool,
    /// v1.0 round 2 R1: the collision boxes of the entities near this player
    /// that it collides with (`getEntityCollisions`; see
    /// `Entities::solid_boxes_for`), filled in by the game before each tick.
    pub solid_entities: Vec<(DVec3, DVec3)>,
    /// v1.1 Track 2 (PLY-02a): the blocks `checkInsideBlocks` met along this
    /// tick's movement (each cell once). Lava counts only where the box
    /// reached the fluid surface. Not saved.
    pub(crate) swept_blocks: Vec<Block>,
    /// Ticks since gliding began (`getFallFlyingTicks`); zero on foot.
    pub fall_fly_ticks: u32,
    /// `fly_into_wall` damage the last tick's glide took from a wall.
    pub kinetic_damage: f32,
    /// The last tick used the worn glider (`updateFallFlying`, every 20 ticks).
    pub glider_used: bool,
    /// `ElytraAnimationState`: the wings' x, y and z rotations a tick ago and now.
    pub elytra_rot: [[f32; 3]; 2],
    /// v1.0 Track 9: the Auto-Jump option (`autoJump`), copied in by the
    /// client that drives this player (`LocalPlayer.autoJumpEnabled`).
    pub auto_jump: bool,
    /// v1.0 round 2 R1: the Sprint Window option (`sprintWindow`), copied
    /// in by the client that drives this player: ticks to double-tap forward.
    pub sprint_window: u8,
    /// v1.0 Track 9: `Camera.eyeHeightOld` and `eyeHeight`: the camera's
    /// eye height eases halfway to the pose's each tick (sneaking).
    camera_eye: (f64, f64),
    /// The pose's eye height when the last tick began, for
    /// [`Player::camera_eye_offset`].
    eye_height_before: f64,
    /// Java movement state carried between ticks.
    motion: travel::Motion,
    /// R18: arrows and bee stingers stuck in the player
    /// (`LivingEntity.getArrowCount`, `getStingerCount`), drawn by
    /// `ArrowLayer` and `BeeStingerLayer`, and their shedding timers
    /// (`removeArrowTime`, `removeStingerTime`). Java keeps them in synced
    /// entity data, not the save, so they aren't saved.
    pub stuck: StuckInBody,
}

/// R18: what [`Player::stuck`] holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StuckInBody {
    pub arrows: i32,
    pub stingers: i32,
    /// What places them (`StuckInBodyLayer` seeds its random with the
    /// entity id): the player's id here.
    pub seed: i64,
    pub remove_arrow_time: i32,
    pub remove_stinger_time: i32,
}

impl StuckInBody {
    /// `LivingEntity.tick`'s server side: while any are stuck, one falls
    /// out every `20 × (30 − count)` ticks (the timer is set when it runs
    /// out, so the first goes after that many ticks).
    pub fn tick(&mut self) {
        fn shed(count: &mut i32, timer: &mut i32) {
            if *count > 0 {
                if *timer <= 0 {
                    *timer = 20 * (30 - *count);
                }
                *timer -= 1;
                if *timer <= 0 {
                    *count -= 1;
                }
            }
        }
        shed(&mut self.arrows, &mut self.remove_arrow_time);
        shed(&mut self.stingers, &mut self.remove_stinger_time);
    }

    /// `AbstractArrow.onHitEntity`: an arrow without Piercing that hurt.
    pub fn add_arrow(&mut self) {
        self.arrows = self.arrows.saturating_add(1);
    }

    /// `Bee.doHurtTarget`: a sting that hurt.
    pub fn add_stinger(&mut self) {
        self.stingers = self.stingers.saturating_add(1);
    }
}

/// v1.8 Track 6: an attribute `/attribute` changed, as the body needs it
/// when the game adds modifiers of its own (`AttributeInstance.calculateValue`):
/// the base, the summed `add_value`s and `add_multiplied_base`s, and the
/// product of one plus each `add_multiplied_total`. Each kind sums or
/// multiplies in Java, so the parts are exact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Changed(pub [f64; 4]);

impl Changed {
    /// The value with the game's own `add_value` modifier `own_add` in,
    /// within the attribute's range.
    pub fn value(self, own_add: f64, min: f64, max: f64) -> f64 {
        let [base, adds, multiplied_base, multiplied_total] = self.0;
        let base = base + own_add + adds;
        let value = (base + base * multiplied_base) * multiplied_total;
        if value.is_nan() { min } else { value.clamp(min, max) }
    }
}

/// v1.8 Track 6: what `/attribute` changed of the attributes the body
/// reads, set by the session ([`crate::session::PlayerSession::sync_attributes`])
/// and sent to a LAN guest for its own movement. `None` is the attribute
/// as Java ships it, which takes the code path the movement fixtures test.
///
/// Attributes the game gives no modifiers of its own hold their value;
/// the others hold their [`Changed`] parts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BodyAttributes {
    /// `SCALE`: the box and the eyes (`EntityDimensions.scale`).
    pub scale: Option<f32>,
    /// `GRAVITY`, blocks a tick each tick.
    pub gravity: Option<f64>,
    /// `JUMP_STRENGTH`, as `getJumpPower` reads it.
    pub jump_strength: Option<f32>,
    /// `STEP_HEIGHT`, as `maxUpStep` reads it.
    pub step_height: Option<f32>,
    /// `SNEAKING_SPEED`; Swift Sneak adds to it.
    pub sneaking_speed: Option<Changed>,
    /// `WATER_MOVEMENT_EFFICIENCY`; Depth Strider adds to it.
    pub water_movement_efficiency: Option<Changed>,
    /// `MOVEMENT_EFFICIENCY`; an active Soul Speed adds 1 to it.
    pub movement_efficiency: Option<Changed>,
    /// `FRICTION_MODIFIER`.
    pub friction_modifier: Option<f32>,
    /// `AIR_DRAG_MODIFIER`.
    pub air_drag_modifier: Option<f32>,
    /// `BOUNCINESS` (`getEntityBounciness`).
    pub bounciness: Option<f64>,
}

/// What status effects and equipment do to movement.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Modifiers {
    dolphins_grace: bool,
    speed_level: u32,
    slowness_level: u32,
    jump_levels: u32,
    slow_falling: bool,
    /// Levitation's amplifier (v0.15 Track D).
    levitation: Option<u8>,
    /// Weaving: cobwebs hold the player less (`WebBlock.entityInside`).
    weaving: bool,
    /// Depth strider level of the worn boots (see [`Player::wear_boots`]).
    depth_strider: u8,
    /// Swift Sneak level of the worn leggings (see
    /// [`Player::powder_snow_equipment`]).
    swift_sneak: u8,
    /// v0.16 Track B: the chest slot holds an elytra that can glide
    /// (`canGlideUsing`).
    glider: bool,
}

impl Player {
    /// Reads the worn armour every tick on every input path: leather for
    /// powder snow, the freeze, and the leggings' Swift Sneak level.
    pub fn powder_snow_equipment(&mut self, armor: &[Option<crate::inventory::Stack>; 4], ticks_frozen: u16) {
        use crate::item::{ArmorMaterial, ArmorPiece};
        self.modifiers.swift_sneak = crate::enchant::armor_level(armor, crate::enchant::Enchantment::SwiftSneak);
        // v1.0 Track 5: Soul Speed's `slots` are the feet only.
        self.soul.set_level(armor[3].map_or(0, |s| s.enchants.level(crate::enchant::Enchantment::SoulSpeed)));
        self.modifiers.glider = crate::content::elytra::worn_glider(armor).is_some();
        self.leather_boots =
            armor[3].is_some_and(|s| s.item.as_armor() == Some((ArmorPiece::Boots, ArmorMaterial::Leather)));
        self.freeze_immune =
            armor.iter().flatten().any(|s| s.item.as_armor().is_some_and(|(_, m)| m == ArmorMaterial::Leather));
        self.frozen_fraction = f32::from(ticks_frozen.min(140)) / 140.0;
    }
    pub fn collision_context(&self) -> crate::physics::CollisionContext {
        crate::physics::CollisionContext {
            feet_y: self.pos.y,
            descending: self.sneaking,
            fall_distance: self.motion.fall_distance,
            leather_boots: self.leather_boots,
            falling_block: false,
        }
    }
    pub fn new(pos: DVec3) -> Self {
        Self {
            animation: Default::default(),
            pos,
            vel: DVec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            on_ground: false,
            flying: false,
            can_fly: false,
            noclip: false,
            in_water: false,
            swimming: false,
            sprinting: false,
            crouching: false,
            pose: PlayerPose::Standing,
            swim_amount: 0.0,
            eye_was_in_water: false,
            jumped: false,
            climbing: false,
            last_climbable: None,
            in_web: false,
            honey_sliding: false,
            honey_landed: false,
            smash_dust: false,
            bounced: false,
            sneaking: false,
            in_powder_snow: false,
            was_in_powder_snow: false,
            leather_boots: false,
            freeze_immune: false,
            frozen_fraction: 0.0,
            modifiers: Modifiers::default(),
            speed_attribute: None,
            attrs: BodyAttributes::default(),
            spectated_eye: None,
            spectated_from: None,
            spectated_player: None,
            fly_speed: crate::spectating::FLY_SPEED,
            soul: Default::default(),
            vehicle: None,
            hands_busy: false,
            fall_flying: false,
            fall_fly_ticks: 0,
            kinetic_damage: 0.0,
            glider_used: false,
            elytra_rot: [ELYTRA_REST; 2],
            auto_jump: false,
            sprint_window: 7,
            sleeping: false,
            bed_facing: None,
            spin_attack: false,
            solid_entities: Vec::new(),
            swept_blocks: Vec::new(),
            camera_eye: (EYE_HEIGHT, EYE_HEIGHT),
            eye_height_before: EYE_HEIGHT,
            motion: Default::default(),
            stuck: StuckInBody::default(),
        }
    }

    /// v1.0 Track 9: takes a pending auto-jump (`autoJumpTime`), for a
    /// client that sends it as a jump press instead.
    pub fn take_auto_jump(&mut self) -> bool {
        std::mem::take(&mut self.motion.auto_jump_time) > 0
    }

    /// v1.0 Track 9: `Camera.tick`'s eye-height easing, run as a client tick
    /// begins.
    pub(crate) fn tick_camera_eye(&mut self) {
        let height = self.eye_height();
        self.eye_height_before = height;
        self.camera_eye.0 = self.camera_eye.1;
        self.camera_eye.1 += (height - self.camera_eye.1) * 0.5_f32 as f64;
    }

    /// v1.14 Track 9: a client tick of a LAN guest who sees through another,
    /// whose body its host moves: only the view eases on.
    pub fn tick_view(&mut self) {
        self.tick_camera_eye();
    }

    /// v1.14 Track 9: carries on the easing of `before`, the same player as
    /// its host last told of it.
    pub fn keep_view(&mut self, before: &Player) {
        self.camera_eye = before.camera_eye;
        self.eye_height_before = before.eye_height_before;
    }

    /// What to add to the interpolated eye ([`crate::simulation::interpolated_eye`])
    /// for the camera's eased eye height (`Camera.alignWithEntity`).
    pub fn camera_eye_offset(&self, alpha: f32) -> f64 {
        let alpha = f64::from(alpha.clamp(0.0, 1.0));
        let eased = self.camera_eye.0 + (self.camera_eye.1 - self.camera_eye.0) * alpha;
        let pose = self.eye_height_before + (self.eye_height() - self.eye_height_before) * alpha;
        eased - pose
    }

    pub fn collision_shape(&self) -> Shape {
        self.shape_in(self.pose)
    }

    /// `LivingEntity.getDimensions(pose)`'s box: the pose's, times the
    /// `SCALE` attribute (v1.8 Track 6) except asleep, whose dimensions
    /// are fixed. Java scales the float sizes (`EntityDimensions.scale`)
    /// and halves the float width (`makeBoundingBox`).
    pub fn shape_in(&self, pose: PlayerPose) -> Shape {
        match self.attrs.scale {
            Some(scale) if pose != PlayerPose::Sleeping => {
                let width = pose.half_width() as f32 * 2.0 * scale;
                Shape::new(f64::from(width / 2.0), f64::from(pose.height() as f32 * scale))
            }
            _ => pose.shape(),
        }
    }

    /// `getEyeHeight(pose)`, with the `SCALE` attribute.
    pub fn eye_height_in(&self, pose: PlayerPose) -> f64 {
        match self.attrs.scale {
            Some(scale) if pose != PlayerPose::Sleeping => f64::from(pose.eye_height() as f32 * scale),
            _ => pose.eye_height(),
        }
    }

    /// `getEyeHeight()` in the current pose.
    pub fn eye_height(&self) -> f64 {
        if let Some(eye) = self.spectated_eye {
            return eye;
        }
        self.eye_height_in(self.pose)
    }

    /// `LivingEntity.getScale`.
    pub fn scale(&self) -> f32 {
        self.attrs.scale.unwrap_or(1.0)
    }

    pub fn eye(&self) -> DVec3 {
        self.pos + DVec3::Y * self.eye_height()
    }

    /// v0.16 Track H: a geyser's lift (`PotentSulfurBlockEntity.LAUNCH_ENTITY_TICKER`):
    /// `checkFallDistanceAccumulation`, then 0.2 a tick up unless flying or
    /// already rising at `limit` (blocks a tick) or faster.
    pub fn geyser_launch(&mut self, limit: f64) {
        let dy = self.vel.y / 20.0;
        if dy > -0.5 && self.motion.fall_distance > 1.0 {
            self.motion.fall_distance = 1.0;
        }
        if !self.flying && dy < limit {
            self.vel.y += f64::from(crate::world::potent_sulfur::LAUNCH_FORCE) * 20.0;
        }
    }

    pub fn forward(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(cy * cp, sp, sy * cp)
    }

    /// v1.14 Track 9: where the view looks `alpha` into a tick: the
    /// player's own look, which turns with the mouse, or that of the entity
    /// it sees through, which turns once a tick (`Entity.getViewYRot`).
    pub fn view_forward(&self, alpha: f32) -> Vec3 {
        use std::f32::consts::{PI, TAU};
        let Some([yaw, pitch]) = self.spectated_from else { return self.forward() };
        let turn = (self.yaw - yaw + PI).rem_euclid(TAU) - PI;
        let ((sy, cy), (sp, cp)) = ((yaw + turn * alpha).sin_cos(), (pitch + (self.pitch - pitch) * alpha).sin_cos());
        Vec3::new(cy * cp, sp, sy * cp)
    }

    pub fn look(&mut self, dx: f32, dy: f32) {
        self.yaw = (self.yaw + dx).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch - dy).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// Track the source of damage for Java's directional camera tilt.
    pub fn hurt_from(&mut self, push: DVec3) {
        if push.with_y(0.0).length_squared() > 1e-8 {
            self.animation.hurt_direction = (-push.z).atan2(-push.x) as f32 - self.yaw + std::f32::consts::FRAC_PI_2;
        }
    }

    /// Java's `isEyeInFluid(WATER)`: the eye is below the water surface in
    /// its cell (`getHeightForCamera`).
    pub fn head_in_water<W: physics::BlockSource + ?Sized>(&self, world: &W) -> bool {
        Self::eye_in_water(world, self.eye())
    }

    /// The same for an eye at `eye`.
    pub(crate) fn eye_in_water<W: physics::BlockSource + ?Sized>(world: &W, eye: DVec3) -> bool {
        let p = eye.floor().as_ivec3();
        world.block(p).and_then(fluid_at).is_some_and(|c| {
            c.fluid == crate::world::block::Fluid::Water
                && eye.y <= p.y as f64 + fluid::camera_height(world, p, c) as f64
        })
    }

    /// The eye is inside a bubble column, where `LivingEntity.baseTick` spends
    /// no air and refills it.
    pub fn eye_in_bubble_column<W: physics::BlockSource + ?Sized>(&self, world: &W) -> bool {
        world.block(self.eye().floor().as_ivec3()).is_some_and(crate::world::bubble::is_column)
    }

    /// Lava touching the body now or during this move (`LavaFluid.entityInside`).
    pub fn in_lava<W: physics::BlockSource + ?Sized>(&self, world: &W) -> bool {
        if self.noclip {
            return false;
        }
        let (min, max) = self.collision_shape().aabb(self.pos);
        self.swept_blocks.iter().any(|b| b.is_lava())
            || crate::world::hazards::inside_cells(min, max).any(|p| {
                world.block(p).is_some_and(|b| b.is_lava() && fluid::hits_lava(world, p, b, min, max, DVec3::ZERO))
            })
    }

    /// Fire in the box, or met on the way this tick (v1.1 Track 2:
    /// `BaseFireBlock.entityInside` through the swept `checkInsideBlocks`).
    pub fn in_fire(&self, world: &World) -> bool {
        self.swept_blocks.iter().any(|b| b.is_fire())
            || physics::touches_block(world, self.pos, self.collision_shape(), Block::is_fire)
    }

    pub fn in_soul_fire(&self, world: &World) -> bool {
        let soul = |b: Block| b == crate::world::nether_biome_blocks::SOUL_FIRE;
        self.swept_blocks.iter().any(|&b| soul(b))
            || physics::touches_block(world, self.pos, self.collision_shape(), soul)
    }

    pub fn intersects_block(&self, b: IVec3) -> bool {
        let bmin = b.as_dvec3();
        self.intersects_box(bmin, bmin + DVec3::ONE)
    }

    /// Whether the player's collision box overlaps the world box `bmin..bmax`.
    pub fn intersects_box(&self, bmin: DVec3, bmax: DVec3) -> bool {
        let (min, max) = self.collision_shape().aabb(self.pos);
        min.cmplt(bmax).all() && max.cmpgt(bmin).all()
    }

    /// Takes on the movement effects of Speed, Slowness, Jump Boost,
    /// Slow Falling, Levitation, Weaving and Dolphin's Grace; call before
    /// each tick.
    pub fn apply_effects(&mut self, effects: &crate::simulation::effects::Effects) {
        use crate::simulation::effects::Effect;
        let (speed_level, slowness_level) = effects.movement_speed_levels();
        self.modifiers = Modifiers {
            speed_level,
            slowness_level,
            dolphins_grace: effects.has(Effect::DolphinsGrace),
            jump_levels: effects.jump_boost(),
            slow_falling: effects.has(Effect::SlowFalling),
            levitation: effects.levitation(),
            weaving: effects.has(Effect::Weaving),
            depth_strider: self.modifiers.depth_strider,
            swift_sneak: self.modifiers.swift_sneak,
            glider: self.modifiers.glider,
        };
    }

    /// Java's `SNEAKING_SPEED` attribute: 0.3, plus Swift Sneak's 0.15 per
    /// level (`add_value`), clamped to the attribute's 0..=1.
    pub fn sneaking_speed(&self) -> f32 {
        match self.attrs.sneaking_speed {
            None => (0.3 + 0.15 * f32::from(self.modifiers.swift_sneak)).clamp(0.0, 1.0),
            // v1.8 Track 6: `/attribute`'s base and modifiers, with Swift
            // Sneak's own (`perLevel(0.15F)`, a float widened).
            Some(c) => c.value(f64::from(0.15_f32 * f32::from(self.modifiers.swift_sneak)), 0.0, 1.0) as f32,
        }
    }

    /// Depth Strider on the worn boots: Java's water movement efficiency of
    /// a third per level, halved off the ground.
    pub fn wear_boots(&mut self, depth_strider: u8) {
        self.modifiers.depth_strider = depth_strider.min(3);
    }

    /// Java's `MOVEMENT_SPEED` attribute: 0.1, with sprinting, Speed and
    /// Slowness, and the `add_value` modifiers of powder snow's frost and an
    /// active Soul Speed.
    pub fn movement_speed(&self) -> f32 {
        let add = -0.05 * self.frozen_fraction + self.soul.speed_add();
        let (speed, slowness) = (self.modifiers.speed_level, self.modifiers.slowness_level);
        match self.speed_attribute {
            None => crate::knockback::movement_speed_with(speed, slowness, self.sprinting, add),
            Some(changed) => crate::knockback::movement_speed_changed(speed, slowness, self.sprinting, add, changed),
        }
    }

    /// Into another level, where the client has a new `LocalPlayer` and
    /// `ServerPlayer.teleport` sends it the server's `Abilities`: no wheel
    /// ever changed that one's flying speed.
    pub fn enter_level(&mut self) {
        self.fly_speed = crate::spectating::FLY_SPEED;
    }

    /// `AbstractClientPlayer.getFieldOfViewModifier` before what is held is
    /// asked ([`crate::camera::fov_target`]): flying widens the view by a
    /// tenth, and speed by half its gain over walking.
    pub fn speed_fov(&self) -> f32 {
        // v1.14 Track 9: `Camera.tickFov` asks the camera's entity. A mob
        // has no modifier, and nobody is told that another player flies.
        let (speed, flying) = match (self.spectated_eye, self.spectated_player) {
            (None, _) => (self.movement_speed(), self.flying),
            (Some(_), Some(seen)) => (seen.speed, false),
            (Some(_), None) => return 1.0,
        };
        let modifier = if flying { 1.1 } else { 1.0 } * (speed / 0.1 + 1.0) / 2.0;
        if modifier.is_finite() { modifier } else { 1.0 }
    }

    /// Blocks per tick a rider pushes a slow cart (Java's 0.1 of the walk wish).
    pub fn ride_push(&self, input: MoveInput) -> DVec3 {
        let yaw = self.yaw as f64;
        let fwd = DVec3::new(yaw.cos(), 0.0, yaw.sin());
        let right = DVec3::new(-yaw.sin(), 0.0, yaw.cos());
        let mut wish = fwd * input.forward + right * input.right;
        if wish.length_squared() > 1.0 {
            wish = wish.normalize();
        }
        wish * 0.22
    }

    /// The Java state a tick carries to the next (jump delay, sprint
    /// double-tap window, last tick's sneak and forward keys), for a LAN
    /// client to replay inputs from the host's acknowledged tick.
    pub fn carried_motion(&self) -> [u8; 4] {
        let m = &self.motion;
        [m.no_jump_delay, m.sprint_trigger_time, m.was_shift as u8, m.had_forward as u8]
    }

    /// The cobweb, berry bush or powder snow slow-down the next move takes
    /// (Java's `stuckSpeedMultiplier`), carried like [`Player::carried_motion`].
    pub fn carried_stuck(&self) -> DVec3 {
        self.motion.stuck
    }

    /// Restores [`Player::carried_stuck`].
    pub fn restore_carried_stuck(&mut self, stuck: DVec3) {
        self.motion.stuck = stuck.clamp(DVec3::ZERO, DVec3::splat(2.0));
    }

    /// Restores [`Player::carried_motion`].
    pub fn restore_carried_motion(&mut self, carried: [u8; 4]) {
        let m = &mut self.motion;
        (m.no_jump_delay, m.sprint_trigger_time) = (carried[0].min(10), carried[1].min(7));
        (m.was_shift, m.had_forward) = (carried[2] != 0, carried[3] != 0);
    }

    /// Whether the last tick began touching lava (`Entity.baseTick`'s fluid
    /// contact, before the move).
    pub fn lava_before_move(&self) -> bool {
        self.motion.fluid.in_lava()
    }

    /// A riding player skips [`Player::tick`] but still runs Java's
    /// `baseTick` and block effects: refresh powder snow contact so it
    /// doesn't stay frozen on (or off) while the vehicle moves.
    pub fn refresh_riding_contact<W: physics::BlockSource + ?Sized>(&mut self, world: &W) {
        self.was_in_powder_snow = self.in_powder_snow;
        self.in_powder_snow = physics::touches_block(world, self.pos, self.collision_shape(), |b| {
            b == crate::world::scaffolding::POWDER_SNOW
        });
    }

    /// Whether a horizontal collision stopped the last tick's movement.
    pub fn horizontal_collision(&self) -> bool {
        self.motion.horizontal_collision
    }

    /// v0.16 Track B: Java's yaw and pitch in degrees (`getYRot`, `getXRot`:
    /// pitch down positive).
    pub fn java_rotation(&self) -> (f32, f32) {
        (crate::knockback::java_yaw_degrees(self.yaw), -self.pitch.to_degrees())
    }

    /// `Entity.getLookAngle`.
    pub fn look_angle(&self) -> DVec3 {
        let (yaw, pitch) = self.java_rotation();
        crate::content::elytra::look_angle(yaw, pitch)
    }

    /// `LivingEntity.canGlide` and `Player.canGlide`: in the air, not
    /// riding, not levitating, not creative-flying, with a usable elytra.
    pub fn can_glide(&self) -> bool {
        !self.on_ground
            && self.vehicle.is_none()
            && self.modifiers.levitation.is_none()
            && !self.flying
            && self.modifiers.glider
    }

    /// `FireworkRocketEntity.tick` for a rocket this gliding player holds.
    pub fn rocket_boost(&mut self) {
        if self.fall_flying {
            let movement = crate::content::elytra::rocket_boost(self.vel / 20.0, self.look_angle());
            self.vel = movement * 20.0;
        }
    }

    /// `ElytraAnimationState.getRot*` between the last two ticks.
    pub fn elytra_rotation(&self, alpha: f32) -> [f32; 3] {
        let [old, now] = self.elytra_rot;
        std::array::from_fn(|i| old[i] + (now[i] - old[i]) * alpha.clamp(0.0, 1.0))
    }

    /// v1.14: `RemotePlayer.tick`, on a LAN guest, for another player whose
    /// snapshot moved it by `moved`: its host sent the pose
    /// (`updatePlayerPose` does nothing), and the legs, the turn of the body,
    /// the wings and the swim follow here.
    pub fn tick_replica(&mut self, moved: DVec3, alive: bool) {
        self.crouching = self.pose == PlayerPose::Crouching;
        self.tick_elytra_animation(moved);
        self.animation.update(
            moved.with_y(0.0).length() as f32,
            (1.0 / crate::knockback::TICK_RATE) as f32,
            self.yaw,
            false,
        );
        if self.vehicle.is_some() || !alive {
            self.animation.stop();
        }
        self.tick_swim_amount();
    }

    /// `LivingEntity.updateSwimAmount`. `isVisuallySwimming` is false while
    /// gliding in the low pose.
    fn tick_swim_amount(&mut self) {
        self.swim_amount = if self.pose.visually_swimming() && !self.fall_flying {
            (self.swim_amount + 0.09).min(1.0)
        } else {
            (self.swim_amount - 0.09).max(0.0)
        };
    }

    /// `ElytraAnimationState.tick`: the wings ease toward spread (gliding,
    /// wider the less steep the dive), tucked (crouching) or folded.
    fn tick_elytra_animation(&mut self, movement: DVec3) {
        use std::f32::consts::PI;
        let target = if self.fall_flying {
            let ratio = if movement.y < 0.0 { 1.0 - (-movement.normalize_or_zero().y).powf(1.5) as f32 } else { 1.0 };
            [PI / 12.0 + (PI / 9.0 - PI / 12.0) * ratio, 0.0, -PI / 12.0 + (-PI / 2.0 + PI / 12.0) * ratio]
        } else if self.crouching {
            [PI * 2.0 / 9.0, 0.087_266_46, -PI / 4.0]
        } else {
            ELYTRA_REST
        };
        let now = self.elytra_rot[1];
        self.elytra_rot = [now, std::array::from_fn(|i| now[i] + (target[i] - now[i]) * 0.3)];
    }
}

/// `ElytraAnimationState`'s folded wings: x, y and z rotations.
pub const ELYTRA_REST: [f32; 3] = [std::f32::consts::PI / 12.0, 0.0, -std::f32::consts::PI / 12.0];
