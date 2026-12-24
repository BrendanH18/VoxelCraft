//! Authoritative per-player gameplay state, independent of devices and presentation.
//!
//! Desktop, controller, LAN and CLI adapters own one of these for each player.
//! Camera, hand animation and screen navigation belong to their adapters.
pub mod advancements;
mod archaeology;
pub mod books;
pub mod bundles;
pub use archaeology::Stroke;
mod allay;
pub mod combat;
mod components;
pub mod consumption;
mod copper_golem;
mod departure;
pub mod events;
pub mod hands;
pub mod interact;
mod jukebox;
mod lodestone;
pub mod menus;
pub mod mining;
pub mod mod_events;
pub mod placement;
pub mod raid;
pub mod ranged;
mod recipes;
mod recovery;
#[cfg(test)]
mod soul_speed_tests;
pub mod stats;
pub mod storage;
mod treading;
mod weapons;
mod wood;
pub mod workstations;
use glam::{DVec3, IVec3};

use crate::{
    entity::{Entities, PlayerId},
    inventory::{Inventory, Stack},
    player::Player,
    rules::GameMode,
    simulation::survival::Vitals,
    world::block::{Block, Facing},
};

pub struct PlayerSession {
    pub id: PlayerId,
    pub player: Player,
    pub inventory: Inventory,
    pub vitals: Vitals,
    pub mode: GameMode,
    /// v1.13 Track 0: what this player's actions tell the mods and ask them.
    pub mods: crate::mods::Mods,
    /// v1.13 Track 5: what the mods said of the current click.
    clicks: mod_events::Clicks,
    /// Transient workstation inputs are owned by the player, not a device.
    pub work: [Option<Stack>; 3],
    /// v0.15 Track B: the stonecutter recipe (`selectedRecipeIndex`) or loom
    /// pattern (`selectedBannerPatternIndex`, as a `BannerPattern` index)
    /// chosen on the open workstation, and the stonecutter input it was
    /// chosen for.
    pub work_choice: Option<u16>,
    pub work_input: Option<crate::item::Item>,
    /// Seconds in bed, at most 5 (`Player.sleepCounter`, counted in whole
    /// ticks by [`PlayerSession::tick_sleep`]).
    pub sleeping: Option<f32>,
    /// The bed `sleeping` lies in, so waking can stand the player up beside it.
    sleep_spot: Option<SleepSpot>,
    /// v1.14 Track 4: ticks until the view has cleared after getting up
    /// (`Player.WAKE_UP_DURATION`). Not saved.
    pub waking: u8,
    pub spawn_bed: Option<IVec3>,
    pub spawn_point: Option<IVec3>,
    /// v1.0 R2: the yaw and pitch, in Java degrees, stored with the spawn
    /// (`LevelData.RespawnData`): the look the player had when they last
    /// lay down in their spawn bed (`startSleepInBed`), or `/spawnpoint`'s
    /// rotation (none given is 0, 0). A bed's stand-up search starts from
    /// the yaw; a spawn point respawns facing both. Saved; older saves,
    /// like Java's data fixer, give 0, 0.
    pub spawn_angle: [f32; 2],
    /// v1.0 R2: the pitch [`PlayerSession::personal_spawn`] chose for the
    /// respawn that follows it ([`PlayerSession::respawn`] takes it).
    respawn_pitch: f32,
    /// The Nether respawn anchor last set as the respawn point (it replaces
    /// a bed, and a bed replaces it).
    pub spawn_anchor: Option<IVec3>,
    /// Where and in which dimension this player last died
    /// (`Player.lastDeathLocation`), which recovery compasses point to.
    pub last_death: Option<(IVec3, crate::world::terrain::Dimension)>,
    /// Whether the current death has been recorded in `last_death`.
    death_recorded: bool,
    /// Damage of a stalactite that landed in this player's box during the
    /// last world tick, taken as it landed (as mobs are hit) and applied by
    /// the next vitals tick.
    pub stalactite: f32,
    /// v1.14 Track 5: where a dedicated server's spawn protection keeps this
    /// player from trampling (the spawn and the radius); the server sets it.
    pub protected_spawn: Option<(IVec3, u32)>,
    /// The player's ender chest contents (`PlayerEnderChestContainer`),
    /// shared by every ender chest and saved with the player.
    pub ender: crate::world::chest::Chest,
    /// Respawns since this session started (not saved). LAN uses it to tell
    /// a client its body was replaced, whichever path respawned it.
    pub respawns: u32,
    /// v1.6 Track 5: who was credited with the death the last respawn
    /// followed (`getKillCredit` as the body died; not saved), for the
    /// scoreboard's team kill criteria when a respawn comes before their
    /// tick.
    pub death_credit: Option<crate::entity::trident::Owner>,
    combat: combat::State,
    ranged: ranged::State,
    consumption: consumption::State,
    brushing: archaeology::State,
    /// v1.0 gap track 6: a bundle being emptied by holding use.
    bundle_use: bundles::State,
    hands: hands::State,
    /// v1.14 Track 6: what a stack's own effects have left to do.
    components: components::State,
    mining: mining::State,
    weapons: weapons::State,
    /// v0.15 Track D: the block the player last stood in, for Frost
    /// Walker's `location_changed` effect (Java's `lastPos`, not saved).
    frost_last: Option<IVec3>,
    /// v1.0 Track 5: the Frost Walker level last seen, so putting boots on
    /// runs the effect (`runLocationChangedEffects` for the slot; not saved).
    frost_level: u8,
    /// v1.0 Track 5: ticks counted for Soul Speed's `periodic_tick` (Java's
    /// `tickCount`, not saved).
    soul_ticks: u32,
    /// v0.15 Track E: where Bad Omen became Raid Omen (Java's saved
    /// `raid_omen_position`); the raid starts there when the omen ends.
    pub raid_omen_pos: Option<IVec3>,
    /// v1.4: Java's statistics, saved as `stats`.
    pub stats: stats::Stats,
    /// v1.4: the current death is in the statistics.
    death_counted: bool,
    /// v1.4: the vehicle and place of the last riding statistic.
    ridden: Option<(u32, DVec3)>,
    /// v1.4 Track 5: command tags (`Entity.tags`), saved as `tags`.
    pub tags: crate::entity::tags::Tags,
    /// v1.5 Track 4: an operator (permission level 2 or more), set by the
    /// game each tick; never saved.
    pub operator: bool,
    /// A use that reached a sign on the server. Never saved or received
    /// from a client. The command dispatcher consumes it once.
    sign_click: Option<Box<wood::SignClick>>,
    /// v1.4: advancement progress, saved as `advancements`.
    pub advancements: crate::advancement::Progress,
    /// v1.4: what this player did since the last [`Self::tick_progress`].
    events: Vec<events::PlayerEvent>,
    /// The last of the levels' reports this player has read.
    reports_seen: u64,
    /// v1.4: what the advancement triggers remember between ticks.
    pub watch: advancements::Watch,
    /// v0.18 Track 5: known and highlighted recipes and the book's
    /// settings (Java's saved `recipeBook`).
    pub recipe_book: crate::crafting::book::RecipeBook,
    /// v1.0 second gap round R11f: the parrots on this player's shoulders
    /// (`ServerPlayer.shoulderEntityLeft`/`Right`).
    pub shoulders: crate::entity::shoulder::Shoulders,
    /// v1.7 Track 6: the entity `/spectate` put this spectator's camera on
    /// (`ServerPlayer.camera`); not saved, as Java's isn't.
    pub camera: Option<crate::commands::riding::Camera>,
    /// v1.8 Track 7: the locator bar icon `/waypoint modify` set
    /// (`LivingEntity.locatorBarIcon`), saved as `locator_bar_icon` and kept
    /// through respawn (`ServerPlayer.restoreFrom`).
    pub waypoint_icon: crate::waypoints::Icon,
    /// v0.18 Track 2: the anvil's name box (`AnvilMenu.itemName`) and the
    /// left-hand stack it was typed for. Not saved: Java's menu forgets it
    /// when the screen closes or the left input changes.
    anvil_name: Option<(Stack, String)>,
    /// v1.13 Track 4: the mod menu this player has open.
    menu: Option<menus::OpenMenu>,
}

