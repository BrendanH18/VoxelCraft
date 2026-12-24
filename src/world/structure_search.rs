//! Java's one search for a structure (`ChunkGenerator
//! .findNearestMapStructure`), which `/locate structure`, eyes of ender,
//! dolphins and every explorer map share.
//!
//! It isn't the nearest structure that is wanted, but the first one Java
//! comes to. A structure set spreads its starts over regions of `spacing`
//! chunks, one candidate in each, and the search walks the regions in rings
//! round the origin's own: on a ring every x from west to east, and for each
//! x every z from north to south. The first start on the ring wins, however
//! near the ring's others are, and no further ring is looked at. A miss
//! costs no more than the start's own checks, so nothing is laid out here
//! that the checks don't need. Strongholds stand on concentric rings instead,
//! of which every one is measured.
//!
//! What it answers is `StructurePlacement.getLocatePos`: the north-west
//! corner of the start's chunk at y 0, or the middle of the chunk for buried
//! treasure.
//!
//! The `nearest` functions of the structures themselves measure distances,
//! for benchmarks and tests that want a structure close by.

use glam::{IVec2, IVec3};

use super::biome::Biome;
use super::nether_biome::NetherBiome;
use super::structure::Bounds;
use super::temples::Kind;
use super::terrain::{Dimension, Generator};
use super::village::Style;
use super::world_type::StructureSet;
use super::{
    ancient_city, end_city, nether_complexes, nether_fossil, ruined_portal, trail_ruins, trial_chambers, village,
};

/// The search radius of `/locate structure` (`LocateCommand
/// .MAX_STRUCTURE_SEARCH_RADIUS`) and of an eye of ender, in rings.
pub const COMMAND_RADIUS: i32 = 100;
/// `DolphinSwimToTreasureGoal`'s.
pub const DOLPHIN_RADIUS: i32 = 50;

/// What is looked for: one of Java's structures, or those of one set that
/// the game keeps no apart.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    /// A structure of [`super::temples`]. [`Kind::OceanRuin`] and
    /// [`Kind::AbandonedCamp`] are any of theirs.
    Temple(Kind),
    /// `ocean_ruin_warm` or `ocean_ruin_cold`.
    OceanRuin {
        warm: bool,
    },
    /// `abandoned_camp_<biome>`.
    Camp(Biome),
    /// `village_<style>`, or any (`#village`).
    Village(Option<Style>),
    Stronghold,
    Fortress,
    Bastion,
    NetherFossil,
    AncientCity,
    TrailRuins,
    TrialChambers,
    EndCity,
    /// `mineshaft`, or the badlands' `mineshaft_mesa`.
    Mineshaft {
        mesa: bool,
    },
    /// Any ruined portal (`#ruined_portal`).
    RuinedPortal,
    BuriedTreasure,
}

