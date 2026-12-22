//! v1.13 Track 14: which way a state is said to point, against the block a
//! player's own placement makes. Every block that has an item is placed on
//! each side of a stone, from every side, and its properties compared with
//! what Java's `getStateForPlacement` gives for the same look and click
//! (26.4.1's `net.minecraft.world.level.block`, read in full for this list).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use glam::DVec3;

use super::states;
use super::*;
use crate::entity::PlayerId;
use crate::inventory::Stack;
use crate::player::EYE_HEIGHT;
use crate::session::PlayerSession;
use crate::world::World;
use crate::world::chunk::ChunkData;
use crate::world::terrain::Generator;

const N: IVec3 = IVec3::NEG_Z;
const S: IVec3 = IVec3::Z;
const E: IVec3 = IVec3::X;
const W: IVec3 = IVec3::NEG_X;
const UP: IVec3 = IVec3::Y;
const DOWN: IVec3 = IVec3::NEG_Y;

fn name(d: IVec3) -> &'static str {
    [(N, "north"), (S, "south"), (E, "east"), (W, "west"), (UP, "up"), (DOWN, "down")]
        .into_iter()
        .find_map(|(to, name)| (to == d).then_some(name))
        .unwrap()
}

fn axis(d: IVec3) -> &'static str {
    if d.x != 0 {
        "x"
    } else if d.y != 0 {
        "y"
    } else {
        "z"
    }
}

/// `Direction.getClockWise`.
fn clockwise(d: IVec3) -> IVec3 {
    IVec3::new(-d.z, 0, d.x)
}

/// How a player looks at the stone.
#[derive(Clone, Copy, Debug)]
struct Aim {
    /// `UseOnContext.getHorizontalDirection`.
    look: IVec3,
    /// `getClickedFace`.
    face: IVec3,
    /// `BlockPlaceContext.getNearestLookingDirection`.
    nearest: IVec3,
    /// Whether the upper half of a side is clicked.
    high: bool,
}

const STONE: IVec3 = IVec3::new(16, 144, 16);

impl Aim {
    fn all() -> Vec<Aim> {
        let mut out = Vec::new();
        for look in [N, S, E, W] {
            for high in [false, true] {
                out.push(Aim { look, face: -look, nearest: look, high });
            }
            out.push(Aim { look, face: UP, nearest: DOWN, high: false });
            out.push(Aim { look, face: DOWN, nearest: UP, high: false });
        }
        out
    }

    /// The player's eye and the point it looks at.
    fn line(self) -> (DVec3, DVec3) {
        let middle = STONE.as_dvec3() + 0.5;
        let (look, face) = (self.look.as_dvec3(), self.face.as_dvec3());
        // A little to the side, for a sign hung across the wall it is on.
        let aside = clockwise(self.look).as_dvec3() * 0.4;
        if self.face == UP {
            (middle + face * 3.7 - look, middle + face * 0.5)
        } else if self.face == DOWN {
            (middle + face * 2.0 - look * 0.6, middle + face * 0.5)
        } else {
            let height = DVec3::Y * if self.high { 0.25 } else { -0.25 };
            (middle + face * 3.6 + height - aside, middle + face * 0.5 + height)
        }
    }

    /// `RotationSegment.convertToSegment`: 0 is south, clockwise.
    fn segment(self, turned: DVec3) -> &'static str {
        let (eye, point) = self.line();
        let d = (point - eye) * turned;
        let yaw = (-d.x).atan2(d.z).to_degrees();
        states::number(((yaw / 22.5).round() as i32 & 15) as usize)
    }
}

type Expected = Vec<(&'static str, &'static str)>;

