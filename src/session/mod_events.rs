//! v1.13 Track 5: what a player does and what happens to them, told to the
//! mods and asked of them. The host, a split-screen seat and a LAN guest are
//! all a [`PlayerSession`] on the machine that runs the world, so each event
//! has one place.
//!
//! A click is asked about in the order it goes through the game: the entity
//! under the crosshair or else the block, then the held item when neither
//! takes the click. A refusal ends the click, for both hands and for what
//! holding the button would start.

use glam::{DVec3, IVec3};
use serde_json::{Value, json};

use super::PlayerSession;
use crate::entity::dragon::Hit;
use crate::entity::targets::Key;
use crate::entity::{Entities, PlayerId};
use crate::inventory::{HOTBAR_SLOTS, Stack};
use crate::item::Item;
use crate::mods::events::{Event, block_json, level_name, place_json, pos_json};
use crate::mods::hurt::{Gate, Told};
use crate::mods::values::item_json;
use crate::simulation::damage::Cause;
use crate::world::World;
use crate::world::block::Block;

/// What an action answers when a mod refused it.
pub const REFUSED: &str = "a mod refused it";

/// How long a refused click keeps the held button from starting a use, in
/// ticks: until the button's own repeat asks again.
const REFUSED_TICKS: u64 = 4;

/// What the mods said of the current click.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Clicks {
    /// The tick in which the click's target was asked about.
    asked: Option<u64>,
    /// The tick in which a mod refused the click.
    refused: Option<u64>,
    /// An item use a mod let through that hasn't started yet: food, which
    /// is eaten from the next tick on, or a shield.
    passed: Option<(u64, bool, Item)>,
    /// The off-hand's item is in the main hand for its use.
    pub off: bool,
    /// The current use missed an occluding interaction. Don't pick
    /// the block behind it again during this item's use.
    pub missed: bool,
}

/// What an attack is about to hit.
pub(crate) enum Struck {
    Entity(Key),
    /// One that has no UUID.
    Nameless(&'static str, DVec3),
}

/// A click with an item that neither an entity nor a block took.
#[derive(Clone, Copy)]
pub(super) struct ItemClick {
    stack: Stack,
    on: Option<IVec3>,
}

fn hand_name(off: bool) -> &'static str {
    if off { "off" } else { "main" }
}

fn face_name(normal: IVec3) -> &'static str {
    match normal.to_array() {
        [0, -1, 0] => "down",
        [0, 0, -1] => "north",
        [0, 0, 1] => "south",
        [-1, 0, 0] => "west",
        [1, 0, 0] => "east",
        _ => "up",
    }
}

fn is_heard(s: &PlayerSession, event: Event) -> bool {
    s.mods.wants(event) || s.mods.wants_before(event)
}

/// `fields` with who did it and where they are.
fn done_by(s: &PlayerSession, mut fields: Value) -> Value {
    fields["player"] = s.mods.player_json(s.id);
    fields["level"] = s.mods.level_of(s.id).into();
    if fields.get("pos").is_none() {
        fields["pos"] = place_json(s.player.pos);
    }
    fields
}

/// Being hurt and dying.
impl PlayerSession {
    /// Says what is about to hurt the player, for a shield that stops it
    /// before `Vitals::hurt` hears of it. Costs one check without mods.
    #[inline]
    pub fn expect_hit(&mut self, cause: Cause) {
        self.hands.hit_kind = Some(cause.kind);
        if self.mods.wants_hurt() {
            self.expect_hit_now(cause);
        } else if self.vitals.gate.is_some() {
            self.vitals.gate = None;
        }
    }

    fn expect_hit_now(&mut self, cause: Cause) {
        let Some(who) = self.mods.player(self.id) else { return };
        let pos = self.player.pos;
        match &mut self.vitals.gate {
            Some(g) => g.move_player(&self.mods, who, pos),
            none => *none = Some(Box::new(Gate::of_player(&self.mods, who, pos))),
        }
        if let Some(g) = &mut self.vitals.gate {
            g.expected = Some(cause.into());
        }
    }

