//! `EntityArgument` and `EntitySelector(Parser|Options)`: `@p @a @r @s @e @n`
//! with the options the game's state can answer, player names and UUIDs.

use glam::DVec3;

use super::reader::{Parse, Range, Reader};
use super::{Server, Source, Target};
use crate::advancement::{self, AdvancementId};
use crate::entity::{Entities, targets};
use crate::rules::GameMode;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Arbitrary,
    Nearest,
    Furthest,
    Random,
}

#[derive(Clone, PartialEq, Debug)]
enum Criteria {
    Done(bool),
    Each(Vec<(String, bool)>),
}

/// One option that filters (`EntitySelectorParser.predicates`).
#[derive(Clone, PartialEq, Debug)]
enum Test {
    Name(String, bool),
    Mode(GameMode, bool),
    Type(String, bool),
    TypeTag(String, bool),
    /// `tag=x`; an empty word asks for no tags at all.
    Tag(String, bool),
    Level(Range),
    Pitch(Range),
    Yaw(Range),
    Advancements(Vec<(AdvancementId, Criteria)>),
    /// `team=name`, `team=!name`; an empty name is no team (v1.5).
    Team(String, bool),
    /// `scores={objective=range,…}` (v1.5).
    Scores(Vec<(String, Range)>),
    /// v1.5 Track 3: `nbt=`, a compound the entity's data must contain.
    Nbt(crate::nbt::Tag, bool),
    /// v1.6 Track 3: `predicate=id`, a data pack predicate (an unknown one
    /// matches nothing, negated or not).
    Predicate(String, bool),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Selector {
    /// A typed player name or UUID instead of `@`.
    name: Option<String>,
    uuid: bool,
    pub limit: usize,
    pub entities: bool,
    pub current: bool,
    sort: Sort,
    alive: bool,
    tests: Vec<Test>,
    distance: Range,
    origin: [Option<f64>; 3],
    volume: [Option<f64>; 3],
    /// Set by any option that ties the search to the source's level.
    here: bool,
}

/// What an argument takes (`EntityArgument.entity`, `entities`, `player`,
/// `players`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Takes {
    pub single: bool,
    pub players: bool,
}

pub const ENTITY: Takes = Takes { single: true, players: false };
pub const ENTITIES: Takes = Takes { single: false, players: false };
pub const PLAYER: Takes = Takes { single: true, players: true };
pub const PLAYERS: Takes = Takes { single: false, players: true };

const OPTIONS: [&str; 21] = [
    "advancements=",
    "distance=",
    "dx=",
    "dy=",
    "dz=",
    "gamemode=",
    "level=",
    "limit=",
    "name=",
    "nbt=",
    "predicate=",
    "scores=",
    "sort=",
    "tag=",
    "team=",
    "type=",
    "x=",
    "x_rotation=",
    "y=",
    "y_rotation=",
    "z=",
];

/// `@s`: what most commands act on when no target is typed.
pub fn itself() -> Selector {
    let mut s = Selector::bare();
    // Match explicit @s, including the source during its death animation.
    (s.limit, s.current, s.entities) = (1, true, true);
    s
}

/// Which set-once options the parser has met.
#[derive(Default)]
struct Seen {
    once: Vec<String>,
    /// `hasNameEquals`/`hasNameNotEquals` and their like.
    equals: Vec<&'static str>,
    not: Vec<&'static str>,
}

impl Selector {
    /// Literal names and UUIDs are available even without the permission
    /// for `@` selectors.
    pub(super) fn uses_selector(&self) -> bool {
        self.name.is_none()
    }

    fn bare() -> Self {
        Self {
            name: None,
            uuid: false,
            limit: usize::MAX,
            entities: false,
            current: false,
            sort: Sort::Arbitrary,
            alive: false,
            tests: Vec::new(),
            distance: Range::default(),
            origin: [None; 3],
            volume: [None; 3],
            here: false,
        }
    }

