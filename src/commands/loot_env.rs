//! v1.6 Track 3: the command server as a loot context's world
//! (`loot_data::Env`), the entity views predicates test, and the state a
//! command server keeps for predicates and item modifiers.

use std::cell::RefCell;

use glam::{DVec3, IVec3};

use super::{Server, Source, Target};
use crate::entity::Rng;
use crate::loot_data::{self, BlockView, Ctx, EffectView, EntityView, Env, Flags, PlayerView, Random};
use crate::world::terrain::Dimension;

/// What predicates, item modifiers and `/loot` need beyond the levels:
/// the data packs' registries and the world's clock and weather, where the
/// caller has them (the integrator wires them; tests set them directly).
pub struct LootHooks<'a> {
    pub registries: Option<&'a loot_data::Registries>,
    /// The Overworld clock's total ticks (`time_check`'s `minecraft:overworld`).
    pub day_time: Option<i64>,
    pub thundering: bool,
    /// The level random a predicate's or modifier's context draws from
    /// (`LootContext.Builder.create(Optional.empty())`).
    rng: RefCell<Rng>,
}

impl LootHooks<'_> {
    pub fn new(seed: u64) -> Self {
        Self {
            registries: None,
            day_time: None,
            thundering: false,
            rng: RefCell::new(Rng::new(seed ^ 0x6c6f_6f74_7072_6564)),
        }
    }
}

/// The game's small RNG as a loot context's random.
pub(super) struct RngRandom<'r>(pub &'r mut Rng);
impl Random for RngRandom<'_> {
    fn bounded(&mut self, n: u32) -> u32 {
        self.0.next_int(n)
    }
    fn boolean(&mut self) -> bool {
        self.0.next_u64() & 1 != 0
    }
    fn float(&mut self) -> f32 {
        self.0.next_f32()
    }
}

/// Java's dimension id.
pub(super) fn dimension_key(d: Dimension) -> String {
    format!("minecraft:{}", super::parse::dimension_id(d).trim_start_matches("minecraft:"))
}

/// A level of the server as a loot context's world. Entity views carry an
/// index into `targets` as their handle.
pub(super) struct LevelEnv<'s, 'a> {
    pub server: &'s Server<'a>,
    pub level: Option<usize>,
    targets: RefCell<Vec<Target>>,
}

impl<'s, 'a> LevelEnv<'s, 'a> {
    pub fn new(server: &'s Server<'a>, level: Option<usize>) -> Self {
        Self { server, level, targets: RefCell::new(Vec::new()) }
    }

    fn world(&self) -> Option<&crate::world::World> {
        self.level.map(|l| &*self.server.levels[l].world)
    }

    fn target(&self, e: &EntityView) -> Option<Target> {
        self.targets.borrow().get(e.handle as usize).copied()
    }

    /// An entity as predicates see it.
    pub fn view(&self, t: Target) -> EntityView {
        let s = self.server;
        let handle = {
            let mut list = self.targets.borrow_mut();
            list.push(t);
            list.len() as u64 - 1
        };
        let at = s.placement(t);
        let mut v = EntityView {
            handle,
            kind: loot_data::full_id(&s.type_of(t)),
            holder: s.holder_name(t),
            pos: at.pos,
            dimension: dimension_key(s.dimension_of(t)),
            tags: s.tags(t).iter().map(String::from).collect(),
            ..Default::default()
        };
        v.team = v.holder.as_deref().and_then(|h| s.board().team_of(h).map(|team| team.name.clone()));
        match t {
            Target::Player(i) => {
                let p = &s.players[i];
                let own = p.session.loot_view(p.selected);
                v = EntityView {
                    handle: v.handle,
                    kind: v.kind,
                    holder: v.holder,
                    pos: v.pos,
                    dimension: v.dimension,
                    tags: v.tags,
                    team: v.team,
                    ..own
                };
            }
            Target::Entity(l, crate::entity::targets::Key::Mob(i)) => {
                // v1.8 Track 1: the mob's own view (with its components),
                // under this command's handle, holder, team and tags.
                if let Some(m) = s.levels[l].entities.mobs.get(i) {
                    v = EntityView {
                        handle: v.handle,
                        kind: v.kind,
                        holder: v.holder,
                        pos: v.pos,
                        dimension: v.dimension,
                        tags: v.tags,
                        team: v.team,
                        ..m.loot_view()
                    };
                }
            }
            Target::Entity(..) => {}
        }
        v
    }
}

