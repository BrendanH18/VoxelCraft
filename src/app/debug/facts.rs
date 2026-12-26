//! v1.14 Track 9: what the debug text says, entry by entry: the texts and
//! groups of Java 26.4.1's `DebugScreenEntries` classes, from this game's
//! own data. [`super::overlay`] lays them out. The two `voxelcraft:`
//! entries hold the lines of the older screen that Java has no place for.

use glam::{DVec3, IVec3};

use super::entries::Entry;
use crate::app::Game;
use crate::app::survival::{MAX_AIR, MAX_HEALTH};
use crate::render::ui::{Color, WHITE};
use crate::world::block::{Block, Fluid};
use voxelcraft::commands;
use voxelcraft::entity::category::MobCategory;

/// `DebugFact.text`'s colour, and `value`'s is white.
pub(super) const TEXT: Color = [0.816, 0.816, 0.816, 1.0];
const TRUE: Color = [0.0, 1.0, 0.0, 1.0];
const FALSE: Color = [1.0, 0.0, 0.0, 1.0];
/// `DebugEntryLookingAt.RANGE`.
const RANGE: f64 = 20.0;

/// `DebugGroups`: the blocks of facts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    ChunkRendering,
    Heightmap,
    LookingAtBlock,
    LookingAtEntity,
    LookingAtFluid,
    Memory,
    Performance,
    Position,
    SpawnCounts,
    SystemSpecs,
    Misc,
    Help,
}

/// `DebugColumn`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Column {
    Left,
    Right,
}

impl Kind {
    pub fn title(self) -> Option<&'static str> {
        Some(match self {
            Kind::ChunkRendering => "Chunk Rendering",
            Kind::Heightmap => "Heightmap",
            Kind::LookingAtBlock => "Looking At Block",
            Kind::LookingAtEntity => "Looking At Entity",
            Kind::LookingAtFluid => "Looking At Fluid",
            Kind::Memory => "Memory",
            Kind::Performance => "Performance Impactors",
            Kind::Position => "Position",
            Kind::SpawnCounts => "Entity Spawn Counts",
            Kind::SystemSpecs => "System Specs",
            Kind::Help => "Help",
            Kind::Misc => return None,
        })
    }

    /// The stripe at the screen's edge.
    pub fn accent(self) -> Option<Color> {
        let rgb = match self {
            Kind::ChunkRendering => 0xF0_B060,
            Kind::Heightmap => 0x00_AAFF,
            Kind::LookingAtBlock => 0xCC_00FF,
            Kind::LookingAtEntity => 0x00_FFCC,
            Kind::LookingAtFluid => 0xFF_CC00,
            Kind::Memory => 0xFF_9B60,
            Kind::Performance => 0x00_FF00,
            Kind::Position => 0xFF_FFFF,
            Kind::SpawnCounts => 0xFF_4444,
            Kind::SystemSpecs => 0xFF_0000,
            Kind::Misc | Kind::Help => return None,
        };
        let part = |shift: u32| (rgb >> shift & 0xFF) as f32 / 255.0;
        Some([part(16), part(8), part(0), 1.0])
    }

    pub fn side(self) -> Option<Column> {
        match self {
            Kind::Memory | Kind::Performance | Kind::SystemSpecs => Some(Column::Right),
            Kind::Position => Some(Column::Left),
            _ => None,
        }
    }
}

/// A run of a fact's text in one colour.
pub(super) type Run = (String, Color);

/// `DebugGroupContents`: a group's named facts, then its plain lines.
#[derive(Default, Debug)]
pub(super) struct Contents {
    pub facts: Vec<(String, Vec<Run>)>,
    pub lines: Vec<String>,
}

/// Everything the screen shows this frame, each group where its first fact
/// came in.
#[derive(Default)]
pub(super) struct Facts {
    /// `addPriorityLine`: over the groups, left then right in turn.
    pub priority: Vec<String>,
    pub groups: Vec<(Kind, Contents)>,
}

