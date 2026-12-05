//! v1.4 Track 1: Java's Statistics screen (`StatsScreen`): the General,
//! Items and Mobs tabs over the player's statistics. A LAN guest asks the
//! host for its own when the screen opens, as Java's client asks the server.

use super::Game;
use super::gui::{self, FOOTER, GAP, GREY, Look, Rect, Screen, Size, Step, Widget, style};
use crate::inventory::Stack;
use crate::item::Item;
use crate::render::ui::{Color, Ui, WHITE, rgb};
use voxelcraft::session::stats::{Custom, Format, Stats, Type, registry};

/// Java's tab bar height, and the lists' row width.
const TAB_H: f32 = 24.0;
const ROW_W: f32 = 280.0;
/// `-4539718` and `-8355712`: every second row, and a mob without kills.
const SHADED: Color = rgb(0xBABABA);

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum Tab {
    #[default]
    General,
    Items,
    Mobs,
}

impl Tab {
    const ALL: [Tab; 3] = [Tab::General, Tab::Items, Tab::Mobs];

    fn title(self) -> &'static str {
        match self {
            Tab::General => "General",
            Tab::Items => "Items",
            Tab::Mobs => "Mobs",
        }
    }

    fn row_height(self) -> f32 {
        match self {
            Tab::General => 14.0,
            Tab::Items => 22.0,
            Tab::Mobs => 36.0,
        }
    }
}

/// The Items tab's columns, with Java's names and an original pictogram.
const COLUMNS: [(Type, &str, [&str; 10]); 6] = [
    (
        Type::Mined,
        "Times Mined",
        [
            "..#####...",
            "....#####.",
            "......###.",
            ".....#.##.",
            "....#..##.",
            "...#...##.",
            "..#.....#.",
            ".#........",
            "#.........",
            "..........",
        ],
    ),
    (
        Type::Broken,
        "Times Broken",
        [
            "..####....",
            "....##.##.",
            "......###.",
            "........#.",
            "....#..##.",
            "...#...##.",
            "........#.",
            ".##.......",
            "#.........",
            "..........",
        ],
    ),
    (
        Type::Crafted,
        "Times Crafted",
        [
            "##########",
            "#..#..#..#",
            "#..#..#..#",
            "##########",
            "#..#..#..#",
            "#..#..#..#",
            "##########",
            "#..#..#..#",
            "#..#..#..#",
            "##########",
        ],
    ),
    (
        Type::Used,
        "Times Used",
        [
            "...##.....",
            "...##.....",
            "...##.....",
            "...####...",
            "...######.",
            "##.######.",
            "########..",
            ".#######..",
            "..######..",
            "...####...",
        ],
    ),
    (
        Type::PickedUp,
        "Picked Up",
        [
            "....##....",
            "...####...",
            "..######..",
            ".########.",
            "....##....",
            "....##....",
            "....##....",
            "..........",
            "##......##",
            "##########",
        ],
    ),
    (
        Type::Dropped,
        "Dropped",
        [
            "....##....",
            "....##....",
            "....##....",
            ".########.",
            "..######..",
            "...####...",
            "....##....",
            "..........",
            "##......##",
            "##########",
        ],
    ),
];

/// A column's right edge in a row (`getColumnX`).
fn column_x(column: usize) -> f32 {
    75.0 + 40.0 * column as f32
}

/// One item's statistics: its registry position, what shows it, and a
/// value for each column (none for an item that can't be mined).
struct ItemRow {
    id: u16,
    item: Option<Item>,
    values: [Option<u32>; 6],
}

struct MobRow {
    name: &'static str,
    kills: u32,
    killed_by: u32,
}