    /// `EntityArgument.parse`, with its checks on what was selected.
    pub fn parse(r: &mut Reader, takes: Takes) -> Parse<Self> {
        let start = r.at;
        let names = r.players;
        r.suggest(start, names);
        let kinds: &[&str] =
            if takes.players { &["@a", "@p", "@r", "@s"] } else { &["@a", "@e", "@n", "@p", "@r", "@s"] };
        r.suggest(start, kinds);
        if r.done() {
            return r.incomplete();
        }
        let s = if r.eat('@') { Self::at(r, start)? } else { Self::named(r, start)? };
        if s.limit > 1 && takes.single {
            return r.error_at(
                0,
                if takes.players {
                    "Only one player is allowed, but the provided selector allows more than one"
                } else {
                    "Only one entity is allowed, but the provided selector allows more than one"
                },
            );
        }
        if s.entities && takes.players && !s.current {
            return r.error_at(
                0,
                "Only players may be affected by this command, but the provided selector includes entities",
            );
        }
        Ok(s)
    }

    /// `parseNameOrUUID`.
    fn named(r: &mut Reader, start: usize) -> Parse<Self> {
        let name = r.string()?;
        let mut s = Self::bare();
        s.limit = 1;
        s.uuid = name.len() == 36
            && name.bytes().enumerate().all(|(i, b)| match i {
                8 | 13 | 18 | 23 => b == b'-',
                _ => b.is_ascii_hexdigit(),
            });
        s.entities = s.uuid;
        if !s.uuid && (name.is_empty() || name.chars().count() > 16) {
            return r.error_at(start, "Invalid name or UUID");
        }
        s.name = Some(name);
        Ok(s)
    }

    fn at(r: &mut Reader, start: usize) -> Parse<Self> {
        let mut s = Self::bare();
        let Some(kind) = r.peek() else { return r.error("Missing selector type") };
        r.skip();
        match kind {
            'p' => (s.limit, s.sort) = (1, Sort::Nearest),
            'a' => {}
            'r' => (s.limit, s.sort) = (1, Sort::Random),
            // EntitySelectorParser adds isAlive only for @e and @n.
            // A dying mob is still the source of its own loot text.
            's' => (s.limit, s.current, s.entities) = (1, true, true),
            'e' => (s.entities, s.alive) = (true, true),
            'n' => (s.limit, s.sort, s.entities, s.alive) = (1, Sort::Nearest, true, true),
            c => return r.error_at(start, format!("Unknown selector type '@{c}'")),
        }
        if r.eat('[') {
            s.options(r)?;
        } else if r.done() {
            r.suggest(r.at, ["["]);
        }
        Ok(s)
    }

    fn applicable(&self, option: &str, seen: &Seen) -> bool {
        !(self.current && matches!(option, "limit" | "sort"))
            && !seen.once.iter().any(|o| o == option)
            && !seen.equals.contains(&option)
    }

    fn options(&mut self, r: &mut Reader) -> Parse<()> {
        let mut seen = Seen::default();
        r.eat_spaces();
        while !r.eat(']') {
            let at = r.at;
            r.suggest(at, OPTIONS.into_iter().filter(|o| self.applicable(o.trim_end_matches('='), &seen)));
            if r.done() {
                return r.error("Expected end of options");
            }
            let option = r.string()?;
            if !OPTIONS.iter().any(|o| o.trim_end_matches('=') == option) {
                return r.error_at(at, format!("Unknown option '{option}'"));
            }
            r.eat_spaces();
            if !r.eat('=') {
                return r.error_at(at, format!("Expected value for option '{option}'"));
            }
            r.eat_spaces();
            self.option(r, &option, at, &mut seen)?;
            r.eat_spaces();
            if r.eat(',') {
                r.eat_spaces();
            } else if r.peek() != Some(']') {
                if !r.completing() {
                    r.suggest(r.at, [",", "]"]);
                }
                return r.error("Expected end of options");
            }
        }
        Ok(())
    }

