//! Persistent villagers, POI claims, daily work/rest and atomic merchant transactions.
//! Java 26.3's trades are in `villager_trades` ([`trades`]); offers naming items
//! the game lacks are redrawn like ones Java discards.
use crate::inventory::{Inventory, SLOT_ORDER, SLOTS, Stack, move_into, stack_from_str, stack_to_string};
use crate::item::Item;
use crate::session::events::Trigger;
use crate::world::block::Block;
use glam::{DVec3, IVec3};
use serde_json::{Value, json};
fn hash(mut seed: u64) -> u64 {
    crate::world::noise::splitmix64(&mut seed)
}
use super::{Entities, Mob, MobKind, MobWorld};
#[path = "villager_trades.rs"]
pub mod trades;
use trades::TradeDef;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Profession {
    #[default]
    None,
    Nitwit,
    Farmer,
    Fisherman,
    Shepherd,
    Fletcher,
    Librarian,
    Cartographer,
    Cleric,
    Armorer,
    Weaponsmith,
    Toolsmith,
    Butcher,
    Leatherworker,
    Mason,
}
impl Profession {
    pub const ALL: [Self; 15] = [
        Self::None,
        Self::Nitwit,
        Self::Farmer,
        Self::Fisherman,
        Self::Shepherd,
        Self::Fletcher,
        Self::Librarian,
        Self::Cartographer,
        Self::Cleric,
        Self::Armorer,
        Self::Weaponsmith,
        Self::Toolsmith,
        Self::Butcher,
        Self::Leatherworker,
        Self::Mason,
    ];
    /// v1.0 gap Track 2h: the professions with a job site and a work sound,
    /// in [`Profession::ALL`]'s order.
    pub const WORKERS: [Self; 13] = [
        Self::Farmer,
        Self::Fisherman,
        Self::Shepherd,
        Self::Fletcher,
        Self::Librarian,
        Self::Cartographer,
        Self::Cleric,
        Self::Armorer,
        Self::Weaponsmith,
        Self::Toolsmith,
        Self::Butcher,
        Self::Leatherworker,
        Self::Mason,
    ];

    /// v1.0 gap Track 2h: `VillagerProfession.workSound`, which
    /// `WorkAtPoi.start` plays (`Villager.playWorkSound`); none for the
    /// unemployed and nitwits.
    pub fn work_sound(self) -> Option<&'static str> {
        Some(match self {
            Self::None | Self::Nitwit => return None,
            Self::Farmer => "entity.villager.work_farmer",
            Self::Fisherman => "entity.villager.work_fisherman",
            Self::Shepherd => "entity.villager.work_shepherd",
            Self::Fletcher => "entity.villager.work_fletcher",
            Self::Librarian => "entity.villager.work_librarian",
            Self::Cartographer => "entity.villager.work_cartographer",
            Self::Cleric => "entity.villager.work_cleric",
            Self::Armorer => "entity.villager.work_armorer",
            Self::Weaponsmith => "entity.villager.work_weaponsmith",
            Self::Toolsmith => "entity.villager.work_toolsmith",
            Self::Butcher => "entity.villager.work_butcher",
            Self::Leatherworker => "entity.villager.work_leatherworker",
            Self::Mason => "entity.villager.work_mason",
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "Unemployed",
            Self::Nitwit => "Nitwit",
            Self::Farmer => "Farmer",
            Self::Fisherman => "Fisherman",
            Self::Shepherd => "Shepherd",
            Self::Fletcher => "Fletcher",
            Self::Librarian => "Librarian",
            Self::Cartographer => "Cartographer",
            Self::Cleric => "Cleric",
            Self::Armorer => "Armorer",
            Self::Weaponsmith => "Weaponsmith",
            Self::Toolsmith => "Toolsmith",
            Self::Butcher => "Butcher",
            Self::Leatherworker => "Leatherworker",
            Self::Mason => "Mason",
        }
    }
    pub fn of(b: Block) -> Option<Self> {
        Some(match b.base() {
            b if crate::world::composter::level(b).is_some() => Self::Farmer,
            Block::BARREL => Self::Fisherman,
            Block::LOOM => Self::Shepherd,
            Block::FLETCHING_TABLE => Self::Fletcher,
            Block::LECTERN => Self::Librarian,
            Block::CARTOGRAPHY_TABLE => Self::Cartographer,
            Block::BREWING_STAND => Self::Cleric,
            Block::BLAST_FURNACE | Block::LIT_BLAST_FURNACE => Self::Armorer,
            Block::GRINDSTONE => Self::Weaponsmith,
            Block::SMITHING_TABLE => Self::Toolsmith,
            Block::SMOKER | Block::LIT_SMOKER => Self::Butcher,
            Block::STONECUTTER => Self::Mason,
            // `PoiTypes.CAULDRONS`: empty or holding anything.
            b if crate::world::utilities::cauldron_of(b).is_some() => Self::Leatherworker,
            _ => return None,
        })
    }
}
/// Whether `b` is a village POI the villagers' brains track: a bed's head
/// (`PoiTypes.HOME`), any bell (`MEETING`) or any state of a job site
/// block (`getBlockStates`: every lectern, with or without a book, powered
/// or not; v1.2 Track 6, MOB-05a).
pub fn is_poi(b: Block) -> bool {
    b.is_bed_head() || b.base() == Block::BELL || Profession::of(b).is_some()
}

/// v1.0 Track 6: `Activity.PRE_RAID` and `Activity.RAID`, which
/// `SetRaidStatus` sets and `ResetRaidStatus` clears.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RaidActivity {
    #[default]
    None,
    PreRaid,
    Raid,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offer {
    pub cost: Stack,
    pub second: Option<Stack>,
    pub output: Stack,
    pub uses: u8,
    pub max_uses: u8,
    pub xp: u16,
    pub demand: i16,
    pub multiplier: f32,
}
impl Offer {
    /// The first cost after demand (`MerchantOffer.getCostA` with no special price).
    pub fn price(self) -> Stack {
        self.price_with(0)
    }
    /// `MerchantOffer.getModifiedCostCount`: the base price plus
    /// `max(0, floor(base * demand * priceMultiplier))` plus the special
    /// price difference, clamped once to `1..=max stack`.
    pub fn price_with(self, special: i32) -> Stack {
        let base = self.cost.count as i32;
        let extra = ((base as f32 * self.demand as f32 * self.multiplier).floor() as i32).max(0);
        Stack { count: (base + extra + special).clamp(1, self.cost.item.max_stack() as i32) as u8, ..self.cost }
    }
    /// `MerchantOffer.updateDemand`: `demand + uses - (maxUses - uses)`.
    pub fn update_demand(&mut self) {
        self.demand = self.demand.saturating_add(2 * self.uses as i16 - self.max_uses as i16);
    }
    pub fn stocked(self) -> bool {
        self.uses < self.max_uses
    }
    fn save(self) -> Value {
        json!([
            stack_to_string(Some(self.cost)),
            stack_to_string(self.second),
            stack_to_string(Some(self.output)),
            self.uses,
            self.max_uses,
            self.xp,
            self.demand,
            self.multiplier
        ])
    }
    fn load(v: &Value) -> Option<Self> {
        let a = v.as_array()?;
        if a.len() != 8 {
            return None;
        }
        let out = Self {
            cost: stack_from_str(a[0].as_str()?)??,
            second: stack_from_str(a[1].as_str()?)?,
            output: stack_from_str(a[2].as_str()?)??,
            uses: u8::try_from(a[3].as_u64()?).ok()?,
            max_uses: u8::try_from(a[4].as_u64()?).ok()?,
            xp: u16::try_from(a[5].as_u64()?).ok()?,
            demand: i16::try_from(a[6].as_i64()?).ok()?,
            multiplier: a[7].as_f64()? as f32,
        };
        (out.max_uses > 0
            && out.uses <= out.max_uses
            && out.multiplier.is_finite()
            && (0.0..=1.0).contains(&out.multiplier))
        .then_some(out)
    }
}
/// `Villager.setUnhappy`: 40 ticks of the head shake.
pub const UNHAPPY_TICKS: u8 = 40;

#[derive(Clone, Debug)]
pub struct Villager {
    pub id: u64,
    pub profession: Profession,
    pub level: u8,
    pub xp: u16,
    pub job: Option<IVec3>,
    pub home: Option<IVec3>,
    pub offers: [Option<Offer>; 10],
    pub sleeping: bool,
    pub trading: bool,
    /// v1.0 gap Track 2d: the player trading (`AbstractVillager.tradingPlayer`,
    /// not saved), set with `trading`.
    pub customer: Option<crate::entity::PlayerId>,
    pub goal: Option<DVec3>,
    /// R13b: the Java speed modifier of a walk the brain packages set
    /// (`LocateHidingPlace`'s, the pre-raid walk's); `None` keeps the
    /// game's own walking speeds. Not saved.
    pub(crate) goal_modifier: Option<f32>,
    pub fleeing: bool,
    /// R13b: `NEAREST_HOSTILE`: the hostile's uid and where it stands (the
    /// sense pass keeps the position live). Not saved.
    pub(crate) hostile: Option<(u32, DVec3)>,
    pub(crate) growth: f32,
    pub(crate) active: bool,
    /// Host-only discount retained for compatibility with old saves.
    pub reputation: i16,
    pub(super) last_slept: Option<i64>,
    /// v1.14 Track 4: the game time a player turned it out of bed
    /// (`LAST_WOKEN`), which keeps it up for a while.
    pub(super) last_woken: Option<i64>,
    pub(super) golem_seen: f32,
    /// The 8-slot inventory (`AbstractVillager.inventory`, saved as `food`:
    /// older saves hold only food; v1.0 gap Track 2g adds seeds, wheat and
    /// bone meal).
    pub(super) food: [Option<Stack>; 8],
    pub(super) food_level: u8,
    pub(super) courtship: u16,
    pub(crate) bell_hide: f32,
    /// R13b: `HIDING_PLACE` (`LocateHidingPlace`), whether its walk target
    /// is still set, the ticks spent within 3 blocks of it
    /// (`SetHiddenState`) and whether the raid package (not a bell) hides
    /// it. None is saved, as Java's hiding memories aren't.
    pub(crate) hide_at: Option<IVec3>,
    pub(crate) hide_walk: bool,
    pub(crate) hidden_ticks: u16,
    pub(crate) raid_hide: bool,
    /// v1.0 Track 6: the raid activity `SetRaidStatus` chose (never saved;
    /// Java's brain activities aren't).
    pub raid_activity: RaidActivity,
    /// v1.0 gap Track 2c: the scheduled activity the village pass last
    /// chose, whose look behaviours the brain runs (never saved).
    pub(crate) activity: Activity,
    /// Ticks left of `CelebrateVillagersSurvivedRaid`; 0 when not running.
    pub celebrate: u16,
    /// v1.0 gap Track 7f: Java's `unhappyCounter` (`DATA_UNHAPPY_COUNTER`,
    /// synched to clients, never saved): ticks left of the head shake a
    /// refused trade or a pestered child starts ([`UNHAPPY_TICKS`]);
    /// `Villager.tick` counts it down.
    pub unhappy: u8,
    pub wandering: bool,
    /// Biome variant used by Java 26.3 cartographer predicates.
    pub map_variant: Option<String>,
    pub(super) gossip: super::villager_gossip::Gossip,
    /// Java's `MEETING_POINT` memory: the bell this villager meets at.
    pub meeting: Option<IVec3>,
    /// Java `lastGossipTime` (absolute ticks); gossip waits 1200 ticks.
    pub(super) last_gossip: Option<i64>,
    /// v1.14 Track 8: it traded since its last tick (`lastTradedPlayer`).
    /// Not saved, as in Java.
    pub(super) pleased: bool,
    seed: u64,
    /// Java `lastRestockCheckDay`: the day the last restock check saw.
    restock_day: i64,
    /// Java `numberOfRestocksToday`.
    restocks: u8,
    /// Java `lastRestockGameTime` (absolute ticks).
    last_restock: i64,
    /// v1.0 second gap round R13: the levels whose trade set waits to be
    /// drawn (bit `level - 1`), Java's `offers == null` after a new
    /// profession and the `updateTrades` of a promotion. Drawing needs the
    /// world's random sequences, so [`Entities::fill_trades`] draws them
    /// on the world pass (at once after a trade); saved as `trades_due`.
    pub(crate) trades_due: u8,
    /// R13b: Java's `getOffers` read the due offers while the world's
    /// random sequences weren't at hand, so the world pass draws them
    /// next (and a promotion's `updateTrades`). Not saved.
    pub(crate) offers_wanted: bool,
    /// v1.0 second gap round R13: loaded from a save whose times
    /// (`last_restock`, `slept`, gossip decay) count the day clock; the
    /// village pass moves them onto the game time once, keeping each
    /// interval (saved as `day_clock` until then).
    pub(crate) day_clock: bool,
    /// v1.0 second gap round R13: `POTENTIAL_JOB_SITE` (saved, as Java's
    /// brain memory is): the job site `AcquirePoi` claimed, which becomes
    /// the job site once the villager walks to it.
    pub potential_job: Option<IVec3>,
    /// R13: `GoToPotentialJobSite`'s ticks left while it runs.
    pub(crate) job_walk: Option<i32>,
    /// R13: each `AcquirePoi` instance (potential job site, home, meeting
    /// point; not saved).
    pub(crate) acquire: [super::villager_poi::Acquire; 3],
    /// R13b: `NearestLivingEntitySensor` (`scanRate` 20): ticks to its next
    /// scan (`None` before its first, which comes `nextInt(20)` ticks in)
    /// and the villagers of `NEAREST_LIVING_ENTITIES` from the last, nearest
    /// first. Not saved, as Java's sensors and this memory aren't.
    pub(crate) sense_in: Option<i32>,
    pub(crate) nearest_living: Vec<u32>,
    /// R13b: `NearestBedSensor`'s `batchCache` (positions and when they
    /// expire, in game ticks). Not saved.
    pub(crate) bed_cache: Vec<(IVec3, i64)>,
    /// R13: the dimension of the potential job site, home, meeting point
    /// and job site memories (`GlobalPos`), `None` for this one. A villager
    /// keeps them through a portal; the walk that needs one forgets it
    /// (`SetWalkTargetFromBlockMemory`). Saved as `memory_dims`.
    pub(crate) dims: [Option<crate::world::terrain::Dimension>; 4],
    /// R13: `updateSpecialPrices(tradingPlayer)`: the customer, reputation
    /// and Hero of the Village level the open trade's prices were set
    /// from. Java writes them into each offer's `specialPriceDiff` at
    /// `startTrading` and on `updateTrades`, `catchUpDemand` or new gossip
    /// while trading, and resets them at `stopTrading`; never saved here
    /// (a reload ends the trade).
    pub(crate) special: Option<(super::PlayerId, i16, Option<u8>)>,
    /// v0.15 Track E: players with Hero of the Village and its amplifier,
    /// copied in by the raid tick (not saved); [`Villager::priced_for`]
    /// passes the owner's to [`Villager::priced_with_hero`].
    pub heroes: Vec<(super::PlayerId, u8)>,
    /// v1.0 R17c: on a LAN guest's copy, the first cost's count its host
    /// prices each offer at for that guest (`getCostA`; 0 for none), so the
    /// guest's screen shows its own discounts. Never set on the host.
    pub view_prices: Option<[u8; 10]>,
}
impl Mob {
    /// What a LAN client's trading screen shows: merchant id, profession, level, xp and offers.
    pub fn trade_view(&self) -> Option<Value> {
        let v = self.villager.as_ref()?;
        Some(json!({
            "id": v.id,
            "profession": Profession::ALL.iter().position(|p| *p == v.profession).unwrap_or(0),
            "level": v.level,
            "xp": v.xp,
            "wandering": v.wandering,
            "offers": v.offers.map(|o| o.map(Offer::save)),
        }))
    }
    /// v1.0 R17c: [`Mob::trade_view`] with the first costs `owner` pays
    /// (`prices`), for a LAN guest's screen.
    pub fn trade_view_for(&self, owner: super::PlayerId) -> Option<Value> {
        let mut view = self.trade_view()?;
        let v = self.villager.as_ref()?;
        view["prices"] = json!(v.offers.map(|o| o.map_or(0, |o| v.priced_for(o, owner).count)));
        Some(view)
    }
    /// Applies [`Mob::trade_view`] to a client's copy of the merchant.
    pub fn apply_trade_view(&mut self, t: &Value) {
        let Some(v) = self.villager.as_mut() else { return };
        v.id = t["id"].as_u64().unwrap_or(v.id);
        v.profession =
            t["profession"].as_u64().and_then(|i| Profession::ALL.get(i as usize).copied()).unwrap_or(v.profession);
        v.level = t["level"].as_u64().unwrap_or(1).clamp(1, 5) as u8;
        v.xp = t["xp"].as_u64().unwrap_or(0).min(u16::MAX as u64) as u16;
        v.wandering = t["wandering"] == true;
        if let Some(offers) = t["offers"].as_array() {
            for (slot, o) in v.offers.iter_mut().zip(offers) {
                *slot = Offer::load(o);
            }
        }
        v.view_prices = t["prices"].as_array().map(|p| {
            let mut out = [0; 10];
            for (slot, n) in out.iter_mut().zip(p) {
                *slot = n.as_u64().unwrap_or(0).min(u8::MAX as u64) as u8;
            }
            out
        });
    }
}

impl Villager {
    /// Infection and curing both transfer villager data, trades, XP and
    /// gossip. Inventory and brain memories belong to the old villager.
    pub(super) fn reset_for_conversion(&mut self) {
        *self = Self {
            profession: self.profession,
            level: self.level,
            xp: self.xp,
            map_variant: self.map_variant.take(),
            offers: self.offers,
            trades_due: self.trades_due,
            offers_wanted: self.offers_wanted,
            gossip: std::mem::take(&mut self.gossip),
            ..Self::new(self.id, self.seed)
        };
    }

    /// v1.14 Track 4: `SleepInBed.checkExtraStartConditions`' `LAST_WOKEN`.
    fn just_woken(&self, now: i64) -> bool {
        self.last_woken.is_some_and(|t| (0..super::bedside::UP_AFTER_WAKING).contains(&now.saturating_sub(t)))
    }

