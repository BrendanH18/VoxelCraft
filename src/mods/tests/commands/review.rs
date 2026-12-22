//! What the review of the merged v1.13 branch found (2026-12-22).

use super::*;
use crate::nbt::{Compound, Tag};

/// What `nbt` components show counts only for a mod. A storage counts once
/// each time it is read, as in v1.12: counting it again as it is shown would
/// halve what players' and packs' texts can do.
#[test]
fn a_long_text_of_nbt_still_shows_without_mods() {
    let mut s = Scene::new();
    let list = Tag::List(vec![Tag::Int(0); 60_000]);
    let data: Compound = [("l".to_string(), list)].into_iter().collect();
    s.storage.set("t:big", data);
    let part = r#"{"nbt":"l","storage":"t:big"}"#;
    for count in [2, 50] {
        let line = format!("/tellraw @s [\"\",{}]", vec![part; count].join(","));
        let reply = s.run(&Mods::default(), 0, OPS, &line);
        assert!(reply.errors.is_empty(), "{count} components: {:?}", reply.errors);
    }
}
