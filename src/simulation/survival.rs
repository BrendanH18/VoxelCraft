//! Survival health rules: fall damage, drowning, hunger, natural
//! regeneration and death. Pure logic with no world or rendering access, so it is unit
//! tested below; `Game` feeds it the player's surroundings every frame.

use super::difficulty::Difficulty;

/// 10 hearts, in half-heart units.
pub const MAX_HEALTH: f32 = 20.0;
/// Seconds of air (Minecraft's 300 ticks).
pub const MAX_AIR: f32 = 15.0;
pub const AIR_BUBBLES: u32 = 10;
/// Seconds of air regained per second out of water.
const AIR_REFILL_RATE: f32 = 4.0;
const DROWN_DAMAGE: f32 = 2.0;
const DROWN_INTERVAL: f32 = 1.0;
/// Damage per hit while in lava; hurt immunity spaces hits 0.5 s apart.
const LAVA_DAMAGE: f32 = 4.0;
/// v1.14 Track 3: `LivingEntity.onBelowWorld`'s `out_of_world` damage each
/// tick, which the hurt cooldown spaces as well.
pub const VOID_DAMAGE: f32 = 4.0;
/// Full hunger bar, in half drumsticks.
pub const MAX_FOOD: f32 = 20.0;
/// Hunger and saturation of a fresh player (Minecraft's).
const START_SATURATION: f32 = 5.0;
/// Exhaustion that costs one point of saturation (or food).
const EXHAUSTION_PER_POINT: f32 = 4.0;
/// Health regenerates from this much food, and starvation hurts at zero.
const REGEN_FOOD: f32 = 18.0;
/// Seconds between natural regeneration (or starvation) ticks, and between
/// the fast heals of a full, saturated bar.
const FOOD_TICK: f32 = 4.0;
const FAST_FOOD_TICK: f32 = 0.5;
/// Sprinting needs more food than this.
pub const SPRINT_FOOD: f32 = 6.0;
/// Exhaustion per action (Minecraft's).
pub const EXHAUST_SPRINT_PER_BLOCK: f32 = 0.1;
pub const EXHAUST_SWIM_PER_BLOCK: f32 = 0.01;
pub const EXHAUST_JUMP: f32 = 0.05;
pub const EXHAUST_SPRINT_JUMP: f32 = 0.2;
pub const EXHAUST_ATTACK: f32 = 0.1;
pub const EXHAUST_DAMAGE: f32 = 0.1;
pub const EXHAUST_MINE: f32 = 0.005;
/// After a hit, further damage only applies the amount exceeding it for
/// this long (Minecraft's 10-tick hurt immunity), so mobs hitting every
/// frame do not stack.
pub const INVULNERABLE: f32 = 0.5;
/// Blocks a player can fall without taking damage.
const SAFE_FALL: f64 = 3.0;

pub const CAUSE_FALL: &str = "fell from a high place";
pub const CAUSE_DROWN: &str = "drowned";
pub const CAUSE_LAVA: &str = "tried to swim in lava";
pub const CAUSE_FIRE: &str = "burned to death";
pub const CAUSE_STARVE: &str = "starved to death";
pub const CAUSE_STALACTITE: &str = "was skewered by a falling stalactite";
pub const CAUSE_FREEZE: &str = "froze to death";
pub const CAUSE_MAGIC: &str = "was killed by magic";

/// Damage left after armor worth `points` with `toughness` (Java's
/// `CombatRules.getDamageAfterAbsorb`): each point blocks 4%, up to 80%,
/// though big hits punch through some of it, less so through tough armor.
pub fn armor_reduce(amount: f32, points: u32, toughness: f32) -> f32 {
    let points = points as f32;
    let defense = (points - amount / (2.0 + toughness / 4.0)).max(points / 5.0).min(20.0);
    amount * (1.0 - defense / 25.0)
}

/// [`armor_reduce`] with the weapon's `armor_effectiveness` change (Breach:
/// -0.15 a level), as Java's `CombatRules.getDamageAfterAbsorb` applies it:
/// added to the armor fraction, then clamped to 0..1.
pub fn armor_reduce_with(amount: f32, points: u32, toughness: f32, effectiveness: f32) -> f32 {
    if effectiveness == 0.0 {
        return armor_reduce(amount, points, toughness);
    }
    let points = points as f32;
    let defense = (points - amount / (2.0 + toughness / 4.0)).max(points / 5.0).min(20.0);
    amount * (1.0 - (defense / 25.0 + effectiveness).clamp(0.0, 1.0))
}

/// Knockback left after Java's knockback resistance (0.1 per Netherite
/// piece; 1 or more cancels it).
pub fn knockback_taken(knockback: glam::DVec3, resistance: f32) -> glam::DVec3 {
    knockback * (1.0 - resistance as f64).max(0.0)
}

/// Damage for landing after falling `distance` blocks.
pub fn fall_damage(distance: f64) -> f32 {
    // The epsilon (above the collision skin) keeps exact block drops from
    // rounding down a point.
    (distance - SAFE_FALL + 1e-4).floor().max(0.0) as f32
}

/// Java `HayBlock.fallOn` damage multiplier for a fall onto a hay bale.
pub const HAY_FALL_MULTIPLIER: f32 = 0.2;

/// Damage for landing on hay after falling `distance` blocks: Java's
/// `floor((distance + 1e-6 - 3) * (double)0.2f)`.
pub fn hay_fall_damage(distance: f64) -> f32 {
    scaled_fall_damage(distance, HAY_FALL_MULTIPLIER)
}

/// `LivingEntity.calculateFallDamage` with a block's `damageModifier`:
/// `floor((distance + 1e-6 - 3) * modifier)`.
pub fn scaled_fall_damage(distance: f64, modifier: f32) -> f32 {
    multiplied_fall_damage(distance, f64::from(modifier))
}

/// [`scaled_fall_damage`] with the block's modifier already multiplied by
/// `fall_damage_multiplier` (v1.8 Track 6).
pub fn multiplied_fall_damage(distance: f64, modifier: f64) -> f32 {
    ((distance + 1e-6 - SAFE_FALL) * modifier).floor().max(0.0) as f32
}

/// What the player is touching this frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Env {
    /// Feet height.
    pub y: f64,
    pub on_ground: bool,
    pub flying: bool,
    /// Body in water: breaks falls.
    pub in_water: bool,
    /// On a ladder: also breaks falls.
    pub climbing: bool,
    /// On a mount or in a vehicle, where nobody falls (`LivingEntity.rideTick`).
    pub riding: bool,
    /// v1.0 final F8: `FallLocation.getCurrentFallLocation`: the block at
    /// the last climbable cell held since standing on the ground, else
    /// water when in it.
    pub fall_location: Option<super::death_message::FallLocation>,
    /// Eyes under water: uses up air.
    pub head_in_water: bool,
    /// Respiration level of the worn helmet: air lasts `level + 1` times
    /// as long (Java skips a tick's loss with chance `level / (level + 1)`).
    pub respiration: u8,
    /// v1.8 Track 6: Fire Protection levels on the worn armour, which
    /// shorten burning (`burning_time`).
    pub fire_protection: u32,
    /// Worn turtle helmet renews ten seconds of Water Breathing while eyes are dry.
    pub turtle_helmet: bool,
    /// Body touching lava: burns.
    pub in_lava: bool,
    /// Touching lava when the movement tick began (`Entity.baseTick`'s
    /// fluid contact), which halves the fall distance before the move.
    pub lava_before_move: bool,
    pub in_fire: bool,
    /// Touching soul fire, which burns twice as hard (Java's 2 damage).
    pub in_soul_fire: bool,
    pub on_magma: bool,
    /// Fire damage of a lit campfire the body touches (`CampfireBlock.entityInside`).
    pub campfire: f32,
    /// v1.14 Track 3: more than 64 blocks under the world
    /// (`Entity.checkBelowWorld`).
    pub below_world: bool,
    /// The eyes are inside a suffocating block (`LivingEntity.isInWall`).
    pub in_wall: bool,
    /// Touching a cactus.
    pub cactus: bool,
    /// Moving through a grown sweet berry bush.
    pub berries: bool,
    /// Damage of a stalactite that landed on the body this tick.
    pub stalactite: f32,
    /// Standing on a hay bale, which cushions a landing.
    pub on_hay: bool,
    /// HoneyBlock.fallOn uses the same 0.2f multiplier as hay.
    pub on_honey: bool,
    /// v0.16 Track D: `Block.fallOn`'s `fallDistanceReduction` of the block
    /// landed on (0.5 for a shelf mushroom): the fall counts that much less.
    pub fall_reduction: f32,
    /// v1.0 gap Track 1: standing on an upward pointed dripstone tip, whose
    /// `fallOn` adds 2.5 blocks to the fall and doubles its damage, typed
    /// `stalagmite`.
    pub on_stalagmite: bool,
    /// Landing on a slime block. Java 26.3's `SlimeBlock.fallOn` multiplies
    /// the damage by zero, and when sneaking suppresses the bounce it
    /// returns without calling `causeFallDamage` at all.
    pub on_slime: bool,
    pub in_powder_snow: bool,
    pub on_powder_snow: bool,
    pub freeze_immune: bool,
    pub frost_walker: bool,
    /// Exposed to rain: extinguishes the player like body water does.
    pub wet: bool,
    /// Horizontal distance moved this frame, and whether sprinting /
    /// jumping (hunger).
    pub moved: f64,
    pub sprinting: bool,
    pub jumped: bool,
    /// v0.16 Track B: gliding on elytra, the vertical motion in blocks per
    /// tick, and the `fly_into_wall` damage the glide took this tick.
    pub fall_flying: bool,
    pub fall_speed: f64,
    pub kinetic: f32,
}

/// Damage produced by one [`Vitals::tick`]; the caller applies it through
/// its single damage entry point.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hurts {
    /// Blocks fallen by a landing this tick (0 otherwise), for trampling.
    pub landed: f64,
    /// v1.14 Track 8: `calculateFallPower` of that landing in whole blocks,
    /// for its dust.
    pub landing_power: f64,
    pub fall: f32,
    pub drown: f32,
    pub lava: f32,
    /// Standing in a fire block (`in_fire`).
    pub fire: f32,
    /// Lingering burning damage (`on_fire`) bypasses armor; contact fire does not.
    pub burn: f32,
    /// Standing on magma without Frost Walker (`hot_floor`).
    pub hot_floor: f32,
    /// Touching a lit campfire (`campfire`).
    pub campfire: f32,
    /// v1.14 Track 3: under the world, in Creative too (`out_of_world`).
    pub void: f32,
    /// Smothering in a block (`in_wall`).
    pub in_wall: f32,
    /// Touching a cactus (`cactus`).
    pub cactus: f32,
    /// Moving through a sweet berry bush (`sweet_berry_bush`).
    pub berries: f32,
    pub starve: f32,
    pub freeze: f32,
    /// A falling stalactite (`DamageTypes.FALLING_STALACTITE`).
    pub stalactite: f32,
    /// A landing on an upward dripstone tip (`DamageTypes.STALAGMITE`).
    pub stalagmite: f32,
    /// v0.16 Track B: a glide into a wall (`fly_into_wall`).
    pub kinetic: f32,
    /// v1.0 R2: Poison's hit this tick (`PoisonMobEffect.applyEffectTick`:
    /// `hurtServer(magic, 1)` while health is above 1), which adapters send
    /// through the full hurt path: hurt cooldown, protection, Resistance,
    /// absorption, Infested.
    pub poison: f32,
    /// v1.0 R2: Wither's hit this tick (`hurtServer(wither, 1)`), the same way.
    pub wither: f32,
    /// v1.0 R2: a kept Instant Damage's hit this tick (`/effect give`;
    /// `HealOrHarmMobEffect`'s `hurtServer(magic, 6 << amplifier)`).
    pub magic: f32,
}

/// Minecraft's hunger: a food bar backed by a hidden saturation buffer that
/// drains first, both worn down by exhaustion from activity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hunger {
    /// 0..=MAX_FOOD, in half drumsticks.
    pub food: f32,
    /// 0..=food.
    pub saturation: f32,
    /// Accumulated effort; every 4 points cost a point of saturation or food.
    pub exhaustion: f32,
    /// Counts up to the next regeneration or starvation tick.
    timer: f32,
    /// The world is Peaceful, where exhaustion spends saturation but never
    /// food (Java's `FoodData.tick` skips that step on Peaceful).
    peaceful: bool,
}

impl Default for Hunger {
    fn default() -> Self {
        Self { food: MAX_FOOD, saturation: START_SATURATION, exhaustion: 0.0, timer: 0.0, peaceful: false }
    }
}

impl Hunger {
    /// Restore saved hunger values within their limits and restart the regeneration timer.
    /// Reset to fresh-player defaults if any saved value is non-finite.
    pub fn restore(food: f32, saturation: f32, exhaustion: f32) -> Self {
        if !food.is_finite() || !saturation.is_finite() || !exhaustion.is_finite() {
            return Self::default();
        }
        let food = food.clamp(0.0, MAX_FOOD);
        Self {
            food,
            saturation: saturation.clamp(0.0, food),
            exhaustion: exhaustion.clamp(0.0, EXHAUSTION_PER_POINT),
            timer: 0.0,
            peaceful: false,
        }
    }

    /// Spend accumulated effort in four-point units, draining saturation before food.
    pub fn exhaust(&mut self, amount: f32) {
        self.exhaustion += amount;
        while self.exhaustion >= EXHAUSTION_PER_POINT {
            self.exhaustion -= EXHAUSTION_PER_POINT;
            if self.saturation > 0.0 {
                self.saturation = (self.saturation - 1.0).max(0.0);
            } else if !self.peaceful {
                self.food = (self.food - 1.0).max(0.0);
            }
        }
    }

    /// Whether eating would do anything (Minecraft won't let you eat full).
    pub fn can_eat(&self) -> bool {
        self.food < MAX_FOOD
    }

    /// Add food and saturation, capping food at its maximum and saturation at current food.
    pub fn eat(&mut self, food: u8, saturation: f32) {
        self.food = (self.food + food as f32).min(MAX_FOOD);
        self.saturation = (self.saturation + saturation).min(self.food);
    }

    /// Whether food exceeds the survival sprint threshold of six points.
    pub fn can_sprint(&self) -> bool {
        self.food > SPRINT_FOOD
    }

