//! What the held item does to blocks and mobs: mining speed, whether a
//! block drops anything, tool wear and melee damage. Minecraft's rules.

use crate::content;
use crate::enchant::{self, Enchantment, Enchants};
use crate::inventory::Stack;
use crate::item::{Item, Tier, ToolKind};
use crate::world::block::Block;

/// Whether mining `block` with `held` yields its drop.
pub fn can_harvest(block: Block, held: Option<Item>) -> bool {
    if held == Some(Item::SHEARS) && block == Block::COBWEB {
        return true;
    }
    let Some(level) = block.harvest_level() else { return true };
    match held.and_then(Item::as_tool) {
        // Swords mine and harvest cobwebs through their own Tool rule.
        Some((ToolKind::Sword, _)) => block == Block::COBWEB,
        Some((kind, tier)) => {
            content::mining::mineable_by(block, kind) && content::mining::tier_harvests(block, tier, level)
        }
        None => false,
    }
}

/// v1.14 Track 6: `Player.hasCorrectToolForDrops`: [`can_harvest`] with a
/// stack, whose own `tool` component counts.
pub fn harvests(block: Block, held: Option<&Stack>) -> bool {
    match held.and_then(Stack::own_tool) {
        Some(own) => block.harvest_level().is_none() || own.is_some_and(|t| t.correct_for_drops(block)),
        None => can_harvest(block, held.map(|s| s.item)),
    }
}

/// `ItemStack.getDestroySpeed`: [`tool_speed`] with a stack.
fn stack_speed(block: Block, held: Option<&Stack>) -> f32 {
    match held.and_then(Stack::own_tool) {
        Some(own) => own.map_or(1.0, |t| t.mining_speed(block)),
        None => tool_speed(block, held.map(|s| s.item)),
    }
}

/// Seconds to mine `block` holding `held` (infinite if unbreakable).
pub fn break_time(block: Block, held: Option<Item>) -> f32 {
    block.hardness() * harvest_factor(block, held) / tool_speed(block, held)
}

/// How fast the held item digs `block` (1 for a hand or the wrong tool).
///
/// Java's `Tool` rules: shears and swords list their own blocks, and every
/// other tool digs the blocks in its `mineable/<kind>` tag at tier speed.
fn tool_speed(block: Block, held: Option<Item>) -> f32 {
    // v1.13 Track 1: a mod's tool has its own speed.
    if let Some(tool) = held.and_then(crate::mods::content::item_type).and_then(|t| t.def.tool.as_ref()) {
        return match tool.kind {
            ToolKind::Sword => content::mining::sword_speed(block).unwrap_or(1.0),
            kind if content::mining::mineable_by(block, kind) => tool.speed,
            _ => 1.0,
        };
    }
    if held == Some(Item::SHEARS) {
        return content::mining::shears_speed(block).unwrap_or(1.0);
    }
    match held.and_then(Item::as_tool) {
        Some((ToolKind::Sword, _)) => content::mining::sword_speed(block).unwrap_or(1.0),
        Some((kind, tier)) if content::mining::mineable_by(block, kind) => tier.speed(),
        _ => 1.0,
    }
}

fn harvest_factor(block: Block, held: Option<Item>) -> f32 {
    if can_harvest(block, held) { 1.5 } else { 5.0 }
}

/// Where the miner is, for Java's digging penalties.
#[derive(Clone, Copy, Debug)]
pub struct Digger {
    pub held: Option<Stack>,
    /// The worn helmet's enchantments (aqua affinity).
    pub helmet: Enchants,
    pub eyes_in_water: bool,
    pub on_ground: bool,
    /// v1.8 Track 6: the digger's mining attributes when `/attribute`
    /// changed one, else `None` (the game's own arithmetic, which is Java's
    /// with the defaults).
    pub attrs: Option<DigAttributes>,
}

