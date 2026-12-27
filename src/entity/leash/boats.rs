//! v1.0 Track 6: boats on leads. Java 26.3's `AbstractBoat` is
//! `Leashable`: a player leads one with a lead, ties it to a fence, and a
//! happy ghast tows it by four corners. Its lead runs the same tick as a
//! mob's (`Leashable.tickLeash`), with no walking toward the holder.
use super::{Body, Cue, Holder, Leash, elastic_pull};
use crate::entity::{Ctx, Entities, ItemEntity, MobWorld, PlayerId, flags::Flag, item::PICKUP_DELAY, targets::Key};
use crate::inventory::Stack;
use crate::item::Item;
use glam::{DVec3, IVec3};

impl Entities {
    /// A lead used on the boat under the crosshair (`Entity.interact`
    /// before `AbstractBoat.interact` boards it): the player leading it
    /// takes the lead off (dropped unless `infinite`). A new lead can
    /// replace a fence, mob or boat attachment. `Some(true)` uses the lead or shears,
    /// `Some(false)` acts without it, `None` leaves the boat to boarding.
    #[allow(clippy::too_many_arguments)]
    pub fn use_boat_leash(
        &mut self,
        eye: DVec3,
        dir: DVec3,
        reach: f64,
        player: PlayerId,
        held: Option<Item>,
        infinite: bool,
        sneaking: bool,
    ) -> Option<bool> {
        let mob = self.raycast(eye, dir, reach).map(|(i, _)| i);
        let Key::Cart(i) = self.mob_or_cart(eye, dir, reach, mob)? else { return None };
        self.use_boat_leash_at(i, player, held, infinite, sneaking)
    }

    pub(super) fn use_boat_leash_at(
        &mut self,
        i: usize,
        player: PlayerId,
        held: Option<Item>,
        infinite: bool,
        sneaking: bool,
    ) -> Option<bool> {
        self.minecarts[i].kind.boat()?;
        // R11b: `Entity.interact` first: a sneaking player ties the mobs and
        // boats they lead to this boat.
        if sneaking && self.tie_led_to_boat(i, player) {
            return Some(false);
        }
        let cart = &self.minecarts[i];
        let (at, silent) = (cart.pos, cart.map_data.has(Flag::Silent));
        let leash = cart.leash;
        if held == Some(Item::SHEARS) {
            let tied = self.cut_attached_leads(Leash::Boat(cart.id), self.boat_center(i));
            if leash.is_some() {
                self.drop_boat_leash(i, true);
            }
            if tied || leash.is_some() {
                self.snip_leads(at, Some(player));
                return Some(true);
            }
        }
        if let Some(Leash::Player(holder)) = leash {
            if holder != player {
                return None;
            }
            // v1.0 second gap round R15 (AUT-01b): `Entity.interact`'s
            // `entity_interact` at the boat, from the player.
            self.drop_boat_leash(i, !infinite);
            let source = crate::world::vibration::EventSource::player(player, sneaking);
            self.sculk.post(at, crate::world::vibration::GameEvent::EntityInteract, source, None);
            if !silent {
                self.lead_sound(Cue::Untied, at);
            }
            return Some(false);
        }
        if held != Some(Item::LEAD) {
            return None;
        }
        // LeashData.setLeashHolder clears an unresolved saved lookup
        // immediately. Only a resolved attachment drops a replaced lead.
        self.drop_boat_leash(i, true);
        self.minecarts[i].leash = Some(Leash::Player(player));
        if !silent {
            self.lead_sound(Cue::Tied, at);
        }
        Some(true)
    }

    /// R11b: `Entity.interact` with a sneaking player on boat `index`: the
    /// mobs and other boats they lead within the 32-block cube
    /// (`leashableInArea`) whose lead would reach (`canHaveALeashAttachedTo`:
    /// within its snap distance) are tied to the boat, with
    /// `LEAD_TIED`.
    pub fn tie_led_to_boat(&mut self, index: usize, player: PlayerId) -> bool {
        let Some(c) = self.minecarts.get(index).filter(|c| c.kind.boat().is_some()) else { return false };
        let (pos, silent) = (c.pos, c.map_data.has(Flag::Silent));
        if !self.bind_player_leads(player, Leash::Boat(c.id), self.boat_center(index)) {
            return false;
        }
        self.tied_to_entity(player, pos, silent);
        true
    }

    fn take_boat_leash(&mut self, index: usize) -> Option<DVec3> {
        let cart = &mut self.minecarts[index];
        cart.portal_leash = None;
        cart.leash_wait = 0;
        cart.leash_spin = 0.0;
        (cart.leash_pos, cart.rope) = Default::default();
        cart.leash.take().map(|_| cart.pos)
    }

