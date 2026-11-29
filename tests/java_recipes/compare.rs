//! Compares VoxelCraft's recipe data with the normalized Java 26.3 recipes in
//! `tests/fixtures/java/26.3/recipes.json`. Shared by `tests/java_recipes.rs`
//! and `examples/recipe_audit.rs`.
//!
//! A reference recipe is compared when its result and at least one
//! alternative of every ingredient slot are registered; alternatives
//! VoxelCraft doesn't register are left out of both sides. Shaped patterns
//! compare equal to their mirror image, as both games match them mirrored.

#![allow(dead_code)]

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use voxelcraft::{
    crafting::{self, Grid, Layout},
    inventory::Stack,
    item::Item,
    world::{block::Block, furnace},
};

pub const FIXTURE: &str = include_str!("../fixtures/java/26.3/recipes.json");
const REGISTRY: &str = include_str!("../fixtures/java/26.3/registry_names.json");

/// Reference recipes that are registered but intentionally absent or
/// different in VoxelCraft, each with the decision behind it.
pub const JAVA_ALLOWED: &[(&str, &str)] = &[];

/// The special grid recipes v0.15 Track B implements, run on example grids
/// (`BannerDuplicateRecipe`, `ShieldDecorationRecipe`, `BookCloningRecipe`,
/// `MapExtendingRecipe`). `None` for other keys.
fn special_check(key: &str) -> Option<Result<(), String>> {
    use voxelcraft::color::DyeColor;
    use voxelcraft::content::{banner_patterns as bp, books};
    let layered = |c: DyeColor| {
        bp::loom_result(
            Stack::new(bp::banner_item(c), 1),
            Stack::new(DyeColor::Black.dye(), 1),
            voxelcraft::inventory::components::BannerPattern::from_name("cross").unwrap(),
        )
        .unwrap()
    };
    let grid = |stacks: &[Stack]| {
        let mut g = Grid::new(3);
        for (cell, s) in g.cells.iter_mut().zip(stacks) {
            *cell = Some(*s);
        }
        g
    };
    let expect = |got: Option<Stack>, want: Option<Stack>| {
        if got == want { Ok(()) } else { Err(format!("{key}: got {got:?}, want {want:?}")) }
    };
    Some(if let Some(colour) = key.strip_prefix("crafting_special_bannerduplicate/") {
        let c = DyeColor::ALL
            .into_iter()
            .find(|c| format!("{}_banner_duplicate", c.adjective().replace(' ', "_")) == colour)?;
        let source = layered(c);
        let mut g = grid(&[source, Stack::new(bp::banner_item(c), 1)]);
        expect(g.result(), Some(source)).and_then(|_| {
            let rest = g.consume_with_remainders();
            if g.cells[0] == Some(source) && g.cells[1].is_none() && rest.is_empty() {
                Ok(())
            } else {
                Err(format!("{key}: the patterned banner should stay"))
            }
        })
    } else if key == "crafting_special_shielddecoration/shield_decoration" {
        let banner = layered(DyeColor::Red);
        let mut want = bp::patterns(&banner);
        want.base = Some(DyeColor::Red);
        let shield = bp::with_patterns(Stack::new(Item::SHIELD, 1), want);
        expect(grid(&[Stack::new(Item::SHIELD, 1), banner]).result(), Some(shield))
            .and_then(|_| expect(grid(&[shield, banner]).result(), None))
    } else if key == "crafting_special_bookcloning/book_cloning" {
        let pages = vec!["text".to_string()];
        let quill = books::edit(Stack::new(Item::WRITABLE_BOOK, 1), &pages).unwrap();
        let original = books::sign(quill, &pages, "Title", "Author").unwrap();
        let copies = grid(&[original, Stack::new(Item::WRITABLE_BOOK, 1), Stack::new(Item::WRITABLE_BOOK, 1)]).result();
        match copies.and_then(|c| books::written(&c).map(|b| (c.count, b.generation))) {
            Some((2, 1)) => Ok(()),
            other => Err(format!("{key}: copies {other:?}")),
        }
    } else if key == "crafting_decorated_pot/decorated_pot" {
        // v1.0 second gap round R5: `DecoratedPotRecipe`, a sherd at the
        // back and bricks elsewhere.
        use voxelcraft::inventory::components::PotDecorations;
        let sherd = Item::from_name("snort pottery sherd").unwrap();
        let mut g = Grid::new(3);
        for (i, item) in [(1, sherd), (3, Item::BRICK), (5, Item::BRICK), (7, Item::BRICK)] {
            g.cells[i] = Some(Stack::new(item, 1));
        }
        let mut want = PotDecorations::all_brick();
        want.sides[PotDecorations::BACK] = Some(Stack::new(sherd, 1));
        expect(g.result(), Some(voxelcraft::world::utilities::pots::pot_item(want)))
    } else if key == "crafting_special_repairitem/repair_item" {
        // v1.0 second gap round R5: `RepairItemRecipe` on two worn swords
        // (250 uses: 150 + 50 + 12 remaining), its curses kept.
        let sword = Item::tool(voxelcraft::item::ToolKind::Sword, voxelcraft::item::Tier::Iron);
        let mut a = Stack::new(sword, 1);
        a.damage = 100;
        a.enchants = voxelcraft::enchant::Enchants::NONE
            .with(voxelcraft::enchant::Enchantment::Sharpness, 2)
            .with(voxelcraft::enchant::Enchantment::VanishingCurse, 1);
        let mut b = Stack::new(sword, 1);
        b.damage = 200;
        let mut want = Stack::new(sword, 1);
        want.damage = 250 - (150 + 50 + 12);
        want.enchants = voxelcraft::enchant::Enchants::NONE.with(voxelcraft::enchant::Enchantment::VanishingCurse, 1);
        expect(grid(&[a, b]).result(), Some(want)).and_then(|_| expect(grid(&[a, b, b]).result(), None))
    } else if let Some(special) = firework_special(key) {
        // v0.16 Track B: `FireworkStarRecipe`, `FireworkStarFadeRecipe` and
        // `FireworkRocketRecipe` on example grids.
        special
    } else if key == "crafting_special_mapextending/map_extending" {
        let mut maps = voxelcraft::world::maps::MapStorage::default();
        let data = voxelcraft::world::maps::MapData::fresh(
            0,
            0,
            0,
            voxelcraft::world::terrain::Dimension::Overworld,
            true,
            false,
        );
        let map = maps.create(data, Item::FILLED_MAP);
        let mut g = Grid::new(3);
        for (i, cell) in g.cells.iter_mut().enumerate() {
            *cell = Some(if i == 4 { map } else { Stack::new(Item::PAPER, 1) });
        }
        match g.result_in(&maps) {
            None => Err(format!("{key}: no result")),
            Some(mut result) => {
                maps.post_process(&mut result);
                match maps.describe(&result) {
                    Some((1, false)) if result.map_id != map.map_id => Ok(()),
                    other => Err(format!("{key}: zoomed map {other:?}")),
                }
            }
        }
    } else {
        return None;
    })
}

