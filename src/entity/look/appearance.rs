//! Render inputs that can change between full LAN looks. Each pose is
//! self-contained, including after a dropped look or a change of level.
use super::small;
use crate::enchant::Enchants;
use crate::entity::{
    Mob, MobKind, aquatic::variant, copper_golem, equipment::Slot, leash::hold, mob::Ai, mounts, nautilus,
    nether::Weapon,
};
use crate::inventory::{Lodestone, Stack, components};
use crate::item::Item;
use crate::potion::Potion;
use crate::world::block::{Block, STATE_CAPACITY};
use serde_json::{Value, json};

#[cfg(test)]
mod tests;

/// A piglin can pick up an arbitrary stack (including through a pack's
/// piglin_loved tag). Keep the item, wear, foil, tint and trim, never the
/// contents, name, lore, destination or other variable-size components.
/// A single plain item only needs its id. The extended form has seven
/// fixed or enumerated fields, independent of the size of the saved stack.
fn hand(stack: Stack) -> Value {
    if stack.count == 1
        && stack.damage == 0
        && stack.enchants.is_empty()
        && stack.entity_data == 0
        && stack.trim.is_none()
        && stack.lodestone.is_none()
    {
        return json!(stack.item.0);
    }
    json!([
        stack.item.0,
        stack.count,
        stack.damage,
        stack.enchants.to_hex(),
        stack.entity_data,
        stack.trim.map(components::Trim::to_field),
        stack.lodestone.is_some()
    ])
}

fn read_hand(v: &Value) -> Option<Stack> {
    let item = |v: &Value| {
        let item = Item(u16::try_from(v.as_u64()?).ok()?);
        item.is_valid().then_some(item)
    };
    if !v.is_array() {
        return Some(Stack::new(item(v)?, 1));
    }
    let [id, count, damage, enchants, data, trim, lodestone] = v.as_array()?.as_slice() else { return None };
    let item = item(id)?;
    let count = small(count).filter(|&n| n > 0 && n <= item.max_stack())?;
    let mut stack = Stack::new(item, count);
    stack.damage = u16::try_from(damage.as_u64()?).ok()?;
    stack.enchants = Enchants::from_hex(enchants.as_str().filter(|s| s.len() <= 32)?)?;
    stack.entity_data = u32::try_from(data.as_u64()?).ok()?;
    if !trim.is_null() {
        stack.trim = Some(components::Trim::from_field(trim.as_str().filter(|s| s.len() <= 32)?)?);
    }
    stack.lodestone = lodestone.as_bool()?.then_some(Lodestone { target: None });
    Some(stack)
}

/// The body layer is an item id plus, for leather alone, its exact RGB.
/// A missing dye is distinct from black. Storage slots never travel here.
fn body(kind: MobKind, v: &Value) -> Option<Stack> {
    let item = Item(u16::try_from(v["armor"].as_u64()?).ok()?);
    let fits = match kind {
        MobKind::Horse | MobKind::SkeletonHorse | MobKind::ZombieHorse => {
            matches!(item.body_armor(), Some((crate::equipment::BodyArmor::Horse, _)))
        }
        MobKind::Llama | MobKind::TraderLlama => mounts::is_carpet(item),
        MobKind::HappyGhast => crate::content::harness::colour(item).is_some(),
        k if nautilus::is_nautilus(k) => nautilus::wears(item),
        _ => false,
    };
    if !fits {
        return None;
    }
    let stack = Stack::new(item, 1);
    if item == Item::LEATHER_HORSE_ARMOR
        && let Some([r, g, b]) = v["dye"].as_array().map(Vec::as_slice)
        && let (Some(r), Some(g), Some(b)) = (small(r), small(g), small(b))
    {
        return Some(components::with_dyed_color(stack, Some([r, g, b])));
    }
    Some(stack)
}

fn fraction(v: &Value) -> f32 {
    v.as_f64().map_or(0.0, |n| n.clamp(0.0, 1.0) as f32)
}

/// v1.14 Track 12: what the textured land and air mobs show that the look
/// didn't carry, each key only for its own kind and only while it shows.
impl Mob {
    fn write_land_air(&self, v: &mut Value) {
        let a = self.animal.as_deref();
        match self.kind {
            // `Parrot.partyParrot`, by a jukebox the guest doesn't simulate.
            MobKind::Parrot if a.is_some_and(|a| a.dancing) => v["dancing"] = json!(true),
            // `Goat.lowerHeadTick`, as a fraction of its 20 ticks.
            MobKind::Goat => {
                if let Some(a) = a.filter(|a| a.ramming > 0.0) {
                    v["lower"] = json!(a.ramming);
                }
            }
            // What it holds to its mouth (`PandaHoldsItemLayer`).
            MobKind::Panda => {
                if let Some(stack) = a.and_then(|a| a.mouth) {
                    v["snack"] = hand(stack);
                }
            }
            MobKind::HappyGhast if self.happy_ghast.as_ref().is_some_and(|h| h.ropes) => v["ropes"] = json!(true),
            _ => {}
        }
    }

