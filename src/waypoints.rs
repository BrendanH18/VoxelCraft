//! v1.8 Track 7 (DEF-03): Java 26.3's waypoints, the data behind the
//! locator bar (`net.minecraft.world.waypoints`, `ServerWaypointManager`,
//! `ClientWaypointManager`, `WaypointStyle` and `LocatorBar`).
//!
//! Every living entity whose `waypoint_transmit_range` is above zero is a
//! waypoint; players are by default (6.0e7), mobs once `/attribute` gives
//! them a range. The server keeps a *connection* from each waypoint to each
//! player whose `waypoint_receive_range` is above zero, and chooses what
//! that player is told by distance: the block position while the
//! waypoint's chunk is in the player's view distance, the chunk when it
//! isn't, and only the direction (the azimuth) past 332 blocks. The client
//! turns what it was told into dots on the bar.
//!
//! [`ServerWaypoints`] is the server's half, run once a tick with every
//! transmitter and receiver, and answers with the packets each receiver
//! gets; [`ClientWaypoints`] is a screen's half; [`layout`] places the
//! dots as `LocatorBar.extractRenderState` does. All three are free of the
//! window, so the host, split-screen seats, LAN guests and tests share
//! them.

pub mod art;

use std::collections::BTreeMap;

use glam::{DVec3, IVec3};
use serde_json::{Value, json};

use crate::entity::PlayerId;
use crate::entity::attributes::{self, Attributes, Operation};
use crate::entity::holder::Uuid;
use crate::scoreboard::TeamColor;

/// `WaypointStyleAssets.DEFAULT` and `BOWTIE`.
pub const DEFAULT_STYLE: &str = "minecraft:default";
pub const BOWTIE_STYLE: &str = "minecraft:bowtie";

/// `WaypointTransmitter.REALLY_FAR_DISTANCE`.
pub const REALLY_FAR: f32 = 332.0;

/// The key an entity's icon is saved under (`LivingEntity`'s
/// `locator_bar_icon`).
pub const ICON_KEY: &str = "locator_bar_icon";

/// `Identifier.parse`'s default namespace.
pub fn with_namespace(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

/// `Waypoint.Icon`: the style a waypoint is drawn in and the colour a
/// command gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Icon {
    /// A `waypoint_style` id, with its namespace.
    pub style: String,
    /// RGB.
    pub color: Option<u32>,
}

impl Default for Icon {
    fn default() -> Self {
        Self { style: DEFAULT_STYLE.into(), color: None }
    }
}

impl Icon {
    /// `hasData`: whether it is saved.
    pub fn has_data(&self) -> bool {
        self.style != DEFAULT_STYLE || self.color.is_some()
    }

    /// `Icon.CODEC`: `{style, color?}`.
    pub fn to_json(&self) -> Value {
        let mut v = json!({ "style": self.style });
        if let Some(c) = self.color {
            v["color"] = json!(c);
        }
        v
    }

    /// `Icon.CODEC`'s read: the style is required; the colour is an int or
    /// three floats (`ExtraCodecs.RGB_COLOR_CODEC`).
    pub fn from_json(v: &Value) -> Option<Self> {
        let style = with_namespace(v.get("style")?.as_str()?);
        let color = match v.get("color") {
            None | Some(Value::Null) => None,
            Some(Value::Array(rgb)) if rgb.len() == 3 => {
                let c =
                    |i: usize| ((rgb[i].as_f64().unwrap_or(0.0) as f32 * 255.0).floor() as i64).clamp(0, 255) as u32;
                Some(c(0) << 16 | c(1) << 8 | c(2))
            }
            Some(n) => Some(n.as_i64()? as u32 & 0xFF_FFFF),
        };
        Some(Self { style, color })
    }

    /// `cloneAndAssignStyle`: the icon a connection carries. A colour the
    /// command set wins; else the entity's team colour (black teams show
    /// as `#303030`, Java's -13619152).
    pub fn assigned(&self, team: Option<TeamColor>) -> Self {
        let color = self.color.or_else(|| team.map(|t| if t == TeamColor::Black { 0x30_3030 } else { t.rgb() }));
        Self { style: self.style.clone(), color }
    }
}

/// What a client is told about one waypoint (`TrackedWaypoint`'s types).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// `EmptyWaypoint`: only an untrack carries it.
    Empty,
    /// `Vec3iWaypoint`: the block the entity is in.
    Position(IVec3),
    /// `ChunkWaypoint`: Java's 16-block chunk (x, z).
    Chunk(i32, i32),
    /// `AzimuthWaypoint`: the direction, in radians.
    Azimuth(f32),
}

/// `ClientboundTrackedWaypointPacket.Operation`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Track,
    Untrack,
    Update,
}

/// `ClientboundTrackedWaypointPacket`.
#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    pub op: Op,
    pub id: Uuid,
    pub icon: Icon,
    pub kind: Kind,
}

/// The longest style id a packet carries (`Identifier`s are far shorter).
const MAX_STYLE: usize = 256;

impl Packet {
    fn untrack(id: Uuid) -> Self {
        Self { op: Op::Untrack, id, icon: Icon::default(), kind: Kind::Empty }
    }

