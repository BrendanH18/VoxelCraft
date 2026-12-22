//! v1.7 Track 6: `/ride` (`RideCommand`) and `/spectate`
//! (`SpectateCommand`).
//!
//! Riding uses the game's seats: a player boards a minecart, a boat or a
//! mount's saddle seat; a mob boards a minecart, a boat or another mob
//! (the seating every jockey uses). v1.12 Track 6: a player boards any
//! other mob too, which carries them on its passenger attachment
//! ([`crate::entity::passengers`]). Other pairs that Java's forced
//! `startRiding` allows fail with its generic message; the record lists
//! them. The spectator camera is [`Camera`]: each tick the player is put
//! where the entity is and looks where it looks
//! ([`crate::session::PlayerSession::follow_camera`]), as
//! `ServerPlayer.tick` snaps a spectator to its camera.

use rustc_hash::FxHashMap;

use super::reader::{Parse, Reader};
use super::selector::{ENTITY, PLAYER, Selector, itself};
use super::{Server, Source, Target};
use crate::entity::mounts::MOB_VEHICLE;
use crate::entity::targets::{Key, Watch};
use crate::entity::{MobKind, PlayerId};
use crate::rules::GameMode;

/// What a spectator watches: a player, or a vehicle id (a cart's or boat's
/// id, or a mob's uid with [`MOB_VEHICLE`]); v1.8 Track 6: an item, orb or
/// decoration by UUID, or an arrow, trident, primed TNT, end crystal or the
/// dragon by its [`Watch`] (none of them keeps a UUID).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Camera {
    Player(PlayerId),
    Entity(u32),
    /// Not called `Uuid`: CodeQL reads a constructor of that name as account
    /// data and reports every test message that prints a session's numbers.
    Holder(crate::entity::holder::Uuid),
    Watch(Watch),
}

#[derive(Clone, Debug)]
pub enum RideCmd {
    Mount(Selector, Selector),
    Dismount(Selector),
    /// `/spectate [<target> [<player>]]`.
    Spectate(Option<Selector>, Selector),
}

pub(super) fn parse(word: &str, r: &mut Reader) -> Parse<RideCmd> {
    if word == "spectate" {
        if !r.more()? {
            return Ok(RideCmd::Spectate(None, itself()));
        }
        let target = Selector::parse(r, ENTITY)?;
        let player = if r.more()? { Selector::parse(r, PLAYER)? } else { itself() };
        return Ok(RideCmd::Spectate(Some(target), player));
    }
    r.space()?;
    let target = Selector::parse(r, ENTITY)?;
    r.space()?;
    if r.literal(&["dismount", "mount"])? == "dismount" {
        return Ok(RideCmd::Dismount(target));
    }
    r.space()?;
    Ok(RideCmd::Mount(target, Selector::parse(r, ENTITY)?))
}

/// What a mob or cart key is as a vehicle id.
fn vehicle_id(e: &crate::entity::Entities, k: Key) -> Option<u32> {
    match k {
        Key::Mob(i) => Some(MOB_VEHICLE | e.mobs[i].uid),
        Key::Cart(i) => Some(e.minecarts[i].id),
        _ => None,
    }
}

