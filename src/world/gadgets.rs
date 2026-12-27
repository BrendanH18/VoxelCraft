//! Note blocks (1507..=1556) and tripwire (hooks 1557..=1572, string 1573..=1580).
//!
//! A note block stores pitch 0..=24 and whether it is powered. The instrument
//! comes from a head on top or the block below. Tripwire string is placed by the
//! string item; hooks span up to 40 intervening string blocks.

use glam::{DVec3, IVec3, Vec3};

use super::World;
use super::block::{Block, Facing, RenderKind};
use super::vibration::{EventSource, GameEvent};
use crate::particles::{Burst, Kind, Request};

pub const NOTE: Block = Block(1507);
pub const HOOK: Block = Block(1557);
pub const TRIPWIRE: Block = Block(1573);
/// Instrument substrates missing from the earlier block registry.
/// The axis-aware bone block of the Nether biomes, 1631..=1633.
pub const BONE_BLOCK: Block = super::nether_biome_blocks::BONE_BLOCK;
/// v0.4.0's bone block, before it gained an axis. Saves load it as the
/// upright one (`storage::decode`).
pub const LEGACY_BONE_BLOCK: Block = Block(1581);
pub const PACKED_ICE: Block = Block(1582);
const NOTE_FIRST: u16 = 1507;
const NOTE_LAST: u16 = 1556;
const HOOK_FIRST: u16 = 1557;
const HOOK_LAST: u16 = 1572;
const WIRE_FIRST: u16 = 1573;
const WIRE_LAST: u16 = 1580;
pub const NOTE_TEXTURE: u16 = 1151;
pub const HOOK_TEXTURE: u16 = 1152;
pub const WIRE_TEXTURE: u16 = 1153;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Instrument {
    Harp,
    Bass,
    Snare,
    Hat,
    BassDrum,
    Bell,
    Flute,
    Chime,
    Guitar,
    Xylophone,
    IronXylophone,
    CowBell,
    Didgeridoo,
    Bit,
    Banjo,
    Pling,
    /// v0.16 Track C (appended): the mob-head instruments
    /// (`NoteBlockInstrument`'s `MOB_HEAD` entries, in Java's order). They
    /// play their mob's sound at pitch 1, never a tuned note.
    Zombie,
    Skeleton,
    Creeper,
    Dragon,
    WitherSkeleton,
    Piglin,
    /// Copper, in oxidation order. Append after the existing head events.
    Trumpet,
    TrumpetExposed,
    TrumpetWeathered,
    TrumpetOxidized,
}

impl Instrument {
    /// Original sixteen voices, also used by the jukebox. Their notes and
    /// disc sounds each occupy a contiguous range in the sound bank.
    pub const ALL: [Self; 16] = [
        Self::Harp,
        Self::Bass,
        Self::Snare,
        Self::Hat,
        Self::BassDrum,
        Self::Bell,
        Self::Flute,
        Self::Chime,
        Self::Guitar,
        Self::Xylophone,
        Self::IronXylophone,
        Self::CowBell,
        Self::Didgeridoo,
        Self::Bit,
        Self::Banjo,
        Self::Pling,
    ];

    pub const TRUMPETS: [Self; 4] =
        [Self::Trumpet, Self::TrumpetExposed, Self::TrumpetWeathered, Self::TrumpetOxidized];

    /// Java 26.4.1 `NoteBlockInstrument.getSerializedName`.
    pub const fn java_name(self) -> &'static str {
        match self {
            Self::Harp => "harp",
            Self::Bass => "bass",
            Self::Snare => "snare",
            Self::Hat => "hat",
            Self::BassDrum => "basedrum",
            Self::Bell => "bell",
            Self::Flute => "flute",
            Self::Chime => "chime",
            Self::Guitar => "guitar",
            Self::Xylophone => "xylophone",
            Self::IronXylophone => "iron_xylophone",
            Self::CowBell => "cow_bell",
            Self::Didgeridoo => "didgeridoo",
            Self::Bit => "bit",
            Self::Banjo => "banjo",
            Self::Pling => "pling",
            Self::Zombie => "zombie",
            Self::Skeleton => "skeleton",
            Self::Creeper => "creeper",
            Self::Dragon => "dragon",
            Self::WitherSkeleton => "wither_skeleton",
            Self::Piglin => "piglin",
            Self::Trumpet => "trumpet",
            Self::TrumpetExposed => "trumpet_exposed",
            Self::TrumpetWeathered => "trumpet_weathered",
            Self::TrumpetOxidized => "trumpet_oxidized",
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Bass,
            2 => Self::Snare,
            3 => Self::Hat,
            4 => Self::BassDrum,
            5 => Self::Bell,
            6 => Self::Flute,
            7 => Self::Chime,
            8 => Self::Guitar,
            9 => Self::Xylophone,
            10 => Self::IronXylophone,
            11 => Self::CowBell,
            12 => Self::Didgeridoo,
            13 => Self::Bit,
            14 => Self::Banjo,
            15 => Self::Pling,
            16 => Self::Zombie,
            17 => Self::Skeleton,
            18 => Self::Creeper,
            19 => Self::Dragon,
            20 => Self::WitherSkeleton,
            21 => Self::Piglin,
            22 => Self::Trumpet,
            23 => Self::TrumpetExposed,
            24 => Self::TrumpetWeathered,
            25 => Self::TrumpetOxidized,
            _ => Self::Harp,
        }
    }
}

pub const fn is_note(b: Block) -> bool {
    b.0 >= NOTE_FIRST && b.0 <= NOTE_LAST
}

