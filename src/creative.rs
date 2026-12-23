//! v0.18 Track 4: Java 26.3's creative inventory, the parts that don't
//! draw: the tabs and their item order, the grid's scrolling, the creative
//! slot click rules and the saved hotbars. The screen itself is
//! `app::creative`.
//!
//! The tabs come straight from `tests/fixtures/java/26.3/creative_tabs.json`
//! (`tools/extract_java_creative_fixtures.py` builds every tab with Java's
//! own `CreativeModeTabs` code): each entry is resolved to a VoxelCraft
//! stack once, on first use. Items the game doesn't register are skipped;
//! stack variants it can't express (painting variants and goat horn
//! instruments) leave their plain item once; `tests/creative_inventory.rs`
//! lists every skip against `registry_gaps.json`.
//!
//! Saved hotbars (`HotbarManager`): nine rows of nine stacks per install,
//! kept by the desktop game in `saves/hotbars.txt` (Java's `hotbar.nbt`
//! sits beside `options.txt` too), one line per row of
//! [`crate::inventory::stack_to_string`] fields.

use std::sync::OnceLock;

use serde_json::Value;

use crate::inventory::Stack;
use crate::item::Item;

/// `CreativeModeTab.Row`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Row {
    Top,
    Bottom,
}

/// `CreativeModeTab.Type`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Category,
    Hotbar,
    Search,
    Inventory,
}

/// One creative tab, as a player without operator permissions sees it.
#[derive(Debug)]
pub struct Tab {
    /// The registry id (`building_blocks`).
    pub id: String,
    pub title: String,
    pub row: Row,
    pub column: u8,
    pub kind: Kind,
    pub aligned_right: bool,
    pub show_title: bool,
    pub can_scroll: bool,
    pub icon: Item,
    /// What the tab shows, in Java's order.
    pub items: Vec<Stack>,
    /// What the tab adds to the search tab (Java's `TabVisibility`).
    pub search: Vec<Stack>,
}

impl Tab {
    /// `CreativeModeTab.shouldDisplay`: a category tab needs items.
    pub fn shown(&self) -> bool {
        self.kind != Kind::Category || !self.items.is_empty()
    }
}

/// Every tab, in registry order, with the search tab's own list.
#[derive(Debug)]
pub struct Catalogue {
    pub tabs: Vec<Tab>,
    /// The search tab's list: every other tab's search stacks in tab order,
    /// each stack once (`ItemStackLinkedSet.createTypeAndComponentsSet`).
    pub search: Vec<Stack>,
    /// Each search stack's creative tooltip ([`tooltip_text`]), lower
    /// case, one line a line, which [`Catalogue::search_hits`] matches
    /// against (v1.12 Track 7; its name and enchantment lines before).
    pub search_text: Vec<String>,
    /// v1.10 Track 2: each search stack's Java item id (without
    /// `minecraft:`), for `namespace:path` and `#tag` searches.
    pub search_ids: Vec<String>,
    /// `(tab, java item id)` of every entry left out, each once per tab.
    pub skipped: Vec<(String, String)>,
}

impl Catalogue {
    /// The index of the tab with registry id `id`.
    pub fn index(&self, id: &str) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// The tab Java opens first (`CreativeModeTabs.getDefaultTab`).
    pub fn default_tab(&self) -> usize {
        self.index("building_blocks").unwrap_or(0)
    }

