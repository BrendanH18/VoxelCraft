//! Each trigger through the code players, mobs and blocks run.

use std::sync::Arc;

use super::*;
use crate::enchant::Enchants;
use crate::entity::trident::{Owner, Throw};
use crate::entity::{Ctx, PlayerId, Target, wind::WindBurst};
use crate::session::interact::UseContext;
use crate::session::storage::{Storage, StorageScreen, StorageSlot};
use crate::simulation::{TICK_SECONDS, damage::Cause};
use crate::world::{chunk::ChunkData, redstone_blocks as r, terrain::Generator};

#[test]
fn every_criterion_is_understood() {
    let (rules, problems) = read_rules(None, advancement::builtin());
    assert_eq!(problems, Vec::<String>::new());
    // v1.9 Track 4: 26.4's frostbite in Monster Hunter and Monsters
    // Hunted, and What Goes Around Comes Around, add three; v1.9 Track 5's
    // ice caves in Adventuring Time add one.
    assert_eq!(rules.iter().map(Vec::len).sum::<usize>(), 411);
    for (t, l) in Trigger::ALL.iter().zip(&rules) {
        // v1.7 Track 1: only recipe advancements use `recipe_unlocked`, and
        // the built-in ones stay with the recipe book; packs' use it.
        if matches!(t, Trigger::RecipeUnlocked) {
            continue;
        }
        assert!(!l.is_empty(), "{t:?}");
    }
}