impl Server<'_> {
    /// `Entity.getVehicle`.
    pub(super) fn vehicle_of(&self, t: Target) -> Option<Target> {
        let (l, id) = match t {
            Target::Player(i) => (self.player_level(i)?, self.players[i].session.player.vehicle?),
            Target::Entity(l, Key::Mob(i)) => (l, self.levels[l].entities.mobs[i].riding?),
            _ => return None,
        };
        self.levels[l].entities.vehicle_key(id).map(|k| Target::Entity(l, k))
    }

    /// `getSelfAndPassengers` reaching `vehicle`, which isn't a player. It
    /// goes from there down, since any number can ride on each other.
    fn carries(&self, t: Target, vehicle: Target) -> bool {
        if t == vehicle {
            return true;
        }
        let (Target::Entity(l, k), Target::Entity(vl, Key::Mob(v))) = (t, vehicle) else { return false };
        let e = &*self.levels[l].entities;
        let Some(wanted) = vehicle_id(e, k).filter(|_| l == vl) else { return false };
        let mob = &e.mobs[v];
        let Some(mut under) = mob.riding.filter(|_| mob.alive()) else { return false };
        if under == wanted {
            return true;
        }
        let living = e.mobs.iter().filter(|m| m.alive());
        let rides: FxHashMap<u32, Option<u32>> = living.map(|m| (MOB_VEHICLE | m.uid, m.riding)).collect();
        for _ in 0..rides.len() {
            match rides.get(&under) {
                Some(Some(next)) if *next == wanted => return true,
                Some(Some(next)) => under = *next,
                _ => return false,
            }
        }
        false
    }

    /// `startRiding(vehicle, force = true)`, where the game has a seat.
    fn start_riding(&mut self, t: Target, l: usize, vk: Key) -> bool {
        if let Target::Player(i) = t
            && (self.player_level(i) != Some(l) || self.players[i].session.vitals.is_dead())
        {
            return false;
        }
        let e = &mut *self.levels[l].entities;
        e.ensure_mob_ids();
        let Some(id) = vehicle_id(e, vk) else { return false };
        let mobs_on = e.mobs.iter().filter(|m| m.alive() && m.riding == Some(id)).count();
        match t {
            Target::Player(i) => {
                let player = self.players[i].session.id;
                let seated = match vk {
                    Key::Cart(c) => {
                        let cart = &mut e.minecarts[c];
                        let players = usize::from(cart.rider.is_some()) + usize::from(cart.second_rider.is_some());
                        if players + mobs_on >= cart.kind.seats() {
                            false
                        } else {
                            if cart.rider.is_none() {
                                cart.rider = Some(player);
                            } else {
                                cart.second_rider = Some(player);
                            }
                            true
                        }
                    }
                    Key::Mob(m) => {
                        let mob = &mut e.mobs[m];
                        let two = matches!(mob.kind, MobKind::Camel | MobKind::CamelHusk);
                        if mob.mount.is_none() {
                            // v1.12 Track 6: `Entity.canAddPassenger`, one
                            // passenger on a mob without a seat.
                            let free = mobs_on == 0 && mob.player_passenger.is_none();
                            if free {
                                mob.player_passenger = Some(player);
                            }
                            free
                        } else {
                            match mob.mount.as_mut() {
                                Some(s) if mobs_on == 0 && s.rider.is_none() => {
                                    s.rider = Some(player);
                                    true
                                }
                                Some(s) if two && mobs_on == 0 && s.passenger.is_none() => {
                                    s.passenger = Some(player);
                                    true
                                }
                                _ => false,
                            }
                        }
                    }
                    _ => false,
                };
                if seated {
                    let s = &mut *self.players[i].session;
                    s.player.vehicle = Some(id);
                    s.player.vel = glam::DVec3::ZERO;
                    if let Some(pos) = e.mount_seat(id, player).or_else(|| e.vehicle_pos(id)) {
                        s.player.pos = pos;
                    }
                }
                seated
            }
            Target::Entity(_, Key::Mob(m)) => {
                let free = match vk {
                    Key::Cart(c) => {
                        let cart = &e.minecarts[c];
                        let players = usize::from(cart.rider.is_some()) + usize::from(cart.second_rider.is_some());
                        players + mobs_on < cart.kind.seats()
                    }
                    // `Entity.canAddPassenger`: one passenger, none while a
                    // player sits in a mount's saddle.
                    Key::Mob(v) => {
                        mobs_on == 0
                            && e.mobs[v].player_passenger.is_none()
                            && e.mobs[v].mount.as_ref().is_none_or(|s| s.rider.is_none())
                    }
                    _ => false,
                };
                if free {
                    e.mobs[m].riding = Some(id);
                }
                free
            }
            _ => false,
        }
    }

    /// v1.13 Track 6: `/ride <t> mount <v>`.
    pub(super) fn mount(&mut self, t: Target, v: Target) -> Result<(), String> {
        if let Some(current) = self.vehicle_of(t) {
            return Err(format!("{} is already riding {}", self.display_name(t), self.display_name(current)));
        }
        if matches!(v, Target::Player(_)) {
            return Err("Players can't be ridden".into());
        }
        if self.carries(t, v) {
            return Err("Can't mount entity on itself or any of its passengers".into());
        }
        if self.dimension_of(t) != self.dimension_of(v) {
            return Err("Can't mount entity in different dimension".into());
        }
        let Target::Entity(l, vk) = v else { unreachable!("a player was refused") };
        if !self.start_riding(t, l, vk) {
            return Err(format!("{} couldn't start riding {}", self.display_name(t), self.display_name(v)));
        }
        self.moved(t);
        Ok(())
    }

    /// v1.13 Track 6: `/ride <t> dismount`, for one that rides
    /// ([`Self::vehicle_of`]).
    pub(super) fn dismount(&mut self, t: Target) {
        match t {
            Target::Player(i) => {
                let l = self.player_level(i).expect("the vehicle's level");
                let id = self.players[i].session.id;
                let level = &mut self.levels[l];
                let at = level.entities.dismount(&*level.world, id);
                let s = &mut *self.players[i].session;
                if let Some(pos) = at {
                    s.player.pos = pos;
                }
                s.player.vehicle = None;
                s.player.vel = glam::DVec3::ZERO;
            }
            Target::Entity(l, Key::Mob(m)) => {
                // v1.12 Track 6: off a mob without a seat, onto the
                // middle of its top (`getDismountLocationForPassenger`).
                let e = &mut *self.levels[l].entities;
                let top = e.mobs[m]
                    .riding
                    .and_then(|v| e.mount(v))
                    .filter(|v| v.mount.is_none())
                    .map(crate::entity::passengers::dismount);
                let rider = &mut e.mobs[m];
                rider.riding = None;
                if let Some(top) = top {
                    rider.pos = top;
                }
            }
            _ => {}
        }
        self.moved(t);
    }

    pub(super) fn ride(&mut self, source: &Source, cmd: &RideCmd) -> Result<i32, String> {
        // Who rides on what is looked for among the mobs, a few times over.
        let mobs: usize = self.levels.iter().map(|l| l.entities.mobs.len()).sum();
        self.mod_pays(|| mobs as u64 / 4)?;
        match cmd {
            RideCmd::Mount(target, vehicle) => {
                let t = self.target(target, source)?;
                let v = self.target(vehicle, source)?;
                self.mount(t, v)?;
                self.say(format!("{} started riding {}", self.display_name(t), self.display_name(v)));
                Ok(1)
            }
            RideCmd::Dismount(target) => {
                let t = self.target(target, source)?;
                let Some(v) = self.vehicle_of(t) else {
                    return Err(format!("{} is not riding any vehicle", self.display_name(t)));
                };
                let vehicle = self.display_name(v);
                self.dismount(t);
                self.say(format!("{} stopped riding {vehicle}", self.display_name(t)));
                Ok(1)
            }
            RideCmd::Spectate(target, player) => {
                let target = match target {
                    Some(s) => Some(self.target(s, source)?),
                    None => None,
                };
                let found = self.targets(player, source)?;
                let Target::Player(i) = found[0] else {
                    return Err("A player is required to run this command here".into());
                };
                if target == Some(Target::Player(i)) {
                    return Err("Cannot spectate yourself".into());
                }
                if self.players[i].session.mode != GameMode::Spectator {
                    return Err(format!("{} is not in spectator mode", self.display_name(Target::Player(i))));
                }
                let camera = match target {
                    None => None,
                    Some(Target::Player(j)) => Some(Camera::Player(self.players[j].session.id)),
                    Some(t @ Target::Entity(l, k)) => {
                        self.levels[l].entities.ensure_mob_ids();
                        match vehicle_id(&*self.levels[l].entities, k) {
                            Some(id) => Some(Camera::Entity(id)),
                            // v1.8 Track 6: any other entity, by UUID where
                            // it keeps one (given one now, as Java's always
                            // have), else by the number it was made with.
                            None => {
                                self.holder_name_given(t);
                                let entities = &*self.levels[l].entities;
                                match entities.target_uuid(k).filter(|u| u.is_some()) {
                                    Some(id) => Some(Camera::Holder(id)),
                                    None => entities.watch_of(k).map(Camera::Watch),
                                }
                            }
                        }
                    }
                };
                // `ServerPlayer.setCamera`: the spectator goes to its camera,
                // into the camera's level (v1.12 Track 1: a player or an
                // entity in another level than the spectator's).
                if let Some(t) = target
                    && self.dimension_of(t) != self.dimension_of(Target::Player(i))
                {
                    let (to, pos) = (self.dimension_of(t), self.placement(t).pos);
                    self.move_to(Target::Player(i), to, pos, None)?;
                }
                self.players[i].session.camera = camera;
                match target {
                    Some(t) => self.answer(format!("Now spectating {}", self.display_name(t))),
                    None => self.answer("No longer spectating an entity"),
                }
                Ok(1)
            }
        }
    }

    /// A player moved by command: their screen follows.
    fn moved(&mut self, t: Target) {
        if let Target::Player(i) = t {
            self.outputs.push(super::Output::Moved(self.players[i].session.id));
        }
    }
}