impl Facts {
    fn group(&mut self, kind: Kind) -> &mut Contents {
        let at = self.groups.iter().position(|(k, _)| *k == kind).unwrap_or_else(|| {
            self.groups.push((kind, Contents::default()));
            self.groups.len() - 1
        });
        &mut self.groups[at].1
    }

    /// A fact in Java's two tones: `parts` alternate between a value
    /// (white) and the text round it (grey), the value first.
    fn fact(&mut self, kind: Kind, name: &str, parts: &[&str]) {
        let runs = parts.iter().enumerate().filter(|(_, p)| !p.is_empty());
        let runs = runs.map(|(i, p)| ((*p).to_owned(), if i % 2 == 0 { WHITE } else { TEXT })).collect();
        self.runs(kind, name, runs);
    }

    fn runs(&mut self, kind: Kind, name: &str, runs: Vec<Run>) {
        self.group(kind).facts.push((name.to_owned(), runs));
    }

    fn line(&mut self, kind: Kind, line: String) {
        self.group(kind).lines.push(line);
    }
}

/// What is read twice a second rather than every frame, each part when the
/// entry that shows it is written: this process's memory and the tags of
/// the block and entity looked at.
#[derive(Default)]
pub(super) struct Kept {
    since: Option<std::time::Instant>,
    memory: Option<Memory>,
    block_tags: Option<(Block, Vec<String>)>,
    entity_tags: Option<(String, Vec<String>)>,
}

impl Kept {
    fn refresh(&mut self) {
        if self.since.is_none_or(|t| t.elapsed().as_millis() >= 500) {
            *self = Self { since: Some(std::time::Instant::now()), ..Self::default() };
        }
    }

    /// Whether the memory in use was read since the last refresh.
    #[cfg(test)]
    pub fn read_memory(&self) -> bool {
        self.memory.is_some()
    }
}

/// The memory in use, as the operating system and the graphics driver say.
struct Memory {
    /// Resident KiB (Linux).
    resident: Option<u64>,
    /// Bytes in use and reserved.
    gpu: Option<(u64, u64)>,
}

impl Memory {
    fn read(game: &Game) -> Self {
        Self {
            resident: voxelcraft::soak::process_memory().map(|(resident, ..)| resident),
            gpu: game.renderer.get().and_then(|r| {
                let memory = r.gpu_memory();
                Some((memory.device_allocated?, memory.device_reserved.unwrap_or(0)))
            }),
        }
    }
}

/// `MobCategory.getDebugName`.
fn category_name(category: MobCategory) -> &'static str {
    match category {
        MobCategory::Monster => "Monsters",
        MobCategory::Creature => "Creatures",
        MobCategory::Ambient => "Ambients",
        MobCategory::Axolotls => "Axolotls",
        MobCategory::UndergroundWaterCreature => "UG Water Creatures",
        MobCategory::WaterCreature => "Water Creatures",
        MobCategory::WaterAmbient => "Water Ambients",
        MobCategory::Misc => "Misc",
    }
}

/// `CPU`'s "4x name" (`DebugEntrySystemSpecs.getCpuInfo`), read once.
fn processor() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let threads = std::thread::available_parallelism().map_or(0, std::num::NonZero::get);
        let name = std::fs::read_to_string("/proc/cpuinfo").ok().and_then(|text| {
            let line = text.lines().find(|l| l.starts_with("model name") || l.starts_with("Model"))?;
            Some(line.split_once(':')?.1.split_whitespace().collect::<Vec<_>>().join(" "))
        });
        format!("{threads}x {}", name.unwrap_or_else(|| std::env::consts::ARCH.to_owned()))
    })
}

