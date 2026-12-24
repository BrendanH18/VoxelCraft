//! v1.14 Track 19: item frames, paintings and armor stands as Java 26.4.1
//! draws them: `ItemFrameRenderer`'s block models
//! (`block/template_item_frame`, `block/template_item_frame_map`),
//! `PaintingRenderer`'s canvas and board, and `ArmorStandRenderer`'s model
//! ([`mob_skins::stand`]) with its armour, head and wings. What a map in a
//! frame shows is [`crate::entity::decor`]'s.

use std::sync::LazyLock;

use glam::Mat4;

use super::carts::Still;
use super::mob_skins::stand;
use super::rig::{Rig, java_quat};
use super::skins::standing::Face;
use super::*;
use crate::entity::armor::Worn;
use crate::entity::decor::{Settings, settings::REST};
use crate::entity::player_model::{self, Limb};
use crate::item::ArmorPiece;
use crate::world::block::tex;

type Light = ([u8; 4], u8);

/// One box of a block model: `from`, `to` and each face's rectangle, in
/// the order down, up, north, south, west, east.
struct Element([f32; 3], [f32; 3], [[f32; 4]; 6]);

const NONE: [f32; 4] = [0.0; 4];

/// `block/template_item_frame`: the board, then the rim's four bars.
static FRAME: [Element; 5] = [
    Element([3., 3., 15.5], [13., 13., 16.], [NONE, NONE, [3., 3., 13., 13.], [3., 3., 13., 13.], NONE, NONE]),
    Element(
        [2., 2., 15.],
        [14., 3., 16.],
        [
            [2., 0., 14., 1.],
            [2., 15., 14., 16.],
            [2., 13., 14., 14.],
            [2., 13., 14., 14.],
            [15., 13., 16., 14.],
            [0., 13., 1., 14.],
        ],
    ),
    Element(
        [2., 13., 15.],
        [14., 14., 16.],
        [
            [2., 0., 14., 1.],
            [2., 15., 14., 16.],
            [2., 2., 14., 3.],
            [2., 2., 14., 3.],
            [15., 2., 16., 3.],
            [0., 2., 1., 3.],
        ],
    ),
    Element(
        [2., 3., 15.],
        [3., 13., 16.],
        [NONE, NONE, [13., 3., 14., 13.], [2., 3., 3., 13.], [15., 3., 16., 13.], [0., 3., 1., 13.]],
    ),
    Element(
        [13., 3., 15.],
        [14., 13., 16.],
        [NONE, NONE, [2., 3., 3., 13.], [13., 3., 14., 13.], [15., 3., 16., 13.], [0., 3., 1., 13.]],
    ),
];

/// `block/template_item_frame_map`.
static MAP_FRAME: [Element; 5] = [
    Element([1., 1., 15.001], [15., 15., 16.], [NONE, NONE, [1., 1., 15., 15.], [1., 1., 15., 15.], NONE, NONE]),
    Element(
        [0., 0., 15.001],
        [16., 1., 16.],
        [
            [0., 0., 16., 1.],
            [0., 15., 16., 16.],
            [0., 15., 16., 16.],
            [0., 15., 16., 16.],
            [15., 15., 16., 16.],
            [0., 15., 1., 16.],
        ],
    ),
    Element(
        [0., 15., 15.001],
        [16., 16., 16.],
        [
            [0., 0., 16., 1.],
            [0., 15., 16., 16.],
            [0., 0., 16., 1.],
            [0., 0., 16., 1.],
            [15., 0., 16., 1.],
            [0., 0., 1., 1.],
        ],
    ),
    Element(
        [0., 1., 15.001],
        [1., 15., 16.],
        [NONE, NONE, [15., 1., 16., 15.], [0., 1., 1., 15.], [15., 1., 16., 15.], [0., 1., 1., 15.]],
    ),
    Element(
        [15., 1., 15.001],
        [16., 15., 16.],
        [NONE, NONE, [0., 1., 1., 15.], [15., 1., 16., 15.], [15., 1., 16., 15.], [0., 1., 1., 15.]],
    ),
];

