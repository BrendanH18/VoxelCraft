//! v1.14 Track 9: laying out and drawing the debug text, Java 26.4.1's
//! `DebugScreenOverlay`, `DebugColumn` and `DebugGroupContents`: groups of
//! facts in two columns, each with a title and a coloured stripe, a group
//! staying in the column it was in.

use super::facts::{Column, Contents, Facts, Kind};
use crate::app::Game;
use crate::render::ui::{Color, Ui, WHITE};

/// `Font.lineHeight`.
const LINE: f32 = 9.0;
/// Between the facts and the plain lines of a group.
const GAP: f32 = 2.0;
/// `DebugColumn`: where a column starts, and the room between groups.
const TOP: f32 = 2.0;
const APART: f32 = 9.0;
/// From the screen's edge to the text.
const EDGE: f32 = 3.0;
/// The names' colour and the plain lines'.
const NAME: Color = [0.878, 0.878, 0.878, 1.0];
const TITLE_BACK: Color = [0.188, 0.188, 0.188, 0.565];
const BODY_BACK: Color = [0.314, 0.314, 0.314, 0.565];

/// Which groups each column held last frame.
#[derive(Default)]
pub(in crate::app) struct Columns {
    left: Vec<Kind>,
    right: Vec<Kind>,
    /// [`super::entries::Entries::version`] then: a change of entries lays
    /// the screen out afresh.
    version: u32,
}

/// A group in its place.
struct Placed {
    column: Column,
    /// `None` for the priority lines.
    kind: Option<Kind>,
    contents: Contents,
    top: f32,
    width: f32,
    names: f32,
}

fn title(kind: Option<Kind>) -> Option<&'static str> {
    kind.and_then(Kind::title)
}

/// A group's width and its names' width, without the colons, which stand in
/// the room before the values.
fn measure(kind: Option<Kind>, c: &Contents) -> (f32, f32) {
    let widest = |w: &mut dyn Iterator<Item = f32>| w.fold(0.0, f32::max);
    let run = |runs: &[(String, Color)]| runs.iter().map(|(s, _)| advance(s)).sum::<f32>();
    let names = widest(&mut c.facts.iter().map(|(name, _)| advance(name)));
    let facts = widest(&mut c.facts.iter().map(|(_, value)| names + 5.0 + run(value)));
    let lines = widest(&mut c.lines.iter().map(|l| advance(l)));
    let title = title(kind).map_or(0.0, |t| advance(t) + EDGE);
    (facts.max(lines).max(title), names)
}

/// `Font.width`: with the space after the last letter, so runs of one line
/// follow each other as one text would.
fn advance(s: &str) -> f32 {
    if s.is_empty() { 0.0 } else { Ui::text_width(s) + 1.0 }
}

fn height(c: &Contents) -> f32 {
    let gap = if c.facts.is_empty() || c.lines.is_empty() { 0.0 } else { GAP };
    (c.facts.len() + c.lines.len()) as f32 * LINE + gap
}

/// A column being filled.
struct Filling {
    column: Column,
    y: f32,
    kinds: Vec<Kind>,
}

impl Filling {
    fn new(column: Column) -> Self {
        Self { column, y: TOP, kinds: Vec::new() }
    }

    fn full(&self, screen: f32) -> bool {
        self.y >= screen
    }

    fn add(&mut self, out: &mut Vec<Placed>, kind: Option<Kind>, contents: Contents) {
        let (width, names) = measure(kind, &contents);
        let tall = height(&contents) + if title(kind).is_some() { LINE } else { 0.0 };
        out.push(Placed { column: self.column, kind, contents, top: self.y, width, names });
        self.y += tall + APART;
        self.kinds.extend(kind);
    }
}