    fn option(&mut self, r: &mut Reader, option: &str, at: usize, seen: &mut Seen) -> Parse<()> {
        let inapplicable = |r: &Reader| r.error_at(at, format!("Option '{option}' isn't applicable here"));
        if !self.applicable(option, seen) {
            return inapplicable(r);
        }
        let many = matches!(option, "name" | "gamemode" | "team" | "type" | "tag" | "nbt" | "predicate");
        if !many {
            seen.once.push(option.to_string());
        }
        // Set-once rule: one positive value, or any number of negative ones.
        let mut not = false;
        if many && !matches!(option, "tag" | "nbt" | "predicate") {
            let key = ["name", "gamemode", "team", "type"].into_iter().find(|k| *k == option).unwrap_or("");
            not = r.eat('!');
            r.eat_spaces();
            let tag = option == "type" && r.peek() == Some('#');
            if !not && !tag && seen.not.contains(&key) {
                return inapplicable(r);
            }
            if not || tag { seen.not.push(key) } else { seen.equals.push(key) }
        }
        match option {
            "name" => self.tests.push(Test::Name(r.string()?, !not)),
            "distance" => {
                let from = r.at;
                let range = Range::parse(r, false)?;
                if range.min.is_some_and(|m| m < 0.0) || range.max.is_some_and(|m| m < 0.0) {
                    return r.error_at(from, "Distance cannot be negative");
                }
                (self.distance, self.here) = (range, true);
            }
            "level" => {
                let from = r.at;
                let range = Range::parse(r, true)?;
                if range.min.is_some_and(|m| m < 0.0) || range.max.is_some_and(|m| m < 0.0) {
                    return r.error_at(from, "Level shouldn't be negative");
                }
                self.tests.push(Test::Level(range));
                self.entities = false;
            }
            "x" | "y" | "z" | "dx" | "dy" | "dz" => {
                let value = Some(r.double()?);
                let axis = usize::from(option.as_bytes()[option.len() - 1] - b'x');
                if option.len() == 1 {
                    self.origin[axis] = value
                } else {
                    self.volume[axis] = value
                }
                self.here = true;
            }
            "x_rotation" => self.tests.push(Test::Pitch(Range::parse(r, false)?)),
            "y_rotation" => self.tests.push(Test::Yaw(Range::parse(r, false)?)),
            "limit" => {
                let from = r.at;
                let n = r.int(i32::MIN, i32::MAX)?;
                if n < 1 {
                    return r.error_at(from, "Limit must be at least 1");
                }
                self.limit = n as usize;
            }
            "sort" => {
                let from = r.at;
                r.suggest(from, ["arbitrary", "furthest", "nearest", "random"]);
                self.sort = match r.unquoted() {
                    "nearest" => Sort::Nearest,
                    "furthest" => Sort::Furthest,
                    "random" => Sort::Random,
                    "arbitrary" => Sort::Arbitrary,
                    other => return r.error_at(from, format!("Invalid or unknown sort type '{other}'")),
                };
            }
            "gamemode" => {
                let from = r.at;
                r.suggest(from, ["adventure", "creative", "spectator", "survival"]);
                let name = r.unquoted();
                let Some(mode) = GameMode::from_name(name) else {
                    return r.error_at(from, format!("Invalid or unknown game mode '{name}'"));
                };
                self.tests.push(Test::Mode(mode, !not));
                self.entities = false;
            }
            "team" => {
                let team = r.unquoted();
                self.tests.push(Test::Team(team.to_string(), !not));
            }
            "scores" => {
                let wanted = Self::scores(r)?;
                self.tests.push(Test::Scores(wanted));
            }
            "type" => {
                let from = r.at;
                if r.eat('#') {
                    r.suggest(r.at, super::tags::names(crate::datapack::active::active().as_deref(), "entity_type"));
                    let tag = r.id()?.to_string();
                    self.tests.push(Test::TypeTag(tag, !not));
                    return Ok(());
                }
                r.suggest(from, targets::types());
                let id = r.id()?;
                if !Entities::knows_type(id) {
                    return r.error_at(from, format!("Invalid or unknown entity type 'minecraft:{id}'"));
                }
                if id == "player" && !not {
                    self.entities = false;
                }
                self.tests.push(Test::Type(id.to_string(), !not));
            }
            "nbt" => {
                let not = r.eat('!');
                let pattern = super::nbt_path::compound(r)?;
                self.tests.push(Test::Nbt(crate::nbt::Tag::Compound(pattern), !not));
            }
            "tag" => {
                let not = r.eat('!');
                self.tests.push(Test::Tag(r.unquoted().to_string(), !not));
            }
            "predicate" => {
                let not = r.eat('!');
                let id = crate::loot_data::full_id(r.id()?);
                self.tests.push(Test::Predicate(id, !not));
            }
            "advancements" => {
                let wanted = Self::advancements(r)?;
                self.tests.push(Test::Advancements(wanted));
                self.entities = false;
            }
            _ => return inapplicable(r),
        }
        Ok(())
    }