/// v0.16 Track B's firework recipes on example grids: a red star with a
/// trail, the same star faded to white, and a two-gunpowder rocket of two
/// stars. `None` for other keys.
fn firework_special(key: &str) -> Option<Result<(), String>> {
    use voxelcraft::color::DyeColor;
    use voxelcraft::content::fireworks as fw;
    let grid = |stacks: &[Stack]| {
        let mut g = Grid::new(3);
        for (cell, s) in g.cells.iter_mut().zip(stacks) {
            *cell = Some(*s);
        }
        g
    };
    let one = |item: Item| Stack::new(item, 1);
    let red = fw::firework_color(DyeColor::Red);
    let star = fw::star(fw::Explosion {
        shape: fw::Shape::SmallBall,
        colors: vec![red],
        fade_colors: vec![],
        trail: true,
        twinkle: false,
    });
    let check = |got: Option<Stack>, want: Stack| {
        if got == Some(want) { Ok(()) } else { Err(format!("{key}: got {got:?}, want {want:?}")) }
    };
    Some(match key {
        "crafting_special_firework_star/firework_star" => {
            check(grid(&[one(Item::GUNPOWDER), one(DyeColor::Red.dye()), one(Item::DIAMOND)]).result(), star)
        }
        "crafting_special_firework_star_fade/firework_star_fade" => {
            let faded = fw::star(fw::Explosion {
                fade_colors: vec![fw::firework_color(DyeColor::White)],
                ..fw::explosion(&star).unwrap().clone()
            });
            check(grid(&[star, one(DyeColor::White.dye())]).result(), faded)
        }
        "crafting_special_firework_rocket/firework_rocket" => {
            let explosion = fw::explosion(&star).unwrap().clone();
            let want = fw::rocket(fw::Fireworks { flight: 2, explosions: vec![explosion.clone(), explosion] }, 3);
            check(grid(&[one(Item::PAPER), one(Item::GUNPOWDER), one(Item::GUNPOWDER), star, star]).result(), want)
        }
        _ => return None,
    })
}

/// VoxelCraft recipes with no Java 26.3 counterpart that are kept, by
/// result name, with the reason.
pub const VOXELCRAFT_ALLOWED: &[(&str, &str)] = &[];

/// Java ids whose VoxelCraft item has another name: Java's `snow` is the
/// layer and `snow_block` the full block; 26.3 renamed the chain.
const ALIASES: &[(&str, &str)] = &[("snow", "snow layer"), ("snow_block", "snow"), ("iron_chain", "chain")];

/// Java names resolved to VoxelCraft items, and back.
pub struct Names {
    by_name: HashMap<String, Item>,
    by_item: HashMap<Item, String>,
}

