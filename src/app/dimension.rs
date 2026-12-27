//! The overworld, the Nether and the End: lighting portals, travelling
//! through them, and keeping each dimension's blocks, containers and
//! dropped items in its own save.
//!
//! Saves keep the overworld where they always have (the world folder), the
//! Nether in a `nether` folder inside it and the End in `end`. The root
//! `level.txt` holds the player and everything global, plus the overworld's
//! furnaces, chests and items; `nether/level.txt` holds the Nether's.

use std::collections::BTreeMap;
#[cfg(test)]
use std::sync::Arc;

use glam::{DVec3, IVec3};

use crate::audio::sounds::{PortalCue, Sound};
use crate::entity::portal_travel::PortalMove;
use crate::world::World;
use crate::world::block::Block;
use crate::world::border::WorldBorder;
use crate::world::portal::{PortalKind, PortalTrip};
use crate::world::storage::{self, SavedChunks, Storage};
use crate::world::terrain::Dimension;

use super::Game;
use super::portal_travel::GatewayKind;

/// `Player.getDimensionChangingDelay`: 10 ticks, in seconds.
const PORTAL_COOLDOWN: f64 = 10.0 / 20.0;

/// R9: the player's portal cooldown as its level file saves it, Java's
/// `PortalCooldown` in ticks.
pub(super) fn save_portal_cooldown(seconds: f64) -> String {
    ((seconds * 20.0).round().max(0.0) as u32).to_string()
}

/// R9: the saved `PortalCooldown` back in seconds; none (older saves) is 0,
/// as Java's `getIntOr("PortalCooldown", 0)`.
pub(super) fn load_portal_cooldown(text: Option<&str>) -> f64 {
    let ticks = text.and_then(|t| t.trim().parse::<u16>().ok()).unwrap_or(0);
    f64::from(ticks) / 20.0
}

/// v1.0 gap Track 8c: the root level file's key for [`OwedPortal`]s.
pub(super) const OWED_PORTALS_KEY: &str = "owed_nether_portals";
/// At most this many owed portals are kept (each refused trip from a
/// different block of a portal adds one); later ones are dropped.
const MAX_OWED_PORTALS: usize = 256;

/// v1.0 gap Track 8c: a Nether portal a refused trip owes. With
/// `allow_entering_nether_using_portals` off, Java's
/// `NetherPortalBlock.getPortalDestination` still runs before
/// `teleportToPortalDestination` refuses the trip: `getExitPortal` looks
/// for a portal within 16 blocks of `target` in the Nether and, finding
/// none, builds one there along the entry's axis (`createPortal`). Nothing
/// in the Nether changes while the player is in the Overworld here (it
/// isn't loaded), so the game builds it as the Nether next loads, before
/// the arrival: the same search over the same unchanged Nether gives the
/// same portal Java built at the time of the trip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct OwedPortal {
    pub target: IVec3,
    pub along_x: bool,
}

/// The [`OWED_PORTALS_KEY`] text: `x,y,z,x` or `x,y,z,z` per portal, `;`
/// between them.
pub(super) fn owed_portals_text(owed: &[OwedPortal]) -> String {
    let one =
        |o: &OwedPortal| format!("{},{},{},{}", o.target.x, o.target.y, o.target.z, if o.along_x { "x" } else { "z" });
    owed.iter().map(one).collect::<Vec<_>>().join(";")
}

/// Reads [`owed_portals_text`]; damaged entries are skipped.
pub(super) fn parse_owed_portals(text: &str) -> Vec<OwedPortal> {
    let one = |entry: &str| {
        let parts: Vec<&str> = entry.split(',').collect();
        let [x, y, z, axis] = parts[..] else { return None };
        let along_x = match axis {
            "x" => true,
            "z" => false,
            _ => return None,
        };
        Some(OwedPortal { target: IVec3::new(x.parse().ok()?, y.parse().ok()?, z.parse().ok()?), along_x })
    };
    text.split(';').filter_map(one).take(MAX_OWED_PORTALS).collect()
}

/// Level properties that belong to one dimension rather than the player.
pub(super) const DIMENSION_KEYS: [&str; 79] = [
    // v1.14: `saved_projectiles::KEYS`, bullets and dragon fireballs. Until
    // then those in the Overworld's loaded chunks were gone at a restart.
    "arrows",
    "thrown",
    "thrown_potions",
    "fireworks",
    "fireballs",
    "primed_tnt",
    "ender_eyes",
    "unowned_pearls",
    "evoker_fangs",
    "shulker_bullets",
    "dragon_fireballs",
    // v1.13 Track 6: `holder::KEYS`, `CRYSTAL_KEY` and `CRYSTAL_TAGS_KEY`.
    // Without them commands and mods lost those entities at a restart.
    "item_uuids",
    "orb_uuids",
    "decor_uuids",
    "minecart_uuids",
    "crystal_uuids",
    "crystal_tags",
    // v1.4 Track 5: `saved_motion::TAG_KEYS`.
    "item_tags",
    "orb_tags",
    "decor_tags",
    "minecart_tags",
    // v1.0 round 2 R1: the motion and fall of items, orbs, armor stands and
    // falling blocks.
    "falling_motion",
    "item_motion",
    "orb_motion",
    "decor_motion",
    "furnaces",
    "chests",
    "items",
    "orbs",
    "spawners",
    "brewing",
    "dragon",
    "end_gateways",
    "villagers",
    "redstone",
    "automation",
    "minecarts",
    crate::entity::portal_travel::PORTAL_BOAT_LEASHES_KEY,
    "decor",
    "displays",
    "nether_mobs",
    "falling",
    "wood",
    "utilities",
    "beehives",
    "archaeology",
    "jukeboxes",
    "creaking_hearts",
    "potion_clouds",
    "copper_golem_statues",
    "sculk",
    "tridents",
    "trial",
    "ominous_item_spawners",
    "workstations",
    "raids",
    // v0.16 Track C.
    "beacons",
    // v0.16 Track F.
    "conduits",
    // v0.16 Track H.
    "potent_sulfur",
    "wither_skulls",
    // v0.16 Track G.
    "end_crystals",
    // v0.17 Track C1.
    "crafters",
    // v1.0 Track 3b: region storage.
    "region_chunks",
    "fluid_ticks",
    crate::world::BUBBLE_EDGES_KEY,
    "stored_index",
    "entity_ids",
    // v1.0 Track 7: dragons hatched from eggs.
    "ender_dragons",
    // v1.0 review fixes: the level file's save generation.
    "save_generation",
    // v1.0 final F9: legacy walls waiting for a neighbouring chunk.
    "legacy_walls",
    "jigsaws",
    // v1.5 Track 4: command blocks the level file still keeps.
    "command_blocks",
    "structure_blocks",
    // v1.0 final F11: the level's portal tickets (`chunk_tickets`).
    "chunk_tickets",
    // v1.7 Track 5: the level's world border, its forced chunks and the
    // biomes `/fillbiome` set.
    "world_border",
    "forced_chunks",
    "biome_edits",
    // R18: chunk inhabited time.
    "inhabited",
    // v1.1 Track 5: block entities' names, locks and head profiles.
    "kept",
];
/// How far around the arrival point to look for an existing portal.
const SEARCH_RADIUS: i32 = 16;
pub(super) const NO_RESPAWN_BLOCK: &str = "You have no home bed or charged respawn anchor, or it was obstructed";

/// Java's `EntityDimensions` of a collision shape: width and height, as
/// floats.
pub(super) fn java_size(shape: crate::physics::Shape) -> (f64, f64) {
    (f64::from((shape.half_width * 2.0) as f32), f64::from(shape.height as f32))
}

/// Where the player is headed while the destination streams in.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Arrival {
    /// Through a portal, to the nearest portal around the trip's target
    /// (one is built along the entry portal's axis if there's none), at the
    /// same place in it (v1.0 gap Track 5).
    Portal(PortalTrip),
    /// v0.16 Track G: the portal the search found, out of the loaded area:
    /// wait for it to load, then step in.
    PortalAt(IVec3, PortalTrip),
    /// The shared spawn, including the fallback from an unusable block.
    Respawn,
    /// The player's own bed, anchor or forced spawn. A living player
    /// returning from the End keeps both the charge and the saved point.
    Personal { death: bool },
    /// Into the End, on the obsidian platform, with `vel`: the motion the
    /// player entered the portal with, turned to face west
    /// ([`crate::world::portal::end_arrival_motion`], v1.0 gap Track 4c).
    EndSpawn { vel: DVec3 },
    /// A same-level gateway keeps the traveller's motion (`Relative.DELTA`).
    Gateway { exit: IVec3, kind: GatewayKind, vel: DVec3 },
    /// v1.0 final Track F2: riding out of the End through its exit portal:
    /// the vehicle's arrival, the world spawn's top
    /// (`Entity.adjustSpawnLocation`), keeping `vel`, with the player aboard.
    SpawnTop { vel: DVec3 },
    /// v1.0 final F11: where the host's pearl landed in another level
    /// (`ThrownEnderpearl.onHit`: the pearl's `oldPosition`, no motion, the
    /// rotation kept, then 5 `enderPearl` damage).
    Pearl { pos: DVec3 },
    /// v1.4 Track 5: `/tp` in another dimension.
    Command { pos: DVec3 },
}

/// Whether `b` is `block`, a Nether portal counting along either axis.
fn same_block(b: Block, block: Block) -> bool {
    b == block || (block == Block::NETHER_PORTAL && b.is_nether_portal())
}

/// v1.0 gap Track 5b, restored by Track 8b: whether the save of dimension
/// `to` (its saved chunks and region records, read without loading it)
/// holds a portal block that an arrival's search from `target` finds
/// (`PortalForcer.findClosestPortalPosition`: 16 blocks into the Nether,
/// 128 out of it). Only a player who turned spectator on the count's last
/// tick asks.
fn saved_portal_near(root: &Storage, to: Dimension, target: IVec3, border: &WorldBorder) -> bool {
    use crate::world::region::RegionStore;
    if blocked_folder(root, to).is_some() {
        return false;
    }
    let storage = storage_for(root, to);
    let chunks =
        if to.builtin_code().is_some() { storage.load_chunks().unwrap_or_default() } else { Default::default() };
    let store = RegionStore::open_for(&storage, false).ok().map(|(store, _)| store);
    // A record with blocks is newer than `chunks.bin` (`World::attach_regions`).
    let section = |c: IVec3| {
        let record = store.as_ref().and_then(|s| s.read(c)).and_then(|r| r.blocks);
        record.or_else(|| chunks.get(&c).cloned())
    };
    let radius = match to {
        Dimension::Nether => crate::world::portal::NETHER_PORTAL_RADIUS,
        _ => crate::world::portal::OVERWORLD_PORTAL_RADIUS,
    };
    crate::world::portal::find_portal_in(section, target, radius, to.min_y(), to.max_y(), border).is_some()
}

/// Where a dimension's save lives inside the world folder.
pub(super) fn storage_for(root: &Storage, dim: Dimension) -> Storage {
    Storage::for_dimension(root.dir(), dim)
}

