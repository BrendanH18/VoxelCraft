//! v1.8 Track 1: the loot contexts the entity side gives a data pack's
//! table: mobs as `LootContext` entities, the gameplay tables a mob rolls
//! (`GIFT`, `SHEARING`), and the world's random sequences those rolls draw
//! from (`getRandomItems(params)` takes the table's `random_sequence`).

use glam::DVec3;

use super::trident::Owner;
use super::{Entities, Mob, MobKind, PlayerId};
use crate::inventory::Stack;
use crate::loot_data::{DamageView, EffectView, EntityView, Flags, full_id};
use crate::world::{World, biome_edits::BiomeEdits, terrain::Generator};
use std::sync::Arc;

/// Deaths and gifts can be resolved deep inside the mob pass while it
/// borrows the world mutably. Keep the same read-only inputs as WorldEnv.
#[derive(Clone)]
pub(super) struct LootLevel {
    generator: Arc<Generator>,
    edits: BiomeEdits,
    time: i64,
    weather: crate::atmosphere::Weather,
    raining: bool,
}

impl std::fmt::Debug for LootLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LootLevel").field("dimension", &self.generator.dimension).finish_non_exhaustive()
    }
}

impl LootLevel {
    pub(super) fn new(world: &World) -> Self {
        use crate::loot_data::Env;
        let env = crate::datapack::game_loot::WorldEnv(world);
        Self {
            generator: world.generator.clone(),
            edits: world.biome_edits.clone(),
            time: env.clock("minecraft:overworld").unwrap_or(0),
            weather: env.weather(),
            raining: world.raining,
        }
    }
}

/// The level loaned to entity drops, gifts and fishing. The hook also
/// supplies its biome for the table's location conditions.
pub(super) struct EntityEnv<'a> {
    pub(super) dimension: crate::world::terrain::Dimension,
    pub(super) text: Option<&'a crate::loot_data::lore::GameText>,
    pub(super) biome: Option<&'a str>,
    pub(super) level: Option<&'a LootLevel>,
}

impl crate::loot_data::Env for EntityEnv<'_> {
    fn dimension(&self) -> String {
        self.level().unwrap_or(self.dimension).id().into()
    }

    fn level(&self) -> Option<crate::world::terrain::Dimension> {
        Some(self.level.map_or(self.dimension, |l| l.generator.dimension))
    }

    fn clock(&self, clock: &str) -> Option<i64> {
        (clock == "minecraft:overworld").then_some(self.level?.time)
    }

    fn weather(&self) -> crate::atmosphere::Weather {
        self.level.map_or_else(Default::default, |l| l.weather)
    }

    fn raining(&self) -> bool {
        self.level.is_some_and(|l| l.raining)
    }

    fn thundering(&self) -> bool {
        f64::from(self.weather().thunder) > crate::simulation::weather::THUNDERING_ABOVE
    }

    fn loot_text(&self) -> Option<&crate::loot_data::lore::GameText> {
        self.text
    }

    fn biome(&self, p: glam::IVec3) -> Option<String> {
        if let Some(l) = self.level {
            return Some(full_id(l.edits.get(p).unwrap_or_else(|| l.generator.biome_name_at(p))));
        }
        self.biome.map(full_id)
    }
}

/// `DamageSource.getDirectEntity` beside its attacker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Direct {
    /// The attacker itself (a melee hit, a creeper's blast).
    Attacker,
    /// A projectile: its type, as the game's words (`"spectral arrow"`),
    /// and (v1.10 Track 7) its state at the hit, when known.
    Projectile(&'static str, Option<Shot>),
}

/// v1.10 Track 7: a projectile as the hit found it, for the death's
/// `direct_attacker` (`direct_killer`): where it was, its motion (blocks a
/// second, as a mob's) and whether it burned (`isOnFire`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shot {
    pub pos: DVec3,
    pub velocity: DVec3,
    pub on_fire: bool,
}

impl Shot {
    /// Only where it was (a blast's TNT).
    pub(crate) fn at(pos: DVec3) -> Self {
        Self { pos, velocity: DVec3::ZERO, on_fire: false }
    }
}