    /// Advances regeneration and starvation; returns (health healed,
    /// starvation damage).
    fn tick(
        &mut self,
        dt: f32,
        (health, max_health): (f32, f32),
        difficulty: Difficulty,
        natural_regeneration: bool,
    ) -> (f32, f32) {
        let hurt = health < max_health;
        if natural_regeneration && self.food >= MAX_FOOD && self.saturation > 0.0 && hurt {
            // Full and saturated: heal fast, paying in saturation.
            self.timer += dt;
            if self.timer >= FAST_FOOD_TICK {
                self.timer = 0.0;
                let spend = self.saturation.min(6.0);
                self.exhaust(spend);
                return (spend / 6.0, 0.0);
            }
        } else if natural_regeneration && self.food >= REGEN_FOOD && hurt {
            self.timer += dt;
            if self.timer >= FOOD_TICK {
                self.timer = 0.0;
                self.exhaust(6.0);
                return (1.0, 0.0);
            }
        } else if self.food <= 0.0 {
            self.timer += dt;
            if self.timer >= FOOD_TICK {
                self.timer = 0.0;
                return (0.0, if health > difficulty.starvation_floor() { 1.0 } else { 0.0 });
            }
        } else {
            self.timer = 0.0;
        }
        (0.0, 0.0)
    }
}

#[derive(Clone, Debug)]
pub struct Vitals {
    /// 0..=MAX_HEALTH, in half hearts.
    pub health: f32,
    /// Seconds of air left, 0..=MAX_AIR.
    pub air: f32,
    pub hunger: Hunger,
    /// Levels and points; a death drops some as orbs and loses the rest.
    pub xp: super::experience::Experience,
    /// Seconds before this player can throw another ender pearl.
    pub pearl_cooldown: f32,
    /// Seconds until another wind charge can be thrown (10 ticks).
    pub wind_charge_cooldown: f32,
    /// v0.16 Track A: seconds before more chorus fruit can be eaten
    /// (`useCooldown(1.0F)`).
    pub chorus_cooldown: f32,
    /// v1.0 final Track F4: seconds before a goat horn can be blown again
    /// (`InstrumentItem.use`'s 140-tick cooldown on the `goat_horn` item,
    /// which every instrument shares).
    pub horn_cooldown: f32,
    /// v1.14 Track 6: the cooldowns of stacks with their own `use_cooldown`.
    pub cooldowns: super::cooldowns::Cooldowns,
    /// Potion and other status effects.
    pub effects: super::effects::Effects,
    /// Seconds since the last damage (drives the hurt flash).
    since_damage: f32,
    /// v1.12 Track 7: the hurt cooldown running now was started by a hit
    /// of 0 that a raised shield stopped ([`Vitals::blocked_zero_hit`]),
    /// which neither flashes nor tilts the view. Not saved.
    blocked_window: bool,
    /// Seconds since health reached zero (Java's `deathTime`, in seconds).
    death_time: f32,
    drown_timer: f32,
    fire_left: f32,
    fire_timer: f32,
    /// Damage of the hit that started the current immunity window.
    last_damage: f32,
    /// False when the last hit that landed was a stronger hit inside an
    /// existing immunity window, which deals only the difference, without the
    /// default knockback (`hurtServer`'s flag); true otherwise.
    fresh_hit: bool,
    /// v1.2 Track 7: [`Vitals::hits_landed`].
    hits_landed: u32,
    /// Java's `fallDistance`: every downward movement adds to it until a
    /// reset (landing, water, climbing, flight), and a landing's damage is
    /// measured by it (v1.1 Track 2; earlier builds measured from the fall's
    /// peak). Saved with [`Vitals::fall_state`].
    critical_fall_distance: f64,
    previous_fall_y: Option<f64>,
    /// `LivingEntity.currentImpulseImpactPos` (its height): a mace smash's
    /// or a player's own wind charge's impact, below which a later landing's
    /// fall damage is measured. v1.0 round 2 R1: saved ([`Vitals::fall_state`]).
    impulse_impact_y: Option<f64>,
    /// `currentImpulseContextResetGraceTime`, in ticks.
    pub impulse_grace: u32,
    /// Set while dead: what killed the player.
    pub death: Option<String>,
    /// The damage type of the hit that killed the player, while it is known
    /// (not saved: a restored dead player keeps only the text).
    killed_by: Option<super::damage::DamageType>,
    /// v1.13 Track 5: who dealt that hit, or else has the kill credit.
    pub(crate) slain_by: Option<crate::entity::trident::Owner>,
    /// v1.0 gap Track 8f: the player the death message names ("was slain
    /// by" them) until the game puts in their profile name
    /// ([`Vitals::name_killer`]). v1.0 gap Track 8g: any attacker, mob or
    /// player, with how the message names them (a custom name, a named
    /// weapon, a kill credit). Not saved: a saved death keeps its text.
    pub killer: Option<super::death_message::Pending>,
    /// v1.0 gap Track 8g: `CombatTracker`, the hits that took health. Not
    /// saved (nor is Java's).
    pub combat: super::death_message::CombatTracker,
    /// v1.0 gap Track 8g: `lastHurtByPlayer` and `lastHurtByMob`, with the
    /// seconds each is remembered for, for the kill credit. Not saved.
    credit_player: Option<(crate::entity::PlayerId, f32)>,
    credit_mob: Option<(u32, f32)>,
    /// v1.0 gap Track 8g: the distance of the fall whose damage the last
    /// tick returned, for the combat tracker's fall entry.
    last_fall: f32,
    /// v1.0 final F8: where the last tick found the player
    /// (`FallLocation.getCurrentFallLocation`, [`Env::fall_location`]), for
    /// the combat tracker's entries. Not saved.
    fall_location: Option<super::death_message::FallLocation>,
    peaceful_timer: f32,
    peaceful_food_timer: f32,
    /// Java TIME_SINCE_REST statistic, in entity ticks; zero for older saves.
    pub time_since_rest: u32,
    /// Java Entity.TicksFrozen; additive save field, 0 for older saves.
    pub ticks_frozen: u16,
    /// Java `ServerPlayer.wardenSpawnTracker` (v0.16): sculk shrieker
    /// warnings. Additive save field.
    pub warden: crate::world::sculk::WardenSpawnTracker,
    freeze_clock: f32,
    freeze_tick: u64,
    /// v0.15 Track D: hits taken under Infested since the session last
    /// rolled them for silverfish (`InfestedMobEffect.onMobHurt`); v1.0 R2:
    /// adapters roll them as each hit lands. Not saved.
    pub infested_hits: u8,
    /// v1.0 Track 9: totems of undying used, for the view the last one spins
    /// up over. Not saved.
    pub totems_used: u32,
    /// v1.14 Track 7: ticks the last totem's burst still lasts
    /// ([`crate::world::World::player_totem`]). Not saved.
    pub totem_burst: u8,
    /// v1.0 R2 / v1.3 Track 4 (PLY-03a): `DAMAGE_TAKEN`, `DAMAGE_ABSORBED`
    /// and `DAMAGE_RESISTED` awards (tenths, rounded per hit) not yet added
    /// to the session's statistics
    /// ([`crate::session::PlayerSession::settle_effect_hooks`]).
    pub damage_stats: [u32; 3],
    /// v1.7 Track 6: what `/attribute` changed (saved with the player).
    pub attributes: crate::entity::attributes::Attributes,
    /// v1.8 Track 6: Fire Protection levels worn at the last tick, for
    /// [`Vitals::ignite`]'s `burning_time`. Not saved.
    pub fire_protection: u32,
    /// v1.13 Track 5: the mods that hear of hits, while one does. Not saved.
    pub(crate) gate: Option<Box<crate::mods::hurt::Gate>>,
}

impl Default for Vitals {
    fn default() -> Self {
        Self {
            gate: None,
            attributes: Default::default(),
            fire_protection: 0,
            health: MAX_HEALTH,
            air: MAX_AIR,
            hunger: Hunger::default(),
            xp: Default::default(),
            pearl_cooldown: 0.0,
            wind_charge_cooldown: 0.0,
            chorus_cooldown: 0.0,
            horn_cooldown: 0.0,
            cooldowns: Default::default(),
            effects: Default::default(),
            since_damage: 1e3,
            blocked_window: false,
            death_time: 0.0,
            drown_timer: 0.0,
            fire_left: 0.0,
            fire_timer: 0.0,
            last_damage: 0.0,
            fresh_hit: true,
            hits_landed: 0,
            impulse_impact_y: None,
            impulse_grace: 0,
            critical_fall_distance: 0.0,
            previous_fall_y: None,
            death: None,
            killed_by: None,
            slain_by: None,
            killer: None,
            combat: Default::default(),
            credit_player: None,
            credit_mob: None,
            last_fall: 0.0,
            fall_location: None,
            peaceful_timer: 0.0,
            peaceful_food_timer: 0.0,
            ticks_frozen: 0,
            time_since_rest: 0,
            warden: Default::default(),
            freeze_clock: 0.0,
            freeze_tick: 0,
            infested_hits: 0,
            totems_used: 0,
            totem_burst: 0,
            damage_stats: [0; 3],
        }
    }
}

impl Vitals {
    /// `Entity.checkFallDistanceAccumulation` at height `y`: keep at most
    /// a block of fall (a geyser's lift), for landing damage and for the
    /// fall a mace smash reads.
    pub fn cap_fall(&mut self, y: f64) {
        if self.fall_distance(y) > 1.0 {
            self.critical_fall_distance = 1.0;
            self.previous_fall_y = Some(y);
        }
    }

    /// Restores saved values; zero health means the player died. A death
    /// message the game has since reworded ([`super::damage::Cause::RETIRED`])
    /// comes back in today's words (v1.0 gap Track 8e).
    pub fn restore(health: f32, air: f32, death: Option<String>) -> Self {
        let mut v = Self { health: health.clamp(0.0, MAX_HEALTH), air: air.clamp(0.0, MAX_AIR), ..Self::default() };
        if v.health <= 0.0 {
            let death = death.unwrap_or_else(|| "died".into());
            // v1.0 gap Track 8g: in Java's words, an old save's "a zombie"
            // read back as "Zombie".
            let death = super::damage::Cause::saved(&death).map_or(death, |c| c.text.to_string());
            v.death = Some(super::death_message::java_words(&death).text);
        }
        v
    }

    /// v1.0 gap Track 8f: puts the profile name of the player the death
    /// message names ([`Vitals::killer`]) in place of "a player", as Java's
    /// `DamageSource.getLocalizedDeathMessage` names them. v1.0 gap Track
    /// 8g: any attacker, as [`super::death_message::Pending::finish`] names
    /// them; `lookup` finds them (None leaves the words as they are).
    pub fn name_killer(
        &mut self,
        lookup: impl FnOnce(crate::entity::trident::Owner) -> Option<super::death_message::Attacker>,
    ) {
        if let (Some(pending), Some(death)) = (self.killer.take(), self.death.as_mut()) {
            pending.finish(death, lookup);
        }
    }

    /// v1.0 gap Track 8g: `getKillCredit`: the player who hurt this one in
    /// the last five seconds, else the mob.
    pub fn kill_credit(&self) -> Option<crate::entity::trident::Owner> {
        use crate::entity::trident::Owner;
        self.credit_player.map(|(p, _)| Owner::Player(p)).or(self.credit_mob.map(|(m, _)| Owner::Mob(m)))
    }

    /// Whether a death cause has been recorded; damage and survival ticks respect this state.
    /// `setIgnoreFallDamageFromCurrentImpulse(true, position)`: a player's
    /// wind charge hit at feet height `y`.
    pub fn wind_impulse(&mut self, y: f64, grace: u32) {
        self.impulse_impact_y = Some(y);
        self.impulse_grace = self.impulse_grace.max(grace);
    }

    pub fn is_dead(&self) -> bool {
        self.death.is_some()
    }

    /// Health saved above 20 under Health Boost: Java reads the effects
    /// before `Health` (`LivingEntity.readAdditionalSaveData`), so once the
    /// effects are restored the saved health is clamped to the boosted
    /// maximum instead of 20.
    pub fn restore_boosted_health(&mut self, saved: f32) {
        if self.health > 0.0 && saved > MAX_HEALTH {
            self.health = saved.min(self.max_health());
        }
    }

    /// Java's `getMaxHealth`: the 20 of the `max_health` attribute plus
    /// Health Boost's 4 per level (an `add_value` modifier), with v1.7
    /// Track 6's `/attribute` changes.
    pub fn max_health(&self) -> f32 {
        let boost = self.effects.max_health_bonus();
        if self.attributes.is_empty() {
            return MAX_HEALTH + boost;
        }
        let d = crate::entity::attributes::by_id("max_health").expect("max_health");
        let own = [(f64::from(boost), crate::entity::attributes::Operation::AddValue)];
        self.attributes.value(d, f64::from(MAX_HEALTH), &own) as f32
    }

    /// v1.8 Track 6: `getAttributeValue` for the player: the base (the
    /// player's default unless `/attribute` set one), the active effects'
    /// modifiers, the game's own `own` (equipment) and the command's.
    pub fn attribute(&self, id: &str, own: &[(f64, crate::entity::attributes::Operation)]) -> f64 {
        use crate::entity::attributes::{Holder, by_id};
        let d = by_id(id).expect("an attribute");
        let default = Holder::Player.default_base(d).unwrap_or(d.default);
        let mut all = self.effects.attribute_modifiers(id);
        all.extend_from_slice(own);
        self.attributes.value(d, default, &all)
    }

    /// v1.14 Track 6: `getAttributeBaseValue`, which a tooltip's green
    /// lines add an item's damage and speed to.
    pub fn attribute_base(&self, id: &str) -> f64 {
        use crate::entity::attributes::{Holder, by_id};
        let d = by_id(id).expect("an attribute");
        self.attributes.base(d, Holder::Player.default_base(d).unwrap_or(d.default))
    }

    /// `getMaxAbsorption`: Absorption's 4 per level, with `/attribute`'s
    /// changes.
    pub fn max_absorption(&self) -> f32 {
        if !self.attributes.touches("max_absorption") {
            return self.effects.max_absorption();
        }
        self.attribute("max_absorption", &[]) as f32
    }

    /// `LivingEntity.igniteForTicks`: `ceil(ticks * burning_time)`, with
    /// Fire Protection's -0.15 per level (`add_multiplied_base`), in
    /// seconds.
    pub fn burn_seconds(&self, seconds: f32, fire_protection: u32) -> f32 {
        let ticks = (seconds * 20.0).floor();
        let own = [(
            f64::from(-0.15_f32) * f64::from(fire_protection),
            crate::entity::attributes::Operation::AddMultipliedBase,
        )];
        let time = self.attribute("burning_time", if fire_protection > 0 { &own } else { &[] });
        (f64::from(ticks) * time).ceil() as f32 / 20.0
    }

    /// The damage type that killed this player, when it died this session.
    pub fn killed_by(&self) -> Option<super::damage::DamageType> {
        self.killed_by.filter(|_| self.is_dead())
    }

