//! BannerBlockEntity and SkullBlockEntity keep different name keys.
//! The block state owns the mount, rotation, power and banner colour.

use glam::IVec3;

use super::BlockEntityNbt;
use crate::commands::stack_nbt::{banner_layer, banner_layer_tag, json_tag, tag_json};
use crate::inventory::StackName;
use crate::inventory::components::{BannerPatterns, MAX_FIELD, Payload, dye_from_id, dye_id};
use crate::inventory::extra::Extra;
use crate::nbt::{Compound, Tag};
use crate::world::{World, colour_blocks::banner, kept::Kept, skulls, workstations::BannerEntity};

fn name(data: &Compound, field: &str) -> StackName {
    data.get(field).and_then(crate::text::from_tag).and_then(|t| StackName::styled(&t)).unwrap_or_default()
}

/// Raid.getBannerComponentPatch, aside from the layers saved by the
/// banner itself. These three components share one flag on an item.
fn ominous_patch() -> Compound {
    let mut patch = Compound::new();
    patch.put("minecraft:item_name", json_tag(&serde_json::json!({"translate":"block.minecraft.ominous_banner"})));
    patch.put("minecraft:rarity", Tag::string("uncommon"));
    patch.put(
        "minecraft:tooltip_display",
        json_tag(&serde_json::json!({"hidden_components":["minecraft:banner_patterns"]})),
    );
    patch
}

pub(super) struct Banners;

impl BlockEntityNbt for Banners {
    fn id(&self, world: &World, p: IVec3) -> Option<&'static str> {
        banner::decode(world.get_block(p)?.0)?;
        Some("minecraft:banner")
    }

    fn save(&self, world: &World, p: IVec3) -> Compound {
        let mut out = Compound::new();
        let Some(banner) = world.banner_entity(p) else { return out };
        if let Some(name) = banner.name.text() {
            out.put("CustomName", crate::text::to_tag(&name));
        }
        let Some(Payload::Banner(b)) = banner.patterns.map(|p| p.get()) else { return out };
        if !b.layers.is_empty() {
            out.put("patterns", Tag::List(b.layers.iter().map(banner_layer_tag).collect()));
        }
        let mut components = if b.ominous { ominous_patch() } else { Compound::new() };
        if let Some(base) = b.base {
            components.put("minecraft:base_color", Tag::String(dye_id(base)));
        }
        if !components.is_empty() {
            out.put("components", Tag::Compound(components));
        }
        out
    }

    fn load(&self, world: &mut World, p: IVec3, data: &Compound) {
        let layers = data.list("patterns").unwrap_or_default().iter().filter_map(banner_layer).collect();
        let components = data.compound("components");
        let base = components.and_then(|c| c.string("minecraft:base_color")).and_then(dye_from_id);
        let ominous = components.is_some_and(|c| ominous_patch().iter().all(|(key, value)| c.get(key) == Some(value)));
        let patterns = Payload::Banner(BannerPatterns { base, layers, ominous }).intern_with_limit(MAX_FIELD);
        world.load_banner(p, BannerEntity { patterns, name: name(data, "CustomName") });
    }
}

pub(super) struct Heads;

impl BlockEntityNbt for Heads {
    fn id(&self, world: &World, p: IVec3) -> Option<&'static str> {
        skulls::owns(world.get_block(p)?.0).then_some("minecraft:skull")
    }

    fn save(&self, world: &World, p: IVec3) -> Compound {
        let mut out = Compound::new();
        let kept = world.kept(p);
        if let Some(name) = kept.name.text() {
            out.put("custom_name", crate::text::to_tag(&name));
        }
        if let Some(extra) = kept.extra {
            if let Some(profile) = &extra.profile {
                let mut owner = Compound::new();
                owner.put("name", Tag::string(&profile.name));
                out.put("profile", Tag::Compound(owner));
            }
            if let Some(sound) = &extra.note_block_sound {
                out.put("note_block_sound", Tag::string(sound));
            }
        }
        out
    }

    fn load(&self, world: &mut World, p: IVec3, data: &Compound) {
        let mut extra = Extra::default();
        for field in ["profile", "note_block_sound"] {
            if let Some(value) = data.get(field) {
                let _ = extra.set_json(field, &tag_json(value));
            }
        }
        world.store_kept(p, Kept { name: name(data, "custom_name"), extra: extra.intern() });
    }
}