/// What Java gives the placed block `id`, for the properties that say which
/// way it is; `None` for a block with none.
fn java(id: &str, a: Aim) -> Option<Expected> {
    let ends = |tails: &[&str]| tails.iter().any(|t| id.ends_with(t));
    let toward_player = ("facing", name(-a.look));
    let away = ("facing", name(a.look));
    let face = ("facing", name(a.face));
    let half = if a.face == UP || a.face != DOWN && !a.high { "bottom" } else { "top" };
    Some(match id {
        // `AbstractBedBlock`, `BedBlock`, `CampfireBlock`, `DecoratedPotBlock`,
        // `CalibratedSculkSensorBlock`.
        _ if ends(&["_bed"]) => vec![away, ("part", "foot")],
        "campfire" | "soul_campfire" | "decorated_pot" | "calibrated_sculk_sensor" => vec![away],
        // `DoorBlock`, `FenceGateBlock`, `StairBlock`.
        _ if ends(&["_trapdoor"]) => {
            vec![if a.face.y == 0 { face } else { toward_player }, ("half", half), ("open", "false")]
        }
        _ if ends(&["_door"]) => vec![away, ("half", "lower"), ("open", "false")],
        _ if ends(&["_fence_gate"]) => vec![away, ("open", "false")],
        _ if ends(&["_stairs"]) => vec![away, ("half", half), ("shape", "straight")],
        _ if ends(&["_slab"]) => vec![("type", half)],
        // `AnvilBlock`.
        "anvil" | "chipped_anvil" | "damaged_anvil" => vec![("facing", name(clockwise(a.look)))],
        // `DispenserBlock`, `BarrelBlock`, `CommandBlock`, `PistonBaseBlock`.
        "dispenser" | "dropper" | "barrel" | "piston" | "sticky_piston" => vec![("facing", name(-a.nearest))],
        _ if ends(&["command_block"]) => vec![("facing", name(-a.nearest))],
        // `ObserverBlock`.
        "observer" => vec![("facing", name(a.nearest))],
        // `HopperBlock`.
        "hopper" => vec![("facing", name(if a.face.y != 0 { DOWN } else { -a.face })), ("enabled", "true")],
        // `EndRodBlock`, `LightningRodBlock`, `ShulkerBoxBlock`,
        // `AbstractCrystalClusterBlock`.
        "end_rod" | "amethyst_cluster" | "large_amethyst_bud" | "medium_amethyst_bud" | "small_amethyst_bud" => {
            vec![face]
        }
        _ if ends(&["lightning_rod", "shulker_box"]) => vec![face],
        _ if ends(&["_crystal_cluster", "_crystal_bud", "_crystal"]) => vec![face],
        // `CrafterBlock`, `JigsawBlock`.
        "crafter" => {
            let front = -a.nearest;
            let top = if front == DOWN {
                -a.look
            } else if front == UP {
                a.look
            } else {
                UP
            };
            vec![("orientation", orientation(front, top))]
        }
        "jigsaw" => vec![("orientation", orientation(a.face, if a.face.y != 0 { -a.look } else { UP }))],
        // `FaceAttachedHorizontalDirectionalBlock`.
        "lever" | "grindstone" => attached(a),
        _ if ends(&["_button"]) => attached(a),
        // `BellBlock`.
        "bell" => match a.face {
            UP => vec![("attachment", "floor"), away],
            DOWN => vec![("attachment", "ceiling"), away],
            _ => vec![("attachment", "single_wall"), ("facing", name(-a.face))],
        },
        // `CocoaBlock`: toward the log.
        "cocoa" => vec![("facing", name(-a.face))],
        // `WallHangingSignBlock`: across the wall it is on.
        _ if ends(&["_wall_hanging_sign"]) => vec![("facing", name(-clockwise(a.look)))],
        // `WallTorchBlock` and the others that hang on a side.
        "ladder" | "tripwire_hook" | "shelf_mushroom" => vec![face],
        _ if ends(&["_wall_torch", "_wall_sign", "_wall_banner", "_wall_head", "_wall_skull", "_wall_fan"]) => {
            vec![face]
        }
        // `StandingSignBlock`, `BannerBlock`; `SkullBlock` looks as the player does.
        _ if ends(&["_hanging_sign"]) => {
            // Under a whole block it takes one of four ways.
            vec![("rotation", states::number(4 * [S, W, N, E].iter().position(|&d| d == -a.look).unwrap()))]
        }
        _ if ends(&["_sign", "_banner"]) => vec![("rotation", a.segment(DVec3::new(-1.0, 1.0, -1.0)))],
        _ if ends(&["_head", "_skull"]) => vec![("rotation", a.segment(DVec3::ONE))],
        // `RotatedPillarBlock`, `ChainBlock`, `CreakingHeartBlock`.
        _ if states::java_properties(id).iter().any(|(p, _)| *p == "axis") => vec![("axis", axis(a.face))],
        // `BaseRailBlock`.
        _ if ends(&["rail"]) => vec![("shape", if a.look.x != 0 { "east_west" } else { "north_south" })],
        // `LanternBlock`.
        _ if ends(&["lantern"]) && id != "sea_lantern" && id != "jack_o_lantern" => {
            vec![("hanging", if a.face == DOWN { "true" } else { "false" })]
        }
        // `SpeleothemBlock`.
        "pointed_dripstone" => vec![("vertical_direction", if a.face == DOWN { "down" } else { "up" })],
        _ if ends(&["_spike", "icicle"]) => vec![("vertical_direction", if a.face == DOWN { "down" } else { "up" })],
        // `VineBlock`, `MultifaceBlock`: on the side it was put on.
        "vine" | "glow_lichen" | "sculk_vein" | "resin_clump" => vec![(name(-a.face), "true")],
        // The others face the player: `AbstractFurnaceBlock`, `ChestBlock`,
        // `DiodeBlock`, `EndPortalFrameBlock`, `GlazedTerracottaBlock`,
        // `LecternBlock`, `LoomBlock`, `ShelfBlock`, `VaultBlock`...
        _ if states::java_properties(id).iter().any(|(p, _)| *p == "facing") => vec![toward_player],
        _ => return None,
    })
}