    /// The LAN frame's body (after its tag).
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.push(match self.op {
            Op::Track => 0,
            Op::Untrack => 1,
            Op::Update => 2,
        });
        out.extend_from_slice(&self.id.0.to_le_bytes());
        let style = &self.icon.style.as_bytes()[..self.icon.style.len().min(MAX_STYLE)];
        out.extend_from_slice(&(style.len() as u16).to_le_bytes());
        out.extend_from_slice(style);
        match self.icon.color {
            Some(c) => {
                out.push(1);
                out.extend_from_slice(&c.to_le_bytes()[..3]);
            }
            None => out.push(0),
        }
        match self.kind {
            Kind::Empty => out.push(0),
            Kind::Position(p) => {
                out.push(1);
                for c in p.to_array() {
                    out.extend_from_slice(&c.to_le_bytes());
                }
            }
            Kind::Chunk(x, z) => {
                out.push(2);
                out.extend_from_slice(&x.to_le_bytes());
                out.extend_from_slice(&z.to_le_bytes());
            }
            Kind::Azimuth(a) => {
                out.push(3);
                out.extend_from_slice(&a.to_le_bytes());
            }
        }
    }

    /// Reads [`Packet::encode`]'s bytes, all of them.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut at = 0;
        let mut take = |n: usize| {
            let part = bytes.get(at..at + n)?;
            at += n;
            Some(part)
        };
        let op = match take(1)?[0] {
            0 => Op::Track,
            1 => Op::Untrack,
            2 => Op::Update,
            _ => return None,
        };
        let id = Uuid(u128::from_le_bytes(take(16)?.try_into().ok()?));
        let n = u16::from_le_bytes(take(2)?.try_into().ok()?) as usize;
        if n > MAX_STYLE {
            return None;
        }
        let style = std::str::from_utf8(take(n)?).ok()?.to_string();
        let color = match take(1)?[0] {
            0 => None,
            1 => {
                let c = take(3)?;
                Some(u32::from(c[0]) | u32::from(c[1]) << 8 | u32::from(c[2]) << 16)
            }
            _ => return None,
        };
        let int = |b: &[u8]| i32::from_le_bytes(b.try_into().expect("four bytes"));
        let kind = match take(1)?[0] {
            0 => Kind::Empty,
            1 => {
                let b = take(12)?;
                Kind::Position(IVec3::new(int(&b[..4]), int(&b[4..8]), int(&b[8..])))
            }
            2 => {
                let b = take(8)?;
                Kind::Chunk(int(&b[..4]), int(&b[4..]))
            }
            3 => {
                let a = f32::from_le_bytes(take(4)?.try_into().ok()?);
                if !a.is_finite() {
                    return None;
                }
                Kind::Azimuth(a)
            }
            _ => return None,
        };
        (at == bytes.len()).then_some(Self { op, id, icon: Icon { style, color }, kind })
    }
}

// ---------------------------------------------------------------------------
// Attributes
// ---------------------------------------------------------------------------

/// `Waypoint.WAYPOINT_TRANSMIT_RANGE_HIDE_MODIFIER` (a carved pumpkin or a
/// mob head worn on the head) and `ServerPlayer`'s
/// `WAYPOINT_TRANSMIT_RANGE_CROUCH_MODIFIER`: each multiplies the total by
/// zero. Invisibility's is the effect's own modifier
/// (`effect.waypoint_transmit_range_hide`), which the effects carry.
pub const HIDE: (f64, Operation) = (-1.0, Operation::AddMultipliedTotal);

/// Whether an item worn on the head hides its wearer
/// (`Waypoint.addHideAttribute`: the carved pumpkin and the seven heads).
pub fn hides_wearer(item: crate::item::Item) -> bool {
    item.block() == Some(crate::world::block::Block::CARVED_PUMPKIN)
        || crate::world::skulls::kind_of_item(item).is_some()
}

/// The modifiers the game itself puts on a player's
/// `waypoint_transmit_range` besides its effects': sneaking and the head
/// item. `/attribute … get` counts them as Java's instance does.
pub fn player_transmit_modifiers(session: &crate::session::PlayerSession) -> Vec<(f64, Operation)> {
    let mut own = Vec::new();
    if session.player.crouching {
        own.push(HIDE);
    }
    let head = session.inventory.armor[crate::item::ArmorPiece::Helmet as usize];
    if head.is_some_and(|s| hides_wearer(s.item)) {
        own.push(HIDE);
    }
    own
}

fn effect_modifiers(effects: &crate::simulation::effects::Effects, id: &str) -> Vec<(f64, Operation)> {
    effects
        .iter()
        .flat_map(|a| {
            let level = f64::from(a.amplifier) + 1.0;
            a.effect.modifiers().iter().filter(move |m| m.attribute == id).map(move |m| (m.amount * level, m.operation))
        })
        .collect()
}

fn value(a: Option<&Attributes>, holder: attributes::Holder, id: &str, own: Vec<(f64, Operation)>) -> f64 {
    let d = attributes::by_id(id).expect("a waypoint attribute");
    let Some(default) = holder.default_base(d) else { return 0.0 };
    match a {
        Some(a) => a.value(d, default, &own),
        None => attributes::calculate(d, default, own.into_iter()),
    }
}