/// Where a sleeper lay down: the bed's head block and the spot on it.
#[derive(Clone, Copy)]
struct SleepSpot {
    head: IVec3,
    /// From the bed's foot to its head.
    facing: Facing,
    lie: DVec3,
}

/// How far a sleeper may drift from where they lay down (collision settles
/// them a hair above the bed) and still count as lying there; a teleport or
/// dimension change moves them further.
const LIE_DRIFT: f64 = 0.05;

/// v1.0 round 2 R1: whether a sleeper at `pos` still lies where they lay
/// down at `lie`: Java's `setPosToBed` puts them 0.125 above the bed, and
/// the sleeping box settles onto it, so they may sink that far.
fn still_lying(lie: DVec3, pos: DVec3) -> bool {
    let sink = lie.y - pos.y;
    (lie - pos).with_y(0.0).length() < LIE_DRIFT && (-LIE_DRIFT..0.125 + LIE_DRIFT).contains(&sink)
}

/// Java's default spawn angle (yaw 0, facing south along +Z) in VoxelCraft's
/// yaw convention, where yaw 0 faces +X. Used for the world spawn, which
/// stores no angle of its own.
pub const DEFAULT_SPAWN_YAW: f32 = std::f32::consts::FRAC_PI_2;

/// v1.0 R2 / v1.1 Track 1 (PLY-03c): how far round a bed's foot
/// [`PlayerSession::personal_spawn`]'s stand-up search reads, so the cells a
/// respawn waits to load (`findStandUpPosition`'s offsets reach two blocks
/// behind the head and one to either side; Java loads them as it goes).
pub const BED_SEARCH_REACH: i32 = 2;

/// Personal spawn selection; adapters supply their existing world-spawn fallback.
pub struct PersonalSpawn {
    pub position: Option<DVec3>,
    /// The yaw to respawn with: Java's `RespawnPosAngle`, which looks at the
    /// bed from where the player stands, else [`DEFAULT_SPAWN_YAW`].
    pub yaw: f32,
    pub missing_bed: bool,
}

impl PlayerSession {
    /// v1.5 Track 4: `Player.canUseGameMasterBlocks`: an operator in
    /// Creative (`abilities.instabuild`).
    pub fn can_use_game_master_blocks(&self) -> bool {
        self.operator && self.mode == crate::rules::GameMode::Creative
    }

    /// v1.0 second gap round R13: the bed head this player sleeps in
    /// (its `OCCUPIED` state, which villagers' bed claims read).
    pub fn sleeping_bed(&self) -> Option<IVec3> {
        self.sleeping.and(self.sleep_spot.as_ref().map(|s| s.head))
    }
    /// v0.18 Track 2: what the anvil's name box holds for the item now in
    /// the left input, `None` while it still shows the item's own name
    /// (`AnvilScreen.slotChanged` resets the box when that item changes).
    pub fn anvil_name(&self) -> Option<&str> {
        let (stack, name) = self.anvil_name.as_ref()?;
        (self.work[0] == Some(*stack)).then_some(name.as_str())
    }

