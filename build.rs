/// Embed Windows icon/version resources only when building the desktop client.
fn main() {
    embed_assets();
    embed_mining_tags();
    embed_block_properties();
    embed_recipe_book();
    embed_tagged_recipes();
    embed_minified_json();
    println!("cargo:rerun-if-env-changed=VOXELCRAFT_BUILD_REVISION");
    if let Ok(revision) = std::env::var("VOXELCRAFT_BUILD_REVISION") {
        println!("cargo:rustc-env=VOXELCRAFT_BUILD_REVISION={revision}");
    }
    // The game runs on the main thread. Linux and macOS give it 8 MiB of
    // stack, and Windows only what the program asks for, 1 MiB by default:
    // little for the values that commands and data packs nest in each other.
    let target = |what: &str| std::env::var(format!("CARGO_CFG_TARGET_{what}")).unwrap_or_default();
    if target("OS") == "windows" && target("ENV") == "msvc" {
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }
    println!("cargo:rerun-if-changed=packaging/icons/VoxelCraft.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var_os("CARGO_FEATURE_CLIENT").is_some()
    {
        winresource::WindowsResource::new()
            .set_icon("packaging/icons/VoxelCraft.ico")
            .set("FileDescription", "VoxelCraft")
            .set("ProductName", "VoxelCraft")
            .set("OriginalFilename", "voxelcraft.exe")
            .compile()
            .expect("compile Windows icon and version resources");
    }
}

/// Bake just the palette and note assignments into the game. Grouping by
/// rule keeps block ids together and avoids parsing JSON during play.
fn embed_block_properties() {
    use std::{collections::BTreeMap, fs, path::PathBuf};
    const PATH: &str = "tests/fixtures/java/26.4.1/block_properties.json";
    println!("cargo:rerun-if-changed={PATH}");
    let fixture: serde_json::Value = serde_json::from_str(&fs::read_to_string(PATH).expect("read block properties"))
        .expect("parse block properties");
    let above = fixture["works_above_note_block"].as_array().unwrap();
    let mut voices = BTreeMap::<&str, Vec<&str>>::new();
    let mut colors = BTreeMap::<String, Vec<&str>>::new();
    for group in fixture["groups"].as_array().unwrap() {
        let blocks = || group["blocks"].as_array().unwrap().iter().map(|b| b.as_str().unwrap());
        let voice = group["instrument"].as_str().unwrap();
        if voice != "harp" && !above.contains(&group["instrument"]) {
            voices.entry(voice).or_default().extend(blocks());
        }
        let states = group["states"].as_object().unwrap();
        let first = states.values().next().unwrap()[0].as_u64().unwrap();
        // Light also has a level property, which never affects its colour.
        let color = |key: &str| {
            let mut cases = states.iter().filter(|(k, _)| k.split(',').any(|s| s == key));
            let c = cases.next().expect("map colour property").1[0].as_u64().unwrap();
            assert!(cases.all(|(_, row)| row[0] == c));
            c
        };
        let rule = if states.values().all(|row| row[0] == first) {
            format!("Fixed({first})")
        } else if states.contains_key("axis=y") {
            assert_eq!(color("axis=x"), color("axis=z"));
            format!("Axis({}, {})", color("axis=y"), color("axis=x"))
        } else if states.contains_key("part=head") {
            format!("Bed({}, {})", color("part=foot"), color("part=head"))
        } else if states.contains_key("age=0") {
            let ages = std::array::from_fn::<_, 8, _>(|i| color(&format!("age={i}")));
            format!("Crop({ages:?})")
        } else {
            format!("Waterlogged({}, {})", color("waterlogged=false"), color("waterlogged=true"))
        };
        colors.entry(rule).or_default().extend(blocks());
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut names = String::new();
    for (voice, blocks) in voices {
        names.push_str(&format!("{voice} {}\n", blocks.join(" ")));
    }
    fs::write(out.join("note_instruments.txt"), names).expect("write note instruments");
    let mut rules = String::from("&[\n");
    for (rule, blocks) in colors {
        rules.push_str(&format!("    (Rule::{rule}, {:?}),\n", blocks.join(" ")));
    }
    rules.push_str("]\n");
    fs::write(out.join("map_colors.rs"), rules).expect("write map colours");
}

/// Emit static reference names at build time; gameplay never parses fixture JSON.
fn embed_mining_tags() {
    use std::{fs, path::PathBuf};
    const PATH: &str = "tests/fixtures/java/26.3/mining.json";
    println!("cargo:rerun-if-changed={PATH}");
    let fixture: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(PATH).expect("read reference mining tags"))
            .expect("parse reference mining tags");
    let list = |value: &serde_json::Value| -> Vec<String> {
        let mut names: Vec<String> = value
            .as_array()
            .expect("reference tag")
            .iter()
            .map(|v| v.as_str().expect("reference block ID").replace('_', " "))
            .collect();
        names.sort_unstable();
        assert!(names.windows(2).all(|pair| pair[0] != pair[1]), "duplicate reference mining tag name");
        names
    };
    // v1.9 Track 1: Java 26.4's ice, snow brick and calcite blocks join the
    // 26.3 tool tags (and its list of every block) from their own fixture.
    const TRACK_1: &str = "tests/fixtures/java/26.4/ice_calcite_blocks.json";
    println!("cargo:rerun-if-changed={TRACK_1}");
    let track_1: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(TRACK_1).expect("read the 26.4 ice and calcite fixture"))
            .expect("parse the 26.4 ice and calcite fixture");
    let mut rules = fixture["tool_rules"].clone();
    for (id, tags) in track_1["block_tags"].as_object().expect("block tags") {
        let add = |list: &mut serde_json::Value| {
            let list = list.as_array_mut().expect("reference tag");
            if !list.iter().any(|v| v == id.as_str()) {
                list.push(id.as_str().into());
            }
        };
        add(&mut rules["all_blocks"]);
        for tag in tags.as_array().expect("tags") {
            if let Some(kind) = tag.as_str().and_then(|t| t.strip_prefix("mineable/")) {
                add(&mut rules["mineable"][kind]);
            }
        }
    }
    let rules = &rules;
    let mut generated = String::new();
    for (constant, value) in [
        ("ICE_SUPPORT_NAMES", &fixture["ice_support_blocks"]),
        ("MINEABLE_PICKAXE", &rules["mineable"]["pickaxe"]),
        ("MINEABLE_AXE", &rules["mineable"]["axe"]),
        ("MINEABLE_SHOVEL", &rules["mineable"]["shovel"]),
        ("MINEABLE_HOE", &rules["mineable"]["hoe"]),
        ("SWORD_EFFICIENT", &rules["sword_efficient"]),
        ("SWORD_INSTANTLY_MINES", &rules["sword_instantly_mines"]),
        ("SHEARS_EXTREME", &rules["shears"]["extreme"]),
        ("SHEARS_MAJOR", &rules["shears"]["major"]),
        ("SHEARS_MINOR", &rules["shears"]["minor"]),
        ("TOOL_RULE_BLOCKS", &rules["all_blocks"]),
    ] {
        let names = list(value);
        assert!(names.iter().all(|n| !n.contains('\0')), "mining tag name contains NUL");
        let joined = names.join("\0");
        generated.push_str(&format!("const {constant}: &str = {joined:?};\n"));
    }
    fs::write(PathBuf::from(std::env::var("OUT_DIR").expect("build output")).join("mining_tags.rs"), generated)
        .expect("write static mining tags");
}

