//! Block entities of the wood track, kept in `World` by position like
//! chests: sign text (Java's `SignBlockEntity`), shelf items
//! (`ShelfBlockEntity`) and chiseled bookshelf books
//! (`ChiseledBookShelfBlockEntity`). They appear when their block is
//! placed, spill their items when it goes, and are saved in the level file
//! under `wood`.

use glam::IVec3;
use rustc_hash::FxHashMap;
use serde_json::Value;
use std::sync::Arc;

use super::super::World;
use super::super::block::Block;
use super::signs::{self, Sign};
use super::{bookshelf, shelves};
use crate::color::DyeColor;
use crate::commands::text::{Content, from_value, unresolved};
use crate::entity::PlayerId;
use crate::inventory::{Stack, stack_from_str, stack_to_string};
use crate::text::{ClickEvent, Style, Text};

/// The renderer's runs cannot recover a component's root (an empty root
/// can still have an action). Keep the component tree for /data and saves
/// and read the root once, when the line is set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SignComponent {
    json: Value,
    root: Style,
    literal: bool,
}

impl SignComponent {
    pub(crate) fn event(&self) -> Option<&ClickEvent> {
        self.root.click.as_deref()
    }

    fn root_json(&self) -> Option<&Value> {
        let mut root = &self.json;
        while let Value::Array(parts) = root {
            root = parts.first()?;
        }
        Some(root)
    }

    /// Read a structured custom payload or dialog directly from the
    /// authored root. A string that looks like JSON is still a string.
    pub(crate) fn argument(&self, key: &str) -> Option<&Value> {
        self.root_json()?.get("click_event")?.get(key)
    }
}

/// Java's `SignText`: four lines, a dye colour and the glow flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignText {
    /// Each line's words (what the edit screen shows and edits).
    pub lines: [String; 4],
    pub color: DyeColor,
    pub glowing: bool,
    /// v1.12 Track 6: each line's text component when it has styles (set
    /// by `/data` or a block's NBT); `None` for a plain line. Its words
    /// are the line's, less what a sign can't hold.
    pub styled: [Option<Text>; 4],
    components: [Option<Arc<SignComponent>>; 4],
    /// Java 26.4 keeps a distinct filtered copy only when it differs.
    /// This game has no per-player text filtering service.
    pub(crate) filtered: Option<Arc<[Value; 4]>>,
}

impl Default for SignText {
    fn default() -> Self {
        Self {
            lines: Default::default(),
            color: DyeColor::Black,
            glowing: false,
            styled: Default::default(),
            components: Default::default(),
            filtered: None,
        }
    }
}

impl SignText {
    /// Java's `hasMessage`: some line has text.
    pub fn has_message(&self) -> bool {
        self.lines.iter().any(|l| !l.is_empty())
    }

    /// v1.12 Track 6: line `i` as a component: its styled text, or its
    /// words.
    pub fn line_text(&self, i: usize) -> crate::text::Text {
        match &self.styled[i] {
            Some(t) => t.clone(),
            None => crate::text::Text::plain(self.lines[i].clone()),
        }
    }

    pub(crate) fn message(&self, i: usize) -> Value {
        self.components[i].as_ref().map_or_else(|| Value::String(self.lines[i].clone()), |c| c.json.clone())
    }

    pub(crate) fn set_message(&mut self, i: usize, json: Value) -> Option<()> {
        if let Value::String(s) = &json {
            self.lines[i] = words(s);
            self.styled[i] = None;
            // Plain player text needs no second copy. Keep any authored
            // text beyond the font or editor limits available to /data.
            self.components[i] =
                (self.lines[i] != *s).then(|| Arc::new(SignComponent { json, root: Style::default(), literal: true }));
            return Some(());
        }
        let parsed = from_value(&json, &[], 0).ok()?;
        let root = parsed.root_style();
        let literal = matches!(parsed.content, Content::Text(_));
        let text = unresolved(&parsed);
        self.lines[i] = words(&text);
        self.styled[i] = text.is_styled().then_some(text);
        self.components[i] = Some(Arc::new(SignComponent { json, root, literal }));
        Some(())
    }