/// The entities and type of a hit (`DamageSource`), as a mob keeps them
/// for its death's loot context.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Striker {
    /// `getEntity`: the player or mob behind the hit.
    pub attacker: Option<Owner>,
    /// `getDirectEntity`.
    pub direct: Option<Direct>,
    /// The damage type's Java id, without its namespace.
    pub damage: &'static str,
    /// What a player attacker held, for when their view isn't at hand.
    pub weapon: Option<Stack>,
}

impl Striker {
    /// A mob's hit on a mob (`Mob.doHurtTarget`, a sting, a beam, a sonic
    /// boom), its direct entity the mob unless a projectile was recorded.
    pub(crate) fn mob(attacker: u32, damage: &'static str) -> Self {
        Self { attacker: Some(Owner::Mob(attacker)), direct: Some(Direct::Attacker), damage, weapon: None }
    }

    /// The striker of a hit no mob recorded: a player's (their blow names
    /// the direct entity), a blast's or projectile's owner from its cause,
    /// or the environment's.
    pub(crate) fn of_hit(
        player: Option<PlayerId>,
        blow: &crate::session::events::Blow,
        cause: Option<crate::simulation::damage::Cause>,
    ) -> Self {
        let attacker = player.map(Owner::Player).or_else(|| cause.and_then(|c| c.by));
        let direct = attacker.map(|_| match blow.direct {
            "" | "player" => Direct::Attacker,
            words => Direct::Projectile(words, None),
        });
        Self { attacker, direct, damage: blow.damage, weapon: blow.weapon }
    }
}

/// The damage type of a mob's hit on another mob, from what hit
/// (`DamageSources.mobAttack`, `sting`, `indirectMagic`, `sonicBoom`).
pub(crate) fn mob_hit_damage(kind: MobKind, melee: bool) -> &'static str {
    match kind {
        MobKind::Bee => "sting",
        MobKind::Guardian | MobKind::ElderGuardian if !melee => "indirect_magic",
        MobKind::Warden if !melee => "sonic_boom",
        _ => "mob_attack",
    }
}

/// The `Luck` attribute of a player's view: the Luck and Bad Luck effects,
/// a point a level.
fn luck_of(v: &EntityView) -> f32 {
    v.effects
        .iter()
        .map(|e| match e.id.as_str() {
            "minecraft:luck" => (e.amplifier + 1) as f32,
            "minecraft:unluck" => -((e.amplifier + 1) as f32),
            _ => 0.0,
        })
        .sum()
}

/// What a death's table sees (`LootContextParamSets.ENTITY`).
pub(crate) struct Death {
    pub this: EntityView,
    pub attacker: Option<EntityView>,
    pub direct: Option<EntityView>,
    pub attacking_player: Option<EntityView>,
    pub damage: DamageView,
    pub luck: f32,
}

/// A mob's [`EntityView::handle`]: its uid, kept apart from players'.
pub(crate) fn mob_handle(uid: u32) -> u64 {
    u64::from(uid) + 1
}

/// A player's [`EntityView::handle`].
pub fn player_handle(id: PlayerId) -> u64 {
    (1 << 40) | u64::from(id.0)
}

/// Active effects as `effects` predicates read them.
pub fn effect_views<'e>(list: impl Iterator<Item = &'e crate::simulation::effects::Active>) -> Vec<EffectView> {
    list.map(|a| EffectView {
        id: full_id(a.effect.id()),
        amplifier: i32::from(a.amplifier),
        duration: a.java_duration() as i32,
        ambient: a.ambient,
        visible: a.particles,
    })
    .collect()
}

