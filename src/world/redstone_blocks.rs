//! Append-only redstone state registry. Wire connections are derived from
//! neighbours, avoiding redundant saved state and texture layers; repeater
//! locks are stored (v1.0 second gap round R15, [`LOCKED_FIRST`]).
use super::block::{Block, Facing, RenderKind, tex};

pub const WIRE: Block = Block(1100);
pub const LEVER: Block = Block(1116);
pub const STONE_BUTTON: Block = Block(1128);
pub const WOOD_BUTTON: Block = Block(1140);
pub const TORCH: Block = Block(1152);
pub const REPEATER: Block = Block(1162);
pub const COMPARATOR: Block = Block(1194);
pub const LAMP: Block = Block(1210);
pub const REDSTONE_BLOCK: Block = Block(1212);
pub const STONE_PLATE: Block = Block(1213);
pub const WOOD_PLATE: Block = Block(1215);
pub const LIGHT_PLATE: Block = Block(1217);
pub const HEAVY_PLATE: Block = Block(1233);
pub const IRON_DOOR: Block = Block(1249);
pub const IRON_TRAPDOOR: Block = Block(1265);
pub const DAYLIGHT: Block = Block(1281);
pub const TARGET: Block = Block(1313);
pub const WOOD_TRAPDOOR: Block = Block(1437);
pub const PISTON: Block = Block(1329);
pub const STICKY_PISTON: Block = Block(1341);
pub const OBSERVER: Block = Block(1365);
pub const DISPENSER: Block = Block(1377);
pub const DROPPER: Block = Block(1383);
pub const HOPPER: Block = Block(1389);
pub const MOVING: Block = Block(1470);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Component {
    Wire(u8),
    Lever { mount: u8, on: bool },
    Button { mount: u8, on: bool, wood: bool },
    Torch { mount: u8, lit: bool },
    Repeater { facing: Facing, delay: u8, on: bool },
    Comparator { facing: Facing, subtract: bool, on: bool },
    Lamp(bool),
    Source,
    Plate { kind: u8, power: u8 },
    IronDoor { facing: Facing, open: bool, upper: bool },
    Trapdoor { facing: Facing, open: bool, top: bool, iron: bool },
    Daylight { power: u8, inverted: bool },
    Target(u8),
    GlowingOre(bool),
    Piston { facing: u8, sticky: bool, extended: bool },
    PistonHead { facing: u8, sticky: bool },
    Observer { facing: u8, on: bool },
    Moving,
    Dispenser { facing: u8, dropper: bool },
    Hopper { facing: u8, disabled: bool },
}

pub const fn wire(power: u8) -> Block {
    Block(1100 + power as u16)
}
pub const fn lever(mount: u8, on: bool) -> Block {
    if mount >= 6 {
        return super::mount_states::lever(mount, on);
    }
    Block(1116 + mount as u16 * 2 + on as u16)
}
pub const fn button(mount: u8, on: bool, wood: bool) -> Block {
    if mount >= 6 {
        return super::mount_states::button(mount, on, wood);
    }
    Block(1128 + wood as u16 * 12 + mount as u16 * 2 + on as u16)
}
pub const fn torch(mount: u8, lit: bool) -> Block {
    Block(1152 + mount as u16 * 2 + !lit as u16)
}
pub const fn repeater(facing: Facing, delay: u8, on: bool) -> Block {
    Block(1162 + on as u16 * 16 + (delay as u16 - 1) * 4 + facing as u16)
}
pub const fn comparator(facing: Facing, subtract: bool, on: bool) -> Block {
    Block(1194 + on as u16 * 8 + subtract as u16 * 4 + facing as u16)
}
pub const fn plate(kind: u8, power: u8) -> Block {
    match kind {
        0 => Block(1213 + (power > 0) as u16),
        1 => Block(1215 + (power > 0) as u16),
        2 => Block(1217 + power as u16),
        _ => Block(1233 + power as u16),
    }
}
pub const fn iron_door(facing: Facing, open: bool, upper: bool) -> Block {
    Block(1249 + facing as u16 + open as u16 * 4 + upper as u16 * 8)
}
pub const fn trapdoor(facing: Facing, open: bool, top: bool, iron: bool) -> Block {
    Block(if iron { 1265 } else { 1437 } + facing as u16 + open as u16 * 4 + top as u16 * 8)
}
pub const fn daylight(power: u8, inverted: bool) -> Block {
    Block(1281 + power as u16 + inverted as u16 * 16)
}
pub const fn target(power: u8) -> Block {
    Block(1313 + power as u16)
}
pub const fn dot(power: u8) -> Block {
    Block(1453 + power as u16)
}