    /// A resolved text has runs, without an authored root. Never promote
    /// one of those runs to a sign action.
    pub fn set_line_text(&mut self, i: usize, text: &Text) {
        self.set_message(i, crate::text::to_json(text));
    }

    pub(crate) fn set_filtered(&mut self, messages: [Value; 4]) {
        self.filtered = (messages.iter().all(|v| from_value(v, &[], 0).is_ok())
            && messages.iter().enumerate().any(|(i, m)| self.message(i) != *m))
        .then(|| Arc::new(messages));
    }

    /// Only the server-side actions in SignBlockEntity's switch consume
    /// a use. A URL or suggested command on a sign never opens a client UI.
    pub(crate) fn action(&self, i: usize) -> Option<&Arc<SignComponent>> {
        self.components[i].as_ref().filter(|c| {
            matches!(c.event(), Some(ClickEvent::RunCommand(_) | ClickEvent::ShowDialog(_) | ClickEvent::Custom(..)))
        })
    }

    pub(crate) fn has_actions(&self) -> bool {
        (0..4).any(|i| self.action(i).is_some())
    }

    pub fn editable(&self) -> bool {
        !self.has_actions() && self.components.iter().flatten().all(|c| c.literal)
    }

    /// SignBlockEntity.updateMessages replaces all four lines with
    /// literals in their original root styles, also on an empty line.
    fn edit(&mut self, lines: [String; 4]) {
        self.filtered = None;
        for (i, line) in lines.into_iter().enumerate() {
            let line = words(&line);
            let root = self.components[i].as_ref().filter(|c| !c.root.is_empty());
            let message = match root {
                Some(component) => {
                    let mut fields = serde_json::Map::new();
                    component.root.write_json(&mut fields);
                    // A hover may itself contain a component tree. Keep
                    // its authored form rather than its rendered words.
                    if let Some(hover) = component.root_json().and_then(|r| r.get("hover_event")) {
                        fields.insert("hover_event".into(), hover.clone());
                    }
                    fields.insert("text".into(), Value::String(line));
                    Value::Object(fields)
                }
                None => Value::String(line),
            };
            self.set_message(i, message);
        }
    }
}

fn words(text: &str) -> String {
    text.chars().filter(|&c| allowed(c)).take(MAX_LINE_CHARS).collect()
}