/// A player's `waypoint_transmit_range` value: 6.0e7 unless `/attribute`
/// changed it, and zero while sneaking, invisible or wearing a carved
/// pumpkin or a head.
pub fn player_transmit_range(session: &crate::session::PlayerSession) -> f64 {
    let mut own = effect_modifiers(&session.vitals.effects, "waypoint_transmit_range");
    own.extend(player_transmit_modifiers(session));
    value(Some(&session.vitals.attributes), attributes::Holder::Player, "waypoint_transmit_range", own)
}

/// A player's `waypoint_receive_range` value (6.0e7 by default).
pub fn player_receive_range(session: &crate::session::PlayerSession) -> f64 {
    value(Some(&session.vitals.attributes), attributes::Holder::Player, "waypoint_receive_range", Vec::new())
}

/// A mob's `waypoint_transmit_range` value: zero (`LivingEntity
/// .createLivingAttributes` adds the attribute at its default) until
/// `/attribute` gives it a range.
pub fn mob_transmit_range(mob: &crate::entity::Mob) -> f64 {
    let Some(a) = mob.attributes.as_deref() else { return 0.0 };
    if a.instance("waypoint_transmit_range").is_none() {
        return 0.0;
    }
    let own = effect_modifiers(&mob.effects, "waypoint_transmit_range");
    let holder = attributes::Holder::Mob { max_health: 0.0, movement_speed: None, attack_damage: None };
    value(Some(a), holder, "waypoint_transmit_range", own)
}

// ---------------------------------------------------------------------------
// The server's half
// ---------------------------------------------------------------------------

/// A waypoint as the server sees it this tick: a living entity whose
/// transmit range is above zero.
#[derive(Clone, Debug, PartialEq)]
pub struct Transmitter {
    pub uuid: Uuid,
    /// The player this entity is, when it is one.
    pub player: Option<PlayerId>,
    /// Feet position.
    pub pos: DVec3,
    pub spectator: bool,
    /// `waypoint_transmit_range`'s value.
    pub range: f64,
    /// The entity's icon with its team colour assigned ([`Icon::assigned`]).
    pub icon: Icon,
    /// The players riding it, directly or not (`hasIndirectPassenger`).
    pub riders: Vec<PlayerId>,
}

/// A player a waypoint can be shown to.
#[derive(Clone, Debug, PartialEq)]
pub struct Receiver {
    pub id: PlayerId,
    pub pos: DVec3,
    pub spectator: bool,
    /// `waypoint_receive_range`'s value.
    pub range: f64,
    /// The player's view distance in Java's 16-block chunks
    /// (`ChunkTrackingView.Positioned.viewDistance`).
    pub view_distance: i32,
}

fn block_of(pos: DVec3) -> IVec3 {
    pos.floor().as_ivec3()
}

/// Java's chunk of a block position.
fn chunk_of(block: IVec3) -> (i32, i32) {
    (block.x >> 4, block.z >> 4)
}

/// `Entity.distanceTo`: single precision, as Java computes it.
fn distance(a: DVec3, b: DVec3) -> f32 {
    let d = a - b;
    let (x, y, z) = (d.x as f32, d.y as f32, d.z as f32);
    (x * x + y * y + z * z).sqrt()
}

/// `WaypointTransmitter.doesSourceIgnoreReceiver`.
pub fn ignores(source: &Transmitter, receiver: &Receiver) -> bool {
    if receiver.spectator {
        return false;
    }
    if source.spectator || source.riders.contains(&receiver.id) {
        return true;
    }
    f64::from(distance(source.pos, receiver.pos)) >= source.range.min(receiver.range)
}

/// `ChunkTrackingView.isWithinDistance` without neighbours: whether a Java
/// chunk is in the receiver's view distance.
pub fn chunk_visible((x, z): (i32, i32), receiver: &Receiver) -> bool {
    let (cx, cz) = chunk_of(block_of(receiver.pos));
    let dx = i64::from(((x - cx).abs() - 1).max(0));
    let dz = i64::from(((z - cz).abs() - 1).max(0));
    dx * dx + dz * dz < i64::from(receiver.view_distance) * i64::from(receiver.view_distance)
}

fn really_far(source: &Transmitter, receiver: &Receiver) -> bool {
    distance(source.pos, receiver.pos) > REALLY_FAR
}