impl crate::session::PlayerSession {
    /// v1.8 Track 1: this player as a loot context's entity (a killer, the
    /// entity interacting with a block, a reward's `this`): position,
    /// motion, flags, the held item and the rest of the equipment with all
    /// their components, effects and the player's level, mode and food.
    pub fn loot_view(&self, selected: usize) -> EntityView {
        let body = &self.player;
        let inv = &self.inventory;
        let (yaw, pitch) = crate::agent::command::java_rotation(body.yaw, body.pitch);
        let mut v = EntityView {
            handle: crate::entity::player_handle(self.id),
            kind: "minecraft:player".into(),
            dead: self.vitals.is_dead(),
            pos: body.pos,
            tags: self.tags.iter().map(String::from).collect(),
            rotation: [yaw, pitch],
            bounds: Some(body.collision_shape().aabb(body.pos)),
            velocity: body.vel,
            flags: Flags {
                on_ground: body.on_ground,
                sneaking: body.crouching || body.sneaking,
                sprinting: body.sprinting,
                swimming: body.swimming,
                flying: body.flying,
                ..Default::default()
            },
            effects: effects(self.vitals.effects.iter()),
            player: Some(PlayerView {
                level: self.vitals.xp.level as i32,
                gamemode: self.mode.name().to_string(),
                food: self.vitals.hunger.food as i32,
                saturation: self.vitals.hunger.saturation,
            }),
            ..Default::default()
        };
        v.equipment[0] = inv.slots.get(selected).copied().flatten();
        v.equipment[1] = inv.offhand;
        // `Inventory.armor` is head first; the view is feet first.
        v.equipment[2] = inv.armor[3];
        v.equipment[3] = inv.armor[2];
        v.equipment[4] = inv.armor[1];
        v.equipment[5] = inv.armor[0];
        v
    }
}

fn effects<'e>(list: impl Iterator<Item = &'e crate::simulation::effects::Active>) -> Vec<EffectView> {
    crate::entity::effect_views(list)
}

impl Env for LevelEnv<'_, '_> {
    fn block(&self, p: IVec3) -> Option<BlockView> {
        let b = self.world()?.get_block(p)?;
        Some(BlockView {
            id: loot_data::full_id(super::blocks::java_id(b)),
            properties: super::blocks::properties(b).into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
        })
    }

    fn fluid(&self, p: IVec3) -> Option<BlockView> {
        let b = self.world()?.get_block(p)?;
        let id = if b.is_water() || b.is_waterlogged() {
            "minecraft:water"
        } else if b.is_lava() {
            "minecraft:lava"
        } else {
            return None;
        };
        Some(BlockView { id: id.into(), properties: Vec::new() })
    }

    fn biome(&self, p: IVec3) -> Option<String> {
        let l = self.level?;
        let world = &*self.server.levels[l].world;
        // v1.8 Track 6: every dimension reads the cells `/fillbiome` set
        // (the Nether and the End read the generator alone before).
        Some(loot_data::full_id(world.biome_name_at(p)))
    }

    fn dimension(&self) -> String {
        self.level.map_or("minecraft:overworld".into(), |l| dimension_key(self.server.levels[l].dimension))
    }

    fn light(&self, p: IVec3) -> i32 {
        self.world().and_then(|w| w.raw_brightness(p, 0)).map_or(0, i32::from)
    }

    fn can_see_sky(&self, p: IVec3) -> bool {
        self.world().and_then(|w| w.sky_light(p)).is_some_and(|l| l >= 15)
    }

    fn raining(&self) -> bool {
        self.world().is_some_and(|w| w.raining)
    }

    fn thundering(&self) -> bool {
        self.server.loot.thundering
    }

    fn clock(&self, clock: &str) -> Option<i64> {
        (clock == "minecraft:overworld").then_some(self.server.loot.day_time).flatten()
    }

    fn score(&self, holder: &str, objective: &str) -> Option<i32> {
        self.server.board().score(holder, objective).map(|s| s.value)
    }

    fn storage_number(&self, storage: &str, path: &str) -> Option<f64> {
        let data = self.storage(storage)?;
        let mut r = super::reader::Reader::new(path, &[]);
        let path = super::nbt_path::NbtPath::parse(&mut r).ok()?;
        match path.get(&crate::nbt::Tag::Compound(data)).ok()?.as_slice() {
            [one] if one.is_numeric() => one.as_f64(),
            _ => None,
        }
    }