/// `Direction.toString` and `DebugEntryPosition`'s words for the way Java
/// yaw `yaw` faces.
fn facing(yaw: f64) -> (&'static str, &'static str) {
    match (yaw / 90.0 + 0.5).floor().rem_euclid(4.0) as u8 {
        0 => ("south", "Towards positive Z"),
        1 => ("west", "Towards negative X"),
        2 => ("north", "Towards negative Z"),
        _ => ("east", "Towards positive X"),
    }
}

/// `FluidState`'s id and properties: `level` is the amount, which counts
/// down from 8 as the fluid spreads (the block's own `level` counts up).
pub(super) fn fluid_state(block: Block) -> (&'static str, Vec<(&'static str, String)>) {
    let fluid = block.fluid().or_else(|| block.is_waterlogged().then_some(Fluid::Water));
    let Some(fluid) = fluid else { return ("minecraft:empty", Vec::new()) };
    let level = block.fluid_level().unwrap_or(0);
    let falling = matches!(block, Block::FALLING_WATER | Block::FALLING_LAVA);
    let (still, flowing) = match fluid {
        Fluid::Water => ("minecraft:water", "minecraft:flowing_water"),
        Fluid::Lava => ("minecraft:lava", "minecraft:flowing_lava"),
    };
    let falls = ("falling", falling.to_string());
    if level == 0 && !falling {
        (still, vec![falls])
    } else {
        (flowing, vec![falls, ("level", (8 - level).to_string())])
    }
}

/// `#id` for every tag of `kind` that holds what `tagged` says it does.
fn tag_lines(kind: &str, tagged: impl Fn(&str) -> bool) -> Vec<String> {
    let packs = voxelcraft::datapack::active::active();
    let mut out: Vec<String> = commands::tags::names(packs.as_deref(), kind)
        .filter(|tag| tagged(tag))
        .map(|tag| if tag.contains(':') { format!("#{tag}") } else { format!("#minecraft:{tag}") })
        .collect();
    out.sort_unstable();
    out
}

/// A block's id with its namespace.
pub(super) fn block_id(block: Block) -> String {
    let id = commands::blocks::java_id(block);
    if id.contains(':') { id.to_owned() } else { format!("minecraft:{id}") }
}

impl Game {
    /// Everything the entries showing now have to say.
    pub(super) fn debug_facts(&self) -> Facts {
        let mut kept = self.debug.kept.borrow_mut();
        kept.refresh();
        let mut out = Facts::default();
        for entry in self.debug.entries.shown(self.show_debug, self.reduced_debug_info()) {
            self.entry_facts(entry, &mut kept, &mut out);
        }
        if self.show_debug {
            if !self.reduced_debug_info() {
                // v1.13 Track 3: a mod's mob under the crosshair, which its
                // maker looks for here whatever entries are on.
                if let Some(line) = self.custom_mob_line() {
                    out.line(Kind::LookingAtEntity, line);
                }
            }
            let keys = &self.settings.keys;
            let [modifier, options] = [super::Action::DebugModifier, super::Action::DebugOptions].map(|a| keys.get(a));
            out.line(Kind::Help, format!("To edit: press [{}+{}]", modifier.display(), options.display()));
        }
        out.groups.retain(|(_, g)| !g.facts.is_empty() || !g.lines.is_empty());
        // Java puts the untitled group after the others, and the help last.
        out.groups.sort_by_key(|(kind, _)| match kind {
            Kind::Help => 2,
            Kind::Misc => 1,
            _ => 0,
        });
        out
    }

