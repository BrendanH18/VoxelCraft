//! R11f: shoulder parrots in the player's data (`entity::shoulder`).
use glam::DVec3;

use super::*;
use crate::entity::{Entities, MobKind, PlayerId, Target};

fn owner() -> Target {
    Target::new(PlayerId::HOST, DVec3::new(0.5, 64.0, 0.5), true)
}

#[test]
fn parrots_can_imitate_wardens_and_both_kinds_of_dragon() {
    use crate::entity::{dragon::Fight, flags::Flag, pets::imitations};
    use crate::event_cues::Cue::{ParrotImitateEnderDragon as Dragon, ParrotImitateWarden as Warden};
    let all: Vec<_> = imitations().collect();
    // 26.4.1 Parrot.MOB_SOUND_MAP. Two spiders share the same cue.
    assert_eq!(all.len(), 42);
    for &cue in crate::event_cues::Cue::ALL.iter().filter(|c| c.event().starts_with("entity.parrot.imitate.")) {
        assert!(all.contains(&cue), "{cue:?}");
    }
    assert_eq!(all.iter().filter(|&&c| c == Dragon).count(), 1);
    assert_eq!(all.iter().filter(|&&c| c == Warden).count(), 1);

    let mut e = Entities::new(3);
    let t = owner();
    let bounds = t.shape.aabb(t.pos);
    e.spawn(MobKind::Warden, t.pos + DVec3::X);
    e.spawn(MobKind::HappyGhast, t.pos + DVec3::Z);
    assert_eq!(e.nearby_imitations(bounds), [Warden]);
    e.mobs[0].flags.set(Flag::Silent, true);
    // A 16-wide dragon can overlap the inflated box with its centre outside.
    e.wild_dragons.spawn(t.pos + DVec3::X * 27., 0.);
    e.wild_dragons.spawn(t.pos + DVec3::X * 29., 0.);
    assert_eq!(e.nearby_imitations(bounds), [Dragon]);
    let heard = (0..32).find_map(|_| e.shoulder_imitation(&t));
    assert!(matches!(heard, Some(MobSound::EventWith(Dragon, 700, 800..=1200))));
    e.wild_dragons.dragons[0].dragon.map_data.flags.set(Flag::Silent, true);
    assert!(e.nearby_imitations(bounds).is_empty());
    let mut fight = Fight::new(&crate::world::end::EndGen::new(1));
    fight.dragon.as_mut().unwrap().pos = t.pos;
    e.fight = Some(fight);
    assert_eq!(e.nearby_imitations(bounds), [Dragon]);
}

/// A tame parrot of the host's touching them, its shoulder goal ticked.
fn landing(e: &mut Entities, t: &Target, variant: u8) {
    e.spawn(MobKind::Parrot, t.pos + DVec3::Y);
    e.ensure_mob_ids();
    let m = e.mobs.last_mut().unwrap();
    let a = m.animal.as_mut().unwrap();
    a.owner = Some(t.id);
    a.variant = variant;
    m.goals.parrot.wants_shoulder = true;
    m.health = 4.5;
}

/// `setEntityOnShoulder` fills the left shoulder, then the right, and
/// discards the parrots; a third waits. `removeEntitiesOnShoulder` puts
/// both back, owned, 0.7 above the feet, with their health and variants.
#[test]
fn parrots_land_left_then_right_and_come_back_as_they_were() {
    let mut e = Entities::new(3);
    let t = owner();
    let mut sh = Shoulders::default();
    let mut ev = Vec::new();
    landing(&mut e, &t, 2);
    landing(&mut e, &t, 4);
    landing(&mut e, &t, 1);
    e.shoulder_pass(&t, &mut sh, &mut ev);
    assert_eq!(sh.variants, [Some(2), Some(4)]);
    assert_eq!(e.mobs.len(), 1, "the third has no shoulder");
    assert_eq!(e.mobs[0].animal.as_ref().unwrap().variant, 1);
    let mut wet = t;
    wet.in_water = true;
    for _ in 0..20 {
        e.shoulder_pass(&wet, &mut sh, &mut ev);
    }
    assert_eq!(sh.variants, [Some(2), Some(4)], "held for 20 ticks");
    e.shoulder_pass(&wet, &mut sh, &mut ev);
    assert!(sh.is_empty());
    assert_eq!(e.mobs.len(), 3);
    let back: Vec<_> = e.mobs[1..].iter().map(|m| (m.animal.as_ref().unwrap().variant, m.health)).collect();
    assert_eq!(back, [(2, 4.5), (4, 4.5)]);
    for m in &e.mobs[1..] {
        assert_eq!(m.pos, t.pos + DVec3::Y * f64::from(0.7_f32));
        assert_eq!(m.animal.as_ref().unwrap().owner, Some(t.id));
        assert!(m.animal.as_ref().unwrap().perched.is_none());
        assert_eq!(m.goals.parrot.ride_cooldown, 0, "a new entity waits its cooldown again");
    }
    let mut uids: Vec<_> = e.mobs.iter().map(|m| m.uid).collect();
    uids.dedup();
    assert_eq!(uids.len(), 3);
}

