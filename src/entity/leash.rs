//! Java 1.21 player leads and fence knots. Anchors use stable profile ids.
use super::{Ctx, Entities, Mob, MobKind, MobWorld, PlayerId, Rng, targets::Key};
use crate::world::vibration::{EventSource, GameEvent};
use crate::{
    inventory::{Stack, StackName},
    item::Item,
    world::block::{Block, Shaped},
};
use glam::{DVec3, IVec3};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leash {
    Player(PlayerId),
    Fence(IVec3),
    /// A mob, by [`Mob::uid`]. A sneaking player can tie both mobs and
    /// boats to an adult leashable mob.
    Mob(u32),
    /// R11b: a boat, by its cart id (`Entity.interact` ties led mobs and
    /// boats to any leashable entity, boats included). Saved as `boat`.
    Boat(u32),
}

/// R11b: `Entity.getRopeHoldPosition`'s height on a boat holder
/// (`eyeHeight * 0.7`, the boat's eye height 0.5625).
pub const BOAT_ROPE_HOLD: f64 = 0.5625 * 0.7;

/// `Leashable.LEASH_TOO_FAR_DIST`: a lead longer than this snaps.
pub const SNAP_DISTANCE: f64 = 12.0;
/// `LEASH_ELASTIC_DIST`: the spring's slack.
pub const ELASTIC_DISTANCE: f64 = 6.0;
/// `AXIS_SPECIFIC_ELASTICITY`.
const AXIS_ELASTICITY: DVec3 = DVec3::new(0.8, 0.2, 0.8);
/// `checkElasticInteractions`: the share of the relative velocity added.
const RELATIVE_VELOCITY: f64 = 0.11;
/// `TORSIONAL_ELASTICITY`.
const TORSION: f64 = 10.0;
/// `restoreLeashFromSave`: ticks a holder may stay missing before the lead drops.
pub const MISSING_HOLDER_TICKS: u16 = 100;
/// `Leashable.leashableInArea`: the cube searched around a holder.
const AREA: f64 = 16.0;
/// R11: `BlockAttachedEntity.tick`'s `checkInterval`: a knot checks that its
/// fence still stands (`survives`) once in 101 ticks.
pub const KNOT_CHECK_INTERVAL: u8 = 100;

/// R11: the lead sounds (`SoundEvents.LEAD_TIED`, `LEAD_UNTIED`,
/// `LEAD_BREAK` and `SHEARS_SNIP` as leads are sheared off), at volume and
/// pitch 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cue {
    Tied,
    Untied,
    Break,
    ShearsSnip,
}

impl Cue {
    pub const ALL: [Cue; 4] = [Cue::Tied, Cue::Untied, Cue::Break, Cue::ShearsSnip];

    /// The Java sound event.
    pub fn key(self) -> &'static str {
        match self {
            Cue::Tied => "item.lead.tied",
            Cue::Untied => "item.lead.untied",
            Cue::Break => "item.lead.break",
            Cue::ShearsSnip => "item.shears.snip",
        }
    }
}

/// `LeashFenceKnotEntity`: its position is 0.375 above the fence's base,
/// and its box (`EntityType.LEASH_KNOT`) is 0.375 wide and 0.5 tall.
pub const KNOT_Y: f64 = 0.375;
const KNOT_WIDTH: f64 = 0.375;
const KNOT_HEIGHT: f64 = 0.5;

impl MobKind {
    /// The kinds Java's `canBeLeashed` can allow: every non-`Enemy` mob
    /// except ambient and water animals (bats, fish, tadpoles), pandas,
    /// turtles and villagers, plus the hostile mobs that override it
    /// (hoglins, zoglins, zombie horses, zombie nautiluses, camel husks and
    /// sulfur cubes). [`Mob::can_be_leashed`] adds the per-mob conditions.
    pub fn leashable(self) -> bool {
        matches!(
            self,
            Self::Allay
                | Self::CopperGolem
                | Self::Cow
                | Self::Mooshroom
                | Self::Frog
                | Self::PolarBear
                | Self::Sniffer
                | Self::Armadillo
                | Self::Ocelot
                | Self::Sheep
                | Self::Pig
                | Self::Chicken
                | Self::Cat
                | Self::Wolf
                | Self::Fox
                | Self::Parrot
                | Self::Rabbit
                | Self::Goat
                | Self::Bee
                | Self::Hoglin
                | Self::Zoglin
                | Self::Strider
                | Self::TraderLlama
                | Self::Horse
                | Self::Donkey
                | Self::Mule
                | Self::Llama
                | Self::Camel
                | Self::CamelHusk
                | Self::SkeletonHorse
                | Self::ZombieHorse
                | Self::IronGolem
                | Self::SnowGolem
                | Self::Dolphin
                | Self::Squid
                | Self::GlowSquid
                | Self::Axolotl
                | Self::HappyGhast
                | Self::Nautilus
                | Self::ZombieNautilus
                | Self::SulfurCube
        )
    }
}

impl Mob {
    /// Java 26.3 `canBeLeashed`: the kind, and an angry wolf, an angry
    /// nautilus, a sulfur cube without a block, or a camel husk, zombie
    /// horse or zombie nautilus carrying a mob (`isMobControlled`, from
    /// [`Entities::mob_controlled`]) refuse.
    pub fn can_be_leashed(&self, mob_controlled: bool) -> bool {
        self.kind.leashable()
            && match self.kind {
                MobKind::Wolf => self.angry_player.is_none(),
                MobKind::Nautilus => self.nautilus.as_ref().is_none_or(|s| s.anger.is_none()),
                MobKind::ZombieNautilus => self.nautilus.as_ref().is_none_or(|s| s.anger.is_none()) && !mob_controlled,
                MobKind::ZombieHorse => self.mount.as_ref().is_some_and(|s| s.tame) || !mob_controlled,
                MobKind::CamelHusk => !mob_controlled,
                MobKind::SulfurCube => self.sulfur_body().is_some(),
                _ => true,
            }
    }

    /// v1.14 Track 19: `AbstractVillager.getRopeHoldPosition`.
    pub(super) fn villager_hand(&self) -> DVec3 {
        let hold = DVec3::new(0.0, self.shape().height - 1.0, 0.2);
        self.pos + facing(hold, f64::from(self.body_yaw) - std::f64::consts::FRAC_PI_2)
    }

    /// The centre of its box, where `leashDistanceTo` measures from.
    pub fn box_center(&self) -> DVec3 {
        self.pos + DVec3::Y * (self.shape().height * 0.5)
    }

    /// `leashSnapDistance` and `leashElasticDistance` (happy ghasts 16 and 10).
    fn leash_distances(&self) -> (f64, f64) {
        if self.kind == MobKind::HappyGhast { (16.0, 10.0) } else { (SNAP_DISTANCE, ELASTIC_DISTANCE) }
    }

    /// `supportQuadLeash`: horses, donkeys, mules, camels, skeleton and
    /// zombie horses and sniffers (llamas opt out).
    fn quad_leash(&self) -> bool {
        matches!(
            self.kind,
            MobKind::Horse
                | MobKind::Donkey
                | MobKind::Mule
                | MobKind::Camel
                | MobKind::CamelHusk
                | MobKind::SkeletonHorse
                | MobKind::ZombieHorse
                | MobKind::Sniffer
        )
    }

    /// Java's `yRot` in radians from the mob's yaw (`yaw_dir` faces
    /// `(cos, 0, sin)`; Java's facing is `(-sin yRot, 0, cos yRot)`).
    fn java_yaw(&self) -> f64 {
        f64::from(self.yaw) - std::f64::consts::FRAC_PI_2
    }
}

/// The far end of a lead this tick.
#[derive(Clone, Copy, Debug)]
pub struct Holder {
    /// `position()` (feet).
    pub pos: DVec3,
    pub width: f64,
    pub height: f64,
    /// Java `yRot` in radians.
    pub yaw: f64,
    /// `getKnownMovement`, blocks per tick.
    pub movement: DVec3,
    /// `supportQuadLeashAsHolder` (happy ghasts).
    pub quad: bool,
    /// Where the rope is drawn to.
    pub rope: DVec3,
}

/// v1.14 Track 19: what drawing a lead takes besides where it ends: where
/// it ended a tick ago, for a holder on the move, and what
/// [`super::Entities::settle`] finds for each view: the sky and block light
/// there, the holder as it is drawn and a happy ghast's four ropes. Never
/// saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RopeEnd {
    was: Option<DVec3>,
    pub light: (f32, f32),
    held: Option<DVec3>,
    pub quad: Option<Box<hold::Quad>>,
}

impl RopeEnd {
    /// The rope runs to `end` from now on; it ran to `before`.
    pub fn moved(&mut self, before: Option<DVec3>, end: DVec3) {
        // Tied to something else, it is there at once.
        self.was = before.filter(|b| b.distance_squared(end) < 4.0);
    }

    /// Where a view draws it.
    fn drawn(&mut self, held: Option<DVec3>, quad: Option<hold::Quad>, light: (f32, f32)) {
        (self.held, self.light, self.quad) = (held, light, quad.map(Box::new));
    }

    /// Where it ends `alpha` of the way through the tick, `now` at its end.
    pub fn at(&self, now: DVec3, alpha: f64) -> DVec3 {
        self.held.unwrap_or_else(|| self.was.map_or(now, |was| was.lerp(now, alpha)))
    }
}

/// `Vec3.yRot(-yRot)` of Java's yaw in radians: `v` in the space of
/// something facing that way, z ahead and x to its left.
fn facing(v: DVec3, yaw: f64) -> DVec3 {
    let (sin, cos) = yaw.sin_cos();
    DVec3::new(v.x * cos - v.z * sin, v.y, v.x * sin + v.z * cos)
}

impl Holder {
    pub fn center(&self) -> DVec3 {
        self.pos + DVec3::Y * (self.height * 0.5)
    }

    /// A fence knot at `p` (`LeashFenceKnotEntity`).
    pub fn knot(p: IVec3) -> Self {
        let pos = p.as_dvec3() + DVec3::new(0.5, KNOT_Y, 0.5);
        Holder {
            pos,
            width: KNOT_WIDTH,
            height: KNOT_HEIGHT,
            yaw: 0.0,
            movement: DVec3::ZERO,
            quad: false,
            rope: pos + DVec3::Y * 0.2,
        }
    }
}

/// What the leashed thing is, for the spring.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub pos: DVec3,
    pub width: f64,
    pub height: f64,
    pub yaw: f64,
    /// Blocks per tick.
    pub movement: DVec3,
    pub quad: bool,
    pub elastic: f64,
}