impl Mob {
    /// This mob as a loot context's entity (`THIS_ENTITY`, a killer, the
    /// entity a gift or shearing table rolls for): its type, position,
    /// motion, name, flags, equipment, effects and the data components
    /// Java's tables test (`sheep/color`, `mooshroom/variant`).
    pub fn loot_view(&self) -> EntityView {
        let kind = full_id(&super::draw_distance::java_name(self.kind));
        let mut v = EntityView {
            handle: mob_handle(self.uid),
            kind,
            pos: self.pos,
            velocity: self.vel,
            custom_name: self.name.as_str().map(String::from),
            styled_name: self.name,
            dead: !self.alive(),
            holder: self.uuid.is_some().then(|| self.uuid.to_string()),
            tags: self.tags.iter().map(String::from).collect(),
            rotation: [
                f64::from(crate::knockback::java_yaw_degrees(self.yaw)),
                -f64::from(self.head_pitch).to_degrees(),
            ],
            bounds: Some(self.aabb()),
            mob_flags: Some(crate::loot_data::MobFlagView {
                flags: self.saved_flags(),
                portal_cooldown: self.portal_cooldown,
                can_pick_up_loot: self.can_pick_up_loot,
                persistent: self.persistent,
            }),
            flags: Flags {
                on_ground: self.on_ground,
                on_fire: self.burning,
                baby: self.is_baby(),
                in_water: self.in_water,
                ..Default::default()
            },
            effects: effect_views(self.effects.iter()),
            ..Default::default()
        };
        // `RaiderPredicate`: raiders only.
        if let Some(s) = &self.illager {
            v.captain = Some(super::raid::is_captain(self));
            v.in_raid = Some(s.raider.raid.is_some());
        }
        for (slot, item) in super::equipment::Slot::ALL.iter().zip(v.equipment.iter_mut()) {
            *item = self.worn(*slot).copied();
        }
        if self.kind.is_cube() {
            v.size = Some(i32::from(self.size));
        }
        match self.kind {
            MobKind::Sheep => {
                v.sheared = Some(self.sheared);
                let color = self.wool_color.dye_name().trim_end_matches(" dye").replace(' ', "_");
                v.components.push(("sheep/color".into(), serde_json::Value::String(color)));
            }
            MobKind::Mooshroom => {
                let brown = self.mooshroom.as_ref().is_some_and(|s| s.brown);
                let variant = if brown { "brown" } else { "red" };
                v.components.push(("mooshroom/variant".into(), serde_json::Value::String(variant.into())));
            }
            _ => {}
        }
        v
    }
}

impl Entities {
    /// v1.8 Track 1: the players as loot contexts see them, which the game
    /// gives the entities before they update while a pack replaces mob
    /// tables (a killer's view, its weapon, position and effects).
    pub fn set_loot_players(&mut self, players: Vec<(PlayerId, EntityView)>) {
        self.loot_players = players;
    }

    /// Whether the game should give [`Entities::set_loot_players`] this
    /// tick: a pack replaces a table a death rolls.
    pub fn wants_loot_players() -> bool {
        use crate::datapack::game_loot::any_under;
        any_under("entities") || any_under("charged_creeper")
    }

    fn player_view(&self, id: PlayerId, weapon: Option<Stack>, at: DVec3) -> EntityView {
        if let Some((_, v)) = self.loot_players.iter().find(|(p, _)| *p == id) {
            return v.clone();
        }
        // No view given (a harness without one): what the hit recorded.
        let mut v =
            EntityView { handle: player_handle(id), kind: "minecraft:player".into(), pos: at, ..Default::default() };
        v.equipment[0] = weapon;
        v
    }

    fn owner_view(&self, owner: Owner, weapon: Option<Stack>, at: DVec3) -> Option<EntityView> {
        match owner {
            Owner::Player(id) => Some(self.player_view(id, weapon, at)),
            Owner::Mob(uid) => self.mobs.iter().find(|m| m.uid == uid).map(Mob::loot_view),
        }
    }

