//! What Detailed Sky takes from the CPU: how much of it a view shows, and
//! the few numbers its shaders can't work out (`sky_common.wgsl`,
//! `fog.wgsl`). They travel in `Globals::end_flash`, which only the End
//! reads otherwise.

use super::FrameParams;
use crate::world::{
    nether::LAVA_SEA,
    terrain::{Dimension, SEA_LEVEL, options::FLAT_SEA_LEVEL},
};
use voxelcraft::atmosphere::{self, Medium};

/// The height of the sea the Overworld's air is laid over.
pub(super) fn sea_level(p: &FrameParams) -> f64 {
    f64::from(if p.flat && p.dimension.shape() == Dimension::Overworld { FLAT_SEA_LEVEL } else { SEA_LEVEL })
}

/// How far the void's darkness has closed in on the eye, 0 to 1.
pub(super) fn void_darkness(p: &FrameParams) -> f32 {
    let range = atmosphere::void_darkness_range(p.flat);
    ((range + atmosphere::dimension(p.dimension).min_y - p.camera.y as f32) / range).clamp(0.0, 1.0)
}

/// How much of the detailed sky `p` shows, 0 to 1. Water, lava and powder
/// snow keep Java's fog. So do Blindness, Darkness and the void, which
/// close in from a full sky instead of switching it off.
pub(super) fn detail(p: &FrameParams) -> f32 {
    if !p.effects.sky || p.medium != Medium::Air {
        return 0.0;
    }
    let d = atmosphere::dimension(p.dimension);
    let open = 1.0 - void_darkness(p);
    // Java's fog in clear air ends here at its nearest, in full rain.
    let nearest = (d.fog_end - 256.0).max(d.fog_end.min(96.0));
    if p.fog_start <= d.fog_start && p.fog_end >= nearest {
        return open;
    }
    let reach = (p.fog_end / p.fog_render[1].max(1.0)).clamp(0.0, 1.0);
    open * reach * reach
}

/// `Globals::end_flash` with Detailed Sky on. The Overworld's is the eye's
/// height over the sea, the dawn mist's thickness, nothing, and the
/// lightning flash. The Nether's starts with the eye's height over the lava
/// sea. The End keeps its flash.
pub(super) fn inputs(p: &FrameParams) -> [f32; 4] {
    match p.dimension.skybox() {
        Dimension::Overworld | Dimension::Custom(_) => {
            [(p.camera.y - sea_level(p)) as f32, mist(p), 0.0, f32::from(lightning_flash(p))]
        }
        Dimension::Nether => [(p.camera.y - f64::from(LAVA_SEA + 1)) as f32, 0.0, 0.0, 0.0],
        Dimension::End => p.lightmap.end_flash.unwrap_or([0.0, 1.0, 0.0, 0.0]),
    }
}