    fn entry_facts(&self, entry: Entry, kept: &mut Kept, out: &mut Facts) {
        let player = &self.session.player;
        let (pos, feet) = (player.pos, player.pos.floor().as_ivec3());
        let world = &self.world;
        let host = self.lan.client.is_none();
        let n = |v: i64| v.to_string();
        match entry.name() {
            "game_version" => out.priority.push(format!("VoxelCraft {}", env!("CARGO_PKG_VERSION"))),
            "fps" => out.priority.push(self.fps_line()),
            "tps" => {
                let rate = &self.tick_rate;
                let status = match () {
                    () if rate.stepping() => "frozen - stepping",
                    () if host && rate.sprinting() => "sprinting",
                    () if rate.frozen() => "frozen",
                    () => "",
                };
                let (open, close) = if status.is_empty() { ("", "") } else { (" (", ")") };
                if host {
                    let took = fixed(rate.average_nanos() as f64 / 1e6, 1);
                    let target =
                        if rate.sprinting() { "-".to_owned() } else { format!("{:.1}", rate.millis_per_tick()) };
                    let end = format!(" ms{open}");
                    out.fact(Kind::Misc, "Server", &["Integrated", " @ ", &took, "/", &target, &end, status, close]);
                } else {
                    // `ServerboundCustomPayload`'s brand.
                    out.fact(Kind::Misc, "Server", &["", "\"", "voxelcraft", &format!("\"{open}"), status, close]);
                }
            }
            "player_position" => {
                let [x, y, z] = [fixed(pos.x, 3), fixed(pos.y, 5), fixed(pos.z, 3)];
                out.fact(Kind::Position, "XYZ", &[&x, " / ", &y, " / ", &z]);
                let [x, y, z] = feet.to_array().map(|v| v.to_string());
                out.fact(Kind::Position, "Block", &[&x, " ", &y, " ", &z]);
                let c: IVec3 = feet >> 4;
                let [cx, cy, cz] = c.to_array().map(|v| v.to_string());
                let (lx, lz) = (n((c.x & 31).into()), n((c.z & 31).into()));
                let region = format!("r.{}.{}.mca", c.x >> 5, c.z >> 5);
                out.fact(
                    Kind::Position,
                    "Chunk",
                    &[&cx, " ", &cy, " ", &cz, " [", &lx, " ", &lz, " in ", &region, "]"],
                );
                let (yaw, pitch) = voxelcraft::agent::command::java_rotation(player.yaw, player.pitch);
                let (way, towards) = facing(yaw);
                let (yaw, pitch) = (fixed(yaw, 1), fixed(pitch, 1));
                out.fact(Kind::Position, "Facing", &[way, " (", towards, ") (", &yaw, " / ", &pitch, ")"]);
                out.fact(Kind::Position, "Dimension", &[commands::parse::dimension_id(self.dimension)]);
                if host && !world.forced.is_empty() {
                    out.fact(Kind::Position, "Forced Chunks", &[&world.forced.len().to_string()]);
                }
            }
            "player_section_position" => {
                let l = feet & 15;
                let value = format!("{:02} {:02} {:02}", l.x, l.y, l.z);
                out.fact(Kind::Position, "Section-Relative", &[&value]);
            }
            "biome" => {
                let name = world.biome_name_at(feet);
                let id = if name.contains(':') { name.to_owned() } else { format!("minecraft:{name}") };
                out.fact(Kind::Position, "Biome", &[&id]);
            }
            "player_speed" => {
                let speed = fixed(player.vel.length() / 20.0, 3);
                out.fact(Kind::Position, "Speed", &[&speed, " blocks/tick"]);
            }
            "light_levels" => {
                let block = world.block_light(feet);
                let sky = world.sky_light(feet).unwrap_or(0);
                let raw = block.max(sky).to_string();
                out.fact(Kind::Misc, "Light", &[&raw, " (", &sky.to_string(), " sky, ", &block.to_string(), " block)"]);
            }
            "local_difficulty" if host => {
                let local = self.mobs.entities.local_difficulty_at(pos);
                let special = crate::simulation::difficulty::special_multiplier(local);
                let (local, special) = (fixed(local.into(), 2), fixed(special.into(), 2));
                out.fact(Kind::Misc, "Local Difficulty", &[&local, " // ", &special]);
            }
            "day_count" => out.fact(Kind::Misc, "Day", &[&self.day_count.to_string()]),
            "heightmap" => {
                let top = |v: Option<i32>| v.map_or(world.min_y(), |y| y + 1).to_string();
                out.fact(Kind::Heightmap, "Surface", &[&top(world.world_surface_height(feet.x, feet.z))]);
                out.fact(Kind::Heightmap, "Motion", &[&top(world.weather_surface(feet.x, feet.z))]);
            }
            "looking_at_block_state" | "looking_at_block_tags" | "looking_at_fluid_state" | "looking_at_fluid_tags" => {
                self.looked_at(entry.name(), kept, out);
            }
            "looking_at_entity" | "looking_at_entity_tags" => self.looked_at_entity(entry.name(), kept, out),
            "memory" => {
                let mib = |bytes: u64| format!("{}MiB", bytes / (1024 * 1024));
                let memory = kept.memory.get_or_insert_with(|| Memory::read(self));
                if let Some(kib) = memory.resident {
                    out.fact(Kind::Memory, "Used", &[&mib(kib * 1024)]);
                }
                if let Some((used, reserved)) = memory.gpu {
                    out.fact(Kind::Memory, "Graphics", &[&mib(used), "/", &mib(reserved.max(used))]);
                }
                let s = self.renderer.get().map(|r| r.stats).unwrap_or_default();
                out.fact(Kind::Memory, "Chunk Meshes", &[&mib(s.gpu_used_bytes), "/", &mib(s.gpu_bytes)]);
            }
            "system_specs" => self.system_facts(out),
            "simple_performance_impactors" => {
                let s = &self.settings;
                let clouds = if s.clouds == voxelcraft::atmosphere::Clouds::Off { "Off" } else { s.clouds.caption() };
                out.fact(Kind::Performance, "Clouds", &[clouds]);
                out.fact(Kind::Performance, "Biome Blend", &[&s.biome_blend.to_string()]);
                out.fact(Kind::Performance, "Render Distance", &[&s.render_distance.to_string()]);
                out.fact(
                    Kind::Performance,
                    "Multi-draw",
                    &[if self.renderer.get().is_some_and(|r| r.multi_draw()) { "On" } else { "Off" }],
                );
            }
            "chunk_source_stats" => {
                let loaded = world.loaded_chunks().to_string();
                out.fact(Kind::Performance, "Client Chunks", &[&loaded, " loaded"]);
                let e = &self.mobs.entities;
                let count = e.debug_entity_counts().1.to_string();
                out.fact(Kind::Performance, "Client Entities", &[&count, ""]);
                if host {
                    let (stored, chunks) = (e.stored_entities().to_string(), e.stored_chunks().to_string());
                    out.fact(Kind::Performance, "Stored Entities", &[&stored, " in ", &chunks, " chunks"]);
                    let falling = world.falling_blocks().len().to_string();
                    let kept = world.stored_falling_blocks().to_string();
                    out.fact(Kind::Performance, "Falling Blocks", &[&falling, " (+", &kept, " stored)"]);
                }
            }
            "particle_render_stats" => {
                out.fact(Kind::Performance, "Particles", &[&self.particles.pool.iter().count().to_string()]);
            }
            "entity_render_stats" => {
                let e = &self.mobs.entities;
                let (drawn, all) = e.debug_entity_counts();
                let (drawn, all) = (drawn.to_string(), all.to_string());
                out.fact(Kind::Misc, "Entities", &[&drawn, " / ", &all]);
                let distance = self.settings.simulation_distance.to_string();
                out.fact(Kind::Misc, "Simulation Distance", &[&distance]);
            }
            "chunk_render_stats" => self.chunk_facts(out),
            "entity_spawn_counts" if host => self.spawn_facts(out),
            "post_effects" => {
                if let Some(effect) = self.spectator_effect() {
                    out.fact(Kind::Misc, "Post Effects", &[effect.id()]);
                }
            }
            "player_state" => self.player_state(out),
            "world_state" => {
                let weather = match () {
                    () if self.weather.raining && self.weather.thundering => "thunder",
                    () if self.weather.raining => "rain",
                    () => "clear",
                };
                if host {
                    let left = format!(" ({:.0} s left)", self.weather.timer);
                    out.fact(Kind::Misc, "Weather", &[weather, &left]);
                } else {
                    out.fact(Kind::Misc, "Weather", &[weather]);
                }
                let hours = (self.day_time * 24.0 + 6.0) % 24.0;
                out.fact(Kind::Misc, "Time", &[&format!("{:02}:{:02}", hours as u32, (hours.fract() * 60.0) as u32)]);
                let (active, took) = (world.active_fluids().to_string(), format!("{:.2} ms", world.fluid_tick_ms()));
                out.fact(Kind::Misc, "Fluids", &[&active, " active, ", &took]);
                out.fact(Kind::Misc, "Seed", &[&world.generator.seed.to_string()]);
            }
            _ => {}
        }
    }