    /// Types `name` into the anvil's name box for the item in the left
    /// input (`ServerboundRenameItemPacket`): filtered and refused past 50
    /// characters as `AnvilMenu.validateName` does. Returns whether it took.
    pub fn set_anvil_name(&mut self, name: &str) -> bool {
        let Some(left) = self.work[0] else {
            self.anvil_name = None;
            return false;
        };
        match crate::enchant::valid_anvil_name(name) {
            Some(name) => {
                self.anvil_name = Some((left, name));
                true
            }
            None => false,
        }
    }

    /// Forgets the name box (the anvil screen closed).
    pub fn clear_anvil_name(&mut self) {
        self.anvil_name = None;
    }

    /// `ServerExplosion.hurtEntities` for this player and a blast of `power`
    /// at `center`, with the blocks still standing: the damage before
    /// difficulty and armor, and the push in blocks per second. Spectators
    /// and flying Creative players aren't pushed (`hitPlayers`).
    pub fn blast<W: crate::physics::BlockSource + ?Sized>(
        &self,
        world: &W,
        center: DVec3,
        power: f32,
    ) -> Option<(f32, DVec3)> {
        let player = &self.player;
        if self.mode == GameMode::Spectator || player.pos.distance(center) > f64::from(power) * 2.0 {
            return None;
        }
        let (min, max) = player.collision_shape().aabb(player.pos);
        let exposure = crate::world::explosion::seen_percent(world, center, min, max);
        let (damage, knockback) = crate::entity::explosion_damage(power, player.pos.distance(center), exposure)?;
        let pushed = !(self.mode.is_creative() && player.flying);
        let resisted = knockback * (1.0 - self.explosion_knockback_resistance());
        let push = if pushed { (player.eye() - center).normalize_or_zero() * resisted } else { DVec3::ZERO };
        Some((damage, push * crate::knockback::TICK_RATE))
    }

    /// Default Java 26.3 block interaction range, including Creative's modifier.
    pub fn block_reach(&self) -> f64 {
        // v1.7 Track 6: `block_interaction_range`, Creative's +0.5 an
        // `add_value` modifier on Java's 4.5.
        if self.vitals.attributes.is_empty() {
            return self.mode.block_reach();
        }
        let d = crate::entity::attributes::by_id("block_interaction_range").expect("an attribute");
        let own = [(self.mode.block_reach() - 4.5, crate::entity::attributes::Operation::AddValue)];
        self.vitals.attributes.value(d, 4.5, &own)
    }

    /// `ServerPlayer.setCamera(null)`: back to its own eyes, which look
    /// their own way at once.
    pub fn reset_camera(&mut self) {
        self.camera = None;
        let p = &mut self.player;
        (p.spectated_eye, p.spectated_from, p.spectated_player) = (None, None, None);
    }

    /// v1.7 Track 6: `ServerPlayer.tick`'s camera: a spectator watching an
    /// entity is put where it is, looking where it looks; it lets go when
    /// the entity is gone, the player sneaks (`wantsToStopRiding`) or
    /// leaves Spectator mode. `players` finds another player.
    pub fn follow_camera(
        &mut self,
        world: &crate::world::World,
        entities: &crate::entity::Entities,
        players: impl Fn(PlayerId) -> Option<crate::spectating::Watched>,
        sneaking: bool,
    ) {
        use crate::commands::riding::Camera;
        // v1.8 Track 6: the view is the watched entity's eyes.
        self.player.spectated_eye = None;
        self.player.spectated_from = None;
        self.player.spectated_player = None;
        let Some(camera) = self.camera else { return };
        if self.mode != GameMode::Spectator || sneaking {
            self.camera = None;
            return;
        }
        let at = match camera {
            // v1.14 Track 9: from their eyes, crouching or gliding too.
            Camera::Player(id) => players(id).map(|w| {
                self.player.spectated_player = Some(w.view);
                ((w.feet, w.look), Some(w.eye_height))
            }),
            _ => camera.key(world, entities).and_then(|k| {
                let at = crate::spectating::placement(world, entities, k)?;
                // v1.14 Track 9: along a mob's head, as Java's camera looks.
                let look = crate::spectating::view_rotation(world, entities, k, 1.0)?;
                Some(((at.pos, look), Some(at.eye_height)))
            }),
        };
        let Some(((pos, [yaw, pitch]), eye)) = at else {
            self.camera = None;
            return;
        };
        self.player.spectated_eye = eye;
        self.player.spectated_from = Some([self.player.yaw, self.player.pitch]);
        self.player.pos = pos;
        self.player.vel = DVec3::ZERO;
        (self.player.yaw, self.player.pitch) = crate::agent::command::from_java_rotation(yaw, pitch);
    }

    /// v1.7 Track 6: keeps what the player's body reads of `/attribute`'s
    /// changes in step with them (after a change and a load).
    pub fn sync_attributes(&mut self) {
        use crate::entity::attributes::by_id;
        let a = &self.vitals.attributes;
        self.player.speed_attribute = a.parts("movement_speed", crate::knockback::PLAYER_SPEED);
        // v1.8 Track 6: the attributes the body reads while it moves. The
        // game adds no modifiers of its own to these, so a change is the
        // value; Swift Sneak, Depth Strider and Soul Speed add theirs later.
        let value = |id: &str| {
            let d = by_id(id).expect("an attribute");
            a.changed(d, d.default, &[])
        };
        let changed = |id: &str| a.parts(id, by_id(id).expect("an attribute").default).map(crate::player::Changed);
        self.player.attrs = crate::player::BodyAttributes {
            scale: value("scale").map(|v| v as f32),
            gravity: value("gravity"),
            jump_strength: value("jump_strength").map(|v| v as f32),
            step_height: value("step_height").map(|v| v as f32),
            sneaking_speed: changed("sneaking_speed"),
            water_movement_efficiency: changed("water_movement_efficiency"),
            movement_efficiency: changed("movement_efficiency"),
            friction_modifier: value("friction_modifier").map(|v| v as f32),
            air_drag_modifier: value("air_drag_modifier").map(|v| v as f32),
            bounciness: value("bounciness"),
        };
        // `onAttributeUpdated`: absorption above a lowered maximum is lost.
        let cap = self.vitals.max_absorption();
        if self.vitals.effects.absorption() > cap {
            self.vitals.effects.set_absorption(cap);
        }
        // Health above a lowered maximum is lost (`LivingEntity.setHealth`).
        let max = self.vitals.max_health();
        if self.vitals.health > max {
            self.vitals.health = max;
        }
    }

