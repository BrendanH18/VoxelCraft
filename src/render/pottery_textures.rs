//! v1.4 Track 4 (DEF-02): the pictures on pottery. Each of the 23 sherds has
//! one original motif, drawn here as text: it fills a decorated pot's side
//! (Java's `<name>_pottery_pattern` textures, layers
//! `archaeology::t::PATTERNS`..) and shows on the sherd's icon.
use super::{Rgba, rnd, shade};

/// Texels across and down a motif.
const W: i32 = 12;
const H: i32 = 11;

const CLAY: [u8; 3] = super::utility::TERRACOTTA;

/// What the potter did to a texel.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Clay,
    /// Rubbed lighter.
    Slip,
    /// Carved.
    Cut,
}

/// The motifs in `archaeology::SHERDS` order (`#` carved, `+` slip).
#[rustfmt::skip]
const MOTIFS: [[&[u8; W as usize]; H as usize]; 23] = [
    // Angler
    [
        b"......#.....",
        b"......#.....",
        b"....#.#.....",
        b"....###.....",
        b"............",
        b"..#####...#.",
        b".###++###.##",
        b"##+#++++###.",
        b".###++###.##",
        b"..#####...#.",
        b"............",
    ],
    // Shelter
    [
        b".....##.....",
        b"....####....",
        b"...##++##...",
        b"..##++++##..",
        b".##++++++##.",
        b"############",
        b"..#......#..",
        b"..#..##..#..",
        b"..#..##..#..",
        b"..#..##..#..",
        b"..########..",
    ],
    // Snort
    [
        b"..########..",
        b".##++++++##.",
        b".#..####..#.",
        b".#..####..#.",
        b".##########.",
        b"..########..",
        b"............",
        b"..#......#..",
        b".#..#..#..#.",
        b"..#..##..#..",
        b".#........#.",
    ],
    // Blade
    [
        b".....##.....",
        b"....####....",
        b"....#+##....",
        b"....#+##....",
        b"....#+##....",
        b"....#+##....",
        b"....#+##....",
        b"..########..",
        b".....##.....",
        b".....##.....",
        b"....####....",
    ],
    // Explorer
    [
        b".....##.....",
        b".....##.....",
        b"..#..##..#..",
        b"...#.##.#...",
        b"....#++#....",
        b"#####++#####",
        b"....#++#....",
        b"...#.##.#...",
        b"..#..##..#..",
        b".....##.....",
        b".....##.....",
    ],
    // Mourner
    [
        b"..########..",
        b".#........#.",
        b"#..........#",
        b"#.###..###.#",
        b"#..#....#..#",
        b"#..+....+..#",
        b"#..+.##.+..#",
        b"#..+#..#+..#",
        b"#..+....+..#",
        b".#........#.",
        b"..########..",
    ],
    // Plenty
    [
        b"...##..##...",
        b"..#++##++#..",
        b".##++##++##.",
        b"#+##.##.##+#",
        b"#++######++#",
        b"############",
        b".#+#+##+#+#.",
        b".##+#++#+##.",
        b"..#+#+#+##..",
        b"..########..",
        b"...######...",
    ],
    // Burn
    [
        b"......#.....",
        b".....##.....",
        b"....###..#..",
        b"..#.####.##.",
        b".##.#######.",
        b".####++####.",
        b".###++++###.",
        b".##++..++##.",
        b".##++..++##.",
        b"..##+..+##..",
        b"...######...",
    ],
    // Danger
    [
        b".#........#.",
        b".##......##.",
        b"..##....##..",
        b".####..####.",
        b".#.##..##.#.",
        b"............",
        b"############",
        b"#.##.##.##.#",
        b"..#...#...#.",
        b"#.##.##.##.#",
        b"############",
    ],
    // Friend
    [
        b"..##....##..",
        b"..##....##..",
        b"............",
        b".####..####.",
        b"############",
        b".####..####.",
        b".####..####.",
        b"..##....##..",
        b"..##....##..",
        b"..##....##..",
        b"..##....##..",
    ],
    // Heart
    [
        b"............",
        b".###....###.",
        b"##++#..#####",
        b"#++#########",
        b"#+##########",
        b"############",
        b".##########.",
        b"..########..",
        b"...######...",
        b"....####....",
        b".....##.....",
    ],
    // Heartbreak
    [
        b"............",
        b".###...####.",
        b"#####..#####",
        b"####..######",
        b"#####..#####",
        b"######..####",
        b".####..####.",
        b"..####.###..",
        b"...##..##...",
        b"....##.#....",
        b".....#......",
    ],
    // Howl
    [
        b".........##.",
        b"...#....###.",
        b"..##.....##.",
        b".####.......",
        b"#####.......",
        b"...###......",
        b"...####.....",
        b"...######...",
        b"...#######.#",
        b"...##.###.##",
        b"..##.###.##.",
    ],
    // Sheaf
    [
        b".#...##...#.",
        b"##..####..##",
        b".##..##..##.",
        b".##.####.##.",
        b"..###++###..",
        b"...######...",
        b"..++++++++..",
        b"...######...",
        b"..########..",
        b".##.####.##.",
        b".#...##...#.",
    ],
    // Archer
    [
        b"....##......",
        b".....##.....",
        b"...#..##....",
        b"...#...##...",
        b"...#....#.#.",
        b"############",
        b"...#....#.#.",
        b"...#...##...",
        b"...#..##....",
        b".....##.....",
        b"....##......",
    ],
    // Arms up
    [
        b"#....##....#",
        b"#...####...#",
        b"##..####..##",
        b".##..##..##.",
        b"..########..",
        b"...######...",
        b"....####....",
        b"....####....",
        b"...######...",
        b"...##..##...",
        b"..##....##..",
    ],
    // Brewer
    [
        b"....####....",
        b".....##.....",
        b"....#..#....",
        b"....#..#....",
        b"...#....#...",
        b"..#......#..",
        b"..#++++++#..",
        b"..#+#++++#..",
        b"..#+++#++#..",
        b"...#++++#...",
        b"....####....",
    ],
    // Flow
    [
        b".##########.",
        b".#........#.",
        b".#.######.#.",
        b".#.#....#.#.",
        b".#.#.##.#.#.",
        b".#.#..#.#.#.",
        b".#.####.#.#.",
        b".#......#.#.",
        b".########.#.",
        b"..........#.",
        b"###########.",
    ],
    // Guster
    [
        b"############",
        b"............",
        b".##########.",
        b"..##.##.##..",
        b"..########..",
        b"............",
        b"...######...",
        b"....####....",
        b"............",
        b".....###....",
        b"......#.....",
    ],
    // Miner
    [
        b"...######...",
        b".##########.",
        b"##...##...##",
        b"#....##....#",
        b".....##.....",
        b".....##.....",
        b".....##.....",
        b".....++.....",
        b".....##.....",
        b".....##.....",
        b".....##.....",
    ],
    // Prize
    [
        b"..########..",
        b"############",
        b"#.##+#####.#",
        b"#.##+#####.#",
        b".#.#+####.#.",
        b"..########..",
        b"....####....",
        b".....##.....",
        b".....##.....",
        b"...######...",
        b"..########..",
    ],
    // Scrape
    [
        b"...#...#...#",
        b"..##..##..##",
        b"..##..##..##",
        b"..#...#...#.",
        b".##..##..##.",
        b".##..##..##.",
        b".#...#...#..",
        b"##..##..##..",
        b"##..##..##..",
        b"#...#...#...",
        b"#...#...#...",
    ],
    // Skull
    [
        b"..########..",
        b".##########.",
        b"############",
        b"##..####..##",
        b"##..####..##",
        b"#####..#####",
        b".####..####.",
        b"..########..",
        b"..#.#..#.#..",
        b"..#.#..#.#..",
        b"..########..",
    ],
];

