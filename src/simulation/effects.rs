//! Status effects (Java's `MobEffect`s) on players: what potions, and later
//! beacons and food, give. Each has a level (amplifier 0 is level I) and a
//! duration counted in game ticks. Pure logic like the rest of survival;
//! `Vitals` holds the active effects so the host, agents and pad players
//! all have them.

/// Game ticks per second.
const TPS: f32 = 20.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Effect {
    Speed,
    Slowness,
    Strength,
    Weakness,
    InstantHealth,
    InstantDamage,
    Regeneration,
    Poison,
    FireResistance,
    NightVision,
    WaterBreathing,
    JumpBoost,
    SlowFalling,
    Wither,
    Hunger,
    MiningFatigue,
    DolphinsGrace,
    Resistance,
    /// Appended: effects persist by Java id, but icon layers follow this order.
    Haste,
    Blindness,
    Nausea,
    Luck,
    BadLuck,
    /// Appended: adds `4 * (amplifier + 1)` to the max-absorption attribute.
    Absorption,
    Saturation,
    /// Appended (v0.16): the warden's and shriekers' pulsing gloom.
    Darkness,
    /// v0.16 Track C (appended): drinking an ominous bottle; near a trial
    /// spawner it becomes [`Effect::TrialOmen`]. Raid Omen waits for v0.17.
    BadOmen,
    TrialOmen,
    /// Appended: saved by Java id; existing effect mask bits stay stable.
    Invisibility,
    /// Appended (v0.14 EFX-REG-01): the eleven effects Java registers that
    /// the game lacked, in this order, which their icon layers follow.
    /// Registered so `/effect`, saves and the HUD know them; what each one
    /// does arrives with its own slice.
    HealthBoost,
    Glowing,
    Levitation,
    ConduitPower,
    HeroOfTheVillage,
    RaidOmen,
    WindCharged,
    Weaving,
    Oozing,
    Infested,
    BreathOfTheNautilus,
    /// Appended (v1.9 Track 3): Java 26.4's `MobEffects.FREEZING`
    /// (`FreezingMobEffect`): it freezes its bearer a tick every tick.
    Freezing,
}

/// Java's `MobEffectCategory`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    Beneficial,
    Harmful,
    Neutral,
}

/// Java's `AttributeModifier.Operation`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Operation {
    AddValue,
    AddMultipliedBase,
    AddMultipliedTotal,
}

/// One of an effect's attribute modifiers, from `MobEffects`: per level,
/// `amount * (amplifier + 1)` (`MobEffect.AttributeTemplate.create`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Modifier {
    /// The attribute's Java id, e.g. `movement_speed`.
    pub attribute: &'static str,
    /// The modifier's Java id, e.g. `minecraft:effect.speed`.
    pub id: &'static str,
    pub amount: f64,
    pub operation: Operation,
}

const fn modifier(attribute: &'static str, id: &'static str, amount: f64, operation: Operation) -> Modifier {
    Modifier { attribute, id, amount, operation }
}

impl Effect {
    pub const ALL: [Effect; 41] = [
        Effect::Speed,
        Effect::Slowness,
        Effect::Strength,
        Effect::Weakness,
        Effect::InstantHealth,
        Effect::InstantDamage,
        Effect::Regeneration,
        Effect::Poison,
        Effect::FireResistance,
        Effect::NightVision,
        Effect::WaterBreathing,
        Effect::JumpBoost,
        Effect::SlowFalling,
        Effect::Wither,
        Effect::Hunger,
        Effect::MiningFatigue,
        Effect::DolphinsGrace,
        Effect::Resistance,
        Effect::Haste,
        Effect::Blindness,
        Effect::Nausea,
        Effect::Luck,
        Effect::BadLuck,
        Effect::Absorption,
        Effect::Saturation,
        Effect::Darkness,
        Effect::BadOmen,
        Effect::TrialOmen,
        Effect::Invisibility,
        Effect::HealthBoost,
        Effect::Glowing,
        Effect::Levitation,
        Effect::ConduitPower,
        Effect::HeroOfTheVillage,
        Effect::RaidOmen,
        Effect::WindCharged,
        Effect::Weaving,
        Effect::Oozing,
        Effect::Infested,
        Effect::BreathOfTheNautilus,
        Effect::Freezing,
    ];