impl Names {
    pub fn load() -> Self {
        let registry: Value = serde_json::from_str(REGISTRY).unwrap();
        let items: BTreeMap<String, Item> = Item::all_items().map(|i| (i.name().to_string(), i)).collect();
        let mut by_name = HashMap::new();
        for (id, display) in registry["items"].as_object().unwrap() {
            // Non-block items first, so `wheat` is the item, not the crop.
            let spaced = id.replace('_', " ");
            let display = display.as_str().unwrap().to_lowercase();
            if let Some(&(_, ours)) = ALIASES.iter().find(|(java, _)| java == id) {
                by_name.insert(id.clone(), Item::from_name(ours).unwrap());
                continue;
            }
            let found = items
                .get(&spaced)
                .copied()
                .or_else(|| Item::from_name(id))
                .or_else(|| (!display.is_empty()).then(|| Item::from_name(&display)).flatten());
            if let Some(item) = found {
                by_name.insert(id.clone(), item);
            }
        }
        let mut by_item = HashMap::new();
        for (name, &item) in &by_name {
            let entry = by_item.entry(item).or_insert_with(|| name.clone());
            // Two names on one item is a resolution bug; keep the first for messages.
            if entry != name && name < entry {
                *entry = name.clone();
            }
        }
        Self { by_name, by_item }
    }

    pub fn item(&self, name: &str) -> Option<Item> {
        self.by_name.get(name).copied()
    }

    /// The Java name of `item`, or its VoxelCraft name in angle brackets.
    pub fn name(&self, item: Item) -> String {
        self.by_item.get(&item).cloned().unwrap_or_else(|| format!("<{}>", item.name()))
    }

    /// Java names whose VoxelCraft item is named differently, for review.
    pub fn renamed(&self) -> Vec<(String, String)> {
        let mut out: Vec<_> = self
            .by_name
            .iter()
            .filter(|(id, item)| id.replace('_', " ") != item.name())
            .map(|(id, item)| (id.clone(), item.name().to_string()))
            .collect();
        out.sort();
        out
    }

    /// Java names that resolve to the same VoxelCraft item.
    pub fn collisions(&self) -> Vec<(Item, Vec<String>)> {
        let mut groups: BTreeMap<u16, Vec<String>> = BTreeMap::new();
        for (name, item) in &self.by_name {
            groups.entry(item.0).or_default().push(name.clone());
        }
        groups
            .into_iter()
            .filter(|(_, v)| v.len() > 1)
            .map(|(id, mut v)| {
                v.sort();
                (Item(id), v)
            })
            .collect()
    }
}

/// The reference data with tags expanded.
pub struct Reference {
    pub fixture: Value,
    pub names: Names,
}

/// The registered alternatives of one ingredient, and whether every
/// alternative is registered.
pub type Alternatives = BTreeSet<u16>;

impl Reference {
    pub fn load() -> Self {
        Self { fixture: serde_json::from_str(FIXTURE).unwrap(), names: Names::load() }
    }

    pub fn recipes(&self, kind: &str) -> impl Iterator<Item = (&str, &Value)> {
        self.fixture["recipes"][kind].as_object().into_iter().flatten().map(|(k, v)| (k.as_str(), v))
    }

    pub fn kinds(&self) -> Vec<String> {
        self.fixture["recipes"].as_object().unwrap().keys().cloned().collect()
    }

    /// Every alternative name of an ingredient value.
    pub fn names_of(&self, value: &Value) -> Vec<String> {
        match value {
            Value::String(s) if s.starts_with('#') => self.fixture["item_tags"][&s[1..]]
                .as_array()
                .unwrap_or_else(|| panic!("tag {s}"))
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect(),
            Value::String(s) => vec![s.clone()],
            Value::Array(list) => list.iter().map(|v| v.as_str().unwrap().to_string()).collect(),
            other => panic!("ingredient {other}"),
        }
    }

    /// The registered items of an ingredient; `None` when none is registered.
    pub fn ingredient(&self, value: &Value) -> Option<Alternatives> {
        let set: Alternatives = self.names_of(value).iter().filter_map(|n| self.names.item(n)).map(|i| i.0).collect();
        (!set.is_empty()).then_some(set)
    }

    /// Names in a recipe that VoxelCraft doesn't register (for the report).
    pub fn missing_names(&self, recipe: &Value) -> Vec<String> {
        let mut out = BTreeSet::new();
        let mut visit = |v: &Value| {
            for n in self.names_of(v) {
                if self.names.item(&n).is_none() {
                    out.insert(n);
                }
            }
        };
        for (key, value) in recipe.as_object().unwrap() {
            match key.as_str() {
                "result" if value.is_string() => visit(value),
                "key" => value.as_object().unwrap().values().for_each(&mut visit),
                "ingredients" => value.as_array().unwrap().iter().for_each(&mut visit),
                "result"
                | "count"
                | "components"
                | "pattern"
                | "material_count"
                | "add_material_count_to_result"
                | "cookingtime"
                | "experience" => {}
                // Firework star shapes: shape name -> ingredient.
                _ if value.is_object() => value.as_object().unwrap().values().for_each(&mut visit),
                _ => visit(value),
            }
        }
        out.into_iter().collect()
    }

