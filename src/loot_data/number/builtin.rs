//! Default 26.4 context number providers. These trees stay shared. The
//! references inside them use the caller's registry, so e.g. replacing
//! the burn-time divisor also changes the built-in fuel providers.

use super::{Condition, Float, Int};
use crate::content::compost::CompostClass;
use crate::loot_data::Registries;
use std::collections::BTreeMap;
use std::sync::LazyLock;

fn fast() -> Box<Condition> {
    Box::new(Condition::Reference("minecraft:block/fast_cooking".into()))
}

static INTS: LazyLock<BTreeMap<String, Int>> = LazyLock::new(|| {
    let mut providers = BTreeMap::new();
    providers.insert("minecraft:brewing/uses_default".into(), Int::Constant(20));
    let mut divisor = |name: &str, value| {
        let key = format!("minecraft:cooking/{name}_burn_time_reduction_factor");
        providers.insert(key.clone(), Int::Constant(value));
        Box::new(Int::Reference(key))
    };
    let rate = Int::Conditional(fast(), divisor("fast", 2), divisor("normal", 1));
    for (name, ticks) in [
        ("bamboo", 50),
        ("blaze_rod", 2400),
        ("boats", 1200),
        ("coal", 1600),
        ("coal_block", 16000),
        ("dried_kelp_block", 4001),
        ("dry_plants", 100),
        ("hanging_signs", 800),
        ("lava_bucket", 20000),
        ("roots", 300),
        ("wood_blocks", 300),
        ("wood_items_extra_small", 100),
        ("wood_items_large", 200),
        ("wood_items_small", 300),
        ("wood_slabs", 150),
        ("wool", 100),
        ("wool_carpets", 67),
        ("wool_slabs", 50),
    ] {
        providers.insert(
            format!("minecraft:cooking/time_{name}"),
            Int::Div(Box::new(Int::Constant(ticks)), Box::new(rate.clone())),
        );
    }
    let empty = Condition::parse(&serde_json::json!({
        "type":"match_block", "blocks":"composter", "state":{"level":"0"}
    }))
    .expect("empty composter");
    providers.insert("minecraft:compostable/always_add_one".into(), Int::Constant(1));
    for (key, class) in [
        ("low", CompostClass::Low),
        ("low_medium", CompostClass::Half),
        ("medium", CompostClass::Medium),
        ("medium_high", CompostClass::High),
    ] {
        let chance = u32::from(class.percent());
        let draw = Int::Weighted(vec![(Int::Constant(1), chance), (Int::Constant(0), 100 - chance)]);
        providers.insert(
            format!("minecraft:compostable/{key}"),
            Int::Dispatcher(vec![(empty.clone(), Int::Constant(1))], Box::new(draw)),
        );
    }
    providers
});

static FLOATS: LazyLock<BTreeMap<String, Float>> = LazyLock::new(|| {
    let mut providers = BTreeMap::new();
    providers.insert("minecraft:brewing/speed_default".into(), Float::Constant(1.0));
    let mut speed = |name: &str, value| {
        let key = format!("minecraft:cooking/{name}_speed_multiplier");
        providers.insert(key.clone(), Float::Constant(value));
        Box::new(Float::Reference(key))
    };
    let value = Float::Conditional(fast(), speed("fast", 2.0), speed("normal", 1.0));
    providers.insert("minecraft:cooking/speed_default".into(), value);
    providers
});

impl Int {
    pub(crate) fn lookup<'a>(registries: Option<&'a Registries>, id: &str) -> Option<&'a Self> {
        registries.and_then(|r| r.int_providers.get(id)).or_else(|| INTS.get(id))
    }
}

impl Float {
    pub(crate) fn lookup<'a>(registries: Option<&'a Registries>, id: &str) -> Option<&'a Self> {
        registries.and_then(|r| r.float_providers.get(id)).or_else(|| FLOATS.get(id))
    }
}