    /// `LivingEntity.dropFromLootTable`'s parameters for mob `i`'s death:
    /// the mob at `pos`, the damage that killed it (its type, the entity
    /// behind it and the direct one), and, for a player kill, the player
    /// who last hurt it and their luck. `looting` is the kill's level where
    /// no player view says it (a player kill the game didn't attribute).
    pub(crate) fn death_context(
        &self,
        i: Option<usize>,
        kind: MobKind,
        pos: DVec3,
        player_kill: bool,
        looting: u8,
    ) -> Death {
        let mob = i.and_then(|i| self.mobs.get(i));
        let this = mob.map(Mob::loot_view).unwrap_or_else(|| EntityView {
            kind: full_id(&super::draw_distance::java_name(kind)),
            pos,
            ..Default::default()
        });
        let striker = mob.and_then(|m| m.last_striker);
        let attacker = striker.and_then(|s| self.owner_view(s.attacker?, s.weapon, pos));
        let direct = match striker.and_then(|s| s.direct) {
            Some(Direct::Attacker) => attacker.clone(),
            Some(Direct::Projectile(words, shot)) => Some(EntityView {
                handle: 1 << 41,
                kind: full_id(&words.replace(' ', "_")),
                pos: shot.map_or(pos, |s| s.pos),
                velocity: shot.map_or(DVec3::ZERO, |s| s.velocity),
                flags: Flags { on_fire: shot.is_some_and(|s| s.on_fire), ..Default::default() },
                ..Default::default()
            }),
            None => None,
        };
        let attacking_player = player_kill.then(|| {
            let id = mob.and_then(Mob::credit_player).or(match striker.and_then(|s| s.attacker) {
                Some(Owner::Player(p)) => Some(p),
                _ => None,
            });
            match id {
                Some(id) => self.player_view(id, striker.and_then(|s| s.weapon), pos),
                // The game's older paths: a player whose weapon had the
                // kill's Looting.
                None => {
                    let mut v = EntityView { kind: "minecraft:player".into(), pos, ..Default::default() };
                    if looting > 0 {
                        let mut weapon = Stack::new(crate::item::Item::STICK, 1);
                        weapon.enchants.set(crate::enchant::Enchantment::Looting, looting);
                        v.equipment[0] = Some(weapon);
                    }
                    v
                }
            }
        });
        let (attacker, direct) = match (attacker, &attacking_player) {
            // ThrownTrident.onHitEntity supplies itself as both entities
            // when there is no owner.
            (None, _) if striker.is_some_and(|s| s.attacker.is_none() && s.damage == "trident") => {
                (direct.clone(), direct)
            }
            // The game's older paths: a player kill with no hit recorded.
            (None, Some(p)) if striker.is_none() => (Some(p.clone()), Some(p.clone())),
            (a, _) => (a, direct),
        };
        let damage_kind = striker.map_or(if player_kill { "player_attack" } else { "generic" }, |s| s.damage);
        let damage = DamageView {
            kind: full_id(damage_kind),
            position: direct.as_ref().map(|d| d.pos),
            source: attacker.clone().map(Box::new),
            direct: direct.clone().map(Box::new),
        };
        let luck = attacking_player.as_ref().map_or(0.0, luck_of);
        Death { this, attacker, direct, attacking_player, damage, luck }
    }

    /// Refresh on the host tick and whenever the entities borrow a world's
    /// sequences. No snapshot is retained without pack loot tables.
    pub fn set_loot_level(&mut self, world: &World) {
        self.loot_level = crate::datapack::active::has_loot_tables().then(|| LootLevel::new(world));
    }

    /// Let `/fillbiome` mutate the level's map in place. Keeping the loot
    /// snapshot through the first write would copy every block edit. Even
    /// a filtered fill that changes nothing must leave a view for later
    /// deaths and gifts in this tick.
    pub(crate) fn edit_biomes(&mut self, world: &mut World, edit: impl FnOnce(&mut World) -> u32) -> u32 {
        self.loot_level = None;
        let changed = edit(world);
        self.set_loot_level(world);
        changed
    }