    pub fn new(id: u64, seed: u64) -> Self {
        Self {
            id,
            profession: Profession::None,
            level: 1,
            xp: 0,
            job: None,
            home: None,
            offers: [None; 10],
            sleeping: false,
            trading: false,
            customer: None,
            goal: None,
            goal_modifier: None,
            hostile: None,
            fleeing: false,
            seed,
            growth: 0.0,
            active: true,
            reputation: 0,
            last_slept: None,
            last_woken: None,
            golem_seen: 0.0,
            food: [None; 8],
            food_level: 0,
            courtship: 0,
            bell_hide: 0.0,
            hide_at: None,
            hide_walk: false,
            hidden_ticks: 0,
            raid_hide: false,
            raid_activity: RaidActivity::None,
            activity: Activity::Idle,
            celebrate: 0,
            unhappy: 0,
            wandering: false,
            map_variant: None,
            gossip: Default::default(),
            meeting: None,
            last_gossip: None,
            pleased: false,
            restock_day: 0,
            restocks: 0,
            last_restock: 0,
            trades_due: 0,
            offers_wanted: false,
            day_clock: false,
            potential_job: None,
            job_walk: None,
            acquire: Default::default(),
            sense_in: None,
            nearest_living: Vec::new(),
            bed_cache: Vec::new(),
            dims: [None; 4],
            special: None,
            heroes: Vec::new(),
            view_prices: None,
        }
    }
    pub fn observation_for(&self, owner: super::PlayerId) -> Value {
        json!({"id":self.id,"profession":self.profession.name(),"level":self.level,"rank":self.level_name(),"xp":self.xp,
            "job":self.job.map(|p|p.to_array()),"home":self.home.map(|p|p.to_array()),
            "offers":self.offers.iter().enumerate().filter_map(|(i,o)|o.map(|o|json!({"offer":i+1,
                "cost":{"item":o.cost.item.name(),"count":self.priced_for(o,owner).count},"second":o.second.map(|s|json!({"item":s.item.name(),"count":s.count})),"result":{"item":o.output.item.name(),"count":o.output.count,"stack":stack_to_string(Some(o.output))},
                "uses":o.uses,"max_uses":o.max_uses,"stocked":o.stocked(),"villager_xp":o.xp}))).collect::<Vec<_>>()})
    }
    pub fn level_name(&self) -> &'static str {
        ["Novice", "Apprentice", "Journeyman", "Expert", "Master"][(self.level - 1) as usize]
    }
    /// `price` after the reputation discount, for the host.
    pub fn priced(&self, offer: Offer) -> Stack {
        self.priced_for(offer, super::PlayerId::HOST)
    }
    /// Java `getPlayerReputation`: the gossip total (plus the host-only legacy discount).
    pub fn reputation_of(&self, owner: super::PlayerId) -> i16 {
        self.gossip.reputation(owner) + if owner == super::PlayerId::HOST { self.reputation } else { 0 }
    }
    /// What `owner` pays: [`Self::priced_with_hero`] with the owner's Hero of
    /// the Village level, which the raid tick copies into [`Self::heroes`].
    ///
    /// R13: while `owner` trades, the prices stay those `startTrading` set
    /// (a Hero of the Village effect ending, or the trade's own gossip,
    /// changes them only at the next `updateSpecialPrices`).
    pub fn priced_for(&self, offer: Offer, owner: super::PlayerId) -> Stack {
        if let Some(prices) = &self.view_prices
            && let Some(i) = self.offers.iter().position(|o| *o == Some(offer))
            && prices[i] > 0
        {
            return Stack { count: prices[i], ..offer.cost };
        }
        if let Some((p, reputation, hero)) = self.special
            && p == owner
            && self.customer == Some(owner)
        {
            if self.wandering {
                return offer.price();
            }
            return offer.price_with(special_price_diff(offer, reputation as i32, hero));
        }
        let hero = self.heroes.iter().find(|h| h.0 == owner).map(|h| h.1);
        self.priced_with_hero(offer, owner, hero)
    }
    /// R13: the trading player (`setTradingPlayer`): a new customer's prices
    /// are set now (`startTrading`'s `updateSpecialPrices`).
    pub fn set_customer(&mut self, customer: Option<super::PlayerId>) {
        if customer != self.customer {
            self.customer = customer;
            self.special = None;
            self.update_special_prices();
        }
    }
    /// R13: `updateSpecialPrices(tradingPlayer)` while someone trades.
    pub(crate) fn update_special_prices(&mut self) {
        if let Some(p) = self.customer {
            let hero = self.heroes.iter().find(|h| h.0 == p).map(|h| h.1);
            self.special = Some((p, self.reputation_of(p), hero));
        }
    }
    /// Java `updateSpecialPrices` then `getCostA`: the reputation and Hero
    /// of the Village (`hero` is its amplifier) discounts become the offer's
    /// special price difference. Wandering traders have none.
    pub fn priced_with_hero(&self, offer: Offer, owner: super::PlayerId, hero: Option<u8>) -> Stack {
        if self.wandering {
            return offer.price();
        }
        offer.price_with(special_price_diff(offer, self.reputation_of(owner) as i32, hero))
    }
    pub fn set_profession(&mut self, p: Profession) {
        if self.profession != p {
            self.profession = p;
            self.level = 1;
            self.xp = 0;
            self.offers = [None; 10];
            // `setVillagerData`: a new profession nulls the offers.
            self.trades_due = 0;
            self.unlock();
        }
    }
    /// R13: leaving `here` through a portal: its present POI memories
    /// belong to `here`.
    pub(crate) fn tag_memories(&mut self, here: crate::world::terrain::Dimension) {
        use super::villager_poi::{JOB, Memory};
        let present = [
            (Memory::PotentialJob as usize, self.potential_job.is_some()),
            (Memory::Home as usize, self.home.is_some()),
            (Memory::Meeting as usize, self.meeting.is_some()),
            (JOB, self.job.is_some()),
        ];
        for (k, some) in present {
            if some && self.dims[k].is_none() {
                self.dims[k] = Some(here);
            }
        }
    }
    /// R13: arriving in `here`: memories of `here` are local again.
    pub(crate) fn untag_memories(&mut self, here: crate::world::terrain::Dimension) {
        for d in &mut self.dims {
            if *d == Some(here) {
                *d = None;
            }
        }
    }
    /// R13: whether `memory` is of this dimension.
    pub(crate) fn local(&self, memory: super::villager_poi::Memory) -> bool {
        self.dims[memory as usize].is_none()
    }
    /// R13: whether the job site is of this dimension.
    pub(crate) fn job_local(&self) -> bool {
        self.dims[super::villager_poi::JOB].is_none()
    }
    /// The villager type (`VillagerType`), from its biome: `plains` until known.
    pub fn variant(&self) -> &str {
        self.map_variant.as_deref().unwrap_or("plains")
    }
    /// Java `Villager.updateTrades`, due: the current level's trade set
    /// waits for [`Villager::fill_trades`] (a profession with no trades,
    /// the unemployed's and the nitwit's, draws nothing).
    pub(crate) fn unlock(&mut self) {
        if (1..=5).contains(&self.level) {
            self.trades_due |= 1 << (self.level - 1);
        }
    }
    /// v1.0 second gap round R13: `AbstractVillager.addOffersFromTradeSet`
    /// for each due level (lowest first), or the wandering trader's three
    /// sets (`WanderingTrader.updateTrades`). Each set draws from its
    /// world random sequence `minecraft:trade_set/<profession>/level_<n>`
    /// (`trade_set/wandering_trader/{buying,uncommon,common}`), created from
    /// the world seed as Java's `RandomSequences` does:
    /// `addOffersFromItemListingsWithoutDuplicates` takes the level's
    /// `amount` offers, each `remove(nextInt(left))` from the tag's entries,
    /// an entry yielding no offer (wrong villager type, discarded result)
    /// skipped. Offers append after the last one, as Java's list does.
    pub fn fill_trades(&mut self, sequences: &mut crate::world::loot::RandomSequences, world_seed: u64) {
        let due = std::mem::take(&mut self.trades_due);
        if due == 0 {
            return;
        }
        // `updateTrades` ends with `updateSpecialPrices(tradingPlayer)`.
        self.update_special_prices();
        let variant = self.variant().to_owned();
        if self.wandering {
            for (set, amount, defs) in trades::WANDERING {
                let key = format!("minecraft:trade_set/wandering_trader/{set}");
                self.draw_set(sequences.get(world_seed, &key), defs.iter().collect(), amount as usize, &variant);
            }
            return;
        }
        let profession = self.profession;
        if matches!(profession, Profession::None | Profession::Nitwit) {
            return;
        }
        for level in 1..=5u8 {
            if due & (1 << (level - 1)) == 0 {
                continue;
            }
            let defs: Vec<&TradeDef> =
                trades::TRADES.iter().filter(|(p, l, _)| *p == profession && *l == level).map(|(_, _, d)| d).collect();
            let key = format!("minecraft:trade_set/{}/level_{level}", profession.name().to_ascii_lowercase());
            self.draw_set(sequences.get(world_seed, &key), defs, trades::amount(profession, level), &variant);
        }
    }
    fn draw_set(
        &mut self,
        rng: &mut crate::world::loot::Xoroshiro,
        mut left: Vec<&TradeDef>,
        want: usize,
        variant: &str,
    ) {
        use crate::world::loot::Random;
        let mut found = 0;
        while found < want && !left.is_empty() {
            let d = left.remove(rng.bounded(left.len() as u32) as usize);
            if let Some(offer) = d.offer(rng, variant) {
                self.push_offer(offer);
                found += 1;
            }
        }
    }
    /// Appends after the last offer; offers past the tenth are dropped.
    pub(super) fn push_offer(&mut self, offer: Offer) {
        let next = self.offers.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
        if let Some(slot) = self.offers.get_mut(next) {
            *slot = Some(offer);
        }
    }
    /// Java `shouldRestock` and `restock`, run when `WorkAtPoi` starts at
    /// the job site (`now` is the absolute tick, `day` the day number). A
    /// new day (12000 ticks since the last restock, or a later day) first
    /// catches up the demand updates missed that day (`catchUpDemand`).
    /// Then a restock needs a used offer and either no restock yet today or
    /// fewer than two and 2400 ticks since the last.
    /// R13b: whether [`Villager::restock`] reads the offers (`getOffers`):
    /// on a new day (`catchUpDemand`), or when a restock is allowed
    /// (`needsToRestock` after `allowedToRestock`).
    pub fn restock_reads_offers(&self, now: i64, day: i64) -> bool {
        let new_day = now > self.last_restock + 12000 || self.restock_day > 0 && day > self.restock_day;
        new_day || self.restocks == 0 || self.restocks < 2 && now > self.last_restock + 2400
    }

    pub fn restock(&mut self, now: i64, day: i64) -> bool {
        let mut new_day = now > self.last_restock + 12000;
        new_day |= self.restock_day > 0 && day > self.restock_day;
        self.restock_day = day;
        if new_day {
            self.last_restock = now;
            self.catch_up_demand();
            self.restocks = 0;
            // `catchUpDemand` ends with `updateSpecialPrices(tradingPlayer)`.
            self.update_special_prices();
        }
        let allowed = self.restocks == 0 || self.restocks < 2 && now > self.last_restock + 2400;
        if !allowed || !self.offers.iter().flatten().any(|o| o.uses > 0) {
            return false;
        }
        for o in self.offers.iter_mut().flatten() {
            o.update_demand();
            o.uses = 0;
        }
        self.last_restock = now;
        self.restocks += 1;
        true
    }
    /// Java `catchUpDemand`: the restocks a day missed still update demand.
    fn catch_up_demand(&mut self) {
        let missed = 2 - self.restocks.min(2) as i32;
        if missed > 0 {
            for o in self.offers.iter_mut().flatten() {
                o.uses = 0;
            }
        }
        for _ in 0..missed {
            for o in self.offers.iter_mut().flatten() {
                o.update_demand();
            }
        }
    }
    /// All costs and the result must fit on a scratch inventory before any state changes.
    pub fn trade(&mut self, index: usize, inv: &mut Inventory) -> Result<u32, &'static str> {
        self.trade_for(index, inv, super::PlayerId::HOST)
    }
    pub fn trade_for(
        &mut self,
        index: usize,
        inv: &mut Inventory,
        owner: super::PlayerId,
    ) -> Result<u32, &'static str> {
        let mut slots = inv.slots;
        let mut payment = self.payment_from_inventory(index, &mut slots, owner)?;
        let output = self.offers[index].unwrap().output;
        if move_into(output, &mut slots, &SLOT_ORDER).is_some() {
            return Err("inventory full");
        }
        let (_, xp) = self.take_from_payment(&mut payment, Some(index), owner).ok_or("missing trade payment")?;
        inv.slots = slots;
        Ok(xp)
    }

    /// Reserve the two costs for one specific offer on a scratch inventory.
    /// The caller discards the scratch slots on any error, including a
    /// result that doesn't fit. Both costs draw from the same shrinking set.
    pub(crate) fn payment_from_inventory(
        &self,
        index: usize,
        slots: &mut [Option<Stack>; SLOTS],
        owner: super::PlayerId,
    ) -> Result<[Option<Stack>; 2], &'static str> {
        let offer = self.offers.get(index).copied().flatten().ok_or("no such offer")?;
        if !offer.stocked() {
            return Err("offer out of stock");
        }
        // An explorer map whose destination `prepare_merchant_maps` hasn't
        // found yet (an offer unlocked while the screen was open) isn't sold.
        if !map_ready(offer.output) {
            return Err("map not ready");
        }
        let mut payment = [Some(self.priced_for(offer, owner)), offer.second];
        for cost in payment.iter_mut().flatten() {
            // Each cost must fit in one payment slot. Named and plain
            // items can both pay it, but can't be combined in that slot.
            let stack = slots
                .iter()
                .flatten()
                .find(|s| {
                    pays(s, cost)
                        && (1..=s.max()).contains(&cost.count)
                        && slots
                            .iter()
                            .flatten()
                            .filter(|t| t.stacks_with(s) && t.count <= t.max())
                            .map(|t| u16::from(t.count))
                            .sum::<u16>()
                            >= u16::from(cost.count)
                })
                .copied()
                .ok_or("missing trade payment")?;
            *cost = Stack { count: cost.count, ..stack };
            let mut left = cost.count;
            for slot in slots.iter_mut() {
                if let Some(s) = *slot
                    && s.stacks_with(cost)
                    && (1..=s.max()).contains(&s.count)
                {
                    let n = left.min(s.count);
                    *slot = s.with_count(s.count - n);
                    left -= n;
                    if left == 0 {
                        break;
                    }
                }
            }
        }
        Ok(payment)
    }

    /// v1.0 R17c: `MerchantOffer.satisfiedBy(buyA, buyB)` for offer
    /// `index` at `owner`'s price: `a` is the first cost's item with at
    /// least its price (`getModifiedCostCount`), and `b` the second cost
    /// (or empty when the offer has none).
    pub fn satisfied_by(&self, index: usize, a: Option<Stack>, b: Option<Stack>, owner: super::PlayerId) -> bool {
        let Some(offer) = self.offers.get(index).copied().flatten() else { return false };
        let price = self.priced_for(offer, owner);
        if !a.is_some_and(|a| pays(&a, &price) && a.count >= price.count) {
            return false;
        }
        match offer.second {
            None => b.is_none(),
            Some(cost) => b.is_some_and(|b| pays(&b, &cost) && b.count >= cost.count),
        }
    }

    /// v1.0 R17c: `MerchantOffers.getRecipeFor(buyA, buyB, selectionHint)`
    /// over the offers in list order (the array's filled entries): a hint
    /// past the first offer checks only that offer; the first offer's (or
    /// none) checks them all.
    fn recipe_for(
        &self,
        a: Option<Stack>,
        b: Option<Stack>,
        hint: Option<usize>,
        owner: super::PlayerId,
    ) -> Option<usize> {
        let list: Vec<usize> = (0..self.offers.len()).filter(|&i| self.offers[i].is_some()).collect();
        match hint.and_then(|h| list.iter().position(|&i| i == h)) {
            Some(pos) if pos > 0 => self.satisfied_by(list[pos], a, b, owner).then_some(list[pos]),
            _ => list.into_iter().find(|&i| self.satisfied_by(i, a, b, owner)),
        }
    }

    /// v1.0 R17c: `MerchantContainer.updateSellItem` for the payment slots
    /// `payment` and selection hint `hint`: the active offer (with whether
    /// it is paid by the slots swapped) and the result slot's stack. An
    /// out-of-stock offer stays active with no result; an explorer map
    /// still looking for its destination sells nothing yet.
    pub fn sell_item(
        &self,
        payment: [Option<Stack>; 2],
        hint: Option<usize>,
        owner: super::PlayerId,
    ) -> (Option<(usize, bool)>, Option<Stack>) {
        let (a, b) = if payment[0].is_none() { (payment[1], None) } else { (payment[0], payment[1]) };
        if a.is_none() {
            return (None, None);
        }
        let sells = |i: usize| self.offers[i].is_some_and(|o| o.stocked() && map_ready(o.output));
        let first = self.recipe_for(a, b, hint, owner);
        if let Some(i) = first.filter(|&i| sells(i)) {
            return (Some((i, false)), self.offers[i].map(|o| o.output));
        }
        match self.recipe_for(b, a, hint, owner) {
            Some(i) if sells(i) => (Some((i, true)), self.offers[i].map(|o| o.output)),
            _ => (first.map(|i| (i, false)), None),
        }
    }

    /// v1.0 R17c: `MerchantResultSlot.onTake`: the payment slots pay for
    /// the active offer (`offer.take(buyA, buyB) || offer.take(buyB,
    /// buyA)`, each shrinking by the price), then `notifyTrade`. Returns
    /// the result and the experience orb's size, or `None` when the slots
    /// don't buy anything.
    pub fn take_from_payment(
        &mut self,
        payment: &mut [Option<Stack>; 2],
        hint: Option<usize>,
        owner: super::PlayerId,
    ) -> Option<(Stack, u32)> {
        let (Some((index, _)), Some(result)) = self.sell_item(*payment, hint, owner) else { return None };
        let offer = self.offers[index]?;
        let price = self.priced_for(offer, owner);
        let [x, y] = *payment;
        let (pa, pb) = if self.satisfied_by(index, x, y, owner) {
            (0, 1)
        } else if self.satisfied_by(index, y, x, owner) {
            (1, 0)
        } else {
            return None;
        };
        let shrink = |slot: &mut Option<Stack>, n: u8| {
            if let Some(s) = slot {
                s.count -= n.min(s.count);
                if s.count == 0 {
                    *slot = None;
                }
            }
        };
        shrink(&mut payment[pa], price.count);
        if let Some(cost) = offer.second {
            shrink(&mut payment[pb], cost.count);
        }
        Some((result, self.notify_trade(index, owner)))
    }

    /// `AbstractVillager.notifyTrade` and `rewardTradeXp` after offer
    /// `index` was paid for: a use, the trading gossip, the villager's
    /// experience and promotion. Returns the experience orb's size.
    fn notify_trade(&mut self, index: usize, owner: super::PlayerId) -> u32 {
        let offer = self.offers[index].expect("a paid offer");
        self.offers[index].as_mut().unwrap().uses += 1;
        if self.wandering {
            return 3 + (hash(self.seed ^ self.offers[index].unwrap().uses as u64) % 4) as u32;
        }
        // Java's `TRADE` reputation event: two trading gossip.
        self.gossip.add(owner, super::villager_gossip::TRADING, 2);
        self.xp = self.xp.saturating_add(offer.xp);
        // Java 26.3 `rewardTradeXp`: crossing the level's threshold promotes
        // at once (`increaseMerchantCareer`) and adds 5 XP to the orb; the
        // caller grants the Regeneration (`Entities::trade_for`).
        let promoted = self.level < 5 && self.xp >= LEVEL_XP[self.level as usize];
        if promoted {
            self.level += 1;
            self.unlock();
            // R13b: `increaseMerchantCareer` draws the new level's set at once.
            self.offers_wanted = true;
        }
        3 + (hash(self.seed ^ self.xp as u64 ^ self.offers[index].unwrap().uses as u64) % 4) as u32
            + if promoted { 5 } else { 0 }
    }
}