    /// Java's cooking time once the furnace's speed multiplier applies:
    /// `ceil(cookingtime / speed)` (`AbstractFurnaceBlockEntity.getTotalCookTime`),
    /// with the fast multiplier in the fast-cooking blocks. Campfires have none.
    pub fn effective_ticks(&self, kind: &str, ticks: u32) -> u32 {
        let speed = &self.fixture["cooking_speed"];
        let Some(block) = speed["recipe_blocks"][kind].as_str() else { return ticks };
        let fast = speed["fast_blocks"].as_array().unwrap().iter().any(|b| b == block);
        let multiplier = speed[if fast { "fast" } else { "normal" }].as_f64().unwrap() as f32;
        (ticks as f32 / multiplier).ceil() as u32
    }

    pub fn result(&self, recipe: &Value) -> Option<(Item, u8)> {
        let item = self.names.item(recipe["result"].as_str()?)?;
        Some((item, recipe.get("count").and_then(Value::as_u64).unwrap_or(1) as u8))
    }
}

/// A crafting recipe in comparable form: shaped patterns are stored as the
/// smaller of the pattern and its mirror; shapeless ingredients are sorted.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum Form {
    Shaped(usize, usize, Vec<Option<Alternatives>>),
    Shapeless(Vec<Alternatives>),
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub struct Crafting {
    pub form: Form,
    pub result: u16,
    pub count: u8,
    pub stew_effects: Vec<(String, u8, u32)>,
}

/// Compare the effect actually delivered on consumption, independently of
/// VoxelCraft's saved stew component codes.
fn stew_effects(stack: Stack) -> Vec<(String, u8, u32)> {
    if stack.item != Item::SUSPICIOUS_STEW {
        return Vec::new();
    }
    let mut vitals = voxelcraft::simulation::survival::Vitals::default();
    voxelcraft::entity::mooshroom::consume_stew(stack, &mut vitals);
    let mut effects: Vec<_> =
        vitals.effects.iter().map(|e| (e.effect.id().to_string(), e.amplifier, e.ticks)).collect();
    effects.sort();
    effects
}

fn shaped(w: usize, h: usize, cells: Vec<Option<Alternatives>>) -> Form {
    let mirrored: Vec<_> =
        (0..h).flat_map(|y| (0..w).rev().map(move |x| (x, y))).map(|(x, y)| cells[y * w + x].clone()).collect();
    Form::Shaped(w, h, cells.min(mirrored))
}

/// ShapedRecipePattern.shrink removes empty outer rows/columns before
/// Java stores dimensions, including the padded waxed-chiseled recipes.
fn java_shaped(w: usize, h: usize, cells: Vec<Option<Alternatives>>) -> Form {
    let occupied: Vec<_> = cells.iter().enumerate().filter_map(|(i, c)| c.as_ref().map(|_| (i % w, i / w))).collect();
    if occupied.is_empty() {
        return shaped(w, h, cells);
    }
    let x0 = occupied.iter().map(|p| p.0).min().unwrap();
    let x1 = occupied.iter().map(|p| p.0).max().unwrap();
    let y0 = occupied.iter().map(|p| p.1).min().unwrap();
    let y1 = occupied.iter().map(|p| p.1).max().unwrap();
    let trimmed =
        (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| (x, y))).map(|(x, y)| cells[y * w + x].clone()).collect();
    shaped(x1 - x0 + 1, y1 - y0 + 1, trimmed)
}

fn shapeless(mut list: Vec<Alternatives>) -> Form {
    list.sort();
    Form::Shapeless(list)
}

/// A reference crafting recipe in comparable form, or why it isn't.
pub enum JavaCrafting {
    Compared(Crafting),
    Unregistered(Vec<String>),
    /// Not a grid recipe VoxelCraft can express (dye components, specials).
    Special,
}

