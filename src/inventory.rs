//! Player inventory: 36 stack slots (the first 9 are the hotbar), four
//! armor slots, plus the stack held on the mouse cursor while the inventory
//! screen is open.

use crate::enchant::{self, Enchants};
use crate::item::{ArmorPiece, Item};

pub mod clicks;
pub mod components;
pub mod extra;
pub mod own;
use components::{Payload, StackPayload, Trim};

pub const HOTBAR_SLOTS: usize = 9;
pub const SLOTS: usize = 36;
/// Ordinary inventory order (hotbar first), as in `Inventory::add_stack`.
/// A menu's shift-click uses the menu's own slot order instead.
pub(crate) const SLOT_ORDER: [usize; SLOTS] = {
    let mut order = [0; SLOTS];
    let mut i = 0;
    while i < SLOTS {
        order[i] = i;
        i += 1;
    }
    order
};
/// Java's `Inventory.SLOT_OFFHAND`: the off-hand as a hand slot
/// ([`Inventory::get`], [`Inventory::wear`], [`Inventory::slot_mut`]).
pub const OFFHAND: usize = 40;
/// The most UTF-8 bytes a name may take. v1.0 R15b (AUT-04b): Java's anvil
/// takes 50 UTF-16 units (`AnvilMenu.MAX_NAME_LENGTH`), at most three bytes
/// each, so any name it allows fits (the old inline form kept 64).
pub const STACK_NAME_MAX: usize = 150;

/// v1.0 second gap round R7c (GEN-06): Java's `item_name` component
/// (`DataComponents.ITEM_NAME`), a stack's own default name: shown in place
/// of the item's name unless a custom name is set, not italic, and no bar
/// to the map tooltip's "Id" line (`MapId.addToTooltip` tests
/// `CUSTOM_NAME` only). Loot's `set_name` with `target: item_name` writes
/// it. It keeps the translation key, interned with its English text (a
/// few per world: the abandoned camp maps' eight).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ItemName(&'static (String, String));

impl ItemName {
    /// The name with translation key `key` (`[a-z0-9_.]`, at most 96
    /// bytes); `None` for anything else.
    pub fn new(key: &str) -> Option<Self> {
        let ok = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.';
        if key.is_empty() || key.len() > 96 || !key.bytes().all(ok) {
            return None;
        }
        type Table = rustc_hash::FxHashMap<&'static str, &'static (String, String)>;
        static TABLE: std::sync::OnceLock<std::sync::Mutex<Table>> = std::sync::OnceLock::new();
        let mut table = TABLE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        if let Some(&found) = table.get(key) {
            return Some(Self(found));
        }
        crate::interned::keep(2 * key.len());
        let entry: &'static (String, String) = Box::leak(Box::new((key.to_owned(), english(key))));
        table.insert(&entry.0, entry);
        Some(Self(entry))
    }

    /// The translation key (`filled_map.bamboo_camp_map`).
    pub fn key(self) -> &'static str {
        &self.0.0
    }

    /// The English text (`Bamboo Camp Map`).
    pub fn text(self) -> &'static str {
        &self.0.1
    }
}

/// English for an `item_name` key: Java's `en_us` text for the keys loot
/// sets (each word of the key's last part, capitalised: the camp maps'
/// `filled_map.<biome>_camp_map`).
fn english(key: &str) -> String {
    let last = key.rsplit('.').next().unwrap_or(key);
    last.split('_').filter(|w| !w.is_empty()).map(|w| w[..1].to_uppercase() + &w[1..]).collect::<Vec<_>>().join(" ")
}

/// A stack's custom display name. Java stores a rich text component; this
/// keeps the plain text through saves and item transforms. v1.0 R15b: the
/// text is interned (one copy of each distinct name for the session), so
/// [`Stack`] stays cheap to copy whatever the name's length; equal names
/// are equal handles.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct StackName(u32);

/// The interned names: the text of each handle (handle `n` is entry
/// `n - 1`; 0 is no name) and the handle of each text.
type NameTable = (Vec<&'static str>, rustc_hash::FxHashMap<&'static str, u32>);
static NAMES: std::sync::LazyLock<std::sync::RwLock<NameTable>> = std::sync::LazyLock::new(Default::default);

/// Names stored as components, by handle. Both the intern key and the save
/// field start with [`STYLED_MARK`]. Styled names follow with a JSON object.
/// A literal name starting with the marker uses a JSON string, which older
/// component readers also understand.
static NAME_COMPONENTS: std::sync::LazyLock<std::sync::RwLock<rustc_hash::FxHashMap<u32, crate::text::Text>>> =
    std::sync::LazyLock::new(Default::default);

/// What starts a name stored as a component.
const STYLED_MARK: char = '\u{1}';

/// The most bytes a styled name's saved component JSON may take.
pub const STYLED_NAME_MAX: usize = 8 * 1024;

impl StackName {
    pub fn new(text: &str) -> Option<Self> {
        if text.is_empty() {
            return Some(Self::default());
        }
        if text.len() > STACK_NAME_MAX {
            return None;
        }
        if text.starts_with(STYLED_MARK) {
            return Self::intern_component(&crate::text::Text::plain(text));
        }
        if let Some(&id) = NAMES.read().unwrap_or_else(|e| e.into_inner()).1.get(text) {
            return Some(Self(id));
        }
        let mut names = NAMES.write().unwrap_or_else(|e| e.into_inner());
        if let Some(&id) = names.1.get(text) {
            return Some(Self(id));
        }
        // Names are few (typed at anvils, read from saves) and live for the
        // session.
        crate::interned::keep(text.len());
        let text: &'static str = Box::leak(text.to_owned().into_boxed_str());
        names.0.push(text);
        let id = names.0.len() as u32;
        names.1.insert(text, id);
        Some(Self(id))
    }

    /// v1.8 Track 5: a name with styles, as Java's `custom_name` component
    /// keeps them (`/give`, `/item`, loot's `set_name`). Text without styles
    /// is [`Self::new`]'s; `None` when its words pass [`STACK_NAME_MAX`]
    /// or its JSON [`STYLED_NAME_MAX`].
    pub fn styled(text: &crate::text::Text) -> Option<Self> {
        if !text.is_styled() {
            return Self::new(text);
        }
        if text.len() > STACK_NAME_MAX {
            return None;
        }
        Self::intern_component(text)
    }

    fn intern_component(text: &crate::text::Text) -> Option<Self> {
        let key = format!("{STYLED_MARK}{}", crate::text::encode(text));
        if key.len() > STYLED_NAME_MAX {
            return None;
        }
        if let Some(&id) = NAMES.read().unwrap_or_else(|e| e.into_inner()).1.get(key.as_str()) {
            return Some(Self(id));
        }
        let mut names = NAMES.write().unwrap_or_else(|e| e.into_inner());
        if let Some(&id) = names.1.get(key.as_str()) {
            return Some(Self(id));
        }
        crate::interned::keep(3 * key.len());
        let plain: &'static str = Box::leak(text.as_str().to_owned().into_boxed_str());
        let key: &'static str = Box::leak(key.into_boxed_str());
        names.0.push(plain);
        let id = names.0.len() as u32;
        names.1.insert(key, id);
        NAME_COMPONENTS.write().unwrap_or_else(|e| e.into_inner()).insert(id, text.clone());
        Some(Self(id))
    }