    /// Java's id, as `/effect` and saves use it.
    pub fn id(self) -> &'static str {
        match self {
            Effect::Speed => "speed",
            Effect::Slowness => "slowness",
            Effect::Strength => "strength",
            Effect::Weakness => "weakness",
            Effect::InstantHealth => "instant_health",
            Effect::InstantDamage => "instant_damage",
            Effect::Regeneration => "regeneration",
            Effect::Poison => "poison",
            Effect::FireResistance => "fire_resistance",
            Effect::NightVision => "night_vision",
            Effect::WaterBreathing => "water_breathing",
            Effect::JumpBoost => "jump_boost",
            Effect::SlowFalling => "slow_falling",
            Effect::Wither => "wither",
            Effect::Hunger => "hunger",
            Effect::MiningFatigue => "mining_fatigue",
            Effect::DolphinsGrace => "dolphins_grace",
            Effect::Resistance => "resistance",
            Effect::Haste => "haste",
            Effect::Blindness => "blindness",
            Effect::Nausea => "nausea",
            Effect::Luck => "luck",
            Effect::BadLuck => "unluck",
            Effect::Absorption => "absorption",
            Effect::Saturation => "saturation",
            Effect::Darkness => "darkness",
            Effect::BadOmen => "bad_omen",
            Effect::TrialOmen => "trial_omen",
            Effect::Invisibility => "invisibility",
            Effect::HealthBoost => "health_boost",
            Effect::Glowing => "glowing",
            Effect::Levitation => "levitation",
            Effect::ConduitPower => "conduit_power",
            Effect::HeroOfTheVillage => "hero_of_the_village",
            Effect::RaidOmen => "raid_omen",
            Effect::WindCharged => "wind_charged",
            Effect::Weaving => "weaving",
            Effect::Oozing => "oozing",
            Effect::Infested => "infested",
            Effect::BreathOfTheNautilus => "breath_of_the_nautilus",
            Effect::Freezing => "freezing",
        }
    }

    pub fn from_id(id: &str) -> Option<Effect> {
        let id = id.strip_prefix("minecraft:").unwrap_or(id);
        Effect::ALL.into_iter().find(|e| e.id() == id)
    }

    /// Display name, e.g. "Fire Resistance" (en_us `effect.minecraft.*`).
    pub fn name(self) -> &'static str {
        match self {
            Effect::Speed => "Speed",
            Effect::Slowness => "Slowness",
            Effect::Strength => "Strength",
            Effect::Weakness => "Weakness",
            Effect::InstantHealth => "Instant Health",
            Effect::InstantDamage => "Instant Damage",
            Effect::Regeneration => "Regeneration",
            Effect::Poison => "Poison",
            Effect::FireResistance => "Fire Resistance",
            Effect::NightVision => "Night Vision",
            Effect::WaterBreathing => "Water Breathing",
            Effect::JumpBoost => "Jump Boost",
            Effect::SlowFalling => "Slow Falling",
            Effect::Wither => "Wither",
            Effect::Hunger => "Hunger",
            Effect::MiningFatigue => "Mining Fatigue",
            Effect::DolphinsGrace => "Dolphin's Grace",
            Effect::Resistance => "Resistance",
            Effect::Haste => "Haste",
            Effect::Blindness => "Blindness",
            Effect::Nausea => "Nausea",
            Effect::Luck => "Luck",
            Effect::BadLuck => "Bad Luck",
            Effect::Absorption => "Absorption",
            Effect::Saturation => "Saturation",
            Effect::Darkness => "Darkness",
            Effect::BadOmen => "Bad Omen",
            Effect::TrialOmen => "Trial Omen",
            Effect::Invisibility => "Invisibility",
            Effect::HealthBoost => "Health Boost",
            Effect::Glowing => "Glowing",
            Effect::Levitation => "Levitation",
            Effect::ConduitPower => "Conduit Power",
            Effect::HeroOfTheVillage => "Hero of the Village",
            Effect::RaidOmen => "Raid Omen",
            Effect::WindCharged => "Wind Charged",
            Effect::Weaving => "Weaving",
            Effect::Oozing => "Oozing",
            Effect::Infested => "Infested",
            Effect::BreathOfTheNautilus => "Breath of the Nautilus",
            Effect::Freezing => "Freezing",
        }
    }

    /// Java's effect colour (potion liquid and particles).
    pub fn colour(self) -> [u8; 3] {
        let c = match self {
            Effect::Speed => 0x33EBFF,
            Effect::Slowness => 0x8BAFE0,
            Effect::Strength => 0xFFC700,
            Effect::Weakness => 0x484D48,
            Effect::InstantHealth => 0xF82423,
            Effect::InstantDamage => 0xA9656A,
            Effect::Regeneration => 0xCD5CAB,
            Effect::Poison => 0x87A363,
            Effect::FireResistance => 0xFF9900,
            Effect::NightVision => 0xC2FF66,
            Effect::WaterBreathing => 0x98DAC0,
            Effect::JumpBoost => 0xFDFF84,
            Effect::SlowFalling => 0xF3CFB9,
            Effect::Wither => 0x736156,
            Effect::Hunger => 0x587653,
            Effect::MiningFatigue => 0x4A4217,
            Effect::DolphinsGrace => 0x88A3BE,
            Effect::Resistance => 0x9146F0,
            Effect::Haste => 0xD9C043,
            Effect::Blindness => 0x1F1F23,
            Effect::Nausea => 0x551D4A,
            Effect::Luck => 0x59C106,
            Effect::BadLuck => 0xC0A44D,
            Effect::Absorption => 0x2552A5,
            Effect::Saturation => 0xF82423,
            Effect::Darkness => 0x292721,
            // MobEffects: BAD_OMEN 0x0B6138, TRIAL_OMEN 0x16A6A6.
            Effect::BadOmen => 0x0B6138,
            Effect::TrialOmen => 0x16A6A6,
            Effect::Invisibility => 0xF6F6F6,
            Effect::HealthBoost => 0xF87D23,
            Effect::Glowing => 0x94A061,
            Effect::Levitation => 0xCEFFFF,
            Effect::ConduitPower => 0x1DC2D1,
            Effect::HeroOfTheVillage => 0x44FF44,
            Effect::RaidOmen => 0xDE4058,
            Effect::WindCharged => 0xBDC9FF,
            Effect::Weaving => 0x78695A,
            Effect::Oozing => 0x99FFA3,
            Effect::Infested => 0x8C9B8C,
            Effect::BreathOfTheNautilus => 0x00FFEE,
            // Java 26.4: `MobEffects.FREEZING`'s 10415854.
            Effect::Freezing => 0x9EEEEE,
        };
        [(c >> 16) as u8, (c >> 8) as u8, c as u8]
    }

    /// Healed or dealt by [`Effects::add`] at once rather than kept: Java's
    /// `HealOrHarmMobEffect`. Saturation is instantaneous in Java too (see
    /// [`Effect::is_instantaneous`]) but is kept and applied every tick, as
    /// Java does when a command or food gives it a duration.
    pub fn is_instant(self) -> bool {
        matches!(self, Effect::InstantHealth | Effect::InstantDamage)
    }

    /// Java's `MobEffect.isInstantaneous`: true on `InstantaneousMobEffect`
    /// (Instant Health, Instant Damage and Saturation). `/effect give`
    /// reads its number as ticks for these, and defaults to one tick.
    pub fn is_instantaneous(self) -> bool {
        matches!(self, Effect::InstantHealth | Effect::InstantDamage | Effect::Saturation)
    }

    /// Java's `MobEffectCategory`, from `MobEffects`.
    pub fn category(self) -> Category {
        match self {
            Effect::Slowness
            | Effect::Weakness
            | Effect::InstantDamage
            | Effect::Poison
            | Effect::Wither
            | Effect::Hunger
            | Effect::MiningFatigue
            | Effect::Blindness
            | Effect::Nausea
            | Effect::BadLuck
            | Effect::Darkness
            | Effect::Levitation
            | Effect::WindCharged
            | Effect::Weaving
            | Effect::Oozing
            | Effect::Infested
            | Effect::Freezing => Category::Harmful,
            Effect::BadOmen | Effect::TrialOmen | Effect::RaidOmen | Effect::Glowing => Category::Neutral,
            Effect::Speed
            | Effect::Strength
            | Effect::InstantHealth
            | Effect::Regeneration
            | Effect::FireResistance
            | Effect::NightVision
            | Effect::WaterBreathing
            | Effect::JumpBoost
            | Effect::SlowFalling
            | Effect::DolphinsGrace
            | Effect::Resistance
            | Effect::Haste
            | Effect::Luck
            | Effect::Absorption
            | Effect::Saturation
            | Effect::Invisibility
            | Effect::HealthBoost
            | Effect::ConduitPower
            | Effect::HeroOfTheVillage
            | Effect::BreathOfTheNautilus => Category::Beneficial,
        }
    }

    /// Harmful effects show red in potion tooltips
    /// (`MobEffectCategory.getTooltipFormatting`); neutral ones are blue,
    /// like beneficial ones.
    pub fn is_harmful(self) -> bool {
        self.category() == Category::Harmful
    }

    /// Java's `MobEffect.isBeneficial`: only the beneficial category. The HUD
    /// (`Hud.extractEffects`) puts every other effect, neutral ones
    /// included, in its second row.
    pub fn is_beneficial(self) -> bool {
        self.category() == Category::Beneficial
    }

    /// The attribute modifiers `MobEffects` registers on the effect.
    pub fn modifiers(self) -> &'static [Modifier] {
        use Operation::*;
        // Java writes several amounts as float literals, widened to doubles.
        const SPEED: [Modifier; 1] =
            [modifier("movement_speed", "minecraft:effect.speed", 0.2f32 as f64, AddMultipliedTotal)];
        const SLOWNESS: [Modifier; 1] =
            [modifier("movement_speed", "minecraft:effect.slowness", -0.15f32 as f64, AddMultipliedTotal)];
        const HASTE: [Modifier; 1] =
            [modifier("attack_speed", "minecraft:effect.haste", 0.1f32 as f64, AddMultipliedTotal)];
        const FATIGUE: [Modifier; 1] =
            [modifier("attack_speed", "minecraft:effect.mining_fatigue", -0.1f32 as f64, AddMultipliedTotal)];
        const STRENGTH: [Modifier; 1] = [modifier("attack_damage", "minecraft:effect.strength", 3.0, AddValue)];
        const WEAKNESS: [Modifier; 1] = [modifier("attack_damage", "minecraft:effect.weakness", -4.0, AddValue)];
        const JUMP: [Modifier; 1] = [modifier("safe_fall_distance", "minecraft:effect.jump_boost", 1.0, AddValue)];
        const INVISIBILITY: [Modifier; 1] = [modifier(
            "waypoint_transmit_range",
            "minecraft:effect.waypoint_transmit_range_hide",
            -1.0,
            AddMultipliedTotal,
        )];
        const HEALTH_BOOST: [Modifier; 1] = [modifier("max_health", "minecraft:effect.health_boost", 4.0, AddValue)];
        const ABSORPTION: [Modifier; 1] =
            [modifier("max_absorption", "minecraft:effect.absorption", ABSORPTION_PER_LEVEL as f64, AddValue)];
        const LUCK: [Modifier; 1] = [modifier("luck", "minecraft:effect.luck", 1.0, AddValue)];
        const UNLUCK: [Modifier; 1] = [modifier("luck", "minecraft:effect.unluck", -1.0, AddValue)];
        match self {
            Effect::Speed => &SPEED,
            Effect::Slowness => &SLOWNESS,
            Effect::Haste => &HASTE,
            Effect::MiningFatigue => &FATIGUE,
            Effect::Strength => &STRENGTH,
            Effect::Weakness => &WEAKNESS,
            Effect::JumpBoost => &JUMP,
            Effect::Invisibility => &INVISIBILITY,
            Effect::HealthBoost => &HEALTH_BOOST,
            Effect::Absorption => &ABSORPTION,
            Effect::Luck => &LUCK,
            Effect::BadLuck => &UNLUCK,
            _ => &[],
        }
    }

    /// `EffectCommands.computeDurationInTicks`: `/effect give` counts
    /// seconds, 30 by default, except for instantaneous effects, whose
    /// number is ticks and which default to one tick.
    pub fn command_duration_ticks(self, seconds: Option<u32>) -> u32 {
        match (seconds, self.is_instantaneous()) {
            (Some(ticks), true) => ticks,
            (Some(seconds), false) => seconds.saturating_mul(20),
            (None, true) => 1,
            (None, false) => 600,
        }
    }
}

/// The row of the HUD's effect icons (`Hud.extractEffects`): 0 for
/// beneficial effects, 1 (26 pixels lower) for harmful and neutral ones.
pub fn hud_row(effect: Effect) -> u8 {
    u8::from(!effect.is_beneficial())
}

/// Roman numerals for effect levels (I..X), like Java's tooltips.
pub fn level_name(amplifier: u8) -> String {
    const ROMAN: [&str; 10] = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"];
    ROMAN.get(amplifier as usize).map_or_else(|| (amplifier as u32 + 1).to_string(), |r| r.to_string())
}

/// Java's `MobEffectUtil.formatDuration` at 20 ticks a second: `∞`
/// (en_us `effect.duration.infinite`) for an infinite effect, else
/// `StringUtil.formatTickDuration`'s `mm:ss`, or `hh:mm:ss` from an hour.
pub fn duration_text(ticks: u32) -> String {
    if ticks == INFINITE {
        return "\u{221e}".into();
    }
    let seconds = ticks / 20;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours:02}:{minutes:02}:{seconds:02}") } else { format!("{minutes:02}:{seconds:02}") }
}

/// The name an effect panel beside the inventory shows
/// (`EffectsInInventory.getEffectName`): the level only for amplifiers 1
/// to 9 (`enchantment.level.2` to `.10`).
pub fn list_label(a: &Active) -> String {
    match a.amplifier {
        1..=9 => format!("{} {}", a.effect.name(), level_name(a.amplifier)),
        _ => a.effect.name().to_string(),
    }
}

/// Java's `MobEffectInstance.INFINITE_DURATION` (-1 in Java). It is kept as
/// the largest tick count so every "ticks left" check reads an infinite
/// effect as a long one rather than one about to run out.
pub const INFINITE: u32 = u32::MAX;