    /// The tabs a player sees (`CreativeModeTabs.tabs`), as indices.
    pub fn shown(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.tabs.len()).filter(|&i| self.tabs[i].shown())
    }

    /// Indices into [`Catalogue::search`] of the stacks matching `query`,
    /// in the search tab's order, as `CreativeModeInventoryScreen
    /// .refreshSearchResults` finds them (v1.10 Track 2, Java 26.4's
    /// `SessionSearchTrees`):
    ///
    /// - `#tag`: the stacks in an item tag whose path holds `tag`, or for
    ///   `#namespace:path` whose namespace and path hold each part
    ///   (`creativeTagSearch`, an `IdSearchTree` of `ItemStack.tags`;
    ///   [`visible_tags`]);
    /// - text without a colon: a line of the stack's creative tooltip
    ///   ([`tooltip_text`], v1.12 Track 7) holds the whole text
    ///   (`FullTextSearchTree`'s plain-text `SuffixArray`);
    /// - `namespace:path`: the item id's namespace holds `namespace`, and
    ///   its path or a tooltip line holds `path`.
    pub fn search_hits(&self, query: &str) -> Vec<u16> {
        let query = query.to_lowercase();
        let all = 0..self.search.len() as u16;
        if let Some(tag) = query.strip_prefix('#') {
            let tags = visible_tags(tag);
            return all.filter(|&i| tags.iter().any(|t| t.holds(&self.search_ids[i as usize]))).collect();
        }
        // v1.13 Track 8: a mod's item is found by its name in the player's
        // language too, which the list can't hold: the language can change.
        let shown = |i: u16, text: &str| {
            self.search_ids[i as usize].contains(':')
                && crate::resource_pack::lang::mod_title(self.search[i as usize].item)
                    .is_some_and(|t| t.to_lowercase().contains(text))
        };
        let holds = |i: u16, text: &str| self.search_text[i as usize].contains(text) || shown(i, text);
        match query.split_once(':') {
            None => all.filter(|&i| holds(i, &query)).collect(),
            Some((namespace, path)) => {
                let (namespace, path) = (namespace.trim(), path.trim());
                // Every stack of the game's own is a `minecraft:` item.
                all.filter(|&i| {
                    let id = self.search_ids[i as usize].as_str();
                    let (space, id) = id.split_once(':').unwrap_or(("minecraft", id));
                    space.contains(namespace) && (id.contains(path) || holds(i, path))
                })
                .collect()
            }
        }
    }

    /// What tab `i` lists: its items, the search results, or nothing.
    pub fn items(&self, i: usize) -> &[Stack] {
        match self.tabs.get(i) {
            Some(t) if t.kind == Kind::Search => &self.search,
            Some(t) => &t.items,
            None => &[],
        }
    }
}

/// The catalogue, built on first use.
pub fn catalogue() -> &'static Catalogue {
    static CATALOGUE: OnceLock<Catalogue> = OnceLock::new();
    CATALOGUE.get_or_init(|| build(include_str!(concat!(env!("OUT_DIR"), "/creative_tabs.min.json")), false))
}

/// v1.5 Track 4: the catalogue an operator in Creative with the Operator
/// Items Tab option sees (`CreativeModeTabs.tryRebuildTabContents` with
/// `hasPermissions`): Operator Utilities and its items in search too. The
/// tabs are the same, in the same order, as [`catalogue`]'s.
pub fn operator_catalogue() -> &'static Catalogue {
    static CATALOGUE: OnceLock<Catalogue> = OnceLock::new();
    CATALOGUE.get_or_init(|| build(include_str!(concat!(env!("OUT_DIR"), "/creative_tabs.min.json")), true))
}

/// [`catalogue`], or [`operator_catalogue`] for an operator.
pub fn catalogue_for(operator: bool) -> &'static Catalogue {
    if operator { operator_catalogue() } else { catalogue() }
}

/// v1.6 Track 6: whether only an operator's catalogue offers `stack`: the
/// Operator Utilities items no other tab (or search) has.
pub fn operator_only(stack: &Stack) -> bool {
    static ONLY: OnceLock<Vec<Stack>> = OnceLock::new();
    ONLY.get_or_init(|| {
        let plain = catalogue();
        let offered = |s: &Stack| plain.search.contains(s) || plain.tabs.iter().any(|t| t.items.contains(s));
        let op = operator_catalogue();
        let mut only: Vec<Stack> = op
            .tabs
            .iter()
            .flat_map(|t| t.items.iter())
            .chain(op.search.iter())
            .filter(|s| !offered(s))
            .copied()
            .collect();
        only.dedup();
        only
    })
    .contains(stack)
}

