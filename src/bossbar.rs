//! v1.5 Track 3: custom boss bars (`CustomBossEvents`, `CustomBossEvent`,
//! `BossEvent`), which `/bossbar` makes and the HUD draws under the
//! dragon's and withers' bars (`BossHealthOverlay`).
//!
//! The world saves them as Java's `CustomBossEvents` saved data does, as
//! one line of SNBT, except that `Players` lists names rather than UUIDs.
//! What one player sees ([`BossBars::shown_to`]) is in the order the bars
//! reached them, as Java's client keeps its bars in the order the server
//! added them; after loading, that is Java's `HashMap` order of the ids,
//! the order `onPlayerConnect` adds them in.

use serde_json::{Value, json};

use crate::nbt::{self, Compound, Tag};
use crate::text::Text;

/// `BossEvent.BossBarColor`, in Java's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    Pink,
    Blue,
    Red,
    Green,
    Yellow,
    Purple,
    White,
}

impl Color {
    pub const ALL: [Color; 7] =
        [Color::Pink, Color::Blue, Color::Red, Color::Green, Color::Yellow, Color::Purple, Color::White];

    pub fn name(self) -> &'static str {
        ["pink", "blue", "red", "green", "yellow", "purple", "white"][self as usize]
    }

    pub fn from_name(name: &str) -> Option<Color> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }

    /// The bar's fill and its dark background, drawn as plain colour (the
    /// game ships no copy of Java's sprites).
    pub fn rgb(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Color::Pink => ([236, 0, 184], [74, 0, 57]),
            Color::Blue => ([0, 183, 236], [0, 57, 74]),
            Color::Red => ([236, 58, 0], [74, 18, 0]),
            Color::Green => ([29, 236, 0], [9, 74, 0]),
            Color::Yellow => ([233, 236, 0], [73, 74, 0]),
            Color::Purple => ([123, 0, 236], [38, 0, 74]),
            Color::White => ([236, 236, 236], [74, 74, 74]),
        }
    }
}

/// `BossEvent.BossBarOverlay`, in Java's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Progress,
    Notched6,
    Notched10,
    Notched12,
    Notched20,
}

impl Style {
    pub const ALL: [Style; 5] =
        [Style::Progress, Style::Notched6, Style::Notched10, Style::Notched12, Style::Notched20];

    pub fn name(self) -> &'static str {
        ["progress", "notched_6", "notched_10", "notched_12", "notched_20"][self as usize]
    }

    pub fn from_name(name: &str) -> Option<Style> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// How many segments the notched overlay divides the bar into.
    pub fn segments(self) -> u32 {
        [1, 6, 10, 12, 20][self as usize]
    }
}

/// One `CustomBossEvent`.
#[derive(Clone, Debug, PartialEq)]
pub struct BossBar {
    /// `minecraft:id`.
    pub id: String,
    /// v1.8 Track 5: the name with its styles.
    pub name: Text,
    pub color: Color,
    pub style: Style,
    pub value: i32,
    pub max: i32,
    pub visible: bool,
    /// Who sees it (online or not), and when it reached them.
    pub players: Vec<(String, u64)>,
    pub darken_screen: bool,
    pub play_boss_music: bool,
    pub create_world_fog: bool,
}

impl BossBar {
    /// `CustomBossEvent`'s defaults.
    pub fn new(id: &str, name: impl Into<Text>) -> Self {
        Self {
            id: id.to_string(),
            name: name.into(),
            color: Color::White,
            style: Style::Progress,
            value: 0,
            max: 100,
            visible: true,
            players: Vec::new(),
            darken_screen: false,
            play_boss_music: false,
            create_world_fog: false,
        }
    }

    /// `getDisplayName`'s text.
    pub fn display_name(&self) -> String {
        format!("[{}]", self.name)
    }

    /// `getDisplayName` with its styles: the name in square brackets,
    /// with the bar's id as its hover text.
    pub fn display_text(&self) -> Text {
        let hover =
            crate::text::Style::default().with_hover(crate::text::HoverEvent::ShowText(Text::plain(self.id.as_str())));
        Text::translate("[%s]", std::slice::from_ref(&self.name), &hover)
    }