    fn apply_land_air(&mut self, v: &Value) {
        if let Some(h) = &mut self.happy_ghast {
            h.ropes = v["ropes"] == true;
        }
        let kind = self.kind;
        let Some(a) = &mut self.animal else { return };
        match kind {
            MobKind::Parrot => a.dancing = v["dancing"] == true,
            MobKind::Goat => a.ramming = fraction(&v["lower"]),
            MobKind::Panda => a.mouth = read_hand(&v["snack"]),
            _ => {}
        }
    }
}

impl Mob {
    pub(super) fn piglin_hands(&self) -> bool {
        matches!(self.kind, MobKind::Piglin | MobKind::PiglinBrute | MobKind::ZombifiedPiglin)
    }

    /// Whether its model shows `Mob.isAggressive`: raised arms, an aimed
    /// bow or an enderman's open jaw.
    fn shows_fight(&self) -> bool {
        self.piglin_hands()
            || self.kind.is_zombie()
            || self.kind.is_bow_skeleton()
            || matches!(self.kind, MobKind::Enderman | MobKind::WitherSkeleton)
    }

    pub(super) fn write_appearance(&self, v: &mut Value) {
        self.flags.with_local_sounds().write(v);
        if self.attack_anim > 0.0 {
            v["attack"] = json!(self.attack_anim);
        }
        if self.swing.anim > 0.0 {
            v["swing"] = json!(self.swing.anim);
        }
        if self.charged {
            v["charged"] = json!(true);
        }
        if self.in_water {
            v["water"] = json!(true);
        }
        variant::write_pose(self, v);
        hold::write_lead(self, v);
        // Match the two bytes model::build uses. The guest's newly created
        // mobs otherwise stay at full sky and zero block light underground.
        let light = [self.sky_light, self.block_light].map(|l| (l.clamp(0.0, 1.0) * 255.0) as u8);
        if light != [255, 0] {
            v["light"] = json!(light);
        }
        if let Some(s) = &self.mount {
            if s.variant != 0 || s.marking != 0 {
                v["coat"] = json!([s.variant, s.marking]);
            }
            if s.chest {
                v["chest"] = json!(true);
            }
            if s.saddled() {
                v["saddle"] = json!(true);
            }
            if s.ridden() {
                v["ridden"] = json!(true);
            }
            if let Some(stack) = s.slots[1] {
                v["armor"] = json!(stack.item.0);
                if stack.item == Item::LEATHER_HORSE_ARMOR
                    && let Some(rgb) = components::dyed_color(&stack)
                {
                    v["dye"] = json!(rgb);
                }
            }
            if s.jump_charge > 0.0 {
                v["jump"] = json!(s.jump_charge);
            }
            if mounts::rears(self.kind) {
                for (key, old, now) in [
                    ("stand", s.stand_anim_o, s.stand_anim),
                    ("eat", s.eat_anim_o, s.eat_anim),
                    ("mouth", s.mouth_anim_o, s.mouth_anim),
                ] {
                    if old != 0.0 || now != 0.0 {
                        v[key] = json!([old, now]);
                    }
                }
            }
        }
        if let Some(n) = &self.nether {
            if self.kind == MobKind::Strider && n.cold {
                v["cold"] = json!(true);
            }
            if matches!(self.kind, MobKind::Piglin | MobKind::PiglinBrute | MobKind::Hoglin) && n.zombify > 0.0 {
                v["converting"] = json!(true);
            }
            if self.kind == MobKind::Piglin {
                if n.dancing {
                    v["dancing"] = json!(true);
                }
                if let Some(gold) = n.offhand {
                    v["admired"] = hand(gold);
                }
            }
        }
        self.write_land_air(v);
        self.write_acts(v);
        if self.piglin_hands() {
            if let Some(stack) = self.main_hand() {
                v["main"] = hand(stack);
            }
            if self.kind == MobKind::ZombifiedPiglin
                && let Some(w) = self.held
            {
                v["held"] = json!(w.name());
            }
            if self.spear_use.is_some() {
                v["spear"] = json!(true);
            }
            if let Some(draw) = self.crossbow_draw() {
                v["draw"] = json!(draw);
            }
        }
        if self.shows_fight() && self.ai == Ai::Chase {
            v["fight"] = json!(true);
        }
        // v1.14 Track 10: poses shorter than the gap between full looks: an
        // illager's arms, a ravager's bite and roar, a copper golem's reach
        // and spin, and the witch's potion.
        if let Some(s) = &self.illager {
            v["illager"] = s.look();
        }
        if let Some(s) = &self.copper_golem {
            v["golem"] = json!([s.pose, s.interaction_ticks, s.spin_ticks]);
        }
        if let Some(potion) = self.witch_potion() {
            v["drink"] = json!(potion.info().id);
        }
        if self.kind == MobKind::Enderman
            && let Some(block) = self.carried_block
        {
            v["carried"] = json!(block.0);
        }
        self.write_monster_appearance(v);
    }