/// v1.8 Track 6: `Player.getDestroySpeed`'s attributes, with the game's own
/// modifiers in (Efficiency's `level² + 1` on `mining_efficiency`, Aqua
/// Affinity's +4 `add_multiplied_total` on `submerged_mining_speed`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DigAttributes {
    pub mining_efficiency: f32,
    pub block_break_speed: f32,
    pub submerged_mining_speed: f32,
}

/// [`break_time`] with Java's modifiers: efficiency speeds up the right
/// tool; eyes underwater (without aqua affinity) and leaving the ground
/// each make digging five times slower.
pub fn dig_time(block: Block, digger: Digger) -> f32 {
    let mut speed = stack_speed(block, digger.held.as_ref());
    if speed > 1.0 {
        speed += enchant::efficiency_bonus(digger.held.map_or(Enchants::NONE, |s| s.active_enchants()));
    }
    if digger.eyes_in_water && !digger.helmet.has(Enchantment::AquaAffinity) {
        speed /= 5.0;
    }
    if !digger.on_ground {
        speed /= 5.0;
    }
    let factor = if harvests(block, digger.held.as_ref()) { 1.5 } else { 5.0 };
    block.hardness() * factor / speed
}

/// Java `Item.canDestroyBlock` in Creative: the sword's, trident's and mace's
/// tool components set `can_destroy_blocks_in_creative` false. Spears have
/// no tool component, but their attack key always jabs (`Minecraft.startAttack`).
pub fn can_destroy_in_creative(held: Item) -> bool {
    if held == Item::DEBUG_STICK {
        return false;
    }
    if let Some(can) = crate::weapons::can_destroy_in_creative(held) {
        return can;
    }
    !matches!(held.as_tool(), Some((ToolKind::Sword, _)))
}

/// [`can_destroy_in_creative`] with a stack, whose own `tool` counts. A
/// spear jabs whatever it says.
pub fn stack_destroys_in_creative(held: &Stack) -> bool {
    match held.own_tool() {
        Some(own) if held.item != Item::DEBUG_STICK && !crate::weapons::is_spear(held.item) => {
            own.is_none_or(|t| t.can_destroy_blocks_in_creative)
        }
        _ => can_destroy_in_creative(held.item),
    }
}

/// [`dig_progress_with`] without Haste.
pub fn dig_progress(block: Block, digger: Digger, effect_factor: f32) -> f32 {
    dig_progress_with(block, digger, 1.0, effect_factor)
}

/// Java's single-precision progress per gameplay tick: speed / hardness /
/// 30 with the correct tool, or / 100 otherwise. Keep division order explicit.
/// `haste` is `Player.getDestroySpeed`'s dig-speed multiplier, applied before
/// the Mining Fatigue factor; 1.0 multiplies exactly like an absent effect.
pub fn dig_progress_with(block: Block, digger: Digger, haste: f32, effect_factor: f32) -> f32 {
    let hardness = block.hardness();
    if !hardness.is_finite() || hardness < 0.0 {
        return 0.0;
    }
    let mut speed = stack_speed(block, digger.held.as_ref());
    if speed > 1.0 {
        speed += match digger.attrs {
            Some(a) => a.mining_efficiency,
            None => enchant::efficiency_bonus(digger.held.map_or(Enchants::NONE, |s| s.active_enchants())),
        };
    }
    speed *= haste;
    speed *= effect_factor;
    if let Some(a) = digger.attrs {
        speed *= a.block_break_speed;
        if digger.eyes_in_water {
            speed *= a.submerged_mining_speed;
        }
    } else if digger.eyes_in_water && !digger.helmet.has(Enchantment::AquaAffinity) {
        speed *= 0.2;
    }
    if !digger.on_ground {
        speed /= 5.0;
    }
    let progress = speed / hardness / if harvests(block, digger.held.as_ref()) { 30.0 } else { 100.0 };
    // Java's NaN progress cannot satisfy a completion comparison; expose zero
    // progress instead of passing NaN into presentation/network state.
    if progress.is_nan() { 0.0 } else { progress }
}