    /// `Mth.clamp((float) value / max, 0, 1)`.
    pub fn progress(&self) -> f32 {
        if self.max == 0 {
            return if self.value > 0 { 1.0 } else { 0.0 };
        }
        (self.value as f32 / self.max as f32).clamp(0.0, 1.0)
    }

    pub fn set_value(&mut self, value: i32) {
        self.value = value;
    }

    pub fn set_max(&mut self, max: i32) {
        self.max = max;
    }

    pub fn has(&self, player: &str) -> bool {
        self.players.iter().any(|(p, _)| p == player)
    }

    fn save(&self) -> Compound {
        let mut c = Compound::new();
        c.put("Name", crate::text::to_tag(&self.name));
        c.put("Visible", Tag::bool(self.visible));
        c.put("Value", Tag::Int(self.value));
        c.put("Max", Tag::Int(self.max));
        c.put("Color", Tag::string(self.color.name()));
        c.put("Overlay", Tag::string(self.style.name()));
        c.put("DarkenScreen", Tag::bool(self.darken_screen));
        c.put("PlayBossMusic", Tag::bool(self.play_boss_music));
        c.put("CreateWorldFog", Tag::bool(self.create_world_fog));
        c.put("Players", Tag::List(self.players.iter().map(|(p, _)| Tag::string(p.clone())).collect()));
        c
    }

    fn load(id: &str, c: &Compound) -> Self {
        let mut bar = BossBar::new(id, c.get("Name").and_then(crate::text::from_tag).unwrap_or_default());
        bar.visible = c.boolean("Visible").unwrap_or(false);
        bar.value = c.int("Value").unwrap_or(0);
        bar.max = c.int("Max").unwrap_or(100);
        bar.color = c.string("Color").and_then(Color::from_name).unwrap_or(Color::White);
        bar.style = c.string("Overlay").and_then(Style::from_name).unwrap_or(Style::Progress);
        bar.darken_screen = c.boolean("DarkenScreen").unwrap_or(false);
        bar.play_boss_music = c.boolean("PlayBossMusic").unwrap_or(false);
        bar.create_world_fog = c.boolean("CreateWorldFog").unwrap_or(false);
        for p in c.list("Players").unwrap_or_default() {
            if let Tag::String(name) = p
                && !bar.has(name)
            {
                bar.players.push((name.clone(), 0));
            }
        }
        bar
    }
}

/// A bar as one player's HUD draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub id: String,
    pub name: Text,
    pub color: Color,
    pub style: Style,
    pub progress: f32,
}

impl Shown {
    /// The LAN snapshot's form: `[id, name, color, style, progress]`.
    pub fn to_json(&self) -> Value {
        let name = crate::text::to_json(&self.name);
        json!([self.id, name, self.color as u8, self.style as u8, (self.progress * 1000.0).round() / 1000.0])
    }

    pub fn from_json(v: &Value) -> Option<Shown> {
        Some(Shown {
            id: v.get(0)?.as_str()?.to_string(),
            name: crate::text::from_json(v.get(1)?)?,
            color: *Color::ALL.get(v.get(2)?.as_u64()? as usize)?,
            style: *Style::ALL.get(v.get(3)?.as_u64()? as usize)?,
            progress: (v.get(4)?.as_f64()? as f32).clamp(0.0, 1.0),
        })
    }
}

/// `CustomBossEvents`: every custom bar of the world.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BossBars {
    pub bars: Vec<BossBar>,
    /// The next stamp for a bar reaching a player.
    next: u64,
}

/// Java's `Identifier.hashCode`.
fn id_hash(id: &str) -> i32 {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    nbt::java_hash(ns).wrapping_mul(31).wrapping_add(nbt::java_hash(path))
}