    /// Sets the player on fire for at least `secs` (blaze fireballs).
    pub fn ignite(&mut self, secs: f32) {
        if !self.is_dead() {
            self.fire_left = self.fire_left.max(self.burn_seconds(secs, self.fire_protection));
            // `Entity.igniteForTicks` ends with `clearFreeze`.
            self.ticks_frozen = 0;
        }
    }

    /// Puts the player's fire out (a totem of undying does).
    pub fn extinguish(&mut self) {
        self.fire_left = 0.0;
    }

    /// Whether a living player has time remaining on their fire effect.
    pub fn burning(&self) -> bool {
        self.fire_left > 0.0 && !self.is_dead()
    }

    /// Seconds since the hit that started the immunity window; stronger hits within it do not reset this.
    /// v1.0 gap Track 8d: `lastHurt` while the hurt cooldown is in its
    /// first half (a hit no harder is refused), or `None`.
    pub fn cooling_down(&self) -> Option<f32> {
        (self.since_damage < INVULNERABLE && !self.is_dead()).then_some(self.last_damage)
    }

    /// Seconds since the hit that started the current hurt cooldown, for
    /// the hurt flash, the view's tilt and the hand: none since a hit a
    /// shield stopped (v1.12 Track 7, [`Vitals::blocked_zero_hit`]).
    pub fn since_damage(&self) -> f32 {
        if self.blocked_window { 1e3 } else { self.since_damage }
    }

    /// Whether the last hit that landed started a new immunity window (or no
    /// hit has landed), so it knocks the player back; a stronger hit inside
    /// the window does not.
    pub fn last_hit_fresh(&self) -> bool {
        self.fresh_hit
    }

    /// v1.2 Track 7: how many hits have got past the hurt cooldown (and
    /// creative, death and Fire Resistance), counting on: a hit
    /// `hurtServer` returns true for (armor may still take all of it). Not
    /// saved.
    pub fn hits_landed(&self) -> u32 {
        self.hits_landed
    }

    /// Seconds since this player died (Java's `deathTime`, which drives the
    /// fall and camera roll), or `None` while alive. Unlike `since_damage`, a
    /// fatal hit during an immunity window does not start it partway in.
    pub fn death_time(&self) -> Option<f32> {
        self.is_dead().then_some(self.death_time)
    }

    /// Whether the body is still visible: alive, or in the first second of death.
    pub fn visible(&self) -> bool {
        self.death_time().is_none_or(|t| t < 1.0)
    }

    /// Air bubbles to show, 0..=AIR_BUBBLES.
    pub fn bubbles(&self) -> u32 {
        ((self.air / MAX_AIR * AIR_BUBBLES as f32).ceil() as u32).min(AIR_BUBBLES)
    }

    /// Applies damage and returns how much was actually taken (0 in
    /// creative, while dead, or when absorbed by hurt immunity).
    ///
    /// The cause's damage type decides, as in Java's `Player.hurtServer`,
    /// `LivingEntity.hurtServer` and `getDamageAfterMagicAbsorb`: creative
    /// (`abilities.invulnerable`) stops all but `#bypasses_invulnerability`,
    /// Fire Resistance refuses `#is_fire`, Resistance skips
    /// `#bypasses_effects` and `#bypasses_resistance`, and the hit costs the
    /// type's food exhaustion.
    pub fn damage(&mut self, amount: f32, cause: impl Into<super::damage::Cause>, creative: bool) -> f32 {
        self.hurt(amount, cause.into(), creative, |a| a).1
    }

    /// v1.10 Track 5: `LivingEntity.hurtServer` for a hit of 0 that
    /// `Player.hurtServer` lets through (a weapon in
    /// `#knocks_back_players_even_with_zero_damage`: a snowball's). Inside
    /// the hurt cooldown it is refused (0 is never more than the last
    /// hit); otherwise it is a full hit of nothing: the cooldown restarts
    /// (`lastHurt` 0, 20 ticks), the hurt flash and sound follow and the
    /// knockback applies, and the thrower is credited. Returns whether it
    /// landed.
    pub fn zero_hit(&mut self, cause: super::damage::Cause, creative: bool) -> bool {
        if self.refuses_zero_hit(cause, creative) {
            return false;
        }
        self.start_zero_window(cause);
        self.hits_landed = self.hits_landed.wrapping_add(1);
        true
    }

    /// v1.12 Track 7: whether `hurtServer` turns away a hit of 0 by
    /// `cause` before or at the hurt cooldown: creative, death, Fire
    /// Resistance against fire, and the cooldown's first half (0 is never
    /// more than the last hit). A shield's block of such a hit
    /// (`applyItemBlocking`, which for a hit of 0 changes nothing itself)
    /// comes to nothing inside the cooldown too.
    pub fn refuses_zero_hit(&self, cause: super::damage::Cause, creative: bool) -> bool {
        self.refuses_blocked_hit(cause, creative, 0.)
    }

    /// A shield can leave some damage. The cooldown compares that
    /// remainder, before armor, to the last hit (`LivingEntity.hurtServer`).
    pub(crate) fn refuses_blocked_hit(&self, cause: super::damage::Cause, creative: bool, left: f32) -> bool {
        use super::damage::DamageTag as Tag;
        (creative && !cause.is(Tag::BypassesInvulnerability))
            || self.is_dead()
            || (cause.is(Tag::IsFire) && self.effects.has(super::effects::Effect::FireResistance))
            || (self.since_damage < INVULNERABLE && !cause.is(Tag::BypassesCooldown) && left <= self.last_damage)
    }

    /// `LivingEntity.hurtServer` for a hit a shield reduced to zero
    /// (including a snowball): the hurt cooldown restarts
    /// (`lastHurt` 0, 20 ticks) and the attacker is credited, but
    /// `BlocksAttacks.onBlocked` takes the place of `broadcastDamageEvent`,
    /// so there is no hurt flash or tilt ([`Vitals::since_damage`]), and
    /// `hurtServer` reports no hit ([`Vitals::hits_landed`] stays).
    pub fn blocked_zero_hit(&mut self, cause: super::damage::Cause) {
        self.start_zero_window(cause);
        self.blocked_window = true;
    }

    /// The hurt cooldown a hit of 0 starts, crediting its attacker.
    fn start_zero_window(&mut self, cause: super::damage::Cause) {
        use super::damage::DamageTag as Tag;
        self.last_damage = 0.0;
        self.since_damage = 0.0;
        self.blocked_window = false;
        self.fresh_hit = true;
        match super::death_message::attacker(cause) {
            Some(crate::entity::trident::Owner::Player(p)) => {
                self.credit_player = Some((p, super::death_message::CREDIT_MEMORY));
            }
            Some(crate::entity::trident::Owner::Mob(m)) if !cause.is(Tag::NoAnger) => {
                self.credit_mob = Some((m, super::death_message::CREDIT_MEMORY));
            }
            _ => {}
        }
    }

    /// [`Vitals::damage`] in Java's order (v1.0 gap Track 8d): the hurt
    /// cooldown compares `amount` as `hurtServer` has it, before armor, and
    /// only what lands (all of a full hit, a stronger hit's excess) goes
    /// through `reduce` (armor and the armor's enchantments,
    /// `getDamageAfterArmorAbsorb` and `getDamageAfterMagicAbsorb`) and
    /// Resistance. Returns what landed before `reduce` (what armor wears
    /// by) and what was taken after it.
    pub fn hurt(
        &mut self,
        amount: f32,
        cause: super::damage::Cause,
        creative: bool,
        reduce: impl FnOnce(f32) -> f32,
    ) -> (f32, f32) {
        use super::damage::DamageTag as Tag;
        let creative = creative && !cause.is(Tag::BypassesInvulnerability);
        if creative || self.is_dead() || amount <= 0.0 {
            return (0.0, 0.0);
        }
        if cause.is(Tag::IsFire) && self.effects.has(super::effects::Effect::FireResistance) {
            return (0.0, 0.0);
        }
        // v1.13 Track 5: a mod may refuse a hit that would land.
        let within = self.since_damage < INVULNERABLE && !cause.is(Tag::BypassesCooldown);
        if !(within && amount <= self.last_damage) && self.mods_refuse(amount, cause) {
            return (0.0, 0.0);
        }
        // v1.9 Track 7: Java 26.4's `#bypasses_cooldown` (`generic_kill`)
        // skips the hurt cooldown.
        let landed = if self.since_damage < INVULNERABLE && !cause.is(Tag::BypassesCooldown) {
            // Only a stronger hit gets through, and only the difference.
            if amount <= self.last_damage {
                return (0.0, 0.0);
            }
            let extra = amount - self.last_damage;
            self.last_damage = amount;
            self.fresh_hit = false;
            extra
        } else {
            self.last_damage = amount;
            self.since_damage = 0.0;
            self.blocked_window = false;
            self.fresh_hit = true;
            amount
        };
        self.hits_landed = self.hits_landed.wrapping_add(1);
        let reduced = reduce(landed);
        let taken = if cause.is(Tag::BypassesEffects) || cause.is(Tag::BypassesResistance) {
            reduced
        } else {
            reduced * self.effects.resistance_factor()
        };
        let resisted = (reduced - taken).max(0.0);
        // Java's `Player.actuallyHurt`: absorption soaks up the hit before
        // health, and a hit it absorbs entirely costs no exhaustion. The hit
        // still lands (immunity, knockback, armor wear), so `taken` stays the
        // damage dealt before absorption.
        let lost = self.effects.absorb(taken);
        // v1.0 R2 / v1.3 Track 4 (PLY-03a): `awardStat(DAMAGE_RESISTED)`,
        // `DAMAGE_ABSORBED` and `DAMAGE_TAKEN`, in tenths.
        let tenths = |v: f32| if v > 0.0 && v < f32::MAX { (v * 10.0).round() as u32 } else { 0 };
        self.damage_stats[2] = self.damage_stats[2].saturating_add(tenths(resisted));
        self.damage_stats[1] = self.damage_stats[1].saturating_add(tenths(taken - lost));
        self.damage_stats[0] = self.damage_stats[0].saturating_add(tenths(lost));
        if lost > 0.0 {
            self.health = (self.health - lost).max(0.0);
            self.hunger.exhaust(cause.kind.exhaustion());
        }
        // v1.0 gap Track 8g: `resolveMobResponsibleForDamage` and
        // `resolvePlayerResponsibleForDamage`, then `recordDamage` for a
        // hit that took health.
        match super::death_message::attacker(cause) {
            Some(crate::entity::trident::Owner::Player(p)) => {
                self.credit_player = Some((p, super::death_message::CREDIT_MEMORY));
            }
            Some(crate::entity::trident::Owner::Mob(m)) if !cause.is(Tag::NoAnger) => {
                self.credit_mob = Some((m, super::death_message::CREDIT_MEMORY));
            }
            _ => {}
        }
        // v1.0 final F8: a tamed wolf's hit credits its owner.
        if let Some(owner) = cause.credit {
            self.credit_player = Some((owner, super::death_message::CREDIT_MEMORY));
        }
        if lost > 0.0 {
            // A fall's damage that didn't come through this tick's landing
            // (a ridden mount's) stands for a fall three blocks longer.
            let fall = if cause.is(Tag::IsFall) {
                match std::mem::take(&mut self.last_fall) {
                    f if f > 0.0 => f,
                    _ if cause.kind == super::damage::DamageType::Fall => amount + 3.0,
                    _ => 0.0,
                }
            } else {
                0.0
            };
            self.combat.record(cause, lost, fall, self.fall_location);
        }
        if self.health <= 0.0 {
            let (death, killer) = self.combat.death_message(cause, self.kill_credit());
            self.death = Some(death);
            self.killed_by = Some(cause.kind);
            self.slain_by = super::death_message::attacker(cause).or(self.kill_credit());
            self.killer = killer;
            self.time_since_rest = 0;
        }
        // `hurtServer` calls every effect's `onMobHurt` after a hit that
        // landed, the killing one too (26.3's `die` keeps the effects; a
        // totem clears them first, which the settling sees).
        if self.effects.has(super::effects::Effect::Infested) {
            self.infested_hits = self.infested_hits.saturating_add(1);
        }
        self.mods_hear_hit(amount, lost, cause);
        (landed, taken)
    }

    /// Advances air, hunger, regeneration and fall tracking by `dt` seconds
    /// and returns fall/drowning/lava/starvation damage for the caller to
    /// apply.
    pub fn tick(&mut self, dt: f32, env: &Env, creative: bool) -> Hurts {
        self.tick_difficulty(dt, env, creative, Difficulty::Normal)
    }

    /// [`Vitals::tick`] under this world's difficulty.
    pub fn tick_difficulty(&mut self, dt: f32, env: &Env, creative: bool, difficulty: Difficulty) -> Hurts {
        self.tick_rules(dt, env, creative, difficulty, true)
    }

