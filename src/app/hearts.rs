//! v1.0 R2: the health hearts as Java 26.3's `Hud.extractPlayerHealth` and
//! `extractHearts` lay them out: the heart style (`Hud.HeartType.forPlayer`:
//! poisoned, withered, frozen or normal, with hardcore sprites in a hardcore
//! world), the blink after a change of health (the lost hearts flash for a
//! second, the containers with them), Regeneration's travelling bump and the
//! low-health jitter, drawn from the last container to the first.
//!
//! The state is the client's: `Hud.lastHealth`, `displayHealth`,
//! `lastHealthTime`, `healthBlinkTime` and `tickCount`, and the local
//! player's `damageCooldownTime` as `LocalPlayer.hurtTo` sets it. It is
//! advanced once a client tick ([`Hearts::tick`]) and never saved.
use std::time::{Duration, Instant};

/// `Hud.HeartType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HeartType {
    Container,
    Normal,
    Poisoned,
    Withered,
    Absorbing,
    Frozen,
}

impl HeartType {
    /// `Hud.HeartType.forPlayer`: Poison first, then Wither, then fully
    /// frozen.
    pub(super) fn for_player(poisoned: bool, withered: bool, frozen: bool) -> Self {
        if poisoned {
            Self::Poisoned
        } else if withered {
            Self::Withered
        } else if frozen {
            Self::Frozen
        } else {
            Self::Normal
        }
    }
}

/// One `extractHeart` call: a sprite at a container's place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Sprite {
    /// Column 0..10 from the left.
    pub column: u32,
    /// The container's row, 0 at the bottom.
    pub row: u32,
    /// Pixels down from the row's line (the jitter and the bump, -2..=1).
    pub dy: i32,
    pub kind: HeartType,
    pub half: bool,
    pub blinking: bool,
}

/// What the player shows the hearts for this frame.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Body {
    pub health: f32,
    /// `getAttributeValue(MAX_HEALTH)`.
    pub max_health: f32,
    pub absorption: f32,
    pub poisoned: bool,
    pub withered: bool,
    pub frozen: bool,
    pub regenerating: bool,
}

/// The hearts' layout for a frame.
#[derive(Debug, Default)]
pub(super) struct Layout {
    /// `numHealthRows`, at least 1.
    pub rows: u32,
    /// `healthRowHeight`, the pixels between rows.
    pub row_step: i32,
    /// In Java's drawing order.
    pub sprites: Vec<Sprite>,
}

/// `Hud`'s health fields and the local player's hurt cooldown.
#[derive(Clone, Debug, Default)]
pub(super) struct Hearts {
    /// `Hud.tickCount`.
    tick_count: u32,
    /// `lastHealth`, the health seen at the last tick, rounded up.
    last_health: i32,
    /// `displayHealth`, the health a second ago (the blinking hearts).
    display_health: i32,
    last_health_time: Option<Instant>,
    /// `healthBlinkTime`, in `tick_count` ticks.
    health_blink_time: u32,
    /// `LocalPlayer.damageCooldownTime`, set by `hurtTo` and counted down
    /// each tick.
    cooldown: u32,
    /// The exact health `hurtTo` last saw.
    raw_health: f32,
    /// `flashOnSetHealth`: false for a new body's first health (joining,
    /// respawning), which sets no cooldown.
    flash: bool,
}

impl Hearts {
    /// One client tick: `LocalPlayer.hurtTo` for a changed health, the
    /// cooldown's count down, then `Gui.tick`'s count and
    /// `extractPlayerHealth`'s bookkeeping. `alive` false (the death screen)
    /// makes the next body a new one, as a respawn's new `LocalPlayer` is.
    pub(super) fn tick(&mut self, health: f32, alive: bool, now: Instant) {
        if health != self.raw_health {
            if self.flash {
                // `hurtTo`: a loss sets 20, a gain 10.
                self.cooldown = if health < self.raw_health { 20 } else { 10 };
            }
            self.flash = true;
        }
        if !alive {
            self.flash = false;
        }
        self.raw_health = health;
        self.cooldown = self.cooldown.saturating_sub(1);
        self.tick_count = self.tick_count.wrapping_add(1);
        let current = health.ceil() as i32;
        if current < self.last_health && self.cooldown > 0 {
            self.last_health_time = Some(now);
            self.health_blink_time = self.tick_count + 20;
        } else if current > self.last_health && self.cooldown > 0 {
            self.last_health_time = Some(now);
            self.health_blink_time = self.tick_count + 10;
        }
        if self.last_health_time.is_none_or(|t| now.saturating_duration_since(t) > Duration::from_millis(1000)) {
            self.display_health = current;
            self.last_health_time = Some(now);
        }
        self.last_health = current;
    }

