//! v1.14 Track 6: a stack's tooltip, line by line, as Java 26.4.1 builds it
//! (`ItemStack.getTooltipLines` and `addDetailsToTooltip`). Every screen
//! that shows one, and the creative search, takes its lines from here, so
//! they say the same things in the same order.
//!
//! Each line comes with the colour Java gives it where the line's own text
//! sets none. A component's lines are left out when the stack's
//! `tooltip_display` hides it.

use crate::content::fireworks;
use crate::entity::attributes::{self, Operation};
use crate::inventory::components::{Payload, Trim};
use crate::inventory::extra::{self, shows};
use crate::inventory::own::{self, Display, Modifier, SlotGroup};
use crate::inventory::{Stack, components};
use crate::item::Item;
use crate::resource_pack::lang;
use crate::simulation::effects::{Active, INFINITE, duration_text};
use crate::text::{BLUE, DARK_GRAY, DARK_GREEN, DARK_PURPLE, GRAY, RED, Style, Text, WHITE};
use crate::world::maps::MapData;

/// One line and the colour of what its text leaves uncoloured.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: Text,
    pub colour: u32,
}

/// Who looks at the tooltip, and what of theirs it shows.
#[derive(Clone, Copy, Default)]
pub struct Viewer<'a> {
    /// `TooltipFlag.isCreative`: the creative screen's tooltips.
    pub creative: bool,
    /// `TooltipFlag.isAdvanced`: advanced tooltips (F3 + H).
    pub advanced: bool,
    /// The base attack damage and attack speed of the player, which the
    /// green lines add to the item's. `None` for no player (the search
    /// tab's index), which shows the item's own numbers.
    pub bases: Option<[f64; 2]>,
    /// The saved map a filled map shows, if the client has it.
    pub map: Option<&'a MapData>,
    /// `TooltipContext.isPeaceful`.
    pub peaceful: bool,
}

/// `ItemStack.getHoverName` with its first letter capitalized, as this
/// game writes its names, and without a custom name's italics.
pub fn hover_name(stack: &Stack) -> Text {
    if let Some(name) = stack.name.text() {
        return name;
    }
    if let Some(name) = potion_name(stack) {
        return Text::plain(name);
    }
    let own = stack.own().and_then(|o| o.item_name.as_ref());
    if let Some(name) = own.filter(|name| stack.display_name() == name.words) {
        return name.text.clone();
    }
    Text::plain(lang::stack_title(stack, capitalize(stack.display_name())))
}

/// The tooltip's first line (`getStyledHoverName`), which the caller draws
/// in the colour of the stack's [`rarity`](Stack::rarity).
pub fn title(stack: &Stack) -> Text {
    let name = hover_name(stack);
    if stack.name.as_str().is_some() { name.under(&Style::italic()) } else { name }
}

/// `PotionContents.getName`: a potion's or tipped arrow's name. Java's
/// doesn't tell a long or strong potion from the plain one, whose effect
/// lines do.
fn potion_name(stack: &Stack) -> Option<String> {
    let id = super::advanced_tooltip::java_id(stack);
    if !matches!(id.as_str(), "potion" | "splash_potion" | "lingering_potion" | "tipped_arrow") {
        return None;
    }
    let contents = stack.potion_contents()?;
    let base = |p: crate::potion::Potion| {
        let id = p.info().id;
        id.strip_prefix("long_").or_else(|| id.strip_prefix("strong_")).unwrap_or(id)
    };
    let name = contents.custom_name.clone().or_else(|| contents.potion.map(|p| base(p).to_owned()));
    let name = name.unwrap_or_else(|| "empty".into());
    let key = format!("item.minecraft.{id}.effect.{name}");
    if let Some(text) = lang::get(&key) {
        return Some(text);
    }
    let known = match crate::potion::Potion::from_id(&name).map(|p| p.info()) {
        Some(p) => p.name,
        None if name == "empty" => "uncraftable potion",
        // Java shows the key of a name no language has.
        None => return Some(key),
    };
    Some(capitalize(&match id.as_str() {
        "splash_potion" => potion_kind(known, "splash"),
        "lingering_potion" => potion_kind(known, "lingering"),
        "tipped_arrow" => match name.as_str() {
            "empty" => "uncraftable tipped arrow".into(),
            "water" => "arrow of splashing".into(),
            "mundane" | "thick" | "awkward" => "tipped arrow".into(),
            _ => known.replacen("potion", "arrow", 1),
        },
        _ => known.into(),
    }))
}

