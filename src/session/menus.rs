//! v1.13 Track 4: menus that belong to no block, for mods ([the
//! contract](../../docs/mods.md#screens)): a title and 1 to 6 rows of
//! slots, each ordinary, output only, locked or a button.
//!
//! [`ModMenus`] holds them by id. A player looking at one holds an
//! [`OpenMenu`] in their [`PlayerSession`], so the storage transactions
//! ([`super::storage`]) reach it wherever the player is, and every way of
//! closing a screen settles it ([`PlayerSession::close_menu`]). Several
//! players can look at one menu.
//!
//! What a menu holds in its ordinary and output slots is real. When the
//! last player looking closes it, that goes back to them, drops, or is put
//! away under the menu's owner and name and saved with the world
//! ([`OnClose`]). The stacks in locked and button slots are the mod's
//! pictures: no click takes them and nothing gives them back.

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use super::PlayerSession;
use crate::entity::PlayerId;
use crate::inventory::{Stack, click_slot, move_into, stack_from_profile, stack_from_str, stack_to_string};
use crate::text::{self, Text};

/// Slots in a row, and the most rows (`MenuType.GENERIC_9x6`).
pub const COLUMNS: usize = 9;
pub const MAX_ROWS: usize = 6;
/// The most menus at once, and the most put away with something in them.
pub const MAX_MENUS: usize = 1024;
pub const MAX_KEPT: usize = 1024;
/// The longest owner or name, in bytes.
pub const MAX_NAME: usize = 128;
/// The longest title, in bytes of component JSON.
pub const MAX_TITLE: usize = 2048;
/// The most clicks of one player waiting to be read, more than reach the
/// mods in a tick ([`crate::mods::limits::INPUTS`]); their oldest go first,
/// never another player's. A closed menu is always reported.
pub const MAX_CLICKS: usize = 64;
/// The most stacks an open [`OnClose::Keep`] menu holds outside its slots
/// before its owner can't replace any more ([`ModMenus::update`]).
pub const MAX_SPARE: usize = 256;
/// The largest count a slot can show (Java's largest `max_stack_size`).
const MAX_COUNT: u8 = 99;
/// How much of a guest's snapshot a menu's stacks may fill. Past it a
/// stack goes without its contents (a book's pages, a bundle's items).
const LAN_STACK_BYTES: usize = 96 * 1024;

/// What a player can do with a slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rule {
    /// Put items in and take them out.
    #[default]
    Normal,
    /// Only take them out.
    Output,
    /// Neither.
    Locked,
    /// Neither, and each click on it is reported ([`What::Clicked`]).
    Button,
}

impl Rule {
    pub const ALL: [Rule; 4] = [Rule::Normal, Rule::Output, Rule::Locked, Rule::Button];

    /// `Slot.mayPickup`: whether what the slot holds is real.
    pub fn may_pickup(self) -> bool {
        matches!(self, Rule::Normal | Rule::Output)
    }

    /// `Slot.mayPlace`.
    pub fn may_place(self) -> bool {
        self == Rule::Normal
    }

    /// Its name in the mods' contract.
    pub fn name(self) -> &'static str {
        match self {
            Rule::Normal => "normal",
            Rule::Output => "output",
            Rule::Locked => "locked",
            Rule::Button => "button",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.name() == name)
    }

    /// Its letter in a guest's snapshot.
    fn code(self) -> u8 {
        self.name().as_bytes()[0]
    }
}

/// What becomes of a menu's items when the last player closes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnClose {
    /// Back to that player; what doesn't fit drops.
    #[default]
    Return,
    /// Dropped by that player.
    Drop,
    /// Put away, and saved with the world, until a menu with this owner
    /// and name is made again.
    Keep,
}

impl OnClose {
    pub const ALL: [OnClose; 3] = [OnClose::Return, OnClose::Drop, OnClose::Keep];

    pub fn name(self) -> &'static str {
        match self {
            OnClose::Return => "return",
            OnClose::Drop => "drop",
            OnClose::Keep => "keep",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.name() == name)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Slot {
    pub stack: Option<Stack>,
    pub rule: Rule,
}

impl Slot {
    pub fn new(rule: Rule, stack: impl Into<Option<Stack>>) -> Self {
        Self { stack: stack.into(), rule }
    }

