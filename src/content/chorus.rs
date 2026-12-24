//! v0.16 Track A's items (BLD-01b, MOB-04b): chorus fruit, popped chorus
//! fruit and the shulker shell, items 1660–1662 of Track A's reservation
//! 1660–1674 (1663–1674 stay unregistered).
//!
//! Java 26.3 references: `Items.CHORUS_FRUIT` (`Foods.CHORUS_FRUIT`:
//! nutrition 4, saturation modifier 0.3, `alwaysEdible`;
//! `Consumables.CHORUS_FRUIT`: the default food consumable with
//! `TeleportRandomlyConsumeEffect`; `useCooldown(1.0F)`),
//! `TeleportRandomlyConsumeEffect.apply` (16 tries over a 16-block cube)
//! and `LivingEntity.randomTeleport`; `recipe/popped_chorus_fruit.json`
//! (smelting, 200 ticks, 0.1 experience); `Items.SHULKER_SHELL`.
use glam::DVec3;

use crate::{
    item::{Item, ItemInfo, ItemKind, Sprite},
    physics::Shape,
    world::{World, block::Block},
};

pub const CHORUS_FRUIT: Item = Item(1660);
pub const POPPED_CHORUS_FRUIT: Item = Item(1661);
pub const SHULKER_SHELL: Item = Item(1662);
pub const FIRST: u16 = 1660;
pub const END: u16 = 1663;
const _: () = assert!(FIRST >= 1660 && END <= 1675);

/// `Foods.CHORUS_FRUIT`: 4 hunger, saturation 4 × 0.3 × 2.
pub const NUTRITION: u8 = 4;
pub const SATURATION: f32 = crate::item::saturation_by_modifier(NUTRITION, 0.3);
/// `useCooldown(1.0F)`: seconds before another can be eaten.
pub const COOLDOWN: f32 = 1.0;
/// `TeleportRandomlyConsumeEffect.DEFAULT_DIAMETER` and its tries.
pub const DIAMETER: f64 = 16.0;
pub const TRIES: u32 = 16;

pub fn items() -> impl Iterator<Item = Item> {
    (FIRST..END).map(Item)
}

pub fn is_item(item: Item) -> bool {
    (FIRST..END).contains(&item.0)
}

pub(crate) fn item_info(item: Item) -> Option<ItemInfo> {
    Some(match item {
        CHORUS_FRUIT => ItemInfo {
            name: "chorus fruit",
            kind: ItemKind::Food { hunger: NUTRITION, saturation: SATURATION },
            max_stack: 64,
            sprite: Sprite::Lump([150, 102, 150]),
        },
        POPPED_CHORUS_FRUIT => ItemInfo {
            name: "popped chorus fruit",
            kind: ItemKind::Material,
            max_stack: 64,
            sprite: Sprite::Lump([196, 160, 196]),
        },
        SHULKER_SHELL => ItemInfo {
            name: "shulker shell",
            kind: ItemKind::Material,
            max_stack: 64,
            sprite: Sprite::Lump([150, 106, 150]),
        },
        _ => return None,
    })
}

/// The item's inventory icon layer.
pub fn icon_layer(item: Item) -> Option<u16> {
    is_item(item).then(|| crate::world::end_blocks::ICON_TEX + item.0 - FIRST)
}

/// Original icons: a knobbly violet fruit, the same puffed pale, and a
/// purple shell half with a lighter rim.
pub fn icon_pixel(i: u16, x: usize, y: usize) -> [u8; 4] {
    let (dx, dy) = (x as f32 - 7.5, y as f32 - 8.0);
    match i {
        0 | 1 => {
            // Three lobes around a stalk.
            let lobe = |cx: f32, cy: f32, r: f32| (dx - cx).powi(2) + (dy - cy).powi(2) <= r * r;
            let body = lobe(0.0, 1.5, 4.5) || lobe(-3.0, -1.5, 3.0) || lobe(3.0, -1.5, 3.0);
            let stalk = (7..=8).contains(&x) && (1..=3).contains(&y);
            if stalk {
                return [96, 64, 70, 255];
            }
            if !body {
                return [0, 0, 0, 0];
            }
            let speck = (x * 7 + y * 3).is_multiple_of(5);
            let lit = dx + dy < -2.0;
            let base: [i32; 3] = if i == 0 { [136, 90, 140] } else { [214, 178, 214] };
            let d = if speck {
                -26
            } else if lit {
                22
            } else {
                0
            };
            [
                (base[0] + d).clamp(0, 255) as u8,
                (base[1] + d).clamp(0, 255) as u8,
                (base[2] + d).clamp(0, 255) as u8,
                255,
            ]
        }
        _ => {
            // A dome seen from the side.
            let r = (dx * dx / 49.0 + (dy - 3.0).powi(2) / 36.0).sqrt();
            if r > 1.0 || dy > 4.0 {
                return [0, 0, 0, 0];
            }
            let rim = r > 0.82 || dy > 2.5;
            let ridge = (x + y).is_multiple_of(4);
            let c: [u8; 3] = if rim {
                [196, 156, 196]
            } else if ridge {
                [122, 82, 128]
            } else {
                [150, 106, 154]
            };
            [c[0], c[1], c[2], 255]
        }
    }
}