    /// v1.8 Track 6: `knockback_resistance`: Netherite's 0.1 a piece with
    /// `/attribute`'s changes, within -2..=1.
    pub fn knockback_resistance(&self) -> f32 {
        let own = f64::from(self.inventory.knockback_resistance());
        self.vitals.attribute("knockback_resistance", &[(own, crate::entity::attributes::Operation::AddValue)]) as f32
    }

    /// v1.8 Track 6: `explosion_knockback_resistance`: Blast Protection's
    /// 0.15 a level with `/attribute`'s changes, within 0..=1.
    pub fn explosion_knockback_resistance(&self) -> f64 {
        let own = self.inventory.explosion_knockback_resistance();
        self.vitals
            .attribute("explosion_knockback_resistance", &[(own, crate::entity::attributes::Operation::AddValue)])
    }

    /// v1.8 Track 6: `getArmorValue` (`floor` of `armor`) and
    /// `armor_toughness`: the worn armour's with `/attribute`'s changes.
    pub fn armor(&self) -> (u32, f32) {
        use crate::entity::attributes::Operation::AddValue;
        let inv = &self.inventory;
        let (points, toughness) = (inv.armor_points(), inv.armor_toughness());
        let a = &self.vitals.attributes;
        if !a.touches("armor") && !a.touches("armor_toughness") {
            return (points, toughness);
        }
        let points = self.vitals.attribute("armor", &[(f64::from(points), AddValue)]).floor() as u32;
        let toughness = self.vitals.attribute("armor_toughness", &[(f64::from(toughness), AddValue)]) as f32;
        (points, toughness)
    }

    /// v1.8 Track 6: `getLuck`: Luck and Bad Luck's 1 a level with
    /// `/attribute`'s changes.
    pub fn luck(&self) -> f32 {
        self.vitals.attribute("luck", &[]) as f32
    }

    /// v1.8 Track 6: the mining attributes for [`crate::mining::Digger`],
    /// when `/attribute` changed one of them.
    pub fn dig_attributes(&self, held: Option<crate::inventory::Stack>) -> Option<crate::mining::DigAttributes> {
        use crate::entity::attributes::Operation::{AddMultipliedTotal, AddValue};
        let a = &self.vitals.attributes;
        if ["mining_efficiency", "block_break_speed", "submerged_mining_speed"].iter().all(|id| !a.touches(id)) {
            return None;
        }
        let held = held.map_or(crate::enchant::Enchants::NONE, |s| s.active_enchants());
        let efficiency = f64::from(crate::enchant::efficiency_bonus(held));
        let aqua = self.inventory.armor[0].map_or(0, |s| s.enchants.level(crate::enchant::Enchantment::AquaAffinity));
        let aqua = [(4.0 * f64::from(aqua), AddMultipliedTotal)];
        Some(crate::mining::DigAttributes {
            mining_efficiency: self.vitals.attribute("mining_efficiency", &[(efficiency, AddValue)]) as f32,
            block_break_speed: self.vitals.attribute("block_break_speed", &[]) as f32,
            submerged_mining_speed: self
                .vitals
                .attribute("submerged_mining_speed", if aqua[0].0 > 0.0 { &aqua } else { &[] })
                as f32,
        })
    }

    /// v1.8 Track 6: `Camera.alignWithEntity`'s distance for this player:
    /// `camera_distance` times `scale`, as floats.
    pub fn third_person_distance(&self) -> f64 {
        f64::from(self.vitals.attribute("camera_distance", &[]) as f32 * self.player.scale())
    }

    /// Java 26.3 `Container.stillValidBlockEntity`: an open block screen stays
    /// usable while the block's cell is within block reach + 4 of the eye.
    pub fn can_keep_using_block(&self, pos: IVec3) -> bool {
        let range = self.block_reach() + 4.0;
        let min = pos.as_dvec3();
        crate::physics::box_distance_squared(self.player.eye(), min, min + DVec3::ONE) < range * range
    }

    /// Java 26.3 range for an open entity screen (vehicle storage, trading):
    /// entity reach + 4, measured to the entity's box.
    pub fn entity_screen_range(&self) -> f64 {
        self.entity_reach() + 4.0
    }

    pub fn block_target(&self, world: &crate::world::World) -> Option<(IVec3, IVec3)> {
        self.block_hit(world).map(|h| (h.cell, h.normal))
    }

    /// The targeted block with the exact point the crosshair meets it.
    pub fn block_hit(&self, world: &crate::world::World) -> Option<crate::world::BlockHit> {
        world.raycast_hit(self.player.eye(), self.player.forward().as_dvec3(), self.block_reach())
    }

    /// During an off-hand use the two stacks are temporarily swapped.
    /// `EntityCollisionContext.isHoldingItem` still tests the main hand.
    fn main_hand_item(&self, slot: usize) -> Option<crate::item::Item> {
        let hand = if self.clicks.off { self.inventory.offhand } else { *self.inventory.slots.get(slot)? };
        hand.map(|s| s.item)
    }