/// Six directions share the existing horizontal Facing order, then up/down.
pub fn direction(facing: u8) -> glam::IVec3 {
    match facing {
        4 => glam::IVec3::Y,
        5 => glam::IVec3::NEG_Y,
        _ => Facing::ALL[facing as usize].offset(),
    }
}
pub const fn piston(facing: u8, sticky: bool, extended: bool) -> Block {
    Block(1329 + sticky as u16 * 12 + extended as u16 * 6 + facing as u16)
}
pub const fn piston_head(facing: u8, sticky: bool) -> Block {
    Block(1353 + sticky as u16 * 6 + facing as u16)
}
pub const fn observer(facing: u8, on: bool) -> Block {
    Block(1365 + on as u16 * 6 + facing as u16)
}

pub const fn dispenser(facing: u8, dropper: bool) -> Block {
    Block(1377 + dropper as u16 * 6 + facing as u16)
}
/// Hopper facing 0..3 is horizontal, 4 is downward.
pub const fn hopper(facing: u8, disabled: bool) -> Block {
    Block(1389 + disabled as u16 * 5 + (facing as u16 + 1) % 5)
}
pub fn hopper_direction(facing: u8) -> glam::IVec3 {
    if facing == 4 { glam::IVec3::NEG_Y } else { direction(facing) }
}

/// v1.0 second gap round R15 (AUT-01a): Java's `locked=true` repeaters,
/// stored as `RepeaterBlock.updateShape` and `getStateForPlacement` keep
/// them, in the unlocked states' layout (on, then delay, then facing) from
/// 14270 (the track's reserved 14270–14301). Every rule but the lock reads
/// them as their unlocked twin.
pub const LOCKED_FIRST: u16 = 14270;
pub const LOCKED_LAST: u16 = LOCKED_FIRST + 31;

/// The unlocked repeater state a locked one stands for.
pub const fn locked_twin(id: u16) -> Option<u16> {
    if id >= LOCKED_FIRST && id <= LOCKED_LAST { Some(id - LOCKED_FIRST + REPEATER.0) } else { None }
}

/// Whether `b` is a locked repeater.
pub const fn is_locked(b: Block) -> bool {
    locked_twin(b.0).is_some()
}

/// Repeater `b` with its `locked` property set; any other block unchanged.
pub const fn with_lock(b: Block, locked: bool) -> Block {
    let id = match locked_twin(b.0) {
        Some(id) => id,
        None if b.0 >= REPEATER.0 && b.0 < REPEATER.0 + 32 => b.0,
        None => return b,
    };
    Block(if locked { id - REPEATER.0 + LOCKED_FIRST } else { id })
}

