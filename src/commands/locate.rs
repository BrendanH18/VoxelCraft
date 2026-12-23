//! v1.12 Track 2: `/locate` as Java 26.4's `LocateCommand` runs it: a
//! command like the others, for the server's console, a LAN guest with
//! level 2, command blocks, functions and `/execute`, searching from the
//! source's position in the source's level ([verification
//! record](../../docs/verification/2026-12-14-v1.12-track-2-server-leftovers.md)).
//!
//! Until v1.12 only the desktop host's console ran it, from the host's
//! position. The desktop expands its older bare forms (`locate village`)
//! before dispatch so they get the same clickable coordinates. A structure
//! is found by Java's own search since v1.14 ([`structure_search`]).

use glam::{IVec2, IVec3};

use super::reader::{Parse, Reader};
use super::{Server, Source};
use crate::text::{ClickEvent, GREEN, HoverEvent, Style, Text};
use crate::world::chunk::{WORLD_MAX_Y, WORLD_MIN_Y};
use crate::world::nether_biome::NetherBiome;
use crate::world::structure_search::{self, Target};
use crate::world::terrain::{Biome, Generator};

/// What `/locate` looks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Locate {
    /// `locate structure <structure>`: a structure name [`search`] knows,
    /// without `minecraft:`.
    Structure(String),
    /// `locate biome <biome>`, an Overworld biome.
    Biome(Biome),
    /// `locate biome <biome>`, a Nether one.
    NetherBiome(NetherBiome),
}

/// The structure names [`search`] knows, which completion suggests: Java's
/// structure ids and tags this game generates, and the older names its
/// console took.
pub const STRUCTURES: [&str; 32] = [
    "abandoned_camp",
    "abandoned_mineshaft",
    "ancient_city",
    "bastion_remnant",
    "buried_treasure",
    "desert_pyramid",
    "end_city",
    "fortress",
    "igloo",
    "jungle_pyramid",
    "mansion",
    "mineshaft",
    "mineshaft_mesa",
    "monument",
    "nether_fortress",
    "nether_fossil",
    "ocean_ruin",
    "ocean_ruin_cold",
    "ocean_ruin_warm",
    "pillager_outpost",
    "ruined_portal",
    "shipwreck",
    "stronghold",
    "swamp_hut",
    "trail_ruins",
    "trial_chambers",
    "village",
    "village_desert",
    "village_plains",
    "village_savanna",
    "village_snowy",
    "village_taiga",
];

/// Whether [`search`] knows `name` (without `minecraft:`).
pub fn is_structure(name: &str) -> bool {
    Target::from_name(name).is_some()
}

/// `locate`'s arguments after the word (`LocateCommand.register`):
/// `structure`, `biome` or `poi`, then the id.
pub(super) fn parse(r: &mut Reader) -> Parse<Locate> {
    r.space()?;
    let kind = r.literal_with_hidden(&["biome", "structure"], &["poi"])?;
    r.space()?;
    let start = r.at;
    match kind {
        "structure" => {
            r.suggest(start, STRUCTURES);
            let id = r.id()?;
            if !is_structure(id) {
                return r.error_at(start, unknown(id, "worldgen/structure"));
            }
            Ok(Locate::Structure(id.to_string()))
        }
        "biome" => {
            let overworld = Biome::ALL.iter().map(|b| b.name());
            let mut names: Vec<&str> = overworld.chain(NetherBiome::ALL.iter().map(|b| b.name())).collect();
            names.sort_unstable();
            r.suggest(start, names);
            let id = r.id()?;
            if let Some(nether) = NetherBiome::from_name(id) {
                return Ok(Locate::NetherBiome(nether));
            }
            match Biome::from_name(id) {
                Some(biome) => Ok(Locate::Biome(biome)),
                None => r.error_at(start, unknown(id, "worldgen/biome")),
            }
        }
        // No point of interest is kept for a search here yet.
        _ => {
            let id = r.id()?;
            r.error_at(start, unknown(id, "point_of_interest_type"))
        }
    }
}

/// `ResourceArgument.ERROR_UNKNOWN_RESOURCE` (`argument.resource.not_found`).
fn unknown(id: &str, registry: &str) -> String {
    let id = if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") };
    format!("Can't find element '{id}' of type 'minecraft:{registry}'")
}