/// Where every group goes on a screen `height` tall.
fn lay_out(facts: Facts, columns: &mut Columns, height: f32) -> Vec<Placed> {
    let mut out = Vec::new();
    let (mut left, mut right) = (Filling::new(Column::Left), Filling::new(Column::Right));
    let (mut first, mut second) = (Contents::default(), Contents::default());
    for line in facts.priority {
        let side = if first.lines.len() > second.lines.len() { &mut second } else { &mut first };
        side.lines.push(line);
    }
    for (side, lines) in [(&mut left, first), (&mut right, second)] {
        if !lines.lines.is_empty() {
            side.add(&mut out, None, lines);
        }
    }
    let mut groups = facts.groups;
    let mut take = |groups: &mut Vec<(Kind, Contents)>, side: &mut Filling, chosen: &dyn Fn(Kind) -> bool| {
        while !side.full(height)
            && let Some(at) = groups.iter().position(|(kind, _)| chosen(*kind))
        {
            let (kind, contents) = groups.remove(at);
            side.add(&mut out, Some(kind), contents);
        }
    };
    for (side, before) in [(&mut left, &columns.left), (&mut right, &columns.right)] {
        for &kind in before {
            take(&mut groups, side, &|k| k == kind);
        }
    }
    take(&mut groups, &mut left, &|k| k.side() == Some(Column::Left));
    take(&mut groups, &mut right, &|k| k.side() == Some(Column::Right));
    for (kind, contents) in groups {
        if left.y < right.y && !left.full(height) {
            left.add(&mut out, Some(kind), contents);
        } else if !right.full(height) {
            right.add(&mut out, Some(kind), contents);
        }
    }
    (columns.left, columns.right) = (left.kinds, right.kinds);
    out
}

/// `DebugGroupContents.extract`.
fn draw(ui: &mut Ui, group: &Placed) {
    let screen = ui.size().0.floor();
    let (width, mut y) = (group.width, group.top);
    let left = match group.column {
        Column::Left => EDGE,
        Column::Right => screen - EDGE - width,
    };
    if let Some(title) = title(group.kind) {
        ui.rect(left - 1.0, y - 1.0, width + 2.0, LINE, TITLE_BACK);
        ui.text_flat(left + EDGE, y, title, WHITE);
        y += LINE;
    }
    let tall = height(&group.contents);
    ui.rect(left - 1.0, y - 1.0, width + 2.0, tall + 2.0, BODY_BACK);
    if let Some(accent) = group.kind.and_then(Kind::accent) {
        let x = match group.column {
            Column::Left => 0.0,
            Column::Right => screen - 1.0,
        };
        ui.rect(x, group.top - 1.0, 1.0, y + tall + 2.0 - group.top, accent);
    }
    for (name, value) in &group.contents.facts {
        ui.text_flat(left + group.names - advance(name), y, &format!("{name}:"), NAME);
        let mut x = left + group.names + 5.0;
        for (run, color) in value {
            ui.text_flat(x, y, run, *color);
            x += advance(run);
        }
        y += LINE;
    }
    if !group.contents.facts.is_empty() {
        y += GAP;
    }
    for line in &group.contents.lines {
        ui.text_flat(left, y, line, NAME);
        y += LINE;
    }
}

/// `Options.debugGuiScale` on a window whose interface is at `scale`: -1
/// leaves it alone, 0 is half the largest that fits, and the text is never
/// larger than the rest.
pub(super) fn text_scale(option: i32, window: (f32, f32), scale: f32) -> f32 {
    let largest = Ui::max_gui_scale(window.0, window.1);
    let wanted = match option {
        i32::MIN..=-1 => return scale,
        0 => (largest / 2) as f32,
        n => (n as u32).min(largest) as f32,
    };
    if wanted > 0.0 && wanted < scale { wanted } else { scale }
}

impl Game {
    /// The debug text, on top of everything `ui` has so far.
    pub(super) fn debug_ui(&self, ui: &mut Ui) {
        let mut columns = self.debug.columns.borrow_mut();
        let version = self.debug.entries.version();
        if columns.version != version {
            *columns = Columns { version, ..Columns::default() };
        }
        let facts = self.debug_facts();
        if facts.priority.is_empty() && facts.groups.is_empty() {
            *columns = Columns { version, ..Columns::default() };
            return;
        }
        let scale = ui.scale;
        ui.scale = text_scale(self.settings.debug_gui_scale, (ui.width, ui.height), scale);
        for group in lay_out(facts, &mut columns, ui.size().1.floor()) {
            draw(ui, &group);
        }
        ui.scale = scale;
    }
}

#[cfg(test)]
mod tests {
    use super::super::facts::TEXT;
    use super::*;

    fn group(kind: Kind, lines: usize) -> (Kind, Contents) {
        (kind, Contents { facts: Vec::new(), lines: vec!["a line".into(); lines] })
    }

    fn kinds(placed: &[Placed], column: Column) -> Vec<Option<Kind>> {
        placed.iter().filter(|p| p.column == column).map(|p| p.kind).collect()
    }