/// The one-off releases: `die` and `setGameMode(SPECTATOR)` let go only
/// when the parrot has sat for more than 20 ticks; a hurt within the 20
/// ticks keeps it, the next one after them sends it off.
#[test]
fn death_spectating_and_hurts_release_only_after_twenty_ticks() {
    let t = owner();
    let mut ev = Vec::new();
    // Dying on the landing's tick keeps it on the shoulder (Java copies it
    // to the respawned player).
    let mut e = Entities::new(4);
    let mut sh = Shoulders::default();
    landing(&mut e, &t, 0);
    e.shoulder_pass(&t, &mut sh, &mut ev);
    let mut dead = t;
    dead.alive = false;
    for _ in 0..40 {
        e.shoulder_pass(&dead, &mut sh, &mut ev);
    }
    assert!(!sh.is_empty() && e.mobs.is_empty(), "too soon at the death");
    // Respawned, then dying again later lets it go.
    for _ in 0..30 {
        e.shoulder_pass(&t, &mut sh, &mut ev);
    }
    e.shoulder_pass(&dead, &mut sh, &mut ev);
    assert!(sh.is_empty() && e.mobs.len() == 1, "released at the death");
    // Spectating.
    let mut e = Entities::new(5);
    let mut sh = Shoulders::default();
    landing(&mut e, &t, 0);
    e.shoulder_pass(&t, &mut sh, &mut ev);
    for _ in 0..25 {
        e.shoulder_pass(&t, &mut sh, &mut ev);
    }
    let mut spectator = t;
    spectator.spectator = true;
    e.shoulder_pass(&spectator, &mut sh, &mut ev);
    assert!(sh.is_empty(), "spectating");
    // Hurts.
    let mut e = Entities::new(6);
    let mut sh = Shoulders::default();
    landing(&mut e, &t, 0);
    e.shoulder_pass(&t, &mut sh, &mut ev);
    let mut hurt = t;
    hurt.last_hurt = Some(2.0);
    for _ in 0..30 {
        e.shoulder_pass(&hurt, &mut sh, &mut ev);
    }
    assert!(!sh.is_empty(), "hurt on its fifth tick: too soon, and no new hurt since");
    hurt.last_hurt = Some(3.0);
    e.shoulder_pass(&hurt, &mut sh, &mut ev);
    assert!(sh.is_empty(), "a new hurt");
}

/// Save and reload: the player's `ShoulderEntityLeft`/`Right` keep the
/// parrot (its variant, health and name) through `save`/`load`, and the
/// reloaded parrot comes back as an entity; Java's sit time isn't saved,
/// so it may leave at once.
#[test]
fn shoulder_parrots_survive_save_and_reload() {
    let t = owner();
    let mut ev = Vec::new();
    let mut e = Entities::new(7);
    let mut sh = Shoulders::default();
    landing(&mut e, &t, 3);
    e.mobs[0].name = crate::inventory::StackName::new("Polly").unwrap();
    e.shoulder_pass(&t, &mut sh, &mut ev);
    let text = serde_json::to_string(&sh.save()).unwrap();
    let mut loaded = Shoulders::load(&serde_json::from_str(&text).unwrap());
    assert_eq!(loaded.variants, [Some(3), None]);
    assert_eq!(loaded.records, sh.records);
    assert_eq!(Shoulders::load(&serde_json::json!({})), Shoulders::default(), "no shoulders saved");
    let mut fresh = Entities::new(8);
    let mut wet = t;
    wet.in_water = true;
    fresh.shoulder_pass(&wet, &mut loaded, &mut ev);
    assert!(loaded.is_empty());
    let m = &fresh.mobs[0];
    assert_eq!((m.kind, m.health, m.animal.as_ref().unwrap().variant), (MobKind::Parrot, 4.5, 3));
    assert_eq!(m.name.as_str(), Some("Polly"));
}

/// Saves before R11f kept a perched parrot as an entity in the world with
/// its `perched` side: loaded, it moves onto its owner's shoulder data.
#[test]
fn an_old_save_with_a_perched_parrot_entity_loads_onto_the_shoulder() {
    let t = owner();
    let mut e = Entities::new(9);
    e.spawn(MobKind::Parrot, t.pos + DVec3::Y * 1.45);
    e.ensure_mob_ids();
    let a = e.mobs[0].animal.as_mut().unwrap();
    a.owner = Some(t.id);
    a.perched = Some(1);
    a.variant = 2;
    let saved = e.nether_mobs_to_string();
    let mut loaded = Entities::new(10);
    loaded.load_nether_mobs(&saved);
    assert_eq!(loaded.mobs[0].animal.as_ref().unwrap().perched, Some(1), "the old field still loads");
    let mut sh = Shoulders::default();
    loaded.shoulder_pass(&t, &mut sh, &mut Vec::new());
    assert!(loaded.mobs.is_empty());
    assert_eq!(sh.variants, [Some(2), None]);
    assert_eq!(sh.records[0].as_ref().unwrap()["animal"]["perched"], serde_json::Value::Null);
}

/// LAN clients get the variants only.
#[test]
fn other_players_see_the_variants() {
    let mut sh = Shoulders::default();
    sh.set_view(&serde_json::json!([null, 4]));
    assert_eq!(sh.variants, [None, Some(4)]);
    assert!(sh.is_empty(), "no records on a client");
    assert_eq!(sh.view(), serde_json::json!([null, 4]));
}