/// Whether `stack` is the item a cost asks for (`ItemCost.test`): the same
/// item and enchantments, undamaged.
pub fn pays(stack: &Stack, cost: &Stack) -> bool {
    stack.item == cost.item && stack.enchants == cost.enchants && stack.damage == 0
}

/// Whether an offer's result can be handed over: an explorer map needs its
/// destination first ([`Entities::prepare_merchant_maps`]).
pub fn map_ready(output: Stack) -> bool {
    !(output.item.is_map() && output.item != Item::MAP && output.map_id.is_none())
}

/// Java `Villager.updateSpecialPrices` for one offer: `-floor(reputation *
/// priceMultiplier)` when the reputation is not zero, and for Hero of the
/// Village `-max(floor((0.3 + 0.0625 * amplifier) * base cost), 1)`.
pub fn special_price_diff(offer: Offer, reputation: i32, hero: Option<u8>) -> i32 {
    let mut diff = 0;
    if reputation != 0 {
        diff -= (reputation as f32 * offer.multiplier).floor() as i32;
    }
    diff -= super::raid::hero_price_cut(offer.cost.count, hero);
    diff
}

/// v1.0 second gap round R13: where a POI record comes in Java's
/// `PoiManager.getInSquare` stream around `center` (`radius` blocks):
/// chunks from the square's lowest corner with x fastest
/// (`ChunkPos.rangeClosed`), each chunk's sections bottom to top, and in a
/// section the type's `HashSet<PoiRecord>` in bucket order (`PoiRecord`
/// hashes by `BlockPos.hashCode`; `same_type_in_section` records of the
/// type in that section size the table, 16 buckets doubling past three
/// quarters full). Records in one bucket keep insertion order in Java;
/// here they fall back to their position. Smaller sorts first.
pub(crate) fn poi_stream_order(
    center: IVec3,
    radius: i32,
    p: IVec3,
    same_type_in_section: usize,
) -> (i32, i32, i32, u32, [i32; 3]) {
    let chunk_radius = radius.div_euclid(16) + 1;
    let (cx, cz) = (center.x.div_euclid(16), center.z.div_euclid(16));
    let (px, pz) = (p.x.div_euclid(16), p.z.div_euclid(16));
    let h = (p.y.wrapping_add(p.z.wrapping_mul(31))).wrapping_mul(31).wrapping_add(p.x);
    let spread = (h ^ ((h as u32) >> 16) as i32) as u32;
    let mut cap = 16usize;
    while same_type_in_section > cap * 3 / 4 {
        cap *= 2;
    }
    (pz - (cz - chunk_radius), px - (cx - chunk_radius), p.y.div_euclid(16), spread & (cap as u32 - 1), [p.y, p.z, p.x])
}

/// R13b: the HOME POIs (bed heads) within `radius` blocks of `center`
/// (`distSqr`) in Java's `PoiManager.getInRange` stream order.
pub(crate) fn homes_in_range<W: MobWorld + ?Sized>(world: &W, center: IVec3, radius: i32) -> Vec<IVec3> {
    let mut all: Vec<IVec3> = Vec::new();
    world.village_pois(&mut |p, b| {
        if b.is_bed_head() {
            all.push(p);
        }
    });
    let section = |p: IVec3| p.div_euclid(IVec3::splat(16));
    let mut found: Vec<_> = all
        .iter()
        .copied()
        .filter(|&p| block_dist_sqr(p, center) <= i64::from(radius) * i64::from(radius))
        .map(|p| {
            let n = all.iter().filter(|&&q| section(q) == section(p)).count();
            (poi_stream_order(center, radius, p, n), p)
        })
        .collect();
    found.sort_by_key(|&(order, _)| order);
    found.into_iter().map(|(_, p)| p).collect()
}

/// R13b: the batch `NearestBedSensor` and `SetClosestHomeAsWalkTarget`
/// path to: the homes of `stream` its cache doesn't hold, each counted
/// (`triedCount`) and, while the count is under five, taken and cached
/// until `last_update + 40`. Returns the batch and the count.
pub(crate) fn home_batch(stream: &[IVec3], cache: &mut Vec<(IVec3, i64)>, last_update: i64) -> (Vec<IVec3>, u32) {
    let mut tried = 0;
    let mut batch = Vec::new();
    for &p in stream {
        if cache.iter().any(|&(q, _)| q == p) {
            continue;
        }
        tried += 1;
        if tried >= 5 {
            continue;
        }
        cache.push((p, last_update + 40));
        batch.push(p);
    }
    (batch, tried)
}

/// `BlockPos.distSqr` between block positions.
pub(crate) fn block_dist_sqr(a: IVec3, b: IVec3) -> i64 {
    (a - b).as_i64vec3().length_squared()
}

/// `PoiTypes.MEETING`'s tickets: villagers that can share one bell.
pub const MEETING_TICKETS: u8 = 32;
/// `getMeetPackage`: villagers walk until this close to their bell.
const MEETING_CLOSE: f64 = 6.0;
/// `WorkAtPoi.CHECK_COOLDOWN` (ticks) and `DISTANCE` (blocks from the
/// job site's centre).
pub const WORK_CHECK_COOLDOWN: i64 = 300;
pub const WORK_DISTANCE: f64 = 1.73;

/// The villager brain activities the schedules choose between.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    Idle,
    Work,
    Meet,
    Rest,
    Play,
}
/// Java 26.3's `timeline/villager_schedule.json`: each track's keyframes
/// (tick of the day, activity); an activity lasts until the next keyframe,
/// and the last one wraps past midnight to the first.
pub const ADULT_SCHEDULE: [(u32, Activity); 5] = [
    (10, Activity::Idle),
    (2000, Activity::Work),
    (9000, Activity::Meet),
    (11000, Activity::Idle),
    (12000, Activity::Rest),
];
pub const BABY_SCHEDULE: [(u32, Activity); 5] = [
    (10, Activity::Idle),
    (3000, Activity::Play),
    (6000, Activity::Idle),
    (10000, Activity::Play),
    (12000, Activity::Rest),
];
/// The scheduled activity at `tick` (0..24000) of the day.
pub fn schedule_activity(tick: u32, baby: bool) -> Activity {
    let track = if baby { &BABY_SCHEDULE } else { &ADULT_SCHEDULE };
    track.iter().rev().find(|(at, _)| *at <= tick).unwrap_or(&track[track.len() - 1]).1
}

/// `VillagerData.NEXT_LEVEL_XP_THRESHOLDS`: the XP that ends each level.
pub const LEVEL_XP: [u16; 5] = [0, 10, 70, 150, 250];

/// The tag filters which of the existing home POIs can be used for sleep.
/// Adding a block to it doesn't register a POI.
pub(super) fn sleepable(b: crate::world::block::Block) -> bool {
    use crate::datapack::game_tags::{BlockTag, block_or};
    block_or(BlockTag::VillagersCanSleepOnBed, b, || b.is_bed())
}

/// The step from a bed's head half `head` to its foot half, `None` if the
/// foot cannot be found.
pub(super) fn toward_foot<W: crate::physics::BlockSource + ?Sized>(world: &W, head: IVec3) -> Option<IVec3> {
    let half = world.block(head)?;
    let color = half.bed_color()?;
    // v1.2 Track 8: either foot state of the colour (facing kept or not).
    let is_foot = |b: crate::world::block::Block| b.bed_color() == Some(color) && !b.is_bed_head();
    match crate::world::bed_facing::facing(half) {
        Some(f) => Some(-f.offset()).filter(|o| world.block(head + *o).is_some_and(is_foot)),
        None => crate::world::block::Facing::ALL
            .into_iter()
            .map(crate::world::block::Facing::offset)
            .find(|o| o.y == 0 && world.block(head + *o).is_some_and(is_foot)),
    }
}

/// Where a villager asleep in the bed whose head half is `head` lies: the
/// head half's centre, on top of the mattress.
pub(super) fn lies_at(head: IVec3) -> DVec3 {
    DVec3::new(head.x as f64 + 0.5, head.y as f64 + crate::world::block::Block::BED_FOOT.height(), head.z as f64 + 0.5)
}

/// Where a sleeping villager lies ([`lies_at`]), turned so the body stretches toward the
/// foot (Java's `SLEEPING` pose; the renderer lays the head toward the pillow).
fn bed_pose<W: MobWorld + ?Sized>(world: &W, head: IVec3) -> Option<(DVec3, f32)> {
    let toward = toward_foot(world, head)?;
    // The model lies with its head along (-sin yaw, cos yaw); the pillow end is away from the foot.
    Some((lies_at(head), (toward.x as f32).atan2(-(toward.z as f32))))
}
impl Entities {
    /// Resolve deferred exploration modifiers before the merchant screen opens.
    pub fn prepare_merchant_maps(&mut self, world: &mut crate::world::World, id: u64) {
        // R13: offers still due are drawn before the screen reads them
        // (R13b: `mobInteract`'s `getOffers`, after any asked for before).
        self.fill_trades(world);
        if let Some(i) = self.mobs.iter().position(|m| m.alive() && m.villager.as_ref().is_some_and(|v| v.id == id)) {
            self.lend_sequences(world);
            self.read_offers(i);
            self.return_sequences(world);
        }
        let Some(m) = self.mobs.iter_mut().find(|m| m.villager.as_ref().is_some_and(|v| v.id == id)) else { return };
        let v = m.villager.as_mut().unwrap();
        if v.map_variant.is_none() {
            v.map_variant = Some(map_variant(world.generator.surface_biome(m.pos.x as i32, m.pos.z as i32)).into());
        }
        for slot in &mut v.offers {
            if let Some(offer) = slot
                && offer.output.item.is_map()
                && offer.output.item != Item::MAP
                && offer.output.map_id.is_none()
            {
                if !trades::map_allowed(offer.output.item, v.map_variant.as_deref().unwrap_or("plains")) {
                    *slot = None;
                    continue;
                }
                if let Some(stack) =
                    world.maps.explorer(&world.generator, m.pos.floor().as_ivec3(), offer.output.item, 100)
                {
                    offer.output = stack;
                } else {
                    *slot = None;
                }
            }
        }
    }
    /// v1.0 second gap round R13: draws every loaded merchant's due trade
    /// sets ([`Villager::fill_trades`]) from the world's random sequences.
    /// The world pass runs it each tick, the trading paths after a trade
    /// (a promotion's `updateTrades` is immediate in Java).
    pub fn fill_trades(&mut self, world: &mut crate::world::World) {
        let seed = world.generator.seed;
        for m in &mut self.mobs {
            // A zombie villager keeps its profession but has no offers.
            // R13b: only offers a `getOffers` already asked for.
            if matches!(m.kind, MobKind::Villager | MobKind::WanderingTrader)
                && m.alive()
                && let Some(v) = m.villager.as_mut().filter(|v| v.offers_wanted)
            {
                v.offers_wanted = false;
                v.fill_trades(&mut world.loot_sequences, seed);
            }
        }
    }

    /// R13b: Java's `getOffers` on mob `i`: due offers are drawn now from
    /// the sequences `update_world` lent the entity pass, or marked for the
    /// world pass when they aren't at hand.
    pub(super) fn read_offers(&mut self, i: usize) {
        let Some(v) = self.mobs.get_mut(i).and_then(|m| m.villager.as_mut()) else { return };
        if v.trades_due == 0 {
            return;
        }
        match &mut self.trade_sequences {
            Some((sequences, seed)) => {
                v.offers_wanted = false;
                v.fill_trades(sequences, *seed);
            }
            None => v.offers_wanted = true,
        }
    }

    /// R13b: lends the world's random sequences to the entity pass.
    pub(crate) fn lend_sequences(&mut self, world: &mut crate::world::World) {
        self.trade_sequences = Some((std::mem::take(&mut world.loot_sequences), world.generator.seed));
    }