/// Generate the embedded resource catalogue from its authoritative manifest.
/// A missing resource fails every platform's build with its stable asset key.
fn embed_assets() {
    use std::{fs, path::PathBuf};
    println!("cargo:rerun-if-changed=assets/manifest.json");
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string("assets/manifest.json").expect("read assets/manifest.json"))
            .expect("parse asset manifest");
    let mut generated = String::from("pub static RESOURCES: &[EmbeddedResource] = &[\n");
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest directory"));
    let mut keys = std::collections::BTreeSet::new();
    for entry in manifest["resources"].as_array().expect("manifest resources array") {
        let key = entry["key"].as_str().expect("asset key");
        let path = entry["path"].as_str().expect("asset path");
        assert!(keys.insert(key), "duplicate asset key {key}");
        assert!(path.starts_with("assets/") && !path.split('/').any(|p| p == ".."), "asset {key}: invalid path {path}");
        assert!(entry["license"] == "MIT OR Apache-2.0", "asset {key}: review its license before inclusion");
        let full = root.join(path);
        assert!(full.is_file(), "asset {key}: missing resource {path}");
        println!("cargo:rerun-if-changed={path}");
        // A restored Cargo target directory can come from a different
        // checkout path. Resolve the root when rustc reads the catalogue.
        generated.push_str(&format!(
            "EmbeddedResource {{ key: {key:?}, bytes: include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/\", {path:?})) }},\n"
        ));
    }
    generated.push_str("];\n");
    fs::write(PathBuf::from(std::env::var("OUT_DIR").expect("build output")).join("assets.rs"), generated)
        .expect("write asset catalogue");
}

