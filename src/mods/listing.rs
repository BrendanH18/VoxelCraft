//! The mods as the Mods screen lists them: every package of the mods
//! folder with what it is, what it adds, its state and what is wrong with
//! it. Everything here was written by whoever made the mod, so text goes
//! through [`plain`] and an icon through [`icon`] before it is shown.

use std::sync::Arc;

use super::manifest::{Manifest, Version};
use super::package::ICON;
use super::{Installed, Mod, Stopped, Switches, limits};

/// Text from outside as the game shows it: without formatting codes,
/// control characters and the invisible ones that reorder or hide text, on
/// one line, and `most` characters long at the most.
pub fn plain(text: &str, most: usize) -> String {
    let hidden = |c: char| {
        matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff0}'..='\u{fffb}')
    };
    // Far more than `most` characters can't be needed, however many go.
    let start: String = text.chars().take(most.saturating_mul(4)).collect();
    let mut out = String::new();
    let mut left = most;
    let shown = crate::resource_pack::meta::strip_formatting(&start);
    let shown = shown.chars().map(|c| if c.is_whitespace() { ' ' } else { c });
    for c in shown.filter(|c| !c.is_control() && !hidden(*c)) {
        if c == ' ' && (out.is_empty() || out.ends_with(' ')) {
            continue;
        }
        if left == 0 {
            return format!("{}...", out.trim_end());
        }
        out.push(c);
        left -= 1;
    }
    out.truncate(out.trim_end().len());
    out
}

/// `text` with a capital, for the start of a line.
pub fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// What became of a package when the game started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    Loaded,
    Off,
    /// Not loaded, and why.
    Refused(String),
}

/// A mod's state as the list shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    On,
    Off,
    /// Switched since the game started, so it takes a restart.
    TurnsOn,
    TurnsOff,
    Refused,
    /// Stopped in the open world, or in the last one.
    Stopped,
}

/// One package of the mods folder.
#[derive(Clone, Debug)]
pub struct Listed {
    /// `None` when its `mod.json` couldn't be read, so it has no switch.
    pub id: Option<String>,
    /// The name of its folder or zip.
    pub file: String,
    pub name: String,
    pub version: Option<Version>,
    pub launch: Launch,
    pub manifest: Option<Manifest>,
    /// The opened package, if it opened.
    pub package: Option<Arc<Mod>>,
    pub warnings: Vec<String>,
}

/// What a mod's package holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Adds {
    pub blocks: usize,
    pub items: usize,
    pub mobs: usize,
    pub server: bool,
    pub client: bool,
    pub data: bool,
    pub assets: bool,
}

/// A mod another one needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need {
    /// "Library 1.0.0", and what is wrong when it isn't `met`.
    pub text: String,
    /// Whether the mod will be there the next time the game starts.
    pub met: bool,
}

impl Listed {
    fn new(manifest: Option<&Manifest>, file: &str, launch: Launch, package: Option<&Arc<Mod>>) -> Listed {
        let file = plain(file, limits::NAME_CHARS);
        let name = manifest.map(|m| plain(&m.name, limits::NAME_CHARS)).filter(|n| !n.is_empty());
        Listed {
            name: name.or_else(|| manifest.map(|m| m.id.clone())).unwrap_or_else(|| file.clone()),
            id: manifest.map(|m| m.id.clone()),
            file,
            version: manifest.map(|m| m.version),
            launch,
            manifest: manifest.cloned(),
            package: package.cloned(),
            warnings: Vec::new(),
        }
    }

    /// Whether it will be on the next time the game starts.
    pub fn is_on(&self, switches: &Switches) -> bool {
        self.id.as_ref().is_none_or(|id| !switches.is_off(id))
    }

    /// Whether it was switched since the game started.
    pub fn is_switched(&self, switches: &Switches) -> bool {
        self.id.is_some() && self.is_on(switches) == (self.launch == Launch::Off)
    }