    /// `scores={objective=range,…}`.
    fn scores(r: &mut Reader) -> Parse<Vec<(String, Range)>> {
        let expect = |r: &mut Reader, c: char| {
            r.eat_spaces();
            if r.eat(c) { Ok(()) } else { r.error(format!("Expected '{c}'")) }
        };
        let mut out = Vec::new();
        expect(r, '{')?;
        r.eat_spaces();
        while r.peek().is_some_and(|c| c != '}') {
            r.eat_spaces();
            let name = r.unquoted().to_string();
            expect(r, '=')?;
            r.eat_spaces();
            out.push((name, Range::parse(r, true)?));
            r.eat_spaces();
            r.eat(',');
        }
        expect(r, '}')?;
        Ok(out)
    }

    /// `advancements={id=true,id={criterion=false}}`.
    fn advancements(r: &mut Reader) -> Parse<Vec<(AdvancementId, Criteria)>> {
        let expect = |r: &mut Reader, c: char| {
            r.eat_spaces();
            if r.eat(c) { Ok(()) } else { r.error(format!("Expected '{c}'")) }
        };
        let mut out = Vec::new();
        expect(r, '{')?;
        r.eat_spaces();
        while r.peek().is_some_and(|c| c != '}') {
            r.eat_spaces();
            let from = r.at;
            let key = r.id()?;
            expect(r, '=')?;
            r.eat_spaces();
            let wanted = if r.eat('{') {
                let mut each = Vec::new();
                r.eat_spaces();
                while r.peek().is_some_and(|c| c != '}') {
                    r.eat_spaces();
                    let criterion = r.unquoted().to_string();
                    expect(r, '=')?;
                    r.eat_spaces();
                    each.push((criterion, r.bool()?));
                    r.eat_spaces();
                    r.eat(',');
                }
                expect(r, '}')?;
                Criteria::Each(each)
            } else {
                Criteria::Done(r.bool()?)
            };
            match advancement::by_key(key) {
                Some(id) => out.push((id, wanted)),
                // Java's predicate never holds for an advancement it lacks.
                None => return r.error_at(from, format!("Unknown advancement: minecraft:{key}")),
            }
            r.eat_spaces();
            r.eat(',');
        }
        expect(r, '}')?;
        Ok(out)
    }

    /// `EntitySelector.findEntities` (and `findPlayers`). v1.12 Track 1:
    /// over the server's whole `PlayerList` and every level, as Java's:
    /// only `distance`, `x`, `y`, `z`, `dx`, `dy` and `dz` limit a search to
    /// the source's level (`isWorldLimited`). `@a`, `@p` and `@r` read every
    /// online player, those between levels included; `@e` reads each
    /// level's entities, its players among them, in `getAllLevels` order.
    /// `@p`'s nearest and `sort=` compare the raw distance from the
    /// source's position (`ORDER_NEAREST`), whatever level each is in.
    pub fn find(&self, server: &mut Server, source: &Source) -> Vec<Target> {
        let mut spent = 0;
        let mut rng = server.rng.clone();
        let found = self.find_with(server, source, &mut rng, &mut spent);
        server.work(spent);
        server.rng = rng;
        // v1.13 Track 7: what a mod pays beyond that for the slow tests, and
        // for what the command does with each it finds.
        // The command itself says when that was too much.
        let each = server.each;
        let _ = server.mod_pays(|| self.slow() * spent + each * found.len() as u64);
        found
    }