fn orientation(front: IVec3, top: IVec3) -> &'static str {
    let wanted = format!("{}_{}", name(front), name(top));
    crate::world::crafter::ORIENTATIONS.into_iter().find(|o| *o == wanted).unwrap()
}

fn attached(a: Aim) -> Expected {
    match a.face {
        UP => vec![("face", "floor"), ("facing", name(a.look))],
        DOWN => vec![("face", "ceiling"), ("facing", name(a.look))],
        side => vec![("face", "wall"), ("facing", name(side))],
    }
}

/// What the block is put on, where that isn't stone.
fn ground(id: &str) -> Block {
    match id {
        "cocoa_beans" => Block::from_name("jungle log").unwrap(),
        "big_dripleaf" | "small_dripleaf" => Block::from_name("clay").unwrap(),
        _ if states::java_blocks().contains(&id) => {
            let soil = states::java_properties(id).iter().any(|(p, _)| p.ends_with("_amount"));
            if soil { Block::GRASS } else { Block::STONE }
        }
        _ => Block::STONE,
    }
}

/// The properties that say which way a block is.
const WAYS: [&str; 10] = [
    "facing",
    "axis",
    "face",
    "rotation",
    "orientation",
    "attachment",
    "hanging",
    "vertical_direction",
    "part",
    "shape",
];

/// Properties of these the game doesn't keep: it never turns the block.
const NOT_KEPT: [&str; 5] =
    ["deepslate axis", "leaf_litter facing", "muddy_mangrove_roots axis", "pink_petals facing", "wildflowers facing"];

/// Blocks with such a property that no item puts down on a stone.
const NOT_PLACED: [(&str, &str); 11] = [
    ("attached_melon_stem", "grows"),
    ("attached_pumpkin_stem", "grows"),
    ("big_dripleaf_stem", "grows"),
    ("jigsaw", "the game hasn't got it"),
    ("mangrove_propagule", "its item stands on soil; it hangs where it grows"),
    ("moving_piston", "moves"),
    ("nether_portal", "is lit"),
    ("piston_head", "moves"),
    ("soul_wall_torch", "is `soul_torch` in the game"),
    ("wall_torch", "is `torch` in the game"),
    ("redstone_wire", "has sides, not a way"),
];