    fn storage(&self, storage: &str) -> Option<crate::nbt::Compound> {
        self.server.storage.as_ref().map(|s| s.get(storage))
    }

    fn entity_slot(&self, e: &EntityView, i: i32) -> Option<Option<crate::inventory::Stack>> {
        self.server.slot_get(super::items::Owner::Entity(self.target(e)?), i)
    }

    fn block_slot(&self, p: IVec3, i: i32) -> Option<Option<crate::inventory::Stack>> {
        loot_data::slot::block_slot(self.world()?, p, i)
    }

    fn entity_nbt(&self, e: &EntityView) -> Option<crate::nbt::Compound> {
        Some(self.server.entity_data(self.target(e)?))
    }

    fn resolve_item_text(&self, e: &EntityView, lines: &[serde_json::Value]) -> Option<Vec<String>> {
        use super::text::item::{Live, Resolver};
        // SetNameFunction.createResolver uses the context entity's own
        // position and rotation, even for an item given to someone else.
        let target = self.target(e)?;
        let at = self.server.placement(target);
        let source = super::Source {
            entity: Some(target),
            pos: at.pos,
            rotation: at.rotation,
            eyes: false,
            dimension: self.level.map_or(self.server.dimension, |l| self.server.levels[l].dimension),
            caller: super::SERVER_CALLER,
            level: crate::agent::PermissionLevel::Gamemasters,
        };
        Some(Resolver::new(Live::new(self.server, source)).lines(lines))
    }

    fn block_entity_nbt(&self, p: IVec3) -> Option<crate::nbt::Compound> {
        super::block_nbt::block_data(self.server.levels[self.level?].world, p)
    }

    fn advancement(&self, player: &EntityView, id: &str, criterion: Option<&str>) -> Option<bool> {
        let Target::Player(i) = self.target(player)? else { return None };
        let progress = &self.server.players[i].session.advancements;
        let id = crate::advancement::by_key(id)?;
        Some(match criterion {
            Some(c) => progress.has(id, c),
            None => progress.is_done(id),
        })
    }
}

impl<'a> Server<'a> {
    /// A predicate tested as `predicate=` tests it: `this` is the entity,
    /// at its own position (`LootContextParamSets.SELECTOR`); `None` for a
    /// predicate no data pack has.
    pub(super) fn selector_predicate(&self, id: &str, t: Target) -> Option<bool> {
        let condition = self
            .loot
            .registries
            .and_then(|r| r.predicates.get(id))
            .or_else(|| crate::loot_data::builtin::predicate(id))?;
        let level = match t {
            Target::Player(i) => self.player_level(i),
            Target::Entity(l, _) => Some(l),
        };
        let env = LevelEnv::new(self, level);
        let this = env.view(t);
        // A selector in a loot function may itself use predicate= while
        // the outer roll is borrowing the level random.
        let mut fallback = self.rng.clone();
        let mut rng = self.loot.rng.try_borrow_mut().ok();
        let mut random = RngRandom(rng.as_deref_mut().unwrap_or(&mut fallback));
        let mut ctx = Ctx::new(&env, &mut random);
        ctx.registries = self.loot.registries;
        ctx.this = Some(&this);
        ctx.origin = Some(this.pos);
        Some(condition.test(&mut ctx))
    }

    /// `/execute if predicate`: `this` is the source's entity, at the
    /// source's position (`LootContextParamSets.COMMAND`).
    pub(super) fn command_predicate(&self, source: &Source, condition: &loot_data::Condition) -> bool {
        let env = LevelEnv::new(self, self.level_of(source.dimension));
        let this = source.entity.filter(|&t| self.exists(t)).map(|t| env.view(t));
        let mut rng = self.loot.rng.borrow_mut();
        let mut random = RngRandom(&mut rng);
        let mut ctx = Ctx::new(&env, &mut random);
        ctx.registries = self.loot.registries;
        ctx.this = this.as_ref();
        ctx.origin = Some(source.pos);
        condition.test(&mut ctx)
    }