    /// Whether the hearts show their blinking sprites this tick.
    pub(super) fn blinking(&self) -> bool {
        self.health_blink_time > self.tick_count && (self.health_blink_time - self.tick_count) / 3 % 2 == 1
    }

    /// `extractPlayerHealth` and `extractHearts` for `body`.
    pub(super) fn layout(&self, body: Body) -> Layout {
        let current = body.health.ceil() as i32;
        let old = self.display_health;
        let blink = self.blinking();
        let max_health = body.max_health.max(old.max(current) as f32);
        let absorption = body.absorption.ceil() as i32;
        let rows = (((max_health + absorption as f32) / 2.0 / 10.0).ceil() as u32).max(1);
        let row_step = (10 - (rows as i32 - 2)).max(3);
        // `this.random.setSeed(this.tickCount * 312871)`, an int product.
        let mut random = crate::enchant::JavaRandom::new(i64::from((self.tick_count as i32).wrapping_mul(312871)));
        let bump = body.regenerating.then(|| self.tick_count as i32 % (max_health + 5.0).ceil() as i32);
        let kind = HeartType::for_player(body.poisoned, body.withered, body.frozen);
        let health_containers = (max_health / 2.0).ceil() as i32;
        let absorption_containers = (absorption as f32 / 2.0).ceil() as i32;
        let mut sprites = Vec::new();
        for index in (0..health_containers + absorption_containers).rev() {
            let (row, column) = ((index / 10) as u32, (index % 10) as u32);
            let mut dy = 0;
            if current + absorption <= 4 {
                dy += random.next_bounded(2);
            }
            if index < health_containers && Some(index) == bump {
                dy -= 2;
            }
            let mut push = |kind, half, blinking| sprites.push(Sprite { column, row, dy, kind, half, blinking });
            push(HeartType::Container, false, blink);
            let halves = index * 2;
            if index >= health_containers {
                let absorbed = halves - health_containers * 2;
                if absorbed < absorption {
                    let shown = if kind == HeartType::Withered { kind } else { HeartType::Absorbing };
                    push(shown, absorbed + 1 == absorption, false);
                }
            }
            if blink && halves < old {
                push(kind, halves + 1 == old, true);
            }
            if halves < current {
                push(kind, halves + 1 == current, false);
            }
        }
        Layout { rows, row_step, sprites }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(health: f32) -> Body {
        Body { health, max_health: 20.0, ..Body::default() }
    }

    fn settled(health: f32) -> (Hearts, Instant) {
        let mut h = Hearts::default();
        let start = Instant::now();
        for i in 0..40 {
            h.tick(health, true, start + Duration::from_millis(50 * i));
        }
        (h, start + Duration::from_millis(50 * 40))
    }

    #[test]
    fn styles_follow_hud_heart_type_for_player() {
        assert_eq!(HeartType::for_player(true, true, true), HeartType::Poisoned);
        assert_eq!(HeartType::for_player(false, true, true), HeartType::Withered);
        assert_eq!(HeartType::for_player(false, false, true), HeartType::Frozen);
        assert_eq!(HeartType::for_player(false, false, false), HeartType::Normal);
        let (h, _) = settled(20.0);
        let l = h.layout(Body { poisoned: true, ..body(20.0) });
        assert!(l.sprites.iter().filter(|s| s.kind != HeartType::Container).all(|s| s.kind == HeartType::Poisoned));
        // Withered absorption hearts take the withered sprite; others gold.
        let l = h.layout(Body { withered: true, absorption: 4.0, ..body(20.0) });
        assert_eq!(l.sprites.iter().filter(|s| s.row == 1 && s.kind == HeartType::Withered).count(), 2);
        let l = h.layout(Body { absorption: 3.0, ..body(20.0) });
        let gold: Vec<_> = l.sprites.iter().filter(|s| s.kind == HeartType::Absorbing).collect();
        assert_eq!(gold.len(), 2);
        assert_eq!(gold.iter().filter(|s| s.half).count(), 1);
    }

    /// A hit's lost hearts blink for 20 ticks, alternating every three, and
    /// the containers with them; nothing jitters above 4 health.
    #[test]
    fn a_loss_blinks_the_lost_hearts_for_a_second() {
        let (mut h, now) = settled(20.0);
        assert!(!h.blinking());
        h.tick(15.0, true, now);
        let mut blinks = Vec::new();
        for i in 1..=24 {
            blinks.push(h.blinking());
            let l = h.layout(body(15.0));
            if h.blinking() {
                // Old health 20: ten blinking hearts, then 7.5 current on top.
                assert_eq!(l.sprites.iter().filter(|s| s.blinking && s.kind == HeartType::Normal).count(), 10);
                assert!(l.sprites.iter().filter(|s| s.kind == HeartType::Container).all(|s| s.blinking));
            }
            assert_eq!(l.sprites.iter().filter(|s| !s.blinking && s.kind == HeartType::Normal).count(), 8);
            assert!(l.sprites.iter().all(|s| s.dy == 0));
            h.tick(15.0, true, now + Duration::from_millis(50 * i));
        }
        // `(healthBlinkTime - tickCount) / 3 % 2 == 1` over the 20 ticks.
        let expected: Vec<bool> = (0..24).map(|t: u32| t < 20 && (20 - t) / 3 % 2 == 1).collect();
        assert_eq!(blinks, expected);
    }

    /// A gain blinks for 10 ticks; a respawn's first health doesn't blink.
    #[test]
    fn a_gain_blinks_briefly_and_a_respawn_not_at_all() {
        let (mut h, now) = settled(10.0);
        h.tick(11.0, true, now);
        assert!((0..10).any(|_| {
            let b = h.blinking();
            h.tick(11.0, true, now);
            b
        }));
        // The fatal hit blinks; the death screen outlasts it.
        let (mut h, now) = settled(4.0);
        for _ in 0..40 {
            h.tick(0.0, false, now);
        }
        h.tick(20.0, true, now);
        for _ in 0..20 {
            assert!(!h.blinking());
            h.tick(20.0, true, now);
        }
    }

    /// Regeneration raises one container two pixels, moving one a tick
    /// along `ceil(maxHealth + 5)` places; at 4 health or less the hearts
    /// jitter down by 0 or 1 from `Random(tickCount * 312871)`.
    #[test]
    fn regeneration_bumps_and_low_health_jitters() {
        let (h, _) = settled(20.0);
        let l = h.layout(Body { regenerating: true, ..body(20.0) });
        let bumped: Vec<_> = l.sprites.iter().filter(|s| s.dy == -2).collect();
        let index = (h.tick_count % 25) as u32;
        if index < 10 {
            assert!(bumped.iter().all(|s| s.column == index && s.row == 0) && !bumped.is_empty());
        } else {
            assert!(bumped.is_empty());
        }
        let l = h.layout(body(4.0));
        let mut random = crate::enchant::JavaRandom::new(i64::from((h.tick_count as i32).wrapping_mul(312871)));
        let containers: Vec<_> = l.sprites.iter().filter(|s| s.kind == HeartType::Container).collect();
        assert_eq!(containers.len(), 10);
        for c in containers {
            assert_eq!(c.dy, random.next_bounded(2));
        }
    }

    /// Rows close up as `max(10 - (rows - 2), 3)` with Health Boost and
    /// absorption; the containers count `ceil(maxHealth / 2)`.
    #[test]
    fn rows_follow_max_health_and_absorption() {
        let (h, _) = settled(20.0);
        let l = h.layout(Body { max_health: 40.0, absorption: 16.0, ..body(20.0) });
        assert_eq!((l.rows, l.row_step), (3, 9));
        assert_eq!(l.sprites.iter().filter(|s| s.kind == HeartType::Container).count(), 28);
    }
}
