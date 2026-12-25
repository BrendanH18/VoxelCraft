//! v1.14 Track 13: what a water mob keeps about its looks: a salmon's size,
//! a tropical fish's pattern and colours, and how long a glow squid stays
//! dark. How each is picked when it spawns, saved, put in a bucket and told
//! to LAN guests.
//!
//! Mobs saved, and buckets filled, before this track carry none of it. They
//! keep their old number and write nothing new, so an old world saves as it
//! did.

use serde_json::{Value, json};

use super::State;
use crate::color::DyeColor;
use crate::content::fish_variant::{AXOLOTL_VARIANTS, Pattern, SalmonSize, Tropical};
use crate::entity::{Mob, MobKind, Rng};
use crate::inventory::{Stack, extra::Extra};
use crate::item::Item;
use crate::nbt::{Compound, Tag};

/// `GlowSquid.hurtServer`: `setDarkTicks(100)`.
pub(in crate::entity) const DARK_TICKS: u8 = 100;

/// A pre-1.15 bucket's `entity_data`: bit 0 says a mob was scooped up, bits 1 to 8
/// are its old variant number and 9 to 23 its health in hundredths. With
/// [`NEW`] the variant bits are a salmon's size, or a tropical fish's
/// [`Tropical::code`] whose top four bits follow the health. An axolotl's
/// bits from [`HIGH`] on are its age ([`AGE_STEP`]), and then [`LOCKED`].
const HIGH: u32 = 24;
const NEW: u32 = 1 << 28;
/// A golden dandelion keeps this axolotl from growing up (`AgeLocked`).
const LOCKED: u32 = 1 << 31;
/// A baby axolotl's age in a bucket goes in seven bits, in steps of ten
/// seconds: 24000 ticks are 120.
const AGE_STEP: i32 = 200;

impl State {
    /// `Salmon.getVariant`.
    pub fn salmon_size(&self) -> SalmonSize {
        self.salmon.unwrap_or_default()
    }

    /// `TropicalFish.getPackedVariant`.
    pub fn tropical_fish(&self) -> Tropical {
        self.tropical.unwrap_or_else(|| Tropical::from_old(self.variant))
    }
}

/// `Salmon.finalizeSpawn` and `TropicalFish.finalizeSpawn`. The rolls come
/// from a copy of the shared stream, which stays where it was for the mobs
/// after this one.
pub(super) fn on_spawn(m: &mut Mob, rng: &Rng) {
    let kind = m.kind;
    let Some(a) = &mut m.aquatic else { return };
    let mut own = Rng::new(rng.clone().next_u64() ^ 0xF15C_01DB);
    match kind {
        MobKind::Salmon => a.salmon = Some(SalmonSize::weighted(own.next_int(SalmonSize::TOTAL))),
        MobKind::TropicalFish => {
            let dye = |own: &mut Rng| DyeColor::ALL[own.next_int(16) as usize];
            a.tropical = Some(if own.next_f32() < 0.9 {
                Tropical::COMMON[own.next_int(Tropical::COMMON.len() as u32) as usize]
            } else {
                Tropical {
                    pattern: Pattern::ALL[own.next_int(Pattern::ALL.len() as u32) as usize],
                    base: dye(&mut own),
                    pattern_color: dye(&mut own),
                }
            });
        }
        _ => {}
    }
}

/// Puts back the looks a new mob has before `finalizeSpawn` rolls them, for
/// the spawns that leave it out (`/summon` with NBT): a medium salmon, a
/// white kob, a lucy, a temperate frog.
pub(crate) fn undo_roll(m: &mut Mob) {
    if m.kind == MobKind::Frog
        && let Some(frog) = &mut m.frog
    {
        frog.set_climate(0);
    }
    let Some(a) = &mut m.aquatic else { return };
    match m.kind {
        MobKind::Salmon => a.salmon = Some(SalmonSize::default()),
        MobKind::TropicalFish => a.tropical = Some(Tropical::default()),
        MobKind::Axolotl => a.variant = 0,
        _ => {}
    }
}

/// `Axolotl.AxolotlGroupData`: two of the common colours for a natural
/// group, each member one of them.
pub(in crate::entity) fn join_axolotls(m: &mut Mob, group: &mut Option<[u8; 2]>, rng: &mut Rng) {
    if m.kind != MobKind::Axolotl {
        return;
    }
    let Some(a) = &mut m.aquatic else { return };
    let colours = *group.get_or_insert_with(|| [a.variant, rng.next_int(4) as u8]);
    a.variant = colours[rng.next_int(2) as usize];
}

/// `TropicalFishGroupData`: a natural group takes the first common fish's
/// variety. Returns `true` for a fish of a variety of its own, which ends
/// its group (`isSchool`, `isMaxGroupSizeReached`).
pub(in crate::entity) fn join_school(m: &mut Mob, group: &mut Option<Tropical>) -> bool {
    let Some(a) = m.aquatic.as_mut().filter(|_| m.kind == MobKind::TropicalFish) else { return false };
    match (*group, a.tropical) {
        (Some(shared), _) => a.tropical = Some(shared),
        (None, Some(own)) if Tropical::COMMON.contains(&own) => *group = Some(own),
        _ => return true,
    }
    false
}