    pub fn state(&self, switches: &Switches, stopped: &[Stopped]) -> State {
        match (&self.launch, self.is_switched(switches)) {
            (Launch::Off, true) => State::TurnsOn,
            (Launch::Off, false) => State::Off,
            (_, true) => State::TurnsOff,
            (Launch::Refused(_), false) => State::Refused,
            (Launch::Loaded, false) if self.stops(stopped).next().is_some() => State::Stopped,
            (Launch::Loaded, false) => State::On,
        }
    }

    /// Why it was stopped, if it was: once for each of its halves that
    /// stopped for a reason of its own.
    pub fn stops<'a>(&'a self, stopped: &'a [Stopped]) -> impl Iterator<Item = &'a str> {
        stopped.iter().filter(|s| Some(&s.id) == self.id.as_ref()).map(|s| s.reason.as_str())
    }

    /// Its authors in one line, or nothing.
    pub fn authors(&self) -> String {
        let authors = self.manifest.iter().flat_map(|m| &m.authors).map(|a| plain(a, limits::NAME_CHARS));
        let authors: Vec<String> = authors.filter(|a| !a.is_empty()).collect();
        authors.join(", ")
    }

    /// The homepage, when it is an ordinary web address: nothing else is
    /// ever opened.
    pub fn homepage(&self) -> Option<&str> {
        let url = self.manifest.as_ref()?.homepage.as_str();
        let (scheme, rest) = url.split_once("://")?;
        let web = scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http");
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        // Printable ASCII, as an address is once encoded, so that what is
        // shown is what is opened. No quotes for a shell to see.
        let safe =
            rest.bytes().all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\'' | b'`' | b'<' | b'>' | b'\\'));
        // `https://known.example@other.example` opens the other.
        (web && safe && !host.is_empty() && !host.contains('@')).then_some(url)
    }

    pub fn adds(&self) -> Adds {
        let Some(m) = &self.package else { return Adds::default() };
        let json = |folder: &str| m.package.files(folder).filter(|(path, _)| path.ends_with(".json")).count();
        let any = |folder: &str| m.package.files(folder).next().is_some();
        Adds {
            blocks: json("content/blocks/"),
            items: json("content/items/"),
            mobs: json("content/mobs/"),
            server: m.manifest().server.is_some(),
            client: m.manifest().client.is_some(),
            data: any("data/"),
            assets: any("assets/"),
        }
    }

    /// The mods it needs, and whether each will be there.
    pub fn needs(&self, all: &[Listed], switches: &Switches) -> Vec<Need> {
        let requires = self.manifest.iter().flat_map(|m| &m.requires);
        let need = |(id, least): (&String, &Version)| {
            let other = all.iter().find(|o| o.id.as_ref() == Some(id));
            let name = other.map_or(id.as_str(), |o| o.name.as_str());
            let wrong = match other {
                None => Some("not installed".to_owned()),
                Some(o) if !o.is_on(switches) => Some("turned off".to_owned()),
                Some(o) => match (o.version, &o.launch) {
                    (Some(v), _) if !v.satisfies(*least) => Some(format!("{v} is installed")),
                    (_, Launch::Refused(_)) => Some("couldn't be loaded".to_owned()),
                    _ => None,
                },
            };
            let met = wrong.is_none();
            let wrong = wrong.map(|w| format!(" ({w})")).unwrap_or_default();
            Need { text: format!("{name} {least} or a later {}.x{wrong}", least.major), met }
        };
        requires.map(need).collect()
    }

    /// The mods that are on and need this one, by name.
    pub fn needed_by(&self, all: &[Listed], switches: &Switches) -> Vec<String> {
        let Some(id) = &self.id else { return Vec::new() };
        let needs = |o: &&Listed| o.manifest.as_ref().is_some_and(|m| m.requires.contains_key(id));
        all.iter().filter(needs).filter(|o| o.is_on(switches)).map(|o| o.name.clone()).collect()
    }
}