    /// The work of its slow tests for each entity, beyond the 1 that
    /// [`Self::find_with`] counts.
    pub(super) fn slow(&self) -> u64 {
        let slow = |test: &Test| match test {
            Test::Nbt(..) => 12,
            Test::Predicate(..) => 3,
            _ => 0,
        };
        self.tests.iter().map(slow).sum()
    }

    /// Item modifiers borrow the level read-only while rolling loot. A
    /// separate random stream and work counter let them use the very same
    /// player list, entity filters, dimension rules and ordering.
    pub(super) fn find_with(
        &self,
        server: &Server,
        source: &Source,
        rng: &mut crate::entity::Rng,
        spent: &mut u64,
    ) -> Vec<Target> {
        if let Some(name) = &self.name {
            // v1.6 Track 5: a UUID finds the entity that has it
            // (`ServerLevel.getEntity(UUID)` over every level). v1.12
            // Track 1: a player in a level is one of its entities, by its
            // offline UUID (`UUIDUtil.createOfflinePlayerUUID`).
            if self.uuid {
                *spent += server.look;
                let uuid = crate::entity::holder::Uuid::parse(&name.to_ascii_lowercase());
                let found = uuid.and_then(|u| {
                    let mut levels = server.levels_in_order();
                    levels.find_map(|(l, level)| {
                        let player = (0..server.players.len()).find(|&i| {
                            server.in_level(Target::Player(i), level.dimension)
                                && crate::entity::holder::Uuid::parse(&super::offline_uuid(&server.players[i].name))
                                    == Some(u)
                        });
                        player.map(Target::Player).or_else(|| server.find_live_uuid(l, u).map(|k| Target::Entity(l, k)))
                    })
                });
                return found.into_iter().collect();
            }
            // `PlayerList.getPlayerByName`, whatever level it is in.
            let found = server.players.iter().position(|p| p.name.eq_ignore_ascii_case(name));
            return found.map(Target::Player).into_iter().collect();
        }
        let origin = self.origin_at(source.pos);
        if self.current {
            let target = source.entity.filter(|&t| server.exists(t) && self.matches(server, source, t, origin));
            return target.into_iter().collect();
        }
        // Arbitrary order stops at the limit; the others sort first.
        let enough = if self.sort == Sort::Arbitrary { self.limit } else { usize::MAX };
        *spent += server.players.len() as u64;
        let mut found: Vec<Target> = if self.entities {
            // A player of a level the caller didn't lend comes first, as
            // every player did before v1.12.
            let unlent = |t: Target| server.levels.iter().all(|l| l.dimension != server.dimension_of(t));
            (0..server.players.len())
                .map(Target::Player)
                .filter(|&t| unlent(t) && server.in_level(t, server.dimension_of(t)))
                .filter(|&t| self.matches(server, source, t, origin))
                .take(enough)
                .collect()
        } else {
            // `findPlayers`: the `PlayerList` (or the source's level's own
            // players, which [`Selector::matches`] keeps to).
            (0..server.players.len())
                .map(Target::Player)
                .filter(|&t| self.matches(server, source, t, origin))
                .take(enough)
                .collect()
        };
        if self.entities {
            for (level, current) in server.levels_in_order() {
                let dimension = current.dimension;
                if found.len() >= enough || (self.here && dimension != source.dimension) {
                    continue;
                }
                // `level.getEntities`: its players, then its other entities.
                let left = enough - found.len();
                let players = (0..server.players.len()).map(Target::Player).filter(|&t| server.in_level(t, dimension));
                found.extend(players.filter(|&t| self.matches(server, source, t, origin)).take(left));
                let entities = &*current.entities;
                let left = enough - found.len();
                let falling = server.levels[level].world.falling_blocks().len();
                *spent += entities.command_targets(falling).count() as u64;
                let fits = entities.command_targets(falling).map(|k| Target::Entity(level, k));
                found.extend(fits.filter(|&t| server.exists(t) && self.matches(server, source, t, origin)).take(left));
            }
        }
        match self.sort {
            Sort::Arbitrary => {}
            Sort::Random => {
                for i in (1..found.len()).rev() {
                    found.swap(i, rng.next_int(i as u32 + 1) as usize);
                }
            }
            sort => {
                let distance = |t: &Target| server.placement(*t).pos.distance_squared(origin);
                let mut by: Vec<(f64, Target)> = found.iter().map(|t| (distance(t), *t)).collect();
                by.sort_by(|a, b| if sort == Sort::Nearest { a.0.total_cmp(&b.0) } else { b.0.total_cmp(&a.0) });
                found = by.into_iter().map(|(_, t)| t).collect();
            }
        }
        found.truncate(self.limit);
        found
    }