impl Target {
    /// The target of a name `/locate structure` takes, without `minecraft:`:
    /// Java's ids, the tags without their `#`, and the names the game's
    /// console had before.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "ocean_ruin_warm" => Self::OceanRuin { warm: true },
            "ocean_ruin_cold" => Self::OceanRuin { warm: false },
            "ruined_portal" => Self::RuinedPortal,
            "buried_treasure" => Self::BuriedTreasure,
            "village" => Self::Village(None),
            "village_desert" => Self::Village(Some(Style::Desert)),
            "village_plains" => Self::Village(Some(Style::Plains)),
            "village_savanna" => Self::Village(Some(Style::Savanna)),
            "village_snowy" => Self::Village(Some(Style::Snowy)),
            "village_taiga" => Self::Village(Some(Style::Taiga)),
            "stronghold" => Self::Stronghold,
            "fortress" | "nether_fortress" => Self::Fortress,
            "bastion_remnant" | "bastion" => Self::Bastion,
            "nether_fossil" => Self::NetherFossil,
            "ancient_city" => Self::AncientCity,
            "trail_ruins" => Self::TrailRuins,
            "trial_chambers" => Self::TrialChambers,
            "end_city" => Self::EndCity,
            "mineshaft" | "abandoned_mineshaft" => Self::Mineshaft { mesa: false },
            "mineshaft_mesa" => Self::Mineshaft { mesa: true },
            _ => match name.strip_prefix("abandoned_camp_") {
                Some(biome) => Self::Camp(Biome::from_name(biome).filter(|&b| Kind::AbandonedCamp.allowed(b))?),
                None => Self::Temple(Kind::from_name(name)?),
            },
        })
    }

    fn set(self) -> StructureSet {
        match self {
            Self::Temple(kind) => kind.set(),
            Self::OceanRuin { .. } => StructureSet::OceanRuins,
            Self::Camp(_) => StructureSet::AbandonedCamp,
            Self::Village(_) => StructureSet::Villages,
            Self::Stronghold => StructureSet::Strongholds,
            Self::Fortress | Self::Bastion => StructureSet::NetherComplexes,
            Self::NetherFossil => StructureSet::NetherFossils,
            Self::AncientCity => StructureSet::AncientCities,
            Self::TrailRuins => StructureSet::TrailRuins,
            Self::TrialChambers => StructureSet::TrialChambers,
            Self::EndCity => StructureSet::EndCities,
            Self::Mineshaft { .. } => StructureSet::Mineshafts,
            Self::RuinedPortal => StructureSet::RuinedPortals,
            Self::BuriedTreasure => StructureSet::BuriedTreasures,
        }
    }

    /// Chunks between two regions of the random spread; `None` for
    /// strongholds.
    fn spacing(self) -> Option<i32> {
        Some(match self {
            Self::Temple(kind) => kind.spacing(),
            Self::OceanRuin { .. } => Kind::OceanRuin.spacing(),
            Self::Camp(_) => Kind::AbandonedCamp.spacing(),
            Self::Village(_) => village::SPACING,
            Self::Stronghold => return None,
            Self::Fortress | Self::Bastion => nether_complexes::SPACING,
            Self::NetherFossil => nether_fossil::SPACING,
            Self::AncientCity => ancient_city::SPACING,
            Self::TrailRuins => trail_ruins::SPACING,
            Self::TrialChambers => trial_chambers::SPACING,
            Self::EndCity => end_city::SPACING,
            Self::Mineshaft { .. } | Self::BuriedTreasure => 1,
            Self::RuinedPortal => ruined_portal::SPACING,
        })
    }

    /// Whether `g`'s dimension can hold it at all. Java leaves a structure
    /// set out of a dimension none of whose biomes takes it
    /// (`ChunkGeneratorStructureState.hasBiomesForStructureSet`), so a
    /// search that can't succeed ends at once: rings of regions without a
    /// single start would take minutes.
    fn possible(self, g: &Generator) -> bool {
        if !g.allows(self.set()) {
            return false;
        }
        // An Overworld of one biome has what that biome is tagged for, the
        // Nether's and the End's structures among it.
        if let Some(biome) = g.fixed_biome() {
            return self.grows_in(biome);
        }
        if let Some(biomes) = g.explicit_biomes() {
            return biomes.iter().any(|&b| self.grows_in(b));
        }
        let dimension = match self {
            Self::Fortress | Self::Bastion | Self::NetherFossil => Dimension::Nether,
            Self::EndCity => Dimension::End,
            Self::RuinedPortal if g.shape == Dimension::Nether => Dimension::Nether,
            _ => Dimension::Overworld,
        };
        g.shape == dimension
    }

    /// Whether `biome`, one of any dimension's, is in its
    /// `#has_structure/…` tag.
    fn grows_in(self, biome: Biome) -> bool {
        match self {
            Self::Temple(kind) => kind.allowed(biome),
            Self::OceanRuin { warm } => {
                Kind::OceanRuin.allowed(biome) && super::temples::ocean_ruins::warm(biome) == warm
            }
            Self::Camp(camp) => camp == biome,
            Self::Village(style) => Style::of(biome).is_some_and(|s| style.is_none_or(|want| want == s)),
            Self::AncientCity => ancient_city::allowed(biome),
            Self::TrailRuins => trail_ruins::allowed(biome),
            Self::TrialChambers => trial_chambers::allowed(biome),
            Self::Mineshaft { mesa } => biome.is_overworld() && biome != Biome::DeepDark && biome.is_badlands() == mesa,
            Self::BuriedTreasure => biome.is_beach(),
            Self::Stronghold => biome.is_overworld(),
            Self::RuinedPortal => biome.is_overworld() || biome.nether().is_some(),
            Self::Fortress => biome.nether().is_some(),
            Self::Bastion => biome.nether().is_some_and(|b| b != NetherBiome::BasaltDeltas),
            Self::NetherFossil => biome == Biome::SoulSandValley,
            Self::EndCity => matches!(biome, Biome::EndHighlands | Biome::EndMidlands),
        }
    }

    /// The chunk it starts in if it generates in placement region `region`
    /// (`ChunkGenerator.getStructureGeneratingAt`).
    fn start(self, g: &Generator, region: IVec2) -> Option<IVec2> {
        match self {
            Self::Temple(kind) => g.temples.start_in(g, kind, region),
            Self::OceanRuin { warm } => {
                g.temples.start_in(g, Kind::OceanRuin, region).filter(|&s| g.temples.ocean_ruin_is_warm(g, s) == warm)
            }
            Self::Camp(biome) => g.temples.camp_in(g, biome, region),
            Self::Village(style) => g.villages.start_in(g, region, style),
            Self::Stronghold => None,
            Self::Fortress => g.fortresses()?.start_in(region),
            Self::Bastion => g.fortresses()?.bastions.start_in(region),
            Self::NetherFossil => g.nether_fossil_start(region),
            Self::AncientCity => g.ancient_cities.stub(g, region).map(|_| g.ancient_cities.start_chunk(region)),
            Self::TrailRuins => g.trail_ruins.start_in(g, region),
            Self::TrialChambers => g.trial_chambers.start_in(g, region),
            Self::EndCity => g.end_city_start(region),
            Self::Mineshaft { mesa } => g.mineshafts.starts_as(g, region, mesa).then_some(region),
            Self::RuinedPortal => g.ruined_portals.get(g, region).map(|_| g.ruined_portals.start(region)),
            Self::BuriedTreasure => g.buried_treasure.valid(g, region).then_some(region),
        }
    }

    /// The box round the pieces of the one that starts in placement region
    /// `region`, for the maps' targets that can be stood in.
    fn pieces(self, g: &Generator, region: IVec2) -> Option<Bounds> {
        match self {
            Self::Temple(kind) => g.temples.bounds_in(g, kind, region),
            Self::OceanRuin { .. } => g.temples.bounds_in(g, Kind::OceanRuin, region),
            Self::Camp(_) => g.temples.bounds_in(g, Kind::AbandonedCamp, region),
            Self::Village(_) => g.villages.get(g, region).map(|v| v.bounds),
            Self::AncientCity => g.ancient_cities.get(g, region).map(|c| c.bounds),
            Self::TrialChambers => g.trial_chambers.get(g, region)?.extent,
            Self::Mineshaft { .. } => g.mineshafts.get(g, region).map(|m| m.bounds),
            _ => None,
        }
    }

    /// `StructureStart.getBoundingBox`: [`Target::pieces`], and 12 blocks more
    /// on every side of a structure the ground is fitted to
    /// (`Structure.adjustBoundingBox`; `terrain_adaptation` in its file).
    fn bounds(self, g: &Generator, region: IVec2) -> Option<Bounds> {
        let fitted = match self {
            Self::Temple(kind) => matches!(kind, Kind::Outpost | Kind::AbandonedCamp),
            Self::Camp(_)
            | Self::Village(_)
            | Self::Stronghold
            | Self::NetherFossil
            | Self::AncientCity
            | Self::TrailRuins
            | Self::TrialChambers => true,
            Self::OceanRuin { .. }
            | Self::Fortress
            | Self::Bastion
            | Self::EndCity
            | Self::Mineshaft { .. }
            | Self::RuinedPortal
            | Self::BuriedTreasure => false,
        };
        let more = IVec3::splat(if fitted { 12 } else { 0 });
        self.pieces(g, region).map(|b| Bounds { min: b.min - more, max: b.max + more })
    }

    /// `StructurePlacement.getLocatePos` of a start.
    fn position(self, start: IVec2) -> IVec3 {
        let offset = if self == Self::BuriedTreasure { 9 } else { 0 };
        IVec3::new(start.x * 16 + offset, 0, start.y * 16 + offset)
    }
}