pub(super) fn blocked_folder(root: &Storage, dim: Dimension) -> Option<String> {
    (matches!(dim, Dimension::Custom(_)) && storage::custom_dimension_dir(root.dir(), dim.name()).is_none())
        .then(|| format!("Can't safely open the save folder for dimension {}.", dim.name()))
}

/// A dimension's saved chunks and properties. The overworld's properties
/// live in the root level file, which the caller already has. The third
/// value tells the player about damage the load worked around (v1.0
/// Track 1): chunks that couldn't be read regenerate, as Java's
/// `RegionFile` does, and a dimension level file that can't be read is
/// replaced by the copy its last save kept. Damaged files are copied aside
/// first, so nothing is silently lost.
pub(super) fn load_dimension(
    root: &Storage,
    dim: Dimension,
    overworld_props: &BTreeMap<String, String>,
) -> (SavedChunks, BTreeMap<String, String>, Option<String>) {
    if let Some(error) = blocked_folder(root, dim) {
        return (Default::default(), Default::default(), Some(error));
    }
    let storage = storage_for(root, dim);
    // Custom levels have always used region files. Never treat a stray
    // chunks.bin there as a legacy save to recover, migrate or retire.
    let legacy = dim.builtin_code().is_some();
    // A first visit can evict chunks before the first level save. Those
    // region records are self-contained and attach_regions will read them.
    // Only chunks.bin depends on a missing level file for its contents.
    if !storage.exists() && (!legacy || !storage.dir().join(storage::CHUNKS_FILE).is_file()) {
        return Default::default();
    }
    let mut notices = Vec::new();
    let chunks = match if legacy { storage.load_chunks_recovering() } else { Ok((Default::default(), None)) } {
        Ok((chunks, None)) => chunks,
        Ok((chunks, Some(damage))) => {
            let kept = damage.kept_as.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
            notices.push(format!(
                "Some of the {}'s saved chunks couldn't be read ({}): {} of {} were kept and the rest regenerate.{}",
                dim.name(),
                damage.reason,
                damage.recovered,
                damage.saved,
                kept.map(|k| format!(" The damaged file was kept as {k}.")).unwrap_or_default()
            ));
            chunks
        }
        Err(e) => {
            log::error!("failed to load {} chunks: {e}", dim.name());
            notices.push(format!(
                "The {}'s saved chunks couldn't be read ({e}), so its terrain regenerates. The file is kept.",
                dim.name()
            ));
            Default::default()
        }
    };
    let props = match dim {
        Dimension::Overworld => overworld_props.clone(),
        Dimension::Nether | Dimension::End | Dimension::Custom(_) => match storage.load_level() {
            Ok(level) => level.props,
            Err(e) => {
                log::error!("failed to load the {} level file: {e}", dim.name());
                let kept =
                    storage.dir().join("level.txt").exists().then(|| storage.keep_damaged("level.txt")).flatten();
                let kept = kept.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
                let kept = kept.map(|k| format!(" The damaged file was kept as {k}.")).unwrap_or_default();
                match storage.load_level_old() {
                    Ok(level) => {
                        notices.push(format!(
                            "The {}'s level file couldn't be read ({e}), so its last save's copy was used.{kept}",
                            dim.name()
                        ));
                        level.props
                    }
                    Err(_) => {
                        let lost = if legacy && storage.dir().join(storage::CHUNKS_FILE).is_file() {
                            "its containers and entities are lost"
                        } else {
                            "only containers and entities saved in region records can be recovered"
                        };
                        notices.push(format!("The {}'s level file couldn't be read ({e}): {lost}.{kept}", dim.name()));
                        Default::default()
                    }
                }
            }
        },
    };
    (chunks, props, (!notices.is_empty()).then(|| notices.join(" ")))
}

/// v1.0 Track 3b: opens the dimension's region storage and attaches it to
/// `world`, which then keeps its unloaded chunks there. `props` are the
/// dimension's level file properties. A pre-region level file holds every
/// chunk's state. A missing or unreadable file has no such state to override
/// intact records. Custom dimensions have always used region storage.
/// If a legacy world also
/// has region files beside its `chunks.bin`, a session crashed before its
/// first save wrote them: they are moved aside as `region.unsaved-<secs>`,
/// and the world opens as that save left it. `writable` is false for
/// scripted runs, which read records but never write them. Returns damage
/// to tell the player about.
pub(super) fn attach_regions(
    world: &mut World,
    root: &Storage,
    dim: Dimension,
    props: &BTreeMap<String, String>,
    writable: bool,
) -> Option<String> {
    use crate::world::region::{REGION_DIR, RegionStore};
    if let Some(error) = blocked_folder(root, dim) {
        return Some(error);
    }
    let storage = storage_for(root, dim);
    let dir = storage.dir().join(REGION_DIR);
    let legacy_chunks = dim.builtin_code().is_some() && storage.dir().join(storage::CHUNKS_FILE).is_file();
    // keep_damaged preserves the unreadable file at its original path.
    // Existence alone cannot tell us whether the level supplied any data.
    let records_only = dim.builtin_code().is_none() || (!legacy_chunks && (props.is_empty() || !storage.exists()));
    let owned = props
        .get(crate::world::REGION_KEY)
        .map(|t| World::parse_region_chunks(t))
        .or_else(|| records_only.then(Default::default));
    if writable && owned.is_none() && legacy_chunks && dir.is_dir() {
        let to = storage.dir().join(format!("{REGION_DIR}.unsaved-{}", storage::unix_secs()));
        log::warn!("moving region files no level file names aside to {}", to.display());
        if let Err(e) = std::fs::rename(&dir, &to) {
            log::error!("couldn't move {} aside: {e}", dir.display());
        }
    }
    match RegionStore::open_for(&storage, writable) {
        Ok((store, damage)) => {
            // v1.0 Track 1b: a stable line for the save cycle's collection
            // (`tools/save_fixtures/collect.py`), with the records the
            // region tables name, whether or not the chunks load.
            log::info!("region storage: {} chunk records in the {}", store.stored_at_open().len(), dim.name());
            let generation = props.get(crate::world::GENERATION_KEY).and_then(|g| g.parse().ok()).unwrap_or(0);
            world.attach_regions(store, owned, generation, writable);
            let notices: Vec<String> = damage.iter().map(|d| d.notice(dim.name())).collect();
            (!notices.is_empty()).then(|| notices.join(" "))
        }
        Err(e) => {
            log::error!("failed to open the {} region files: {e}", dim.name());
            Some(format!(
                "The {}'s region files couldn't be read ({e}), so its saved chunks regenerate. The files are kept.",
                dim.name()
            ))
        }
    }
}