    /// [`Vitals::tick_difficulty`] with natural health regeneration toggled.
    pub fn tick_rules(
        &mut self,
        dt: f32,
        env: &Env,
        creative: bool,
        difficulty: Difficulty,
        natural_regeneration: bool,
    ) -> Hurts {
        let mut hurts = Hurts::default();
        // `LivingEntity.tick` counts the impulse grace down once a tick.
        self.impulse_grace = self.impulse_grace.saturating_sub(1);
        self.since_damage = (self.since_damage + dt).min(1e3);
        // v1.0 gap Track 8g: the kill credit's memory and the combat
        // tracker's `recheckStatus`.
        self.credit_player = self.credit_player.map(|(p, t)| (p, t - dt)).filter(|&(_, t)| t > 0.0);
        self.credit_mob = self.credit_mob.map(|(m, t)| (m, t - dt)).filter(|&(_, t)| t > 0.0);
        self.combat.tick(dt, !self.is_dead());
        self.fall_location = env.fall_location;
        self.death_time = if self.is_dead() { (self.death_time + dt).min(1e3) } else { 0.0 };
        self.xp.tick(dt);
        self.pearl_cooldown = (self.pearl_cooldown - dt).max(0.0);
        self.wind_charge_cooldown = (self.wind_charge_cooldown - dt).max(0.0);
        self.chorus_cooldown = (self.chorus_cooldown - dt).max(0.0);
        self.horn_cooldown = (self.horn_cooldown - dt).max(0.0);
        self.cooldowns.tick(dt);
        if self.is_dead() {
            self.time_since_rest = 0;
            // `LivingEntity.baseTick` keeps counting effects down on the death
            // screen; a dead body takes none of their healing or harm.
            let _ = self.effects.tick(dt);
            return hurts;
        }
        // FREEZE applies at most once per entity tick, even across many powder cells.
        // Damage is aligned with entity tickCount % 40, not 40 ticks after entering.
        self.freeze_clock += dt;
        while self.freeze_clock >= 0.05 - 1.0e-6 {
            self.freeze_clock = (self.freeze_clock - 0.05).max(0.0);
            self.freeze_tick = self.freeze_tick.wrapping_add(1);
            self.time_since_rest = self.time_since_rest.saturating_add(1).min(i32::MAX as u32);
            self.warden.tick();
            // v1.9 Track 3: Java 26.4's `Entity.canFreeze` also refuses
            // while on fire, and the Freezing effect freezes a tick every
            // tick (`FreezingMobEffect.applyEffectTick`: `freezeForTicks(1)`)
            // on top of powder snow's (`InsideBlockEffectType.FREEZE`).
            let can_freeze = !env.freeze_immune && !self.burning();
            let effect = self.effects.has(super::effects::Effect::Freezing);
            if can_freeze && (env.in_powder_snow || effect) {
                let n = u16::from(env.in_powder_snow) + u16::from(effect);
                self.ticks_frozen = self.ticks_frozen.saturating_add(n).min(140);
            } else {
                self.ticks_frozen = self.ticks_frozen.saturating_sub(2);
            }
            if self.freeze_tick.is_multiple_of(40) && self.ticks_frozen >= 140 && can_freeze && !creative {
                // v1.8 Track 2: `#freeze_hurts_extra_types` (times five),
                // for a pack that puts players in it. v1.9 Track 3: 1.5
                // under Freezing (`FreezingMobEffect.DAMAGE_VALUE`).
                use crate::datapack::game_tags::{EntityTag, player};
                let base = if effect { super::effects::FREEZING_DAMAGE } else { 1.0 };
                hurts.freeze += base * if player(EntityTag::FreezeHurtsExtraTypes) == Some(true) { 5.0 } else { 1.0 };
            }
        }
        use super::effects::Effect;
        let effect = self.effects.tick(dt);
        if env.turtle_helmet && !env.head_in_water {
            self.effects.add(Effect::WaterBreathing, 0, 200);
        }
        // `onAttributeUpdated(MAX_HEALTH)`: Health Boost running out takes
        // the health above the new maximum with it.
        self.health = (self.health + effect.heal).min(self.max_health());
        if effect.food > 0 {
            self.hunger.eat(effect.food.min(255) as u8, effect.food as f32 * 2.0);
        }
        // v1.0 R2: Poison and Wither hurt through `hurtServer` (magic and
        // wither damage), so the adapter applies them like any other hit:
        // the hurt cooldown, armor's protection enchantments (both bypass
        // armor points), Resistance and absorption. Poison checks the health
        // when it applies, not after, so 1.5 health falls to 0.5.
        if effect.poison > 0.0 && self.health > 1.0 {
            hurts.poison = effect.poison;
        }
        if effect.exhaustion > 0.0 {
            self.hunger.exhaust(effect.exhaustion);
        }
        if effect.wither > 0.0 {
            hurts.wither = effect.wither;
        }
        hurts.magic = effect.damage;
        let fire_proof = self.effects.has(Effect::FireResistance);
        self.fire_protection = env.fire_protection;
        // v1.8 Track 6: `safe_fall_distance` (3, plus Jump Boost's 1 per
        // level) and `fall_damage_multiplier`, with `/attribute`'s changes.
        let safe_fall = self.attribute("safe_fall_distance", &[]);
        let fall_multiplier =
            self.attributes.touches("fall_damage_multiplier").then(|| self.attribute("fall_damage_multiplier", &[]));
        // v1.1 Track 2 (PLY-02c): Java's `fallDistance`, which
        // `Entity.checkFallDamage` adds every downward move to (a rise, from
        // a wind charge or a bounce, takes nothing off), and which a landing
        // measures its damage by. It used to be measured from the fall's
        // peak, which forgot the fall before a rise.
        let descent = self.previous_fall_y.map_or(0.0, |last| f64::from((last - env.y).max(0.0) as f32));
        self.previous_fall_y = Some(env.y);
        let mut fall = self.critical_fall_distance;
        // Before the tick's move: `LivingEntity.travel` resets it under Slow
        // Falling or Levitation, and `updateFallFlying`'s
        // `checkFallDistanceAccumulation` keeps a glide that isn't diving
        // steeply (v0.16 Track B) to one block.
        if self.effects.has(Effect::SlowFalling) || self.effects.has(Effect::Levitation) {
            fall = 0.0;
        }
        if env.fall_flying && env.fall_speed > -0.5 && fall > 1.0 {
            fall = 1.0;
        }
        // The move: out of water, a descent adds to it. Flight, water,
        // climbing, cobwebs, powder snow and honey slides reset it.
        if env.riding {
            // The way out of the seat is no fall either: whoever takes the
            // rider down says where they stand ([`Vitals::reset_fall_at`]).
            fall = 0.0;
            self.previous_fall_y = None;
        } else if env.flying || env.in_water || env.climbing {
            fall = 0.0;
        } else {
            fall += descent;
        }
        // v1.9 Track 6: Java 26.4's `updateFallDistanceAndCheckFallDamage`
        // multiplies the fall by `getFallDistanceMultiplier` after adding
        // the move's descent and before the landing: 0.5 in lava (the
        // fluid as the tick began). 26.3's `Entity.baseTick` halved it
        // before the move, so the last tick's drop through lava counted in full.
        if env.lava_before_move {
            fall *= 0.5;
        }
        if env.on_ground {
            // `Block.fallOn` runs for any fall at all, and the landing resets it.
            if fall > 0.0 {
                hurts.landed = fall;
                hurts.landing_power = (fall + 1.0e-6 - safe_fall).floor().max(0.0);
                // `LivingEntity.causeFallDamage` after a mace smash: the fall
                // counts only from the impact height, and the context ends on
                // landing above it, once its grace runs out or once it hurts.
                // `PointedDripstoneBlock.fallOn` passes `fallDistance + 2.5`,
                // which the impulse clamp then sees.
                let extra = if env.on_stalagmite { crate::world::speleothem::STALAGMITE_FALL_EXTRA } else { 0.0 };
                let mut fallen = fall + extra;
                if let Some(impact) = self.impulse_impact_y {
                    fallen = fallen.min(impact - env.y);
                    if fallen <= 0.0 || self.impulse_grace == 0 {
                        self.impulse_impact_y = None;
                        self.impulse_grace = 0;
                    }
                }
                let distance = fallen - (safe_fall - SAFE_FALL);
                let times = |modifier: f32| fall_multiplier.map_or(f64::from(modifier), |m| f64::from(modifier) * m);
                if env.on_stalagmite {
                    hurts.stalagmite =
                        multiplied_fall_damage(distance, times(crate::world::speleothem::STALAGMITE_FALL_MULTIPLIER));
                }
                // `PowderSnowBlock.fallOn` only sounds; `SlimeBlock.fallOn`
                // passes a 0 multiplier.
                hurts.fall = if env.on_slime || env.on_stalagmite || env.on_powder_snow {
                    0.0
                } else if env.on_hay || env.on_honey {
                    multiplied_fall_damage(distance, times(HAY_FALL_MULTIPLIER))
                } else if let Some(m) = fall_multiplier {
                    multiplied_fall_damage(distance * f64::from(1.0 - env.fall_reduction), m)
                } else if env.fall_reduction > 0.0 {
                    fall_damage(distance * f64::from(1.0 - env.fall_reduction))
                } else {
                    fall_damage(distance)
                };
                if hurts.fall > 0.0 || hurts.stalagmite > 0.0 {
                    self.last_fall = distance.max(0.0) as f32;
                    self.impulse_impact_y = None;
                    self.impulse_grace = 0;
                }
            }
            fall = 0.0;
        }
        self.critical_fall_distance = fall;

        // Air and drowning.
        // v1.8 Track 2: `LivingEntity.canBreatheUnderwater`, for a pack
        // that puts players in `#can_breathe_under_water`.
        let gills = crate::datapack::game_tags::player(crate::datapack::game_tags::EntityTag::CanBreatheUnderWater)
            == Some(true);
        if env.head_in_water && !creative && !self.effects.water_breathing() && !gills {
            // `decreaseAirSupply`: a tick's loss is skipped with chance
            // `bonus / (bonus + 1)` (`oxygen_bonus`, Respiration's 1 per level).
            let bonus = self.attribute(
                "oxygen_bonus",
                &[(f64::from(env.respiration), crate::entity::attributes::Operation::AddValue)],
            );
            self.air = (self.air - dt / (bonus as f32 + 1.0)).max(0.0);
            if self.air <= 0.0 {
                self.drown_timer += dt;
                if self.drown_timer >= DROWN_INTERVAL {
                    self.drown_timer -= DROWN_INTERVAL;
                    hurts.drown = DROWN_DAMAGE;
                }
            }
        } else {
            self.air = (self.air + dt * AIR_REFILL_RATE).min(MAX_AIR);
            self.drown_timer = 0.0;
        }

        if env.in_lava && !creative {
            hurts.lava = LAVA_DAMAGE;
        }

        // Lava ignites for 15 s; fire for 8 s. Contact hurts immediately,
        // and after leaving it the player burns for 1 damage each second.
        if creative || env.in_powder_snow {
            self.fire_left = 0.0;
        } else if env.in_lava {
            self.fire_left = self.burn_seconds(15.0, env.fire_protection);
            self.ticks_frozen = 0;
        } else if env.in_water || env.wet {
            self.fire_left = 0.0;
        } else if env.in_fire {
            self.fire_left = self.burn_seconds(8.0, env.fire_protection);
            self.ticks_frozen = 0;
            hurts.fire = if env.in_soul_fire { 2.0 } else { 1.0 };
        } else {
            self.fire_left = (self.fire_left - dt).max(0.0);
        }
        if self.fire_left > 0.0 {
            self.fire_timer += dt;
            if self.fire_timer >= 1.0 {
                self.fire_timer -= 1.0;
                hurts.burn = 1.0;
            }
        } else {
            self.fire_timer = 0.0;
        }
        if env.on_magma && !env.frost_walker && !creative {
            hurts.hot_floor = 1.0;
        }
        // Campfires hurt without setting anyone alight, and Frost Walker's
        // `damage_immunity` (`#burn_from_stepping`) covers them too.
        if env.campfire > 0.0 && !env.frost_walker && !creative {
            hurts.campfire = env.campfire;
        }
        // v1.14 Track 3: `LivingEntity.onBelowWorld`'s 4 spare nobody.
        if env.below_world {
            hurts.void = VOID_DAMAGE;
        }
        if !creative {
            let one = |hurt: bool| if hurt { 1.0 } else { 0.0 };
            hurts.in_wall = one(env.in_wall);
            hurts.cactus = one(env.cactus);
            hurts.berries = one(env.berries);
        }
        if !creative {
            hurts.stalactite = env.stalactite;
        }
        if !creative {
            hurts.kinetic = env.kinetic;
        }
        if fire_proof {
            (hurts.lava, hurts.fire, hurts.burn, hurts.hot_floor, hurts.campfire) = (0.0, 0.0, 0.0, 0.0, 0.0);
        }

        if !creative {
            let peaceful = difficulty == Difficulty::Peaceful;
            let max_health = self.max_health();
            let h = &mut self.hunger;
            h.peaceful = peaceful;
            let per_block = if env.in_water {
                EXHAUST_SWIM_PER_BLOCK
            } else if env.sprinting {
                EXHAUST_SPRINT_PER_BLOCK
            } else {
                0.0
            };
            h.exhaust(env.moved as f32 * per_block);
            if env.jumped {
                h.exhaust(if env.sprinting { EXHAUST_SPRINT_JUMP } else { EXHAUST_JUMP });
            }
            let (heal, starve) = h.tick(dt, (self.health, max_health), difficulty, natural_regeneration);
            self.health = (self.health + heal).min(max_health);
            hurts.starve = starve;
        }
        // Java's `ServerPlayer.tickRegeneration`, which runs in every game mode and is behind the
        // natural regeneration rule: on Peaceful, one health point and
        // one saturation point (up to 20) every second, and one food
        // point every half second while hungry.
        if difficulty == Difficulty::Peaceful && natural_regeneration {
            self.peaceful_timer += dt;
            while self.peaceful_timer >= 1.0 {
                self.peaceful_timer -= 1.0;
                if self.health < self.max_health() {
                    self.health = (self.health + 1.0).min(self.max_health());
                }
                if self.hunger.saturation < MAX_FOOD {
                    self.hunger.saturation = (self.hunger.saturation + 1.0).min(MAX_FOOD);
                }
            }
            self.peaceful_food_timer += dt;
            while self.peaceful_food_timer >= 0.5 {
                self.peaceful_food_timer -= 0.5;
                if self.hunger.food < MAX_FOOD {
                    self.hunger.food = (self.hunger.food + 1.0).min(MAX_FOOD);
                }
            }
        } else {
            self.peaceful_timer = 0.0;
            self.peaceful_food_timer = 0.0;
        }
        hurts
    }

    /// Gives a status effect. Instant health heals here; instant damage is
    /// returned for the caller's damage entry point (cause "magic").
    pub fn apply_effect(&mut self, effect: super::effects::Effect, amplifier: u8, ticks: u32) -> f32 {
        self.give_effect(super::effects::Active::new(effect, amplifier, ticks)).0
    }

    /// Gives one effect instance with its flags (Java's `addEffect`):
    /// returns the instant damage for the caller to deal and whether the
    /// effects changed, which `/effect give` reports.
    pub fn give_effect(&mut self, instance: super::effects::Active) -> (f32, bool) {
        if self.is_dead() {
            return (0.0, false);
        }
        let (out, changed) = self.effects.add_instance(instance);
        self.health = (self.health + out.heal).min(self.max_health());
        (out.damage, changed)
    }

    /// Whether the player may sprint: not Blind (Java's mobility
    /// restriction), and fed enough unless `ignores_hunger` (Creative).
    pub fn may_sprint(&self, ignores_hunger: bool) -> bool {
        !self.effects.mobility_restricted() && (ignores_hunger || self.hunger.can_sprint())
    }

    /// Java's accumulated `fallDistance`, including a downward move since
    /// the last vitals tick. Rising movement does not subtract from it.
    pub fn fall_distance(&self, y: f64) -> f64 {
        self.critical_fall_distance + self.previous_fall_y.map_or(0.0, |last| f64::from((last - y).max(0.0) as f32))
    }

    /// `MaceItem.hurtEnemy` and `postHurtEnemy` for a smash at feet height
    /// `y`: fall damage is now measured from the impact (the previous one if
    /// it is lower), with Java's 40-tick grace, and the fall distance resets.
    pub fn smash_impulse(&mut self, y: f64) {
        let impact = self.impulse_impact_y.filter(|&i| i <= y).unwrap_or(y);
        self.impulse_impact_y = Some(impact);
        self.impulse_grace = self.impulse_grace.max(crate::weapons::mace::IMPULSE_GRACE_TICKS);
        self.critical_fall_distance = 0.0;
        self.previous_fall_y = Some(y);
    }