    /// `DebugEntryFps`, with the CPU's time for a frame as well.
    fn fps_line(&self) -> String {
        let limit = match self.settings.max_fps {
            n if n >= crate::app::settings::MAX_FPS.1 => "inf".to_owned(),
            n => n.to_string(),
        };
        let mode = match self.renderer.get().map(|r| r.present_modes().1) {
            Some(wgpu::PresentMode::Immediate) => " (immediate)",
            Some(wgpu::PresentMode::Mailbox) => " (mailbox)",
            Some(wgpu::PresentMode::Fifo) => " (fifo)",
            Some(wgpu::PresentMode::FifoRelaxed) => " (fifo relaxed)",
            _ => "",
        };
        format!("{:.0} fps T: {limit}{mode}, {:.2} ms CPU", self.fps, self.cpu_ms)
    }

    fn system_facts(&self, out: &mut Facts) {
        let kind = Kind::SystemSpecs;
        out.fact(kind, "CPU", &[processor()]);
        let Some(r) = self.renderer.get() else { return };
        let size = r.window.inner_size();
        let (w, h) = (size.width.to_string(), size.height.to_string());
        let density = format!("{:.2}", r.window.scale_factor());
        out.fact(kind, "Window", &[&w, "x", &h, " (", &density, "x pixel density)"]);
        let [device, driver] = r.device_lines();
        out.line(kind, device.clone());
        if !driver.is_empty() {
            out.line(kind, driver.clone());
        }
    }