    pub(super) fn apply_appearance(&mut self, v: &Value) {
        self.flags = crate::entity::flags::Flags::read(v);
        self.attack_anim = fraction(&v["attack"]);
        self.swing.anim = fraction(&v["swing"]);
        self.charged = v["charged"] == true;
        self.in_water = v["water"] == true;
        variant::apply_pose(self, v);
        hold::apply_lead(self, v);
        self.sky_light = f32::from(small(&v["light"][0]).unwrap_or(255)) / 255.0;
        self.block_light = f32::from(small(&v["light"][1]).unwrap_or(0)) / 255.0;
        if let Some(s) = &mut self.mount {
            s.variant = small(&v["coat"][0]).unwrap_or(0).min(6);
            s.marking = small(&v["coat"][1]).unwrap_or(0).min(4);
            s.chest = v["chest"] == true && mounts::chested(self.kind);
            s.replica_ridden = v["ridden"] == true;
            s.slots[0] = (v["saddle"] == true).then(|| Stack::new(Item::SADDLE, 1));
            s.slots[1] = body(self.kind, v);
            s.jump_charge = fraction(&v["jump"]);
            if mounts::rears(self.kind) {
                let pair = |k: &str| (fraction(&v[k][0]), fraction(&v[k][1]));
                (s.stand_anim_o, s.stand_anim) = pair("stand");
                (s.eat_anim_o, s.eat_anim) = pair("eat");
                (s.mouth_anim_o, s.mouth_anim) = pair("mouth");
                s.eating = s.eat_anim > 0.0;
            }
        }
        if let Some(n) = &mut self.nether {
            n.cold = self.kind == MobKind::Strider && v["cold"] == true;
            // The renderer only reads whether the timer is running. No
            // conversion or barter is simulated on the replica.
            n.zombify = if matches!(self.kind, MobKind::Piglin | MobKind::PiglinBrute | MobKind::Hoglin)
                && v["converting"] == true
            {
                crate::entity::motion::TICK
            } else {
                0.0
            };
            if self.kind == MobKind::Piglin {
                n.offhand = read_hand(&v["admired"]);
                n.dancing = v["dancing"] == true;
            }
        }
        self.apply_land_air(v);
        self.apply_acts(v);
        if self.piglin_hands() {
            // The actual main hand determines the weapon class, including
            // picked-up swords and axes classified as Weapon::Other.
            let main = read_hand(&v["main"]);
            if main != self.main_hand() {
                self.equipment.set(Slot::MainHand, main);
            }
            if self.kind == MobKind::ZombifiedPiglin {
                self.held = v["held"].as_str().map(|name| match name {
                    "other" => Weapon::Other,
                    _ => Weapon::from_name(name),
                });
            }
            self.spear_use = (v["spear"] == true).then(Default::default);
            self.set_crossbow_draw(v["draw"].as_f64().map(|t| t as f32));
        }
        if self.shows_fight() {
            self.ai = if v["fight"] == true { Ai::Chase } else { Ai::Idle };
        }
        // Both always travel, so a host without them leaves the periodic
        // look's own poses standing.
        if let Some(s) = self.illager.as_mut().filter(|_| v["illager"].is_array()) {
            s.apply_look(&v["illager"]);
        }
        if let Some(s) = self.copper_golem.as_mut().filter(|_| v["golem"].is_array()) {
            let at = |i: usize, most: u8| small(&v["golem"][i]).unwrap_or(0).min(most);
            (s.pose, s.interaction_ticks, s.spin_ticks) = (at(0, 4), at(1, 60), at(2, copper_golem::SPIN_TICKS));
        }
        if self.kind == MobKind::Witch {
            self.show_witch_potion(v["drink"].as_str().and_then(Potion::from_id));
        }
        if self.kind == MobKind::Enderman {
            self.carried_block = v["carried"]
                .as_u64()
                .filter(|&id| id > 0 && id < STATE_CAPACITY as u64)
                .map(|id| Block(id as u16))
                .filter(|b| b.name() != "unknown");
        }
        self.apply_monster_appearance(v);
    }
}