/// `Leashable.checkElasticInteractions`: the change in motion (blocks per
/// tick) and in angular momentum from a taut lead, or `None` when every
/// attachment point is within the slack. A quad connection (a happy ghast
/// holding a horse or a boat) uses four shared corners at a quarter each.
pub fn elastic_pull(body: &Body, holder: &Holder) -> Option<(DVec3, f64)> {
    const ONE: [DVec3; 1] = [DVec3::new(0.0, 0.5, 0.5)];
    const HOLDER_ONE: [DVec3; 1] = [DVec3::new(0.0, 0.5, 0.0)];
    const QUAD: [DVec3; 4] = [
        DVec3::new(-0.5, 0.5, 0.5),
        DVec3::new(-0.5, 0.5, -0.5),
        DVec3::new(0.5, 0.5, -0.5),
        DVec3::new(0.5, 0.5, 0.5),
    ];
    let quad = body.quad && holder.quad;
    let (own, theirs): (&[DVec3], &[DVec3]) = if quad { (&QUAD, &QUAD) } else { (&ONE, &HOLDER_ONE) };
    // `Vec3.yRot(-yRot)`.
    let rot = |v: DVec3, yaw: f64| {
        let (s, c) = (-yaw).sin_cos();
        DVec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s)
    };
    let mut force = DVec3::ZERO;
    let mut torque = 0.0;
    let mut any = false;
    for (a, b) in own.iter().zip(theirs) {
        let lever = rot(*a * DVec3::new(body.width, body.height, body.width), body.yaw);
        let at = body.pos + lever;
        let pivot = holder.pos + rot(*b * DVec3::new(holder.width, holder.height, holder.width), holder.yaw);
        // `computeDampenedSpringInteraction`.
        let distance = at.distance(pivot);
        if distance < body.elastic {
            continue;
        }
        let mut displacement = (pivot - at).normalize_or_zero() * (distance - body.elastic);
        torque += lever.z * displacement.x - lever.x * displacement.z;
        if body.movement.dot(displacement) >= 0.0 {
            displacement *= f64::from(0.3_f32);
        }
        force += displacement;
        any = true;
    }
    if !any {
        return None;
    }
    let scale = if quad { 0.25 } else { 1.0 };
    let (force, torque) = (force * scale, torque * scale);
    let pull = force * AXIS_ELASTICITY + (holder.movement - body.movement) * RELATIVE_VELOCITY;
    Some((pull, TORSION * torque))
}

/// `Player.getRopeHoldPosition` before it is turned with the player, for a
/// right-handed one `height` tall on its feet: beside the hip.
pub(super) fn hand(height: f64) -> DVec3 {
    let crouching = height < 1.7;
    DVec3::new(-0.22, height - 1.0, if crouching { -0.2 } else { 0.07 })
}

/// Whether a block takes a lead knot (`#fences`).
pub fn fence(b: Block) -> bool {
    matches!(b.shaped(), Some(Shaped::Fence))
}

impl Entities {
    /// The holder at the far end of `leash`, `Err(true)` when it is gone
    /// for good (dead, spectating or a broken fence), `Err(false)` when it
    /// is only missing (unloaded or not yet back).
    pub(super) fn leash_holder<W: MobWorld + ?Sized>(&self, leash: Leash, w: &W, ctx: &Ctx) -> Result<Holder, bool> {
        match leash {
            Leash::Player(id) => {
                let t = ctx.players.iter().find(|t| t.id == id).ok_or(false)?;
                // `canInteractWithLevel`.
                if !t.alive || t.spectator {
                    return Err(true);
                }
                Ok(Holder {
                    pos: t.pos,
                    width: t.shape.half_width * 2.0,
                    height: t.shape.height,
                    yaw: (-t.look.x).atan2(t.look.z),
                    movement: t.vel / 20.0,
                    quad: false,
                    rope: t.pos + facing(hand(t.shape.height), (-t.look.x).atan2(t.look.z)),
                })
            }
            // R11: the knot stays until its own check finds the fence gone
            // (`tick_knots`), as the entity does.
            Leash::Fence(p) => {
                if !w.loaded(p) {
                    return Err(false);
                }
                Ok(Holder::knot(p))
            }
            Leash::Boat(id) => {
                let c = self.minecarts.iter().find(|c| c.id == id && c.kind.boat().is_some()).ok_or(false)?;
                let shape = c.shape();
                Ok(Holder {
                    pos: c.pos,
                    width: shape.half_width * 2.0,
                    height: shape.height,
                    yaw: f64::from(c.yaw) - std::f64::consts::FRAC_PI_2,
                    movement: c.vel,
                    quad: false,
                    rope: c.pos + DVec3::Y * BOAT_ROPE_HOLD,
                })
            }
            Leash::Mob(uid) => {
                let m = self.mobs.iter().find(|m| m.uid == uid).ok_or(false)?;
                if !m.alive() {
                    return Err(true);
                }
                Ok(Holder {
                    pos: m.pos,
                    width: m.shape().half_width * 2.0,
                    height: m.shape().height,
                    yaw: m.java_yaw(),
                    movement: m.vel / 20.0,
                    quad: m.kind == MobKind::HappyGhast,
                    // `Entity.getRopeHoldPosition`.
                    rope: m.pos + (m.look_eye() - m.pos) * 0.7,
                })
            }
        }
    }

    /// `Leashable.dropLeash`: the lead comes off and, with entity drops on
    /// and `drop` set, falls as an item where the mob is.
    pub(in crate::entity) fn drop_leash(&mut self, index: usize, drop: bool) {
        let m = &mut self.mobs[index];
        if m.leash.take().is_none() {
            // v1.14 Track 5: or a merchant's, off its llama.
            self.take_from_trader(index);
            return;
        }
        m.leash_pos = None;
        m.leash_wait = 0;
        m.leash_spin = 0.0;
        let pos = m.pos;
        if drop && self.entity_drops {
            self.scatter(Stack::new(Item::LEAD, 1), pos);
        }
    }

    /// The living leashable mobs `holder` leads within `leashableInArea`'s
    /// 32-block cube around `at`.
    fn led_by(&self, holder: Leash, at: DVec3) -> Vec<usize> {
        (0..self.mobs.len())
            .filter(|&i| {
                let m = &self.mobs[i];
                m.alive() && m.leash == Some(holder) && (m.box_center() - at).abs().max_element() <= AREA
            })
            .collect()
    }

    /// `Mob.interact` before `mobInteract`: a name tag names the mob, then
    /// `Entity.interact`'s leash rules. Only its holder can untie it by hand.
    /// A lead can replace one tied to a fence, mob or boat (that lead drops).
    /// `Some(true)` uses the held item, `Some(false)` acts without it.
    pub(super) fn use_lead_or_name(
        &mut self,
        index: usize,
        held: Option<Stack>,
        player: PlayerId,
        infinite: bool,
    ) -> Option<bool> {
        let m = self.mobs.get_mut(index)?;
        if !m.alive() {
            return None;
        }
        if let Some(held) = held
            && held.item == Item::NAME_TAG
        {
            held.name.as_str()?;
            m.name = held.name;
            m.persistent = true;
            super::illager::named(m);
            return Some(true);
        }
        let (pos, silent) = (m.pos, m.silent());
        if let Some(Leash::Player(holder)) = m.leash {
            if holder != player {
                return None;
            }
            self.drop_leash(index, !infinite);
            if !silent {
                self.lead_sound(Cue::Untied, pos);
            }
            return Some(false);
        }
        if held.is_some_and(|s| s.item == Item::LEAD) && self.can_leash_mob(index) {
            self.drop_leash(index, true);
            let m = &mut self.mobs[index];
            m.leash = Some(Leash::Player(player));
            m.keep();
            if let Some(a) = &mut m.animal {
                a.perched = None;
            }
            if !silent {
                self.lead_sound(Cue::Tied, pos);
            }
            return Some(true);
        }
        None
    }

    /// R11: a lead sound (`Entity.playSound`, volume and pitch 1) at `pos`.
    pub(super) fn lead_sound(&mut self, cue: Cue, pos: DVec3) {
        self.pending_sounds.push(super::EntityEvent::Sound { sound: super::MobSound::Lead(cue), pos });
    }

    /// Java's `isMobControlled`: a living mob rides mob `index` (mob riders
    /// name their vehicle as `MOB_VEHICLE | uid`; a player aboard, in
    /// either seat, isn't a mob).
    pub fn mob_controlled(&self, index: usize) -> bool {
        let Some(uid) = self.mobs.get(index).map(|m| m.uid).filter(|&u| u != 0) else { return false };
        let vehicle = super::mounts::MOB_VEHICLE | uid;
        self.mobs.iter().any(|r| r.alive() && r.riding == Some(vehicle))
    }

    /// Only mob mounts need a rider lookup when transferring a group of leads.
    fn can_leash_mob(&self, index: usize) -> bool {
        let m = &self.mobs[index];
        m.can_be_leashed(super::camel_husk::mob_mount(m.kind) && self.mob_controlled(index))
    }

    /// Java 26.4.1 `Entity.interact` and `LeadItem.bindPlayerMobs` move
    /// every eligible lead in the player's hand. The entity being towed
    /// determines the snap distance, even when a happy ghast is the holder.
    fn bind_player_leads(&mut self, player: PlayerId, holder: Leash, center: DVec3) -> bool {
        let mut tied = false;
        for i in self.led_by(Leash::Player(player), center) {
            let m = &self.mobs[i];
            if holder != Leash::Mob(m.uid)
                && m.box_center().distance(center) <= m.leash_distances().0
                && self.can_leash_mob(i)
            {
                self.mobs[i].leash = Some(holder);
                tied = true;
            }
        }
        for i in self.boats_led_by(Leash::Player(player), center) {
            if holder != Leash::Boat(self.minecarts[i].id) && self.boat_center(i).distance(center) <= SNAP_DISTANCE {
                self.minecarts[i].leash = Some(holder);
                tied = true;
            }
        }
        tied
    }

    /// A sneaking player ties the mobs and boats they lead to this grown mob.
    pub fn tie_led_mobs_to(&mut self, index: usize, player: PlayerId) -> bool {
        let Some(target) = self.mobs.get(index) else { return false };
        if !target.alive() || target.baby || !self.can_leash_mob(index) {
            return false;
        }
        if target.uid == 0 {
            self.ensure_mob_ids();
        }
        let target = &self.mobs[index];
        let (pos, silent) = (target.pos, target.silent());
        if !self.bind_player_leads(player, Leash::Mob(target.uid), target.box_center()) {
            return false;
        }
        self.tied_to_entity(player, pos, silent);
        true
    }

    /// The transfer and shearing steps of `Entity.interact` on a mob.
    /// A named tag takes priority in `Mob.interact`. A cut uses the shears
    /// once, a transfer uses nothing, and `None` continues to ordinary use.
    pub(crate) fn transfer_or_cut_leads(
        &mut self,
        index: usize,
        player: PlayerId,
        held: Option<Stack>,
        sneaking: bool,
    ) -> Option<bool> {
        if held.is_some_and(|s| s.item == Item::NAME_TAG && s.name.as_str().is_some()) {
            return None;
        }
        if sneaking && self.tie_led_mobs_to(index, player) {
            return Some(false);
        }
        (held.is_some_and(|s| s.item == Item::SHEARS) && self.shear_leashes(index, Some(player))).then_some(true)
    }

    /// Use the picked entity directly. Several new mobs may still share
    /// uid zero. As with `use_boat_leash`, true uses the held item.
    pub(crate) fn use_vehicle_leash(
        &mut self,
        target: Key,
        player: PlayerId,
        held: Option<Stack>,
        infinite: bool,
        sneaking: bool,
    ) -> Option<bool> {
        match target {
            Key::Mob(i) => self
                .transfer_or_cut_leads(i, player, held, sneaking)
                .or_else(|| self.use_lead_or_name(i, held, player, infinite)),
            Key::Cart(i) => self.use_boat_leash_at(i, player, held.map(|s| s.item), infinite, sneaking),
            _ => None,
        }
    }

