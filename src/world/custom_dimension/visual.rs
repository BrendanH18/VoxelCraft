//! Temporary interface for the separate visual and audio implementation.
use super::Dimension;

#[derive(Debug, Default, PartialEq)]
pub struct Visuals {
    pub ambient_light_color: [f32; 3],
    pub sky_light_factor: f32,
}

impl Visuals {
    pub fn parse(_: &serde_json::Value) -> Result<Self, String> {
        Ok(Self { sky_light_factor: 1.0, ..Self::default() })
    }
}

impl Dimension {
    pub fn visual_sun_angle(self, ticks: u32) -> f32 {
        if self.has_day_timeline() { crate::simulation::lighting::sun_angle(ticks) } else { 0.0 }
    }

    pub fn visual_moon_phase(self, day: i64) -> u8 {
        if self.has_moon_timeline() { day.rem_euclid(8) as u8 } else { 0 }
    }
}