pub const fn is_hook(b: Block) -> bool {
    b.0 >= HOOK_FIRST && b.0 <= HOOK_LAST
}

pub const fn is_tripwire(b: Block) -> bool {
    b.0 >= WIRE_FIRST && b.0 <= WIRE_LAST
}

pub const fn participates(b: Block) -> bool {
    is_note(b) || is_hook(b) || is_tripwire(b)
}

pub fn note(pitch: u8, powered: bool) -> Block {
    Block(NOTE_FIRST + pitch.min(24) as u16 + if powered { 25 } else { 0 })
}

pub fn pitch(b: Block) -> Option<u8> {
    is_note(b).then(|| ((b.0 - NOTE_FIRST) % 25) as u8)
}

pub fn note_powered(b: Block) -> bool {
    is_note(b) && b.0 >= NOTE_FIRST + 25
}

pub fn hook(facing: Facing, attached: bool, powered: bool) -> Block {
    Block(HOOK_FIRST + facing as u16 + u16::from(attached) * 4 + u16::from(powered) * 8)
}

/// Java `NoteParticle` colour for a note: three phase-shifted sines of `note / 24`.
pub fn note_color(pitch: u8) -> [f32; 4] {
    let turn = pitch as f32 / 24.0;
    let channel = |shift: f32| ((turn + shift) * std::f32::consts::TAU).sin().mul_add(0.65, 0.35).max(0.0);
    [channel(0.0), channel(0.333_333_34), channel(0.666_666_7), 1.0]
}

/// What a tripwire hook sounds when its line changes (Java `TripWireHookBlock.playSound`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TripSound {
    ClickOn,
    ClickOff,
    Attach,
    Detach,
}

impl TripSound {
    /// The game event `TripWireHookBlock.emitState` posts with this sound.
    pub const fn game_event(self) -> GameEvent {
        match self {
            TripSound::ClickOn => GameEvent::BlockActivate,
            TripSound::ClickOff => GameEvent::BlockDeactivate,
            TripSound::Attach => GameEvent::BlockAttach,
            TripSound::Detach => GameEvent::BlockDetach,
        }
    }

    /// The first change that applies, in Java's order: power edges before attach edges.
    pub fn of_change(attached: bool, powered: bool, was_attached: bool, was_powered: bool) -> Option<Self> {
        if powered && !was_powered {
            Some(Self::ClickOn)
        } else if !powered && was_powered {
            Some(Self::ClickOff)
        } else if attached && !was_attached {
            Some(Self::Attach)
        } else if !attached && was_attached {
            Some(Self::Detach)
        } else {
            None
        }
    }

    /// Playback pitch range at volume 0.4: 0.6, 0.5, 0.7, and `1.2 / (0.9..1.1)` for detaching.
    pub fn pitch(self) -> (f32, f32) {
        match self {
            Self::ClickOn => (0.6, 0.6),
            Self::ClickOff => (0.5, 0.5),
            Self::Attach => (0.7, 0.7),
            Self::Detach => (1.2 / 1.1, 1.2 / 0.9),
        }
    }
}

pub fn hook_state(b: Block) -> Option<(Facing, bool, bool)> {
    if !is_hook(b) {
        return None;
    }
    let i = b.0 - HOOK_FIRST;
    Some((Facing::ALL[(i % 4) as usize], i % 8 >= 4, i >= 8))
}

pub fn tripwire(powered: bool, attached: bool, disarmed: bool) -> Block {
    Block(WIRE_FIRST + u16::from(powered) + u16::from(attached) * 2 + u16::from(disarmed) * 4)
}

pub fn wire_state(b: Block) -> Option<(bool, bool, bool)> {
    is_tripwire(b).then(|| {
        let i = b.0 - WIRE_FIRST;
        (i % 2 == 1, i % 4 >= 2, i >= 4)
    })
}

pub fn base(b: Block) -> Option<Block> {
    if is_note(b) {
        Some(NOTE)
    } else if is_hook(b) {
        Some(HOOK)
    } else if is_tripwire(b) {
        Some(TRIPWIRE)
    } else if b == LEGACY_BONE_BLOCK {
        Some(BONE_BLOCK)
    } else {
        None
    }
}

pub fn palette_ids() -> impl Iterator<Item = u16> {
    [NOTE_FIRST, HOOK_FIRST, PACKED_ICE.0].into_iter()
}

pub const fn registry(id: u16) -> Option<(&'static str, RenderKind, [u16; 6])> {
    use RenderKind::*;
    if is_note(Block(id)) {
        return Some(("note block", Opaque, [NOTE_TEXTURE; 6]));
    }
    if is_hook(Block(id)) {
        return Some(("tripwire hook", Shaped, [HOOK_TEXTURE; 6]));
    }
    if is_tripwire(Block(id)) {
        return Some(("tripwire", Shaped, [WIRE_TEXTURE; 6]));
    }
    if id == LEGACY_BONE_BLOCK.0 {
        use super::block::tex::{BONE_BLOCK_SIDE as SIDE, BONE_BLOCK_TOP as TOP};
        return Some(("legacy bone block", Opaque, [SIDE, SIDE, TOP, TOP, SIDE, SIDE]));
    }
    if id == PACKED_ICE.0 {
        return Some(("packed ice", Opaque, [super::block::tex::ICE; 6]));
    }
    None
}

