//! Single Biome Customization (`CreateBuffetWorldScreen`), which Customize
//! opens for a Single Biome world: every biome an Overworld can be made of,
//! by name, and a search box.

use std::cell::RefCell;
use std::rc::Rc;

use super::flat::{ROW_W, list_rect};
use super::tr;
use crate::app::gui::{BUTTON_H, FOOTER, Look, Rect, Screen, Size, Step, TextField, Widget, fit, style};
use crate::app::title::TitleHost;
use crate::render::ui::{Ui, WHITE};
use crate::world::world_type::{BiomeName, WorldKind, WorldOptions};

/// Java's header (the title, 3 pixels and the search box) and rows.
const HEADER: f32 = 40.0;
const ROW_H: f32 = 15.0;
const SEARCH_MAX: usize = 32;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::app) enum Id {
    Search,
    Biome(BiomeName),
    Done,
    Cancel,
}

pub(in crate::app) struct SingleBiome {
    /// The world being created.
    world: Rc<RefCell<WorldOptions>>,
    biome: BiomeName,
    search: TextField,
    /// Every biome with its name, in the order of the names.
    biomes: Vec<(String, BiomeName)>,
}

/// `biome.minecraft.*`. Java's English names are the ids' words.
fn name(biome: BiomeName) -> String {
    let words: Vec<String> = biome.name().split('_').map(crate::app::hud::capitalize).collect();
    tr(&format!("biome.minecraft.{}", biome.name()), &words.join(" "))
}

/// Java sorts the names with the system's `Collator`, for which an accent, a
/// space or a hyphen counts only between names that are the same without it.
fn collation_key(name: &str) -> String {
    let mut key = String::new();
    for c in name.to_lowercase().chars().filter(|c| c.is_alphanumeric()) {
        key.push_str(match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => "a",
            'æ' => "ae",
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
            'ď' => "d",
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
            'ĥ' => "h",
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' => "i",
            'ĵ' => "j",
            'ķ' => "k",
            'ĺ' | 'ļ' | 'ľ' => "l",
            'ñ' | 'ń' | 'ņ' | 'ň' => "n",
            'ò'..='ö' | 'ō' | 'ŏ' | 'ő' => "o",
            'œ' => "oe",
            'ŕ' | 'ŗ' | 'ř' => "r",
            'ś' | 'ŝ' | 'ş' | 'š' => "s",
            'ß' => "ss",
            'ţ' | 'ť' => "t",
            'þ' => "th",
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
            'ŵ' => "w",
            'ý' | 'ÿ' | 'ŷ' => "y",
            'ź' | 'ż' | 'ž' => "z",
            _ => {
                key.push(c);
                continue;
            }
        });
    }
    key
}

impl SingleBiome {
    pub fn new(world: Rc<RefCell<WorldOptions>>, biome: BiomeName) -> Self {
        let mut biomes: Vec<(String, BiomeName)> =
            BiomeName::all().filter(|b| b.generates_in_overworld()).map(|b| (name(b), b)).collect();
        biomes.sort_by_cached_key(|(name, _)| (collation_key(name), name.to_lowercase()));
        let search = TextField::new(SEARCH_MAX).hint(tr("createWorld.customize.buffet.search", "Search..."));
        Self { world, biome, search, biomes }
    }

    /// `filterEntries`: the biomes with the search's text in their names.
    fn rows(&self) -> impl Iterator<Item = &(String, BiomeName)> {
        let text = self.search.text().to_lowercase();
        self.biomes.iter().filter(move |(name, _)| name.to_lowercase().contains(&text))
    }
}

