//! A spectator's hotbar menu: Java 26.4.1's `SpectatorMenu`, its root,
//! `TeleportToPlayerMenuCategory`, `TeleportToTeamMenuCategory` and
//! `SpectatorGui`'s fading and wheel. What it knows of the game is the
//! player list and the scoreboard, so the keyboard player, a controller
//! seat and a LAN guest share it.

use std::time::{Duration, Instant};

use voxelcraft::scoreboard::{Scoreboard, TeamColor};
use voxelcraft::text::Text;

/// `FADE_OUT_DELAY` and `FADE_OUT_TIME`.
const DELAY: Duration = Duration::from_millis(5000);
const FADE: f32 = 2.0;

/// `SpectatorMenu.getItem`'s fixed slots, and how far a page moves on.
const NEXT: usize = 7;
const CLOSE: usize = 8;
const PAGE: usize = 6;

/// The player list a menu reads: a name, and whether it is a spectator.
pub type Listed = (String, bool);

/// A slot's picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon<'a> {
    Players,
    Teams,
    /// A player's face.
    Face(&'a str),
    /// A team's colour with the face of one of its players on it.
    Team(Option<TeamColor>, &'a str),
    Close,
    Left,
    Right,
}

/// `SpectatorMenuItem`, as the hotbar shows it.
#[derive(Clone, PartialEq, Debug)]
pub struct Item<'a> {
    pub name: Text,
    pub icon: Icon<'a>,
    pub enabled: bool,
}

/// `TeamSelectionItem`.
#[derive(Clone, Debug, PartialEq)]
struct Team {
    name: Text,
    color: Option<TeamColor>,
    players: Vec<String>,
    face: usize,
}

/// `SpectatorMenuCategory`.
#[derive(Clone, Debug, PartialEq)]
enum Category {
    Root { players: Vec<String>, teams: Vec<Team> },
    Players(Vec<String>),
    Teams(Vec<Team>),
}

impl Category {
    fn len(&self) -> usize {
        match self {
            Self::Root { .. } => 2,
            Self::Players(p) => p.len(),
            Self::Teams(t) => t.len(),
        }
    }

    fn prompt(&self) -> &'static str {
        match self {
            Self::Root { .. } => "Press a key to select a command, and again to use it.",
            Self::Players(_) => "Select a player to teleport to",
            Self::Teams(_) => "Select a team to teleport to",
        }
    }
}

/// `SpectatorMenu`.
#[derive(Clone, Debug, PartialEq)]
struct Menu {
    category: Category,
    selected: Option<usize>,
    page: usize,
}

/// `PROFILE_ORDER`: by profile id, spectators left out.
fn reachable<'a>(names: impl Iterator<Item = &'a str>, list: &[Listed]) -> Vec<String> {
    let mut out: Vec<String> =
        names.filter(|n| list.iter().any(|(l, spectator)| l == n && !spectator)).map(str::to_owned).collect();
    out.sort_by_cached_key(|n| id_order(n));
    out
}

/// `UUID.compareTo` compares its halves as signed numbers.
fn id_order(name: &str) -> (i64, i64) {
    let id = voxelcraft::waypoints::player_uuid(name).0;
    ((id >> 64) as i64, id as i64)
}

impl Menu {
    fn new(list: &[Listed], board: &Scoreboard, pick: usize) -> Self {
        let teams = board.teams().iter().filter_map(|team| {
            let players = reachable(team.members.iter().map(String::as_str), list);
            // `createThreadLocalInstance().nextInt(players.size())`.
            let face = pick.checked_rem(players.len())?;
            Some(Team { name: team.display_name.clone(), color: team.color, players, face })
        });
        let teams = teams.collect();
        let players = reachable(list.iter().map(|l| l.0.as_str()), list);
        Self { category: Category::Root { players, teams }, selected: None, page: 0 }
    }