fn mark(sherd: usize, x: i32, y: i32) -> Mark {
    if !(0..W).contains(&x) || !(0..H).contains(&y) {
        return Mark::Clay;
    }
    match MOTIFS[sherd][y as usize][x as usize] {
        b'#' => Mark::Cut,
        b'+' => Mark::Slip,
        _ => Mark::Clay,
    }
}

/// The motif carved into clay: dark cuts with a lit lower edge.
fn carved(sherd: usize, x: i32, y: i32, grain: f32) -> Rgba {
    match mark(sherd, x, y) {
        Mark::Cut => shade([92, 46, 34], 0.92 + grain * 0.16),
        Mark::Slip => shade([222, 160, 112], 0.94 + grain * 0.1),
        Mark::Clay if mark(sherd, x, y - 1) == Mark::Cut => shade(CLAY, 1.14 + grain * 0.08),
        Mark::Clay => shade(CLAY, 0.94 + grain * 0.12),
    }
}

/// A pot side: the pot's 14 × 13 body shows columns 1..15 and rows 3..16.
pub(super) fn pixel(layer: u16, x: usize, y: usize) -> Rgba {
    let grain = rnd(layer, x, y, 7);
    if y <= 3 || y == 15 {
        return shade(CLAY, 0.72 + grain * 0.06);
    }
    carved(usize::from(layer - crate::world::archaeology::t::PATTERNS), x as i32 - 2, y as i32 - 4, grain)
}

