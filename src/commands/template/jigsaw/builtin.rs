//! Map the existing original catalogue pieces into the editor's read-only
//! pool view. Never reorder or augment a generation library.

use std::sync::OnceLock;

use super::pool::{Choice, Pool};
use super::*;
use crate::world::temples::camp_templates;
use crate::world::{ancient_city, bastion, jigsaw, trial_chambers, village};

#[derive(Clone, Copy)]
pub(super) struct Entry {
    library: &'static jigsaw::Library,
    index: u16,
    pub legacy: bool,
    pub waterlog: bool,
    pub processor: Option<&'static Compiled>,
}

fn full(id: &str) -> String {
    format!("minecraft:{id}")
}

fn catalogue(name: &str) -> Option<&'static jigsaw::Library> {
    Some(match name.split_once('/')?.0 {
        "village" => village::catalogue::library_v11(),
        "bastion" => bastion::catalogue::library(),
        "ancient_city" => ancient_city::catalogue::library(),
        "trial_chambers" => trial_chambers::catalogue::library(),
        "abandoned_camp" => jigsaw::abandoned_camps_v12(),
        "trail_ruins" => jigsaw::trail_ruins(),
        "pillager_outpost" => jigsaw::outposts(),
        _ => return None,
    })
}

pub(super) fn pool(id: &str) -> Option<Pool> {
    let name = id.strip_prefix("minecraft:")?;
    let library = catalogue(name)?;
    let pool = library.pools.get(name)?;
    let fallback = full(pool.fallback.as_deref().unwrap_or("empty"));
    let mut choices = Vec::new();
    for &(index, weight) in &pool.elements {
        let choice = index.map(|index| {
            let t = &library.templates[usize::from(index)];
            let processor = t.processors.and_then(|i| rules::list(&library.processor_lists[usize::from(i)]));
            Choice::builtin(Entry { library, index, legacy: false, waterlog: true, processor })
        });
        choices.extend(std::iter::repeat_n(choice, weight as usize));
    }
    Some(Pool { fallback, choices })
}

/// Completions should not build every template in the catalogues just to
/// read the names of the pools.
pub(super) fn pool_ids() -> &'static [String] {
    static IDS: OnceLock<Vec<String>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids = vec![jigsaw_block::EMPTY.to_string()];
        for text in [
            include_str!("../../../world/jigsaw/village_v4.txt"),
            include_str!("../../../world/jigsaw/bastion_v6.txt"),
            include_str!("../../../world/jigsaw/ancient_city_v4.txt"),
            include_str!("../../../world/jigsaw/trial_chambers_v4.txt"),
            include_str!("../../../world/jigsaw/trail_ruins.txt"),
            include_str!("../../../world/jigsaw/outpost.txt"),
            &crate::world::temples::camp_templates::catalogue_v12(),
        ] {
            for line in text.lines().filter_map(|line| line.strip_prefix("pool ")) {
                if let Some(name) = line.split_whitespace().next() {
                    ids.push(full(name));
                }
            }
        }
        ids
    })
}

impl Entry {
    /// A custom pool can refer to an original VoxelCraft template too.
    /// The pool element supplies its own processors and liquid settings.
    pub fn named(spec: &TemplateLayer<String>) -> Option<Self> {
        let name = spec.template.strip_prefix("minecraft:")?;
        let library = catalogue(name)?;
        let index = library.templates.iter().position(|t| t.name == name)?.try_into().ok()?;
        Some(Self { library, index, legacy: spec.legacy, waterlog: spec.waterlog, processor: spec.processor })
    }