pub const fn component(b: Block) -> Option<Component> {
    if let Some(id) = locked_twin(b.0) {
        return component(Block(id));
    }
    // A wet trapdoor is the trapdoor (BLD-04f waterlog partner).
    let b = Block(super::waterlog::canonical(b.0));
    // Crimson and warped trapdoors, buttons and plates act as their oak twins.
    if let Some((oak, _)) = super::nether_biome_blocks::switch_oak(b.0) {
        return component(oak);
    }
    // So do copper trapdoors (`world::copper`), wet or dry.
    if let Some(oak) = super::copper::trapdoor_twin(b.0) {
        return component(oak);
    }
    let id = b.0;
    Some(match id {
        1100..=1115 => Component::Wire((id - 1100) as u8),
        1453..=1468 => Component::Wire((id - 1453) as u8),
        1116..=1127 => Component::Lever { mount: ((id - 1116) / 2) as u8, on: id % 2 == 1 },
        1128..=1151 => Component::Button { mount: ((id - 1128) % 12 / 2) as u8, on: id % 2 == 1, wood: id >= 1140 },
        1152..=1161 => Component::Torch { mount: ((id - 1152) / 2) as u8, lit: id.is_multiple_of(2) },
        1162..=1193 => Component::Repeater {
            facing: Facing::ALL[((id - 1162) % 4) as usize],
            delay: (((id - 1162) % 16 / 4) + 1) as u8,
            on: id >= 1178,
        },
        1194..=1209 => Component::Comparator {
            facing: Facing::ALL[((id - 1194) % 4) as usize],
            subtract: (id - 1194) % 8 >= 4,
            on: id >= 1202,
        },
        1210..=1211 => Component::Lamp(id == 1211),
        1212 => Component::Source,
        1213..=1216 => {
            Component::Plate { kind: ((id - 1213) / 2) as u8, power: if id.is_multiple_of(2) { 15 } else { 0 } }
        }
        1217..=1248 => Component::Plate { kind: ((id - 1217) / 16 + 2) as u8, power: ((id - 1217) % 16) as u8 },
        1249..=1264 => Component::IronDoor {
            facing: Facing::ALL[((id - 1249) % 4) as usize],
            open: (id - 1249) % 8 >= 4,
            upper: id >= 1257,
        },
        1265..=1280 | 1437..=1452 => {
            let i = if id < 1437 { id - 1265 } else { id - 1437 };
            Component::Trapdoor {
                facing: Facing::ALL[(i % 4) as usize],
                open: i % 8 >= 4,
                top: i >= 8,
                iron: id < 1437,
            }
        }
        1281..=1312 => Component::Daylight { power: ((id - 1281) % 16) as u8, inverted: id >= 1297 },
        1313..=1328 => Component::Target((id - 1313) as u8),
        1329..=1352 => {
            Component::Piston { facing: ((id - 1329) % 6) as u8, sticky: id >= 1341, extended: (id - 1329) % 12 >= 6 }
        }
        1353..=1364 => Component::PistonHead { facing: ((id - 1353) % 6) as u8, sticky: id >= 1359 },
        1365..=1376 => Component::Observer { facing: ((id - 1365) % 6) as u8, on: id >= 1371 },
        1470 => Component::Moving,
        1377..=1388 => Component::Dispenser { facing: ((id - 1377) % 6) as u8, dropper: id >= 1383 },
        1389..=1398 => Component::Hopper { facing: (((id - 1389) % 5 + 4) % 5) as u8, disabled: id >= 1394 },
        1435..=1436 => Component::GlowingOre(id == 1436),
        7680..=8191 => return super::mount_states::component(id),
        _ => return None,
    })
}

pub const fn base(b: Block) -> Option<Block> {
    if let Some(oak) = super::copper::trapdoor_twin(b.0) {
        return match base(oak) {
            Some(oak) => super::copper::trapdoor_reskin(b, oak),
            None => None,
        };
    }
    if let Some((oak, wood)) = super::nether_biome_blocks::switch_oak(b.0) {
        return match base(oak) {
            Some(oak) => Some(super::nether_biome_blocks::switch_reskin(oak, wood)),
            None => None,
        };
    }
    Some(match component(b) {
        Some(Component::Wire(_)) => WIRE,
        Some(Component::Lever { .. }) => LEVER,
        Some(Component::Button { wood: true, .. }) => WOOD_BUTTON,
        Some(Component::Button { .. }) => STONE_BUTTON,
        Some(Component::Torch { .. }) => TORCH,
        Some(Component::Repeater { .. }) => REPEATER,
        Some(Component::Comparator { .. }) => COMPARATOR,
        Some(Component::Lamp(_)) => LAMP,
        Some(Component::Source) => REDSTONE_BLOCK,
        Some(Component::Plate { kind, .. }) => plate(kind, 0),
        Some(Component::IronDoor { .. }) => IRON_DOOR,
        Some(Component::Trapdoor { iron, .. }) => {
            if iron {
                IRON_TRAPDOOR
            } else {
                WOOD_TRAPDOOR
            }
        }
        Some(Component::Daylight { .. }) => DAYLIGHT,
        Some(Component::Target(_)) => TARGET,
        Some(Component::Piston { sticky, .. }) => {
            if sticky {
                STICKY_PISTON
            } else {
                PISTON
            }
        }
        Some(Component::PistonHead { sticky, .. }) => piston_head(0, sticky),
        Some(Component::Observer { .. }) => OBSERVER,
        Some(Component::Moving) => MOVING,
        Some(Component::Dispenser { dropper, .. }) => {
            if dropper {
                DROPPER
            } else {
                DISPENSER
            }
        }
        Some(Component::Hopper { .. }) => HOPPER,
        Some(Component::GlowingOre(deep)) => {
            if deep {
                Block::DEEPSLATE_REDSTONE_ORE
            } else {
                Block::REDSTONE_ORE
            }
        }
        None => return None,
    })
}