/// Java 26.4.1 `NoteBlock.setInstrument` uses the exact block's registered
/// instrument, even for stairs, walls and slabs. Only tunable voices work
/// below the note block. A head below it therefore plays the default harp.
pub fn instrument(below: Block) -> Instrument {
    use super::block::STATE_CAPACITY;
    use crate::commands::blocks::state_java_id;
    static BY_STATE: std::sync::LazyLock<Box<[Instrument]>> = std::sync::LazyLock::new(|| {
        crate::mods::content::seal();
        let mut by_id = rustc_hash::FxHashMap::default();
        for row in include_str!(concat!(env!("OUT_DIR"), "/note_instruments.txt")).lines() {
            let (name, ids) = row.split_once(' ').unwrap();
            let mut tunable = Instrument::ALL.into_iter().chain(Instrument::TRUMPETS);
            let voice = tunable.find(|i| i.java_name() == name).expect("registered tunable instrument");
            by_id.extend(ids.split_whitespace().map(|id| (id, voice)));
        }
        (0..STATE_CAPACITY as u16)
            .map(|id| {
                let b = Block(id);
                match state_java_id(b) {
                    Some(name) => by_id.get(name).copied().unwrap_or(Instrument::Harp),
                    // Keep the original sound of VoxelCraft-only smooth stone stairs.
                    None if b.stairs_base() == Some(Block::SMOOTH_STONE) => Instrument::BassDrum,
                    None => Instrument::Harp,
                }
            })
            .collect()
    });
    BY_STATE[usize::from(below.0)]
}

/// Semitone pitch around note 12, matching Java's `2^((note-12)/12)`.
pub fn pitch_hz(note: u8) -> f32 {
    2.0f32.powf((note.min(24) as f32 - 12.0) / 12.0)
}

pub fn placed_hook(normal: IVec3, look: Vec3) -> Block {
    let facing = Facing::from_offset(normal).unwrap_or_else(|| Facing::toward(look));
    hook(facing, false, false)
}

impl World {
    pub fn strike_note(&mut self, p: IVec3) -> bool {
        self.strike_note_by(p, EventSource::NONE)
    }

    /// `NoteBlock.attack`: the player who struck it is the event's source.
    pub fn strike_note_by(&mut self, p: IVec3, source: EventSource) -> bool {
        let Some(pitch) = self.get_block(p).and_then(pitch) else {
            return false;
        };
        self.play_note(p, pitch, source);
        true
    }

    #[cfg(test)]
    pub(super) fn cycle_note(&mut self, p: IVec3, b: Block) {
        self.cycle_note_by(p, b, EventSource::NONE);
    }

    /// `NoteBlock.useWithoutItem`: tune up and play for `source`.
    pub(super) fn cycle_note_by(&mut self, p: IVec3, b: Block, source: EventSource) {
        let Some(pitch) = pitch(b) else { return };
        let next = (pitch + 1) % 25;
        self.edit(p, note(next, note_powered(b)), false);
        self.play_note(p, next, source);
    }

    pub(super) fn note_neighbour(&mut self, p: IVec3, b: Block) {
        let powered = self.redstone_power(p) > 0;
        let was = note_powered(b);
        let pitch = pitch(b).unwrap_or(0);
        if powered != was {
            self.edit(p, note(pitch, powered), false);
            if powered {
                self.play_note(p, pitch, EventSource::NONE);
            }
        }
    }

    fn play_note(&mut self, p: IVec3, pitch: u8, source: EventSource) {
        let below = self.get_block(p - IVec3::Y).unwrap_or(Block::AIR);
        let above = self.get_block(p + IVec3::Y).unwrap_or(Block::AIR);
        // `NoteBlock.setInstrument`: a head above sets the instrument and,
        // working above the block, lets it play (`worksAboveNoteBlock`).
        let head = super::skulls::note_instrument(above);
        if head.is_none() && above != Block::AIR {
            return;
        }
        if let Some(head) = head {
            // `triggerEvent`: a mob head plays its mob at pitch 1 with no
            // note particle; a player head (`CUSTOM_HEAD`) plays its
            // `note_block_sound` (v1.1 Track 5), or nothing without one.
            // Both still notify listeners.
            if let Some(i) = head {
                self.notes.push((p, 12, i as u8));
            } else if let Some(sound) = self.head_note_block_sound(p + IVec3::Y)
                && self.custom_notes.len() < 64
            {
                self.custom_notes.push((p, sound));
            }
            self.allay_notes.push(p);
            self.emit_block_event(p, GameEvent::NoteBlockPlay, source, None);
            return;
        }
        let instrument = instrument(below) as u8;
        self.notes.push((p, pitch, instrument));
        self.allay_notes.push(p);
        // `NoteBlock.playNote(source, ...)`: the player who tuned or struck
        // it, none for redstone.
        self.emit_block_event(p, GameEvent::NoteBlockPlay, source, None);
        // Java `NoteBlock.triggerEvent`: a note particle 1.2 blocks up, tinted by `note / 24`.
        let mut burst = Burst::new(Kind::Note, p.as_dvec3() + DVec3::new(0.5, 1.2, 0.5), 1);
        burst.color = Some(note_color(pitch));
        self.particles.push(Request::Burst(burst));
    }