impl BossBars {
    pub fn get(&self, id: &str) -> Option<&BossBar> {
        self.bars.iter().find(|b| b.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut BossBar> {
        self.bars.iter_mut().find(|b| b.id == id)
    }

    pub fn len(&self) -> usize {
        self.bars.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bars.is_empty()
    }

    /// `create`: `false` when the id is taken.
    pub fn add(&mut self, id: &str, name: impl Into<Text>) -> bool {
        if self.get(id).is_some() {
            return false;
        }
        self.bars.push(BossBar::new(id, name));
        true
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.bars.len();
        self.bars.retain(|b| b.id != id);
        self.bars.len() != before
    }

    /// `getEvents`: the bars in Java's `HashMap` order of their ids.
    pub fn in_java_order(&self) -> Vec<&BossBar> {
        let hashes: Vec<i32> = self.bars.iter().map(|b| id_hash(&b.id)).collect();
        nbt::hash_map_order(&hashes).into_iter().map(|i| &self.bars[i]).collect()
    }

    fn stamp(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// `ServerBossEvent.addPlayer`.
    pub fn add_player(&mut self, id: &str, player: &str) {
        let stamp = self.stamp();
        if let Some(bar) = self.get_mut(id)
            && !bar.has(player)
        {
            bar.players.push((player.to_string(), stamp));
        }
    }

    pub fn remove_player(&mut self, id: &str, player: &str) {
        if let Some(bar) = self.get_mut(id) {
            bar.players.retain(|(p, _)| p != player);
        }
    }

    /// `setVisible`: a bar shown again reaches its players anew, after the
    /// bars they already see.
    pub fn set_visible(&mut self, id: &str, visible: bool) {
        let Some(i) = self.bars.iter().position(|b| b.id == id) else { return };
        if visible && !self.bars[i].visible {
            for n in 0..self.bars[i].players.len() {
                let stamp = self.stamp();
                self.bars[i].players[n].1 = stamp;
            }
        }
        self.bars[i].visible = visible;
    }

    /// The visible bars `player` sees, in the order they reached them.
    pub fn shown_to(&self, player: &str) -> Vec<Shown> {
        let mut seen: Vec<(u64, Shown)> = self
            .bars
            .iter()
            .filter(|b| b.visible)
            .filter_map(|b| {
                let (_, stamp) = b.players.iter().find(|(p, _)| p == player)?;
                let shown = Shown {
                    id: b.id.clone(),
                    name: b.name.clone(),
                    color: b.color,
                    style: b.style,
                    progress: b.progress(),
                };
                Some((*stamp, shown))
            })
            .collect();
        seen.sort_by_key(|(stamp, _)| *stamp);
        seen.into_iter().map(|(_, s)| s).collect()
    }

    /// One line of SNBT, as `CustomBossEvents.save` writes it.
    pub fn serialize(&self) -> String {
        let all: Compound = self.bars.iter().map(|b| (b.id.clone(), Tag::Compound(b.save()))).collect();
        Tag::Compound(all).to_snbt()
    }

    /// Reads [`BossBars::serialize`]; the bars reach their players in
    /// Java's `HashMap` order.
    pub fn deserialize(text: &str) -> Self {
        let mut out = Self::default();
        let Ok(Tag::Compound(all)) = nbt::parse(text) else { return out };
        for (id, data) in all.iter() {
            if let Tag::Compound(c) = data {
                out.bars.push(BossBar::load(id, c));
            }
        }
        let order: Vec<String> = out.in_java_order().iter().map(|b| b.id.clone()).collect();
        for id in order {
            let i = out.bars.iter().position(|b| b.id == id).unwrap_or(0);
            for n in 0..out.bars[i].players.len() {
                let stamp = out.stamp();
                out.bars[i].players[n].1 = stamp;
            }
        }
        out
    }
}

/// `LerpingBossEvent`: the client eases a bar's fill to a new value over
/// 100 ms.
#[derive(Clone, Debug, Default)]
pub struct Lerping {
    /// Per bar id: where it eases from, to, and the seconds since.
    bars: Vec<(String, f32, f32, f32)>,
    last: Option<std::time::Instant>,
}

impl Lerping {
    /// [`Lerping::update`] with the time since the last frame.
    pub fn at(&mut self, shown: &[Shown], now: std::time::Instant) -> Vec<f32> {
        let dt = self.last.map_or(0.0, |t| now.saturating_duration_since(t).as_secs_f32());
        self.last = Some(now);
        self.update(shown, dt)
    }

    /// The fills to draw for `shown`, `dt` seconds after the last call.
    pub fn update(&mut self, shown: &[Shown], dt: f32) -> Vec<f32> {
        self.bars.retain(|(id, ..)| shown.iter().any(|s| &s.id == id));
        shown
            .iter()
            .map(|s| {
                let Some(entry) = self.bars.iter_mut().find(|(id, ..)| *id == s.id) else {
                    self.bars.push((s.id.clone(), s.progress, s.progress, 1.0));
                    return s.progress;
                };
                entry.3 += dt;
                let current = entry.1 + (entry.2 - entry.1) * (entry.3 / 0.1).clamp(0.0, 1.0);
                if entry.2 != s.progress {
                    (entry.1, entry.2, entry.3) = (current, s.progress, 0.0);
                    return current;
                }
                current
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_save_and_load() {
        let mut bars = BossBars::default();
        assert!(bars.add("minecraft:a", "Alpha"));
        assert!(!bars.add("minecraft:a", "Again"));
        bars.add("minecraft:b", "Beta");
        let b = bars.get_mut("minecraft:b").unwrap();
        (b.color, b.style, b.value, b.max) = (Color::Red, Style::Notched10, 3, 7);
        bars.add_player("minecraft:b", "Ada");
        bars.set_visible("minecraft:a", false);
        let loaded = BossBars::deserialize(&bars.serialize());
        let b = loaded.get("minecraft:b").unwrap();
        assert_eq!((b.color, b.style, b.value, b.max, b.has("Ada")), (Color::Red, Style::Notched10, 3, 7, true));
        assert!(!loaded.get("minecraft:a").unwrap().visible);
        assert_eq!(loaded.shown_to("Ada").len(), 1);
        assert!(bars.serialize().contains("Overlay:\"notched_10\""));
    }

    #[test]
    fn shown_bars_keep_the_order_they_arrived_in() {
        let mut bars = BossBars::default();
        bars.add("minecraft:a", "A");
        bars.add("minecraft:b", "B");
        bars.add_player("minecraft:b", "Ada");
        bars.add_player("minecraft:a", "Ada");
        let ids = |bars: &BossBars| bars.shown_to("Ada").into_iter().map(|s| s.id).collect::<Vec<_>>();
        assert_eq!(ids(&bars), ["minecraft:b", "minecraft:a"]);
        bars.set_visible("minecraft:b", false);
        bars.set_visible("minecraft:b", true);
        assert_eq!(ids(&bars), ["minecraft:a", "minecraft:b"]);
    }

    #[test]
    fn progress_clamps_and_eases() {
        let mut bar = BossBar::new("minecraft:x", "X");
        bar.value = 150;
        assert_eq!(bar.progress(), 1.0);
        bar.value = 25;
        assert_eq!(bar.progress(), 0.25);
        let mut lerp = Lerping::default();
        let mut s =
            Shown { id: "x".into(), name: "X".into(), color: Color::White, style: Style::Progress, progress: 0.0 };
        assert_eq!(lerp.update(std::slice::from_ref(&s), 0.0), [0.0]);
        s.progress = 1.0;
        lerp.update(std::slice::from_ref(&s), 0.0);
        let half = lerp.update(std::slice::from_ref(&s), 0.05)[0];
        assert!((half - 0.5).abs() < 1e-4, "{half}");
        assert_eq!(lerp.update(std::slice::from_ref(&s), 0.1), [1.0]);
    }

    #[test]
    fn shown_bars_cross_the_wire() {
        let s = Shown {
            id: "minecraft:x".into(),
            name: "X".into(),
            color: Color::Blue,
            style: Style::Notched6,
            progress: 0.5,
        };
        assert_eq!(Shown::from_json(&s.to_json()), Some(s));
    }
}
