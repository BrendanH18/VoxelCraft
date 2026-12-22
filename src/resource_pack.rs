//! v1.6 Track 4 (DEF-05, the resource half): resource packs, as Java 26.3
//! loads them. Packs live in the `resourcepacks` folder of the data folder,
//! as folders or zips with a `pack.mcmeta` ([`meta`], [`repository`]); the
//! Resource Packs screen picks and orders them, saved as the
//! `resourcePacks` and `incompatibleResourcePacks` options. The game's own
//! art, sounds and text are the built-in `vanilla` pack at the bottom, and
//! the selected packs ([`stack`]) replace block, item, entity and HUD
//! textures ([`textures`]), sound events ([`sounds`]), language text
//! ([`lang`]) and the title screen's splashes ([`splash`]). v1.7 Track 3:
//! their `blockstates/`, `models/` and `items/` files reshape blocks and
//! items ([`models`]). v1.7 Track 4 adds texture animations
//! ([`animation`]), high-resolution textures on the 32 × 32 page, the
//! colour maps ([`colormap`]), music and records and the screens' drag
//! and drop. v1.8 Track 4: other languages ([`lang`]) and
//! high-resolution textures in the world ([`textures`]).

pub mod animation;
pub mod colormap;
pub mod drop;
pub mod lang;
pub mod meta;
pub mod models;
#[cfg(feature = "client")]
pub mod mods;
#[cfg(feature = "client")]
pub mod ogg;
pub mod repository;
pub mod sounds;
pub mod splash;
pub mod stack;
pub mod textures;
pub mod zip;

use std::sync::{LazyLock, Mutex};

pub use repository::{Pack, PackOptions, Repository, SelectionModel, VANILLA};
pub use stack::Stack;

/// `tests/fixtures/java/26.3/resource_packs.json`: Java's texture names,
/// sound weights and the screen's English text.
pub fn fixture() -> &'static serde_json::Value {
    static FIXTURE: LazyLock<serde_json::Value> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../tests/fixtures/java/26.3/resource_packs.json"))
            .expect("resource_packs.json")
    });
    &FIXTURE
}

/// The English (`en_us.json`) text of the Resource Packs screen's keys.
pub mod strings {
    /// `key`'s text: a pack's, else Java's English, else the key.
    pub fn get(key: &str) -> String {
        let english = super::fixture()["strings"][key].as_str().unwrap_or(key);
        super::lang::text(key, english).into_owned()
    }
}

/// The packs folder in the data folder holding `options.txt`
/// (`resourcepacks`, as Java's).
pub fn folder(options_path: &std::path::Path) -> Option<std::path::PathBuf> {
    Some(options_path.parent()?.join("resourcepacks"))
}

/// A list of pack ids small enough to copy: an index into a table of every
/// distinct list made this session, so the game's `Copy` settings can hold
/// the `resourcePacks` and `incompatibleResourcePacks` options.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct PackList(u32);

static LISTS: LazyLock<Mutex<Vec<Vec<String>>>> = LazyLock::new(|| Mutex::new(vec![Vec::new()]));

impl PackList {
    pub fn new(ids: &[String]) -> Self {
        let mut lists = LISTS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = lists.iter().position(|l| l == ids) {
            return PackList(i as u32);
        }
        lists.push(ids.to_vec());
        PackList(lists.len() as u32 - 1)
    }

    pub fn ids(self) -> Vec<String> {
        LISTS.lock().unwrap_or_else(|e| e.into_inner()).get(self.0 as usize).cloned().unwrap_or_default()
    }

    pub fn is_empty(self) -> bool {
        self.ids().is_empty()
    }
}

impl std::fmt::Debug for PackList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.ids())
    }
}

/// What the selected packs give, read once when they are applied.
pub struct Loaded {
    pub lang: std::collections::HashMap<String, String>,
    /// v1.8 Track 4: the languages the packs supply, by code, and the
    /// selected language when no pack holds a file for it.
    pub languages: std::collections::BTreeMap<String, lang::LanguageInfo>,
    pub empty_language: Option<String>,
    pub splashes: Vec<String>,
    pub sounds: sounds::Registry,
    #[cfg(feature = "client")]
    pub textures: Vec<textures::Override>,
    /// v1.7 Track 3: the block and item models the packs take over.
    pub models: std::sync::Arc<models::Baked>,
    /// v1.7 Track 4: the grass, foliage and dry foliage colour maps.
    #[cfg(feature = "client")]
    pub colormaps: [Option<Vec<u32>>; 3],
}

impl Loaded {
    /// Reads `stack`'s text, splashes, sounds and textures. The language
    /// goes first and is made current, so the textures and sounds read
    /// after it (and their logs) see it, as Java's reload does.
    pub fn read(stack: &Stack) -> Loaded {
        let languages = lang::languages(stack);
        let read = lang::load_selected(stack, &languages, &lang::selected());
        let lang = read.table;
        lang::set(lang.clone());
        lang::set_available(languages.clone());
        Loaded {
            lang,
            languages,
            empty_language: read.empty,
            splashes: splash::load(stack),
            sounds: sounds::load(stack),
            #[cfg(feature = "client")]
            textures: textures::load(stack),
            models: std::sync::Arc::new(models::load(stack)),
            #[cfg(feature = "client")]
            colormaps: colormap::load(stack),
        }
    }

    /// Makes the text and splashes current (the textures and sounds go to
    /// the renderer and the audio thread).
    pub fn apply_text(&self) {
        lang::set(self.lang.clone());
        lang::set_available(self.languages.clone());
        splash::set(self.splashes.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_lists_copy_and_compare_by_content() {
        let a = PackList::new(&["vanilla".into(), "file/x".into()]);
        let b = PackList::new(&["vanilla".into(), "file/x".into()]);
        assert_eq!(a, b);
        assert_ne!(a, PackList::default());
        assert_eq!(a.ids(), ["vanilla", "file/x"]);
        assert!(PackList::default().is_empty());
    }

    #[test]
    fn the_fixtures_name_java_26_3s_and_26_4s_formats() {
        // The 26.3 screen fixture keeps 26.3's 97.1; v1.9 Track 7 moved
        // the game to 26.4's 104.0 (`version.json`).
        assert_eq!(fixture()["resource_pack_format"], serde_json::json!([97, 1]));
        let java: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/java/26.4/packs_commands.json")).unwrap();
        assert_eq!(java["pack_formats"]["resource"], serde_json::json!([104, 0]));
        assert_eq!(meta::FORMAT, meta::PackFormat::of(104, 0));
        assert_eq!(strings::get("pack.openFolder"), "Open Pack Folder");
    }
}