    fn check(&self) -> Result<(), MenuError> {
        match self.stack {
            Some(s) if s.count == 0 || s.count > MAX_COUNT => Err(MenuError::Count(s.count)),
            Some(s) if self.rule.may_pickup() && s.count > s.max() => Err(MenuError::Count(s.count)),
            _ => Ok(()),
        }
    }
}

/// A change to one slot of an open menu ([`ModMenus::update`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlotChange {
    pub slot: usize,
    /// The slot's new rule, or as it is.
    pub rule: Option<Rule>,
    /// What to put in it, or `None` to leave what is there. A real item
    /// never becomes a picture that way, nor a picture an item: when the
    /// rule changes from one to the other, the slot is emptied.
    pub stack: Option<Option<Stack>>,
}

/// A menu to make.
#[derive(Clone, Debug, Default)]
pub struct MenuSpec {
    /// Whose menu it is (the mod's id).
    pub owner: String,
    /// The owner's own name for it. With [`OnClose::Keep`] the two name
    /// what is put away, so only one such menu can be there at a time.
    pub name: String,
    pub title: Text,
    /// 1 to [`MAX_ROWS`].
    pub rows: usize,
    /// From the top left; the rest are empty [`Rule::Normal`] slots.
    pub slots: Vec<Slot>,
    pub on_close: OnClose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuError {
    Rows(usize),
    Slot(usize),
    Count(u8),
    Name,
    Title,
    /// [`MAX_MENUS`] or [`MAX_KEPT`] are there already.
    Full,
    /// This owner's kept menu of this name is open as another id.
    InUse(u32),
    /// No menu has this id, or it is closing.
    NoMenu(u32),
    /// No such player is in the game.
    NoPlayer,
    /// The player is dead, a spectator, or has no screen (a CLI agent).
    CantOpen,
    /// One change names this slot twice.
    Twice(usize),
    /// [`MAX_SPARE`] is reached.
    Spare,
}

impl fmt::Display for MenuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rows(n) => write!(f, "a menu has 1 to {MAX_ROWS} rows, not {n}"),
            Self::Slot(i) => write!(f, "the menu has no slot {i}"),
            Self::Count(n) => write!(f, "a slot can't hold {n} of that item"),
            Self::Name => write!(f, "a menu's owner and name are 1 to {MAX_NAME} bytes with no control characters"),
            Self::Title => write!(f, "a menu's title is at most {MAX_TITLE} bytes as JSON"),
            Self::Full => write!(f, "there are too many menus"),
            Self::InUse(id) => write!(f, "this kept menu is open already, as menu {id}"),
            Self::NoMenu(id) => write!(f, "there is no menu {id}"),
            Self::NoPlayer => write!(f, "no such player is in the game"),
            Self::CantOpen => write!(f, "this player can't open a menu now"),
            Self::Twice(i) => write!(f, "slot {i} is there twice"),
            Self::Spare => write!(f, "the menu keeps too many replaced items already"),
        }
    }
}

impl std::error::Error for MenuError {}

/// How a button was clicked (Java's `ContainerInput`, whose drags never
/// reach a slot that takes nothing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    /// Button 0 (left) or 1 (right).
    Pickup,
    /// With shift: button 0 or 1.
    QuickMove,
    /// A number key (button 0 to 8) or the swap-hands key (40).
    Swap,
    /// The middle button (2), in Creative.
    Clone,
    /// The drop key: button 0 for one, 1 for the stack.
    Throw,
    /// The second of two quick clicks, after its own `pickup`.
    PickupAll,
}

impl Click {
    pub fn name(self) -> &'static str {
        match self {
            Click::Pickup => "pickup",
            Click::QuickMove => "quick_move",
            Click::Swap => "swap",
            Click::Clone => "clone",
            Click::Throw => "throw",
            Click::PickupAll => "pickup_all",
        }
    }
}

/// The swap-hands key's button number in a [`Click::Swap`].
pub const OFFHAND_KEY: u8 = 40;

/// Something that happened in a menu, for its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEvent {
    pub menu: u32,
    pub owner: Arc<str>,
    pub name: Arc<str>,
    pub player: PlayerId,
    pub what: What,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// A [`Rule::Button`] slot was clicked.
    Clicked { slot: usize, button: u8, click: Click },
    /// The player's screen closed, however it did.
    Closed,
}

/// A menu as it is now.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuView {
    pub owner: Arc<str>,
    pub name: Arc<str>,
    pub title: Text,
    pub slots: Vec<Slot>,
    pub on_close: OnClose,
    /// Who is looking, the longest first.
    pub viewers: Vec<PlayerId>,
}