    pub fn holds_light(&self, slot: usize) -> bool {
        self.main_hand_item(slot) == Some(crate::item::Item::from_block(Block::LIGHT))
    }

    /// `ClientLevel.getMarkerParticleTarget` checks Creative and the held
    /// item, independent of the operator tab or the player's permissions.
    pub fn marker_block(&self, slot: usize) -> Option<Block> {
        if !self.mode.is_creative() {
            return None;
        }
        self.main_hand_item(slot)?.block().filter(|b| matches!(*b, Block::BARRIER | Block::LIGHT))
    }

    pub fn block_hit_with(&self, world: &crate::world::World, slot: usize) -> Option<crate::world::BlockHit> {
        if self.holds_light(slot) {
            world.raycast_light(self.player.eye(), self.player.forward().as_dvec3(), self.block_reach())
        } else {
            self.block_hit(world)
        }
    }

    pub fn block_target_with(&self, world: &crate::world::World, slot: usize) -> Option<(IVec3, IVec3)> {
        self.block_hit_with(world, slot).map(|h| (h.cell, h.normal))
    }

    pub fn new(id: PlayerId, pos: DVec3) -> Self {
        Self {
            id,
            player: {
                // R18: stuck arrows and stingers are placed by the player's id.
                let mut player = Player::new(pos);
                player.stuck.seed = i64::from(id.0);
                player
            },
            inventory: Inventory::default(),
            vitals: Vitals::default(),
            mode: GameMode::Survival,
            mods: Default::default(),
            clicks: Default::default(),
            work: [None; 3],
            work_choice: None,
            work_input: None,
            sleeping: None,
            sleep_spot: None,
            waking: 0,
            spawn_bed: None,
            spawn_point: None,
            spawn_angle: [0.0; 2],
            respawn_pitch: 0.0,
            spawn_anchor: None,
            last_death: None,
            death_recorded: false,
            stalactite: 0.0,
            protected_spawn: None,
            ender: Default::default(),
            respawns: 0,
            death_credit: None,
            combat: Default::default(),
            ranged: Default::default(),
            consumption: Default::default(),
            brushing: Default::default(),
            bundle_use: Default::default(),
            hands: Default::default(),
            components: Default::default(),
            mining: Default::default(),
            weapons: Default::default(),
            frost_last: None,
            frost_level: 0,
            soul_ticks: 0,
            raid_omen_pos: None,
            stats: Default::default(),
            death_counted: false,
            ridden: None,
            tags: Default::default(),
            operator: false,
            sign_click: None,
            advancements: Default::default(),
            events: Vec::new(),
            reports_seen: events::Reports::now(),
            watch: Default::default(),
            recipe_book: Default::default(),
            anvil_name: None,
            menu: None,
            shoulders: Default::default(),
            camera: None,
            waypoint_icon: Default::default(),
        }
    }

    pub fn from_parts(id: PlayerId, player: Player, inventory: Inventory, vitals: Vitals, mode: GameMode) -> Self {
        // A player loaded dead died before the save.
        let death_counted = vitals.is_dead();
        Self {
            id,
            player,
            inventory,
            vitals,
            mode,
            mods: Default::default(),
            clicks: Default::default(),
            work: [None; 3],
            work_choice: None,
            work_input: None,
            sleeping: None,
            sleep_spot: None,
            waking: 0,
            spawn_bed: None,
            spawn_point: None,
            spawn_angle: [0.0; 2],
            respawn_pitch: 0.0,
            spawn_anchor: None,
            last_death: None,
            death_recorded: false,
            stalactite: 0.0,
            protected_spawn: None,
            ender: Default::default(),
            respawns: 0,
            death_credit: None,
            combat: Default::default(),
            ranged: Default::default(),
            consumption: Default::default(),
            brushing: Default::default(),
            bundle_use: Default::default(),
            hands: Default::default(),
            components: Default::default(),
            mining: Default::default(),
            weapons: Default::default(),
            frost_last: None,
            frost_level: 0,
            soul_ticks: 0,
            raid_omen_pos: None,
            stats: Default::default(),
            death_counted,
            ridden: None,
            tags: Default::default(),
            operator: false,
            sign_click: None,
            advancements: Default::default(),
            events: Vec::new(),
            reports_seen: events::Reports::now(),
            watch: Default::default(),
            recipe_book: Default::default(),
            anvil_name: None,
            menu: None,
            shoulders: Default::default(),
            camera: None,
            waypoint_icon: Default::default(),
        }
    }

    /// Keep the mode and its movement abilities together for every adapter.
    pub fn set_mode(&mut self, mode: GameMode) {
        self.cancel_consumption();
        self.mode = mode;
        self.player.can_fly = mode.can_fly();
        self.player.noclip = mode == GameMode::Spectator;
        self.player.fly_speed = crate::spectating::FLY_SPEED;
        self.player.flying = mode == GameMode::Spectator || (self.player.flying && self.player.can_fly);
    }

