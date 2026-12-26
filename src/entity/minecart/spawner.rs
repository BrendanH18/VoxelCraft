//! A spawner minecart owns its own BaseSpawner state. Moving to another
//! cell neither resets the delay nor shares it with another spawner.

use crate::entity::{MobKind, Rng};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cage {
    pub mob: Option<MobKind>,
    pub delay: i16,
    pub min_delay: i16,
    pub max_delay: i16,
    pub spawn_count: i16,
    pub max_nearby: i16,
    pub player_range: i16,
    pub spawn_range: i16,
}

impl Default for Cage {
    fn default() -> Self {
        Self {
            mob: None,
            delay: 20,
            min_delay: 200,
            max_delay: 800,
            spawn_count: 4,
            max_nearby: 6,
            player_range: 16,
            spawn_range: 4,
        }
    }
}

impl Cage {
    pub(in crate::entity) fn reset(&mut self, rng: &mut Rng) {
        let span = i32::from(self.max_delay) - i32::from(self.min_delay);
        self.delay = if span > 0 {
            (i32::from(self.min_delay) + rng.next_int(span as u32) as i32) as i16
        } else {
            self.min_delay
        };
    }

    /// One extra field, only for the new cart kind, before the optional
    /// display and portal fields.
    pub(super) fn field(self) -> String {
        format!(
            ",{}:{}:{}:{}:{}:{}:{}:{}",
            self.mob.map_or("", MobKind::name),
            self.delay,
            self.min_delay,
            self.max_delay,
            self.spawn_count,
            self.max_nearby,
            self.player_range,
            self.spawn_range
        )
    }

    pub(super) fn parse(s: &str) -> Option<Self> {
        let mut fields = s.split(':');
        let id = fields.next()?;
        let cage = Self {
            mob: if id.is_empty() { None } else { Some(MobKind::from_name(id)?) },
            delay: fields.next()?.parse().ok()?,
            min_delay: fields.next()?.parse().ok()?,
            max_delay: fields.next()?.parse().ok()?,
            spawn_count: fields.next()?.parse().ok()?,
            max_nearby: fields.next()?.parse().ok()?,
            player_range: fields.next()?.parse().ok()?,
            spawn_range: fields.next()?.parse().ok()?,
        };
        fields.next().is_none().then_some(cage)
    }
}