/// v0.18 Track 5: the recipe book's static table, from the Java recipe
/// shapes (`recipes.json`), book facts and unlock criteria
/// (`recipe_book.json`) and English item names (`registry_names.json`).
/// Item names stay Java IDs here; `crafting::book` resolves them once.
/// v1.9 Track 1 moved all three to 26.4 (52 new recipes; the book's
/// client-side UI facts stay in the 26.3 fixture, which this table never read).
fn embed_recipe_book() {
    use serde_json::Value;
    use std::collections::BTreeMap;
    use std::{fs, path::PathBuf};
    const RECIPES: &str = "tests/fixtures/java/26.4/recipes.json";
    const BOOK: &str = "tests/fixtures/java/26.4/recipe_book.json";
    const NAMES: &str = "tests/fixtures/java/26.4/registry_names.json";
    const EMPTY: u16 = u16::MAX;

    #[derive(Default)]
    struct Tables {
        names: Vec<String>,
        name_ids: BTreeMap<String, u16>,
        alts: Vec<Vec<u16>>,
        alt_ids: BTreeMap<Vec<u16>, u16>,
        str_pool: String,
        str_spans: BTreeMap<String, (u32, u16)>,
        u16_pool: Vec<u16>,
        u16_spans: BTreeMap<Vec<u16>, (u32, u16)>,
    }
    impl Tables {
        fn intern_str(&mut self, s: &str) -> (u32, u16) {
            if s.is_empty() {
                return (0, 0);
            }
            if let Some(&span) = self.str_spans.get(s) {
                return span;
            }
            let off = u32::try_from(self.str_pool.len()).expect("string pool fits u32");
            let len = u16::try_from(s.len()).expect("string fits u16");
            self.str_pool.push_str(s);
            let span = (off, len);
            self.str_spans.insert(s.to_string(), span);
            span
        }
        fn intern_u16s(&mut self, slice: &[u16]) -> (u32, u16) {
            if slice.is_empty() {
                return (0, 0);
            }
            if let Some(&span) = self.u16_spans.get(slice) {
                return span;
            }
            let off = u32::try_from(self.u16_pool.len()).expect("u16 pool fits u32");
            let len = u16::try_from(slice.len()).expect("u16 slice fits u16");
            self.u16_pool.extend_from_slice(slice);
            let span = (off, len);
            self.u16_spans.insert(slice.to_vec(), span);
            span
        }
        fn name(&mut self, id: &str) -> u16 {
            if let Some(&i) = self.name_ids.get(id) {
                return i;
            }
            let i = u16::try_from(self.names.len()).expect("name table fits u16");
            self.names.push(id.to_string());
            self.name_ids.insert(id.to_string(), i);
            i
        }
        /// One ingredient (an ID, a `#tag` or a list of IDs) as an `ALTS` index.
        fn ingredient(&mut self, value: &Value, tags: &Value) -> u16 {
            let list: Vec<String> = match value {
                Value::String(s) if s.starts_with('#') => expand(tags, &s[1..]),
                Value::String(s) => vec![s.clone()],
                Value::Array(list) => list.iter().map(|v| v.as_str().expect("ingredient id").to_string()).collect(),
                other => panic!("ingredient {other}"),
            };
            let ids: Vec<u16> = list.iter().map(|n| self.name(n)).collect();
            if let Some(&i) = self.alt_ids.get(&ids) {
                return i;
            }
            let i = u16::try_from(self.alts.len()).expect("alternative table fits u16");
            self.alts.push(ids.clone());
            self.alt_ids.insert(ids, i);
            i
        }
    }
    fn expand(tags: &Value, tag: &str) -> Vec<String> {
        tags[tag]
            .as_array()
            .unwrap_or_else(|| panic!("tag #{tag}"))
            .iter()
            .map(|v| v.as_str().expect("tag entry").to_string())
            .collect()
    }

    for path in [RECIPES, BOOK, NAMES] {
        println!("cargo:rerun-if-changed={path}");
    }
    let read = |path: &str| -> Value {
        serde_json::from_str(&fs::read_to_string(path).unwrap_or_else(|_| panic!("read {path}")))
            .unwrap_or_else(|_| panic!("parse {path}"))
    };
    let (recipes, book, registry) = (read(RECIPES), read(BOOK), read(NAMES));
    let english = registry["items"].as_object().expect("registry items");
    let (recipe_tags, book_tags) = (&recipes["item_tags"], &book["item_tags"]);
    let mut t = Tables::default();
    let mut rows = String::new();
    for (id, fact) in book["learnable"].as_object().expect("learnable recipes") {
        let kind = fact["type"].as_str().expect("recipe type");
        let recipe = &recipes["recipes"][kind][id];
        assert!(recipe.is_object(), "{id}: no {kind} shape in recipes.json");
        let mut ing = |key: &str| t.ingredient(&recipe[key], recipe_tags);
        let (variant, width, height, slots): (&str, usize, usize, Vec<u16>) = match kind {
            "crafting_shaped" => {
                let pattern: Vec<&str> =
                    recipe["pattern"].as_array().unwrap().iter().map(|r| r.as_str().unwrap()).collect();
                let mut slots = Vec::new();
                for c in pattern.iter().flat_map(|row| row.chars()) {
                    slots.push(if c == ' ' { EMPTY } else { t.ingredient(&recipe["key"][c.to_string()], recipe_tags) });
                }
                ("Shaped", pattern[0].len(), pattern.len(), slots)
            }
            "crafting_shapeless" => {
                let mut slots = Vec::new();
                for v in recipe["ingredients"].as_array().unwrap() {
                    slots.push(t.ingredient(v, recipe_tags));
                }
                ("Shapeless", 0, 0, slots)
            }
            "crafting_transmute" => ("Transmute", 0, 0, vec![ing("input"), ing("material")]),
            "crafting_dye" => ("Dye", 0, 0, vec![ing("target"), ing("dye")]),
            "crafting_imbue" => {
                let (m, s) = (ing("material"), ing("source"));
                ("Shaped", 3, 3, vec![m, m, m, m, s, m, m, m, m])
            }
            "smelting" => ("Smelting", 0, 0, vec![ing("ingredient")]),
            "blasting" => ("Blasting", 0, 0, vec![ing("ingredient")]),
            "smoking" => ("Smoking", 0, 0, vec![ing("ingredient")]),
            "campfire_cooking" => ("Campfire", 0, 0, vec![ing("ingredient")]),
            "stonecutting" => ("Stonecutting", 0, 0, vec![ing("ingredient")]),
            "smithing_transform" | "smithing_trim" => {
                ("Smithing", 0, 0, vec![ing("template"), ing("base"), ing("addition")])
            }
            other => panic!("{id}: unexpected learnable type {other}"),
        };
        // An emptied transmute result keeps its input; a trim keeps the armor.
        let result = match recipe["result"].as_str() {
            Some(r) => t.name(r),
            None => t.alts[slots[usize::from(kind == "smithing_trim")] as usize][0],
        };
        let count = recipe.get("count").and_then(Value::as_u64).unwrap_or(1);
        let category: String =
            fact["category"].as_str().expect("category").split('_').map(|w| w[..1].to_uppercase() + &w[1..]).collect();
        let group_span = match fact.get("group").and_then(Value::as_str) {
            Some(g) => t.intern_str(g),
            None => (0, 0),
        };
        let notify = fact.get("notify").and_then(Value::as_bool).unwrap_or(true);
        let unlock = &book["unlocks"][id];
        let mut items: Vec<u16> = Vec::new();
        for item in unlock["items"].as_array().into_iter().flatten() {
            let item = item.as_str().unwrap();
            let expanded = match item.strip_prefix('#') {
                Some(tag) => expand(book_tags, tag),
                None => vec![item.to_string()],
            };
            for i in expanded {
                let i = t.name(&i);
                if !items.contains(&i) {
                    items.push(i);
                }
            }
        }
        let enter: Vec<&str> =
            unlock["enter_blocks"].as_array().into_iter().flatten().map(|b| b.as_str().unwrap()).collect();
        assert!(enter.iter().all(|b| *b == "water"), "{id}: enter_block other than water");
        let id_span = t.intern_str(id);
        let advancement_span = t.intern_str(unlock["advancement"].as_str().unwrap_or(""));
        let slots_span = t.intern_u16s(&slots);
        let unlock_span = t.intern_u16s(&items);
        rows.push_str(&format!(
            "PackedRaw {{ id: {id_span:?}, kind: Kind::{variant}, category: Category::{category}, \
             group: {group_span:?}, notify: {notify}, width: {width}, height: {height}, \
             slots: {slots_span:?}, result: {result}, count: {count}, unlock_items: {unlock_span:?}, \
             unlock_tick: {}, unlock_occupied_min: {}, unlock_enter_water: {}, \
             advancement: {advancement_span:?} }},\n",
            unlock["tick"] == true,
            unlock["occupied_min"].as_u64().unwrap_or(0),
            !enter.is_empty(),
        ));
    }
    let name_spans: Vec<(u32, u16, u32, u16)> = t
        .names
        .clone()
        .iter()
        .map(|n| {
            let display = english.get(n).and_then(Value::as_str).unwrap_or("");
            let (id_off, id_len) = t.intern_str(n);
            let (en_off, en_len) = t.intern_str(display);
            (id_off, id_len, en_off, en_len)
        })
        .collect();
    let alt_spans: Vec<(u32, u16)> = t.alts.clone().iter().map(|a| t.intern_u16s(a)).collect();
    let special_joined: String = book["special"]
        .as_array()
        .expect("special recipes")
        .iter()
        .map(|s| {
            let s = s.as_str().unwrap();
            assert!(!s.contains('\0'), "special recipe name contains NUL");
            s
        })
        .collect::<Vec<_>>()
        .join("\0");
    let mut generated = String::new();
    generated.push_str(&format!("pub(super) const STR_POOL: &str = {:?};\n", t.str_pool));
    generated.push_str(&format!("pub(super) static U16_POOL: &[u16] = &{:?};\n", t.u16_pool));
    generated.push_str("/// Java item IDs and English names as spans into `STR_POOL`.\npub(super) static NAMES: &[(u32, u16, u32, u16)] = &[\n");
    for span in &name_spans {
        generated.push_str(&format!("{span:?},\n"));
    }
    generated.push_str(
        "];\n/// Ingredient alternatives as spans into `U16_POOL`.\npub(super) static ALTS: &[(u32, u16)] = &[\n",
    );
    for span in &alt_spans {
        generated.push_str(&format!("{span:?},\n"));
    }
    generated
        .push_str("];\n/// Every learnable Java 26.4 recipe, by ID.\npub(super) static LEARNABLE: &[PackedRaw] = &[\n");
    generated.push_str(&rows);
    generated.push_str(&format!("];\n/// The special (never learnable) recipes, NUL-separated.\npub(super) const SPECIAL: &str = {special_joined:?};\n"));
    fs::write(PathBuf::from(std::env::var("OUT_DIR").expect("build output")).join("recipe_book.rs"), generated)
        .expect("write recipe book table");
}