struct Menu {
    owner: Arc<str>,
    name: Arc<str>,
    title: Text,
    stacks: Vec<Option<Stack>>,
    rules: Vec<Rule>,
    on_close: OnClose,
    viewers: Vec<Viewer>,
    /// Kept items with no slot in this menu's present shape.
    spare: Spare,
    /// It came with items of its own, so once emptied it stays empty
    /// ([`Menu::to_keep`]).
    stocked: bool,
}

struct Viewer {
    player: PlayerId,
    /// The owner closed it for them; their screen follows on its next check.
    closing: bool,
}

/// Kept items that are in no slot.
#[derive(Clone, Debug, Default, PartialEq)]
struct Spare {
    stacks: Vec<Stack>,
    /// Stacks this version can't read, saved again as they were.
    unread: Vec<String>,
}

/// What a kept menu held when it was put away.
#[derive(Clone, Debug, Default, PartialEq)]
struct Kept {
    slots: Vec<(usize, Stack)>,
    spare: Spare,
}

impl Kept {
    fn is_empty(&self) -> bool {
        self.slots.is_empty() && self.spare.stacks.is_empty() && self.spare.unread.is_empty()
    }
}

impl Menu {
    /// The items in it that belong to the players.
    fn real(&self) -> impl Iterator<Item = (usize, Stack)> + '_ {
        let slots = self.stacks.iter().zip(&self.rules).enumerate();
        slots.filter_map(|(i, (stack, rule))| stack.filter(|_| rule.may_pickup()).map(|s| (i, s)))
    }

    fn kept(&self) -> Kept {
        Kept { slots: self.real().collect(), spare: self.spare.clone() }
    }

    /// What to put away for the next menu of this name. An emptied menu
    /// that came with items is remembered as empty: forgetting it would
    /// hand its first items out again.
    fn to_keep(&self) -> Option<Kept> {
        let kept = self.kept();
        (self.stocked || !kept.is_empty()).then_some(kept)
    }

    /// Puts kept items back where they were; one whose slot is gone or
    /// takes no items now goes in a free slot, or waits.
    fn put_back(&mut self, kept: Kept) {
        for (stack, rule) in self.stacks.iter_mut().zip(&self.rules) {
            if rule.may_pickup() {
                *stack = None;
            }
        }
        let mut loose = kept.spare.stacks;
        for (i, stack) in kept.slots {
            match self.stacks.get_mut(i).filter(|s| s.is_none() && self.rules[i].may_pickup()) {
                Some(slot) => *slot = Some(stack),
                None => loose.push(stack),
            }
        }
        let order = self.places();
        self.spare.stacks = loose.into_iter().filter_map(|s| move_into(s, &mut self.stacks, &order)).collect();
        self.spare.unread = kept.spare.unread;
    }

    /// The slots a shift-click fills, in order.
    fn places(&self) -> Vec<usize> {
        (0..self.rules.len()).filter(|&i| self.rules[i].may_place()).collect()
    }

    fn view(&self) -> MenuView {
        MenuView {
            owner: self.owner.clone(),
            name: self.name.clone(),
            title: self.title.clone(),
            slots: self.stacks.iter().zip(&self.rules).map(|(&stack, &rule)| Slot { stack, rule }).collect(),
            on_close: self.on_close,
            viewers: self.viewers.iter().map(|v| v.player).collect(),
        }
    }
}

#[derive(Default)]
struct State {
    menus: BTreeMap<u32, Menu>,
    last: u32,
    events: VecDeque<MenuEvent>,
    /// How many of them are each player's clicks.
    clicks: BTreeMap<PlayerId, usize>,
    kept: BTreeMap<(Arc<str>, Arc<str>), Kept>,
    /// Saved entries this version can't read, saved again as they were.
    unread: Vec<Value>,
}

impl State {
    fn report(&mut self, id: u32, player: PlayerId, what: What) {
        let Some(menu) = self.menus.get(&id) else { return };
        let event = MenuEvent { menu: id, owner: menu.owner.clone(), name: menu.name.clone(), player, what };
        if event.what != What::Closed {
            let clicks = self.clicks.entry(player).or_default();
            if *clicks < MAX_CLICKS {
                *clicks += 1;
            } else {
                let oldest = self.events.iter().position(|e| e.player == player && e.what != What::Closed);
                oldest.and_then(|at| self.events.remove(at));
            }
        }
        self.events.push_back(event);
    }