    /// R13b: returns what [`Entities::lend_sequences`] lent.
    pub(crate) fn return_sequences(&mut self, world: &mut crate::world::World) {
        if let Some((sequences, _)) = self.trade_sequences.take() {
            world.loot_sequences = sequences;
        }
    }
    pub fn merchant(&self, id: u64) -> Option<&Mob> {
        self.mobs.iter().find(|m| m.alive() && m.villager.as_ref().is_some_and(|v| v.id == id))
    }
    /// Java `AbstractVillager.stillValid`: alive, able to trade, and its box
    /// within `range` of the eye.
    pub fn merchant_in_reach(&self, id: u64, eye: DVec3, range: f64) -> bool {
        self.reachable_merchant(id, eye, range).is_some()
    }
    pub(crate) fn reachable_merchant(&self, id: u64, eye: DVec3, range: f64) -> Option<&Villager> {
        let m = self.merchant(id)?;
        let (min, max) = m.aabb();
        let v = m.villager.as_deref()?;
        (matches!(m.kind, MobKind::Villager | MobKind::WanderingTrader)
            && crate::physics::box_distance_squared(eye, min, max) < range * range
            && m.age >= 0
            && !v.sleeping)
            .then_some(v)
    }
    /// v1.4: what merchant `id`'s offer `index` gives.
    pub fn trade_output(&self, id: u64, index: usize) -> Option<Stack> {
        Some(self.merchant(id)?.villager.as_ref()?.offers.get(index)?.as_ref()?.output)
    }
    pub fn trade_for(
        &mut self,
        id: u64,
        index: usize,
        inv: &mut Inventory,
        owner: super::PlayerId,
    ) -> Result<u32, &'static str> {
        let m = self
            .mobs
            .iter_mut()
            .find(|m| m.alive() && m.villager.as_ref().is_some_and(|v| v.id == id))
            .ok_or("villager gone")?;
        if !matches!(m.kind, MobKind::Villager | MobKind::WanderingTrader)
            || m.age < 0
            || m.villager.as_ref().unwrap().sleeping
        {
            return Err("villager cannot trade now");
        }
        let v = m.villager.as_mut().unwrap();
        if v.customer.is_some_and(|customer| customer != owner) {
            return Err("villager is trading with another player");
        }
        let level = v.level;
        let traded = v.trade_for(index, inv, owner);
        // R16c: this path puts the offer's payment in and takes the result
        // in one go: `notifyTradeUpdated` for the payment (yes, or no when
        // it can't be paid), then `notifyTrade` for a trade made.
        self.notify_trade_updated(id, traded.is_ok());
        if traded.is_ok() {
            self.notify_trade(id);
        }
        let m =
            self.mobs.iter_mut().find(|m| m.villager.as_ref().is_some_and(|v| v.id == id)).ok_or("villager gone")?;
        let xp = traded?;
        m.villager.as_mut().unwrap().pleased = m.kind == MobKind::Villager;
        m.reports.push((owner, Trigger::VillagerTrade.entity(m.subject())));
        // `rewardTradeXp`: a promotion comes with Regeneration for 200 ticks.
        if m.kind == MobKind::Villager && m.villager.as_ref().unwrap().level > level {
            m.effects.add(crate::simulation::effects::Effect::Regeneration, 0, 200);
        }
        Ok(xp)
    }
    /// v1.0 R17c: taking merchant `id`'s result slot (`MerchantResultSlot.onTake`)
    /// with `owner`'s payment slots ([`Villager::take_from_payment`]): the
    /// result and the experience orb, with `rewardTradeXp`'s Regeneration
    /// on a promotion.
    pub fn take_trade(
        &mut self,
        id: u64,
        payment: &mut [Option<Stack>; 2],
        hint: Option<usize>,
        owner: super::PlayerId,
    ) -> Option<(Stack, u32)> {
        let m = self.mobs.iter_mut().find(|m| m.alive() && m.villager.as_ref().is_some_and(|v| v.id == id))?;
        if !matches!(m.kind, MobKind::Villager | MobKind::WanderingTrader)
            || m.age < 0
            || m.villager.as_ref().unwrap().sleeping
        {
            return None;
        }
        let v = m.villager.as_mut().unwrap();
        let level = v.level;
        let taken = v.take_from_payment(payment, hint, owner)?;
        v.pleased = m.kind == MobKind::Villager;
        m.reports.push((owner, Trigger::VillagerTrade.entity(m.subject())));
        // R16c: `notifyTrade` holds the next call (and trade sound) off.
        let interval = super::mob_steps::ambient_interval(m.kind, false);
        m.ambient_time = -interval;
        if m.kind == MobKind::Villager && m.villager.as_ref().unwrap().level > level {
            m.effects.add(crate::simulation::effects::Effect::Regeneration, 0, 200);
        }
        Some(taken)
    }
    /// R16c: `AbstractVillager.notifyTradeUpdated`, as the merchant
    /// screen's payment slots change: once its ambient time is 20 ticks
    /// past the last call, `makeSound(getTradeUpdatedSound)` (a villager's
    /// or wandering trader's yes when the result slot holds a trade, else
    /// its no) and the ambient time starts over.
    pub fn notify_trade_updated(&mut self, id: u64, valid: bool) {
        let Some(m) = self.mobs.iter_mut().find(|m| m.alive() && m.villager.as_ref().is_some_and(|v| v.id == id))
        else {
            return;
        };
        let interval = super::mob_steps::ambient_interval(m.kind, false);
        if m.ambient_time <= -interval + 20 {
            return;
        }
        m.ambient_time = -interval;
        let sound = match (m.kind == MobKind::WanderingTrader, valid) {
            (false, false) => super::MobSound::VillagerNo(m.age < 0),
            (false, true) => m.voice_cue(crate::event_cues::Cue::VillagerYes),
            (true, true) => m.voice_cue(crate::event_cues::Cue::WanderingTraderYes),
            (true, false) => m.voice_cue(crate::event_cues::Cue::WanderingTraderNo),
        };
        let pos = m.pos;
        if !m.silent() {
            self.pending_sounds.push(super::EntityEvent::Sound { sound, pos });
        }
    }

    /// R16c: `AbstractVillager.notifyTrade`'s reset of the ambient time.
    pub fn notify_trade(&mut self, id: u64) {
        if let Some(m) = self.mobs.iter_mut().find(|m| m.villager.as_ref().is_some_and(|v| v.id == id)) {
            m.ambient_time = -super::mob_steps::ambient_interval(m.kind, false);
        }
    }

    pub fn target_merchant(&self, world: &crate::world::World, eye: DVec3, dir: DVec3, reach: f64) -> Option<u64> {
        let m = &self.mobs[self.target_villager(world, eye, dir, reach)?];
        let v = m.villager.as_ref()?;
        (m.age >= 0 && !v.sleeping).then_some(v.id)
    }

    /// v1.0 gap Track 7f: `Villager.mobInteract` on a villager child (not
    /// asleep and not trading): it shakes its head (`setUnhappy`) and the
    /// use is spent. Returns whether a child was there.
    pub fn pester_child(&mut self, world: &crate::world::World, eye: DVec3, dir: DVec3, reach: f64) -> bool {
        let Some(i) = self.target_villager(world, eye, dir, reach) else { return false };
        let m = &mut self.mobs[i];
        let Some(v) = m.villager.as_mut().filter(|v| !v.sleeping && !v.trading) else { return false };
        if m.kind != MobKind::Villager || m.age >= 0 {
            return false;
        }
        v.unhappy = UNHAPPY_TICKS;
        // v1.0 gap Track 8f: `setUnhappy` says no.
        let pos = m.pos;
        if !m.silent() {
            self.pending_sounds.push(super::EntityEvent::Sound { sound: super::MobSound::VillagerNo(true), pos });
        }
        true
    }

    /// v1.0 gap Track 7f: `Villager.mobInteract`'s refusal when it has no
    /// offers (`setUnhappy` for the main hand): the villager shakes its
    /// head. Wandering traders never do (their `mobInteract` doesn't).
    pub fn refuse_trade(&mut self, id: u64) {
        if let Some(m) =
            self.mobs.iter_mut().find(|m| m.alive() && m.villager.as_ref().is_some_and(|v| v.id == id && !v.trading))
            && m.kind == MobKind::Villager
        {
            m.villager.as_mut().unwrap().unhappy = UNHAPPY_TICKS;
            // v1.0 gap Track 8f: `setUnhappy` says no.
            let (pos, baby) = (m.pos, m.age < 0);
            if !m.silent() {
                self.pending_sounds.push(super::EntityEvent::Sound { sound: super::MobSound::VillagerNo(baby), pos });
            }
        }
    }

    /// The villager or wandering trader the eye's ray reaches first, not
    /// behind a block.
    fn target_villager(&self, world: &crate::world::World, eye: DVec3, dir: DVec3, reach: f64) -> Option<usize> {
        let (i, t) = self.raycast(eye, dir, reach)?;
        // Use the shared voxel ray to prevent trading through walls.
        if world.raycast(eye, dir, reach).is_some_and(|h| {
            let hit = if world.get_block(h.0).is_some_and(|b| b.kind() == crate::world::block::RenderKind::Shaped) {
                crate::physics::ray_shape(world, h.0, eye, dir).map(|(hit, _)| hit)
            } else {
                crate::physics::ray_aabb(eye, dir, h.0.as_dvec3(), h.0.as_dvec3() + 1.0)
            };
            hit.is_some_and(|hit| hit < t)
        }) {
            return None;
        }
        let m = &self.mobs[i];
        (matches!(m.kind, MobKind::Villager | MobKind::WanderingTrader) && m.villager.is_some()).then_some(i)
    }
    /// v0.15 Track G: spawns each generation 4 village resident (Java's
    /// villager, cat, iron golem, animal and camel spawn pieces) once, when
    /// its cell ticks. The spawn cell joins `villager_births`, which is
    /// saved, so a resident never respawns; zombie villagers wait out
    /// Peaceful. Armor stands (the taiga armorer's) are not spawned.
    pub(super) fn populate_village_residents<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        difficulty: crate::simulation::difficulty::Difficulty,
    ) {
        use crate::world::village::Resident as R;
        let mut due = Vec::new();
        // R8c: generation 7's with their chunk (Java's `postProcess`).
        let with_chunk = world.structure_entities_with_chunk();
        let ready = |p: IVec3| if with_chunk { world.loaded(p) } else { world.entity_ticking(p) };
        world.village_residents(&mut |p, r| {
            if !self.villager_births.contains(&p) && ready(p) {
                due.push((p, r));
            }
        });
        for (p, r) in due {
            let kind = match r {
                R::Villager { .. } => MobKind::Villager,
                R::ZombieVillager { .. } => MobKind::ZombieVillager,
                R::Cat(_) => MobKind::Cat,
                R::IronGolem => MobKind::IronGolem,
                R::Cow => MobKind::Cow,
                R::Pig => MobKind::Pig,
                R::Sheep => MobKind::Sheep,
                R::Horse(_) => MobKind::Horse,
                R::Camel => MobKind::Camel,
                R::ArmorStand => {
                    self.villager_births.insert(p);
                    continue;
                }
                R::PosedArmorStand { stand, rotation } => {
                    // R8 (GEN-05b): the taiga armorer's stands as Java's
                    // template places them: an iron helmet at yaw 45, an
                    // iron chestplate at yaw 90, turned with the piece
                    // (`Entity.rotate`). Only generation 7 lists them.
                    self.villager_births.insert(p);
                    use crate::item::{ArmorMaterial, ArmorPiece, Item};
                    let (yaw, piece) =
                        if stand == 0 { (45.0, ArmorPiece::Helmet) } else { (90.0, ArmorPiece::Chestplate) };
                    let mut d = super::decor::Decor::dispensed_stand(p, yaw + 90.0 * f32::from(rotation));
                    d.armor[piece as usize] =
                        Some(crate::inventory::Stack::new(Item::armor(piece, ArmorMaterial::Iron), 1));
                    self.decor.push(d);
                    continue;
                }
            };
            if difficulty == crate::simulation::difficulty::Difficulty::Peaceful && kind.is_hostile() {
                continue;
            }
            self.villager_births.insert(p);
            self.spawn(kind, p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
            let m = self.mobs.last_mut().unwrap();
            match r {
                R::Villager { nitwit, baby } => {
                    // The baby piece's villager is `Age -21359`.
                    if baby {
                        m.age = -21359;
                    }
                    if nitwit && let Some(v) = &mut m.villager {
                        v.set_profession(Profession::Nitwit);
                    }
                }
                R::ZombieVillager { nitwit } => {
                    m.persistent = true;
                    if nitwit && let Some(v) = &mut m.villager {
                        v.set_profession(Profession::Nitwit);
                    }
                }
                R::Cat(variant) => {
                    m.persistent = true;
                    if let Some(a) = &mut m.animal {
                        a.variant = variant;
                    }
                }
                R::Horse(variant) => {
                    m.persistent = true;
                    if let Some(s) = &mut m.mount {
                        s.variant = (variant & 0xFF).min(6) as u8;
                        s.marking = (variant >> 8).min(4) as u8;
                    }
                }
                R::Camel => {}
                _ => m.persistent = true,
            }
            let i = self.mobs.len() - 1;
            self.finalize_biome_variant(world, i, p);
        }
    }

    /// R13b: hiding villagers, every tick. A villager that heard a bell
    /// (the hide package) runs `SetHiddenState(15, 3)` (sixteen ticks within
    /// 3 blocks of its hiding place end it, as do 300 ticks after the bell,
    /// `bell_hide`'s 15 seconds) and then `LocateHidingPlace(32, .., 2)`; one
    /// in a raid (the raid package) `LocateHidingPlace(24, .., 1)`. With no
    /// walk target (reached: Manhattan block distance within its close
    /// distance), `LocateHidingPlace` takes the first bed Java's POI stream
    /// finds within close + 1 if its centre is within the close distance,
    /// else a random bed within the radius (`PoiManager.getRandom`, any
    /// occupancy), else its own home, and walks there unless already close.
    pub(super) fn villager_hiding<W: MobWorld + ?Sized>(&mut self, world: &W) {
        let hiding = |m: &Mob| {
            m.alive() && m.kind == MobKind::Villager && m.villager.as_ref().is_some_and(|v| v.bell_hide > 0.0)
        };
        if !self.mobs.iter().any(hiding) {
            for m in &mut self.mobs {
                if let Some(v) = &mut m.villager
                    && v.hide_at.is_some()
                {
                    (v.hide_at, v.hide_walk, v.hidden_ticks) = (None, false, 0);
                }
            }
            return;
        }
        let mut beds: Vec<IVec3> = Vec::new();
        world.village_pois(&mut |p, b| {
            if b.is_bed_head() {
                beds.push(p);
            }
        });
        beds.sort_unstable_by_key(|p| p.to_array());
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if !m.alive() || m.kind != MobKind::Villager {
                continue;
            }
            let Some(v) = m.villager.as_ref() else { continue };
            if v.bell_hide <= 0.0 {
                if v.hide_at.is_some() {
                    let v = self.mobs[i].villager.as_mut().unwrap();
                    (v.hide_at, v.hide_walk, v.hidden_ticks) = (None, false, 0);
                }
                continue;
            }
            let (pos, cell) = (m.pos, m.pos.floor().as_ivec3());
            let (radius, close) = if v.raid_hide { (24, 1) } else { (32, 2) };
            // `SetHiddenState(15, 3)`, the bell's hide package only.
            if !v.raid_hide
                && let Some(p) = v.hide_at
            {
                let v = self.mobs[i].villager.as_mut().unwrap();
                if block_dist_sqr(p, cell) < 9 {
                    v.hidden_ticks += 1;
                }
                if v.hidden_ticks > 15 {
                    (v.bell_hide, v.hide_at, v.hide_walk, v.hidden_ticks) = (0.0, None, false, 0);
                    continue;
                }
            }
            let v = self.mobs[i].villager.as_ref().unwrap();
            let reached = v.hide_at.is_some_and(|p| {
                let d = (p - cell).abs();
                d.x + d.y + d.z <= close
            });
            if v.hide_walk && !reached {
                continue;
            }
            let home = v.home;
            // `PoiManager.find(HOME, .., close + 1, ANY)`: the first in the
            // stream, kept only within `close` of its centre.
            let near: Vec<IVec3> = beds
                .iter()
                .copied()
                .filter(|&b| block_dist_sqr(b, cell) <= i64::from((close + 1) * (close + 1)))
                .collect();
            let first = near
                .iter()
                .copied()
                .min_by_key(|&b| {
                    let n = near
                        .iter()
                        .filter(|q| q.div_euclid(IVec3::splat(16)) == b.div_euclid(IVec3::splat(16)))
                        .count();
                    poi_stream_order(cell, close + 1, b, n)
                })
                .filter(|b| (b.as_dvec3() + 0.5).distance_squared(pos) < f64::from(close * close));
            let place = first
                .or_else(|| {
                    let around: Vec<IVec3> = beds
                        .iter()
                        .copied()
                        .filter(|&b| block_dist_sqr(b, cell) <= i64::from(radius * radius))
                        .collect();
                    (!around.is_empty()).then(|| around[self.rng.next_int(around.len() as u32) as usize])
                })
                .or(home);
            let v = self.mobs[i].villager.as_mut().unwrap();
            if let Some(p) = place {
                v.hide_at = Some(p);
                v.hide_walk = (p.as_dvec3() + 0.5).distance_squared(pos) >= f64::from(close * close);
                v.goal = v.hide_walk.then(|| p.as_dvec3() + DVec3::new(0.5, 0.6, 0.5));
                v.goal_modifier = v.hide_walk.then_some(if v.raid_hide { 0.7 } else { 0.625 });
            } else {
                v.hide_walk = false;
            }
        }
    }

    pub(super) fn village_upkeep<W: MobWorld + ?Sized>(&mut self, dt: f32, world: &W) {
        // v1.0 second gap round R13: the core package's POI behaviours run
        // every tick (`villager_poi`).
        self.villager_poi_tick(world, (dt * 20.0).round() as i64);
        self.villager_hiding(world);
        self.village_timer -= dt;
        if self.village_timer > 0.0 {
            return;
        }
        self.village_timer = 1.0;
        world.village_homes(&mut |home, spawn| {
            if world.entity_ticking(spawn) && self.villager_births.insert(home) {
                self.spawn(MobKind::Villager, spawn.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
                let m = self.mobs.last_mut().unwrap();
                m.villager.as_mut().unwrap().home = Some(home);
                if hash(world.seed() ^ home.x as u64 ^ ((home.z as u64) << 32)).is_multiple_of(5) {
                    m.age = -24000;
                }
                // Java's desert village houses sometimes keep a camel; here one home in four.
                if world.biome(home.x, home.z) == crate::world::terrain::Biome::Desert
                    && hash(world.seed() ^ 0xCA3E1 ^ home.x as u64 ^ ((home.z as u64) << 32)).is_multiple_of(4)
                {
                    self.spawn(MobKind::Camel, spawn.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
                }
            }
        });
        self.mob_index.rebuild(&self.mobs);
        let tick = (self.village_time.rem_euclid(1.0) * 24000.0) as u32;
        // v1.0 second gap round R13: Java times gossip decay, sleep and
        // restocks by the game time, which a frozen daylight cycle doesn't stop.
        let now = self.game_time;
        for i in 0..self.mobs.len() {
            let pos = self.mobs[i].pos;
            let eye = self.mobs[i].look_eye();
            // `VillagerHostilesSensor` reads `NEAREST_VISIBLE_LIVING_ENTITIES`
            // (R13): the hostile must be in sight (`hasLineOfSight`, eye to
            // eye), and an invisible one within 2 blocks (`TargetingConditions`'
            // `max(16 * visibility, 2)`).
            let threat = self
                .mob_index
                .nearest(&self.mobs, pos, 15.0, |o| {
                    let d2 = o.pos.distance_squared(pos);
                    super::illager::villager_fear(o.kind).is_some_and(|d| d2 <= d * d)
                        && (!o.invisible() || d2 <= 4.0)
                        && super::mob::line_of_sight(world, eye, o.look_eye())
                })
                .map(|j| (self.mobs[j].uid, self.mobs[j].pos));
            // R13b: `NEAREST_HOSTILE` (the entity, whose position the panic
            // package reads live).
            let hostile = threat;
            let threat = threat.map(|t| t.1);
            let m = &mut self.mobs[i];
            if !m.alive() || m.no_ai() || !world.entity_ticking(m.pos.floor().as_ivec3()) {
                continue;
            }
            // R13b: the bed sensor's path capabilities.
            let bed_caps = (m.age < 0).then(|| m.caps(false));
            let Some(v) = &mut m.villager else { continue };
            if std::mem::take(&mut v.day_clock) {
                // R13: an older save's day-clock times, shifted to game time.
                let shift = now - (self.village_day * 24000 + tick as i64);
                if v.last_restock != 0 {
                    v.last_restock += shift;
                }
                if let Some(t) = &mut v.last_slept {
                    *t += shift;
                }
                if v.gossip.last_decay != 0 {
                    v.gossip.last_decay += shift;
                }
            }
            if v.map_variant.is_none() {
                v.map_variant = Some(map_variant(world.biome(m.pos.x as i32, m.pos.z as i32)).into());
            }
            v.gossip.maybe_decay(now);
            if m.kind != MobKind::Villager {
                continue;
            }

            // R13: `ValidateNearbyPoi`, `ResetProfession` and `AcquirePoi`
            // run every tick in `villager_poi_tick`.
            let adult = m.age >= 0;
            // v1.0 gap Track 2e: `NearestBedSensor` (babies' `NEAREST_BED`
            // for `JumpOnBed`). R13b: Java's sensor: at most four homes
            // within 48 in the POI stream that its 40-tick cache doesn't
            // hold, and the one a path reaches; the memory stays otherwise.
            if m.age < 0 {
                let cell = m.pos.floor().as_ivec3();
                let last = now + i64::from(self.rng.next_int(20));
                let stream = homes_in_range(world, cell, 48);
                let (batch, tried) = home_batch(&stream, &mut v.bed_cache, last);
                let start = super::path::Start { pos: m.pos, on_ground: m.on_ground, in_water: m.in_water };
                let path = bed_caps.and_then(|caps| super::path::find_path(world, &caps, start, &batch, 1));
                match path.filter(|p| p.reached).map(|p| p.target).filter(|t| batch.contains(t)) {
                    Some(bed) => m.walking.nearest_bed = Some(bed),
                    None if tried < 5 => v.bed_cache.retain(|&(_, t)| t >= last),
                    None => {}
                }
            }
            let activity = self.dimension.villager_activity(tick, m.age < 0);
            v.activity = activity;
            // R13: `SetWalkTargetFromBlockMemory` forgets a memory of another
            // dimension when its activity's walk needs it (rest: home; work:
            // job site; meet: meeting point); the other level's ticket went
            // with the villager.
            use super::villager_poi::{JOB, Memory};
            match activity {
                Activity::Rest if !v.local(Memory::Home) => {
                    v.home = None;
                    v.dims[Memory::Home as usize] = None;
                }
                Activity::Work if !v.job_local() => {
                    v.job = None;
                    v.dims[JOB] = None;
                }
                Activity::Meet if !v.local(Memory::Meeting) => {
                    v.meeting = None;
                    v.dims[Memory::Meeting as usize] = None;
                }
                _ => {}
            }
            v.fleeing = threat.is_some();
            v.sleeping = false;
            // R13b: the hide packages walk at `speedModifier` (0.5) × 1.25,
            // the raid package's at × 1.4.
            v.goal_modifier =
                (threat.is_none() && v.bell_hide > 0.0 && v.hide_walk).then_some(if v.raid_hide { 0.7 } else { 0.625 });
            v.hostile = hostile;
            // R13b: the panic package walks `WALK_TARGET` itself (each tick,
            // `Mob::panic_walk`).
            v.goal = if threat.is_some() {
                None
            } else if v.bell_hide > 0.0 {
                // R13b: the hiding place `LocateHidingPlace` chose, while its
                // walk target stands.
                v.hide_at.filter(|_| v.hide_walk).map(|p| p.as_dvec3() + DVec3::new(0.5, 0.6, 0.5))
            } else if v.trading {
                None
            } else if v.job_walk.is_some()
                && let Some(p) = v.potential_job
            {
                // R13: `GoToPotentialJobSite` (core, after the activity's own
                // walks) sets the walk target to the potential job site.
                Some(p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5))
            } else {
                // v1.0 gap Track 2f: the work package's own walks
                // (`SetWalkTargetFromBlockMemory(JOB_SITE, 0.5, 9, ..)` and
                // its `RunOne`) take a working villager to its job site.
                match activity {
                    Activity::Rest => v.home.map(|p| p.as_dvec3() + DVec3::new(0.5, 0.6, 0.5)),
                    // `SetWalkTargetFromBlockMemory(MEETING_POINT, .., 6, ..)`:
                    // walk until within six blocks of the bell.
                    Activity::Meet if adult => v
                        .meeting
                        .map(|p| p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5))
                        .filter(|at| at.distance_squared(m.pos) > MEETING_CLOSE * MEETING_CLOSE),
                    _ => None,
                }
            };
            if activity == Activity::Rest
                && !v.fleeing
                && v.bell_hide <= 0.0
                && !v.trading
                && !v.just_woken(now)
                && let Some(p) = v.home
            {
                v.sleeping = m.pos.distance_squared(p.as_dvec3() + DVec3::new(0.5, 0.6, 0.5)) < 2.25
                    && world.block(p).is_some_and(sleepable);
            }
            if v.sleeping {
                v.last_slept = Some(now);
                if let Some(bed) = v.home
                    && let Some((at, yaw)) = bed_pose(world, bed)
                {
                    m.pos = at;
                    m.previous_pos = at;
                    m.yaw = yaw;
                    m.vel = DVec3::ZERO;
                }
            }
            // Java `WorkAtPoi.start` (the work package's `RunOne` started it,
            // v1.0 gap Track 2f): the villager restocks when `shouldRestock`
            // allows.
            // R13: `WorkAtPoi`'s restock runs on its tick in `villager_poi_tick`.
        }
        self.breed_villagers(world);
        self.life_tick(world);
    }
    pub fn villagers_to_string(&self) -> String {
        // Villagers, golems and trader llamas have their own save path.
        fn identity(m: &Mob) -> Value {
            let mut data = super::leash::save(m);
            // Keep the old identity record unless a command chose a
            // different value, such as a named but non-persistent mob.
            let implicit = super::leash::implies_persistence(m) || m.kind == MobKind::TraderLlama && m.persistent;
            if m.persistent != implicit {
                data["persistence_required"] = m.persistent.into();
            }
            if m.can_pick_up_loot {
                data["can_pick_up_loot"] = true.into();
            }
            if m.portal_cooldown != 0 {
                data["portal_cooldown"] = m.portal_cooldown.into();
            }
            data
        }
        let mobs: Vec<Value> = self
            .mobs
            .iter()
            .chain(self.storage.mobs())
            .filter(|m| m.alive())
            .filter_map(|m| match m.kind {
                MobKind::IronGolem | MobKind::SnowGolem | MobKind::TraderLlama => {
                    let mut saved = json!({
                    "identity":identity(m), "kind": m.kind.name(), "p": m.pos.to_array(), "yaw": m.yaw,
                    "health": m.health, "effects":m.effects.serialize(), "built": m.built, "anger": if m.kind == MobKind::IronGolem { m.provoked } else { m.player_hit_left }, "anger_player":m.angry_player.map(|p|p.0), "trader": m.trader.as_ref().map(|t|t.save()),
                    });
                    // Angry at every player (`universal_anger`); written only when set.
                    if m.neutral_universal {
                        saved["anger_all"] = json!(true);
                    }
                    // v1.3 Track 4 (AUT-03): a sheared snow golem (`Pumpkin`).
                    if m.sheared {
                        saved["sheared"] = json!(true);
                    }
                    // v1.2 Track 2: an iron golem's `angry_at` when it is a
                    // mob (its uid); written only then.
                    if let Some(uid) = m.enderman_angry_mob().filter(|_| m.kind == MobKind::IronGolem) {
                        saved["anger_mob"] = json!(uid);
                    }
                    if m.kind == MobKind::TraderLlama {
                        super::trader_llama::save(m, &mut saved);
                    }
                    if m.attributes() != super::zombie::Attrs::default() {
                        saved["attributes"] = m.attrs.save();
                    }
                    // v0.17 Track D1: the vehicle it sits in; written only when set.
                    if let Some(vehicle) = m.riding {
                        saved["riding"] = json!(vehicle);
                    }
                    // v1.0 Track 3b: its uid, which leads, seats and creaking
                    // hearts name; written only once it has one.
                    if m.uid != 0 {
                        saved["uid"] = json!(m.uid);
                    }
                    // v1.0 gap Track 1: Java's `fall_distance`, written only mid-fall.
                    if m.saved_fall_distance() > 0.0 {
                        saved["fall_distance"] = json!(m.saved_fall_distance());
                    }
                    super::debug_grid::save(m, &mut saved);
                    Some(saved)
                }
                MobKind::Villager | MobKind::ZombieVillager | MobKind::WanderingTrader => {
                    let v = m.villager.as_ref()?;
                    let mut saved = json!({"identity":identity(m),"trader":m.trader.as_ref().map(|t|t.save()),"kind":m.kind.name(),"id":v.id,"seed":v.seed,"p":m.pos.to_array(),"yaw":m.yaw,
                    "health":m.health,"effects":m.effects.serialize(),"age":m.age,"built":m.built,"profession":v.profession as u8,"level":v.level,"xp":v.xp,
                    "job":v.job.map(|p|p.to_array()),"home":v.home.map(|p|p.to_array()),
                    "offers":v.offers.map(|o|o.map(Offer::save)),"day":v.restock_day,"restocks":v.restocks,
                    "last_restock":v.last_restock,"meeting":v.meeting.map(|p|p.to_array()),"slept":v.last_slept,"golem_seen":v.golem_seen,"gossip":v.gossip.save(),"food":v.food.map(stack_to_string),"food_level":v.food_level,"bell_hide":v.bell_hide,"reputation":v.reputation,"weakness":m.weakness_left,"convert":m.convert_left,"convert_tick":m.convert_tick,"convert_by":m.convert_by.map(|p|p.0)});
                    if let Some(variant) = &v.map_variant {
                        saved["map_variant"] = json!(variant);
                    }
                    // v1.0 second gap round R13: trade sets not drawn yet.
                    if v.trades_due != 0 {
                        saved["trades_due"] = json!(v.trades_due);
                    }
                    // R13: times still on an older save's day clock.
                    if v.day_clock {
                        saved["day_clock"] = json!(true);
                    }
                    // v1.14 Track 4: `LAST_WOKEN`, written only while it matters
                    // (a level that hasn't ticked yet doesn't know the time).
                    let recent = |t: &i64| self.game_time.saturating_sub(*t) < super::bedside::UP_AFTER_WAKING;
                    if let Some(t) = v.last_woken.filter(recent) {
                        saved["woken"] = json!(t);
                    }
                    // R13: `POTENTIAL_JOB_SITE` and memories of another dimension.
                    if let Some(p) = v.potential_job {
                        saved["potential_job"] = json!(p.to_array());
                    }
                    if v.dims.iter().any(Option::is_some) {
                        saved["memory_dims"] = json!(v.dims.map(|d| d.map(|d| d.name())));
                    }
                    // v0.14: `equipment` and `drop_chances` replace `armor` and `glint`.
                    m.equipment.save_into(&mut saved, false);
                    // A zombie villager's spawn attributes (leaders' health and reinforcements).
                    if m.attributes() != super::zombie::Attrs::default() {
                        saved["attributes"] = m.attrs.save();
                    }
                    // v0.17 Track D1: the vehicle it sits in; written only when set.
                    if let Some(vehicle) = m.riding {
                        saved["riding"] = json!(vehicle);
                    }
                    // v1.0 Track 3b: its uid, which leads, seats and creaking
                    // hearts name; written only once it has one.
                    if m.uid != 0 {
                        saved["uid"] = json!(m.uid);
                    }
                    // v1.0 gap Track 1: Java's `fall_distance`, written only mid-fall.
                    if m.saved_fall_distance() > 0.0 {
                        saved["fall_distance"] = json!(m.saved_fall_distance());
                    }
                    super::debug_grid::save(m, &mut saved);
                    Some(saved)
                }
                _ => None,
            })
            .collect();
        // R13: `clock` marks villager times as game time (older saves: day clock).
        json!({"clock":"game","trader_spawner":[self.trader_spawner.delay,self.trader_spawner.chance],"next":self.next_villager_id,"mobs":mobs,"births":self.villager_births.iter().map(|p|p.to_array()).collect::<Vec<_>>()}).to_string()
    }
    pub fn load_villagers(&mut self, text: &str) {
        let Ok(root) = serde_json::from_str::<Value>(text) else { return };
        self.trader_spawner.delay = root["trader_spawner"][0].as_f64().unwrap_or(1200.0).clamp(0.0, 1200.0) as f32;
        self.trader_spawner.chance = root["trader_spawner"][1].as_u64().unwrap_or(25).clamp(25, 75) as u8;
        self.next_villager_id = self.next_villager_id.max(root["next"].as_u64().unwrap_or(1));
        fn pos(v: &Value) -> Option<IVec3> {
            let a = v.as_array()?;
            if a.len() != 3 {
                return None;
            }
            Some(IVec3::new(
                i32::try_from(a[0].as_i64()?).ok()?,
                i32::try_from(a[1].as_i64()?).ok()?,
                i32::try_from(a[2].as_i64()?).ok()?,
            ))
        }
        if let Some(births) = root["births"].as_array() {
            for p in births {
                if let Some(p) = pos(p) {
                    self.villager_births.insert(p);
                }
            }
        }
        let game_clock = root["clock"].as_str().filter(|c| *c == "game");
        let Some(mobs) = root["mobs"].as_array() else { return };
        for a in mobs {
            let load = || -> Option<Mob> {
                let kind = MobKind::from_name(a["kind"].as_str().unwrap_or("villager"))?;
                if !matches!(
                    kind,
                    MobKind::Villager
                        | MobKind::ZombieVillager
                        | MobKind::IronGolem
                        | MobKind::SnowGolem
                        | MobKind::WanderingTrader
                        | MobKind::TraderLlama
                ) {
                    return None;
                }
                let p = a["p"].as_array()?;
                if p.len() != 3 {
                    return None;
                }
                let p = DVec3::new(p[0].as_f64()?, p[1].as_f64()?, p[2].as_f64()?);
                if !p.is_finite() {
                    return None;
                }
                let yaw = a["yaw"].as_f64()? as f32;
                let health = a["health"].as_f64()? as f32;
                if !yaw.is_finite() || !health.is_finite() || health <= 0.0 {
                    return None;
                }
                if matches!(kind, MobKind::IronGolem | MobKind::SnowGolem | MobKind::TraderLlama) {
                    if self.mobs.iter().any(|m| m.kind == kind && m.pos.distance_squared(p) < 0.01) {
                        return None;
                    }
                    let mut m = Mob::new(kind, p, yaw);
                    m.attrs = super::zombie::Attrs::load(&a["attributes"]);
                    if kind == MobKind::TraderLlama {
                        m.trader = Some(Box::new(super::wandering_trader::Trader::load(&a["trader"], p)?));
                    }
                    m.health = health.min(kind.max_health());
                    if kind == MobKind::TraderLlama {
                        super::trader_llama::load(&mut m, a, health)?;
                    }
                    m.built = a["built"].as_bool().unwrap_or(false);
                    m.sheared = a["sheared"].as_bool().unwrap_or(false);
                    // v1.2 integration: a player-built iron golem never
                    // targets players (`IronGolem.canAttack`), so an older
                    // save's retaliation at its builder is dropped rather
                    // than restored as its target below.
                    m.angry_player = a["anger_player"]
                        .as_u64()
                        .and_then(|p| u32::try_from(p).ok())
                        .map(super::PlayerId)
                        .filter(|_| !(kind == MobKind::IronGolem && m.built));
                    let anger = a["anger"].as_f64().filter(|t| t.is_finite()).unwrap_or(0.0).clamp(0.0, 60.0) as f32;
                    m.neutral_universal = kind == MobKind::IronGolem && a["anger_all"] == true;
                    // v1.2 Track 2: an iron golem's `anger` is its `NeutralMob`
                    // timer (seconds left; older saves kept its retaliation
                    // timer there), with `readPersistentAngerSaveData`'s
                    // `setTarget` to the persistent target.
                    if kind == MobKind::IronGolem {
                        m.provoked = anger;
                        let mob = a["anger_mob"].as_u64().and_then(|u| u32::try_from(u).ok());
                        m.set_enderman_angry_mob(mob);
                        let target =
                            m.angry_player.map(super::mob::goals::Foe::Player).or(mob.map(super::mob::goals::Foe::Mob));
                        if target.is_some() {
                            m.set_hostile_target(target);
                        }
                    } else {
                        m.player_hit_left = anger;
                    }
                    return Some(m);
                }
                let id = a["id"].as_u64()?;
                if id == 0 || self.merchant(id).is_some() {
                    return None;
                }
                let mut v = Villager::new(id, a["seed"].as_u64()?);
                v.wandering = kind == MobKind::WanderingTrader;
                v.profession = *Profession::ALL.get(a["profession"].as_u64()? as usize)?;
                v.level = u8::try_from(a["level"].as_u64()?).ok()?;
                if !(1..=5).contains(&v.level) {
                    return None;
                }
                v.xp = u16::try_from(a["xp"].as_u64()?).ok()?;
                v.home = pos(&a["home"]);
                v.map_variant = a["map_variant"].as_str().map(str::to_owned);
                v.job = pos(&a["job"]);
                for (i, o) in a["offers"].as_array()?.iter().take(10).enumerate() {
                    if !o.is_null() {
                        v.offers[i] = Some(Offer::load(o)?);
                    }
                }
                v.restock_day = a["day"].as_i64()?.max(0);
                v.restocks = (a["restocks"].as_u64()?.min(2)) as u8;
                // Saves before v0.15 Track H kept the tick of the day.
                v.last_restock = a["last_restock"]
                    .as_i64()
                    .unwrap_or_else(|| v.restock_day * 24000 + a["last"].as_i64().unwrap_or(0).clamp(0, 23999));
                v.meeting = pos(&a["meeting"]);
                if let Some(food) = a["food"].as_array() {
                    for (slot, s) in v.food.iter_mut().zip(food) {
                        *slot = s.as_str().and_then(|s| stack_from_str(s).flatten()).filter(|s| s.count > 0);
                    }
                }
                v.food_level = a["food_level"].as_u64().unwrap_or(0).min(15) as u8;
                v.bell_hide = a["bell_hide"].as_f64().unwrap_or(0.0).clamp(0.0, 15.0) as f32;
                v.last_slept = a["slept"].as_i64();
                v.last_woken = a["woken"].as_i64();
                v.golem_seen = a["golem_seen"].as_f64().unwrap_or(0.0).clamp(0.0, 30.0) as f32;
                v.gossip = super::villager_gossip::Gossip::load(&a["gossip"]);
                v.day_clock = game_clock.is_none() || a["day_clock"] == true;
                v.potential_job = pos(&a["potential_job"]);
                if let Some(dims) = a["memory_dims"].as_array() {
                    for (slot, d) in v.dims.iter_mut().zip(dims) {
                        *slot = d.as_str().and_then(crate::world::custom_dimension::saved_reference);
                    }
                }
                v.reputation = i16::try_from(a["reputation"].as_i64().unwrap_or(0)).unwrap_or(0);
                // v1.0 second gap round R13: sets still to draw. A save from
                // before kept no such state: a merchant with a job but no
                // offers is Java's `offers == null` and draws its level's set.
                v.trades_due = match a["trades_due"].as_u64() {
                    Some(due) => (due & 0x1F) as u8,
                    None if v.offers.iter().all(Option::is_none)
                        && (v.wandering || !matches!(v.profession, Profession::None | Profession::Nitwit)) =>
                    {
                        if v.wandering { 1 } else { 1 << (v.level - 1) }
                    }
                    None => 0,
                };
                // Older saves could hold a promotion waiting on the merchant
                // timer 26.3 no longer has; it lands now.
                if a["promote_pending"] == true && a["promote"].as_f64().is_some_and(|t| t > 0.0) && v.level < 5 {
                    v.level += 1;
                    v.unlock();
                }
                let mut m = Mob::new(kind, p, yaw);
                // Before health, which a leader's max health bounds.
                m.attrs = super::zombie::Attrs::load(&a["attributes"]);
                m.health = health.min(m.max_health());
                m.age = i32::try_from(a["age"].as_i64()?).ok()?.clamp(-24000, 6000);
                m.baby = m.age < 0;
                m.built = a["built"].as_bool().unwrap_or(false);
                m.weakness_left = a["weakness"].as_f64().unwrap_or(0.0).clamp(0.0, 600.0) as f32;
                m.convert_left = a["convert"].as_f64().unwrap_or(0.0).clamp(0.0, 600.0) as f32;
                m.convert_tick = a["convert_tick"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0) as f32;
                m.convert_by = a["convert_by"]
                    .as_u64()
                    .and_then(|p| u32::try_from(p).ok())
                    .map(super::PlayerId)
                    .or_else(|| (m.convert_left > 0.0).then_some(super::PlayerId::HOST));
                let fresh = std::mem::take(&mut m.equipment);
                m.equipment = super::equipment::load_mob_equipment(a, fresh, &super::equipment::Legacy::villager(a));
                if kind == MobKind::WanderingTrader {
                    m.trader = Some(Box::new(super::wandering_trader::Trader::load(&a["trader"], p)?));
                    // R13: `home_pos`/`home_radius` from `setHomeTo`.
                    m.restrict =
                        m.trader.as_ref().and_then(|t| t.home).map(|h| (h, super::wandering_trader::HOME_RADIUS));
                }
                m.villager = Some(Box::new(v));
                Some(m)
            };
            if let Some(mut m) = load() {
                m.effects = crate::simulation::effects::Effects::deserialize(a["effects"].as_str().unwrap_or(""));
                let identity = &a["identity"];
                super::leash::load(&mut m, identity);
                m.persistent = identity["persistence_required"].as_bool().unwrap_or(m.persistent);
                m.can_pick_up_loot = identity["can_pick_up_loot"].as_bool().unwrap_or(m.can_pick_up_loot);
                m.portal_cooldown = super::portal_travel::saved_cooldown(&identity["portal_cooldown"]);
                super::debug_grid::load(&mut m, a);
                m.riding = a["riding"].as_u64().and_then(|u| u32::try_from(u).ok());
                m.restore_fall_distance(a["fall_distance"].as_f64().unwrap_or(0.0));
                m.free_itself_after_loading();
                // v1.0 Track 3b: the uid it had, unless another mob has it.
                if let Some(uid) = a["uid"].as_u64().and_then(|u| u32::try_from(u).ok()).filter(|&u| u != 0)
                    && !self.mobs.iter().any(|o| o.uid == uid)
                {
                    m.uid = uid;
                    self.next_uid = self.next_uid.max(uid.saturating_add(1));
                }
                if let Some(v) = m.villager.as_ref() {
                    self.next_villager_id = self.next_villager_id.max(v.id.saturating_add(1));
                }
                self.mobs.push(m);
            }
        }
    }
}