/// `MobEffectInstance.compareTo`'s cut-off: two effects that both last
/// longer than this are ordered by colour alone.
const COMPARE_CUTOFF: i64 = 32147;

/// `MobEffect.AMBIENT_ALPHA` (`Mth.floor(38.25F)`): the alpha of an ambient
/// effect's swirl colour.
pub const AMBIENT_PARTICLE_ALPHA: u8 = 38;

/// One `MobEffectInstance`: the effect, its level and time left, and the
/// three flags Java carries with it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Active {
    pub effect: Effect,
    /// 0 is level I.
    pub amplifier: u8,
    /// Game ticks left, or [`INFINITE`].
    pub ticks: u32,
    /// Java's `ambient`: given by a beacon or conduit. Its swirls are faint
    /// and rarer, and its HUD icon has the ambient frame and never blinks.
    pub ambient: bool,
    /// Java's `visible` (`show_particles`): whether it adds swirls.
    pub particles: bool,
    /// Java's `showIcon`: whether the HUD shows its icon.
    pub show_icon: bool,
}

impl Active {
    /// Java's `MobEffectInstance(effect, duration, amplifier)`: not ambient,
    /// with particles and an icon.
    pub fn new(effect: Effect, amplifier: u8, ticks: u32) -> Self {
        Self { effect, amplifier, ticks, ambient: false, particles: true, show_icon: true }
    }

    /// Java's six-argument constructor's flags.
    pub fn with_flags(self, ambient: bool, particles: bool, show_icon: bool) -> Self {
        Self { ambient, particles, show_icon, ..self }
    }

    /// Java's `isInfiniteDuration`.
    pub fn is_infinite(&self) -> bool {
        self.ticks == INFINITE
    }

    /// Java's `withScaledDuration`: `scale` of its time, at least a tick;
    /// an infinite effect and one that acts at once stay as they are.
    pub fn scaled(self, scale: f32) -> Self {
        if self.is_infinite() || self.effect.is_instantaneous() {
            return self;
        }
        Self { ticks: ((self.ticks as f32 * scale).floor() as u32).max(1), ..self }
    }

    /// Java's `endsWithin`: never for an infinite effect.
    pub fn ends_within(&self, ticks: u32) -> bool {
        !self.is_infinite() && self.ticks <= ticks
    }

    /// The duration as Java stores it: -1 for infinite.
    pub fn java_duration(&self) -> i64 {
        if self.is_infinite() { -1 } else { i64::from(self.ticks) }
    }

    /// Java's private `isShorterDurationThan`.
    fn is_shorter_than(&self, other: &Active) -> bool {
        !self.is_infinite() && (self.ticks < other.ticks || other.is_infinite())
    }

    /// Java's `MobEffectInstance.compareTo`, the order of the inventory's
    /// effect list (the HUD uses its reverse): non-ambient before ambient,
    /// finite before infinite, then shorter first and then by colour; two
    /// effects that both last over 32147 ticks, or two ambient ones, go by
    /// ambient and colour alone.
    pub fn java_cmp(&self, other: &Active) -> std::cmp::Ordering {
        let colour = |a: &Active| {
            let [r, g, b] = a.effect.colour();
            u32::from_be_bytes([0, r, g, b])
        };
        let (d, o) = (self.java_duration(), other.java_duration());
        if (d <= COMPARE_CUTOFF || o <= COMPARE_CUTOFF) && (!self.ambient || !other.ambient) {
            self.ambient
                .cmp(&other.ambient)
                .then(self.is_infinite().cmp(&other.is_infinite()))
                .then(d.cmp(&o))
                .then(colour(self).cmp(&colour(other)))
        } else {
            self.ambient.cmp(&other.ambient).then(colour(self).cmp(&colour(other)))
        }
    }

    /// The HUD icon's alpha (`Hud.extractEffects`): steady for an ambient
    /// effect or one with over 200 ticks left, then a blink that deepens
    /// over the last ten seconds.
    pub fn hud_alpha(&self) -> f32 {
        if self.ambient || !self.ends_within(200) {
            return 1.0;
        }
        let remaining = self.ticks as i32;
        let used_seconds = 10 - remaining / 20;
        let fade = (remaining as f32 / 10.0 / 5.0 * 0.5).clamp(0.0, 0.5);
        // `Mth.cos` reads Java's 65536-entry sine table.
        let blink = crate::knockback::mth_cos(f64::from(remaining as f32 * std::f32::consts::PI / 5.0));
        (fade + blink * (used_seconds as f32 / 10.0 * 0.25).clamp(0.0, 0.25)).clamp(0.0, 1.0)
    }

    /// This instance's swirl colour (`MobEffect.createParticleOptions`):
    /// the effect colour, with alpha 38 when ambient.
    pub fn particle_colour(&self) -> [u8; 4] {
        let [r, g, b] = self.effect.colour();
        [r, g, b, if self.ambient { AMBIENT_PARTICLE_ALPHA } else { 255 }]
    }

    /// A `--effect` start option: `id[,seconds|infinite[,amplifier[,flag...]]]`
    /// with flags `ambient`, `hideparticles` and `hideicon`. Seconds default
    /// to 30.
    pub fn parse_option(spec: &str) -> Result<Active, String> {
        let mut parts = spec.split(',');
        let effect = parts.next().and_then(Effect::from_id).ok_or("bad --effect name")?;
        let ticks = match parts.next() {
            Some("infinite") => INFINITE,
            Some(s) => s.parse::<u32>().map_err(|_| "bad --effect seconds")?.saturating_mul(20).clamp(1, INFINITE - 1),
            None => 600,
        };
        let amplifier = parts.next().map_or(Ok(0), str::parse).map_err(|_| "bad --effect amplifier")?;
        let mut active = Active::new(effect, amplifier, ticks);
        for flag in parts {
            match flag {
                "ambient" => active.ambient = true,
                "hideparticles" => active.particles = false,
                "hideicon" => active.show_icon = false,
                _ => return Err(format!("bad --effect flag {flag}")),
            }
        }
        Ok(active)
    }
}

/// Where the HUD draws each effect icon (`Hud.extractEffects`): the effects
/// in reverse [`Active::java_cmp`] order, skipping those whose icon is
/// hidden, each with its column counted from the right edge (from 1) and
/// its row ([`hud_row`]).
pub fn hud_layout(effects: &Effects) -> Vec<(Active, u32, u8)> {
    let (mut beneficial, mut other) = (0, 0);
    let mut sorted: Vec<Active> = effects.iter().copied().collect();
    // `Ordering.natural().reverse().sortedCopy`: a stable sort on the
    // reversed comparator, not a reversed sort.
    sorted.sort_by(|a, b| b.java_cmp(a));
    sorted
        .into_iter()
        .filter(|a| a.show_icon)
        .map(|a| {
            let column = if a.effect.is_beneficial() { &mut beneficial } else { &mut other };
            *column += 1;
            (a, *column, hud_row(a.effect))
        })
        .collect()
}

/// v1.9 Track 3: a fully frozen entity's freeze damage under the Freezing
/// effect (Java 26.4's `FreezingMobEffect.DAMAGE_VALUE`); 1 without it.
pub const FREEZING_DAMAGE: f32 = 1.5;

/// What instant effects and one tick of the others did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outcome {
    pub heal: f32,
    /// Magic damage (instant damage): bypasses armor.
    pub damage: f32,
    /// Poison damage: bypasses armor and never kills.
    pub poison: f32,
    /// Wither damage: bypasses armor and can kill.
    pub wither: f32,
    /// Hunger exhaustion (0.005 per level per tick).
    pub exhaustion: f32,
    /// Saturation replenishes one food and two saturation per level each tick.
    pub food: u32,
}

/// Java's `MobEffectInstance.update` on the chain `[active, hidden...]` of one
/// effect, starting at `at`. A stronger newcomer replaces the instance (which
/// stays hidden if it lasts longer); a weaker, longer one is kept hidden.
/// Infinite beats any finite duration. The instance then takes the
/// newcomer's particle and icon flags, and its ambient flag when that clears
/// it or anything else changed. Returns whether this instance changed (the
/// hidden chain's own result is ignored, as in Java).
fn merge(chain: &mut Vec<Active>, at: usize, new: Active) -> bool {
    let cur = chain[at];
    let mut changed = false;
    if new.amplifier > cur.amplifier {
        if new.is_shorter_than(&cur) {
            chain.insert(at + 1, cur);
        }
        chain[at].amplifier = new.amplifier;
        chain[at].ticks = new.ticks;
        changed = true;
    } else if cur.is_shorter_than(&new) {
        if new.amplifier == cur.amplifier {
            chain[at].ticks = new.ticks;
            changed = true;
        } else if at + 1 == chain.len() {
            chain.push(new);
        } else {
            merge(chain, at + 1, new);
        }
    }
    let this = &mut chain[at];
    if !new.ambient && this.ambient || changed {
        this.ambient = new.ambient;
        changed = true;
    }
    if new.particles != this.particles {
        this.particles = new.particles;
        changed = true;
    }
    if new.show_icon != this.show_icon {
        this.show_icon = new.show_icon;
        changed = true;
    }
    changed
}