/// `EntityAzimuthConnection`'s angle: the direction from the receiver to
/// the source as a yaw in radians (`receiver - source`, turned a quarter).
fn azimuth(source: &Transmitter, receiver: &Receiver) -> f32 {
    let d = receiver.pos - source.pos;
    // `rotateClockwise90` is (-z, y, x); `atan2(z, x)` of that.
    d.x.atan2(-d.z) as f32
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Link {
    Azimuth(f32),
    Block(IVec3),
    Chunk(i32, i32),
}

impl Link {
    fn kind(self) -> Kind {
        match self {
            Link::Azimuth(a) => Kind::Azimuth(a),
            Link::Block(p) => Kind::Position(p),
            Link::Chunk(x, z) => Kind::Chunk(x, z),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Connection {
    icon: Icon,
    link: Link,
}

/// `LivingEntity.makeWaypointConnectionWith`.
fn make(source: &Transmitter, receiver: &Receiver) -> Option<Link> {
    if ignores(source, receiver) {
        return None;
    }
    let block = block_of(source.pos);
    Some(if really_far(source, receiver) {
        Link::Azimuth(azimuth(source, receiver))
    } else if !chunk_visible(chunk_of(block), receiver) {
        let (x, z) = chunk_of(block);
        Link::Chunk(x, z)
    } else {
        Link::Block(block)
    })
}

/// `Connection.isBroken`.
fn broken(link: Link, source: &Transmitter, receiver: &Receiver) -> bool {
    let block = block_of(source.pos);
    match link {
        Link::Azimuth(_) => {
            ignores(source, receiver) || chunk_visible(chunk_of(block), receiver) || !really_far(source, receiver)
        }
        Link::Block(last) => {
            let d = (last - block).abs();
            d.x + d.y + d.z > 1 || ignores(source, receiver)
        }
        Link::Chunk(x, z) => {
            let (cx, cz) = chunk_of(block);
            (x - cx).abs().max((z - cz).abs()) > 1 || ignores(source, receiver) || chunk_visible((x, z), receiver)
        }
    }
}

/// `ServerWaypointManager`: the connections of every (player, waypoint)
/// pair, and what each player was last sent.
#[derive(Clone, Debug, Default)]
pub struct ServerWaypoints {
    connections: BTreeMap<(PlayerId, Uuid), Connection>,
}

impl ServerWaypoints {
    /// One tick: `updateWaypoint` and `updatePlayer` for everything, with
    /// `trackWaypoint`, `untrackWaypoint`, `addPlayer` and `removePlayer`
    /// for what came and went since the last call, and the `locator_bar`
    /// rule (`enabled`). Returns the packets for each receiver, in order.
    ///
    /// Java runs the two updates when an entity moves; a pair that stands
    /// still keeps its connection, as it does here, where the checks find
    /// nothing changed.
    pub fn update(
        &mut self,
        enabled: bool,
        receivers: &[Receiver],
        transmitters: &[Transmitter],
    ) -> Vec<(PlayerId, Packet)> {
        let mut out = Vec::new();
        // `untrackWaypoint` (the range fell to zero, the entity went) and
        // `removePlayer` (the receive range fell to zero, the player left),
        // and `breakAllConnections` when the rule is off.
        self.connections.retain(|&(player, uuid), _| {
            let keep = enabled
                && receivers.iter().any(|r| r.id == player && r.range > 0.0)
                && transmitters.iter().any(|t| t.uuid == uuid && t.range > 0.0);
            if !keep {
                out.push((player, Packet::untrack(uuid)));
            }
            keep
        });
        if !enabled {
            return out;
        }
        for r in receivers.iter().filter(|r| r.range > 0.0) {
            for t in transmitters.iter().filter(|t| t.range > 0.0 && t.player != Some(r.id)) {
                let key = (r.id, t.uuid);
                match self.connections.get_mut(&key) {
                    // `mutateIcon` and `remakeConnections`: a new icon makes
                    // the connection again.
                    Some(c) if c.icon == t.icon && !broken(c.link, t, r) => {
                        // `Connection.update`.
                        let now = match c.link {
                            Link::Azimuth(last) => {
                                let a = azimuth(t, r);
                                if (a - last).abs() > 0.008_726_646 { Link::Azimuth(a) } else { c.link }
                            }
                            Link::Block(_) => Link::Block(block_of(t.pos)),
                            Link::Chunk(..) => {
                                let (x, z) = chunk_of(block_of(t.pos));
                                Link::Chunk(x, z)
                            }
                        };
                        if now != c.link {
                            c.link = now;
                            out.push((
                                r.id,
                                Packet { op: Op::Update, id: t.uuid, icon: t.icon.clone(), kind: now.kind() },
                            ));
                        }
                    }
                    existing => match make(t, r) {
                        // Java sends a broken connection's remake on the
                        // next move; one that would say the same again is
                        // kept, so a still pair sends nothing each tick.
                        Some(link) if existing.as_ref().is_some_and(|c| c.link == link && c.icon == t.icon) => {}
                        Some(link) => {
                            out.push((
                                r.id,
                                Packet { op: Op::Track, id: t.uuid, icon: t.icon.clone(), kind: link.kind() },
                            ));
                            self.connections.insert(key, Connection { icon: t.icon.clone(), link });
                        }
                        None => {
                            if existing.is_some() {
                                self.connections.remove(&key);
                                out.push((r.id, Packet::untrack(t.uuid)));
                            }
                        }
                    },
                }
            }
        }
        out
    }

    /// Forgets a receiver without telling it (it left, or its screen is
    /// being rebuilt): the next [`ServerWaypoints::update`] tracks for it
    /// afresh.
    pub fn forget(&mut self, player: PlayerId) {
        self.connections.retain(|&(p, _), _| p != player);
    }

    /// Forgets everything (the level changed).
    pub fn clear(&mut self) {
        self.connections.clear();
    }

    /// What a receiver is tracking, for tests and for a late joiner's
    /// first frame.
    pub fn tracked(&self, player: PlayerId) -> Vec<(Uuid, Kind)> {
        self.connections.iter().filter(|((p, _), _)| *p == player).map(|((_, u), c)| (*u, c.link.kind())).collect()
    }
}

// ---------------------------------------------------------------------------
// The client's half
// ---------------------------------------------------------------------------

/// `TrackedWaypoint`.
#[derive(Clone, Debug, PartialEq)]
pub struct Tracked {
    pub icon: Icon,
    pub kind: Kind,
}

/// `ClientWaypointManager`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientWaypoints {
    map: BTreeMap<Uuid, Tracked>,
}

impl ClientWaypoints {
    /// `ClientboundTrackedWaypointPacket.apply`.
    pub fn apply(&mut self, p: &Packet) {
        match p.op {
            Op::Track => {
                self.map.insert(p.id, Tracked { icon: p.icon.clone(), kind: p.kind });
            }
            Op::Untrack => {
                self.map.remove(&p.id);
            }
            // `TrackedWaypoint.update`: the same type's new place; the
            // icon stays, and another type is refused.
            Op::Update => {
                if let Some(t) = self.map.get_mut(&p.id)
                    && std::mem::discriminant(&t.kind) == std::mem::discriminant(&p.kind)
                {
                    t.kind = p.kind;
                }
            }
        }
    }

    /// `hasWaypoints`: what puts the locator bar in the experience bar's
    /// place.
    pub fn has_waypoints(&self) -> bool {
        !self.map.is_empty()
    }

    pub fn clear(&mut self) {
        self.map.clear();
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Uuid, &Tracked)> {
        self.map.iter()
    }

    pub fn get(&self, id: Uuid) -> Option<&Tracked> {
        self.map.get(&id)
    }
}

/// The view a bar is drawn for (`TrackedWaypoint.Camera` and
/// `Projector`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// The camera's position (the eye, or behind it in third person).
    pub pos: DVec3,
    /// Java's yaw in degrees (0 is south, +Z; 90 is west).
    pub yaw: f32,
    /// Java's `xRot` in degrees (positive looks down).
    pub pitch: f32,
    /// Vertical field of view in degrees.
    pub fov: f32,
}

/// `TrackedWaypoint.PitchDirection`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pitch {
    None,
    Up,
    Down,
}

/// `Mth.wrapDegrees`.
fn wrap_degrees(a: f32) -> f32 {
    let mut a = a % 360.0;
    if a >= 180.0 {
        a -= 360.0;
    }
    if a < -180.0 {
        a += 360.0;
    }
    a
}

/// The yaw from the camera to a point, as the three waypoint types
/// compute it: `degreesDifference(camera.yaw, atan2(…))`.
fn yaw_to(camera: &Camera, point: DVec3) -> f64 {
    let d = camera.pos - point;
    let angle = (d.x.atan2(-d.z) as f32).to_degrees();
    f64::from(wrap_degrees(angle - camera.yaw))
}

/// `GameRenderer.projectHorizonToScreen`.
fn horizon(camera: &Camera) -> f64 {
    if camera.pitch <= -90.0 {
        f64::NEG_INFINITY
    } else if camera.pitch >= 90.0 {
        f64::INFINITY
    } else {
        f64::from(camera.pitch.to_radians()).tan() / f64::from((camera.fov / 2.0).to_radians()).tan()
    }
}

/// `GameRenderer.projectPointToScreen`'s y and whether the point is
/// behind the camera (its z is past 1).
fn project(camera: &Camera, point: DVec3) -> (f64, bool) {
    let d = point - camera.pos;
    let (yaw, pitch) = (f64::from(camera.yaw).to_radians(), f64::from(camera.pitch).to_radians());
    // The view direction, and up from it.
    let forward = DVec3::new(-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos());
    let up = DVec3::new(-yaw.sin() * pitch.sin(), pitch.cos(), yaw.cos() * pitch.sin());
    let depth = d.dot(forward);
    let scale = f64::from((camera.fov / 2.0).to_radians()).tan();
    // A perspective divide by a negative depth flips the sign, as JOML's
    // `transformProject` does for a point behind the camera.
    let y = if depth.abs() < 1e-9 { d.dot(up).signum() * f64::INFINITY } else { d.dot(up) / (depth * scale) };
    (y, depth < 0.0)
}

/// Where the entity a `Position` waypoint names is, when this client has
/// it: its block and its eye (`level.getEntity(uuid)`).
pub type Known<'a> = &'a dyn Fn(Uuid) -> Option<(IVec3, DVec3)>;

impl Tracked {
    /// `Vec3iWaypoint.position`: the entity's eye while it stands within
    /// three blocks (Manhattan) of what the server said, else the block's
    /// centre.
    fn point(&self, id: Uuid, known: Known) -> Option<DVec3> {
        let Kind::Position(v) = self.kind else { return None };
        let near = known(id).filter(|(block, _)| {
            let d = (*block - v).abs();
            d.x + d.y + d.z <= 3
        });
        Some(near.map_or(v.as_dvec3() + 0.5, |(_, eye)| eye))
    }

    /// `ChunkWaypoint.position`: the middle of the chunk at a height.
    fn chunk_point(x: i32, z: i32, y: f64) -> DVec3 {
        DVec3::new(f64::from(x * 16 + 8) + 0.5, f64::from(y as i32) + 0.5, f64::from(z * 16 + 8) + 0.5)
    }

    /// `yawAngleToCamera`; NaN for an empty waypoint.
    pub fn yaw_angle(&self, id: Uuid, camera: &Camera, known: Known) -> f64 {
        match self.kind {
            Kind::Empty => f64::NAN,
            Kind::Position(_) => yaw_to(camera, self.point(id, known).expect("a position")),
            Kind::Chunk(x, z) => yaw_to(camera, Self::chunk_point(x, z, camera.pos.y)),
            Kind::Azimuth(a) => f64::from(wrap_degrees(a.to_degrees() - camera.yaw)),
        }
    }

    /// `pitchDirectionToCamera`.
    pub fn pitch(&self, id: Uuid, camera: &Camera, known: Known) -> Pitch {
        match self.kind {
            Kind::Empty => Pitch::None,
            Kind::Chunk(..) | Kind::Azimuth(_) => {
                let h = horizon(camera);
                if h < -1.0 {
                    Pitch::Down
                } else if h > 1.0 {
                    Pitch::Up
                } else {
                    Pitch::None
                }
            }
            Kind::Position(_) => {
                let (y, behind) = project(camera, self.point(id, known).expect("a position"));
                let in_front = if behind { -y } else { y };
                // `yInFrontOfCamera` past the view's edge, else behind the
                // camera the projected sign alone.
                if in_front < -1.0 || (in_front <= 1.0 && behind && y < 0.0) {
                    Pitch::Down
                } else if in_front > 1.0 || (behind && y > 0.0) {
                    Pitch::Up
                } else {
                    Pitch::None
                }
            }
        }
    }

    /// `distanceSquared` from the viewing entity's feet.
    pub fn distance_squared(&self, from: DVec3) -> f64 {
        match self.kind {
            Kind::Empty | Kind::Azimuth(_) => f64::INFINITY,
            Kind::Position(v) => from.distance_squared(v.as_dvec3() + 0.5),
            Kind::Chunk(x, z) => from.distance_squared(Self::chunk_point(x, z, from.y.floor())),
        }
    }
}

// ---------------------------------------------------------------------------
// Colours
// ---------------------------------------------------------------------------

/// `UUID.hashCode`.
pub fn uuid_hash(id: Uuid) -> i32 {
    let hilo = (id.0 >> 64) as u64 ^ id.0 as u64;
    ((hilo >> 32) as u32 ^ hilo as u32) as i32
}

/// `ARGB.setBrightness` on an RGB colour: the colour's hue and saturation
/// at a new brightness (HSV's value).
pub fn set_brightness(rgb: u32, brightness: f32) -> u32 {
    let (r, g, b) = ((rgb >> 16 & 255) as i32, (rgb >> 8 & 255) as i32, (rgb & 255) as i32);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let range = (max - min) as f32;
    let saturation = if max != 0 { range / max as f32 } else { 0.0 };
    let round = |v: f32| ((v * 255.0).round() as i32).clamp(0, 255) as u32;
    if saturation == 0.0 {
        let v = round(brightness);
        return v << 16 | v << 8 | v;
    }
    let (cr, cg, cb) = ((max - r) as f32 / range, (max - g) as f32 / range, (max - b) as f32 / range);
    let mut hue = if r == max {
        cb - cg
    } else if g == max {
        2.0 + cr - cb
    } else {
        4.0 + cg - cr
    } / 6.0;
    if hue < 0.0 {
        hue += 1.0;
    }
    let segment = (hue - hue.floor()) * 6.0;
    let offset = segment - segment.floor();
    let primary = brightness * (1.0 - saturation);
    let secondary = brightness * (1.0 - saturation * offset);
    let tertiary = brightness * (1.0 - saturation * (1.0 - offset));
    let (r, g, b) = match segment as i32 {
        0 => (brightness, tertiary, primary),
        1 => (secondary, brightness, primary),
        2 => (primary, brightness, tertiary),
        3 => (primary, secondary, brightness),
        4 => (tertiary, primary, brightness),
        _ => (brightness, primary, secondary),
    };
    round(r) << 16 | round(g) << 8 | round(b)
}

/// The colour of a waypoint no command or team coloured: its UUID's hash
/// as a colour at 90% brightness (`LocatorBar`).
pub fn default_color(id: Uuid) -> u32 {
    set_brightness(uuid_hash(id) as u32 & 0xFF_FFFF, 0.9)
}

// ---------------------------------------------------------------------------
// Styles
// ---------------------------------------------------------------------------

/// `WaypointStyle`: a resource pack's `waypoint_style/<name>.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Style {
    pub near: i32,
    pub far: i32,
    /// Sprite ids (`minecraft:default_0`), nearest first; each is the
    /// texture `gui/sprites/hud/locator_bar_dot/<path>.png`.
    pub sprites: Vec<String>,
}