    pub fn as_str(&self) -> Option<&'static str> {
        if self.0 == 0 {
            return None;
        }
        NAMES.read().unwrap_or_else(|e| e.into_inner()).0.get(self.0 as usize - 1).copied()
    }

    /// v1.8 Track 5: the name with its styles (plain for most names).
    pub fn text(&self) -> Option<crate::text::Text> {
        let plain = self.as_str()?;
        let component = NAME_COMPONENTS.read().unwrap_or_else(|e| e.into_inner()).get(&self.0).cloned();
        Some(component.unwrap_or_else(|| crate::text::Text::from(plain)))
    }

    /// v1.12 Track 6: a styled name's component JSON, for records that keep
    /// a name's words under their own key (a mob's `name`) and its styles
    /// beside them, which older builds skip; `None` for a plain name.
    pub fn styled_json(self) -> Option<serde_json::Value> {
        self.text().filter(crate::text::Text::is_styled).map(|t| crate::text::to_json(&t))
    }

    /// v1.12 Track 6: reads a record's name: the [`Self::styled_json`]
    /// beside it when there is one, else its plain `words`.
    pub fn from_record(words: &serde_json::Value, styled: &serde_json::Value) -> Self {
        let styled = (styled.is_object() || styled.is_array())
            .then(|| crate::text::from_json(styled))
            .flatten()
            .filter(|t| !t.is_empty())
            .and_then(|t| Self::styled(&t));
        styled.or_else(|| words.as_str().and_then(Self::new)).unwrap_or_default()
    }

    pub(crate) fn to_hex(self) -> String {
        let plain = self.as_str().unwrap_or("");
        match self.text() {
            Some(text) if text.is_styled() || plain.starts_with(STYLED_MARK) => {
                hex_text(&format!("{STYLED_MARK}{}", crate::text::encode(&text)))
            }
            _ => hex_text(plain),
        }
    }

    pub(crate) fn from_hex(text: &str) -> Option<Self> {
        let decoded = read_hex_text(text, STYLED_NAME_MAX)?;
        if let Some(json) = decoded.strip_prefix(STYLED_MARK)
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(json)
        {
            if let Some(literal) = value.as_str().filter(|s| s.starts_with(STYLED_MARK)) {
                return Self::new(literal);
            }
            if let Some(text) = crate::text::from_json(&value).filter(crate::text::Text::is_styled)
                && let Some(name) = Self::styled(&text)
            {
                return Some(name);
            }
        }
        // Older saves wrote leading markers literally. Only a real component
        // takes precedence when the same bytes could have meant either.
        Self::new(&decoded)
    }
}

fn hex_text(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(text.len() * 2);
    for &byte in text.as_bytes() {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 15) as usize] as char);
    }
    out
}

fn read_hex_text(text: &str, max_bytes: usize) -> Option<String> {
    if !text.len().is_multiple_of(2) || text.len() / 2 > max_bytes {
        return None;
    }
    let nibble = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    };
    let mut bytes = Vec::with_capacity(text.len() / 2);
    for pair in text.as_bytes().chunks(2) {
        bytes.push(nibble(pair[0])? << 4 | nibble(pair[1])?);
    }
    String::from_utf8(bytes).ok()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stack {
    pub item: Item,
    pub count: u8,
    /// Uses taken off a tool's durability (0 for everything else).
    pub damage: u16,
    /// Enchantments (an enchanted book's are the ones it stores).
    pub enchants: Enchants,
    /// Java's anvil prior-work penalty: levels added to the next anvil use.
    /// v1.0 R15b (AUT-04b): Java's int (it stops at `Integer.MAX_VALUE`).
    pub repair_cost: u32,
    /// A plain custom display name (Java uses a styled text component).
    pub name: StackName,
    /// Item-specific component payload: pre-1.15 bucket data, suspicious
    /// stew effect code (see entity::mooshroom), or potion
    /// index + 1 on tipped arrows and the bolt in a charged crossbow
    /// (u32::MAX = empty tipped bolt). Zero means no component.
    pub entity_data: u32,
    /// A lodestone compass's `lodestone_tracker`; `None` on everything else.
    pub lodestone: Option<Lodestone>,
    /// Saved map component. Clones share the same world map.
    pub map_id: Option<u32>,
    /// Immutable bounded bee occupant and honey payload, only on hive items.
    pub hive: Option<&'static crate::world::bees::HiveItem>,
    /// Java's `trim` component: an armor trim's pattern and material.
    pub trim: Option<Trim>,
    /// The interned variable-size component: bundle contents, book content
    /// or banner patterns (see [`components`]). `None` is the item default.
    pub payload: Option<StackPayload>,
    /// v1.0 second gap round R7c: Java's `item_name` ([`ItemName`]).
    pub item_name: Option<ItemName>,
    /// v1.1 Track 5: `lock`, `can_place_on`, `can_break`, `profile` and
    /// `note_block_sound` ([`extra`]). `None` is none of them.
    pub extra: Option<extra::StackExtra>,
}

/// Java's `LodestoneTracker` (always `tracked`, as a lodestone makes it):
/// the lodestone a compass points to, or `None` once that lodestone is gone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Lodestone {
    pub target: Option<(glam::IVec3, crate::world::terrain::Dimension)>,
}

impl Lodestone {
    /// `x_y_z_dimension`, or `-` with no target. A custom key may contain
    /// both the stack field separator (:) and the campfire's slot separator
    /// (/). Keep the original built-in names and encode the whole key.
    fn to_field(self) -> String {
        match self.target {
            Some((p, d @ crate::world::terrain::Dimension::Custom(_))) => {
                format!("{}_{}_{}_D{}", p.x, p.y, p.z, hex_text(d.name()))
            }
            Some((p, d)) => format!("{}_{}_{}_{}", p.x, p.y, p.z, d.name()),
            None => "-".into(),
        }
    }

    fn from_field(text: &str) -> Option<Self> {
        if text == "-" {
            return Some(Self { target: None });
        }
        let mut f = text.splitn(4, '_');
        let mut n = || f.next()?.parse::<i32>().ok();
        let pos = glam::IVec3::new(n()?, n()?, n()?);
        let name = f.next()?;
        let dimension = if let Some(key) = name.strip_prefix('D') {
            read_hex_text(key, crate::world::custom_dimension::MAX_ID)
                .as_deref()
                .and_then(crate::world::custom_dimension::saved_reference)
        } else {
            Some(crate::world::terrain::Dimension::from_name(name)?)
        };
        Some(Self { target: dimension.map(|d| (pos, d)) })
    }
}

impl Stack {
    pub fn new(item: impl Into<Item>, count: u8) -> Self {
        Self {
            item: item.into(),
            count,
            damage: 0,
            enchants: Enchants::NONE,
            repair_cost: 0,
            name: StackName::default(),
            entity_data: 0,
            lodestone: None,
            map_id: None,
            hive: None,
            trim: None,
            payload: None,
            item_name: None,
            extra: None,
        }
    }

    /// Whether `other` can merge into this stack: Java's
    /// `ItemStack.isSameItemSameComponents`, the same item with equal
    /// components (wear, enchantments, name, trim, payload and the rest).
    ///
    /// v1.13 Track 1: an item whose mod is missing stacks with nothing, not
    /// even its like: how many may be in one stack isn't known until the mod
    /// is back.
    pub fn stacks_with(&self, other: &Stack) -> bool {
        self.item == other.item
            && self.item != crate::mods::content::MISSING_ITEM
            && self.damage == other.damage
            && self.enchants == other.enchants
            && self.repair_cost == other.repair_cost
            && self.name == other.name
            && self.entity_data == other.entity_data
            && self.lodestone == other.lodestone
            && self.map_id == other.map_id
            && self.hive == other.hive
            && self.trim == other.trim
            && self.payload == other.payload
            && self.item_name == other.item_name
            && self.extra == other.extra
    }

    /// This stack with `payload` interned into its payload slot (an item
    /// default clears the slot, as Java drops it from the patch).
    pub fn with_payload(self, payload: Payload) -> Self {
        Stack { payload: payload.intern(), ..self }
    }

