//! v1.13 Track 1: turning a mod block's boxes and faces to the way it
//! faces. A definition describes the block facing north, or standing along
//! y, and Java's blockstate rotations give the others: `y` turns for the
//! horizontal ways, `x` 270 for up and 90 for down, and for an axis `x` 90
//! (z) and `x` 90 with `y` 90 (x).

use super::define::FacingMode;
use crate::world::shape::{Box16, Boxes};

/// Steps applied in order to the block facing north.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Turn {
    /// `x` 90: what faced north faces down.
    down: bool,
    /// `x` 270: what faced north faces up.
    up: bool,
    /// Then quarter turns clockwise seen from above.
    clockwise: u8,
}

impl Turn {
    /// The turn for value `way` of `facing`'s property
    /// ([`FacingMode::property`]).
    pub fn of(facing: FacingMode, way: usize) -> Self {
        let turn = |down, up, clockwise| Self { down, up, clockwise };
        let value = facing.property().and_then(|(_, values)| values.get(way)).copied();
        match value {
            Some("south") => turn(false, false, 2),
            Some("west") => turn(false, false, 3),
            Some("east") => turn(false, false, 1),
            Some("up") => turn(false, true, 0),
            Some("down") | Some("z") => turn(true, false, 0),
            Some("x") => turn(true, false, 1),
            _ => turn(false, false, 0),
        }
    }

    /// Where direction `d` points after the turn.
    fn direction(self, mut d: [i32; 3]) -> [i32; 3] {
        if self.up {
            d = [d[0], -d[2], d[1]];
        }
        if self.down {
            d = [d[0], d[2], -d[1]];
        }
        for _ in 0..self.clockwise {
            d = [-d[2], d[1], d[0]];
        }
        d
    }

    /// Where face `face` (+X, -X, +Y, -Y, +Z, -Z) ends up.
    pub fn face(self, face: usize) -> usize {
        let mut d = [0; 3];
        d[face / 2 % 3] = if face.is_multiple_of(2) { 1 } else { -1 };
        let d = self.direction(d);
        (0..3).find(|&axis| d[axis] != 0).map_or(face, |axis| axis * 2 + usize::from(d[axis] < 0))
    }

    /// The box `[x0, y0, z0, x1, y1, z1]` turned about the cell's middle.
    fn turned(self, b: [u8; 6]) -> Box16 {
        let corner = |at: usize| {
            let centred = std::array::from_fn(|i| i32::from(b[at + i]) - 8);
            self.direction(centred).map(|n| (n + 8).clamp(0, 16) as u8)
        };
        let (a, b) = (corner(0), corner(3));
        Box16 { min: std::array::from_fn(|i| a[i].min(b[i])), max: std::array::from_fn(|i| a[i].max(b[i])) }
    }
}

/// A definition's boxes ([`super::define::MAX_BOXES`] at most) after `turn`.
pub fn boxes(list: &[[u8; 6]], turn: Turn) -> Boxes {
    const { assert!(super::define::MAX_BOXES <= Boxes::CAPACITY) };
    let mut out = Boxes::new();
    for b in list.iter().take(super::define::MAX_BOXES) {
        out.push(turn.turned(*b));
    }
    out
}

/// Whether one box covers a whole side of the cell.
pub fn covers_a_face(boxes: &Boxes) -> bool {
    boxes.as_slice().iter().any(|b| {
        (0..3).any(|axis| {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let whole = [u, v].iter().all(|&i| b.min[i] == 0 && b.max[i] == 16);
            whole && (b.min[axis] == 0 || b.max[axis] == 16)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// +X, -X, +Y, -Y, +Z, -Z.
    const NAMES: [&str; 6] = ["east", "west", "up", "down", "south", "north"];

    #[test]
    fn the_front_goes_where_the_property_says() {
        for facing in [FacingMode::Horizontal, FacingMode::All] {
            let (_, values) = facing.property().unwrap();
            for (way, value) in values.iter().enumerate() {
                let turn = Turn::of(facing, way);
                assert_eq!(NAMES[turn.face(5)], *value);
                // A turn is a permutation of the faces, and keeps opposites.
                let mut faces: Vec<usize> = (0..6).map(|f| turn.face(f)).collect();
                assert!((0..3).all(|a| faces[a * 2] ^ 1 == faces[a * 2 + 1]));
                faces.sort();
                assert_eq!(faces, [0, 1, 2, 3, 4, 5]);
                // The box on the front stays under the front face.
                let b = turn.turned([4, 4, 0, 12, 12, 1]);
                let axis = turn.face(5) / 2;
                let depth = if turn.face(5).is_multiple_of(2) { (15, 16) } else { (0, 1) };
                assert_eq!((b.min[axis], b.max[axis]), depth, "{value}");
            }
        }
    }

    #[test]
    fn an_axis_puts_the_ends_along_it() {
        let (_, values) = FacingMode::Axis.property().unwrap();
        for (way, value) in values.iter().enumerate() {
            let turn = Turn::of(FacingMode::Axis, way);
            let axis = ["x", "y", "z"].iter().position(|a| a == value).unwrap();
            assert_eq!([turn.face(2) / 2, turn.face(3) / 2], [axis, axis]);
        }
        // Java's `x: 90`: the top of a log along z faces north.
        assert_eq!(NAMES[Turn::of(FacingMode::Axis, 2).face(2)], "north");
    }

    #[test]
    fn only_a_whole_side_counts_as_covered() {
        let of = |b: [u8; 6]| covers_a_face(&boxes(&[b], Turn::of(FacingMode::None, 0)));
        assert!(of([0, 0, 0, 16, 8, 16]));
        assert!(of([0, 15, 0, 16, 16, 16]));
        assert!(!of([0, 1, 0, 16, 15, 16]));
        assert!(!of([1, 0, 0, 16, 16, 16].map(|n| n.min(15))));
    }
}