/// Durability a tool loses for breaking a block (swords wear faster, as
/// they're not meant for it) or for hitting a mob (the reverse).
pub fn wear(held: Item, hitting_mob: bool) -> u16 {
    if let Some(wear) = crate::weapons::wear(held, hitting_mob) {
        return wear;
    }
    if held == Item::SHEARS {
        return (!hitting_mob) as u16;
    }
    match (held.as_tool(), hitting_mob) {
        (Some((ToolKind::Sword, _)), false)
        | (Some((ToolKind::Pickaxe | ToolKind::Shovel | ToolKind::Axe, _)), true) => 2,
        (Some(_), _) => 1,
        (None, _) => 0,
    }
}

/// [`wear`] of a stack for breaking a block, `None` without a `tool`
/// component (`Item.mineBlock`).
pub fn block_wear(held: &Stack) -> Option<u16> {
    match held.own_tool() {
        Some(own) => own.map(|t| t.wear()),
        None => Some(wear(held.item, false)).filter(|&w| w > 0),
    }
}

/// Java's melee knockback and fire from the held weapon: extra knockback
/// levels and seconds of fire (fire aspect sets 4 s per level).
pub fn weapon_extras(held: Option<Stack>) -> (u8, f32) {
    let e = held.map_or(Enchants::NONE, |s| s.active_enchants());
    (e.level(Enchantment::Knockback), 4.0 * e.level(Enchantment::FireAspect) as f32)
}

/// Melee damage of a fully charged hit with `held`: the player's base 1 plus
/// the item's Java 26.3 attack-damage modifier and tool-material bonus.
pub fn attack_damage(held: Option<Item>) -> f32 {
    if let Some(damage) = held.and_then(crate::weapons::attack_damage) {
        return damage;
    }
    // v1.13 Track 1: a mod's tool has its own.
    if let Some(tool) = held.and_then(crate::mods::content::item_type).and_then(|t| t.def.tool.as_ref()) {
        return tool.damage;
    }
    let Some((kind, tier)) = held.and_then(Item::as_tool) else { return 1.0 };
    tool_attack_damage(kind, tier)
}

/// [`attack_damage`] of the game's own tool of a kind and tier.
pub(crate) fn tool_attack_damage(kind: ToolKind, tier: Tier) -> f32 {
    let bonus = match tier {
        Tier::Wood | Tier::Gold => 0.0,
        Tier::Stone | Tier::Copper => 1.0,
        Tier::Iron => 2.0,
        Tier::Diamond => 3.0,
        Tier::Netherite => 4.0,
    };
    let modifier = match kind {
        ToolKind::Sword => 3.0,
        ToolKind::Shovel => 1.5,
        ToolKind::Pickaxe => 1.0,
        ToolKind::Axe => match tier {
            Tier::Wood | Tier::Iron | Tier::Gold => 6.0,
            Tier::Stone | Tier::Copper => 7.0,
            Tier::Diamond | Tier::Netherite => 5.0,
        },
        ToolKind::Hoe => match tier {
            Tier::Wood | Tier::Gold => 0.0,
            Tier::Stone | Tier::Copper => -1.0,
            Tier::Iron => -2.0,
            Tier::Diamond => -3.0,
            Tier::Netherite => -4.0,
        },
    };
    1.0 + modifier + bonus
}

/// Attack speed attribute (fully charged attacks per second): the player's
/// base 4 plus the item's Java 26.3 attack-speed modifier.
pub fn attack_speed(held: Option<Item>) -> f64 {
    if let Some(speed) = held.and_then(crate::weapons::attack_speed) {
        return speed;
    }
    // v1.13 Track 1: a mod's tool has its own.
    if let Some(tool) = held.and_then(crate::mods::content::item_type).and_then(|t| t.def.tool.as_ref()) {
        return f64::from(tool.attack_speed);
    }
    let Some((kind, tier)) = held.and_then(Item::as_tool) else { return 4.0 };
    tool_attack_speed(kind, tier)
}

