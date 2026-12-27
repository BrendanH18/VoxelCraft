//! Camera-facing rain and snow geometry for the desktop client.

use crate::render::weather::WeatherVertex;
pub(super) use crate::simulation::weather::{Precipitation, Weather, precipitation, rain_at};
use crate::world::World;
use crate::world::noise::hash3;
use glam::{DVec3, IVec3};

const HALF_HEIGHT: f64 = 14.0;

/// Camera-facing rain and snow sheets on the columns around the camera,
/// stopping at Java's MOTION_BLOCKING height, out to Weather Effect
/// Radius `radius` blocks (`weatherRadius`, v1.0 final F6; Java's 3 to 10).
pub(super) fn sheets(world: &World, camera: DVec3, strength: f32, radius: i32, out: &mut Vec<WeatherVertex>) {
    let radius = radius.max(1);
    out.clear();
    if strength <= 0.0 || !world.generator.dimension.can_have_weather() {
        return;
    }
    let c = camera.floor().as_ivec3();
    for dz in -radius..=radius {
        for dx in -radius..=radius {
            let d2 = dx * dx + dz * dz;
            if d2 > radius * radius {
                continue;
            }
            let (x, z) = (c.x + dx, c.z + dz);
            // Level.getHeight returns minY in an empty column. The client
            // skips unloaded columns, but rain can fall into the void.
            let (first_free, ground) = match world.weather_surface(x, z) {
                Some(h) => (h + 1, h),
                None if world.column_loaded(x, z) => (world.min_y(), c.y),
                None => continue,
            };
            let kind = precipitation(world, x, z, ground);
            if kind == Precipitation::None {
                continue;
            }
            let bottom = f64::from(first_free).max(camera.y - HALF_HEIGHT);
            let top = camera.y + HALF_HEIGHT;
            if bottom >= top {
                continue;
            }
            // Face the camera, turning about the vertical axis.
            let centre = DVec3::new(x as f64 + 0.5, 0.0, z as f64 + 0.5);
            let to_cam = DVec3::new(camera.x - centre.x, 0.0, camera.z - centre.z);
            let side = if to_cam.length_squared() > 1e-6 {
                DVec3::new(-to_cam.z, 0.0, to_cam.x).normalize() * 0.5
            } else {
                DVec3::X * 0.5
            };
            // Java's `WeatherEffectRenderer.prepareInstances`: from full
            // (snow 0.8) at the camera to half at the weather radius.
            let max = if kind == Precipitation::Snow { 0.8 } else { 1.0 };
            let near = (d2 as f32 / (radius * radius) as f32).min(1.0);
            let alpha = ((max + (0.5 - max) * near) * strength * 255.0) as u8;
            let snow = if kind == Precipitation::Snow { 255 } else { 0 };
            let seed = (hash3(x, 0, z, 0x5EED) % 1000) as f32 / 10.0;
            // v1.0 R15b: Java's light for the column
            // (`WeatherEffectRenderer`): `getLightCoords` at the camera's
            // height or the column's top, whichever is higher; snow
            // brightens both levels to (3l + 15) / 4.
            let sample = IVec3::new(x, c.y.max(first_free), z);
            let (mut sky, mut block) = (world.sky_light(sample).unwrap_or(15), world.block_light(sample));
            if kind == Precipitation::Snow {
                (sky, block) = ((sky * 3 + 15) / 4, (block * 3 + 15) / 4);
            }
            let rel = |p: DVec3| (p - camera).as_vec3().to_array();
            let corner = |s: f64, y: f64, u: f32| WeatherVertex {
                pos: rel(centre + side * s + DVec3::Y * y),
                uv: [u, y as f32],
                seed,
                params: [snow, sky * 17, alpha, block * 17],
            };
            let (a, b) = (corner(-1.0, bottom, 0.0), corner(1.0, bottom, 1.0));
            let (cc, d) = (corner(1.0, top, 1.0), corner(-1.0, top, 0.0));
            out.extend([a, b, cc, a, cc, d]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::particles::{Kind, Setting, System};
    use crate::world::{
        block::Block,
        chunk::ChunkData,
        terrain::{Dimension, Generation, Generator},
        world_type::{BiomeName, FlatSettings, WorldKind, WorldOptions},
    };
    use glam::IVec2;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    fn sheet_bases(vertices: &[WeatherVertex]) -> impl Iterator<Item = &WeatherVertex> {
        let (sheets, remainder) = vertices.as_chunks::<6>();
        assert!(remainder.is_empty(), "each weather sheet needs two complete triangles");
        sheets.iter().map(|sheet| &sheet[0])
    }

    #[test]
    fn sheets_and_splashes_stop_on_glass_and_follow_a_hole_in_the_roof() {
        let camera = DVec3::new(16.5, 65.0, 16.5);
        let mut vertices = Vec::new();
        for (biome, snow) in [("plains", false), ("snowy_plains", true), ("desert", false)] {
            let flat = FlatSettings { biome: BiomeName::parse(biome).unwrap(), ..Default::default() };
            let options = Arc::new(WorldOptions::new(WorldKind::Flat(flat)));
            let generator = Generator::with_options(7, Dimension::Overworld, Generation::LATEST, options);
            let mut world = World::new_remote(Arc::new(generator), 2);
            world.load_test_column(IVec2::ZERO, world.min_y() - 1);
            let mut roof = ChunkData::Uniform(Block::AIR);
            for x in 6..=26 {
                for z in 6..=26 {
                    roof.set(x, 3, z, Block::GLASS);
                }
            }
            world.receive_chunk(IVec3::new(0, 2, 0), Arc::new(roof));
            world.receive_chunk(IVec3::new(1, 2, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
            assert!(world.set_block(IVec3::new(16, 63, 16), Block::STONE));
            let light = IVec3::new(16, 68, 16);
            assert!(world.set_block(light, Block::LIGHT));
            let deadline = Instant::now() + Duration::from_secs(30);
            while world.snow_line_at(16, 16).is_none() || world.snow_line_at(32, 16).is_none() {
                assert!(Instant::now() < deadline);
                world.update_background();
                std::thread::yield_now();
            }
            sheets(&world, camera, 1.0, 1, &mut vertices);
            let mut particles = System::new(5);
            particles.rain(&world, camera, 1.0, Setting::All, true);
            assert_eq!(particles.pool.iter().next().is_some(), biome == "plains");
            assert!(particles.pool.iter().all(|p| p.style == Kind::Rain && (68.0..68.01).contains(&p.pos.y)));
            if biome == "desert" {
                assert!(vertices.is_empty());
                continue;
            }
            assert_eq!(vertices.len(), 5 * 6);
            assert!(vertices.iter().all(|v| v.params[0] == if snow { 255 } else { 0 }));
            assert!(sheet_bases(&vertices).all(|base| base.pos[1] == 3.0));
            // A light directly above the centre glass lights that sheet
            // at full strength, even though the camera is below the roof.
            assert_eq!(sheet_bases(&vertices).filter(|base| base.params[3] == 255).count(), 1);
            assert!(world.set_block(light, Block::AIR));
            assert!(world.set_block(IVec3::new(16, 67, 16), Block::AIR));
            sheets(&world, camera, 1.0, 1, &mut vertices);
            assert_eq!(sheet_bases(&vertices).filter(|base| base.pos[1] == -1.0).count(), 1);
            assert!(world.set_block(IVec3::new(16, 63, 16), Block::AIR));
            sheets(&world, camera, 1.0, 1, &mut vertices);
            assert_eq!(sheet_bases(&vertices).filter(|base| base.pos[1] == -HALF_HEIGHT as f32).count(), 1);
            sheets(&world, camera.with_x(31.5), 1.0, 1, &mut vertices);
            assert_eq!(vertices.len(), 4 * 6, "skip the incomplete neighbouring column");
        }
    }
}
