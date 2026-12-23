//! v1.14 Track 6: what a stack's own components do, as `/give` writes them:
//! fighting, armour, eating, blocking, gliding, potions, crossbows and the
//! carved pumpkin, through the paths a player's input takes. The expected
//! numbers are Java 26.4.1's, from the classes each test names.
use glam::{DVec3, IVec3};
use std::sync::Arc;
use voxelcraft::{
    agent::{Agent, item_argument},
    entity::{Ctx, Entities, EntityEvent, MobKind, PlayerId, Target, equipment::Slot},
    inventory::{Stack, stack_from_str, stack_to_string},
    item::{ArmorPiece, Item},
    rules::GameMode,
    session::{
        PlayerSession,
        combat::Outcome,
        interact::{UseContext, Used},
    },
    simulation::{
        damage::Cause,
        effects::{Active, Effect},
        lighting::SpawnLight,
    },
    world::{World, block::Block, chunk::ChunkData, terrain::Dimension, terrain::Generator},
};

fn give(text: &str) -> Stack {
    let stack = item_argument::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
    // Every stack here comes back from its saved form.
    assert_eq!(stack_from_str(&stack_to_string(Some(stack))), Some(Some(stack)), "{text}");
    stack
}

/// A survival player on a stone floor, looking along +x.
fn scene() -> (World, PlayerSession, Entities) {
    let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
    w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    for x in 0..16 {
        for z in 0..16 {
            w.set_block(IVec3::new(x, 144, z), Block::STONE);
        }
    }
    let mut s = PlayerSession::new(PlayerId::HOST, DVec3::new(4.5, 145., 4.5));
    s.player.on_ground = true;
    s.player.yaw = 0.0;
    s.player.pitch = 0.0;
    (w, s, Entities::new(7))
}

