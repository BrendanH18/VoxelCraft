//! Original box models, in sixteenths of a block. Shared animation state is
//! read directly, keeping the entity pass allocation-free per mob.
use super::*;
pub(super) const COLLAR: [u8; 3] = [255, 0, 254];
pub(super) fn pose(m: &Mob, time: f32, alpha: f32) -> Parts {
    match m.kind {
        // v1.0 gap Track 7e: `AdultFoxModel` and its states.
        MobKind::Fox => super::fox_model::adult(m, time, alpha),
        // v1.5 Track 1: `AdultWolfModel`, textured with its coat.
        MobKind::Wolf => super::wolf::adult(m),
        MobKind::Rabbit => super::rigged::rabbit::pose(m, alpha),
        _ => Parts::new(),
    }
}

pub(super) fn colour(m: &Mob, c: &mut Cuboid) {
    let Some(a) = m.animal.as_ref() else { return };
    if c.color == COLLAR {
        c.color = a.collar.rgb();
    }
    if m.kind == MobKind::Rabbit {
        rabbit_colour(m, a.variant, c);
    }
}

/// A rabbit's coat by `Rabbit.Variant` id (v1.1 Track 4: Java's ids, each
/// coat its texture's main colour: brown, white, black, white splotched
/// (its dark patches aren't drawn), gold, salt), white rabbits' and the
/// killer bunny's red eyes, and `RabbitRenderer`'s two specials: the
/// killer bunny (`rabbit_caerbannog`: a pinkish white with a bloodied
/// mouth) and any rabbit named "Toast" (`rabbit_toast`, drawn over every
/// variant: its black coat).
fn rabbit_colour(m: &Mob, variant: u8, c: &mut Cuboid) {
    let evil = variant == crate::entity::mob::rabbit_evil();
    let toast = m.name.as_str() == Some("Toast");
    match c.color {
        // The coat.
        [158, 123, 88] => {
            c.color = if toast {
                [54, 50, 49]
            } else if evil {
                [244, 228, 228]
            } else {
                [[158, 123, 88], [232, 228, 228], [36, 33, 38], [232, 228, 228], [247, 227, 173], [152, 138, 114]]
                    [usize::from(variant) % 6]
            };
        }
        // The eyes.
        [30, 28, 26] if !toast && (variant == 1 || evil) => c.color = [176, 40, 44],
        // The mouth and nose.
        [120, 90, 84] | [218, 170, 166] if !toast && evil => c.color = [222, 92, 90],
        _ => {}
    }
}