/// v1.13 Track 8: the learnable recipes that name an item tag, or are learned
/// by holding one, as `[id, [ingredient tags], [unlock tags], recipe]`, with
/// each recipe written as a data pack's file (null without an ingredient
/// tag). `datapack::recipes::tagged` reads it only when a pack changed a tag.
fn embed_tagged_recipes() {
    use serde_json::{Map, Value, json};
    use std::{collections::BTreeSet, fs, path::PathBuf};
    let read = |path: &str| -> Value {
        serde_json::from_str(&fs::read_to_string(path).unwrap_or_else(|_| panic!("read {path}")))
            .unwrap_or_else(|_| panic!("parse {path}"))
    };
    // The fixtures `embed_recipe_book` watches.
    let recipes = read("tests/fixtures/java/26.4/recipes.json");
    let book = read("tests/fixtures/java/26.4/recipe_book.json");
    fn tags(value: &Value, out: &mut BTreeSet<String>) {
        match value {
            Value::String(s) => out.extend(s.strip_prefix('#').map(String::from)),
            Value::Array(list) => list.iter().for_each(|v| tags(v, out)),
            Value::Object(map) => map.values().for_each(|v| tags(v, out)),
            _ => {}
        }
    }
    let mut rows = Vec::new();
    for (id, fact) in book["learnable"].as_object().expect("learnable recipes") {
        let kind = fact["type"].as_str().expect("recipe type");
        let shape = recipes["recipes"][kind][id].as_object().unwrap_or_else(|| panic!("{id}: no {kind} shape"));
        let (mut named, mut unlock) = (BTreeSet::new(), BTreeSet::new());
        // A pattern's rows are letters, `#` among them; an armor trim's names no item.
        for (key, value) in shape.iter().filter(|(key, _)| *key != "pattern") {
            assert!(key != "result" || !value.to_string().contains('#'), "{id}: a tag as the result");
            tags(value, &mut named);
        }
        tags(&book["unlocks"][id]["items"], &mut unlock);
        if named.is_empty() && unlock.is_empty() {
            continue;
        }
        let mut file = Map::new();
        for (key, value) in shape {
            if !matches!(key.as_str(), "result" | "count" | "components") {
                file.insert(key.clone(), value.clone());
            }
        }
        file.insert("type".into(), json!(kind));
        // `crafting_misc` is `misc` in the file; the smithing table, the
        // stonecutter and the campfire have one category and need none.
        let category = match fact["category"].as_str().expect("category") {
            "crafting_building_blocks" => Some("building"),
            "crafting_redstone" => Some("redstone"),
            "crafting_equipment" => Some("equipment"),
            "crafting_misc" | "furnace_misc" | "blast_furnace_misc" => Some("misc"),
            "furnace_blocks" | "blast_furnace_blocks" => Some("blocks"),
            "furnace_food" | "smoker_food" => Some("food"),
            _ => None,
        };
        if let Some(category) = category {
            file.insert("category".into(), json!(category));
        }
        if let Some(group) = fact.get("group") {
            file.insert("group".into(), group.clone());
        }
        if let Some(notify) = fact.get("notify") {
            file.insert("show_notification".into(), notify.clone());
        }
        if kind != "smithing_trim" {
            let mut result = Map::new();
            for (from, to) in [("result", "id"), ("count", "count"), ("components", "components")] {
                if let Some(value) = shape.get(from).filter(|v| !v.is_null()) {
                    result.insert(to.into(), value.clone());
                }
            }
            file.insert("result".into(), Value::Object(result));
        }
        let file = if named.is_empty() { Value::Null } else { Value::Object(file) };
        rows.push(json!([id, named, unlock, file]));
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("build output")).join("tagged_recipes.min.json");
    fs::write(out, Value::Array(rows).to_string()).expect("write tagged recipes");
}