impl Reference {
    pub fn crafting(&self, kind: &str, recipe: &Value) -> JavaCrafting {
        let unregistered = || JavaCrafting::Unregistered(self.missing_names(recipe));
        if !recipe["result"].is_null() && self.result(recipe).is_none() {
            return unregistered();
        }
        let Some((result, count)) = self.result(recipe) else {
            // Map cloning keeps the input item; specials name no result.
            return if self.missing_names(recipe).is_empty() { JavaCrafting::Special } else { unregistered() };
        };
        let form = match kind {
            "crafting_shaped" => {
                let rows: Vec<&str> =
                    recipe["pattern"].as_array().unwrap().iter().map(|r| r.as_str().unwrap()).collect();
                let mut cells = Vec::new();
                for c in rows.iter().flat_map(|r| r.chars()) {
                    if c == ' ' {
                        cells.push(None);
                    } else {
                        match self.ingredient(&recipe["key"][c.to_string()]) {
                            Some(set) => cells.push(Some(set)),
                            None => return unregistered(),
                        }
                    }
                }
                java_shaped(rows[0].len(), rows.len(), cells)
            }
            "crafting_shapeless" => {
                let mut list = Vec::new();
                for v in recipe["ingredients"].as_array().unwrap() {
                    match self.ingredient(v) {
                        Some(set) => list.push(set),
                        None => return unregistered(),
                    }
                }
                shapeless(list)
            }
            "crafting_imbue" => {
                // ImbueRecipe requires nine occupied cells, with the potion
                // source at the centre; component copying is tested separately.
                match (self.ingredient(&recipe["source"]), self.ingredient(&recipe["material"])) {
                    (Some(source), Some(material)) => shaped(
                        3,
                        3,
                        (0..9).map(|i| Some(if i == 4 { source.clone() } else { material.clone() })).collect(),
                    ),
                    _ => return unregistered(),
                }
            }
            "crafting_dye" => {
                // `DyeRecipe`: the target and any dyes; the colour mix is
                // compared in `tests/java_dyed_items.rs`.
                match (self.ingredient(&recipe["target"]), self.ingredient(&recipe["dye"])) {
                    (Some(target), Some(dyes)) => shapeless(vec![target, dyes]),
                    _ => return unregistered(),
                }
            }
            "crafting_transmute" if recipe.get("material_count").is_none() => {
                // A shapeless pair. Java keeps the input's components, which
                // `tests/java_bundles.rs` checks for the bundle transmutes.
                match (self.ingredient(&recipe["input"]), self.ingredient(&recipe["material"])) {
                    (Some(a), Some(b)) => shapeless(vec![a, b]),
                    _ => return unregistered(),
                }
            }
            "crafting_decorated_pot" => {
                // The four faces around an empty middle, as `decorated_pot_simple`.
                let face = |k: &str| self.ingredient(&recipe[k]);
                match (face("back"), face("left"), face("right"), face("front")) {
                    (Some(b), Some(l), Some(r), Some(f)) => {
                        shaped(3, 3, vec![None, Some(b), None, Some(l), None, Some(r), None, Some(f), None])
                    }
                    _ => return unregistered(),
                }
            }
            _ => {
                if !self.missing_names(recipe).is_empty() {
                    return unregistered();
                }
                return JavaCrafting::Special;
            }
        };
        let mut stew_effects: Vec<_> = recipe["components"]["minecraft:suspicious_stew_effects"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|e| {
                (
                    e["id"].as_str().unwrap().trim_start_matches("minecraft:").to_string(),
                    0,
                    e["duration"].as_u64().unwrap() as u32,
                )
            })
            .collect();
        stew_effects.sort();
        JavaCrafting::Compared(Crafting { form, result: result.0, count, stew_effects })
    }
}

/// VoxelCraft's crafting recipes in comparable form, with their index.
pub fn voxelcraft_crafting() -> Vec<(usize, Crafting)> {
    let set = |options: &[Item]| options.iter().map(|i| i.0).collect::<Alternatives>();
    crafting::recipes()
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let form = match r.layout() {
                Layout::Shaped(w, h, cells) => shaped(w, h, cells.into_iter().map(|c| c.map(set)).collect()),
                Layout::Shapeless(list) => shapeless(list.iter().map(|o| set(o)).collect()),
            };
            (i, Crafting { form, result: r.result.item.0, count: r.result.count, stew_effects: stew_effects(r.result) })
        })
        .collect()
}

/// Every grid built from the recipe with one cell switched to each of its
/// alternatives (the rest at their first), and what it should craft.
pub fn grids(c: &Crafting) -> Vec<Grid> {
    let (size, cells): (usize, Vec<(usize, &Alternatives)>) = match &c.form {
        Form::Shaped(w, h, cells) => {
            let size = if *w > 2 || *h > 2 { 3 } else { 2 };
            (
                size,
                cells.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| ((i / w) * size + i % w, s))).collect(),
            )
        }
        Form::Shapeless(list) => (if list.len() > 4 { 3 } else { 2 }, list.iter().enumerate().collect()),
    };
    let base = |grid: &mut Grid| {
        for &(slot, set) in &cells {
            grid.cells[slot] = Some(Stack::new(Item(*set.first().unwrap()), 1));
        }
    };
    let mut out = Vec::new();
    for &(slot, set) in &cells {
        for &alt in set {
            let mut grid = Grid::new(size);
            base(&mut grid);
            grid.cells[slot] = Some(Stack::new(Item(alt), 1));
            out.push(grid);
        }
    }
    out
}