// --------------------------------------------------------------- saves

/// Adds a saved mob's keys, by name as Java's are (`type`, `Variant`,
/// `DarkTicksRemaining`); older builds ignore them.
pub(in crate::entity) fn save(m: &Mob, v: &mut Value) {
    let Some(a) = &m.aquatic else { return };
    if a.from_bucket {
        v["from_bucket"] = json!(true);
    }
    if let Some(ticks) = a.hunting_cooldown {
        v["hunting_cooldown"] = json!(ticks);
    }
    match m.kind {
        MobKind::Salmon => {
            if let Some(size) = a.salmon {
                v["salmon_size"] = json!(size.name());
            }
        }
        MobKind::TropicalFish => {
            if let Some(t) = a.tropical {
                v["tropical_fish"] = json!({
                    "pattern": t.pattern.name(),
                    "base_color": dye_id(t.base),
                    "pattern_color": dye_id(t.pattern_color),
                });
            }
        }
        MobKind::GlowSquid if a.dark > 0 => v["dark_ticks"] = json!(a.dark),
        _ => {}
    }
}

pub(in crate::entity) fn load(kind: MobKind, a: &mut State, v: &Value) {
    a.from_bucket = v["from_bucket"] == true && super::bucket_item(kind).is_some();
    match kind {
        MobKind::Axolotl => a.hunting_cooldown = v["hunting_cooldown"].as_i64(),
        MobKind::Salmon => a.salmon = v["salmon_size"].as_str().and_then(SalmonSize::from_name),
        MobKind::TropicalFish => {
            let t = &v["tropical_fish"];
            a.tropical = t.is_object().then(|| Tropical {
                pattern: t["pattern"].as_str().and_then(Pattern::from_name).unwrap_or_default(),
                base: dye_from_id(&t["base_color"]).unwrap_or_default(),
                pattern_color: dye_from_id(&t["pattern_color"]).unwrap_or_default(),
            });
        }
        MobKind::GlowSquid => a.dark = v["dark_ticks"].as_u64().unwrap_or(0).min(u64::from(DARK_TICKS)) as u8,
        _ => {}
    }
}

/// `DyeColor.getName`.
fn dye_id(c: DyeColor) -> String {
    c.adjective().replace(' ', "_")
}

fn dye_from_id(v: &Value) -> Option<DyeColor> {
    let name = v.as_str()?;
    DyeColor::ALL.into_iter().find(|c| dye_id(*c) == name)
}

// ------------------------------------------------------- commands, captures

/// `FrogVariants`' names by the frog's number.
const FROGS: [&str; 3] = ["temperate", "cold", "warm"];

fn frog_climate(name: &str) -> Option<u8> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    FROGS.iter().position(|v| *v == name).map(|v| v as u8)
}

/// Java's saved keys for a water mob's looks (`addAdditionalSaveData`), as
/// `/data` shows them and `/summon` takes them.
pub(crate) fn nbt(m: &Mob, out: &mut Compound) {
    if super::bucket_item(m.kind).is_some() {
        out.put("FromBucket", Tag::bool(m.came_from_bucket()));
    }
    if m.kind == MobKind::Tadpole
        && let Some(t) = &m.frog
    {
        out.put("Age", Tag::Int(t.age));
        out.put("AgeLocked", Tag::bool(t.age_locked));
        return;
    }
    if m.kind == MobKind::Turtle {
        out.put("has_egg", Tag::bool(m.has_egg()));
    }
    // `VariantUtils.writeVariant`.
    if let Some(frog) = &m.frog {
        out.put("variant", Tag::string(format!("minecraft:{}", FROGS[usize::from(frog.variant.min(2))])));
    }
    let Some(a) = &m.aquatic else { return };
    match m.kind {
        MobKind::Salmon => out.put("type", Tag::string(a.salmon_size().name())),
        MobKind::TropicalFish => out.put("Variant", Tag::Int(a.tropical_fish().packed())),
        MobKind::Axolotl => out.put("Variant", Tag::Int(i32::from(a.variant))),
        MobKind::Pufferfish => out.put("PuffState", Tag::Int(i32::from(a.puff))),
        MobKind::GlowSquid => out.put("DarkTicksRemaining", Tag::Int(i32::from(a.dark))),
        _ => None,
    };
}