    /// Java 26.3 `ServerPlayer.die`, shared by every adapter: actions stop;
    /// status effects stay until the respawn replaces the body. Unless the player is a spectator or
    /// `keepInventory` is on, the inventory, workstation inputs and `extra`
    /// (an adapter's crafting grid) drop where it died, except Curse of
    /// Vanishing items, with `min(7 × level, 100)` experience. Kept,
    /// `extra` goes back into the inventory as Java's closing grid does.
    pub fn die(&mut self, entities: &mut Entities, keep_inventory: bool, extra: Vec<Stack>) {
        self.end_level_actions(entities);
        self.release_customer(entities);
        // A fatal hit can be observed both by the damage handler and at
        // the end of the same tick. Only the first runs the death effects.
        if self.death_counted {
            return;
        }
        self.tell_death();
        self.count_death(entities);
        self.record_death_in(entities.dimension);
        let pos = self.player.pos;
        // `tellNeutralMobsThatIDied`, gated on `forgive_dead_players`.
        entities.player_died(self.id, pos);
        // v0.15 Track D: `triggerOnDeathMobEffects` (Wind Charged, Weaving,
        // Oozing); the effects themselves end with the respawn.
        entities.player_death_effects(&self.vitals.effects, pos);
        self.vitals.infested_hits = 0;
        // v1.13 Track 4: an open mod menu's items, as the grid's.
        let (back, dropped) = self.leave_mod_menu();
        if keep_inventory || self.mode == GameMode::Spectator {
            self.inventory.return_stacks(extra.into_iter().chain(back));
            dropped.into_iter().for_each(|s| self.inventory.spill_stack(s));
            self.drop_overflow(entities);
            return;
        }
        let stacks = self.inventory.take_all().into_iter().chain(self.work.iter_mut().filter_map(Option::take));
        for stack in stacks.chain(extra).chain(back).chain(dropped) {
            if !stack.active_enchants().has(crate::enchant::Enchantment::VanishingCurse) {
                entities.scatter(stack, pos);
            }
        }
        let xp = self.vitals.xp.die();
        entities.spawn_xp(pos, xp);
    }

    /// v0.15 Track D: rolls the silverfish of hits taken under Infested
    /// since the last call. Every adapter calls it once a tick after damage.
    pub fn settle_effect_hooks(&mut self, entities: &mut Entities) {
        // v1.0 R2: adapters settle right after each hit lands, so the roll
        // happens at the hit, the killing one included (26.3's `die` keeps
        // the effects). A totem that saved the player cleared Infested
        // first, and its hit rolls nothing.
        // v1.0 R2 / v1.3 Track 4 (PLY-03a): the hits' damage statistics.
        let [taken, absorbed, resisted] = std::mem::take(&mut self.vitals.damage_stats);
        self.stats.add(stats::Custom::DamageTaken, taken);
        self.stats.add(stats::Custom::DamageAbsorbed, absorbed);
        self.stats.add(stats::Custom::DamageResisted, resisted);
        let hits = std::mem::take(&mut self.vitals.infested_hits);
        if hits > 0 && self.vitals.effects.has(crate::simulation::effects::Effect::Infested) {
            let at = self.player.pos + DVec3::Y * 0.9;
            entities.player_infested_hits(hits, at, self.player.forward().as_dvec3());
        }
    }

    /// v0.16 Track B: `LivingEntity.updateFallFlying`'s wear: a tick that
    /// used the glider costs the worn elytra one durability (Unbreaking's
    /// non-armor chance; none in Creative). Gliding stops at the last point,
    /// so a glide never breaks it. Every adapter calls it once a tick.
    pub fn tick_elytra(&mut self) {
        if !std::mem::take(&mut self.player.glider_used) || self.mode.is_creative() {
            return;
        }
        let Some(worn) = crate::content::elytra::worn_glider(&self.inventory.armor) else { return };
        if let Some(s) = &mut self.inventory.armor[worn]
            && let Some(durability) = s.durability()
            && crate::enchant::wears(s.enchants, false, crate::enchant::roll())
        {
            s.damage = s.damage.saturating_add(1);
            if s.damage >= durability {
                let item = s.item;
                self.inventory.armor[worn] = None;
                self.record(events::PlayerEvent::Broke(item));
            }
        }
    }

    /// v0.15 Track D: Frost Walker (`enchantment/frost_walker.json`'s
    /// `location_changed` effect): when the player moves into another block
    /// while on the ground and not riding, still water around the feet
    /// freezes into frosted ice; since v1.0 Track 5 also when the boots are
    /// put on, as Java runs the effects for a newly equipped slot. Every
    /// adapter calls it once a tick.
    pub fn frost_walk(&mut self, world: &mut crate::world::World, entities: &Entities) -> usize {
        let cell = self.player.pos.floor().as_ivec3();
        let level = crate::enchant::armor_level(&self.inventory.armor, crate::enchant::Enchantment::FrostWalker);
        let equipped = std::mem::replace(&mut self.frost_level, level) != level;
        if self.frost_last == Some(cell) && !equipped {
            return 0;
        }
        self.frost_last = Some(cell);
        if level == 0
            || !self.player.on_ground
            || self.player.vehicle.is_some()
            || self.mode == GameMode::Spectator
            || self.vitals.is_dead()
        {
            return 0;
        }
        world.frost_walk_by(self.player.pos, level, |p| entities.cell_occupied(p), self.event_source())
    }