    pub fn template(self) -> &'static jigsaw::Template {
        &self.library.templates[usize::from(self.index)]
    }

    pub fn connectors(self) -> Vec<Connector> {
        let t = self.template();
        let mut connectors: Vec<_> = t
            .jigsaws
            .iter()
            .map(|j| {
                let data = Entity {
                    name: if j.name.is_empty() { String::new() } else { full(&j.name) },
                    target: full(&j.target),
                    pool: full(&j.pool),
                    joint: if j.aligned || j.vertical == 0 { Joint::Aligned } else { Joint::Rollable },
                    selection_priority: j.selection,
                    placement_priority: j.placement,
                    ..Entity::default()
                };
                Connector {
                    pos: j.pos,
                    front: jigsaw::jig_offset(j, 0),
                    top: if j.vertical == 0 { IVec3::Y } else { j.top.offset() },
                    data,
                }
            })
            .collect();
        connectors.sort_by_key(|c| (c.pos.y, c.pos.x, c.pos.z));
        connectors
    }

    pub fn cost(self) -> u64 {
        let t = self.template();
        let mut cells = t.cells.len() + t.jigsaws.len();
        for (a, b, _) in &t.fills {
            cells += ((*b - *a).abs() + IVec3::ONE).element_product() as usize;
        }
        let trees = t.mobs.iter().filter(|(_, m)| m.starts_with("abandoned_camp/trees/")).count();
        run::block_cost((cells + 2048 * trees) as i64) + 100 * t.mobs.len() as u64
    }
}

use super::paint::{LayerProcessors, put};
use crate::commands::{LevelRef, blocks};
use crate::entity::MobKind;
use crate::inventory::extra::ContainerLoot;
use crate::world::block::{Block, Facing};
use crate::world::colour_blocks::straw_bed;
use crate::world::jigsaw::{Base, Placed, rules};
use crate::world::noise::hash3;