/// Strip indentation and whitespace from JSON fixtures embedded into the binary.
fn embed_minified_json() {
    use std::{fs, path::PathBuf};
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("build output"));
    for (src, dst) in [
        ("tests/fixtures/java/26.4/creative_tabs.json", "creative_tabs.min.json"),
        ("tests/fixtures/java/26.3/sounds.json", "sounds.min.json"),
        // v1.9 Track 3: the sound events Java 26.4 adds, merged over 26.3's.
        ("tests/fixtures/java/26.4/sound_events.json", "sound_events.min.json"),
        ("tests/fixtures/java/26.4/ice_sounds.json", "ice_sounds.min.json"),
        ("tests/fixtures/java/26.4/registry_names.json", "registry_names.min.json"),
        ("tests/fixtures/java/26.4/item_components.json", "item_components.min.json"),
        ("tests/fixtures/java/26.3/lightning_weather.json", "lightning_weather.min.json"),
        ("tests/fixtures/java/26.3/advancements.json", "advancements.min.json"),
        ("tests/fixtures/java/26.4/advancements.json", "advancements_26_4.min.json"),
        ("tests/fixtures/java/26.4/packs_commands.json", "packs_commands.min.json"),
        // v1.13 Track 14: every block's properties, for `commands::blocks`.
        ("tests/fixtures/java/26.4.1/block_states.json", "block_states.min.json"),
    ] {
        println!("cargo:rerun-if-changed={src}");
        let parsed: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(src).unwrap_or_else(|_| panic!("read {src}")))
                .unwrap_or_else(|_| panic!("parse {src}"));
        let compact = serde_json::to_string(&parsed).unwrap_or_else(|_| panic!("minify {src}"));
        fs::write(out_dir.join(dst), compact).unwrap_or_else(|_| panic!("write {dst}"));
    }
}