/// `LivingEntity.randomTeleport` aimed at `(x, y, z)`: down from there to
/// the first `#entities_can_teleport_to` block, then the body must fit
/// there, out of liquid. Returns the new feet.
///
/// v1.2 Track 4: `level.noCollision(aabb)` also asks the entities a box
/// collides with (`blocked`, `canBeCollidedWith(null)`: boats, living
/// shulkers, still happy ghasts).
pub fn random_teleport(
    world: &World,
    target: DVec3,
    shape: Shape,
    blocked: &dyn Fn(DVec3, DVec3) -> bool,
) -> Option<DVec3> {
    world.get_block(target.floor().as_ivec3())?;
    consumable_landing(world, target, shape, world.min_y(), blocked)
}

/// Both players and foxes eat chorus fruit. Java's avoidance tag has
/// no built-in entries but a pack may supply the file.
pub(crate) fn consumable_landing<W: crate::physics::BlockSource + ?Sized>(
    world: &W,
    target: DVec3,
    shape: Shape,
    min_y: i32,
    blocked: impl FnOnce(DVec3, DVec3) -> bool,
) -> Option<DVec3> {
    fn forbidden(b: Block) -> bool {
        use crate::datapack::game_tags::{BlockTag, block};
        block(BlockTag::ConsumableDoesNotTeleportTo, b) == Some(true)
    }
    let mut pos = target.floor().as_ivec3();
    let mut y = target.y;
    while pos.y > min_y {
        pos.y -= 1;
        if let Some(state) = world.block(pos).filter(|&b| crate::physics::teleport_floor(b)) {
            if forbidden(state) {
                return None;
            }
            let to = DVec3::new(target.x, y, target.z);
            let (min, max) = shape.aabb(to);
            let fits = !crate::physics::overlaps_solid(world, to, shape)
                && !blocked(min, max)
                && !crate::physics::touches_block(world, to, shape, |b| {
                    b.is_fluid() || b.holds_water() || forbidden(b)
                });
            return fits.then_some(to);
        }
        y -= 1.0;
    }
    None
}

/// `TeleportRandomlyConsumeEffect.apply`: up to 16 tries at a random spot
/// within 8 blocks on each axis (the height clamped to the dimension's
/// logical height), the first that [`random_teleport`] accepts. `next` is
/// `random.nextDouble()`.
pub fn teleport_target(
    world: &World,
    from: DVec3,
    shape: Shape,
    next: &mut impl FnMut() -> f64,
    blocked: &dyn Fn(DVec3, DVec3) -> bool,
) -> Option<DVec3> {
    teleport_target_within(world, from, shape, DIAMETER, next, blocked)
}

/// [`teleport_target`] with a stack's own `diameter`.
pub fn teleport_target_within(
    world: &World,
    from: DVec3,
    shape: Shape,
    diameter: f64,
    next: &mut impl FnMut() -> f64,
    blocked: &dyn Fn(DVec3, DVec3) -> bool,
) -> Option<DVec3> {
    // v1.2 Track 4: `getMinY() + getLogicalHeight() - 1` (the Nether's 127,
    // not its 255 build top).
    let floor = world.min_y();
    let (lo, hi) = (f64::from(floor), f64::from(floor + world.generator.dimension.logical_height() - 1));
    for _ in 0..TRIES {
        let x = from.x + (next() - 0.5) * diameter;
        let y = (from.y + (next() - 0.5) * diameter).clamp(lo, hi);
        let z = from.z + (next() - 0.5) * diameter;
        if let Some(to) = random_teleport(world, DVec3::new(x, y, z), shape, blocked) {
            return Some(to);
        }
    }
    None
}

/// v1.2 Track 5 (UX-02): what a player's chorus fruit teleport from `from`
/// to `to` (feet) shows after `TeleportRandomlyConsumeEffect.apply` has
/// moved them: `randomTeleport`'s entity event 46, whose `xo` → `x` the
/// teleport's position packet has already set to the landing on the
/// eater's client (`setValuesFromPositionPacket`), and the effect's level
/// event 2017 from the block left to the block reached. Its sound,
/// `CHORUS_FRUIT_TELEPORT` (`PLAYERS`, 1, 1), plays at `to` for everyone.
pub fn teleport_effects(from: DVec3, to: DVec3, shape: Shape) -> [crate::particles::Request; 2] {
    use crate::particles::Request;
    [
        Request::EntityTeleport {
            old: to,
            new: to,
            width: (shape.half_width * 2.0) as f32,
            height: shape.height as f32,
        },
        Request::BlockTeleport { from: from.floor().as_ivec3(), to: to.floor().as_ivec3() },
    ]
}

#[cfg(test)]
mod teleport_tests {
    use super::*;

    /// v1.2 Track 5 (UX-02): the eater's own events: the portal particles
    /// round where they landed, and the trail between the two blocks.
    #[test]
    fn a_chorus_teleport_shows_javas_two_events_at_the_landing() {
        use crate::particles::Request;
        let (from, to) = (DVec3::new(0.5, 70.0, 0.5), DVec3::new(-3.2, 66.0, 5.9));
        let [entity, block] = teleport_effects(from, to, crate::player::SHAPE);
        let Request::EntityTeleport { old, new, width, height } = entity else { panic!("{entity:?}") };
        assert_eq!((old, new), (to, to));
        assert!((width - 0.6).abs() < 1e-6 && (height - 1.8).abs() < 1e-6, "{width} {height}");
        let Request::BlockTeleport { from: a, to: b } = block else { panic!("{block:?}") };
        assert_eq!((a, b), (glam::IVec3::new(0, 70, 0), glam::IVec3::new(-4, 66, 5)));
        assert_eq!(entity.pos(), to);
    }
}