impl Entry {
    /// A catalogue already encodes the block occupying a connector's cell.
    /// When the editor keeps connectors, preserve that block as Turns Into.
    pub fn paint(self, level: &mut LevelRef<'_>, piece: &Piece, reference: IVec3, keep: bool) {
        let t = self.template();
        let world = &mut *level.world;
        let rotation = piece.rotation.turns() as u8;
        let placed = Placed {
            template: self.index,
            origin: piece.origin,
            rotation,
            bounds: piece.bounds,
            depth: 0,
            ground_y: piece.origin.y,
            junctions: None,
            seed: world.generator.seed ^ block_seed(piece.origin.x, piece.origin.y, piece.origin.z) as u64,
        };
        let style = match t.name.split('/').nth(1) {
            Some("desert") => village::Style::Desert,
            Some("savanna") => village::Style::Savanna,
            Some("taiga") => village::Style::Taiga,
            Some("snowy") => village::Style::Snowy,
            _ => village::Style::Plains,
        };
        let roles: Vec<_> = self
            .library
            .roles
            .iter()
            .map(|role| match role.as_str() {
                "foundation" => Some(Block::DIRT),
                "bed_foot_east" | "bed_head_east" => {
                    Some(straw_bed::half(jigsaw::rotate_facing(Facing::East, rotation), role == "bed_head_east"))
                }
                _ => jigsaw::Palette::role(&style, role),
            })
            .collect();
        // Like a file-backed layer, finish processing before any write.
        // An earlier projected fill could otherwise change a later check.
        let mut processors = LayerProcessors::new(piece, reference, self.processor, self.legacy);
        let mut planned = Vec::new();
        let mut plan = |pos: IVec3, spec: &jigsaw::Spec| {
            let Some(mut block) = jigsaw::resolve(spec, &roles, &style, &placed, pos) else { return };
            // The catalogue folds the overgrown layer into the tower. Its
            // five-percent integrity applies only to that layer's leaves.
            if t.name == "pillager_outpost/watchtower"
                && block == crate::world::overworld_blocks::DARK_OAK_LEAVES
                && jigsaw::processor_random(piece.at(pos)).next_float() > 0.05
            {
                return;
            }
            if matches!(spec.base, Base::Spawner(_)) && t.name.starts_with("trial_chambers/") {
                block = crate::world::trial::TRIAL_SPAWNER;
            }
            if let Some((at, block)) = processors.apply(world, pos, block) {
                planned.push((at, block, spec.base));
            }
        };
        for &(a, b, spec) in &t.fills {
            for y in a.y..=b.y {
                for x in a.x..=b.x {
                    for z in a.z..=b.z {
                        plan(IVec3::new(x, y, z), &spec);
                    }
                }
            }
        }
        for cell in &t.cells {
            plan(cell.pos, &cell.spec);
        }
        let mut kept = Vec::new();
        if keep && !t.name.starts_with("feature:") {
            for joint in self.connectors() {
                let front = jigsaw::rotate(joint.front, rotation);
                let top = jigsaw::rotate(joint.top, rotation);
                let Some(state) = jigsaw_block::oriented(front, top) else { continue };
                if let Some((at, state)) = processors.apply(world, joint.pos, state) {
                    kept.push((at, state, joint.data));
                }
            }
        }
        for (at, block, base) in planned {
            if t.overhang > 0 && world.get_block(at).is_some_and(|old| old != Block::AIR && !old.is_replaceable()) {
                continue;
            }
            let data = matches!(base, Base::Loot(_) | Base::LootIn(..) | Base::Spawner(_));
            if !put(world, at, block, data, self.waterlog) {
                continue;
            }
            // The pool can override the catalogue projection. Attach data
            // only to the actual write, never to a skipped, protected cell.
            match base {
                Base::Loot(i) | Base::LootIn(i, _) => {
                    let table = &self.library.loot[usize::from(i)];
                    let seed = hash3(at.x, at.y, at.z, placed.seed);
                    let loot_table =
                        if table.contains('/') { full(table) } else { format!("minecraft:chests/{table}") };
                    world.set_container_loot(at, Some(ContainerLoot { loot_table, seed: seed as i64 }));
                }
                Base::Spawner(i) => {
                    let name = &self.library.mobs[usize::from(i)];
                    if t.name.starts_with("trial_chambers/") {
                        world.set_trial_spawner_config(at, name);
                    } else if let Some(kind) = MobKind::from_name(name) {
                        world.set_spawner(at, kind);
                    }
                }
                _ => {}
            }
        }
        for (local, id) in &t.mobs {
            let at = piece.at(*local);
            let pos = at.as_dvec3() + glam::DVec3::new(0.5, 0.0, 0.5);
            if let Some(tree) = id.strip_prefix("abandoned_camp/trees/") {
                for (p, b) in camp_templates::tree_blocks(tree, at, placed.seed) {
                    put(world, p, b, false, true);
                }
            } else if let Some(colour) = id.strip_prefix(camp_templates::CUSHION).and_then(|n| n.parse().ok()) {
                level.entities.place_cushion(colour, pos, 90.0 * f32::from(rotation));
            } else if let Some(kind) = id.split(':').next().and_then(MobKind::from_name) {
                level.entities.spawn(kind, pos);
                if let Some(mob) = level.entities.mobs.last_mut() {
                    mob.persistent |= id.ends_with(":persistent");
                    if id.ends_with(":baby") {
                        mob.age = -21359;
                    }
                    if id.contains(":nitwit:")
                        && let Some(v) = &mut mob.villager
                    {
                        v.set_profession(crate::entity::villager::Profession::Nitwit);
                    }
                }
            }
        }
        for (at, state, mut data) in kept {
            if !state.is_jigsaw() {
                put(world, at, state, false, self.waterlog);
                continue;
            }
            if let Some(b) = world.get_block(at) {
                let id = blocks::java_id(b);
                data.final_state = if id.contains(':') { id.to_owned() } else { full(id) };
                let props = blocks::properties(b);
                if !props.is_empty() {
                    let props: Vec<_> = props.into_iter().map(|(k, v)| format!("{k}={v}")).collect();
                    data.final_state.push_str(&format!("[{}]", props.join(",")));
                }
            }
            if put(world, at, state, true, self.waterlog) {
                world.set_jigsaw(at, data);
            }
        }
    }
}
