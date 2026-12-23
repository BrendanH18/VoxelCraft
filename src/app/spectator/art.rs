//! The spectator menu's five pictures, drawn here as original pixel art at
//! the size of Java's `spectator/*` sprites, and a player's face
//! (`PlayerFaceExtractor`).

use super::menu::Icon;
use crate::entity::player_skin::PlayerSkin;
use crate::render::ui::Ui;

type Picture = [&'static str; 16];

/// One figure: somebody to go to.
const PLAYER: Picture = [
    "................",
    ".....######.....",
    "....#hhhhhh#....",
    "....#hhhhhh#....",
    "....#hsssshs....",
    "....#ssssss#....",
    "....#sesses#....",
    "....#ssssss#....",
    ".....######.....",
    "...##bbbbbb##...",
    "..#bbbbbbbbbb#..",
    "..#bbdbbbbdbb#..",
    "..#bbdbbbbdbb#..",
    "..#bbdbbbbdbb#..",
    "..############..",
    "................",
];

/// Two, in two teams' colours.
const TEAM: Picture = [
    "................",
    ".......#####....",
    "......#hhhhh#...",
    "......#hssss#...",
    "..#####sesse#...",
    ".#hhhhh#ssss#...",
    ".#hssss####.....",
    ".#sesse#rrr##...",
    ".#sssss#rrrrr#..",
    "..#####rrrrrr#..",
    ".#bbbbb##rrdr#..",
    "#bbbbbbb#rrdr#..",
    "#bdbbbdb#rrdr#..",
    "#bdbbbdb#rrdr#..",
    "#bdbbbdb#####...",
    "#########.......",
];

const CLOSE: Picture = [
    "................",
    "..###......###..",
    ".#xxx#....#xxx#.",
    ".#xXxx#..#xxXx#.",
    ".#xxXxx##xxXxx#.",
    "..#xxXxxxxXxx#..",
    "...#xxXxxXxx#...",
    "....#xxXXxx#....",
    "....#xxXXxx#....",
    "...#xxXxxXxx#...",
    "..#xxXxxxxXxx#..",
    ".#xxXxx##xxXxx#.",
    ".#xXxx#..#xxXx#.",
    ".#xxx#....#xxx#.",
    "..###......###..",
    "................",
];

const LEFT: Picture = [
    "................",
    "................",
    ".......##.......",
    "......#w#.......",
    ".....#ww#.......",
    "....#www#######.",
    "...#wwwwwwwwww#.",
    "..#wwwwwwwwwww#.",
    "..#gwwwwwwwwww#.",
    "...#gggggggggg#.",
    "....#ggg#######.",
    ".....#gg#.......",
    "......#g#.......",
    ".......##.......",
    "................",
    "................",
];

fn colour(c: u8) -> Option<[u8; 3]> {
    Some(match c {
        b'#' => [24, 24, 30],
        b'h' => [92, 62, 44],
        b's' => [214, 164, 124],
        b'e' => [52, 60, 96],
        b'b' => [64, 132, 196],
        b'd' => [44, 98, 152],
        b'r' => [204, 84, 72],
        b'x' => [214, 66, 58],
        b'X' => [250, 134, 118],
        b'w' => [244, 244, 244],
        b'g' => [176, 180, 190],
        _ => return None,
    })
}

/// Draws one of `rows`, a run of equal pixels at a time.
fn picture(ui: &mut Ui, (x, y): (f32, f32), rows: &Picture, mirrored: bool, (brightness, alpha): (f32, f32)) {
    for (row, line) in rows.iter().enumerate() {
        let line = line.as_bytes();
        let at = |i: usize| if mirrored { line[15 - i] } else { line[i] };
        let mut start = 0;
        while start < 16 {
            let end = (start..16).find(|&i| at(i) != at(start)).unwrap_or(16);
            if let Some(c) = colour(at(start)) {
                let [r, g, b] = c.map(|v| f32::from(v) / 255.0 * brightness);
                ui.rect(x + start as f32, y + row as f32, (end - start) as f32, 1.0, [r, g, b, alpha]);
            }
            start = end;
        }
    }
}

/// `PlayerFaceExtractor.extractRenderState`: the front of the head, then
/// the hat over it.
fn face(ui: &mut Ui, (x, y, size): (f32, f32, f32), skin: &PlayerSkin, (brightness, alpha): (f32, f32)) {
    static OWN: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let own = OWN.get_or_init(voxelcraft::entity::player_model::skin_pixels);
    let texel = |tx: usize, ty: usize| match &skin.image {
        Some(image) => image.texel(tx, ty),
        None => std::array::from_fn(|c| own[(ty * 64 + tx) * 4 + c]),
    };
    let step = size / 8.0;
    for (u, layer) in [(8, 0), (40, 1)] {
        for ty in 0..8 {
            for tx in 0..8 {
                let [r, g, b, a] = texel(u + tx, 8 + ty);
                if layer == 1 && a < 26 {
                    continue;
                }
                let [r, g, b] = [r, g, b].map(|v| f32::from(v) / 255.0 * brightness);
                ui.rect(x + tx as f32 * step, y + ty as f32 * step, step, step, [r, g, b, alpha]);
            }
        }
    }
}

/// `SpectatorMenuItem.extractIcon`, in the 16 pixels at `(x, y)`.
pub fn draw<'a>(
    ui: &mut Ui,
    (x, y): (f32, f32),
    icon: Icon,
    enabled: bool,
    alpha: f32,
    skin_of: impl Fn(&str) -> &'a PlayerSkin,
) {
    let light = (if enabled { 1.0 } else { 0.25 }, alpha);
    match icon {
        Icon::Players => picture(ui, (x, y), &PLAYER, false, light),
        Icon::Teams => picture(ui, (x, y), &TEAM, false, light),
        Icon::Close => picture(ui, (x, y), &CLOSE, false, light),
        Icon::Left => picture(ui, (x, y), &LEFT, false, light),
        Icon::Right => picture(ui, (x, y), &LEFT, true, light),
        // `PlayerMenuItem` draws a face at full brightness, working or not.
        Icon::Face(name) => face(ui, (x + 2.0, y + 2.0, 12.0), skin_of(name), (1.0, alpha)),
        Icon::Team(colour, name) => {
            if let Some(c) = colour {
                let mut fill = voxelcraft::scoreboard::rgba(c.rgb(), alpha);
                fill[..3].iter_mut().for_each(|v| *v *= light.0);
                ui.rect(x + 1.0, y + 1.0, 14.0, 14.0, fill);
            }
            face(ui, (x + 2.0, y + 2.0, 12.0), skin_of(name), light);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every picture is 16 by 16 and only uses the palette.
    #[test]
    fn the_pictures_are_whole() {
        for rows in [&PLAYER, &TEAM, &CLOSE, &LEFT] {
            for line in rows {
                assert_eq!(line.len(), 16, "{line}");
                assert!(line.bytes().all(|c| c == b'.' || colour(c).is_some()), "{line}");
            }
        }
    }
}