    /// `ServerPlayer.onExplosionHit` for a blast not from a wind charge (Wind
    /// Burst's): the grace ends, but a smash's impact height stays.
    pub fn end_impulse_grace(&mut self) {
        self.impulse_grace = 0;
    }

    /// The smash impact height fall damage is currently measured from.
    pub fn impulse_impact_y(&self) -> Option<f64> {
        self.impulse_impact_y
    }

    /// v1.0 round 2 R1: the fall in progress and the impulse context for a
    /// save (Java's `fall_distance`, `current_explosion_impact_pos` and
    /// `current_impulse_context_reset_grace_time`): the accumulated fall and
    /// the height it was last measured at, and the impact height and its
    /// grace. `None` when there is nothing to keep. v1.1 Track 2: `peak`,
    /// which builds before v1.1 measured landings from, is still written (as
    /// the height a straight fall of the same distance began at) for them,
    /// and no longer read.
    pub fn fall_state(&self) -> Option<serde_json::Value> {
        let idle = self.critical_fall_distance == 0.0 && self.impulse_impact_y.is_none() && self.impulse_grace == 0;
        (!idle).then(|| {
            serde_json::json!({
                "peak": self.previous_fall_y.map(|y| y + self.critical_fall_distance),
                "fall_distance": self.critical_fall_distance,
                "last_y": self.previous_fall_y,
                "impact_y": self.impulse_impact_y,
                "grace": self.impulse_grace,
            })
        })
    }

    /// Restores [`Vitals::fall_state`]; unreadable values keep their defaults.
    pub fn restore_fall_state(&mut self, v: &serde_json::Value) {
        let finite = |k: &str| v[k].as_f64().filter(|f| f.is_finite());
        self.critical_fall_distance = finite("fall_distance").unwrap_or(0.0).max(0.0);
        self.previous_fall_y = finite("last_y");
        self.impulse_impact_y = finite("impact_y");
        self.impulse_grace = v["grace"].as_u64().unwrap_or(0).min(u64::from(u32::MAX)) as u32;
    }

    /// Forgets a fall (`Entity.resetFallDistance`), and where the feet were:
    /// for a player on its way out of a level. [`Vitals::arrive_at`] follows
    /// where the trip ends.
    pub fn reset_fall(&mut self) {
        self.critical_fall_distance = 0.0;
        self.previous_fall_y = None;
    }

    /// A totem of undying was used up (entity event 35 for everyone near).
    pub fn use_totem(&mut self) {
        self.totems_used = self.totems_used.wrapping_add(1);
        self.totem_burst = crate::particles::TOTEM_TICKS;
    }

    /// v1.14 Track 3: [`Vitals::reset_fall`] for a teleport that ends at feet
    /// height `y` (`ThrownEnderpearl.onHit`, chorus fruit, an End gateway).
    pub fn reset_fall_at(&mut self, y: f64) {
        self.critical_fall_distance = 0.0;
        self.arrive_at(y);
    }

    /// v1.14 Track 3: a teleport put the feet at `y`. The distance fallen so
    /// far stays, as Java's `fallDistance` does through `/tp` and a Nether
    /// portal, and the next move is measured from here, so a fall's first
    /// tick counts.
    pub fn arrive_at(&mut self, y: f64) {
        self.previous_fall_y = Some(y);
    }

    /// v1.14 Track 3: `ServerPlayer.isFallDamageResettingPortal` and the
    /// other ways out of a level: only a Nether portal the player had to
    /// stand in and a command keep the distance fallen.
    pub fn depart(&mut self, keeps_fall: bool) {
        self.previous_fall_y = None;
        if !keeps_fall {
            self.critical_fall_distance = 0.0;
        }
    }

    /// Full health and air, alive, no experience, nothing pending. v1.7
    /// Track 6: attribute bases are kept and their modifiers dropped
    /// (`ServerPlayer.restoreFrom`), and health is the maximum.
    pub fn respawn(&mut self) {
        let attributes = self.attributes.bases_only();
        *self = Self::default();
        self.attributes = attributes;
        self.health = self.max_health();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `FoodData.tick` heals up to `getMaxHealth`, `/attribute` included.
    #[test]
    fn natural_regeneration_follows_the_max_health_attribute() {
        let env = Env { y: 1.0, on_ground: true, ..Default::default() };
        let after = |base: f64, health: f32, ticks: u32| {
            let mut v = Vitals::default();
            v.attributes.set_base(crate::entity::attributes::by_id("max_health").unwrap(), base);
            v.health = health;
            for _ in 0..ticks {
                v.tick_rules(0.05, &env, false, Difficulty::Normal, true);
            }
            (v.health, v.hunger.food, v.hunger.saturation)
        };
        let (_, food, saturation) = after(20.0, 20.0, 0);
        assert_eq!(after(40.0, 40.0, 1).0, 40.0, "health over 20 stays");
        assert!(after(40.0, 19.0, 400).0 > 20.0, "and heals past it");
        assert_eq!(after(10.0, 10.0, 1200), (10.0, food, saturation), "full health costs no food");
    }

    /// v1.10 Track 5: a snowball's hit of 0 (`LivingEntity.hurtServer`):
    /// it lands outside the hurt cooldown, restarting it (the flash) and
    /// crediting the thrower, takes no health, and is refused inside the
    /// cooldown, after any hit, and in creative.
    #[test]
    fn a_hit_of_nothing_lands_only_outside_the_hurt_cooldown() {
        use crate::entity::{PlayerId, trident::Owner};
        use crate::simulation::damage::Cause;
        let snowball = Cause::PLAYER_THROWN.by(Some(Owner::Player(PlayerId(2))));
        let mut v = Vitals::default();
        let health = v.health;
        v.since_damage = 1.0;
        assert!(v.zero_hit(snowball, false));
        assert_eq!((v.since_damage(), v.health, v.hits_landed()), (0.0, health, 1));
        assert!(v.last_hit_fresh());
        assert_eq!(v.credit_player.map(|(p, _)| p), Some(PlayerId(2)));
        assert!(!v.zero_hit(snowball, false), "inside the cooldown");
        v.since_damage = 0.49;
        assert!(!v.zero_hit(snowball, false));
        v.since_damage = 0.5;
        assert!(v.zero_hit(snowball, false), "the cooldown's 10 ticks are over");
        // A real hit's cooldown refuses it too, and a hit after it still
        // lands only its excess over 0: all of it.
        v.since_damage = 1.0;
        v.hurt(3.0, Cause::PLAYER_ATTACK, false, |a| a);
        assert!(!v.zero_hit(snowball, false));
        let mut v = Vitals { since_damage: 1.0, ..Vitals::default() };
        assert!(!v.zero_hit(snowball, true), "creative");
        v.zero_hit(snowball, false);
        assert_eq!(
            v.hurt(2.0, Cause::PLAYER_ATTACK, false, |a| a).1,
            2.0,
            "a hit of 0 leaves room for all of the next"
        );
    }

    /// v1.12 Track 7: a snowball a shield stopped (`hurtServer` with
    /// `applyItemBlocking`'s block of 0) restarts the hurt cooldown and
    /// credits the thrower without the flash or a landed hit; a hit
    /// stronger than 0 inside that cooldown deals only its excess (all of
    /// it) without a flash, and the next full hit flashes again.
    #[test]
    fn a_blocked_hit_of_nothing_restarts_the_cooldown_without_a_flash() {
        use crate::entity::{PlayerId, trident::Owner};
        use crate::simulation::damage::Cause;
        let snowball = Cause::PLAYER_THROWN.by(Some(Owner::Player(PlayerId(2))));
        let mut v = Vitals { since_damage: 1.0, ..Vitals::default() };
        assert!(!v.refuses_zero_hit(snowball, false));
        assert!(v.refuses_zero_hit(snowball, true), "creative");
        v.blocked_zero_hit(snowball);
        assert_eq!(v.since_damage(), 1e3, "no flash or tilt");
        assert_eq!(v.cooling_down(), Some(0.0), "the cooldown restarted at 0");
        assert_eq!(v.hits_landed(), 0);
        assert_eq!(v.credit_player.map(|(p, _)| p), Some(PlayerId(2)));
        assert!(v.refuses_zero_hit(snowball, false), "the next snowball inside the cooldown");
        let health = v.health;
        assert_eq!(v.hurt(2.0, Cause::PLAYER_ATTACK, false, |a| a).1, 2.0);
        assert!(!v.last_hit_fresh(), "a stronger hit inside the cooldown");
        assert_eq!(v.since_damage(), 1e3, "takes no damage event");
        assert_eq!(v.health, health - 2.0);
        v.since_damage = 1.0;
        v.hurt(1.0, Cause::PLAYER_ATTACK, false, |a| a);
        assert_eq!(v.since_damage(), 0.0, "a full hit flashes again");
    }

    /// v1.0 gap Track 8f: a death a player caused names them by their
    /// profile name, once the game looks it up; a mob's or the world's
    /// death names no one, and a lookup that finds no one keeps the words.
    #[test]
    fn a_player_kill_names_the_killer() {
        use crate::entity::{PlayerId, trident::Owner};
        use crate::simulation::damage::Cause;
        use crate::simulation::death_message::Attacker;
        let named = |n: &str| Some(Attacker { name: n.into(), weapon: None, alive: true });
        let mut v = Vitals::default();
        v.hurt(100.0, Cause::PLAYER_ATTACK.by(Some(Owner::Player(PlayerId(2)))), false, |a| a);
        assert_eq!(v.killer.as_ref().map(|k| k.owner), Some(Owner::Player(PlayerId(2))));
        v.name_killer(|o| (o == Owner::Player(PlayerId(2))).then(|| named("Alex")).flatten());
        assert_eq!(v.death.as_deref(), Some("was slain by Alex"));
        assert_eq!(v.killer, None, "named once");
        let mut v = Vitals::default();
        v.hurt(100.0, Cause::PLAYER_ARROW.by(Some(Owner::Player(PlayerId(5)))), false, |a| a);
        v.name_killer(|_| None);
        assert_eq!(v.death.as_deref(), Some("was shot by a player"));
        // v1.0 gap Track 8g: a mob is named as Java names it, or by its
        // custom name.
        let mut v = Vitals::default();
        v.hurt(100.0, Cause::mob("was slain by a zombie").by(Some(Owner::Mob(3))), false, |a| a);
        assert_eq!(v.death.as_deref(), Some("was slain by Zombie"));
        v.name_killer(|_| named("Grumbles"));
        assert_eq!(v.death.as_deref(), Some("was slain by Grumbles"));
    }

    /// v1.0 gap Track 8g: a player who drowns or burns within five seconds
    /// of a hit is "trying to escape" whoever dealt it (`getKillCredit`),
    /// and is no longer after that.
    #[test]
    fn a_death_names_who_the_player_was_escaping() {
        use crate::entity::{PlayerId, trident::Owner};
        use crate::simulation::damage::Cause;
        use crate::simulation::death_message::Attacker;
        let alex = || Some(Attacker { name: "Alex".into(), weapon: None, alive: true });
        let mut v = Vitals::default();
        v.hurt(2.0, Cause::PLAYER_ATTACK.by(Some(Owner::Player(PlayerId(2)))), false, |a| a);
        v.tick(4.0, &Env::default(), false);
        v.hurt(100.0, Cause::DROWN, false, |a| a);
        assert_eq!(v.kill_credit(), Some(Owner::Player(PlayerId(2))));
        v.name_killer(|_| alex());
        assert_eq!(v.death.as_deref(), Some("drowned while trying to escape Alex"));
        let mut v = Vitals::default();
        v.hurt(2.0, Cause::PLAYER_ATTACK.by(Some(Owner::Player(PlayerId(2)))), false, |a| a);
        v.tick(5.5, &Env::default(), false);
        assert_eq!(v.kill_credit(), None);
        v.hurt(100.0, Cause::LAVA, false, |a| a);
        v.name_killer(|_| alex());
        assert_eq!(v.death.as_deref(), Some(CAUSE_LAVA));
    }

    /// v1.0 final F8: a tamed wolf's hit credits its owner
    /// (`resolvePlayerResponsibleForDamage`), and a goat's ram
    /// (`mob_attack_no_aggro`) credits no one but names the goat when it
    /// knocks the player off.
    #[test]
    fn a_tamed_wolfs_owner_takes_the_credit_and_a_goat_knocks_players_off() {
        use crate::entity::{PlayerId, trident::Owner};
        use crate::simulation::damage::Cause;
        use crate::simulation::death_message::Attacker;
        let wolf = Cause::mob("was slain by a wolf").by(Some(Owner::Mob(9))).credited(Some(PlayerId(2)));
        let mut v = Vitals::default();
        v.hurt(2.0, wolf, false, |a| a);
        assert_eq!(v.kill_credit(), Some(Owner::Player(PlayerId(2))));
        v.tick(1.0, &Env::default(), false);
        v.hurt(100.0, Cause::DROWN, false, |a| a);
        v.name_killer(|o| {
            assert_eq!(o, Owner::Player(PlayerId(2)));
            Some(Attacker { name: "Alex".into(), weapon: None, alive: true })
        });
        assert_eq!(v.death.as_deref(), Some("drowned while trying to escape Alex"));

        let goat = Cause::GOAT_RAM.by(Some(Owner::Mob(5)));
        let mut v = Vitals::default();
        v.hurt(2.0, goat, false, |a| a);
        assert_eq!(v.kill_credit(), None, "no_anger");
        v.tick(1.0, &Env::default(), false);
        v.last_fall = 20.0;
        v.hurt(100.0, Cause::FALL, false, |a| a);
        v.name_killer(|o| {
            assert_eq!(o, Owner::Mob(5));
            Some(Attacker { name: "Goat".into(), weapon: None, alive: true })
        });
        assert_eq!(v.death.as_deref(), Some("was doomed to fall by Goat"));
    }

    /// v1.0 final F8: a hit records where the last tick found the player.
    #[test]
    fn a_fall_off_a_ladder_says_so() {
        use crate::simulation::damage::Cause;
        use crate::simulation::death_message::FallLocation;
        let mut v = Vitals::default();
        v.tick(0.05, &Env { fall_location: Some(FallLocation::Ladder), ..Env::default() }, false);
        v.last_fall = 20.0;
        v.hurt(100.0, Cause::FALL, false, |a| a);
        assert_eq!(v.death.as_deref(), Some("fell off a ladder"));
    }

    const DT: f32 = 1.0 / 60.0;

    /// Java's `deathTime` starts at the fatal tick, not at the hit that opened
    /// the immunity window.
    #[test]
    fn death_animation_starts_when_the_player_dies() {
        let mut v = Vitals::default();
        let env = Env::default();
        v.damage(2.0, "test", false);
        for _ in 0..8 {
            v.tick(0.05, &env, false);
        }
        assert_eq!(v.death_time(), None);
        assert!(v.damage(40.0, "test", false) > 0.0 && v.is_dead());
        assert!(v.since_damage() > 0.35, "the fatal hit rode on an older immunity window");
        assert_eq!(v.death_time(), Some(0.0));
        for _ in 0..10 {
            v.tick(0.05, &env, false);
        }
        assert!((v.death_time().unwrap() - 0.5).abs() < 1e-4);
        assert!(v.visible());
        for _ in 0..10 {
            v.tick(0.05, &env, false);
        }
        assert!(!v.visible());
        v.respawn();
        assert_eq!(v.death_time(), None);
        assert!(v.visible());
    }

    #[test]
    fn magma_hurts_without_igniting_and_frost_walker_protects() {
        let mut v = Vitals::default();
        let magma = Env { on_magma: true, ..Env::default() };
        assert_eq!(v.tick(0.05, &magma, false).hot_floor, 1.0);
        assert_eq!(v.tick(1.0, &Env::default(), false).burn, 0.0);
        assert_eq!(v.tick(0.05, &Env { frost_walker: true, ..magma }, false).hot_floor, 0.0);
        assert_eq!(v.tick(0.05, &magma, true).hot_floor, 0.0);
    }

    #[test]
    fn fire_keeps_burning_then_water_rain_and_creative_extinguish_it() {
        let mut v = Vitals::default();
        let fire = Env { in_fire: true, ..Env::default() };
        assert_eq!(v.tick(DT, &fire, false).fire, 1.0, "contact hurts immediately");
        let soul = Env { in_soul_fire: true, ..fire };
        assert_eq!(Vitals::default().tick(DT, &soul, false).fire, 2.0, "soul fire hurts twice as much");
        assert!(v.burning());
        assert_eq!(v.tick(1.0, &Env::default(), false).burn, 1.0, "burns after leaving fire");
        for _ in 0..8 {
            v.tick(1.0, &Env::default(), false);
        }
        assert!(!v.burning(), "fire expires");
        for extinguished in [Env { in_water: true, ..Env::default() }, Env { wet: true, ..Env::default() }] {
            v.tick(DT, &fire, false);
            assert!(v.burning());
            let h = v.tick(DT, &extinguished, false);
            assert_eq!((h.fire, h.burn), (0.0, 0.0));
            assert!(!v.burning());
        }
        v.tick(DT, &fire, false);
        let h = v.tick(DT, &fire, true);
        assert_eq!((h.fire, h.burn), (0.0, 0.0));
        assert!(!v.burning());
        let lava = Env { in_lava: true, ..Env::default() };
        v.tick(DT, &lava, false);
        v.tick(10.0, &Env::default(), false);
        assert!(v.burning(), "lava ignites for longer than fire");
        v.respawn();
        assert!(!v.burning());
    }

    #[test]
    fn natural_regeneration_rule_stops_hunger_and_peaceful_healing() {
        let mut v = Vitals { health: 10.0, ..Default::default() };
        for _ in 0..20 {
            v.tick_rules(1.0, &Env::default(), false, Difficulty::Normal, false);
        }
        assert_eq!(v.health, 10.0);

        for _ in 0..5 {
            v.tick_rules(1.0, &Env::default(), false, Difficulty::Peaceful, false);
        }
        assert_eq!(v.health, 10.0);
        assert_eq!(v.hunger.food, MAX_FOOD);
    }

    fn ground(y: f64) -> Env {
        Env { y, on_ground: true, ..Env::default() }
    }

    fn air(y: f64) -> Env {
        Env { y, ..Env::default() }
    }

    /// Falls from `from` to `to` in `steps` frames and lands.
    fn fall(v: &mut Vitals, from: f64, to: f64, landing: Env) -> Hurts {
        v.tick(DT, &ground(from), false);
        for i in 0..=20 {
            let y = from + (to - from) * i as f64 / 20.0;
            v.tick(DT, &air(y), false);
        }
        v.tick(DT, &landing, false)
    }

    #[test]
    fn armor_blocks_most_of_small_hits() {
        assert_eq!(armor_reduce(4.0, 0, 0.0), 4.0);
        assert!((armor_reduce(4.0, 20, 0.0) - 4.0 * 7.0 / 25.0).abs() < 1e-5, "20 points block 72%");
        assert!((armor_reduce(4.0, 7, 0.0) - 4.0 * (1.0 - 5.0 / 25.0)).abs() < 1e-5);
        // A huge blast gets through more of it.
        assert!(armor_reduce(40.0, 20, 0.0) / 40.0 > 0.2);
        // Java: 20 armor leaves 12 of a 20-damage hit with no toughness, 8
        // with full diamond's 8 toughness and 7.2 with Netherite's 12.
        assert!((armor_reduce(20.0, 20, 0.0) - 20.0 * (1.0 - 10.0 / 25.0)).abs() < 1e-4);
        assert!((armor_reduce(20.0, 20, 8.0) - 20.0 * (1.0 - 15.0 / 25.0)).abs() < 1e-4);
        assert!((armor_reduce(20.0, 20, 12.0) - 20.0 * (1.0 - (20.0 - 20.0 / 5.0) / 25.0)).abs() < 1e-4);
        let kb = glam::DVec3::new(6.0, 5.0, 0.0);
        assert!((knockback_taken(kb, 0.4) - kb * 0.6).length() < 1e-6);
        assert_eq!(knockback_taken(kb, 1.2), glam::DVec3::ZERO);
    }

    #[test]
    fn fall_damage_thresholds() {
        assert_eq!(fall_damage(0.0), 0.0);
        assert_eq!(fall_damage(3.0), 0.0);
        assert_eq!(fall_damage(3.9), 0.0);
        assert_eq!(fall_damage(74.00001 - 70.00001), 1.0);
        assert_eq!(fall_damage(4.0), 1.0);
        assert_eq!(fall_damage(10.5), 7.0);
        assert_eq!(fall_damage(-5.0), 0.0);
    }

    #[test]
    fn hay_bales_scale_landing_damage_by_the_pinned_java_multiplier() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/building.json")).unwrap();
        assert_eq!(HAY_FALL_MULTIPLIER, fixture["hay_fall_multiplier"].as_f64().unwrap() as f32);
        for case in fixture["hay_fall_cases"].as_array().unwrap() {
            assert_eq!(hay_fall_damage(case["distance"].as_f64().unwrap()), case["damage"].as_f64().unwrap() as f32);
        }
        let mut v = Vitals::default();
        let hay = Env { on_hay: true, ..ground(64.0) };
        assert_eq!(fall(&mut v, 84.0, 64.0, hay).fall, 3.0, "20 blocks onto hay vs 17 on stone");
        assert_eq!(fall(&mut v, 84.0, 64.0, ground(64.0)).fall, 17.0);
    }