    /// `DebugScreenOverlay.extractRenderState`: priority lines in turn,
    /// groups to the side they prefer, the others to the shorter column,
    /// and each in the column it had while the entries stay the same.
    #[test]
    fn groups_keep_to_their_columns() {
        let facts = || Facts {
            priority: vec!["60 fps".into(), "VoxelCraft".into(), "third".into()],
            groups: vec![
                group(Kind::Memory, 3),
                group(Kind::Position, 5),
                group(Kind::LookingAtBlock, 4),
                group(Kind::Misc, 1),
            ],
        };
        let mut columns = Columns::default();
        let placed = lay_out(facts(), &mut columns, 400.0);
        assert_eq!(placed[0].contents.lines, ["60 fps", "third"]);
        assert_eq!(placed[1].contents.lines, ["VoxelCraft"]);
        // After its preferred group the left column is at 92 and the right
        // one at 65, so the block goes right, and the last group left.
        assert_eq!(kinds(&placed, Column::Left), [None, Some(Kind::Position), Some(Kind::Misc)]);
        assert_eq!(kinds(&placed, Column::Right), [None, Some(Kind::Memory), Some(Kind::LookingAtBlock)]);
        // The first group after the priority line: 2 + 9 + 9.
        assert_eq!(placed.iter().find(|p| p.kind == Some(Kind::Memory)).unwrap().top, 20.0);
        // The block looked at grows: it doesn't jump to the other side.
        let mut taller = facts();
        taller.groups[2].1.lines = vec!["a line".into(); 9];
        taller.groups[0].1.lines = vec!["a line".into(); 9];
        let again = lay_out(taller, &mut columns, 400.0);
        assert!(kinds(&again, Column::Right).contains(&Some(Kind::LookingAtBlock)));
    }

    /// `DebugColumn.isFull`: what doesn't fit is left out, not drawn over
    /// the edge of the screen.
    #[test]
    fn a_small_screen_leaves_out_what_does_not_fit() {
        let groups = [Kind::Position, Kind::Memory, Kind::Performance, Kind::SystemSpecs, Kind::Misc];
        let facts = Facts { priority: Vec::new(), groups: groups.map(|k| group(k, 12)).into() };
        let placed = lay_out(facts, &mut Columns::default(), 240.0);
        assert!(placed.iter().all(|p| p.top < 240.0));
        assert!(placed.len() < groups.len(), "{}", placed.len());
    }

    /// `DebugGroupContents`: the names line up on the right, the title and
    /// lines may be the widest part.
    #[test]
    fn a_group_is_as_wide_as_its_widest_line() {
        let mut c = Contents::default();
        c.facts.push(("XYZ".into(), vec![("1.000".into(), WHITE), (" / ".into(), TEXT)]));
        c.facts.push(("Block".into(), vec![("1".into(), WHITE)]));
        let (width, names) = measure(Some(Kind::Misc), &c);
        assert_eq!(names, advance("Block"), "the colon stands in the five pixels before the value");
        assert_eq!(width, names + 5.0 + advance("1.000") + advance(" / "));
        assert_eq!(height(&c), 18.0);
        c.lines.push("a line much longer than either of the facts above it".into());
        assert_eq!(measure(Some(Kind::Misc), &c).0, advance(&c.lines[0]));
        assert_eq!(height(&c), 29.0, "two pixels between the facts and the lines");
        let short = Contents { facts: Vec::new(), lines: vec!["x".into()] };
        assert_eq!(measure(Some(Kind::Performance), &short).0, advance("Performance Impactors") + 3.0);
    }

    /// `Options.debugGuiScale` (0 by default): half the largest scale.
    #[test]
    fn the_text_is_smaller_than_the_interface() {
        let window = (1920.0, 1080.0);
        assert_eq!(Ui::max_gui_scale(window.0, window.1), 4);
        assert_eq!(text_scale(0, window, 4.0), 2.0);
        assert_eq!(text_scale(0, window, 2.0), 2.0);
        assert_eq!(text_scale(-1, window, 4.0), 4.0);
        assert_eq!(text_scale(3, window, 4.0), 3.0);
        assert_eq!(text_scale(9, window, 3.0), 3.0, "never larger than the rest");
        assert_eq!(text_scale(0, (300.0, 200.0), 1.0), 1.0);
    }
}