/// The stack a fixture entry stands for, or `None` when VoxelCraft has no
/// such item. Components it can't express leave the plain item.
pub fn resolve(entry: &Value) -> Option<Stack> {
    let id = entry["item"].as_str()?;
    let item = java_item(id)?;
    let c = &entry["components"];
    if let Some(id_of_potion) = c["potion_contents"]["potion"].as_str() {
        // A potion the game lacks is a registry gap, not a water bottle.
        let p = crate::potion::Potion::from_id(id_of_potion)?;
        return match id {
            "potion" => Some(Stack::new(Item::potion(p), 1)),
            "splash_potion" => Some(Stack::new(Item::splash_potion(p), 1)),
            "lingering_potion" => Some(Stack::lingering_potion(p)),
            "tipped_arrow" => Some(Stack::tipped_arrow(p, 1)),
            _ => Some(Stack::new(item, 1)),
        };
    }
    if let Some(books) = c["stored_enchantments"].as_object() {
        let mut stack = Stack::new(item, 1);
        for (name, level) in books {
            let e = crate::enchant::Enchantment::from_name(name)?;
            stack.enchants.set(e, level.as_u64()? as u8);
        }
        return Some(stack);
    }
    if let Some(flight) = c["fireworks"]["flight_duration"].as_u64() {
        let fireworks = crate::content::fireworks::Fireworks { flight: flight as u8, explosions: Vec::new() };
        return Some(crate::content::fireworks::rocket(fireworks, 1));
    }
    if let Some(amplifier) = c["ominous_bottle_amplifier"].as_u64() {
        return Some(Stack::new(crate::world::trial::ominous_bottle(amplifier as u8), 1));
    }
    if let Some(effects) = c["suspicious_stew_effects"].as_array() {
        let [effect] = effects.as_slice() else { return Some(Stack::new(item, 1)) };
        let code = crate::entity::mooshroom::stew_code(effect["id"].as_str()?, effect["duration"].as_u64()? as u32)?;
        return Some(Stack { entity_data: code, ..Stack::new(Item::SUSPICIOUS_STEW, 1) });
    }
    // `Raid.getOminousBannerInstance`: Java's raid banner.
    if c.get("banner_patterns").is_some() {
        return (c["item_name"]["translate"] == "block.minecraft.ominous_banner")
            .then(crate::content::banner_patterns::ominous_banner);
    }
    Some(Stack::new(item, 1))
}

/// A Java item id as the game's item, by id or (as `tests/java_registry.rs`
/// resolves them) by its English name from `registry_names.json`.
fn java_item(id: &str) -> Option<Item> {
    let names = crate::java_registry::registry_names();
    let english = names["items"][id].as_str().or_else(|| names["blocks"][id].as_str()).unwrap_or_default();
    crate::java_registry::item(id, english)
}

/// The player's contents of a fixture tab (`items`, else `player`), or an
/// operator's (`operator`, where the tab has one).
fn contents(tab: &Value, operator: bool) -> &Value {
    if tab.get("items").is_some() {
        &tab["items"]
    } else if operator && tab.get("operator").is_some() {
        &tab["operator"]
    } else {
        &tab["player"]
    }
}