    /// v1.0 gap Track 1: `PointedDripstoneBlock.fallOn` calls
    /// `causeFallDamage(fallDistance + 2.5, 2, stalagmite)`: twenty blocks
    /// onto an upward tip are `floor(19.5 * 2)` stalagmite damage, a short
    /// hop onto one hurts too, and Jump Boost still counts.
    #[test]
    fn upward_dripstone_tips_double_the_fall_as_stalagmite_damage() {
        let mut v = Vitals::default();
        let tip = Env { on_stalagmite: true, ..ground(64.0) };
        let h = fall(&mut v, 84.0, 64.0, tip);
        assert_eq!((h.fall, h.stalagmite), (0.0, 39.0));
        // One block: (1 + 2.5 - 3) * 2 = 1.
        let h = fall(&mut v, 65.0, 64.0, tip);
        assert_eq!((h.fall, h.stalagmite), (0.0, 1.0));
        // Standing on one is no fall.
        assert_eq!(v.tick(DT, &tip, false).stalagmite, 0.0);
        use crate::simulation::damage::{Cause, DamageTag, DamageType};
        assert_eq!(Cause::STALAGMITE.kind, DamageType::Stalagmite);
        assert!(Cause::STALAGMITE.is(DamageTag::IsFall) && Cause::STALAGMITE.is(DamageTag::BypassesArmor));
    }

    /// v0.16 Track D: a shelf mushroom's `fallDistanceReduction(0.5F)`
    /// halves the fall distance `Block.fallOn` passes on.
    #[test]
    fn shelf_mushrooms_halve_the_fall() {
        let mut v = Vitals::default();
        let shelf = Env { fall_reduction: 0.5, ..ground(64.0) };
        assert_eq!(fall(&mut v, 84.0, 64.0, shelf).fall, 7.0, "20 blocks count as 10");
    }

    #[test]
    fn slime_blocks_cancel_landing_damage() {
        // `SlimeBlock.fallOn`: `causeFallDamage(distance, 0.0F, ...)`, or nothing when sneaking.
        let mut v = Vitals::default();
        let slime = Env { on_slime: true, ..ground(64.0) };
        assert_eq!(fall(&mut v, 104.0, 64.0, slime).fall, 0.0);
        assert_eq!(fall(&mut v, 104.0, 64.0, ground(64.0)).fall, 37.0);
    }

    #[test]
    fn landing_after_fall_hurts() {
        let mut v = Vitals::default();
        // A jump peaking 1.25 blocks up does nothing.
        v.tick(DT, &ground(64.0), false);
        v.tick(DT, &air(65.25), false);
        assert_eq!(v.tick(DT, &ground(64.0), false).fall, 0.0);
        // Ten blocks: 7 damage.
        let hurts = fall(&mut v, 74.0, 64.0, ground(64.0));
        assert_eq!(hurts.fall, 7.0);
        // Stepping off a 4-block ledge counts from the ledge top.
        v.tick(DT, &ground(68.0), false);
        v.tick(DT, &air(67.99), false);
        assert_eq!(v.tick(DT, &ground(64.0), false).fall, 1.0);
        // Standing still never hurts.
        for _ in 0..10 {
            assert_eq!(v.tick(DT, &ground(64.0), false).fall, 0.0);
        }
    }

    #[test]
    fn water_and_flight_break_falls() {
        let mut v = Vitals::default();
        let splash = Env { y: 60.0, in_water: true, ..Env::default() };
        assert_eq!(fall(&mut v, 100.0, 60.0, splash).fall, 0.0);
        // Swimming to the bottom afterwards is not a fall either.
        assert_eq!(v.tick(DT, &ground(58.0), false).fall, 0.0);

        let mut v = Vitals::default();
        // A flight down from 100 forgets the height.
        v.tick(DT, &Env { y: 100.0, flying: true, ..Env::default() }, false);
        v.tick(DT, &Env { y: 66.0, flying: true, ..Env::default() }, false);
        // Flight stops 2 blocks up: only those 2 blocks count.
        v.tick(DT, &air(65.0), false);
        assert_eq!(v.tick(DT, &ground(64.0), false).fall, 0.0);
    }

    /// v1.1 Track 2 (PLY-02c): `Entity.checkFallDamage` adds each downward
    /// move to `fallDistance` and a rise takes nothing off, so a fall broken
    /// by a lift (a wind charge) keeps what it fell before: 5 blocks, a
    /// 3-block rise, then 14 more land as 19 (16 damage), not as the 14
    /// below the second peak (11).
    #[test]
    fn a_rise_mid_fall_keeps_the_fall_before_it() {
        let mut v = Vitals::default();
        v.tick(DT, &ground(80.0), false);
        for y in [77.5, 75.0, 76.5, 78.0, 74.0, 70.0, 66.0] {
            assert_eq!(v.tick(DT, &air(y), false).fall, 0.0);
        }
        assert!((v.fall_distance(66.0) - 17.0).abs() < 1e-9, "{}", v.fall_distance(66.0));
        let landing = v.tick(DT, &ground(64.0), false);
        assert!((landing.landed - 19.0).abs() < 1e-9, "{}", landing.landed);
        assert_eq!(landing.fall, 16.0);
        assert_eq!(v.fall_distance(64.0), 0.0, "the landing resets it");
        // Water anywhere on the way still breaks it.
        v.tick(DT, &air(74.0), false);
        v.tick(DT, &Env { y: 70.0, in_water: true, ..Env::default() }, false);
        assert_eq!(v.tick(DT, &ground(64.0), false).fall, 3.0, "only the 6 blocks after the water");
    }

    /// v1.1 Track 2: a save mid-fall keeps the accumulated fall (`fall_state`'s
    /// `fall_distance` and `last_y`, saved since v1.0 round 2), so the landing
    /// after a reload hurts as much; `peak` is still written for older
    /// builds, and a v1.0 save's own `peak` is ignored.
    #[test]
    fn a_saved_fall_lands_as_hard_after_reload() {
        let mut v = Vitals::default();
        v.tick(DT, &ground(80.0), false);
        for y in [75.0, 78.0, 70.0] {
            v.tick(DT, &air(y), false);
        }
        let saved = v.fall_state().expect("a fall in progress is saved");
        assert_eq!(saved["fall_distance"], 13.0);
        assert_eq!(saved["last_y"], 70.0);
        assert_eq!(saved["peak"], 83.0, "for older builds: 13 blocks above 70");
        let mut back = Vitals::default();
        back.restore_fall_state(&saved);
        assert_eq!(back.tick(DT, &ground(64.0), false).fall, 16.0);
        // A v1.0 save: its peak (78) isn't what the landing measures.
        let old =
            serde_json::json!({"peak": 78.0, "fall_distance": 13.0, "last_y": 70.0, "impact_y": null, "grace": 0});
        let mut back = Vitals::default();
        back.restore_fall_state(&old);
        assert_eq!(back.tick(DT, &ground(64.0), false).fall, 16.0);
        // Standing still saves nothing.
        assert!(back.fall_state().is_none());
    }

    #[test]
    fn drowning_after_air_runs_out() {
        let mut v = Vitals::default();
        let under = Env { y: 50.0, in_water: true, head_in_water: true, ..Env::default() };
        let mut t = 0.0;
        let mut first_hurt = None;
        while t < 20.0 {
            let h = v.tick(DT, &under, false);
            t += DT;
            if h.drown > 0.0 && first_hurt.is_none() {
                first_hurt = Some(t);
                assert_eq!(h.drown, 2.0);
            }
            if t < MAX_AIR - 0.1 {
                assert!(v.air > 0.0, "air ran out early at {t}");
                assert!(v.bubbles() >= 1);
            }
        }
        let first = first_hurt.expect("never drowned");
        assert!((MAX_AIR + 0.9..MAX_AIR + 1.1).contains(&first), "first drown hit at {first}");
        assert_eq!(v.bubbles(), 0);

        // Surfacing refills air within a few seconds.
        for _ in 0..(4.0 / DT) as usize {
            v.tick(DT, &ground(50.0), false);
        }
        assert_eq!(v.air, MAX_AIR);
        assert_eq!(v.bubbles(), AIR_BUBBLES);
    }