    /// `TripWireHookBlock.calculateState`: the hook at `p` (in `state`,
    /// which may no longer be in the world) scans up to 41 cells ahead for
    /// string and a hook facing back. `wire_source` is the distance of a
    /// string cell whose state is `wire_source_state` (a string that just
    /// changed, or was broken: `TripWireBlock.updateSource`), which also
    /// schedules this hook's recheck in 10 ticks. Java 26.3, transcribed.
    pub(super) fn calculate_hook_state(
        &mut self,
        p: IVec3,
        state: Block,
        being_destroyed: bool,
        can_update: bool,
        wire_source: i32,
        wire_source_state: Option<Block>,
    ) {
        use super::redstone_order::flags::UPDATE_ALL;
        let Some((facing, was_attached, was_powered)) = hook_state(state) else { return };
        let mut attached = !being_destroyed;
        let mut powered = false;
        let mut receiver = 0;
        let mut wire_states = [None; 42];
        for i in 1..42 {
            let q = p + facing.offset() * i;
            // Java's `getBlockState` loads the chunk; an unloaded cell is
            // no string here.
            let mut wire = self.get_block(q).unwrap_or(Block::AIR);
            if let Some((other, _, _)) = hook_state(wire) {
                if other == facing.opposite() {
                    receiver = i;
                }
                break;
            }
            if !is_tripwire(wire) && i != wire_source {
                wire_states[i as usize] = None;
                attached = false;
            } else {
                if i == wire_source {
                    wire = wire_source_state.unwrap_or(wire);
                }
                let (wire_powered, _, disarmed) = wire_state(wire).unwrap_or((false, false, false));
                powered |= !disarmed && wire_powered;
                wire_states[i as usize] = Some(wire);
                if i == wire_source {
                    self.schedule_redstone(p, 10, 0);
                    attached &= !disarmed;
                }
            }
        }
        attached &= receiver > 1;
        powered &= attached;
        if receiver > 0 {
            let q = p + facing.offset() * receiver;
            let opposite = facing.opposite();
            self.set_block_flags(q, hook(opposite, attached, powered), UPDATE_ALL);
            self.notify_hook_neighbours(q, opposite);
            if !self.get_block(p).is_some_and(is_hook) {
                // `onRemoved(newState, …)`: `newState` is the default
                // state's facing (north) with the new attachment and power.
                self.hook_removed(hook(Facing::North, attached, powered), p);
                return;
            }
            self.emit_hook_state(q, attached, powered, was_attached, was_powered);
        }
        self.emit_hook_state(p, attached, powered, was_attached, was_powered);
        if !being_destroyed {
            self.set_block_flags(p, hook(facing, attached, powered), UPDATE_ALL);
            if can_update {
                self.notify_hook_neighbours(p, facing);
            }
        }
        if was_attached != attached {
            for i in 1..receiver {
                let q = p + facing.offset() * i;
                let Some(wire) = wire_states[i as usize] else { continue };
                if self.get_block(q).is_some_and(|b| is_tripwire(b) || is_hook(b))
                    && let Some((on, _, disarmed)) = wire_state(wire)
                {
                    self.set_block_flags(q, tripwire(on, attached, disarmed), UPDATE_ALL);
                }
            }
        }
    }

    /// `TripWireHookBlock.emitState`: the first change that applies plays
    /// its sound and posts its game event, from no source.
    fn emit_hook_state(&mut self, p: IVec3, attached: bool, powered: bool, was_attached: bool, was_powered: bool) {
        if let Some(sound) = TripSound::of_change(attached, powered, was_attached, was_powered) {
            self.trip_sounds.push((p, sound));
            self.emit_block_event(p, sound.game_event(), EventSource::NONE, None);
        }
    }

    /// `TripWireHookBlock.notifyNeighbors`: around the hook, then around
    /// the block it hangs on.
    fn notify_hook_neighbours(&mut self, p: IVec3, facing: Facing) {
        self.update_neighbors_at(p);
        self.update_neighbors_at(p - facing.offset());
    }

    /// `TripWireHookBlock.onRemoved`.
    fn hook_removed(&mut self, state: Block, p: IVec3) {
        let Some((facing, attached, powered)) = hook_state(state) else { return };
        if attached || powered {
            self.calculate_hook_state(p, state, true, false, -1, None);
        }
        if powered {
            self.notify_hook_neighbours(p, facing);
        }
    }

    /// `TripWireHookBlock.affectNeighborsAfterRemoval` and
    /// `TripWireBlock.affectNeighborsAfterRemoval` (not moved by a piston):
    /// a removed hook recalculates its line; a removed string updates its
    /// hooks as a powered string, so an armed one pulses them.
    pub(super) fn tripwire_removed(&mut self, p: IVec3, old: Block, moved: bool) {
        if moved {
            return;
        }
        if is_hook(old) {
            self.hook_removed(old, p);
        } else if let Some((_, attached, disarmed)) = wire_state(old) {
            self.update_tripwire_source(p, tripwire(true, attached, disarmed));
        }
    }

    /// `TripWireBlock.onPlace` for a new string, and `TripWireHookBlock
    /// .setPlacedBy` for a hook a player places.
    pub(super) fn tripwire_placed(&mut self, p: IVec3, new: Block) {
        if is_tripwire(new) {
            self.update_tripwire_source(p, new);
        } else if is_hook(new) {
            self.calculate_hook_state(p, new, false, false, -1, None);
        }
    }

    /// `TripWireBlock.updateSource`: the hooks south and west of the string
    /// (each recalculates its far end too) hear `state` at their distance.
    fn update_tripwire_source(&mut self, p: IVec3, state: Block) {
        for direction in [Facing::South, Facing::West] {
            for i in 1..42 {
                let q = p + direction.offset() * i;
                let b = self.get_block(q).unwrap_or(Block::AIR);
                if let Some((facing, _, _)) = hook_state(b) {
                    if facing == direction.opposite() {
                        self.calculate_hook_state(q, b, false, true, i, Some(state));
                    }
                    break;
                }
                if !is_tripwire(b) {
                    break;
                }
            }
        }
    }