    /// `player.died`, and `entity.died` as for every other entity.
    pub(super) fn tell_death(&self) {
        if !(self.mods.wants(Event::PlayerDied) || self.mods.wants(Event::EntityDied)) {
            return;
        }
        let Some(who) = self.mods.player(self.id) else { return };
        let cause = self.vitals.killed_by().map_or("generic", |k| k.id());
        let killer = self.vitals.slain_by;
        let level = who.level;
        self.mods.post(Event::PlayerDied, || {
            json!({
                "level": level_name(level),
                "pos": place_json(self.player.pos),
                "player": who.uuid,
                "name": who.name,
                "cause": format!("minecraft:{cause}"),
                "killer": self.mods.owner_json(level, killer),
            })
        });
        let victim = Gate::of_player(&self.mods, who, self.player.pos).player();
        self.mods.post(Event::EntityDied, || {
            crate::entity::mod_events::died_fields(&self.mods, level, victim, Told::new(cause, killer), killer)
        });
    }
}

/// Clicks with the use button.
impl PlayerSession {
    /// The entity under the crosshair within reach, in front of the block.
    fn entity_in_sight(&self, slot: usize, world: &World, entities: &Entities) -> Option<Key> {
        if let Some(i) = self.interaction_target_with(world, entities, slot) {
            return Some(Key::Display(i));
        }
        let (eye, dir) = (self.player.eye(), self.player.forward().as_dvec3());
        let along = |(min, max): (DVec3, DVec3)| crate::physics::ray_aabb(eye, dir, min, max);
        let block =
            self.block_target_with(world, slot).and_then(|(b, _)| along((b.as_dvec3(), b.as_dvec3() + DVec3::ONE)));
        let reach = block.map_or(self.entity_reach(), |d| d.min(self.entity_reach()));
        let mob = entities.raycast(eye, dir, reach).map(|(i, t)| (Key::Mob(i), t));
        let cart_reach = crate::entity::minecart::interaction_reach(world, eye, dir, reach);
        let cart = entities
            .cart_ray(eye, dir, cart_reach)
            .and_then(|i| Some((Key::Cart(i), along(entities.minecarts[i].aabb()).or(block)?)));
        let decor = entities.decor_ray(eye, dir, reach).map(|(i, t)| (Key::Decor(i), t));
        mob.into_iter().chain(cart).chain(decor).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(key, _)| key)
    }

    /// A press of the use button, before anything answers it: tells the mods
    /// what was clicked, and returns whether one refuses the click. With
    /// `spare_block` only an entity can be clicked.
    /// [`PlayerSession::use_held`] does it itself for a click nobody has
    /// asked about.
    #[inline]
    pub fn click_refused(&mut self, slot: usize, world: &World, entities: &mut Entities, spare_block: bool) -> bool {
        self.mods.is_on() && self.ask_click(slot, world, entities, spare_block)
    }

    fn ask_click(&mut self, slot: usize, world: &World, entities: &mut Entities, spare_block: bool) -> bool {
        self.clicks = Clicks { asked: Some(self.mods.tick()), ..Default::default() };
        let (on_entity, on_block) = (is_heard(self, Event::EntityUsed), is_heard(self, Event::BlockUsed));
        let able = self.mode.can_interact()
            && !self.vitals.is_dead()
            && self.sleeping.is_none()
            && !self.player.hands_busy
            && slot < HOTBAR_SLOTS;
        if !able
            || !(on_entity || on_block)
            || self.interaction_pick(world, entities, slot) == super::interact::InteractionPick::Blocked
        {
            return false;
        }
        entities.rider_pick = self.player.vehicle;
        let entity = self.entity_in_sight(slot, world, entities);
        entities.rider_pick = None;
        // The hand that holds something: a click is one event, whichever
        // hand answers it in the end.
        let main = self.inventory.get(slot);
        let off = main.is_none() && self.inventory.offhand.is_some();
        let item = if off { self.inventory.offhand } else { main };
        let mut fields = json!({
            "item": item_json(item.as_ref()),
            "hand": hand_name(off),
            "sneaking": self.player.sneaking,
        });
        let event = if let Some(key) = entity {
            let Some(at) = entities.target_placement(key).filter(|_| on_entity) else { return false };
            if !world.border.contains_block(at.pos.floor().as_ivec3()) {
                return false;
            }
            (fields["entity"], fields["type"]) = entities.entity_json(key);
            fields["pos"] = place_json(at.pos);
            Event::EntityUsed
        } else {
            let target = self
                .block_target_with(world, slot)
                .filter(|&(p, _)| on_block && !spare_block && world.border.contains_block(p));
            let Some((cell, normal)) = target else { return false };
            let Some(block) = world.get_block(cell) else { return false };
            fields["block"] = block_json(block);
            fields["face"] = face_name(normal).into();
            fields["pos"] = pos_json(cell);
            Event::BlockUsed
        };
        let fields = done_by(self, fields);
        if self.mods.ask(event, || fields.clone()) {
            self.clicks.refused = self.clicks.asked;
            return true;
        }
        self.mods.post(event, || fields);
        false
    }

    /// Whether this use still has to ask about its target: true unless
    /// [`PlayerSession::click_refused`] just did.
    pub(super) fn click_is_new(&mut self) -> bool {
        self.mods.is_on() && self.clicks.asked.take() != Some(self.mods.tick())
    }

    /// Whether a mod refused this click a moment ago.
    #[inline]
    pub(super) fn use_is_refused(&self) -> bool {
        self.clicks.refused.is_some_and(|t| self.mods.tick() < t + REFUSED_TICKS)
    }

    /// Lets go of the use button.
    pub fn end_click(&mut self) {
        let off = self.clicks.off;
        self.clicks = Clicks { off, ..Default::default() };
    }

    fn item_fields(&self, stack: Stack, off: bool, on: Option<IVec3>) -> Value {
        done_by(
            self,
            json!({
                "item": item_json(Some(&stack)),
                "hand": hand_name(off),
                "on": on.map(pos_json),
                "sneaking": self.player.sneaking,
            }),
        )
    }

    /// Whether a mod refuses the use of `stack`, which is about to start. An
    /// item asked about by the click that starts it isn't asked about again.
    pub(super) fn refuses_item(&mut self, stack: Option<Stack>, off: bool, on: Option<IVec3>) -> bool {
        if self.use_is_refused() {
            return true;
        }
        let Some(stack) = stack.filter(|_| self.mods.wants_before(Event::ItemUsed)) else { return false };
        let tick = self.mods.tick();
        if let Some((at, hand, item)) = self.clicks.passed.take()
            && tick <= at + 1
            && (hand, item) == (off, stack.item)
        {
            return false;
        }
        if self.mods.ask(Event::ItemUsed, || self.item_fields(stack, off, on)) {
            self.clicks.refused = Some(tick);
            return true;
        }
        self.clicks.passed = Some((tick, off, stack.item));
        false
    }

    /// `item.used`: `acted` says whether the game did something with it.
    pub(super) fn tell_item_used(&self, stack: Option<Stack>, off: bool, on: Option<IVec3>, acted: bool) {
        let Some(stack) = stack else { return };
        self.mods.post(Event::ItemUsed, || {
            let mut fields = self.item_fields(stack, off, on);
            fields["acted"] = acted.into();
            fields
        });
    }

    /// The click with the item in `slot`, once no entity took it and unless
    /// the block will. `Err` when a mod refuses it.
    pub(super) fn click_item(
        &mut self,
        slot: usize,
        world: &World,
        sneaking: bool,
    ) -> Result<Option<ItemClick>, &'static str> {
        let stack = self.inventory.get(slot);
        // Drawing, charging and shooting start with a press of the button,
        // which asks in [`PlayerSession::start_draw`]. The button does nothing
        // more with such an item while it stays down.
        let by_press = || stack.is_some_and(|s| s.item == Item::CHARGED_CROSSBOW) || self.can_draw(slot, world);
        if !is_heard(self, Event::ItemUsed) || self.block_takes_use(slot, world, sneaking) || by_press() {
            return if self.use_is_refused() { Err(REFUSED) } else { Ok(None) };
        }
        let Some(stack) = stack else { return Ok(None) };
        let on = self.block_target_with(world, slot).map(|(p, _)| p);
        if self.refuses_item(Some(stack), self.clicks.off, on) {
            return Err(REFUSED);
        }
        Ok(Some(ItemClick { stack, on }))
    }

    /// What came of [`PlayerSession::click_item`]. Food, a bow and the like
    /// are told of once they are used, not when the button goes down.
    pub(super) fn tell_item_click(&self, click: Option<ItemClick>, acted: bool) {
        if let Some(c) = click.filter(|c| {
            acted || !super::hands::claims_use(&c.stack, crate::content::consumption::meal(&c.stack).is_some())
        }) {
            self.tell_item_used(Some(c.stack), self.clicks.off, c.on, acted);
        }
    }
}