/// The furnace, chest and item properties out of a level's properties.
pub(super) fn dimension_props(props: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    props.iter().filter(|(k, _)| DIMENSION_KEYS.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// Read level-local state. A command can open an unattended level while
/// the command server borrows the players. Reconnect any saved riders once
/// the new level has joined the game's list.
pub(super) fn restore_contents(
    world: &mut World,
    entities: &mut crate::entity::Entities,
    tickets: &mut voxelcraft::world::tickets::Tickets,
    props: &BTreeMap<String, String>,
    mods: &voxelcraft::mods::Mods,
) {
    entities.dimension = world.generator.dimension;
    world.mods = mods.clone();
    entities.mods = mods.clone();
    *tickets = props
        .get(super::levels::TICKETS_KEY)
        .map_or_else(Default::default, |t| voxelcraft::world::tickets::Tickets::load(t));
    // v1.7 Track 5: an old world's level has the default border.
    world.load_level_extras(props);
    if let Some(r) = props.get("redstone") {
        world.load_redstone(r);
    }
    if let Some(a) = props.get("automation") {
        world.load_automation(a);
    }
    if let Some(f) = props.get("falling") {
        world.load_falling_with_motion(f, props.get("falling_motion").map_or("", String::as_str));
    }
    if let Some(b) = props.get("brewing") {
        world.load_brewing_stands(b);
    }
    if let Some(f) = props.get("furnaces") {
        world.load_furnaces(f);
    }
    if let Some(c) = props.get("chests") {
        world.load_chests(c);
    }
    if let Some(l) = props.get("looted_chests") {
        world.load_looted(l);
    }
    if let Some(a) = props.get("archaeology") {
        world.load_archaeology(a);
    }
    if let Some(j) = props.get("jukeboxes") {
        world.load_jukeboxes(j);
    }
    if let Some(h) = props.get("beehives") {
        world.load_beehives(h);
    }
    if let Some(s) = props.get("creaking_hearts") {
        world.load_creaking_hearts(s);
    }
    if let Some(s) = props.get("sculk") {
        world.load_sculk(s);
    }
    if let Some(s) = props.get("copper_golem_statues") {
        world.load_copper_golem_statues(s);
    }
    if let Some(s) = props.get("kept") {
        world.load_kept(s);
    }
    if let Some(s) = props.get("trial") {
        world.load_trial(s);
    }
    if let Some(w) = props.get("wood") {
        world.load_wood(w);
    }
    if let Some(s) = props.get("spawners") {
        world.load_spawners(s);
    }
    if let Some(u) = props.get("utilities") {
        world.load_utilities(u);
    }
    if let Some(w) = props.get("workstations") {
        world.load_workstations(w);
    }
    if let Some(b) = props.get("beacons") {
        world.load_beacons(b);
    }
    if let Some(c) = props.get("conduits") {
        world.load_conduits(c);
    }
    if let Some(c) = props.get("crafters") {
        world.load_crafters(c);
    }
    if let Some(c) = props.get("command_blocks") {
        world.load_command_blocks(c);
    }
    if let Some(c) = props.get("jigsaws") {
        world.load_jigsaws(c);
    }
    if let Some(c) = props.get("structure_blocks") {
        world.load_structure_blocks(c);
    }
    if let Some(g) = props.get("potent_sulfur") {
        world.load_potent_sulfur(g);
    }
    if let Some(w) = props.get("legacy_walls") {
        world.load_legacy_walls(w);
    }
    // R18: older saves have none: every chunk starts at 0.
    if let Some(t) = props.get(crate::world::INHABITED_KEY) {
        world.load_inhabited(t);
    }
    world.load_fluid_state(props);
    // Entities in chunks that haven't streamed in yet move to per-chunk
    // storage on the first tick; ridden vehicles stay with their riders.
    // Ids saved after the level file in region records are reserved
    // first (see `Entities::recover_ids`).
    entities.recover_ids(world);
    // The fight's dragon must be present when fireballs resolve their
    // owner UUIDs. Its pillar crystals still wait for the saved entity list.
    entities.fight = world
        .generator
        .end()
        .filter(|_| world.generator.dimension.has_ender_dragon_fight())
        .map(|end| crate::entity::dragon::Fight::load(end, props.get("dragon").map(String::as_str)));
    entities.load_props(props);
    entities.sample_cushion_lights(world);
    if let Some(t) = props.get("stored_index") {
        entities.load_stored_index(t);
    }
    if let Some(t) = props.get("entity_ids") {
        entities.load_entity_ids(t);
    }
    // v0.16 Track G: older saves kept the pillar crystals in the fight.
    if let Some(fight) = &mut entities.fight {
        fight.restore_crystals(&mut entities.crystals, props.contains_key("end_crystals"));
    }
    // A pack may enable or disable its fight between visits. Keep the
    // gateway sections in either case, without starting a fight for them.
    let gateways = props.get("end_gateways").or_else(|| props.get("dragon").filter(|_| entities.fight.is_none()));
    if let Some(saved) = gateways {
        entities.gateways_mut().load_sections(saved.split(';'));
    }
}

/// The save belongs to the vehicle's level. Park offline riders and
/// detach obsolete seats before a command can select or edit a vehicle.
/// Only an actual host login may restore a host seat.
pub(super) fn reconcile_rides(
    entities: &mut crate::entity::Entities,
    d: Dimension,
    profiles: &[(crate::entity::PlayerId, Dimension)],
    offline: &BTreeMap<String, serde_json::Value>,
    mut host: Option<&mut Option<u32>>,
) {
    use crate::entity::PlayerId;
    let seats = entities.saved_player_seats();
    if seats.is_empty() {
        return;
    }
    let mut returning: std::collections::BTreeSet<_> = offline
        .values()
        .filter(|p| p["dimension"] == d.name() && p["health"].as_f64().unwrap_or(20.0) > 0.0)
        .filter_map(super::agents::profile_id)
        .chain(profiles.iter().filter_map(|&(id, at)| (at == d).then_some(id)))
        .collect();
    let mut guests = Vec::new();
    for (player, vehicle) in seats {
        if player == PlayerId::HOST
            && let Some(seat) = host.take()
        {
            *seat = Some(vehicle);
        } else if returning.remove(&player) {
            guests.push((player, vehicle));
        } else {
            entities.leave_vehicle(player, vehicle);
        }
    }
    // An obsolete second seat must not make a sole rider look like
    // one of two returning players, regardless of the boarding order.
    for (player, vehicle) in guests {
        entities.park_vehicle(player, vehicle);
    }
}

impl Game {
    /// A returning guest may have left the offline list while opening
    /// this level. Inactive controller profiles stay in memory.
    pub(super) fn living_riders(&self) -> Vec<(crate::entity::PlayerId, Dimension)> {
        let host = self.host_dimension_now();
        self.agents
            .players
            .values()
            .chain(self.levels.iter().chain(&self.across.held).flat_map(|l| l.players.values()))
            .chain(self.player_trips.iter().map(|trip| &trip.bot))
            .filter(|b| !b.agent.session.vitals.is_dead() && !b.follows_host)
            .map(|b| {
                // A pending vehicle is still saved in its source level.
                // A stale destination seat must not claim the same rider.
                let at = self.parked_ride_origin(b.id).map_or_else(|| b.dimension.unwrap_or(host), |(from, _)| from);
                (b.id, at)
            })
            .collect()
    }

    pub(super) fn restore_rides(&mut self, resume_host: bool) {
        let riders = self.living_riders();
        let resume = resume_host && !self.session.vitals.is_dead() && self.session.player.vehicle.is_none();
        reconcile_rides(
            &mut self.mobs.entities,
            self.dimension,
            &riders,
            &self.agents.offline,
            resume.then_some(&mut self.session.player.vehicle),
        );
        if resume && self.session.player.vehicle.is_none() && self.arrival.is_none() {
            self.restore_carried_vehicle();
        }
    }

    /// Tells the player what a damaged save lost (v1.0 Track 1): the whole
    /// notice goes to chat, and the action bar points there.
    pub(super) fn report_load_damage(&mut self, notice: &str) {
        log::warn!("{notice}");
        self.chat_line(notice);
        self.show_popup("Part of this world's save was damaged; open chat for details");
    }

    /// This dimension's furnaces, chests and dropped items, for saving.
    pub(super) fn dimension_props(&self) -> BTreeMap<String, String> {
        let mut props = BTreeMap::new();
        props.insert("redstone".to_string(), self.world.redstone_to_string());
        props.insert("automation".to_string(), self.world.automation_to_string());
        props.insert("falling".to_string(), self.world.falling_to_string());
        // v1.0 round 2 R1: their sideways speed and fall, in a key of its own.
        let motion = self.world.falling_motion_to_string();
        if !motion.is_empty() {
            props.insert("falling_motion".to_string(), motion);
        }
        props.insert("furnaces".to_string(), self.world.furnaces_to_string());
        props.insert("brewing".to_string(), self.world.brewing_stands_to_string());
        props.insert("chests".to_string(), self.world.chests_to_string());
        props.insert("looted_chests".to_string(), self.world.looted_to_string());
        props.insert("wood".to_string(), self.world.wood_to_string());
        props.insert("beehives".into(), self.world.beehives_to_string());
        props.insert("archaeology".into(), self.world.archaeology_to_string());
        props.insert("jukeboxes".into(), self.world.jukeboxes_to_string());
        props.insert("creaking_hearts".into(), self.world.creaking_hearts_to_string());
        props.insert("sculk".into(), self.world.sculk_to_string());
        props.insert("copper_golem_statues".into(), self.world.copper_golem_statues_to_string());
        props.insert("kept".into(), self.world.kept_to_string());
        props.insert("trial".into(), self.world.trial_to_string());
        props.insert("spawners".to_string(), self.world.spawners_to_string());
        props.insert("utilities".to_string(), self.world.utilities_to_string());
        props.insert("workstations".to_string(), self.world.workstations_to_string());
        props.insert("beacons".to_string(), self.world.beacons_to_string());
        props.insert("conduits".to_string(), self.world.conduits_to_string());
        props.insert("potent_sulfur".to_string(), self.world.potent_sulfur_to_string());
        props.insert("crafters".to_string(), self.world.crafters_to_string());
        if self.world.has_jigsaws() {
            props.insert("jigsaws".to_string(), self.world.jigsaws_to_string());
        }
        // v1.5 Track 4: only once a command block stands in the level.
        if self.world.has_command_blocks() {
            props.insert("command_blocks".to_string(), self.world.command_blocks_to_string());
        }
        if self.world.has_structure_blocks() {
            props.insert("structure_blocks".into(), self.world.structure_blocks_to_string());
        }
        // v1.0 final F9: only while some legacy wall waits, so other
        // worlds' level files don't change.
        if self.world.has_legacy_walls() {
            props.insert("legacy_walls".to_string(), self.world.legacy_walls_to_string());
        }
        // R18: chunk inhabited time, the loaded chunks' (records hold the rest).
        props.insert(crate::world::INHABITED_KEY.to_string(), self.world.inhabited_to_string());
        self.mobs.entities.save_props(&mut props);
        // v1.0 Track 3b: what region storage needs from the level file.
        if self.world.writes_records() {
            props.insert(crate::world::REGION_KEY.to_string(), self.world.region_chunks_to_string());
            props.insert(crate::world::GENERATION_KEY.to_string(), self.world.save_generation().to_string());
            self.world.save_fluid_state(&mut props);
            props.insert("stored_index".to_string(), self.mobs.entities.stored_index_to_string());
            props.insert("entity_ids".to_string(), self.mobs.entities.entity_ids_to_string());
        }
        if let Some(fight) = &self.mobs.entities.fight {
            props.insert("dragon".to_string(), fight.serialize(&self.mobs.entities.crystals));
        } else if !self.mobs.entities.gateways().list.is_empty() {
            props.insert("end_gateways".to_string(), self.mobs.entities.gateways().serialize());
        }
        // v1.0 final F11: `TicketStorage`'s persistent tickets, only when
        // there are some.
        if let Some(t) = self.tickets.save() {
            props.insert(super::levels::TICKETS_KEY.to_string(), t);
        }
        // v1.7 Track 5: the level's border, forced chunks and `/fillbiome`
        // cells, each only once it differs from a new level's, so older
        // worlds' level files don't change.
        self.world.save_level_extras(&mut props);
        props
    }

    /// Sets up a freshly loaded dimension's containers and items.
    pub(super) fn restore_dimension(&mut self, props: &BTreeMap<String, String>, resume_host: bool) {
        super::portal_travel::reserve_arrival_ids(&self.portal_arrivals, self.dimension, &mut self.mobs.entities);
        restore_contents(&mut self.world, &mut self.mobs.entities, &mut self.tickets, props, &self.mods.server);
        self.update_level_environment();
        self.restore_rides(resume_host);
    }

    /// Saves this dimension and swaps in `to`, with the player waiting at
    /// `arrival` until the ground there has loaded. Returns false when the
    /// save failed: the current dimension stays loaded and the portal locks
    /// until the player steps out.
    pub(super) fn switch_dimension(&mut self, to: Dimension, arrival: Arrival) -> bool {
        // The End exit or a respawn can lead to this very level. Reopening
        // it would leave a second copy of the level running in the background.
        if to == self.dimension
            && matches!(arrival, Arrival::Respawn | Arrival::Personal { .. } | Arrival::SpawnTop { .. })
        {
            self.arrival = Some(arrival);
            self.portal = Default::default();
            return true;
        }
        let keep = self.keeps_levels();
        // Finish before the old level is serialized, including overflow,
        // a lent ender chest and the other end of each ride. A vehicle
        // crossing a portal with the host is already in carried_vehicle.
        if self.lan.client.is_none() {
            if self.inventory_open {
                self.toggle_inventory();
            } else {
                self.session.close_menu(&mut self.mobs.entities, &mut self.craft);
            }
            self.session.end_level_actions(&mut self.mobs.entities);
            for (name, bot) in &mut self.agents.players {
                if bot.active && !keep {
                    bot.agent.leave_level(&mut self.mobs.entities);
                    if bot.lan_guest {
                        self.lan.forget_menu(name);
                    } else {
                        self.pads.forget_menu(name);
                    }
                }
            }
        }
        // Scripted runs (screenshots, benchmarks) never write saves.
        if self.settings_path.is_some() {
            self.save();
            // A world that couldn't be saved stays loaded ("Could not save
            // the world" is already shown): travelling would drop what
            // wasn't written, and the Overworld's cached properties could
            // reach the root level file later without the records they
            // name. The player leaves the portal to try again.
            if self.save_error.is_some() {
                log::warn!("not travelling to the {}: this dimension couldn't be saved", to.name());
                self.portal_locked = true;
                return false;
            }
        }
        if self.dimension == Dimension::Overworld {
            if self.lan.client.is_none() {
                self.settle_crystal_hits();
            }
            self.overworld_props = self.dimension_props();
        } else if self.dimension == Dimension::Nether && !keep {
            // A legacy world drops the level. Keep the new border for the
            // return portal, just as we do when opening a save.
            self.unopened_nether_border = self.world.border.clone();
        }
        // v1.0 final F11: the level left stays loaded and runs in the
        // background, as Java's does; one already running there becomes
        // the host's. Without region storage to save it to (a LAN client's
        // world, or one whose region files couldn't open) the level left
        // goes, as before.
        let from = self.dimension;
        let promoted = self.level_index(to);
        if let Some(i) = promoted {
            log::info!("travelling to the {}, which runs in the background", to.name());
            let mut level = self.levels.remove(i);
            self.swap_level(&mut level);
            self.update_level_environment();
            // The other players stay in the level left.
            self.part_players(&mut level.players, from, to, keep);
            level.set_viewed(self.split.views_level(&level.players));
            self.world.set_background(false);
            self.world.set_render_distance(self.settings.render_distance);
            self.world.set_simulation_distance(self.settings.simulation_distance);
            if keep {
                self.levels.push(level);
            }
        } else {
            let (chunks, props, notice) = load_dimension(&self.storage, to, &self.overworld_props);
            let seed = self.world.generator.seed;
            log::info!("travelling to the {} ({} modified chunks)", to.name(), chunks.len());
            let loot_sequences = std::mem::take(&mut self.world.loot_sequences);
            let maps = std::mem::take(&mut self.world.maps);
            let other = self.world.level_source().open(to, chunks, self.settings.render_distance);
            let left = std::mem::replace(&mut self.world, other);
            self.world.maps = maps;
            self.world.loot_sequences = loot_sequences;
            self.world.set_simulation_distance(self.settings.simulation_distance);
            let region_notice =
                attach_regions(&mut self.world, &self.storage, to, &props, self.settings_path.is_some());
            let entities = std::mem::replace(&mut self.mobs.entities, crate::entity::Entities::new(seed));
            // The other players stay in the level left.
            let mut staying = std::mem::take(&mut self.agents.players);
            self.part_players(&mut staying, from, to, keep);
            if keep {
                let mut level = super::levels::Level::new(
                    from,
                    left,
                    entities,
                    std::mem::take(&mut self.tickets),
                    std::mem::take(&mut self.empty_time),
                );
                level.players = staying;
                self.swap_presentation(&mut level);
                level.set_viewed(self.split.views_level(&level.players));
                std::mem::swap(&mut level.tap, &mut self.audio.tap);
                std::mem::swap(&mut level.effects, &mut self.lan.effects);
                std::mem::swap(&mut level.horns, &mut self.lan.horns);
                self.levels.push(level);
            } else {
                // v1.0 gap Track 8f: pearls in flight stay in the level
                // they fly in, saved with their owners until it's back.
                self.owned_pearls.leave_level(&mut { entities }, from);
            }
            self.dimension = to;
            self.audio.set_level(to);
            self.restore_dimension(&props, false);
            if let Some(notice) = notice.into_iter().chain(region_notice).reduce(|a, b| format!("{a} {b}")) {
                self.report_load_damage(&notice);
            }
        }
        self.sync_listeners();
        if let Some(renderer) = self.renderer.get_mut() {
            // A controller may already be looking at the destination or
            // a third level even if the level we left lacks region storage.
            // sync_viewed_meshes retires just the stores no longer in use.
            if keep || promoted.is_some() || self.levels.iter().any(|l| !l.world.is_background()) {
                renderer.leave_dimension();
            } else {
                renderer.clear_world();
            }
        }
        // Both swap_level and swap_presentation already put the right
        // effects in place. Only a fresh load can still have the old ones.
        if !keep && promoted.is_none() {
            self.particles.clear();
            self.mobs.sign_text = Default::default();
            self.mobs.table_books = Default::default();
            self.weathering = Default::default();
            self.sky_memory = Default::default();
            self.end_flash = Default::default();
        }
        self.view.reset_level_effects();
        // v1.10 Track 1: the guests left behind are in a background level
        // now; their IDs stay reserved.
        self.refresh_away_ids();
        // The host is in it: its players' tickets keep it active.
        self.empty_time = Default::default();
        // Java's player keeps its `portalProcess` through a Nether portal
        // trip (`teleportCrossDimension` moves the same `ServerPlayer`); an
        // End portal's own processor or a respawn's new player drops it.
        if !matches!(arrival, Arrival::Portal(_)) {
            self.portal = Default::default();
        }
        self.arrival = Some(arrival);
        self.body.actions.reset();
        self.session.player.vel = DVec3::ZERO;
        self.session.player.enter_level();
        let keeps_fall = match arrival {
            Arrival::Portal(_) | Arrival::PortalAt(..) => self.gamerules.nether_portal_keeps_fall(),
            Arrival::Command { .. } => true,
            _ => false,
        };
        self.session.vitals.depart(keeps_fall);
        true
    }

    /// Scale before clamping. The destination may be running, held aside
    /// while a background level ticks, or waiting for its first visit.
    pub(super) fn portal_target(&self, to: Dimension, pos: DVec3) -> IVec3 {
        let scale = self.dimension.coordinate_scale() / to.coordinate_scale();
        let p = DVec3::new(pos.x * scale, pos.y, pos.z * scale);
        if to == self.dimension {
            return self.world.border.clamp_to_block(p);
        }
        if let Some(level) = self.levels.iter().chain(&self.across.held).find(|l| l.dimension == to) {
            return level.world.border.clamp_to_block(p);
        }
        self.unopened_portal_border(to).clamp_to_block(p)
    }

    /// Nether portals only lead to one of these two level keys, even
    /// when the portal itself was built in a custom dimension.
    fn unopened_portal_border(&self, to: Dimension) -> WorldBorder {
        match to {
            Dimension::Overworld => WorldBorder::from_props(&self.overworld_props),
            Dimension::Nether => self.unopened_nether_border.clone(),
            _ => WorldBorder::default(),
        }
    }

    /// `NetherPortalBlock.getPortalDestination`'s trip to `to` from where the
    /// player stands: the scaled position at the traveller's own height,
    /// clamped to the world border; a new portal follows the one entered,
    /// and the traveller arrives where they stood in it
    /// (`getRelativePortalPosition`), keeping their motion.
    fn portal_trip(&self, to: Dimension) -> PortalTrip {
        let player = &self.session.player;
        let target = self.portal_target(to, player.pos);
        let (width, height) = java_size(player.collision_shape());
        let mut trip = PortalTrip::without_portal(target);
        if let Some(cell) = self.touched(Block::NETHER_PORTAL) {
            let (rect, along_x) = self.world.portal_rect(cell);
            trip.along_x = along_x;
            trip.offset = crate::world::portal::relative_position(rect, along_x, player.pos, width, height);
        }
        trip.vel = player.vel;
        trip
    }

    /// Goes through the portal the player is standing in.
    fn travel(&mut self) {
        let to = self.dimension.other();
        let mut trip = self.host_trip(to);
        let target = trip.target;
        // v1.0 gap Track 8b, `getExitPortal`: a player who turned spectator
        // after the count's last tick in the portal still goes, but only to
        // a portal already there (`getPortalDestination` gives no
        // transition otherwise, and none is built).
        trip.spectator = self.session.mode == voxelcraft::rules::GameMode::Spectator;
        if trip.spectator && self.lan.client.is_none() && !self.portal_near(to, target) {
            log::info!("a spectator's trip to the {} found no portal there: not travelling", to.name());
            return;
        }
        self.depart(to, Arrival::Portal(trip));
    }

    /// Whether an arrival's search from `target` in `to` finds a portal
    /// ([`saved_portal_near`]). v1.0 final F11: a destination running in
    /// the background is asked directly; its save may be older.
    pub(super) fn portal_near(&self, to: Dimension, target: IVec3) -> bool {
        // While a background level runs, the host's is held aside.
        match self.levels.iter().chain(&self.across.held).find(|l| l.dimension == to) {
            Some(level) => {
                let radius = match to {
                    Dimension::Nether => crate::world::portal::NETHER_PORTAL_RADIUS,
                    _ => crate::world::portal::OVERWORLD_PORTAL_RADIUS,
                };
                level.world.find_portal(target, radius).is_some()
            }
            None => saved_portal_near(&self.storage, to, target, &self.unopened_portal_border(to)),
        }
    }

    /// v1.0 final Track F2: the trip of the host, or of the vehicle the
    /// host rides (Java's vehicle goes, its passengers with it): from the
    /// vehicle's position, size and motion and the portal cell it was
    /// marked inside.
    fn host_trip(&self, to: Dimension) -> PortalTrip {
        let vehicle = self.session.player.vehicle.and_then(|id| self.mobs.entities.portal_vehicle(id));
        let Some(v) = vehicle else { return self.portal_trip(to) };
        self.nether_trip(to, self.portal.entry(), v.pos, v.vel, v.size)
    }

    /// v1.0 final Track F2: [`Game::switch_dimension`] taking the host's
    /// vehicle along (`teleportCrossDimension`: the vehicle goes, and its
    /// passengers ride it again on arrival). A trip whose save failed puts
    /// it back.
    pub(super) fn depart(&mut self, to: Dimension, arrival: Arrival) -> bool {
        // An exit back into the End skips the usual level cleanup.
        if self.lan.client.is_none()
            && let Some(id) = self.session.player.vehicle.take()
        {
            self.carried_vehicle = self.mobs.entities.take_vehicle(id);
        }
        if self.switch_dimension(to, arrival) {
            return true;
        }
        if let Some(v) = self.carried_vehicle.take() {
            self.arrive_with_vehicle(&v.batch, v.pos, v.vel, PortalMove::WithinLevel);
        }
        false
    }

    /// v1.0 gap Track 8c: a trip into the Nether the
    /// `allow_entering_nether_using_portals` rule refused still owes the
    /// Nether its exit portal, as Java builds it before refusing
    /// ([`OwedPortal`]). A spectator's owes none (`getExitPortal` builds
    /// them nothing), and a LAN client's is the host's to build.
    fn owe_refused_portal(&mut self) {
        if self.lan.client.is_some() || self.session.mode == voxelcraft::rules::GameMode::Spectator {
            return;
        }
        let trip = self.host_trip(Dimension::Nether);
        self.owe_portal(OwedPortal { target: trip.target, along_x: trip.along_x });
    }

    /// Owes the Nether the exit portal of a refused trip ([`OwedPortal`]),
    /// once per target and axis.
    pub(super) fn owe_portal(&mut self, owed: OwedPortal) {
        if !self.owed_portals.contains(&owed) && self.owed_portals.len() < MAX_OWED_PORTALS {
            log::info!(
                "the Nether rule refused a trip: its exit portal near {} is built when the Nether loads",
                owed.target
            );
            self.owed_portals.push(owed);
        }
    }

    /// v1.0 gap Track 8c: arriving in the Nether, the portals refused trips
    /// owe ([`OwedPortal`]) come first, oldest first, each once the ground
    /// around it has loaded: `getExitPortal`'s search, then `createPortal`
    /// if it finds none. Returns whether one is still owed (the player
    /// waits, held at it so it streams in, behind the arrival screen).
    fn build_owed_portal(&mut self) -> bool {
        let Some(&owed) = self.owed_portals.first() else { return false };
        let r = SEARCH_RADIUS;
        let ready = [(-r, -r), (r, -r), (-r, r), (r, r), (0, 0)]
            .iter()
            .all(|&(dx, dz)| self.world.column_loaded(owed.target.x + dx, owed.target.z + dz));
        if !ready {
            self.session.player.pos = owed.target.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            self.session.player.vel = DVec3::ZERO;
            return true;
        }
        if self.world.find_portal(owed.target, crate::world::portal::NETHER_PORTAL_RADIUS).is_none()
            && self.world.create_portal(owed.target, owed.along_x).is_none()
        {
            log::error!("unable to create a portal at {}", owed.target);
        }
        self.owed_portals.remove(0);
        true
    }

    /// v1.0 final F11: in the Nether, wherever the host is, the portals
    /// refused trips owe are built as soon as the ground around them loads,
    /// oldest first ([`OwedPortal`]: Java builds them at the time of the
    /// trip, loading the ground at once; here it streams in first, held by
    /// a loading ticket, and nothing else there runs meanwhile).
    pub(super) fn build_ready_owed_portals(&mut self) {
        if self.dimension != Dimension::Nether || self.lan.client.is_some() {
            return;
        }
        while let Some(&owed) = self.owed_portals.first() {
            if !self.ground_loaded(owed.target, SEARCH_RADIUS) {
                self.hold_ground(owed.target, SEARCH_RADIUS);
                return;
            }
            if self.world.find_portal(owed.target, crate::world::portal::NETHER_PORTAL_RADIUS).is_none()
                && self.world.create_portal(owed.target, owed.along_x).is_none()
            {
                log::error!("unable to create a portal at {}", owed.target);
            }
            self.owed_portals.remove(0);
        }
    }

    /// While travelling: holds the player in place until the destination
    /// has streamed in, then puts them in (or builds) the portal there, or
    /// at their respawn point. Returns whether the player is still waiting.
    pub(super) fn update_arrival(&mut self) -> bool {
        let Some(arrival) = self.arrival else { return false };
        if self.dimension == Dimension::Nether && self.lan.client.is_none() && self.build_owed_portal() {
            return true;
        }
        // v1.0 final Track F2: entities that came through portals first.
        if self.lan.client.is_none() && self.resolve_portal_arrivals(true) {
            return true;
        }
        let (target, r) = match arrival {
            Arrival::Portal(trip) => (trip.target, SEARCH_RADIUS),
            Arrival::PortalAt(p, _) => (p, 2),
            Arrival::EndSpawn { .. } => (crate::world::end::SPAWN, 2),
            // Room for the gateway's arrival search and a new island.
            Arrival::Gateway { exit, kind, .. } => (exit, kind.radius()),
            Arrival::SpawnTop { .. } | Arrival::Respawn => {
                if self.dimension != self.world_spawn_dimension {
                    return self.redirect_respawn(self.world_spawn_dimension, arrival);
                }
                (self.world_spawn, 0)
            }
            Arrival::Pearl { pos } | Arrival::Command { pos } => (pos.floor().as_ivec3(), 0),
            Arrival::Personal { death } => {
                let Some(ground) = self.session.respawn_ground(self.dimension) else {
                    // A command changed the destination while it loaded.
                    let (to, next) = self.respawn_trip(death);
                    return self.redirect_respawn(to, next);
                };
                ground
            }
        };
        if !self.world.ground_loaded(target, r) {
            self.session.player.pos = target.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            self.session.player.vel = DVec3::ZERO;
            return true;
        }
        // The motion a quarter-turned Nether portal exit leaves the player.
        let mut turned_vel = None;
        // v1.0 final F11: where the trip's `PORTAL` ticket goes: the exit
        // portal found (`getExitPortal`), else where the player arrives
        // (`PLACE_PORTAL_TICKET`); none for a respawn or a pearl.
        let mut ticket_at: Option<IVec3> = None;
        let mut ticket_here = matches!(
            arrival,
            Arrival::Portal(_)
                | Arrival::PortalAt(..)
                | Arrival::EndSpawn { .. }
                | Arrival::SpawnTop { .. }
                | Arrival::Gateway { .. }
        );
        self.session.player.pos = match arrival {
            Arrival::Portal(trip) | Arrival::PortalAt(_, trip) => {
                let exit = match arrival {
                    Arrival::Portal(_) => {
                        // `PortalForcer`: an existing portal within 16 blocks
                        // into the Nether or 128 out of it, else a new one.
                        let radius = if self.dimension == Dimension::Nether {
                            crate::world::portal::NETHER_PORTAL_RADIUS
                        } else {
                            crate::world::portal::OVERWORLD_PORTAL_RADIUS
                        };
                        match self.world.find_portal(trip.target, radius) {
                            Some(at) if !self.world.column_loaded(at.x, at.z) => {
                                self.arrival = Some(Arrival::PortalAt(at, trip));
                                return true;
                            }
                            Some(at) => {
                                ticket_at = Some(at);
                                Some(self.world.portal_rect(at))
                            }
                            // `travel` checked that a spectator has a portal
                            // to arrive in: Java never builds them one.
                            None if trip.spectator => None,
                            None => self.world.create_portal(trip.target, trip.along_x).map(|r| (r, trip.along_x)),
                        }
                    }
                    Arrival::PortalAt(at, _) => {
                        ticket_at = Some(at);
                        Some(self.world.portal_rect(at))
                    }
                    _ => unreachable!(),
                };
                // Arriving in a portal doesn't send you straight back:
                // `handlePortal` set the cooldown as it teleported, and
                // standing in the exit portal keeps restarting it.
                self.portal_cooldown = PORTAL_COOLDOWN;
                match exit {
                    Some((rect, along_x)) => {
                        // `createDimensionTransition`: the same place in the
                        // exit portal, free of collisions, turned a quarter
                        // if the portals' axes differ, the motion with the
                        // view (`ROTATE_DELTA`, v1.0 gap Track 8); pitch kept.
                        // v1.0 final Track F2: a carried vehicle's size.
                        let (width, height) = match &self.carried_vehicle {
                            Some(v) => (v.width, v.height),
                            None => java_size(self.session.player.collision_shape()),
                        };
                        let at = crate::world::portal::exit_position(rect, along_x, trip.offset, width, height);
                        if along_x != trip.along_x {
                            let java_yaw = crate::knockback::java_yaw_degrees(self.session.player.yaw);
                            turned_vel = Some(crate::world::portal::quarter_turn_motion(trip.vel, java_yaw));
                            let yaw = self.session.player.yaw + std::f32::consts::FRAC_PI_2;
                            self.session.player.yaw = yaw.rem_euclid(std::f32::consts::TAU);
                        }
                        self.world.collision_free_position(at, width, height)
                    }
                    // Java finds no room even for a ledge (never in these
                    // dimensions' heights): arrive at the target.
                    None => {
                        log::error!("unable to create a portal at {}", trip.target);
                        trip.target.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
                    }
                }
            }
            Arrival::EndSpawn { .. } => {
                // `EndPortalBlock.getPortalDestination`:
                // `EndPlatformFeature.createEndPlatform(.., true)` replaces
                // every block of the platform that isn't obsidian (its
                // floor) or air (the three layers above) with
                // `destroyBlock(pos, true)`, dropping what was there. The
                // player faces west (`Direction.WEST.toYRot()`) and keeps
                // their pitch (`Relative.X_ROT`) and motion (`Relative.DELTA`,
                // turned with the yaw when they entered). A spectator finds
                // the platform as it is.
                if self.session.mode != voxelcraft::rules::GameMode::Spectator {
                    self.build_end_platform();
                }
                let spawn = crate::world::end::SPAWN;
                self.session.player.yaw = std::f32::consts::PI;
                spawn.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
            }
            Arrival::SpawnTop { .. } => self.spawn_top(),
            Arrival::Pearl { pos } | Arrival::Command { pos } => {
                ticket_here = false;
                pos
            }
            Arrival::Respawn => {
                (self.session.player.yaw, self.session.player.pitch) = self.world_spawn_rotation();
                self.world_spawn_point(self.session.mode)
            }
            Arrival::Personal { death } => {
                let own = self.session.resolve_spawn(&mut self.world, death);
                let Some(at) = own.position else {
                    self.show_popup(NO_RESPAWN_BLOCK);
                    return self.redirect_respawn(self.world_spawn_dimension, Arrival::Respawn);
                };
                self.session.player.yaw = own.yaw;
                self.session.player.pitch = self.session.take_respawn_pitch();
                at
            }
            Arrival::Gateway { exit, kind, .. } => {
                // An end gateway teleports silently in Java (R16).
                // `handlePortal` sets the cooldown as it teleports.
                self.portal_cooldown = PORTAL_COOLDOWN;
                self.finish_gateway(exit, kind)
            }
        };
        self.relocate_agents();
        self.session.player.vel = match arrival {
            Arrival::Gateway { vel, .. } | Arrival::EndSpawn { vel } | Arrival::SpawnTop { vel } => vel,
            Arrival::Portal(trip) | Arrival::PortalAt(_, trip) => turned_vel.unwrap_or(trip.vel),
            _ => DVec3::ZERO,
        };
        // v1.0 final Track F2: the vehicle arrives where the trip leads it
        // (a block higher into the End, as for any entity but a player),
        // and the host rides it again.
        if let Some(v) = self.carried_vehicle.take() {
            let (vel, turn) = match arrival {
                Arrival::Portal(trip) | Arrival::PortalAt(_, trip) => match turned_vel {
                    Some(_) => {
                        let java_yaw = crate::knockback::java_yaw_degrees(v.yaw);
                        (crate::world::portal::quarter_turn_motion(trip.vel, java_yaw), std::f32::consts::FRAC_PI_2)
                    }
                    None => (trip.vel, 0.0),
                },
                Arrival::EndSpawn { .. } => (
                    crate::world::portal::end_arrival_motion(v.vel, crate::knockback::java_yaw_degrees(v.yaw)),
                    std::f32::consts::PI - v.yaw,
                ),
                Arrival::Gateway { vel, .. } | Arrival::SpawnTop { vel } => (vel, 0.0),
                _ => (DVec3::ZERO, 0.0),
            };
            let pos = match arrival {
                Arrival::EndSpawn { .. } => super::portal_travel::end_spawn_arrival(),
                _ => self.session.player.pos,
            };
            let travel = match arrival {
                Arrival::Gateway { .. } => PortalMove::WithinLevel,
                Arrival::SpawnTop { .. } if self.dimension == Dimension::End => PortalMove::WithinLevel,
                _ => PortalMove::AcrossLevels { turn },
            };
            self.session.player.pos = pos;
            self.session.player.vel = DVec3::ZERO;
            self.arrive_with_vehicle(&v.batch, pos, vel, travel);
        }
        self.session.player.flying = self.session.player.flying && self.session.mode.can_fly();
        self.session.vitals.arrive_at(self.session.player.pos.y);
        self.arrival = None;
        self.sync_listeners();
        if matches!(arrival, Arrival::Personal { death: true }) {
            self.local_respawn_sound(&super::lan::PlayerRef::Host);
        }
        if let Some(at) = ticket_at {
            self.place_portal_ticket(at);
        } else if ticket_here {
            self.place_portal_ticket(self.session.player.pos.floor().as_ivec3());
        }
        if let Arrival::Pearl { pos } = arrival {
            // `ThrownEnderpearl.onHit`: the teleport's sound where the pearl
            // landed, then 5 `enderPearl` damage.
            // R16: `PLAYER_TELEPORT`, `PLAYERS`, 1, 1.
            self.audio.play_event(voxelcraft::event_cues::Cue::PlayerTeleport, Some(pos), None);
            self.previous_eye = self.session.player.eye();
            self.damage_player(crate::entity::pearl::DAMAGE, voxelcraft::simulation::damage::Cause::ENDER_PEARL);
        }
        // `TeleportTransition.PLAY_PORTAL_SOUND` (level event 1032): Nether
        // portals and the End portal into the End play `PORTAL_TRAVEL`, a
        // local `AMBIENT` sound at volume 0.25, pitch 0.8 to 1.2; leaving
        // the End, respawning and gateways play none of it.
        // v1.0 final Track F2: a vehicle's End portal trip out of the End plays
        // it for its riders (the passengers' transitions are the vehicle's).
        if matches!(
            arrival,
            Arrival::Portal(_) | Arrival::PortalAt(..) | Arrival::EndSpawn { .. } | Arrival::SpawnTop { .. }
        ) {
            self.audio.play(Sound::Portal(PortalCue::Travel), None, 0.25, (0.8, 1.2));
        }
        false
    }

    /// A cell of `block` (any of its states) the player overlaps.
    fn touched(&self, block: Block) -> Option<IVec3> {
        let (min, max) = self.session.player.collision_shape().aabb(self.session.player.pos);
        let (lo, hi) = (min.floor().as_ivec3(), (max - DVec3::splat(1e-6)).floor().as_ivec3());
        (lo.y..=hi.y)
            .flat_map(|y| (lo.z..=hi.z).flat_map(move |z| (lo.x..=hi.x).map(move |x| IVec3::new(x, y, z))))
            .find(|&p| self.world.get_block(p).is_some_and(|b| same_block(b, block)))
    }

    /// Starts a trip to the gateway's known exit or out to the outer
    /// islands the first time. Returns false if there is no destination.
    pub(super) fn enter_gateway(&mut self, cell: IVec3) -> bool {
        let Some((exit, kind)) = self.gateway_destination(cell) else { return false };
        // `EndGatewayBlock.getPortalDestination`: players keep their motion
        // and facing (`Relative.DELTA`, `ROTATION`).
        let vel = self.session.player.vel;
        // Entering an end gateway plays nothing in Java (R16).
        self.arrival = Some(Arrival::Gateway { exit, kind, vel });
        self.session.player.vel = DVec3::ZERO;
        self.session.vitals.reset_fall();
        true
    }

    /// Whether the player overlaps a `portal` block's slice from `bottom`
    /// to `top` of the way up its cell.
    fn in_portal(&self, portal: Block, (bottom, top): (f64, f64)) -> bool {
        let (min, max) = self.session.player.collision_shape().aabb(self.session.player.pos);
        let (lo, hi) = (min.floor().as_ivec3(), (max - DVec3::splat(1e-6)).floor().as_ivec3());
        (lo.y..=hi.y).any(|y| {
            min.y < y as f64 + top
                && max.y > y as f64 + bottom
                && (lo.z..=hi.z).any(|z| {
                    (lo.x..=hi.x)
                        .any(|x| self.world.get_block(IVec3::new(x, y, z)).is_some_and(|b| same_block(b, portal)))
                })
        })
    }

    /// The portal blocks the player moved into this tick (`entityInside`):
    /// a Nether portal, an End portal or an End gateway marks the player
    /// inside it for the next tick's [`Game::process_portal`].
    pub(super) fn update_portal(&mut self) {
        if self.credits.is_some() {
            return;
        }
        // v1.0 gap Track 8: a spectator passes through every portal as if
        // it weren't there (`noPhysics`: no `entityInside`), so a countdown
        // already begun runs down as it does outside. (A rider never gets
        // here: the tick moves only a player on foot.)
        let touches = self.session.mode.uses_portals() && !self.session.vitals.is_dead();
        if touches
            && self.session.sleeping.is_none()
            && let Some(cell) = self.touched(Block::END_GATEWAY)
        {
            // `EndGatewayBlock.entityInside`: a gateway cooling down does
            // nothing; otherwise it starts its cooldown (and beam) and marks
            // the player inside it (`setAsInsidePortal`), and the next
            // tick's `handlePortal` takes them through (v1.0 gap Track 8c).
            if self.mobs.entities.gateway_lets_in(cell) {
                self.inside_portal(PortalKind::Gateway, cell);
            }
            return;
        }
        // Java's End portal block spans 6..12 sixteenths: coming up from
        // below takes you only once you reach it.
        if touches && self.in_portal(Block::END_PORTAL, (6.0 / 16.0, 0.75)) {
            // A trip refused because the save failed waits until the player
            // steps out.
            if self.portal_locked {
                return;
            }
            // `EndPortalBlock.entityInside`: in the End, a player who hasn't
            // seen the credits gets them at once; anyone else is marked
            // inside, and the next tick's `handlePortal` takes them through
            // (`getPortalTransitionTime` is the `Portal` default of 0).
            if self.dimension == Dimension::End && self.begin_credits() {
                return;
            }
            let cell = self.touched(Block::END_PORTAL).unwrap_or_else(|| self.session.player.pos.floor().as_ivec3());
            self.inside_portal(PortalKind::End, cell);
            return;
        }
        // R9: a Nether portal in the End leads to the Nether, as Java's
        // (`NetherPortalBlock.getPortalDestination`).
        if !touches || !self.in_portal(Block::NETHER_PORTAL, (0.0, 1.0)) {
            self.portal_locked = false;
            return;
        }
        // `NetherPortalBlock.entityInside` -> `setAsInsidePortal`, on the
        // server and the client alike: on cooldown it only restarts the
        // cooldown (the client has the server's from the trip's spawn info).
        if self.portal_cooldown > 0.0 {
            self.portal_cooldown = PORTAL_COOLDOWN;
            return;
        }
        self.portal_seen = true;
        if !self.portal_locked {
            let cell = self.touched(Block::NETHER_PORTAL).unwrap_or_else(|| self.session.player.pos.floor().as_ivec3());
            self.portal.enter(PortalKind::Nether, cell);
        }
    }

    /// `Entity.setAsInsidePortal`: on cooldown it only restarts the
    /// cooldown; otherwise the count for `kind` is marked inside at `cell`.
    fn inside_portal(&mut self, kind: PortalKind, cell: IVec3) {
        if self.portal_cooldown > 0.0 {
            self.portal_cooldown = PORTAL_COOLDOWN;
        } else {
            self.portal.enter(kind, cell);
        }
    }

    /// v1.0 gap Track 8b: `Entity.handlePortal`, at the start of the tick
    /// before the player moves: the cooldown runs down, and the portal
    /// count ([`crate::world::portal::PortalProcessor`]) counts the tick
    /// the player was last marked inside the portal, or runs down 4. Track
    /// 8c: End portals and gateways count here too, with a delay of 0.
    /// Returns whether the player set off (and so waits to arrive).
    pub(super) fn process_portal(&mut self) -> bool {
        if self.credits.is_some() {
            return false;
        }
        self.portal_cooldown = (self.portal_cooldown - crate::simulation::TICK_SECONDS).max(0.0);
        // `canUsePortal(false)`: not riding, alive and (`LivingEntity`) not
        // asleep. v1.0 final Track F2: riding, the count is the vehicle's
        // (marked by [`Game::update_vehicle_portal`]), and a vehicle isn't a
        // player, so its Nether portal takes no time.
        let riding = self.session.player.vehicle.is_some();
        let allowed =
            (!riding || self.vehicle_travels()) && !self.session.vitals.is_dead() && self.session.sleeping.is_none();
        let (kind, entry) = (self.portal.kind(), self.portal.entry());
        let delay = match kind {
            PortalKind::Nether if !riding => self.portal_delay(),
            PortalKind::Nether | PortalKind::End | PortalKind::Gateway => 0,
        };
        if !self.portal.process(allowed, delay) {
            return false;
        }
        // `handlePortal` sets the cooldown before `getPortalDestination`.
        self.portal_cooldown = PORTAL_COOLDOWN;
        match kind {
            PortalKind::Nether => {
                // `teleportToPortalDestination`: `ServerLevel.isAllowedToEnterPortal`
                // gates only the Nether, after `getPortalDestination` has
                // found or built the exit portal (v1.0 gap Track 8c).
                if !self.gamerules.portal_allows_trip_from(self.dimension) {
                    self.owe_refused_portal();
                    return false;
                }
                self.travel();
            }
            PortalKind::End => self.through_end_portal(),
            // `EndGatewayBlock.getPortalDestination`: nothing if the
            // gateway at the entry has gone.
            PortalKind::Gateway => {
                if !self.enter_gateway(entry) {
                    return false;
                }
                // Only take the vehicle out of the level once there is
                // somewhere for it to go. It carries its own motion through.
                if let Some(Arrival::Gateway { vel, .. }) = &mut self.arrival
                    && let Some(id) = self.session.player.vehicle
                    && self.lan.client.is_none()
                    && let Some(vehicle) = self.mobs.entities.take_vehicle(id)
                {
                    *vel = vehicle.vel;
                    self.session.player.vehicle = None;
                    self.carried_vehicle = Some(vehicle);
                }
            }
        }
        self.arrival.is_some()
    }

    /// `EndPortalBlock.getPortalDestination`: into the End, on the obsidian
    /// platform facing west with the motion turned to match, or out of the
    /// End to the player's respawn point.
    pub(super) fn through_end_portal(&mut self) {
        // `Entity.canTeleport` checks for credits only on an End to
        // Overworld trip. The world's spawn can be in another level.
        let riding = self.session.player.vehicle.and_then(|id| self.mobs.entities.vehicle_vel(id));
        let (to, arrival) = match (self.dimension, riding) {
            (Dimension::End, Some(_)) if self.world_spawn_dimension == Dimension::Overworld && !self.credits_seen => {
                return;
            }
            (Dimension::End, Some(vel)) => (self.world_spawn_dimension, Arrival::SpawnTop { vel }),
            (Dimension::End, None) => self.home_trip(),
            _ => {
                let p = &self.session.player;
                let yaw = crate::knockback::java_yaw_degrees(p.yaw);
                let vel = crate::world::portal::end_arrival_motion(p.vel, yaw);
                (Dimension::End, Arrival::EndSpawn { vel })
            }
        };
        self.depart(to, arrival);
    }

    /// `findRespawnPositionAndUseSpawnBlock` for a host who leaves the End
    /// alive: the level of its respawn point, and how it arrives there.
    pub(super) fn home_trip(&self) -> (Dimension, Arrival) {
        self.respawn_trip(false)
    }

    pub(super) fn respawn_trip(&self, death: bool) -> (Dimension, Arrival) {
        match self.session.personal_spawn_dimension() {
            Some(d) => (d, Arrival::Personal { death }),
            None => (self.world_spawn_dimension, Arrival::Respawn),
        }
    }

    /// A failed save already reported the error. Don't try it every frame.
    fn redirect_respawn(&mut self, to: Dimension, arrival: Arrival) -> bool {
        if !self.switch_dimension(to, arrival) {
            self.arrival = None;
        }
        self.arrival.is_some()
    }

    /// v1.0 final Track F2: whether the host's vehicle can go through a
    /// portal with them: a cart, boat or living mount no other player rides.
    fn vehicle_travels(&self) -> bool {
        let Some(id) = self.session.player.vehicle else { return false };
        self.lan.client.is_none()
            && self.mobs.entities.portal_vehicle(id).is_some()
            && !self.mobs.entities.vehicle_has_other_riders(id, crate::entity::PlayerId::HOST)
    }

    /// Only the vehicle's collision box enters a portal. A passenger can
    /// be above the portal slab or an entire block outside the opening.
    pub(super) fn vehicle_contact(&self, id: u32) -> Option<(PortalKind, IVec3)> {
        let (min, max) = self.mobs.entities.vehicle_aabb(id)?;
        crate::entity::portal_travel::touched_portal(&self.world, min, max)
    }

    /// v1.0 final Track F2: the portal the host's vehicle is inside after
    /// its last move (`entityInside` for the vehicle, which isn't a passenger
    /// and so can use portals) marks the host's count, which stands in for
    /// the vehicle's: on cooldown it only restarts the cooldown (10 ticks
    /// with a player aboard, `getDimensionChangingDelay`). Run before
    /// [`Game::process_portal`], as Java's next tick's `handlePortal`.
    pub(super) fn update_vehicle_portal(&mut self) {
        if self.arrival.is_some()
            || self.credits.is_some()
            || !self.session.mode.uses_portals()
            || self.session.vitals.is_dead()
            || !self.vehicle_travels()
        {
            return;
        }
        let Some(id) = self.session.player.vehicle else { return };
        match self.vehicle_contact(id) {
            Some((PortalKind::Gateway, cell)) if self.mobs.entities.gateway_lets_in(cell) => {
                self.inside_portal(PortalKind::Gateway, cell);
            }
            Some((kind @ (PortalKind::End | PortalKind::Nether), cell)) if !self.portal_locked => {
                self.inside_portal(kind, cell);
            }
            Some(_) => {}
            None => self.portal_locked = false,
        }
    }

    /// Ticks the count takes: Java's `NetherPortalBlock.getPortalTransitionTime`,
    /// the creative delay for invulnerable players and the default delay
    /// otherwise.
    fn portal_delay(&self) -> u32 {
        self.gamerules.portal_delay_ticks(self.session.mode.invulnerable())
    }

    /// v1.0 gap Track 8b: `LocalPlayer.handlePortalTransitionEffect`, the
    /// client's side of the same tick: used up, the mark this tick's move
    /// left plays `PORTAL_TRIGGER` as the purple starts from nothing (a
    /// local `AMBIENT` sound at volume 0.25, pitch 0.8 to 1.2) and closes
    /// the inventory and any container (`isAllowedInPortal`: only pause,
    /// chat, death and credits screens stay; Track 8c: the sign editor and a
    /// lectern's book close too). Returns whether the player
    /// stood in the portal, for [`super::distortion::Distortion::tick`].
    pub(super) fn portal_effect(&mut self) -> bool {
        if !std::mem::take(&mut self.portal_seen) {
            return false;
        }
        if self.inventory_open {
            self.toggle_inventory();
        }
        // v1.0 gap Track 8c: the sign editor and a lectern's book too. (An
        // unshared world pauses under every menu, so only a shared one
        // reaches this with one open.)
        if self.menu.is_open()
            && let Some(action) = self.with_menu(|stack, game, _| stack.close_for_portal(game))
        {
            self.menu_action = Some(action);
        }
        if self.view.distortion.portal(1.0) == 0.0 {
            self.audio.play(Sound::Portal(PortalCue::Trigger), None, 0.25, (0.8, 1.2));
        }
        true
    }

    /// `destroy_on_use` explodes a regular bed but only breaks a straw bed.
    pub(super) fn destroy_bed_on_use(&mut self, pos: IVec3) {
        if super::bed::is_straw(self.world.get_block(pos)) {
            if let Some((_, head, _)) = self.straw_bed_halves(pos) {
                self.destroy_straw_bed(head);
            }
            return;
        }
        let half = self.world.get_block(pos).unwrap_or(Block::AIR);
        self.world.set_block(pos, Block::AIR);
        self.break_bed_partner(pos, half);
        self.explode(
            pos.as_dvec3() + DVec3::splat(0.5),
            5.0,
            voxelcraft::simulation::damage::Cause::BAD_RESPAWN_POINT,
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::ChunkData;
    use crate::world::storage::LevelInfo;
    use crate::world::terrain::Generator;

    /// v1.0 gap Track 8c: the Nether portals refused trips owe are saved in
    /// the root level file and read back; damaged entries are skipped, and
    /// the key isn't one of a dimension's.
    #[test]
    fn owed_nether_portals_round_trip() {
        let owed = vec![
            OwedPortal { target: IVec3::new(-12, 70, 3), along_x: true },
            OwedPortal { target: IVec3::new(400, 31, -9), along_x: false },
        ];
        let text = owed_portals_text(&owed);
        assert_eq!(text, "-12,70,3,x;400,31,-9,z");
        assert_eq!(parse_owed_portals(&text), owed);
        assert_eq!(parse_owed_portals("1,2,3,x;bad;4,5,6,y;7,8,9,z").len(), 2);
        assert!(parse_owed_portals("").is_empty());
        assert!(!DIMENSION_KEYS.contains(&OWED_PORTALS_KEY));
    }

    /// R9: the player's portal cooldown is saved in ticks (Java's
    /// `PortalCooldown`) and read back; a save without it loads at 0, and
    /// the key is the player's (the root level file's), not a dimension's.
    #[test]
    fn the_players_portal_cooldown_round_trips() {
        let text = save_portal_cooldown(PORTAL_COOLDOWN);
        assert_eq!(text, "10");
        assert_eq!(load_portal_cooldown(Some(text.as_str())), PORTAL_COOLDOWN);
        assert_eq!(save_portal_cooldown(3.0 / 20.0), "3");
        assert_eq!(load_portal_cooldown(None), 0.0);
        assert_eq!(load_portal_cooldown(Some("junk")), 0.0);
        assert!(!DIMENSION_KEYS.contains(&"portal_cooldown"));
    }

    #[test]
    fn every_entity_save_key_stays_with_its_dimension() {
        let mut props = BTreeMap::new();
        crate::entity::Entities::new(1).save_props(&mut props);
        for key in props.keys() {
            assert!(DIMENSION_KEYS.contains(&key.as_str()), "{key} would be dropped on reload");
        }
    }

    #[test]
    fn a_reloaded_fight_only_protects_its_own_fireballs() {
        use serde_json::json;

        let boss = "00000001-0000-0002-0000-000300000004";
        let missing = "00000001-0000-0002-0000-000300000005";
        // Three shots at the boss's body. The owner column (0 for the
        // fight) can be missing or stale. The last shot has already left
        // its shooter, so it must burst even with the right UUID.
        let shots = json!([
            [0, 129, 0, 0, 0, 0, 0, 0, 0, 1, 0, false, null, {"origin_uuid": boss}],
            [0, 129, 0, 0, 0, 0, 0, 0, 0, 1, 0, false, 0, {"origin_uuid": missing}],
            [0, 129, 0, 0, 0, 0, 0, 0, 0, 1, 0, true, 0, {"origin_uuid": boss}]
        ]);
        let props =
            [("dragon".into(), format!("1,0,200,-,0,0;uuid {boss}")), ("dragon_fireballs".into(), shots.to_string())]
                .into_iter()
                .collect();
        let mut world = World::new_remote(Arc::new(Generator::for_dimension(5, Dimension::End)), 2);
        let mut entities = crate::entity::Entities::new(5);
        restore_contents(&mut world, &mut entities, &mut Default::default(), &props, &voxelcraft::mods::Mods::none());
        let ctx = crate::entity::Ctx {
            players: Vec::new(),
            daylight: 0.,
            spawn_light: voxelcraft::simulation::lighting::SpawnLight::NIGHT,
            spawning: false,
            raining: false,
            dimension: Dimension::End,
        };
        entities.update(0.05, &world, &ctx);
        let balls = &entities.wild_dragons.fireballs;
        assert_eq!(balls.len(), 1);
        assert_eq!(balls[0].save()[13]["origin_uuid"], boss);
    }

    /// Review fix S3: keys written only when there is something to write
    /// (dragons hatched from eggs), and the region storage keys, stay with
    /// their dimension when the overworld's are cached.
    #[test]
    fn egg_dragons_and_region_keys_stay_with_their_dimension() {
        let mut entities = crate::entity::Entities::new(1);
        entities.wild_dragons.spawn(DVec3::new(0.5, 90.0, 0.5), 0.0);
        let mut props = BTreeMap::new();
        entities.save_props(&mut props);
        assert!(props.contains_key("ender_dragons"));
        for key in [
            crate::world::REGION_KEY,
            crate::world::FLUID_TICKS_KEY,
            crate::world::BUBBLE_EDGES_KEY,
            crate::world::GENERATION_KEY,
            "stored_index",
            "entity_ids",
        ] {
            props.insert(key.to_string(), "1".to_string());
        }
        assert_eq!(dimension_props(&props), props);
    }

    /// v1.13 Track 6: the lists written once an entity has a UUID.
    #[test]
    fn entity_uuids_stay_with_their_dimension() {
        let mut entities = crate::entity::Entities::new(1);
        entities.spawn_xp(DVec3::new(0.5, 90.0, 0.5), 3);
        entities.orbs[0].uuid = crate::entity::holder::Uuid(5);
        entities.crystals.spawn(DVec3::new(0.5, 90.0, 0.5), None, false, false);
        entities.crystals.list[0].uuid = crate::entity::holder::Uuid(6);
        let mut props = BTreeMap::new();
        entities.save_props(&mut props);
        assert_eq!(dimension_props(&props), props);
        for key in crate::entity::holder::KEYS.into_iter().chain([crate::entity::holder::CRYSTAL_KEY]) {
            assert!(DIMENSION_KEYS.contains(&key), "{key}");
        }
    }

    #[test]
    fn workstation_entities_stay_with_their_dimension() {
        // v0.15 Track B: banner patterns and lectern books.
        let props = [("workstations".into(), "l:1,2,3=1558:1;0".into())].into_iter().collect();
        assert_eq!(dimension_props(&props), props);
    }

    #[test]
    fn copper_statue_names_stay_with_their_dimension() {
        let props = [("copper_golem_statues".into(), "[[[10,140,10],\"Friend\"]]".into())].into_iter().collect();
        assert_eq!(dimension_props(&props), props);
    }

    #[test]
    fn each_dimension_keeps_its_own_save() {
        let dir = std::env::temp_dir().join(format!("voxelcraft-dims-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = Storage::new(&dir);
        let props = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs.iter().map(|&(k, v)| (k.to_string(), v.to_string())).collect()
        };
        let chunk = |b| (IVec3::new(1, 2, 3), Arc::new(ChunkData::Uniform(b)));

        // The overworld lives in the root folder, its furnaces with the player.
        let root_props = props(&[("mode", "survival"), ("chests", "overworld chests"), ("dimension", "nether")]);
        let level = LevelInfo { seed: 9, player: None, props: root_props.clone() };
        root.save(&level, &[chunk(Block::STONE)]).unwrap();
        let nether = storage_for(&root, Dimension::Nether);
        let level = LevelInfo { seed: 9, player: None, props: props(&[("chests", "nether chests")]) };
        nether.save(&level, &[chunk(Block::NETHERRACK)]).unwrap();

        let overworld_props = dimension_props(&root_props);
        assert_eq!(overworld_props, props(&[("chests", "overworld chests")]));
        let (chunks, p, _) = load_dimension(&root, Dimension::Overworld, &overworld_props);
        assert_eq!((chunks.len(), p.get("chests").map(String::as_str)), (1, Some("overworld chests")));
        assert!(matches!(*chunks[&IVec3::new(1, 2, 3)], ChunkData::Uniform(Block::STONE)));
        let (chunks, p, _) = load_dimension(&root, Dimension::Nether, &overworld_props);
        assert_eq!(p.get("chests").map(String::as_str), Some("nether chests"));
        assert!(matches!(*chunks[&IVec3::new(1, 2, 3)], ChunkData::Uniform(Block::NETHERRACK)));

        let end = storage_for(&root, Dimension::End);
        let level = LevelInfo { seed: 9, player: None, props: props(&[("chests", "end chests")]) };
        end.save(&level, &[chunk(Block::END_STONE)]).unwrap();
        let (chunks, p, _) = load_dimension(&root, Dimension::End, &overworld_props);
        assert_eq!(p.get("chests").map(String::as_str), Some("end chests"));
        assert!(matches!(*chunks[&IVec3::new(1, 2, 3)], ChunkData::Uniform(Block::END_STONE)));
        let (_, p, notice) = load_dimension(&root, Dimension::Nether, &overworld_props);
        assert_eq!(p.get("chests").map(String::as_str), Some("nether chests"));
        assert_eq!(notice, None);

        // Rewriting just the root level leaves the overworld's chunks alone.
        root.save_level(&LevelInfo { seed: 9, player: None, props: root_props }).unwrap();
        assert_eq!(root.load_chunks().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// v1.0 Track 1: damage to a dimension's files is worked around and
    /// reported, never silently replaced by an empty dimension.
    #[test]
    fn damaged_dimension_files_load_what_they_can_and_say_so() {
        let dir = std::env::temp_dir().join(format!("voxelcraft-dims-damaged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = Storage::new(&dir);
        let nether = storage_for(&root, Dimension::Nether);
        let props = |chests: &str| -> BTreeMap<String, String> { [("chests".into(), chests.into())].into() };
        let chunks =
            [IVec3::new(0, 2, 0), IVec3::new(1, 2, 0)].map(|p| (p, Arc::new(ChunkData::Uniform(Block::NETHERRACK))));
        nether.save(&LevelInfo { seed: 9, player: None, props: props("first") }, &chunks).unwrap();
        nether.save(&LevelInfo { seed: 9, player: None, props: props("second") }, &chunks).unwrap();
        let none = BTreeMap::new();

        // The level file cut off by a crash: the copy the last save kept is used.
        let level = std::fs::read_to_string(nether.dir().join("level.txt")).unwrap();
        std::fs::write(nether.dir().join("level.txt"), &level[..level.len() - 3]).unwrap();
        let (loaded, p, notice) = load_dimension(&root, Dimension::Nether, &none);
        assert_eq!((loaded.len(), p.get("chests").map(String::as_str)), (2, Some("first")));
        let notice = notice.expect("the player is told");
        assert!(notice.contains("last save's copy") && notice.contains("level.txt.damaged-"), "{notice}");

        // Chunks cut off partway: the intact record is kept and the damaged
        // file copied aside.
        let bin = std::fs::read(nether.dir().join("chunks.bin")).unwrap();
        std::fs::write(nether.dir().join("chunks.bin"), &bin[..bin.len() - 2]).unwrap();
        std::fs::write(nether.dir().join("level.txt"), &level).unwrap();
        let (loaded, p, notice) = load_dimension(&root, Dimension::Nether, &none);
        assert_eq!((loaded.len(), p.get("chests").map(String::as_str)), (1, Some("second")));
        let notice = notice.expect("the player is told");
        assert!(notice.contains("1 of 2") && notice.contains("chunks.bin.damaged-"), "{notice}");

        // Both level files lost, only the chunks left: the chunks still load.
        std::fs::remove_file(nether.dir().join("level.txt")).unwrap();
        std::fs::remove_file(nether.dir().join("level.txt_old")).unwrap();
        std::fs::write(nether.dir().join("chunks.bin"), &bin).unwrap();
        let (loaded, p, notice) = load_dimension(&root, Dimension::Nether, &none);
        assert_eq!((loaded.len(), p.len()), (2, 0));
        assert!(notice.unwrap().contains("containers and entities are lost"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// v1.0 gap Track 5b (restored by Track 8b): a player who turned
    /// spectator on the count's last tick goes only to a portal already in
    /// the destination's save, in `chunks.bin` or a region record, within
    /// the arrival's search (16 blocks into the Nether, 128 out of it).
    #[test]
    fn spectators_find_saved_exit_portals_without_loading_them() {
        use crate::world::chunk::index;
        use crate::world::portal::{AXIS_X, AXIS_Z};
        use crate::world::region::{ChunkRecord, Patch, REGION_DIR, RegionStore};
        let dir = std::env::temp_dir().join(format!("voxelcraft-dims-spectator-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = Storage::new(&dir);
        let with_portal = |portal: Block| {
            let mut blocks = ChunkData::new_dense(Block::AIR);
            blocks[index(10, 6, 12)] = portal;
            Arc::new(ChunkData::from_dense(blocks))
        };
        // The portal block is at (42, 70, 44).
        let near = IVec3::new(40, 70, 40);
        assert!(!saved_portal_near(&root, Dimension::Nether, near, &WorldBorder::default()), "no save, no portal");
        let nether = storage_for(&root, Dimension::Nether);
        let level = LevelInfo { seed: 9, player: None, props: BTreeMap::new() };
        nether.save(&level, &[(IVec3::new(1, 2, 1), with_portal(AXIS_Z))]).unwrap();
        assert!(saved_portal_near(&root, Dimension::Nether, near, &WorldBorder::default()));
        assert!(
            !saved_portal_near(&root, Dimension::Nether, near + IVec3::new(20, 0, 0), &WorldBorder::default()),
            "16 into the Nether"
        );
        assert!(
            !saved_portal_near(&root, Dimension::Overworld, near, &WorldBorder::default()),
            "each dimension its own"
        );
        {
            let (store, _) = RegionStore::open(dir.join(REGION_DIR), true).unwrap();
            let record = ChunkRecord { blocks: Some(with_portal(AXIS_X)), ..Default::default() };
            store.queue([(IVec3::new(1, 2, 1), Patch::replace(record))]);
            store.flush().unwrap();
        }
        assert!(
            saved_portal_near(&root, Dimension::Overworld, near + IVec3::new(120, 0, 0), &WorldBorder::default()),
            "128 out of it"
        );
        assert!(!saved_portal_near(&root, Dimension::Overworld, near + IVec3::new(140, 0, 0), &WorldBorder::default()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// v1.0 Track 3b: a dimension's region files attach to its world; a
    /// cut-off one is reported to the player, and a pre-region world whose
    /// unsaved session left region files beside its `chunks.bin` gets them
    /// moved aside; scripted runs read regions without writing or copying.
    #[test]
    fn region_files_attach_and_damage_is_reported() {
        use crate::world::region::{ChunkRecord, Patch, REGION_DIR, RegionStore};
        let dir = std::env::temp_dir().join(format!("voxelcraft-dims-regions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = Storage::new(&dir);
        let nether = storage_for(&root, Dimension::Nether);
        let regions = nether.dir().join(REGION_DIR);
        {
            let (store, _) = RegionStore::open(&regions, true).unwrap();
            let record = |b| ChunkRecord { blocks: Some(Arc::new(ChunkData::Uniform(b))), ..Default::default() };
            store.queue([
                (IVec3::new(0, 2, 0), Patch::replace(record(Block::NETHERRACK))),
                (IVec3::new(1, 2, 0), Patch::replace(record(Block::GLOWSTONE))),
            ]);
            store.flush().unwrap();
        }
        let world = || World::new_headless(Arc::new(Generator::new(9)), Default::default(), 1);
        let owned: BTreeMap<String, String> = [(crate::world::REGION_KEY.to_string(), String::new())].into();
        let mut w = world();
        assert_eq!(attach_regions(&mut w, &root, Dimension::Nether, &owned, true), None);
        assert!(w.writes_records());
        assert_eq!(w.section_data(IVec3::new(1, 2, 0)).and_then(|d| d.uniform()), Some(Block::GLOWSTONE));
        drop(w);

        // Cut off: the intact chunk reads, the player hears about the other.
        let file = regions.join("r.0.0.vxr");
        let bytes = std::fs::read(&file).unwrap();
        std::fs::write(&file, &bytes[..bytes.len() - 4096 + 10]).unwrap();
        let mut w = world();
        let notice = attach_regions(&mut w, &root, Dimension::Nether, &owned, false).expect("the player is told");
        assert!(notice.contains("nether") && notice.contains("1 of 2"), "{notice}");
        assert!(!w.writes_records(), "a scripted run only reads");
        assert_eq!(std::fs::read_dir(&regions).unwrap().count(), 1, "nor copies anything aside");
        assert_eq!(w.section_data(IVec3::new(0, 2, 0)).and_then(|d| d.uniform()), Some(Block::NETHERRACK));
        drop(w);
        let mut w = world();
        let notice = attach_regions(&mut w, &root, Dimension::Nether, &owned, true).unwrap();
        assert!(notice.contains("r.0.0.vxr.damaged-"), "{notice}");
        drop(w);

        // A pre-region level file with `chunks.bin` beside region files.
        nether.save(&LevelInfo { seed: 9, player: None, props: BTreeMap::new() }, &[]).unwrap();
        let mut w = world();
        attach_regions(&mut w, &root, Dimension::Nether, &BTreeMap::new(), true);
        drop(w);
        let aside: Vec<String> = std::fs::read_dir(nether.dir())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("region.unsaved-"))
            .collect();
        assert_eq!(aside.len(), 1, "the unsaved session's regions moved aside");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod reload_tests;

#[cfg(test)]
mod custom_tests;
