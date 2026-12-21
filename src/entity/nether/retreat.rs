//! The Nether herds' sensor memories and coordinated retreats. Keep only
//! the IDs the last scan could see, since the hit arrives between scans.
use super::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Group {
    peers: Vec<u32>,
    rivals: usize,
}

impl Group {
    pub(super) fn outnumbered(&self) -> bool {
        self.rivals > self.peers.len() + 1
    }
}

impl Mob {
    pub(super) fn scan_adults<W: MobWorld + ?Sized>(&mut self, world: &W, view: &[Seen]) {
        let eye = self.look_eye();
        let group = &mut self.nether.as_mut().unwrap().group;
        group.peers.clear();
        group.rivals = 0;
        for s in view {
            if s.uid == self.uid || s.baby {
                continue;
            }
            // A brute counts on the piglins' side for PiglinSpecificSensor.
            // HoglinSpecificSensor only considers ordinary piglins.
            let peer = match (self.kind, s.kind) {
                (MobKind::Piglin, MobKind::PiglinBrute) => true,
                (_, MobKind::Piglin | MobKind::Hoglin) => self.kind == s.kind,
                _ => continue,
            };
            if s.visible(world, self.pos, eye) {
                if peer {
                    group.peers.push(s.uid);
                } else {
                    group.rivals += 1;
                }
            }
        }
        group.peers.sort_unstable();
    }

    pub(super) fn start_retreat(&mut self, foe: Foe, rng: &mut Rng) {
        let n = self.nether.as_mut().unwrap();
        n.flee_from = Some(foe);
        n.flee_left = (100 + rng.next_int(301)) as f32 / 20.0;
        n.foe = None;
        n.goal = Goal::None;
        n.sense_timer = 0.0;
        if self.kind == MobKind::Piglin {
            n.hunt_cooldown = (600 + rng.next_int(1801)) as f32 / 20.0;
        }
        self.stop_brain_walk();
    }
}

impl Entities {
    /// HoglinAi.onHitTarget runs when the adult swings at the piglin,
    /// before even the hurt cooldown can reject the blow.
    pub(super) fn hoglin_strike(&mut self, attacker: u32, target: u32, at: DVec3) {
        if let Some(i) = self.mobs.iter().position(|m| m.uid == attacker && m.kind == MobKind::Hoglin)
            && !self.mobs[i].baby
            && self.mobs[i].nether.as_ref().is_some_and(|n| n.group.outnumbered())
        {
            self.retreat_together(i, Foe::Mob(target), at);
        }
    }

    /// The sender flees this threat. Each visible adult of its own kind
    /// compares the new threat to the one it is already fighting or avoiding.
    pub(super) fn retreat_together(&mut self, index: usize, foe: Foe, at: DVec3) {
        self.mobs[index].start_retreat(foe, &mut self.rng);
        self.for_visible_peers(index, |m, rng| {
            let nearest = match m.nether.as_ref().unwrap().goal {
                Goal::Attack { foe, pos } | Goal::Flee(Flee::Threat(foe, pos))
                    if pos.distance_squared(m.pos) < at.distance_squared(m.pos) =>
                {
                    foe
                }
                _ => foe,
            };
            m.start_retreat(nearest, rng);
        });
    }

    /// Rally only members of this mob's own species in its visible
    /// adult list. Recheck the uid, age and lifetime at delivery.
    pub(super) fn for_visible_peers(&mut self, index: usize, mut update: impl FnMut(&mut Mob, &mut Rng)) {
        let (left, rest) = self.mobs.split_at_mut(index);
        let (sender, right) = rest.split_first_mut().unwrap();
        let group = &sender.nether.as_ref().unwrap().group;
        if group.peers.is_empty() {
            return;
        }
        for m in left.iter_mut().chain(right) {
            if m.kind == sender.kind
                && !m.baby
                && m.alive()
                && m.simulation_active
                && group.peers.binary_search(&m.uid).is_ok()
            {
                update(m, &mut self.rng);
            }
        }
    }
}