/// `ChunkGenerator.findNearestMapStructure`: where a search for `targets`
/// from `from` over the rings 0 to `radius` leads. Starts `skip` holds are
/// passed over, as `skip_existing_chunks` passes over those an earlier map
/// has referenced.
pub fn find(
    g: &Generator,
    targets: &[Target],
    from: IVec3,
    radius: i32,
    skip: &dyn Fn(IVec2) -> bool,
) -> Option<IVec3> {
    let distance = |p: IVec3| (p - from).as_i64vec3().length_squared();
    let mut nearest: Option<IVec3> = None;
    let mut keep = |p: IVec3| {
        if nearest.is_none_or(|n| distance(p) < distance(n)) {
            nearest = Some(p);
        }
    };
    let mut spread: Vec<(Target, i32)> = Vec::new();
    for &target in targets.iter().filter(|t| t.possible(g)) {
        match target.spacing() {
            Some(spacing) => spread.push((target, spacing)),
            None => {
                // No map leads to a stronghold, so none is ever skipped.
                if let Some(start) = g.strongholds.closest(g, from) {
                    keep(target.position(start));
                }
            }
        }
    }
    let chunk = IVec2::new(from.x, from.z).div_euclid(IVec2::splat(16));
    for ring in 0..=if spread.is_empty() { -1 } else { radius } {
        let mut found = false;
        for &(target, spacing) in &spread {
            let home = chunk.div_euclid(IVec2::splat(spacing));
            let start = edge(ring).find_map(|at| target.start(g, home + at).filter(|&s| !skip(s)));
            if let Some(start) = start {
                found = true;
                keep(target.position(start));
            }
        }
        if found {
            break;
        }
    }
    nearest
}