/// Takes [`nbt`]'s keys that differ between `old` and `new`
/// (`readAdditionalSaveData`, a missing key its default).
pub(crate) fn apply_nbt(m: &mut Mob, old: &Compound, new: &Compound) {
    let changed = |key: &str| old.get(key) != new.get(key);
    let number = |key: &str, most: i32| new.int(key).unwrap_or(0).clamp(0, most) as u8;
    if m.kind == MobKind::Tadpole
        && let Some(t) = &mut m.frog
    {
        if changed("Age") {
            t.age = new.int("Age").unwrap_or(0).min(crate::entity::frog::GROW_TICKS);
        }
        if changed("AgeLocked") {
            t.age_locked = new.boolean("AgeLocked").unwrap_or(false);
        }
        return;
    }
    if m.kind == MobKind::Turtle && changed("has_egg") {
        let laying = m.laying_egg();
        m.show_eggs(new.boolean("has_egg").unwrap_or(false), laying);
    }
    if let Some(frog) = m.frog.as_mut().filter(|_| changed("variant"))
        && let Some(v) = new.string("variant").and_then(frog_climate)
    {
        // (A name Java has no frog for leaves it as it was.)
        frog.set_climate(v);
    }
    let kind = m.kind;
    let Some(a) = &mut m.aquatic else { return };
    if super::bucket_item(kind).is_some() && changed("FromBucket") {
        a.from_bucket = new.boolean("FromBucket").unwrap_or(false);
    }
    match kind {
        MobKind::Salmon if changed("type") => {
            a.salmon = Some(new.string("type").and_then(SalmonSize::from_name).unwrap_or_default());
        }
        MobKind::TropicalFish if changed("Variant") => {
            a.tropical = Some(new.int("Variant").map_or_else(Tropical::default, Tropical::from_packed));
        }
        // `Axolotl.Variant.LEGACY_CODEC`: an id past the last is the first.
        MobKind::Axolotl if changed("Variant") => {
            a.variant = new.int("Variant").filter(|v| (0..5).contains(v)).unwrap_or(0) as u8;
        }
        MobKind::Pufferfish if changed("PuffState") => a.puff = number("PuffState", 2),
        MobKind::GlowSquid if changed("DarkTicksRemaining") => a.dark = number("DarkTicksRemaining", 255),
        _ => {}
    }
}

/// Dresses a water mob for a capture (`--spawn kind,x,y,z,look`): a
/// salmon's size, a tropical fish's `pattern:body:pattern colour`, an
/// axolotl's colour or `dead`, a `puffed` or `half` pufferfish, a `dark`
/// glow squid, a turtle with an `egg`, a frog's climate. Whether `look` is one of `m`'s.
pub fn dress(m: &mut Mob, look: &str) -> bool {
    if m.kind == MobKind::Turtle && look == "egg" {
        m.show_eggs(true, false);
        return true;
    }
    if let Some(frog) = &mut m.frog
        && let Some(v) = frog_climate(look)
    {
        frog.set_climate(v);
        return true;
    }
    let kind = m.kind;
    let Some(a) = &mut m.aquatic else { return false };
    match (kind, look) {
        (MobKind::Salmon, size) => match SalmonSize::from_name(size) {
            Some(size) => a.salmon = Some(size),
            None => return false,
        },
        (MobKind::TropicalFish, fish) => {
            let mut words = fish.split(':');
            let dye = |of: Option<&str>| of.map_or(Some(DyeColor::White), |w| dye_from_id(&json!(w)));
            let (Some(pattern), Some(base), Some(pattern_color)) =
                (words.next().and_then(Pattern::from_name), dye(words.next()), dye(words.next()))
            else {
                return false;
            };
            a.tropical = Some(Tropical { pattern, base, pattern_color });
        }
        (MobKind::Axolotl, "dead") => a.play_dead = 60.0,
        (MobKind::Axolotl, colour) => match AXOLOTL_VARIANTS.iter().position(|n| *n == colour) {
            Some(v) => a.variant = v as u8,
            None => return false,
        },
        // (With its deflating put off.)
        (MobKind::Pufferfish, "half") => (a.puff, a.deflate) = (1, -20_000),
        (MobKind::Pufferfish, "puffed") => (a.puff, a.deflate) = (2, -20_000),
        (MobKind::GlowSquid, "dark") => a.dark = DARK_TICKS,
        _ => return false,
    }
    true
}

// ----------------------------------------------------------------- LAN

/// Adds what guests draw to the `aquatic` part of the look, which comes once
/// a second.
pub(in crate::entity) fn write_look(m: &Mob, w: &mut Value) {
    let Some(a) = &m.aquatic else { return };
    match m.kind {
        MobKind::Salmon => w["size"] = json!(a.salmon_size() as u8),
        MobKind::TropicalFish => w["fish"] = json!(a.tropical_fish().code()),
        _ => {}
    }
}

/// Adds what a water mob is doing to its row, which comes with every
/// snapshot: a frog's tongue is out for half a second, and a glow squid
/// goes dark as it's hit. Nothing is written for a mob at rest.
pub(in crate::entity) fn write_pose(m: &Mob, row: &mut Value) {
    if let Some(frog) = m.frog.as_ref().filter(|f| f.pose > 0) {
        row["pose"] = json!(frog.pose);
    }
    let Some(a) = &m.aquatic else { return };
    match m.kind {
        MobKind::Pufferfish if a.puff > 0 => row["puff"] = json!(a.puff),
        MobKind::GlowSquid if a.dark > 0 => row["dark"] = json!(a.dark),
        MobKind::Axolotl if a.play_dead > 0.0 => row["dead"] = json!(true),
        _ => {}
    }
}