/// A sherd's icon: a broken piece of the pot side with its motif. The break
/// differs by sherd.
pub(in crate::render) fn icon(sherd: usize, x: i32, y: i32) -> Option<Rgba> {
    let inside = |x: i32, y: i32| {
        // How much the break takes off each corner, one to four texels.
        let cut = |corner: usize| 1 + ((sherd * 5 + corner * 3 + sherd / 4) % 4) as i32;
        let (l, t, r, b) = (x - 1, y - 2, 14 - x, 14 - y);
        // Nicks along the top and bottom edges.
        let nick = (t == 0 && (x + sherd as i32) % 5 == 0) || (b == 0 && (x + sherd as i32 * 2) % 4 == 0);
        l.min(t).min(r).min(b) >= 0 && !nick && l + t >= cut(0) && r + t >= cut(1) && l + b >= cut(2) && r + b >= cut(3)
    };
    if !inside(x, y) {
        return None;
    }
    if !inside(x + 1, y) || !inside(x, y + 1) {
        return Some(shade(CLAY, 0.52));
    }
    if !inside(x - 1, y) || !inside(x, y - 1) {
        return Some(shade(CLAY, 1.22));
    }
    let grain = rnd(sherd as u16, x as usize, y as usize, 11);
    Some(carved(sherd, x - 2, y - 3, grain))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::archaeology::{PATTERN_COUNT, t};

    /// Every sherd has its own pot pattern and its own icon, and none of
    /// them is plain clay.
    #[test]
    fn every_sherd_has_its_own_pattern_and_icon() {
        assert_eq!(MOTIFS.len(), usize::from(PATTERN_COUNT));
        let mut marks = std::collections::HashSet::new();
        let mut icons = std::collections::HashSet::new();
        for (i, motif) in MOTIFS.iter().enumerate() {
            let cuts = motif.iter().flat_map(|r| r.iter()).filter(|c| **c == b'#').count();
            assert!((20..100).contains(&cuts), "motif {i}: {cuts} carved texels");
            assert!(marks.insert(motif), "motif {i} repeats another");
            let icon: Vec<_> = (0..256).map(|p| icon(i, p % 16, p / 16)).collect();
            let solid = icon.iter().flatten().count();
            assert!((110..190).contains(&solid), "icon {i}: {solid} texels");
            assert!(icons.insert(icon));
            for p in 0..256 {
                assert_eq!(pixel(t::PATTERNS + i as u16, p % 16, p / 16)[3], 255, "a pot side is opaque");
            }
        }
    }
}
