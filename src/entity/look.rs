//! Compact render state for replicated mobs (LAN clients draw what the host simulates).
//! Only fields models read are sent; gameplay state stays on the host.
use super::nether::Weapon;
use super::{Mob, MobKind, villager::Profession};
use crate::{color::DyeColor, inventory::StackName, item::Item};
use glam::DVec3;
use serde_json::{Value, json};

fn dye(v: &Value) -> Option<DyeColor> {
    DyeColor::ALL.get(usize::try_from(v.as_u64()?).ok()?).copied()
}
fn small(v: &Value) -> Option<u8> {
    v.as_u64().and_then(|n| u8::try_from(n).ok())
}

impl Mob {
    /// What a remote client needs to draw this mob, beyond its position and pose.
    pub fn look(&self) -> Value {
        let mut v = json!({
            "wool": DyeColor::ALL.iter().position(|c| *c == self.wool_color).unwrap_or(0),
            "sheared": self.sheared,
            "equipment": self.equipment.save(),
            "charged": self.charged,
            "lightning_charged": self.lightning_charged,
            "water_conversion": self.water_conversion.save(),
            "fuse": self.fuse,
            "burning": self.burning,
            "attack": self.attack_anim,
        });
        if let Some(p) = &self.phantom {
            v["phantom_size"] = json!(p.size);
        }
        // v1.9 Track 4: a zombie shaking toward its freezing conversion.
        if self.freeze_converting() {
            v["freeze_converting"] = json!(true);
        }
        // v0.15 Track D: a farm animal's climate variant and Glowing.
        if super::animals::has_farm_variant(self.kind) {
            v["farm_variant"] = json!(self.farm_variant().name());
        }
        if self.effects.glowing() {
            v["glowing"] = json!(true);
        }
        // v1.9 Track 3: the freeze, for the shaking and the overlay.
        if self.ticks_frozen > 0 {
            v["ticks_frozen"] = json!(self.ticks_frozen);
        }
        // v1.5 Track 1: `Wolf.isAngry`, for the angry coat and the still tail
        // (the coat itself is `animal.variant`).
        if self.wolf_angry() {
            v["wolf_angry"] = json!(true);
        }
        if let Some(stack) = self.wolf_armor.as_ref().and_then(|s| s.armor) {
            v["wolf_armor"] = json!(crate::inventory::stack_to_string(Some(stack)));
        }
        if let Some(s) = &self.sniffer {
            v["sniffer"] = s.look();
        }
        if let Some(s) = &self.creaking {
            v["creaking"] = s.save();
        }
        if let Some(s) = &self.breeze {
            v["breeze_pose"] = json!(s.pose.index());
        }
        if let Some(s) = &self.allay {
            v["allay"] = s.save();
        }
        if let Some(s) = &self.warden {
            v["warden"] = s.look_state();
        }
        if let Some(s) = &self.shulker {
            v["shulker"] = s.look();
        }
        if let Some(s) = &self.copper_golem {
            v["copper_golem"] = s.look();
        }
        if let Some(s) = &self.fox {
            v["fox"] = s.look();
        }
        // v1.0 gap Track 2f: the goat's `LONG_JUMPING` pose.
        if self.goat_long_jumping() {
            v["goat_long_jumping"] = serde_json::json!(true);
        }
        if let Some(s) = &self.ocelot {
            v["ocelot"] = serde_json::json!({"trusting":s.trusting,"crouching":s.crouching,"sprinting":s.sprinting});
        }
        if let Some(s) = &self.armadillo {
            v["armadillo"] = s.look();
        }
        if let Some(s) = &self.illager {
            v["illager"] = s.look();
        }
        if let Some(s) = &self.panda {
            v["panda"] = s.look();
        }
        if let Some(s) = &self.polar_bear {
            v["polar_bear"] = json!({"standing":s.standing,"animation":s.animation});
        }
        if let Some(s) = &self.frog {
            v["frog"] = json!({"variant":s.variant,"pose":s.pose,"tongue_ticks":s.tongue_ticks,"tongue":s.tongue.map(|(_,p)|p.to_array())});
        }
        if let Some(s) = &self.bat {
            v["bat_resting"] = json!(s.resting);
        }
        if let Some(s) = &self.mooshroom {
            v["mooshroom_brown"] = json!(s.brown);
        }
        if let Some(s) = &self.happy_ghast {
            v["happy_ghast"] = json!({"still": s.still(), "goggles": s.goggles_down});
        }
        if let Some(s) = &self.sulfur_cube {
            v["sulfur_cube"] = json!({"fuse": s.fuse, "size": self.size});
        }
        if let Some(s) = &self.nautilus {
            v["nautilus"] = json!({"dashing": s.dashing});
        }
        // v0.16 Track C: the charge (model scale, boss bar) and side heads.
        if let Some(s) = &self.wither {
            v["wither"] = json!({"invul": s.invul, "heads": s.head_rot.map(|(y, p)| [y, p])});
        }
        if let Some(name) = self.name.as_str() {
            v["name"] = json!(name);
        }
        // v1.12 Track 6: the name's styles, for the guest's name tag.
        if let Some(styled) = self.name.styled_json() {
            v["name_text"] = styled;
        }
        if let Some(p) = self.leash_pos {
            v["leash"] = json!(p.to_array());
            v["knot"] = json!(matches!(self.leash, Some(super::leash::Leash::Fence(_))));
        }
        if let Some(s) = self.bee {
            v["bee"] = s.save();
            // v1.0 gap Track 7c: `shouldRoll`, which the bee's tumble
            // (`rollAmount`) eases toward; not part of its saved state.
            if s.rolling {
                v["bee_roll"] = json!(true);
            }
        }
        // R11c: a cat's `IS_LYING` and `RELAX_STATE_ONE`, and a feline's
        // crouch and sprint (`customServerAiStep`).
        if let Some(f) = self.feline() {
            v["feline"] = json!({"lying": f.lying, "relax": f.relax_one, "crouch": f.crouching, "sprint": f.sprinting});
            // R11f: `isLyingOnTopOfSleepingPlayer`, which its renderer reads.
            if f.on_sleeper {
                v["feline"]["on_sleeper"] = json!(true);
            }
        }
        if let Some(a) = &self.animal {
            v["animal"] = json!({
                "variant": a.variant,
                "collar": DyeColor::ALL.iter().position(|c| *c == a.collar).unwrap_or(14),
                "sitting": a.sit_pose,
                "sleeping": a.sleeping,
                "begging": a.begging,
                "tame": a.owner.is_some(),
                "horns": a.horns,
            });
        }
        if let Some(s) = &self.mount {
            v["mount"] = json!({
                "variant": s.variant,
                "marking": s.marking,
                "chest": s.chest,
                "saddle": s.saddled(),
                "armor": s.slots[1].map_or(0, |a| a.item.0),
                "sitting": s.camel_sitting,
                "pose_time": s.pose_time,
                "max_health": s.max_health,
                "jump": s.jump_charge,
            });
            // v1.0 gap Track 3b: what the camel's dash animation and head
            // tilt, and the rearing animation, draw from.
            if super::mounts::camel_like(self.kind) {
                v["mount"]["dash"] = json!([s.dashing, s.dash_ticks, s.dash_cooldown]);
            }
            if super::mounts::rears(self.kind) {
                v["mount"]["stand"] = json!([s.stand_anim_o, s.stand_anim]);
                // v1.0 gap Track 2c: grazing and the open mouth, for Track
                // 7b's horse animation (`getEatAnim`, `getMouthAnim`).
                v["mount"]["eat"] = json!([s.eat_anim_o, s.eat_anim]);
                v["mount"]["mouth"] = json!([s.mouth_anim_o, s.mouth_anim]);
            }
        }
        if let Some(a) = &self.aquatic {
            v["aquatic"] = json!({"variant": a.variant, "puff": a.puff});
            // v1.0 gap Track 7c: the squid's tentacle cycle, which its
            // client animation (`Squid.aiStep`'s `tentacleAngle`) follows.
            if matches!(self.kind, MobKind::Squid | MobKind::GlowSquid) {
                v["aquatic"]["tentacle"] = json!(a.tentacle);
            }
        }
        if let Some(villager) = &self.villager {
            v["villager"] = json!({
                "profession": Profession::ALL.iter().position(|p| *p == villager.profession).unwrap_or(0),
                "sleeping": villager.sleeping,
                // v1.0 gap Track 7e: the type and level the outfit layers draw.
                "type": villager.variant(),
                "level": villager.level,
            });
        }
        if let Some(n) = &self.nether {
            v["weapon"] = json!(self.nether_weapon().name());
            v["dancing"] = json!(n.dancing);
        }
        v
    }