/// Reads [`write_pose`]'s keys; a missing one means it has ended.
pub(in crate::entity) fn apply_pose(m: &mut Mob, row: &Value) {
    let within = |key: &str, most: u8| row[key].as_u64().unwrap_or(0).min(u64::from(most)) as u8;
    if let Some(frog) = &mut m.frog {
        frog.pose = within("pose", 4);
    }
    let Some(a) = &mut m.aquatic else { return };
    match m.kind {
        MobKind::Pufferfish => a.puff = within("puff", 2),
        MobKind::GlowSquid => a.dark = within("dark", DARK_TICKS),
        // Its ten seconds aren't counted down on a guest.
        MobKind::Axolotl => a.play_dead = if row["dead"] == true { 1.0 } else { 0.0 },
        _ => {}
    }
}

/// What a turtle shows of the eggs it carries (`HAS_EGG`, `LAYING_EGG`),
/// in a look row's own key.
pub(in crate::entity) fn write_turtle_look(m: &Mob, row: &mut Value) {
    if m.kind == MobKind::Turtle && (m.has_egg() || m.laying_egg()) {
        row["eggs"] = json!([m.has_egg(), m.laying_egg()]);
    }
}

pub(in crate::entity) fn apply_turtle_look(m: &mut Mob, row: &Value) {
    if m.kind == MobKind::Turtle {
        m.show_eggs(row["eggs"][0] == true, row["eggs"][1] == true);
    }
}

/// Reads [`write_look`]'s keys, each kept within what its mob can be.
pub(in crate::entity) fn apply_look(m: &mut Mob, w: &Value) {
    let kind = m.kind;
    let Some(a) = &mut m.aquatic else { return };
    match kind {
        MobKind::Salmon => a.salmon = w["size"].as_u64().and_then(|n| SalmonSize::ALL.get(n as usize).copied()),
        MobKind::TropicalFish => {
            a.tropical = w["fish"].as_u64().and_then(|n| u16::try_from(n).ok()).and_then(Tropical::from_code);
        }
        _ => {}
    }
}

// ------------------------------------------------------------- buckets

/// Java stores the looks separately from the mob's health, age and flags.
pub(in crate::entity) fn save_bucket_look(m: &Mob, extra: &mut Extra) {
    let Some(a) = &m.aquatic else { return };
    match m.kind {
        MobKind::Axolotl => extra.axolotl_variant = Some(axolotl_id(a.variant)),
        MobKind::Salmon => extra.salmon_size = Some(a.salmon_size()),
        MobKind::TropicalFish => put_fish(extra, a.tropical_fish()),
        _ => {}
    }
}

/// `Axolotl.Variant.LEGACY_CODEC` falls back to lucy for an unknown id.
fn axolotl_id(id: u8) -> u8 {
    if usize::from(id) < AXOLOTL_VARIANTS.len() { id } else { 0 }
}

fn put_fish(extra: &mut Extra, fish: Tropical) {
    extra.tropical_fish_pattern.get_or_insert(fish.pattern);
    extra.tropical_fish_base_color.get_or_insert(fish.base);
    extra.tropical_fish_pattern_color.get_or_insert(fish.pattern_color);
}

/// Early 1.15 stacks have both a packed copy and typed bucket data. Keep
/// only the appearance missing from the components before a command can
/// remove either copy.
pub(in crate::entity) fn unpack_bucket_look(item: Item, data: u32, extra: &mut Extra) {
    let low = (data >> 1 & 0xFF) as u8;
    match item {
        Item::AXOLOTL_BUCKET => {
            extra.axolotl_variant.get_or_insert(axolotl_id(low));
        }
        Item::SALMON_BUCKET => {
            extra.salmon_size.get_or_insert(bucket_salmon(data).unwrap_or_default());
        }
        Item::TROPICAL_FISH_BUCKET => put_fish(extra, bucket_fish(data).unwrap_or_else(|| Tropical::from_old(low))),
        _ => {}
    }
}

/// `applyImplicitComponents` overrides just the named parts of the look.
pub(in crate::entity) fn load_bucket_look(m: &mut Mob, extra: &Extra) {
    let Some(a) = &mut m.aquatic else { return };
    match m.kind {
        MobKind::Axolotl => a.variant = extra.axolotl_variant.unwrap_or(a.variant),
        MobKind::Salmon => a.salmon = extra.salmon_size.or(a.salmon),
        MobKind::TropicalFish
            if extra.tropical_fish_pattern.is_some()
                || extra.tropical_fish_base_color.is_some()
                || extra.tropical_fish_pattern_color.is_some() =>
        {
            let fish = a.tropical_fish();
            a.tropical = Some(Tropical {
                pattern: extra.tropical_fish_pattern.unwrap_or(fish.pattern),
                base: extra.tropical_fish_base_color.unwrap_or(fish.base),
                pattern_color: extra.tropical_fish_pattern_color.unwrap_or(fish.pattern_color),
            });
        }
        _ => {}
    }
}