/// A block model face's corners (`FaceInfo`): counter-clockwise from its
/// front, starting where the rectangle's first corner goes.
fn corners(face: usize, [x0, y0, z0]: [f32; 3], [x1, y1, z1]: [f32; 3]) -> [Vec3; 4] {
    match face {
        0 => [[x0, y0, z1], [x0, y0, z0], [x1, y0, z0], [x1, y0, z1]],
        1 => [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
        2 => [[x1, y1, z0], [x1, y0, z0], [x0, y0, z0], [x0, y1, z0]],
        3 => [[x0, y1, z1], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1]],
        4 => [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
        _ => [[x1, y1, z1], [x1, y0, z1], [x1, y0, z0], [x1, y1, z0]],
    }
    .map(Vec3::from_array)
}

/// Each face's way out in this game's frame, which a half turn about y
/// takes from the block model's.
const OUT: [Vec3; 6] = [Vec3::NEG_Y, Vec3::Y, Vec3::Z, Vec3::NEG_Z, Vec3::X, Vec3::NEG_X];

/// One face of a frame's model, worked out once: which of [`OUT`] it
/// faces, its corners about the cell's centre (blocks, +z out of the wall)
/// and its two triangles, all but their place and light.
struct Side {
    face: usize,
    corners: [Vec3; 4],
    triangles: [EntityVertex; 6],
}

/// Two triangles of a face's corners.
const TRIANGLES: [usize; 6] = [0, 1, 2, 0, 2, 3];

/// The faces of `model`, its back with texture `back`.
fn sides(model: &[Element], back: skins::Tex) -> Vec<Side> {
    let mut out = Vec::new();
    for (i, Element(from, to, faces)) in model.iter().enumerate() {
        for (face, &[u0, v0, u1, v1]) in faces.iter().enumerate() {
            if u0 == u1 {
                continue;
            }
            let corners = corners(face, *from, *to).map(|p| Vec3::new(8.0 - p.x, p.y - 8.0, 8.0 - p.z) / 16.0);
            let uv = [[u0, v0], [u0, v1], [u1, v1], [u1, v0]];
            let (pos, [lo, hi]) = ([0.0; 3], tex::BIRCH_PLANKS.to_le_bytes());
            let mut triangles = TRIANGLES.map(|i| EntityVertex {
                pos,
                uv: uv[i].map(|v| v / 16.0),
                color: [255; 4],
                light: [0; 4],
                torch: [0, 2, lo, hi],
            });
            if i == 0 {
                // Before the camera, so that its front shows.
                let before = std::array::from_fn(|i| (corners[i] - OUT[face] * 2.0, uv[i]));
                let mut mesh = EntityMesh::default();
                Face { tex: back, corners: before, colors: [[255; 3]; 4], normal: OUT[face] }.push(
                    &mut mesh,
                    ([0; 4], 0),
                    false,
                );
                triangles.copy_from_slice(&mesh);
            }
            out.push(Side { face, corners, triangles });
        }
    }
    out
}

/// The plain frame's two models and the glow frame's, the second of each
/// with room for a whole map.
static SIDES: LazyLock<[[Vec<Side>; 2]; 2]> = LazyLock::new(|| {
    [skins::ITEM_FRAME, skins::GLOW_ITEM_FRAME].map(|back| [sides(&FRAME, back), sides(&MAP_FRAME, back)])
});

/// An item frame about its cell's centre `rel`, turned by `rot` (+z out of
/// the wall), with room for a whole map when it holds one.
pub(in crate::entity) fn frame(
    rel: Vec3,
    rot: Quat,
    (glow, map): (bool, bool),
    (light, torch): Light,
    out: &mut EntityMesh,
) {
    // `ItemFrameRenderer.getBlockLightLevel`: a glow frame's own 5.
    let torch = if glow { torch.max(5 * 17) } else { torch };
    let turn = Mat3::from_quat(rot);
    let eye = turn.transpose() * -rel;
    let shades = OUT.map(|way| face_shade(turn * way));
    for side in &SIDES[usize::from(glow)][usize::from(map)] {
        // Only the faces whose front shows to the camera.
        if (eye - side.corners[0]).dot(OUT[side.face]) <= 0.0 {
            continue;
        }
        let at = side.corners.map(|p| (rel + turn * p).to_array());
        let mut triangles = side.triangles;
        for (v, i) in triangles.iter_mut().zip(TRIANGLES) {
            v.pos = at[i];
            v.light = [light[0], shades[side.face], light[2], light[3]];
            v.torch[0] = torch;
        }
        out.extend_from_slice(&triangles);
    }
}

/// Half a painting's depth (`PaintingRenderer`'s `edgeHalfWidth`).
const EDGE: f32 = 0.03125;

/// A painting `w` by `h` blocks with its middle at `rel`, facing out along
/// `out_of`. `lights` holds each block's sky and block light, from the
/// viewer's left and from the bottom.
pub(in crate::entity) fn painting(
    rel: Vec3,
    out_of: Vec3,
    variant: u8,
    (w, h): (usize, usize),
    lights: impl Fn(usize, usize) -> [u8; 2],
    out: &mut EntityMesh,
) {
    let (right, up) = ((-out_of).cross(Vec3::Y), Vec3::Y);
    let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
    let place = |[x, y, z]: [f32; 3]| rel + right * (x - hw) + up * (y - hh) + out_of * z;
    let mut face = |tex, at: [([f32; 3], [f32; 2]); 4], normal, [sky, block]: [u8; 2]| {
        let corners = at.map(|(p, uv)| (place(p), uv));
        Face { tex, corners, colors: [[255; 3]; 4], normal }.push(out, ([sky, 0, 0, 0], block), false);
    };
    // Only the sides that show to the camera.
    let eye = Vec3::new(-rel.dot(right), -rel.dot(up), -rel.dot(out_of));
    let (front, behind) = (eye.z > EDGE, eye.z < -EDGE);
    let picture = skins::PAINTING + skins::Tex::from(variant);
    let canvas = |x0: usize, y0: usize, x1: usize, y1: usize| {
        let at = |x: usize, y: usize| ([x as f32, y as f32, EDGE], [x as f32 * 16.0, (h - y) as f32 * 16.0]);
        [at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1)]
    };
    // One face where Java's one a block would look the same.
    let even = (0..w * h).all(|i| lights(i % w, i / w) == lights(0, 0));
    if front && even {
        face(picture, canvas(0, 0, w, h), out_of, lights(0, 0));
    }
    let board = skins::PAINTING_BACK;
    for (x, y) in (0..w * h).map(|i| (i % w, i / w)) {
        let (top, bottom) = (y == h - 1 && eye.y > hh, y == 0 && eye.y < -hh);
        let (left, side) = (x == 0 && eye.x < -hw, x == w - 1 && eye.x > hw);
        if !(front && !even || behind || top || bottom || left || side) {
            continue;
        }
        let lit = lights(x, y);
        let (x0, y0, x1, y1) = (x as f32, y as f32, x as f32 + 1.0, y as f32 + 1.0);
        if front && !even {
            face(picture, canvas(x, y, x + 1, y + 1), out_of, lit);
        }
        if behind {
            let back = [
                ([x1, y0, -EDGE], [0., 16.]),
                ([x0, y0, -EDGE], [16., 16.]),
                ([x0, y1, -EDGE], [16., 0.]),
                ([x1, y1, -EDGE], [0., 0.]),
            ];
            face(board, back, -out_of, lit);
        }
        if top {
            let top = [
                ([x0, y1, EDGE], [0., 0.]),
                ([x1, y1, EDGE], [16., 0.]),
                ([x1, y1, -EDGE], [16., 1.]),
                ([x0, y1, -EDGE], [0., 1.]),
            ];
            face(board, top, up, lit);
        }
        if bottom {
            let bottom = [
                ([x0, y0, -EDGE], [0., 0.]),
                ([x1, y0, -EDGE], [16., 0.]),
                ([x1, y0, EDGE], [16., 1.]),
                ([x0, y0, EDGE], [0., 1.]),
            ];
            face(board, bottom, -up, lit);
        }
        if left {
            let left = [
                ([x0, y0, -EDGE], [1., 16.]),
                ([x0, y0, EDGE], [0., 16.]),
                ([x0, y1, EDGE], [0., 0.]),
                ([x0, y1, -EDGE], [1., 0.]),
            ];
            face(board, left, -right, lit);
        }
        if side {
            let side = [
                ([x1, y0, EDGE], [1., 16.]),
                ([x1, y0, -EDGE], [0., 16.]),
                ([x1, y1, -EDGE], [0., 0.]),
                ([x1, y1, EDGE], [1., 0.]),
            ];
            face(board, side, right, lit);
        }
    }
}