/// Mount 0 is floor, 1..4 face south/north/east/west, 5 is ceiling; 6..=8
/// and 9..=11 are the floor and ceiling states facing north, east and west
/// (see `mount_states::mount_attach`). The direction to the supporting block.
pub fn support(mount: u8) -> glam::IVec3 {
    match mount {
        0 | 6..=8 => glam::IVec3::NEG_Y,
        5 | 9..=11 => glam::IVec3::Y,
        _ => -Facing::ALL[(mount - 1) as usize].offset(),
    }
}

pub const fn registry(id: u16) -> Option<(&'static str, RenderKind, [u16; 6])> {
    use RenderKind::*;
    if super::nether_biome_blocks::switch_oak(id).is_some() {
        return super::nether_biome_blocks::switch_registry(id);
    }
    let (name, kind, layer) = match component(Block(id)) {
        Some(Component::Wire(p)) => ("redstone wire", Shaped, 1100 + p as u16),
        Some(Component::Lever { .. }) => ("lever", Shaped, 1129),
        Some(Component::Button { wood: true, .. }) => ("oak button", Shaped, tex::PLANKS),
        Some(Component::Button { .. }) => ("stone button", Shaped, tex::STONE),
        Some(Component::Torch { lit, .. }) => ("redstone torch", Shaped, if lit { 1116 } else { 1117 }),
        Some(Component::Repeater { on, .. }) => ("repeater", Shaped, if on { 1119 } else { 1118 }),
        Some(Component::Comparator { on, .. }) => ("comparator", Shaped, if on { 1119 } else { 1118 }),
        Some(Component::Lamp(on)) => ("redstone lamp", Opaque, if on { 1121 } else { 1120 }),
        Some(Component::Source) => ("block of redstone", Opaque, 1122),
        Some(Component::Plate { kind, .. }) => (
            [
                "stone pressure plate",
                "oak pressure plate",
                "light weighted pressure plate",
                "heavy weighted pressure plate",
            ][kind as usize],
            Shaped,
            [tex::STONE, tex::PLANKS, tex::GOLD_BLOCK, tex::IRON_BLOCK][kind as usize],
        ),
        Some(Component::IronDoor { .. }) => ("iron door", Shaped, 1123),
        Some(Component::Trapdoor { iron, .. }) => {
            (if iron { "iron trapdoor" } else { "oak trapdoor" }, Shaped, if iron { 1123 } else { 1124 })
        }
        Some(Component::Daylight { inverted, .. }) => ("daylight detector", Shaped, if inverted { 1126 } else { 1125 }),
        Some(Component::Target(_)) => ("target", Opaque, 1127),
        Some(Component::GlowingOre(deep)) => (
            if deep { "deepslate redstone ore" } else { "redstone ore" },
            Opaque,
            if deep { tex::DEEPSLATE_REDSTONE_ORE } else { tex::REDSTONE_ORE },
        ),
        Some(Component::Piston { sticky, extended, .. }) => {
            (if sticky { "sticky piston" } else { "piston" }, if extended { Shaped } else { Opaque }, 1130)
        }
        Some(Component::PistonHead { .. }) => ("piston head", Shaped, 1130),
        Some(Component::Observer { .. }) => ("observer", Opaque, tex::STONE),
        Some(Component::Moving) => ("moving piston", Invisible, 1130),
        Some(Component::Dispenser { dropper, .. }) => {
            (if dropper { "dropper" } else { "dispenser" }, Opaque, tex::COBBLESTONE)
        }
        Some(Component::Hopper { .. }) => ("hopper", Shaped, 1138),
        None => return None,
    };
    let mut textures = [layer; 6];
    match component(Block(id)) {
        Some(Component::Dispenser { facing, dropper }) => {
            textures[texture_face(facing)] = if dropper { 1137 } else { 1136 }
        }
        Some(Component::Piston { facing, sticky, .. } | Component::PistonHead { facing, sticky }) => {
            textures[texture_face(facing)] = if sticky { 1132 } else { 1131 };
        }
        Some(Component::Observer { facing, on }) => {
            textures[texture_face(facing)] = 1133;
            textures[texture_face(opposite(facing))] = if on { 1135 } else { 1134 };
        }
        _ => {}
    }
    Some((name, kind, textures))
}