    /// `getItem`, `None` for an empty slot.
    fn item(&self, slot: usize, list: &[Listed]) -> Option<Item<'_>> {
        let index = slot + self.page * PAGE;
        let fixed = |name: &str, icon, enabled| Some(Item { name: Text::plain(name), icon, enabled });
        if self.page > 0 && slot == 0 {
            return fixed("Previous Page", Icon::Left, true);
        }
        match slot {
            NEXT => return fixed("Next Page", Icon::Right, index < self.category.len()),
            CLOSE => return fixed("Close Menu", Icon::Close, true),
            _ => {}
        }
        match &self.category {
            Category::Root { players, .. } if index == 0 => {
                fixed("Teleport to Player", Icon::Players, !players.is_empty())
            }
            Category::Root { teams, .. } if index == 1 => {
                fixed("Teleport to Team Member", Icon::Teams, !teams.is_empty())
            }
            Category::Root { .. } => None,
            Category::Players(players) => {
                let name = players.get(index)?;
                let enabled = !list.iter().any(|(l, spectator)| l == name && *spectator);
                fixed(name, Icon::Face(name), enabled)
            }
            Category::Teams(teams) => {
                let team = teams.get(index)?;
                let icon = Icon::Team(team.color, &team.players[team.face]);
                Some(Item { name: team.name.clone(), icon, enabled: true })
            }
        }
    }

    /// `selectSlot`.
    fn select(&mut self, slot: usize, list: &[Listed]) -> Used {
        let Some(item) = self.item(slot, list) else { return Used::Nothing };
        if self.selected != Some(slot) || !item.enabled {
            self.selected = Some(slot);
            return Used::Nothing;
        }
        if self.page > 0 && slot == 0 {
            self.page -= 1;
            return Used::Nothing;
        }
        match slot {
            NEXT => {
                self.page += 1;
                return Used::Nothing;
            }
            CLOSE => return Used::Close,
            _ => {}
        }
        let index = slot + self.page * PAGE;
        let next = match &self.category {
            Category::Root { players, .. } if index == 0 => Category::Players(players.clone()),
            Category::Root { teams, .. } => Category::Teams(teams.clone()),
            Category::Players(players) => return Used::Teleport(players[index].clone()),
            Category::Teams(teams) => Category::Players(teams[index].players.clone()),
        };
        // `selectCategory`.
        *self = Self { category: next, selected: None, page: 0 };
        Used::Nothing
    }
}

/// What using a slot asks for.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Used {
    Nothing,
    Close,
    /// `ServerboundTeleportToEntityPacket`, by name.
    Teleport(String),
}

/// What a press reads of the game.
#[derive(Clone, Copy)]
pub struct Around<'a> {
    pub list: &'a [Listed],
    pub board: &'a Scoreboard,
    /// Which of a team's players lends it its face.
    pub pick: usize,
    pub now: Instant,
}

/// `SpectatorGui`: one player's menu, open or not, and when it was last
/// used.
#[derive(Default)]
pub struct Bar {
    open: Option<(Menu, Instant)>,
}

/// The menu as a frame shows it.
pub struct Shown<'a> {
    pub alpha: f32,
    pub selected: Option<usize>,
    pub items: [Option<Item<'a>>; 9],
    /// The selected command, or how to choose one.
    pub action: Text,
}

impl Bar {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    /// `onHotbarSelected`: a hotbar key opens the menu, then selects and
    /// uses its slots. The name of a player to go to, once one is used.
    pub fn slot(&mut self, slot: usize, around: Around) -> Option<String> {
        let Some((menu, used)) = &mut self.open else {
            self.open = Some((Menu::new(around.list, around.board, around.pick), around.now));
            return None;
        };
        *used = around.now;
        match menu.select(slot, around.list) {
            Used::Nothing => None,
            Used::Close => {
                self.open = None;
                None
            }
            Used::Teleport(name) => Some(name),
        }
    }

    /// `onHotbarActionKeyPressed`: Select On Hotbar opens the menu, then
    /// uses the selected slot.
    pub fn action(&mut self, around: Around) -> Option<String> {
        match &mut self.open {
            Some((menu, used)) => {
                *used = around.now;
                let slot = menu.selected?;
                self.slot(slot, around)
            }
            None => self.slot(0, around),
        }
    }

    /// `onMouseScrolled`: `by` slots on, over those with no command that
    /// works.
    pub fn scroll(&mut self, by: i32, around: Around) {
        let Some((menu, used)) = &mut self.open else { return };
        let works = |slot: i32| menu.item(slot as usize, around.list).is_some_and(|i| i.enabled);
        let mut slot = menu.selected.map_or(-1, |s| s as i32) + by;
        while by != 0 && (0..9).contains(&slot) && !works(slot) {
            slot += by;
        }
        if (0..9).contains(&slot) && by != 0 {
            menu.select(slot as usize, around.list);
            *used = around.now;
        }
    }

    /// `getHotbarAlpha`.
    fn alpha(&self, now: Instant) -> f32 {
        let Some((_, used)) = self.open else { return 0.0 };
        let left = (used + DELAY).saturating_duration_since(now).as_secs_f32();
        (left / FADE).clamp(0.0, 1.0)
    }

    /// Once a frame: a menu that has faded out closes (`extractHotbar`).
    pub fn tick(&mut self, now: Instant) {
        if self.alpha(now) <= 0.0 {
            self.open = None;
        }
    }