/// Every package of the mods folder: the ones that couldn't be loaded
/// first, then by name.
pub fn list(installed: &Installed) -> Vec<Listed> {
    let loaded = installed.mods().iter().map(|m| Listed::new(Some(m.manifest()), &m.file(), Launch::Loaded, Some(m)));
    let refused = installed.refused().iter().map(|r| {
        let reason = plain(&r.reason, limits::REASON_CHARS);
        Listed::new(r.manifest.as_ref(), &r.file, Launch::Refused(reason), installed.aside(&r.file))
    });
    let is_off = |m: &&Arc<Mod>| !installed.refused().iter().any(|r| r.file == m.file());
    let off = installed.all_aside().iter().filter(is_off);
    let off = off.map(|m| Listed::new(Some(m.manifest()), &m.file(), Launch::Off, Some(m)));
    let mut all: Vec<Listed> = loaded.chain(refused).chain(off).collect();
    for m in &mut all {
        let own = installed.warnings().iter().filter(|(id, _)| Some(id) == m.id.as_ref());
        m.warnings = own.map(|(_, text)| plain(text, limits::REASON_CHARS)).collect();
    }
    all.sort_by_cached_key(|m| (!matches!(m.launch, Launch::Refused(_)), m.name.to_lowercase(), m.file.clone()));
    all
}

/// What is wrong with the mods folder itself, or with `mods.json`.
pub fn folder_warnings(installed: &Installed) -> Vec<String> {
    let own = installed.warnings().iter().filter(|(id, _)| id.is_empty());
    own.map(|(_, text)| plain(text, limits::REASON_CHARS)).collect()
}