/// `ArmorStandArmorModel`: the player's armour boxes on the stand's joints
/// (head, body, arms, legs), turned as the stand's are.
pub(super) fn dressed(turned: [Quat; 4]) -> [Limb; 6] {
    let [right_arm, left_arm, right_leg, left_leg] = turned;
    let limb = |pivot, min, max, uv, rot| Limb { pivot: Vec3::from_array(pivot), rot, min, max, uv };
    let (arm, leg) = ([-3.0, -10.0, -2.0], [-2.0, -12.0, -2.0]);
    [
        limb([0.0, 23.0, 0.0], [-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], [0.0, 0.0], Quat::IDENTITY),
        limb([0.0, 24.0, 0.0], [-4.0, -12.0, -2.0], [4.0, 0.0, 2.0], [16.0, 16.0], Quat::IDENTITY),
        limb([-5.0, 22.0, 0.0], arm, [1.0, 2.0, 2.0], [40.0, 16.0], right_arm),
        limb([5.0, 22.0, 0.0], [-1.0, -10.0, -2.0], [3.0, 2.0, 2.0], [32.0, 48.0], left_arm),
        limb([-1.9, 13.0, 0.0], leg, [2.0, 0.0, 2.0], [0.0, 16.0], right_leg),
        limb([1.9, 13.0, 0.0], leg, [2.0, 0.0, 2.0], [16.0, 48.0], left_leg),
    ]
}