const fn texture_face(f: u8) -> usize {
    [4, 5, 0, 1, 2, 3][f as usize]
}
pub const fn opposite(f: u8) -> u8 {
    [1, 0, 3, 2, 5, 4][f as usize]
}

pub fn palette_ids() -> impl Iterator<Item = u16> {
    [1100, 1116, 1128, 1140, 1152, 1162, 1194, 1210, 1212, 1213, 1215, 1217, 1233, 1249, 1265, 1281, 1313, 1437]
        .into_iter()
        .chain([1329, 1341, 1365, 1377, 1383, 1389])
}

/// Java 26.4.1 `BlockBehaviour.Properties.isRedstoneConductor` in an
/// empty level. Full collision is the default, independently of opacity.
/// The state table is shared by redstone, chests and spawning.
#[inline]
pub fn conductor(b: Block) -> bool {
    use super::block::StateSet;
    static CONDUCTORS: std::sync::LazyLock<StateSet> = std::sync::LazyLock::new(|| {
        StateSet::of(|b| match crate::commands::blocks::state_java_id(b) {
            Some("mud" | "soul_sand") => true,
            Some(
                "glass" | "tinted_glass" | "ice" | "frosted_ice" | "brittle_ice" | "glowstone" | "sea_lantern"
                | "redstone_block" | "tnt" | "beacon" | "observer" | "piston" | "sticky_piston" | "moving_piston"
                | "bamboo" | "scaffolding" | "powder_snow" | "chorus_flower" | "pointed_dripstone" | "sulfur_spike"
                | "icicle" | "ice_crystal",
            ) => false,
            // Java's azaleas have a narrow stem, though our collision box is full.
            Some("azalea" | "flowering_azalea") => false,
            _ if b.is_leaves() || b.stained_glass_color().is_some() => false,
            _ if super::copper::state(b)
                .is_some_and(|c| matches!(c.family, super::copper::Family::Bulb | super::copper::Family::Grate)) =>
            {
                false
            }
            _ => super::mount_states::collision_is_full(b),
        })
    });
    CONDUCTORS.has(b)
}

/// Java wire sides: 0 none, 1 side, 2 up. Isolated default wire is a cross.
/// `RedStoneWireBlock.getConnectingSide` tests `isRedstoneConductor` above
/// the wire and at the side.
pub fn connections(neighbour: impl Fn(glam::IVec3) -> Block) -> [u8; 4] {
    connections_with(neighbour, |_, b| conductor(b))
}