    /// Rolls a pack's table for a death (`ENTITY`) with `death`'s
    /// parameters, from the world's sequences while the entities hold
    /// them (`getLootTableSeed` 0: the table's own sequence).
    pub(crate) fn roll_death(
        &mut self,
        over: &crate::datapack::game_loot::Override,
        death: &Death,
        origin: DVec3,
    ) -> Vec<Stack> {
        use crate::datapack::game_loot as pack;
        let env = EntityEnv {
            dimension: self.dimension,
            text: self.loot_text.as_deref(),
            biome: None,
            level: self.loot_level.as_ref(),
        };
        let sequences = self.trade_sequences.as_mut().map(|(s, seed)| (s, *seed));
        let mut random = pack::RngRandom(&mut self.rng);
        pack::roll_in(over, &env, sequences, &mut random, |ctx| {
            ctx.this = Some(&death.this);
            ctx.origin = Some(origin);
            ctx.attacker = death.attacker.as_ref();
            ctx.direct_attacker = death.direct.as_ref();
            ctx.attacking_player = death.attacking_player.as_ref();
            ctx.damage = Some(death.damage.clone());
            ctx.luck = death.luck;
        })
    }

    /// Runs `f` with the world's random sequences lent to the entities
    /// ([`Entities::lend_sequences`]), so the gameplay tables it rolls draw
    /// from them as Java's do.
    pub fn with_sequences<R>(&mut self, world: &mut crate::world::World, f: impl FnOnce(&mut Self) -> R) -> R {
        let lent = self.trade_sequences.is_none();
        if lent {
            self.lend_sequences(world);
        }
        let out = f(self);
        if lent {
            self.return_sequences(world);
        }
        out
    }

    /// v1.8 Track 1: a pack's table `id` in place of a mob's built-in roll,
    /// with the mob at `this` as `THIS_ENTITY` at `origin` and, for a
    /// shearing table, the shears as `TOOL` (`GIFT`, `SHEARING`). The
    /// table's random sequence is the world's when the entities hold them,
    /// else the entities' random. `None` when the built-in roll stands.
    pub(crate) fn pack_entity_table(
        &mut self,
        id: &str,
        this: Option<usize>,
        origin: DVec3,
        tool: Option<Stack>,
    ) -> Option<Vec<Stack>> {
        self.pack_entity_table_in(id, this, origin, tool, None)
    }

    /// [`Entities::pack_entity_table`] drawing from `world`'s sequences,
    /// for a caller that holds the world.
    pub(crate) fn pack_entity_table_in(
        &mut self,
        id: &str,
        this: Option<usize>,
        origin: DVec3,
        tool: Option<Stack>,
        world: Option<&mut crate::world::World>,
    ) -> Option<Vec<Stack>> {
        use crate::datapack::game_loot as pack;
        if !pack::any_under(pack::folder(id)) {
            return None;
        }
        let over = pack::lookup(id)?;
        let view = this.and_then(|i| self.mobs.get(i)).map(Mob::loot_view);
        let current = world.as_deref().map(LootLevel::new);
        let env = EntityEnv {
            dimension: self.dimension,
            text: self.loot_text.as_deref(),
            biome: None,
            level: current.as_ref().or(self.loot_level.as_ref()),
        };
        let sequences = match world {
            Some(w) => Some((&mut w.loot_sequences, w.generator.seed)),
            None => self.trade_sequences.as_mut().map(|(s, seed)| (s, *seed)),
        };
        let mut random = pack::RngRandom(&mut self.rng);
        Some(pack::roll_in(&over, &env, sequences, &mut random, |ctx| {
            ctx.this = view.as_ref();
            // PiglinAi supplies only THIS_ENTITY to PIGLIN_BARTER.
            ctx.origin = (id != "minecraft:gameplay/piglin_bartering").then_some(origin);
            if tool.is_some() {
                ctx.tool = Some(tool);
            }
        }))
    }
}

#[test]
fn biome_fill_releases_the_loot_snapshot_before_writing() {
    let mut world = World::new_headless(Arc::new(Generator::new(1)), Default::default(), 1);
    let at = glam::IVec3::new(1, 65, 1);
    assert!(world.biome_edits.set_block(at, "plains"));
    let mut entities = Entities::new(1);
    // Stand in for an installed table without changing process-wide packs.
    entities.loot_level = Some(LootLevel::new(&world));
    assert!(world.biome_edits.blocks_shared());
    let changed = entities.edit_biomes(&mut world, |world| {
        assert!(!world.biome_edits.blocks_shared());
        world.fill_biome(at, at, "desert", |_| true)
    });
    assert_eq!(changed, 1);
}