/// Blocks, attacks and items.
impl PlayerSession {
    fn block_fields(&self, cell: IVec3, block: Block) -> Value {
        done_by(self, json!({"pos": pos_json(cell), "block": block_json(block)}))
    }

    fn broken_fields(&self, cell: IVec3, block: Block, tool: Option<Stack>) -> Value {
        let mut fields = self.block_fields(cell, block);
        fields["tool"] = item_json(tool.as_ref());
        fields
    }

    pub(super) fn refuses_break(&self, cell: IVec3, block: Block, tool: Option<Stack>) -> bool {
        self.mods.ask(Event::BlockBroken, || self.broken_fields(cell, block, tool))
    }

    pub(super) fn tell_broken(&self, cell: IVec3, block: Block, tool: Option<Stack>) {
        self.mods.post(Event::BlockBroken, || self.broken_fields(cell, block, tool));
    }

    fn placed_fields(&self, cell: IVec3, block: Block, item: Stack) -> Value {
        let mut fields = self.block_fields(cell, block);
        fields["item"] = item_json(Some(&item));
        fields
    }

    /// Whether a mod refuses the block about to be placed. That ends the
    /// click.
    pub(super) fn refuses_place(&mut self, cell: IVec3, block: Block, item: Stack) -> bool {
        let refused = self.mods.ask(Event::BlockPlaced, || self.placed_fields(cell, block, item));
        if refused {
            self.clicks.refused = Some(self.mods.tick());
        }
        refused
    }