    fn matches(&self, server: &Server, source: &Source, t: Target, origin: DVec3) -> bool {
        // `isWorldLimited`: the source's level's own entities and players.
        if self.here && !server.in_level(t, source.dimension) {
            return false;
        }
        if self.alive && !server.alive(t) {
            return false;
        }
        if !self.entities && !matches!(t, Target::Player(_)) {
            return false;
        }
        let at = server.placement(t);
        self.in_bounds(origin, at.pos, at.aabb) && self.tests.iter().all(|test| test.holds(server, t, at.rotation))
    }

    fn origin_at(&self, mut pos: DVec3) -> DVec3 {
        for (axis, v) in self.origin.iter().enumerate() {
            pos[axis] = v.unwrap_or(pos[axis]);
        }
        pos
    }

    fn in_bounds(&self, origin: DVec3, pos: DVec3, aabb: (DVec3, DVec3)) -> bool {
        if self.volume.iter().any(Option::is_some) {
            let d = DVec3::from_array(self.volume.map(|v| v.unwrap_or(0.0)));
            let (min, max) = (origin + d.min(DVec3::ZERO), origin + d.max(DVec3::ZERO) + DVec3::ONE);
            if !(aabb.0.cmplt(max).all() && aabb.1.cmpgt(min).all()) {
                return false;
            }
        }
        if self.distance != Range::default() {
            let squared = pos.distance_squared(origin);
            if self.distance.min.is_some_and(|m| squared < m * m) || self.distance.max.is_some_and(|m| squared > m * m)
            {
                return false;
            }
        }
        true
    }