pub(super) fn connections_with(
    neighbour: impl Fn(glam::IVec3) -> Block,
    side_conducts: impl Fn(glam::IVec3, Block) -> bool,
) -> [u8; 4] {
    use glam::IVec3;
    // RedstoneWireBlock.getConnectingSide asks about the state above
    // at the *wire's* position. It sees no shulker block entity there.
    let clear = !conductor(neighbour(IVec3::Y));
    let mut out = [0; 4];
    for f in Facing::ALL {
        let d = f.offset();
        let n = neighbour(d);
        let connects = match component(n) {
            // Java restricts only repeaters to their axis; comparators are signal sources on every side.
            Some(Component::Repeater { facing, .. }) => f.along_x() == facing.along_x(),
            Some(Component::Comparator { .. }) => true,
            Some(Component::Observer { facing, .. }) => direction(opposite(facing)) == -d,
            Some(
                Component::Piston { .. }
                | Component::PistonHead { .. }
                | Component::Moving
                | Component::Dispenser { .. }
                | Component::Hopper { .. }
                | Component::Lamp(_)
                | Component::IronDoor { .. }
                | Component::Trapdoor { .. }
                | Component::GlowingOre(_),
            ) => false,
            Some(_) => true,
            _ => super::gadgets::is_hook(n) || super::rails::kind(n) == Some(super::rails::RailKind::Detector),
        };
        out[f as usize] =
            if clear && n.is_solid() && matches!(component(neighbour(d + IVec3::Y)), Some(Component::Wire(_))) {
                2
            } else if connects
                || (!side_conducts(d, n) && matches!(component(neighbour(d - IVec3::Y)), Some(Component::Wire(_))))
            {
                1
            } else {
                0
            };
    }
    if out == [0; 4] && (1453..=1468).contains(&neighbour(IVec3::ZERO).0) {
        return out;
    }
    let ns = out[0] != 0 || out[1] != 0;
    let ew = out[2] != 0 || out[3] != 0;
    if !ew {
        out[0] = out[0].max(1);
        out[1] = out[1].max(1);
    }
    if !ns {
        out[2] = out[2].max(1);
        out[3] = out[3].max(1);
    }
    out
}

/// Orient mounted components toward the clicked face. Diodes face away from
/// the placer (the existing Facing::toward helper faces toward the player).
pub fn placed(b: Block, normal: glam::IVec3, toward: Facing) -> Block {
    super::nether_biome_blocks::keep_wood(b, placed_oak(b, normal, toward))
}

fn placed_oak(b: Block, normal: glam::IVec3, toward: Facing) -> Block {
    let mount = if normal == glam::IVec3::Y {
        0
    } else if normal == glam::IVec3::NEG_Y {
        5
    } else {
        Facing::from_offset(normal).map_or(0, |f| f as u8 + 1)
    };
    match component(b) {
        Some(Component::Lever { .. }) => lever(mount, false),
        Some(Component::Button { wood, .. }) => button(mount, false, wood),
        Some(Component::Torch { .. }) => torch(if mount == 5 { 0 } else { mount }, true),
        Some(Component::Repeater { .. }) => repeater(toward.opposite(), 1, false),
        Some(Component::Comparator { .. }) => comparator(toward.opposite(), false, false),
        Some(Component::Piston { sticky, .. }) => piston(toward as u8, sticky, false),
        Some(Component::Dispenser { dropper, .. }) => dispenser(toward as u8, dropper),
        Some(Component::Hopper { .. }) => {
            hopper(if normal.y != 0 { 4 } else { opposite(Facing::from_offset(normal).unwrap_or(toward) as u8) }, false)
        }
        Some(Component::Observer { .. }) => observer(toward.opposite() as u8, false),
        Some(Component::IronDoor { .. }) => iron_door(toward, false, false),
        _ => b,
    }
}