/// "potion of x" as "splash potion of x"; "awkward potion" as "awkward
/// splash potion".
fn potion_kind(potion: &str, kind: &str) -> String {
    match potion {
        "mundane potion" | "thick potion" | "awkward potion" => potion.replacen("potion", &format!("{kind} potion"), 1),
        _ => format!("{kind} {potion}"),
    }
}

/// Every line under the title, in Java's order.
pub fn lines(stack: &Stack, viewer: &Viewer) -> Vec<Line> {
    let mut out = Lines::default();
    out.details(stack, viewer);
    if viewer.advanced {
        for (line, c) in super::advanced_tooltip::lines(stack) {
            let [r, g, b] = c.rgb();
            out.push(line, u32::from_be_bytes([0, r, g, b]));
        }
    }
    out.0
}

/// The words of [`lines`] with the name first, each without its style.
pub fn words(stack: &Stack, viewer: &Viewer) -> Vec<String> {
    let mut out = vec![hover_name(stack).words().into_owned()];
    out.extend(lines(stack, viewer).iter().map(|l| l.text.words().into_owned()));
    out
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// A translation with its arguments.
fn translated(key: &str, english: &str, args: &[String]) -> String {
    crate::commands::text::format(&lang::text(key, english), args)
}

#[derive(Default)]
struct Lines(Vec<Line>);

impl Lines {
    fn push(&mut self, text: impl Into<String>, colour: u32) {
        self.0.push(Line { text: Text::plain(text), colour });
    }

    fn key(&mut self, key: &str, english: &str, colour: u32) {
        self.push(lang::text(key, english), colour);
    }

    fn italic(&mut self, text: String, colour: u32) {
        self.0.push(Line { text: Text::plain(text).under(&Style::italic()), colour });
    }

    /// `addDetailsToTooltip` up to the advanced lines.
    fn details(&mut self, stack: &Stack, viewer: &Viewer) {
        self.item(stack, viewer);
        if shows(stack, "tropical_fish/pattern") {
            for line in crate::entity::aquatic::variant::bucket_lines(stack) {
                self.italic(line, GRAY);
            }
        }
        self.instrument(stack);
        if shows(stack, "map_id") {
            for line in crate::world::maps::tooltip_lines(stack, viewer.map, viewer.advanced) {
                self.push(line, GRAY);
            }
        }
        if let Some(hive) = stack.hive.filter(|_| shows(stack, "bees")) {
            let bees = hive.bees.iter().flatten().count();
            self.push(translated("container.beehive.bees", "Bees: %s / %s", &[bees.to_string(), "3".into()]), GRAY);
        }
        if let Some(line) = extra::container_loot_line(stack) {
            self.push(line, WHITE);
        }
        for line in crate::content::shulker_box::tooltip_lines(stack) {
            // `item.container.more_items` is in italics.
            let more = line.starts_with("and ") && line.ends_with("...");
            if more { self.italic(line, WHITE) } else { self.push(line, WHITE) }
        }
        for line in crate::content::banner_patterns::layer_lines(stack) {
            self.push(line, GRAY);
        }
        if shows(stack, "pot_decorations") {
            for line in crate::world::utilities::pots::tooltip_lines(stack) {
                self.push(capitalize(&line), GRAY);
            }
        }
        if let Some(book) = crate::content::books::written(stack).filter(|_| shows(stack, "written_book_content")) {
            if !book.author.trim().is_empty() {
                self.push(translated("book.byAuthor", "by %1$s", std::slice::from_ref(&book.author)), GRAY);
            }
            let generations = ["Original", "Copy of original", "Copy of a copy", "Tattered"];
            let english = generations[usize::from(book.generation).min(3)];
            self.key(&format!("book.generation.{}", book.generation), english, GRAY);
        }
        if shows(stack, "charged_projectiles") {
            self.charged(stack);
        }
        let firework = match stack.payload() {
            Some(Payload::Explosion(_)) => "firework_explosion",
            _ => "fireworks",
        };
        // A loaded crossbow's payload is its rocket's.
        if stack.item != Item::CHARGED_CROSSBOW && shows(stack, firework) {
            for line in fireworks::tooltip_lines(stack) {
                self.push(line, GRAY);
            }
        }
        if let Some(contents) = stack.potion_contents().filter(|_| shows(stack, "potion_contents")) {
            self.effects(contents.effects(), stack.potion_duration_scale());
        }
        self.song(stack);
        if let Some(trim) = stack.trim.filter(|_| shows(stack, "trim")) {
            self.trim(trim);
        }
        let book = stack.item == Item::ENCHANTED_BOOK;
        if shows(stack, if book { "stored_enchantments" } else { "enchantments" }) {
            for (line, curse) in stack.enchants.lines() {
                self.push(line, if curse { RED } else { GRAY });
            }
        }
        if let Some([r, g, b]) = components::dyed_color(stack).filter(|_| shows(stack, "dyed_color")) {
            if viewer.advanced {
                let hex = format!("#{r:02X}{g:02X}{b:02X}");
                self.push(translated("item.color", "Color: %s", &[hex]), GRAY);
            } else {
                self.italic(lang::text("item.dyed", "Dyed").into_owned(), GRAY);
            }
        }
        if stack.extra.is_some_and(|e| e.profile.is_some()) && shows(stack, "profile") {
            self.key("component.profile.dynamic", "Dynamic", GRAY);
        }
        self.0.extend(extra::lore_lines(stack).into_iter().map(|text| Line { text, colour: DARK_PURPLE }));
        if shows(stack, "attribute_modifiers") {
            self.attributes(stack, viewer.bases);
        }
        let own = stack.own();
        if own.is_some_and(|o| o.intangible) && shows(stack, "intangible_projectile") {
            self.key("item.intangible", "Intangible", GRAY);
        }
        if own.is_some_and(|o| o.unbreakable) && shows(stack, "unbreakable") {
            self.key("item.unbreakable", "Unbreakable", BLUE);
        }
        if let Some(amplifier) = crate::world::trial::ominous_amplifier(stack.item)
            && shows(stack, "ominous_bottle_amplifier")
        {
            let omen = Active::new(crate::simulation::effects::Effect::BadOmen, amplifier, 120_000);
            self.effects([omen].into_iter(), 1.0);
        }
        let stew = stack.item == Item::SUSPICIOUS_STEW || own.is_some_and(|o| o.stew.is_some());
        if viewer.creative && stew && shows(stack, "suspicious_stew_effects") {
            self.effects(stack.stew_effects().into_iter().map(|(e, ticks)| Active::new(e, 0, ticks)), 1.0);
        }
        if let Some(hive) = stack.hive.filter(|_| shows(stack, "block_state")) {
            self.push(
                translated("container.beehive.honey", "Honey: %s / %s", &[hive.honey.to_string(), "5".into()]),
                GRAY,
            );
        }
        let hostile = crate::content::spawn_egg::egg_of(stack.item).is_some_and(|e| !e.peaceful);
        if viewer.peaceful && hostile && shows(stack, "entity_data") {
            self.key("item.spawn_egg.peaceful", "Disabled in Peaceful", RED);
        }
        self.spawner(stack);
        for (line, dark) in extra::tooltip_lines(stack) {
            self.push(line, if dark { DARK_GRAY } else { GRAY });
        }
    }

    /// The items' own `appendHoverText`: smithing templates, disc fragments,
    /// paintings and spawners.
    fn item(&mut self, stack: &Stack, viewer: &Viewer) {
        if super::trim::template_pattern(stack.item).is_some() {
            return self.template("armor_trim", "Armor", "Ingots & Crystals");
        }
        if stack.item == Item::NETHERITE_UPGRADE {
            return self.template("netherite_upgrade", "Diamond Equipment", "Netherite Ingot");
        }
        let grey = |s: &mut Self, key: &str, english: &str| s.key(key, english, GRAY);
        match super::advanced_tooltip::item_java_id(stack.item).as_str() {
            "disc_fragment_5" => grey(self, "item.minecraft.disc_fragment_5.desc", "Music Disc - 5"),
            "painting" if viewer.creative && shows(stack, "painting/variant") => {
                grey(self, "painting.random", "Random variant");
            }
            _ => {}
        }
    }

    fn spawner(&mut self, stack: &Stack) {
        let id = super::advanced_tooltip::item_java_id(stack.item);
        if matches!(id.as_str(), "spawner" | "trial_spawner") && shows(stack, "block_entity_data") {
            self.push("", GRAY);
            self.key("block.minecraft.spawner.desc1", "Interact with Spawn Egg:", GRAY);
            self.push(format!(" {}", lang::text("block.minecraft.spawner.desc2", "Sets Mob Type")), BLUE);
        }
    }

    /// `SmithingTemplateItem.appendHoverText`.
    fn template(&mut self, kind: &str, applies_to: &str, ingredients: &str) {
        let key = |end: &str| format!("item.minecraft.smithing_template{end}");
        self.key(&key(""), "Smithing Template", GRAY);
        self.push("", GRAY);
        for (what, title, english) in
            [("applies_to", "Applies to:", applies_to), ("ingredients", "Ingredients:", ingredients)]
        {
            self.key(&key(&format!(".{what}")), title, GRAY);
            self.push(format!(" {}", lang::text(&key(&format!(".{kind}.{what}")), english)), BLUE);
        }
    }

    /// `ArmorTrim.addToTooltip`: the pattern and the material, both in the
    /// material's colour.
    fn trim(&mut self, trim: Trim) {
        use super::trim::{material_colour, material_title, pattern_title};
        let [r, g, b] = material_colour(trim.material);
        let colour = u32::from_be_bytes([0, r, g, b]);
        self.key("item.minecraft.smithing_template.upgrade", "Upgrade: ", GRAY);
        let pattern = format!("trim_pattern.minecraft.{}", trim.pattern.name());
        self.push(format!(" {}", lang::text(&pattern, pattern_title(trim.pattern))), colour);
        let material = format!("trim_material.minecraft.{}", trim.material.name());
        self.push(format!(" {}", lang::text(&material, material_title(trim.material))), colour);
    }

    /// `InstrumentComponent.addToTooltip`. The game's horns are named by
    /// their instrument, so only a renamed one needs the line.
    fn instrument(&mut self, stack: &Stack) {
        let names = ["Ponder", "Sing", "Seek", "Feel", "Admire", "Call", "Yearn", "Dream"];
        let Some(i) = super::goat_horn::instrument(stack.item).filter(|_| shows(stack, "instrument")) else { return };
        let english = names[usize::from(i) % names.len()];
        self.unless_named(stack, &format!("instrument.minecraft.{}_goat_horn", english.to_lowercase()), english);
    }

    /// `JukeboxPlayable.addToTooltip`: the song. The game's discs are named
    /// by their tune, so only a renamed one needs the line.
    fn song(&mut self, stack: &Stack) {
        let Some((i, song)) = crate::world::jukebox::song_of(stack.item).filter(|_| shows(stack, "jukebox_playable"))
        else {
            return;
        };
        let title = crate::world::jukebox::song_title(i);
        self.unless_named(stack, &format!("jukebox_song.minecraft.{}", song.id), &title);
    }

    fn unless_named(&mut self, stack: &Stack, key: &str, english: &str) {
        if stack.display_name() != stack.item.name() || lang::get(key).is_some() {
            self.key(key, english, GRAY);
        }
    }

    /// `ChargedProjectiles.addToTooltip`: each run of equal projectiles,
    /// with its own details indented.
    fn charged(&mut self, stack: &Stack) {
        let all = stack.charged_projectiles();
        let mut i = 0;
        while i < all.len() {
            let one = &all[i];
            let run = all[i..].iter().take_while(|p| *p == one).count();
            let mut name = if run == 1 { title(one) } else { hover_name(one) };
            let line = if run == 1 {
                // `ItemStack.getDisplayName`: in brackets, in the rarity's
                // colour.
                let mut shown = Text::plain("[");
                shown.append(&name);
                shown.append(&Text::plain("]"));
                name = shown.under(&Style::color(one.rarity().color()));
                translated("item.minecraft.crossbow.projectile.single", "Projectile: %s", &["\0".into()])
            } else {
                let args = [run.to_string(), "\0".into()];
                translated("item.minecraft.crossbow.projectile.multiple", "Projectile: %s x %s", &args)
            };
            let (before, after) = line.split_once('\0').unwrap_or((&line, ""));
            let mut text = Text::plain(before);
            text.append(&name);
            text.append(&Text::plain(after));
            self.0.push(Line { text, colour: WHITE });
            let mut inner = Lines::default();
            inner.details(one, &Viewer::default());
            for line in inner.0 {
                let mut text = Text::plain("  ");
                // A line of no colour of its own takes the grey.
                let own = if line.colour == WHITE { Style::default() } else { Style::color(line.colour) };
                text.append(&line.text.under(&own));
                self.0.push(Line { text, colour: GRAY });
            }
            i += run;
        }
    }

    /// `PotionContents.addPotionTooltip`: each effect with its level and
    /// time, "No Effects" for none, then what they do to the attributes.
    fn effects(&mut self, effects: impl Iterator<Item = Active>, scale: f32) {
        let mut modifiers = Vec::new();
        let mut none = true;
        for a in effects {
            none = false;
            let id = a.effect.id();
            let mut line = lang::text(&format!("effect.minecraft.{id}"), a.effect.name()).into_owned();
            if a.amplifier > 0 {
                let key = format!("potion.potency.{}", a.amplifier);
                // en_us.json names the levels to VI; past them Java shows
                // the key.
                let english = ["", "II", "III", "IV", "V", "VI"].get(usize::from(a.amplifier)).copied().unwrap_or(&key);
                line = translated("potion.withAmplifier", "%s %s", &[line, lang::text(&key, english).into_owned()]);
            }
            if !a.ends_within(20) {
                let ticks = if a.is_infinite() { INFINITE } else { (a.java_duration() as f32 * scale).floor() as u32 };
                line = translated("potion.withDuration", "%s (%s)", &[line, duration_text(ticks)]);
            }
            self.push(line, own::effect_colour(a.effect));
            let each = a.effect.modifiers().iter();
            modifiers
                .extend(each.map(|m| (m.attribute, m.amount * f64::from(u32::from(a.amplifier) + 1), m.operation)));
        }
        if none {
            self.key("effect.none", "No Effects", GRAY);
        }
        if modifiers.is_empty() {
            return;
        }
        self.push("", GRAY);
        self.key("potion.whenDrank", "When Applied:", DARK_PURPLE);
        for (attribute, amount, operation) in modifiers {
            let shown = if operation == Operation::AddValue { amount } else { amount * 100.0 };
            if amount != 0.0 {
                self.change(attribute, operation, shown, amount > 0.0, if amount > 0.0 { BLUE } else { RED });
            }
        }
    }

    /// `attribute.modifier.plus` or `.take`.
    fn change(&mut self, attribute: &str, operation: Operation, shown: f64, plus: bool, colour: u32) {
        let (key, sign) = if plus { ("plus", '+') } else { ("take", '-') };
        let percent = if operation == Operation::AddValue { "" } else { "%%" };
        self.push(
            translated(
                &format!("attribute.modifier.{key}.{}", operation as u8),
                &format!("{sign}%s{percent} %s"),
                &[number(shown.abs()), attribute_name(attribute)],
            ),
            colour,
        );
    }

    /// `ItemStack.addAttributeTooltips`: under each slot group's heading the
    /// item's modifiers for it, then its enchantments'.
    fn attributes(&mut self, stack: &Stack, bases: Option<[f64; 2]>) {
        let own = stack.modifiers();
        let enchanted = enchantment_modifiers(stack);
        for group in SlotGroup::ALL {
            let mut first = true;
            for m in own.iter().chain(&enchanted).filter(|m| m.slot == group && m.display != Display::Hidden) {
                if std::mem::take(&mut first) {
                    self.push("", GRAY);
                    self.key(&format!("item.modifiers.{}", group.name()), heading(group), GRAY);
                }
                match &m.display {
                    Display::Text(json) => self.0.push(Line { text: crate::text::decode(json), colour: WHITE }),
                    _ => self.modifier(m, bases),
                }
            }
        }
    }

    /// `ItemAttributeModifiers.Display.Default.apply`.
    fn modifier(&mut self, m: &Modifier, bases: Option<[f64; 2]>) {
        let base = bases.and_then(|[damage, speed]| match m.id.as_str() {
            own::BASE_ATTACK_DAMAGE => Some(damage),
            own::BASE_ATTACK_SPEED => Some(speed),
            _ => None,
        });
        let amount = m.amount + base.unwrap_or(0.0);
        let shown = match m.operation {
            Operation::AddMultipliedBase | Operation::AddMultipliedTotal => amount * 100.0,
            Operation::AddValue if m.attribute == "knockback_resistance" => amount * 10.0,
            Operation::AddValue => amount,
        };
        if base.is_some() {
            let percent = if m.operation == Operation::AddValue { "" } else { "%%" };
            let line = translated(
                &format!("attribute.modifier.equals.{}", m.operation as u8),
                &format!("%s{percent} %s"),
                &[number(shown), attribute_name(m.attribute)],
            );
            self.push(format!(" {line}"), DARK_GREEN);
        } else if amount != 0.0 {
            self.change(m.attribute, m.operation, shown, amount > 0.0, sentiment(m.attribute, amount > 0.0));
        }
    }
}

/// `item.modifiers.<group>` in en_us.json.
fn heading(group: SlotGroup) -> &'static str {
    match group {
        SlotGroup::Any | SlotGroup::Body => "When equipped:",
        SlotGroup::Mainhand => "When in Main Hand:",
        SlotGroup::Offhand => "When in Off Hand:",
        SlotGroup::Hand => "When held:",
        SlotGroup::Feet => "When on Feet:",
        SlotGroup::Legs => "When on Legs:",
        SlotGroup::Chest => "When on Chest:",
        SlotGroup::Head => "When on Head:",
        SlotGroup::Armor => "When worn:",
        SlotGroup::Saddle => "When saddled:",
    }
}

