//! Cell-local feedback. Selection follows the union of the interaction
//! boxes. Damage is applied to the actual fragment of the terrain, so
//! cutouts, moving UVs and rotated pack models need no second mesh.

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, IVec3, Vec3};

use super::MAX_CRACKS;
use crate::world::World;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Damage {
    pub(super) min_count: [i32; 4],
    pub(super) max: [i32; 4],
    pub(super) cells: [[i32; 4]; MAX_CRACKS],
}

impl Damage {
    pub fn new(cracks: &[(IVec3, u16)]) -> Self {
        let mut result = Self::zeroed();
        let mut lo = IVec3::MAX;
        let mut hi = IVec3::MIN;
        for (&(p, layer), slot) in cracks.iter().zip(&mut result.cells) {
            lo = lo.min(p);
            hi = hi.max(p);
            *slot = p.extend(i32::from(layer)).to_array();
        }
        result.min_count = lo.extend(cracks.len().min(MAX_CRACKS) as i32).to_array();
        result.max = hi.extend(0).to_array();
        result
    }
}

pub struct Outline {
    cell: IVec3,
    vertices: Vec<Vec3>,
}

impl Outline {
    pub fn new(world: &World, cell: IVec3) -> Self {
        let mut boxes = Vec::with_capacity(2);
        world.outline_parts(cell, |lo, hi| boxes.push((lo, hi)));
        Self::from_parts(cell, &boxes)
    }

    pub(super) fn from_parts(cell: IVec3, boxes: &[(Vec3, Vec3)]) -> Self {
        Self { cell, vertices: edges(boxes) }
    }

    pub(super) fn relative(&self, eye: DVec3) -> Vec<[f32; 3]> {
        let origin = (self.cell.as_dvec3() - eye).as_vec3();
        self.vertices.iter().map(|v| (origin + *v).to_array()).collect()
    }
}

/// An edge lies between four cells of the grid formed by the boxes'
/// corners. One or three solid cells make a corner, as do two that
/// touch on a diagonal. Two side-by-side form a flat face with no seam.
/// The grid is bounded by the ten boxes of a shape and the piston arm.
fn edges(boxes: &[(Vec3, Vec3)]) -> Vec<Vec3> {
    let mut lines = Vec::with_capacity(24);
    if let &[(lo, hi)] = boxes {
        for d in 0..3 {
            let (u, v) = ((d + 1) % 3, (d + 2) % 3);
            for a in [lo[u], hi[u]] {
                for b in [lo[v], hi[v]] {
                    let mut p = lo;
                    p[u] = a;
                    p[v] = b;
                    lines.push(p);
                    p[d] = hi[d];
                    lines.push(p);
                }
            }
        }
        return lines;
    }
    let axes: [Vec<f32>; 3] = std::array::from_fn(|d| {
        let mut coords = boxes.iter().flat_map(|(lo, hi)| [lo[d], hi[d]]).collect::<Vec<_>>();
        coords.sort_unstable_by(f32::total_cmp);
        coords.dedup();
        coords
    });
    // A border of empty cells on all sides keeps the twelve outside
    // edges subject to the same rules as the interior ones.
    let [nx, ny, nz] = axes.each_ref().map(|a| a.len() + 1);
    let stride = [1, nx, nx * ny];
    let mut full = vec![0u8; nx * ny * nz];
    for (lo, hi) in boxes {
        let spans: [_; 3] = std::array::from_fn(|d| {
            let index = |p| axes[d].partition_point(|&x| x < p) + 1;
            index(lo[d])..index(hi[d])
        });
        for z in spans[2].clone() {
            for y in spans[1].clone() {
                let row = z * stride[2] + y * stride[1];
                full[row + spans[0].start..row + spans[0].end].fill(1);
            }
        }
    }
    for d in 0..3 {
        let (u, v) = ((d + 1) % 3, (d + 2) % 3);
        for (i, &a) in axes[u].iter().enumerate() {
            for (j, &b) in axes[v].iter().enumerate() {
                let mut start = None;
                for (k, &c) in axes[d].iter().enumerate() {
                    let n = i * stride[u] + j * stride[v] + (k + 1) * stride[d];
                    let mask = full[n]
                        | full[n + stride[u]] << 1
                        | full[n + stride[v]] << 2
                        | full[n + stride[u] + stride[v]] << 3;
                    let corner = mask.count_ones() % 2 == 1 || matches!(mask, 6 | 9);
                    if corner {
                        start.get_or_insert(c);
                    } else if let Some(first) = start.take() {
                        let mut p = Vec3::ZERO;
                        p[u] = a;
                        p[v] = b;
                        p[d] = first;
                        lines.push(p);
                        p[d] = c;
                        lines.push(p);
                    }
                }
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn union_has_no_seams_or_bounding_box_across_the_missing_step() {
        let lower = (Vec3::ZERO, Vec3::new(1.0, 0.5, 1.0));
        let upper = (Vec3::new(0.0, 0.5, 0.0), Vec3::ONE);
        assert_eq!(edges(&[lower]).len(), 24);
        assert_eq!(edges(&[lower, upper]).len(), 24);
        let steps = edges(&[lower, (Vec3::new(0.5, 0.5, 0.0), Vec3::ONE)]);
        assert_eq!(steps.len(), 36);
        assert!(steps.as_chunks::<2>().0.contains(&[Vec3::new(0.5, 0.5, 0.0), Vec3::new(0.5, 0.5, 1.0)]));
        assert!(steps.iter().all(|v| v.y <= 0.5 || v.x >= 0.5));
    }

    #[test]
    fn connected_panels_preserve_reentrant_corners_far_from_spawn() {
        let span = (Vec3::new(0.0, 0.0, 0.4375), Vec3::new(1.0, 1.0, 0.5625));
        let crossing = (Vec3::new(0.4375, 0.0, 0.0), Vec3::new(0.5625, 1.0, 1.0));
        let cell = IVec3::new(-29_999_900, 58, 25_000_030);
        let outline = Outline { cell, vertices: edges(&[span, crossing]) };
        let lines = outline.relative(cell.as_dvec3() + DVec3::splat(0.5));
        assert_eq!(lines.len(), 72);
        assert!(lines.contains(&[-0.0625, 0.5, 0.0625]));
    }

    #[test]
    fn damage_bounds_limit_work_and_keep_integer_cells() {
        assert_eq!(Damage::new(&[]).min_count[3], 0);
        let origin = IVec3::new(-29_999_901, 58, 31);
        let cells: Vec<_> = (0..20).map(|n| (origin + IVec3::splat(n), 100 + n as u16)).collect();
        let d = Damage::new(&cells);
        assert_eq!(d.min_count, origin.extend(16).to_array());
        assert_eq!(d.max, (origin + 15).extend(0).to_array());
        assert_eq!(d.cells[1], (origin + 1).extend(101).to_array());
        assert_eq!(std::mem::size_of::<Damage>(), 18 * 16);
    }
}