    /// v1.8 Track 6: `/compute`'s context (`LootContextSources`): `this`
    /// is the source's entity at the source's position, with the block at
    /// `block` (`COMMAND_COMPUTE_POSITION`) or the target entity
    /// (`COMMAND_COMPUTE_ENTITY`).
    pub(super) fn with_compute_context<T>(
        &self,
        source: &Source,
        block: Option<IVec3>,
        target: Option<Target>,
        f: impl FnOnce(&mut Ctx) -> T,
    ) -> T {
        let env = LevelEnv::new(self, self.level_of(source.dimension));
        let this = source.entity.filter(|&t| self.exists(t)).map(|t| env.view(t));
        let target = target.map(|t| env.view(t));
        let mut rng = self.loot.rng.borrow_mut();
        let mut random = RngRandom(&mut rng);
        let mut ctx = Ctx::new(&env, &mut random);
        ctx.registries = self.loot.registries;
        ctx.this = this.as_ref();
        ctx.origin = Some(source.pos);
        ctx.target_entity = target.as_ref();
        if let Some(p) = block {
            ctx.block_state = env.block(p);
            ctx.block_entity = Some(p);
        }
        f(&mut ctx)
    }

    /// `ItemCommands.applyModifier`: a modifier applied in the source's
    /// context, then the stack limited to its size.
    pub(super) fn apply_modifier(
        &self,
        source: &Source,
        modifier: &loot_data::Function,
        stacks: Vec<Option<crate::inventory::Stack>>,
    ) -> Vec<Option<crate::inventory::Stack>> {
        let env = LevelEnv::new(self, self.level_of(source.dimension));
        let this = source.entity.filter(|&t| self.exists(t)).map(|t| env.view(t));
        let mut rng = self.loot.rng.borrow_mut();
        let mut random = RngRandom(&mut rng);
        let mut ctx = Ctx::new(&env, &mut random);
        ctx.registries = self.loot.registries;
        ctx.this = this.as_ref();
        ctx.origin = Some(source.pos);
        stacks
            .into_iter()
            .map(|s| {
                modifier.apply(s, &mut ctx).map(|mut s| {
                    s.count = s.count.min(s.item.max_stack());
                    s
                })
            })
            .collect()
    }

    /// A data pack's loot table rolled for `/loot`: the table's own random
    /// sequence where it names one, else the level random.
    pub(super) fn roll_pack_table(
        &mut self,
        source: &Source,
        table: &loot_data::table::Table,
        roll: &PackRoll,
    ) -> Vec<crate::inventory::Stack> {
        // The world's sequences live on the level the players are in.
        let active = self.level_of(self.dimension).unwrap_or(0);
        let mut sequence = table.random_sequence.as_ref().map(|key| {
            let world = &mut *self.levels[active].world;
            *world.loot_sequences.get(world.generator.seed, key)
        });
        let items = {
            let env = LevelEnv::new(self, self.level_of(source.dimension));
            let view = |t: Option<Target>| t.filter(|&t| self.exists(t)).map(|t| env.view(t));
            let this = view(roll.this);
            let killer = view(roll.killer);
            let player = view(roll.killer.filter(|t| matches!(t, Target::Player(_))));
            let mut level_rng = self.loot.rng.borrow_mut();
            let mut fallback = RngRandom(&mut level_rng);
            let random: &mut dyn Random = match sequence.as_mut() {
                Some(s) => s,
                None => &mut fallback,
            };
            let mut ctx = Ctx::new(&env, random);
            ctx.registries = self.loot.registries;
            ctx.this = this.as_ref();
            ctx.origin = Some(roll.origin);
            ctx.tool = roll.tool;
            ctx.block_state = roll.block.and_then(|p| env.block(p));
            ctx.block_entity = roll.block;
            if roll.kill {
                ctx.attacker = killer.as_ref();
                ctx.direct_attacker = killer.as_ref();
                ctx.attacking_player = player.as_ref();
                ctx.damage = Some(loot_data::DamageView {
                    kind: "minecraft:magic".into(),
                    direct: None,
                    source: None,
                    position: None,
                });
            }
            table.roll(&mut ctx)
        };
        if let (Some(key), Some(s)) = (&table.random_sequence, sequence) {
            let world = &mut *self.levels[active].world;
            *world.loot_sequences.get(world.generator.seed, key) = s;
        }
        items
    }
}

/// The context `/loot` rolls a data pack's table in.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct PackRoll {
    pub this: Option<Target>,
    /// `kill`: the source's entity, as attacker (and as the last player to
    /// hurt the target when it is one).
    pub killer: Option<Target>,
    pub kill: bool,
    pub origin: DVec3,
    pub tool: Option<Option<crate::inventory::Stack>>,
    /// `mine`: the block, for `BLOCK_STATE` and `BLOCK_ENTITY`.
    pub block: Option<IVec3>,
}