    /// `LevelExtractor.sectionStatistics`, and the older screen's lines on
    /// how the terrain is drawn.
    fn chunk_facts(&self, out: &mut Facts) {
        let kind = Kind::ChunkRendering;
        let s = self.renderer.get().map(|r| r.stats).unwrap_or_default();
        let world = &self.world;
        out.fact(kind, "Chunk Sections", &[&s.visible.to_string(), " / ", &s.meshes.to_string()]);
        out.fact(kind, "View Distance", &[&self.settings.render_distance.to_string()]);
        out.fact(kind, "Queued", &[&world.pending_jobs().to_string()]);
        out.fact(kind, "Workers", &[&world.worker_threads().to_string()]);
        let quads = format!("{:.2}M", s.quads as f64 / 1e6);
        out.fact(
            kind,
            "Draws",
            &[&s.draw_calls.to_string(), " in ", &s.passes.to_string(), " passes, ", &quads, " quads"],
        );
        let terrain = s.coverage[0];
        let blocks = format!("{:.0}/{:.0}", terrain.resident, terrain.requested);
        let (complete, columns) = (terrain.complete.to_string(), terrain.columns.to_string());
        out.fact(kind, "Columns", &[&complete, " / ", &columns, " over ", &blocks, " blocks"]);
        let kib = format!("{:.1}", (s.buffer_uploads + s.texture_uploads) as f64 / 1024.0);
        out.fact(kind, "Uploads", &[&kib, " KiB"]);
        out.fact(kind, "Discarded Meshes", &[&world.mesh_stats().discarded.to_string()]);
    }