fn quiet(players: Vec<Target>) -> Ctx {
    Ctx {
        players,
        daylight: 0.0,
        spawn_light: SpawnLight::NIGHT,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

fn use_held(s: &mut PlayerSession, w: &mut World, e: &mut Entities, slot: usize) -> Option<Used> {
    s.use_held(slot, w, e, &UseContext { sneaking: false, others: &[], spare_block: false }).unwrap().map(|u| u.used)
}

/// A fully charged hit with `stack` on an iron golem, which wears no
/// armour: the health it took, and the stack afterwards.
fn hit(stack: Option<Stack>, others: &[(usize, Stack)]) -> (f32, Option<Stack>) {
    let (w, mut s, mut e) = scene();
    s.inventory.slots[0] = stack;
    for &(i, other) in others {
        s.inventory.slots[i] = Some(other);
    }
    e.spawn(MobKind::IronGolem, DVec3::new(6.2, 145., 4.5));
    for _ in 0..60 {
        s.tick_attack_strength(0);
    }
    let out = s.attack(0, &w, &mut e, false).unwrap();
    assert!(matches!(out, Outcome::Hit { .. }), "{out:?}");
    (MobKind::IronGolem.max_health() - e.mobs[0].health, s.inventory.get(0))
}

/// `Attributes.ATTACK_DAMAGE` starts at 1 for a player; the held stack's
/// modifiers replace its item's (`ItemStack.forEachModifier`).
#[test]
fn a_held_stacks_attribute_modifiers_change_its_hits() {
    let club = "stick[attribute_modifiers=[{type:\"attack_damage\",amount:9,operation:\"add_value\",id:\"a:b\",slot:\"mainhand\"}]]";
    assert_eq!(hit(None, &[]).0, 1.0);
    assert_eq!(hit(Some(give("stick")), &[]).0, 1.0);
    assert_eq!(hit(Some(give(club)), &[]).0, 10.0);
    assert_eq!(hit(None, &[(1, give(club))]).0, 1.0, "in the hand only");
    let worn = club.replace("mainhand", "head");
    assert_eq!(hit(Some(give(&worn)), &[]).0, 1.0, "and only in its own slot");
    assert_eq!(hit(Some(give("diamond_sword")), &[]).0, 7.0);
    assert_eq!(hit(Some(give("diamond_sword[attribute_modifiers=[]]")), &[]).0, 1.0);
    assert_eq!(hit(Some(give("diamond_sword[!attribute_modifiers]")), &[]).0, 1.0);
    // 1 + 9, times 1 + 0.5 (`ADD_MULTIPLIED_TOTAL`).
    let more = "stick[attribute_modifiers=[{type:\"attack_damage\",amount:9,operation:\"add_value\",id:\"a:b\",slot:\"hand\"},\
                {type:\"attack_damage\",amount:0.5,operation:\"add_multiplied_total\",id:\"a:c\",slot:\"any\"}]]";
    assert_eq!(hit(Some(give(more)), &[]).0, 15.0);
}

/// `Weapon.itemDamagePerAttack` and `Item.postHurtEnemy`.
#[test]
fn a_stacks_own_weapon_component_wears_it() {
    let worn = |text: &str| hit(Some(give(text)), &[]).1.unwrap().damage;
    assert_eq!(worn("stick[weapon={item_damage_per_attack:3},max_damage=10,max_stack_size=1,damage=0]"), 3);
    assert_eq!(worn("diamond_sword"), 1);
    assert_eq!(worn("diamond_axe"), 2);
    assert_eq!(worn("diamond_sword[!weapon]"), 0);
    assert_eq!(worn("diamond_sword[unbreakable={}]"), 0);
}

/// `CombatRules.getDamageAfterAbsorb`: 10 at 20 armour and no toughness is
/// 10 * (1 - (20 - 10 / 2) / 25) = 4.
#[test]
fn worn_attribute_modifiers_are_the_players_armour() {
    let (w, s, mut e) = scene();
    let mut agent = Agent::new(s.player.pos);
    agent.session = s;
    let hat = give(
        "stone[equippable={slot:\"head\"},attribute_modifiers=[{type:\"armor\",amount:20,operation:\"add_value\",id:\"a:b\",slot:\"head\"}]]",
    );
    agent.session.inventory.slots[0] = Some(hat);
    // `Equippable.swapWithEquipmentSlot`: using it puts it on.
    agent.session.player.pitch = 1.2;
    assert!(agent.session.equip_held(0, &w));
    assert_eq!(agent.session.inventory.armor[0], Some(hat));
    assert_eq!(agent.session.inventory.get(0), None);
    agent.session.tick_attack_strength(0);
    assert_eq!(agent.session.armor(), (20, 0.0));
    let before = agent.session.vitals.health;
    agent.hurt(10.0, Cause::mob("was slain by a zombie"), DVec3::ZERO, &mut e);
    assert!((before - agent.session.vitals.health - 4.0).abs() < 1e-4, "{}", agent.session.vitals.health);
    // Nothing the stack adds is the player's own, or saved as such.
    assert!(agent.session.vitals.attributes.unsaved(), "the player saves none of it");
    agent.session.inventory.armor[0] = None;
    agent.session.tick_attack_strength(0);
    assert_eq!(agent.session.armor(), (0, 0.0));
    agent.session.inventory.armor[1] = Some(give("iron_chestplate[attribute_modifiers=[]]"));
    agent.session.tick_attack_strength(0);
    assert_eq!(agent.session.armor(), (0, 0.0), "a chestplate that lost its armour");
    agent.session.inventory.armor[1] = Some(give("iron_chestplate"));
    agent.session.tick_attack_strength(0);
    assert_eq!(agent.session.armor(), (6, 0.0));
}

#[test]
fn a_mob_fights_and_defends_with_its_stacks_modifiers() {
    let (w, _, mut e) = scene();
    e.spawn(MobKind::Zombie, DVec3::new(8.5, 145., 8.5));
    let hat = "leather_helmet[attribute_modifiers=[{type:\"armor\",amount:11,operation:\"add_value\",id:\"a:b\",slot:\"head\"}]]";
    e.mobs[0].equipment.set(Slot::Head, Some(give(hat)));
    e.mobs[0].baby = false;
    let ctx = quiet(vec![Target::new(PlayerId::HOST, DVec3::new(4.5, 145., 4.5), false)]);
    let own = e.mobs[0].attribute_value("armor");
    e.update(0.05, &w, &ctx);
    assert_eq!(e.mobs[0].worn_armor().0, 11, "in place of the helmet's 1");
    assert_eq!(e.mobs[0].attribute_value("armor"), own + 11.0);
    e.mobs[0].equipment.set(Slot::Head, None);
    e.update(0.05, &w, &ctx);
    assert_eq!(e.mobs[0].worn_armor().0, 0);
}

/// `Consumable.onConsume`, `FoodProperties.onConsume`, `UseRemainder` and
/// `UseCooldown`, in `ItemStack.finishUsingItem`'s order.
#[test]
fn a_stick_can_be_a_snack() {
    let (_, mut s, mut e) = scene();
    let snack = give(
        "stick[consumable={consume_seconds:0.5,on_consume_effects:[{type:\"apply_effects\",effects:[{id:\"speed\",duration:200}]}]},\
         food={nutrition:4,saturation:2.0},use_remainder={id:\"bowl\"},use_cooldown={seconds:2}]",
    );
    s.inventory.slots[0] = Some(Stack { count: 2, ..snack });
    s.vitals.hunger.food = 20.0;
    assert!(s.tick_consumption(0, true, &mut e).is_err(), "not hungry, and it isn't always edible");
    s.vitals.hunger.food = 10.0;
    for tick in 1..=10 {
        let step = s.tick_consumption(0, true, &mut e).unwrap();
        assert_eq!(step.completed.is_some(), tick == 10, "tick {tick}");
    }
    assert_eq!(s.vitals.hunger.food, 14.0);
    assert_eq!(s.vitals.effects.get(Effect::Speed).map(|a| a.ticks), Some(200));
    assert_eq!(s.inventory.get(0), Some(snack), "one is left");
    assert!(s.inventory.slots.iter().flatten().any(|s| s.item == Item::BOWL), "its remainder is in the inventory");
    // `ItemCooldowns`: the whole item for 40 ticks.
    assert!(s.vitals.cooldowns.on(&snack));
    assert!(s.tick_consumption(0, true, &mut e).is_err());
    s.vitals.cooldowns.tick(1.95);
    assert!(s.vitals.cooldowns.on(&snack));
    s.vitals.cooldowns.tick(0.05);
    assert!(!s.vitals.cooldowns.on(&snack));
    assert!(s.tick_consumption(0, true, &mut e).is_ok());
    // An apple that is no food can't be eaten.
    s.inventory.slots[0] = Some(give("apple[!food,!consumable]"));
    assert!(s.tick_consumption(0, true, &mut e).is_err());
}

/// `LivingEntity.checkTotemDeathProtection`.
#[test]
fn death_protection_is_the_stacks_not_the_totems() {
    let die = |stack: Stack| {
        let (_, s, mut e) = scene();
        let mut agent = Agent::new(s.player.pos);
        agent.session = s;
        agent.session.inventory.offhand = Some(stack);
        agent.hurt(100.0, Cause::mob("was slain by a zombie"), DVec3::ZERO, &mut e);
        agent.session
    };
    let saved = die(give(
        "stick[death_protection={death_effects:[{type:\"apply_effects\",effects:[{id:\"regeneration\",duration:100}]}]}]",
    ));
    assert!(!saved.vitals.is_dead());
    assert_eq!(saved.vitals.health, 1.0);
    assert_eq!(saved.inventory.offhand, None);
    assert_eq!(saved.vitals.effects.get(Effect::Regeneration).map(|a| (a.amplifier, a.ticks)), Some((0, 100)));
    assert!(!saved.vitals.effects.has(Effect::Absorption), "only its own effects");
    assert!(die(give("totem_of_undying[!death_protection]")).vitals.is_dead());
    let totem = die(give("totem_of_undying"));
    assert_eq!(totem.vitals.effects.get(Effect::Regeneration).map(|a| (a.amplifier, a.ticks)), Some((1, 900)));
}

/// `BlocksAttacks.resolveBlockedDamage`: `base + factor * damage` of a hit
/// within the angle, once `block_delay_seconds` have passed.
#[test]
fn a_stack_can_block_part_of_a_hit() {
    let board = "stick[blocks_attacks={block_delay_seconds:0.1,\
                 damage_reductions:[{base:1,factor:0.5,horizontal_blocking_angle:90}]}]";
    let took = |raised: Option<u32>, toward: DVec3| {
        let (_, s, mut e) = scene();
        let mut agent = Agent::new(s.player.pos);
        agent.session = s;
        agent.session.inventory.slots[0] = Some(give(board));
        if let Some(ticks) = raised {
            assert!(agent.session.start_blocking(0));
            (0..ticks).for_each(|_| agent.session.tick_blocking(0, true));
        }
        agent.hurt(10.0, Cause::mob("was slain by a zombie"), toward, &mut e);
        20.0 - agent.session.vitals.health
    };
    let (front, behind) = (DVec3::new(-0.4, 0.0, 0.0), DVec3::new(0.4, 0.0, 0.0));
    assert_eq!(took(None, front), 10.0);
    assert_eq!(took(Some(1), front), 10.0, "not up yet");
    assert_eq!(took(Some(2), front), 4.0, "1 + half of 10 blocked");
    assert_eq!(took(Some(2), behind), 10.0, "from behind");
    let (_, mut s, _) = scene();
    s.inventory.slots[0] = Some(give("shield[!blocks_attacks]"));
    assert!(!s.start_blocking(0));
}

/// `LivingEntity.canGlideUsing`: `glider` with an `equippable` in its slot,
/// and `updateFallFlying`'s point of wear.
#[test]
fn a_chestplate_can_glide() {
    let (_, mut s, _) = scene();
    s.inventory.armor[1] = Some(give("leather_chestplate[glider={}]"));
    assert_eq!(voxelcraft::content::elytra::worn_glider(&s.inventory.armor), Some(1));
    s.player.glider_used = true;
    s.tick_elytra();
    assert_eq!(s.inventory.armor[1].unwrap().damage, 1);
    s.inventory.armor[1] = Some(give("elytra[!glider]"));
    assert_eq!(voxelcraft::content::elytra::worn_glider(&s.inventory.armor), None);
    s.inventory.armor[1] = Some(give("elytra"));
    assert_eq!(voxelcraft::content::elytra::worn_glider(&s.inventory.armor), Some(1));
}

/// `PotionContents.forEachEffect` with `Consumable`'s and the thrown
/// potion's scales: a drink whole, a splash by its distance, a cloud at a
/// quarter and an arrow at an eighth.
#[test]
fn a_potions_own_contents_are_drunk_splashed_and_shot() {
    let contents = "[potion_contents={custom_color:16711935,custom_effects:[{id:\"speed\",amplifier:2,duration:800,show_icon:0b}]}]";
    let (w, mut s, mut e) = scene();
    s.inventory.slots[0] = Some(give(&format!("potion{contents}")));
    for _ in 0..32 {
        s.tick_consumption(0, true, &mut e).unwrap();
    }
    let speed = |ticks| Active { show_icon: false, ..Active::new(Effect::Speed, 2, ticks) };
    assert_eq!(s.vitals.effects.get(Effect::Speed).copied(), Some(speed(800)));
    assert_eq!(s.inventory.get(0).map(|s| s.item), Some(Item::GLASS_BOTTLE));

    let feet = Target::new(PlayerId::HOST, DVec3::new(9.5, 145., 4.5), false);
    let ctx = quiet(vec![feet]);
    let land = |e: &mut Entities, ticks: u32| {
        let mut events = Vec::new();
        for _ in 0..ticks {
            events.extend(e.update(0.05, &w, &ctx));
        }
        events
    };
    let given = |events: &[EntityEvent]| {
        events.iter().find_map(|e| match e {
            EntityEvent::PlayerActive { active, .. } => Some(*active),
            _ => None,
        })
    };
    // Straight down on the player's feet.
    let eye = DVec3::new(9.5, 147.0, 4.5);
    for (item, scale) in [("splash_potion", 1.0), ("lingering_potion", 0.25)] {
        let mut e = Entities::new(3);
        e.throw_potion_stack(PlayerId::HOST, &give(&format!("{item}{contents}")), eye, DVec3::NEG_Y, DVec3::ZERO);
        assert_eq!(e.potions[0].colour(), [255, 0, 255]);
        // A thrown potion and a cloud keep it over a save.
        let mut props = Default::default();
        e.save_props(&mut props);
        e = Entities::new(4);
        e.load_props(&props);
        assert_eq!(e.potions[0].colour(), [255, 0, 255], "{item} reloaded");
        let mut events = land(&mut e, 12);
        if item == "lingering_potion" {
            assert_eq!(e.clouds[0].colour(), [255, 0, 255]);
            e.save_props(&mut props);
            e = Entities::new(5);
            e.load_props(&props);
            assert_eq!(e.clouds[0].colour(), [255, 0, 255], "the cloud reloaded");
            events.extend(land(&mut e, 20));
        }
        let active = given(&events).unwrap_or_else(|| panic!("{item}: {events:?}"));
        assert_eq!((active.effect, active.amplifier, active.show_icon), (Effect::Speed, 2, false), "{item}");
        let whole = (800.0 * scale) as u32;
        assert!(active.ticks <= whole && active.ticks > whole / 2, "{item}: {}", active.ticks);
    }

    // An arrow, from the bow that shoots it to the pick-up.
    let arrow = give(&format!("tipped_arrow{contents}"));
    let (w, mut s, mut e) = scene();
    s.inventory.slots[0] = Some(Stack::new(Item::BOW, 1));
    s.inventory.slots[1] = Some(Stack { count: 3, ..arrow });
    s.start_draw(0, &w, &mut e);
    for _ in 0..25 {
        s.tick_draw(0, true, &w, &mut e);
    }
    s.release_draw(0, &w, &mut e).expect("a shot");
    assert_eq!(s.inventory.get(1).unwrap().count, 2);
    let mut props = Default::default();
    e.save_props(&mut props);
    let mut e = Entities::new(8);
    e.load_props(&props);
    assert_eq!(e.arrows[0].tip_colour(), Some([255, 0, 255]));
    assert_eq!(e.arrows[0].pickup_stack(), arrow, "picked up as it was");
}

/// `Tool.getMiningSpeed`, `Tool.isCorrectForDrops`, `Item.mineBlock` and
/// `Item.canDestroyBlock`.
#[test]
fn a_stacks_own_tool_component_digs() {
    let cell = IVec3::new(6, 146, 4);
    // Mines `block`: the ticks it took, what dropped and what it was mined
    // with afterwards.
    let mine = |held: &str, block: Block, mode: GameMode| {
        let (mut w, mut s, mut e) = scene();
        w.set_block(cell, block);
        s.set_mode(mode);
        s.inventory.slots[0] = Some(give(held));
        let rules = voxelcraft::rules::GameRules::default();
        for tick in 1..200 {
            match s.tick_mining(0, &mut w, &mut e, &rules) {
                Ok(voxelcraft::session::mining::Outcome::Broken { .. }) => {
                    let drops: Vec<Item> = e.items.iter().map(|i| i.stack.item).collect();
                    return Some((tick, drops, s.inventory.get(0).map(|s| s.damage)));
                }
                Ok(_) => {}
                Err(_) => return None,
            }
        }
        None
    };
    let survival = GameMode::Survival;
    // Stone's hardness is 1.5: 15 / 1.5 / 30 a tick is three ticks, and the
    // first only starts it.
    let pick = "stick[max_damage=100,max_stack_size=1,tool={damage_per_block:7,default_mining_speed:0.5,rules:[\
                {blocks:\"#minecraft:incorrect_for_wooden_tool\",correct_for_drops:false},\
                {blocks:\"#minecraft:mineable/pickaxe\",speed:15,correct_for_drops:true},\
                {blocks:[\"dirt\",\"oak_log\"],speed:30}]}]";
    let (ticks, drops, wear) = mine(pick, Block::STONE, survival).unwrap();
    assert_eq!((drops, wear), (vec![Item::from_block(Block::COBBLESTONE)], Some(7)));
    let like = |speed: f32, factor: f32| (1.0 / (speed / 1.5 / factor)).ceil() as i32;
    let (iron, _, _) = mine("iron_pickaxe", Block::STONE, survival).unwrap();
    assert_eq!(iron - ticks, like(6.0, 30.0) - like(15.0, 30.0), "an iron pickaxe digs at 6");
    // The first rule that names the block decides: iron needs more than wood.
    let (_, drops, _) = mine(pick, Block::IRON_BLOCK, survival).unwrap_or((0, vec![], None));
    assert_eq!(drops, []);
    assert_eq!(mine(pick, Block::DIRT, survival).unwrap().1, [Item::from_block(Block::DIRT)]);
    // Without its component a pickaxe is a stick.
    let (bare, drops, wear) = mine("iron_pickaxe[!tool]", Block::STONE, survival).unwrap();
    assert_eq!((drops, wear), (vec![], Some(0)));
    // 150 of a 150th each, give or take the last float's rounding.
    assert!((bare - iron - (like(1.0, 100.0) - like(6.0, 30.0))).abs() <= 1, "{bare} {iron}");
    // A sword's component keeps it from breaking blocks in Creative.
    let creative = |held| mine(held, Block::STONE, GameMode::Creative).is_some();
    assert!(creative("stick") && creative("iron_sword[!tool]") && !creative("iron_sword"));
    assert!(!creative("stick[tool={rules:[],can_destroy_blocks_in_creative:false}]"));
    // The item's own component is nothing of the stack's.
    let own = "{rules:[{blocks:\"#incorrect_for_iron_tool\",correct_for_drops:false},\
               {blocks:\"#mineable/pickaxe\",speed:6.0,correct_for_drops:true}]}";
    assert_eq!(give(&format!("iron_pickaxe[tool={own}]")), give("iron_pickaxe"));
}

/// `EnchantmentHelper.getEnchantmentCost` (`Enchantable.value`),
/// `ItemStack.isEnchantable`, `ItemStack.isValidRepairItem` and
/// `AnvilMenu.createResult`.
#[test]
fn a_stacks_own_enchantable_and_repairable_count_at_the_workstations() {
    use voxelcraft::enchant::{anvil, offers, table_accepts};
    // Stone takes enchantments at 5 and gold at 22, and the rest is the same.
    let (stone, gold) = (give("stone_sword"), give("golden_sword"));
    let keen = give("stone_sword[enchantable={value:22}]");
    let differ = (0..20).filter(|&seed| {
        assert_eq!(offers(seed, keen, 15), offers(seed, gold, 15));
        offers(seed, stone, 15) != offers(seed, gold, 15)
    });
    assert!(differ.count() > 0);
    assert!(table_accepts(stone) && !table_accepts(give("stone_sword[!enchantable]")));
    assert!(!table_accepts(give("stick")) && table_accepts(give("stick[enchantable={value:1}]")));

    // A quarter of its own durability for each leather, and a level each.
    let kit = "max_damage=100,max_stack_size=1,damage=60,repairable={items:\"leather\"}";
    let fixed = anvil(give(&format!("stick[{kit}]")), Some(give("leather")), false).unwrap();
    assert_eq!((fixed.output.damage, fixed.cost, fixed.uses), (35, 1, Some(1)));
    assert!(anvil(give(&format!("stick[{kit}]")), Some(give("iron_ingot")), false).is_none());
    let sword = "iron_sword[damage=60,repairable={items:\"leather\"}]";
    assert!(anvil(give(sword), Some(give("iron_ingot")), false).is_none());
    assert!(anvil(give("iron_sword[damage=60,!repairable]"), Some(give("iron_ingot")), false).is_none());
}

/// `CrossbowItem.tryLoadProjectiles`, `performShooting` and `getShootingPower`.
#[test]
fn a_crossbow_fires_what_it_was_loaded_with() {
    // A custom arrow goes in and comes out.
    let (w, mut s, mut e) = scene();
    let arrow = give("tipped_arrow[potion_contents={potion:\"poison\",custom_color:255}]");
    s.inventory.slots[0] = Some(Stack::new(Item::CROSSBOW, 1));
    s.inventory.slots[1] = Some(arrow);
    s.start_draw(0, &w, &mut e);
    for _ in 0..25 {
        s.tick_draw(0, true, &w, &mut e);
    }
    let loaded = s.inventory.get(0).unwrap();
    assert_eq!(loaded.charged_projectiles(), [arrow]);
    assert_eq!(stack_from_str(&stack_to_string(Some(loaded))), Some(Some(loaded)));
    assert_eq!(s.inventory.get(1), None);
    s.start_draw(0, &w, &mut e).expect("a shot");
    assert_eq!(s.inventory.get(0).unwrap().charged_projectiles(), []);
    assert_eq!((e.arrows.len(), e.arrows[0].tip_colour()), (1, Some([0, 0, 255])));
    assert_eq!(e.arrows[0].pickup_stack(), arrow);

    // Commands load any number of any thing: two arrows and a rocket. A
    // rocket among them slows all of them (1.6 for 3.15) and costs three.
    let (w, mut s, mut e) = scene();
    s.inventory.slots[0] =
        Some(give("crossbow[charged_projectiles=[{id:\"arrow\"},{id:\"firework_rocket\"},{id:\"spectral_arrow\"}]]"));
    s.start_draw(0, &w, &mut e).expect("a shot");
    assert_eq!((e.arrows.len(), e.fireworks.len()), (2, 1));
    assert!(e.arrows[1].spectral && !e.arrows[0].spectral);
    assert!(e.arrows.iter().all(|a| a.pickup && a.crossbow));
    let flown = |e: &mut Entities| {
        let from = e.arrows[0].pos;
        e.update(0.05, &w, &quiet(Vec::new()));
        e.arrows[0].pos.distance(from)
    };
    let slowed = flown(&mut e);
    let (_, mut plain, mut other) = scene();
    plain.inventory.slots[0] = Some(give("crossbow[charged_projectiles=[{id:\"arrow\"}]]"));
    plain.start_draw(0, &w, &mut other).expect("a shot");
    let share = slowed / flown(&mut other);
    assert!((share - 1.6 / 3.15).abs() < 0.03, "{share}");
    assert_eq!(s.inventory.get(0).unwrap().damage, 5);
    assert_eq!(s.inventory.get(0).unwrap().item, Item::CROSSBOW);
}

/// `Items.CARVED_PUMPKIN`'s `equippable`: the head, `swappable(false)`.
#[test]
fn a_carved_pumpkin_is_worn_but_not_by_using_it() {
    let pumpkin = give("carved_pumpkin");
    let (mut w, mut s, mut e) = scene();
    s.inventory.slots[0] = Some(pumpkin);
    s.player.pitch = -1.0;
    // Using it sets it down.
    let used = use_held(&mut s, &mut w, &mut e, 0);
    assert!(matches!(used, Some(Used::Placed(_))), "{used:?}");
    assert_eq!((s.inventory.armor[0], s.inventory.get(0)), (None, None));
    s.inventory.slots[0] = Some(pumpkin);
    s.player.pitch = 1.4;
    assert!(!s.equip_held(0, &w), "nor in the air");
    assert_eq!(use_held(&mut s, &mut w, &mut e, 0), None);
    assert_eq!(s.inventory.armor[0], None);
    // The screens' head slot takes one of a stack, and no other slot does.
    s.inventory.cursor = Some(Stack { count: 3, ..pumpkin });
    s.inventory.click_armor(ArmorPiece::Chestplate, false, false);
    assert_eq!(s.inventory.armor, [None; 4]);
    s.inventory.click_armor(ArmorPiece::Helmet, false, false);
    assert_eq!((s.inventory.armor[0], s.inventory.cursor), (Some(pumpkin), Some(Stack { count: 2, ..pumpkin })));
    // It hides its wearer from endermen, and is no armour.
    assert_eq!(s.armor(), (0, 0.0));
    // Curse of Binding holds it there in survival (`ArmorSlot.mayPickup`).
    let cursed = give("carved_pumpkin[enchantments={binding_curse:1}]");
    s.inventory.armor[0] = Some(cursed);
    s.inventory.cursor = None;
    s.inventory.click_armor(ArmorPiece::Helmet, false, false);
    assert_eq!((s.inventory.armor[0], s.inventory.cursor), (Some(cursed), None));
    s.inventory.click_armor(ArmorPiece::Helmet, false, true);
    assert_eq!((s.inventory.armor[0], s.inventory.cursor), (None, Some(cursed)));
    // The slot is the stack's to say.
    assert_eq!(give("iron_helmet[!equippable]").wear_slot(), None);
    assert_eq!(give("stick[equippable={slot:\"head\"}]").wear_slot(), Some(ArmorPiece::Helmet));
}

#[test]
fn creative_players_keep_their_use_remainders_off() {
    let (_, mut s, mut e) = scene();
    s.set_mode(GameMode::Creative);
    s.inventory.slots[0] = Some(give("stick[consumable={consume_seconds:0.05},use_remainder={id:\"bowl\"}]"));
    for _ in 0..3 {
        let _ = s.tick_consumption(0, true, &mut e);
    }
    assert!(s.inventory.slots.iter().flatten().all(|s| s.item != Item::BOWL), "`hasInfiniteMaterials`");
}