/// Where the search for `what` from `from` in `generator`'s dimension leads;
/// `None` when there is none in reach or none in that dimension.
pub fn search(generator: &Generator, from: IVec3, what: &Locate) -> Option<IVec3> {
    let column = IVec2::new(from.x, from.z);
    match what {
        Locate::Biome(biome) => {
            let found = generator.nearest_biome(column, *biome, 12_800)?;
            // `FixedBiomeSource.findClosestBiome3d`: right where it is asked,
            // `getMinY() + 1` to `getMaxY() + 1`.
            let here = from.with_y(from.y.clamp(WORLD_MIN_Y + 1, WORLD_MAX_Y));
            Some(if generator.fixed_biome().is_some() { here } else { found })
        }
        Locate::NetherBiome(biome) => generator.nearest_nether_biome(from, *biome, 12_800),
        Locate::Structure(key) => {
            let target = Target::from_name(key)?;
            structure_search::find(generator, &[target], from, structure_search::COMMAND_RADIUS, &|_| false)
        }
    }
}

/// The plain line and distance for callers without styled chat.
pub fn result(what: &Locate, from: IVec3, found: IVec3) -> (String, i32) {
    let (line, distance) = result_text(what, from, found);
    (line.into_string(), distance)
}

/// `LocateCommand.showLocateResult`: the line `sendSuccess` sends and the
/// command's result, the distance. A structure's height isn't told (`~`),
/// and its distance is across the ground; a biome's is in three dimensions.
fn result_text(what: &Locate, from: IVec3, found: IVec3) -> (Text, i32) {
    let include_y = !matches!(what, Locate::Structure(_));
    let d = (found - from).as_i64vec3();
    let squared = if include_y { d.x * d.x + d.y * d.y + d.z * d.z } else { d.x * d.x + d.z * d.z };
    // `Mth.floor(Mth.sqrt(..))`: a float square root.
    let distance = (squared as f32).sqrt().floor() as i32;
    let IVec3 { x, y, z } = found;
    let y = if include_y { y.to_string() } else { "~".into() };
    let style = Style::color(GREEN)
        .with_click(ClickEvent::SuggestCommand(format!("/tp @s {x} {y} {z}")))
        .with_hover(HoverEvent::ShowText(Text::plain(crate::dialog::text::tr("chat.coordinates.tooltip"))));
    let coordinates = Text::styled(&format!("[{x}, {y}, {z}]"), style);
    let line = Text::translate(
        "The nearest %s is at %s (%s blocks away)",
        &[Text::plain(printable(what)), coordinates, Text::plain(distance.to_string())],
        &Style::default(),
    );
    (line, distance)
}

/// `ResourceOrTagArgument.Result.asPrintable`: the id with its namespace.
pub fn printable(what: &Locate) -> String {
    match what {
        Locate::Structure(key) => format!("minecraft:{key}"),
        Locate::Biome(b) => format!("minecraft:{}", b.name()),
        Locate::NetherBiome(b) => format!("minecraft:{}", b.name()),
    }
}

/// `LocateCommand`'s failures when nothing is found.
pub fn not_found(what: &Locate) -> String {
    match what {
        Locate::Structure(_) => format!("Could not find a structure of type \"{}\" nearby", printable(what)),
        _ => format!("Could not find a biome of type \"{}\" within a reasonable distance", printable(what)),
    }
}

/// [`search`] and [`result`] together: the plain feedback and the distance, or the failure.
pub fn locate(generator: &Generator, from: IVec3, what: &Locate) -> Result<(String, i32), String> {
    find(generator, from, what).map(|at| result(what, from, at))
}

/// Java logs how long the search took, including an unsuccessful search.
fn find(generator: &Generator, from: IVec3, what: &Locate) -> Result<IVec3, String> {
    let started = std::time::Instant::now();
    let found = search(generator, from, what);
    log::info!("Locating element {} took {} ms", printable(what), started.elapsed().as_millis());
    found.ok_or_else(|| not_found(what))
}