fn build(json: &str, operator: bool) -> Catalogue {
    let v: Value = serde_json::from_str(json).expect("creative_tabs.json is valid JSON");
    let mut tabs = Vec::new();
    let mut skipped = Vec::new();
    for t in v["tabs"].as_array().into_iter().flatten() {
        let id = t["id"].as_str().unwrap_or_default().to_string();
        let kind = match t["type"].as_str() {
            Some("hotbar") => Kind::Hotbar,
            Some("search") => Kind::Search,
            Some("inventory") => Kind::Inventory,
            _ => Kind::Category,
        };
        let mut list = |key: &str| -> Vec<Stack> {
            let entries = &contents(t, operator)[key];
            let mut out: Vec<Stack> = Vec::new();
            for e in entries.as_array().into_iter().flatten() {
                match resolve(e) {
                    Some(s) if !out.contains(&s) => out.push(s),
                    Some(_) => {}
                    None => {
                        let item = e["item"].as_str().unwrap_or_default().to_string();
                        if !skipped.contains(&(id.clone(), item.clone())) {
                            skipped.push((id.clone(), item));
                        }
                    }
                }
            }
            out
        };
        let (items, search) = if kind == Kind::Category {
            let items = list("display");
            let search = if contents(t, operator).get("search").is_some() { list("search") } else { items.clone() };
            (items, search)
        } else {
            (Vec::new(), Vec::new())
        };
        // A tab whose icon the game lacks (the operator tab's command block) shows a stick.
        let icon = t["icon"].as_str().and_then(java_item).unwrap_or(Item::STICK);
        tabs.push(Tab {
            title: t["title"].as_str().unwrap_or_default().to_string(),
            row: if t["row"] == "top" { Row::Top } else { Row::Bottom },
            column: t["column"].as_u64().unwrap_or(0) as u8,
            kind,
            aligned_right: t["aligned_right"] == true,
            show_title: t["show_title"] != false,
            can_scroll: t["can_scroll"] != false,
            icon,
            items,
            search,
            id,
        });
    }
    // v1.13 Track 1: the mods' blocks, then their items, end the tabs they
    // name, in the order of their numbers. The operators' tab stays empty
    // for everyone else.
    use crate::mods::content;
    let named = content::blocks().iter().map(|b| (b.def.tab, Item::from_block(b.default_state())));
    for (tab, item) in named.chain(content::items().iter().map(|i| (i.def.tab, i.item))) {
        let shown = |t: &&mut Tab| t.kind == Kind::Category && (operator || t.id != "op_blocks");
        if let Some(t) = tabs.iter_mut().filter(shown).find(|t| Some(t.id.as_str()) == tab) {
            t.items.push(Stack::new(item, 1));
            t.search.push(Stack::new(item, 1));
        }
    }
    let mut search: Vec<Stack> = Vec::new();
    for t in &tabs {
        for s in &t.search {
            if !search.contains(s) {
                search.push(*s);
            }
        }
    }
    let search_text = search.iter().map(search_haystack).collect();
    let search_ids = search.iter().map(crate::content::advanced_tooltip::java_id).collect();
    Catalogue { tabs, search, search_text, search_ids, skipped }
}

/// v1.12 Track 7: one item tag a `#` search found
/// (`CreativeModeInventoryScreen.visibleTags`), with the item ids (without
/// `minecraft:`) it holds.
#[derive(Clone, Debug)]
pub struct VisibleTag {
    /// The tag's location, `minecraft:logs`.
    pub id: String,
    members: std::collections::HashSet<String>,
}

impl VisibleTag {
    /// Whether the item with Java id `id` (without `minecraft:`) is in it.
    pub fn holds(&self, id: &str) -> bool {
        self.members.contains(id)
    }
}