#[derive(Clone, Debug, Default)]
pub struct Effects {
    active: Vec<Active>,
    /// Java's `MobEffectInstance.hiddenEffect` chains: weaker or shorter
    /// instances of an active effect, nearest first, kept in order per effect
    /// and restored when the one above them runs out.
    hidden: Vec<Active>,
    /// Seconds not yet spent on whole ticks.
    carry: f32,
    /// Java's `LivingEntity.absorptionAmount`: extra health spent before
    /// health. It lives with the effects because the only source of its cap
    /// (the max-absorption attribute) is the Absorption effect.
    absorption: f32,
    /// Ticks run since these effects were created or loaded: the entity's
    /// `tickCount`, which `MobEffectInstance.tickServer` reads instead of the
    /// duration to time an infinite effect's periodic ticks. Java does not
    /// save `tickCount`, so neither saves nor equality include it.
    age: u32,
    /// Darkness's `MobEffectInstance.BlendState` (the client's fade, which
    /// Java doesn't save either): kept through a merge, as
    /// `LivingEntity.forceAddEffect` copies it to the replacing instance.
    darkness_blend: Blend,
    /// R16c: effects newly added whose `MobEffect.withSoundOnAdded` plays
    /// (Bad Omen's and Raid Omen's), for the game to play; not saved.
    added_sounds: Vec<Effect>,
}

/// Java 26.3's `MobEffectInstance.BlendState`: the factor the client fades
/// an effect's look in and out with, once a tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Blend {
    factor: f32,
    previous: f32,
}

/// `MobEffects.DARKNESS.setBlendDuration(22)`: 22 ticks in, 22 out, and the
/// fade out starts 22 ticks before the effect ends.
pub const DARKNESS_BLEND_TICKS: u32 = 22;

impl Blend {
    /// `BlendState.setImmediate`: full at once (an effect the client didn't
    /// see given, such as one loaded with the world), or none when it's
    /// already in its last ticks.
    fn immediate(active: &Active) -> Self {
        let factor = if active.ends_within(DARKNESS_BLEND_TICKS) { 0.0 } else { 1.0 };
        Self { factor, previous: factor }
    }

    /// `BlendState.tick`: a step of `1 / 22` toward 1 while the effect has
    /// more than its fade-out advance left, else toward 0.
    fn tick(&mut self, active: &Active) {
        self.previous = self.factor;
        let has = !active.ends_within(DARKNESS_BLEND_TICKS);
        let target = if has { 1.0 } else { 0.0 };
        if self.factor != target {
            let step = 1.0 / DARKNESS_BLEND_TICKS as f32;
            self.factor += (target - self.factor).clamp(-step, step);
        }
    }

    /// `BlendState.getFactor`: eased between the last two ticks.
    fn at(&self, partial: f32) -> f32 {
        self.previous + (self.factor - self.previous) * partial
    }
}

impl PartialEq for Effects {
    fn eq(&self, other: &Self) -> bool {
        self.active == other.active
            && self.hidden == other.hidden
            && self.carry == other.carry
            && self.absorption == other.absorption
    }
}

/// Java 26.3 `MobEffects.ABSORPTION`'s `ADD_VALUE` modifier on the
/// max-absorption attribute, per level.
const ABSORPTION_PER_LEVEL: f32 = 4.0;
/// `MobEffects.HEALTH_BOOST`'s `ADD_VALUE` modifier on `max_health`, per level.
pub const HEALTH_BOOST_PER_LEVEL: f32 = 4.0;

/// The death behaviours of Wind Charged, Weaving and Oozing
/// (`WindChargedMobEffect`, `WeavingMobEffect`, `OozingMobEffect`
/// `.onMobRemoved` with `RemovalReason.KILLED`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeathTriggers {
    /// A wind burst of strength `3 + nextFloat() * 2` at half height.
    pub wind_burst: bool,
    /// Two or three cobwebs in the 15-block cube around the body (players
    /// always; mobs only with `mobGriefing`).
    pub cobwebs: bool,
    /// Two size-2 slimes, capped by `maxEntityCramming`.
    pub slimes: bool,
}

impl DeathTriggers {
    pub fn any(self) -> bool {
        self.wind_burst || self.cobwebs || self.slimes
    }
}

/// `MobEffects.WIND_CHARGED`: `3.0F + random.nextFloat() * 2.0F`.
pub const WIND_CHARGED_MIN_STRENGTH: f32 = 3.0;
pub const WIND_CHARGED_STRENGTH_SPREAD: f32 = 2.0;
/// `MobEffects.WEAVING`: `Mth.randomBetweenInclusive(random, 2, 3)` cobwebs,
/// searched over `BlockPos.randomInCube(random, 15, pos, 1)`.
pub const WEAVING_COBWEBS: (u32, u32) = (2, 3);
pub const WEAVING_SEARCHES: u32 = 15;
pub const WEAVING_RADIUS: i32 = 1;
/// `MobEffects.OOZING`: always two slimes (`random -> 2`) of
/// `OozingMobEffect.SLIME_SIZE`, counted within 2 blocks.
pub const OOZING_SLIMES: u32 = 2;
pub const OOZING_SLIME_SIZE: u8 = 2;
pub const OOZING_RADIUS: f64 = 2.0;
/// `MobEffects.INFESTED`: a 0.1 chance per hurt of
/// `Mth.randomBetweenInclusive(random, 1, 2)` silverfish.
pub const INFESTED_CHANCE: f32 = 0.1;
pub const INFESTED_SILVERFISH: (u32, u32) = (1, 2);
/// `WebBlock.entityInside`: the stuck multiplier with Weaving (0.5, 0.25,
/// 0.5) instead of (0.25, 0.05, 0.25).
pub const WEAVING_WEB_SPEED: [f64; 3] = [0.5, 0.25, 0.5];
/// `SpectralArrow.duration`: Glowing for 200 ticks.
pub const SPECTRAL_GLOWING_TICKS: u32 = 200;

/// `OozingMobEffect.numberOfSlimesToSpawn`: with a cramming limit below 1
/// every requested slime spawns; otherwise only as many as keep the slimes
/// within 2 blocks (counted up to the limit) under it.
pub fn oozing_slimes(max_entity_cramming: i32, nearby_slimes: impl FnOnce(i32) -> i32, requested: i32) -> i32 {
    if max_entity_cramming < 1 {
        requested
    } else {
        // `Mth.clamp(0, max - nearby, requested)`: Java's argument order makes
        // the value 0 and the bounds `max - nearby` and `requested`.
        let lower = max_entity_cramming - nearby_slimes(max_entity_cramming);
        mth_clamp(0, lower, requested)
    }
}

/// Java's `Mth.clamp(int value, int min, int max)`:
/// `Math.min(Math.max(value, min), max)`.
fn mth_clamp(value: i32, min: i32, max: i32) -> i32 {
    value.max(min).min(max)
}