impl Server<'_> {
    /// `LocateCommand.locateStructure` and `locateBiome`: from the source's
    /// block (`BlockPos.containing`) in the source's level. Every level is
    /// loaded in Java; a level nobody holds here gets a generator of its
    /// own for the search.
    pub(super) fn locate(&mut self, source: &Source, what: &Locate) -> Result<i32, String> {
        let from = source.pos.floor().as_ivec3();
        let found = match self.level_of(source.dimension) {
            Some(i) => find(&self.levels[i].world.generator, from, what),
            None => {
                let any = self.levels.first().ok_or("That level isn't loaded")?;
                find(&any.world.generator.sibling(source.dimension), from, what)
            }
        };
        let (line, distance) = result_text(what, from, found?);
        // v1.12: `sendSuccess(…, false)`, the caller's alone.
        self.say_text(line, false);
        Ok(distance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_are_javas() {
        let village = Locate::Structure("village".into());
        // A structure: no height, the distance across the ground, floored.
        let (line, d) = result(&village, IVec3::new(0, 70, 0), IVec3::new(30, -10, 40));
        assert_eq!((line.as_str(), d), ("The nearest minecraft:village is at [30, ~, 40] (50 blocks away)", 50));
        let (_, d) = result(&village, IVec3::new(0, 0, 0), IVec3::new(1, 0, 1));
        assert_eq!(d, 1, "sqrt 2 floors to 1");
        // A biome: its height, and the distance in three dimensions.
        let plains = Locate::Biome(Biome::Plains);
        let (line, d) = result(&plains, IVec3::new(0, 64, 0), IVec3::new(0, 100, 48));
        assert_eq!((line.as_str(), d), ("The nearest minecraft:plains is at [0, 100, 48] (60 blocks away)", 60));
        assert_eq!(not_found(&village), "Could not find a structure of type \"minecraft:village\" nearby");
        assert_eq!(
            not_found(&Locate::NetherBiome(NetherBiome::CrimsonForest)),
            "Could not find a biome of type \"minecraft:crimson_forest\" within a reasonable distance"
        );
    }

    #[test]
    fn only_the_bracketed_coordinates_suggest_teleporting() {
        let at = IVec3::new(-31, -8, 47);
        for (what, coordinates, command) in [
            (Locate::Structure("village".into()), "[-31, ~, 47]", "/tp @s -31 ~ 47"),
            (Locate::Biome(Biome::Plains), "[-31, -8, 47]", "/tp @s -31 -8 47"),
            (Locate::NetherBiome(NetherBiome::CrimsonForest), "[-31, -8, 47]", "/tp @s -31 -8 47"),
        ] {
            let (line, _) = result_text(&what, IVec3::ZERO, at);
            let spans: Vec<_> = line.spans().collect();
            assert_eq!(spans.len(), 3);
            assert!(spans[0].style.is_empty() && spans[2].style.is_empty());
            assert_eq!(spans[1].text, coordinates);
            let style = spans[1].style;
            assert_eq!(style.color, Some(GREEN));
            assert_eq!(style.hover.as_deref(), Some(&HoverEvent::ShowText(Text::plain("Click to teleport"))));
            assert_eq!(style.click.as_deref(), Some(&ClickEvent::SuggestCommand(command.into())));
            assert!(crate::commands::parses(command, &[]));
        }
    }

    /// Java's forms come to this module, complete and parse; the desktop's
    /// older bare form stays with its console.
    #[test]
    fn javas_forms_complete_and_parse_here() {
        use super::super::{complete, handles, parses};
        assert_eq!(complete("/locate s", &[]).as_deref(), Some("/locate structure"));
        assert_eq!(complete("/locate structure vil", &[]).as_deref(), Some("/locate structure village"));
        // Java's `village_plains` and the like are names as well.
        assert_eq!(complete("/locate structure village_p", &[]).as_deref(), Some("/locate structure village_plains"));
        assert_eq!(complete("/locate structure monument", &[]).as_deref(), Some("/locate structure monument "));
        assert_eq!(
            complete("/locate biome minecraft:crimson_f", &[]).as_deref(),
            Some("/locate biome minecraft:crimson_forest")
        );
        assert!(handles("locate structure village", &[]) && handles("locate biome plains", &[]));
        assert!(!handles("locate village", &[]), "the desktop console's own form");
        assert!(parses("/locate structure minecraft:village", &[]));
        assert!(!parses("/locate structure castle", &[]) && !parses("/locate poi minecraft:home", &[]));
    }

    #[test]
    fn every_suggested_structure_is_searched() {
        for name in STRUCTURES {
            assert!(is_structure(name), "{name}");
        }
        assert!(!is_structure("castle"));
    }
}