/// The stand in its pose, its plate apart, and how the arms and the legs of
/// what it wears are turned.
struct Posed {
    body: Still,
    plate: Still,
    turned: [Quat; 4],
}

static STAND: LazyLock<Posed> = LazyLock::new(|| posed(&Settings::default()));

fn posed(settings: &Settings) -> Posed {
    let mut r = Rig::new(stand::BONES);
    for (bone, pose) in settings.joints.into_iter().enumerate() {
        r.rot[bone] = stand::turn(pose);
    }
    // The two side posts and the lower crosspiece turn with the torso.
    let torso = r.rot[1];
    r.rot[6..9].fill(torso);
    let turned = [stand::RIGHT_ARM, stand::LEFT_ARM, stand::RIGHT_LEG, stand::LEFT_LEG].map(|b| java_quat(r.rot[b]));
    r.shown[stand::PLATE] = false;
    for arm in [stand::RIGHT_ARM, stand::LEFT_ARM] {
        r.shown[arm] = settings.show_arms;
    }
    let body = Still::new(&r, skins::ARMOR_STAND, Mat4::IDENTITY);
    r.shown = std::array::from_fn(|bone| bone == stand::PLATE);
    Posed { body, plate: Still::new(&r, skins::ARMOR_STAND, Mat4::IDENTITY), turned }
}