/// Java's `DyeColor.getTextColor`.
pub const fn text_color(c: DyeColor) -> [u8; 3] {
    const COLORS: [u32; 16] = [
        0xFFFFFF, 0xFF681F, 0xFF00FF, 0x9AC0CD, 0xFFFF00, 0xBFFF00, 0xFF69B4, 0x808080, 0xD3D3D3, 0x00FFFF, 0xA020F0,
        0x0000FF, 0x8B4513, 0x00FF00, 0xFF0000, 0x000000,
    ];
    let v = COLORS[c as usize];
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// Longest line a sign keeps, in characters (Java's sign update packet
/// allows 384; the 90- or 60-pixel width limit is the edit screen's and
/// the renderer's).
pub const MAX_LINE_CHARS: usize = 384;

/// Characters a sign line can hold: Java's allowed chat characters that
/// the font draws ([`crate::font::allowed`]). Signs saved before v0.18 held
/// printable ASCII, which is still allowed.
pub fn allowed(c: char) -> bool {
    crate::font::allowed(c)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignEntity {
    pub front: SignText,
    pub back: SignText,
    pub waxed: bool,
    /// Only authoritative block entity data can grant this. Missing in
    /// older worlds, item placements and LAN replicas means disabled.
    pub(crate) allow_op_features: bool,
}

impl SignEntity {
    pub fn side(&self, front: bool) -> &SignText {
        if front { &self.front } else { &self.back }
    }
    pub fn side_mut(&mut self, front: bool) -> &mut SignText {
        if front { &mut self.front } else { &mut self.back }
    }

    pub fn allow_op_features(&self) -> bool {
        self.allow_op_features
    }

    /// v1.13: about how many bytes it takes in the save.
    pub(in crate::world) fn saved_bytes(&self) -> usize {
        let more = |text: Option<String>| text.map_or(0, |t| t.len());
        text_to_string(&self.front).len()
            + text_to_string(&self.back).len()
            + more(styles_to_string(self))
            + more(sign_options(self, true, 0))
    }
}

/// The chiseled bookshelf's books and the last slot used (Java's
/// `lastInteractedSlot`, read by comparators).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bookshelf {
    pub books: [Option<Stack>; 6],
    pub last_slot: Option<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct WoodEntities {
    pub(in crate::world) signs: FxHashMap<IVec3, SignEntity>,
    /// As for command blocks, a sign placed or changed after the last
    /// level save must win over a removed sign's old command data there.
    pub(in crate::world) sign_revisions: FxHashMap<IVec3, u64>,
    /// An editor belongs to a live player in this level, never to a
    /// saved sign or a copy made by /clone.
    editors: FxHashMap<IVec3, (PlayerId, bool)>,
    pub(in crate::world) shelves: FxHashMap<IVec3, [Option<Stack>; 3]>,
    pub(in crate::world) bookshelves: FxHashMap<IVec3, Bookshelf>,
    /// Bumped on every change, so renderers can cache what they built.
    pub(super) version: u64,
}

impl WoodEntities {
    pub fn version(&self) -> u64 {
        self.version
    }
    pub fn signs(&self) -> impl Iterator<Item = (&IVec3, &SignEntity)> {
        self.signs.iter()
    }
    pub fn shelves(&self) -> impl Iterator<Item = (&IVec3, &[Option<Stack>; 3])> {
        self.shelves.iter()
    }
    pub fn sign(&self, p: IVec3) -> Option<&SignEntity> {
        self.signs.get(&p)
    }
    pub fn shelf(&self, p: IVec3) -> Option<&[Option<Stack>; 3]> {
        self.shelves.get(&p)
    }
    pub fn bookshelf(&self, p: IVec3) -> Option<&Bookshelf> {
        self.bookshelves.get(&p)
    }
}

// ---- Saving ---------------------------------------------------------------

fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<String> {
    if !s.is_ascii() || !s.len().is_multiple_of(2) {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect();
    String::from_utf8(bytes?).ok().filter(|t| t.chars().all(allowed))
}

fn text_to_string(t: &SignText) -> String {
    format!("{}:{}:{}", t.color as u8, t.glowing as u8, t.lines.iter().map(|l| hex(l)).collect::<Vec<_>>().join("."))
}

fn text_from_str(s: &str) -> Option<SignText> {
    let mut parts = s.splitn(3, ':');
    let color = *DyeColor::ALL.get(parts.next()?.parse::<usize>().ok()?)?;
    let glowing = parts.next()? == "1";
    let lines: Vec<String> = parts.next()?.split('.').map(unhex).collect::<Option<_>>()?;
    let lines: [String; 4] = lines.try_into().ok()?;
    Some(SignText { lines, color, glowing, ..SignText::default() })
}

/// v1.12 Track 6: a sign's styled lines, `front;back`, each side's four
/// lines hex-encoded component JSON (empty for a plain line) joined by
/// `.`; `None` when no line has styles.
fn styles_to_string(s: &SignEntity) -> Option<String> {
    if s.front.components.iter().chain(&s.back.components).all(Option::is_none) {
        return None;
    }
    let side = |t: &SignText| {
        t.components
            .iter()
            .map(|l| l.as_ref().map_or_else(String::new, |l| hex(&l.json.to_string())))
            .collect::<Vec<_>>()
    };
    Some(format!("{};{}", side(&s.front).join("."), side(&s.back).join(".")))
}

/// Reads [`styles_to_string`] onto a loaded sign: a line keeps the styles
/// only where its words still match the line's.
fn load_styles(sign: &mut SignEntity, body: &str) {
    let Some((front, back)) = body.split_once(';') else { return };
    for (side, lines) in [(&mut sign.front, front), (&mut sign.back, back)] {
        for (i, line) in lines.split('.').take(4).enumerate() {
            let Some(json) = (!line.is_empty()).then(|| unhex_any(line)).flatten() else { continue };
            let Ok(value) = serde_json::from_str(&json) else { continue };
            let previous = side.lines[i].clone();
            if side.set_message(i, value).is_some() && side.lines[i] != previous {
                side.set_message(i, Value::String(previous));
            }
        }
    }
}

/// Additive companion to the original plain and styled records. A LAN
/// replica receives the text only, never the ability to run its actions.
fn sign_options(s: &SignEntity, authoritative: bool, revision: u64) -> Option<String> {
    let enabled = authoritative && s.allow_op_features;
    if !enabled && revision == 0 && s.front.filtered.is_none() && s.back.filtered.is_none() {
        return None;
    }
    let filtered = |side: &SignText| {
        side.filtered.as_deref().map_or_else(String::new, |v| hex(&serde_json::to_string(v).unwrap()))
    };
    Some(format!("{};{};{};{revision}", enabled as u8, filtered(&s.front), filtered(&s.back)))
}

fn load_sign_options(sign: &mut SignEntity, body: &str, authoritative: bool) -> u64 {
    let mut fields = body.split(';');
    let (Some(enabled), Some(front), Some(back), Some(revision), None) =
        (fields.next(), fields.next(), fields.next(), fields.next().and_then(|s| s.parse().ok()), fields.next())
    else {
        return 0;
    };
    sign.allow_op_features = authoritative && enabled == "1";
    for (side, lines) in [(&mut sign.front, front), (&mut sign.back, back)] {
        if !lines.is_empty()
            && let Some(json) = unhex_any(lines)
            && let Ok(messages) = serde_json::from_str(&json)
        {
            side.set_filtered(messages);
        }
    }
    if authoritative { revision } else { 0 }
}

fn wood_entry(entry: &str) -> Option<(&str, IVec3, &str)> {
    let (head, body) = entry.split_once('=')?;
    let (tag, pos) = head.split_once(':')?;
    let mut coords = pos.split(',');
    let p = IVec3::new(coords.next()?.parse().ok()?, coords.next()?.parse().ok()?, coords.next()?.parse().ok()?);
    coords.next().is_none().then_some((tag, p, body))
}

/// Hex-encoded UTF-8 with no limit on the characters (component JSON).
fn unhex_any(s: &str) -> Option<String> {
    if !s.is_ascii() || !s.len().is_multiple_of(2) {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect();
    String::from_utf8(bytes?).ok()
}

fn stacks_to_string(s: &[Option<Stack>]) -> String {
    s.iter().map(|&s| stack_to_string(s)).collect::<Vec<_>>().join(",")
}

fn stacks_from_str<const N: usize>(s: &str) -> Option<[Option<Stack>; N]> {
    let parts: Vec<&str> = s.split(',').collect();
    if parts.len() != N {
        return None;
    }
    let mut out = [None; N];
    for (slot, part) in out.iter_mut().zip(parts) {
        *slot = stack_from_str(part)?;
    }
    Some(out)
}

impl World {
    pub fn wood_entities(&self) -> &WoodEntities {
        &self.wood
    }

    /// `s:x,y,z=front;back;waxed`, `h:x,y,z=items` and `b:x,y,z=books;last`
    /// entries joined by `|`, for the level file.
    pub fn wood_to_string(&self) -> String {
        self.wood_where(|_| true, true)
    }

    /// [`World::wood_to_string`]'s entries within `radius` of `at`, nearest
    /// first, up to `max_bytes` (long sign text could otherwise outgrow a
    /// LAN client's snapshot frame).
    pub fn wood_near(&self, at: glam::DVec3, radius: f64, max_bytes: usize) -> String {
        let distance = |p: &IVec3| (p.as_dvec3() + glam::DVec3::splat(0.5)).distance_squared(at);
        let all = self.wood_where(|p| distance(p) <= radius * radius, false);
        let mut entries: Vec<(f64, &str)> = all
            .split('|')
            .filter_map(|e| {
                let (_, p, _) = wood_entry(e)?;
                Some((distance(&p), e))
            })
            .collect();
        entries.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = String::new();
        for (_, entry) in entries {
            if out.len() + entry.len() + 1 > max_bytes {
                break;
            }
            if !out.is_empty() {
                out.push('|');
            }
            out.push_str(entry);
        }
        out
    }

    fn wood_where(&self, keep: impl Fn(&IVec3) -> bool, authoritative: bool) -> String {
        let pos = |p: &IVec3| format!("{},{},{}", p.x, p.y, p.z);
        let signs = self.wood.signs.iter().filter(|(p, _)| keep(p)).map(|(p, s)| {
            let mut plain =
                format!("s:{}={};{};{}", pos(p), text_to_string(&s.front), text_to_string(&s.back), s.waxed as u8);
            // v1.12 Track 6: a styled sign's styles follow in their own
            // `st` entry, which older builds skip.
            if let Some(styles) = styles_to_string(s) {
                plain.push_str(&format!("|st:{}={styles}", pos(p)));
            }
            let revision = if authoritative { self.wood.sign_revisions.get(p).copied().unwrap_or(0) } else { 0 };
            if let Some(options) = sign_options(s, authoritative, revision) {
                plain.push_str(&format!("|sx:{}={options}", pos(p)));
            }
            plain
        });
        let shelves = self
            .wood
            .shelves
            .iter()
            .filter(|(p, _)| keep(p))
            .map(|(p, items)| format!("h:{}={}", pos(p), stacks_to_string(items)));
        let books = self.wood.bookshelves.iter().filter(|(p, _)| keep(p)).map(|(p, b)| {
            format!("b:{}={};{}", pos(p), stacks_to_string(&b.books), b.last_slot.map_or(-1, |s| s as i32))
        });
        signs.chain(shelves).chain(books).collect::<Vec<_>>().join("|")
    }

    /// A LAN client: replaces its signs, shelves and chiseled bookshelves
    /// with the host's ([`World::wood_near`]).
    pub fn replace_wood(&mut self, text: &str) {
        self.wood.signs.clear();
        self.wood.sign_revisions.clear();
        self.wood.editors.clear();
        self.wood.shelves.clear();
        self.wood.bookshelves.clear();
        self.read_wood(text, false, None);
    }

    /// Restores entities saved by [`World::wood_to_string`]; malformed
    /// entries are skipped.
    pub fn load_wood(&mut self, text: &str) {
        self.read_wood(text, true, None);
    }

    /// The level file still owns this chunk, but a later region write
    /// may hold a different sign in the same spot. Only its newer signs
    /// participate in recovery, leaving all other wood state alone.
    pub(in crate::world) fn load_signs_after(&mut self, text: &str, generation: u64) {
        self.read_wood(text, true, Some(generation));
    }

    fn read_wood(&mut self, text: &str, authoritative: bool, after: Option<u64>) {
        let mut entries = text.split('|').filter_map(wood_entry).peekable();
        while let Some((tag, p, body)) = entries.next() {
            match tag {
                "s" => {
                    let parts: Vec<&str> = body.split(';').collect();
                    if let [front, back, waxed] = parts[..]
                        && let (Some(front), Some(back)) = (text_from_str(front), text_from_str(back))
                    {
                        // The plain, styled and optional entries belong
                        // together. Never attach an older sign's styles
                        // or permissions to a newer placement.
                        let mut sign = SignEntity { front, back, waxed: waxed == "1", allow_op_features: false };
                        if let Some((_, _, data)) = entries.next_if(|&(tag, q, _)| tag == "st" && q == p) {
                            load_styles(&mut sign, data);
                        }
                        let revision = entries
                            .next_if(|&(tag, q, _)| tag == "sx" && q == p)
                            .map_or(0, |(_, _, data)| load_sign_options(&mut sign, data, authoritative));
                        if after.is_some_and(|g| revision <= g)
                            || self.wood.sign_revisions.get(&p).is_some_and(|&later| later > revision)
                        {
                            continue;
                        }
                        self.wood.editors.remove(&p);
                        self.wood.signs.insert(p, sign);
                        if revision > 0 {
                            self.wood.sign_revisions.insert(p, revision);
                        }
                    }
                }
                "h" if after.is_none() => {
                    if let Some(items) = stacks_from_str::<3>(body) {
                        self.wood.shelves.insert(p, items);
                    }
                }
                "b" if after.is_none() => {
                    if let Some((books, last)) = body.split_once(';')
                        && let Some(books) = stacks_from_str::<6>(books)
                    {
                        let last_slot = last.parse::<i8>().ok().filter(|&s| (0..6).contains(&s)).map(|s| s as u8);
                        self.wood.bookshelves.insert(p, Bookshelf { books, last_slot });
                    }
                }
                _ => {}
            }
        }
        self.wood.version += 1;
    }

    fn sign_changed(&mut self, p: IVec3) {
        if self.writes_records() {
            self.wood.sign_revisions.insert(p, self.save_generation().saturating_add(1));
        }
        self.wood.version += 1;
    }

    fn fresh_sign(&mut self, p: IVec3) {
        self.wood.editors.remove(&p);
        self.wood.signs.insert(p, SignEntity::default());
        self.sign_changed(p);
    }

    /// Keeps the entity tables in step with a block change at `p`: a block
    /// that stays the same family keeps its entity (a sign that turns or
    /// fills with water, a shelf powered or chained); one that goes spills
    /// its items.
    pub(in crate::world) fn track_wood(&mut self, p: IVec3, old: Block, new: Block, side_effects: bool) {
        if old == new {
            return;
        }
        let family = |b: Block| -> u8 {
            if signs::sign(b).is_some() {
                1
            } else if shelves::shelf(b).is_some() {
                2
            } else if bookshelf::slots(b).is_some() {
                3
            } else {
                0
            }
        };
        let (was, is) = (family(old), family(new));
        if was == 2 || is == 2 {
            self.shelf_changed(p, old, new);
            if was != 2 {
                self.shelf_power(p);
            }
        }
        if was == is && (was != 2 || old.base() == new.base()) {
            // A rotation or water change keeps this block entity. A
            // different wood or mount is a new sign, with no old grant,
            // click commands or editor.
            if was == 1
                && let (Some(a), Some(b)) = (signs::sign(old), signs::sign(new))
                && (a.kind != b.kind || std::mem::discriminant(&a.mount) != std::mem::discriminant(&b.mount))
            {
                self.fresh_sign(p);
            }
            return;
        }
        match was {
            1 => {
                self.wood.signs.remove(&p);
                self.wood.sign_revisions.remove(&p);
                self.wood.editors.remove(&p);
            }
            2 => {
                // `Containers.dropContents`, which no rule gates (v1.0 R2).
                if let Some(items) = self.wood.shelves.remove(&p)
                    && side_effects
                {
                    self.drops.extend(items.into_iter().flatten().map(|s| (p, s)));
                }
            }
            3 => {
                if let Some(b) = self.wood.bookshelves.remove(&p)
                    && side_effects
                {
                    self.drops.extend(b.books.into_iter().flatten().map(|s| (p, s)));
                }
            }
            _ => {}
        }
        match is {
            1 => {
                self.fresh_sign(p);
                return;
            }
            2 => {
                self.wood.shelves.entry(p).or_default();
            }
            3 => {
                self.wood.bookshelves.entry(p).or_default();
            }
            _ => {}
        }
        self.wood.version += 1;
    }

    /// The sign at `p`, if there is one.
    pub fn sign_at(&self, p: IVec3) -> Option<(Sign, &SignEntity)> {
        let s = signs::sign(self.get_block(p)?)?;
        Some((s, self.wood.signs.get(&p)?))
    }

    /// v1.4 Track 5: replaces the whole sign at `p` (`/clone`).
    pub fn put_sign(&mut self, p: IVec3, entity: SignEntity) {
        if self.get_block(p).and_then(signs::sign).is_some() {
            self.wood.editors.remove(&p);
            self.wood.signs.insert(p, entity);
            self.sign_changed(p);
        }
    }

    pub fn editing_sign(&self, player: PlayerId, p: IVec3, front: bool) -> bool {
        self.wood.editors.get(&p) == Some(&(player, front))
    }

    pub(crate) fn other_sign_editor(&self, player: PlayerId, p: IVec3) -> bool {
        self.wood.editors.get(&p).is_some_and(|&(id, _)| id != player)
    }

    /// SignBlock.openTextEdit. At most one live editor per sign and one
    /// sign per player. Placement always opens the front.
    pub(crate) fn begin_sign_edit(&mut self, player: PlayerId, p: IVec3, front: bool) -> bool {
        if self.other_sign_editor(player, p)
            || self.sign_at(p).is_none_or(|(_, e)| e.waxed || !e.side(front).editable())
        {
            return false;
        }
        self.cancel_sign_edit(player);
        self.wood.editors.insert(p, (player, front));
        true
    }

    pub fn cancel_sign_edit(&mut self, player: PlayerId) {
        self.wood.editors.retain(|_, (id, _)| *id != player);
    }

    pub(crate) fn end_sign_edit(&mut self, player: PlayerId, p: IVec3, front: bool) -> bool {
        if !self.editing_sign(player, p, front) {
            return false;
        }
        self.wood.editors.remove(&p);
        true
    }

    /// SignBlockEntity.tick forgets an editor who left the level or
    /// walked too far away. Only open editors need checking.
    pub fn retain_sign_editors(&mut self, mut valid: impl FnMut(PlayerId, IVec3) -> bool) {
        self.wood.editors.retain(|&pos, (id, _)| self.wood.signs.contains_key(&pos) && valid(*id, pos));
    }

    pub fn wax_sign(&mut self, p: IVec3) -> bool {
        if self.get_block(p).and_then(signs::sign).is_none() {
            return false;
        }
        let entity = self.wood.signs.entry(p).or_default();
        if entity.waxed {
            return false;
        }
        entity.waxed = true;
        self.wood.editors.remove(&p);
        self.sign_changed(p);
        true
    }

    /// Java's `SignBlockEntity.updateSignText`: replaces one side's lines,
    /// keeping its colour and glow. Unprintable characters are dropped and
    /// lines are cut to [`MAX_LINE_CHARS`]. Waxed signs refuse.
    pub fn set_sign_text(&mut self, p: IVec3, front: bool, lines: [String; 4]) -> Result<(), &'static str> {
        if self.get_block(p).and_then(signs::sign).is_none() {
            return Err("there is no sign there");
        }
        let entity = self.wood.signs.entry(p).or_default();
        if entity.waxed {
            return Err("the sign is waxed");
        }
        let side = entity.side_mut(front);
        if !side.editable() {
            return Err("that side of the sign cannot be edited");
        }
        side.edit(lines);
        self.sign_changed(p);
        Ok(())
    }

    /// Changes one side of the sign at `p` with `f`; returns whether it
    /// changed (Java's `SignBlockEntity.updateText`).
    pub fn update_sign(&mut self, p: IVec3, front: bool, f: impl FnOnce(&mut SignText)) -> bool {
        let Some(entity) = self.wood.signs.get_mut(&p) else { return false };
        if entity.waxed {
            return false;
        }
        let side = entity.side_mut(front);
        let before = side.clone();
        f(side);
        let changed = *side != before;
        if changed {
            self.sign_changed(p);
        }
        changed
    }
}