/// Readable form of a crafting recipe for failure messages.
pub fn describe(names: &Names, c: &Crafting) -> String {
    let alt = |s: &Alternatives| {
        let v: Vec<String> = s.iter().map(|&i| names.name(Item(i))).collect();
        if v.len() == 1 { v[0].clone() } else { format!("[{}]", v.join("|")) }
    };
    let body = match &c.form {
        Form::Shaped(w, h, cells) => {
            let cells: Vec<String> = cells.iter().map(|c| c.as_ref().map_or("_".into(), alt)).collect();
            format!("shaped {w}x{h} {}", cells.join(" "))
        }
        Form::Shapeless(list) => format!("shapeless {}", list.iter().map(alt).collect::<Vec<_>>().join(" + ")),
    };
    let effects = if c.stew_effects.is_empty() { String::new() } else { format!(" {:?}", c.stew_effects) };
    format!("{} x{}{effects} <- {body}", names.name(Item(c.result)), c.count)
}

/// Every item VoxelCraft can hold: non-block items, the creative palette
/// and every item a reference name resolves to.
pub fn every_item(names: &Names) -> BTreeSet<u16> {
    let mut set: BTreeSet<u16> = Item::all_items().map(|i| i.0).collect();
    set.extend(Block::creative_palette().map(|b| Item::from_block(b).0));
    set.extend(Item::creative_palette().map(|i| i.0));
    set.extend(names.by_name.values().map(|i| i.0));
    set
}

/// What a cooking recipe type does to `item` in VoxelCraft.
pub fn cooks(kind: &str, item: Item) -> Option<Item> {
    use furnace::FurnaceKind;
    match kind {
        "smelting" => FurnaceKind::Normal.smelt(item),
        "blasting" => FurnaceKind::Blast.smelt(item),
        "smoking" => FurnaceKind::Smoker.smelt(item),
        "campfire_cooking" => voxelcraft::world::utilities::campfire::cooked(item),
        _ => unreachable!(),
    }
}

/// VoxelCraft's cooking time in ticks for a recipe type.
pub fn cook_ticks(kind: &str) -> u32 {
    use furnace::FurnaceKind;
    let seconds = match kind {
        "smelting" => FurnaceKind::Normal.cook_time(),
        "blasting" => FurnaceKind::Blast.cook_time(),
        "smoking" => FurnaceKind::Smoker.cook_time(),
        "campfire_cooking" => return voxelcraft::world::utilities::campfire::COOK_TICKS as u32,
        _ => unreachable!(),
    };
    (seconds * 20.0).round() as u32
}

/// The outcome of one comparison section.
#[derive(Default, Debug)]
pub struct Section {
    pub compared: usize,
    pub matched: usize,
    pub unregistered: BTreeMap<String, Vec<String>>,
    pub allowed: Vec<(String, String)>,
    pub special: Vec<String>,
    pub failures: Vec<String>,
}

