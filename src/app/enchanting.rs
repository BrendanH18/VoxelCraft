//! The enchanting table screen, as Java has it: an item slot, a lapis
//! slot and three offers whose costs grow with the bookshelves around the
//! table. The offers come from the player's enchantment seed, so they stay
//! the same until something is enchanted.

use std::sync::LazyLock;

use glam::IVec3;
use voxelcraft::font::{self, Font, Glyph};

use crate::enchant::{self, Offer};
use crate::inventory::Stack;
use crate::render::ui::Ui;

use super::{Container, Game};

/// Shared transient inputs. Enchanting and anvils use the first two;
/// smithing uses template, base and addition.
pub(super) type WorkSlots = [Option<Stack>; 3];

impl Game {
    /// Right-click on an enchanting table.
    pub(super) fn open_enchanting(&mut self, pos: IVec3) {
        if self.inventory_open {
            return;
        }
        self.body.container = Container::Enchanting(pos);
        self.toggle_inventory();
        // v1.8 Track 7: `EnchantmentScreen` brings the experience bar back.
        self.show_experience_bar(None);
    }

    /// The three offers for what's in the host's item slot.
    pub(super) fn enchant_offers(&self) -> [Offer; 3] {
        super::screen::enchant_offers(self.body.container, &self.session, &self.world)
    }

    /// Whether the host can take offer `i` now.
    pub(super) fn can_take_offer(&self, i: usize, offer: Offer) -> bool {
        super::screen::can_take_offer(&self.session, i, offer)
    }
}

// VoxelCraft's own words, retaining the original 24. Each slot has
// the length of the corresponding 26.4.1 choice so the seed controls
// word lengths as well as the number of words on each button.
const RUNE_WORDS: [&str; 62] = [
    "the",
    "elder",
    "scrolls",
    "klaatu",
    "berata",
    "niktu",
    "xyzzy",
    "bless",
    "curse",
    "light",
    "darkness",
    "fire",
    "air",
    "earth",
    "water",
    "oak",
    "sun",
    "rune",
    "ash",
    "ignite",
    "snuff",
    "moonrise",
    "imbue",
    "enchant",
    "crystal",
    "sphere",
    "starlit",
    "beast",
    "galvanize",
    "whisper",
    "moss",
    "shimmer",
    "frost",
    "by",
    "feather",
    "spirit",
    "copper",
    "dusk",
    "arch",
    "pearl",
    "root",
    "fhtagn",
    "obsidian",
    "rain",
    "summit",
    "bloom",
    "nightfall",
    "cinder",
    "canyon",
    "amethyst",
    "ember",
    "lodestar",
    "basalt",
    "grove",
    "thorn",
    "lantern",
    "seashell",
    "thunder",
    "coral",
    "starfall",
    "aurora",
    "twilight",
];

/// Java 26.4.1 `EnchantmentScreen.extractBackground` seeds one stream per
/// frame. `EnchantmentOptionButton` draws a name for each nonzero cost,
/// including unaffordable offers.
pub(super) fn rune_words(seed: i32, offers: [Offer; 3]) -> [String; 3] {
    let mut rng = enchant::JavaRandom::new(i64::from(seed));
    offers.map(|offer| {
        if offer.cost == 0 {
            return String::new();
        }
        // EnchantmentNames.getRandomName draws every word before clipping.
        let count = 3 + rng.next_bounded(2);
        let mut words = String::with_capacity(40);
        for i in 0..count {
            if i > 0 {
                words.push(' ');
            }
            words.push_str(RUNE_WORDS[rng.next_bounded(RUNE_WORDS.len() as i32) as usize]);
        }
        words
    })
}

/// A private alphabet for these names, in place of Java's alt font.
static RUNES: LazyLock<Font> =
    LazyLock::new(|| Font::parse(include_str!("../../assets/font/runes.txt")).expect("enchanting runes parse"));

