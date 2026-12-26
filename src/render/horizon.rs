//! Coverage of the terrain actually delivered to the client. An empty
//! mesh is a positive answer for its section. Generation, draw distance,
//! tickets and the environment's two fog equations stay independent.

use super::{CHUNK_SIZE_I, Renderer};
use crate::world::terrain::Dimension;
use glam::{DVec3, IVec2, IVec3};
use rustc_hash::FxHashMap;

/// Aerial perspective is only added on clear, distant views of the
/// Overworld. The extra haze tracks height above sea level. Fog in
/// fluids or during Blindness/Darkness keeps the reference curve.
pub(super) fn aerial_haze(p: &super::FrameParams) -> f32 {
    if !p.enhanced_graphics
        || !p.improved_fog
        || p.medium != voxelcraft::atmosphere::Medium::Air
        || p.dimension.skybox() != Dimension::Overworld
        || p.fog_end <= p.fog_render[1]
        || p.fog_render[1] <= 0.0
    {
        return 0.0;
    }
    let height = (p.camera.y - super::air::sea_level(p)) as f32;
    let t = ((height - 32.0) / 64.0).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Coverage {
    /// Requested distance, in blocks.
    pub requested: f32,
    /// Distance to the first column outside the circular mesh request.
    pub guaranteed: f32,
    /// Distance to the first column missing a section, including empty ones.
    pub resident: f32,
    pub complete: u32,
    pub columns: u32,
}

#[derive(Default)]
pub(super) struct Columns(FxHashMap<IVec2, u32>);

fn row(y: i32) -> u32 {
    1 << y.rem_euclid(32)
}

impl Columns {
    pub fn install(&mut self, pos: IVec3) {
        *self.0.entry(IVec2::new(pos.x, pos.z)).or_default() |= row(pos.y);
    }

    pub fn remove(&mut self, pos: IVec3) {
        let key = IVec2::new(pos.x, pos.z);
        if let Some(rows) = self.0.get_mut(&key) {
            *rows &= !row(pos.y);
            if *rows == 0 {
                self.0.remove(&key);
            }
        }
    }

    fn measure(&self, rd: i32, eye: DVec3, dimension: Dimension) -> Coverage {
        let size = f64::from(CHUNK_SIZE_I);
        let (cx, cz) = ((eye.x / size).floor() as i32, (eye.z / size).floor() as i32);
        let requested = f64::from(rd) * size;
        let required = dimension.chunk_rows().fold(0, |mask, y| mask | row(y));
        let mut guaranteed = requested * requested;
        let mut resident = guaranteed;
        let mut complete = 0;
        let mut columns = 0;
        for a in -rd - 1..=rd + 1 {
            for b in -rd - 1..=rd + 1 {
                let key = IVec2::new(cx + a, cz + b);
                let x = f64::from(key.x) * size;
                let z = f64::from(key.y) * size;
                let dx = (x - eye.x).max(eye.x - x - size).max(0.0);
                let dz = (z - eye.z).max(eye.z - z - size).max(0.0);
                let d2 = dx * dx + dz * dz;
                if a * a + b * b > rd * rd {
                    guaranteed = guaranteed.min(d2);
                } else {
                    columns += 1;
                    if self.0.get(&key).is_some_and(|m| m & required == required) {
                        complete += 1;
                    } else {
                        resident = resident.min(d2);
                    }
                }
            }
        }
        Coverage {
            requested: requested as f32,
            guaranteed: guaranteed.sqrt() as f32,
            resident: resident.min(guaranteed).sqrt() as f32,
            complete,
            columns,
        }
    }
}

impl Renderer {
    pub fn terrain_coverage(&self, rd: i32, eye: DVec3, dimension: Dimension) -> Coverage {
        // Atmosphere is computed before draw_view selects the level.
        std::iter::once(&self.terrain)
            .chain(&self.other_terrain)
            .find(|t| t.dimension == dimension)
            .map_or_else(|| Columns::default().measure(rd, eye, dimension), |t| t.columns.measure(rd, eye, dimension))
    }
}

/// Close over a missing outer ring immediately. Open toward newly
/// arrived terrain over a short transition. Never fog the nearby build
/// just because a distant vertical section of its own column is late.
#[derive(Default)]
pub struct Reveal {
    previous: Option<(DVec3, Dimension, f32)>,
}

impl Reveal {
    pub fn distance(
        &mut self,
        coverage: Coverage,
        eye: DVec3,
        dimension: Dimension,
        seconds: f32,
        enabled: bool,
    ) -> f32 {
        let limit = coverage.guaranteed;
        if !enabled {
            self.previous = None;
            return limit;
        }
        let near = (2.0 * CHUNK_SIZE_I as f32).max(limit * 0.45);
        let target = coverage.resident.max(near).min(limit);
        let mut radius = target;
        if let Some((from, dim, last)) = self.previous
            && dimension == dim
            && from.distance_squared(eye) < f64::from(CHUNK_SIZE_I).powi(2)
        {
            // A moving eye normally shifts the limit by at most the
            // distance travelled. Smooth only larger positive steps.
            let travel = (from - eye).with_y(0.0).length() as f32;
            let step = seconds.max(0.0) * limit.max(64.0) * 2.5;
            radius = target.min(last + travel + step);
        }
        self.previous = Some((eye, dimension, radius));
        radius
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_late_empty_section_limits_only_its_view_and_recovers_smoothly() {
        let dim = Dimension::Overworld;
        let mut c = Columns::default();
        for a in -6..=6 {
            for b in -6..=6 {
                if a * a + b * b <= 36 {
                    for y in dim.chunk_rows() {
                        c.install(IVec3::new(a, y, b));
                    }
                }
            }
        }
        let eye = DVec3::new(0.0, 190.0, 0.0);
        let full = c.measure(6, eye, dim);
        assert_eq!((full.complete, full.columns), (113, 113));
        assert_eq!((full.requested, full.guaranteed, full.resident), (192.0, 160.0, 160.0));
        let missing = IVec3::new(3, -1, 0);
        c.remove(missing);
        let loading = c.measure(6, eye, dim);
        assert_eq!((loading.complete, loading.resident), (112, 96.0));
        let mut r = Reveal::default();
        assert_eq!(r.distance(loading, eye, dim, 0.0, true), 96.0);
        assert_eq!(Reveal::default().distance(loading, eye, dim, 0.0, false), 160.0);
        c.install(missing);
        c.install(missing);
        assert_eq!(c.measure(6, eye, dim).resident, 160.0);
        assert_eq!(r.distance(full, eye, dim, 0.05, true), 116.0);
        assert_eq!(r.distance(full, eye, dim, 0.25, true), 160.0);
        assert_eq!(r.distance(loading, eye, dim, 0.0, true), 96.0);
        assert_eq!(r.distance(full, eye + DVec3::X * 64.0, dim, 0.0, true), 160.0);
    }

    #[test]
    fn distance_is_continuous_across_a_negative_chunk_corner_and_independent_of_altitude() {
        let c = Columns::default();
        let radius = |x, z, y| c.measure(6, DVec3::new(x, y, z), Dimension::Overworld).guaranteed;
        let mut last = radius(-48.0, -16.0, 72.0);
        for step in 0..=128 {
            let d = step as f64 * 0.25;
            let next = radius(-48.0 + d, -16.0 + d, 190.0);
            assert!((next - last).abs() <= 0.354);
            assert_eq!(next, radius(-48.0 + d, -16.0 + d, 72.0));
            last = next;
        }
        assert!((radius(16.0, 16.0, 70.0) - 176.726).abs() < 0.01);
        for (rd, x) in [(8, 0.5), (8, 31.5), (16, 12.0), (2, 5.0)] {
            let v = c.measure(rd, DVec3::new(x, 0.0, 3.0), Dimension::Overworld);
            assert!(v.guaranteed <= v.requested && v.guaranteed >= (rd as f32 - 1.5) * 32.0);
        }
    }
}