/// Produce pre-1.15 fixtures for the compatibility tests.
#[cfg(test)]
fn to_bucket(m: &Mob) -> u32 {
    let Some(a) = &m.aquatic else { return 1 };
    let health = ((m.health.clamp(0.0, 255.0) * 100.0).round() as u32) << 9;
    let variant = match (m.kind, a.salmon, a.tropical) {
        (MobKind::Salmon, Some(size), _) => NEW | (size as u32) << 1,
        (MobKind::TropicalFish, _, Some(t)) => {
            let code = u32::from(t.code());
            NEW | (code & 0xFF) << 1 | (code >> 8) << HIGH
        }
        (MobKind::Axolotl, ..) => {
            let age = if m.is_baby() { m.age.unsigned_abs().div_ceil(AGE_STEP as u32).clamp(1, 120) } else { 0 };
            u32::from(a.variant) << 1 | age << HIGH | if m.age_locked { LOCKED } else { 0 }
        }
        _ => u32::from(a.variant) << 1,
    };
    1 | variant | health
}

/// Gives a mob let out of a bucket what the old format kept. A bucket that
/// never held one (creative's) leaves it as it spawned, but for an axolotl:
/// `Axolotl.finalizeSpawn` rolls no colour for a bucket's.
pub(super) fn from_bucket(m: &mut Mob, data: u32) {
    if data & 1 == 0 {
        if m.kind == MobKind::Axolotl {
            undo_roll(m);
        }
        return;
    }
    let kind = m.kind;
    m.health = (((data >> 9) & 0x7FFF) as f32 / 100.0).clamp(0.01, kind.max_health());
    let low = (data >> 1 & 0xFF) as u8;
    let Some(a) = &mut m.aquatic else { return };
    match kind {
        MobKind::Salmon => a.salmon = bucket_salmon(data),
        MobKind::TropicalFish => {
            a.tropical = bucket_fish(data);
            if data & NEW == 0 {
                a.variant = low;
            }
        }
        MobKind::Axolotl => {
            a.variant = low;
            m.age_locked = data & LOCKED != 0;
            let age = (data >> HIGH & 0x7F) as i32;
            if age > 0 {
                m.baby = true;
                m.age = -(age * AGE_STEP).min(24000);
            }
        }
        _ => a.variant = low,
    }
}

fn bucket_salmon(data: u32) -> Option<SalmonSize> {
    (data & NEW != 0).then(|| SalmonSize::ALL[((data >> 1) & 0xFF).min(2) as usize])
}

fn bucket_fish(data: u32) -> Option<Tropical> {
    (data & NEW != 0).then(|| Tropical::from_code((data >> 1 & 0xFF | (data >> HIGH & 0xF) << 8) as u16)).flatten()
}