/// Where the game's own placement isn't Java's, whatever the state is called
/// (`docs/verification/2026-12-22-v1.13-track-14-block-properties.md`).
fn placed_otherwise(id: &str, key: &str, a: Aim) -> bool {
    match key {
        // `TrapDoorBlock`: the upper half of a side hangs it from the top.
        "half" => id.ends_with("_trapdoor") && a.face.y == 0 && a.high,
        // `BaseRailBlock`: along the look.
        "shape" => id.ends_with("rail") && a.look.x != 0,
        // `Block::with_facing(Facing::South)` answers with the block's first
        // state, so a pillar put on a south side stands upright.
        "axis" => a.face == S && !LOGS.iter().any(|end| id.ends_with(end)),
        _ => false,
    }
}

/// The pillars that `world::wood` turns, which are right on every side.
const LOGS: [&str; 4] = ["_log", "_wood", "bamboo_block", "quartz_pillar"];

#[test]
fn a_players_placement_has_javas_properties() {
    let names = registry_names();
    let items: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/java/26.4/item_components.json")).unwrap();
    let mut wrong: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut placed: BTreeSet<&str> = BTreeSet::new();
    let (mut not_kept, mut otherwise) = (BTreeSet::new(), BTreeSet::new());
    let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
    for id in items["items"].as_object().unwrap().keys() {
        let id = id.as_str();
        let english = names["items"][id].as_str().or_else(|| names["blocks"][id].as_str()).unwrap_or("");
        let Some(item) = java_registry::item(id, english) else { continue };
        // These take a second cell, and stand on a floor.
        let long = id.ends_with("_bed") || id.ends_with("_door");
        for aim in Aim::all().into_iter().filter(|a| !long || a.face == UP) {
            world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
            world.set_block(STONE, ground(id));
            if long {
                world.set_block(STONE + aim.look, Block::STONE);
            }
            let mut s = PlayerSession::new(PlayerId::HOST, DVec3::ZERO);
            s.mode = crate::rules::GameMode::Creative;
            s.operator = true;
            s.inventory.slots[0] = Some(Stack::new(item, 1));
            let (eye, point) = aim.line();
            let d = (point - eye).normalize();
            s.player.pos = eye - DVec3::Y * EYE_HEIGHT;
            s.player.yaw = d.z.atan2(d.x) as f32;
            s.player.pitch = d.y.asin() as f32;
            if s.place_held(0, &mut world, &[]).is_err() {
                continue;
            }
            let Some(b) = world.get_block(STONE + aim.face).filter(|b| *b != Block::AIR) else { continue };
            let Some(is) = state_java_id(b) else { continue };
            let Some(expected) = java(is, aim) else { continue };
            placed.insert(is);
            let has = properties(b);
            for (key, value) in expected {
                let Some((_, there)) = has.iter().find(|(k, _)| *k == key) else {
                    not_kept.insert(format!("{is} {key}"));
                    continue;
                };
                let right = *there == value;
                if placed_otherwise(is, key, aim) && !right {
                    otherwise.insert(is);
                } else if !right {
                    let text = format!("{aim:?}: {} {has:?}, Java {key}={value}", b.0);
                    wrong.entry(is.to_owned()).or_default().push(text);
                }
            }
        }
    }
    let lines: Vec<_> = wrong.iter().map(|(id, w)| format!("{id}\n    {}", w.join("\n    "))).collect();
    // Every block that has such a property was placed.
    let has_way = |id: &&str| states::java_properties(id).iter().any(|(p, _)| WAYS.contains(p));
    let missed: Vec<_> = states::java_blocks().into_iter().filter(has_way).filter(|id| !placed.contains(id)).collect();
    println!("{} blocks placed; not placed: {missed:?}", placed.len());
    println!("{} not as Java places them: {otherwise:?}", otherwise.len());
    assert!(lines.is_empty(), "{}:\n{}", lines.len(), lines.join("\n"));
    assert_eq!(not_kept.into_iter().collect::<Vec<_>>(), NOT_KEPT);
    let unknown: Vec<_> = missed.into_iter().filter(|id| !NOT_PLACED.iter().any(|(known, _)| known == id)).collect();
    assert!(unknown.is_empty(), "not placed: {unknown:?}");
}