/// [`attack_speed`] of the game's own tool of a kind and tier.
pub(crate) fn tool_attack_speed(kind: ToolKind, tier: Tier) -> f64 {
    let modifier = match kind {
        ToolKind::Sword => -2.4,
        ToolKind::Shovel => -3.0,
        ToolKind::Pickaxe => -2.8,
        ToolKind::Axe => match tier {
            Tier::Wood | Tier::Stone | Tier::Copper => -3.2,
            Tier::Iron => -3.1,
            Tier::Gold | Tier::Diamond | Tier::Netherite => -3.0,
        },
        ToolKind::Hoe => match tier {
            Tier::Wood | Tier::Gold => -3.0,
            Tier::Stone | Tier::Copper => -2.0,
            Tier::Iron => -1.0,
            Tier::Diamond | Tier::Netherite => 0.0,
        },
    };
    // Java sums f32 modifiers into a double attribute.
    4.0 + f64::from(modifier as f32)
}

/// Attack speed with the player's effects: Haste and Mining Fatigue scale
/// the attribute, which Java keeps within `0..=1024`.
pub fn attack_speed_with(held: Option<Item>, effects: &crate::simulation::effects::Effects) -> f64 {
    (attack_speed(held) * effects.attack_speed_factor()).clamp(0.0, 1024.0)
}

/// Ticks for a full attack-strength charge with `held` (Java's
/// `getCurrentItemAttackStrengthDelay`, `1 / speed * 20` as a float).
pub fn attack_strength_delay(held: Option<Item>) -> f32 {
    (1.0 / attack_speed(held) * 20.0) as f32
}

/// [`attack_strength_delay`] under the player's effects (a zero attack
/// speed never finishes charging).
pub fn attack_strength_delay_with(held: Option<Item>, effects: &crate::simulation::effects::Effects) -> f32 {
    (1.0 / attack_speed_with(held, effects) * 20.0) as f32
}

/// Java's `minimum_attack_charge` item component: the charge an attack with
/// the item needs before the server accepts it at all
/// (`Player.cannotAttackWithItem`). In 26.3 only spears carry it (1.0).
pub fn minimum_attack_charge(held: Option<Item>) -> f32 {
    held.and_then(crate::weapons::minimum_attack_charge).unwrap_or(0.0)
}

/// Java's `Player.cannotAttackWithItem` arithmetic: a positive `minimum`
/// refuses the attack while `(ticker + lead) / delay` is still below it.
pub fn charge_refuses_attack(minimum: f32, ticker: u32, lead: u32, delay: f32) -> bool {
    minimum > 0.0 && ticker.saturating_add(lead) as f32 / delay < minimum
}

/// Experience a harvested block drops (Java's ore ranges; silk touch
/// skips it: see [`mined_xp`]).
pub fn ore_xp(block: Block, rng: &mut crate::entity::Rng) -> u32 {
    if let Some((_, _, natural)) = crate::world::creaking::heart(block) {
        return if natural { 20 + rng.next_int(5) } else { 0 };
    }
    if let Some(xp) = crate::world::cave_blocks::xp(block) {
        return xp;
    }
    let (lo, hi) = match block.as_stone_ore() {
        crate::world::gen5_blocks::NETHER_GOLD_ORE => (0, 1),
        Block::COAL_ORE => (0, 2),
        Block::DIAMOND_ORE | Block::EMERALD_ORE => (3, 7),
        Block::REDSTONE_ORE => (1, 5),
        Block::QUARTZ_ORE | Block::LAPIS_ORE => (2, 5),
        Block::SPAWNER => (15, 43),
        _ => return 0,
    };
    lo + ((rng.next_f32() * (hi - lo + 1) as f32) as u32).min(hi - lo)
}