    /// `getCurrentPage` and `extractAction`.
    pub fn shown(&self, list: &[Listed], now: Instant) -> Option<Shown<'_>> {
        let (menu, _) = self.open.as_ref()?;
        let alpha = self.alpha(now);
        let items = std::array::from_fn(|slot| menu.item(slot, list));
        let chosen: Option<&Item> = menu.selected.and_then(|s| items[s].as_ref());
        let action = chosen.map_or_else(|| Text::plain(menu.category.prompt()), |i| i.name.clone());
        (alpha > 0.0).then_some(Shown { alpha, selected: menu.selected, items, action })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct World {
        list: Vec<Listed>,
        board: Scoreboard,
        now: Instant,
    }

    impl World {
        fn new(players: &[(&str, bool)]) -> Self {
            let list = players.iter().map(|&(n, s)| (n.to_owned(), s)).collect();
            Self { list, board: Scoreboard::default(), now: Instant::now() }
        }

        fn around(&self) -> Around<'_> {
            Around { list: &self.list, board: &self.board, pick: 0, now: self.now }
        }
    }

    fn names(bar: &Bar, w: &World) -> Vec<String> {
        let shown = bar.shown(&w.list, w.now).expect("an open menu");
        shown.items.iter().map(|i| i.as_ref().map_or(String::new(), |i| i.name.to_string())).collect()
    }

    fn enabled(bar: &Bar, w: &World) -> Vec<usize> {
        let shown = bar.shown(&w.list, w.now).expect("an open menu");
        (0..9).filter(|&i| shown.items[i].as_ref().is_some_and(|i| i.enabled)).collect()
    }

    /// `RootSpectatorMenuCategory` and `selectSlot`: the first key opens
    /// the menu, a second selects and a third uses; players come in the
    /// order of their ids and spectators aren't among them.
    #[test]
    fn a_key_opens_selects_and_uses() {
        let w = World::new(&[("Me", true), ("Steve", false), ("Alex", false), ("Ghost", true)]);
        let mut bar = Bar::default();
        assert_eq!(bar.slot(3, w.around()), None);
        assert_eq!(names(&bar, &w)[..2], ["Teleport to Player", "Teleport to Team Member"]);
        assert_eq!(names(&bar, &w)[7..], ["Next Page", "Close Menu"]);
        // No team, and no second page.
        assert_eq!(enabled(&bar, &w), [0, 8]);
        let prompt = bar.shown(&w.list, w.now).unwrap().action.to_string();
        assert_eq!(prompt, "Press a key to select a command, and again to use it.");
        // A command that doesn't work is still selected, and named, but not used.
        for _ in 0..3 {
            assert_eq!(bar.slot(1, w.around()), None);
            assert_eq!(bar.shown(&w.list, w.now).unwrap().action.to_string(), "Teleport to Team Member");
        }
        // An empty slot takes no selection.
        bar.slot(4, w.around());
        assert_eq!(bar.shown(&w.list, w.now).unwrap().selected, Some(1));
        bar.slot(0, w.around());
        bar.slot(0, w.around());
        let shown = bar.shown(&w.list, w.now).unwrap();
        assert_eq!((shown.selected, shown.action.to_string().as_str()), (None, "Select a player to teleport to"));
        let mut order = ["Steve", "Alex"];
        order.sort_by_key(|n| id_order(n));
        assert_eq!(names(&bar, &w)[..3], [order[0], order[1], ""]);
        assert_eq!(bar.slot(1, w.around()), None);
        assert_eq!(bar.slot(1, w.around()).as_deref(), Some(order[1]));
        // The menu stays on the player, who can be gone to again.
        assert_eq!(bar.slot(1, w.around()).as_deref(), Some(order[1]));
        bar.slot(8, w.around());
        bar.slot(8, w.around());
        assert!(!bar.is_open());
    }

    /// `PlayerMenuItem.isEnabled` asks the player list every time.
    #[test]
    fn a_player_who_turns_spectator_cant_be_gone_to() {
        let mut w = World::new(&[("Alex", false)]);
        let mut bar = Bar::default();
        for _ in 0..3 {
            bar.slot(0, w.around());
        }
        bar.slot(0, w.around());
        w.list[0].1 = true;
        assert_eq!(enabled(&bar, &w), [8]);
        assert_eq!(bar.slot(0, w.around()), None);
    }

    /// `getItem`: six more a page, Previous Page over the first slot of
    /// every page after the first.
    #[test]
    fn long_lists_have_pages() {
        let players: Vec<String> = (0..15).map(|i| format!("P{i:02}")).collect();
        let list: Vec<(&str, bool)> = players.iter().map(|n| (n.as_str(), false)).collect();
        let w = World::new(&list);
        let mut order = players.clone();
        order.sort_by_key(|n| id_order(n));
        let mut bar = Bar::default();
        for _ in 0..3 {
            bar.slot(0, w.around());
        }
        assert_eq!(names(&bar, &w)[..7], order[..7]);
        assert_eq!(enabled(&bar, &w), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
        bar.slot(7, w.around());
        bar.slot(7, w.around());
        let page = names(&bar, &w);
        assert_eq!(page[0], "Previous Page");
        assert_eq!(page[1..7], order[7..13]);
        // Next Page stays selected, and goes on.
        bar.slot(7, w.around());
        let page = names(&bar, &w);
        assert_eq!((page[1].as_str(), page[2].as_str()), (order[13].as_str(), order[14].as_str()));
        assert_eq!(page[3], "");
        assert_eq!(enabled(&bar, &w), [0, 1, 2, 8]);
        bar.slot(0, w.around());
        bar.slot(0, w.around());
        assert_eq!(names(&bar, &w)[1..7], order[7..13]);
    }

    /// `TeleportToTeamMenuCategory`: only teams with somebody to go to,
    /// each with its colour and one of its players' faces.
    #[test]
    fn teams_lead_to_their_players() {
        let mut w = World::new(&[("Alex", false), ("Steve", false), ("Ghost", true)]);
        for (team, member) in [("red", "Alex"), ("empty", "Nobody"), ("ghosts", "Ghost")] {
            w.board.add_team(team);
            assert!(w.board.join(member, team));
        }
        w.board.team_mut("red").expect("the team").color = Some(TeamColor::Red);
        let mut bar = Bar::default();
        bar.slot(1, w.around());
        assert_eq!(enabled(&bar, &w), [0, 1, 8]);
        bar.slot(1, w.around());
        bar.slot(1, w.around());
        let shown = bar.shown(&w.list, w.now).unwrap();
        assert_eq!(shown.action.to_string(), "Select a team to teleport to");
        let first = shown.items[0].as_ref().expect("a team");
        assert_eq!((first.name.to_string().as_str(), first.icon), ("red", Icon::Team(Some(TeamColor::Red), "Alex")));
        assert!(shown.items[1].is_none());
        bar.slot(0, w.around());
        bar.slot(0, w.around());
        assert_eq!(names(&bar, &w)[..2], ["Alex", ""]);
    }

    /// `onMouseScrolled` skips what can't be used and stops at the ends;
    /// `onHotbarActionKeyPressed` uses the selected slot.
    #[test]
    fn the_wheel_moves_and_the_action_key_uses() {
        let w = World::new(&[("Alex", false)]);
        let mut bar = Bar::default();
        bar.scroll(1, w.around());
        assert!(!bar.is_open());
        assert_eq!(bar.action(w.around()), None);
        assert!(bar.is_open());
        // Nothing is selected yet: the key does nothing, and nor does
        // scrolling back.
        bar.action(w.around());
        bar.scroll(-1, w.around());
        assert_eq!(bar.shown(&w.list, w.now).unwrap().selected, None);
        let mut seen = Vec::new();
        for by in [1, 1, 1, -1, -1] {
            bar.scroll(by, w.around());
            seen.push(bar.shown(&w.list, w.now).unwrap().selected);
        }
        assert_eq!(seen, [Some(0), Some(8), Some(8), Some(0), Some(0)]);
        bar.action(w.around());
        bar.scroll(1, w.around());
        assert_eq!(bar.action(w.around()).as_deref(), Some("Alex"));
    }

    /// `getHotbarAlpha`: whole for three seconds, gone after five.
    #[test]
    fn an_unused_menu_fades_and_closes() {
        let mut w = World::new(&[("Alex", false)]);
        let mut bar = Bar::default();
        bar.slot(0, w.around());
        let opened = w.now;
        for (ms, alpha) in [(0, 1.0), (3000, 1.0), (4000, 0.5), (4500, 0.25)] {
            let now = opened + Duration::from_millis(ms);
            bar.tick(now);
            assert!((bar.shown(&w.list, now).expect("open").alpha - alpha).abs() < 1e-3, "{ms}");
        }
        // A key brings it back whole.
        w.now = opened + Duration::from_millis(4500);
        bar.slot(0, w.around());
        assert_eq!(bar.shown(&w.list, w.now).unwrap().alpha, 1.0);
        bar.tick(w.now + Duration::from_millis(5000));
        assert!(!bar.is_open());
    }
}