    /// v1.0 Track 5: Soul Speed's effects that need the inventory or the
    /// world (see [`crate::player::soul_speed`]): the boots' wear rolled by
    /// the last moves (`ItemStack.hurtAndBreak`: Unbreaking's armor chance,
    /// none in Creative, broken at full damage) and, every fifth tick on soul
    /// sand or soul soil while moving, a `soul` particle at the feet
    /// (`spawn_particles`) and, with chance 0.35, `particle.soul_escape`.
    /// Every adapter calls it once a tick. Returns whether the boots broke.
    pub fn tick_soul_speed(&mut self, world: &mut crate::world::World) -> bool {
        use crate::particles::{Burst, Kind, Request};
        self.soul_ticks = self.soul_ticks.wrapping_add(1);
        let wear = std::mem::take(&mut self.player.soul.wear);
        let mut broke = false;
        if wear > 0
            && !self.mode.is_creative()
            && let Some(boots) = &mut self.inventory.armor[3]
            && let Some(max) = boots.durability()
        {
            let worn =
                (0..wear).filter(|_| crate::enchant::wears(boots.enchants, true, crate::enchant::roll())).count();
            boots.damage = boots.damage.saturating_add(worn as u16);
            if boots.damage >= max {
                let item = boots.item;
                self.inventory.armor[3] = None;
                self.record(events::PlayerEvent::Broke(item));
                broke = true;
            }
        }
        let p = &self.player;
        if self.mode != GameMode::Spectator
            && p.soul.emits(self.soul_ticks, p.on_soul_speed_block(world), p.on_ground, p.flying)
        {
            // `in_bounding_box` across the width, 0.1 above the feet, moving
            // back against the wearer's motion (-0.2) and up 0.1.
            let width = 2.0 * crate::player::HALF_WIDTH;
            let x = p.pos.x + (f64::from(crate::enchant::roll()) - 0.5) * width;
            let z = p.pos.z + (f64::from(crate::enchant::roll()) - 0.5) * width;
            let mut burst = Burst::new(Kind::Soul, DVec3::new(x, p.pos.y + 0.1, z), 1);
            burst.velocity = DVec3::new(p.soul.moved.x * -0.2, 0.1, p.soul.moved.z * -0.2);
            world.particles.push(Request::Burst(burst));
            if crate::enchant::roll() < 0.35 {
                // Volume 0.6, pitch uniform in [0.6, 1.0).
                let pitch = 0.6 + 0.4 * crate::enchant::roll();
                world.soul_sounds.push((p.pos, pitch));
            }
        }
        broke
    }

    /// Java's respawn (`ServerPlayer.restoreFrom` after a death): a fresh
    /// body at `at` with full health and food, no effects, fire or fall, and
    /// the mode's abilities. Experience and the death-screen score carry
    /// over only with `keepInventory` or for a spectator
    /// (`transferInventoryXpAndScore`); otherwise only the enchantment seed
    /// does. The spawn bed and point are kept. The new body faces `yaw` with
    /// level pitch, as Java's respawn transition applies the respawn angle.
    pub fn respawn(&mut self, at: DVec3, yaw: f32, keep_inventory: bool) {
        self.cancel_consumption();
        self.cancel_mining();
        self.reset_server_mining();
        // A stalactite that hit the body before respawning stays with it.
        self.stalactite = 0.0;
        self.respawns = self.respawns.wrapping_add(1);
        // A new `ServerPlayer` sees with its own eyes.
        self.reset_camera();
        self.player = Player::new(at);
        // R18: a respawned player has nothing stuck in it.
        self.player.stuck.seed = i64::from(self.id.0);
        self.player.yaw = yaw.rem_euclid(std::f32::consts::TAU);
        // v1.0 R2: a spawn point's stored pitch, else level.
        self.player.pitch = std::mem::take(&mut self.respawn_pitch);
        self.player.can_fly = self.mode.can_fly();
        self.player.noclip = self.mode == GameMode::Spectator;
        self.player.flying = self.mode == GameMode::Spectator;
        let xp = self.vitals.xp;
        self.death_credit = self.vitals.kill_credit();
        self.vitals.respawn();
        // v1.14 Track 3: the new body's first move counts from where it stands.
        self.vitals.arrive_at(at.y);
        self.sync_attributes();
        self.death_counted = false;
        self.death_recorded = false;
        if keep_inventory || self.mode == GameMode::Spectator {
            self.vitals.xp = xp;
        } else {
            self.vitals.xp.seed = xp.seed;
        }
        self.sleeping = None;
        self.sleep_spot = None;
        self.combat = Default::default();
        self.ranged = Default::default();
        self.hands = Default::default();
    }

    /// Lie down at `at` on the bed with this head block and foot-to-head
    /// direction (none for a bed that lost its other half), stopping any
    /// movement.
    pub fn begin_sleep(&mut self, bed: Option<(IVec3, Facing)>, at: DVec3) {
        self.player.pos = at;
        self.player.vel = DVec3::ZERO;
        self.player.flying = false;
        // v1.0 round 2 R1: `startSleeping` sets `Pose.SLEEPING`.
        self.player.sleeping = true;
        self.player.bed_facing = bed.map(|(_, facing)| facing);
        self.player.pose = crate::entity::model::PlayerPose::Sleeping;
        self.sleeping = Some(0.0);
        self.vitals.time_since_rest = 0;
        self.sleep_spot = bed.map(|(head, facing)| SleepSpot { head, facing, lie: at });
    }

    /// v1.14 Track 4: `Player.getSleepTimer`: the whole ticks this player
    /// has been in bed, 0 out of it.
    pub fn sleep_ticks(&self) -> u32 {
        self.sleeping.map_or(0, |t| (t * 20.0).round().max(0.0) as u32)
    }

    /// `Player.tick`'s sleep counter: another tick in bed, up to
    /// `SLEEP_DURATION`; out of bed the view clears.
    pub fn tick_sleep(&mut self) {
        use crate::simulation::sleep::{SLEEP_TICKS, WAKE_UP_TICKS};
        if self.sleeping.is_some() {
            self.sleeping = Some((self.sleep_ticks() + 1).min(SLEEP_TICKS) as f32 / 20.0);
            self.waking = WAKE_UP_TICKS as u8;
        } else {
            self.waking = self.waking.saturating_sub(1);
        }
    }

    /// Get out of bed now (`LivingEntity.stopSleeping`).
    pub fn wake(&mut self, world: &crate::world::World) {
        self.sleeping = None;
        self.settle_wake(world);
    }