    /// The simulation rolls some loot while it holds a world or entity
    /// list mutably. Use the supplied views of the participants, without
    /// counting the same player again for attacker and attacking_player.
    pub(crate) fn find_loot<'a>(
        &self,
        ctx: &mut crate::loot_data::Ctx<'a>,
        source: &'a crate::loot_data::EntityView,
        work: &mut u64,
    ) -> Vec<&'a crate::loot_data::EntityView> {
        use crate::loot_data::{EntityView, Who, short_id};
        let origin = self.origin_at(source.pos);
        let mut found: Vec<&EntityView> = Vec::new();
        let data = ctx.env.loot_text();
        let level = (self.here && source.dimension.is_empty()).then(|| ctx.env.dimension());
        let dimension = level.as_deref().unwrap_or(&source.dimension);
        let players = data.map_or(&[][..], |data| data.players.as_slice());
        let entities = data.filter(|_| self.entities).map_or(&[][..], |data| data.entities.as_slice());
        let participants = Who::NAMES.map(|(_, who)| ctx.entity(who));
        let same = |a: &EntityView, b: &EntityView| {
            std::ptr::eq(a, b)
                || match (&a.holder, &b.holder) {
                    (Some(a), Some(b)) => a == b,
                    _ => a.handle != 0 && a.handle == b.handle,
                }
        };
        // A mob can have died since the level snapshot, but before its
        // table rolls. Use the current participant in its original place.
        let ambient = players
            .iter()
            .chain(entities.iter().map(|e| participants.into_iter().flatten().find(|p| same(p, e)).unwrap_or(e)))
            .map(|e| (e, false));
        let candidates = self
            .current
            .then_some((source, false))
            .into_iter()
            .chain(ambient)
            .chain(participants.into_iter().flatten().map(|e| (e, true)));
        for (view, participant) in candidates.take(if self.current { 1 } else { usize::MAX }) {
            *work += 1;
            // The ambient list is already unique. Only the six possible
            // context entities can repeat a candidate.
            if participant && found.iter().any(|other| same(other, view)) {
                continue;
            }
            let player = short_id(&view.kind) == "player";
            if let Some(name) = &self.name {
                let matches = view.holder.as_deref().is_some_and(|holder| match (self.uuid, player) {
                    (true, true) => super::offline_uuid(holder).eq_ignore_ascii_case(name),
                    (true, false) | (false, true) => holder.eq_ignore_ascii_case(name),
                    _ => false,
                });
                if matches {
                    return vec![view];
                }
                continue;
            }
            if self.alive && view.dead
                || (!self.entities && !player)
                || self.here && !view.dimension.is_empty() && view.dimension != dimension
                || !self.in_bounds(origin, view.pos, view.bounds.unwrap_or((view.pos, view.pos)))
                || !self.tests.iter().all(|test| test.holds_for_view(ctx, view))
            {
                continue;
            }
            found.push(view);
            if self.sort == Sort::Arbitrary && found.len() >= self.limit {
                break;
            }
        }
        match self.sort {
            Sort::Arbitrary => {}
            Sort::Random => {
                for i in (1..found.len()).rev() {
                    found.swap(i, ctx.rng.bounded(i as u32 + 1) as usize);
                }
            }
            sort => found.sort_by(|a, b| {
                let order = a.pos.distance_squared(origin).total_cmp(&b.pos.distance_squared(origin));
                if sort == Sort::Nearest { order } else { order.reverse() }
            }),
        }
        found.truncate(self.limit);
        found
    }
}

fn wrapped(range: Range, angle: f64) -> bool {
    // `createRotationPredicate`: both ends wrap, and may cross.
    let wrap = |a: f64| (a + 180.0).rem_euclid(360.0) - 180.0;
    let (min, max) = (wrap(range.min.unwrap_or(0.0)), wrap(range.max.unwrap_or(359.0)));
    let angle = wrap(angle);
    if min > max { angle >= min || angle <= max } else { angle >= min && angle <= max }
}