    /// Ticks `secs` of standing still.
    fn wait(v: &mut Vitals, secs: f32) {
        for _ in 0..(secs / DT) as usize {
            v.tick(DT, &ground(0.0), false);
        }
    }

    #[test]
    fn regeneration_runs_on_food() {
        // Full and saturated: half a heart every 0.5 s, paid in saturation.
        let mut v = Vitals::default();
        v.damage(6.0, "test", false);
        wait(&mut v, 1.1);
        assert!(v.health >= 15.5, "fast regen: {}", v.health);
        // Saturation gone, food 18-19: half a heart every 4 s.
        let mut v = Vitals { hunger: Hunger::restore(18.0, 0.0, 0.0), ..Vitals::default() };
        v.damage(6.0, "test", false);
        wait(&mut v, 3.9);
        assert_eq!(v.health, 14.0);
        wait(&mut v, 0.2);
        assert_eq!(v.health, 15.0);
        // Each heal costs 6 exhaustion, so healing eats into the bar.
        wait(&mut v, 4.0 * 6.0);
        assert!(v.hunger.food < 18.0 && v.hunger.food > 15.0, "food {}", v.hunger.food);
        // Below 18 food there is no regeneration.
        let healed = v.health;
        wait(&mut v, 10.0);
        assert_eq!(v.health, healed);
    }

    #[test]
    fn exhaustion_drains_saturation_then_food() {
        let mut h = Hunger::default();
        h.exhaust(4.0 * 5.0);
        assert_eq!((h.food, h.saturation), (MAX_FOOD, 0.0));
        h.exhaust(4.0 * 3.0);
        assert_eq!(h.food, 17.0);
        // Sprinting 40 blocks costs one point (a little more, for rounding);
        // walking costs nothing.
        let mut v = Vitals { hunger: Hunger::restore(17.0, 0.0, 0.0), ..Vitals::default() };
        let sprint = Env { on_ground: true, moved: 0.1, sprinting: true, ..Env::default() };
        for _ in 0..410 {
            v.tick(DT, &sprint, false);
        }
        assert_eq!(v.hunger.food, 16.0);
        let walk = Env { sprinting: false, ..sprint };
        for _ in 0..4000 {
            v.tick(DT, &walk, false);
        }
        assert_eq!(v.hunger.food, 16.0);
        assert!(!Hunger::restore(6.0, 0.0, 0.0).can_sprint() && Hunger::restore(7.0, 0.0, 0.0).can_sprint());
    }

    #[test]
    fn hunger_restore_rejects_non_finite_saved_values() {
        for text in ["NaN", "inf", "-inf"] {
            let invalid = text.parse::<f32>().unwrap();
            for field in 0..3 {
                let mut saved = [12.0, 3.0, 1.0];
                saved[field] = invalid;
                let restored = Hunger::restore(saved[0], saved[1], saved[2]);
                assert_eq!(restored, Hunger::default(), "field {field} contained {text}");
            }
        }
    }

    #[test]
    fn hunger_restore_preserves_finite_values_and_clamps_bounds() {
        for (saved, expected) in [
            ([12.0, 3.0, 1.0], [12.0, 3.0, 1.0]),
            ([-1.0, -2.0, -3.0], [0.0, 0.0, 0.0]),
            ([30.0, 40.0, 5.0], [MAX_FOOD, MAX_FOOD, EXHAUSTION_PER_POINT]),
            ([6.0, 8.0, 0.5], [6.0, 6.0, 0.5]),
        ] {
            let restored = Hunger::restore(saved[0], saved[1], saved[2]);
            assert_eq!([restored.food, restored.saturation, restored.exhaustion], expected);
            assert_eq!(restored.timer, 0.0);
        }
    }

    #[test]
    fn eating_and_starving() {
        let mut h = Hunger::restore(10.0, 0.0, 0.0);
        h.eat(8, 12.8);
        assert_eq!((h.food, h.saturation), (18.0, 12.8));
        h.eat(8, 12.8);
        assert_eq!((h.food, h.saturation), (MAX_FOOD, MAX_FOOD), "both capped");
        assert!(!h.can_eat());

        // An empty bar hurts every 4 s, down to half a heart.
        let mut v = Vitals { hunger: Hunger::restore(0.0, 0.0, 0.0), ..Vitals::default() };
        let mut taken = 0.0;
        for _ in 0..(200.0 / DT) as usize {
            let h = v.tick(DT, &ground(0.0), false);
            taken += v.damage(h.starve, CAUSE_STARVE, false);
        }
        assert_eq!(v.health, 1.0);
        assert_eq!(taken, 19.0);
        assert!(!v.is_dead());
        // Creative players don't get hungry.
        let mut v = Vitals::default();
        let sprint = Env { on_ground: true, moved: 1.0, sprinting: true, ..Env::default() };
        for _ in 0..1000 {
            v.tick(DT, &sprint, true);
        }
        assert_eq!(v.hunger, Hunger::default());
    }

    #[test]
    fn starvation_floors_follow_java_difficulty() {
        for (difficulty, floor, dead) in
            [(Difficulty::Easy, 10.0, false), (Difficulty::Normal, 1.0, false), (Difficulty::Hard, 0.0, true)]
        {
            let mut v = Vitals { hunger: Hunger::restore(0.0, 0.0, 0.0), ..Vitals::default() };
            for _ in 0..(200.0 / DT) as usize {
                let h = v.tick_difficulty(DT, &ground(0.0), false, difficulty);
                v.damage(h.starve, CAUSE_STARVE, false);
            }
            assert_eq!(v.health, floor);
            assert_eq!(v.is_dead(), dead);
        }
    }

    #[test]
    fn peaceful_restores_health_and_food_without_starving() {
        let mut v = Vitals { health: 10.0, hunger: Hunger::restore(10.0, 0.0, 0.0), ..Vitals::default() };
        for _ in 0..20 {
            let h = v.tick_difficulty(0.05, &ground(0.0), false, Difficulty::Peaceful);
            assert_eq!(h.starve, 0.0);
        }
        assert_eq!((v.health, v.hunger.food), (11.0, 12.0));
    }

    #[test]
    fn peaceful_regeneration_follows_server_player_tick_regeneration() {
        // Once a second one health point and one saturation point, and a food
        // point every half second, all behind natural regeneration.
        let mut v = Vitals { health: 10.0, hunger: Hunger::restore(10.0, 0.0, 0.0), ..Vitals::default() };
        for _ in 0..40 {
            v.tick_difficulty(0.05, &ground(0.0), false, Difficulty::Peaceful);
        }
        assert_eq!((v.health, v.hunger.food, v.hunger.saturation), (12.0, 14.0, 2.0));
        let mut off = Vitals { health: 10.0, hunger: Hunger::restore(10.0, 0.0, 0.0), ..Vitals::default() };
        for _ in 0..40 {
            off.tick_rules(0.05, &ground(0.0), false, Difficulty::Peaceful, false);
        }
        assert_eq!((off.health, off.hunger.food, off.hunger.saturation), (10.0, 10.0, 0.0), "natural regeneration off");
        let mut normal = Vitals { health: 10.0, hunger: Hunger::restore(10.0, 0.0, 0.0), ..Vitals::default() };
        for _ in 0..40 {
            normal.tick_difficulty(0.05, &ground(0.0), false, Difficulty::Normal);
        }
        assert_eq!((normal.health, normal.hunger.food), (10.0, 10.0), "other difficulties heal through food only");
        // Saturation tops out at 20.
        let mut full = Vitals { hunger: Hunger::restore(20.0, 19.5, 0.0), ..Vitals::default() };
        for _ in 0..60 {
            full.tick_difficulty(0.05, &ground(0.0), false, Difficulty::Peaceful);
        }
        assert_eq!(full.hunger.saturation, 20.0);
        // `tickRegeneration` has no game mode check: Creative heals too.
        let mut creative = Vitals { health: 10.0, ..Vitals::default() };
        creative.tick_difficulty(2.0, &ground(0.0), true, Difficulty::Peaceful);
        assert_eq!(creative.health, 12.0);
    }

    #[test]
    fn peaceful_exhaustion_spends_saturation_but_never_food() {
        let mut v = Vitals { hunger: Hunger::restore(20.0, 5.0, 0.0), ..Vitals::default() };
        v.tick_rules(0.05, &ground(0.0), false, Difficulty::Peaceful, false);
        v.hunger.exhaust(4.0 * 12.0);
        assert_eq!((v.hunger.food, v.hunger.saturation), (20.0, 0.0));
        v.tick_rules(0.05, &ground(0.0), false, Difficulty::Normal, false);
        v.hunger.exhaust(4.0 * 3.0);
        assert_eq!(v.hunger.food, 17.0, "outside Peaceful food pays");
    }

    #[test]
    fn peaceful_with_an_empty_bar_starves_only_above_ten_health() {
        // `FoodData.tick` hurts above 10 health on every difficulty, and
        // Peaceful has no lower floor of its own.
        let mut v = Vitals { hunger: Hunger::restore(0.0, 0.0, 0.0), ..Vitals::default() };
        for _ in 0..(400.0 / DT) as usize {
            let h = v.tick_rules(DT, &ground(0.0), false, Difficulty::Peaceful, false);
            v.damage(h.starve, CAUSE_STARVE, false);
        }
        assert_eq!(v.health, 10.0);
    }

    #[test]
    fn lava_halves_a_fall_every_tick() {
        // v1.9 Track 6: Java 26.4 halves `fallDistance` in lava after each
        // move's descent: a 20-block drop into a lava pool, sinking four
        // ticks before the floor, lands with about two blocks of fall left.
        let mut v = Vitals::default();
        v.apply_effect(crate::simulation::effects::Effect::FireResistance, 0, 6000);
        let mut fall = 0.0;
        for y in (20..=40).rev() {
            fall += v.tick(DT, &Env { y: y as f64, ..Env::default() }, false).fall;
        }
        // The tick that enters the lava began in air: no halving yet.
        let entry = Env { y: 19.0, in_lava: true, ..Env::default() };
        fall += v.tick(DT, &entry, false).fall;
        for y in [18.0, 17.0, 16.0] {
            fall += v.tick(DT, &Env { y, in_lava: true, lava_before_move: true, ..Env::default() }, false).fall;
        }
        let floor = Env { y: 15.0, in_lava: true, lava_before_move: true, on_ground: true, ..Env::default() };
        let landing = v.tick(DT, &floor, false);
        // 21 blocks by y 19; then (21 + 1) / 2 = 11, 6 and 3.5; the landing
        // at 15: (3.5 + 1) / 2 = 2.25 (26.3: 3.1875).
        assert!((landing.landed - 2.25).abs() < 1e-9, "{}", landing.landed);
        assert!(fall + landing.fall <= 1.0, "a cushioned landing, not the whole drop");
    }

    #[test]
    fn lava_burns_every_half_second() {
        let mut v = Vitals::default();
        let lava = Env { y: 10.0, in_water: true, in_lava: true, ..Env::default() };
        let mut taken = 0.0;
        for _ in 0..60 {
            let h = v.tick(1.0 / 60.0, &lava, false);
            taken += v.damage(h.lava, CAUSE_LAVA, false);
        }
        // One second in lava: hits at 0 s and 0.5 s.
        assert_eq!(taken, 8.0);
        assert_eq!(v.tick(0.1, &lava, true).lava, 0.0, "creative is immune");
    }

    #[test]
    fn creative_is_immune() {
        let mut v = Vitals::default();
        assert_eq!(v.damage(100.0, "test", true), 0.0);
        assert_eq!(v.health, MAX_HEALTH);
        let under = Env { head_in_water: true, in_water: true, ..Env::default() };
        for _ in 0..(30.0 / DT) as usize {
            let h = v.tick(DT, &under, true);
            assert_eq!(h.drown, 0.0);
        }
        assert_eq!(v.air, MAX_AIR);
        assert!(!v.is_dead());
    }

    #[test]
    fn hurt_immunity_absorbs_repeated_hits() {
        let mut v = Vitals::default();
        assert_eq!(v.damage(3.0, "test", false), 3.0);
        assert_eq!(v.damage(3.0, "test", false), 0.0);
        assert_eq!(v.damage(5.0, "test", false), 2.0);
        assert_eq!(v.health, 15.0);
        for _ in 0..(INVULNERABLE / DT) as usize + 2 {
            v.tick(DT, &ground(0.0), false);
        }
        assert_eq!(v.damage(3.0, "test", false), 3.0);
    }

    /// v1.0 gap Track 8d: `hurtServer` compares the hit with `lastHurt`
    /// before armor; only what lands goes through armor (`reduce`) and
    /// Resistance, and armor wears by that.
    #[test]
    fn the_hurt_cooldown_sees_hits_before_armor() {
        let mut v = Vitals::default();
        let half = |a: f32| a * 0.5;
        let cause: super::super::damage::Cause = "test".into();
        assert_eq!(v.hurt(6.0, cause, false, half), (6.0, 3.0));
        assert_eq!(v.cooling_down(), Some(6.0));
        // 7 after armor is 3.5, but what lands is 7 - 6 before it.
        assert_eq!(v.hurt(7.0, cause, false, half), (1.0, 0.5));
        assert_eq!(v.hurt(7.0, cause, false, half), (0.0, 0.0));
        assert_eq!(v.health, 20.0 - 3.5);
        for _ in 0..(INVULNERABLE / DT) as usize + 2 {
            v.tick(DT, &ground(0.0), false);
        }
        assert_eq!(v.cooling_down(), None);
    }

    /// Java's `Player.actuallyHurt`: absorption is spent first, after the
    /// reductions the caller applies, and an absorbed hit costs no exhaustion.
    #[test]
    fn absorption_takes_damage_before_health() {
        use super::super::effects::Effect;
        let mut v = Vitals::default();
        assert_eq!(v.apply_effect(Effect::Absorption, 1, 2400), 0.0);
        assert_eq!(v.effects.absorption(), 8.0);
        // Fully absorbed: the hit still lands (immunity starts, `taken` is the whole hit).
        assert_eq!(v.damage(3.0, "test", false), 3.0);
        assert_eq!((v.health, v.effects.absorption(), v.hunger.exhaustion), (20.0, 5.0, 0.0));
        assert_eq!(v.since_damage(), 0.0);
        // A stronger hit inside the immunity window deals only the 2.0 extra.
        assert_eq!(v.damage(5.0, "test", false), 2.0);
        assert_eq!((v.health, v.effects.absorption(), v.hunger.exhaustion), (20.0, 3.0, 0.0));
        for _ in 0..(INVULNERABLE / DT) as usize + 2 {
            v.tick(DT, &ground(0.0), false);
        }
        // Partly absorbed: 3 soaked, 4.5 hurt.
        assert_eq!(v.damage(7.5, "test", false), 7.5);
        assert_eq!((v.health, v.effects.absorption()), (15.5, 0.0));
        assert_eq!(v.hunger.exhaustion, EXHAUST_DAMAGE);
        v.respawn();
        assert_eq!((v.effects.absorption(), v.effects.max_absorption()), (0.0, 0.0));
    }