    /// `DebugEntrySpawnCounts`: the mobs each category's cap counts, for
    /// the players in this level.
    fn spawn_facts(&self, out: &mut Facts) {
        let kind = Kind::SpawnCounts;
        let players: Vec<DVec3> = std::iter::once(&self.session)
            .chain(self.agents.players.values().filter(|b| b.active).map(|b| &b.agent.session))
            .filter(|s| s.mode != voxelcraft::rules::GameMode::Spectator && !s.vitals.is_dead())
            .map(|s| s.player.pos)
            .collect();
        let loaded = |c: glam::IVec2| self.world.has_world_surface(c.x * 16 + 8, c.y * 16 + 8);
        let state = voxelcraft::entity::category::SpawnState::new(&players, &self.mobs.entities.mobs, loaded);
        out.fact(kind, "Chunks", &[&state.chunk_count.to_string()]);
        for category in MobCategory::SPAWNING {
            out.fact(kind, category_name(category), &[&state.count(category).to_string()]);
        }
    }

    fn player_state(&self, out: &mut Facts) {
        let s = &self.session;
        out.fact(Kind::Misc, "Game Mode", &[s.mode.name()]);
        let health = format!("{:.1}", s.vitals.health);
        out.fact(Kind::Misc, "Health", &[&health, " / ", &MAX_HEALTH.to_string()]);
        out.fact(Kind::Misc, "Air", &[&format!("{:.1}", s.vitals.air), " / ", &MAX_AIR.to_string()]);
        let moving = match () {
            () if s.player.flying => "flying",
            () if s.player.in_water => "in water",
            () if s.player.on_ground => "on ground",
            () => "in the air",
        };
        out.fact(Kind::Misc, "Movement", &[moving]);
        out.fact(Kind::Misc, "Tick", &[&self.clock.ticks().to_string()]);
    }

    /// `DebugEntryLookingAt`: the block, or the fluid, up to 20 blocks away.
    fn looked_at(&self, entry: &str, kept: &mut Kept, out: &mut Facts) {
        let (eye, dir) = (self.session.player.eye(), self.session.player.forward().as_dvec3());
        let fluid = entry.contains("fluid");
        let hit = match fluid {
            true => self.world.raycast_fluids(eye, dir, RANGE),
            false if self.session.holds_light(self.body.actions.selected) => self.world.raycast_light(eye, dir, RANGE),
            false => self.world.raycast_hit(eye, dir, RANGE),
        };
        let Some((at, block)) = hit.and_then(|h| Some((h.cell, self.world.get_block(h.cell)?))) else { return };
        let kind = if fluid { Kind::LookingAtFluid } else { Kind::LookingAtBlock };
        let state = fluid.then(|| fluid_state(block));
        if entry.ends_with("tags") {
            let lines = match &state {
                Some((id, _)) => {
                    let name = id.trim_start_matches("minecraft:").trim_start_matches("flowing_");
                    tag_lines("fluid", |tag| commands::tags::tagged("fluid", tag, name))
                }
                None => {
                    if kept.block_tags.as_ref().is_none_or(|(b, _)| *b != block) {
                        kept.block_tags =
                            Some((block, tag_lines("block", |tag| commands::tags::block_tagged(tag, block))));
                    }
                    kept.block_tags.as_ref().map(|(_, lines)| lines.clone()).unwrap_or_default()
                }
            };
            out.group(kind).lines.extend(lines);
            return;
        }
        coordinates(out, kind, at);
        let (id, properties) = match state {
            Some((id, properties)) => (id.to_owned(), properties),
            None => {
                let beside = |d: IVec3| self.world.get_block(at + d).unwrap_or(Block::AIR);
                (block_id(block), commands::blocks::properties_at(block, &beside))
            }
        };
        out.fact(kind, "Type", &[&id]);
        for (name, value) in properties {
            let color = match value.as_str() {
                "true" => TRUE,
                "false" => FALSE,
                _ => WHITE,
            };
            out.runs(kind, name, vec![(value, color)]);
        }
    }