/// `EnchantmentOptionButton.extractContents` reserves the cost's full
/// advance from the 86 pixels to the right of the badge.
fn name_width(cost: &str) -> i32 {
    86 - font::width(cost)
}

/// `StringSplitter.headByWidth` keeps a prefix, including a partial word,
/// and counts the last glyph's trailing gap.
fn fitted_runes(name: &str, width: i32) -> impl Iterator<Item = (i32, &'static Glyph)> {
    let mut pen = 0;
    name.chars().map_while(move |c| {
        let glyph = RUNES.glyph(c);
        let x = pen;
        pen += glyph.advance();
        (pen <= width).then_some((x, glyph))
    })
}

pub(super) fn draw_label(ui: &mut Ui, (x, y): (f32, f32), name: &str, cost: u32, usable: bool) {
    let cost = cost.to_string();
    let width = name_width(&cost);
    let ink = if usable { [0.42, 0.36, 0.25, 1.0] } else { [0.4, 0.37, 0.33, 1.0] };
    for (at, glyph) in fitted_runes(name, width) {
        for (dx, dy, len) in glyph.runs() {
            ui.rect(x + 20.0 + (at + dx) as f32, y + 2.0 + dy as f32, len as f32, 1.0, ink);
        }
    }
    let colour = if usable { [0.5, 1.0, 0.13, 1.0] } else { [0.25, 0.4, 0.13, 1.0] };
    ui.text(x + 20.0 + width as f32, y + 9.0, &cost, colour);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rune_words_share_the_seeded_stream_and_skip_empty_offers() {
        let priced = Offer { cost: 3, clue: None };
        // JDK 25 Random(-1), nextInt(2) + 3 then nextInt(62) per word:
        // [55, 13, 31], [14, 29, 22, 25], [34, 6, 7].
        let names = rune_words(-1, [priced; 3]);
        assert_eq!(names, ["lantern earth shimmer", "water whisper imbue sphere", "feather xyzzy bless"]);
        let empty = Offer::default();
        assert_eq!(rune_words(-1, [priced, empty, priced]), [names[0].as_str(), "", &names[1]]);
        assert_eq!(rune_words(-1, [empty, priced, priced]), ["", &names[0], &names[1]]);
        assert_eq!(rune_words(5, [priced; 3])[0], "aurora frost snuff coral");
    }

    #[test]
    fn all_sixty_two_rune_choices_match_the_reference_word_lengths() {
        // Only lengths from EnchantmentNames, in selection order.
        assert_eq!(
            RUNE_WORDS.map(str::len),
            [
                3, 5, 7, 6, 6, 5, 5, 5, 5, 5, 8, 4, 3, 5, 5, 3, 3, 4, 3, 6, 5, 8, 5, 7, 7, 6, 7, 5, 9, 7, 4, 7, 5, 2,
                7, 6, 6, 4, 4, 5, 4, 6, 8, 4, 6, 5, 9, 6, 6, 8, 5, 8, 6, 5, 5, 7, 8, 7, 5, 8, 6, 8
            ]
        );
        for (i, word) in RUNE_WORDS.iter().enumerate() {
            assert!(!RUNE_WORDS[..i].contains(word));
            assert!(word.chars().all(|c| RUNES.index(c).is_some()));
        }
    }

    #[test]
    fn names_fit_the_space_left_by_the_level_cost() {
        for c in 'a'..='z' {
            assert!(RUNES.index(c).is_some());
            assert!((1..=5).contains(&RUNES.glyph(c).width()));
        }
        // Twelve full and two narrow runes occupy exactly 80 pixels.
        let name = "aaaaaaaaaaaaiia";
        assert_eq!(fitted_runes(name, name_width("9")).count(), 14);
        assert_eq!(fitted_runes(name, name_width("30")).count(), 12);
        assert_eq!(fitted_runes("a i", 14).count(), 3);
        assert_eq!(fitted_runes("a i", 13).count(), 2);
    }
}