/// `TropicalFish.Pattern.addToTooltip`: a filled bucket names its fish, a
/// common one by its own name, any other by its pattern and colours. Java
/// writes the lines in grey italics.
pub fn bucket_lines(stack: &Stack) -> Vec<String> {
    let data = stack.entity_data;
    if stack.item != Item::TROPICAL_FISH_BUCKET {
        return Vec::new();
    }
    if let Some(extra) = stack.extra
        && let Some(pattern) = extra.tropical_fish_pattern
    {
        return Tropical {
            pattern,
            base: extra.tropical_fish_base_color.unwrap_or_default(),
            pattern_color: extra.tropical_fish_pattern_color.unwrap_or_default(),
        }
        .describe();
    }
    if data & 1 == 0 {
        return Vec::new();
    }
    bucket_fish(data).unwrap_or_else(|| Tropical::from_old((data >> 1) as u8)).describe()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `/data get` and `/summon` read and write Java's keys, and a value
    /// past what the mob can be takes the one Java's codecs take.
    #[test]
    fn commands_read_and_write_java_s_keys() {
        let read = |m: &Mob| {
            let mut out = Compound::new();
            nbt(m, &mut out);
            out
        };
        let set = |m: &mut Mob, key: &str, value: Option<Tag>| {
            let old = read(m);
            let mut new = old.clone();
            match value {
                Some(v) => new.put(key, v),
                None => new.remove(key),
            };
            apply_nbt(m, &old, &new);
        };
        let mut m = Mob::new(MobKind::TropicalFish, DVec3::ZERO, 0.0);
        // `TropicalFish.packVariant`: small body, sunstreak, magenta, cyan.
        set(&mut m, "Variant", Some(Tag::Int(0x0902_0100)));
        let fish = m.aquatic.as_ref().unwrap().tropical_fish();
        assert_eq!(
            (fish.pattern, fish.base, fish.pattern_color),
            (Pattern::Sunstreak, DyeColor::Magenta, DyeColor::Cyan)
        );
        assert_eq!(read(&m).int("Variant"), Some(0x0902_0100));
        let mut m = Mob::new(MobKind::Salmon, DVec3::ZERO, 0.0);
        assert_eq!(read(&m).string("type"), Some("medium"));
        set(&mut m, "type", Some(Tag::string("large")));
        assert_eq!(m.aquatic.as_ref().unwrap().salmon_size(), SalmonSize::Large);
        set(&mut m, "type", None);
        assert_eq!(m.aquatic.as_ref().unwrap().salmon_size(), SalmonSize::Medium);
        let mut m = Mob::new(MobKind::Axolotl, DVec3::ZERO, 0.0);
        set(&mut m, "Variant", Some(Tag::Int(4)));
        assert_eq!(m.aquatic.as_ref().unwrap().variant, 4);
        set(&mut m, "Variant", Some(Tag::Int(99)));
        assert_eq!(m.aquatic.as_ref().unwrap().variant, 0);
        let mut m = Mob::new(MobKind::Pufferfish, DVec3::ZERO, 0.0);
        set(&mut m, "PuffState", Some(Tag::Int(7)));
        assert_eq!(m.aquatic.as_ref().unwrap().puff, 2);
        let mut m = Mob::new(MobKind::Turtle, DVec3::ZERO, 0.0);
        set(&mut m, "has_egg", Some(Tag::bool(true)));
        assert!(m.has_egg());
        let mut m = Mob::new(MobKind::Frog, DVec3::ZERO, 0.0);
        assert_eq!(read(&m).string("variant"), Some("minecraft:temperate"));
        set(&mut m, "variant", Some(Tag::string("minecraft:cold")));
        assert_eq!(read(&m).string("variant"), Some("minecraft:cold"));
        assert!(m.frog.as_ref().unwrap().initialized, "its biome doesn't pick again");
        set(&mut m, "variant", Some(Tag::string("minecraft:blue")));
        assert_eq!(read(&m).string("variant"), Some("minecraft:cold"));
    }
    use crate::entity::Entities;
    use crate::entity::nether::{load_mob, save_mob};
    use glam::DVec3;

    const AT: DVec3 = DVec3::new(0.5, 64.0, 0.5);

    fn fish(kind: MobKind) -> Mob {
        Mob::new(kind, AT, 0.0)
    }

    /// Spawned fish get Java's varieties; the shared stream moves on by the
    /// one draw it always did.
    #[test]
    fn spawned_fish_vary_and_leave_the_shared_stream_alone() {
        let mut e = Entities::new(7);
        let (mut sizes, mut common, mut odd) = ([0; 3], 0, 0);
        for _ in 0..600 {
            e.spawn(MobKind::Salmon, AT);
            sizes[e.mobs.last().unwrap().aquatic.as_ref().unwrap().salmon.unwrap() as usize] += 1;
            e.spawn(MobKind::TropicalFish, AT);
            let t = e.mobs.last().unwrap().aquatic.as_ref().unwrap().tropical.unwrap();
            *if Tropical::COMMON.contains(&t) { &mut common } else { &mut odd } += 1;
        }
        // 30, 50 and 15 in 95; nine in ten.
        assert!((150..230).contains(&sizes[0]) && (270..360).contains(&sizes[1]), "{sizes:?}");
        assert!((60..130).contains(&sizes[2]), "{sizes:?}");
        assert!((35..95).contains(&odd), "{common} common, {odd} odd");
        let mut m = fish(MobKind::TropicalFish);
        let (mut a, mut b) = (Rng::new(5), Rng::new(5));
        super::super::on_spawn(&mut m, &mut a);
        b.next_int(12);
        assert_eq!(a.next_u64(), b.next_u64());
    }

    /// `TropicalFishGroupData`: the first common fish sets the school's
    /// variety, a fish of its own kind ends the group.
    #[test]
    fn a_school_shares_its_variety() {
        let mut group = None;
        let mut first = fish(MobKind::TropicalFish);
        first.aquatic.as_mut().unwrap().tropical = Some(Tropical::COMMON[5]);
        assert!(!join_school(&mut first, &mut group));
        let mut second = fish(MobKind::TropicalFish);
        second.aquatic.as_mut().unwrap().tropical = Some(Tropical::COMMON[9]);
        assert!(!join_school(&mut second, &mut group));
        assert_eq!(second.aquatic.unwrap().tropical, Some(Tropical::COMMON[5]));
        let mut loner = fish(MobKind::TropicalFish);
        loner.aquatic.as_mut().unwrap().tropical = Some(Tropical::default());
        assert!(join_school(&mut loner, &mut None));
        assert!(!join_school(&mut fish(MobKind::Cod), &mut None));
    }

    /// Every size and variety survives a save, and a fish from an old save
    /// keeps its number, gets a look of its own and saves nothing new.
    #[test]
    fn varieties_survive_saves_and_old_saves_stay_as_they_were() {
        for size in SalmonSize::ALL {
            let mut m = fish(MobKind::Salmon);
            m.aquatic.as_mut().unwrap().salmon = Some(size);
            let back = load_mob(&save_mob(&m)).unwrap();
            assert_eq!(back.aquatic.as_ref().unwrap().salmon, Some(size));
            // `Salmon.getDefaultDimensions`: 0.7 by 0.4 times the size.
            let shape = back.shape();
            assert!((shape.half_width - 0.35 * f64::from(size.scale())).abs() < 1e-6);
            assert!((shape.height - 0.4 * f64::from(size.scale())).abs() < 1e-6);
        }
        let odd = Tropical { pattern: Pattern::Betty, base: DyeColor::LightBlue, pattern_color: DyeColor::Black };
        let mut m = fish(MobKind::TropicalFish);
        m.aquatic.as_mut().unwrap().tropical = Some(odd);
        let saved = save_mob(&m);
        assert_eq!(saved["tropical_fish"]["base_color"], "light_blue");
        assert_eq!(load_mob(&saved).unwrap().aquatic.unwrap().tropical_fish(), odd);
        let mut squid = fish(MobKind::GlowSquid);
        squid.aquatic.as_mut().unwrap().dark = 60;
        assert_eq!(load_mob(&save_mob(&squid)).unwrap().aquatic.unwrap().dark, 60);

        for kind in [MobKind::Salmon, MobKind::TropicalFish, MobKind::GlowSquid, MobKind::Axolotl] {
            let mut old = fish(kind);
            old.aquatic.as_mut().unwrap().variant = 7;
            let saved = save_mob(&old);
            for key in ["salmon_size", "tropical_fish", "dark_ticks"] {
                assert!(saved.get(key).is_none(), "{kind:?} {key}");
            }
            let back = load_mob(&saved).unwrap();
            assert_eq!(save_mob(&back), saved, "{kind:?}");
            let a = back.aquatic.unwrap();
            assert_eq!((a.variant, a.salmon_size()), (7, SalmonSize::Medium));
            assert_eq!(a.tropical_fish(), Tropical::from_old(7));
        }
        // Nonsense in a save loads as something Java allows.
        let mut broken = save_mob(&m);
        broken["tropical_fish"] = json!({"pattern": "plaid", "base_color": 3});
        assert_eq!(load_mob(&broken).unwrap().aquatic.unwrap().tropical, Some(Tropical::default()));
    }

    /// A bucket keeps the size, the variety, the axolotl's colour and age,
    /// and the health; one filled by an older build still opens.
    #[test]
    fn buckets_keep_what_was_scooped_up() {
        let through = |m: &Mob| {
            let mut out = fish(m.kind);
            from_bucket(&mut out, to_bucket(m));
            out
        };
        for size in SalmonSize::ALL {
            let mut m = fish(MobKind::Salmon);
            m.aquatic.as_mut().unwrap().salmon = Some(size);
            m.health = 1.25;
            let out = through(&m);
            assert_eq!((out.aquatic.unwrap().salmon, out.health), (Some(size), 1.25));
        }
        for code in (0..0xC00).step_by(7) {
            let t = Tropical::from_code(code);
            let mut m = fish(MobKind::TropicalFish);
            m.aquatic.as_mut().unwrap().tropical = t;
            let out = through(&m);
            assert_eq!((out.aquatic.unwrap().tropical, out.health), (t, m.health));
        }
        for (variant, age) in [(4, -24000), (2, -150), (3, 0)] {
            let mut m = fish(MobKind::Axolotl);
            m.aquatic.as_mut().unwrap().variant = variant;
            (m.age, m.baby) = (age, age < 0);
            let out = through(&m);
            assert_eq!((out.aquatic.as_ref().unwrap().variant, out.is_baby(), out.health), (variant, age < 0, 14.0));
            assert!((out.age - age).abs() < AGE_STEP, "{} for {age}", out.age);
        }
        // v1.13's bits: the variant and the health.
        let old = 1 | 3 << 1 | 250 << 9;
        let mut m = fish(MobKind::TropicalFish);
        super::super::on_spawn(&mut m, &mut Rng::new(1));
        from_bucket(&mut m, old);
        let a = m.aquatic.as_ref().unwrap();
        assert_eq!((a.variant, a.tropical, m.health), (3, None, 2.5));
        assert_eq!(to_bucket(&m), old, "and goes back in as it came");
    }

    /// `TropicalFish.Pattern.addToTooltip`.
    #[test]
    fn a_filled_bucket_names_its_fish() {
        let named = |t: Option<Tropical>, variant: u8| {
            let mut m = fish(MobKind::TropicalFish);
            let a = m.aquatic.as_mut().unwrap();
            (a.tropical, a.variant) = (t, variant);
            bucket_lines(&Stack { entity_data: to_bucket(&m), ..Stack::new(Item::TROPICAL_FISH_BUCKET, 1) })
        };
        assert_eq!(named(Some(Tropical::COMMON[5]), 0), ["Clownfish"]);
        assert_eq!(named(None, 1), ["Black Tang"]);
        let odd = Tropical { pattern: Pattern::Betty, base: DyeColor::LightBlue, pattern_color: DyeColor::Black };
        assert_eq!(named(Some(odd), 0), ["Betty", "Light Blue, Black"]);
        let plain = Tropical { pattern: Pattern::Kob, base: DyeColor::Lime, pattern_color: DyeColor::Lime };
        assert_eq!(named(Some(plain), 0), ["Kob", "Lime"]);
        assert!(bucket_lines(&Stack::new(Item::TROPICAL_FISH_BUCKET, 1)).is_empty());
    }

    /// A guest gets every variety, a dark glow squid, an axolotl playing
    /// dead and a turtle with eggs, and nothing out of range.
    #[test]
    fn guests_see_the_same_varieties() {
        let show = |m: &Mob| {
            let mut copy = fish(m.kind);
            copy.apply_look(&m.look());
            copy
        };
        let mut m = fish(MobKind::Salmon);
        m.aquatic.as_mut().unwrap().salmon = Some(SalmonSize::Large);
        assert_eq!(show(&m).aquatic.unwrap().salmon_size(), SalmonSize::Large);
        let mut m = fish(MobKind::TropicalFish);
        m.aquatic.as_mut().unwrap().tropical = Some(Tropical::COMMON[12]);
        assert_eq!(show(&m).aquatic.unwrap().tropical_fish(), Tropical::COMMON[12]);
        m.aquatic.as_mut().unwrap().tropical = None;
        assert_eq!(show(&m).aquatic.unwrap().tropical_fish(), Tropical::from_old(0));
        let mut m = fish(MobKind::GlowSquid);
        m.aquatic.as_mut().unwrap().dark = 80;
        assert_eq!(show(&m).aquatic.unwrap().dark, 80);
        let mut m = fish(MobKind::Axolotl);
        m.aquatic.as_mut().unwrap().play_dead = 9.0;
        assert!(show(&m).aquatic.unwrap().play_dead > 0.0);
        let mut m = fish(MobKind::Turtle);
        assert!(!show(&m).has_egg());
        m.show_eggs(true, true);
        let copy = show(&m);
        assert!(copy.has_egg() && copy.laying_egg());

        let mut m = fish(MobKind::TropicalFish);
        m.apply_look(&json!({"aquatic": {"variant": 2, "fish": 99_999}}));
        assert_eq!(m.aquatic.as_ref().unwrap().tropical_fish(), Tropical::from_old(2));
        let mut m = fish(MobKind::Salmon);
        m.apply_look(&json!({"aquatic": {"size": 40}}));
        assert_eq!(m.aquatic.as_ref().unwrap().salmon_size(), SalmonSize::Medium);
        let mut m = fish(MobKind::GlowSquid);
        m.apply_look(&json!({"dark": 5000}));
        assert_eq!(m.aquatic.as_ref().unwrap().dark, DARK_TICKS);
        let mut m = fish(MobKind::Frog);
        m.apply_look(&json!({"pose": 90}));
        assert_eq!(m.frog.as_ref().unwrap().pose, 4);
        let mut m = fish(MobKind::Pufferfish);
        m.apply_look(&json!({"puff": -3}));
        assert_eq!(m.aquatic.as_ref().unwrap().puff, 0);
    }

    /// `Axolotl.saveToBucketTag` keeps `AgeLocked`, and a bucket that never
    /// held one lets out a lucy: `finalizeSpawn` returns before it picks a
    /// colour for `EntitySpawnReason.BUCKET`.
    #[test]
    fn axolotl_buckets_keep_the_age_lock_and_new_ones_hold_a_lucy() {
        for locked in [true, false] {
            let mut m = fish(MobKind::Axolotl);
            (m.baby, m.age, m.age_locked) = (true, -24000, locked);
            m.aquatic.as_mut().unwrap().variant = 4;
            let mut out = fish(MobKind::Axolotl);
            from_bucket(&mut out, to_bucket(&m));
            assert_eq!((out.age_locked, out.age, out.aquatic.unwrap().variant), (locked, -24000, 4));
        }
        let mut e = Entities::new(3);
        for _ in 0..12 {
            assert!(e.release_water_creature(Stack::new(Item::AXOLOTL_BUCKET, 1), AT));
            assert_eq!(e.mobs.last().unwrap().aquatic.as_ref().unwrap().variant, 0);
        }
    }

    /// `Salmon` and `Pufferfish.getDefaultDimensions` scale the whole box,
    /// `EntityDimensions.scale` its `eyeHeight` too.
    #[test]
    fn eyes_go_up_and_down_with_the_box() {
        let eye = |m: &Mob| (m.eye_position().y - m.pos.y) as f32;
        let close = |a: f32, b: f32| assert!((a - b).abs() < 1e-6, "{a} {b}");
        for (size, want) in SalmonSize::ALL.into_iter().zip([0.13, 0.26, 0.39]) {
            let mut m = fish(MobKind::Salmon);
            m.aquatic.as_mut().unwrap().salmon = Some(size);
            close(eye(&m), want);
        }
        for (puff, want) in [(0, 0.455 * 0.5), (1, 0.455 * 0.7), (2, 0.455)] {
            let mut m = fish(MobKind::Pufferfish);
            m.aquatic.as_mut().unwrap().puff = puff;
            close(eye(&m), want);
        }
    }
}