    /// v1.0 gap Track 7c: a squid's tentacle cycle (`Squid.tentacleMovement`),
    /// which LAN guests draw its tentacles from.
    pub fn tentacle_cycle(&self) -> Option<f32> {
        matches!(self.kind, MobKind::Squid | MobKind::GlowSquid).then(|| self.aquatic.as_ref().map(|a| a.tentacle))?
    }

    /// Sets the cycle a host sent, kept within a turn.
    pub fn set_tentacle_cycle(&mut self, t: f32) {
        if let Some(a) = self.aquatic.as_mut().filter(|_| t.is_finite()) {
            a.tentacle = t.rem_euclid(std::f32::consts::TAU);
        }
    }

    /// Applies [`Mob::look`] from the host; missing fields keep their previous values.
    pub fn apply_look(&mut self, v: &Value) {
        if let Some(c) = dye(&v["wool"]) {
            self.wool_color = c;
        }
        if let Some(variant) = v["farm_variant"].as_str().and_then(crate::content::farm_variant::FarmVariant::from_name)
        {
            self.set_farm_variant(variant);
        }
        // The host's next refresh (every 20 snapshots) calms it, so the
        // guest's copy outlasts the gap between refreshes.
        if self.kind == MobKind::Wolf {
            self.provoked = if v["wolf_angry"] == true { 60.0 } else { 0.0 };
        }
        if v["glowing"] == true {
            self.effects.add(crate::simulation::effects::Effect::Glowing, 0, crate::simulation::effects::INFINITE);
        } else {
            self.effects.remove(crate::simulation::effects::Effect::Glowing);
        }
        if let Some(p) = &mut self.phantom {
            p.size = v["phantom_size"].as_u64().unwrap_or(0).min(64) as u8;
        }
        self.sheared = v["sheared"] == true;
        if let Some(s) = &mut self.wolf_armor {
            s.load(v["wolf_armor"].as_str());
        }
        if let Some(s) = &mut self.sniffer {
            s.apply_look(&v["sniffer"]);
        }
        if let Some(s) = &mut self.illager {
            s.apply_look(&v["illager"]);
        }
        if let Some(s) = &mut self.creaking {
            s.load(&v["creaking"]);
        }
        if let Some(s) = &mut self.breeze {
            s.pose = super::breeze::Pose::from_index(v["breeze_pose"].as_u64().unwrap_or(0));
        }
        if let Some(s) = &mut self.allay {
            **s = super::allay::State::load(&v["allay"]);
        }
        if let Some(s) = &mut self.warden {
            s.apply_look(&v["warden"]);
        }
        if let Some(s) = &mut self.shulker {
            s.apply_look(&v["shulker"]);
        }
        if let Some(s) = &mut self.copper_golem {
            s.load_look(&v["copper_golem"]);
        }
        if let Some(s) = &mut self.fox {
            s.apply_look(&v["fox"]);
        }
        if self.kind == MobKind::Goat
            && let Some(a) = &mut self.animal
        {
            a.long_jumping = v["goat_long_jumping"] == true;
        }
        if let Some(s) = &mut self.ocelot {
            s.trusting = v["ocelot"]["trusting"].as_bool().unwrap_or(false);
            s.crouching = v["ocelot"]["crouching"].as_bool().unwrap_or(false);
            s.sprinting = v["ocelot"]["sprinting"].as_bool().unwrap_or(false);
        }
        if let Some(s) = &mut self.armadillo {
            s.apply_look(&v["armadillo"]);
        }
        if let Some(s) = &mut self.panda {
            s.apply_look(&v["panda"]);
        }
        if let Some(s) = &mut self.polar_bear {
            s.standing = v["polar_bear"]["standing"] == true;
            s.animation =
                v["polar_bear"]["animation"].as_f64().filter(|n| n.is_finite()).unwrap_or(0.0).clamp(0.0, 6.0) as f32;
        }
        if let Some(s) = &mut self.frog {
            if let Some(n) = v["frog"]["variant"].as_u64() {
                s.variant = n.min(2) as u8;
            }
            s.pose = v["frog"]["pose"].as_u64().unwrap_or(0).min(4) as u8;
            s.tongue_ticks = v["frog"]["tongue_ticks"].as_u64().unwrap_or(0).min(11) as u16;
            s.tongue = v["frog"]["tongue"]
                .as_array()
                .filter(|p| p.len() == 3)
                .and_then(|p| Some((0, glam::DVec3::new(p[0].as_f64()?, p[1].as_f64()?, p[2].as_f64()?))));
        }
        if let Some(s) = &mut self.bat {
            s.resting = v["bat_resting"].as_bool().unwrap_or(s.resting);
        }
        if let Some(s) = &mut self.mooshroom {
            s.brown = v["mooshroom_brown"] == true;
        }
        if let Some(s) = &mut self.wither {
            let w = &v["wither"];
            s.invul = w["invul"].as_i64().unwrap_or(0).clamp(0, i64::from(super::wither::INVULNERABLE_TICKS)) as i32;
            for (i, h) in w["heads"].as_array().into_iter().flatten().take(2).enumerate() {
                let f = |k: usize| h[k].as_f64().filter(|x| x.is_finite()).unwrap_or(0.0) as f32;
                s.head_rot[i] = (f(0), f(1));
            }
        }
        if let Some(s) = &mut self.happy_ghast {
            s.still_timeout = i32::from(v["happy_ghast"]["still"] == true);
            s.goggles_down = v["happy_ghast"]["goggles"] == true;
        }
        if let Some(s) = &mut self.sulfur_cube {
            s.fuse = v["sulfur_cube"]["fuse"].as_i64().map_or(-1, |f| f.clamp(-1, 1000) as i32);
            self.size = v["sulfur_cube"]["size"].as_u64().map_or(self.size, |n| n.clamp(1, 2) as u8);
        }
        if let Some(s) = &mut self.nautilus {
            s.dashing = v["nautilus"]["dashing"] == true;
        }
        if v["equipment"].is_object() {
            self.equipment = super::equipment::Equipment::load(&v["equipment"], &Value::Null);
        }
        self.charged = v["charged"] == true;
        self.lightning_charged = v["lightning_charged"] == true;
        self.water_conversion = super::lightning::WaterConversion::load(&v["water_conversion"]);
        if v["freeze_converting"] == true {
            self.freezing = Some(super::hostiles::Freezing::converting());
        } else if self.freeze_converting() {
            self.freezing = None;
        }
        self.fuse = v["fuse"].as_f64().unwrap_or(0.0) as f32;
        self.burning = v["burning"] == true;
        self.ticks_frozen = v["ticks_frozen"].as_u64().map_or(0, |t| t.min(140) as u16);
        self.attack_anim = v["attack"].as_f64().unwrap_or(0.0) as f32;
        self.name = StackName::from_record(&v["name"], &v["name_text"]);
        self.leash_pos = v["leash"].as_array().and_then(|a| {
            let p = DVec3::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?);
            p.is_finite().then_some(p)
        });
        self.leash = self.leash_pos.map(|p| {
            if v["knot"] == true {
                super::leash::Leash::Fence(p.floor().as_ivec3())
            } else {
                super::leash::Leash::Player(super::PlayerId::HOST)
            }
        });
        if self.kind == MobKind::Bee {
            let mut bee = super::bee::State::load(&v["bee"]);
            bee.rolling = v["bee_roll"] == true;
            self.bee = Some(bee);
        }
        if matches!(self.kind, MobKind::Cat | MobKind::Ocelot) && v["feline"].is_object() {
            let w = &v["feline"];
            let f = self.feline_mut();
            f.lying = w["lying"] == true;
            f.relax_one = w["relax"] == true;
            f.crouching = w["crouch"] == true;
            f.sprinting = w["sprint"] == true;
            f.on_sleeper = w["on_sleeper"] == true;
        }
        if let (Some(a), w) = (self.animal.as_mut(), &v["animal"])
            && w.is_object()
        {
            a.variant = small(&w["variant"]).unwrap_or(a.variant);
            a.collar = dye(&w["collar"]).unwrap_or(a.collar);
            a.sitting = w["sitting"] == true;
            a.sit_pose = a.sitting;
            a.sleeping = w["sleeping"] == true;
            a.begging = w["begging"] == true;
            a.horns = small(&w["horns"]).unwrap_or(a.horns).min(2);
            // Only "is tamed" matters for drawing (collars).
            a.owner = (w["tame"] == true).then_some(super::PlayerId::HOST);
        }
        if let (Some(s), w) = (self.mount.as_mut(), &v["mount"])
            && w.is_object()
        {
            s.variant = small(&w["variant"]).unwrap_or(0).min(6);
            s.marking = small(&w["marking"]).unwrap_or(0).min(4);
            s.chest = w["chest"] == true;
            s.camel_sitting = w["sitting"] == true;
            s.pose_time = w["pose_time"].as_u64().map_or(super::mounts::camel::FULL_STAND, |t| {
                t.min(u64::from(super::mounts::camel::POSE_TIME_CAP)) as u32
            });
            s.jump_charge = w["jump"].as_f64().map_or(0.0, |j| j.clamp(0.0, 1.0) as f32);
            s.dashing = w["dash"][0] == true;
            s.dash_ticks = w["dash"][1].as_u64().map_or(0, |t| t.min(u64::from(u16::MAX)) as u16);
            s.dash_cooldown =
                w["dash"][2].as_u64().map_or(0, |t| t.min(u64::from(super::mounts::DASH_COOLDOWN)) as u16);
            let stand = |i: usize| w["stand"][i].as_f64().map_or(0.0, |a| a.clamp(0.0, 1.0) as f32);
            (s.stand_anim_o, s.stand_anim) = (stand(0), stand(1));
            let eat = |k: &str, i: usize| w[k][i].as_f64().map_or(0.0, |a| a.clamp(0.0, 1.0) as f32);
            (s.eat_anim_o, s.eat_anim) = (eat("eat", 0), eat("eat", 1));
            (s.mouth_anim_o, s.mouth_anim) = (eat("mouth", 0), eat("mouth", 1));
            s.eating = s.eat_anim > 0.0;
            if let Some(h) = w["max_health"].as_f64().filter(|h| h.is_finite() && (1.0..=100.0).contains(h)) {
                s.max_health = h as f32;
            }
            s.slots[0] = (w["saddle"] == true).then(|| crate::inventory::Stack::new(Item::SADDLE, 1));
            s.slots[1] = w["armor"]
                .as_u64()
                .and_then(|i| u16::try_from(i).ok())
                .map(Item)
                .filter(|i| {
                    super::mounts::armor_points(*i) > 0
                        || super::mounts::is_carpet(*i)
                        || crate::content::harness::colour(*i).is_some()
                        || super::nautilus::wears(*i)
                })
                .map(|i| crate::inventory::Stack::new(i, 1));
        }
        if let (Some(a), w) = (self.aquatic.as_mut(), &v["aquatic"])
            && w.is_object()
        {
            a.variant = small(&w["variant"]).unwrap_or(a.variant);
            a.puff = small(&w["puff"]).unwrap_or(0).min(2);
        }
        if let Some(t) = v["aquatic"]["tentacle"].as_f64() {
            self.set_tentacle_cycle(t as f32);
        }
        if let (Some(villager), w) = (self.villager.as_mut(), &v["villager"])
            && w.is_object()
        {
            villager.profession = w["profession"]
                .as_u64()
                .and_then(|i| Profession::ALL.get(i as usize).copied())
                .unwrap_or(villager.profession);
            villager.sleeping = w["sleeping"] == true;
            if let Some(t) = w["type"].as_str().filter(|t| t.len() <= 16) {
                villager.map_variant = Some(t.to_owned());
            }
            if let Some(level) = w["level"].as_u64() {
                villager.level = level.clamp(1, 5) as u8;
            }
        }
        if let (Some(n), Some(w)) = (self.nether.as_mut(), v["weapon"].as_str()) {
            n.dancing = v["dancing"] == true;
            // R12b: a guest draws the weapon from its type.
            let weapon = Weapon::from_name(w);
            if self.nether_weapon() != weapon {
                self.set_nether_weapon(weapon);
            }
        }
    }

    /// Advances the walk cycle of a replicated mob from its observed movement, as
    /// the host's physics does from velocity.
    /// v1.0 gap Track 7: as Java's client does, from the snapshot's
    /// movement (`calculateEntityAnimation`) and a newly replicated attack
    /// (the swing), a tick per 50 ms.
    pub fn animate_replica(&mut self, dt: f32) {
        let ticks = ((dt / super::motion::TICK).round() as u32).max(1);
        let moved = (self.pos - self.previous_pos) / f64::from(ticks);
        for _ in 0..ticks {
            self.advance_walk(moved);
            self.advance_swing();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::MobKind;

    /// v1.0 gap Track 7c: a guest's squid draws its tentacles from the
    /// host's cycle, and its bee tumbles while the host's rolls.
    #[test]
    fn squid_tentacles_and_bee_rolls_reach_lan_guests() {
        let mut squid = Mob::new(MobKind::Squid, DVec3::ZERO, 0.0);
        squid.set_tentacle_cycle(2.5);
        let mut copy = Mob::new(MobKind::Squid, DVec3::ZERO, 0.0);
        copy.apply_look(&squid.look());
        assert_eq!(copy.tentacle_cycle(), Some(2.5));
        let mut bee = Mob::new(MobKind::Bee, DVec3::ZERO, 0.0);
        bee.bee.as_mut().unwrap().rolling = true;
        let mut copy = Mob::new(MobKind::Bee, DVec3::ZERO, 0.0);
        copy.apply_look(&bee.look());
        assert!(copy.bee.unwrap().rolling);
        bee.bee.as_mut().unwrap().rolling = false;
        copy.apply_look(&bee.look());
        assert!(!copy.bee.unwrap().rolling);
    }

    #[test]
    fn look_round_trips_render_state() {
        let mut horse = Mob::new(MobKind::Horse, DVec3::ZERO, 0.0);
        let s = horse.mount.as_mut().unwrap();
        s.variant = 4;
        s.marking = 2;
        s.slots[0] = Some(crate::inventory::Stack::new(Item::SADDLE, 1));
        s.slots[1] = Some(crate::inventory::Stack::new(Item::DIAMOND_HORSE_ARMOR, 1));
        s.stand_anim = 0.6;
        horse.name = StackName::new("Spirit").unwrap();
        horse.leash_pos = Some(DVec3::new(1.5, 2.7, 3.5));
        horse.leash = Some(super::super::leash::Leash::Fence(glam::IVec3::new(1, 2, 3)));
        let mut copy = Mob::new(MobKind::Horse, DVec3::ZERO, 0.0);
        copy.apply_look(&horse.look());
        let c = copy.mount.as_ref().unwrap();
        assert_eq!((c.variant, c.marking), (4, 2));
        assert!(c.saddled());
        assert_eq!(c.slots[1].unwrap().item, Item::DIAMOND_HORSE_ARMOR);
        assert_eq!(copy.name.as_str(), Some("Spirit"));
        // v1.0 gap Track 3b: the rearing animation's progress.
        assert_eq!(c.stand_anim, 0.6);
        assert_eq!(copy.leash_pos, horse.leash_pos);
        assert!(matches!(copy.leash, Some(super::super::leash::Leash::Fence(_))));

        let mut wolf = Mob::new(MobKind::Wolf, DVec3::ZERO, 0.0);
        let a = wolf.animal.as_mut().unwrap();
        a.owner = Some(super::super::PlayerId(9));
        a.sitting = true;
        a.sit_pose = true;
        a.collar = DyeColor::Blue;
        let mut copy = Mob::new(MobKind::Wolf, DVec3::ZERO, 0.0);
        copy.apply_look(&wolf.look());
        let a = copy.animal.as_ref().unwrap();
        assert!(a.sitting && a.owner.is_some());
        assert_eq!(a.collar, DyeColor::Blue);

        let mut sheep = Mob::new(MobKind::Sheep, DVec3::ZERO, 0.0);
        sheep.wool_color = DyeColor::Pink;
        sheep.sheared = true;
        let mut copy = Mob::new(MobKind::Sheep, DVec3::ZERO, 0.0);
        copy.apply_look(&sheep.look());
        assert_eq!(copy.wool_color, DyeColor::Pink);
        assert!(copy.sheared);
    }
}