/// Java item names the trade table uses, including deliberately unavailable
/// content; resolved with [`trades::item`]. Kept visible to the registry-gap
/// guard so offer filtering cannot hide typos.
pub fn trade_item_names() -> impl Iterator<Item = &'static str> {
    trades::TRADES
        .iter()
        .flat_map(|(_, _, t)| [Some(t.wants.0), t.also.map(|a| a.0), Some(t.gives.0)].into_iter().flatten())
}

/// Every offer `profession` can roll at `level` whose items are registered,
/// as a fresh villager of a type the trade allows would make it (seed 0).
pub fn level_offers(profession: Profession, level: u8) -> Vec<Offer> {
    trades::TRADES
        .iter()
        .filter(|(p, l, _)| *p == profession && *l == level)
        .filter_map(|(_, _, d)| {
            d.offer(&mut crate::enchant::JavaRandom::new(0), d.types.first().copied().unwrap_or("plains"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Ctx, PlayerId, Target};
    use crate::physics::BlockSource;
    use rustc_hash::FxHashMap;
    /// R13: a `java.util.Random` standing in for a trade set's sequence.
    fn jr(seed: u64) -> crate::enchant::JavaRandom {
        crate::enchant::JavaRandom::new(seed as i64)
    }
    /// R13: draws the due trade sets from a fresh world's sequences (seed 0).
    fn drawn(v: &mut Villager) {
        v.fill_trades(&mut crate::world::loot::RandomSequences::default(), 0);
    }
    struct VillageGrid {
        blocks: FxHashMap<IVec3, Block>,
        loaded: bool,
        home: Option<(IVec3, IVec3)>,
    }
    impl BlockSource for VillageGrid {
        fn block(&self, p: IVec3) -> Option<Block> {
            self.loaded.then(|| self.blocks.get(&p).copied().unwrap_or(if p.y < 0 { Block::STONE } else { Block::AIR }))
        }
    }
    impl MobWorld for VillageGrid {
        fn loaded(&self, _: IVec3) -> bool {
            self.loaded
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(-1)
        }
        fn exposed(&self, _: IVec3) -> bool {
            true
        }
        fn village_pois(&self, visit: &mut dyn FnMut(IVec3, Block)) {
            if self.loaded {
                for (&p, &b) in &self.blocks {
                    if is_poi(b) {
                        visit(p, b)
                    }
                }
            }
        }
        fn village_homes(&self, visit: &mut dyn FnMut(IVec3, IVec3)) {
            if self.loaded
                && let Some((p, s)) = self.home
            {
                visit(p, s)
            }
        }
    }
    fn grid() -> VillageGrid {
        VillageGrid { blocks: FxHashMap::default(), loaded: true, home: None }
    }
    fn step(e: &mut Entities, w: &VillageGrid) {
        e.village_timer = 0.0;
        e.village_upkeep(1.0, w);
    }
    /// R13: `n` village passes of a second each (`AcquirePoi` waits for its
    /// schedule, 20 to 39 ticks between runs).
    fn steps(e: &mut Entities, w: &VillageGrid, n: usize) {
        for _ in 0..n {
            step(e, w);
        }
    }
    /// The table entry with Java id `id`.
    fn def(id: &str) -> &'static TradeDef {
        trades::TRADES.iter().find(|(_, _, d)| d.id == id).map(|(_, _, d)| d).unwrap()
    }
    fn fixed() -> Villager {
        let mut v = Villager::new(1, 42);
        v.profession = Profession::Farmer;
        v.offers[0] = def("farmer/1/wheat_emerald").offer(&mut jr(9), "plains");
        v
    }
    #[test]
    fn trades_pay_atomically_stock_and_unlock_tiers() {
        let mut v = fixed();
        let mut inv = Inventory::default();
        inv.slots[0] = Some(Stack::new(Item::WHEAT, 19));
        let before = inv.slots;
        assert_eq!(v.trade(0, &mut inv), Err("missing trade payment"));
        assert_eq!(inv.slots, before);
        assert_eq!(v.xp, 0);
        inv.slots[0] = Some(Stack::new(Item::WHEAT, 64));
        inv.slots[1] = Some(Stack::new(Item::WHEAT, 64));
        for i in 0..5 {
            let xp = v.trade(0, &mut inv).unwrap();
            assert!((3..=6).contains(&xp) || i == 4 && (8..=11).contains(&xp));
        }
        // Java 26.3 `rewardTradeXp` promotes at once; the level-2 offers
        // follow the first, drawn from their trade set's world sequence (R13).
        assert_eq!((v.level, v.xp), (2, 10));
        assert_eq!(v.trades_due, 0b10);
        drawn(&mut v);
        assert_eq!(v.offers[0].unwrap().uses, 5);
        assert!(v.offers[1].is_some() && v.offers[2].is_some() && v.offers[3].is_none());
        assert_eq!(
            inv.slots.iter().flatten().filter(|s| s.item == Item::EMERALD).map(|s| s.count as u32).sum::<u32>(),
            5
        );
        v.offers[0].as_mut().unwrap().uses = 16;
        let before = inv.slots;
        assert_eq!(v.trade(0, &mut inv), Err("offer out of stock"));
        assert_eq!(inv.slots, before);
    }
    #[test]
    fn full_inventory_and_second_payment_leave_no_partial_trade() {
        let mut v = Villager::new(1, 6);
        v.offers[0] = def("librarian/1/emerald_and_book_enchanted_book").offer(&mut jr(6), "plains");
        let o = v.offers[0].unwrap();
        let mut inv = Inventory::default();
        inv.slots.fill(Some(Stack::new(Block::STONE, 64)));
        inv.slots[0] = Some(Stack::new(Item::EMERALD, 64));
        let before = inv.slots;
        assert_eq!(v.trade(0, &mut inv), Err("missing trade payment"));
        assert_eq!(before, inv.slots);
        inv.slots[1] = Some(Stack::new(Item::BOOK, 2));
        let before = inv.slots;
        assert_eq!(v.trade(0, &mut inv), Err("inventory full"));
        assert_eq!(before, inv.slots);
        assert_eq!(v.offers[0].unwrap(), o);
        inv.slots[1] = Some(Stack::new(Item::BOOK, 1));
        assert!(v.trade(0, &mut inv).is_ok());
        assert!(inv.slots.iter().flatten().any(|s| s.item == Item::ENCHANTED_BOOK && !s.enchants.is_empty()));
    }
    #[test]
    fn restock_follows_should_restock_and_catches_up_demand() {
        let mut v = fixed();
        v.offers[0].as_mut().unwrap().uses = 16;
        // The day's first restock needs no wait: demand 0 + 16 - 0.
        assert!(v.restock(2000, 0));
        let o = v.offers[0].unwrap();
        assert_eq!((o.uses, o.demand), (0, 16));
        // 20 + floor(20 * 16 * 0.05).
        assert_eq!(o.price().count, 36);
        v.reputation = 100;
        // Less floor(100 * 0.05) as the special price.
        assert_eq!(v.priced(o).count, 31);
        v.offers[0].as_mut().unwrap().uses = 16;
        assert!(!v.restock(2000 + 2400, 0), "more than 2400 ticks after the last");
        assert!(v.restock(2000 + 2401, 0));
        assert_eq!(v.offers[0].unwrap().demand, 32);
        v.offers[0].as_mut().unwrap().uses = 1;
        assert!(!v.restock(8000, 0), "two a day");
        // 12000 ticks after the last restock is a new day: none were missed.
        assert!(v.restock(4401 + 12001, 0));
        assert_eq!(v.offers[0].unwrap().demand, 32 + 2 - 16);
        // The next day had one restock, so one missed update lowers demand.
        assert!(!v.restock(16402 + 12001, 1), "nothing used");
        let o = v.offers[0].unwrap();
        assert_eq!((o.uses, o.demand), (0, 18 - 16));
        assert!(!v.offers.iter().flatten().any(|o| o.uses > 0));
    }
    #[test]
    fn special_prices_follow_update_special_prices() {
        let o = def("farmer/1/wheat_emerald").offer(&mut jr(1), "plains").unwrap();
        assert_eq!(special_price_diff(o, 0, None), 0);
        assert_eq!(special_price_diff(o, 100, None), -5);
        assert_eq!(special_price_diff(o, -100, None), 5);
        // Hero I: floor(0.3 * 20) = 6; Hero V: floor((0.3 + 0.25) * 20) = 11.
        assert_eq!(special_price_diff(o, 0, Some(0)), -6);
        assert_eq!(special_price_diff(o, 0, Some(4)), -11);
        // At least one off for cheap offers.
        let bread = def("farmer/1/emerald_bread").offer(&mut jr(1), "plains").unwrap();
        assert_eq!(special_price_diff(bread, 0, Some(0)), -1);
        // The clamp applies once, after demand and the special price.
        let mut hot = o;
        hot.demand = 100;
        assert_eq!(hot.price().count, 64);
        assert_eq!(hot.price_with(-10).count, 64, "20 + 100 - 10 still clamps to 64");
        assert_eq!(o.price_with(-30).count, 1);
    }
    #[test]
    fn jobs_are_exclusive_trade_locks_profession_and_babies_wait() {
        let mut w = grid();
        let p = IVec3::new(2, 0, 0);
        w.blocks.insert(p, Block::COMPOSTER);
        let mut e = Entities::new(4);
        // R13: villager 0 stands within 2 blocks of the site's centre, so
        // `AssignProfessionFromJobSite` follows its claim at once; villager
        // 1, a baby, never claims a job site (`AcquirePoi`'s `onlyIfAdult`).
        e.spawn(MobKind::Villager, DVec3::new(2.5, 0.0, 1.5));
        e.spawn(MobKind::Villager, DVec3::new(1.0, 0.0, 0.0));
        e.mobs[1].age = -24000;
        steps(&mut e, &w, 3);
        let claims = |e: &Entities| {
            e.mobs
                .iter()
                .filter(|m| {
                    let v = m.villager.as_ref().unwrap();
                    v.job == Some(p) || v.potential_job == Some(p)
                })
                .count()
        };
        assert_eq!(claims(&e), 1);
        assert_eq!(e.mobs[0].villager.as_ref().unwrap().job, Some(p));
        assert_eq!(e.mobs[0].villager.as_ref().unwrap().profession, Profession::Farmer);
        w.blocks.remove(&p);
        step(&mut e, &w);
        assert_eq!(e.mobs[0].villager.as_ref().unwrap().profession, Profession::None);
        w.blocks.insert(p, Block::COMPOSTER);
        steps(&mut e, &w, 3);
        assert_eq!(e.mobs[0].villager.as_ref().unwrap().profession, Profession::Farmer);
        e.mobs[0].villager.as_mut().unwrap().xp = 2;
        w.blocks.insert(p, Block::LECTERN);
        step(&mut e, &w);
        assert_eq!(e.mobs[0].villager.as_ref().unwrap().profession, Profession::Farmer);
        assert_eq!(e.mobs[0].villager.as_ref().unwrap().job, None);
        e.mobs[1].age = -24000;
        e.mobs[1].villager.as_mut().unwrap().job = None;
        e.mobs[1].villager.as_mut().unwrap().set_profession(Profession::None);
        step(&mut e, &w);
        assert_eq!(e.mobs[1].villager.as_ref().unwrap().job, None);
    }
    #[test]
    fn homes_schedule_and_zombies_override_sleep() {
        let mut w = grid();
        let bed = IVec3::ZERO;
        w.blocks.insert(bed, Block::colored_bed(crate::color::DyeColor::Blue, true));
        let mut e = Entities::new(1);
        e.spawn(MobKind::Villager, DVec3::new(0.5, 0.6, 0.5));
        e.village_time = 0.6;
        // R13: `AcquirePoi` runs on its schedule (the first pass sets it).
        steps(&mut e, &w, 2);
        assert_eq!(e.mobs[0].villager.as_ref().unwrap().home, Some(bed));
        assert!(e.mobs[0].villager.as_ref().unwrap().sleeping);
        e.spawn(MobKind::Zombie, DVec3::new(2.0, 0.0, 0.0));
        step(&mut e, &w);
        let v = e.mobs[0].villager.as_ref().unwrap();
        assert!(v.fleeing);
        assert!(!v.sleeping);
        // R13b: the panic package walks away from the hostile it knows
        // (`Mob::panic_walk`), not the village pass.
        assert!(v.goal.is_none());
        assert_eq!(v.hostile.map(|h| h.1), Some(DVec3::new(2.0, 0.0, 0.0)));
        e.mobs.pop();
        e.village_time = 0.25;
        step(&mut e, &w);
        assert!(!e.mobs[0].villager.as_ref().unwrap().sleeping);
    }
    #[test]
    fn farmers_recognize_beetroot_age_three_but_do_not_harvest_stems() {
        let mut w = grid();
        let young = IVec3::new(1, 1, 0);
        let ripe = IVec3::new(3, 1, 0);
        w.blocks.insert(young - IVec3::Y, Block::FARMLAND);
        w.blocks.insert(young, Block::crop(crate::world::block::Crop::Beetroot, 2));
        w.blocks.insert(ripe - IVec3::Y, Block::FARMLAND);
        w.blocks.insert(ripe, Block::crop(crate::world::block::Crop::Beetroot, 3));
        // v1.0 gap Track 2f: `HarvestFarmland.validPos` (a `CropBlock` at its
        // maximum age, or air over farmland).
        use super::super::mob::brain_walk::harvestable;
        assert!(harvestable(&w, ripe));
        assert!(!harvestable(&w, young));
        w.blocks.insert(ripe, crate::world::crops::stem_block(crate::world::crops::Fruit::Melon, 7));
        assert!(!harvestable(&w, ripe));
    }
    #[test]
    fn sleeping_villagers_lie_on_the_head_half_with_their_head_on_the_pillow() {
        let color = crate::color::DyeColor::Red;
        for (foot, pillow) in [(IVec3::Z, DVec3::NEG_Z), (IVec3::NEG_X, DVec3::X), (IVec3::X, DVec3::NEG_X)] {
            let mut w = grid();
            w.blocks.insert(IVec3::ZERO, Block::colored_bed(color, true));
            w.blocks.insert(foot, Block::colored_bed(color, false));
            let mut e = Entities::new(1);
            e.spawn(MobKind::Villager, DVec3::new(0.7, 0.6, 0.4));
            e.village_time = 0.6;
            steps(&mut e, &w, 2);
            let m = &e.mobs[0];
            assert!(m.villager.as_ref().unwrap().sleeping);
            assert_eq!(m.pos, DVec3::new(0.5, Block::BED_FOOT.height(), 0.5));
            // The model's head points along (-sin yaw, cos yaw) once laid down.
            let head = DVec3::new(-m.yaw.sin() as f64, 0.0, m.yaw.cos() as f64);
            assert!((head - pillow).length() < 1e-5, "{foot:?}: {head:?}");
        }
    }
    #[test]
    fn a_parked_dimension_keeps_its_villager_home_and_unloaded_claim() {
        use crate::entity::villager_poi::Memory;
        let key = "example_maps:rooms/blue_box";
        let level = crate::world::custom_dimension::saved_reference(key).unwrap();
        let mut e = Entities::new(3);
        e.spawn(MobKind::Villager, DVec3::new(1.0, 2.0, 3.0));
        let v = e.mobs[0].villager.as_mut().unwrap();
        let home = IVec3::new(1, 4, 7);
        v.home = Some(home);
        v.tag_memories(level);
        let mut loaded = Entities::new(3);
        loaded.load_villagers(&e.villagers_to_string());
        let v = loaded.mobs[0].villager.as_ref().unwrap();
        assert_eq!(v.home, Some(home));
        assert!(!v.local(Memory::Home));
        assert_eq!(v.dims[Memory::Home as usize], Some(level));
        let claim = format!("A{key},0,1,4,7x1");
        loaded.load_stored_index(&claim);
        assert_eq!(loaded.stored_index_to_string(), claim);
    }

    #[test]
    fn saved_stock_claims_and_natural_birth_receipts_survive_unloading() {
        let mut w = grid();
        let bed = IVec3::ZERO;
        w.blocks.insert(bed, Block::BED_HEAD);
        w.home = Some((bed, IVec3::X));
        let mut e = Entities::new(3);
        step(&mut e, &w);
        assert_eq!(e.count(MobKind::Villager), 1);
        let v = e.mobs[0].villager.as_mut().unwrap();
        v.set_profession(Profession::Librarian);
        v.level = 3;
        v.xp = 80;
        v.unlock();
        drawn(v);
        v.offers[0].as_mut().unwrap().uses = 2;
        v.restock_day = 7;
        v.restocks = 2;
        v.last_restock = 4400;
        let saved = e.villagers_to_string();
        let mut loaded = Entities::new(3);
        loaded.load_villagers(&saved);
        loaded.load_villagers(&saved);
        assert_eq!(loaded.count(MobKind::Villager), 1);
        assert_eq!(loaded.mobs[0].villager.as_ref().unwrap().offers, e.mobs[0].villager.as_ref().unwrap().offers);
        let ctx = Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::NIGHT,
            players: vec![Target::new(PlayerId::HOST, DVec3::new(500.0, 0.0, 0.0), false)],
            daylight: 0.0,
            raining: false,
            spawning: false,
            dimension: crate::world::terrain::Dimension::Overworld,
        };
        w.loaded = false;
        loaded.update(0.05, &w, &ctx);
        assert_eq!(loaded.count(MobKind::Villager), 1);
        w.loaded = true;
        step(&mut loaded, &w);
        assert_eq!(loaded.count(MobKind::Villager), 1);
        loaded.mobs.clear();
        step(&mut loaded, &w);
        assert_eq!(loaded.count(MobKind::Villager), 0);
        loaded.spawn(MobKind::Villager, DVec3::X);
        assert!(loaded.mobs[0].villager.as_ref().unwrap().id > e.mobs[0].villager.as_ref().unwrap().id);
        loaded.load_villagers("{broken");
        loaded.load_villagers(r#"{"mobs":[{"id":42}],"births":[[1]]}"#);
        assert_eq!(loaded.count(MobKind::Villager), 1);
    }
    #[test]
    fn normal_java_tables_have_valid_seeded_offers_for_every_job() {
        for p in Profession::ALL
            .into_iter()
            .filter(|p| !matches!(p, Profession::None | Profession::Nitwit | Profession::Leatherworker))
        {
            let mut v = Villager::new(1, 999);
            v.set_profession(p);
            assert!(v.offers.iter().flatten().count() == 0, "{p:?} draws on the world pass");
            drawn(&mut v);
            assert!(v.offers.iter().flatten().count() > 0, "{p:?}");
            let mut again = Villager::new(1, 999);
            again.set_profession(p);
            drawn(&mut again);
            assert_eq!(v.offers, again.offers);
            for l in 2..=5 {
                v.level = l;
                v.unlock();
                drawn(&mut v);
            }
            for o in v.offers.iter().flatten() {
                assert!(o.cost.count > 0 && o.cost.count <= o.cost.max());
                assert!(o.output.count > 0 && o.output.count <= o.output.max(), "{p:?} {o:?}");
                assert!(o.xp > 0);
            }
        }
        let farmer = def("farmer/1/wheat_emerald").offer(&mut jr(4), "plains").unwrap();
        assert_eq!((farmer.cost.count, farmer.output.item, farmer.max_uses, farmer.xp), (20, Item::EMERALD, 16, 2));
        let enchanted = def("toolsmith/5/emerald_enchanted_diamond_pickaxe").offer(&mut jr(4), "plains").unwrap();
        assert!(!enchanted.output.enchants.is_empty());
        assert!((18..=32).contains(&enchanted.cost.count));
        // `toItemCost` clamps to the stack size: one book and quill, not two.
        let books = def("librarian/4/writable_book_emerald").offer(&mut jr(4), "plains").unwrap();
        assert_eq!(books.cost, Stack::new(Item::WRITABLE_BOOK, 1));
    }
    /// Java 26.3 `villager_trade/cleric/5/emerald_experience_bottle.json`:
    /// a master cleric always offers it beside the nether wart (the level
    /// tag has two offers, and the game picks two).
    #[test]
    fn master_clerics_sell_the_bottle_o_enchanting_on_java_terms() {
        let f: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/thrown_items.json")).unwrap();
        let t = &f["experience_bottle"]["trade"];
        assert_eq!(t["in_level_tag"], true);
        let level: Vec<_> =
            trades::TRADES.iter().filter(|(p, l, d)| *p == Profession::Cleric && *l == 5 && d.available()).collect();
        assert_eq!(level.len() as u64, t["level_offers"].as_u64().unwrap());
        let java_item = |v: &serde_json::Value| crate::java_registry::item(v["id"].as_str().unwrap(), "").unwrap();
        for seed in 0..50 {
            let mut v = Villager::new(seed, seed * 31 + 7);
            v.set_profession(Profession::Cleric);
            for l in 2..=5 {
                v.level = l;
                v.unlock();
                drawn(&mut v);
            }
            let offer = v
                .offers
                .iter()
                .flatten()
                .find(|o| o.output.item == Item::EXPERIENCE_BOTTLE)
                .copied()
                .expect("a master cleric sells the bottle");
            assert_eq!(offer.cost, Stack::new(java_item(&t["wants"]), t["wants"]["count"].as_u64().unwrap() as u8));
            assert_eq!(offer.second, None);
            assert_eq!(offer.output, Stack::new(java_item(&t["gives"]), t["gives"]["count"].as_u64().unwrap() as u8));
            assert_eq!(u64::from(offer.max_uses), t["max_uses"].as_u64().unwrap());
            assert_eq!(u64::from(offer.xp), t["xp"].as_u64().unwrap());
            assert_eq!(f64::from(offer.multiplier), f64::from(t["reputation_discount"].as_f64().unwrap() as f32));
        }
    }

    #[test]
    fn master_fletcher_crossbows_have_their_enchantment() {
        let def = def("fletcher/5/emerald_enchanted_crossbow");
        for seed in 0..100 {
            let offer = def.offer(&mut jr(seed), "plains").unwrap();
            assert_eq!(offer.output.item, Item::CROSSBOW);
            // `enchant_with_levels` over `#on_traded_equipment`, discarded unless enchanted.
            assert!(!offer.output.enchants.is_empty());
            assert!(offer.output.enchants.iter().all(|(e, _)| e.fits(Item::CROSSBOW)));
        }
    }

    #[test]
    fn round_two_mobs_save_conversion_age_and_golem_health() {
        let mut e = Entities::new(4);
        e.spawn(MobKind::Villager, DVec3::ZERO);
        e.mobs[0].kind = MobKind::ZombieVillager;
        e.mobs[0].age = -12345;
        e.mobs[0].baby = true;
        e.mobs[0].built = true;
        e.mobs[0].convert_left = 202.5;
        e.mobs[0].villager.as_mut().unwrap().set_profession(Profession::Farmer);
        e.spawn(MobKind::IronGolem, DVec3::X * 2.0);
        e.mobs[1].built = true;
        e.mobs[1].health = 42.0;
        let mut restored = Entities::new(5);
        restored.load_villagers(&e.villagers_to_string());
        assert_eq!(restored.mobs[0].kind, MobKind::ZombieVillager);
        assert_eq!(restored.mobs[0].age, -12345);
        assert!(restored.mobs[0].baby && restored.mobs[0].built);
        assert_eq!(restored.mobs[0].convert_left, 202.5);
        assert_eq!(restored.mobs[0].villager.as_ref().unwrap().offers, e.mobs[0].villager.as_ref().unwrap().offers);
        assert_eq!(restored.mobs[1].health, 42.0);
        assert!(restored.mobs[1].built);
        let mut w = grid();
        w.loaded = false;
        restored.update(
            1.0,
            &w,
            &Ctx {
                spawn_light: crate::simulation::lighting::SpawnLight::DAY,
                players: vec![Target::new(PlayerId::HOST, DVec3::ZERO, false)],
                daylight: 1.0,
                spawning: false,
                raining: false,
                dimension: crate::world::terrain::Dimension::Overworld,
            },
        );
        assert_eq!(restored.mobs.len(), 2);
        assert_eq!(restored.mobs[0].convert_left, 202.5);
    }
    #[test]
    fn breeding_consumes_twelve_food_points_claims_bed_and_saves() {
        let mut w = grid();
        for x in 0..3 {
            w.blocks.insert(IVec3::new(x * 3, 0, 0), Block::BED_HEAD);
        }
        let mut e = Entities::new(11);
        // Breeding is part of the idle activity (ticks 10 to 2000 of the day).
        e.village_time = 0.05;
        e.spawn(MobKind::Villager, DVec3::ZERO);
        e.spawn(MobKind::Villager, DVec3::X);
        e.mobs[0].villager.as_mut().unwrap().food[0] = Some(Stack::new(Item::BREAD, 3));
        e.mobs[1].villager.as_mut().unwrap().food[0] = Some(Stack::new(Item::BEETROOT, 12));
        for _ in 0..18 {
            step(&mut e, &w);
        }
        assert_eq!(e.count(MobKind::Villager), 3);
        assert_eq!(e.mobs[0].age, 6000);
        assert_eq!(e.mobs[1].age, 6000);
        assert_eq!(e.mobs[2].age, -24000);
        assert!(e.mobs[2].baby);
        assert_eq!(e.mobs[0].villager.as_ref().unwrap().food_points(), 0);
        let baby_home = e.mobs[2].villager.as_ref().unwrap().home.unwrap();
        assert!(e.mobs[..2].iter().all(|m| m.villager.as_ref().unwrap().home != Some(baby_home)));
        e.mobs[0].villager.as_mut().unwrap().food[0] = Some(Stack::new(Item::CARROT, 23));
        let mut restored = Entities::new(12);
        restored.load_villagers(&e.villagers_to_string());
        assert_eq!(restored.mobs[0].age, 6000);
        assert_eq!(restored.mobs[0].villager.as_ref().unwrap().food_points(), 23);
        assert_eq!(restored.mobs[2].age, -24000);
        assert_eq!(restored.mobs[2].villager.as_ref().unwrap().home, Some(baby_home));
        let mut rng = super::super::Rng::new(1);
        let mut events = Vec::new();
        restored.mobs[2].age = -1;
        restored.mobs[2].update(
            0.05,
            &w,
            &Ctx {
                spawn_light: crate::simulation::lighting::SpawnLight::DAY,
                players: vec![],
                daylight: 1.0,
                spawning: false,
                raining: false,
                dimension: crate::world::terrain::Dimension::Overworld,
            },
            &mut rng,
            &mut events,
        );
        assert_eq!(restored.mobs[2].age, 0);
        assert!(!restored.mobs[2].baby);
    }
    #[test]
    fn villagers_pick_up_what_java_wants_and_obey_the_gamerule() {
        // v1.0 gap Track 2g: `Villager.wantsToPickUp`: `VILLAGER_PICKS_UP`
        // (seeds, bread, wheat, beetroots), villager food, and the farmer's
        // requested items (bone meal); nothing else.
        let w = grid();
        let mut e = Entities::new(8);
        e.spawn(MobKind::Villager, DVec3::ZERO);
        for item in [Item::POTATO, Item::WHEAT_SEEDS, Item::BONE_MEAL, Item::IRON_INGOT] {
            e.drop_from_block(Stack::new(item, 12), IVec3::ZERO);
        }
        for it in &mut e.items {
            it.pickup_delay = 0.0;
        }
        e.villager_griefing = false;
        e.villager_pickup(&w);
        assert_eq!(e.items.len(), 4, "mobGriefing off: nothing is picked up");
        e.villager_griefing = true;
        e.villager_pickup(&w);
        let left: Vec<Item> = e.items.iter().map(|i| i.stack.item).collect();
        assert_eq!(left, [Item::BONE_MEAL, Item::IRON_INGOT], "an unemployed villager wants no bone meal");
        let v = e.mobs[0].villager.as_ref().unwrap();
        assert_eq!((v.count_item(Item::POTATO), v.count_item(Item::WHEAT_SEEDS)), (12, 12));
        assert_eq!(v.food_points(), 12, "seeds aren't food");
        e.mobs[0].villager.as_mut().unwrap().set_profession(Profession::Farmer);
        e.villager_pickup(&w);
        assert_eq!(e.items.iter().map(|i| i.stack.item).collect::<Vec<_>>(), [Item::IRON_INGOT]);
        assert_eq!(e.mobs[0].villager.as_ref().unwrap().count_item(Item::BONE_MEAL), 12);
        // Breeding eats only the food, and the inventory saves and loads.
        let v = e.mobs[0].villager.as_mut().unwrap();
        v.eat_for_breeding();
        assert_eq!((v.count_item(Item::POTATO), v.count_item(Item::WHEAT_SEEDS)), (0, 12));
        let mut restored = Entities::new(8);
        restored.load_villagers(&e.villagers_to_string());
        let v = restored.mobs[0].villager.as_ref().unwrap();
        assert_eq!((v.count_item(Item::WHEAT_SEEDS), v.count_item(Item::BONE_MEAL)), (12, 12));
    }
    #[test]
    fn breeding_requires_food_free_bed_and_two_blocks_headroom() {
        for obstruction in [false, true] {
            let mut w = grid();
            for x in 0..2 {
                w.blocks.insert(IVec3::new(x * 3, 0, 0), Block::BED_HEAD);
            }
            if obstruction {
                w.blocks.insert(IVec3::new(6, 0, 0), Block::BED_HEAD);
                w.blocks.insert(IVec3::new(6, 2, 0), Block::STONE);
            }
            let mut e = Entities::new(3);
            e.village_time = 0.05;
            for x in 0..2 {
                e.spawn(MobKind::Villager, DVec3::X * x as f64);
                e.mobs[x].villager.as_mut().unwrap().food[0] = Some(Stack::new(Item::POTATO, 12));
            }
            for _ in 0..18 {
                step(&mut e, &w);
            }
            assert_eq!(e.count(MobKind::Villager), 2);
        }
        let mut v = Villager::new(1, 1);
        v.food[0] = Some(Stack::new(Item::BREAD, 2));
        v.food[1] = Some(Stack::new(Item::CARROT, 4));
        assert_eq!(v.food_points(), 12);
        v.eat_for_breeding();
        assert_eq!(v.food_points(), 0);
    }
    #[test]
    fn curing_discounts_only_the_curing_player_and_saves_identity() {
        let mut e = Entities::new(5);
        let w = grid();
        let owner = super::super::PlayerId(7);
        e.spawn(MobKind::ZombieVillager, DVec3::ZERO);
        *e.mobs[0].villager.as_mut().unwrap().as_mut() = fixed();
        e.mobs[0].weakness_left = 30.0;
        assert!(e.try_cure_for(0, owner));
        let mut restored = Entities::new(8);
        restored.load_villagers(&e.villagers_to_string());
        assert_eq!(restored.mobs[0].convert_by, Some(owner));
        restored.mobs[0].convert_left = 0.05;
        restored.update(
            0.05,
            &w,
            &Ctx {
                spawn_light: crate::simulation::lighting::SpawnLight::DAY,
                players: vec![Target::new(owner, DVec3::ZERO, false)],
                daylight: 1.0,
                spawning: false,
                raining: false,
                dimension: crate::world::terrain::Dimension::Overworld,
            },
        );
        let v = restored.mobs[0].villager.as_ref().unwrap();
        let o = v.offers[0].unwrap();
        assert_eq!(v.priced_for(o, owner).count, 14);
        assert_eq!(v.priced_for(o, super::super::PlayerId::HOST).count, 20);
        let mut saved = Entities::new(9);
        saved.load_villagers(&restored.villagers_to_string());
        assert_eq!(saved.mobs[0].villager.as_ref().unwrap().priced_for(o, owner).count, 14);
    }
}

#[cfg(test)]
#[path = "villager_fixture_tests.rs"]
mod fixture_tests;
#[cfg(test)]
#[path = "villager_r13_tests.rs"]
mod r13_tests;
#[cfg(test)]
#[path = "villager_r13b_tests.rs"]
mod r13b_tests;

#[cfg(test)]
mod map_tests {
    use super::*;
    use crate::world::{World, terrain::Generator};
    use std::sync::Arc;
    fn jr(seed: u64) -> crate::enchant::JavaRandom {
        crate::enchant::JavaRandom::new(seed as i64)
    }
    fn drawn(v: &mut Villager) {
        v.fill_trades(&mut crate::world::loot::RandomSequences::default(), 0);
    }
    #[test]
    fn cartographer_explorer_offer_points_at_located_monument_and_reloads() {
        use crate::world::structure_search::{Target, find};
        let generator = Arc::new(Generator::new(42));
        let mut world = World::new_headless(generator.clone(), Default::default(), 1);
        let mut entities = Entities::new(42);
        entities.spawn(MobKind::Villager, DVec3::new(0.0, 80.0, 0.0));
        let v = entities.mobs[0].villager.as_mut().unwrap();
        v.set_profession(Profession::Cartographer);
        v.level = 3;
        v.map_variant = Some("desert".into());
        let monument = trades::TRADES
            .iter()
            .find(|(_, _, d)| d.id == "cartographer/3/emerald_and_compass_ocean_monument_map")
            .unwrap();
        v.push_offer(monument.2.offer(&mut jr(1), "desert").unwrap());
        let id = v.id;
        entities.prepare_merchant_maps(&mut world, id);
        let offer = entities.mobs[0]
            .villager
            .as_ref()
            .unwrap()
            .offers
            .iter()
            .flatten()
            .find(|o| o.output.item == Item::OCEAN_MONUMENT_MAP)
            .unwrap();
        assert_eq!(offer.cost, Stack::new(Item::EMERALD, 13));
        assert_eq!(offer.second, Some(Stack::new(Item::COMPASS, 1)));
        let data = &world.maps.maps[&offer.output.map_id.unwrap()];
        let monument = Target::Temple(crate::world::temples::Kind::Monument);
        let target = find(&generator, &[monument], IVec3::new(0, 80, 0), 100, &|_| false).unwrap();
        assert_eq!((data.decorations[0].x, data.decorations[0].z), (target.x as f64, target.z as f64));
        let saved = entities.villagers_to_string();
        let mut loaded = Entities::new(42);
        loaded.load_villagers(&saved);
        assert_eq!(
            loaded.mobs[0].villager.as_ref().unwrap().offers,
            entities.mobs[0].villager.as_ref().unwrap().offers
        );
        assert_eq!(loaded.mobs[0].villager.as_ref().unwrap().map_variant.as_deref(), Some("desert"));
    }
    /// v0.15 Track F: the master cartographer's
    /// `emerald_and_compass_woodland_mansion_map` offer points at a mansion.
    #[test]
    fn master_cartographer_sells_the_woodland_mansion_map() {
        let generator = Arc::new(Generator::new(42));
        let mut world = World::new_headless(generator.clone(), Default::default(), 1);
        let mut entities = Entities::new(42);
        entities.spawn(MobKind::Villager, DVec3::new(0.0, 80.0, 0.0));
        let v = entities.mobs[0].villager.as_mut().unwrap();
        v.set_profession(Profession::Cartographer);
        v.level = 5;
        v.unlock();
        drawn(v);
        let id = v.id;
        entities.prepare_merchant_maps(&mut world, id);
        let map = crate::world::explorer_maps::WOODLAND_MANSION_MAP;
        let offer =
            entities.mobs[0].villager.as_ref().unwrap().offers.iter().flatten().find(|o| o.output.item == map).unwrap();
        assert_eq!(offer.cost, Stack::new(Item::EMERALD, 14));
        assert_eq!(offer.second, Some(Stack::new(Item::COMPASS, 1)));
        assert_eq!((offer.max_uses, offer.xp, offer.multiplier), (12, 30, 0.2));
        let data = &world.maps.maps[&offer.output.map_id.unwrap()];
        let d = data.decorations.iter().find(|d| d.kind == "mansion").unwrap();
        let chunk = glam::IVec2::new(d.x as i32, d.z as i32).div_euclid(glam::IVec2::splat(16));
        assert!(crate::world::mansion::start(&generator, chunk).is_some());
    }
    /// v0.15 integration review: an explorer map offer that unlocked after
    /// the screen opened has no destination yet, so it isn't sold.
    #[test]
    fn an_unresolved_explorer_map_offer_takes_no_payment() {
        let mut entities = Entities::new(42);
        entities.spawn(MobKind::Villager, DVec3::new(0.0, 80.0, 0.0));
        let v = entities.mobs[0].villager.as_mut().unwrap();
        v.set_profession(Profession::Cartographer);
        v.level = 5;
        v.unlock();
        drawn(v);
        let id = v.id;
        let map = crate::world::explorer_maps::WOODLAND_MANSION_MAP;
        let index = v.offers.iter().position(|o| o.is_some_and(|o| o.output.item == map)).unwrap();
        let mut inv = Inventory::default();
        inv.slots[0] = Some(Stack::new(Item::EMERALD, 64));
        inv.slots[1] = Some(Stack::new(Item::COMPASS, 1));
        let before = inv.slots;
        assert_eq!(entities.trade_for(id, index, &mut inv, crate::entity::PlayerId::HOST), Err("map not ready"));
        assert_eq!(inv.slots, before, "nothing was paid");
    }
    #[test]
    fn java_26_3_cartographer_predicates_filter_biome_variants() {
        let map = |name| trades::item(name).unwrap();
        assert!(trades::map_allowed(map("jungle_pyramid_map"), "desert"));
        assert!(!trades::map_allowed(map("jungle_pyramid_map"), "plains"));
        assert!(trades::map_allowed(map("taiga_village_map"), "plains"));
        assert!(!trades::map_allowed(map("taiga_village_map"), "desert"));
        assert!(trades::map_allowed(map("ocean_monument_map"), "snow"));
        use crate::world::terrain::Biome;
        assert_eq!(map_variant(Biome::SnowyTaiga), "snow");
        assert_eq!(map_variant(Biome::Badlands), "desert");
        assert_eq!(map_variant(Biome::WindsweptHills), "taiga");
        assert_eq!(map_variant(Biome::FrozenPeaks), "snow");
    }
}

fn map_variant(b: crate::world::terrain::Biome) -> &'static str {
    use crate::world::terrain::Biome;
    if b.is_jungle() {
        "jungle"
    } else if b.is_swamp() {
        "swamp"
    } else {
        match b {
            Biome::Desert | Biome::Badlands | Biome::ErodedBadlands | Biome::WoodedBadlands => "desert",
            Biome::Savanna | Biome::SavannaPlateau | Biome::WindsweptSavanna => "savanna",
            Biome::Taiga
            | Biome::OldGrowthPineTaiga
            | Biome::OldGrowthSpruceTaiga
            | Biome::WindsweptGravellyHills
            | Biome::WindsweptHills
            | Biome::WindsweptForest => "taiga",
            Biome::DeepFrozenOcean
            | Biome::FrozenOcean
            | Biome::FrozenRiver
            | Biome::IceSpikes
            | Biome::SnowyBeach
            | Biome::SnowyTaiga
            | Biome::SnowyPlains
            | Biome::Grove
            | Biome::SnowySlopes
            | Biome::FrozenPeaks
            | Biome::JaggedPeaks => "snow",
            _ => "plains",
        }
    }
}

#[cfg(test)]
mod resident_tests {
    use super::*;
    use crate::physics::BlockSource;
    use crate::simulation::difficulty::Difficulty;
    use crate::world::village::Resident;

    /// Flat ground holding a generation 4 village's resident spawn cells.
    struct Village(Vec<(IVec3, Resident)>);

    impl BlockSource for Village {
        fn block(&self, p: IVec3) -> Option<Block> {
            Some(if p.y < 0 { Block::STONE } else { Block::AIR })
        }
    }

    impl MobWorld for Village {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(-1)
        }
        fn exposed(&self, _: IVec3) -> bool {
            true
        }
        fn village_residents(&self, visit: &mut dyn FnMut(IVec3, Resident)) {
            for &(p, r) in &self.0 {
                visit(p, r)
            }
        }
    }

    #[test]
    fn generation_4_residents_spawn_once_with_their_java_data_and_never_again_after_reload() {
        let w = Village(vec![
            (IVec3::new(0, 0, 0), Resident::parse("villager:none:plains:baby").unwrap()),
            (IVec3::new(2, 0, 0), Resident::parse("villager:nitwit:plains").unwrap()),
            (IVec3::new(4, 0, 0), Resident::parse("iron_golem:persistent").unwrap()),
            (IVec3::new(6, 0, 0), Resident::parse("cat:calico:persistent").unwrap()),
            (IVec3::new(8, 0, 0), Resident::parse("horse:261:persistent").unwrap()),
            (IVec3::new(10, 0, 0), Resident::parse("zombie_villager:none:plains:persistent").unwrap()),
            (IVec3::new(12, 0, 0), Resident::parse("sheep:persistent").unwrap()),
        ]);
        let mut e = Entities::new(7);
        // Peaceful holds the zombie villager back without forgetting it.
        e.populate_village_residents(&w, Difficulty::Peaceful);
        assert_eq!(e.mobs.len(), 6);
        assert!(!e.mobs.iter().any(|m| m.kind == MobKind::ZombieVillager));
        e.populate_village_residents(&w, Difficulty::Normal);
        assert_eq!(e.mobs.len(), 7);
        fn find(e: &Entities, k: MobKind) -> &Mob {
            e.mobs.iter().find(|m| m.kind == k).unwrap()
        }
        let baby = e.mobs.iter().find(|m| m.kind == MobKind::Villager && m.age < 0).unwrap();
        assert_eq!(baby.age, -21359);
        let nitwit = e.mobs.iter().find(|m| m.kind == MobKind::Villager && m.age >= 0).unwrap();
        assert_eq!(nitwit.villager.as_ref().unwrap().profession, Profession::Nitwit);
        assert!(find(&e, MobKind::IronGolem).persistent);
        let cat = find(&e, MobKind::Cat);
        let calico = crate::entity::cat_spawner::VARIANTS.iter().position(|v| *v == "calico").unwrap() as u8;
        assert_eq!(cat.animal.as_ref().unwrap().variant, calico);
        // Java's `Variant` 261: coat 5 (gray), markings 1 (white).
        let horse = find(&e, MobKind::Horse);
        let s = horse.mount.as_ref().unwrap();
        assert_eq!((s.variant, s.marking), (5, 1));
        assert!(find(&e, MobKind::ZombieVillager).persistent);
        // Nothing respawns, now or after a save and reload.
        e.populate_village_residents(&w, Difficulty::Normal);
        assert_eq!(e.mobs.len(), 7);
        let saved = e.villagers_to_string();
        let mut reloaded = Entities::new(7);
        reloaded.load_villagers(&saved);
        reloaded.mobs.clear();
        reloaded.populate_village_residents(&w, Difficulty::Normal);
        assert!(reloaded.mobs.is_empty(), "a reloaded world respawned {:?}", reloaded.mobs.len());
    }

    /// v1.14 Track 5: `SinglePoolElement` places its mobs with
    /// `setFinalizeEntities(true)`: a village's animals take the climate's
    /// colours, and a zombie villager that is a baby may ride a chicken.
    #[test]
    fn a_villages_mobs_are_finalized_for_their_biome() {
        use crate::content::farm_variant::FarmVariant;
        use crate::world::terrain::Biome;
        struct Cold(Village);
        impl BlockSource for Cold {
            fn block(&self, p: IVec3) -> Option<Block> {
                self.0.block(p)
            }
            fn block_biome(&self, _: IVec3) -> Option<Biome> {
                Some(Biome::SnowyPlains)
            }
        }
        impl MobWorld for Cold {
            fn loaded(&self, _: IVec3) -> bool {
                true
            }
            fn surface(&self, _: i32, _: i32) -> Option<i32> {
                Some(-1)
            }
            fn exposed(&self, _: IVec3) -> bool {
                true
            }
            fn village_residents(&self, visit: &mut dyn FnMut(IVec3, Resident)) {
                self.0.village_residents(visit)
            }
        }
        let kinds = ["cow:persistent", "pig:persistent", "sheep:persistent", "zombie_villager:none:snow:persistent"];
        let residents =
            (0..8000).map(|i| (IVec3::new(i * 8, 0, 0), Resident::parse(kinds[i as usize % 4]).unwrap())).collect();
        let w = Cold(Village(residents));
        let mut e = Entities::new(7);
        e.populate_village_residents(&w, Difficulty::Normal);
        let of = |kind| e.mobs.iter().filter(move |m: &&Mob| m.kind == kind);
        for kind in [MobKind::Cow, MobKind::Pig] {
            assert_eq!(of(kind).count(), 2000);
            assert!(of(kind).all(|m| m.farm_variant() == FarmVariant::Cold && m.persistent));
        }
        let black = of(MobKind::Sheep).filter(|m| m.wool_color == crate::color::DyeColor::Black).count();
        assert!((1550..=1720).contains(&black), "{black} of 2000");
        assert_eq!(of(MobKind::ZombieVillager).count(), 2000);
        assert!(of(MobKind::ZombieVillager).all(|m| m.persistent));
        let riding = of(MobKind::ZombieVillager).filter(|m| m.riding.is_some()).count();
        let babies = of(MobKind::ZombieVillager).filter(|m| m.baby).count();
        assert!((1..=30).contains(&riding), "{riding} of {babies} babies");
        assert_eq!(of(MobKind::Chicken).filter(|m| m.chicken_jockey() && !m.persistent).count(), riding);
        assert_eq!(e.mobs.len(), 8000 + riding);
    }

    /// R8c: loaded but not ticking (beyond the simulation distance), a
    /// generation 7 village's residents arrive with their chunk, as Java's
    /// `postProcess` adds them; earlier generations wait for the tick.
    #[test]
    fn generation_7_residents_arrive_with_their_chunk() {
        struct Far(Vec<(IVec3, Resident)>, bool);
        impl crate::physics::BlockSource for Far {
            fn block(&self, _: IVec3) -> Option<Block> {
                Some(Block::AIR)
            }
        }
        impl MobWorld for Far {
            fn loaded(&self, _: IVec3) -> bool {
                true
            }
            fn entity_ticking(&self, _: IVec3) -> bool {
                false
            }
            fn surface(&self, _: i32, _: i32) -> Option<i32> {
                Some(-1)
            }
            fn exposed(&self, _: IVec3) -> bool {
                true
            }
            fn village_residents(&self, visit: &mut dyn FnMut(IVec3, Resident)) {
                for &(p, r) in &self.0 {
                    visit(p, r)
                }
            }
            fn structure_entities_with_chunk(&self) -> bool {
                self.1
            }
        }
        let residents = vec![(IVec3::new(0, 0, 0), Resident::parse("villager:none:plains").unwrap())];
        let mut e = Entities::new(7);
        e.populate_village_residents(&Far(residents.clone(), false), Difficulty::Normal);
        assert!(e.mobs.is_empty(), "generations 4 to 6 wait for the cell to tick");
        e.populate_village_residents(&Far(residents, true), Difficulty::Normal);
        assert_eq!(e.mobs.len(), 1);
    }

    #[test]
    fn residents_parse_every_java_spawn_piece() {
        assert_eq!(Resident::parse("villager:none:snow:baby"), Some(Resident::Villager { nitwit: false, baby: true }));
        assert_eq!(
            Resident::parse("zombie_villager:nitwit:taiga:persistent"),
            Some(Resident::ZombieVillager { nitwit: true })
        );
        assert_eq!(Resident::parse("horse:773:persistent"), Some(Resident::Horse(773)));
        assert_eq!(Resident::parse("camel"), Some(Resident::Camel));
        assert_eq!(Resident::parse("cow:persistent"), Some(Resident::Cow));
        assert_eq!(Resident::parse("pig:persistent"), Some(Resident::Pig));
        assert_eq!(Resident::parse("armor_stand"), Some(Resident::ArmorStand));
        assert_eq!(Resident::parse("parrot"), None);
    }
}