/// `ArmorStandRenderer`: a stand with its feet at `rel`, `since` ticks
/// after it was last hit.
pub(in crate::entity) fn armor_stand(
    rel: Vec3,
    stand: &crate::entity::decor::Decor,
    since: f32,
    light: Light,
    out: &mut EntityMesh,
) {
    use crate::entity::flags::Flag;
    let (flags, yaw, armor) = (stand.map_data.flags, stand.yaw, &stand.armor);
    // `setupRotations`: a hit rocks it three degrees over five ticks.
    let rocked = if since < 5.0 { (since / 1.5 * PI).sin() * 3.0 } else { 0.0 };
    let rot = Quat::from_rotation_y((rocked - yaw).to_radians());
    let settings = stand.settings();
    let uuid = stand.uuid;
    let scale = if settings.small { 0.5 } else { 1.0 };
    let at = |rot| Mat4::from_scale_rotation_translation(Vec3::splat(scale / 16.0), rot, rel);
    let custom = (settings.show_arms || settings.joints != REST).then(|| posed(settings));
    let stand = custom.as_ref().unwrap_or(&STAND);
    if !flags.has(Flag::Invisible) || flags.has(Flag::Glowing) {
        let mark = out.glow_start().in_color(out.outline_of(uuid));
        stand.body.push(out, at(rot), light);
        if !settings.no_plate {
            // The plate lies square to the world.
            let square = Quat::from_rotation_y(rocked.to_radians());
            stand.plate.push(out, at(square), light);
        }
        if flags.has(Flag::Invisible) {
            out.glow_only(mark);
        }
    }
    let mut limbs = dressed(stand.turned);
    for (limb, degrees) in limbs.iter_mut().zip(settings.joints).take(2) {
        limb.rot = java_quat(stand::turn(degrees));
    }
    let lit = (f32::from(light.0[0]) / 255.0, f32::from(light.1) / 255.0);
    for (i, hand) in settings.hands.iter().enumerate() {
        use crate::resource_pack::models::{DisplayContext, Holder, View};
        let Some(stack) = *hand else { continue };
        let left = i == 1;
        let arm = limbs[2 + i];
        let mut at = player_model::third_person_hand(arm.pivot, arm.rot, rel, rot, scale, false);
        if left {
            at *= Mat4::from_translation(Vec3::new(-2.0 / 16.0, 0., 0.));
        }
        let view = View::new(DisplayContext::hand(false, left), Holder::Living).of("armor_stand");
        let _view = crate::resource_pack::models::enter(view);
        let mut held = player_model::held_item(stack, at, lit, None, None, None, view);
        held.transform = at * player_model::hand_display(&crate::content::item_display::held(&stack), left);
        out.push_held(held);
    }
    if armor.iter().all(Option::is_none) {
        return;
    }
    // `CustomHeadLayer`: a head, a pumpkin or whatever else isn't armour.
    let head = armor[ArmorPiece::Helmet as usize];
    let custom = worn_head::worn_item(head);
    if let Some(worn) = custom {
        let t = worn_head::Transforms::DEFAULT;
        worn_head::draw(out, limbs[0].pivot, limbs[0].rot, worn, rel, rot, scale, lit, t);
    }
    // As on a player: a stack's own `equippable` names the material, and
    // one that names none shows nothing.
    let mut worn = [None; 4];
    for (piece, stack) in ArmorPiece::ALL.into_iter().zip(armor) {
        let covered = piece == ArmorPiece::Helmet && custom.is_some();
        worn[piece as usize] = stack.as_ref().filter(|_| !covered).and_then(|s| Worn::on(s, piece));
    }
    player_model::draw_armor(out, &limbs, &worn, rel, rot, scale, light);
    // `WingsLayer`, folded.
    if armor[ArmorPiece::Chestplate as usize].is_some_and(|s| s.item == crate::content::elytra::ELYTRA) {
        player_model::draw_wings(out, crate::player::ELYTRA_REST, 24.0, scale, rel, rot, light);
    }
}