    fn put_away(&mut self, menu: Menu) {
        if let Some(kept) = menu.to_keep() {
            self.kept.insert((menu.owner, menu.name), kept);
        }
    }

    /// The items [`OpenMenu::leave`] hands over, had `player` left now.
    fn owed(&self, id: u32, player: PlayerId) -> Option<(OnClose, Vec<Stack>)> {
        let menu = self.menus.get(&id)?;
        let first = menu.viewers.first()?.player;
        (first == player && menu.on_close != OnClose::Keep)
            .then(|| (menu.on_close, menu.real().map(|(_, s)| s).collect()))
    }
}

/// Every mod's menus, and what their kept ones hold. Clones share them.
#[derive(Clone, Default)]
pub struct ModMenus(Arc<Mutex<State>>);

impl fmt::Debug for ModMenus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ModMenus")
    }
}

fn valid_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len()) && !name.chars().any(char::is_control)
}

fn check_title(title: &Text) -> Result<(), MenuError> {
    let short = title.as_str().len() <= MAX_TITLE && text::to_json(title).to_string().len() <= MAX_TITLE;
    if short { Ok(()) } else { Err(MenuError::Title) }
}

impl ModMenus {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Makes a menu nobody looks at yet and returns its id. A kept menu
    /// gets back what it held; its own items are then only its first ones.
    pub fn create(&self, spec: MenuSpec) -> Result<u32, MenuError> {
        if !(1..=MAX_ROWS).contains(&spec.rows) {
            return Err(MenuError::Rows(spec.rows));
        }
        let len = spec.rows * COLUMNS;
        if spec.slots.len() > len {
            return Err(MenuError::Slot(len));
        }
        spec.slots.iter().try_for_each(Slot::check)?;
        if !valid_name(&spec.owner) || !valid_name(&spec.name) {
            return Err(MenuError::Name);
        }
        check_title(&spec.title)?;
        let mut s = self.lock();
        if s.menus.len() >= MAX_MENUS {
            return Err(MenuError::Full);
        }
        let mut stacks: Vec<_> = spec.slots.iter().map(|s| s.stack).collect();
        let mut rules: Vec<_> = spec.slots.iter().map(|s| s.rule).collect();
        stacks.resize(len, None);
        rules.resize(len, Rule::Normal);
        let stocked = spec.slots.iter().any(|s| s.rule.may_pickup() && s.stack.is_some());
        let mut menu = Menu {
            owner: spec.owner.into(),
            name: spec.name.into(),
            title: spec.title,
            stacks,
            rules,
            on_close: spec.on_close,
            viewers: Vec::new(),
            spare: Spare::default(),
            stocked,
        };
        if menu.on_close == OnClose::Keep {
            let same = |m: &Menu| m.on_close == OnClose::Keep && m.owner == menu.owner && m.name == menu.name;
            if let Some((&id, _)) = s.menus.iter().find(|(_, m)| same(m)) {
                return Err(MenuError::InUse(id));
            }
            let key = (menu.owner.clone(), menu.name.clone());
            match s.kept.remove(&key) {
                Some(kept) => {
                    menu.stocked |= kept.is_empty();
                    menu.put_back(kept);
                }
                None if s.kept.len() >= MAX_KEPT => return Err(MenuError::Full),
                None => {}
            }
        }
        // Fewer than `MAX_MENUS` ids are taken, so this ends.
        let mut id = s.last.wrapping_add(1);
        while id == 0 || s.menus.contains_key(&id) {
            id = id.wrapping_add(1);
        }
        s.last = id;
        s.menus.insert(id, menu);
        Ok(id)
    }

    pub fn view(&self, id: u32) -> Option<MenuView> {
        self.lock().menus.get(&id).map(Menu::view)
    }

    /// Replaces slot `i`, and gives back the real item that was in it, for
    /// the caller to use up or hand on.
    pub fn set_slot(&self, id: u32, i: usize, slot: Slot) -> Result<Option<Stack>, MenuError> {
        slot.check()?;
        let mut s = self.lock();
        let menu = s.menus.get_mut(&id).ok_or(MenuError::NoMenu(id))?;
        let rule = menu.rules.get_mut(i).ok_or(MenuError::Slot(i))?;
        let real = std::mem::replace(rule, slot.rule).may_pickup();
        Ok(std::mem::replace(&mut menu.stacks[i], slot.stack).filter(|_| real))
    }