    /// `Entity.interact` plays one sound and posts one event at the holder,
    /// however many leads moved.
    fn tied_to_entity(&mut self, player: PlayerId, pos: DVec3, silent: bool) {
        if !silent {
            self.lead_sound(Cue::Tied, pos);
        }
        let at = pos.floor() + DVec3::splat(0.5);
        self.sculk.post(at, GameEvent::EntityAction, EventSource::player(player, true), None);
    }

    /// `dropAllLeashConnections` includes everything the target is towing.
    fn cut_attached_leads(&mut self, holder: Leash, center: DVec3) -> bool {
        let mut cut = false;
        for i in self.led_by(holder, center) {
            self.drop_leash(i, true);
            cut = true;
        }
        for i in self.boats_led_by(holder, center) {
            self.drop_boat_leash(i, true);
            cut = true;
        }
        cut
    }

    /// One snip at the target's block and one shear event at the entity,
    /// regardless of the number of leads. The sound comes from the level.
    fn snip_leads(&mut self, pos: DVec3, by: Option<PlayerId>) {
        self.lead_sound(Cue::ShearsSnip, pos.floor() + DVec3::splat(0.5));
        let source = by.map_or(EventSource::NONE, |id| EventSource::player(id, false));
        self.sculk.post(pos, GameEvent::Shear, source, None);
    }

    /// Shears on a mob (`shearOffAllLeashConnections`): its own lead and
    /// every lead tied to it come off and drop.
    /// v1.0 second gap round R15 (AUT-01b): `dropAllLeashConnections`
    /// posts `shear` at the mob, from the player (`by`; none for a
    /// dispenser).
    pub fn shear_leashes(&mut self, index: usize, by: Option<PlayerId>) -> bool {
        let Some(m) = self.mobs.get(index) else { return false };
        let (uid, center, leashed, pos) = (m.uid, m.box_center(), m.leash.is_some(), m.pos);
        if leashed {
            self.drop_leash(index, true);
        }
        let tied = uid != 0 && self.cut_attached_leads(Leash::Mob(uid), center);
        // v1.14 Track 5: the lead between a merchant and its llamas, cut at
        // either end.
        let led = match self.mobs[index].villager.as_ref().filter(|_| self.mobs[index].trader.is_some()) {
            Some(v) => self.led_by_merchant(v.id),
            None => Vec::new(),
        };
        let mut from_trader = self.take_from_trader(index);
        for i in led {
            from_trader |= self.take_from_trader(i);
        }
        let dropped = leashed || from_trader || tied;
        if dropped {
            self.snip_leads(pos, by);
        }
        dropped
    }

    /// Using a fence or its knot ties the player's mobs and boats to it
    /// within each lead's reach (`LeadItem.bindPlayerMobs`). Failing that,
    /// a knot gives its leads back to a nearby player unless they are
    /// sneaking (`LeashFenceKnotEntity.interact`). Nothing is dropped.
    pub fn use_fence_knot_by(&mut self, player: PlayerId, at: DVec3, sneaking: bool, p: IVec3) -> bool {
        let knot = Holder::knot(p).center();
        let had_knot = self.has_fence_knot(p);
        let silent = self.silent_knot(p);
        let tied = self.bind_player_leads(player, Leash::Fence(p), knot);
        // R11: `bindPlayerMobs`' `playPlacementSound` (`LEAD_TIED`) at the knot.
        // v1.0 second gap round R15 (AUT-01b): `block_attach` from the
        // player: tying to the fence at the fence block
        // (`LeadItem.bindPlayerMobs`, which `FenceBlock.useWithoutItem`
        // runs), taking mobs back from the knot at the knot
        // (`LeashFenceKnotEntity.interact`).
        let source = EventSource::player(player, sneaking);
        if tied {
            if !silent {
                self.lead_sound(Cue::Tied, knot);
            }
            self.sculk.post(p.as_dvec3() + DVec3::splat(0.5), GameEvent::BlockAttach, source, None);
        }
        if tied || sneaking || !had_knot {
            return tied;
        }
        let mut taken = false;
        for i in self.boats_led_by(Leash::Fence(p), knot) {
            if self.boat_center(i).distance(at) <= SNAP_DISTANCE {
                self.minecarts[i].leash = Some(Leash::Player(player));
                taken = true;
            }
        }
        for i in self.led_by(Leash::Fence(p), knot) {
            if self.mobs[i].box_center().distance(at) <= self.mobs[i].leash_distances().0 {
                self.mobs[i].leash = Some(Leash::Player(player));
                taken = true;
            }
        }
        // R11: `LeashFenceKnotEntity.interact`'s `LEAD_TIED`.
        if taken {
            if !silent {
                self.lead_sound(Cue::Tied, knot);
            }
            self.sculk.post(knot, GameEvent::BlockAttach, source, None);
        }
        taken
    }

    /// [`Entities::use_fence_knot_by`] for a player standing at the fence.
    pub fn use_fence_knot(&mut self, player: PlayerId, p: IVec3) -> bool {
        self.use_fence_knot_by(player, p.as_dvec3() + DVec3::splat(0.5), false, p)
    }

    fn silent_knot(&self, p: IVec3) -> bool {
        self.knots.iter().any(|k| k.cell == p && k.identity.silent())
    }

    /// An explicit knot can exist even before a lead is attached.
    pub fn has_fence_knot(&self, p: IVec3) -> bool {
        self.knots.iter().any(|k| k.cell == p)
            || self.mobs.iter().any(|m| m.alive() && m.leash == Some(Leash::Fence(p)))
            || self.minecarts.iter().any(|c| c.leash == Some(Leash::Fence(p)))
    }

    /// The knot on `p` is broken: every mob tied to it drops its lead where
    /// it stands (the knot itself drops nothing; its `dropItem` plays
    /// `LEAD_UNTIED`, R11).
    pub fn break_fence_knot(&mut self, p: IVec3) -> bool {
        let silent = self.silent_knot(p);
        let broke = self.drop_knot_leads(p);
        if broke && !silent {
            self.lead_sound(Cue::Untied, Holder::knot(p).center());
        }
        broke
    }

    /// Shears dispensed on the knot on `p` (`shearOffAllLeashConnections`):
    /// its leads drop with `SHEARS_SNIP`, and the knot goes without a sound.
    pub fn shear_fence_knot(&mut self, p: IVec3) -> bool {
        let sheared = self.drop_knot_leads(p);
        if sheared {
            self.lead_sound(Cue::ShearsSnip, p.as_dvec3() + DVec3::splat(0.5));
        }
        sheared
    }

    fn drop_knot_leads(&mut self, p: IVec3) -> bool {
        let before = self.knots.len();
        self.knots.retain(|k| k.cell != p);
        let tied: Vec<usize> = (0..self.mobs.len()).filter(|&i| self.mobs[i].leash == Some(Leash::Fence(p))).collect();
        for &i in &tied {
            self.drop_leash(i, true);
        }
        let boats: Vec<usize> =
            (0..self.minecarts.len()).filter(|&i| self.minecarts[i].leash == Some(Leash::Fence(p))).collect();
        for &i in &boats {
            self.drop_boat_leash(i, true);
        }
        self.knot_checks.remove(&p);
        self.knots.len() != before || !tied.is_empty() || !boats.is_empty()
    }

    /// R11: `BlockAttachedEntity.tick` for each knot (a fence some lead is
    /// tied to): every 101st tick (`checkInterval++ == 100`) a knot whose
    /// fence is gone (`survives`) is discarded and drops its leads, with
    /// `dropItem`'s `LEAD_UNTIED`. A knot in an unloaded chunk doesn't tick.
    pub(super) fn tick_knots<W: MobWorld + ?Sized>(&mut self, w: &W) {
        let mut knots: Vec<IVec3> = self
            .mobs
            .iter()
            .filter_map(|m| match m.leash {
                Some(Leash::Fence(p)) if m.alive() => Some(p),
                _ => None,
            })
            .chain(self.minecarts.iter().filter_map(|c| match c.leash {
                Some(Leash::Fence(p)) => Some(p),
                _ => None,
            }))
            .collect();
        // A knot that loses its last lead is discarded. The leads draw
        // their own shared knot while at least one is tied.
        if !self.knots.is_empty() {
            knots.sort_by_key(|p| (p.x, p.y, p.z));
            self.knots.retain_mut(|k| {
                let tied = knots.binary_search_by_key(&(k.cell.x, k.cell.y, k.cell.z), |p| (p.x, p.y, p.z)).is_ok();
                let keep = tied || !k.tied;
                k.tied = tied;
                keep
            });
            knots.extend(self.knots.iter().map(|k| k.cell));
        }
        knots.sort_by_key(|p| (p.x, p.y, p.z));
        knots.dedup();
        self.knot_checks.retain(|p, _| knots.contains(p));
        for p in knots {
            if !w.loaded(p) {
                continue;
            }
            let check = self.knot_checks.entry(p).or_insert(0);
            let old = *check;
            *check = check.saturating_add(1);
            if old == KNOT_CHECK_INTERVAL {
                *check = 0;
                if !w.block(p).is_some_and(fence) {
                    self.break_fence_knot(p);
                }
            }
        }
    }