    /// Java's `LivingEntity.stopSleeping` position change, for wake-ups that
    /// only clear `sleeping` (damage, jumping, a command): a player still
    /// lying where they lay down moves to the bed's stand-up position and
    /// looks at the bed, level. The spot is the first free one round the bed,
    /// else just above the head; a bed that is gone leaves the player put.
    pub fn settle_wake(&mut self, world: &crate::world::World) {
        use crate::world::dismount;
        if self.sleeping.is_some() {
            // A session restored asleep (a LAN snapshot) lies down too.
            self.player.sleeping = true;
            return;
        }
        if self.player.sleeping {
            // v1.0 round 2 R1: `stopSleeping` stands the player up
            // (`Pose.STANDING`) wherever the stand-up search puts them.
            self.player.sleeping = false;
            self.player.bed_facing = None;
            self.player.pose = crate::entity::model::PlayerPose::Standing;
        }
        let Some(spot) = self.sleep_spot.take().filter(|s| still_lying(s.lie, self.player.pos)) else { return };
        if !world.get_block(spot.head).is_some_and(dismount::is_sleep_head) {
            return;
        }
        let java_yaw = dismount::java_yaw_degrees(self.player.yaw);
        let (stand, yaw) = dismount::bed_stand_up(world, spot.head, spot.facing, java_yaw).unwrap_or_else(|| {
            let above = spot.head + IVec3::Y;
            let stand = DVec3::new(above.x as f64 + 0.5, above.y as f64 + 0.1, above.z as f64 + 0.5);
            (stand, dismount::look_at_bed(stand, spot.head))
        });
        self.player.pos = stand;
        self.player.yaw = yaw.rem_euclid(std::f32::consts::TAU);
        self.player.pitch = 0.0;
    }

    /// v1.0 R2: the player's look as Java's `getYRot` and `getXRot`, in
    /// degrees, which `startSleepInBed` stores with the spawn.
    pub fn look_angle(&self) -> [f32; 2] {
        let (yaw, pitch) = crate::agent::command::java_rotation(self.player.yaw, self.player.pitch);
        [yaw as f32, pitch as f32]
    }

    /// v1.0 R2: the saved form of [`PlayerSession::spawn_angle`], "yaw,pitch".
    pub fn spawn_angle_to_string(&self) -> String {
        format!("{},{}", self.spawn_angle[0], self.spawn_angle[1])
    }

    /// Reads [`PlayerSession::spawn_angle_to_string`]'s text; anything else
    /// (an older save) leaves 0, 0. A pitch is kept within 90 degrees.
    pub fn restore_spawn_angle(&mut self, text: Option<&str>) {
        let parsed = text.and_then(|t| {
            let (yaw, pitch) = t.split_once(',')?;
            let (yaw, pitch) = (yaw.trim().parse::<f32>().ok()?, pitch.trim().parse::<f32>().ok()?);
            (yaw.is_finite() && pitch.is_finite()).then_some([yaw, pitch.clamp(-90.0, 90.0)])
        });
        self.spawn_angle = parsed.unwrap_or([0.0; 2]);
    }

    /// v1.1 Track 1 (PLY-03c): the ground [`PlayerSession::personal_spawn`]
    /// reads in `dimension`, which a respawn waits for: the columns at the
    /// spawn bed's foot and [`BED_SEARCH_REACH`] blocks round it (one rule for
    /// the host and agents), or nothing when no bed is checked there.
    pub fn respawn_ground(&self, dimension: crate::world::terrain::Dimension) -> Option<(IVec3, i32)> {
        if dimension != crate::world::terrain::Dimension::Overworld {
            return None;
        }
        self.spawn_bed.map(|foot| (foot, BED_SEARCH_REACH))
    }

    /// Java's `ServerPlayer.findRespawnAndUseSpawnBlock` for a bed: the spot
    /// beside the bed's head where `AbstractBedBlock.findStandUpPosition`
    /// finds room, facing the bed. A bed that is gone, or boxed in so nobody
    /// fits, is the missing-bed outcome: the spawn is forgotten and the
    /// adapter falls back to the world spawn.
    pub fn personal_spawn(&mut self, world: &crate::world::World) -> PersonalSpawn {
        use crate::world::{dismount, terrain::Dimension};
        self.respawn_pitch = 0.0;
        if world.generator.dimension != Dimension::Overworld {
            return PersonalSpawn { position: None, yaw: DEFAULT_SPAWN_YAW, missing_bed: false };
        }
        let mut missing_bed = false;
        if let Some(foot) = self.spawn_bed {
            // VoxelCraft stores the foot; Java stores (and checks) the head.
            let bed = world
                .get_block(foot)
                .filter(|b| b.is_bed() && !b.is_bed_head())
                .and_then(|half| world.bed_partner(foot, half))
                .and_then(|head| dismount::bed_orientation(foot, head));
            if let Some((position, yaw)) =
                bed.and_then(|(head, facing)| dismount::bed_stand_up(world, head, facing, self.spawn_angle[0]))
            {
                return PersonalSpawn { position: Some(position), yaw, missing_bed: false };
            }
            self.spawn_bed = None;
            missing_bed = true;
        }
        // v1.0 R2: a forced spawn point faces its stored angle
        // (`RespawnPosAngle(pos, yaw, pitch)`); the world spawn its default.
        let Some(point) = self.spawn_point else {
            return PersonalSpawn { position: None, yaw: DEFAULT_SPAWN_YAW, missing_bed };
        };
        let [yaw, pitch] = self.spawn_angle;
        let (yaw, pitch) = crate::agent::command::from_java_rotation(f64::from(yaw), f64::from(pitch));
        self.respawn_pitch = pitch;
        PersonalSpawn { position: Some(point.as_dvec3() + DVec3::new(0.5, 0., 0.5)), yaw, missing_bed }
    }
}