/// v1.10 Track 2: every item tag `query` finds (`#` already taken off): a
/// tag whose path holds `query`, or for `namespace:path` whose namespace
/// and path hold each part (`CreativeModeInventoryScreen.updateVisibleTags`'
/// matcher, the same as the tag search tree's). The data packs' tags
/// count. v1.12 Track 7: each tag apart, sorted by id, for the search
/// tab's tooltips ([`tag_lines`]).
pub fn visible_tags(query: &str) -> Vec<VisibleTag> {
    let (namespace, path) = match query.split_once(':') {
        Some((n, p)) => (Some(n.trim()), p.trim()),
        None => (None, query.trim()),
    };
    let mut out = Vec::new();
    let packs = crate::datapack::active::active();
    for tag in crate::commands::tags::names(packs.as_deref(), "item") {
        let (tag_namespace, tag_path) = tag.split_once(':').unwrap_or(("minecraft", tag));
        if tag_path.contains(path) && namespace.is_none_or(|n| tag_namespace.contains(n)) {
            let mut members = std::collections::HashSet::new();
            if let Some(active) = &packs {
                // A loaded data pack's tags are already flattened.
                members.extend(active.tag("item", tag).into_iter().flatten().cloned());
            } else {
                tag_members(tag, &mut members, 0);
            }
            out.push(VisibleTag { id: format!("{tag_namespace}:{tag_path}"), members });
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out.dedup_by(|a, b| a.id == b.id);
    out
}

/// v1.12 Track 7: the lines a search-tab stack's tooltip shows for a `#`
/// search's tags (`visibleTags`, each `#` and its location in dark purple
/// in Java), for the tags in `tags` holding `stack`.
pub fn tag_lines(stack: &Stack, tags: &[VisibleTag]) -> Vec<String> {
    let id = crate::content::advanced_tooltip::java_id(stack);
    tags.iter().filter(|t| t.holds(&id)).map(|t| format!("#{}", t.id)).collect()
}

/// v1.12 Track 7: the titles of the category tabs that hold `stack`
/// (`CreativeModeTab.contains`, its search list; the count aside), in tab
/// order, which the creative screen's tooltips list in blue under the name
/// (`CreativeModeInventoryScreen`'s `tooltipProvider`).
pub fn tab_titles(catalogue: &Catalogue, stack: &Stack) -> Vec<String> {
    let one = Stack { count: 1, ..*stack };
    catalogue
        .tabs
        .iter()
        .filter(|t| t.kind == Kind::Category && t.search.contains(&one))
        .map(|t| t.title.clone())
        .collect()
}

/// Every item id item tag `tag` holds, through the tags it names.
fn tag_members(tag: &str, out: &mut std::collections::HashSet<String>, depth: u8) {
    for value in crate::commands::tags::builtin_values("item", tag) {
        match value.strip_prefix('#') {
            Some(inner) if depth < 16 => tag_members(inner, out, depth + 1),
            Some(_) => {}
            None => {
                out.insert(value.to_string());
            }
        }
    }
}

/// The CLI `catalog`'s filter: every word of `query` appears in the
/// stack's name or its tooltip's enchantment lines (the search tab follows
/// Java's search trees instead, [`Catalogue::search_hits`]).
pub fn matches(stack: &Stack, query: &str) -> bool {
    let text = haystack(stack);
    let query = query.to_lowercase().replace('_', " ");
    query.split_whitespace().all(|word| text.contains(word))
}

/// v1.12 Track 7: the lines of `stack`'s tooltip as the creative screen
/// shows them with advanced tooltips off (`ItemStack.getTooltipLines` with
/// `TooltipFlag.NORMAL.asCreative()`, which `SessionSearchTrees
/// .updateCreativeTooltips` indexes for the search tab; the item id is
/// an advanced line, so only `namespace:path` searches read it): the name,
/// then what the game's tooltips add (`app::hud`'s `stack_tooltip`): a
/// potion's effects, an armor trim's upgrade, a shulker box's contents, a
/// firework's flight and stars, a decorated pot's sides, enchantments, a
/// banner's or shield's layers, and `can_break` and `can_place_on`.
pub fn tooltip_text(stack: &Stack) -> Vec<String> {
    use crate::content::{banner_patterns, fireworks, shulker_box, trim};
    let mut lines = vec![stack.display_name().to_string()];
    lines.extend(crate::inventory::extra::container_loot_line(stack));
    let potion = stack
        .item
        .as_potion()
        .or(stack.item.as_splash_potion())
        .or(stack.lingering_contents())
        .or(stack.arrow_potion());
    if let Some(potion) = potion {
        lines.extend(potion.describe_lines());
    } else {
        lines.extend(trim::tooltip_lines(stack).into_iter().map(|(line, _)| line));
        lines.extend(shulker_box::tooltip_lines(stack));
        lines.extend(fireworks::tooltip_lines(stack));
        lines.extend(crate::world::utilities::pots::tooltip_lines(stack));
        let enchants = if stack.item == Item::ENCHANTED_BOOK { "stored_enchantments" } else { "enchantments" };
        if crate::inventory::extra::shows(stack, enchants) {
            lines.extend(stack.enchants.lines().into_iter().map(|(line, _)| line));
        }
        lines.extend(banner_patterns::layer_lines(stack));
        lines.extend(crate::entity::aquatic::variant::bucket_lines(stack));
    }
    lines.extend(crate::inventory::extra::tooltip_lines(stack).into_iter().map(|(line, _)| line));
    lines
}

/// What the search tab matches a stack by: its creative tooltip's lines
/// (`stripFormatting`, trimmed, the empty ones left out, lower case), one
/// a line, so a search never runs from one line into the next.
fn search_haystack(stack: &Stack) -> String {
    let lines: Vec<String> =
        tooltip_text(stack).iter().map(|line| line.trim().to_lowercase()).filter(|line| !line.is_empty()).collect();
    lines.join("\n")
}

/// What the CLI's `catalog` filter matches a stack by: its name and
/// enchantment lines, one a line.
fn haystack(stack: &Stack) -> String {
    let mut text = stack.display_name().to_lowercase();
    for (line, _) in stack.enchants.lines() {
        text.push('\n');
        text.push_str(&line.to_lowercase());
    }
    text
}

/// `ItemPickerMenu` scrolling over a list of `len` stacks: Java keeps a
/// fraction 0..1 and shows rows from `getRowIndexForScroll`.
pub mod scroll {
    /// Rows shown at once (`NUM_ROWS`) and stacks per row (`NUM_COLS`).
    pub const ROWS: usize = 5;
    pub const COLS: usize = 9;

    /// `calculateRowCount`: rows past the five shown (can be negative).
    pub fn hidden_rows(len: usize) -> i32 {
        len.div_ceil(COLS) as i32 - ROWS as i32
    }

    /// `canScroll`: more than 45 stacks.
    pub fn can_scroll(len: usize) -> bool {
        len > ROWS * COLS
    }

    /// `getRowIndexForScroll`: the first row shown.
    pub fn first_row(len: usize, offs: f32) -> usize {
        ((offs * hidden_rows(len) as f32 + 0.5) as i32).max(0) as usize
    }

    /// `subtractInputFromScroll`: a wheel turn of `lines` (up positive).
    pub fn wheel(len: usize, offs: f32, lines: f64) -> f32 {
        let rows = hidden_rows(len);
        if rows <= 0 {
            return offs;
        }
        (offs - (lines / f64::from(rows)) as f32).clamp(0.0, 1.0)
    }

    /// `mouseDragged` on the scrollbar: `y` below the grid's top edge
    /// (`topPos + 18`) puts the 15-pixel thumb's centre under the pointer
    /// over the bar's 112 - 15 travel.
    pub fn drag(y: f32) -> f32 {
        ((y - 7.5) / (112.0 - 15.0)).clamp(0.0, 1.0)
    }

    /// The thumb's top, below the bar's top (`(112 - 17) * scrollOffs`).
    pub fn thumb(offs: f32) -> f32 {
        ((112.0 - 17.0) * offs).trunc()
    }

    /// The stack shown in grid cell `cell` (0..45).
    pub fn at(len: usize, offs: f32, cell: usize) -> Option<usize> {
        let i = (first_row(len, offs) + cell / COLS) * COLS + cell % COLS;
        (i < len).then_some(i)
    }
}

/// `CreativeModeInventoryScreen.slotClicked` on a creative slot holding
/// `clicked` (`None` for an empty cell), with `cursor` the carried stack:
/// a left click (or a right click on an empty cursor) picks one up (a full
/// stack with shift); on the same stack, left adds one (fills it with
/// shift) and right takes one off; on another, left clears the cursor and
/// right takes one off.
pub fn click(cursor: &mut Option<Stack>, clicked: Option<Stack>, right: bool, shift: bool) {
    match (cursor.as_mut(), clicked) {
        (Some(c), Some(s)) if c.stacks_with(&s) => {
            if !right {
                if shift {
                    c.count = c.max();
                } else if c.count < c.max() {
                    c.count += 1;
                }
            } else {
                c.count -= 1;
            }
        }
        (None, Some(s)) => {
            *cursor = Some(Stack { count: if shift { s.max() } else { s.count.max(1) }, ..s });
        }
        (Some(_), _) if !right => *cursor = None,
        (Some(c), _) => c.count -= 1,
        (None, None) => {}
    }
    if cursor.is_some_and(|c| c.count == 0) {
        *cursor = None;
    }
}

/// `ContainerInput.CLONE` (middle click) on a creative slot: a full stack
/// onto an empty cursor.
pub fn clone(cursor: &mut Option<Stack>, clicked: Option<Stack>) {
    if cursor.is_none()
        && let Some(s) = clicked
    {
        *cursor = Some(Stack { count: s.max(), ..s });
    }
}

/// Saved hotbars: `HotbarManager.NUM_HOTBAR_GROUPS` rows of nine.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hotbars {
    pub rows: [[Option<Stack>; 9]; 9],
}

impl Hotbars {
    /// One line per row: nine `stack_to_string` fields separated by spaces.
    pub fn serialize(&self) -> String {
        let mut out = String::new();
        for row in &self.rows {
            let fields: Vec<String> = row.iter().map(|&s| crate::inventory::stack_to_string(s)).collect();
            out.push_str(&fields.join(" "));
            out.push('\n');
        }
        out
    }

    /// Reads [`Hotbars::serialize`]'s text; an unreadable slot or a missing
    /// row stays empty (`HotbarManager.load` logs and goes on).
    pub fn deserialize(text: &str) -> Self {
        let mut out = Self::default();
        for (row, line) in out.rows.iter_mut().zip(text.lines()) {
            for (slot, field) in row.iter_mut().zip(line.split(' ')) {
                *slot = crate::inventory::stack_from_str(field).flatten();
            }
        }
        out
    }

    /// `Hotbar.isEmpty`.
    pub fn is_empty(&self, row: usize) -> bool {
        self.rows.get(row).is_none_or(|r| r.iter().all(Option::is_none))
    }

    /// `Hotbar.storeFrom`: the inventory's hotbar, slots 0..9.
    pub fn store(&mut self, row: usize, inventory: &crate::inventory::Inventory) {
        if let Some(r) = self.rows.get_mut(row) {
            for (i, slot) in r.iter_mut().enumerate() {
                *slot = inventory.get(i);
            }
        }
    }

    /// `handleHotbarLoadOrSave` loading: the row replaces the hotbar.
    pub fn load(&self, row: usize, inventory: &mut crate::inventory::Inventory) {
        if let Some(r) = self.rows.get(row) {
            inventory.slots[..9].copy_from_slice(r);
        }
    }

    /// The Saved Hotbars tab's 81 cells (`selectTab` with `Type.HOTBAR`): a
    /// saved row's stacks, or for an empty row a locked placeholder in the
    /// row's own column (`None` here; the screen draws the hint).
    pub fn cells(&self) -> Vec<Option<Stack>> {
        self.rows.iter().flat_map(|r| r.iter().copied()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.12 Track 7: the search tab reads each stack's whole creative
    /// tooltip (`SessionSearchTrees.updateCreativeTooltips`): a potion's
    /// effect line and a rocket's flight line find them, as a book's
    /// stored enchantments do; the advanced id line isn't searched (a
    /// `namespace:path` search reads ids). A `#` search's tags are listed
    /// apart, and a stack's tooltip names the tags holding it and the
    /// category tabs listing it.
    #[test]
    fn search_reads_the_whole_creative_tooltip() {
        let c = catalogue();
        let at = |id: &str| c.search_ids.iter().position(|i| i == id).unwrap_or_else(|| panic!("{id}")) as u16;
        let swift = c
            .search
            .iter()
            .position(|s| s.item.as_potion().is_some_and(|p| p.describe_lines()[0].starts_with("Speed")));
        let swift = swift.expect("a potion of swiftness") as u16;
        // The effect's line without its duration (a colon would make the
        // text an id search).
        let line = c.search[swift as usize].item.as_potion().unwrap().describe_lines()[0].to_lowercase();
        let effect = line.split(" (").next().unwrap();
        assert!(!c.search[swift as usize].display_name().to_lowercase().contains("speed"));
        assert!(c.search_hits(effect).contains(&swift), "{effect}");
        let rocket = c.search.iter().position(|s| s.item == crate::content::fireworks::FIREWORK_ROCKET).unwrap() as u16;
        assert!(c.search_hits("flight duration").contains(&rocket));
        assert!(c.search_text.iter().all(|t| !t.contains("minecraft:")), "no advanced id line");
        assert!(c.search_hits("minecraft:oak_lo").contains(&at("oak_log")));
        let tags = visible_tags("logs");
        assert!(tags.iter().any(|t| t.id == "minecraft:logs"), "{:?}", tags.iter().map(|t| &t.id).collect::<Vec<_>>());
        assert!(tags.windows(2).all(|w| w[0].id < w[1].id), "sorted, each once");
        let log = c.search[at("oak_log") as usize];
        let lines = tag_lines(&log, &tags);
        assert!(lines.contains(&"#minecraft:logs".to_string()), "{lines:?}");
        assert!(lines.iter().all(|l| l.starts_with('#')));
        assert!(c.search_hits("#logs").contains(&at("oak_log")));
        let building = &c.tabs[c.index("building_blocks").unwrap()].title;
        let titles = tab_titles(c, &Stack { count: 64, ..log });
        assert!(titles.contains(building), "{titles:?}");
        assert!(tab_titles(c, &Stack::new(Item::STICK, 1)).iter().all(|t| t != building));
    }

    #[test]
    fn scrolling_follows_item_picker_menu() {
        // 100 stacks: 12 rows, 7 hidden.
        assert_eq!(scroll::hidden_rows(100), 7);
        assert!(scroll::can_scroll(46) && !scroll::can_scroll(45));
        assert_eq!(scroll::first_row(100, 0.0), 0);
        assert_eq!(scroll::first_row(100, 1.0), 7);
        // Rounds half up: 0.5 of 7 rows is 3.5 -> 4.
        assert_eq!(scroll::first_row(100, 0.5), 4);
        // One notch down is one row's share.
        let down = scroll::wheel(100, 0.0, -1.0);
        assert!((down - 1.0 / 7.0).abs() < 1e-6);
        assert_eq!(scroll::first_row(100, down), 1);
        assert_eq!(scroll::wheel(100, 0.0, 1.0), 0.0);
        assert_eq!(scroll::wheel(30, 0.3, -1.0), 0.3, "nothing hidden: no scroll");
        assert_eq!(scroll::drag(7.5), 0.0);
        assert_eq!(scroll::drag(104.5), 1.0);
        assert_eq!(scroll::thumb(1.0), 95.0);
        assert_eq!(scroll::at(100, 1.0, 0), Some(63));
        assert_eq!(scroll::at(100, 1.0, 44), None);
    }

    #[test]
    fn creative_clicks_follow_java() {
        let stone = Stack::new(Item::from_block(crate::world::block::Block::STONE), 1);
        let dirt = Stack::new(Item::from_block(crate::world::block::Block::DIRT), 1);
        let mut cursor = None;
        click(&mut cursor, Some(stone), false, false);
        assert_eq!(cursor.map(|c| c.count), Some(1), "a click takes one");
        click(&mut cursor, Some(stone), false, false);
        assert_eq!(cursor.map(|c| c.count), Some(2), "the same stack adds one");
        click(&mut cursor, Some(stone), false, true);
        assert_eq!(cursor.map(|c| c.count), Some(64), "shift fills it");
        click(&mut cursor, Some(stone), true, false);
        assert_eq!(cursor.map(|c| c.count), Some(63), "right takes one off");
        click(&mut cursor, Some(dirt), true, false);
        assert_eq!(cursor.map(|c| (c.item, c.count)), Some((stone.item, 62)));
        click(&mut cursor, Some(dirt), false, false);
        assert_eq!(cursor, None, "left on another stack deletes the held one");
        click(&mut cursor, Some(dirt), false, true);
        assert_eq!(cursor.map(|c| c.count), Some(64), "shift takes a full stack");
        let mut empty = None;
        clone(&mut empty, Some(dirt));
        assert_eq!(empty.map(|c| c.count), Some(64));
    }

    #[test]
    fn hotbars_round_trip_and_load() {
        let mut inv = crate::inventory::Inventory::default();
        inv.slots[0] = Some(Stack::new(Item::DIAMOND, 5));
        inv.slots[8] = Some(Stack::tipped_arrow(crate::potion::Potion(3), 2));
        let mut h = Hotbars::default();
        assert!(h.is_empty(2));
        h.store(2, &inv);
        assert!(!h.is_empty(2));
        let back = Hotbars::deserialize(&h.serialize());
        assert_eq!(back, h);
        let mut fresh = crate::inventory::Inventory::default();
        fresh.slots[4] = Some(Stack::new(Item::STICK, 1));
        back.load(2, &mut fresh);
        assert_eq!(fresh.slots[..9], inv.slots[..9]);
        assert_eq!(Hotbars::deserialize("garbage\n"), Hotbars::default());
    }
}