    /// `TripWireBlock.entityInside` for the strings entities touch this
    /// tick (`World::redstone_contacts`): an unpowered string with no
    /// tick scheduled checks.
    pub(super) fn refresh_tripwires(&mut self) {
        let touched: Vec<IVec3> = self
            .redstone
            .contacts
            .iter()
            .filter(|(p, c)| c.all > 0 && self.get_block(**p).is_some_and(is_tripwire))
            .map(|(&p, _)| p)
            .collect();
        for p in touched {
            if self.get_block(p).and_then(wire_state).is_some_and(|(on, _, _)| !on) && !self.redstone_tick_scheduled(p)
            {
                self.tripwire_check_pressed(p, true);
            }
        }
    }

    /// `TripWireBlock.tick`: a powered string checks for entities.
    pub(super) fn tripwire_tick(&mut self, p: IVec3) {
        if self.get_block(p).and_then(wire_state).is_some_and(|(on, _, _)| on) {
            let occupied = self.redstone.contacts.get(&p).is_some_and(|c| c.all > 0);
            self.tripwire_check_pressed(p, occupied);
        }
    }

    /// `TripWireBlock.checkPressed`.
    fn tripwire_check_pressed(&mut self, p: IVec3, pressed: bool) {
        let Some((was, attached, disarmed)) = self.get_block(p).and_then(wire_state) else { return };
        if pressed != was {
            let state = tripwire(pressed, attached, disarmed);
            self.set_block_flags(p, state, super::redstone_order::flags::UPDATE_ALL);
            self.update_tripwire_source(p, state);
        }
        if pressed {
            self.schedule_redstone(p, 10, 0);
        } else if was {
            self.schedule_redstone(p, 1, 0);
        }
    }

    /// `TripWireHookBlock.tick`.
    pub(super) fn hook_tick(&mut self, p: IVec3) {
        if let Some(b) = self.get_block(p).filter(|&b| is_hook(b)) {
            self.calculate_hook_state(p, b, false, true, -1, None);
        }
    }