impl<H: TitleHost> Screen<H> for SingleBiome {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        tr("createWorld.customize.buffet.title", "Single Biome Customization")
    }

    fn widgets(&self, _: &H, (sw, sh): Size) -> Vec<Widget<Id>> {
        let [x, top, ..] = list_rect(sw, HEADER, 0.0);
        let cx = (sw / 2.0).floor();
        let mut out = vec![Widget::field(Id::Search, [cx - 100.0, 18.0, 200.0, 15.0])];
        out.extend(
            self.rows().enumerate().map(|(k, (_, b))| {
                Widget::custom(Id::Biome(*b), [x, top + k as f32 * ROW_H, ROW_W, ROW_H]).scrolling()
            }),
        );
        let y = (sh - FOOTER + (FOOTER - BUTTON_H) / 2.0).floor();
        out.push(Widget::button(Id::Done, [cx - 154.0, y, 150.0, BUTTON_H], tr("gui.done", "Done")));
        out.push(Widget::button(Id::Cancel, [cx + 4.0, y, 150.0, BUTTON_H], tr("gui.cancel", "Cancel")));
        out
    }

    fn activate(&mut self, _: &mut H, id: Id) -> Step<H> {
        match id {
            Id::Search => {}
            Id::Biome(b) => self.biome = b,
            Id::Done => {
                self.world.borrow_mut().kind = WorldKind::SingleBiome(self.biome);
                return Step::Pop;
            }
            Id::Cancel => return Step::Pop,
        }
        Step::Stay
    }

    fn focus(&mut self, _: &mut H, id: Id) {
        if let Id::Biome(b) = id {
            self.biome = b;
        }
    }

    fn field(&mut self, id: Id) -> Option<&mut TextField> {
        (id == Id::Search).then_some(&mut self.search)
    }

    fn field_ref(&self, id: Id) -> Option<&TextField> {
        (id == Id::Search).then_some(&self.search)
    }

    fn list(&self, _: &H, (sw, sh): Size) -> Option<Rect> {
        Some(list_rect(sw, HEADER, sh - HEADER - FOOTER))
    }

    /// The selected biome's row, or an end of what the search leaves
    /// without it.
    fn entry_row(&self, from_below: bool) -> Option<Id> {
        let end = || if from_below { self.rows().last() } else { self.rows().next() };
        let row = self.rows().find(|(_, b)| *b == self.biome).or_else(end)?;
        Some(Id::Biome(row.1))
    }

    fn scroll_step(&self) -> f32 {
        ROW_H
    }

    fn initial_focus(&self) -> Option<Id> {
        Some(Id::Search)
    }

    fn title_y(&self, _: Size, _: f32) -> f32 {
        6.0
    }

    fn draw_custom(&self, _: &H, ui: &mut Ui, id: Id, rect: Rect, look: Look) {
        let Id::Biome(biome) = id else { return };
        let Some((name, _)) = self.biomes.iter().find(|(_, b)| *b == biome) else { return };
        style::row(ui, rect, self.biome == biome, look.hovered, look.focused);
        ui.text(rect[0] + 6.0, rect[1] + 3.0, &fit(name, ROW_W - 12.0), WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::title::tests::Host;

    /// The names as Java's language file has them for these ids, and their
    /// order (`Collator` over the names).
    #[test]
    fn biomes_are_listed_by_name() {
        let screen = SingleBiome::new(Rc::default(), BiomeName::PLAINS);
        let names: Vec<&str> = screen.biomes.iter().map(|(name, _)| name.as_str()).collect();
        assert!(names.is_sorted(), "{names:?}");
        for listed in ["Badlands", "Old Growth Pine Taiga", "Mushroom Fields", "Windswept Gravelly Hills", "Swamp"] {
            assert!(names.contains(&listed), "{listed}: {names:?}");
        }
        assert_eq!(names.len(), BiomeName::all().filter(|b| b.generates_in_overworld()).count());
        assert_eq!(Screen::<Host>::entry_row(&screen, false), Some(Id::Biome(BiomeName::PLAINS)));
    }

    /// Names of other languages, in the order JDK 25's `Collator` for
    /// `Locale.US` gave them (capitals apart, which no two biomes share).
    #[test]
    fn accents_and_spaces_sort_as_java_sorts_them() {
        let sorted = [
            "Birch Forest",
            "Birchwood",
            "Cote",
            "Coté",
            "Edam",
            "Éden",
            "Foret",
            "Forêt",
            "Île",
            "Meadow",
            "Meadows",
            "Meadow Two",
            "Oldest",
            "Old Growth",
            "Wuste",
            "Wüste",
            "Zone",
        ];
        let mut names = sorted;
        names.reverse();
        names.sort_by_cached_key(|n| (collation_key(n), n.to_lowercase()));
        assert_eq!(names, sorted);
    }
}