    /// v1.13 Track 13: makes all of these changes, or none and says why.
    /// Returns the real items the changes took out, for the caller to hand
    /// on; with `spare`, an [`OnClose::Keep`] menu has put them away already,
    /// for its next opening, and the list only says what they were.
    pub fn update(
        &self,
        id: u32,
        title: Option<Text>,
        changes: &[SlotChange],
        spare: bool,
    ) -> Result<Vec<(usize, Stack)>, MenuError> {
        title.as_ref().map_or(Ok(()), check_title)?;
        let mut s = self.lock();
        let menu = s.menus.get_mut(&id).ok_or(MenuError::NoMenu(id))?;
        let mut seen = [false; MAX_ROWS * COLUMNS];
        let mut taken = Vec::new();
        for c in changes {
            let old = *menu.rules.get(c.slot).ok_or(MenuError::Slot(c.slot))?;
            if std::mem::replace(&mut seen[c.slot], true) {
                return Err(MenuError::Twice(c.slot));
            }
            let rule = c.rule.unwrap_or(old);
            Slot { stack: c.stack.flatten(), rule }.check()?;
            let real = old.may_pickup();
            if (c.stack.is_some() || real != rule.may_pickup())
                && let Some(stack) = menu.stacks[c.slot].filter(|_| real)
            {
                taken.push((c.slot, stack));
            }
        }
        let spare = spare && menu.on_close == OnClose::Keep;
        if spare && !taken.is_empty() {
            if menu.spare.stacks.len() + taken.len() > MAX_SPARE {
                return Err(MenuError::Spare);
            }
            menu.spare.stacks.extend(taken.iter().map(|(_, s)| *s));
        }
        for c in changes {
            let old = menu.rules[c.slot];
            let rule = c.rule.unwrap_or(old);
            if let Some(stack) = c.stack {
                menu.stacks[c.slot] = stack;
            } else if old.may_pickup() != rule.may_pickup() {
                menu.stacks[c.slot] = None;
            }
            menu.rules[c.slot] = rule;
        }
        if let Some(title) = title {
            menu.title = title;
        }
        Ok(taken)
    }

    pub fn set_title(&self, id: u32, title: Text) -> Result<(), MenuError> {
        check_title(&title)?;
        self.lock().menus.get_mut(&id).ok_or(MenuError::NoMenu(id))?.title = title;
        Ok(())
    }

    /// Closes the menu for `player`, or for everyone. Their screens close
    /// on their next check (within a tick), which settles the items as if
    /// they had closed it; it takes no more clicks meanwhile. A menu nobody
    /// has opened goes at once.
    pub fn close(&self, id: u32, player: Option<PlayerId>) -> Result<(), MenuError> {
        let mut s = self.lock();
        let menu = s.menus.get_mut(&id).ok_or(MenuError::NoMenu(id))?;
        for v in menu.viewers.iter_mut().filter(|v| player.is_none_or(|p| p == v.player)) {
            v.closing = true;
        }
        if menu.viewers.is_empty()
            && player.is_none()
            && let Some(menu) = s.menus.remove(&id)
            && menu.on_close == OnClose::Keep
        {
            s.put_away(menu);
        }
        Ok(())
    }

    /// Closes every menu of `owner` (its mod stopped).
    pub fn close_owner(&self, owner: &str) {
        let ids: Vec<u32> = self.lock().menus.iter().filter(|(_, m)| &*m.owner == owner).map(|(&id, _)| id).collect();
        for id in ids {
            let _ = self.close(id, None);
        }
    }

    /// v1.13 Track 13: the menus of `owner`, or all, each with who looks at
    /// it, the longest first.
    pub fn viewers(&self, owner: Option<&str>) -> Vec<(u32, Vec<PlayerId>)> {
        let s = self.lock();
        let of = s.menus.iter().filter(|(_, m)| owner.is_none_or(|o| *m.owner == *o));
        of.map(|(&id, m)| (id, m.viewers.iter().map(|v| v.player).collect())).collect()
    }

    /// What has happened since the last call, oldest first.
    pub fn take_events(&self) -> Vec<MenuEvent> {
        let mut s = self.lock();
        s.clicks.clear();
        s.events.drain(..).collect()
    }

    /// The items put away under this owner and name, or in the open menu.
    pub fn kept(&self, owner: &str, name: &str) -> Vec<Stack> {
        let s = self.lock();
        let open = s.menus.values().find(|m| m.on_close == OnClose::Keep && &*m.owner == owner && &*m.name == name);
        let kept = match open {
            Some(menu) => menu.kept(),
            None => s.kept.get(&(owner.into(), name.into())).cloned().unwrap_or_default(),
        };
        kept.slots.into_iter().map(|(_, s)| s).chain(kept.spare.stacks).collect()
    }