/// The lists, made once when the statistics arrive.
struct Lists {
    general: Vec<(&'static str, String)>,
    items: Vec<ItemRow>,
    mobs: Vec<MobRow>,
    /// The sorted column, and Java's order: -1 descending, 1 ascending.
    sort: Option<(usize, i8)>,
}

impl Lists {
    fn new(stats: &Stats) -> Self {
        let r = registry();
        let mut general: Vec<_> =
            Custom::ALL.iter().map(|s| (s.label(), s.format().text(stats.get(*s)))).collect::<Vec<_>>();
        general.sort_by_key(|(label, _)| *label);
        let mut ids: std::collections::BTreeSet<u16> =
            COLUMNS[1..].iter().flat_map(|c| stats.entries(c.0)).map(|(id, _)| id).collect();
        // A mined block shows as its item, and never as air.
        ids.extend(stats.entries(Type::Mined).filter_map(|(block, _)| r.blocks[usize::from(block)].1));
        let items = (ids.into_iter())
            .map(|id| ItemRow {
                id,
                item: r.shown(id),
                values: std::array::from_fn(|c| match COLUMNS[c].0 {
                    Type::Mined => r.items[usize::from(id)].1.map(|block| stats.counted(Type::Mined, block)),
                    of => Some(stats.counted(of, id)),
                }),
            })
            .collect();
        let mobs = (r.entities.iter().enumerate())
            .map(|(i, (_, name))| MobRow {
                name,
                kills: stats.counted(Type::Killed, i as u16),
                killed_by: stats.counted(Type::KilledBy, i as u16),
            })
            .filter(|m| m.kills > 0 || m.killed_by > 0)
            .collect();
        Self { general, items, mobs, sort: None }
    }

    /// `sortByColumn`: descending, then ascending, then left as it is.
    fn sort_by(&mut self, column: usize) {
        self.sort = match self.sort {
            Some((c, -1)) if c == column => Some((column, 1)),
            Some((c, _)) if c == column => None,
            _ => Some((column, -1)),
        };
        let Some((_, order)) = self.sort else { return };
        self.items.sort_by(|a, b| {
            let key = |row: &ItemRow| (row.values[column].map_or(-1, i64::from), row.id);
            if order < 0 { key(b).cmp(&key(a)) } else { key(a).cmp(&key(b)) }
        });
    }