/// Every value under `key`, tags replaced by what they hold.
fn named(v: &Value, key: &str, kind: &str, out: &mut std::collections::BTreeSet<String>) {
    match v {
        Value::Object(m) => {
            for (k, v) in m {
                if k == key && (v.is_string() || v.as_array().is_some_and(|a| a.iter().all(Value::is_string))) {
                    out.extend(ids(None, kind, v).unwrap());
                } else {
                    named(v, key, kind, out);
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|v| named(v, key, kind, out)),
        _ => {}
    }
}

/// A name the game doesn't have would never match, so each is listed here.
#[test]
fn the_items_and_mobs_advancements_name_exist() {
    let (mut items, mut kinds) = Default::default();
    for c in advancement::all().iter().flat_map(|a| &a.criteria) {
        named(&c.conditions, "items", "item", &mut items);
        named(&c.conditions, "entity_type", "entity_type", &mut kinds);
    }
    let names = &crate::java_registry::registry_names()["items"];
    items.retain(|id| crate::java_registry::item(id, names[id].as_str().unwrap_or(id)).is_none());
    // What the game still lacks is listed with the rest of the registry's gaps.
    let gaps: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/java/26.3/registry_gaps.json")).unwrap();
    items.retain(|id| gaps["items"].get(id).is_none());
    assert_eq!(items, Default::default(), "items");
    kinds.retain(|id| MobKind::from_name(&id.replace('_', " ")).is_none());
    // Not mobs; their facts name them.
    let other = [
        "arrow",
        "breeze_wind_charge",
        "ender_dragon",
        // v1.9 Track 4: What Goes Around Comes Around's killing blow.
        "ice_ball",
        "player",
        "spectral_arrow",
        "trident",
        "wind_charge",
    ];
    kinds.retain(|id| !other.contains(&id.as_str()) && !id.ends_with("boat") && !id.ends_with("raft"));
    assert_eq!(kinds, Default::default(), "entity types");
}

const P: IVec3 = IVec3::new(8, 150, 8);

/// A survival player on a stone floor in the air, facing +X.
struct Play {
    w: World,
    e: Entities,
    s: PlayerSession,
}

impl Play {
    fn new() -> Self {
        Self::in_dimension(Dimension::Overworld)
    }

    fn in_dimension(dimension: Dimension) -> Self {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let mut w = World::new_headless(Arc::new(Generator::for_dimension(7, dimension)), saved, 2);
        let p = if dimension == Dimension::Overworld { P } else { IVec3::new(8, 100, 8) };
        for _ in 0..20_000 {
            w.update(p.as_dvec3());
            if w.is_loaded(p) && w.is_block_ticking(p) && w.is_entity_ticking(p) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(w.is_entity_ticking(p), "the test world loads");
        for x in 0..32 {
            for z in 0..32 {
                w.set_block(IVec3::new(x, p.y - 1, z), Block::STONE);
            }
        }
        let mut e = Entities::new(5);
        e.dimension = dimension;
        let mut s = PlayerSession::new(PlayerId::HOST, p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
        s.mode = GameMode::Survival;
        s.player.on_ground = true;
        Self { w, e, s }
    }

    /// `x` blocks in front of the player.
    fn ahead(&self, x: f64) -> DVec3 {
        self.s.player.pos + DVec3::X * x
    }

    fn look(&mut self, at: DVec3) {
        let d = (at - self.s.player.eye()).normalize();
        self.s.player.yaw = d.z.atan2(d.x) as f32;
        self.s.player.pitch = d.y.asin() as f32;
    }

    fn ctx(&self) -> Ctx {
        Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            dimension: self.w.generator.dimension,
            ..Ctx::overworld(vec![Target::new(self.s.id, self.s.player.pos, false)], 0.0)
        }
    }

    /// The player's own tick: what was reported reaches the advancements.
    fn tick(&mut self) {
        self.s.tick_recipe_book(&self.w);
        self.s.tick_progress(&self.w, &self.e);
    }

    /// `n` ticks of the entities and the player.
    fn run(&mut self, n: usize) {
        for _ in 0..n {
            let ctx = self.ctx();
            self.e.update(TICK_SECONDS, &self.w, &ctx);
            self.tick();
        }
    }

    /// Uses `stack` from the main hand where the player looks.
    fn use_item(&mut self, stack: impl Into<Option<Stack>>) {
        self.s.inventory.slots[0] = stack.into();
        let ctx = UseContext { sneaking: self.s.player.sneaking, others: &[], spare_block: false };
        self.s.use_held(0, &mut self.w, &mut self.e, &ctx).unwrap().expect("a use");
        self.tick();
    }

    fn spawn(&mut self, kind: MobKind, at: DVec3) -> usize {
        self.e.spawn(kind, at);
        self.e.ensure_mob_ids();
        self.e.mobs.len() - 1
    }

    /// A mob two blocks ahead, looked at.
    fn face(&mut self, kind: MobKind) -> usize {
        let at = self.ahead(2.0);
        let i = self.spawn(kind, at);
        self.look(at + DVec3::Y * f64::from(self.e.mobs[i].shape().height as f32) * 0.5);
        i
    }

    fn has(&self, key: &str, criterion: &str) -> bool {
        self.s.advancements.has(advancement::by_key(key).unwrap(), criterion)
    }

    #[track_caller]
    fn earned(&self, key: &str, criterion: &str) {
        assert!(self.has(key, criterion), "{key} {criterion}");
    }

    #[track_caller]
    fn not(&self, key: &str, criterion: &str) {
        assert!(!self.has(key, criterion), "{key} {criterion} too early");
    }
}

fn item(name: &str) -> Stack {
    Stack::new(Item::from_name(name).unwrap_or_else(|| panic!("no item {name}")), 1)
}

fn enchanted(name: &str, e: Enchantment, level: u8) -> Stack {
    Stack { enchants: Enchants::NONE.with(e, level), ..item(name) }
}

#[test]
fn the_inventory_food_and_places_earn_theirs() {
    let mut p = Play::new();
    p.tick();
    p.s.inventory.slots[3] = Some(item("iron ingot"));
    p.tick();
    p.earned("story/smelt_iron", "iron");
    p.not("story/mine_diamond", "diamond");

    p.s.vitals.hunger.food = 10.0;
    p.s.inventory.slots[0] = Some(item("apple"));
    for _ in 0..33 {
        let _ = p.s.tick_consumption(0, true, &mut p.e);
    }
    assert_eq!(p.s.inventory.slots[0], None);
    p.tick();
    p.earned("husbandry/balanced_diet", "apple");
    p.earned("husbandry/root", "consumed_item");

    for _ in 0..21 {
        p.tick();
    }
    let biomes = advancement::by_key("adventure/adventuring_time").unwrap();
    assert!(advancement::get(biomes).criteria.iter().any(|c| p.s.advancements.has(biomes, &c.name)));

    p.w.set_block(P - IVec3::Y, crate::world::scaffolding::POWDER_SNOW);
    p.s.inventory.armor[3] = Some(item("leather boots"));
    for _ in 0..21 {
        p.tick();
    }
    let key = "adventure/walk_on_powder_snow_with_leather_boots";
    p.earned(key, key.trim_start_matches("adventure/"));
}

#[test]
fn trips_between_dimensions_survive_a_save_and_a_death() {
    let mut p = Play::new();
    p.tick();
    let nether = Play::in_dimension(Dimension::Nether);
    p.s.tick_progress(&nether.w, &nether.e);
    p.earned("story/enter_the_nether", "entered_nether");
    p.earned("nether/root", "entered_nether");

    // The place left for the Nether is saved, as is the progress.
    let saved = (p.s.advancements.serialize(), p.s.watch.nether_from_to_string().unwrap());
    let mut s = PlayerSession::new(PlayerId::HOST, p.s.player.pos);
    s.advancements = advancement::Progress::deserialize(&saved.0);
    s.watch.load_nether_from(&saved.1);
    assert!(s.advancements.take_completed().is_empty(), "loading completes nothing again");
    s.tick_progress(&nether.w, &nether.e);
    s.player.pos.x += 6999.0;
    s.tick_progress(&p.w, &p.e);
    p.s = s;
    p.not("nether/fast_travel", "travelled");
    p.s.tick_progress(&nether.w, &nether.e);
    p.s.player.pos.x -= 7001.0;
    p.s.tick_progress(&p.w, &p.e);
    p.earned("nether/fast_travel", "travelled");
    p.earned("story/enter_the_nether", "entered_nether");

    p.s.die(&mut p.e, false, Vec::new());
    p.s.respawn(P.as_dvec3(), 0.0, false);
    p.tick();
    p.earned("nether/fast_travel", "travelled");

    let end = Play::in_dimension(Dimension::End);
    p.s.tick_progress(&end.w, &end.e);
    p.earned("end/root", "entered_end");
}

#[test]
fn completing_pays_experience_once_and_names_the_kind() {
    let mut p = Play::new();
    let id = advancement::by_key("nether/fast_travel").unwrap();
    assert!(p.s.advancements.grant(id, "travelled", 1));
    assert!(!p.s.advancements.grant(id, "travelled", 2));
    let before = p.s.vitals.xp.total;
    p.tick();
    p.tick();
    assert_eq!(p.s.vitals.xp.total - before, advancement::get(id).experience);
    assert_eq!(p.s.advancements.take_completed(), [id]);
    assert!(p.s.advancements.take_completed().is_empty());

    let line = |key| advancement::get(advancement::by_key(key).unwrap()).announcement("Steve");
    assert_eq!(line("story/mine_stone"), "Steve has made the advancement [Stone Age]");
    assert_eq!(line("adventure/totem_of_undying"), "Steve has reached the goal [Postmortal]");
    assert_eq!(line("nether/fast_travel"), "Steve has completed the challenge [Subspace Bubble]");
    // v1.8 Track 5: the name in its frame's colour, hovering to show the
    // title and description (`Advancement.decorateName`).
    let task = line("story/mine_stone");
    let at = task.find('[').unwrap();
    assert_eq!(task.style_at(0).color, None, "the player's name keeps its own");
    assert_eq!(task.style_at(at).color, Some(crate::text::GREEN));
    let Some(crate::text::HoverEvent::ShowText(tip)) = task.style_at(at + 1).hover.as_deref() else { panic!() };
    assert!(tip.starts_with("Stone Age\n"));
    assert_eq!(tip.style_at(0).color, Some(crate::text::GREEN));
    assert!(task.style_at(at).hover.is_none(), "the brackets don't hover");
    let challenge = line("nether/fast_travel");
    assert_eq!(challenge.style_at(challenge.find('[').unwrap()).color, Some(crate::text::DARK_PURPLE));
}

#[test]
fn falls_levitation_and_blasts_are_measured() {
    let mut p = Play::new();
    p.tick();
    let fall = |p: &mut Play, from: f64, to: f64| {
        use crate::simulation::survival::Env;
        p.s.player.on_ground = false;
        for y in [from, from - 1.0, to] {
            p.s.player.pos.y = y;
            p.s.vitals.tick(0.05, &Env { y, ..Default::default() }, false);
            p.tick();
        }
        p.s.vitals.reset_fall();
        p.s.player.on_ground = true;
        p.tick();
    };
    p.s.player.pos.y = 315.0;
    p.s.blown_by("wind charge");
    fall(&mut p, 310.0, -60.0);
    assert!(p.s.watch.explosion.is_none(), "a later, unrelated fall cannot claim this impact");
    p.not("adventure/fall_from_world_height", "fall_from_world_height");
    fall(&mut p, 321.0, -60.0);
    p.earned("adventure/fall_from_world_height", "fall_from_world_height");

    p.s.player.pos = P.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    let key = ("adventure/who_needs_rockets", "who_needs_rockets");
    let mut agent = crate::agent::Agent::new(p.s.player.pos);
    agent.session.blown_by("wind charge");
    agent.hurt_blast(1.0, crate::entity::wither::BLAST_CAUSE, "wither skull", DVec3::X, DVec3::Y, &mut p.e);
    assert_eq!(agent.session.watch.explosion, Some((agent.session.player.pos, "wither skull")));
    for (burst, done) in [(WindBurst::breeze(p.s.player.pos), false), (WindBurst::charge(p.s.player.pos, None), true)] {
        crate::entity::wind::wind_burst(&mut p.w, &mut p.e, &mut [&mut p.s], &burst);
        fall(&mut p, 158.0, 150.0);
        assert_eq!(p.has(key.0, key.1), done);
    }

    p.s.vitals.effects.add(Effect::Levitation, 0, 200);
    p.tick();
    p.s.player.pos.y += 49.0;
    p.tick();
    p.not("end/levitate", "levitated");
    p.s.player.pos.y += 2.0;
    p.tick();
    p.earned("end/levitate", "levitated");
}

#[test]
fn blocks_placed_and_used_earn_theirs() {
    let mut p = Play::new();
    let ahead = P + IVec3::X * 2;
    p.w.set_block(ahead - IVec3::Y, Block::FARMLAND);
    p.look(ahead.as_dvec3() + DVec3::new(0.5, -0.1, 0.5));
    p.use_item(item("wheat seeds"));
    p.earned("husbandry/plant_seed", "wheat");

    p.w.set_block(ahead, Block::AIR);
    p.w.set_block(ahead - IVec3::Y, Block::from_name("block of copper").unwrap());
    p.use_item(item("honeycomb"));
    p.earned("husbandry/wax_on", "wax_on");
    p.use_item(item("iron axe"));
    p.earned("husbandry/wax_off", "wax_off");

    p.w.set_block(P, Block::HONEY_BLOCK);
    p.s.player.honey_sliding = true;
    p.w.maps.game_ticks = 20;
    p.tick();
    p.earned("adventure/honey_block_slide", "honey_block_slide");

    let mut end = Play::in_dimension(Dimension::End);
    end.s.player.pos.y = 100.0;
    end.w.set_block(end.s.player.pos.floor().as_ivec3(), Block::END_GATEWAY);
    end.tick();
    end.earned("end/enter_end_gateway", "entered_end_gateway");
}

#[test]
fn animals_are_tamed_bred_fed_and_bucketed() {
    let mut p = Play::new();
    let i = p.face(MobKind::Wolf);
    for _ in 0..200 {
        if p.e.mobs[i].animal.as_ref().unwrap().owner.is_some() {
            break;
        }
        p.use_item(item("bone"));
    }
    p.run(1);
    p.earned("husbandry/tame_an_animal", "tamed_animal");
    p.e.mobs.clear();

    let (a, b) = (p.ahead(2.0), p.ahead(3.0));
    for at in [a, b] {
        let i = p.spawn(MobKind::Cow, at);
        p.e.use_animal(i, Some(item("wheat")), p.s.id).unwrap();
    }
    let uid = p.e.mobs[1].uid;
    p.e.mobs[0].animal.as_mut().unwrap().breed_now = Some(uid);
    p.run(2);
    assert_eq!(p.e.mobs.len(), 3, "a calf");
    p.earned("husbandry/breed_an_animal", "bred");
    p.earned("husbandry/bred_all_animals", "minecraft:cow");
    p.not("husbandry/bred_all_animals", "minecraft:goat");
    p.e.mobs.clear();

    p.face(MobKind::Cod);
    p.use_item(item("water bucket"));
    p.earned("husbandry/tactical_fishing", "cod_bucket");
    p.e.mobs.clear();

    p.face(MobKind::Armadillo);
    p.use_item(item("brush"));
    p.earned("adventure/brush_armadillo", "brush_armadillo");
}

/// v1.5 Track 1: The Whole Pack's `tame_animal` criteria read the tamed
/// wolf's `wolf/variant`, one criterion per coat; taming all nine, in turn,
/// completes it.
#[test]
fn the_whole_pack_needs_each_wolf_coat_tamed() {
    use crate::content::wolf_variant::WolfVariant;
    let mut p = Play::new();
    let key = "husbandry/whole_pack";
    for (n, v) in WolfVariant::ALL.into_iter().enumerate() {
        let criterion = format!("minecraft:{}", v.name());
        p.not(key, &criterion);
        let i = p.face(MobKind::Wolf);
        p.e.mobs[i].set_wolf_variant(v);
        for _ in 0..200 {
            if p.e.mobs[i].animal.as_ref().unwrap().owner.is_some() {
                break;
            }
            p.use_item(item("bone"));
        }
        p.run(1);
        p.earned(key, &criterion);
        if let Some(next) = WolfVariant::ALL.get(n + 1) {
            p.not(key, &format!("minecraft:{}", next.name()));
        }
        assert_eq!(p.s.advancements.is_done(advancement::by_key(key).unwrap()), n == 8, "after {v:?}");
        p.e.mobs.clear();
    }
}

#[test]
fn a_pumpkin_used_by_hand_reports_the_placed_block_or_the_built_golem() {
    use crate::world::vibration::GameEvent;

    for complete in [false, true] {
        let mut p = Play::new();
        let neck = P + IVec3::X * 3 + IVec3::Y;
        let head = neck - IVec3::X;
        p.w.set_block(neck, Block::IRON_BLOCK);
        if complete {
            for at in [neck + IVec3::X, neck - IVec3::Z, neck + IVec3::Z] {
                p.w.set_block(at, Block::IRON_BLOCK);
            }
        }
        p.look(neck.as_dvec3() + DVec3::splat(0.5));
        p.w.set_entity_listeners(true);
        p.s.inventory.slots[0] = Some(item("carved pumpkin"));
        let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
        p.s.use_held(0, &mut p.w, &mut p.e, &ctx).unwrap().expect("place pumpkin");
        assert!(p.s.inventory.get(0).is_none());
        let placed =
            p.s.events.iter().any(|e| matches!(e, PlayerEvent::Trigger(f) if f.trigger == Trigger::PlacedBlock));
        assert_eq!(placed, !complete);
        let events = p.w.take_entity_game_events();
        let event = events.iter().find(|e| e.event == GameEvent::BlockPlace).unwrap();
        assert_eq!(event.source.player, Some(p.s.id));
        assert_eq!(event.affected, p.w.get_block(head));
        assert_eq!(event.affected.unwrap().base(), if complete { Block::AIR } else { Block::CARVED_PUMPKIN });
        assert_eq!(p.e.mobs.len(), usize::from(complete));
        p.tick();
        assert_eq!(p.has("adventure/summon_iron_golem", "summoned_golem"), complete);
    }
}

#[test]
fn carving_a_build_summons_the_golem_and_only_drops_the_seeds() {
    let mut p = Play::new();
    let head = P + IVec3::X * 2 + IVec3::Y;
    p.w.set_block(head, Block::PUMPKIN);
    p.w.set_block(head + IVec3::X, Block::SNOW);
    p.w.set_block(head + IVec3::X * 2, Block::SNOW);
    p.look(head.as_dvec3() + DVec3::splat(0.5));
    p.w.set_entity_listeners(true);
    p.use_item(Stack::new(Item::SHEARS, 1));
    assert_eq!(p.e.mobs.len(), 1);
    assert_eq!(p.e.mobs[0].kind, MobKind::SnowGolem);
    assert_eq!(p.e.items.len(), 1);
    assert_eq!(p.e.items[0].stack, Stack::new(Item::PUMPKIN_SEEDS, 4));
    assert!(p.w.drops.is_empty());
    let events = p.w.take_entity_game_events();
    assert!(
        events.iter().any(|e| e.event == crate::world::vibration::GameEvent::Shear && e.source.player == Some(p.s.id))
    );
}

#[test]
fn villagers_trade_and_are_cured_and_built_mobs_count() {
    let mut p = Play::new();
    let i = p.face(MobKind::Villager);
    let v = p.e.mobs[i].villager.as_mut().unwrap();
    v.offers[0] = Some(crate::entity::villager::Offer {
        cost: item("emerald"),
        second: None,
        output: item("bread"),
        uses: 0,
        max_uses: 12,
        xp: 1,
        demand: 0,
        multiplier: 0.0,
    });
    let id = v.id;
    p.s.inventory.slots[1] = Some(item("emerald"));
    let mut inventory = p.s.inventory.clone();
    p.e.trade_for(id, 0, &mut inventory, p.s.id).unwrap();
    p.run(1);
    p.earned("adventure/trade", "traded");
    p.not("adventure/trade_at_world_height", "trade_at_world_height");
    p.e.mobs.clear();

    p.face(MobKind::ZombieVillager);
    let weakness = Item::splash_potion(crate::potion::Potion::from_id("weakness").unwrap());
    p.use_item(Stack::new(weakness, 1));
    p.run(20);
    p.use_item(item("golden apple"));
    p.not("story/cure_zombie_villager", "cured_zombie");
    for _ in 0..6000 {
        p.run(1);
        if p.e.mobs[0].kind == MobKind::Villager {
            break;
        }
    }
    p.earned("story/cure_zombie_villager", "cured_zombie");
    p.e.mobs.clear();

    let base = P + IVec3::X * 3;
    let iron = Block::IRON_BLOCK;
    for at in [IVec3::ZERO, IVec3::Y, IVec3::Y + IVec3::Z, IVec3::Y - IVec3::Z] {
        p.w.set_block(base + at, iron);
    }
    p.w.set_block(base + IVec3::Y * 2, Block::from_name("carved pumpkin").unwrap());
    crate::entity::golem::finish_golems(&mut p.w, &mut p.e);
    assert_eq!(p.e.mobs.len(), 1);
    p.tick();
    p.earned("adventure/summon_iron_golem", "summoned_golem");
    p.not("nether/summon_wither", "summoned");
    let base = P + IVec3::X * 6;
    let sand = Block::from_name("soul sand").unwrap();
    for at in [IVec3::ZERO, IVec3::Y, IVec3::Y + IVec3::Z, IVec3::Y - IVec3::Z] {
        p.w.set_block(base + at, sand);
    }
    for z in -1..=1 {
        let skull = Block::from_name("wither skeleton skull").unwrap();
        p.w.set_block(base + IVec3::new(0, 2, z), skull);
    }
    crate::entity::wither::finish_withers(&mut p.w, &mut p.e, false);
    p.tick();
    p.earned("nether/summon_wither", "summoned");
}

#[test]
fn fights_earn_theirs() {
    let mut p = Play::new();
    let i = p.face(MobKind::Zombie);
    p.e.mobs[i].health = 1.0;
    p.s.inventory.slots[0] = Some(item("diamond sword"));
    for _ in 0..40 {
        p.s.tick_attack_strength(0);
    }
    p.s.attack(0, &p.w, &mut p.e, false).unwrap();
    p.run(1);
    p.earned("adventure/kill_a_mob", "minecraft:zombie");
    p.earned("adventure/root", "killed_something");
    p.not("adventure/kill_a_mob", "minecraft:skeleton");
    p.e.mobs.clear();

    // A trident's throw and, in a thunderstorm, its lightning.
    let i = p.face(MobKind::Villager);
    p.e.thundering = true;
    let throw = Throw {
        owner: p.s.id,
        eye: p.s.player.eye(),
        y_rot: -90.0,
        x_rot: 20.0,
        carry: DVec3::ZERO,
        on_ground: true,
        creative: false,
    };
    p.e.throw_trident(enchanted("trident", Enchantment::Channeling, 1), throw);
    p.run(10);
    p.earned("adventure/throw_trident", "shot_trident");
    assert_eq!(p.e.mobs[i].kind, MobKind::Villager);
    for _ in 0..5 {
        let ctx = p.ctx();
        p.e.tick_lightning(TICK_SECONDS, &mut p.w, &ctx, true);
    }
    p.tick();
    p.earned("adventure/very_very_frightening", "struck_villager");
    p.e.mobs.clear();
    p.e.lightning.clear();

    // A bolt beside a villager that lights nothing.
    p.w.rules.fire_spread_radius = 0;
    p.spawn(MobKind::Villager, p.ahead(10.0));
    p.e.summon_lightning(p.ahead(1.0), false);
    for _ in 0..80 {
        let ctx = p.ctx();
        p.e.tick_lightning(TICK_SECONDS, &mut p.w, &ctx, false);
    }
    p.tick();
    let key = "adventure/lightning_rod_with_villager_no_fire";
    p.earned(key, key.trim_start_matches("adventure/"));
}

/// v1.9 Track 4: Java 26.4's What Goes Around Comes Around, a frostbite
/// the player kills with a thrown ice ball (`killing_blow`: an `ice_ball`
/// direct entity and `#is_projectile`); a sword's kill doesn't count,
/// though both count for Monster Hunter and Monsters Hunted.
#[test]
fn an_ice_ball_kill_of_a_frostbite_earns_what_goes_around_comes_around() {
    let key = "adventure/what_goes_around_comes_around";
    let a = advancement::get(advancement::by_key(key).unwrap());
    assert_eq!(a.title, "What Goes Around Comes Around");
    assert_eq!(a.icon, Some(crate::content::ice_ball::ICE_BALL));
    for thrown in [false, true] {
        let mut p = Play::new();
        let i = p.face(MobKind::Frostbite);
        p.e.mobs[i].health = 0.1;
        if thrown {
            p.use_item(Stack::new(crate::content::ice_ball::ICE_BALL, 1));
            p.run(10);
        } else {
            p.s.inventory.slots[0] = Some(item("diamond sword"));
            for _ in 0..40 {
                p.s.tick_attack_strength(0);
            }
            p.s.attack(0, &p.w, &mut p.e, false).unwrap();
            p.run(1);
        }
        assert!(p.e.mobs.iter().all(|m| !m.alive()), "thrown {thrown}");
        p.earned("adventure/kill_a_mob", "minecraft:frostbite");
        p.earned("adventure/kill_all_mobs", "minecraft:frostbite");
        assert_eq!(p.has(key, "kill_frostbite_with_ice_ball"), thrown);
    }
}

#[test]
fn shots_shields_and_deaths_earn_theirs() {
    let mut p = Play::new();
    // A dragon's death names its last attacker.
    let id = p.e.wild_dragons.spawn(p.ahead(20.0), 0.0);
    p.e.wild_dragons.dragons[0].dragon.health = 1.0;
    let hit = crate::entity::dragon::Hit::Wild(id, crate::entity::dragon::Part::Head);
    assert!(p.e.strike(hit, 30.0, p.s.id));
    p.run(1);
    p.earned("end/kill_dragon", "killed_dragon");

    // An axolotl's friend.
    p.s.axolotl_support(p.ahead(3.0));
    p.tick();
    p.earned("husbandry/kill_axolotl_target", "kill_axolotl_target");
    assert!(p.s.vitals.effects.has(Effect::Regeneration));

    p.s.inventory.slots[0] = Some(item("totem of undying"));
    p.s.vitals.damage(1000.0, Cause::MAGIC, false);
    assert!(p.s.totem_saves(0));
    p.tick();
    p.earned("adventure/totem_of_undying", "used_totem");
}

#[test]
fn brewing_stand_counts_each_potion_taken_through_storage_once() {
    let mut p = Play::new();
    let at = P + IVec3::X;
    p.w.set_block(at, Block::BREWING_STAND);
    let mut menu =
        StorageScreen { session: &mut p.s, world: &mut p.w, entities: &mut p.e, storage: Storage::Brewing(at) };
    let slot = StorageSlot::BrewBottle(2);
    let water = item("water bottle");
    let count = |s: &PlayerSession| {
        s.events
            .iter()
            .filter(|event| matches!(event, PlayerEvent::Trigger(f) if f.trigger == Trigger::BrewedPotion))
            .count()
    };

    // With an occupied cursor, PICKUP exchanges stacks via setByPlayer alone.
    menu.set(slot, Some(water));
    menu.session.inventory.cursor = Some(item("glass bottle"));
    menu.click(slot, false);
    assert_eq!(menu.session.inventory.cursor.take(), Some(water));
    assert_eq!(count(menu.session), 0);

    // PotionSlot checks the component on the old stack, including its removal.
    let empty = water.with_own("potion_contents", None).unwrap();
    menu.set(slot, Some(empty));
    menu.session.inventory.slots[0] = Some(water);
    menu.swap(slot, 0);
    assert_eq!(menu.session.inventory.slots[0], Some(empty));
    assert_eq!(count(menu.session), 0);

    // SWAP takes the old stack even when its replacement is identical.
    menu.session.inventory.slots[0] = Some(water);
    menu.swap(slot, 0);
    assert_eq!(count(menu.session), 1);
    assert_eq!(menu.throw(slot, false), Some(water));
    assert_eq!(menu.throw(slot, false), None);
    assert_eq!(count(menu.session), 2);
    p.tick();
    p.earned("nether/brew_potion", "potion");
}

#[test]
fn machines_and_tables_earn_theirs() {
    let mut p = Play::new();
    // A brewing stand's bottle.
    let at = P + IVec3::X;
    p.w.set_block(at, Block::BREWING_STAND);
    p.w.brewing_stand_mut(at).unwrap().bottles[0] = Some(item("water bottle"));
    StorageScreen { session: &mut p.s, world: &mut p.w, entities: &mut p.e, storage: Storage::Brewing(at) }
        .quick_move(StorageSlot::BrewBottle(0));
    p.tick();
    p.earned("nether/brew_potion", "potion");

    // A pot of four sherds, not of three and a brick.
    for (last, done) in [("brick", false), ("friend pottery sherd", true)] {
        let mut grid = crate::crafting::Grid::new(3);
        for (cell, name) in
            [(1, "angler pottery sherd"), (3, "burn pottery sherd"), (5, "danger pottery sherd"), (7, last)]
        {
            grid.cells[cell] = Some(item(name));
        }
        assert!(grid.result().is_some());
        p.s.crafted(&grid);
        p.tick();
        let key = "adventure/craft_decorated_pot_using_only_sherds";
        assert_eq!(p.has(key, "pot_crafted_using_only_sherds"), done);
    }
    use crate::session::workstations::{Take, Workstation};
    let table = P + IVec3::Z;
    p.w.set_block(table, Block::SMITHING_TABLE);
    p.s.work = ["rib armor trim smithing template", "iron helmet", "gold ingot"].map(|name| Some(item(name)));
    p.s.take_work_result(Workstation::Smithing(table), Take::Cursor, &mut p.w, &mut p.e).unwrap();
    p.tick();
    let name = "armor_trimmed_minecraft:rib_armor_trim_smithing_template_smithing_trim";
    p.earned("adventure/trim_with_all_exclusive_armor_patterns", name);

    // A crafter's own recipe, thrown out of its front.
    let at = P + IVec3::X * 4;
    let up = (0..12).find(|&o| crate::world::crafter::front_and_top(o).0 == IVec3::Y).unwrap();
    let crafter = crate::world::crafter::State { orientation: up, triggered: false, crafting: false };
    p.w.set_block(at, crate::world::crafter::encode(crafter));
    let iron = "iron ingot";
    let recipe = [iron, iron, iron, iron, "crafting table", iron, "redstone", "dropper", "redstone"];
    p.w.with_chest_slots(at, |slots| recipe.iter().zip(slots).for_each(|(name, slot)| *slot = Some(item(name))));
    p.w.set_block(at + IVec3::X, r::REDSTONE_BLOCK);
    for _ in 0..6 {
        p.w.tick_redstone();
    }
    p.tick();
    p.earned("adventure/crafters_crafting_crafters", "crafter_crafted_crafter");

    // A beacon on one layer, in a column loaded to the sky.
    p.w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    p.w.load_test_column(glam::IVec2::ZERO, 0);
    let beacon = P + IVec3::new(4, 1, 4);
    let iron = Block::IRON_BLOCK;
    for x in -1..=1 {
        for z in -1..=1 {
            p.w.set_block(beacon + IVec3::new(x, -1, z), iron);
        }
    }
    p.w.set_block(beacon, crate::world::beacon::BEACON);
    for t in 0..400 {
        p.w.tick_beacons(t);
    }
    p.tick();
    p.earned("nether/create_beacon", "beacon");
    p.not("nether/create_full_beacon", "beacon");

    // A target's centre, from far enough.
    let target = P + IVec3::Y * 2;
    p.w.set_block(target, r::target(0));
    let hit = target.as_dvec3() + DVec3::new(0.0, 0.5, 0.5);
    let at = p.s.player.pos;
    for (away, done) in [(29.0, false), (31.0, true)] {
        p.s.player.pos = hit - DVec3::X * away;
        p.w.report_target_hit(target, hit, IVec3::NEG_X, Some(Owner::Player(p.s.id)));
        p.tick();
        assert_eq!(p.has("adventure/bullseye", "bullseye"), done);
    }
    p.s.player.pos = at;
}

#[test]
fn quiet_steps_and_silk_touched_nests() {
    let mut p = Play::new();
    let sensor = P + IVec3::X * 4;
    p.w.set_block(sensor, Block::from_name("sculk sensor").unwrap());
    let step = crate::world::vibration::GameEvent::Step;
    for (sneaking, done) in [(false, false), (true, true)] {
        let source = crate::world::vibration::EventSource::player(p.s.id, sneaking);
        p.w.emit_game_event(p.s.player.pos, step, source, None);
        for _ in 0..80 {
            p.w.tick_redstone();
        }
        p.tick();
        assert_eq!(p.has("adventure/avoid_vibration", "avoid_vibration"), done);
    }

    let nest = P + IVec3::X * 2 + IVec3::Y;
    let block = crate::world::bees::NEST;
    p.w.set_block(nest, block);
    let bee = || Some(crate::entity::bee::Occupant { data: Value::Null, nectar: false, ticks: 0 });
    let hive = crate::world::bees::HiveItem { bees: [bee(), bee(), bee()], honey: 0 };
    p.w.restore_hive_item(nest, Some(hive.intern()));
    p.look(nest.as_dvec3() + 0.5);
    p.s.inventory.slots[0] = Some(enchanted("diamond axe", Enchantment::SilkTouch, 1));
    for _ in 0..200 {
        if p.w.get_block(nest) == Some(Block::AIR) {
            break;
        }
        let _ = p.s.tick_mining(0, &mut p.w, &mut p.e, &crate::rules::GameRules::default());
    }
    p.tick();
    p.earned("husbandry/silk_touch_nest", "silk_touch_nest");
}

#[test]
fn thrown_items_are_told_apart_from_found_ones() {
    let mut p = Play::new();
    // Gold a piglin finds, then gold a player threw.
    let i = p.spawn(MobKind::Piglin, p.ahead(5.0));
    for thrown in [false, true] {
        let at = p.e.mobs[i].pos;
        if thrown {
            p.e.throw_by(p.s.id, item("gold ingot"), at + DVec3::Y, DVec3::ZERO);
        } else {
            p.e.throw(item("gold ingot"), at + DVec3::Y, DVec3::ZERO);
        }
        p.e.items[0].pickup_delay = 0.0;
        p.e.mobs[i].nether.as_mut().unwrap().offhand = None;
        p.run(60);
        assert_eq!(p.has("nether/distract_piglin", "distract_piglin"), thrown);
        p.e.items.clear();
        p.e.mobs.clear();
        p.spawn(MobKind::Piglin, p.ahead(5.0));
    }

    // An allay's gift.
    let i = p.spawn(MobKind::Allay, p.ahead(3.0));
    let uid = p.e.mobs[i].uid;
    p.e.throw(item("cake"), p.s.player.eye(), DVec3::ZERO);
    let gift = p.e.items.last_mut().unwrap();
    (gift.pos, gift.pickup_delay, gift.thrower) = (p.s.player.pos, 0.0, Some(Owner::Mob(uid)));
    p.e.report_pickups(p.s.id, p.s.player.pos, &p.s.inventory);
    p.tick();
    p.earned("husbandry/allay_deliver_item_to_player", "allay_deliver_item_to_player");
}

#[test]
fn crossbows_shields_and_rods_earn_theirs() {
    let mut p = Play::new();
    // A crossbow's bolt through a pillager.
    let i = p.face(MobKind::Pillager);
    p.e.mobs[i].health = 1.0;
    p.s.inventory.slots[0] = Some(item("crossbow"));
    p.s.inventory.slots[1] = Some(item("arrow"));
    let _ = p.s.start_draw(0, &p.w, &mut p.e);
    for _ in 0..30 {
        let _ = p.s.tick_draw(0, true, &p.w, &mut p.e);
    }
    let _ = p.s.release_draw(0, &p.w, &mut p.e);
    p.not("adventure/ol_betsy", "shot_crossbow");
    let _ = p.s.start_draw(0, &p.w, &mut p.e);
    p.run(10);
    p.earned("adventure/ol_betsy", "shot_crossbow");
    p.earned("adventure/whos_the_pillager_now", "kill_pillager");
    p.not("adventure/two_birds_one_arrow", "two_birds");

    // Only a blocked projectile counts.
    p.s.inventory.slots[0] = Some(item("shield"));
    assert!(p.s.start_blocking(0, &p.w));
    for _ in 0..crate::session::hands::SHIELD_DELAY {
        p.s.tick_blocking(0, true);
    }
    for (cause, done) in [(Cause::mob("was slain by a zombie"), false), (Cause::ARROW, false), (Cause::ARROW, true)] {
        if done {
            // The first arrow came inside the melee block's cooldown.
            p.s.vitals.tick(0.5, &Default::default(), false);
        }
        p.s.expect_hit(cause);
        let toward = p.s.player.forward().as_dvec3();
        assert!(p.s.shield_intercept(0, 2., toward).stopped());
        p.tick();
        assert_eq!(p.has("story/deflect_arrow", "deflected_projectile"), done, "{cause}");
    }
    p.s.stop_blocking();

    let cod = ["cod", "salmon", "pufferfish", "tropical_fish"];
    let pond = p.ahead(4.0);
    let mut loot = crate::world::loot::Xoroshiro::sequence(42, "minecraft:gameplay/fishing");
    for _ in 0..60 {
        p.e.cast_bobber(p.s.id, pond, DVec3::X, 0, 0);
        p.e.bobbers[0].biting = true;

        p.e.reel(p.s.id, p.s.player.pos, 0, &p.w, &mut loot);
    }
    p.tick();
    assert!(cod.iter().any(|c| p.has("husbandry/fishy_business", c)));

    p.s.crown_hero(0);
    p.tick();
    p.earned("adventure/hero_of_the_village", "hero_of_the_village");

    // Dying to a mob.
    let mut p = Play::new();
    p.s.vitals.damage(1000.0, Cause::mob("was slain by a zombie").by(Some(Owner::Mob(1))), false);
    p.s.record_death(&p.w);
    p.tick();
    p.earned("adventure/root", "killed_by_something");
}

#[test]
fn mounts_beds_and_spyglasses_earn_theirs() {
    use crate::entity::{minecart::CartKind, mounts::MOB_VEHICLE};
    let mut p = Play::new();
    let bed = P + IVec3::Z * 2;
    p.w.set_block(
        bed,
        crate::world::bed_facing::bed(crate::color::DyeColor::Red, true, crate::world::block::Facing::North),
    );
    p.s.begin_sleep(Some((bed, crate::world::block::Facing::North)), p.s.player.pos);
    p.tick();
    p.earned("adventure/sleep_in_bed", "slept_in_bed");
    p.s.sleeping = None;
    p.s.sleep_spot = None;

    p.face(MobKind::Parrot);
    p.s.inventory.slots[0] = Some(item("spyglass"));
    assert!(p.s.start_scoping(0, &p.w));
    p.s.tick_scoping(0, true);
    p.tick();
    p.earned("adventure/spyglass_at_parrot", "spyglass_at_parrot");
    p.not("adventure/spyglass_at_ghast", "spyglass_at_ghast");
    p.s.tick_scoping(0, false);
    p.e.mobs.clear();

    let i = p.face(MobKind::Wolf);
    p.e.mobs[i].animal.as_mut().unwrap().owner = Some(p.s.id);
    p.e.mobs[i].wolf_armor.as_mut().unwrap().armor = Some(item("wolf armor"));
    p.use_item(item("shears"));
    p.earned("husbandry/remove_wolf_armor", "remove_wolf_armor");
    p.e.mobs.clear();

    let boat = p.e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, p.ahead(1.0));
    p.s.player.vehicle = Some(boat);
    p.tick();
    p.not("husbandry/ride_a_boat_with_a_goat", "ride_a_boat_with_a_goat");
    let i = p.spawn(MobKind::Goat, p.ahead(1.0));
    p.e.mobs[i].riding = Some(boat);
    p.tick();
    p.earned("husbandry/ride_a_boat_with_a_goat", "ride_a_boat_with_a_goat");
    p.e.mobs.clear();

    // A strider, boosted, then 51 blocks over lava.
    let i = p.spawn(MobKind::Strider, p.s.player.pos);
    let mount = p.e.mobs[i].mount.as_mut().unwrap();
    (mount.rider, mount.slots[0]) = (Some(p.s.id), Some(item("saddle")));
    p.s.player.vehicle = Some(MOB_VEHICLE | p.e.mobs[i].uid);
    p.use_item(item("warped fungus on a stick"));
    p.earned("nether/ride_strider", "used_warped_fungus_on_a_stick");
    for x in [0, 10] {
        p.w.set_block(P + IVec3::X * x, Block::LAVA);
    }
    let key = ("nether/ride_strider_in_overworld_lava", "ride_entity_distance");
    p.tick();
    for (far, done) in [(49.0, false), (51.0, true)] {
        // The strider stays in lava; only the trip's length matters.
        p.s.player.pos = P.as_dvec3() + DVec3::new(0.5 + far, 0.0, 0.5);
        p.tick();
        assert_eq!(p.has(key.0, key.1), done);
    }
}

#[test]
fn brushes_catalysts_and_allays_earn_theirs() {
    use crate::world::archaeology::Table;
    let at = P + IVec3::X * 2;
    for (table, site) in
        [(Table::Cold, "ocean_ruin_cold"), (Table::DesertPyramid, "desert_pyramid"), (Table::DesertWell, "desert_well")]
    {
        let mut p = Play::new();
        p.w.set_block(at, crate::world::archaeology::SAND);
        p.w.set_archaeology_loot(at, table, 42);
        p.look(at.as_dvec3() + 0.5);
        p.use_item(item("brush"));
        for tick in 1..=5 {
            p.w.maps.game_ticks = tick;
            p.s.tick_brushing(0, true, &mut p.w);
        }
        p.tick();
        p.earned("adventure/salvage_sherd", site);
        p.not("adventure/salvage_sherd", "ocean_ruin_warm");
    }

    let mut p = Play::new();

    p.w.set_block(P + IVec3::new(2, -1, 2), crate::world::cave_blocks::SCULK_CATALYST);
    p.e.sculk.catalysts = p.w.sculk_catalysts();
    let i = p.face(MobKind::Cow);
    p.e.mobs[i].health = 1.0;
    p.s.inventory.slots[0] = Some(item("diamond sword"));
    for _ in 0..40 {
        p.s.tick_attack_strength(0);
    }
    p.s.attack(0, &p.w, &mut p.e, false).unwrap();
    p.run(2);
    p.earned("adventure/kill_mob_near_sculk_catalyst", "kill_mob_near_sculk_catalyst");
    p.e.mobs.clear();

    // An allay with a cake, a friend and a note block it heard.
    let note = P + IVec3::X * 3;
    p.w.set_block(note, Block::from_name("note block").unwrap());
    let i = p.spawn(MobKind::Allay, note.as_dvec3() + DVec3::new(0.5, 1.5, 0.5));
    let allay = p.e.mobs[i].allay.as_mut().unwrap();
    (allay.liked, allay.cargo) = (Some(item("cake")), Some(item("cake")));
    (allay.player, allay.note, allay.note_ticks) = (Some(p.s.id), Some(note), 600);
    p.run(100);
    let key = "husbandry/allay_deliver_cake_to_note_block";
    p.earned(key, key.trim_start_matches("husbandry/"));
}