    /// The interned payload, if any.
    pub fn payload(&self) -> Option<&'static Payload> {
        self.payload.map(StackPayload::get)
    }

    /// `bundle_contents`: the stacks inside (none for an empty bundle).
    pub fn bundle_contents(&self) -> &'static [Stack] {
        match self.payload() {
            Some(Payload::Bundle(items)) => items,
            _ => &[],
        }
    }

    /// `writable_book_content`'s pages (none for a blank book).
    pub fn writable_pages(&self) -> &'static [String] {
        match self.payload() {
            Some(Payload::WritableBook(pages)) => pages,
            _ => &[],
        }
    }

    /// `written_book_content`.
    pub fn written_book(&self) -> Option<&'static components::WrittenBook> {
        match self.payload() {
            Some(Payload::WrittenBook(book)) => Some(book),
            _ => None,
        }
    }

    /// `banner_patterns` and `base_color`.
    pub fn banner_patterns(&self) -> Option<&'static components::BannerPatterns> {
        match self.payload() {
            Some(Payload::Banner(b)) => Some(b),
            _ => None,
        }
    }

    /// The enchantments that take effect when held or worn: a book's are
    /// only stored.
    pub fn active_enchants(&self) -> Enchants {
        if self.item == Item::ENCHANTED_BOOK { Enchants::NONE } else { self.enchants }
    }

    /// v1.13 Track 1: at least what is in it for a mod's item, whose limit
    /// may have been higher when the world was saved.
    ///
    /// v1.14 Track 6: its own `max_stack_size` when it has one.
    pub fn max(&self) -> u8 {
        if let Some(own) = self.own().and_then(|o| o.max_stack_size) {
            return own;
        }
        let most = self.item.max_stack();
        let modded = crate::mods::content::owns_item(self.item.0) || crate::mods::content::owns_block_item(self.item);
        if modded { most.max(self.count) } else { most }
    }

    pub fn with_name(mut self, name: &str) -> Option<Self> {
        self.name = StackName::new(name)?;
        Some(self)
    }

    pub fn display_name(&self) -> &str {
        // v1.14 Track 6: its own `item_name` (which Java's potions, heads
        // and books don't ask) and its potion's own name.
        if self.name.as_str().is_none()
            && let Some(own) = self.own()
        {
            if let Some(name) = self.own_potion_name() {
                return name;
            }
            if let Some(name) = own.item_name.as_ref().filter(|_| !self.names_itself()) {
                return &name.words;
            }
        }
        if self.name.as_str().is_none()
            && self.item == Item::TIPPED_ARROW
            && let Some(p) = self.arrow_potion()
        {
            return crate::item::tipped_arrow_name(p);
        }
        if self.name.as_str().is_none()
            && let Some(p) = self.lingering_contents()
        {
            return crate::item::lingering_name(p);
        }
        // v1.1 Track 5: `PlayerHeadItem.getName`, "%s's Head" for a
        // profile with a name (before the item's `item_name`).
        if self.name.as_str().is_none()
            && let Some(name) = self.extra.and_then(|e| e.head_name())
            && crate::world::skulls::kind_of_item(self.item) == Some(crate::world::skulls::Kind::Player)
        {
            return name;
        }
        // R7c: Java's `item_name` stands in for the item's name.
        if self.name.as_str().is_none()
            && let Some(name) = self.item_name
        {
            return name.text();
        }
        // `WrittenBookItem.getName`: the title; the ominous banner's `item_name`.
        if self.name.as_str().is_none() {
            if let Some(book) = crate::content::books::written(self)
                && !book.title.is_empty()
            {
                return &book.title;
            }
            if crate::content::banner_patterns::is_ominous(self) {
                return crate::content::banner_patterns::OMINOUS_NAME;
            }
            // R15c (AUT-04c): Java's names for the pattern items.
            if let Some(title) = crate::content::banner_patterns::pattern_item_title(self.item) {
                return title;
            }
        }
        // v1.13 Track 1: a mod item's English name, or the id of one whose
        // mod is missing.
        if self.name.as_str().is_none() {
            if let Some(id) = self.missing() {
                return id;
            }
            if let Some(title) = crate::mods::content::title(self.item) {
                return title;
            }
        }
        // `CompassItem.getName`.
        self.name.as_str().unwrap_or_else(|| match self.item {
            _ if self.lodestone.is_some() => "lodestone compass",
            // v1.14 Track 6: Java's crossbow, whatever it holds.
            Item::CHARGED_CROSSBOW => Item::CROSSBOW.name(),
            item => item.name(),
        })
    }

    /// v1.14 Track 6: whether Java's class of the item names the stack
    /// without asking its `item_name` (`PotionItem`, `TippedArrowItem`,
    /// `PlayerHeadItem` with a named profile, `WrittenBookItem` with a
    /// title, `CompassItem` on a lodestone).
    fn names_itself(&self) -> bool {
        self.base_potion().is_some()
            || matches!(self.item, Item::TIPPED_ARROW | Item::LINGERING_POTION)
            || self.lodestone.is_some()
            || crate::content::books::written(self).is_some_and(|b| !b.title.is_empty())
            || self.extra.and_then(|e| e.head_name()).is_some()
                && crate::world::skulls::kind_of_item(self.item) == Some(crate::world::skulls::Kind::Player)
    }

    /// v1.13 Track 1: the id (`gems:ruby`) of an item whose mod isn't
    /// installed, which this stack stands for.
    pub fn missing(&self) -> Option<&'static str> {
        if self.item != crate::mods::content::MISSING_ITEM {
            return None;
        }
        self.extra.and_then(|e| e.get().missing.as_deref())
    }

    /// The stack that keeps `count` of the missing item `id` (`gems:ruby`).
    pub fn of_missing(id: &str, count: u8) -> Self {
        let stack = Self::new(crate::mods::content::MISSING_ITEM, count);
        extra::with_extra(stack, |e| e.missing = Some(id.to_owned()))
    }

    /// Remaining durability as a fraction, for tools that have been used.
    /// `ItemStack.hasFoil`: the enchantment glint, on enchanted stacks
    /// (and enchanted books' stored enchantments), lodestone compasses and
    /// the items Java always draws with it (written books, the enchanted
    /// golden apple, the experience bottle, the Nether star, the End
    /// crystal). Slots, held and dropped items all draw it.
    pub fn has_foil(&self) -> bool {
        // v1.14 Track 6: its own `enchantment_glint_override` first.
        match self.own().and_then(|o| o.glint) {
            Some(glint) => glint,
            None => {
                let item = self.item.has_glint() && !self.removes("enchantment_glint_override");
                !self.active_enchants().is_empty() || item || self.lodestone.is_some()
            }
        }
    }

    pub fn wear(&self) -> Option<f32> {
        let max = self.durability()?;
        (self.damage > 0).then(|| 1.0 - self.damage as f32 / max as f32)
    }

    pub(crate) fn with_count(self, count: u8) -> Option<Stack> {
        (count > 0).then_some(Stack { count, ..self })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Inventory {
    pub slots: [Option<Stack>; SLOTS],
    pub cursor: Option<Stack>,
    /// Worn armor, indexed by [`ArmorPiece`].
    pub armor: [Option<Stack>; 4],
    /// The off-hand slot (Java's `Inventory.offhand`): swapped with the
    /// selected hotbar slot by the swap-hands key and used when the main
    /// hand's item does nothing.
    pub offhand: Option<Stack>,
    /// Stacks that didn't fit back (container leftovers, the cursor): the
    /// game drops them in the world. Saved with the inventory, so a save
    /// taken with a full inventory and a crafting screen open loses nothing.
    spill: Vec<Stack>,
    /// v1.4: gear that broke since [`Inventory::take_broken`], for the
    /// statistics. Not saved.
    broken: Broken,
}

/// Passing news, which says nothing about what an inventory holds.
#[derive(Clone, Debug, Default)]
struct Broken(Vec<Item>);

impl PartialEq for Broken {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Default for Inventory {
    fn default() -> Self {
        Self {
            slots: [None; SLOTS],
            cursor: None,
            armor: [None; 4],
            offhand: None,
            spill: Vec::new(),
            broken: Broken::default(),
        }
    }
}

impl Inventory {
    /// The carried slots and cursor sent to a LAN guest. Pending drops stay on the host.
    pub fn without_spill(&self) -> Self {
        Self { slots: self.slots, cursor: self.cursor, armor: self.armor, offhand: self.offhand, ..Self::default() }
    }

    pub fn with_hotbar(items: &[Item]) -> Self {
        let mut inv = Self::default();
        for (slot, &i) in inv.slots.iter_mut().zip(items) {
            *slot = Some(Stack::new(i, i.max_stack()));
        }
        inv
    }

    pub fn get(&self, slot: usize) -> Option<Stack> {
        // v1.0 final track F1: Java's off-hand index (`Inventory.SLOT_OFFHAND`).
        if slot == OFFHAND {
            return self.offhand;
        }
        self.slots[slot]
    }

    /// The stack in `slot`, the off-hand at [`OFFHAND`].
    pub fn slot_mut(&mut self, slot: usize) -> &mut Option<Stack> {
        if slot == OFFHAND { &mut self.offhand } else { &mut self.slots[slot] }
    }

    /// Java's swap-item-with-offhand action: the selected hotbar stack and
    /// the off-hand stack trade places. Always allowed; an empty hand swaps
    /// with a full one.
    pub fn swap_offhand(&mut self, slot: usize) {
        std::mem::swap(&mut self.slots[slot], &mut self.offhand);
    }

    /// Adds new (unworn) items, filling existing stacks first (hotbar
    /// before the main grid), then empty slots. Returns how many didn't fit.
    pub fn add(&mut self, item: impl Into<Item>, count: u8) -> u8 {
        self.add_stack(Stack::new(item, count))
    }

    /// Adds a stack like [`Inventory::add`], keeping its wear. Returns how
    /// many didn't fit.
    pub fn add_stack(&mut self, stack: Stack) -> u8 {
        let max = stack.max();
        let mut count = stack.count;
        for s in self.slots.iter_mut().flatten() {
            if s.stacks_with(&stack) && s.count < max {
                let n = count.min(max - s.count);
                s.count += n;
                count -= n;
                if count == 0 {
                    return 0;
                }
            }
        }
        for slot in self.slots.iter_mut() {
            if slot.is_none() {
                let n = count.min(max);
                *slot = Some(Stack { count: n, ..stack });
                count -= n;
                if count == 0 {
                    return 0;
                }
            }
        }
        count
    }

    /// Removes one item from a slot, returning it.
    pub fn take_one(&mut self, slot: usize) -> Option<Item> {
        let s = self.slots[slot]?;
        self.slots[slot] = s.with_count(s.count - 1);
        Some(s.item)
    }

    /// Wears the tool in `slot` by `uses` (unbreaking skips some); returns
    /// `true` if that broke it (the slot is then empty). Non-tools are
    /// untouched.
    pub fn wear(&mut self, slot: usize, uses: u16) -> bool {
        let Some(s) = self.slot_mut(slot) else { return false };
        let Some(max) = s.durability() else { return false };
        let uses = (0..uses).filter(|_| enchant::wears(s.enchants, false, enchant::roll())).count() as u16;
        s.damage = s.damage.saturating_add(uses);
        if s.damage >= max {
            let item = s.item;
            *self.slot_mut(slot) = None;
            self.broken.0.push(item);
            return true;
        }
        false
    }

    /// Mending: experience `points` picked up repair a random damaged
    /// mending item held in `selected` or worn, two durability per point.
    /// Returns the points left for the experience bar (Java 1.21).
    pub fn mend(&mut self, mut points: u32, selected: usize) -> u32 {
        let mendable = |s: &Option<Stack>| {
            s.is_some_and(|s| {
                s.damage > 0 && s.enchants.has(enchant::Enchantment::Mending) && s.item != Item::ENCHANTED_BOOK
            })
        };
        let mut cells: Vec<&mut Option<Stack>> = self.armor.iter_mut().filter(|s| mendable(s)).collect();
        if mendable(&self.slots[selected]) {
            cells.push(&mut self.slots[selected]);
        }
        if mendable(&self.offhand) {
            cells.push(&mut self.offhand);
        }
        while !cells.is_empty() && points > 0 {
            let pick = ((enchant::roll() * cells.len() as f32) as usize).min(cells.len() - 1);
            let Some(stack) = cells.swap_remove(pick) else { continue };
            let repair = points.saturating_mul(2).min(stack.damage as u32);
            stack.damage -= repair as u16;
            // An odd durability point costs no XP after integer rounding.
            // Continue with other pieces even if the XP count stayed the same.
            points -= repair / 2;
        }
        points
    }

    /// Total armor points worn (0..=20).
    pub fn armor_points(&self) -> u32 {
        self.armor.iter().flatten().filter_map(Stack::as_armor).map(|(p, m)| m.defense(p) as u32).sum()
    }

    /// Total armor toughness worn (2 per diamond piece, 3 per Netherite).
    pub fn armor_toughness(&self) -> f32 {
        self.armor.iter().flatten().filter_map(Stack::as_armor).map(|(_, m)| m.toughness()).sum()
    }

    /// Share of knockback the worn armor cancels (0.1 per Netherite piece).
    pub fn knockback_resistance(&self) -> f32 {
        self.armor.iter().flatten().filter_map(Stack::as_armor).map(|(_, m)| m.knockback_resistance()).sum()
    }

    /// `explosion_knockback_resistance`: Blast Protection's 0.15 per level on
    /// each worn piece, at most 1. Netherite's knockback resistance doesn't
    /// count against blasts.
    pub fn explosion_knockback_resistance(&self) -> f64 {
        let levels: u32 = self
            .armor
            .iter()
            .flatten()
            .map(|s| u32::from(s.active_enchants().level(crate::enchant::Enchantment::BlastProtection)))
            .sum();
        (0.15 * f64::from(levels)).min(1.0)
    }

    /// Puts on the armor in `slot`, swapping out whatever piece was worn
    /// there. Returns `false` if the slot holds no armor, or the worn piece
    /// is bound.
    pub fn equip(&mut self, slot: usize) -> bool {
        self.equip_in_mode(slot, false)
    }

    /// Java `Equippable.swapWithEquipmentSlot`: Creative copies into an
    /// empty equipment slot and may remove Binding; otherwise the old piece
    /// becomes the held stack. Identical components do not swap. From a
    /// larger stack one goes on and the old piece into the inventory; Java
    /// drops it where there is no room, here nothing swaps then.
    pub fn equip_in_mode(&mut self, slot: usize, creative: bool) -> bool {
        let Some(held) = self.get(slot) else { return false };
        let Some(piece) = held.equip_piece() else { return false };
        let worn = self.armor[piece as usize];
        if !self.can_unequip(piece, creative)
            || worn.is_some_and(|mut worn| {
                worn.count = held.count;
                worn == held
            })
        {
            return false;
        }
        if held.count > 1 {
            if let Some(worn) = worn {
                let mut roomy = self.clone();
                if roomy.add_stack(worn) > 0 {
                    return false;
                }
                *self = roomy;
            }
            self.armor[piece as usize] = Some(Stack { count: 1, ..held });
            if !creative {
                self.take_one(slot);
            }
            return true;
        }
        self.armor[piece as usize] = Some(held);
        self.slots[slot] = if creative && worn.is_none() { Some(held) } else { worn };
        true
    }

    /// Whether the worn piece can come off: curse of binding keeps it on
    /// outside creative.
    pub fn can_unequip(&self, piece: ArmorPiece, creative: bool) -> bool {
        creative || self.armor[piece as usize].is_none_or(|s| !s.enchants.has(enchant::Enchantment::BindingCurse))
    }

    /// Clicks an armor slot: only the matching piece goes in, and a bound
    /// piece stays on.
    pub fn click_armor(&mut self, piece: ArmorPiece, right: bool, creative: bool) {
        let fits = self.cursor.is_none_or(|c| c.wear_slot() == Some(piece));
        if !fits || !self.can_unequip(piece, creative) {
            return;
        }
        // An armor slot holds one item (`ArmorSlot.getMaxStackSize`), which
        // matters for stackable mob heads: a worn head never stacks, and
        // from a larger stack one goes on an empty slot and nothing swaps.
        if let Some(c) = &mut self.cursor {
            let slot = &mut self.armor[piece as usize];
            if slot.is_some_and(|s| c.stacks_with(&s)) {
                return;
            }
            if c.count > 1 {
                if slot.is_none() {
                    *slot = Some(Stack { count: 1, ..*c });
                    c.count -= 1;
                }
                return;
            }
        }
        click_slot(&mut self.armor[piece as usize], &mut self.cursor, right);
    }

    /// Clicks the off-hand slot: any stack goes in, as in Java.
    pub fn click_offhand(&mut self, right: bool) {
        click_slot(&mut self.offhand, &mut self.cursor, right);
    }

    /// Wears every armor piece for a hit of `damage` half hearts (a quarter
    /// of it, at least one use; unbreaking skips some). Returns the pieces
    /// that broke.
    pub fn wear_armor(&mut self, damage: f32) -> Vec<Item> {
        self.wear_armor_by(damage, crate::simulation::damage::DamageType::Generic)
    }

    /// v1.0 second gap round R3: [`Inventory::wear_armor`] for a hit of
    /// damage type `kind` (`LivingEntity.doHurtEquipment`): a piece whose
    /// `DAMAGE_RESISTANT` resists it (netherite armor and fire,
    /// `fireResistant()`) isn't worn by it (`ItemStack.canBeHurtBy`), and
    /// the elytra (`Equippable.damageOnHurt` false) is never worn by a hit.
    pub fn wear_armor_by(&mut self, damage: f32, kind: crate::simulation::damage::DamageType) -> Vec<Item> {
        let uses = ((damage / 4.0) as u16).max(1);
        let mut broken = Vec::new();
        for slot in &mut self.armor {
            let Some(s) = slot else { continue };
            if !s.damaged_on_hurt() || !s.hurt_by(kind) {
                continue;
            }
            let Some(max) = s.durability() else { continue };
            let worn = (0..uses).filter(|_| enchant::wears(s.enchants, true, enchant::roll())).count() as u16;
            s.damage = s.damage.saturating_add(worn);
            if s.damage >= max {
                broken.push(s.item);
                *slot = None;
            }
        }
        self.broken.0.extend(&broken);
        broken
    }

    /// What broke in this inventory since the last call.
    pub fn take_broken(&mut self) -> Vec<Item> {
        std::mem::take(&mut self.broken.0)
    }

    pub fn find(&self, item: impl Into<Item>) -> Option<usize> {
        let item = item.into();
        self.slots.iter().position(|s| s.is_some_and(|s| s.item == item))
    }

    /// Minecraft-style slot click with the cursor stack. Left click picks
    /// up, places, merges or swaps whole stacks; right click picks up half
    /// or places a single item.
    pub fn click(&mut self, slot: usize, right: bool) {
        click_slot(&mut self.slots[slot], &mut self.cursor, right);
    }

    /// Puts the cursor and container leftovers back in the inventory;
    /// whatever doesn't fit goes to the spill (see [`Inventory::take_spill`]).
    pub fn return_stacks(&mut self, stacks: impl IntoIterator<Item = Stack>) {
        for stack in self.cursor.take().into_iter().chain(stacks) {
            let left = self.add_stack(stack);
            if left > 0 {
                self.spill.push(Stack { count: left, ..stack });
            }
        }
    }

    /// Queues a stack that didn't fit anywhere for the game to drop
    /// (the recipe book's `placeItemBackInInventory` overflow).
    pub fn spill_stack(&mut self, stack: Stack) {
        self.spill.push(stack);
    }

    /// Takes the stacks that didn't fit, for the game to drop.
    pub fn take_spill(&mut self) -> Vec<Stack> {
        std::mem::take(&mut self.spill)
    }

    /// Empties every slot and the cursor (a dying player drops it all).
    /// Items with curse of vanishing are destroyed instead.
    pub fn take_all(&mut self) -> Vec<Stack> {
        let mut all: Vec<Stack> =
            self.slots.iter_mut().chain(&mut self.armor).chain([&mut self.offhand]).filter_map(Option::take).collect();
        all.extend(self.cursor.take());
        all.append(&mut self.spill);
        all.retain(|s| !s.active_enchants().has(enchant::Enchantment::VanishingCurse));
        all
    }

    /// `id:count` (or `id:count:damage` for worn tools) per slot, `-` for
    /// empty slots, comma separated. An optional `|` suffix holds the spill
    /// (older versions kept container leftovers there); saves without it
    /// still load. Worn armor follows a `#`, when there is any.
    pub fn serialize(&self) -> String {
        let mut text = self.slots.iter().map(|&s| stack_to_string(s)).collect::<Vec<_>>().join(",");
        if !self.spill.is_empty() {
            text.push('|');
            text.push_str(&self.spill.iter().map(|&s| stack_to_string(Some(s))).collect::<Vec<_>>().join(","));
        }
        // The off-hand stack is a fifth field after the four armor pieces, so
        // older builds that read four fields still load a newer save.
        if self.armor.iter().any(Option::is_some) || self.offhand.is_some() {
            text.push('#');
            let worn = self.armor.iter().map(|&s| stack_to_string(s));
            let mut fields: Vec<String> = worn.collect();
            if self.offhand.is_some() {
                fields.push(stack_to_string(self.offhand));
            }
            text.push_str(&fields.join(","));
        }
        text
    }

    pub fn deserialize(text: &str) -> Option<Self> {
        Self::read_slots(text, stack_from_str)
    }

    /// The host's saved player data, including full storage items which
    /// the LAN inventory sender only shows in abbreviated form.
    pub fn from_profile(text: &str) -> Option<Self> {
        Self::read_slots(text, stack_from_profile)
    }

    fn read_slots(text: &str, read: fn(&str) -> Option<Option<Stack>>) -> Option<Self> {
        let mut inv = Self::default();
        let (text, armor) = text.trim().split_once('#').unwrap_or((text.trim(), ""));
        let mut fields = armor.split(',').filter(|s| !s.is_empty());
        for (slot, part) in inv.armor.iter_mut().zip(fields.by_ref()) {
            *slot = read(part)?;
        }
        if let Some(part) = fields.next() {
            inv.offhand = read(part)?;
        }
        let (slots, returns) = text.split_once('|').unwrap_or((text, ""));
        let parts: Vec<&str> = slots.split(',').collect();
        if parts.len() != SLOTS {
            return None;
        }
        for (slot, part) in inv.slots.iter_mut().zip(parts) {
            *slot = read(part)?;
        }
        for part in returns.split(',').filter(|s| !s.is_empty()) {
            if let Some(stack) = read(part)? {
                inv.spill.push(stack);
            }
        }
        Some(inv)
    }
}

/// `id:count` (or `id:count:damage` for worn tools, and
/// `id:count:damage:enchantments:repair cost:name` for enchanted,
/// anvil-worked or named ones; enchantments and UTF-8 name bytes are hex;
/// then the `entity_data` component), or `-` for nothing. Optional trailing
/// fields follow, written up to the last one present with `~` for an absent
/// one: a lodestone compass's target, the map id, the hive payload, the
/// armor trim (`pattern.material`), the interned payload (unpadded
/// base64 JSON) and (R7c) the `item_name` translation key. Fields are only
/// ever appended, so every older string loads.
///
/// v1.13 Track 1: an item of a mod is written the same whether the mod is
/// installed or not: `MISSING_ITEM`'s number for an id, and its token
/// (`gems.ruby`) in the `item_name` field, before a `.` and the key when it
/// has one. Every version since 1.0 reads that number as an empty slot and
/// takes the field, so the rest of the container still loads there. (An id
/// of the full 97 characters is one too long for them.)
pub fn stack_to_string(stack: Option<Stack>) -> String {
    use crate::mods::content;
    let Some(s) = stack else { return "-".to_string() };
    let (mut id, mut item_name) = (s.item.0, s.item_name.map(|n| n.key().to_owned()));
    if content::owns_item(id) || content::owns_block_item(s.item) {
        let token = s.missing().map_or_else(|| content::saved::item_token(s.item), content::saved::id_token);
        item_name = Some(item_name.map_or_else(|| token.clone(), |key| format!("{token}.{key}")));
        id = content::MISSING_ITEM.0;
    }
    let extra = s.extra.and_then(extra::StackExtra::stack_field);
    match s {
        s if !s.enchants.is_empty()
            || s.repair_cost > 0
            || s.name.as_str().is_some()
            || s.entity_data > 0
            || s.lodestone.is_some()
            || s.map_id.is_some()
            || s.hive.is_some()
            || s.trim.is_some()
            || s.payload.is_some()
            || item_name.is_some()
            || extra.is_some() =>
        {
            let mut text = format!(
                "{}:{}:{}:{}:{}:{}:{}",
                id,
                s.count,
                s.damage,
                s.enchants.to_hex(),
                s.repair_cost,
                s.name.to_hex(),
                s.entity_data
            );
            let tail = [
                s.lodestone.map(Lodestone::to_field),
                s.map_id.map(|id| id.to_string()),
                s.hive.map(|h| h.to_hex()),
                s.trim.map(Trim::to_field),
                s.payload.map(|p| p.field().to_owned()),
                item_name,
                extra.map(str::to_owned),
            ];
            if let Some(last) = tail.iter().rposition(Option::is_some) {
                for field in &tail[..=last] {
                    text.push(':');
                    text.push_str(field.as_deref().unwrap_or("~"));
                }
            }
            text
        }
        s if s.damage > 0 => format!("{}:{}:{}", id, s.count, s.damage),
        s => format!("{}:{}", id, s.count),
    }
}

/// Parses [`stack_to_string`]'s format; `None` if malformed. Unknown item
/// ids (e.g. from a newer version) read as an empty slot.
pub fn stack_from_str(text: &str) -> Option<Option<Stack>> {
    read_stack(text, Payload::from_field)
}

pub(crate) fn stack_from_profile(text: &str) -> Option<Option<Stack>> {
    read_stack(text, Payload::decode_field)
}

fn read_stack(text: &str, read_payload: fn(&str) -> Option<Option<StackPayload>>) -> Option<Option<Stack>> {
    if text == "-" {
        return Some(None);
    }
    let mut fields = text.split(':');
    let mut item = Item(fields.next()?.parse().ok()?);
    let count: u8 = fields.next()?.parse().ok()?;
    let damage: u16 = fields.next().map_or(Some(0), |d| d.parse().ok())?;
    let enchants = fields.next().map_or(Some(Enchants::NONE), Enchants::from_hex)?;
    let repair_cost: u32 = fields.next().map_or(Some(0), |d| d.parse().ok())?;
    let name = fields.next().map_or(Some(StackName::default()), StackName::from_hex)?;
    let entity_data = fields.next().map_or(Some(0), |d| d.parse().ok())?;
    let lodestone = match fields.next() {
        Some("~") => None,
        Some(text) => Some(Lodestone::from_field(text)?),
        None => None,
    };
    let map_id = match fields.next() {
        Some("~") | None => None,
        Some(s) => Some(s.parse::<u32>().ok()?),
    };
    let hive = match fields.next() {
        Some("~") | None => None,
        Some(s) => Some(crate::world::bees::HiveItem::from_hex(s)?.intern()),
    };
    let trim = match fields.next() {
        Some("~") | None => None,
        Some(s) => Some(Trim::from_field(s)?),
    };
    let payload = match fields.next() {
        Some("~") | None => None,
        Some(s) => read_payload(s)?,
    };
    let mut item_name = fields.next().filter(|&s| s != "~");
    let mut missing = None;
    let modded = crate::mods::content::owns_item(item.0) || crate::mods::content::owns_block_item(item);
    if modded {
        // v1.13 Track 1: `MISSING_ITEM` and a name are a mod's item. No save
        // has another number of the mods' ranges, so one is an empty slot
        // like any unknown id, whatever is installed under it now.
        let Some(field) = item_name.filter(|_| item == crate::mods::content::MISSING_ITEM) else {
            return Some(None);
        };
        let end = field.match_indices('.').nth(1).map_or(field.len(), |(at, _)| at);
        (item, missing) = crate::mods::content::saved::item_from_token(&field[..end])?;
        item_name = field.get(end + 1..);
    }
    let item_name = match item_name {
        None => None,
        Some(s) => Some(ItemName::new(s)?),
    };
    let extra = match fields.next() {
        Some("~") | None => None,
        Some(s) => extra::StackExtra::from_field(s)?,
    };
    if fields.next().is_some() {
        return None;
    }
    // v0.4.0's axis-less bone block item is the axis bone block now.
    if item.block() == Some(crate::world::gadgets::LEGACY_BONE_BLOCK) {
        item = Item::from_block(crate::world::gadgets::BONE_BLOCK);
    }
    // The upper half tall dry grass had is the grass it was half of.
    if item == Item::from_block(crate::world::biome_plants::TALL_DRY_GRASS_TOP) {
        item = Item::from_block(crate::world::biome_plants::TALL_DRY_GRASS);
    }
    // v1.14 Track 6: a stack may have a `max_stack_size` of its own.
    let most = extra.and_then(|e| e.own()?.max_stack_size).unwrap_or_else(|| item.max_stack());
    let mut stack = (count > 0 && item.is_valid()).then(|| Stack {
        item,
        // A mod may have lowered its item's stack size: none is lost for it.
        count: if modded { count } else { count.min(most) },
        damage,
        enchants,
        repair_cost,
        name,
        entity_data,
        lodestone,
        map_id,
        hive,
        trim,
        payload,
        item_name,
        extra,
    });
    if let Some(s) = &mut stack {
        s.upgrade_bucket();
    }
    Some(match missing {
        Some(id) => stack.map(|s| extra::with_extra(s, |e| e.missing = Some(id))),
        None => stack,
    })
}

/// Moves as much of `stack` as fits into `slots`, visiting them in
/// `order`: onto matching stacks first, then into empty slots (shift-click).
/// Returns what's left.
pub fn move_into(stack: Stack, slots: &mut [Option<Stack>], order: &[usize]) -> Option<Stack> {
    let mut count = stack.count;
    for &i in order {
        if let Some(s) = &mut slots[i]
            && s.stacks_with(&stack)
        {
            let n = count.min(s.max().saturating_sub(s.count));
            s.count += n;
            count -= n;
        }
    }
    for &i in order {
        if count > 0 && slots[i].is_none() {
            let n = count.min(stack.max());
            slots[i] = Some(Stack { count: n, ..stack });
            count -= n;
        }
    }
    stack.with_count(count)
}

/// Minecraft-style click on one slot with the cursor stack; shared by every
/// container screen. Left click picks up, places, merges or swaps whole
/// stacks; right click picks up half or places a single item.
pub fn click_slot(slot: &mut Option<Stack>, cursor: &mut Option<Stack>, right: bool) {
    // A held or clicked bundle overrides the click first, as in Java.
    if crate::content::bundle::click(slot, cursor, right).is_some() {
        return;
    }
    match (*cursor, *slot, right) {
        (None, None, _) => {}
        (None, Some(st), false) => {
            *cursor = Some(st);
            *slot = None;
        }
        (None, Some(st), true) => {
            let half = st.count.div_ceil(2);
            *cursor = st.with_count(half);
            *slot = st.with_count(st.count - half);
        }
        (Some(c), None, false) => {
            *slot = Some(c);
            *cursor = None;
        }
        (Some(c), None, true) => {
            *slot = c.with_count(1);
            *cursor = c.with_count(c.count - 1);
        }
        (Some(c), Some(st), _) if c.stacks_with(&st) && st.max() > 1 => {
            let n = if right { 1.min(c.count) } else { c.count }.min(st.max().saturating_sub(st.count));
            *slot = st.with_count(st.count + n);
            *cursor = c.with_count(c.count - n);
        }
        (Some(c), Some(st), _) => {
            *slot = Some(c);
            *cursor = Some(st);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stack_of_heads_puts_one_on_the_head() {
        // `ArmorSlot.getMaxStackSize` is 1: a stack of heads leaves one worn.
        let head = crate::world::skulls::item(crate::world::skulls::Kind::Zombie);
        let mut inv = Inventory { cursor: Some(Stack::new(head, 5)), ..Inventory::default() };
        inv.click_armor(ArmorPiece::Helmet, false, false);
        assert_eq!(inv.armor[ArmorPiece::Helmet as usize], Some(Stack::new(head, 1)));
        assert_eq!(inv.cursor, Some(Stack::new(head, 4)));
        // Worn, it doesn't swap with or top up from a larger stack.
        inv.click_armor(ArmorPiece::Helmet, false, false);
        assert_eq!(inv.armor[ArmorPiece::Helmet as usize], Some(Stack::new(head, 1)));
        assert_eq!(inv.cursor, Some(Stack::new(head, 4)));
        // Nor with a single matching head, by either button.
        for right in [false, true] {
            inv.cursor = Some(Stack::new(head, 1));
            inv.click_armor(ArmorPiece::Helmet, right, false);
            assert_eq!(inv.armor[ArmorPiece::Helmet as usize], Some(Stack::new(head, 1)));
            assert_eq!(inv.cursor, Some(Stack::new(head, 1)));
        }
    }

    #[test]
    fn v0_4_bone_block_items_load_as_the_axis_bone_block() {
        let legacy = Item::from_block(crate::world::gadgets::LEGACY_BONE_BLOCK);
        let stack = stack_from_str(&format!("{}:12", legacy.0)).unwrap().unwrap();
        assert_eq!(stack.item, Item::from_block(crate::world::gadgets::BONE_BLOCK));
        assert_eq!(stack.count, 12);
    }
    use crate::item::{Tier, ToolKind};
    use crate::world::block::Block;

    #[test]
    fn add_fills_existing_stacks_then_empty_slots() {
        let mut inv = Inventory::default();
        assert_eq!(inv.add(Block::DIRT, 60), 0);
        assert_eq!(inv.add(Block::DIRT, 10), 0);
        assert_eq!(inv.get(0), Some(Stack::new(Block::DIRT, 64)));
        assert_eq!(inv.get(1), Some(Stack::new(Block::DIRT, 6)));
        inv.take_one(1);
        assert_eq!(inv.get(1).unwrap().count, 5);
    }

    #[test]
    fn full_inventory_reports_leftover() {
        let mut inv = Inventory::default();
        for _ in 0..SLOTS {
            inv.add(Block::STONE, 64);
        }
        assert_eq!(inv.add(Block::DIRT, 3), 3);
    }

    #[test]
    fn clicks_pick_place_merge_split_and_swap() {
        let mut inv = Inventory::default();
        inv.slots[0] = Some(Stack::new(Block::DIRT, 10));
        inv.slots[1] = Some(Stack::new(Block::DIRT, 60));
        inv.slots[2] = Some(Stack::new(Block::STONE, 1));

        inv.click(0, true); // pick up half
        assert_eq!(inv.cursor, Some(Stack::new(Block::DIRT, 5)));
        assert_eq!(inv.get(0).unwrap().count, 5);

        inv.click(1, false); // merge into 60 -> 64, 1 left on cursor
        assert_eq!(inv.get(1).unwrap().count, 64);
        assert_eq!(inv.cursor, Some(Stack::new(Block::DIRT, 1)));

        inv.click(2, false); // swap with stone
        assert_eq!(inv.get(2), Some(Stack::new(Block::DIRT, 1)));
        assert_eq!(inv.cursor, Some(Stack::new(Block::STONE, 1)));

        inv.click(5, true); // place one into empty slot
        assert_eq!(inv.get(5), Some(Stack::new(Block::STONE, 1)));
        assert_eq!(inv.cursor, None);
    }

    #[test]
    fn serialization_roundtrip() {
        let mut inv = Inventory::default();
        inv.add(Block::PLANKS, 70);
        inv.slots[20] = Some(Stack::new(Block::GLASS, 3));
        inv.slots[21] = Some(Stack::new(Item::COAL, 12));
        inv.slots[22] = Some(Stack { damage: 17, ..Stack::new(Item::tool(ToolKind::Pickaxe, Tier::Iron), 1) });
        let enchants = crate::enchant::Enchants::NONE.with(crate::enchant::Enchantment::Efficiency, 5);
        inv.slots[23] =
            Some(Stack { enchants, repair_cost: 3, ..Stack::new(Item::tool(ToolKind::Pickaxe, Tier::Diamond), 1) });
        inv.slots[24] = Stack::new(Item::DIAMOND, 1).with_name("Miner's \u{2728}");
        assert_eq!(inv.slots[24].unwrap().display_name(), "Miner's \u{2728}");
        assert_eq!(Inventory::deserialize(&inv.serialize()), Some(inv));
        assert!(Stack::new(Item::DIAMOND, 1).with_name(&"x".repeat(STACK_NAME_MAX + 1)).is_none());
    }

    /// v1.0 R15b (AUT-04b): every name Java's anvil takes (50 UTF-16 units,
    /// here 150 bytes of three-byte characters) fits and saves, and the
    /// prior-work penalty is an int that doubles up to `Integer.MAX_VALUE`.
    #[test]
    fn long_names_and_large_penalties_survive_saves_and_anvils() {
        let name = "\u{6f22}".repeat(50);
        assert_eq!(crate::enchant::valid_anvil_name(&name).as_deref(), Some(name.as_str()));
        assert!(crate::enchant::valid_anvil_name(&"\u{6f22}".repeat(51)).is_none());
        let mut inv = Inventory::default();
        inv.slots[0] = Stack::new(Item::DIAMOND, 1).with_name(&name).map(|s| Stack { repair_cost: 1 << 30, ..s });
        let back = Inventory::deserialize(&inv.serialize()).unwrap();
        assert_eq!(back, inv);
        assert_eq!(back.slots[0].unwrap().name.as_str(), Some(name.as_str()));
        assert_eq!(StackName::new(&name), StackName::new(&name.clone()), "equal names are one handle");
        let sword = Item::tool(ToolKind::Sword, Tier::Diamond);
        let worn = Stack { damage: 500, repair_cost: 1 << 30, ..Stack::new(sword, 1) };
        let repaired = crate::enchant::anvil_menu(worn, Some(Stack::new(Item::DIAMOND, 1)), None, true).unwrap();
        assert_eq!(repaired.output.repair_cost, i32::MAX as u32);
    }

    #[test]
    fn armor_equips_wears_and_saves() {
        use crate::item::ArmorMaterial;
        let helmet = Item::armor(ArmorPiece::Helmet, ArmorMaterial::Iron);
        let boots = Item::armor(ArmorPiece::Boots, ArmorMaterial::Leather);
        let mut inv = Inventory::with_hotbar(&[helmet, Item::STICK, boots]);
        assert!(inv.equip(0) && inv.equip(2) && !inv.equip(1));
        assert_eq!(inv.get(0), None);
        assert_eq!(inv.armor_points(), 3);

        // Only the matching piece fits a slot.
        inv.cursor = Some(Stack::new(Item::STICK, 1));
        inv.click_armor(ArmorPiece::Chestplate, false, false);
        assert_eq!(inv.armor[1], None);
        inv.cursor = None;

        let restored = Inventory::deserialize(&inv.serialize()).unwrap();
        assert_eq!(restored, inv);

        // Leather boots last 65 hits.
        for _ in 0..64 {
            assert!(inv.wear_armor(2.0).is_empty());
        }
        assert_eq!(inv.wear_armor(2.0), vec![boots]);
        assert_eq!(inv.armor_points(), 2);
        assert_eq!(inv.take_all(), vec![Stack::new(Item::STICK, 64), Stack { damage: 65, ..Stack::new(helmet, 1) }]);
    }

    #[test]
    fn old_block_only_saves_still_load() {
        let mut text = vec!["-"; SLOTS];
        text[0] = "3:64";
        text[5] = "9:2";
        let inv = Inventory::deserialize(&text.join(",")).unwrap();
        assert_eq!(inv.get(0), Some(Stack::new(Block::GRASS, 64)));
        assert_eq!(inv.get(5), Some(Stack::new(Block::COBBLESTONE, 2)));
    }

    #[test]
    fn tools_do_not_stack() {
        let pick = Item::tool(ToolKind::Pickaxe, Tier::Stone);
        let mut inv = Inventory::default();
        assert_eq!(inv.add(pick, 2), 0);
        assert_eq!(inv.get(0), Some(Stack::new(pick, 1)));
        assert_eq!(inv.get(1), Some(Stack::new(pick, 1)));

        // Clicking one tool onto another swaps rather than merging.
        inv.click(0, false);
        inv.click(1, false);
        assert_eq!(inv.cursor, Some(Stack::new(pick, 1)));
        assert_eq!(inv.get(1), Some(Stack::new(pick, 1)));
    }

    #[test]
    fn worn_stacks_keep_their_damage() {
        let sword = Stack { damage: 30, ..Stack::new(Item::tool(ToolKind::Sword, Tier::Wood), 1) };
        let mut inv = Inventory::default();
        inv.add_stack(sword);
        assert_eq!(inv.get(0), Some(sword));
        assert!((sword.wear().unwrap() - (1.0 - 30.0 / 59.0)).abs() < 1e-6);
        assert_eq!(Stack::new(Item::COAL, 1).wear(), None);
    }

    #[test]
    fn tools_wear_out_and_break() {
        use crate::item::{Tier, ToolKind};
        let pick = Item::tool(ToolKind::Pickaxe, Tier::Wood);
        let mut inv = Inventory::with_hotbar(&[pick, Item::STICK]);
        for _ in 0..58 {
            assert!(!inv.wear(0, 1));
        }
        assert_eq!(inv.get(0).unwrap().damage, 58);
        assert!(inv.wear(0, 1), "59 uses breaks a wooden pickaxe");
        assert_eq!(inv.get(0), None);
        assert!(!inv.wear(1, 1) && inv.get(1).unwrap().damage == 0, "sticks don't wear");
    }

    #[test]
    fn leftovers_that_do_not_fit_spill_and_survive_a_save() {
        let mut inv = Inventory::default();
        inv.slots.fill(Some(Stack::new(Block::STONE, 64)));
        inv.slots[0] = Some(Stack::new(Block::LOG, 63));
        inv.cursor = Some(Stack::new(Block::LOG, 10));
        let sword = Stack { damage: 30, ..Stack::new(Item::tool(ToolKind::Sword, Tier::Wood), 1) };
        inv.return_stacks([sword]);
        assert!(inv.cursor.is_none());
        assert_eq!(inv.get(0), Some(Stack::new(Block::LOG, 64)));
        assert_eq!(inv.spill, vec![Stack::new(Block::LOG, 9), sword]);

        let mut restored = Inventory::deserialize(&inv.serialize()).unwrap();
        assert_eq!(restored, inv);
        assert_eq!(restored.take_spill(), vec![Stack::new(Block::LOG, 9), sword]);
        assert!(restored.take_spill().is_empty());
        assert!(!restored.serialize().contains('|'));
    }

    #[test]
    fn move_into_tops_up_stacks_before_filling_gaps_in_order() {
        let mut slots = [None, Some(Stack::new(Block::DIRT, 60)), None, Some(Stack::new(Block::DIRT, 10))];
        let left = move_into(Stack::new(Block::DIRT, 64), &mut slots, &[3, 2, 1, 0]);
        assert_eq!(left, None);
        assert_eq!(slots.map(|s| s.map_or(0, |s| s.count)), [0, 64, 6, 64]);
        let left = move_into(Stack::new(Block::DIRT, 64), &mut slots, &[1, 3]);
        assert_eq!(left, Some(Stack::new(Block::DIRT, 64)), "nowhere to go");
    }

    #[test]
    fn mending_uses_leftover_xp_after_repairing_one_damage() {
        use crate::enchant::Enchantment;
        let mut inv = Inventory::default();
        let enchants = Enchants::NONE.with(Enchantment::Mending, 1);
        let helmet = Item::armor(ArmorPiece::Helmet, crate::item::ArmorMaterial::Iron);
        inv.armor[0] = Some(Stack { damage: 1, enchants, ..Stack::new(helmet, 1) });
        inv.slots[0] = Some(Stack { damage: 1, enchants, ..Stack::new(helmet, 1) });
        assert_eq!(inv.mend(1, 0), 1, "each odd point rounds down to zero XP used");
        assert_eq!(inv.armor[0].unwrap().damage, 0);
        assert_eq!(inv.get(0).unwrap().damage, 0, "the same orb repairs both pieces");
        inv.slots[0].as_mut().unwrap().damage = 5;
        assert_eq!(inv.mend(u32::MAX, 0), u32::MAX - 2, "large XP awards cannot overflow");
    }

    #[test]
    fn mending_vanishing_and_binding() {
        use crate::enchant::{Enchantment, Enchants};
        use crate::item::ArmorMaterial;
        let mending = Enchants::NONE.with(Enchantment::Mending, 1);
        let sword = Item::tool(ToolKind::Sword, Tier::Iron);
        let mut inv = Inventory::default();
        inv.slots[0] = Some(Stack { damage: 5, enchants: mending, ..Stack::new(sword, 1) });
        // 3 points repair 5 damage (two per point) and leave 1 point over.
        assert_eq!(inv.mend(3, 0), 1);
        assert_eq!(inv.get(0).unwrap().damage, 0);
        assert_eq!(inv.mend(3, 0), 3, "nothing left to mend");
        assert_eq!(inv.mend(3, 1), 3, "only the held slot counts");

        let helmet = Item::armor(ArmorPiece::Helmet, ArmorMaterial::Iron);
        let bound = Stack { enchants: Enchants::NONE.with(Enchantment::BindingCurse, 1), ..Stack::new(helmet, 1) };
        inv.armor[0] = Some(bound);
        inv.click_armor(ArmorPiece::Helmet, false, false);
        assert_eq!((inv.cursor, inv.armor[0]), (None, Some(bound)), "bound armor stays on");
        inv.slots[1] = Some(Stack::new(helmet, 1));
        assert!(!inv.equip(1));
        inv.click_armor(ArmorPiece::Helmet, false, true);
        assert_eq!(inv.cursor, Some(bound), "creative takes it off");

        inv.slots[2] =
            Some(Stack { enchants: Enchants::NONE.with(Enchantment::VanishingCurse, 1), ..Stack::new(sword, 1) });
        let dropped = inv.take_all();
        assert!(dropped.iter().all(|s| !s.enchants.has(Enchantment::VanishingCurse)));
        assert_eq!(dropped.len(), 3, "the vanishing sword is gone");
    }

    #[test]
    fn take_all_empties_slots_cursor_and_spill() {
        let mut inv = Inventory::with_hotbar(&[Item::STICK, Item::COAL]);
        inv.cursor = Some(Stack::new(Block::DIRT, 3));
        inv.spill.push(Stack::new(Block::SAND, 1));
        assert_eq!(inv.take_all().len(), 4);
        assert_eq!(inv, Inventory::default());
    }
}