    /// `Leashable.tickLeash` for every leashed mob: a lead whose holder is
    /// gone drops at once, one whose holder is missing after 100 ticks; past
    /// the snap distance (12, centre to centre) it breaks; beyond the
    /// elastic distance (6 less both widths) the spring pulls and twists
    /// the mob; nearer, `PathfinderMob.closeRangeLeashBehaviour` walks it
    /// toward the holder ([`Mob::leash_think`]).
    pub(super) fn tick_leashes<W: MobWorld + ?Sized>(&mut self, dt: f32, w: &W, ctx: &Ctx) {
        let ticks = f64::from(dt) * 20.0;
        self.tick_knots(w);
        for i in 0..self.mobs.len() {
            let Some(leash) = self.mobs[i].leash else { continue };
            if !w.entity_ticking(self.mobs[i].pos.floor().as_ivec3()) {
                continue;
            }
            if !self.mobs[i].alive() {
                self.drop_leash(i, true);
                continue;
            }
            let holder = match self.leash_holder(leash, w, ctx) {
                Ok(h) => h,
                Err(gone) => {
                    let m = &mut self.mobs[i];
                    m.leash_pos = None;
                    m.leash_wait = m.leash_wait.saturating_add(1);
                    if gone || m.leash_wait > MISSING_HOLDER_TICKS {
                        self.drop_leash(i, true);
                    }
                    continue;
                }
            };
            let m = &mut self.mobs[i];
            m.leash_wait = 0;
            m.rope.moved(m.leash_pos, holder.rope);
            m.leash_pos = Some(holder.rope);
            let (snap, elastic) = m.leash_distances();
            let distance = m.box_center().distance(holder.center());
            m.leash_close = false;
            if distance > snap {
                // R11b: `Mob.leashTooFarBehaviour` drops the lead and
                // disables `MOVE` until `updateControlFlags` (every fifth
                // tick) or a close-range tick enables it again.
                m.goals.sel.set_control_flags(super::mob::selector::MOVE, false);
                self.drop_leash(i, true);
                // R11: `tickLeash`'s `LEAD_BREAK` at the holder's feet.
                self.lead_sound(Cue::Break, holder.pos);
                continue;
            }
            let body = Body {
                pos: m.pos,
                width: m.shape().half_width * 2.0,
                height: m.shape().height,
                yaw: m.java_yaw(),
                movement: m.vel / 20.0,
                quad: m.quad_leash(),
                elastic,
            };
            let pull = (distance > elastic - holder.width - body.width).then(|| elastic_pull(&body, &holder)).flatten();
            if let Some((pull, spin)) = pull {
                m.vel += pull * 20.0 * ticks;
                m.leash_spin += spin;
                // `onElasticLeashPull` (v1.0 gap Track 3b: a seated camel stands).
                m.camel_leash_pull(w);
                // v1.0 gap Track 2c: `AbstractHorse.onElasticLeashPull`
                // ends a horse's grazing.
                if let Some(s) = m.mount.as_mut() {
                    s.eating = false;
                }
            } else {
                m.leash_close = true;
                // R11b: `PathfinderMob.closeRangeLeashBehaviour` enables `MOVE`
                // for a mob that stays close to its holder and isn't panicking.
                if !matches!(m.kind, MobKind::Allay | MobKind::HappyGhast) && m.ai != super::mob::Ai::Panic {
                    m.goals.sel.set_control_flags(super::mob::selector::MOVE, true);
                }
            }
            // `setYRot(getYRot() - angularMomentum)`, then friction.
            m.yaw -= m.leash_spin.to_radians() as f32;
            let friction = if m.on_ground {
                f64::from(crate::player::friction(w.block(m.pos.floor().as_ivec3() - IVec3::Y)) * 0.91)
            } else if m.in_water {
                0.8
            } else {
                0.91
            };
            m.leash_spin *= friction;
        }
    }
}
impl Mob {
    /// `PathfinderMob.closeRangeLeashBehaviour`: within the elastic reach a
    /// leashed mob that isn't panicking walks to two blocks short of its
    /// holder at `followLeashSpeed` (llamas 2, others 1). Allays and happy
    /// ghasts don't (`shouldStayCloseToLeashHolder`); a sitting pet stays put.
    pub(super) fn leash_think<W: MobWorld + ?Sized>(
        &mut self,
        _dt: f32,
        w: &W,
        rng: &mut Rng,
    ) -> Option<(Option<DVec3>, f64)> {
        let at = self.leash_pos?;
        if self.animal.as_ref().is_some_and(|a| a.sit_pose) {
            return Some((None, 0.0));
        }
        // A trader llama follows its wandering trader on the merchant's lead.
        if self.leash.is_none() {
            let delta = (at - self.pos) * DVec3::new(1.0, 0.0, 1.0);
            if delta.length_squared() < 4.0 {
                return None;
            }
            return Some((self.pursue(w, at, 2.5, true, false, rng), 2.5));
        }
        if !self.leash_close
            || matches!(self.kind, MobKind::Allay | MobKind::HappyGhast)
            || self.ai == super::mob::Ai::Panic
        {
            return None;
        }
        let delta = at - self.pos;
        let distance = delta.length();
        if distance <= 2.0 {
            return None;
        }
        let goal = self.pos + delta / distance * (distance - 2.0);
        let speed = self.goal_speed(if matches!(self.kind, MobKind::Llama | MobKind::TraderLlama) { 2.0 } else { 1.0 });
        Some((self.pursue(w, goal, speed, true, false, rng), speed))
    }
}
pub(super) fn save(m: &Mob) -> Value {
    let mut v = json!({"name":m.name.as_str(),"leash":save_leash(m.leash)});
    m.flags.write(&mut v);
    // Both mob save formats already keep the heading. For a stationary
    // map prop the vertical rotation must survive the reload as well.
    if m.no_ai() && m.head_pitch != 0.0 {
        v["pitch"] = m.head_pitch.into();
    }
    // v1.12 Track 6: a name tag's styles beside its words.
    if let Some(styled) = m.name.styled_json() {
        v["name_text"] = styled;
    }
    // v1.4 Track 5: `Tags`, written only when it has any.
    if !m.tags.is_empty() {
        v["tags"] = json!(m.tags.serialize());
    }
    if let Some(data) = m.custom_data.as_deref() {
        v["data"] = crate::nbt::Tag::Compound(data.clone()).to_snbt().into();
    }
    // v1.12 Track 6: a player riding a mob without a seat, by player ID
    // (vehicles save their riders).
    if let Some(p) = m.player_passenger {
        v["player_passenger"] = json!(p.0);
    }
    // v1.6 Track 5: the score holder UUID, written only once it has one.
    if m.uuid.is_some() {
        v["uuid"] = json!(m.uuid.to_string());
    }
    // v1.7 Track 6: `/attribute`'s changes, written only when there are some.
    if let Some(a) = m.attributes.as_deref().filter(|a| !a.unsaved()) {
        v["attributes"] = a.to_json();
    }
    // v1.13 Track 3: the custom mob it is, by id.
    m.save_custom(&mut v);
    // v1.8 Track 7.
    if let Some(icon) = m.waypoint_icon.as_deref().filter(|i| i.has_data()) {
        v[crate::waypoints::ICON_KEY] = icon.to_json();
    }
    v
}
pub(super) fn save_leash(leash: Option<Leash>) -> Value {
    match leash {
        Some(Leash::Player(id)) => json!({"player":id.0}),
        Some(Leash::Fence(p)) => json!({"fence":p.to_array()}),
        Some(Leash::Mob(uid)) => json!({"mob":uid}),
        Some(Leash::Boat(id)) => json!({"boat":id}),
        None => Value::Null,
    }
}
pub(super) fn load_leash(v: &Value) -> Option<Leash> {
    let id = |v: &Value| v.as_u64().and_then(|id| u32::try_from(id).ok());
    id(&v["player"])
        .map(|id| Leash::Player(PlayerId(id)))
        .or_else(|| id(&v["mob"]).filter(|&u| u != 0).map(Leash::Mob))
        .or_else(|| id(&v["boat"]).map(Leash::Boat))
        .or_else(|| {
            let a = v["fence"].as_array()?;
            if a.len() != 3 {
                return None;
            }
            Some(Leash::Fence(IVec3::new(
                i32::try_from(a[0].as_i64()?).ok()?,
                i32::try_from(a[1].as_i64()?).ok()?,
                i32::try_from(a[2].as_i64()?).ok()?,
            )))
        })
}
/// A lead in a cart line's comma-free form: `p<player>`, `m<uid>`,
/// `b<cart id>` (R11b) or `f<x>:<y>:<z>`.
pub(in crate::entity) fn leash_code(leash: Leash) -> String {
    match leash {
        Leash::Player(id) => format!("p{}", id.0),
        Leash::Mob(uid) => format!("m{uid}"),
        Leash::Boat(id) => format!("b{id}"),
        Leash::Fence(p) => format!("f{}:{}:{}", p.x, p.y, p.z),
    }
}
pub(in crate::entity) fn leash_from_code(code: &str) -> Option<Leash> {
    let (tag, rest) = code.split_at_checked(1)?;
    match tag {
        "p" => Some(Leash::Player(PlayerId(rest.parse().ok()?))),
        "m" => Some(Leash::Mob(rest.parse().ok().filter(|&u: &u32| u != 0)?)),
        "b" => Some(Leash::Boat(rest.parse().ok()?)),
        "f" => {
            let mut c = rest.split(':').map(|n| n.parse::<i32>().ok());
            let p = IVec3::new(c.next()??, c.next()??, c.next()??);
            c.next().is_none().then_some(Leash::Fence(p))
        }
        _ => None,
    }
}
pub(super) fn load(m: &mut Mob, v: &Value) {
    m.flags = super::flags::Flags::read(v);
    if let Some(pitch) = v["pitch"].as_f64() {
        let limit = std::f64::consts::FRAC_PI_2;
        m.head_pitch = pitch.clamp(-limit, limit) as f32;
        // No earlier pose exists on load. A frozen mob may be drawn
        // repeatedly before it takes a single simulation step.
        m.previous_pose[2] = m.head_pitch;
    }
    m.tags = v["tags"].as_str().map(super::tags::Tags::deserialize).unwrap_or_default();
    if let Some(text) = v["data"].as_str()
        && let Ok(crate::nbt::Tag::Compound(data)) = crate::nbt::parse(text)
        && !data.is_empty()
    {
        m.custom_data = Some(data.into());
    }
    m.uuid = v["uuid"].as_str().and_then(super::holder::Uuid::parse).unwrap_or_default();
    m.attributes =
        v.get("attributes").map(super::attributes::Attributes::from_json).filter(|a| !a.unsaved()).map(Box::new);
    m.load_custom(v);
    m.waypoint_icon = v
        .get(crate::waypoints::ICON_KEY)
        .and_then(crate::waypoints::Icon::from_json)
        .filter(|i| i.has_data())
        .map(Box::new);
    m.name = StackName::from_record(&v["name"], &v["name_text"]);
    m.player_passenger = v["player_passenger"].as_u64().and_then(|p| u32::try_from(p).ok()).map(super::PlayerId);
    m.leash = load_leash(&v["leash"]);
    if implies_persistence(m) {
        m.persistent = true;
    }
}

/// Older records infer persistence from name tags and leashes. A trader
/// llama's and a chicken's own records say whether the leash makes it stay.
pub(super) fn implies_persistence(m: &Mob) -> bool {
    m.name.as_str().is_some() || m.leash.is_some() && !matches!(m.kind, MobKind::TraderLlama | MobKind::Chicken)
}