    pub(super) fn tell_placed(&self, cell: IVec3, block: Block, item: Stack) {
        self.mods.post(Event::BlockPlaced, || self.placed_fields(cell, block, item));
    }

    /// Asks about an attack that is about to land on `struck`, and tells of
    /// it if no mod refuses.
    pub(crate) fn attack_refused(&self, entities: &mut Entities, struck: Struck, slot: usize) -> bool {
        if !is_heard(self, Event::PlayerAttack) {
            return false;
        }
        let (entity, kind, pos) = match struck {
            Struck::Entity(key) => {
                let Some(at) = entities.target_placement(key) else { return false };
                let (uuid, kind) = entities.entity_json(key);
                (uuid, kind, at.pos)
            }
            Struck::Nameless(kind, pos) => (Value::Null, format!("minecraft:{kind}").into(), pos),
        };
        self.refuses_attack(entity, kind, pos, slot)
    }

    /// The same for an attack on another player, whom only the game sees.
    pub fn attack_on_player_refused(&self, target: PlayerId, pos: DVec3, slot: usize) -> bool {
        is_heard(self, Event::PlayerAttack)
            && self.refuses_attack(self.mods.player_json(target), "minecraft:player".into(), pos, slot)
    }

    fn refuses_attack(&self, entity: Value, kind: Value, pos: DVec3, slot: usize) -> bool {
        let fields = done_by(
            self,
            json!({
                "pos": place_json(pos),
                "entity": entity,
                "type": kind,
                "item": item_json(self.inventory.get(slot).as_ref()),
            }),
        );
        if self.mods.ask(Event::PlayerAttack, || fields.clone()) {
            return true;
        }
        self.mods.post(Event::PlayerAttack, || fields);
        false
    }

    /// Whether a mod refuses that the player drops `stack`. Asked before it
    /// leaves the place it is in.
    pub fn refuses_drop(&self, stack: Stack) -> bool {
        self.mods.ask(Event::ItemDropped, || done_by(self, json!({"item": item_json(Some(&stack))})))
    }

    pub(super) fn tell_dropped(&self, stack: Stack) {
        self.mods.post(Event::ItemDropped, || done_by(self, json!({"item": item_json(Some(&stack))})));
    }

    pub(super) fn tell_crafted(&self, item: Item, count: u32) {
        self.mods.post(Event::ItemCrafted, || {
            let mut stack = item_json(Some(&Stack::new(item, 1)));
            stack["count"] = count.into();
            done_by(self, json!({"item": stack}))
        });
    }
}

/// What a player's attack on something of the End fight hits.
pub(super) fn struck_in_fight(entities: &Entities, hit: Hit, at: DVec3) -> Struck {
    match hit {
        Hit::Dragon(_) => Struck::Entity(Key::Dragon),
        Hit::Crystal(id) => match entities.crystals.list.iter().position(|c| c.id == id) {
            Some(i) => Struck::Entity(Key::Crystal(i)),
            None => Struck::Nameless("end_crystal", at),
        },
        Hit::Wild(..) => Struck::Nameless("ender_dragon", at),
    }
}