/// A mod's `icon.png`, or `None` without one. Its header is checked before
/// anything decodes it, so a small file can't ask for a huge picture.
pub fn icon(m: &Mod) -> Result<Option<Vec<u8>>, String> {
    if !m.package.contains(ICON) {
        return Ok(None);
    }
    let bytes = m.package.read(ICON, limits::ICON_BYTES)?;
    // The signature, then the `IHDR` chunk: its length, name, width, height.
    let int = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let (true, Some(b"IHDR"), Some(w), Some(h)) =
        (bytes.starts_with(b"\x89PNG\r\n\x1a\n"), bytes.get(12..16), int(16), int(20))
    else {
        return Err(format!("\"{ICON}\" isn't a PNG"));
    };
    let most = limits::ICON_SIDE;
    if w == 0 || h == 0 || w > most || h > most {
        return Err(format!("\"{ICON}\" is {w} x {h}, and the most is {most} x {most}"));
    }
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::super::tests::Folder;
    use super::*;
    use serde_json::{Value, json};

    fn find<'a>(all: &'a [Listed], name: &str) -> &'a Listed {
        all.iter().find(|m| m.name == name).unwrap_or_else(|| panic!("no {name}"))
    }

    #[test]
    fn text_from_a_mod_is_bounded_and_plain() {
        assert_eq!(plain("§cRed§r and\n\tblue ", 64), "Red and blue");
        assert_eq!(plain("§§ka\u{202e}b\u{200b}c\u{1b}[0m", 64), "kabc[0m");
        assert_eq!(plain("§", 64), "");
        assert_eq!(plain(&"x".repeat(1 << 20), 5), "xxxxx...");
        assert_eq!(plain("12345", 5), "12345");
        // Nothing but what goes, for longer than anything is looked at.
        assert_eq!(plain(&"\u{200b}".repeat(1 << 20), 5), "");
        assert_eq!(["", "it", "\u{e9}t\u{e9}"].map(capital), ["", "It", "\u{c9}t\u{e9}"]);
    }

    #[test]
    fn every_package_is_listed_once_with_its_state() {
        let f = Folder::new("listing");
        f.add("alpha", json!({"name": "Alpha", "authors": ["A§l", "B"]}));
        f.add("beta", json!({"name": "Beta"})).put("broken/mod.json", b"{");
        f.add("one", json!({"name": "Needy", "requires": {"beta": "1.0.0", "nowhere": "2.1.0"}}));
        f.put("double/mod.json", &super::super::tests::support::manifest("alpha2", json!({"name": "Same"})));
        f.put("double2/mod.json", &super::super::tests::support::manifest("alpha2", json!({"name": "Same"})));
        Switches::load(&f.mods()).set("beta", false).unwrap();
        let installed = f.load();
        let all = list(&installed);
        let names: Vec<&str> = all.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["broken", "Needy", "Same", "Same", "Alpha", "Beta"]);
        let mut switches = Switches::load(&f.mods());
        use State::{Off, On, Refused, TurnsOff, TurnsOn};
        let states = |s: &Switches, stopped: &[Stopped]| all.iter().map(|m| m.state(s, stopped)).collect::<Vec<_>>();
        assert_eq!(states(&switches, &[]), [Refused, Refused, Refused, Refused, On, Off]);
        // One without a manifest can't be switched.
        assert_eq!((all[0].id.as_ref(), all[0].package.is_none()), (None, true));
        assert_eq!(find(&all, "Alpha").authors(), "A, B");

        switches.set("alpha", false).unwrap();
        switches.set("beta", true).unwrap();
        assert_eq!(states(&switches, &[]), [Refused, Refused, Refused, Refused, TurnsOff, TurnsOn]);
        switches.set("alpha", true).unwrap();
        let stop = |id: &str| super::super::Stopped { id: id.into(), name: id.into(), reason: "it crashed".into() };
        assert_eq!(states(&switches, &[stop("alpha")])[4], State::Stopped);
        assert_eq!(find(&all, "Alpha").stops(&[stop("alpha"), stop("beta")]).collect::<Vec<_>>(), ["it crashed"]);
    }

    #[test]
    fn needs_go_both_ways_and_follow_the_switches() {
        let f = Folder::new("listing-needs");
        f.add("lib", json!({"name": "Library", "version": "1.2.0"}));
        f.add("user", json!({"name": "User", "requires": {"lib": "1.1.0"}}));
        f.add("newer", json!({"name": "Newer", "requires": {"lib": "2.0.0", "gone": "1.0.0"}}));
        let all = list(&f.load());
        let mut switches = Switches::load(&f.mods());
        let needs = |name: &str, s: &Switches| -> Vec<(String, bool)> {
            find(&all, name).needs(&all, s).into_iter().map(|n| (n.text, n.met)).collect()
        };
        assert_eq!(needs("User", &switches), [("Library 1.1.0 or a later 1.x".to_owned(), true)]);
        assert_eq!(
            needs("Newer", &switches),
            [
                ("gone 1.0.0 or a later 1.x (not installed)".to_owned(), false),
                ("Library 2.0.0 or a later 2.x (1.2.0 is installed)".to_owned(), false)
            ]
        );
        assert_eq!(find(&all, "Library").needed_by(&all, &switches), ["Newer", "User"]);
        switches.set("lib", false).unwrap();
        assert_eq!(needs("User", &switches), [("Library 1.1.0 or a later 1.x (turned off)".to_owned(), false)]);
        switches.set("user", false).unwrap();
        assert_eq!(find(&all, "Library").needed_by(&all, &switches), ["Newer"]);
        assert!(find(&all, "User").needed_by(&all, &switches).is_empty());
    }

    #[test]
    fn what_a_mod_adds_is_counted() {
        let f = Folder::new("listing-adds");
        f.add("full", json!({"name": "Full"}));
        for path in ["content/blocks/a.json", "content/blocks/b.json", "content/items/c.json", "content/blocks/x.txt"] {
            f.put(&format!("full/{path}"), b"{}");
        }
        f.put("full/data/full/recipe/a.json", b"{}");
        let adds = find(&list(&f.load()), "Full").adds();
        assert_eq!(adds, Adds { blocks: 2, items: 1, data: true, ..Adds::default() });
    }

    #[test]
    fn only_web_addresses_are_homepages() {
        let f = Folder::new("listing-home");
        let good = ["https://example.com", "http://example.com/a?b=c#d", "HTTPS://Example.com/x%20y"];
        let bad = [
            "",
            "example.com",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://",
            "https:///path",
            "https://known.example@other.example/",
            "https://example.com/ --flag",
            "https://example.com/\"&calc",
            "https://exаmple.com",
            "smb://server/share",
        ];
        for (i, url) in good.iter().chain(&bad).enumerate() {
            f.add(&format!("m{i:02}"), json!({"homepage": url}));
        }
        let all = list(&f.load());
        for (i, url) in good.iter().chain(&bad).enumerate() {
            let m = find(&all, &format!("m{i:02}"));
            assert_eq!(m.homepage(), good.contains(url).then_some(*url), "{url}");
        }
    }

    #[test]
    fn an_icon_is_checked_before_it_is_decoded() {
        let header = |w: u32, h: u32| {
            let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
            png.extend(w.to_be_bytes().into_iter().chain(h.to_be_bytes()));
            png
        };
        let f = Folder::new("listing-icon");
        let large = vec![0; limits::ICON_BYTES + 1];
        // The mod, its icon.png, and whether it has an icon or why not.
        type Case<'a> = (&'a str, Option<Vec<u8>>, Result<bool, &'a str>);
        let cases: [Case; 8] = [
            ("aa", None, Ok(false)),
            ("bb", Some(header(128, 128)), Ok(true)),
            ("cc", Some(header(129, 1)), Err("129 x 1")),
            ("dd", Some(header(u32::MAX, u32::MAX)), Err("4294967295")),
            ("ee", Some(header(0, 16)), Err("0 x 16")),
            ("ff", Some(b"GIF89a".to_vec()), Err("isn't a PNG")),
            ("gg", Some(Vec::new()), Err("isn't a PNG")),
            ("hh", Some(large), Err("larger than 1024 KiB")),
        ];
        for (id, png, _) in &cases {
            f.add(id, Value::Object(Default::default()));
            if let Some(png) = png {
                f.put(&format!("{id}/icon.png"), png);
            }
        }
        let all = list(&f.load());
        for (id, _, wanted) in &cases {
            let got = icon(find(&all, id).package.as_ref().unwrap());
            match wanted {
                Ok(some) => assert_eq!(got.unwrap().is_some(), *some, "{id}"),
                Err(why) => assert!(got.unwrap_err().contains(why), "{id}"),
            }
        }
    }

    #[test]
    fn a_switch_that_cant_be_written_changes_nothing() {
        let f = Folder::new("listing-switch");
        f.add("aaa", json!({}));
        let file = f.mods().with_file_name("mods.json");
        // A file nobody could read isn't replaced.
        std::fs::write(&file, "{\"off\": [\"bbb\"").unwrap();
        let mut switches = Switches::load(&f.mods());
        let e = switches.set("aaa", false).unwrap_err().to_string();
        assert!(e.contains("mods.json") && e.contains("Repair or delete"), "{e}");
        assert!(!switches.is_off("aaa"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"off\": [\"bbb\"");
        // A folder in its place can't be replaced by a file.
        std::fs::remove_file(&file).unwrap();
        let mut switches = Switches::load(&f.mods());
        std::fs::create_dir_all(file.join("x")).unwrap();
        let e = switches.set("aaa", false).unwrap_err().to_string();
        assert!(e.contains("can't write") && e.contains("mods.json"), "{e}");
        assert!(!switches.is_off("aaa"));
        assert!(!file.with_extension("json.tmp").exists());
    }

    #[test]
    fn why_mods_stopped_is_kept_once_and_shared() {
        let installed = Installed::none();
        let shared = installed.clone();
        let stop = |reason: &str| Stopped { id: "aaa".into(), name: "A".into(), reason: reason.into() };
        assert!(installed.note_stopped(&stop("one")));
        assert!(!shared.note_stopped(&stop("one")), "its other half, for the same reason");
        assert!(shared.note_stopped(&stop("two")));
        assert_eq!(installed.stopped().len(), 2);
        shared.forget_stopped();
        assert!(installed.stopped().is_empty());
    }
}