    pub(in crate::entity) fn drop_boat_leash(&mut self, index: usize, drop: bool) {
        if let Some(pos) = self.take_boat_leash(index)
            && drop
            && self.entity_drops
        {
            self.scatter(Stack::new(Item::LEAD, 1), pos);
        }
    }

    /// Java 26.4.1 AbstractBoat.remove only drops an attached lead. A
    /// /damage removal can reach this again after releasing the contents.
    pub(in crate::entity) fn release_boat_leash(&mut self, index: usize) {
        if let Some(pos) = self.take_boat_leash(index) {
            self.spawn_boat_lead(pos);
        }
    }

    /// Both dropLeash on destruction and restoreLeashFromSave on timeout
    /// call spawnAtLocation directly, even with entity drops off.
    pub(in crate::entity) fn spawn_boat_lead(&mut self, pos: DVec3) {
        let vel = DVec3::new(self.rng.range(-2., 2.) as f64, 4., self.rng.range(-2., 2.) as f64);
        self.items.push(ItemEntity::new(Stack::new(Item::LEAD, 1), pos, vel, PICKUP_DELAY, &mut self.rng));
    }

    /// Boats `holder` leads within the 32-block cube around `at`.
    pub(super) fn boats_led_by(&self, holder: Leash, at: DVec3) -> Vec<usize> {
        (0..self.minecarts.len())
            .filter(|&i| {
                let c = &self.minecarts[i];
                c.leash == Some(holder) && c.kind.boat().is_some() && (c.pos - at).abs().max_element() <= super::AREA
            })
            .collect()
    }

    /// A boat's centre (its box is 1.375 wide and 0.5625 tall).
    pub(super) fn boat_center(&self, index: usize) -> DVec3 {
        let c = &self.minecarts[index];
        c.pos + DVec3::Y * (c.shape().height * 0.5)
    }

    /// `tickLeash` for boats: the lead drops when its holder is gone (or
    /// missing for 100 ticks) or past 12 blocks; beyond the elastic reach
    /// the spring pulls the boat (velocity in blocks a tick) and turns it.
    pub(crate) fn tick_boat_leashes<W: MobWorld + ?Sized>(&mut self, dt: f32, w: &W, ctx: &Ctx) {
        let ticks = f64::from(dt) * 20.0;
        for i in 0..self.minecarts.len() {
            let boat = &self.minecarts[i];
            if (boat.leash.is_none() && boat.portal_leash.is_none()) || !w.entity_ticking(boat.pos.floor().as_ivec3()) {
                continue;
            }
            if boat.leash.is_none() {
                self.restore_portal_boat_leash(i, ctx);
            }
            let Some(leash) = self.minecarts[i].leash else { continue };
            let holder: Holder = match self.leash_holder(leash, w, ctx) {
                Ok(h) => h,
                Err(gone) => {
                    let c = &mut self.minecarts[i];
                    // Keep the holder id while it can return, but draw neither
                    // the old endpoint nor a happy ghast's four cached ropes.
                    (c.leash_pos, c.rope) = Default::default();
                    c.leash_wait = c.leash_wait.saturating_add(1);
                    if gone || c.leash_wait > super::MISSING_HOLDER_TICKS {
                        self.drop_boat_leash(i, true);
                    }
                    continue;
                }
            };
            let center = self.boat_center(i);
            let c = &mut self.minecarts[i];
            c.leash_wait = 0;
            c.rope.moved(c.leash_pos, holder.rope);
            c.leash_pos = Some(holder.rope);
            if center.distance(holder.center()) > super::SNAP_DISTANCE {
                self.drop_boat_leash(i, true);
                // R11: `tickLeash`'s `LEAD_BREAK` at the holder.
                self.lead_sound(Cue::Break, holder.pos);
                continue;
            }
            let shape = c.shape();
            let body = Body {
                pos: c.pos,
                width: shape.half_width * 2.0,
                height: shape.height,
                yaw: f64::from(c.yaw) - std::f64::consts::FRAC_PI_2,
                movement: c.vel,
                quad: true,
                elastic: super::ELASTIC_DISTANCE,
            };
            if center.distance(holder.center()) > super::ELASTIC_DISTANCE - holder.width - body.width
                && let Some((pull, spin)) = elastic_pull(&body, &holder)
            {
                c.vel += pull * ticks;
                c.leash_spin += spin;
            }
            c.yaw -= c.leash_spin.to_radians() as f32;
            let in_liquid = w.block(c.pos.floor().as_ivec3()).is_some_and(|b| b.is_fluid());
            c.leash_spin *= if c.on_ground {
                f64::from(crate::player::friction(w.block(c.pos.floor().as_ivec3() - IVec3::Y)) * 0.91)
            } else if in_liquid {
                0.8
            } else {
                0.91
            };
        }
    }
}