impl Style {
    pub const DEFAULT_NEAR: i32 = 128;
    pub const DEFAULT_FAR: i32 = 332;

    /// `WaypointStyle.CODEC` with its `validate`.
    pub fn parse(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or("Not a JSON object")?;
        let distance = |key: &str, default: i32| -> Result<i32, String> {
            match o.get(key) {
                None => Ok(default),
                Some(n) => {
                    let n = n.as_i64().ok_or_else(|| format!("Not a number: {n}"))?;
                    if !(0..=60_000_000).contains(&n) {
                        return Err(format!("Value {n} outside of range [0:60000000]"));
                    }
                    Ok(n as i32)
                }
            }
        };
        let near = distance("near_distance", Self::DEFAULT_NEAR)?;
        let far = distance("far_distance", Self::DEFAULT_FAR)?;
        let list = o.get("sprites").ok_or("No key sprites")?.as_array().ok_or("Not a list: sprites")?;
        let sprites =
            list.iter().map(|s| s.as_str().map(with_namespace).ok_or("Not a string")).collect::<Result<Vec<_>, _>>()?;
        if sprites.is_empty() {
            return Err("List must have contents".into());
        }
        if near <= 0 {
            return Err(format!("Near distance ({near}) must be greater than zero"));
        }
        if near >= far {
            return Err(format!("Far distance ({far}) cannot be closer or equal to near distance ({near})"));
        }
        Ok(Self { near, far, sprites })
    }

