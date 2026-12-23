//! v1.14 Track 19: things held in flight for a capture (`--show fly`).

use glam::DVec3;

use super::thrown::{Kind, Thrown};
use super::{Arrow, Entities, PlayerId, Rng, XpOrb, bobber, eye, firework, pearl, potion, trident};
use crate::inventory::Stack;
use crate::item::Item;
use crate::potion::Potion;

/// One thing hanging in the air: a Java entity id with what tells it from
/// the others of its kind after a colon (`trident:glint`, `egg:blue`,
/// `splash_potion:poison`, `experience_orb:40`, `firework_rocket:shot`,
/// `arrow:shaking`, `fishing_bobber:Alex`), its place and the way it flies.
#[derive(Clone, Debug, PartialEq)]
pub struct InFlight {
    pub what: String,
    pub at: DVec3,
    pub dir: DVec3,
    pub burning: bool,
}

/// How long everything has flown: past the ticks it is hidden in.
const TICKS: u32 = 5;

impl Entities {
    /// Takes everything out of the air and puts `things` there, each still.
    /// `owner` holds the rod of a `fishing_bobber`. Returns what it doesn't
    /// know.
    pub fn hold_in_flight(&mut self, things: &[InFlight], owner: impl Fn(&str) -> PlayerId) -> Vec<String> {
        self.arrows.retain(Arrow::is_stuck);
        self.tridents.retain(|t| t.in_ground);
        self.thrown.clear();
        self.pearls.clear();
        self.potions.clear();
        self.eyes.clear();
        self.fireworks.clear();
        self.bobbers.clear();
        self.orbs.clear();
        let mut unknown = Vec::new();
        for t in things {
            if self.hold_one(t, &owner).is_none() {
                unknown.push(t.what.clone());
            }
        }
        unknown
    }

    fn hold_one(&mut self, t: &InFlight, owner: &impl Fn(&str) -> PlayerId) -> Option<()> {
        let (kind, detail) = t.what.split_once(':').unwrap_or((&t.what, ""));
        let (at, dir) = (t.at, t.dir.normalize_or(DVec3::X));
        let rng = &mut Rng::new(1);
        let brew = || if detail.is_empty() { Some(Potion::WATER) } else { Potion::from_id(detail) };
        match kind {
            "arrow" | "spectral_arrow" | "tipped_arrow" => {
                let mut a = Arrow::shot(at, dir, 0.0, false);
                (a.pos, a.previous_pos, a.spectral) = (at, at, kind == "spectral_arrow");
                if kind == "tipped_arrow" {
                    let colour = serde_json::json!({ "custom_color": 0x4d_9f_e0 });
                    let water = Stack::new(Item::splash_potion(Potion::WATER), 1);
                    (a.tipped, a.own) = (true, water.with_own("potion_contents", Some(&colour)).ok());
                }
                if detail == "shaking" {
                    a.shake = 7.0;
                }
                a.set_burning(t.burning);
                self.arrows.push(a);
            }
            "trident" => {
                let mut held = trident::Trident::replica(at, at, dir.as_vec3(), detail == "glint");
                held.fire = u16::from(t.burning) * 2000;
                self.tridents.push(held);
            }
            "ender_pearl" => {
                let mut p = pearl::Pearl::replica(at, at);
                p.set_ticks(TICKS);
                p.set_burning(t.burning);
                self.pearls.push(p);
            }
            "eye_of_ender" => {
                let mut e = eye::EnderEye::replica(at, at);
                e.set_ticks(TICKS);
                self.eyes.push(e);
            }
            "splash_potion" | "lingering_potion" => {
                let mut p = potion::ThrownPotion::replica(brew()?, at, at);
                p.lingering = kind == "lingering_potion";
                p.set_ticks(TICKS);
                p.set_burning(t.burning);
                self.potions.push(p);
            }
            "firework_rocket" => {
                let mut r = firework::Rocket::replica(at, at);
                r.shot_at_angle = detail == "shot";
                // So that its sparks fall away from it.
                r.vel = if r.shot_at_angle { dir } else { DVec3::Y } * 20.0;
                self.fireworks.push(r);
            }
            "fishing_bobber" => self.bobbers.push(bobber::Bobber::replica(owner(detail), at, at, false)),
            "experience_orb" => {
                let mut orb = XpOrb::new(detail.parse().unwrap_or(1), at, rng);
                (orb.previous_pos, orb.vel, orb.ticks) = (at, DVec3::ZERO, TICKS);
                self.orbs.push(orb);
            }
            _ => {
                let kind = match (kind, detail) {
                    ("snowball", _) => Kind::Snowball,
                    ("egg", "blue") => Kind::BlueEgg,
                    ("egg", "brown") => Kind::BrownEgg,
                    ("egg", _) => Kind::Egg,
                    ("ice_ball", _) => Kind::IceBall,
                    ("experience_bottle", _) => Kind::ExperienceBottle,
                    ("llama_spit", _) => Kind::LlamaSpit,
                    ("wind_charge", _) => Kind::WindCharge,
                    _ => return None,
                };
                let mut thrown = Thrown::replica(kind, at, at);
                thrown.vel = dir;
                thrown.set_ticks(TICKS);
                thrown.set_burning(t.burning);
                self.thrown.push(thrown);
            }
        }
        Some(())
    }
}