fn attribute_name(id: &str) -> String {
    let english = attributes::by_id(id).map_or(id, |d| d.name);
    // The one attribute whose key isn't its id.
    let key = if id == "name_tag_distance" { "nameplate_distance" } else { id };
    lang::text(&format!("attribute.name.{key}"), english).into_owned()
}

/// `Attribute.getStyle`: blue for a change that helps, red for one that
/// harms, grey where neither is meant (`Attribute.Sentiment`).
fn sentiment(attribute: &str, up: bool) -> u32 {
    let good = match attribute {
        "gravity" | "scale" | "waypoint_transmit_range" | "waypoint_receive_range" => return GRAY,
        "burning_time" | "fall_damage_multiplier" => !up,
        _ => up,
    };
    if good { BLUE } else { RED }
}

/// `ItemAttributeModifiers.ATTRIBUTE_MODIFIER_FORMAT`: `DecimalFormat`'s
/// `#.##`, which rounds the number's exact value half to even.
pub fn number(n: f64) -> String {
    let text = format!("{n:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// `EnchantmentHelper.forEachModifier`: what the stack's enchantments do to
/// its wearer's attributes, by the slot group each is for (26.4.1's
/// `data/minecraft/enchantment/*.json`, their `minecraft:attributes`).
pub fn enchantment_modifiers(stack: &Stack) -> Vec<Modifier> {
    use crate::enchant::Enchantment as E;
    let mut out = Vec::new();
    for (e, level) in stack.active_enchants().iter() {
        let l = f64::from(level);
        // A `linear` or `levels_squared` level-based value is a float.
        let f = |n: f32| f64::from(n);
        let each = |per: f32| f(per + per * (f32::from(level) - 1.0));
        use Operation::{AddMultipliedBase, AddMultipliedTotal, AddValue};
        let (attribute, amount, operation, slot, id) = match e {
            E::AquaAffinity => {
                ("submerged_mining_speed", each(4.0), AddMultipliedTotal, SlotGroup::Head, "aqua_affinity")
            }
            E::BlastProtection => {
                ("explosion_knockback_resistance", each(0.15), AddValue, SlotGroup::Armor, "blast_protection")
            }
            E::DepthStrider => {
                ("water_movement_efficiency", each(0.333_333_34), AddValue, SlotGroup::Feet, "depth_strider")
            }
            E::Efficiency => ("mining_efficiency", l * l + 1.0, AddValue, SlotGroup::Mainhand, "efficiency"),
            E::FireProtection => ("burning_time", each(-0.15), AddMultipliedBase, SlotGroup::Armor, "fire_protection"),
            E::Respiration => ("oxygen_bonus", l, AddValue, SlotGroup::Head, "respiration"),
            E::SweepingEdge => {
                let ratio = f32::from(level) / (f32::from(level) + 1.0);
                ("sweeping_damage_ratio", f(ratio), AddValue, SlotGroup::Mainhand, "sweeping_edge")
            }
            E::SwiftSneak => ("sneaking_speed", each(0.15), AddValue, SlotGroup::Legs, "swift_sneak"),
            _ => continue,
        };
        out.push(Modifier {
            attribute,
            id: format!("minecraft:enchantment.{id}"),
            amount,
            operation,
            slot,
            display: Display::Default,
        });
    }
    out
}

#[cfg(test)]
mod tests;