mod boats;
pub mod hold;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{
        EntityEvent, MobSound,
        minecart::{CartKind, Minecart},
    };
    use crate::physics::{BlockSource, test_util::Grid};
    use crate::session::{
        PlayerSession,
        interact::{UseContext, Used},
    };
    use crate::world::{World, terrain::Generator};
    use glam::IVec2;

    struct Flat(Grid);
    impl BlockSource for Flat {
        fn block(&self, p: IVec3) -> Option<Block> {
            self.0.block(p)
        }
    }
    impl MobWorld for Flat {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(0)
        }
        fn exposed(&self, _: IVec3) -> bool {
            true
        }
    }
    fn ctx(at: DVec3) -> Ctx {
        Ctx::overworld(vec![super::super::Target::new(PlayerId(3), at, false)], 1.0)
    }
    fn leads(e: &Entities) -> u8 {
        e.items.iter().filter(|i| i.stack.item == Item::LEAD).map(|i| i.stack.count).sum()
    }

    fn player_world() -> World {
        let mut w = World::new_headless(std::sync::Arc::new(Generator::new(1)), Default::default(), 2);
        w.load_test_column(IVec2::ZERO, 0);
        w
    }

    #[test]
    fn a_silent_knot_still_ties_and_drops_a_lead() {
        let mut e = Entities::new(1);
        let post = IVec3::Y;
        let owner = PlayerId(3);
        e.spawn(MobKind::Cow, DVec3::new(2., 1., 0.));
        e.use_animal(0, Some(Stack::new(Item::LEAD, 1)), owner);
        e.pending_sounds.clear();
        let mut knot = crate::entity::objects::Knot::new(post);
        knot.identity.map_data.flags.set(crate::entity::flags::Flag::Silent, true);
        knot.portal_cooldown = 3;
        e.knots.push(knot);
        assert!(e.use_fence_knot(owner, post));
        e.tick_knots(&Flat(Grid::flat(0)));
        assert_eq!(e.knots[0].portal_cooldown, 3);
        assert_eq!(e.mobs[0].leash, Some(Leash::Fence(post)));
        assert!(e.break_fence_knot(post));
        assert!(e.knots.is_empty() && e.pending_sounds.is_empty());
        assert_eq!(leads(&e), 1);
    }

    #[test]
    fn leads_attach_tie_to_fences_and_drop_when_the_knot_breaks() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Cow, DVec3::new(2.0, 1.0, 0.0));
        assert_eq!(e.use_animal(0, Some(Stack::new(Item::LEAD, 1)), PlayerId(3)), Some(true));
        assert_eq!(e.mobs[0].leash, Some(Leash::Player(PlayerId(3))));
        let post = IVec3::new(0, 1, 0);
        assert!(e.use_fence_knot(PlayerId(3), post));
        assert_eq!(e.mobs[0].leash, Some(Leash::Fence(post)));
        assert!(e.break_fence_knot(post));
        assert_eq!(e.mobs[0].leash, None);
        assert_eq!(leads(&e), 1);
    }

    /// R11: the lead sounds at Java's call sites: tied from the hand and to
    /// a knot (`LEAD_TIED`), untied by the leading player (`LEAD_UNTIED`),
    /// a broken knot (`dropItem`'s `LEAD_UNTIED`), shears (`SHEARS_SNIP`)
    /// and a snap (`LEAD_BREAK`, at the holder).
    #[test]
    fn leads_sound_where_java_plays_them() {
        let cues = |e: &mut Entities| -> Vec<Cue> {
            std::mem::take(&mut e.pending_sounds)
                .into_iter()
                .filter_map(|ev| match ev {
                    EntityEvent::Sound { sound: MobSound::Lead(c), .. } => Some(c),
                    _ => None,
                })
                .collect()
        };
        let mut e = Entities::new(1);
        e.spawn(MobKind::Cow, DVec3::new(2.0, 1.0, 0.0));
        assert_eq!(e.use_animal(0, Some(Stack::new(Item::LEAD, 1)), PlayerId(3)), Some(true));
        assert_eq!(cues(&mut e), [Cue::Tied]);
        assert_eq!(e.use_animal(0, None, PlayerId(3)), Some(false));
        assert_eq!(cues(&mut e), [Cue::Untied]);
        e.use_animal(0, Some(Stack::new(Item::LEAD, 1)), PlayerId(3));
        let post = IVec3::new(0, 1, 0);
        assert!(e.use_fence_knot(PlayerId(3), post));
        assert_eq!(cues(&mut e), [Cue::Tied, Cue::Tied]);
        assert!(e.break_fence_knot(post));
        assert_eq!(cues(&mut e), [Cue::Untied]);
        e.use_animal(0, Some(Stack::new(Item::LEAD, 1)), PlayerId(3));
        cues(&mut e);
        assert!(e.shear_leashes(0, Some(PlayerId(3))));
        assert_eq!(cues(&mut e), [Cue::ShearsSnip]);
        // Past twelve blocks the lead snaps.
        e.use_animal(0, Some(Stack::new(Item::LEAD, 1)), PlayerId(3));
        cues(&mut e);
        let w = Flat(Grid::flat(0));
        e.tick_leashes(0.05, &w, &ctx(DVec3::new(30.0, 1.0, 0.0)));
        assert_eq!(e.mobs[0].leash, None);
        assert_eq!(cues(&mut e), [Cue::Break]);
    }

    /// R11: `BlockAttachedEntity.tick`: a knot whose fence is gone stays
    /// until its check every 101 ticks (`checkInterval++ == 100`), then
    /// drops its leads with `LEAD_UNTIED`.
    #[test]
    fn a_knot_checks_its_fence_every_hundred_and_one_ticks() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Cow, DVec3::new(2.0, 1.0, 0.0));
        e.use_animal(0, Some(Stack::new(Item::LEAD, 1)), PlayerId(3));
        let post = IVec3::new(0, 1, 0);
        assert!(e.use_fence_knot(PlayerId(3), post));
        // `Flat` has no fence at the post: the knot is there until it checks.
        let w = Flat(Grid::flat(0));
        let c = ctx(DVec3::new(0.5, 1.0, 0.5));
        let mut ticks = 0;
        while e.mobs[0].leash.is_some() {
            e.tick_leashes(0.05, &w, &c);
            ticks += 1;
            assert!(ticks <= 101, "the knot checks within 101 ticks");
        }
        assert_eq!(ticks, 101);
        assert_eq!(leads(&e), 1);
    }

    #[test]
    fn leads_snap_past_twelve_blocks_and_pull_beyond_six() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Pig, DVec3::new(0.0, 1.0, 0.0));
        e.use_animal(0, Some(Stack::new(Item::LEAD, 1)), PlayerId(3));
        let w = Flat(Grid::flat(0));
        e.tick_leashes(0.05, &w, &ctx(DVec3::new(8.0, 1.0, 0.0)));
        assert!(e.mobs[0].leash.is_some());
        assert!(e.mobs[0].vel.x > 0.0, "a taut lead pulls toward its holder");
        e.mobs[0].vel = DVec3::ZERO;
        e.tick_leashes(0.05, &w, &ctx(DVec3::new(11.5, 1.0, 0.0)));
        assert!(e.mobs[0].leash.is_some(), "12 blocks, centre to centre, before it snaps");
        e.tick_leashes(0.05, &w, &ctx(DVec3::new(12.5, 1.0, 0.0)));
        assert_eq!(e.mobs[0].leash, None);
        assert_eq!(leads(&e), 1);
    }

    /// v1.0 gap Track 3b: `Camel.onElasticLeashPull` stands a seated camel
    /// up once it has sat down, and makes it sound so.
    #[test]
    fn a_taut_lead_stands_a_seated_camel_up() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Camel, DVec3::new(0.5, 1.0, 0.5));
        e.use_animal(0, Some(Stack::new(Item::LEAD, 1)), PlayerId(3));
        assert!(e.mobs[0].leash.is_some());
        let s = e.mobs[0].mount.as_mut().unwrap();
        s.sit_down();
        let w = Flat(Grid::flat(0));
        // Still sitting down: the pull doesn't stand it.
        e.tick_leashes(0.05, &w, &ctx(DVec3::new(9.0, 1.0, 0.5)));
        assert!(e.mobs[0].mount.as_ref().unwrap().camel_sitting);
        e.mobs[0].mount.as_mut().unwrap().pose_time = 40;
        // Within the elastic reach it stays down.
        e.tick_leashes(0.05, &w, &ctx(DVec3::new(3.0, 1.0, 0.5)));
        assert!(e.mobs[0].mount.as_ref().unwrap().camel_sitting);
        e.tick_leashes(0.05, &w, &ctx(DVec3::new(9.0, 1.0, 0.5)));
        let s = e.mobs[0].mount.as_mut().unwrap();
        assert!(!s.camel_sitting && s.in_pose_transition());
        assert_eq!(s.take_events(), [super::super::mounts::Event::Sit, super::super::mounts::Event::Stand]);
    }

    /// `computeDampenedSpringInteraction`: displacement past the slack,
    /// a third (0.3) when the leashee already moves that way, torque from
    /// the lever arm, then `AXIS_SPECIFIC_ELASTICITY` and 0.11 of the
    /// relative velocity.
    #[test]
    fn the_spring_follows_check_elastic_interactions() {
        let body = Body {
            pos: DVec3::ZERO,
            width: 0.9,
            height: 0.9,
            yaw: 0.0,
            movement: DVec3::ZERO,
            quad: false,
            elastic: ELASTIC_DISTANCE,
        };
        let holder = Holder {
            pos: DVec3::new(10.0, 0.0, 0.0),
            width: 0.6,
            height: 1.8,
            yaw: 0.0,
            movement: DVec3::ZERO,
            quad: false,
            rope: DVec3::ZERO,
        };
        let (pull, spin) = elastic_pull(&body, &holder).unwrap();
        let at = DVec3::new(0.0, 0.45, 0.45);
        let pivot = DVec3::new(10.0, 0.9, 0.0);
        let d = at.distance(pivot);
        let disp = (pivot - at) / d * (d - 6.0);
        let expected = disp * f64::from(0.3_f32) * DVec3::new(0.8, 0.2, 0.8);
        assert!((pull - expected).length() < 1e-9, "{pull} vs {expected}");
        assert!((spin - 10.0 * (0.45 * disp.x)).abs() < 1e-9);
        // Moving away from the holder: no damping, and 0.11 of the
        // relative velocity pulls back.
        let away = Body { movement: DVec3::new(-0.2, 0.0, 0.0), ..body };
        let (pull, _) = elastic_pull(&away, &holder).unwrap();
        let expected = disp * DVec3::new(0.8, 0.2, 0.8) + DVec3::new(0.2, 0.0, 0.0) * 0.11;
        assert!((pull - expected).length() < 1e-9);
        // Within the slack nothing happens.
        let near = Holder { pos: DVec3::new(4.0, 0.0, 0.0), ..holder };
        assert!(elastic_pull(&body, &near).is_none());
    }

    /// `LeashFenceKnotEntity.interact`: with nothing to tie, a knot's mobs
    /// go back to the player who uses it (no lead drops), unless sneaking.
    #[test]
    fn knots_give_their_mobs_back_unless_the_player_sneaks() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Cow, DVec3::new(2.0, 1.0, 0.0));
        e.use_animal(0, Some(Stack::new(Item::LEAD, 1)), PlayerId(3));
        let post = IVec3::new(0, 1, 0);
        let me = DVec3::new(1.0, 1.9, 1.0);
        assert!(e.use_fence_knot_by(PlayerId(3), me, false, post));
        assert_eq!(e.mobs[0].leash, Some(Leash::Fence(post)));
        assert!(!e.use_fence_knot_by(PlayerId(3), me, true, post), "sneaking leaves the knot alone");
        assert!(e.use_fence_knot_by(PlayerId(3), me, false, post));
        assert_eq!(e.mobs[0].leash, Some(Leash::Player(PlayerId(3))));
        assert_eq!(leads(&e), 0);
        // With no mobs and no knot, the fence does nothing.
        assert!(!e.use_fence_knot_by(PlayerId(4), me, false, IVec3::new(5, 1, 5)));
    }

    /// `Entity.interact`: the player leading a mob takes the lead off with
    /// any item (dropped, unless they have infinite materials); a lead
    /// moves a fence-tied mob to the player and drops the old lead.
    #[test]
    fn the_leading_player_unties_with_any_item_and_a_lead_moves_a_tied_mob() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Cow, DVec3::new(2.0, 1.0, 0.0));
        e.use_animal(0, Some(Stack::new(Item::LEAD, 1)), PlayerId(3));
        assert_eq!(e.use_animal(0, Some(Stack::new(Item::WHEAT, 1)), PlayerId(3)), Some(false));
        assert_eq!(e.mobs[0].leash, None, "wheat doesn't feed a cow its holder clicks");
        assert_eq!(leads(&e), 1);
        e.use_animal(0, Some(Stack::new(Item::LEAD, 1)), PlayerId(3));
        assert_eq!(e.use_animal_with_materials(0, None, PlayerId(3), true), Some(false));
        assert_eq!(leads(&e), 1, "creative keeps the lead");
        e.mobs[0].leash = Some(Leash::Fence(IVec3::new(0, 1, 0)));
        assert_eq!(e.use_animal(0, Some(Stack::new(Item::LEAD, 1)), PlayerId(5)), Some(true));
        assert_eq!(e.mobs[0].leash, Some(Leash::Player(PlayerId(5))));
        assert_eq!(leads(&e), 2, "the knot's lead dropped");
    }

    /// `Entity.interact`: a lead can replace a knot or another entity's
    /// attachment, but it cannot take a mob or boat out of a player's hand.
    #[test]
    fn another_players_leads_stay_in_their_hand_after_reload() {
        let mut e = Entities::new(1);
        let owner = PlayerId(3);
        let other = PlayerId(4);
        e.spawn(MobKind::Cow, DVec3::new(3.5, 1., 0.5));
        e.minecarts.push(Minecart::new(5, CartKind::Boat { wood: 0, chest: false }, DVec3::new(0.5, 1., 0.5)));
        let eye = DVec3::new(0.5, 1.4, -2.5);
        let lead = Some(Stack::new(Item::LEAD, 1));
        let boat = |e: &mut Entities, id| e.use_boat_leash(eye, DVec3::Z, 5., id, Some(Item::LEAD), false, false);
        assert_eq!(e.use_animal(0, lead, owner), Some(true));
        assert_eq!(boat(&mut e, owner), Some(true));
        let mut props = Default::default();
        e.save_props(&mut props);
        let mut back = Entities::new(1);
        back.load_props(&props);
        assert_eq!(back.use_animal(0, lead, other), None);
        assert_eq!(boat(&mut back, other), None);
        assert_eq!(back.mobs[0].leash, Some(Leash::Player(owner)));
        assert_eq!(back.minecarts[0].leash, Some(Leash::Player(owner)));
        assert!(back.pending_sounds.is_empty());
        assert_eq!(leads(&back), 0);
        assert_eq!(back.use_animal(0, lead, owner), Some(false));
        assert_eq!(boat(&mut back, owner), Some(false));
        assert_eq!(leads(&back), 2);
    }

    #[test]
    fn tying_and_untying_a_boat_by_hand_sounds_at_the_boat_unless_silent() {
        use crate::entity::flags::Flag;
        let mut e = Entities::new(1);
        let at = DVec3::new(0.5, 1., 0.5);
        e.minecarts.push(Minecart::new(5, CartKind::Boat { wood: 0, chest: false }, at));
        let eye = DVec3::new(0.5, 1.4, -2.5);
        for silent in [false, true] {
            e.minecarts[0].map_data.flags.set(Flag::Silent, silent);
            for (item, cue) in [(Some(Item::LEAD), Cue::Tied), (None, Cue::Untied)] {
                let used = e.use_boat_leash(eye, DVec3::Z, 5., PlayerId(3), item, true, false);
                assert_eq!(used, Some(item.is_some()));
                if !silent {
                    assert!(matches!(e.pending_sounds.pop(),
                        Some(EntityEvent::Sound { sound: MobSound::Lead(c), pos }) if c == cue && pos == at));
                }
                assert!(e.pending_sounds.is_empty());
            }
        }
        assert_eq!(leads(&e), 0, "creative unties without dropping a lead");
    }

    /// Use both targets through the shared player action, then recover
    /// the boat's holder by its saved mob id and cut the boat free.
    #[test]
    fn a_sneaking_player_can_sling_a_boat_under_a_happy_ghast() {
        let mut w = player_world();
        w.load_test_column(IVec2::Y, 0);
        let mut e = Entities::new(1);
        let mut p = PlayerSession::new(PlayerId(3), DVec3::new(5.5, 1., 29.5));
        let boat = p.player.pos + DVec3::X * 2.;
        let ghast = p.player.pos + DVec3::Z * 4.;
        e.minecarts.push(Minecart::new(5, CartKind::Boat { wood: 0, chest: true }, boat));
        e.spawn(MobKind::HappyGhast, ghast);
        p.inventory.slots[0] = Some(Stack::new(Item::LEAD, 2));
        let mut action = UseContext { sneaking: false, others: &[], spare_block: false };
        p.player.yaw = 0.;
        p.player.pitch = ((e.boat_center(0).y - p.player.eye().y) / 2.).atan() as f32;
        assert_eq!(p.use_held(0, &mut w, &mut e, &action).unwrap().unwrap().used, Used::Animal);
        assert_eq!(e.minecarts[0].leash, Some(Leash::Player(p.id)));
        e.pending_sounds.clear();
        p.player.yaw = std::f32::consts::FRAC_PI_2;
        p.player.pitch = 0.;
        // A release or a press can arrive before the next movement tick.
        // Even if the empty hand passes, don't retry with the stale state.
        p.player.sneaking = true;
        assert!(p.use_held(1, &mut w, &mut e, &action).unwrap().is_none());
        assert_eq!(e.minecarts[0].leash, Some(Leash::Player(p.id)));
        p.player.sneaking = false;
        action.sneaking = true;
        assert_eq!(p.use_held(0, &mut w, &mut e, &action).unwrap().unwrap().used, Used::Animal);
        let holder = Leash::Mob(e.mobs[0].uid);
        assert_eq!(e.minecarts[0].leash, Some(holder));
        assert_eq!(e.mobs[0].leash, None);
        assert_eq!(p.inventory.get(0), Some(Stack::new(Item::LEAD, 1)));
        assert_eq!(leads(&e), 0);
        assert!(matches!(&e.pending_sounds[..],
            [EntityEvent::Sound { sound: MobSound::Lead(Cue::Tied), pos }] if *pos == ghast));

        let (flat, far) = (Flat(Grid::flat(0)), ctx(DVec3::X * 40.));
        e.tick_boat_leashes(0.05, &flat, &far);
        e.hold_leads(&[], |_| true, |_| (1., 0.), 1.);
        assert!(e.minecarts[0].rope.quad.is_some());
        // Only the ghast's column unloads. Save while the boat is still
        // in the level, then reload with the holder still absent.
        w.unload_test_column(IVec2::Y);
        e.sync_chunk_entities(&mut w);
        assert!(e.mobs.is_empty() && e.minecarts.len() == 1);
        e.minecarts[0].pos.x += 1.;
        e.tick_boat_leashes(0.05, &flat, &far);
        e.hold_leads(&[], |_| true, |_| (1., 0.), 1.);
        assert_eq!(e.minecarts[0].leash, Some(holder));
        assert_eq!(e.minecarts[0].leash_pos, None);
        assert!(e.minecarts[0].rope.quad.is_none());
        assert_eq!(leads(&e), 0);
        let mut props = Default::default();
        e.save_props(&mut props);
        let mut back = Entities::new(1);
        back.load_props(&props);
        back.sync_chunk_entities(&mut w);
        back.tick_boat_leashes(0.05, &flat, &far);
        assert_eq!(back.minecarts[0].leash_wait, 1);
        w.load_test_column(IVec2::Y, 0);
        back.sync_chunk_entities(&mut w);
        back.tick_boat_leashes(0.05, &flat, &far);
        assert_eq!(back.minecarts[0].leash_wait, 0);
        assert_eq!(back.minecarts[0].leash, Some(holder));
        back.hold_leads(&[], |_| true, |_| (1., 0.), 1.);
        assert!(back.minecarts[0].rope.quad.is_some(), "the ghast holds all four corners");
        p.inventory.slots[0] = Some(Stack::new(Item::SHEARS, 1));
        assert_eq!(p.use_held(0, &mut w, &mut back, &action).unwrap().unwrap().used, Used::Animal);
        assert_eq!(p.inventory.get(0).unwrap().damage, 1);
        assert_eq!(back.minecarts[0].leash, None);
        assert!(back.minecarts[0].rope.quad.is_none());
        assert_eq!(leads(&back), 1);
    }

    // Aim low enough to hit a boat and keep the floor beyond block reach
    // so a passed entity interaction has no block to act on.
    fn looking_at_vehicles() -> PlayerSession {
        let mut p = PlayerSession::new(PlayerId(3), DVec3::new(5.5, 2., 5.5));
        p.player.pitch = -0.46;
        p
    }

    #[test]
    fn sneak_use_picks_the_new_horse_before_its_first_tick() {
        use crate::entity::mounts::MOB_VEHICLE;
        let mut w = player_world();
        let mut p = looking_at_vehicles();
        let action = UseContext { sneaking: true, others: &[], spare_block: false };
        let mut e = Entities::new(1);
        e.spawn(MobKind::Cow, p.player.pos - DVec3::Z * 2.);
        e.spawn(MobKind::Horse, p.player.pos + DVec3::X * 2.);
        e.mobs[1].mount.as_mut().unwrap().tame = true;
        e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, p.player.pos + DVec3::Z * 3.);
        e.minecarts[0].leash = Some(Leash::Player(p.id));
        e.mobs[0].leash = Some(Leash::Player(PlayerId(4)));
        let lead = Some(Stack::new(Item::LEAD, 1));
        p.inventory.slots[0] = lead;
        assert_eq!(p.use_held(0, &mut w, &mut e, &action).unwrap().unwrap().used, Used::Animal);
        let horse = e.mobs[1].uid;
        assert_ne!(horse, 0);
        assert_eq!(e.minecarts[0].leash, Some(Leash::Mob(horse)));
        assert_eq!(p.inventory.get(0), lead);
        let id = MOB_VEHICLE | horse;
        assert_eq!(p.use_held(1, &mut w, &mut e, &action).unwrap().unwrap().used, Used::OpenVehicle(id));
        assert_eq!(e.vehicle_container(p.player.eye(), p.player.forward().as_dvec3(), p.entity_reach()), Some(id));
        p.inventory.slots[0] = Some(Stack::new(Item::SHEARS, 1));
        assert_eq!(p.use_held(0, &mut w, &mut e, &action).unwrap().unwrap().used, Used::Animal);
        assert_eq!(e.minecarts[0].leash, None);
        assert_eq!(e.mobs[0].leash, Some(Leash::Player(PlayerId(4))));
        assert_eq!(leads(&e), 1);
    }

    #[test]
    fn sneak_use_cannot_reach_storage_or_leads_through_a_cow() {
        let mut w = player_world();
        let action = UseContext { sneaking: true, others: &[], spare_block: false };
        for chest_boat in [true, false] {
            let mut p = looking_at_vehicles();
            let mut e = Entities::new(1);
            let behind = p.player.pos + DVec3::X * 2.65;
            e.spawn(MobKind::Cow, p.player.pos + DVec3::X * 1.15);
            if chest_boat {
                e.minecarts.push(Minecart::new(5, CartKind::Boat { wood: 0, chest: true }, behind));
            } else {
                e.spawn(MobKind::Horse, behind);
                e.mobs[1].mount.as_mut().unwrap().tame = true;
            }
            let (eye, dir, reach) = (p.player.eye(), p.player.forward().as_dvec3(), p.entity_reach());
            assert_eq!(e.vehicle_container(eye, dir, reach), None);
            assert_eq!(e.use_boat_leash(eye, dir, reach, p.id, Some(Item::LEAD), false, true), None);
            assert!(p.use_held(0, &mut w, &mut e, &action).unwrap().is_none());
            let lead = Some(Stack::new(Item::LEAD, 1));
            p.inventory.slots[0] = lead;
            e.mobs[0].leash = Some(Leash::Player(PlayerId(4)));
            assert!(p.use_held(0, &mut w, &mut e, &action).unwrap().is_none());
            assert_eq!(e.mobs[0].leash, Some(Leash::Player(PlayerId(4))));
            assert_eq!(p.inventory.get(0), lead);
            e.mobs[0].leash = None;
            assert_eq!(p.use_held(0, &mut w, &mut e, &action).unwrap().unwrap().used, Used::Animal);
            assert_eq!(e.mobs[0].leash, Some(Leash::Player(p.id)));
            assert!(p.inventory.get(0).is_none());
            assert!(e.minecarts.iter().all(|c| c.leash.is_none()));
            assert!(e.mobs[1..].iter().all(|m| m.leash.is_none()));
            assert_eq!(leads(&e), 0);
        }
    }

    #[test]
    fn removing_a_boat_lead_does_not_post_another_interaction_on_the_hidden_mob() {
        let mut w = player_world();
        w.set_entity_listeners(true);
        let mut p = looking_at_vehicles();
        let mut e = Entities::new(1);
        e.spawn(MobKind::Horse, p.player.pos + DVec3::X * 2.8);
        let at = p.player.pos + DVec3::new(1.35, 0.7, 0.);
        e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, at);
        e.minecarts[0].leash = Some(Leash::Player(p.id));
        let action = UseContext { sneaking: false, others: &[], spare_block: false };
        assert_eq!(p.use_held(0, &mut w, &mut e, &action).unwrap().unwrap().used, Used::Animal);
        assert!(e.minecarts[0].leash.is_none());
        assert_eq!(e.sculk.events.len(), 1);
        assert_eq!(e.sculk.events[0].1, GameEvent::EntityInteract);
        assert!(w.take_entity_game_events().iter().all(|event| event.event != GameEvent::EntityInteract));
    }

    #[test]
    fn a_boat_blocks_naming_and_shearing_the_horse_behind_it() {
        let mut w = player_world();
        let tag = Stack { name: StackName::new("Fern").unwrap(), ..Stack::new(Item::NAME_TAG, 1) };
        for (chest, sneaking) in [(false, true), (true, true), (false, false), (true, false)] {
            let action = UseContext { sneaking, others: &[], spare_block: false };
            for held in [tag, Stack::new(Item::SHEARS, 1)] {
                let mut p = looking_at_vehicles();
                let mut e = Entities::new(1);
                e.spawn(MobKind::Horse, p.player.pos + DVec3::X * 2.8);
                e.mobs[0].mount.as_mut().unwrap().tame = true;
                e.mobs[0].leash = Some(Leash::Player(PlayerId(4)));
                assert_eq!(p.mob_target_with(&w, &e, 0), Some(0));
                let at = p.player.pos + DVec3::new(1.35, 0.7, 0.);
                let id = e.spawn_cart(CartKind::Boat { wood: 0, chest }, at);
                p.inventory.slots[0] = Some(held);
                let used = p.use_held(0, &mut w, &mut e, &action).unwrap().map(|u| u.used);
                let expected = if sneaking { chest.then_some(Used::OpenVehicle(id)) } else { Some(Used::Mounted(id)) };
                assert_eq!(used, expected);
                assert_eq!(p.inventory.get(0), Some(held));
                assert_eq!(e.mobs[0].name.as_str(), None);
                assert_eq!(e.mobs[0].leash, Some(Leash::Player(PlayerId(4))));
                assert!(e.pending_sounds.is_empty());
                assert_eq!(leads(&e), 0);
            }
        }
    }

    #[test]
    fn a_sneak_click_transfers_a_boat_before_opening_vehicle_storage() {
        use crate::entity::mounts::MOB_VEHICLE;
        let mut w = player_world();
        let mut p = PlayerSession::new(PlayerId(3), DVec3::new(5.5, 1., 5.5));
        let action = UseContext { sneaking: true, others: &[], spare_block: false };
        let at = p.player.pos + DVec3::X * 2.;
        p.player.pitch = -0.55;
        for chest_boat in [false, true] {
            let mut e = Entities::new(1);
            let mut led = Minecart::new(5, CartKind::Boat { wood: 0, chest: false }, p.player.pos + DVec3::Z * 3.);
            led.leash = Some(Leash::Player(p.id));
            e.minecarts.push(led);
            let (holder, vehicle) = if chest_boat {
                e.minecarts.push(Minecart::new(6, CartKind::Boat { wood: 0, chest: true }, at));
                (Leash::Boat(6), 6)
            } else {
                e.spawn(MobKind::Cow, p.player.pos - DVec3::Z * 2.);
                e.spawn(MobKind::Horse, at);
                e.mobs[1].mount.as_mut().unwrap().tame = true;
                // Naming still wins over a transfer on a mob.
                let tag = Stack { name: StackName::new("Fern").unwrap(), ..Stack::new(Item::NAME_TAG, 1) };
                p.inventory.slots[0] = Some(tag);
                assert_eq!(p.use_held(0, &mut w, &mut e, &action).unwrap().unwrap().used, Used::Animal);
                assert_eq!(e.mobs[0].name.as_str(), None);
                assert_eq!(e.mobs[1].name.as_str(), Some("Fern"));
                assert_eq!(e.minecarts[0].leash, Some(Leash::Player(p.id)));
                (Leash::Mob(e.mobs[1].uid), MOB_VEHICLE | e.mobs[1].uid)
            };
            assert_eq!(p.use_held(0, &mut w, &mut e, &action).unwrap().unwrap().used, Used::Animal);
            assert_eq!(e.minecarts[0].leash, Some(holder));
            assert_eq!(p.use_held(0, &mut w, &mut e, &action).unwrap().unwrap().used, Used::OpenVehicle(vehicle));
            // Tie the holder as well. Cutting both ropes should still
            // make one snip and wear the shears only once.
            p.inventory.slots[0] = Some(Stack::new(Item::LEAD, 1));
            assert_eq!(p.use_held(0, &mut w, &mut e, &action).unwrap().unwrap().used, Used::Animal);
            assert!(p.inventory.get(0).is_none());
            e.pending_sounds.clear();
            p.inventory.slots[0] = Some(Stack::new(Item::SHEARS, 1));
            assert_eq!(p.use_held(0, &mut w, &mut e, &action).unwrap().unwrap().used, Used::Animal);
            assert_eq!(p.inventory.get(0).unwrap().damage, 1);
            assert!(e.minecarts.iter().all(|c| c.leash.is_none()));
            assert!(e.mobs.iter().all(|m| m.leash.is_none()));
            assert_eq!(leads(&e), 2);
            assert!(matches!(
                &e.pending_sounds[..],
                [EntityEvent::Sound { sound: MobSound::Lead(Cue::ShearsSnip), .. }]
            ));
            p.inventory.slots[0] = None;
        }
    }

    /// `Leashable.canHaveALeashAttachedTo` measures from box centre to
    /// box centre and rechecks eligibility at transfer time.
    #[test]
    fn a_mixed_group_transfers_only_the_players_eligible_leads_in_reach() {
        let mut e = Entities::new(1);
        let (owner, other) = (PlayerId(3), PlayerId(4));
        for kind in [MobKind::Cow, MobKind::Sheep, MobKind::Wolf] {
            e.spawn(kind, DVec3::Y);
            e.mobs.last_mut().unwrap().leash = Some(Leash::Player(owner));
        }
        e.mobs[2].angry_player = Some(other);
        let center = e.mobs[0].box_center();
        for (id, distance, by) in [(1, 12., owner), (2, 12.01, owner), (3, 2., other)] {
            let mut boat = Minecart::new(id, CartKind::Boat { wood: 0, chest: false }, center + DVec3::X * distance);
            boat.pos.y -= boat.shape().height * 0.5;
            boat.leash = Some(Leash::Player(by));
            e.minecarts.push(boat);
        }
        assert!(e.tie_led_mobs_to(0, owner));
        let cow = Some(Leash::Mob(e.mobs[0].uid));
        assert_eq!(e.mobs[0].leash, Some(Leash::Player(owner)), "the holder cannot leash itself");
        assert_eq!(e.mobs[1].leash, cow);
        assert_eq!(e.mobs[2].leash, Some(Leash::Player(owner)), "the wolf is now angry");
        assert_eq!(e.minecarts[0].leash, cow);
        assert_eq!(e.minecarts[1].leash, Some(Leash::Player(owner)));
        assert_eq!(e.minecarts[2].leash, Some(Leash::Player(other)));
        assert!(!e.tie_led_mobs_to(0, owner));
        assert_eq!(e.pending_sounds.len(), 1);
        assert_eq!(e.sculk.events.len(), 1);
        assert_eq!(e.sculk.events[0].1, GameEvent::EntityAction);
        assert_eq!(leads(&e), 0);

        // One snip cuts the cow's own lead and both attachments. The
        // out-of-reach boat and the other player's boat stay in hand.
        assert!(e.shear_leashes(0, Some(owner)));
        assert_eq!(e.mobs[0].leash, None);
        assert_eq!(e.mobs[1].leash, None);
        assert_eq!(e.minecarts[0].leash, None);
        assert_eq!(e.minecarts[1].leash, Some(Leash::Player(owner)));
        assert_eq!(e.minecarts[2].leash, Some(Leash::Player(other)));
        assert_eq!(leads(&e), 3);
        assert!(!e.shear_leashes(0, Some(owner)));
        assert_eq!(e.pending_sounds.len(), 2);
        assert_eq!(e.sculk.events.len(), 2);
        assert_eq!(e.sculk.events[1].1, GameEvent::Shear);
    }

    /// A sneaking player ties the mobs they lead to another leashable,
    /// grown mob; shears on that mob cut every lead on it.
    #[test]
    fn sneaking_ties_led_mobs_to_a_mob_and_shears_cut_them() {
        let mut e = Entities::new(1);
        for x in [0.0, 1.5] {
            e.spawn(MobKind::Sheep, DVec3::new(x, 1.0, 0.0));
        }
        e.spawn(MobKind::Horse, DVec3::new(4.0, 1.0, 0.0));
        e.spawn(MobKind::Horse, DVec3::new(4.0, 1.0, 3.0));
        e.ensure_mob_ids();
        for i in 0..2 {
            e.use_animal(i, Some(Stack::new(Item::LEAD, 1)), PlayerId(3));
        }
        e.mobs[3].baby = true;
        assert!(!e.tie_led_mobs_to(3, PlayerId(3)), "not to a baby");
        assert!(e.tie_led_mobs_to(2, PlayerId(3)));
        let horse = e.mobs[2].uid;
        assert!(e.mobs[..2].iter().all(|m| m.leash == Some(Leash::Mob(horse))));
        let w = Flat(Grid::flat(0));
        e.tick_leashes(0.05, &w, &ctx(DVec3::new(30.0, 1.0, 0.0)));
        assert!(e.mobs[..2].iter().all(|m| m.leash == Some(Leash::Mob(horse))), "held by the horse");
        assert!(e.shear_leashes(2, Some(PlayerId(3))));
        assert!(e.mobs.iter().all(|m| m.leash.is_none()));
        assert_eq!(leads(&e), 2);
        // A dead holder drops the lead at once.
        e.use_animal(0, Some(Stack::new(Item::LEAD, 1)), PlayerId(3));
        e.tie_led_mobs_to(2, PlayerId(3));
        e.mobs[2].health = 0.0;
        e.mobs[2].dying = Some(0.0);
        e.tick_leashes(0.05, &w, &ctx(DVec3::new(30.0, 1.0, 0.0)));
        assert_eq!(e.mobs[0].leash, None);
    }

    /// `restoreLeashFromSave`: a lead whose holder never comes back drops
    /// once the mob has waited 100 ticks.
    #[test]
    fn a_missing_holder_drops_the_lead_after_a_hundred_ticks() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Cow, DVec3::new(2.0, 1.0, 0.0));
        e.mobs[0].leash = Some(Leash::Player(PlayerId(9)));
        let w = Flat(Grid::flat(0));
        let c = ctx(DVec3::new(2.0, 1.0, 3.0));
        for _ in 0..MISSING_HOLDER_TICKS {
            e.tick_leashes(0.05, &w, &c);
        }
        assert!(e.mobs[0].leash.is_some());
        e.tick_leashes(0.05, &w, &c);
        assert_eq!(e.mobs[0].leash, None);
        assert_eq!(leads(&e), 1);
    }

    /// Java 26.3 `canBeLeashed`.
    #[test]
    fn leashability_follows_can_be_leashed() {
        let mut e = Entities::new(1);
        for kind in [MobKind::Bee, MobKind::Squid, MobKind::HappyGhast, MobKind::SkeletonHorse, MobKind::Hoglin] {
            e.spawn(kind, DVec3::Y);
            assert!(e.mobs.last().unwrap().can_be_leashed(false), "{kind:?}");
        }
        for kind in [MobKind::Villager, MobKind::Panda, MobKind::Turtle, MobKind::Bat, MobKind::Cod, MobKind::Zombie] {
            e.spawn(kind, DVec3::Y);
            assert!(!e.mobs.last().unwrap().can_be_leashed(false), "{kind:?}");
        }
        e.spawn(MobKind::Wolf, DVec3::Y);
        e.mobs.last_mut().unwrap().angry_player = Some(PlayerId(1));
        assert!(!e.mobs.last().unwrap().can_be_leashed(false), "an angry wolf");
    }

    /// Review fix N2: a camel husk carrying a husk refuses a lead
    /// (`isMobControlled`), and one carrying a second player doesn't.
    #[test]
    fn a_mount_refuses_a_lead_while_a_mob_rides_it() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::CamelHusk, DVec3::Y);
        e.spawn(MobKind::Husk, DVec3::Y);
        e.ensure_mob_ids();
        let lead = Some(Stack::new(Item::LEAD, 1));
        e.mobs[0].mount.as_mut().unwrap().passenger = Some(PlayerId(2));
        assert!(!e.mob_controlled(0), "a player in the rear seat doesn't steer it");
        assert!(e.mobs[0].can_be_leashed(e.mob_controlled(0)));
        e.mobs[0].mount.as_mut().unwrap().passenger = None;
        e.mobs[1].riding = Some(crate::entity::mounts::MOB_VEHICLE | e.mobs[0].uid);
        assert!(e.mob_controlled(0));
        assert_eq!(e.use_lead_or_name(0, lead, PlayerId::HOST, false), None, "the husk steers it");
        assert_eq!(e.mobs[0].leash, None);
        e.mobs[1].riding = None;
        assert_eq!(e.use_lead_or_name(0, lead, PlayerId::HOST, false), Some(true), "its rider got off");
    }

    /// R11b: a sneaking player's use on a boat ties the mobs and boats they
    /// lead to it (`Entity.interact`); the mob's rope runs to the boat's
    /// rope hold (`eyeHeight * 0.7` up), and the lead saves as `boat` (older
    /// saves have none).
    #[test]
    fn sneaking_ties_led_mobs_and_boats_to_a_boat() {
        let mut e = Entities::new(1);
        e.minecarts.push(Minecart::new(5, CartKind::Boat { wood: 0, chest: false }, DVec3::new(0.5, 1.0, 0.5)));
        e.minecarts.push(Minecart::new(6, CartKind::Boat { wood: 1, chest: false }, DVec3::new(0.5, 1.0, 4.5)));
        e.minecarts[1].leash = Some(Leash::Player(PlayerId(3)));
        e.spawn(MobKind::Cow, DVec3::new(3.5, 1.0, 0.5));
        e.ensure_mob_ids();
        e.mobs[0].leash = Some(Leash::Player(PlayerId(3)));
        let eye = DVec3::new(0.5, 1.4, -2.5);
        assert_eq!(e.use_boat_leash(eye, DVec3::Z, 5.0, PlayerId(3), None, false, true), Some(false));
        assert_eq!(e.mobs[0].leash, Some(Leash::Boat(5)));
        assert_eq!(e.minecarts[1].leash, Some(Leash::Boat(5)), "a led boat too");
        assert_eq!(e.minecarts[0].leash, None);
        assert!(
            e.pending_sounds.iter().any(|s| matches!(s, EntityEvent::Sound { sound: MobSound::Lead(Cue::Tied), .. }))
        );
        // Nothing led: the use falls through to boarding.
        assert_eq!(e.use_boat_leash(eye, DVec3::Z, 5.0, PlayerId(4), None, false, true), None);
        let w = Flat(Grid::flat(0));
        e.tick_leashes(0.05, &w, &ctx(DVec3::new(30.0, 1.0, 0.0)));
        assert_eq!(e.mobs[0].leash, Some(Leash::Boat(5)), "held by the boat, not the far player");
        let rope = e.mobs[0].leash_pos.unwrap();
        assert!((rope - DVec3::new(0.5, 1.0 + BOAT_ROPE_HOLD, 0.5)).length() < 1e-9);
        // Saves: the mob's lead and a boat's line.
        assert_eq!(load_leash(&save_leash(Some(Leash::Boat(5)))), Some(Leash::Boat(5)));
        assert_eq!(leash_from_code(&leash_code(Leash::Boat(5))), Some(Leash::Boat(5)));
        let back = Minecart::deserialize(&e.minecarts[1].serialize()).unwrap();
        assert_eq!(back.leash, Some(Leash::Boat(5)));
        assert_eq!(load_leash(&json!({"mob": 7})), Some(Leash::Mob(7)), "older leads load as before");
        // The boat unloaded (missing): the lead drops after the missing
        // holder's wait.
        let boat = e.minecarts.remove(0);
        for _ in 0..=MISSING_HOLDER_TICKS {
            e.tick_leashes(0.05, &w, &ctx(DVec3::new(3.0, 1.0, 0.0)));
        }
        assert_eq!(e.mobs[0].leash, None);
        // R11c: destroyed, it drops its tied mobs' and boats' leads at once,
        // each with its lead item.
        e.minecarts.insert(0, boat);
        e.mobs[0].leash = Some(Leash::Boat(5));
        e.minecarts[1].leash = Some(Leash::Boat(5));
        let items = e.items.len();
        e.clear_cart_for_test(5);
        assert_eq!((e.mobs[0].leash, e.minecarts[1].leash), (None, None));
        assert_eq!(e.items.len(), items + 2, "two leads dropped");
    }

    /// Boats take leads, are pulled by them, snap at 12 and save them.
    #[test]
    fn boats_take_leads_and_keep_them_in_saves() {
        let mut e = Entities::new(1);
        e.minecarts.push(Minecart::new(1, CartKind::Boat { wood: 0, chest: false }, DVec3::new(0.5, 1.0, 0.5)));
        let eye = DVec3::new(0.5, 1.4, -2.5);
        let lead = Some(Item::LEAD);
        assert_eq!(e.use_boat_leash(eye, DVec3::Z, 5.0, PlayerId(3), None, false, false), None, "boarding instead");
        assert_eq!(e.use_boat_leash(eye, DVec3::Z, 5.0, PlayerId(3), lead, false, false), Some(true));
        assert_eq!(e.minecarts[0].leash, Some(Leash::Player(PlayerId(3))));
        let line = e.minecarts[0].serialize();
        let back = Minecart::deserialize(&line).unwrap();
        assert_eq!(back.leash, Some(Leash::Player(PlayerId(3))));
        let w = Flat(Grid::flat(0));
        e.tick_boat_leashes(0.05, &w, &ctx(DVec3::new(9.5, 1.0, 0.5)));
        assert!(e.minecarts[0].vel.x > 0.0, "towed toward the player");
        assert!(e.use_fence_knot_by(PlayerId(3), DVec3::new(1.0, 1.9, 1.0), false, IVec3::new(2, 1, 2)));
        assert_eq!(e.minecarts[0].leash, Some(Leash::Fence(IVec3::new(2, 1, 2))));
        let back = Minecart::deserialize(&e.minecarts[0].serialize()).unwrap();
        assert_eq!(back.leash, Some(Leash::Fence(IVec3::new(2, 1, 2))));
        e.minecarts[0].leash = Some(Leash::Player(PlayerId(3)));
        e.tick_boat_leashes(0.05, &w, &ctx(DVec3::new(20.5, 1.0, 0.5)));
        assert_eq!(e.minecarts[0].leash, None);
        assert_eq!(leads(&e), 1);
        // A boat line from before leads still loads, without one.
        let mut plain = Minecart::new(2, CartKind::Boat { wood: 0, chest: false }, DVec3::ZERO);
        plain.leash = None;
        assert_eq!(Minecart::deserialize(&plain.serialize()).unwrap().leash, None);
        assert!(Minecart::deserialize(&(plain.serialize() + ",x7")).is_none());
    }

    #[test]
    fn mob_leashes_save_by_uid() {
        let mut m = Mob::new(MobKind::Cow, DVec3::Y, 0.0);
        m.leash = Some(Leash::Mob(77));
        let mut back = Mob::new(MobKind::Cow, DVec3::Y, 0.0);
        load(&mut back, &save(&m));
        assert_eq!(back.leash, Some(Leash::Mob(77)));
        assert!(back.persistent);
        assert_eq!(
            leash_from_code(&leash_code(Leash::Fence(IVec3::new(-4, 70, 9)))),
            Some(Leash::Fence(IVec3::new(-4, 70, 9)))
        );
        assert_eq!(leash_from_code("m0"), None);
    }

    #[test]
    fn hostile_mobs_cannot_be_leashed() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Zombie, DVec3::Y);
        assert_eq!(e.use_lead_or_name(0, Some(Stack::new(Item::LEAD, 1)), PlayerId(3), false), None);
    }

    #[test]
    fn name_tags_need_a_name_and_names_survive_saves() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Cow, DVec3::Y);
        assert_eq!(e.use_lead_or_name(0, Some(Stack::new(Item::NAME_TAG, 1)), PlayerId(3), false), None);
        let tag = Stack { name: StackName::new("Bessie").unwrap(), ..Stack::new(Item::NAME_TAG, 1) };
        assert_eq!(e.use_lead_or_name(0, Some(tag), PlayerId(3), false), Some(true));
        assert!(e.mobs[0].persistent);
        e.mobs[0].leash = Some(Leash::Fence(IVec3::new(4, 5, -6)));
        let mut m = Mob::new(MobKind::Cow, DVec3::Y, 0.0);
        load(&mut m, &save(&e.mobs[0]));
        assert_eq!(m.name.as_str(), Some("Bessie"));
        assert_eq!(m.leash, Some(Leash::Fence(IVec3::new(4, 5, -6))));
        assert!(m.persistent);
    }
}