/// Directional devices use the nearest view direction, including vertical
/// placement. Mounted controls still use the clicked supporting face.
pub fn placed_with_look(b: Block, normal: glam::IVec3, look: glam::Vec3) -> Block {
    if super::gadgets::is_hook(b) {
        return super::gadgets::placed_hook(normal, look);
    }
    let placed = placed(b, normal, Facing::toward(look));
    if look.y.abs() <= look.x.abs().max(look.z.abs()) {
        return placed;
    }
    let toward = if look.y < 0.0 { 4 } else { 5 };
    match component(b) {
        Some(Component::Piston { sticky, .. }) => piston(toward, sticky, false),
        Some(Component::Observer { .. }) => observer(opposite(toward), false),
        Some(Component::Dispenser { dropper, .. }) => dispenser(toward, dropper),
        _ => placed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directional_devices_face_the_player_or_the_look_direction_like_java() {
        // Java 26.3 `getNearestLookingDirection` (`Direction.orderedByNearest`): the vertical axis
        // only wins when strictly larger, and an x/z tie resolves to z. Pistons and dispensers
        // take its opposite; an observer's `getOpposite().getOpposite()` is the look direction.
        let dir = |b: Block| match component(b) {
            Some(Component::Piston { facing, .. } | Component::Dispenser { facing, .. }) => direction(facing),
            Some(Component::Observer { facing, .. }) => direction(facing),
            other => panic!("not directional: {other:?}"),
        };
        let cases: [(glam::Vec3, glam::IVec3); 7] = [
            (glam::Vec3::new(1.0, 0.2, 0.3), glam::IVec3::NEG_X),
            (glam::Vec3::new(0.2, 0.0, -1.0), glam::IVec3::Z),
            (glam::Vec3::new(0.3, -0.9, 0.3), glam::IVec3::Y),
            (glam::Vec3::new(0.3, 0.9, 0.3), glam::IVec3::NEG_Y),
            // |y| == |z| is not strictly larger: horizontal.
            (glam::Vec3::new(0.0, 0.5, -0.5), glam::IVec3::Z),
            // |x| == |z| tie resolves to z.
            (glam::Vec3::new(0.5, 0.0, 0.5), glam::IVec3::NEG_Z),
            (glam::Vec3::new(-0.5, 0.0, -0.5), glam::IVec3::Z),
        ];
        for (look, toward) in cases {
            for b in [piston(0, false, false), dispenser(0, false), dispenser(0, true), piston(0, true, false)] {
                assert_eq!(dir(placed_with_look(b, glam::IVec3::Y, look)), toward, "{b:?} looking {look}");
            }
            let observer = placed_with_look(observer(0, false), glam::IVec3::Y, look);
            assert_eq!(dir(observer), -toward, "observer looking {look}");
        }
    }

    #[test]
    fn wire_climbs_under_blocks_that_do_not_conduct() {
        // A copper bulb is opaque but not a conductor, so wire under it
        // still climbs the stone beside it (`getConnectingSide`).
        let bulb = crate::world::copper::bulb_block(crate::world::copper::Stage::Unaffected, false, false);
        for (above, climbs) in [
            (Block::STONE, false),
            (Block::BARRIER, false),
            (Block::SOUL_SAND, false),
            (crate::world::overworld_blocks::MUD, false),
            (crate::world::overworld_blocks::MANGROVE_ROOTS, false),
            (bulb, true),
            (Block::AIR, true),
            (Block::GLOWSTONE, true),
            (crate::world::overworld_blocks::SEA_LANTERN, true),
            (Block::TNT, true),
            (REDSTONE_BLOCK, true),
            (OBSERVER, true),
            (PISTON, true),
            (STICKY_PISTON, true),
        ] {
            let sides = connections(|d: glam::IVec3| match (d.x, d.y, d.z) {
                (0, 1, 0) => above,
                (1, 0, 0) => Block::STONE,
                (1, 1, 0) => wire(0),
                _ => Block::AIR,
            });
            assert_eq!(sides[Facing::East as usize] == 2, climbs, "above {above:?}");
        }
    }

    #[test]
    fn wire_connects_to_comparators_on_every_side_but_repeaters_only_on_their_axis() {
        for f in Facing::ALL {
            let across = Facing::ALL.into_iter().find(|g| g.along_x() != f.along_x()).unwrap();
            // Another wire across the comparator's axis turns this wire away from the part beside it.
            let beside = |part: Block| {
                move |d: glam::IVec3| match d {
                    d if d == f.offset() => part,
                    d if d == across.offset() => wire(0),
                    _ => Block::AIR,
                }
            };
            assert_ne!(connections(beside(comparator(across, false, false)))[f as usize], 0, "comparator side {f:?}");
            assert_eq!(connections(beside(repeater(across, 1, false)))[f as usize], 0, "repeater side {f:?}");
            assert_ne!(connections(beside(repeater(f, 1, false)))[f as usize], 0, "repeater axis {f:?}");
        }
    }
}