/// The regions of a ring in Java's order: x from west to east, and z from
/// north to south for each.
fn edge(ring: i32) -> impl Iterator<Item = IVec2> {
    (-ring..=ring).flat_map(move |x| {
        let step = if x.abs() == ring { 1 } else { 2 * ring };
        (-ring..=ring).step_by(step.max(1) as usize).map(move |z| IVec2::new(x, z))
    })
}

/// `StructureManager.getStructureAt`: the start chunk of the `target` whose
/// box holds `p`.
pub fn around(g: &Generator, target: Target, p: IVec3) -> Option<IVec2> {
    let spacing = target.spacing().filter(|_| target.possible(g))?;
    let chunk = IVec2::new(p.x, p.z).div_euclid(IVec2::splat(16));
    // `StructureManager.startsForStructure` knows the starts of the eight
    // chunks round `p`'s in every direction.
    let (lo, hi) = (chunk - 8, chunk + 8);
    let (from, to) = (lo.div_euclid(IVec2::splat(spacing)), hi.div_euclid(IVec2::splat(spacing)));
    (from.x..=to.x).flat_map(|x| (from.y..=to.y).map(move |z| IVec2::new(x, z))).find_map(|region| {
        let start = target.start(g, region).filter(|s| s.cmpge(lo).all() && s.cmple(hi).all())?;
        target.bounds(g, region)?.contains(p).then_some(start)
    })
}

#[cfg(test)]
mod tests;