impl Effects {
    /// R16c: the effects added since the last call whose Java effect plays
    /// a sound as it is added (`event.mob_effect.bad_omen`, `raid_omen`).
    pub fn take_added_sounds(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.added_sounds)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Active> {
        self.active.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    pub fn get(&self, effect: Effect) -> Option<&Active> {
        self.active.iter().find(|a| a.effect == effect)
    }

    pub fn has(&self, effect: Effect) -> bool {
        self.get(effect).is_some()
    }

    /// Bit set of the active effects, indexed by `Effect as u32`. It stays in
    /// memory (saves and LAN carry Java ids), so widening it changes no format.
    pub fn mask(&self) -> u64 {
        self.active.iter().fold(0, |m, a| m | 1 << a.effect as u32)
    }

    /// Java's `getMaxAbsorption`: the attribute's base is 0 and Absorption adds
    /// `4 * (amplifier + 1)` while active.
    /// v1.8 Track 6: the active effects' modifiers on an attribute
    /// (`MobEffect.addAttributeModifiers`: each amount times the level).
    pub fn attribute_modifiers(&self, attribute: &str) -> Vec<(f64, Operation)> {
        self.iter()
            .flat_map(|a| {
                let level = f64::from(a.amplifier) + 1.0;
                a.effect
                    .modifiers()
                    .iter()
                    .filter(move |m| m.attribute == attribute)
                    .map(move |m| (m.amount * level, m.operation))
            })
            .collect()
    }

    pub fn max_absorption(&self) -> f32 {
        self.levels(Effect::Absorption) as f32 * ABSORPTION_PER_LEVEL
    }

    /// Java's `getAbsorptionAmount`.
    pub fn absorption(&self) -> f32 {
        self.absorption
    }

    /// Java's `setAbsorptionAmount`: clamped to `0..=max_absorption`.
    pub fn set_absorption(&mut self, amount: f32) {
        self.absorption = amount.clamp(0.0, self.max_absorption());
    }

    /// The first half of `actuallyHurt` for damage that already went through
    /// armour, resistance and enchantments: absorption soaks up what it can
    /// and the rest, for health, is returned.
    pub fn absorb(&mut self, damage: f32) -> f32 {
        let remaining = (damage - self.absorption).max(0.0);
        self.set_absorption(self.absorption - (damage - remaining));
        remaining
    }

    /// Amplifier + 1 of `effect`, or 0 without it.
    fn levels(&self, effect: Effect) -> u32 {
        self.get(effect).map_or(0, |a| a.amplifier as u32 + 1)
    }

    /// Gives `effect` for `ticks` (or [`INFINITE`]), not ambient, with
    /// particles and an icon: [`Effects::add_instance`].
    pub fn add(&mut self, effect: Effect, amplifier: u8, ticks: u32) -> Outcome {
        self.add_instance(Active::new(effect, amplifier, ticks)).0
    }

    /// Java's `LivingEntity.addEffect`: a new effect is added, an existing
    /// one merges by `MobEffectInstance.update` (a stronger level replaces a
    /// weaker one, the same level only extends the duration, and the flags
    /// follow the newcomer). Returns what an instant effect did, applied at
    /// once, and whether anything changed (`/effect give` fails when not).
    pub fn add_instance(&mut self, new: Active) -> (Outcome, bool) {
        let Active { effect, amplifier, .. } = new;
        if effect.is_instant() {
            let amount = match effect {
                Effect::InstantHealth => 4.0,
                _ => 6.0,
            } * (1u32 << amplifier.min(30)) as f32;
            let out = match effect {
                Effect::InstantHealth => Outcome { heal: amount, ..Outcome::default() },
                _ => Outcome { damage: amount, ..Outcome::default() },
            };
            return (out, true);
        }
        (Outcome::default(), self.store(new))
    }

    /// v1.0 R2: `/effect give`'s `LivingEntity.addEffect`, which keeps an
    /// instantaneous effect like any other (potions, arrows and clouds apply
    /// theirs at once instead, through `applyInstantenousEffect`):
    /// [`Effects::tick`] then applies Instant Health or Instant Damage on
    /// every tick it lasts. Returns whether the effects changed.
    pub fn add_lasting(&mut self, new: Active) -> bool {
        self.store(new)
    }

    /// `addEffect`'s merge for a kept instance.
    fn store(&mut self, new: Active) -> bool {
        let Active { effect, amplifier, .. } = new;
        let changed = match self.active.iter().position(|a| a.effect == effect) {
            Some(head) => {
                let mut chain = vec![self.active[head]];
                chain.extend(self.hidden.iter().filter(|a| a.effect == effect));
                let changed = merge(&mut chain, 0, new);
                self.active[head] = chain[0];
                self.hidden.retain(|a| a.effect != effect);
                self.hidden.extend(chain.into_iter().skip(1));
                changed
            }
            None => {
                self.active.push(new);
                // R16c: `onEffectAdded`'s `soundOnAdded`.
                // v1.9 Track 3: and Freezing's (`event.mob_effect.freezing`);
                // v1.10 Track 5: and Trial Omen's.
                if matches!(effect, Effect::BadOmen | Effect::TrialOmen | Effect::RaidOmen | Effect::Freezing)
                    && self.added_sounds.len() < 8
                {
                    self.added_sounds.push(effect);
                }
                true
            }
        };
        self.active.sort_by_key(|a| a.effect);
        if effect == Effect::Absorption {
            // `AbsorptionMobEffect.onEffectStarted`, run for every instance
            // given, even one that only becomes a hidden effect.
            self.set_absorption(self.absorption.max(((u32::from(amplifier) + 1) * 4) as f32));
        }
        self.clamp_absorption();
        changed
    }

    /// The active effects in Java's `MobEffectInstance.compareTo` order, as
    /// the inventory's effect list shows them.
    pub fn sorted(&self) -> Vec<Active> {
        let mut sorted = self.active.clone();
        sorted.sort_by(Active::java_cmp);
        sorted
    }

    /// The effects that add swirls (`MobEffectInstance::isVisible`).
    pub fn with_particles(&self) -> impl Iterator<Item = &Active> {
        self.active.iter().filter(|a| a.particles)
    }

    /// Java's `LivingEntity.areAllEffectsAmbient`: no visible effect is
    /// non-ambient. Swirls are then five times rarer.
    pub fn all_ambient(&self) -> bool {
        !self.active.iter().any(|a| a.particles && !a.ambient)
    }

    /// The whole chain of `effect`: the active instance, then its hidden
    /// ones nearest first.
    pub fn chain(&self, effect: Effect) -> Vec<Active> {
        self.get(effect).into_iter().chain(self.hidden.iter().filter(|a| a.effect == effect)).copied().collect()
    }

    /// Java clamps the absorption amount whenever its attribute changes.
    fn clamp_absorption(&mut self) {
        self.set_absorption(self.absorption);
    }

    pub fn remove(&mut self, effect: Effect) -> bool {
        if effect == Effect::Darkness {
            self.darkness_blend = Blend::default();
        }
        let before = self.active.len();
        self.active.retain(|a| a.effect != effect);
        self.hidden.retain(|a| a.effect != effect);
        self.clamp_absorption();
        self.active.len() != before
    }

    pub fn clear(&mut self) {
        self.darkness_blend = Blend::default();
        self.active.clear();
        self.hidden.clear();
        self.absorption = 0.0;
    }

    /// Advances `dt` seconds: regeneration heals 1 every 50 >> level ticks
    /// poison hurts 1 every 25 >> level ticks and wither 1 every 40 >> level
    /// (Java's intervals, from the ticks left, or for an infinite effect from
    /// the ticks run), then finite effects count down and run out.
    pub fn tick(&mut self, dt: f32) -> Outcome {
        let mut out = Outcome::default();
        self.carry += dt * TPS;
        let whole = self.carry.floor();
        self.carry -= whole;
        for _ in 0..whole as u32 {
            // `Entity.commonTick` counts the tick before `tickEffects` runs.
            self.age = self.age.wrapping_add(1);
            // `AbsorptionMobEffect.applyEffectTick` fails once the absorption
            // is spent, which ends the effect (and any hidden instance).
            if self.absorption <= 0.0 {
                self.remove(Effect::Absorption);
            }
            let age = self.age;
            for a in &mut self.active {
                // `tickServer`: an infinite effect times its periodic ticks
                // on the entity's free-running `tickCount`.
                let clock = if a.is_infinite() { age } else { a.ticks };
                let every = match a.effect {
                    Effect::Regeneration => 50u32 >> a.amplifier.min(31),
                    Effect::Poison => 25u32 >> a.amplifier.min(31),
                    Effect::Wither => 40u32 >> a.amplifier.min(31),
                    Effect::Saturation => {
                        out.food += u32::from(a.amplifier) + 1;
                        continue;
                    }
                    Effect::Hunger => {
                        out.exhaustion += 0.005 * (a.amplifier as f32 + 1.0);
                        continue;
                    }
                    // v1.0 R2: a kept Instant Health or Instant Damage
                    // (`InstantaneousMobEffect.shouldApplyEffectTickThisTick`:
                    // `remainingDuration >= 1`, so every tick it lasts;
                    // `HealOrHarmMobEffect.applyEffectTick`).
                    Effect::InstantHealth => {
                        out.heal += 4.0 * (1u32 << a.amplifier.min(30)) as f32;
                        continue;
                    }
                    Effect::InstantDamage => {
                        out.damage += 6.0 * (1u32 << a.amplifier.min(30)) as f32;
                        continue;
                    }
                    _ => continue,
                };
                if every == 0 || clock.is_multiple_of(every) {
                    match a.effect {
                        Effect::Regeneration => out.heal += 1.0,
                        Effect::Wither => out.wither += 1.0,
                        _ => out.poison += 1.0,
                    }
                }
            }
            // `tickDownDuration`: `mapDuration` leaves infinite and zero alone.
            for a in self.active.iter_mut().chain(&mut self.hidden) {
                if !a.is_infinite() {
                    a.ticks = a.ticks.saturating_sub(1);
                }
            }
            // Java's `downgradeToHiddenEffect`: an expired effect gives way to
            // the next hidden instance of itself.
            for a in &mut self.active {
                if a.ticks == 0
                    && let Some(at) = self.hidden.iter().position(|h| h.effect == a.effect)
                {
                    *a = self.hidden.remove(at);
                }
            }
            self.active.retain(|a| a.ticks > 0);
            self.clamp_absorption();
            // `MobEffectInstance.tickClient`: the blend follows the countdown.
            // A removed instance takes its blend with it.
            match self.get(Effect::Darkness).copied() {
                Some(darkness) => self.darkness_blend.tick(&darkness),
                None => self.darkness_blend = Blend::default(),
            }
        }
        out
    }

    /// Movement speed multiplier: Speed and Slowness are each an
    /// `ADD_MULTIPLIED_TOTAL` attribute modifier (+0.2 and -0.15 per level, floats
    /// widened to doubles), so their effects multiply (Java's `MobEffects`).
    pub fn speed_factor(&self) -> f64 {
        (1.0 + crate::knockback::SPEED_PER_LEVEL * self.levels(Effect::Speed) as f64).max(0.0)
            * (1.0 + crate::knockback::SLOWNESS_PER_LEVEL * self.levels(Effect::Slowness) as f64).max(0.0)
    }

    /// The Speed and Slowness levels (0 when absent), for `Player.getSpeed`.
    pub fn movement_speed_levels(&self) -> (u32, u32) {
        (self.levels(Effect::Speed), self.levels(Effect::Slowness))
    }

    /// Java's fatigue multipliers for mining speed.
    pub fn resistance_factor(&self) -> f32 {
        self.get(Effect::Resistance).map_or(1.0, |e| (1.0 - 0.2 * (f32::from(e.amplifier) + 1.0)).max(0.0))
    }

    /// `Player.getDestroySpeed`'s dig-speed multiplier, `1 + (amplifier + 1)
    /// * 0.2` in single precision, exactly 1.0 without Haste or Conduit Power
    /// (`MobEffectUtil.hasDigSpeed`); the amplifier is the larger of the two
    /// (`getDigSpeedAmplification`, each 0 when absent).
    pub fn dig_speed_factor(&self) -> f32 {
        let (haste, conduit) = (self.get(Effect::Haste), self.get(Effect::ConduitPower));
        if haste.is_none() && conduit.is_none() {
            return 1.0;
        }
        let amplifier = haste.map_or(0, |a| a.amplifier).max(conduit.map_or(0, |a| a.amplifier));
        1.0 + (i32::from(amplifier) + 1) as f32 * 0.2
    }

    /// `MobEffectUtil.hasWaterBreathing` for the air supply: Water
    /// Breathing or Conduit Power (Breath of the Nautilus keeps its own rule).
    pub fn water_breathing(&self) -> bool {
        self.has(Effect::WaterBreathing) || self.has(Effect::ConduitPower)
    }

    /// The lightmap's night-vision strength (`LightmapRenderStateExtractor
    /// .extract`'s `nightVisionEffectIntensity`): Night Vision's scale while
    /// it is on, else the underwater vision `water_vision` (the client's
    /// `getWaterVision`, 0 with the eyes out of water) with Conduit Power,
    /// else none. `partial` is the frame's partial tick.
    pub fn lightmap_vision(&self, partial: f32, water_vision: f32) -> f32 {
        if self.has(Effect::NightVision) {
            self.night_vision(partial)
        } else if water_vision > 0.0 && self.has(Effect::ConduitPower) {
            water_vision
        } else {
            0.0
        }
    }

    /// The Luck attribute the effects add: +1 per Luck level, -1 per Bad Luck level.
    pub fn luck(&self) -> i32 {
        self.levels(Effect::Luck) as i32 - self.levels(Effect::BadLuck) as i32
    }

    /// Java's `Player.isMobilityRestricted`: Blindness stops criticals and sprinting.
    pub fn mobility_restricted(&self) -> bool {
        self.has(Effect::Blindness)
    }

    /// The player's attack-speed attribute multiplier: Haste adds 10% per
    /// level and Mining Fatigue removes 10% per level, each an
    /// `ADD_MULTIPLIED_TOTAL` modifier of `amount * (amplifier + 1)` whose
    /// amount is a float widened to a double, as in `MobEffects`.
    pub fn attack_speed_factor(&self) -> f64 {
        let modifier = |effect, amount: f32| {
            self.get(effect).map_or(1.0, |a| 1.0 + f64::from(amount) * (f64::from(a.amplifier) + 1.0))
        };
        modifier(Effect::Haste, 0.1) * modifier(Effect::MiningFatigue, -0.1)
    }

    pub fn mining_factor(&self) -> f32 {
        self.get(Effect::MiningFatigue).map_or(1.0, |a| 0.3f64.powf(f64::from(a.amplifier) + 1.) as f32)
    }
    /// Health Boost's `MAX_HEALTH` modifier: `4 * (amplifier + 1)` added to
    /// the attribute (`MobEffects.HEALTH_BOOST`, `ADD_VALUE`).
    pub fn max_health_bonus(&self) -> f32 {
        self.levels(Effect::HealthBoost) as f32 * HEALTH_BOOST_PER_LEVEL
    }

    /// Levitation's amplifier, if active: `LivingEntity.travelInAir` eases
    /// the vertical motion toward `0.05 * (amplifier + 1)` a tick instead of
    /// falling.
    pub fn levitation(&self) -> Option<u8> {
        self.get(Effect::Levitation).map(|a| a.amplifier)
    }

    /// Glowing: the entity is outlined through walls
    /// (`LivingEntity.isCurrentlyGlowing`).
    pub fn glowing(&self) -> bool {
        self.has(Effect::Glowing)
    }

    /// What `MobEffect.onMobRemoved` does for these effects when their
    /// bearer is killed (`RemovalReason.KILLED`), in Java's order.
    pub fn death_triggers(&self) -> DeathTriggers {
        DeathTriggers {
            wind_burst: self.has(Effect::WindCharged),
            cobwebs: self.has(Effect::Weaving),
            slimes: self.has(Effect::Oozing),
        }
    }

    /// Extra jump height levels (Jump Boost).
    pub fn jump_boost(&self) -> u32 {
        self.levels(Effect::JumpBoost)
    }

    /// Melee damage added by Strength (+3 per level) and taken away by
    /// Weakness (-4 per level).
    pub fn attack_bonus(&self) -> f32 {
        3.0 * self.levels(Effect::Strength) as f32 - 4.0 * self.levels(Effect::Weakness) as f32
    }

    /// How strongly night vision brightens the view (`GameRenderer
    /// .nightVisionScale`): 1, and over its last 200 ticks (10 seconds)
    /// `0.7 + sin((duration - partial) · π · 0.2) · 0.3`, a flicker between
    /// 0.4 and 1 every 10 ticks; 0 without the effect. `partial` is the
    /// frame's partial tick.
    pub fn night_vision(&self, partial: f32) -> f32 {
        match self.get(Effect::NightVision) {
            None => 0.0,
            Some(a) if !a.ends_within(200) => 1.0,
            Some(a) => 0.7 + ((a.ticks as f32 - partial) * std::f32::consts::PI * 0.2).sin() * 0.3,
        }
    }

    /// A LAN guest's view of its own effects: the host's arrive afresh in
    /// every snapshot, so the client keeps its tick count and Darkness's
    /// blend from `previous`, as Java's client copies the blend to an
    /// updated instance (`copyBlendState`). A Darkness the client hadn't
    /// seen fades in, unless the guest is `joining`, when the host's
    /// effects are shown at once (`skipBlending`).
    pub fn keep_client_view(&mut self, previous: &Effects, joining: bool) {
        self.age = previous.age;
        self.darkness_blend = match self.get(Effect::Darkness) {
            Some(d) if joining => Blend::immediate(d),
            Some(_) if previous.has(Effect::Darkness) => previous.darkness_blend,
            _ => Blend::default(),
        };
    }

    /// A LAN guest's `tickClient` for what the client keeps itself: its
    /// tick count and Darkness's blend (the host counts the durations).
    pub fn tick_client_view(&mut self) {
        self.age = self.age.wrapping_add(1);
        match self.get(Effect::Darkness).copied() {
            Some(darkness) => self.darkness_blend.tick(&darkness),
            None => self.darkness_blend = Blend::default(),
        }
    }

    /// `LivingEntity.getEffectBlendFactor(DARKNESS, partialTick)`: how far
    /// Darkness has faded in, 0..=1, `partial` ticks after the last tick.
    /// The fog and the lightmap both scale by it.
    pub fn darkness_blend(&self, partial: f32) -> f32 {
        if self.has(Effect::Darkness) { self.darkness_blend.at(partial.clamp(0.0, 1.0)) } else { 0.0 }
    }

    /// Darkness's pulse, `LightmapRenderStateExtractor.calculateDarknessScale`:
    /// `max(0, cos((tickCount - partial) * PI * 0.025) * 0.45 * blend)`, the
    /// amount `lightmap.fsh` takes off every light level before its clamp.
    /// It swings once every 80 ticks, at Java's default Darkness Pulsing.
    pub fn darkness_scale(&self, partial: f32) -> f32 {
        self.darkness_scale_at(partial, 1.0)
    }

    /// v1.0 final F6: [`Self::darkness_scale`] under Darkness Pulsing
    /// (`darknessEffectScale`): Java scales the blend by the option before
    /// the pulse, then the pulse again
    /// (`calculateDarknessScale(player, blend * option, partial) * option`).
    pub fn darkness_scale_at(&self, partial: f32, option: f32) -> f32 {
        let blend = self.darkness_blend(partial) * option;
        if blend <= 0.0 {
            return 0.0;
        }
        let t = self.age as f32 - partial.clamp(0.0, 1.0);
        ((t * std::f32::consts::PI * 0.025).cos() * (0.45 * blend)).max(0.0) * option
    }

    /// `effect:amplifier:ticks|...` for saves: the active instances, then
    /// the hidden ones, each effect's nearest first. Ticks are `-1` for an
    /// infinite effect. The active Absorption entry adds the absorption
    /// amount as a fourth field. Flags that differ from the defaults follow:
    /// `a` (ambient), `p0` (no particles) and `i0` (no icon).
    pub fn serialize(&self) -> String {
        let active = self.active.len();
        self.active
            .iter()
            .chain(&self.hidden)
            .enumerate()
            .map(|(i, a)| {
                let mut entry = format!("{}:{}:{}", a.effect.id(), a.amplifier, a.java_duration());
                if a.effect == Effect::Absorption && i < active {
                    entry += &format!(":{}", self.absorption);
                }
                for (set, flag) in [(a.ambient, ":a"), (!a.particles, ":p0"), (!a.show_icon, ":i0")] {
                    if set {
                        entry += flag;
                    }
                }
                entry
            })
            .collect::<Vec<_>>()
            .join("|")
    }

    /// Restores [`Effects::serialize`] output, skipping malformed entries.
    /// An effect's first entry is its active instance and later ones are its
    /// hidden chain, restored as they were rather than merged again (merging
    /// would hand the hidden instances' flags to the active one).
    pub fn deserialize(text: &str) -> Self {
        let mut effects = Self::default();
        let mut absorption = None;
        let mut started = 0.0f32;
        for entry in text.split('|') {
            let mut parts = entry.split(':');
            let (Some(effect), Some(Ok(amplifier)), Some(Ok(ticks))) = (
                parts.next().and_then(Effect::from_id),
                parts.next().map(str::parse),
                parts.next().map(str::parse::<i64>),
            ) else {
                continue;
            };
            let hidden = effects.has(effect);
            let ticks = match ticks {
                -1 => INFINITE,
                // A hidden instance under an infinite one counts down to 0
                // and stays there, as in Java.
                0 if hidden => 0,
                1.. if ticks < i64::from(INFINITE) => ticks as u32,
                _ => continue,
            };
            // v1.0 R2: a kept Instant Health or Instant Damage (`/effect
            // give`) is saved like any other effect.
            let mut a = Active::new(effect, amplifier, ticks);
            for flag in parts {
                match flag {
                    "a" => a.ambient = true,
                    "p0" => a.particles = false,
                    "i0" => a.show_icon = false,
                    amount if effect == Effect::Absorption && !hidden => {
                        absorption = amount.parse::<f32>().ok().filter(|v| v.is_finite()).or(absorption);
                    }
                    _ => {}
                }
            }
            if effect == Effect::Absorption {
                // Saves without the amount restore `onEffectStarted`'s.
                started = started.max(((u32::from(amplifier) + 1) * 4) as f32);
            }
            if hidden {
                effects.hidden.push(a);
            } else {
                effects.active.push(a);
            }
        }
        effects.active.sort_by_key(|a| a.effect);
        effects.set_absorption(absorption.unwrap_or(started));
        // A player joining with Darkness sees it at once: the server sends
        // its effects with `blend` false and the client calls `skipBlending`.
        if let Some(darkness) = effects.get(Effect::Darkness).copied() {
            effects.darkness_blend = Blend::immediate(&darkness);
        }
        effects
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stronger_levels_replace_and_equal_levels_extend() {
        let mut e = Effects::default();
        e.add(Effect::Speed, 0, 600);
        e.add(Effect::Speed, 0, 100);
        assert_eq!(e.get(Effect::Speed).unwrap().ticks, 600, "shorter same level is ignored");
        e.add(Effect::Speed, 1, 100);
        assert_eq!(e.get(Effect::Speed).map(|a| (a.amplifier, a.ticks)), Some((1, 100)));
        e.add(Effect::Speed, 0, 5000);
        assert_eq!(e.get(Effect::Speed).unwrap().amplifier, 1, "weaker never replaces stronger");
        // The modifier amounts are floats widened to doubles (0.2f is 0.20000000298...).
        assert!((e.speed_factor() - 1.4).abs() < 1e-6);
        e.add(Effect::Slowness, 0, 100);
        // Java multiplies the two modifiers: (1 + 2 * 0.2) * (1 - 0.15), not 1 + 0.4 - 0.15.
        assert!((e.speed_factor() - 1.4 * 0.85).abs() < 1e-6);
    }

    /// Java's `MobEffectInstance.hiddenEffect`: a stronger, shorter effect
    /// hides the weaker one, which comes back when the stronger one ends.
    #[test]
    fn a_weaker_longer_effect_returns_after_the_stronger_one_expires() {
        let mut e = Effects::default();
        e.add(Effect::Speed, 0, 600);
        e.add(Effect::Speed, 1, 100);
        assert_eq!(e.get(Effect::Speed).map(|a| (a.amplifier, a.ticks)), Some((1, 100)));
        for _ in 0..99 {
            e.tick(0.05);
        }
        assert_eq!(e.get(Effect::Speed).map(|a| (a.amplifier, a.ticks)), Some((1, 1)));
        e.tick(0.05);
        assert_eq!(e.get(Effect::Speed).map(|a| (a.amplifier, a.ticks)), Some((0, 500)));
        // Saves keep the hidden instance.
        e.add(Effect::Speed, 2, 50);
        let copy = Effects::deserialize(&e.serialize());
        assert_eq!(copy, e);
        e.remove(Effect::Speed);
        assert!(e.is_empty() && e.serialize().is_empty());
        // A stronger, longer effect simply replaces: nothing to restore.
        e.add(Effect::Speed, 0, 100);
        e.add(Effect::Speed, 1, 600);
        for _ in 0..600 {
            e.tick(0.05);
        }
        assert!(e.is_empty());
    }

    #[test]
    fn instant_effects_double_per_level() {
        let mut e = Effects::default();
        assert_eq!(e.add(Effect::InstantHealth, 0, 1).heal, 4.0);
        assert_eq!(e.add(Effect::InstantHealth, 1, 1).heal, 8.0);
        assert_eq!(e.add(Effect::InstantDamage, 1, 1).damage, 12.0);
        assert!(e.is_empty());
    }

    #[test]
    fn regeneration_and_poison_follow_java_intervals_then_expire() {
        let mut e = Effects::default();
        // Regeneration I: 45 s heals once per 2.5 s.
        e.add(Effect::Regeneration, 0, 900);
        let healed: f32 = (0..900).map(|_| e.tick(0.05).heal).sum();
        assert_eq!(healed, 18.0);
        assert!(e.is_empty());
        // Poison II: 21.6 s hurts every 12 ticks.
        e.add(Effect::Poison, 1, 432);
        let hurt: f32 = (0..432).map(|_| e.tick(0.05).poison).sum();
        assert_eq!(hurt, 36.0);
        assert!(!e.has(Effect::Poison));
    }

    /// Java 26.3 `AbsorptionMobEffect` and `MobEffects.ABSORPTION`: a 4.0
    /// `ADD_VALUE` modifier per level on `max_absorption`, and
    /// `onEffectStarted` raises the amount to `4 * (amplifier + 1)`.
    #[test]
    fn absorption_starts_at_four_per_level_and_never_exceeds_the_attribute() {
        let mut e = Effects::default();
        assert_eq!((e.absorption(), e.max_absorption()), (0.0, 0.0));
        e.set_absorption(5.0);
        assert_eq!(e.absorption(), 0.0, "no attribute, no absorption");
        e.add(Effect::Absorption, 0, 2400);
        assert_eq!((e.absorption(), e.max_absorption()), (4.0, 4.0));
        e.set_absorption(100.0);
        assert_eq!(e.absorption(), 4.0);
        e.set_absorption(-3.0);
        assert_eq!(e.absorption(), 0.0);
        // Absorption IV (the enchanted golden apple): 16.
        e.add(Effect::Absorption, 3, 2400);
        assert_eq!((e.absorption(), e.max_absorption()), (16.0, 16.0));
        // `Math.max(current, 4 * (1 + amplifier))`: a weaker apple adds nothing.
        e.set_absorption(10.0);
        e.add(Effect::Absorption, 0, 2400);
        assert_eq!(e.absorption(), 10.0);
        assert_eq!(e.get(Effect::Absorption).map(|a| a.amplifier), Some(3));
        assert!(Effect::Absorption.id() == "absorption" && !Effect::Absorption.is_harmful());
        assert_eq!(Effect::Absorption.colour(), [0x25, 0x52, 0xA5], "MobEffects.ABSORPTION colour 2445989");
    }

    /// `LivingEntity.actuallyHurt`: `remaining = max(damage - absorption, 0)`
    /// and absorption loses `damage - remaining`.
    #[test]
    fn absorb_spends_absorption_before_health() {
        let mut e = Effects::default();
        e.add(Effect::Absorption, 1, 2400);
        assert_eq!(e.absorb(3.0), 0.0);
        assert_eq!(e.absorption(), 5.0);
        assert_eq!(e.absorb(5.0), 0.0);
        assert_eq!(e.absorption(), 0.0);
        e.add(Effect::Absorption, 1, 2400);
        assert_eq!(e.absorb(9.5), 1.5);
        assert_eq!(e.absorption(), 0.0);
        assert_eq!(e.absorb(2.0), 2.0, "nothing left to absorb");
    }

    /// `AbsorptionMobEffect.applyEffectTick` returns `absorption > 0`, and a
    /// false tick removes the instance.
    #[test]
    fn the_effect_ends_on_the_tick_after_its_absorption_is_spent() {
        let mut e = Effects::default();
        e.add(Effect::Absorption, 0, 2400);
        e.tick(0.05);
        assert!(e.has(Effect::Absorption));
        e.absorb(4.0);
        assert!(e.has(Effect::Absorption), "still listed until the next tick");
        e.tick(0.05);
        assert!(!e.has(Effect::Absorption) && e.is_empty());
        assert!(e.serialize().is_empty());
    }

    #[test]
    fn expiry_and_removal_clear_the_absorption_amount() {
        let mut e = Effects::default();
        e.add(Effect::Absorption, 0, 40);
        for _ in 0..39 {
            e.tick(0.05);
        }
        assert_eq!(e.absorption(), 4.0);
        e.tick(0.05);
        assert!(e.is_empty());
        assert_eq!(e.absorption(), 0.0, "removing the modifier clamps the amount to the new max of 0");
        // Milk and /effect clear.
        e.add(Effect::Absorption, 3, 2400);
        e.clear();
        assert_eq!((e.absorption(), e.max_absorption()), (0.0, 0.0));
        e.add(Effect::Absorption, 3, 2400);
        assert!(e.remove(Effect::Absorption));
        assert_eq!(e.absorption(), 0.0);
        // A hidden weaker instance resurfacing lowers the cap, and the amount with it.
        e.add(Effect::Absorption, 3, 20);
        e.add(Effect::Absorption, 0, 2400);
        assert_eq!(e.absorption(), 16.0);
        for _ in 0..20 {
            e.tick(0.05);
        }
        assert_eq!(e.get(Effect::Absorption).map(|a| (a.amplifier, a.ticks)), Some((0, 2380)));
        assert_eq!((e.absorption(), e.max_absorption()), (4.0, 4.0));
    }

    /// The amount is saved on the active entry as a fourth field.
    #[test]
    fn absorption_amount_survives_a_save() {
        let mut e = Effects::default();
        e.add(Effect::Absorption, 3, 1800);
        e.add(Effect::Speed, 0, 600);
        e.absorb(4.5);
        assert_eq!(e.absorption(), 11.5);
        let text = e.serialize();
        assert_eq!(text, "speed:0:600|absorption:3:1800:11.5");
        let back = Effects::deserialize(&text);
        assert_eq!(back, e);
        assert_eq!((back.absorption(), back.max_absorption()), (11.5, 16.0));
        // A hidden weaker instance keeps its place and the amount stays on the active one.
        e.add(Effect::Absorption, 0, 2400);
        let back = Effects::deserialize(&e.serialize());
        assert_eq!(back, e);
        // Older text without the amount restores the effect's starting amount; bad amounts clamp or drop.
        assert_eq!(Effects::deserialize("absorption:1:100").absorption(), 8.0);
        assert_eq!(Effects::deserialize("absorption:1:100:99").absorption(), 8.0);
        assert_eq!(Effects::deserialize("absorption:1:100:-4").absorption(), 0.0);
        assert_eq!(Effects::deserialize("absorption:1:100:NaN").absorption(), 8.0);
    }

    #[test]
    fn modifiers_and_saves() {
        let mut e = Effects::default();
        e.add(Effect::Strength, 1, 1800);
        e.add(Effect::Weakness, 0, 1800);
        assert_eq!(e.attack_bonus(), 2.0);
        e.add(Effect::NightVision, 0, 150);
        assert!((0.4..=1.0).contains(&e.night_vision(0.5)));
        let back = Effects::deserialize(&e.serialize());
        assert_eq!(back.active, e.active);
        assert_eq!(Effects::deserialize("bogus:1:2|speed:x:3|speed:0:0").active, []);
        assert_eq!(level_name(1), "II");
        assert_eq!(duration_text(3 * 60 * 20 + 20 * 5), "03:05");
        assert_eq!(duration_text(INFINITE), "\u{221e}");
    }

    /// Darkness's `BlendState`: a given Darkness fades in over 22 ticks, a
    /// re-application keeps the blend, the fade out starts 22 ticks before
    /// the end, and a loaded one is full at once.
    #[test]
    fn darkness_blends_in_and_out_like_javas_blend_state() {
        let tick = 1.0 / TPS;
        let mut e = Effects::default();
        assert_eq!((e.darkness_blend(0.5), e.darkness_scale(0.5)), (0.0, 0.0));
        e.add(Effect::Darkness, 0, 260);
        assert_eq!(e.darkness_blend(1.0), 0.0, "given this tick: nothing yet");
        e.tick(tick);
        assert!((e.darkness_blend(1.0) - 1.0 / 22.0).abs() < 1e-6);
        assert!((e.darkness_blend(0.5) - 0.5 / 22.0).abs() < 1e-6, "eased between ticks");
        for _ in 0..30 {
            e.tick(tick);
        }
        assert_eq!(e.darkness_blend(0.3), 1.0);
        // The warden tops it up: the blend carries over.
        e.add(Effect::Darkness, 0, 260);
        e.tick(tick);
        assert_eq!(e.darkness_blend(0.0), 1.0);
        // Out: 22 ticks before the end it steps down, reaching 0 as it ends.
        let left = e.get(Effect::Darkness).unwrap().ticks;
        for _ in 0..left - 22 {
            e.tick(tick);
        }
        assert_eq!(e.get(Effect::Darkness).unwrap().ticks, 22);
        assert!((e.darkness_blend(1.0) - 21.0 / 22.0).abs() < 1e-6);
        for _ in 0..21 {
            e.tick(tick);
        }
        assert!(e.darkness_blend(1.0) < 1e-5);
        e.tick(tick);
        assert!(!e.has(Effect::Darkness));
        assert_eq!(e.darkness_blend(1.0), 0.0);
        // Loaded with the world: full at once (`skipBlending`).
        let mut given = Effects::default();
        given.add(Effect::Darkness, 0, 200);
        let loaded = Effects::deserialize(&given.serialize());
        assert_eq!(loaded.darkness_blend(0.0), 1.0);
        assert_eq!(Effects::deserialize("darkness:0:10").darkness_blend(0.0), 0.0);
        // Removed (milk): gone, and a new one fades in again.
        let mut e = loaded;
        e.remove(Effect::Darkness);
        e.add(Effect::Darkness, 0, 200);
        assert_eq!(e.darkness_blend(1.0), 0.0);
    }

    /// A LAN guest gets fresh effects in every snapshot: the blend and the
    /// tick count carry over and its own ticks move them on.
    /// `GameRenderer.nightVisionScale` and the lightmap's choice in
    /// `LightmapRenderStateExtractor.extract`.
    #[test]
    fn night_vision_flickers_over_its_last_ten_seconds_like_javas_scale() {
        let mut e = Effects::default();
        assert_eq!(e.night_vision(0.0), 0.0);
        e.add(Effect::NightVision, 0, 201);
        assert_eq!(e.night_vision(0.9), 1.0);
        e.add(Effect::NightVision, 0, INFINITE);
        assert_eq!(e.night_vision(0.5), 1.0);
        e.clear();
        let java = |duration: f32| 0.7 + (duration * std::f32::consts::PI * 0.2).sin() * 0.3;
        e.add(Effect::NightVision, 0, 200);
        for partial in [0.0, 0.25, 0.5, 0.99] {
            assert!((e.night_vision(partial) - java(200.0 - partial)).abs() < 1e-6);
        }
        // A full swing every ten ticks, down to 0.4 (no absolute value).
        let mut e = Effects::default();
        e.add(Effect::NightVision, 0, 193);
        assert!((e.night_vision(0.5) - 1.0).abs() < 1e-5, "{}", e.night_vision(0.5));
        e.add(Effect::NightVision, 0, 198);
        assert!((e.night_vision(0.5) - 0.4).abs() < 1e-5, "{}", e.night_vision(0.5));
        // The lightmap: Night Vision's scale, else Conduit Power's underwater
        // vision, else nothing.
        let mut c = Effects::default();
        c.add(Effect::ConduitPower, 0, 400);
        assert_eq!(c.lightmap_vision(0.0, 0.0), 0.0);
        assert_eq!(c.lightmap_vision(0.0, 0.36), 0.36);
        c.add(Effect::NightVision, 0, 198);
        assert!((c.lightmap_vision(0.5, 1.0) - 0.4).abs() < 1e-5);
        assert_eq!(Effects::default().lightmap_vision(0.0, 1.0), 0.0);
    }

    #[test]
    fn a_lan_guest_keeps_its_darkness_blend_across_snapshots() {
        let mut view = Effects::default();
        let mut host = Effects::default();
        host.add(Effect::Darkness, 0, 260);
        let mut fresh = Effects::deserialize(&host.serialize());
        fresh.keep_client_view(&view, false);
        assert_eq!(fresh.darkness_blend(1.0), 0.0, "given while playing: fades in");
        view = fresh;
        for _ in 0..5 {
            view.tick_client_view();
        }
        let mut fresh = Effects::deserialize(&host.serialize());
        fresh.keep_client_view(&view, false);
        assert!((fresh.darkness_blend(1.0) - 5.0 / 22.0).abs() < 1e-6);
        assert_eq!(fresh.age, 5);
        let mut joined = Effects::deserialize(&host.serialize());
        joined.keep_client_view(&Effects::default(), true);
        assert_eq!(joined.darkness_blend(0.0), 1.0, "shown at once on joining");
    }

    /// `calculateDarknessScale`: `max(0, cos(tickCount * PI * 0.025)) * 0.45
    /// * blend`, a pulse every 80 ticks that rests at 0 half the time.
    #[test]
    fn darkness_pulses_every_eighty_ticks() {
        let tick = 1.0 / TPS;
        let mut e = Effects::deserialize("darkness:0:-1");
        let mut scales = Vec::new();
        for _ in 0..160 {
            e.tick(tick);
            scales.push(e.darkness_scale(0.0));
        }
        // Age 80 and 160: cos(2 PI) and cos(4 PI), the peak.
        assert!((scales[79] - 0.45).abs() < 1e-4 && (scales[159] - 0.45).abs() < 1e-4, "{scales:?}");
        // Age 40: cos(PI) < 0, clamped to 0; ages 21 to 59 are all dark-free.
        assert!(scales[20..59].iter().all(|&s| s == 0.0), "{scales:?}");
        assert!(scales[60..79].windows(2).all(|w| w[0] < w[1]));
        // Partial ticks count back from the age.
        let between = e.darkness_scale(0.5);
        assert!((between - (0.45 * (159.5f32 * std::f32::consts::PI * 0.025).cos()).max(0.0)).abs() < 1e-5);
    }
}