#[cfg(test)]
mod merchant_menu_tests {
    use super::*;
    use crate::entity::PlayerId;

    fn offer(cost: Stack, second: Option<Stack>, output: Stack) -> Offer {
        Offer { cost, second, output, uses: 0, max_uses: 12, xp: 5, demand: 0, multiplier: 0.05 }
    }

    fn farmer() -> Villager {
        let mut v = Villager::new(3, 9);
        v.profession = Profession::Farmer;
        v.offers[0] = Some(offer(Stack::new(Item::EMERALD, 1), None, Stack::new(Item::BREAD, 6)));
        v.offers[2] = Some(offer(Stack::new(Item::EMERALD, 1), None, Stack::new(Item::APPLE, 4)));
        v.offers[3] =
            Some(offer(Stack::new(Item::EMERALD, 3), Some(Stack::new(Item::BOOK, 1)), Stack::new(Item::PAPER, 9)));
        v
    }

    #[test]
    fn the_selection_hint_past_the_first_offer_checks_only_that_offer() {
        let v = farmer();
        let pay = [Some(Stack::new(Item::EMERALD, 4)), None];
        let host = PlayerId::HOST;
        // No hint, or the first offer's: the first offer the slots pay for.
        assert_eq!(v.sell_item(pay, None, host), (Some((0, false)), Some(Stack::new(Item::BREAD, 6))));
        assert_eq!(v.sell_item(pay, Some(0), host).1, Some(Stack::new(Item::BREAD, 6)));
        // The apple offer (list position 1) is the hint: only it.
        assert_eq!(v.sell_item(pay, Some(2), host), (Some((2, false)), Some(Stack::new(Item::APPLE, 4))));
        // The paper offer needs its book: nothing, though bread is paid for.
        assert_eq!(v.sell_item(pay, Some(3), host), (None, None));
        let with_book = [Some(Stack::new(Item::BOOK, 1)), Some(Stack::new(Item::EMERALD, 3))];
        // Swapped slots pay too (`getRecipeFor(buyB, buyA)`).
        assert_eq!(v.sell_item(with_book, Some(3), host), (Some((3, true)), Some(Stack::new(Item::PAPER, 9))));
        assert!(!v.satisfied_by(3, Some(Stack::new(Item::EMERALD, 2)), Some(Stack::new(Item::BOOK, 1)), host));
    }