/// Silk Touch suppresses XP only when it actually harvests the block
/// itself. Spawners cannot be collected, and still award XP with it.
pub fn mined_xp(block: Block, tool: Enchants, rng: &mut crate::entity::Rng) -> u32 {
    // CreakingHeartBlock.playerWillDestroy awards natural-heart XP even with Silk Touch.
    if crate::world::creaking::heart(block).is_some() {
        return ore_xp(block, rng);
    }
    if tool.has(Enchantment::SilkTouch) && silk_drop(block).is_some() { 0 } else { ore_xp(block, rng) }
}

/// Whether a block mined with silk touch drops itself (Java's
/// silk-touchable blocks among ours).
pub fn silk_drop(block: Block) -> Option<Item> {
    if let Some((nest, _, _)) = crate::world::bees::hive(block) {
        return Some(Item::from_block(if nest { crate::world::bees::NEST } else { crate::world::bees::HIVE }));
    }
    if let Some(item) =
        crate::world::utilities::silk_drop(block).or_else(|| crate::world::biome_plants::sheared_drop(block))
    {
        return Some(item);
    }
    if crate::world::cave_blocks::owns(block.0) {
        return crate::world::cave_blocks::silk_drop(block);
    }
    // v0.16 Track E: `blocks/infested_*` drop the host block.
    if let Some(item) = crate::world::infested::silk_drop(block) {
        return Some(item);
    }
    let b = if block.base() == Block::SNOWY_GRASS { Block::GRASS } else { block.base() };
    let silky = matches!(
        b,
        Block::STONE
            | Block::GRASS
            | Block::COAL_ORE
            | Block::IRON_ORE
            | Block::GOLD_ORE
            | Block::DIAMOND_ORE
            | Block::COPPER_ORE
            | Block::REDSTONE_ORE
            | Block::EMERALD_ORE
            | Block::QUARTZ_ORE
            | Block::LAPIS_ORE
            | crate::world::gen5_blocks::NETHER_GOLD_ORE
            | Block::GLASS
            | Block::GLASS_PANE
            | Block::GRAVEL
            | Block::GLOWSTONE
            | Block::ICE
            | crate::world::ice_blocks::BRITTLE_ICE
            | Block::BOOKSHELF
            | Block::CLAY
            | Block::MELON
            | Block::SNOW
            | Block::COBWEB
            | Block::DEEPSLATE
            | Block::GILDED_BLACKSTONE
    ) || b == crate::world::gadgets::PACKED_ICE
        || b.is_leaves()
        || b.is_deepslate_ore()
        || b.stained_glass_color().is_some()
        || b.stained_pane_color().is_some();
    if let Some(item) = crate::world::nether_biome_blocks::silk_drop(block) {
        return Some(item);
    }
    if let Some(item) = crate::world::wood::silk_drop(block) {
        return Some(item);
    }
    if let Some(item) = crate::world::overworld_blocks::silk_drop(block) {
        return Some(item);
    }
    (silky && Item::from(b).is_valid()).then(|| Item::from(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(kind: ToolKind, tier: Tier) -> Option<Item> {
        Some(Item::tool(kind, tier))
    }

    #[test]
    fn ores_need_the_right_pickaxe_tier() {
        assert!(can_harvest(Block::DIRT, None) && can_harvest(Block::LOG, None));
        assert!(!can_harvest(Block::STONE, None), "stone needs a pickaxe");
        assert!(!can_harvest(Block::STONE, tool(ToolKind::Shovel, Tier::Diamond)));
        assert!(can_harvest(Block::STONE, tool(ToolKind::Pickaxe, Tier::Wood)));
        assert!(!can_harvest(Block::IRON_ORE, tool(ToolKind::Pickaxe, Tier::Wood)));
        assert!(can_harvest(Block::IRON_ORE, tool(ToolKind::Pickaxe, Tier::Stone)));
        assert!(!can_harvest(Block::DIAMOND_ORE, tool(ToolKind::Pickaxe, Tier::Gold)), "gold is fast but weak");
        assert!(can_harvest(Block::DIAMOND_ORE, tool(ToolKind::Pickaxe, Tier::Iron)));
        assert!(!can_harvest(Block::OBSIDIAN, tool(ToolKind::Pickaxe, Tier::Iron)));
        assert!(can_harvest(Block::OBSIDIAN, tool(ToolKind::Pickaxe, Tier::Diamond)));
    }

    #[test]
    fn netherite_blocks_need_diamond_pickaxes_and_debris_gives_no_mining_xp() {
        for block in [Block::ANCIENT_DEBRIS, Block::NETHERITE_BLOCK] {
            for tier in [Tier::Wood, Tier::Stone, Tier::Iron, Tier::Gold] {
                assert!(!can_harvest(block, tool(ToolKind::Pickaxe, tier)));
            }
            assert!(!can_harvest(block, None));
            assert!(!can_harvest(block, tool(ToolKind::Axe, Tier::Diamond)));
            assert!(can_harvest(block, tool(ToolKind::Pickaxe, Tier::Diamond)));
            assert_eq!(block.drop(), Some(block.into()));
        }
        assert_eq!(break_time(Block::ANCIENT_DEBRIS, tool(ToolKind::Pickaxe, Tier::Diamond)), 5.625);
        // Netherite harvests everything diamond does, a little faster.
        let netherite = tool(ToolKind::Pickaxe, Tier::Netherite);
        for block in [Block::OBSIDIAN, Block::ANCIENT_DEBRIS, Block::NETHERITE_BLOCK, Block::DIAMOND_ORE] {
            assert!(can_harvest(block, netherite), "{block:?}");
        }
        assert_eq!(break_time(Block::OBSIDIAN, netherite), 50.0 * 1.5 / 9.0);
        assert_eq!(attack_damage(tool(ToolKind::Sword, Tier::Netherite)), 8.0);
        assert_eq!(attack_damage(tool(ToolKind::Shovel, Tier::Netherite)), 6.5);
        assert_eq!(attack_damage(tool(ToolKind::Pickaxe, Tier::Netherite)), 6.0);
        assert_eq!(attack_damage(tool(ToolKind::Axe, Tier::Netherite)), 10.0);
        assert_eq!(attack_damage(tool(ToolKind::Hoe, Tier::Netherite)), 1.0);
        assert_eq!(break_time(Block::NETHERITE_BLOCK, tool(ToolKind::Pickaxe, Tier::Diamond)), 9.375);
        let mut rng = crate::entity::Rng::new(17);
        assert_eq!(ore_xp(Block::ANCIENT_DEBRIS, &mut rng), 0);
    }

    #[test]
    fn better_tools_mine_faster() {
        // Minecraft's numbers: stone takes 7.5 s by hand, 1.125 s with a
        // wooden pickaxe, 0.56 stone, 0.375 iron, 0.28 diamond, 0.19 gold.
        let by_hand = break_time(Block::STONE, None);
        assert_eq!(by_hand, 7.5);
        let mut last = by_hand;
        for tier in [Tier::Wood, Tier::Stone, Tier::Iron, Tier::Diamond, Tier::Gold] {
            let t = break_time(Block::STONE, tool(ToolKind::Pickaxe, tier));
            assert!(t < last, "{tier:?}: {t} vs {last}");
            last = t;
        }
        // The wrong tool is no better than a hand.
        assert_eq!(break_time(Block::LOG, tool(ToolKind::Pickaxe, Tier::Diamond)), break_time(Block::LOG, None));
        assert!(break_time(Block::LOG, tool(ToolKind::Axe, Tier::Stone)) < break_time(Block::LOG, None));
        assert_eq!(break_time(Block::TORCH, None), 0.0);
        assert!(break_time(Block::BEDROCK, tool(ToolKind::Pickaxe, Tier::Diamond)).is_infinite());
    }

    #[test]
    fn silk_touch_keeps_spawner_xp_but_suppresses_ore_xp() {
        let silk = Enchants::NONE.with(Enchantment::SilkTouch, 1);
        let mut rng = crate::entity::Rng::new(1);
        assert_eq!(mined_xp(Block::DIAMOND_ORE, silk, &mut rng), 0);
        assert!((3..=7).contains(&mined_xp(Block::DIAMOND_ORE, Enchants::NONE, &mut rng)));
        assert!((15..=43).contains(&mined_xp(Block::SPAWNER, silk, &mut rng)));
    }

    #[test]
    fn efficiency_aqua_affinity_and_footing() {
        use crate::enchant::Enchantment;
        let pick = Item::tool(ToolKind::Pickaxe, Tier::Diamond);
        let dig = |enchants: Enchants, helmet: Enchants, eyes_in_water: bool, on_ground: bool| {
            let held = Some(Stack { enchants, ..Stack::new(pick, 1) });
            dig_time(Block::STONE, Digger { held, helmet, eyes_in_water, on_ground, attrs: None })
        };
        let none = Enchants::NONE;
        assert_eq!(dig(none, none, false, true), break_time(Block::STONE, Some(pick)));
        // Efficiency V adds 26 to a diamond pickaxe's 8.
        let eff = none.with(Enchantment::Efficiency, 5);
        assert!((dig(eff, none, false, true) - 1.5 * 1.5 / 34.0).abs() < 1e-6);
        let base = dig(none, none, false, true);
        assert!((dig(none, none, true, true) - base * 5.0).abs() < 1e-5, "underwater");
        assert!((dig(none, none, false, false) - base * 5.0).abs() < 1e-5, "airborne");
        let aqua = none.with(Enchantment::AquaAffinity, 1);
        assert!((dig(none, aqua, true, true) - base).abs() < 1e-6);
        // Efficiency doesn't help the wrong tool.
        let held = Some(Stack { enchants: eff, ..Stack::new(pick, 1) });
        let d = Digger { held, helmet: none, eyes_in_water: false, on_ground: true, attrs: None };
        assert_eq!(dig_time(Block::LOG, d), break_time(Block::LOG, None));
        assert_eq!(silk_drop(Block::DIAMOND_ORE), Some(Item::from(Block::DIAMOND_ORE)));
        assert_eq!(silk_drop(Block::SNOWY_GRASS), Some(Item::from(Block::GRASS)));
        assert_eq!(silk_drop(Block::DIRT), None);
    }

    #[test]
    fn weapons_and_wear() {
        assert_eq!(attack_damage(None), 1.0);
        assert_eq!(attack_damage(tool(ToolKind::Sword, Tier::Diamond)), 7.0);
        assert_eq!(attack_damage(tool(ToolKind::Sword, Tier::Wood)), 4.0);
        let sword = Item::tool(ToolKind::Sword, Tier::Iron);
        let pick = Item::tool(ToolKind::Pickaxe, Tier::Iron);
        assert_eq!((wear(sword, true), wear(sword, false)), (1, 2));
        assert_eq!((wear(pick, false), wear(pick, true)), (1, 2));
        assert_eq!(wear(Item::STICK, false), 0);
    }

    #[test]
    fn only_some_ores_give_experience() {
        let mut rng = crate::entity::Rng::new(1);
        let rolls: Vec<u32> = (0..500).map(|_| ore_xp(Block::DIAMOND_ORE, &mut rng)).collect();
        assert_eq!((rolls.iter().min(), rolls.iter().max()), (Some(&3), Some(&7)));
        assert!((0..100).all(|_| ore_xp(Block::COAL_ORE, &mut rng) <= 2));
        assert_eq!(ore_xp(Block::IRON_ORE, &mut rng) + ore_xp(Block::STONE, &mut rng), 0);
    }
}