    #[test]
    fn creative_players_keep_their_absorption_and_resistance_applies_before_it() {
        use super::super::effects::Effect;
        let mut v = Vitals::default();
        v.apply_effect(Effect::Absorption, 0, 2400);
        assert_eq!(v.damage(100.0, "test", true), 0.0);
        assert_eq!(v.effects.absorption(), 4.0);
        v.apply_effect(Effect::Resistance, 0, 2400);
        // 10 * (1 - 0.2) = 8: four soaked, four hurt.
        v.damage(10.0, "test", false);
        assert_eq!((v.effects.absorption(), v.health), (0.0, 16.0));
    }

    /// One rule tick with the adapters' part: Poison and Wither through
    /// [`Vitals::damage`] (no armor here).
    fn tick_effects(v: &mut Vitals) -> Hurts {
        use super::super::damage::Cause;
        let h = v.tick_rules(0.05, &ground(0.0), false, Difficulty::Normal, false);
        for (damage, cause) in [(h.poison, Cause::MAGIC), (h.wither, Cause::WITHER)] {
            if damage > 0.0 {
                v.damage(damage, cause, false);
            }
        }
        h
    }

    /// Poison is magic damage through `hurtServer`, so absorption takes it,
    /// and the spent effect ends on the following tick.
    #[test]
    fn poison_is_absorbed_until_the_hearts_run_out() {
        use super::super::effects::Effect;
        let mut v = Vitals::default();
        v.apply_effect(Effect::Poison, 0, 600);
        v.apply_effect(Effect::Absorption, 0, 2400);
        for _ in 0..100 {
            tick_effects(&mut v);
        }
        // Poison I hurts at 600, 575, 550 and 525 ticks left: four points, all absorbed.
        assert_eq!(v.health, 20.0);
        assert_eq!(v.effects.absorption(), 0.0);
        assert!(!v.effects.has(Effect::Absorption));
        for _ in 0..50 {
            tick_effects(&mut v);
        }
        assert_eq!(v.health, 18.0, "500 and 475 ticks left hurt health");
    }

    /// v1.0 R2: `PoisonMobEffect.applyEffectTick` hurts while health is
    /// above 1 (`hurtServer(magic, 1)`), and Wither always; the rule tick
    /// hands both to the adapter instead of taking health itself, and the
    /// hits start and respect the hurt cooldown like any other.
    #[test]
    fn poison_and_wither_are_hits_through_the_hurt_path() {
        use super::super::effects::Effect;
        let mut v = Vitals::default();
        v.apply_effect(Effect::Poison, 0, 600);
        let h = v.tick_rules(0.05, &ground(0.0), false, Difficulty::Normal, false);
        assert_eq!((h.poison, h.wither, v.health), (1.0, 0.0, 20.0), "the rule tick takes nothing itself");
        assert_eq!(v.damage(h.poison, super::super::damage::Cause::MAGIC, false), 1.0);
        // The poison hit started the cooldown: a 3 inside it lands only 2.
        assert_eq!(v.damage(3.0, "test", false), 2.0);
        assert_eq!(v.health, 17.0);
        // Health 1.5 is above 1, so the hit lands and leaves half a heart;
        // at 0.5 Poison does nothing.
        let mut v = Vitals::default();
        v.apply_effect(Effect::Poison, 0, 600);
        v.health = 1.5;
        tick_effects(&mut v);
        assert_eq!(v.health, 0.5);
        for _ in 0..100 {
            assert_eq!(tick_effects(&mut v).poison, 0.0);
        }
        assert_eq!(v.health, 0.5);
        // Wither II (every 20 ticks) kills at half a heart.
        v.effects.clear();
        v.apply_effect(Effect::Wither, 1, 200);
        let h = tick_effects(&mut v);
        assert_eq!(h.wither, 1.0);
        assert!(v.is_dead());
        assert_eq!(v.killed_by(), Some(super::super::damage::DamageType::Wither));
    }

    /// v1.0 R2: `Player.actuallyHurt`'s statistics, in tenths rounded per
    /// hit: what absorption took (`DAMAGE_ABSORBED`) and what health lost
    /// (`DAMAGE_TAKEN`).
    #[test]
    fn hits_count_damage_taken_and_absorbed() {
        use super::super::effects::Effect;
        let mut v = Vitals::default();
        v.apply_effect(Effect::Absorption, 0, 2400);
        v.damage(5.25, "test", false);
        assert_eq!(v.damage_stats, [13, 40, 0]);
        // Resistance I reduces a 10.0 hit by 20% (2.0 = 20 tenths resisted).
        v.since_damage = INVULNERABLE;
        v.effects.add(super::super::effects::Effect::Resistance, 0, 200);
        v.hurt(10.0, crate::simulation::damage::Cause::mob("slain"), false, |d| d);
        assert_eq!(v.damage_stats, [13 + 80, 40, 20]);
        assert_eq!(v.health, 10.75);
    }

    /// v1.0 R2: `hurtServer` runs `onMobHurt` after every hit that landed,
    /// the killing one too, but not after one the hurt cooldown refused.
    #[test]
    fn infested_counts_every_landed_hit_including_the_last() {
        use super::super::effects::Effect;
        let mut v = Vitals::default();
        v.apply_effect(Effect::Infested, 0, 600);
        v.damage(2.0, "test", false);
        v.damage(1.0, "test", false);
        assert_eq!(v.infested_hits, 1, "the second hit was refused");
        v.health = 1.0;
        v.tick_rules(0.6, &ground(0.0), false, Difficulty::Normal, false);
        v.damage(5.0, "test", false);
        assert!(v.is_dead());
        assert_eq!(v.infested_hits, 2);
    }

    /// Real player physics on generated terrain feeding the rules.
    #[test]
    fn falls_through_player_physics() {
        use crate::player::{MoveInput, Player};
        use crate::world::World;
        use crate::world::block::Block;
        use crate::world::terrain::Generator;
        use glam::{DVec3, IVec3};
        use std::sync::Arc;
        use std::time::{Duration, Instant};

        // Generation 1 terrain: `is_idle` waits for fluids, and generation
        // 2's springs keep pouring until simulated.
        let generator = Arc::new(Generator::with_generation(
            7,
            crate::world::terrain::Dimension::Overworld,
            crate::world::terrain::Generation::V1,
        ));
        let spawn = generator.find_spawn();
        let mut world = World::new(generator, Default::default(), 3);
        let deadline = Instant::now() + Duration::from_secs(20);
        while !(world.loaded_chunks() > 0 && world.is_idle()) {
            world.update(spawn.as_dvec3());
            world.clear_mesh_updates();
            assert!(Instant::now() < deadline, "world never settled");
            std::thread::sleep(Duration::from_millis(1));
        }
        let (x, z) = (spawn.x, spawn.z);
        let ground =
            (0..512).rev().find(|&y| world.get_block(IVec3::new(x, y, z)).is_some_and(|b| b.is_solid())).unwrap();
        let top = ground as f64 + 1.0;

        let drop = |world: &World, height: f64| {
            let mut player = Player::new(DVec3::new(x as f64 + 0.5, top + height, z as f64 + 0.5));
            let mut v = Vitals::default();
            v.tick(DT, &Env { y: player.pos.y, ..Env::default() }, false);
            let mut taken = 0.0;
            for _ in 0..240 {
                player.tick(MoveInput::default(), world);
                let env = Env {
                    y: player.pos.y,
                    on_ground: player.on_ground,
                    flying: player.flying,
                    in_water: player.in_water,
                    head_in_water: player.head_in_water(world),
                    in_lava: player.in_lava(world),
                    ..Env::default()
                };
                let h = v.tick(DT, &env, false);
                taken += v.damage(h.fall, CAUSE_FALL, false);
            }
            assert!(player.on_ground, "player never landed");
            (taken, v.death)
        };
        assert_eq!(drop(&world, 3.0), (0.0, None));
        assert_eq!(drop(&world, 10.0), (7.0, None));
        assert_eq!(drop(&world, 30.0), (27.0, Some(CAUSE_FALL.to_string())));

        // Two blocks of water cushion the same fall.
        world.set_block(IVec3::new(x, ground + 1, z), Block::WATER);
        world.set_block(IVec3::new(x, ground + 2, z), Block::WATER);
        assert_eq!(drop(&world, 30.0), (0.0, None));
    }

    #[test]
    fn death_and_respawn() {
        let mut v = Vitals::default();
        v.damage(25.0, CAUSE_FALL, false);
        assert_eq!(v.health, 0.0);
        assert_eq!(v.death.as_deref(), Some(CAUSE_FALL));
        // Dead players take no more damage and do not regenerate.
        assert_eq!(v.damage(5.0, "test", false), 0.0);
        for _ in 0..(10.0 / DT) as usize {
            v.tick(DT, &ground(0.0), false);
        }
        assert_eq!(v.health, 0.0);
        v.respawn();
        assert!(!v.is_dead());
        assert_eq!((v.health, v.air), (MAX_HEALTH, MAX_AIR));
        assert_eq!(v.hunger, Hunger::default());

        let restored = Vitals::restore(0.0, 3.0, None);
        assert!(restored.is_dead());
        let restored = Vitals::restore(7.5, 99.0, None);
        assert_eq!((restored.health, restored.air), (7.5, MAX_AIR));
        // v1.0 gap Track 8e: an old save's TNT death comes back in Java's
        // words; v1.0 gap Track 8g: so does a mob's, by Java's name for it,
        // and one saved in Java's words stays.
        let restored = Vitals::restore(0.0, 3.0, Some("was blown up by TNT".into()));
        assert_eq!(restored.death.as_deref(), Some("blew up"));
        let restored = Vitals::restore(0.0, 3.0, Some("was slain by a zombie".into()));
        assert_eq!(restored.death.as_deref(), Some("was slain by Zombie"));
        let restored = Vitals::restore(0.0, 3.0, Some("was fireballed by a ghast".into()));
        assert_eq!(restored.death.as_deref(), Some("was blown up by Ghast"));
        let restored = Vitals::restore(0.0, 3.0, Some("was slain by Grumbles".into()));
        assert_eq!(restored.death.as_deref(), Some("was slain by Grumbles"));
    }
}

#[cfg(test)]
mod powder_snow_tests {
    use super::*;
    #[test]
    fn java_freezing_reaches_140_and_damage_uses_entity_tick_modulo_40() {
        let mut v = Vitals::default();
        let snow = Env { in_powder_snow: true, ..Default::default() };
        for tick in 1..=200 {
            let h = v.tick_rules(0.05, &snow, false, Difficulty::Normal, false);
            assert_eq!(v.ticks_frozen, tick.min(140));
            assert_eq!(h.freeze, if tick == 160 || tick == 200 { 1.0 } else { 0.0 }, "tick {tick}");
        }
        for tick in 1..=70 {
            v.tick(0.05, &Env::default(), false);
            assert_eq!(v.ticks_frozen, 140 - tick * 2);
        }
    }
    /// v1.9 Track 3: Java 26.4's Freezing effect freezes a tick every tick
    /// out of powder snow, adds to powder snow's, and a full freeze under
    /// it hurts 1.5 every 40 ticks; leather or burning keeps the freeze
    /// off without removing the effect.
    #[test]
    fn the_freezing_effect_freezes_the_player_and_hurts_one_and_a_half() {
        use crate::simulation::effects::Effect;
        let mut v = Vitals::default();
        v.effects.add(Effect::Freezing, 0, 900);
        let air = Env::default();
        let mut hurt = 0.0;
        for tick in 1..=200 {
            let h = v.tick_rules(0.05, &air, false, Difficulty::Normal, false);
            assert_eq!(v.ticks_frozen, tick.min(140));
            hurt += h.freeze;
            assert_eq!(h.freeze, if tick == 160 || tick == 200 { 1.5 } else { 0.0 }, "tick {tick}");
        }
        assert_eq!(hurt, 3.0);
        let mut v = Vitals::default();
        v.effects.add(Effect::Freezing, 0, 900);
        let snow = Env { in_powder_snow: true, ..Default::default() };
        for _ in 0..10 {
            v.tick(0.05, &snow, false);
        }
        assert_eq!(v.ticks_frozen, 20, "powder snow and the effect add up");
        let leather = Env { freeze_immune: true, ..Default::default() };
        for _ in 0..5 {
            v.tick(0.05, &leather, false);
        }
        assert_eq!(v.ticks_frozen, 10);
        assert!(v.effects.has(Effect::Freezing), "leather keeps the effect");
        v.ignite(5.0);
        for _ in 0..3 {
            v.tick(0.05, &air, false);
        }
        assert_eq!(v.ticks_frozen, 0, "no freeze while burning");
    }

    #[test]
    fn catching_fire_thaws_a_frozen_player_at_once() {
        // `Entity.igniteForTicks` calls `clearFreeze`.
        for ignite in [
            (|v: &mut Vitals| v.ignite(5.0)) as fn(&mut Vitals),
            |v| _ = v.tick(0.05, &Env { in_fire: true, ..Default::default() }, false),
            |v| _ = v.tick(0.05, &Env { in_lava: true, ..Default::default() }, false),
        ] {
            let mut v = Vitals { ticks_frozen: 140, ..Vitals::default() };
            ignite(&mut v);
            assert_eq!(v.ticks_frozen, 0);
        }
    }

    #[test]
    fn java_leather_piece_prevents_freezing_and_powder_extinguishes_and_cushions() {
        let mut v = Vitals::default();
        let snow = Env { in_powder_snow: true, freeze_immune: true, ..Default::default() };
        v.ticks_frozen = 100;
        for _ in 0..200 {
            assert_eq!(v.tick(0.05, &snow, false).freeze, 0.0);
        }
        assert_eq!(v.ticks_frozen, 0);
        v.tick(0.05, &Env { in_fire: true, ..Default::default() }, false);
        assert!(v.burning());
        let h = v.tick(0.05, &snow, false);
        assert!(!v.burning());
        assert_eq!((h.fire, h.burn), (0.0, 0.0));
        let mut v = Vitals::default();
        v.tick(0.05, &Env { y: 20.0, ..Default::default() }, false);
        let h = v.tick(0.05, &Env { y: 0.9, on_ground: true, on_powder_snow: true, ..Default::default() }, false);
        assert_eq!(h.fall, 0.0);
    }
}