    /// `WaypointStyle.sprite`: which sprite shows at a distance.
    pub fn sprite_index(&self, distance: f32) -> usize {
        let n = self.sprites.len();
        if distance < self.near as f32 {
            0
        } else if distance >= self.far as f32 {
            n - 1
        } else if n == 1 {
            0
        } else if n == 3 {
            1
        } else {
            // `Mth.lerpInt(t, 1, n - 1)`.
            let t = (distance - self.near as f32) / (self.far - self.near) as f32;
            (1 + (t * (n as i32 - 2) as f32).floor() as i32) as usize
        }
    }

    pub fn sprite(&self, distance: f32) -> &str {
        &self.sprites[self.sprite_index(distance)]
    }
}

/// `WaypointStyleManager`: the styles the client's resource packs give,
/// over the two built in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Styles {
    map: BTreeMap<String, Style>,
}

impl Default for Styles {
    /// The vanilla pack's `default.json` and `bowtie.json`.
    fn default() -> Self {
        let dots: Vec<String> = (0..4).map(|i| format!("minecraft:default_{i}")).collect();
        let mut bowtie = vec!["minecraft:bowtie".to_string()];
        bowtie.extend(dots.iter().cloned());
        let map = BTreeMap::from([
            (DEFAULT_STYLE.to_string(), Style { near: Style::DEFAULT_NEAR, far: Style::DEFAULT_FAR, sprites: dots }),
            (BOWTIE_STYLE.to_string(), Style { near: 64, far: Style::DEFAULT_FAR, sprites: bowtie }),
        ]);
        Self { map }
    }
}