/// Compares every crafting recipe both ways.
pub fn compare_crafting(r: &Reference) -> Section {
    let mut s = Section::default();
    let ours = voxelcraft_crafting();
    let mut ours_by_form: HashMap<&Crafting, Vec<usize>> = HashMap::new();
    for (i, c) in &ours {
        ours_by_form.entry(c).or_default().push(*i);
    }
    let mut java_forms = BTreeSet::new();
    let allowed: BTreeMap<&str, &str> = JAVA_ALLOWED.iter().copied().collect();
    for kind in r.kinds().into_iter().filter(|k| k.starts_with("crafting_")) {
        for (id, recipe) in r.recipes(&kind) {
            let key = format!("{kind}/{id}");
            let c = match r.crafting(&kind, recipe) {
                JavaCrafting::Unregistered(missing) => {
                    s.unregistered.insert(key, missing);
                    continue;
                }
                JavaCrafting::Special => {
                    if let Some(checked) = special_check(&key) {
                        s.compared += 1;
                        match checked {
                            Ok(()) => s.matched += 1,
                            Err(e) => s.failures.push(e),
                        }
                    } else if let Some(reason) = allowed.get(key.as_str()) {
                        s.allowed.push((key, reason.to_string()));
                    } else {
                        s.special.push(key);
                    }
                    continue;
                }
                JavaCrafting::Compared(c) => c,
            };
            s.compared += 1;
            java_forms.insert(c.clone());
            if let Some(reason) = allowed.get(key.as_str()) {
                s.allowed.push((key, reason.to_string()));
                continue;
            }
            if !ours_by_form.contains_key(&c) {
                let same_result: Vec<String> =
                    ours.iter().filter(|(_, o)| o.result == c.result).map(|(_, o)| describe(&r.names, o)).collect();
                s.failures.push(format!(
                    "{key}: missing or different\n    java: {}\n    ours with that result: {same_result:#?}",
                    describe(&r.names, &c)
                ));
                continue;
            }
            // The grids must craft it, whatever other recipes exist.
            let mut ok = true;
            for grid in grids(&c) {
                let got = grid.result();
                // `TransmuteRecipe.matches` refuses a one-item result equal to
                // its input: dyeing a bundle its own colour makes nothing.
                if kind == "crafting_transmute" && grid.cells.iter().flatten().any(|s| s.item.0 == c.result) {
                    if let Some(stack) = got {
                        s.failures.push(format!("{key}: the input's own colour crafts {:?}", r.names.name(stack.item)));
                        ok = false;
                        break;
                    }
                    continue;
                }
                let matches = got.is_some_and(|mut stack| {
                    // Java's registry lists `crafting_decorated_pot` before
                    // `decorated_pot_simple`, so four bricks make the pot
                    // with four brick sides.
                    if voxelcraft::inventory::components::PotDecorations::of(&stack)
                        == voxelcraft::inventory::components::PotDecorations::all_brick()
                        && r.names.name(stack.item) == "decorated_pot"
                    {
                        stack.payload = None;
                    }
                    let effects = stew_effects(stack);
                    if stack.item == Item::SUSPICIOUS_STEW || voxelcraft::inventory::components::dyeable(stack.item) {
                        stack.entity_data = 0;
                    }
                    stack == Stack::new(Item(c.result), c.count) && effects == c.stew_effects
                });
                if !matches {
                    let cells: Vec<String> = grid.cells[..grid.size * grid.size]
                        .iter()
                        .map(|c| c.map_or("_".into(), |s| r.names.name(s.item)))
                        .collect();
                    s.failures.push(format!(
                        "{key}: grid {} crafts {:?} instead",
                        cells.join(" "),
                        got.map(|s| (r.names.name(s.item), s.count, stew_effects(s)))
                    ));
                    ok = false;
                    break;
                }
            }
            if ok {
                s.matched += 1;
            }
        }
    }
    let kept: BTreeMap<&str, &str> = VOXELCRAFT_ALLOWED.iter().copied().collect();
    for (_, c) in &ours {
        if !java_forms.contains(c) {
            let text = describe(&r.names, c);
            if let Some(reason) = kept.get(r.names.name(Item(c.result)).as_str()) {
                s.allowed.push((format!("voxelcraft/{text}"), reason.to_string()));
            } else {
                s.failures.push(format!("invented (no Java recipe): {text}"));
            }
        }
    }
    for (key, _) in JAVA_ALLOWED.iter().filter(|(k, _)| k.starts_with("crafting")) {
        if !s.allowed.iter().any(|(k, _)| k == key) {
            s.failures.push(format!("stale allow-list entry {key}"));
        }
    }
    s
}

/// Compares smelting, blasting, smoking and campfire cooking both ways.
pub fn compare_cooking(r: &Reference) -> Section {
    let mut s = Section::default();
    let everything = every_item(&r.names);
    for kind in ["smelting", "blasting", "smoking", "campfire_cooking"] {
        let mut expected: BTreeMap<u16, u16> = BTreeMap::new();
        for (id, recipe) in r.recipes(kind) {
            let key = format!("{kind}/{id}");
            let (Some((result, _)), Some(inputs)) = (r.result(recipe), r.ingredient(&recipe["ingredient"])) else {
                s.unregistered.insert(key, r.missing_names(recipe));
                continue;
            };
            s.compared += 1;
            let mut ok = true;
            let ticks = r.effective_ticks(kind, recipe["cookingtime"].as_u64().unwrap() as u32);
            if cook_ticks(kind) != ticks {
                s.failures.push(format!("{key}: cooks in {} ticks, Java {ticks}", cook_ticks(kind)));
                ok = false;
            }
            let xp = recipe["experience"].as_f64().unwrap() as f32;
            if kind != "campfire_cooking" && furnace::smelt_xp(result) != xp {
                s.failures.push(format!("{key}: {} experience, Java {xp}", furnace::smelt_xp(result)));
                ok = false;
            }
            for &input in &inputs {
                expected.insert(input, result.0);
                let got = cooks(kind, Item(input));
                if got != Some(result) {
                    s.failures.push(format!(
                        "{key}: {} gives {:?}, Java {}",
                        r.names.name(Item(input)),
                        got.map(|i| r.names.name(i)),
                        r.names.name(result)
                    ));
                    ok = false;
                }
            }
            if ok {
                s.matched += 1;
            }
        }
        for &item in &everything {
            if let Some(out) = cooks(kind, Item(item))
                && expected.get(&item) != Some(&out.0)
            {
                s.failures.push(format!(
                    "invented {kind}: {} -> {} has no Java recipe",
                    r.names.name(Item(item)),
                    r.names.name(out)
                ));
            }
        }
    }
    s
}