    fn join(&self, id: u32, player: PlayerId) -> Result<OpenMenu, MenuError> {
        let mut s = self.lock();
        let menu = s.menus.get_mut(&id).ok_or(MenuError::NoMenu(id))?;
        menu.viewers.retain(|v| v.player != player);
        menu.viewers.push(Viewer { player, closing: false });
        Ok(OpenMenu { menus: self.clone(), id, player, left: false })
    }

    /// The kept menus' items for the world's save, open ones included;
    /// `None` when there are none.
    pub fn serialize(&self) -> Option<String> {
        let s = self.lock();
        let open = s.menus.values().filter(|m| m.on_close == OnClose::Keep);
        let open: Vec<_> = open.filter_map(|m| Some(((m.owner.clone(), m.name.clone()), m.to_keep()?))).collect();
        let mut entries = s.unread.clone();
        for ((owner, name), kept) in s.kept.iter().chain(open.iter().map(|(k, v)| (k, v))) {
            let slots: Vec<_> = kept.slots.iter().map(|(i, s)| json!([i, stack_to_string(Some(*s))])).collect();
            let spare = kept.spare.stacks.iter().map(|s| stack_to_string(Some(*s)));
            let spare: Vec<_> = spare.chain(kept.spare.unread.iter().cloned()).collect();
            entries.push(json!({"owner": &**owner, "name": &**name, "slots": slots, "spare": spare}));
        }
        (!entries.is_empty()).then(|| Value::Array(entries).to_string())
    }

    /// [`ModMenus::serialize`]'s text. What this version can't read is kept
    /// and saved again.
    pub fn deserialize(text: &str) -> Self {
        let mut s = State::default();
        match serde_json::from_str(text) {
            Ok(Value::Array(entries)) => {
                for entry in entries {
                    let key = |k: &str| entry[k].as_str().filter(|n| valid_name(n)).map(Arc::<str>::from);
                    let (Some(owner), Some(name)) = (key("owner"), key("name")) else {
                        s.unread.push(entry);
                        continue;
                    };
                    s.kept.insert((owner, name), read_kept(&entry));
                }
            }
            _ => log::error!("The world's kept mod menus can't be read, so they start empty"),
        }
        Self(Arc::new(Mutex::new(s)))
    }
}

fn read_kept(entry: &Value) -> Kept {
    let mut kept = Kept::default();
    let list = |k: &str| entry[k].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut read = |slot: Option<usize>, text: &str| match stack_from_profile(text) {
        // An unknown item reads as nothing, and is no empty slot.
        None | Some(None) if text != "-" => kept.spare.unread.push(text.into()),
        Some(Some(stack)) if stack.count > 0 => match slot {
            Some(i) => kept.slots.push((i, stack)),
            None => kept.spare.stacks.push(stack),
        },
        _ => {}
    };
    for pair in list("slots") {
        if let Some(text) = pair[1].as_str() {
            read(pair[0].as_u64().and_then(|i| usize::try_from(i).ok()), text);
        }
    }
    for text in list("spare").iter().filter_map(Value::as_str) {
        read(None, text);
    }
    kept
}

/// One player's open menu.
pub struct OpenMenu {
    menus: ModMenus,
    id: u32,
    player: PlayerId,
    left: bool,
}

impl OpenMenu {
    pub fn id(&self) -> u32 {
        self.id
    }

    fn with<R>(&self, f: impl FnOnce(&mut Menu) -> R) -> Option<R> {
        self.menus.lock().menus.get_mut(&self.id).map(f)
    }

    /// Whether it is still there and nobody has closed it for this player.
    pub fn is_open(&self) -> bool {
        self.with(|m| m.viewers.iter().any(|v| v.player == self.player && !v.closing)) == Some(true)
    }