    /// `DebugEntryLookingAtEntity` and `DebugEntryLookingAtEntityTags`.
    fn looked_at_entity(&self, entry: &str, kept: &mut Kept, out: &mut Facts) {
        let Some((id, pos)) = self.crosshair_entity() else { return };
        let kind = Kind::LookingAtEntity;
        if entry.ends_with("tags") {
            if kept.entity_tags.as_ref().is_none_or(|(kept, _)| *kept != id) {
                let name = id.trim_start_matches("minecraft:");
                let lines = tag_lines("entity_type", |tag| commands::tags::tagged("entity_type", tag, name));
                kept.entity_tags = Some((id, lines));
            }
            out.group(kind).lines.extend(kept.entity_tags.iter().flat_map(|(_, lines)| lines.iter().cloned()));
            return;
        }
        let [x, y, z] = pos.to_array().map(|v| fixed(v, 2));
        out.fact(kind, "Coordinates", &[&x, ", ", &y, ", ", &z]);
        out.fact(kind, "Type", &[&id]);
    }
}

/// Java's `%.<places>f`: the shortest decimal that means `v`, rounded half
/// up. Rust rounds what the bits hold, and a half to even, so it turns the
/// 64.125 of two layers of snow into 64.12, a place inside them. A level
/// look, which is a negative zero here, is 0.
pub(super) fn fixed(v: f64, places: usize) -> String {
    let v = v + 0.0;
    let text = v.to_string();
    let Some((whole, part)) = text.split_once('.').filter(|(_, part)| part.len() > places) else {
        return format!("{v:.places$}");
    };
    let up = part.as_bytes()[places] >= b'5';
    let mut digits = format!("{}{}", whole.trim_start_matches('-'), &part[..places]).into_bytes();
    if up {
        let last = digits.iter().rposition(|&d| d != b'9');
        let nines = last.map_or(0, |i| i + 1);
        digits[nines..].fill(b'0');
        match last {
            Some(i) => digits[i] += 1,
            None => digits.insert(0, b'1'),
        }
    }
    let point = digits.len() - places;
    let mut out = if v.is_sign_negative() { String::from("-") } else { String::new() };
    for (i, d) in digits.into_iter().enumerate() {
        if i == point {
            out.push('.');
        }
        out.push(char::from(d));
    }
    out
}

fn coordinates(out: &mut Facts, kind: Kind, at: IVec3) {
    let [x, y, z] = at.to_array().map(|v| v.to_string());
    out.fact(kind, "Coordinates", &[&x, ", ", &y, ", ", &z]);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `String.format(Locale.ROOT, "%.2f", v)` and its like print,
    /// taken from JDK 25.
    #[test]
    fn numbers_are_rounded_as_java_rounds_them() {
        for (v, two, three) in [
            (64.125, "64.13", "64.125"),
            (64.0625, "64.06", "64.063"),
            (-3.5, "-3.50", "-3.500"),
            (1.005, "1.01", "1.005"),
            (-0.125, "-0.13", "-0.125"),
            (2.675, "2.68", "2.675"),
            (0.0005, "0.00", "0.001"),
            (1e-9, "0.00", "0.000"),
            (-1e-9, "-0.00", "-0.000"),
            (1e10, "10000000000.00", "10000000000.000"),
        ] {
            assert_eq!((fixed(v, 2).as_str(), fixed(v, 3).as_str()), (two, three), "{v}");
        }
        assert_eq!(
            [fixed(10.0625, 1), fixed(0.25, 1), fixed(99.995, 2), fixed(9.96, 1)],
            ["10.1", "0.3", "100.00", "10.0"]
        );
        // A level look.
        assert_eq!(fixed(-0.0, 1), "0.0");
    }
}