impl Test {
    fn holds_for_view(&self, ctx: &mut crate::loot_data::Ctx, e: &crate::loot_data::EntityView) -> bool {
        let kind = crate::loot_data::short_id(&e.kind);
        match self {
            Test::Name(name, want) => (e.display_name().as_str() == name) == *want,
            Test::Mode(mode, want) => e.player.as_ref().is_some_and(|p| (p.gamemode == mode.name()) == *want),
            Test::Type(id, want) => (kind == id) == *want,
            Test::TypeTag(tag, want) => super::tags::tagged("entity_type", tag, kind) == *want,
            Test::Tag(tag, want) => (if tag.is_empty() { e.tags.is_empty() } else { e.tags.contains(tag) }) == *want,
            Test::Level(range) => e.player.as_ref().is_some_and(|p| range.has(f64::from(p.level))),
            Test::Pitch(range) => wrapped(*range, e.rotation[1]),
            Test::Yaw(range) => wrapped(*range, e.rotation[0]),
            Test::Team(name, want) => (e.team.as_deref().unwrap_or("") == name) == *want,
            Test::Scores(wanted) => wanted.iter().all(|(objective, range)| {
                e.holder
                    .as_deref()
                    .and_then(|h| {
                        ctx.env
                            .score(h, objective)
                            .or_else(|| Some(ctx.env.loot_text()?.board.score(h, objective)?.value))
                    })
                    .is_some_and(|score| range.has(f64::from(score)))
            }),
            Test::Nbt(pattern, want) => {
                crate::nbt::matches(pattern, Some(&crate::nbt::Tag::Compound(e.text_data(ctx.env)))) == *want
            }
            Test::Predicate(id, want) => {
                let Some(condition) = ctx
                    .registries
                    .and_then(|r| r.predicates.get(id))
                    .or_else(|| crate::loot_data::builtin::predicate(id))
                else {
                    return false;
                };
                let mut sub = crate::loot_data::Ctx::new(ctx.env, ctx.rng);
                sub.registries = ctx.registries;
                sub.this = Some(e);
                sub.origin = Some(e.pos);
                condition.test(&mut sub) == *want
            }
            Test::Advancements(wanted) => {
                kind == "player"
                    && wanted.iter().all(|(id, criteria)| {
                        let key = &advancement::get(*id).key;
                        match criteria {
                            Criteria::Done(done) => ctx.env.advancement(e, key, None) == Some(*done),
                            Criteria::Each(each) => {
                                each.iter().all(|(c, has)| ctx.env.advancement(e, key, Some(c)) == Some(*has))
                            }
                        }
                    })
            }
        }
    }

    fn holds(&self, server: &Server, t: Target, rotation: [f64; 2]) -> bool {
        let player = match t {
            Target::Player(i) => server.players.get(i),
            Target::Entity(..) => None,
        };
        match self {
            Test::Name(name, want) => (server.name(t) == *name) == *want,
            Test::Mode(mode, want) => player.is_some_and(|p| (p.session.mode == *mode) == *want),
            Test::Type(id, want) => (server.type_of(t) == *id) == *want,
            Test::TypeTag(tag, want) => super::tags::tagged("entity_type", tag, &server.type_of(t)) == *want,
            Test::Tag(tag, want) => {
                let tags = server.tags(t);
                (if tag.is_empty() { tags.is_empty() } else { tags.has(tag) }) == *want
            }
            Test::Level(range) => player.is_some_and(|p| range.has(f64::from(p.session.vitals.xp.level))),
            Test::Pitch(range) => wrapped(*range, rotation[1]),
            Test::Yaw(range) => wrapped(*range, rotation[0]),
            // `EntitySelectorOptions`' team predicate: the holder's team
            // name, empty for none, against the wanted one.
            Test::Team(name, want) => {
                let current = server.holder_name(t).and_then(|h| server.board().team_of(&h).map(|t| t.name.clone()));
                (current.as_deref().unwrap_or("") == name) == *want
            }
            // `EntitySelectorOptions`' scores: an empty map adds no test.
            Test::Scores(wanted) if wanted.is_empty() => true,
            Test::Scores(wanted) => server.holder_name(t).is_some_and(|h| {
                let board = server.board();
                wanted.iter().all(|(objective, range)| {
                    board.objective(objective).is_some()
                        && board.score(&h, objective).is_some_and(|s| range.has(f64::from(s.value)))
                })
            }),
            Test::Nbt(pattern, want) => {
                let data = crate::nbt::Tag::Compound(server.entity_data(t));
                crate::nbt::matches(pattern, Some(&data)) == *want
            }
            Test::Predicate(id, want) => server.selector_predicate(id, t).is_some_and(|held| held == *want),
            Test::Advancements(wanted) => player.is_some_and(|p| {
                let progress = &p.session.advancements;
                wanted.iter().all(|(id, criteria)| match criteria {
                    Criteria::Done(done) => progress.is_done(*id) == *done,
                    Criteria::Each(each) => each.iter().all(|(c, has)| progress.has(*id, c) == *has),
                })
            }),
        }
    }
}