    /// v1.14 Track 8: `Villager.customServerAiStep`'s entity event 14 the
    /// tick after its trades: five green stars, however many it made.
    #[test]
    fn a_villager_is_pleased_with_a_trade() {
        use crate::entity::{Ctx, Entities, Target};
        use crate::particles::{Kind, Request};
        let world = crate::physics::test_util::Grid::flat(64);
        let ctx = Ctx {
            players: vec![Target::new(PlayerId::HOST, DVec3::new(3.5, 64.0, 0.5), true)],
            daylight: 1.0,
            spawn_light: crate::simulation::lighting::SpawnLight::NIGHT,
            spawning: false,
            raining: false,
            dimension: crate::world::terrain::Dimension::Overworld,
        };
        for (kind, pleased) in [(MobKind::Villager, 1), (MobKind::WanderingTrader, 0)] {
            let mut e = Entities::new(5);
            e.spawn(kind, DVec3::new(0.5, 64.0, 0.5));
            let mut v = farmer();
            v.wandering = kind == MobKind::WanderingTrader;
            // Experienced, so it keeps its trade without a workstation.
            v.xp = 1;
            let id = v.id;
            e.mobs[0].villager = Some(Box::new(v));
            let stars = |e: &mut Entities, ticks: usize| {
                for _ in 0..ticks {
                    e.update(0.05, &world, &ctx);
                }
                let green =
                    |r: &Request| matches!(r, Request::Burst(b) if b.kind == Kind::HappyVillager && b.count == 5);
                e.particles.drain().filter(green).count()
            };
            assert_eq!(stars(&mut e, 3), 0);
            let mut pay = [Some(Stack::new(Item::EMERALD, 2)), None];
            for _ in 0..2 {
                assert!(e.take_trade(id, &mut pay, None, PlayerId::HOST).is_some());
            }
            assert_eq!(stars(&mut e, 3), pleased, "{kind:?}");
            let mut inventory = Inventory::default();
            inventory.slots[0] = Some(Stack::new(Item::EMERALD, 1));
            e.trade_for(id, 2, &mut inventory, PlayerId::HOST).unwrap();
            assert_eq!(stars(&mut e, 3), pleased, "{kind:?}");
        }
    }