impl Styles {
    /// A pack's file for `id` (`minecraft:bowtie`), replacing what lower
    /// packs gave.
    pub fn insert(&mut self, id: &str, style: Style) {
        self.map.insert(with_namespace(id), style);
    }

    /// Drops a style whose file didn't parse.
    pub fn remove(&mut self, id: &str) {
        self.map.remove(&with_namespace(id));
    }

    /// `get`: `None` is Java's `MISSING` style, drawn as the missing
    /// texture.
    pub fn get(&self, id: &str) -> Option<&Style> {
        self.map.get(id)
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.map.keys().map(String::as_str)
    }

    /// Every sprite id the styles name, once each, in order.
    pub fn sprites(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for s in self.map.values().flat_map(|s| &s.sprites) {
            if !out.contains(&s.as_str()) {
                out.push(s);
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// The bar
// ---------------------------------------------------------------------------

/// `ContextualBar.WIDTH`, `HEIGHT` and `MARGIN_BOTTOM`.
pub const BAR_W: i32 = 182;
pub const BAR_H: i32 = 5;
pub const BAR_MARGIN_BOTTOM: i32 = 24;
/// `LocatorBar.DOT_SIZE`, `VISIBLE_DEGREE_RANGE`, `ARROW_WIDTH` and
/// `ARROW_HEIGHT`.
pub const DOT: i32 = 9;
pub const VISIBLE_DEGREES: f64 = 60.0;
pub const ARROW_W: i32 = 7;
pub const ARROW_H: i32 = 5;

/// `ContextualBar.left` and `top` for a GUI of this size.
pub fn bar_origin(gui_w: i32, gui_h: i32) -> (i32, i32) {
    ((gui_w - BAR_W) / 2, gui_h - BAR_MARGIN_BOTTOM - BAR_H)
}

/// `Hud.ContextualInfo`: what the strip above the hotbar shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contextual {
    Empty,
    Experience,
    Locator,
    JumpableVehicle,
}

/// `Hud.nextContextualInfoState`.
///
/// * `waypoints`: the client tracks at least one.
/// * `jumpable`: the player rides something with a jump bar, and
///   `jumping` it is charging a jump or cooling down from one
///   (`willPrioritizeJumpInfo`).
/// * `experience`: the game mode has experience, and `recent` its
///   progress changed in the last 100 ticks
///   (`willPrioritizeExperienceInfo`).
pub fn contextual(waypoints: bool, jumpable: bool, jumping: bool, experience: bool, recent: bool) -> Contextual {
    if waypoints {
        if jumpable && jumping {
            Contextual::JumpableVehicle
        } else if experience && recent {
            Contextual::Experience
        } else {
            Contextual::Locator
        }
    } else if jumpable {
        Contextual::JumpableVehicle
    } else if experience {
        Contextual::Experience
    } else {
        Contextual::Empty
    }
}

/// `LocalPlayer.experienceDisplayStartTick`: when the experience bar last
/// asked to be seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExperienceDisplay {
    start: i64,
    /// `experienceProgress`, zero until the server sends one.
    progress: f32,
}

impl Default for ExperienceDisplay {
    fn default() -> Self {
        Self { start: Self::UNREADY, progress: 0.0 }
    }
}

impl ExperienceDisplay {
    /// How long the experience bar keeps the locator bar's place.
    pub const TICKS: i64 = 100;
    /// `EXPERIENCE_DISPLAY_UNREADY_TO_SET` and `READY_TO_SET`.
    const UNREADY: i64 = i32::MIN as i64;
    const READY: i64 = i32::MIN as i64 + 1;

    /// `setExperienceValues`: a progress that differs from the last starts
    /// the display, except the first change (the values a player joins
    /// with), which only readies it.
    pub fn observe(&mut self, progress: f32, tick: i64) {
        if progress != self.progress {
            self.start = if self.start == Self::UNREADY { Self::READY } else { tick };
        }
        self.progress = progress;
    }

    /// The enchanting and anvil screens set it as they open.
    pub fn show(&mut self, tick: i64) {
        self.start = tick;
    }

    /// `willPrioritizeExperienceInfo`.
    pub fn recent(&self, tick: i64) -> bool {
        self.start + Self::TICKS > tick
    }
}

/// One dot of the bar, in GUI pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Dot {
    pub id: Uuid,
    /// The 9 × 9 dot's left and top.
    pub x: i32,
    pub y: i32,
    /// The style's sprite id, or `None` for a style no pack has (the
    /// missing texture).
    pub sprite: Option<String>,
    /// RGB.
    pub color: u32,
    /// The 7 × 5 arrow: up or down, and its left and top.
    pub arrow: Option<(Pitch, i32, i32)>,
}

/// `LocatorBar.extractRenderState`: the dots of a bar on a GUI of
/// `gui_w` × `gui_h` pixels, farthest first so the nearest is drawn last.
///
/// `own` is the viewing entity's UUID (never drawn), `feet` its position
/// (distances pick the sprite), and `known` finds the entities this client
/// has.
#[allow(clippy::too_many_arguments, reason = "the bar's inputs, as `extractRenderState` reads them")]
pub fn layout(
    gui_w: i32,
    gui_h: i32,
    waypoints: &ClientWaypoints,
    styles: &Styles,
    camera: &Camera,
    own: Uuid,
    feet: DVec3,
    known: Known,
) -> Vec<Dot> {
    let (_, top) = bar_origin(gui_w, gui_h);
    let mut order: Vec<(&Uuid, &Tracked, f64)> =
        waypoints.iter().map(|(id, t)| (id, t, t.distance_squared(feet))).collect();
    // `Comparator.comparingDouble(distanceSquared).reversed()`, stable.
    order.sort_by(|a, b| b.2.total_cmp(&a.2));
    let mut dots = Vec::new();
    for (&id, t, distance_squared) in order {
        if id == own {
            continue;
        }
        let angle = t.yaw_angle(id, camera, known);
        // `!(angle <= -60.0) && !(angle > 60.0)`: NaN is drawn nowhere
        // sensible in Java; an empty waypoint is never tracked.
        if angle.is_nan() || angle <= -VISIBLE_DEGREES || angle > VISIBLE_DEGREES {
            continue;
        }
        let middle = ((gui_w - DOT) as f32 / 2.0).ceil() as i32;
        let distance = (distance_squared as f32).sqrt();
        let sprite = styles.get(&t.icon.style).map(|s| s.sprite(distance).to_string());
        let color = t.icon.color.unwrap_or_else(|| default_color(id));
        let offset = (angle * 173.0 / 2.0 / 60.0).floor() as i32;
        let (x, y) = (middle + offset, top - 2);
        let arrow = match t.pitch(id, camera, known) {
            Pitch::None => None,
            Pitch::Down => Some((Pitch::Down, x + 1, top + 6)),
            Pitch::Up => Some((Pitch::Up, x + 1, top - 6)),
        };
        dots.push(Dot { id, x, y, sprite, color, arrow });
    }
    dots
}

/// The arrow sprites' animation (`locator_bar_arrow_*.png.mcmeta`): frame
/// 0 for ten ticks, frame 1 for four.
pub fn arrow_frame(tick: u64) -> usize {
    usize::from(tick % 14 >= 10)
}

/// A player's UUID as the game gives it (an offline-mode UUID of the
/// name, `UUIDUtil.createOfflinePlayerUUID`).
pub fn player_uuid(name: &str) -> Uuid {
    let mut b = crate::world::loot::md5(format!("OfflinePlayer:{name}").as_bytes());
    b[6] = (b[6] & 0x0f) | 0x30;
    b[8] = (b[8] & 0x3f) | 0x80;
    Uuid(u128::from_be_bytes(b))
}

#[cfg(test)]
mod tests;