    /// How many slots it has.
    pub fn len(&self) -> usize {
        self.with(|m| m.stacks.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn title(&self) -> Text {
        self.with(|m| m.title.clone()).unwrap_or_default()
    }

    pub fn slot(&self, i: usize) -> Option<Slot> {
        self.with(|m| Some(Slot { stack: *m.stacks.get(i)?, rule: *m.rules.get(i)? }))?
    }

    pub fn stack(&self, i: usize) -> Option<Stack> {
        self.slot(i)?.stack
    }

    pub fn rule(&self, i: usize) -> Option<Rule> {
        self.slot(i).map(|s| s.rule)
    }

    pub(super) fn set_stack(&self, i: usize, stack: Option<Stack>) {
        self.with(|m| {
            if m.rules.get(i).is_some_and(|r| r.may_pickup()) {
                m.stacks[i] = stack;
            }
        });
    }

    /// Reports the click if slot `i` is a button. Whether it is one, so
    /// the click does nothing else.
    pub fn press(&self, i: usize, click: Click, button: u8) -> bool {
        if self.rule(i) != Some(Rule::Button) {
            return false;
        }
        if self.is_open() {
            self.menus.lock().report(self.id, self.player, What::Clicked { slot: i, button, click });
        }
        true
    }

    /// `PICKUP` on slot `i` with the cursor's stack.
    pub(super) fn click(&self, i: usize, cursor: &mut Option<Stack>, right: bool) {
        self.with(|m| match (m.rules.get(i), m.stacks.get_mut(i)) {
            (Some(Rule::Normal), Some(slot)) => click_slot(slot, cursor, right),
            (Some(Rule::Output), Some(slot)) => take_only(slot, cursor, right),
            _ => {}
        });
    }

    /// Shift-clicks `stack` in; returns what is left.
    pub(super) fn insert(&self, stack: Stack) -> Option<Stack> {
        self.with(|m| {
            let order = m.places();
            move_into(stack, &mut m.stacks, &order)
        })
        .unwrap_or(Some(stack))
    }

    /// The player's screen closed: the items they get now, if they were
    /// the last to look, and whether those drop.
    fn leave(mut self) -> (OnClose, Vec<Stack>) {
        self.part(true)
    }

    fn part(&mut self, settle: bool) -> (OnClose, Vec<Stack>) {
        let nothing = (OnClose::Keep, Vec::new());
        if std::mem::replace(&mut self.left, true) {
            return nothing;
        }
        let mut s = self.menus.lock();
        s.report(self.id, self.player, What::Closed);
        let Some(menu) = s.menus.get_mut(&self.id) else { return nothing };
        menu.viewers.retain(|v| v.player != self.player);
        if !menu.viewers.is_empty() || (!settle && menu.on_close != OnClose::Keep) {
            return nothing;
        }
        let Some(menu) = s.menus.remove(&self.id) else { return nothing };
        if menu.on_close == OnClose::Keep {
            s.put_away(menu);
            return nothing;
        }
        (menu.on_close, menu.real().map(|(_, s)| s).collect())
    }

    /// What a guest needs to draw it and work out its drags.
    pub fn to_lan(&self) -> Value {
        let Some(view) = self.menus.view(self.id) else { return json!({"id": self.id}) };
        let mut left = LAN_STACK_BYTES;
        let stacks: Vec<String> = view
            .slots
            .iter()
            .map(|s| {
                let mut text = stack_to_string(s.stack);
                if text.len() > left {
                    text = stack_to_string(s.stack.map(|s| Stack { payload: None, extra: None, ..s }));
                }
                left = left.saturating_sub(text.len());
                text
            })
            .collect();
        let rules: String = view.slots.iter().map(|s| char::from(s.rule.code())).collect();
        json!({"id": self.id, "title": text::to_json(&view.title), "slots": stacks, "rules": rules})
    }

    /// A guest's own copy of the menu its host shows it.
    pub fn from_lan(v: &Value, player: PlayerId) -> Option<Self> {
        let id = u32::try_from(v["id"].as_u64()?).ok()?;
        let texts = v["slots"].as_array()?;
        let rules = v["rules"].as_str()?.as_bytes();
        if texts.len() != rules.len() || texts.len() > MAX_ROWS * COLUMNS || !texts.len().is_multiple_of(COLUMNS) {
            return None;
        }
        let stacks = texts.iter().map(|t| t.as_str().and_then(stack_from_str).flatten().filter(|s| s.count > 0));
        let rules = rules.iter().map(|&c| Rule::ALL.into_iter().find(|r| r.code() == c).unwrap_or(Rule::Locked));
        let menu = Menu {
            owner: "".into(),
            name: "".into(),
            title: text::from_saved(&v["title"]),
            stacks: stacks.collect(),
            rules: rules.collect(),
            on_close: OnClose::Return,
            viewers: Vec::new(),
            spare: Spare::default(),
            stocked: false,
        };
        let menus = ModMenus::default();
        menus.lock().menus.insert(id, menu);
        menus.join(id, player).ok()
    }
}

/// A session that goes without closing its screen (the whole game, after
/// its save) still stops looking.
impl Drop for OpenMenu {
    fn drop(&mut self) {
        self.part(false);
    }
}

/// `Slot.tryRemove` where `mayPlace` is false: all of it, or half with the
/// right button, onto an empty cursor; onto a matching stack only whole.
fn take_only(slot: &mut Option<Stack>, cursor: &mut Option<Stack>, right: bool) {
    let Some(held) = *slot else { return };
    match cursor {
        None => {
            let n = if right { held.count.div_ceil(2) } else { held.count };
            *cursor = held.with_count(n);
            *slot = held.with_count(held.count - n);
        }
        Some(c) if c.stacks_with(&held) && u16::from(c.count) + u16::from(held.count) <= u16::from(c.max()) => {
            c.count += held.count;
            *slot = None;
        }
        Some(_) => {}
    }
}

impl PlayerSession {
    /// Starts looking at menu `id`. The adapter closes the screen the
    /// player has open first and shows this one after.
    pub fn open_mod_menu(&mut self, menus: &ModMenus, id: u32) -> Result<(), MenuError> {
        if self.vitals.is_dead() || !self.mode.can_interact() || self.menu.is_some() {
            return Err(MenuError::CantOpen);
        }
        self.menu = Some(menus.join(id, self.id)?);
        Ok(())
    }

    /// The mod menu this player has open.
    pub fn mod_menu(&self) -> Option<&OpenMenu> {
        self.menu.as_ref()
    }

    /// The mod menu this player has open, if it is `id`.
    pub fn mod_menu_as(&self, id: u32) -> Option<&OpenMenu> {
        self.menu.as_ref().filter(|m| m.id == id)
    }

    /// v1.13 Track 13: stops looking at the open mod menu now, before its
    /// screen has closed. What comes back to the player goes in the
    /// inventory, and what doesn't fit or drops waits for
    /// [`Self::drop_overflow`]. Whether one was open.
    pub fn close_mod_menu(&mut self) -> bool {
        let open = self.menu.is_some();
        let (back, dropped) = self.leave_mod_menu();
        for stack in back {
            self.take_or_spill(stack);
        }
        dropped.into_iter().for_each(|s| self.inventory.spill_stack(s));
        open
    }

    /// v1.13 Track 13: puts a stack in the inventory; what doesn't fit waits
    /// for [`Self::drop_overflow`].
    pub fn take_or_spill(&mut self, stack: Stack) {
        let left = self.inventory.add_stack(stack);
        if left > 0 {
            self.inventory.spill_stack(Stack { count: left, ..stack });
        }
    }

    /// v1.13 Track 13: holds the open mod menu aside while the screen it
    /// takes the place of closes, which would close it too. It has to go
    /// back with [`Self::put_mod_menu`].
    pub fn park_mod_menu(&mut self) -> Option<OpenMenu> {
        self.menu.take()
    }

    pub fn put_mod_menu(&mut self, menu: OpenMenu) {
        debug_assert!(self.menu.is_none());
        self.menu = Some(menu);
    }

    /// A guest's copy of the menu its host shows it, or none.
    pub fn show_lan_menu(&mut self, menu: Option<OpenMenu>) {
        self.menu = menu;
    }

    /// Stops looking at the open mod menu, for what closes a screen or
    /// ends a life. Returns the items to put back and those to drop.
    pub(super) fn leave_mod_menu(&mut self) -> (Vec<Stack>, Vec<Stack>) {
        match self.menu.take().map(OpenMenu::leave) {
            Some((OnClose::Drop, stacks)) => (Vec::new(), stacks),
            Some((_, stacks)) => (stacks, Vec::new()),
            None => (Vec::new(), Vec::new()),
        }
    }

    /// What [`Self::leave_mod_menu`] would return, for a save taken with
    /// the menu open. Of several players looking, only the first counts,
    /// so a save holds each item once.
    pub(super) fn mod_menu_for_save(&self) -> (Vec<Stack>, Vec<Stack>) {
        let owed = self.menu.as_ref().and_then(|m| m.menus.lock().owed(m.id, self.id));
        match owed {
            Some((OnClose::Drop, stacks)) => (Vec::new(), stacks),
            Some((_, stacks)) => (stacks, Vec::new()),
            None => (Vec::new(), Vec::new()),
        }
    }
}

#[cfg(test)]
mod tests;