/// Mist over low ground, from before sunrise until the sun has climbed
/// about twenty degrees. None in rain or below ground.
pub(super) fn mist(p: &FrameParams) -> f32 {
    if p.sun_dir.x <= 0.0 {
        return 0.0;
    }
    let smooth = |from: f32, to: f32, v: f32| {
        let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let dawn = smooth(-0.30, -0.02, p.sun_dir.y) * (1.0 - smooth(0.10, 0.36, p.sun_dir.y));
    let above = smooth(-14.0, -2.0, (p.camera.y - sea_level(p)) as f32);
    dawn * above * (1.0 - p.rain.clamp(0.0, 1.0))
}

/// Whether a bolt lights the sky this frame, in step with the lightmap: a
/// flash gives the Overworld noon's sky light (`atmosphere::sky_light`)
/// when the hour or the rain would give less. Hide Sky Flashes hides both.
fn lightning_flash(p: &FrameParams) -> bool {
    // A fixed sun and a bright lightmap are valid even at midnight.
    if p.lightmap.celestials.is_some() {
        return p.lightmap.sky_flash;
    }
    if p.daylight < 1.0 {
        return false;
    }
    let ticks = f64::from(p.sun_dir.y.atan2(p.sun_dir.x) / std::f32::consts::TAU) * atmosphere::DAY_TICKS;
    let hour = atmosphere::sample(&atmosphere::DAY_SKY_LIGHT_FACTOR, ticks, |t, a, b| a + (b - a) * t);
    hour < 0.995 || p.rain > 0.01
}

// `surface_tests::scene` is Linux only.
#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::super::surface_tests::scene;
    use super::*;
    use crate::render::{Effects, Quality};
    use glam::Vec3;

    /// Plain air over the sea, as `atmosphere::fog` gives it.
    fn air(dimension: Dimension) -> FrameParams {
        let d = atmosphere::dimension(dimension);
        let mut p = scene();
        p.dimension = dimension;
        p.camera.y = 80.0;
        (p.fog_start, p.fog_end) = (d.fog_start, d.fog_end);
        p.fog_render = [172.8, 192.0];
        p
    }

    fn sun(p: &mut FrameParams, day_time: f32) {
        let angle = day_time * std::f32::consts::TAU;
        p.sun_dir = Vec3::new(angle.cos(), angle.sin(), 0.25).normalize();
    }

    #[test]
    fn detailed_sky_is_whole_in_open_air_and_absent_in_fluids() {
        for dimension in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
            let mut p = air(dimension);
            assert_eq!(detail(&p), 1.0, "{dimension:?}");
            for medium in [Medium::Water, Medium::Lava, Medium::PowderSnow] {
                p.medium = medium;
                assert_eq!(detail(&p), 0.0);
            }
            p.medium = Medium::Air;
            p.effects = Effects { sky: false, ..Effects::all(Quality::High) };
            assert_eq!(detail(&p), 0.0);
        }
        // The thickest rain fog is still open air.
        let mut p = air(Dimension::Overworld);
        (p.fog_start, p.fog_end, p.rain) = (-160.0, 768.0, 1.0);
        assert_eq!(detail(&p), 1.0);
    }

    /// Blindness and Darkness start at the render distance and close in.
    #[test]
    fn blindness_and_the_void_close_the_sky_without_a_jump() {
        let mut last = 1.0;
        for step in 0..=20 {
            let mut p = air(Dimension::Overworld);
            let reach = 192.0 + (5.0 - 192.0) * step as f32 / 20.0;
            (p.fog_start, p.fog_end) = (reach * 0.25, reach);
            let now = detail(&p);
            assert!(now <= last && last - now < 0.11, "{step}: {last} to {now}");
            last = now;
        }
        assert!(last < 0.001);
        let mut p = air(Dimension::Overworld);
        p.camera.y = -32.0;
        assert_eq!(detail(&p), 1.0);
        p.camera.y = -48.0;
        assert_eq!(detail(&p), 0.5);
        p.camera.y = -70.0;
        assert_eq!(detail(&p), 0.0);
    }

    #[test]
    fn lightning_shows_only_where_it_brightens_the_sky_light() {
        let flash = |day_time, rain, daylight| {
            let mut p = air(Dimension::Overworld);
            sun(&mut p, day_time);
            (p.rain, p.daylight) = (rain, daylight);
            lightning_flash(&p)
        };
        // Clear noon is as bright as a flash, so nothing changes.
        assert!(!flash(0.25, 0.0, 1.0));
        // Java's factors: rain at noon 0.7625, night 0.24.
        assert!(!flash(0.25, 1.0, 0.7625) && flash(0.25, 1.0, 1.0));
        assert!(!flash(0.75, 0.0, 0.24) && flash(0.75, 0.0, 1.0));
    }

    #[test]
    fn mist_comes_only_at_dawn_on_dry_days_above_ground() {
        let at = |day_time, rain, y| {
            let mut p = air(Dimension::Overworld);
            sun(&mut p, day_time);
            (p.rain, p.camera.y) = (rain, y);
            mist(&p)
        };
        assert!(at(0.0, 0.0, 80.0) > 0.9 && at(0.02, 0.0, 80.0) > 0.8);
        for time in [0.25, 0.5, 0.52, 0.75] {
            assert_eq!(at(time, 0.0, 80.0), 0.0, "{time}");
        }
        assert_eq!(at(0.0, 1.0, 80.0), 0.0);
        assert_eq!(at(0.0, 0.0, 40.0), 0.0);
    }

    #[test]
    fn flat_custom_levels_take_their_sea_from_the_land_and_their_flashes_from_the_type() {
        use super::super::surface_tests::custom_sky;
        let mut p = custom_sky("overworld", 315.0, "full_moon");
        assert_eq!(sea_level(&p), f64::from(FLAT_SEA_LEVEL));
        assert_eq!(inputs(&p)[3], 0.0);
        p.lightmap.sky_flash = true;
        assert_eq!(inputs(&p)[3], 1.0);
        let moon = p.lightmap.celestials.unwrap().moon;
        assert_eq!(crate::render::shadow_light(p.sun_dir, p.lightmap.celestials), Some(Vec3::from_array(moon)));
        let dark = custom_sky("overworld", 180.0, "full_moon");
        assert_eq!(crate::render::shadow_light(dark.sun_dir, dark.lightmap.celestials), None);
        let mut end = custom_sky("end", 315.0, "full_moon");
        end.lightmap.end_flash = Some([0.6, 0.8, 0.0, 0.4]);
        assert_eq!(inputs(&end), [0.6, 0.8, 0.0, 0.4]);
        assert_eq!(sea_level(&end), f64::from(FLAT_SEA_LEVEL));
        assert_eq!(super::super::horizon::aerial_haze(&end), 0.0);
    }

    /// The End's flash reaches its shader as it did without the setting.
    #[test]
    fn the_end_keeps_its_flash_and_the_nether_gets_its_sea() {
        let mut p = air(Dimension::End);
        p.lightmap.end_flash = Some([0.6, 0.8, 0.0, 0.4]);
        assert_eq!(inputs(&p), [0.6, 0.8, 0.0, 0.4]);
        assert_eq!(inputs(&air(Dimension::Nether))[0], 48.0);
    }
}