    /// `TripWireBlock.playerWillDestroy` with shears: `setBlock(disarmed,
    /// 260)`, no neighbour updates. String still drops normally.
    pub fn disarm_tripwire(&mut self, p: IVec3) -> bool {
        let Some((on, attached, disarmed)) = self.get_block(p).and_then(wire_state) else { return false };
        if disarmed {
            return false;
        }
        self.set_block_flags(p, tripwire(on, attached, true), 0);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::ChunkData;
    use crate::world::terrain::Generator;
    use std::sync::Arc;

    fn world() -> World {
        let mut w = World::new_headless(Arc::new(Generator::new(5)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        w
    }

    #[test]
    fn use_cycles_twenty_five_pitches_and_the_block_below_picks_the_instrument() {
        let mut w = world();
        let p = IVec3::new(4, 140, 4);
        w.set_block(p - IVec3::Y, Block::WOOL);
        w.set_block(p, NOTE);
        assert_eq!(instrument(Block::WOOL), Instrument::Guitar);
        assert!((pitch_hz(12) - 1.0).abs() < 1e-5);
        for i in 1..=25 {
            w.cycle_note(p, w.get_block(p).unwrap());
            assert_eq!(pitch(w.get_block(p).unwrap()), Some(i % 25));
        }
        assert_eq!(pitch(w.get_block(p).unwrap()), Some(0));
        assert_eq!(w.notes.len(), 25);
    }

    #[test]
    fn redstone_plays_a_note_once_per_rising_edge() {
        let mut w = world();
        let p = IVec3::new(4, 140, 4);
        w.set_block(p - IVec3::Y, Block::STONE);
        w.set_block(p, NOTE);
        w.set_block(p + IVec3::X, crate::world::redstone_blocks::REDSTONE_BLOCK);
        w.tick_redstone();
        assert!(note_powered(w.get_block(p).unwrap()));
        assert_eq!(w.notes.len(), 1);
        w.notes.clear();
        w.tick_redstone();
        assert!(w.notes.is_empty(), "holding power does not replay");
    }

    #[test]
    fn tripwire_hooks_click_and_attach_like_java() {
        use TripSound::*;
        // `TripWireHookBlock.playSound`: power edges win over attach edges.
        assert_eq!(TripSound::of_change(true, true, true, false), Some(ClickOn));
        assert_eq!(TripSound::of_change(true, false, true, true), Some(ClickOff));
        assert_eq!(TripSound::of_change(true, false, false, false), Some(Attach));
        assert_eq!(TripSound::of_change(false, false, true, false), Some(Detach));
        assert_eq!(TripSound::of_change(false, true, false, true), None);
        assert_eq!(TripSound::of_change(true, true, true, true), None);
        assert_eq!((ClickOn.pitch(), ClickOff.pitch(), Attach.pitch()), ((0.6, 0.6), (0.5, 0.5), (0.7, 0.7)));
        let mut w = world();
        let a = IVec3::new(2, 140, 4);
        let b = IVec3::new(5, 140, 4);
        w.set_block(a - IVec3::X, Block::STONE);
        w.set_block(b + IVec3::X, Block::STONE);
        w.set_block(a, hook(Facing::East, false, false));
        w.set_block(b, hook(Facing::West, false, false));
        for x in 3..5 {
            w.set_block(IVec3::new(x, 140, 4), TRIPWIRE);
        }
        // R15d: the string's `onPlace` runs `calculateState` at once, and
        // `emitState` sounds at the far hook, then this one.
        let sounds = std::mem::take(&mut w.trip_sounds);
        assert_eq!(sounds, [(b, Attach), (a, Attach)], "each hook sounds once");
        w.redstone.contacts.insert(IVec3::new(3, 140, 4), Default::default());
        w.redstone.contacts.get_mut(&IVec3::new(3, 140, 4)).unwrap().all = 1;
        w.refresh_tripwires();
        assert_eq!(w.trip_sounds.drain(..).map(|(_, s)| s).collect::<Vec<_>>(), [ClickOn, ClickOn]);
        w.redstone.contacts.clear();
        w.tripwire_tick(IVec3::new(3, 140, 4));
        assert_eq!(w.trip_sounds.drain(..).map(|(_, s)| s).collect::<Vec<_>>(), [ClickOff, ClickOff]);
        for _ in 0..12 {
            w.tick_redstone();
        }
        assert!(w.trip_sounds.is_empty(), "the hooks' rechecks find nothing new");
        // Cutting an armed line pulses the hooks on (a click), then off again.
        w.set_block(IVec3::new(4, 140, 4), Block::AIR);
        assert_eq!(w.trip_sounds.drain(..).map(|(_, s)| s).collect::<Vec<_>>(), [ClickOn, ClickOn]);
        for _ in 0..11 {
            w.tick_redstone();
        }
        assert_eq!(w.trip_sounds.drain(..).map(|(_, s)| s).collect::<Vec<_>>(), [ClickOff, ClickOff]);
        assert_eq!(hook_state(w.get_block(b).unwrap()), Some((Facing::West, false, false)));
        assert!(!wire_state(w.get_block(IVec3::new(3, 140, 4)).unwrap()).unwrap().1, "the rest detaches");
    }

    #[test]
    fn playing_a_note_releases_a_pitch_tinted_note_particle() {
        let mut w = world();
        let p = IVec3::new(2, 140, 4);
        w.set_block(p, note(0, false));
        w.strike_note(p);
        let Some(Request::Burst(burst)) = w.particles.pop() else { panic!("no note particle") };
        assert_eq!(burst.kind, Kind::Note);
        assert_eq!(burst.pos, p.as_dvec3() + DVec3::new(0.5, 1.2, 0.5));
        // Java: channel = max(0, sin((note / 24 + shift) * tau) * 0.65 + 0.35).
        let c = note_color(0);
        assert!((c[0] - 0.35).abs() < 1e-6 && (c[1] - 0.913).abs() < 1e-3 && c[2] == 0.0 && c[3] == 1.0, "{c:?}");
        assert_eq!(burst.color, Some(note_color(0)));
        // A block above silences the note and its particle.
        w.set_block(p + IVec3::Y, Block::STONE);
        w.strike_note(p);
        assert!(w.particles.pop().is_none());
    }

    #[test]
    fn hooks_attach_across_string_and_an_entity_powers_them() {
        let mut w = world();
        let a = IVec3::new(2, 140, 4);
        let b = IVec3::new(5, 140, 4);
        w.set_block(a - IVec3::X, Block::STONE);
        w.set_block(b + IVec3::X, Block::STONE);
        w.set_block(a, hook(Facing::East, false, false));
        w.set_block(b, hook(Facing::West, false, false));
        for x in 3..5 {
            w.set_block(IVec3::new(x, 140, 4), TRIPWIRE);
        }
        w.tick_redstone();
        assert!(hook_state(w.get_block(a).unwrap()).unwrap().1, "west hook attached");
        assert!(wire_state(w.get_block(IVec3::new(3, 140, 4)).unwrap()).unwrap().1);
        // An entity overlapping the string: the contact map is filled by the caller.
        // Drive the refresh directly with a fake contact.
        w.redstone.contacts.insert(IVec3::new(3, 140, 4), Default::default());
        w.redstone.contacts.get_mut(&IVec3::new(3, 140, 4)).unwrap().all = 1;
        w.refresh_tripwires();
        w.tick_redstone();
        assert!(hook_state(w.get_block(a).unwrap()).unwrap().2);
        assert_eq!(w.redstone_power(a - IVec3::X * 2), 15, "the supporting block conducts strong output");
        w.redstone.contacts.clear();
        w.tripwire_tick(IVec3::new(3, 140, 4));
        w.tick_redstone();
        assert!(!hook_state(w.get_block(a).unwrap()).unwrap().2);
    }
    /// R15d (AUT-01a): a hook a player places runs `setPlacedBy`'s
    /// `calculateState`, one written by `/setblock` waits for its line to
    /// change, and a hook whose support goes breaks by its `updateShape`,
    /// its removal detaching the far hook at once (`onRemoved`) but not
    /// the strings.
    #[test]
    fn hooks_place_and_break_as_javas_calculate_state() {
        let mut w = world();
        let a = IVec3::new(2, 140, 4);
        let b = IVec3::new(5, 140, 4);
        w.set_block(a - IVec3::X, Block::STONE);
        w.set_block(b + IVec3::X, Block::STONE);
        for x in 3..5 {
            w.set_block(IVec3::new(x, 140, 4), TRIPWIRE);
        }
        w.set_block(b, hook(Facing::West, false, false));
        w.set_block(a, hook(Facing::East, false, false));
        assert_eq!(hook_state(w.get_block(a).unwrap()), Some((Facing::East, false, false)));
        assert!(w.trip_sounds.is_empty());
        w.redstone_placed_by(a);
        assert_eq!(hook_state(w.get_block(a).unwrap()), Some((Facing::East, true, false)));
        assert_eq!(hook_state(w.get_block(b).unwrap()), Some((Facing::West, true, false)));
        assert!(wire_state(w.get_block(a + IVec3::X).unwrap()).unwrap().1, "the string attaches");
        w.set_block(b + IVec3::X, Block::AIR);
        assert_eq!(w.get_block(b), Some(Block::AIR), "an unsupported hook breaks");
        assert_eq!(hook_state(w.get_block(a).unwrap()), Some((Facing::East, false, false)));
        // `calculateState` returns once it finds its own hook gone, before
        // the strings' update: they stay attached, as in Java.
        assert!(wire_state(w.get_block(a + IVec3::X).unwrap()).unwrap().1);
    }

    /// R15d (AUT-01a): `TripWireBlock.entityInside` checks only an unpowered
    /// string with no tick waiting; a powered string's tick keeps it down
    /// while touched (every 10 ticks) and lets it up once it's free.
    #[test]
    fn strings_check_pressed_as_java() {
        let mut w = world();
        let p = IVec3::new(3, 140, 4);
        w.set_block(p, TRIPWIRE);
        w.redstone.contacts.entry(p).or_default().all = 1;
        w.refresh_tripwires();
        assert_eq!(wire_state(w.get_block(p).unwrap()), Some((true, false, false)));
        assert!(w.redstone_tick_scheduled(p));
        for _ in 0..10 {
            w.tick_redstone();
        }
        assert!(wire_state(w.get_block(p).unwrap()).unwrap().0, "still touched at its tick");
        assert!(w.redstone_tick_scheduled(p), "rescheduled while touched");
        w.redstone.contacts.clear();
        for _ in 0..12 {
            w.tick_redstone();
        }
        assert!(!wire_state(w.get_block(p).unwrap()).unwrap().0, "released at its next tick");
    }

    #[test]
    fn nether_wood_uses_bass_instruments() {
        use super::super::nether_biome_blocks::NetherWood;
        for wood in NetherWood::ALL {
            for block in [wood.stem(), wood.stripped_stem(), wood.hyphae(), wood.stripped_hyphae(), wood.planks()] {
                assert_eq!(instrument(block), Instrument::Bass, "{}", block.name());
            }
            for local in [0, 4, 5, 6, 14] {
                assert_eq!(instrument(super::super::forms::wood_id(wood.form_index(), local)), Instrument::Bass);
            }
            for block in [wood.trapdoor(), wood.pressure_plate()] {
                assert_eq!(instrument(block), Instrument::Bass);
            }
            assert_eq!(instrument(wood.button()), Instrument::Harp);
        }
    }

    #[test]
    fn all_sixteen_instruments_have_distinct_substrates() {
        let blocks = [
            Block::AIR,
            Block::PLANKS,
            Block::SAND,
            Block::GLASS,
            Block::STONE,
            Block::GOLD_BLOCK,
            Block::CLAY,
            PACKED_ICE,
            Block::WOOL,
            BONE_BLOCK,
            Block::IRON_BLOCK,
            Block::SOUL_SAND,
            Block::PUMPKIN,
            Block::EMERALD_BLOCK,
            Block::HAY_BALE,
            Block::GLOWSTONE,
        ];
        for (block, expected) in blocks.into_iter().zip(Instrument::ALL) {
            assert_eq!(instrument(block), expected, "{}", block.name());
        }
    }

    #[test]
    fn transient_instrument_codes_keep_the_existing_voice_and_head_ranges() {
        use Instrument::*;
        let heads = [Zombie, Skeleton, Creeper, Dragon, WitherSkeleton, Piglin];
        let voices = Instrument::ALL.into_iter().chain(heads).chain(Instrument::TRUMPETS);
        for (code, voice) in voices.enumerate() {
            assert_eq!(voice as usize, code);
            assert_eq!(Instrument::from_u8(code as u8), voice);
        }
        assert_eq!(instrument(crate::world::forms::stone_id(9, 0)), BassDrum);
    }

    #[test]
    fn striking_a_note_uses_the_registered_instrument_of_the_exact_substrate() {
        let mut w = world();
        let p = IVec3::new(4, 140, 4);
        w.set_block(p, note(17, false));
        for (b, voice) in [
            (Block::OBSIDIAN, Instrument::BassDrum),
            (Block::BRICKS, Instrument::BassDrum),
            (Block::COBBLESTONE_WALL, Instrument::BassDrum),
            (Block::slab_of(Block::STONE).unwrap(), Instrument::BassDrum),
            (Block::GLASS_PANE, Instrument::Hat),
            (crate::world::redstone_blocks::IRON_DOOR, Instrument::Harp),
            (crate::world::redstone_blocks::REDSTONE_BLOCK, Instrument::Harp),
        ] {
            w.edit_exact_flags(p - IVec3::Y, b, crate::world::redstone_order::flags::STRICT);
            assert!(w.strike_note(p));
            assert_eq!(w.notes.pop(), Some((p, 17, voice as u8)), "{}", b.name());
        }
    }

    #[test]
    fn copper_timbres_follow_oxidation_and_a_standing_head_takes_precedence() {
        use crate::world::copper::{self, Family, Stage};
        use crate::world::skulls::{self, Kind};
        let mut w = world();
        let p = IVec3::new(4, 140, 4);
        let below = p - IVec3::Y;
        let above = p + IVec3::Y;
        w.set_block(p, note(8, false));
        for (stage, voice) in Stage::ALL.into_iter().zip(Instrument::TRUMPETS) {
            w.set_block(below, copper::block(Family::Block, stage, 0));
            assert!(w.strike_note(p));
            assert_eq!(w.notes.pop(), Some((p, 8, voice as u8)));
            assert!(w.wax_copper(below));
            assert!(w.strike_note(p));
            assert_eq!(w.notes.pop(), Some((p, 8, voice as u8)));
            assert_eq!(instrument(copper::block(Family::Bulb, stage, 0)), Instrument::Harp);
        }
        let head = skulls::floor(Kind::Zombie, 3);
        w.set_block(above, head);
        w.strike_note(p);
        assert_eq!(w.notes.pop(), Some((p, 12, Instrument::Zombie as u8)));
        w.edit_exact_flags(
            above,
            skulls::wall(Kind::Zombie, Facing::East),
            crate::world::redstone_order::flags::STRICT,
        );
        w.strike_note(p);
        assert!(w.notes.is_empty(), "a wall head obstructs the note");
        w.set_block(above, Block::AIR);
        w.set_block(below, head);
        w.strike_note(p);
        assert_eq!(w.notes.pop(), Some((p, 8, Instrument::Harp as u8)));
    }

    #[test]
    fn notes_need_air_above_and_tuning_preserves_powered_edge() {
        let mut w = world();
        let p = IVec3::new(4, 140, 4);
        w.set_block(p, note(24, true));
        w.cycle_note(p, w.get_block(p).unwrap());
        assert_eq!(w.get_block(p), Some(note(0, true)));
        assert_eq!(w.notes.len(), 1, "air below is a harp substrate");
        w.notes.clear();
        w.set_block(p + IVec3::Y, Block::STONE);
        w.cycle_note(p, w.get_block(p).unwrap());
        assert!(w.notes.is_empty());
        assert_eq!(instrument(BONE_BLOCK), Instrument::Xylophone);
        assert_eq!(instrument(PACKED_ICE), Instrument::Chime);
        assert_eq!(instrument(Block::ICE), Instrument::Harp);
    }
    #[test]
    fn a_cut_lines_pulse_and_recheck_survive_save_restore() {
        let mut w = world();
        let a = IVec3::new(2, 140, 4);
        let b = IVec3::new(5, 140, 4);
        w.set_block(a - IVec3::X, Block::GLASS);
        w.set_block(b + IVec3::X, Block::STONE);
        w.set_block(a, hook(Facing::East, false, false));
        w.set_block(b, hook(Facing::West, false, false));
        w.set_block(a + IVec3::X, TRIPWIRE);
        w.set_block(a + IVec3::X * 2, TRIPWIRE);
        w.tick_redstone();
        w.set_block(a + IVec3::X, Block::AIR);
        w.tick_redstone();
        let remaining_wire = a + IVec3::X * 2;
        w.schedule_redstone(remaining_wire, 10, 0);
        let save = w.redstone_to_string();
        let mut restored = world();
        for (pos, slot) in &w.chunks {
            restored.insert_chunk(*pos, slot.data.clone(), true);
        }
        restored.load_redstone(&save);
        assert_eq!(hook_state(restored.get_block(a).unwrap()), Some((Facing::East, true, true)), "pulsed");
        let mut before: Vec<_> = save.split('|').collect();
        let restored_save = restored.redstone_to_string();
        let mut after: Vec<_> = restored_save.split('|').collect();
        before.sort_unstable();
        after.sort_unstable();
        assert_eq!(after, before);
        for _ in 0..11 {
            restored.tick_redstone();
        }
        assert_eq!(hook_state(restored.get_block(a).unwrap()), Some((Facing::East, false, false)));
        // A save from before R15d kept the pulse as a `w` entry: it loads
        // and is dropped (the hook's own saved tick rechecks it).
        let mut old = world();
        for (pos, slot) in &w.chunks {
            old.insert_chunk(*pos, slot.data.clone(), true);
        }
        old.load_redstone(&format!("{save}|w,2,140,4,7"));
        assert!(!old.redstone_to_string().contains("|w,"));
    }

    #[test]
    fn long_wire_breaks_pulse_both_hooks_but_sheared_wire_does_not() {
        for shear in [false, true] {
            let mut w = world();
            w.insert_chunk(IVec3::new(1, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
            let a = IVec3::new(2, 140, 4);
            let b = IVec3::new(43, 140, 4);
            w.set_block(a - IVec3::X, Block::STONE);
            w.set_block(b + IVec3::X, Block::STONE);
            w.set_block(a, hook(Facing::East, false, false));
            w.set_block(b, hook(Facing::West, false, false));
            for x in 3..43 {
                w.set_block(IVec3::new(x, 140, 4), TRIPWIRE);
            }
            w.tick_redstone();
            assert!(hook_state(w.get_block(a).unwrap()).unwrap().1);
            let cut = IVec3::new(22, 140, 4);
            if shear {
                w.disarm_tripwire(cut);
            }
            w.set_block(cut, Block::AIR);
            w.tick_redstone();
            for p in [a, b] {
                let (_, attached, powered) = hook_state(w.get_block(p).unwrap()).unwrap();
                assert_eq!(attached, !shear, "an armed cut holds attachment until its recheck");
                assert_eq!(powered, !shear);
            }
            for _ in 0..10 {
                w.tick_redstone();
            }
            assert!(!hook_state(w.get_block(a).unwrap()).unwrap().2);
        }
    }
}