    #[test]
    fn taking_from_the_payment_slots_shrinks_them_by_the_price_and_counts_the_trade() {
        let mut v = farmer();
        // Alone, so no other one-emerald offer answers the payment.
        v.offers[2] = None;
        v.offers[0].as_mut().unwrap().demand = 40;
        // Demand raises the price: 1 + floor(1 * 40 * 0.05) = 3.
        assert_eq!(v.priced(v.offers[0].unwrap()).count, 3);
        let mut pay = [Some(Stack::new(Item::EMERALD, 2)), None];
        assert_eq!(v.take_from_payment(&mut pay, None, PlayerId::HOST), None);
        pay[0] = Some(Stack::new(Item::EMERALD, 5));
        let (result, xp) = v.take_from_payment(&mut pay, None, PlayerId::HOST).unwrap();
        assert_eq!(result, Stack::new(Item::BREAD, 6));
        assert!((3..=6).contains(&xp));
        assert_eq!(pay, [Some(Stack::new(Item::EMERALD, 2)), None]);
        assert_eq!(v.offers[0].unwrap().uses, 1);
        assert_eq!(v.xp, 5);
        // Out of stock: the offer stays active with no result.
        v.offers[0].as_mut().unwrap().uses = 12;
        assert_eq!(
            v.sell_item([Some(Stack::new(Item::EMERALD, 9)), None], None, PlayerId::HOST),
            (Some((0, false)), None)
        );
    }

    #[test]
    fn a_guest_copy_shows_the_prices_its_host_sent() {
        let mut v = farmer();
        let o = v.offers[3].unwrap();
        assert_eq!(v.priced_for(o, PlayerId(4)).count, 3);
        let mut prices = [0; 10];
        prices[3] = 1;
        v.view_prices = Some(prices);
        assert_eq!(v.priced_for(o, PlayerId(4)).count, 1);
        assert_eq!(v.priced_for(v.offers[0].unwrap(), PlayerId(4)).count, 1);
    }
}
