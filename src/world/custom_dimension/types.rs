//! Dimension types, independently of which generator supplies the land.
use serde_json::Value;

use super::Dimension;

#[derive(Debug, PartialEq)]
pub struct DimensionType {
    pub environment: Dimension,
    pub min_y: i32,
    pub max_y: i32,
    pub logical_height: i32,
    pub scale: f64,
    pub has_ceiling: bool,
    pub has_skylight: bool,
    pub ambient_light: f32,
    pub ambient_light_color: [f32; 3],
    pub sky_light_factor: f32,
}

impl DimensionType {
    pub(super) fn parse(v: &Value) -> Result<Self, String> {
        let id = crate::datapack::bare(v.as_str().ok_or("expected a dimension type id")?);
        let d = match id {
            "overworld" | "overworld_caves" => Dimension::Overworld,
            "the_nether" => Dimension::Nether,
            "the_end" => Dimension::End,
            _ => return Err(format!("unknown dimension type {id:?}")),
        };
        Ok(Self {
            environment: d,
            min_y: d.min_y(),
            max_y: d.max_y(),
            logical_height: d.logical_height(),
            scale: d.coordinate_scale(),
            has_ceiling: d.has_ceiling() || id == "overworld_caves",
            has_skylight: d.has_skylight(),
            ambient_light: d.ambient_light(),
            ambient_light_color: d.ambient_light_color(),
            sky_light_factor: d.visual_sky_light_factor(),
        })
    }
}