/// Compares the stonecutter data both ways.
pub fn compare_stonecutting(r: &Reference) -> Section {
    let mut s = Section::default();
    let ours = crafting::stonecutting::all();
    let mut expected = BTreeSet::new();
    for (id, recipe) in r.recipes("stonecutting") {
        let key = format!("stonecutting/{id}");
        let (Some((result, count)), Some(inputs)) = (r.result(recipe), r.ingredient(&recipe["ingredient"])) else {
            s.unregistered.insert(key, r.missing_names(recipe));
            continue;
        };
        s.compared += 1;
        let mut ok = true;
        for &input in &inputs {
            expected.insert((input, result.0, count));
            if !ours.contains(&(Item(input), result, count)) {
                let got: Vec<_> = ours.iter().filter(|o| o.0 == Item(input) && o.1 == result).map(|o| o.2).collect();
                s.failures.push(format!("{key}: missing (ours gives counts {got:?})"));
                ok = false;
            }
        }
        if ok {
            s.matched += 1;
        }
    }
    let mut seen = BTreeSet::new();
    for &(input, output, count) in &ours {
        if !seen.insert((input.0, output.0, count)) {
            s.failures.push(format!("duplicate stonecutting {} -> {}", r.names.name(input), r.names.name(output)));
        }
        if !expected.contains(&(input.0, output.0, count)) {
            s.failures.push(format!(
                "invented stonecutting: {} -> {} x{count}",
                r.names.name(input),
                r.names.name(output)
            ));
        }
    }
    s
}

/// Compares the smithing transforms and (v0.15 Track D) the trim recipes
/// both ways.
pub fn compare_smithing(r: &Reference) -> Section {
    use voxelcraft::smithing;
    let mut s = Section::default();
    let mut bases = BTreeSet::new();
    for (id, recipe) in r.recipes("smithing_transform") {
        let key = format!("smithing_transform/{id}");
        let slots = ["template", "base", "addition"].map(|k| r.ingredient(&recipe[k]));
        let (Some((result, _)), [Some(template), Some(base), Some(addition)]) = (r.result(recipe), slots) else {
            s.unregistered.insert(key, r.missing_names(recipe));
            continue;
        };
        s.compared += 1;
        let mut ok = true;
        for &t in &template {
            for &b in &base {
                bases.insert(b);
                for &a in &addition {
                    let got = smithing::upgrade(Stack::new(Item(t), 1), Stack::new(Item(b), 1), Stack::new(Item(a), 1));
                    if got.map(|s| s.item) != Some(result) {
                        s.failures.push(format!("{key}: gives {:?}", got.map(|s| r.names.name(s.item))));
                        ok = false;
                    }
                }
            }
        }
        if ok {
            s.matched += 1;
        }
    }
    for item in every_item(&r.names) {
        if smithing::is_upgrade_base(Item(item)) && !bases.contains(&item) {
            s.failures.push(format!("invented smithing base {}", r.names.name(Item(item))));
        }
    }
    let (mut templates, mut trim_bases, mut additions) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for (id, recipe) in r.recipes("smithing_trim") {
        let key = format!("smithing_trim/{id}");
        let slots = ["template", "base", "addition"].map(|k| r.ingredient(&recipe[k]));
        let pattern = recipe["pattern"].as_str().and_then(voxelcraft::inventory::components::TrimPattern::from_name);
        let ([Some(template), Some(base), Some(addition)], Some(pattern)) = (slots, pattern) else {
            s.unregistered.insert(key, r.missing_names(recipe));
            continue;
        };
        s.compared += 1;
        let mut ok = true;
        for &t in &template {
            templates.insert(t);
            for &b in &base {
                trim_bases.insert(b);
                for &a in &addition {
                    additions.insert(a);
                    let got = smithing::upgrade(Stack::new(Item(t), 1), Stack::new(Item(b), 1), Stack::new(Item(a), 1));
                    let want = voxelcraft::content::trim::provides_material(Item(a))
                        .map(|material| voxelcraft::inventory::components::Trim { pattern, material });
                    if got.map(|s| (s.item, s.count, s.trim)) != Some((Item(b), 1, want)) || want.is_none() {
                        s.failures.push(format!("{key}: {} gives {got:?}", r.names.name(Item(b))));
                        ok = false;
                    }
                }
            }
        }
        if ok {
            s.matched += 1;
        }
    }
    for item in every_item(&r.names) {
        let i = Item(item);
        if voxelcraft::content::trim::template_pattern(i).is_some() && !templates.contains(&item) {
            s.failures.push(format!("invented trim template {}", r.names.name(i)));
        }
        if voxelcraft::inventory::components::trimmable(i) && !trim_bases.contains(&item) {
            s.failures.push(format!("invented trimmable armor {}", r.names.name(i)));
        }
        if voxelcraft::content::trim::provides_material(i).is_some() && !additions.contains(&item) {
            s.failures.push(format!("invented trim material {}", r.names.name(i)));
        }
    }
    s
}