    fn empty(&self, tab: Tab) -> bool {
        match tab {
            Tab::General => false,
            Tab::Items => self.items.is_empty(),
            Tab::Mobs => self.mobs.is_empty(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Id {
    Tab(Tab),
    Sort(usize),
    Row(usize),
    Done,
}

#[derive(Default)]
pub(super) struct Statistics {
    tab: Tab,
    /// None until a LAN guest's host has answered.
    lists: Option<Lists>,
    /// The host has been asked.
    asked: bool,
    /// The highlighted row of the General or Mobs list.
    selected: Option<usize>,
    /// v1.5 Track 5: the split-screen player whose statistics these are
    /// (`None`: the player at the keyboard).
    player: Option<String>,
}

impl Statistics {
    pub(super) fn new(game: &Game) -> Self {
        Self::of((game.lan.client.is_none()).then_some(&game.session.stats))
    }

    fn of(stats: Option<&Stats>) -> Self {
        Self { lists: stats.map(Lists::new), ..Self::default() }
    }

    /// v1.5 Track 5: split-screen player `name`'s own statistics, in their
    /// view. They play on this computer, so the screen has them at once,
    /// as of when it opened (Java's `StatsScreen` shows the one answer to
    /// its request).
    pub(super) fn of_player(game: &Game, name: &str) -> Self {
        let stats = game.agents.players.get(name).map(|bot| &bot.agent.session.stats);
        Self { player: Some(name.to_string()), ..Self::of(stats) }
    }

    /// The screen at a tab, for captures.
    pub(super) fn at(mut self, tab: Tab) -> Self {
        self.tab = tab;
        self
    }

    /// Java's tab buttons: `min(400, width) - 28` split evenly, centred.
    fn tab_rects(sw: f32) -> [Rect; 3] {
        let w = (((sw.min(400.0) - 28.0) / 3.0) / 2.0).floor() * 2.0;
        let left = ((sw - w * 3.0) / 2.0).floor();
        std::array::from_fn(|i| [left + i as f32 * w, 0.0, w, TAB_H])
    }

    fn usable(&self, tab: Tab) -> bool {
        self.lists.as_ref().map_or(tab == Tab::General, |l| !l.empty(tab))
    }

    fn rows(&self) -> usize {
        self.lists.as_ref().map_or(0, |l| match self.tab {
            Tab::General => l.general.len(),
            Tab::Items => l.items.len(),
            Tab::Mobs => l.mobs.len(),
        })
    }

    fn pictogram(ui: &mut Ui, x: f32, y: f32, art: &[&str; 10]) {
        for (j, line) in art.iter().enumerate() {
            for (i, _) in line.bytes().enumerate().filter(|(_, b)| *b == b'#') {
                ui.rect(x + 4.0 + i as f32, y + 4.0 + j as f32, 1.0, 1.0, WHITE);
            }
        }
    }
}

impl Screen<Game> for Statistics {
    type Id = Id;

    fn title(&self, _: &Game) -> String {
        // The tab bar takes the header's place.
        String::new()
    }

    fn widgets(&self, _: &Game, (sw, sh): Size) -> Vec<Widget<Id>> {
        let mut out: Vec<_> = (Tab::ALL.iter().zip(Self::tab_rects(sw)))
            .map(|(&tab, rect)| {
                let widget = Widget::custom(Id::Tab(tab), rect).enabled(self.usable(tab));
                if self.lists.is_some() && !self.usable(tab) { widget.tooltip("No statistics found.") } else { widget }
            })
            .collect();
        let left = ((sw - ROW_W) / 2.0).floor();
        let h = self.tab.row_height();
        let mut top = TAB_H + 2.0;
        if self.tab == Tab::Items && self.rows() > 0 {
            for (i, (_, name, _)) in COLUMNS.iter().enumerate() {
                let rect = [left + 2.0 + column_x(i) - 18.0, top + 3.0, 18.0, 18.0];
                out.push(Widget::custom(Id::Sort(i), rect).tooltip(*name).scrolling());
            }
            top += h;
        }
        for i in 0..self.rows() {
            let y = top + i as f32 * h;
            let item = self.lists.as_ref().filter(|_| self.tab == Tab::Items).map(|l| &l.items[i]);
            out.push(match item {
                Some(row) => {
                    let name = match row.item {
                        Some(item) => super::capitalize(Stack::new(item, 1).display_name()),
                        None => super::capitalize(&registry().items[usize::from(row.id)].0.replace('_', " ")),
                    };
                    Widget::custom(Id::Row(i), [left + 2.0, y + 2.0, 18.0, 18.0]).tooltip(name).scrolling()
                }
                None => Widget::custom(Id::Row(i), [left, y, ROW_W, h]).scrolling(),
            });
        }
        out.push(Widget::button(
            Id::Done,
            [((sw - 200.0) / 2.0).floor(), sh - FOOTER + 7.0, 200.0, gui::BUTTON_H],
            "Done",
        ));
        out
    }

    fn activate(&mut self, _: &mut Game, id: Id) -> Step<Game> {
        match id {
            Id::Done => return Step::Pop,
            // A fresh screen starts the tab's list at its top.
            Id::Tab(tab) => {
                let lists = self.lists.take();
                return Step::replace(Self {
                    tab,
                    lists,
                    asked: self.asked,
                    selected: None,
                    player: self.player.clone(),
                });
            }
            Id::Sort(column) => {
                if let Some(lists) = &mut self.lists {
                    lists.sort_by(column);
                }
            }
            Id::Row(_) => {}
        }
        Step::Stay
    }

    /// Focusing a tab shows it, as Java's tab bar does.
    fn focus(&mut self, _: &mut Game, id: Id) {
        match id {
            Id::Tab(tab) => {
                self.selected = None;
                self.tab = tab;
            }
            Id::Row(i) => self.selected = Some(i),
            _ => {}
        }
    }

    fn initial_focus(&self) -> Option<Id> {
        Some(Id::Tab(self.tab))
    }

    fn tick(&mut self, game: &mut Game) -> Step<Game> {
        if self.lists.is_some() {
            return Step::Stay;
        }
        if let Some(name) = &self.player {
            self.lists = game.agents.players.get(name).map(|bot| Lists::new(&bot.agent.session.stats));
        } else if game.lan.client.is_none() {
            self.lists = Some(Lists::new(&game.session.stats));
        } else if !std::mem::replace(&mut self.asked, true) {
            game.lan.statistics = None;
            game.lan_command("statistics");
        } else {
            self.lists = game.lan.statistics.take().as_ref().map(Lists::new);
        }
        Step::Stay
    }

    fn list(&self, _: &Game, (sw, sh): Size) -> Option<Rect> {
        let left = ((sw - ROW_W) / 2.0).floor();
        Some([left, TAB_H, ROW_W + 14.0, sh - FOOTER - TAB_H - GAP])
    }

    fn list_shade(&self) -> bool {
        false
    }

    fn scroll_step(&self) -> f32 {
        self.tab.row_height()
    }

    fn draw(&self, _: &Game, ui: &mut Ui, (sw, sh): Size, _: f32) {
        let bar = Self::tab_rects(sw);
        let (first, last) = (bar[0][0], bar[2][0] + bar[2][2]);
        ui.rect(0.0, TAB_H - 2.0, first, 2.0, [0.0, 0.0, 0.0, 0.6]);
        ui.rect(last, TAB_H - 2.0, sw - last, 2.0, [0.0, 0.0, 0.0, 0.6]);
        ui.rect(0.0, sh - FOOTER, sw, 2.0, [0.0, 0.0, 0.0, 0.6]);
        if self.lists.is_none() {
            let text = "Retrieving statistics...";
            ui.text(((sw - Ui::text_width(text)) / 2.0).floor(), ((sh - 8.0) / 2.0).floor(), text, WHITE);
        }
    }

    fn draw_custom(&self, game: &Game, ui: &mut Ui, id: Id, [x, y, w, h]: Rect, look: Look) {
        let color = |shaded: bool| if shaded { SHADED } else { WHITE };
        let Some(lists) = &self.lists else {
            if let Id::Tab(tab) = id {
                gui::draw_tab(ui, [x, y, w, h], tab.title(), tab == self.tab, look);
            }
            return;
        };
        match id {
            Id::Tab(tab) => gui::draw_tab(ui, [x, y, w, h], tab.title(), tab == self.tab, look),
            Id::Sort(column) => {
                if look.hot() {
                    style::slot(ui, x, y);
                } else {
                    style::inset(ui, x, y, w, h, 0x4A4A4A);
                }
                Self::pictogram(ui, x, y, &COLUMNS[column].2);
                // The arrow between this column and the one before it.
                if let Some((_, order)) = lists.sort.filter(|s| s.0 == column) {
                    for i in 0..5 {
                        let row = if order > 0 { i } else { 4 - i };
                        let half = row as f32;
                        ui.rect(x - 9.0 - half, y + 6.0 + i as f32, 1.0 + 2.0 * half, 1.0, WHITE);
                    }
                }
            }
            Id::Row(i) => match self.tab {
                Tab::Items => {
                    let row = &lists.items[i];
                    style::slot(ui, x, y);
                    if let Some(item) = row.item {
                        let bot = self.player.as_ref().and_then(|name| game.agents.players.get(name));
                        let dial = game.dial_of(bot.map_or(&game.session.player, |b| &b.agent.session.player));
                        super::hud::draw_stack(ui, x + 1.0, y + 1.0, Stack::new(item, 1), false, dial);
                    }
                    if look.focused {
                        gui::focus_frame(ui, [x, y, w, h]);
                    }
                    for (c, value) in row.values.iter().enumerate() {
                        let text = value.map_or_else(|| "-".to_string(), |v| Format::Count.text(v));
                        // The header is the list's first row.
                        let colour = color(i % 2 == 0);
                        ui.text(x + column_x(c) - Ui::text_width(&text), y + 5.0, &text, colour);
                    }
                }
                Tab::General => {
                    self.draw_selection(ui, i, [x, y, w, h]);
                    let (label, value) = &lists.general[i];
                    let colour = color(i % 2 == 1);
                    ui.text(x + 4.0, y + 3.0, label, colour);
                    ui.text(x + w - 6.0 - Ui::text_width(value), y + 3.0, value, colour);
                }
                Tab::Mobs => {
                    self.draw_selection(ui, i, [x, y, w, h]);
                    let mob = &lists.mobs[i];
                    let (kills, killed_by) = mob.texts();
                    let grey = |n: u32| if n > 0 { SHADED } else { rgb(0x808080) };
                    ui.text(x + 4.0, y + 3.0, mob.name, WHITE);
                    ui.text(x + 14.0, y + 12.0, &kills, grey(mob.kills));
                    ui.text(x + 14.0, y + 21.0, &killed_by, grey(mob.killed_by));
                }
            },
            Id::Done => {}
        }
    }
}

impl Statistics {
    /// `ObjectSelectionList`'s highlight: a black row in a grey outline.
    fn draw_selection(&self, ui: &mut Ui, row: usize, [x, y, w, h]: Rect) {
        if self.selected == Some(row) {
            ui.rect(x, y, w, h, GREY);
            ui.rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, [0.0, 0.0, 0.0, 1.0]);
        }
    }
}

impl MobRow {
    fn texts(&self) -> (String, String) {
        let Self { name, kills, killed_by } = self;
        (
            match kills {
                0 => format!("You have never killed {name}"),
                n => format!("You killed {n} {name}"),
            },
            match killed_by {
                0 => format!("You have never been killed by {name}"),
                n => format!("{name} killed you {n} time(s)"),
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxelcraft::entity::MobKind;
    use voxelcraft::session::events::PlayerEvent;
    use voxelcraft::world::block::Block;

    fn stats() -> Stats {
        let mut s = Stats::default();
        for _ in 0..3 {
            s.record(&PlayerEvent::Mined(Block::STONE));
        }
        s.record(&PlayerEvent::Mined(Block::DIRT));
        s.record(&PlayerEvent::Crafted(Item::STICK, 4));
        s.record(&PlayerEvent::Killed(MobKind::Zombie));
        s.record(&PlayerEvent::KilledBy(MobKind::Skeleton));
        s
    }

    fn names(lists: &Lists) -> Vec<&'static str> {
        lists.items.iter().map(|r| registry().items[usize::from(r.id)].0).collect()
    }

    #[test]
    fn items_sort_down_then_up_then_keep_their_order() {
        let mut lists = Lists::new(&stats());
        assert_eq!(names(&lists), ["stone", "dirt", "stick"]);
        lists.sort_by(0);
        assert_eq!((names(&lists), lists.sort), (vec!["stone", "dirt", "stick"], Some((0, -1))));
        lists.sort_by(0);
        assert_eq!((names(&lists), lists.sort), (vec!["stick", "dirt", "stone"], Some((0, 1))));
        lists.sort_by(0);
        assert_eq!((names(&lists), lists.sort), (vec!["stick", "dirt", "stone"], None));
        lists.sort_by(2);
        assert_eq!(names(&lists)[0], "stick");
        // Only blocks can be mined.
        assert_eq!(lists.items[0].values[0], None);
        assert!(lists.items.iter().all(|r| r.item.is_some()));
    }

    #[test]
    fn the_lists_show_javas_rows() {
        let lists = Lists::new(&stats());
        assert_eq!(lists.general.len(), Custom::ALL.len());
        assert!(lists.general.is_sorted_by_key(|g| g.0));
        let texts: Vec<_> = lists.mobs.iter().map(MobRow::texts).collect();
        assert!(texts.contains(&("You killed 1 Zombie".into(), "You have never been killed by Zombie".into())));
        assert!(texts.contains(&("You have never killed Skeleton".into(), "Skeleton killed you 1 time(s)".into())));
        let screen = Statistics::of(Some(&Stats::default()));
        assert!(screen.usable(Tab::General) && !screen.usable(Tab::Items) && !screen.usable(Tab::Mobs));
        assert!(Statistics::of(None).rows() == 0);
    }
}
