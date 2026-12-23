//! v1.14 Track 10: the golems', the witch's, the illagers', the vex's and
//! the ravager's textures in the mob atlas: their indices (one run after
//! the Nether's and the End's), sizes and Java paths. Their art is in
//! `mob_skins::golems`, `copper_golem`, `witch`, `illagers`, `vex` and
//! `ravager`.

use super::{STRIDER_COLD_BABY, Tex};

pub const IRON_GOLEM: Tex = STRIDER_COLD_BABY + 1;
/// `IronGolemCrackinessLayer`'s three, from low to high.
pub const IRON_GOLEM_CRACKS: Tex = IRON_GOLEM + 1;
pub const SNOW_GOLEM: Tex = IRON_GOLEM_CRACKS + 3;
/// By `WeatheringCopper.WeatherState`: unaffected, exposed, weathered and
/// oxidized; then the four eyes layers in the same order.
pub const COPPER_GOLEM: Tex = SNOW_GOLEM + 1;
pub const COPPER_GOLEM_EYES: Tex = COPPER_GOLEM + 4;
pub const WITCH: Tex = COPPER_GOLEM_EYES + 4;
pub const PILLAGER: Tex = WITCH + 1;
pub const VINDICATOR: Tex = PILLAGER + 1;
pub const EVOKER: Tex = VINDICATOR + 1;
pub const ILLUSIONER: Tex = EVOKER + 1;
pub const VEX: Tex = ILLUSIONER + 1;
pub const VEX_CHARGING: Tex = VEX + 1;
pub const RAVAGER: Tex = VEX_CHARGING + 1;
pub const EVOKER_FANGS: Tex = RAVAGER + 1;

/// Whether `t` is one of these.
pub const fn contains(t: Tex) -> bool {
    t >= IRON_GOLEM && t <= EVOKER_FANGS
}

/// Each layer's size: `IronGolemModel` and `RavagerModel` 128 × 128,
/// `WitchModel` 64 × 128, `VexModel` 32 × 32, `EvokerFangsModel` 64 × 32,
/// the rest 64 × 64.
pub(super) const fn size(t: Tex) -> [usize; 2] {
    match t {
        WITCH => [64, 128],
        RAVAGER => [128, 128],
        VEX | VEX_CHARGING => [32, 32],
        EVOKER_FANGS => [64, 32],
        _ if t < SNOW_GOLEM => [128, 128],
        _ => [64, 64],
    }
}

/// Java's path of each.
pub(super) fn golem_illager_path(t: Tex) -> String {
    const CRACKS: [&str; 3] = ["low", "medium", "high"];
    const STAGES: [&str; 4] = ["", "_exposed", "_weathered", "_oxidized"];
    match t {
        IRON_GOLEM => "iron_golem/iron_golem".into(),
        SNOW_GOLEM => "snow_golem/snow_golem".into(),
        WITCH => "witch/witch".into(),
        PILLAGER => "illager/pillager".into(),
        VINDICATOR => "illager/vindicator".into(),
        EVOKER => "illager/evoker".into(),
        ILLUSIONER => "illager/illusioner".into(),
        VEX => "illager/vex".into(),
        VEX_CHARGING => "illager/vex_charging".into(),
        RAVAGER => "illager/ravager".into(),
        EVOKER_FANGS => "illager/evoker_fangs".into(),
        _ if t < SNOW_GOLEM => {
            format!("iron_golem/iron_golem_crackiness_{}", CRACKS[usize::from(t - IRON_GOLEM_CRACKS)])
        }
        _ if t < COPPER_GOLEM_EYES => {
            format!("copper_golem/copper_golem{}", STAGES[usize::from(t - COPPER_GOLEM)])
        }
        _ => format!("copper_golem/copper_golem_eyes{}", STAGES[usize::from(t - COPPER_GOLEM_EYES)]),
    }
}
