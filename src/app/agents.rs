//! Embedded agent hosting in the desktop world. Gameplay mutations stay on the game thread.
use super::Game;
use crossbeam_channel::Sender;
use glam::{DVec3, IVec3};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use voxelcraft::{
    agent::{Agent, Command, PermissionLevel},
    control::{Host, Request, VERSION},
    entity::{PlayerId, Target},
    session::SpawnDimension,
    spectating::Watched,
};

pub(super) struct Bot {
    /// Stable for the life of the profile and saved with it.
    pub id: PlayerId,
    pub agent: Agent,
    pub active: bool,
    pub camera: voxelcraft::camera::CameraMode,
    reply: Option<Sender<Value>>,
    /// First-person hand for split-screen views, with the swings it has shown
    /// and where the feet were drawn last frame (for the walking bob).
    pub hand: super::hand::HandAnim,
    pub seen_swings: u32,
    pub drawn_feet: DVec3,
    /// v1.0 second gap round R16: their `Entity.move` sound state.
    pub stride: crate::audio::StepState,
    /// Glide timing for a split-screen listener.
    pub elytra_sound: super::sound_instances::ElytraSound,
    /// v1.0 gap Track 8f: this death's message has gone out (a death from
    /// a blast or another player's hit lands outside the agent's own tick).
    pub announced: bool,
    /// v1.0 R17c: the player's Skin Customization parts and Main Hand
    /// (Java's `ClientInformation.modelCustomisation` and `mainHand`): a LAN
    /// guest's own, sent with `client_info`; Java's defaults otherwise.
    pub look: (voxelcraft::entity::player_model::ModelParts, bool),
    /// A requested respawn waits for the player's level and ground. A
    /// CLI request holds its reply through the same wait as a death screen.
    pub screen_respawn: bool,
    /// A failed block check can send a player on a second trip before
    /// their death screen closes. Report it once when they arrive.
    missing_spawn: bool,
    /// v1.5 Track 6 (DEF-04): this player's skin layer this frame
    /// (`Game::update_skins`).
    pub skin_ref: voxelcraft::entity::player_model::SkinRef,
    /// v1.10 Track 1: the level this player is in when it isn't the host's
    /// (a player in another level or a profile that left one); `None`
    /// with the host. Saved as the profile's `dimension`.
    pub dimension: Option<crate::world::terrain::Dimension>,
    /// Played by a LAN guest. This determines permissions and screen ownership.
    pub lan_guest: bool,
    /// v1.10 Track 1: came along on the host's trip, and is placed beside
    /// the host as they arrive ([`Game::relocate_agents`]).
    pub follows_host: bool,
    /// v1.10 Track 1: the player's own portal count and cooldown.
    pub portal: voxelcraft::lan::travel::PlayerPortal,
    /// v1.10 Track 1: `ServerPlayer.seenCredits`, saved with the profile.
    pub seen_credits: bool,
    /// v1.10 Track 1: the End credits were sent; the player leaves the
    /// level on its next tick (`showEndCredits`).
    pub credits_pending: bool,
    /// v1.10 Track 1: the End gateway this player went into, while its exit's
    /// ground loads (the host's `Arrival::Gateway`).
    pub gateway: Option<IVec3>,
    /// v1.14 leftovers: the portal block this spectator clicked, until
    /// [`Game::guest_portals`].
    pub clicked_portal: Option<IVec3>,
    /// v1.14 Track 7: what their split-screen view keeps between ticks.
    pub view: super::view::View,
}

impl Bot {
    /// Assigns the session's player ID and starts with simulation inactive.
    fn new(id: PlayerId, name: &str, mut agent: Agent) -> Self {
        agent.session.id = id;
        agent.bind_profile(name);
        let (seen_swings, drawn_feet) = (agent.swings, agent.session.player.pos);
        // A profile loaded dead died before it was saved.
        let announced = agent.session.vitals.is_dead();
        Self {
            id,
            agent,
            active: false,
            camera: Default::default(),
            reply: None,
            hand: Default::default(),
            seen_swings,
            drawn_feet,
            stride: Default::default(),
            elytra_sound: Default::default(),
            announced,
            look: Default::default(),
            screen_respawn: false,
            missing_spawn: false,
            skin_ref: Default::default(),
            dimension: None,
            lan_guest: false,
            follows_host: false,
            portal: Default::default(),
            seen_credits: false,
            credits_pending: false,
            gateway: None,
            clicked_portal: None,
            view: Default::default(),
        }
    }

    /// v1.0 R17c: `appearance` with this player's outer layers and main arm.
    pub fn dress(&self, appearance: crate::entity::model::PlayerAppearance) -> crate::entity::model::PlayerAppearance {
        crate::entity::model::PlayerAppearance {
            model_parts: self.look.0,
            left_handed: self.look.1,
            // R11f: the parrots on their shoulders.
            shoulders: self.agent.session.shoulders.variants,
            // v1.5 Track 6 (DEF-04): their skin.
            skin: self.skin_ref,
            ..appearance
        }
    }
}
#[derive(Default)]
pub(super) struct Agents {
    pub host: Option<Host>,
    pub players: BTreeMap<String, Bot>,
    /// Saved profiles outside the simulation. A world's previous visitors
    /// must not turn into sessions that every tick and level swap walks.
    pub offline: BTreeMap<String, Value>,
    pub cheats: bool,
    /// v1.10 Track 1: the IDs of the players in other levels or on their
    /// way to one, which new profiles mustn't take.
    pub away_ids: Vec<PlayerId>,
    /// v1.10 Track 1: those of them in the game ([`Agents::online`]).
    pub online_away: Vec<PlayerId>,
}

impl Agents {
    /// v1.10 Track 1: adds players outside the level swapped in (ID and
    /// whether they're in the game) to [`Agents::away_ids`] and
    /// [`Agents::online_away`].
    pub(super) fn reserve_away(&mut self, away: impl IntoIterator<Item = (PlayerId, bool)>) {
        for (id, online) in away {
            if !self.away_ids.contains(&id) {
                self.away_ids.push(id);
            }
            if online && !self.online_away.contains(&id) {
                self.online_away.push(id);
            }
        }
    }
    /// v1.10 Track 1: whether player `id` is in the game, in any level
    /// (the host always is).
    pub(super) fn online(&self, id: PlayerId) -> bool {
        id == PlayerId::HOST || self.online_away.contains(&id) || self.players.values().any(|b| b.active && b.id == id)
    }
    fn used_ids(&self) -> BTreeSet<u32> {
        self.players
            .values()
            .map(|b| b.id.0)
            .chain(self.away_ids.iter().map(|id| id.0))
            .chain(self.offline.values().filter_map(profile_id).map(|id| id.0))
            .collect()
    }
    /// The lowest unused player ID; the host is [`PlayerId::HOST`]. Never
    /// overflows, whatever IDs a save file restored.
    fn next_id(&self) -> PlayerId {
        let used = self.used_ids();
        PlayerId((1..=u32::MAX).find(|id| !used.contains(id)).expect("fewer profiles than IDs"))
    }
    /// Adds an inactive profile with a fresh ID.
    pub fn insert(&mut self, name: String, agent: Agent) {
        let id = self.next_id();
        let bot = Bot::new(id, &name, agent);
        self.players.insert(name, bot);
    }
    /// Active agents as mob targets.
    pub fn targets(&self) -> impl Iterator<Item = Target> + '_ {
        self.players.values().filter(|b| b.active && !b.follows_host).map(|b| Target {
            invulnerable: b.agent.creative || b.agent.session.mode.invulnerable(),
            last_hurt: b.agent.session.vitals.cooling_down(),
            spectator: b.agent.session.mode == voxelcraft::rules::GameMode::Spectator,
            alive: !b.agent.session.vitals.is_dead(),
            look: b.agent.session.player.forward().as_dvec3(),
            yaw: b.agent.session.player.yaw,
            left_handed: b.look.1,
            thorns: Target::thorns_of(&b.agent.session.inventory.armor),
            held_enchants: b
                .agent
                .session
                .inventory
                .get(b.agent.selected)
                .map_or(Default::default(), |s| s.active_enchants()),
            shape: b.agent.session.player.collision_shape(),
            gold_armor: voxelcraft::entity::nether::wears_gold(&b.agent.session.inventory.armor),
            held_item: b.agent.session.inventory.get(b.agent.selected).map(|s| s.item),
            offhand_item: b.agent.session.inventory.offhand.map(|s| s.item),
            on_ground: b.agent.session.player.on_ground,
            health: b.agent.session.vitals.health,
            effects: b.agent.session.vitals.effects.mask(),
            armor_pieces: b.agent.session.inventory.armor.iter().flatten().count() as u8,
            head: b.agent.session.inventory.armor[0].and_then(|s| crate::world::skulls::kind_of_item(s.item)),
            gaze_disguise: Target::gaze_disguise_of(b.agent.session.inventory.armor[0]),
            sneaking: b.agent.session.player.sneaking,
            darkness_ticks: b
                .agent
                .session
                .vitals
                .effects
                .get(voxelcraft::simulation::effects::Effect::Darkness)
                .map_or(0, |e| e.ticks),
            in_water: b.agent.session.player.in_water,
            swimming: b.agent.session.player.swimming,
            time_since_rest: b.agent.session.vitals.time_since_rest,
            // R11c: `isSleeping` and `getSleepTimer()` (cats relax on it).
            sleeping: b.agent.session.sleeping.is_some(),
            sleep_ticks: b.agent.session.sleep_ticks(),
            flying: b.agent.session.player.flying,
            in_powder_snow: b.agent.session.player.in_powder_snow,
            sprinting: b.agent.session.player.sprinting,
            blocking: b.agent.session.blocking(),
            passenger: b.agent.session.player.vehicle.is_some(),
            fall_flying: b.agent.session.player.fall_flying,
            fall_distance: b.agent.session.player.collision_context().fall_distance,
            // R11f: Riptide's spin lets shoulder parrots go.
            spin_attack: b.agent.session.player.spin_attack,
            vel: b.agent.session.player.vel,
            ..Target::new(b.id, b.agent.session.player.pos, b.agent.targetable())
        })
    }
    /// v1.8 Track 1: each active agent as a mob loot table's killer.
    pub fn loot_views(&self) -> impl Iterator<Item = (PlayerId, voxelcraft::loot_data::EntityView)> + '_ {
        self.players.iter().filter(|(_, b)| b.active).map(|(name, b)| {
            let mut view = b.agent.session.loot_view(b.agent.selected);
            view.holder = Some(name.clone());
            (b.id, view)
        })
    }
    pub fn by_id_mut(&mut self, id: PlayerId) -> Option<&mut Bot> {
        self.players.values_mut().find(|b| b.id == id)
    }
    pub fn positions(&self) -> Vec<DVec3> {
        self.players.values().filter(|b| b.active).map(|b| b.agent.session.player.pos).collect()
    }
    /// v1.10 Track 6 (PLY-03d): [`Agents::positions`] without the
    /// spectators `spectators_generate_chunks` keeps from loading chunks.
    pub fn chunk_loading_positions(&self, rules: &voxelcraft::rules::GameRules) -> Vec<DVec3> {
        let loads = |b: &&Bot| b.active && rules.generates_chunks(b.agent.session.mode);
        self.players.values().filter(loads).map(|b| b.agent.session.player.pos).collect()
    }
    /// Saves named player profiles, progression and inventory; those with
    /// the host are in `dimension`.
    #[cfg(test)]
    pub fn serialize(&self, dimension: &str) -> String {
        let profiles: Vec<_> = self.players.iter().map(|(n, b)| profile(n, b, dimension)).collect();
        serde_json::to_string(&profiles).unwrap()
    }
    /// Pre-dimensions profiles start with the host. Leave a removed
    /// level's key intact while its player is offline.
    pub fn restore(&mut self, text: &str, dimension: &str, spawn: DVec3) {
        let Ok(Value::Array(profiles)) = serde_json::from_str(text) else {
            return;
        };
        let mut used = self.used_ids();
        let mut missing = Vec::new();
        for mut p in profiles {
            let Some(name) = p["name"].as_str().filter(|n| voxelcraft::control::valid_name(n)) else {
                continue;
            };
            let name = name.to_owned();
            // Reserve every saved ID before assigning any missing or
            // conflicting ones, even if the owner never joins this run.
            if let Some(old) = self.players.remove(&name) {
                used.remove(&old.id.0);
            }
            if let Some(old) = self.offline.remove(&name).as_ref().and_then(profile_id) {
                used.remove(&old.0);
            }
            if !profile_id(&p).is_some_and(|id| used.insert(id.0)) {
                missing.push(name.clone());
                p["id"] = json!(0);
            }
            if p["dimension"].as_str().and_then(SpawnDimension::from_save).is_none() {
                p["dimension"] = json!(dimension);
                p["position"] = json!(spawn.to_array());
            }
            self.offline.insert(name, p);
        }
        let mut free = (1..=u32::MAX).filter(|id| !used.contains(id));
        for name in missing {
            let p = self.offline.get_mut(&name).unwrap();
            if p["id"] == 0 {
                p["id"] = json!(free.next().expect("fewer profiles than IDs"));
            }
        }
    }

    #[cfg(test)]
    fn resume(&mut self, name: &str, dimension: &str, spawn: DVec3) -> Result<Option<&mut Bot>, &'static str> {
        self.resume_in_world(name, dimension, spawn, crate::world::terrain::Dimension::Overworld)
    }

    /// `PrepareSpawnTask` keeps a returning player's position in the
    /// current default world if the saved level disappeared.
    fn resume_in_world(
        &mut self,
        name: &str,
        dimension: &str,
        spawn: DVec3,
        world_spawn_dimension: crate::world::terrain::Dimension,
    ) -> Result<Option<&mut Bot>, &'static str> {
        if let Some(p) = self.offline.get(name) {
            let pos = p["position"]
                .as_array()
                .filter(|v| v.len() == 3)
                .and_then(|v| Some(DVec3::new(v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?)))
                .filter(|p| p.is_finite() && p.abs().max_element() <= 30_000_000.0)
                .unwrap_or(spawn);
            let level =
                p[voxelcraft::lan::travel::DIMENSION_KEY].as_str().and_then(SpawnDimension::from_save).map(|saved| {
                    match saved {
                        SpawnDimension::Known(level) => level,
                        SpawnDimension::Missing(_) => world_spawn_dimension,
                    }
                });
            let mut agent = Agent::new(if level.is_some() { pos } else { spawn });
            let saved = (level.filter(|d| d.name() != dimension), p[voxelcraft::lan::travel::SEEN_CREDITS_KEY] == true);
            // Older profiles may omit these fields. If a present field is
            // unreadable, leave the original profile intact for recovery.
            if let Some(text) = p.get("inventory") {
                agent.session.inventory = text
                    .as_str()
                    .and_then(crate::inventory::Inventory::from_profile)
                    .ok_or("Could not read saved inventory")?;
            }
            if let Some(text) = p.get("ender_chest") {
                agent.session.ender = text
                    .as_str()
                    .and_then(crate::world::chest::Chest::from_profile)
                    .ok_or("Could not read saved Ender chest")?;
            }
            let mode = p["mode"].as_str().and_then(voxelcraft::rules::GameMode::from_name).unwrap_or(
                if p["creative"] == true {
                    voxelcraft::rules::GameMode::Creative
                } else {
                    voxelcraft::rules::GameMode::Survival
                },
            );
            agent.set_mode(mode);
            agent.session.player.flying =
                (mode.can_fly() && p["flying"] == true) || mode == voxelcraft::rules::GameMode::Spectator;
            let block_pos = |key: &str| {
                let [x, y, z] = p[key].as_array()?.as_slice() else { return None };
                let coord = |v: &Value| i32::try_from(v.as_i64()?).ok();
                Some(IVec3::new(coord(x)?, coord(y)?, coord(z)?))
            };
            agent.session.spawn_bed = block_pos("bed");
            agent.session.spawn_point = block_pos("spawn_point");
            agent.session.spawn_anchor = block_pos("spawn_anchor");
            agent.session.restore_spawn_angle(p["spawn_angle"].as_str());
            agent.session.restore_spawn_dimension(p.get("spawn_dimension").map(|d| d.as_str().unwrap_or("")));
            if let Some(text) = p["raid_omen_position"].as_str() {
                agent.session.load_raid_omen(text);
            }
            if let Some(text) = p["stats"].as_str() {
                agent.session.stats = voxelcraft::session::stats::Stats::parse(text);
            }
            if let Some(text) = p["advancements"].as_str() {
                agent.session.advancements = voxelcraft::advancement::Progress::deserialize(text);
            }
            if let Some(text) = p["tags"].as_str() {
                agent.session.tags = voxelcraft::entity::tags::Tags::deserialize(text);
            }
            if let Some(text) = p["entered_nether_pos"].as_str() {
                agent.session.watch.load_nether_from(text);
            }
            // R11f: the parrots on their shoulders (absent before R11f).
            agent.session.shoulders = voxelcraft::entity::shoulder::Shoulders::load(&p["shoulders"]);
            // v0.18 Track 5: profiles saved before the recipe book start from
            // Java's initial book; the first tick checks the loaded inventory.
            if let Some(text) = p["recipe_book"].as_str() {
                agent.session.recipe_book = crate::crafting::book::RecipeBook::deserialize(text);
            }
            agent.selected = p["selected"].as_u64().filter(|n| *n < 9).unwrap_or(0) as usize;
            agent.session.player.yaw = p["yaw"].as_f64().unwrap_or(0.0) as f32;
            agent.session.player.pitch = p["pitch"].as_f64().unwrap_or(0.0) as f32;
            agent.session.vitals = crate::simulation::survival::Vitals::restore(
                p["health"].as_f64().unwrap_or(20.0) as f32,
                p["air"].as_f64().unwrap_or(15.0) as f32,
                None,
            );
            if let Some(text) = p["last_death"].as_str() {
                agent.session.load_last_death(text);
            }
            agent.session.vitals.hunger = crate::simulation::survival::Hunger::restore(
                p["food"].as_f64().unwrap_or(20.0) as f32,
                p["saturation"].as_f64().unwrap_or(5.0) as f32,
                p["exhaustion"].as_f64().unwrap_or(0.0) as f32,
            );
            if let Some(xp) = p["xp"].as_str().and_then(crate::simulation::experience::Experience::parse) {
                agent.session.vitals.xp = xp;
            }
            agent.session.vitals.time_since_rest =
                p["time_since_rest"].as_u64().unwrap_or(0).min(i32::MAX as u64) as u32;
            agent.session.vitals.ticks_frozen = p["ticks_frozen"].as_u64().unwrap_or(0).min(140) as u16;
            agent.session.vitals.warden = crate::world::sculk::WardenSpawnTracker::load(&p["warden_spawn_tracker"]);
            // v1.0 round 2 R1: a fall or a mace smash's impulse in progress.
            if p["fall_state"].is_object() {
                agent.session.vitals.restore_fall_state(&p["fall_state"]);
            }
            if let Some(text) = p["effects"].as_str() {
                agent.session.vitals.effects = crate::simulation::effects::Effects::deserialize(text);
                agent.session.vitals.restore_boosted_health(p["health"].as_f64().unwrap_or(20.0) as f32);
            }
            // v1.7 Track 6: `/attribute`'s base values and modifiers.
            if p["attributes"].is_object() {
                agent.session.vitals.attributes =
                    voxelcraft::entity::attributes::Attributes::from_json(&p["attributes"]);
                agent.session.vitals.restore_boosted_health(p["health"].as_f64().unwrap_or(20.0) as f32);
            }
            agent.session.sync_attributes();
            // v1.8 Track 7: the locator bar icon.
            agent.session.waypoint_icon =
                voxelcraft::waypoints::Icon::from_json(&p[voxelcraft::waypoints::ICON_KEY]).unwrap_or_default();
            let mut bot = Bot::new(profile_id(p).expect("reserved at load"), name, agent);
            (bot.dimension, bot.seen_credits) = saved;
            self.offline.remove(name);
            Ok(Some(self.players.entry(name.into()).or_insert(bot)))
        } else {
            Ok(None)
        }
    }

    /// Controller players' beds from saves before beds moved onto profiles:
    /// `profile=x,y,z` pairs separated by `;`.
    pub fn restore_pad_beds(&mut self, text: &str) {
        for (name, pos) in text.split(';').filter_map(|p| p.split_once('=')) {
            let v: Vec<i32> = pos.split(',').filter_map(|n| n.parse().ok()).collect();
            if let (&[x, y, z], Some(p)) = (&v[..], self.offline.get_mut(name))
                && p["bed"].is_null()
            {
                p["bed"] = json!([x, y, z]);
            }
        }
    }
}

pub(super) fn profile_id(p: &Value) -> Option<PlayerId> {
    let id = PlayerId(u32::try_from(p["id"].as_u64()?).ok()?);
    (id != PlayerId::HOST).then_some(id)
}

/// Save the player's own level ([`Bot::dimension`]), or the host's.
pub(super) fn profile(name: &str, b: &Bot, dimension: &str) -> Value {
    let dimension = b.dimension.map_or(dimension, |d| d.name());
    let inventory = b.agent.session.inventory_for_save(&b.agent.grid);
    let mode = if b.agent.creative { voxelcraft::rules::GameMode::Creative } else { b.agent.session.mode };
    let mut profile = json!({"name":name,"id":b.id.0,"position":b.agent.session.player.pos.to_array(),"yaw":b.agent.session.player.yaw,"pitch":b.agent.session.player.pitch,"mode":mode.name(),"creative":b.agent.creative,"selected":b.agent.selected,"flying":b.agent.session.player.flying,"time_since_rest":b.agent.session.vitals.time_since_rest,"ticks_frozen":b.agent.session.vitals.ticks_frozen,"warden_spawn_tracker":b.agent.session.vitals.warden.save(),"fall_state":b.agent.session.vitals.fall_state(),"health":b.agent.session.vitals.health,"air":b.agent.session.vitals.air,"food":b.agent.session.vitals.hunger.food,"saturation":b.agent.session.vitals.hunger.saturation,"exhaustion":b.agent.session.vitals.hunger.exhaustion,"xp":b.agent.session.vitals.xp.serialize(),"effects":b.agent.session.vitals.effects.serialize(),"inventory":inventory.serialize(),"ender_chest":b.agent.session.ender.serialize(),"bed":b.agent.session.spawn_bed.map(|p|p.to_array()),"spawn_point":b.agent.session.spawn_point.map(|p|p.to_array()),"spawn_angle":b.agent.session.spawn_angle_to_string(),"last_death":b.agent.session.last_death_to_string(),"raid_omen_position":b.agent.session.raid_omen_to_string(),"stats":b.agent.session.stats.serialize(),"advancements":b.agent.session.advancements.serialize(),"entered_nether_pos":b.agent.session.watch.nether_from_to_string(),"tags":b.agent.session.tags.serialize(),"recipe_book":b.agent.session.recipe_book.serialize(),"shoulders":b.agent.session.shoulders.save(),"dimension":dimension});
    if let Some(level) = b.agent.session.saved_spawn_dimension() {
        profile["spawn_dimension"] = json!(level);
    }
    if let Some(anchor) = b.agent.session.spawn_anchor {
        profile["spawn_anchor"] = json!(anchor.to_array());
    }
    // v1.10 Track 1: `ServerPlayer.seenCredits`.
    if b.seen_credits {
        profile[voxelcraft::lan::travel::SEEN_CREDITS_KEY] = json!(true);
    }
    // v1.7 Track 6: `/attribute`'s base values and modifiers.
    let attributes = &b.agent.session.vitals.attributes;
    if !attributes.unsaved() {
        profile["attributes"] = attributes.to_json();
    }
    // v1.8 Track 7: the locator bar icon, when it has data.
    if b.agent.session.waypoint_icon.has_data() {
        profile[voxelcraft::waypoints::ICON_KEY] = b.agent.session.waypoint_icon.to_json();
    }
    profile
}

/// The agent CLI's `catalog`: `tabs` lists Java's creative tabs; `tab:<id>`
/// lists one tab's stacks in Java's order (optionally filtered by the rest
/// of the query); anything else is the flat creative palette as before.
fn catalog_reply(query: &str) -> Result<serde_json::Value, String> {
    let c = voxelcraft::creative::catalogue();
    let entry = |s: &crate::inventory::Stack| json!({"id":s.item.0,"name":s.display_name(),"command_name":s.item.name().replace(' ',"_"),"max_stack":s.max()});
    if query.trim() == "tabs" {
        let tabs: Vec<_> = c
            .shown()
            .map(|i| &c.tabs[i])
            .map(|t| json!({"id":t.id,"title":t.title,"items":c.items(c.index(&t.id).unwrap_or(0)).len()}))
            .collect();
        return Ok(json!({"ok":true,"version":VERSION,"tabs":tabs}));
    }
    if let Some(rest) = query.trim().strip_prefix("tab:") {
        let (id, filter) = rest.split_once(' ').unwrap_or((rest, ""));
        let tab = c.index(id).filter(|&i| c.tabs[i].shown()).ok_or_else(|| format!("unknown creative tab: {id}"))?;
        let items: Vec<_> = c
            .items(tab)
            .iter()
            .filter(|s| filter.trim().is_empty() || voxelcraft::creative::matches(s, filter))
            .map(entry)
            .collect();
        return Ok(json!({"ok":true,"version":VERSION,"tab":id,"items":items}));
    }
    let items: Vec<_> = crate::item::Item::creative_palette()
        .filter(|i| i.matches_query(query))
        .map(|i| json!({"id":i.0,"name":i.name(),"command_name":i.name().replace(' ',"_"),"max_stack":i.max_stack()}))
        .collect();
    Ok(json!({"ok":true,"version":VERSION,"items":items}))
}

impl Game {
    /// A command's own action bar feedback goes in the existing message
    /// field once, never in other players' observations.
    fn agent_action_reply(&self, agent: &mut Agent, radius: i32) -> Value {
        let mut reply = self.agent_response(agent, radius);
        if let Some(text) = agent.debug_stick_message.take() {
            reply["message"] = json!(text);
        }
        reply
    }

    fn agent_response(&self, agent: &Agent, radius: i32) -> Value {
        let mut state = agent.observe(&self.world, radius);
        state["spawn_anchor"] = json!(agent.session.spawn_anchor.map(|p| p.to_array()));
        state["merchant"] = self
            .mobs
            .entities
            .target_merchant(
                &self.world,
                agent.session.player.eye(),
                agent.session.player.forward().as_dvec3(),
                agent.session.entity_reach(),
            )
            .and_then(|id| self.mobs.entities.merchant(id))
            .and_then(|m| m.villager.as_ref())
            .map_or(Value::Null, |v| v.observation_for(agent.session.id));
        let overworld = self.dimension == crate::world::terrain::Dimension::Overworld;
        if let Some(stack) = agent.session.inventory.get(agent.selected) {
            if stack.item == crate::item::Item::COMPASS {
                state["compass"] = if self.dimension == self.world_spawn_dimension {
                    json!({"spawn":[self.world_spawn.x, self.world_spawn.y, self.world_spawn.z],"spinning":false})
                } else {
                    json!({"spinning":true})
                };
            }
            if stack.item == crate::item::Item::RECOVERY_COMPASS {
                // `CompassAngleState` with the `RECOVERY` target.
                state["recovery_compass"] = match agent.session.last_death.filter(|&(_, d)| d == self.dimension) {
                    Some((p, _)) => json!({"death":[p.x, p.y, p.z],"spinning":false}),
                    None => json!({"spinning":true}),
                };
            }
            if stack.item == crate::item::Item::CLOCK {
                state["clock"] =
                    if overworld { json!({"time":self.day_time,"spinning":false}) } else { json!({"spinning":true}) };
            }
        }
        // v0.15 Track E: the raid bar this agent sees, as the host's HUD draws it.
        if let Some(bar) = self.mobs.entities.raids.bar_for(agent.session.id) {
            state["raid"] = json!({"title":bar.title.text(),"progress":bar.progress});
        }
        if let Some(p) = agent.session.raid_omen_pos {
            state["raid_omen_position"] = json!([p.x, p.y, p.z]);
        }
        let time = if self.dimension.default_clock() == Some(crate::world::custom_dimension::Clock::End) {
            self.end_clock.rem_euclid(24_000) as f64 / 24_000.0
        } else {
            self.day_time
        };
        let raining = self.dimension.can_have_weather() && self.weather.raining;
        json!({"ok":true,"version":VERSION,"tick":self.clock.ticks(),"time":time,"raining":raining,"state":state})
    }
    /// Reconnect a rider when their session and level are both loaded.
    /// Guests in another level claim their seat in `place_returning_guest`.
    pub(super) fn resume_profile(&mut self, name: &str) -> Result<(), &'static str> {
        self.agents.resume_in_world(
            name,
            self.dimension.name(),
            self.session.player.pos,
            self.world_spawn_dimension,
        )?;
        if let Some(bot) = self.agents.players.get_mut(name)
            && !bot.active
            && bot.dimension.is_none_or(|d| d == self.dimension)
        {
            bot.agent.session.player.vehicle = self.mobs.entities.resume_vehicle(bot.id);
        }
        Ok(())
    }

    /// A desktop newcomer joins beside the host. On a dedicated
    /// server, PlayerSpawnFinder must inspect the terrain of the saved
    /// spawn level, even on the first login after a restart.
    pub(super) fn insert_new_player(&mut self, name: &str, mode: voxelcraft::rules::GameMode) -> &mut Bot {
        let away = !self.has_host() && self.keeps_levels() && self.world_spawn_dimension != self.dimension;
        let at = if self.has_host() {
            self.beside_host(mode)
        } else if away {
            let level = self.open_level(self.world_spawn_dimension);
            self.with_level(level, |g| g.first_spawn(mode, false))
        } else {
            self.first_spawn(mode, false)
        };
        let mut agent = Agent::new(at);
        if !self.has_host() {
            (agent.session.player.yaw, agent.session.player.pitch) = self.world_spawn_rotation();
        }
        agent.set_mode(mode);
        self.agents.insert(name.to_owned(), agent);
        let bot = self.agents.players.get_mut(name).unwrap();
        bot.dimension = away.then_some(self.world_spawn_dimension);
        bot
    }

    /// The profile a request acts for, made if it is new.
    pub(super) fn find_agent(&mut self, name: &str) -> Result<(), String> {
        if self.has_host() && name == self.lan.profile {
            return Err("player is the local host".into());
        }
        if self.pads.seated(name) || self.lan_owns(name) {
            return Err("player is controlled by a local gamepad or LAN client".into());
        }
        // Check every level and pending trip before resuming a profile.
        // A refused login must not bring a parked ride back into play.
        if self.online_bots().any(|(n, _)| n == name) {
            return Ok(());
        }
        if self.online_bots().count() >= 8 {
            return Err("eight agent players already active".into());
        }
        self.resume_profile(name)?;
        if !self.agents.players.contains_key(name) {
            if self.all_profiles().len() + self.agents.offline.len() >= 32 {
                return Err("profile limit reached".into());
            }
            // v1.0 R17d: a new player starts in the world's default game mode.
            self.insert_new_player(name, self.default_mode);
        }
        self.join_local_player(name);
        Ok(())
    }

    /// The host's map holds the inactive profiles. Only new players and
    /// worlds without persistent levels put everyone beside the host.
    pub(super) fn join_local_player(&mut self, name: &str) {
        self.agents.players.get_mut(name).unwrap().active = true;
        if self.keeps_levels() {
            self.place_returning_guest(name);
        } else {
            self.join_host_level();
        }
    }

    /// Settle this player's menu and ride in the level they are leaving.
    /// A menu action can run inside `with_level`, with the host held aside.
    pub(super) fn leave_local_player(&mut self, name: &str) {
        self.bring_home(name);
        let Some(bot) = self.agents.players.get_mut(name) else { return };
        bot.active = false;
        bot.screen_respawn = false;
        bot.clicked_portal = None;
        bot.gateway = None;
        bot.agent.session.stats.award(voxelcraft::session::stats::Custom::LeaveGame);
        if let Some(reply) = bot.reply.take() {
            let _ = reply.send(json!({"ok":false,"version":VERSION,"error":"player left"}));
        }
        self.track_leaving(name, None);
        if let Some(host) = self.across.held.first_mut()
            && let Some(bot) = self.agents.players.remove(name)
        {
            host.players.insert(name.to_owned(), bot);
        }
    }

    /// Process a bounded batch each frame. Timed commands reply once their final tick completes.
    pub(super) fn poll_agents(&mut self) {
        for _ in 0..32 {
            let Some(req) = self.agents.host.as_ref().and_then(|h| h.requests.try_recv().ok()) else {
                break;
            };
            let result = self.agent_request(&req);
            self.flush_deferred_commands();
            match result {
                Ok(Some(value)) => {
                    let _ = req.reply.send(value);
                }
                Ok(None) => {}
                Err(e) => {
                    let _ = req.reply.send(json!({"ok":false,"version":VERSION,"error":e}));
                }
            }
        }
    }

    /// The CLI listener's explicit access limit also applies on dedicated
    /// servers. Supplying an operator's name cannot lift that limit, and
    /// revoking their operator level must take effect for held actions.
    pub(super) fn cli_level(&self, name: &str) -> PermissionLevel {
        self.profile_level(name, false).min(PermissionLevel::guest(self.allow_commands, self.agents.cheats))
    }

    /// Check permissions and the command's syntax before activating a
    /// profile. Only after the join do we know which level to run it in.
    fn agent_request(&mut self, req: &Request) -> Result<Option<Value>, String> {
        let level = self.cli_level(&req.player);
        if !level.allows(&req.command) {
            let hint = if self.server.is_some() && self.agents.cheats && self.allow_commands {
                "the server has not granted this profile permission"
            } else if self.allow_commands {
                "agent cheats disabled; host needs --agent-cheats"
            } else {
                "the world's Allow Cheats is off"
            };
            let [message, context] = voxelcraft::agent::unknown_command(&req.command);
            return Err(format!("{message}\n{context}\n({hint})"));
        }
        let server = voxelcraft::commands::handles(&req.command, &self.command_players());
        let command = if server { None } else { Some(Command::parse(&req.command)?) };
        self.find_agent(&req.player)?;
        // These replies need no current world, even between levels.
        match &command {
            Some(Command::DefaultGameMode(mode)) => {
                let text = self.default_game_mode_command(*mode);
                return Ok(Some(json!({"ok":true,"version":VERSION,"message":text})));
            }
            Some(Command::Help) => {
                return Ok(Some(json!({"ok":true,"version":VERSION,"help":voxelcraft::agent::HELP})));
            }
            Some(Command::Catalog(query)) => return Ok(Some(catalog_reply(query)?)),
            Some(Command::Players) => {
                let mut online: Vec<_> = self.online_bots().collect();
                online.sort_unstable_by_key(|(name, _)| *name);
                let players: Vec<_> = online
                    .into_iter()
                    .map(|(name, b)| {
                        json!({"name":name, "id":b.id.0, "position":b.agent.session.player.pos.to_array(),
                        "dimension":b.dimension.unwrap_or(self.dimension).name()})
                    })
                    .collect();
                return Ok(Some(json!({"ok":true,"version":VERSION,"players":players})));
            }
            _ => {}
        }
        if matches!(command, Some(Command::Leave)) {
            if let Some(state) = self.with_player_level(&req.player, |g| {
                let id = g.agents.players[&req.player].id;
                g.leave_local_player(&req.player);
                g.agent_response(&g.bot_anywhere(id).unwrap().agent, 0)
            }) {
                return Ok(Some(state));
            }
            // A traveller has no current world to observe.
            self.leave_local_player(&req.player);
            return Ok(Some(json!({"ok":true,"version":VERSION})));
        }
        self.with_player_level(&req.player, |g| {
            if let Some(command) = command {
                return g.agent_action(req, command, level);
            }
            // Selectors and /execute run on the same server as the host's,
            // with this player's level as the source.
            if !g.command_typed(Some(&req.player), &req.command) {
                return Ok(Some(json!({"ok":true,"version":VERSION,"message":""})));
            }
            let reply = g.run_server_command(Some(&req.player), level, &req.command);
            g.apply_command_outputs();
            if !reply.errors.is_empty() {
                return Err(reply.errors.join("\n"));
            }
            Ok(Some(json!({"ok":true,"version":VERSION,"message":reply.feedback.join("\n")})))
        })
        .unwrap_or_else(|| Err("player is travelling; retry after arrival".into()))
    }

    /// Player actions and observations, with the player's level swapped in.
    fn agent_action(
        &mut self,
        req: &Request,
        command: Command,
        level: PermissionLevel,
    ) -> Result<Option<Value>, String> {
        let name = &req.player;
        let observation = matches!(command, Command::Observe(_) | Command::Recipes(..));
        if self.agents.players[name].reply.is_some() && !observation {
            return Err("player has a timed action in progress".into());
        }
        // A first click can precede the first tick in this level.
        let protection = self.spawn_protection_for_connection(name, true);
        self.agents.players.get_mut(name).unwrap().agent.session.protected_spawn = protection;
        let state = |g: &Self| Ok(Some(g.agent_response(&g.agents.players[name].agent, 0)));
        match command {
            Command::Dimension(to) => {
                if to == self.dimension {
                    return state(self);
                }
                if !self.keeps_levels() {
                    return Err("this world cannot keep another dimension loaded".into());
                }
                if self.agents.players[name].agent.session.vitals.is_dead() {
                    return Err("player is dead; respawn first".into());
                }
                let route = self.dimension_command_trip(name, to);
                self.depart_player(name, to, route);
                return Ok(Some(json!({"ok":true,"version":VERSION,"message":format!("Travelling to {}", to.name())})));
            }
            Command::Respawn => {
                let bot = self.agents.players.get_mut(name).unwrap();
                if !bot.agent.session.vitals.is_dead() {
                    return Err("player is alive".into());
                }
                // The reply travels with the bot until its ground loads.
                bot.reply = Some(req.reply.clone());
                if self.respawn_from_screen(name).is_none() {
                    return Ok(None);
                }
                self.agents.players.get_mut(name).unwrap().reply = None;
                return state(self);
            }
            Command::Sleep => {
                if self.agents.players[name].agent.session.vitals.is_dead() {
                    return Err("player is dead; respawn first".into());
                }
                self.agent_sleep(name)?;
                return state(self);
            }
            Command::Attack => match self.spectator_attack(Some(name)) {
                Some(false) => return Err("nothing to see through within reach".into()),
                Some(true) => return state(self),
                None => {}
            },
            Command::Place
                if self.keeps_levels()
                    && self.spectator_use(Some(name))
                    && self.agents.players[name].clicked_portal.is_some() =>
            {
                return state(self);
            }
            _ => {}
        }
        let mut bot = self.agents.players.remove(name).unwrap();
        // The request may arrive before the first operator sync in this level.
        bot.agent.session.operator = level >= PermissionLevel::Gamemasters;
        let result = (|| {
            let radius = if let Command::Observe(r) = command { r } else { 0 };
            match command {
                Command::Hotbar(load, row) => {
                    if !bot.agent.session.mode.is_creative() {
                        return Err("saved hotbars need creative mode".into());
                    }
                    if load {
                        self.hotbars.load(row as usize, &mut bot.agent.session.inventory);
                    } else {
                        self.hotbars.store(row as usize, &bot.agent.session.inventory);
                        self.save_hotbars();
                    }
                    return Ok(Some(json!({"ok":true,"version":VERSION})));
                }
                // v0.18 Track 5: the agent's recipe book page.
                Command::Recipes(filter, query) => {
                    let page = bot.agent.recipe_list(&self.world, filter, &query);
                    return Ok(Some(json!({"ok":true,"version":VERSION,"recipe_book":page})));
                }
                Command::Time(_) | Command::TimeAdd(_) => {
                    self.host_command(command)?;
                }
                Command::TimeQuery(_) => {
                    let message = self.host_command(command)?;
                    return Ok(Some(json!({"ok":true,"version":VERSION,"message":message})));
                }
                Command::Weather(kind, duration) => self.apply_weather(kind, duration),
                // v1.10 Track 2 (UX-03c): on the targeted container's screen.
                Command::MenuSlot(action) => self.agent_menu_click(&mut bot, action)?,
                _ => {
                    let mut others = self.agents.positions();
                    if self.host_present() {
                        others.push(self.session.player.pos);
                    }
                    // Review S6: the rules as they are now, not as of the
                    // profile's last tick (a restored profile has had none).
                    let cover = self.interaction_cover(&bot.agent.session, bot.agent.selected);
                    let result = self.mobs.entities.with_interaction_cover(cover, |entities| {
                        bot.agent.execute_with_rules(command, &self.gamerules, &mut self.world, entities, &others)
                    });
                    if let Some(cell) = bot.agent.placed_structure.take() {
                        self.world.structure_author(cell, &req.player);
                    }
                    // The local CLI has no sign editor. A place can
                    // open one even when it returns a usage error.
                    // A later explicit sign command claims its own.
                    self.world.cancel_sign_edit(bot.id);
                    result?;
                }
            }
            if bot.agent.remaining > 0 && !observation {
                bot.reply = Some(req.reply.clone());
                Ok(None)
            } else if observation {
                Ok(Some(self.agent_response(&bot.agent, radius)))
            } else {
                Ok(Some(self.agent_action_reply(&mut bot.agent, radius)))
            }
        })();
        let sign_click = bot.agent.session.has_sign_click();
        let book_use = bot.agent.book_use.take();
        self.agents.players.insert(name.clone(), bot);
        if sign_click {
            self.run_sign_click(Some(name), false);
        }
        if let Some(used) = book_use {
            self.resolve_book_use(Some(name), used);
        }
        if (sign_click || book_use.is_some()) && result.is_ok() && self.agents.players.contains_key(name) {
            return state(self);
        }
        result
    }

    pub(super) fn tick_agents(&mut self) {
        // Only followers in the single-level fallback wait for the host.
        let waiting = self.arrival.is_some() && !self.unattended;
        if !self.unattended && !self.keeps_levels() {
            self.join_host_level();
        }
        let mut respawns = Vec::new();
        let attackers = self.player_attackers();
        // A held CLI mine can run for many ticks. Recheck nearby players
        // here before taking their sessions out of the level.
        let mut covers = Vec::new();
        for bot in self.agents.players.values().filter(|b| b.active && b.reply.is_some() && b.agent.remaining > 0) {
            if bot.agent.session.holds_debug_stick(bot.agent.selected)
                && let Some(cover) = self.interaction_cover(&bot.agent.session, bot.agent.selected)
            {
                covers.push((bot.id, cover));
            }
        }
        let mut players = std::mem::take(&mut self.agents.players);
        let mut lines = Vec::new();
        // v1.7 Track 6: where each player is, for `/spectate`'s cameras:
        // those of this level who are alive (`ServerPlayer.tick`).
        let host = (self.host_here() && self.host_watchable()).then_some((&self.session, self.body.actions.selected));
        let watched: Vec<(PlayerId, Watched)> = (host.into_iter())
            .chain(players.values().filter(|b| b.active).map(|b| (&b.agent.session, b.agent.selected)))
            .filter(|(s, _)| !s.vitals.is_dead())
            .map(|(s, selected)| (s.id, Watched::of(s, selected)))
            .collect();
        // Whoever watches one that left the level waits to go along.
        let mut left: Vec<PlayerId> =
            players.values().filter_map(|b| super::spectator::along::watched_player(&b.agent.session)).collect();
        left.retain(|&id| players.values().all(|b| b.id != id) && self.plays_elsewhere(id));
        for (name, bot) in players.iter_mut().filter(|(_, b)| b.active && !(waiting && b.follows_host)) {
            if bot.agent.session.camera.is_some() {
                let sneaking = bot.agent.session.player.sneaking || bot.agent.movement_input().descend;
                let watching = super::spectator::along::watched_player(&bot.agent.session);
                if !sneaking && watching.is_some_and(|id| left.contains(&id)) {
                    super::spectator::along::hold_camera(&mut bot.agent.session);
                } else {
                    let find = |id| watched.iter().find(|w| w.0 == id).map(|w| w.1);
                    bot.agent.session.follow_camera(&self.world, &self.mobs.entities, find, sneaking);
                }
            }
            let cli = !bot.lan_guest && !self.pads.seated(name);
            bot.agent.session.protected_spawn = self.spawn_protection_for_connection(name, cli);
            let level = if cli { self.cli_level(name) } else { self.profile_level(name, bot.lan_guest) };
            bot.agent.session.operator = level >= PermissionLevel::Gamemasters;
            let cover = covers.iter().find_map(|&(id, cover)| (id == bot.id).then_some(cover));
            let sprint_cancelled = self.mobs.entities.with_interaction_cover(cover, |entities| {
                bot.agent.tick_rules(&mut self.world, entities, self.difficulty, &self.gamerules)
            });
            if sprint_cancelled {
                self.pads.stop_sprint(name);
            }
            // A delayed destroy can finish after a tool switch, outside
            // the hand button callback. Send its feedback to the owner.
            if !cli && let Some(text) = bot.agent.debug_stick_message.take() {
                if bot.lan_guest {
                    if let Some(peer) = self.lan.peers.iter_mut().find(|p| p.profile_name() == Some(name)) {
                        peer.show(super::server_commands::title_to_json(
                            &voxelcraft::commands::TitleChange::ActionBar(text.into()),
                        ));
                    }
                } else {
                    bot.view.bar.show(voxelcraft::text::Text::plain(text));
                }
            }
            // v1.0 gap Track 8f: the message names the killer and the
            // player by their profile names, and goes to every chat.
            // v1.0 gap Track 8g: any attacker, mob or player.
            let vitals = &mut bot.agent.session.vitals;
            let entities = &self.mobs.entities;
            vitals.name_killer(|owner| match owner {
                crate::entity::trident::Owner::Player(id) => attackers.get(&id).cloned(),
                crate::entity::trident::Owner::Mob(uid) => entities.attacker(uid),
            });
            if vitals.is_dead() && !bot.announced && self.gamerules.bool("show_death_messages") {
                let shown = self.scoreboard.decorated(name).0;
                lines.push((name.clone(), crate::simulation::death_message::line(&shown, vitals.death.as_deref())));
            }
            let died = vitals.is_dead() && !bot.announced;
            bot.announced = vitals.is_dead();
            if died {
                bot.agent.close_menu(&mut self.mobs.entities);
                if bot.lan_guest {
                    self.lan.forget_menu(name);
                } else {
                    self.pads.forget_menu(name);
                }
            }
            // `ServerPlayer.die` stores `lastDeathLocation` before an
            // immediate or hardcore respawn can clear the dead state.
            bot.agent.session.record_death(&self.world);
            // Local seats and LAN clients can use their death screen in
            // Hardcore. CLI players have no screen and spectate at once.
            if self.hardcore && cli {
                bot.agent.hardcore_spectate();
            } else if self.gamerules.respawns_immediately(self.hardcore) && bot.agent.session.vitals.is_dead() {
                bot.screen_respawn = true;
            }
            if cli && bot.screen_respawn {
                // A trip can remove the player, so wait for the map below.
                respawns.push(name.clone());
            }
            if bot.agent.remaining == 0
                && !bot.screen_respawn
                && let Some(reply) = bot.reply.take()
            {
                let _ = reply.send(self.agent_action_reply(&mut bot.agent, 0));
            }
        }
        self.agents.players = players;
        for name in respawns {
            if self.respawn_from_screen(&name).is_some()
                && let Some(bot) = self.agents.players.get_mut(&name)
                && let Some(reply) = bot.reply.take()
            {
                let _ = reply.send(self.agent_response(&self.agents.players[&name].agent, 0));
            }
        }
        // A LAN guest's copies of the others aren't where deaths happen; the
        // host's messages reach its chat.
        if self.lan.client.is_none() {
            for (name, line) in lines {
                // v1.11 Track 1: a dedicated server logs it as its chat.
                if !self.console.echo {
                    log::info!("{line}");
                }
                self.announce_death(&name, &line);
            }
        }
    }
    /// Fallback for worlds that cannot keep another level loaded.
    pub(super) fn join_host_level(&mut self) {
        let here = self.dimension;
        // Every tick asks this, and nearly always nobody comes.
        if !self.agents.players.values().any(|b| b.active && b.dimension.is_some_and(|d| d != here)) {
            self.agents.players.values_mut().filter(|b| b.active).for_each(|b| b.dimension = None);
            return;
        }
        let beside = self.beside_host(voxelcraft::rules::GameMode::Survival);
        for bot in self.agents.players.values_mut().filter(|b| b.active) {
            match bot.dimension.take() {
                Some(d) if d != here => {
                    // An inactive controller or CLI player may still own
                    // a parked vehicle in the level they left. A level
                    // that hasn't opened yet checks the saved dimension
                    // in restore_rides instead.
                    if let Some(level) = self.levels.iter_mut().find(|l| l.dimension == d)
                        && let Some(vehicle) = level.entities.resume_vehicle(bot.id)
                    {
                        level.entities.leave_vehicle(bot.id, vehicle);
                    }
                    bot.agent.session.player.pos = beside;
                    bot.agent.previous_pos = beside;
                    bot.agent.session.player.vel = DVec3::ZERO;
                    bot.agent.session.vitals.reset_fall_at(beside.y);
                }
                _ => {}
            }
        }
    }

    /// A CLI player, seat or guest first travels to its own level and waits for the
    /// complete stand-up search. Only after the block check can a failed
    /// spawn send the player onward to the shared spawn's level.
    pub(super) fn respawn_from_screen(&mut self, name: &str) -> Option<bool> {
        if self.respawn_elsewhere(name) {
            return None;
        }
        let bot = self.agents.players.get_mut(name)?;
        if !bot.agent.session.vitals.is_dead() {
            bot.screen_respawn = false;
            bot.missing_spawn = false;
            return None;
        }
        bot.screen_respawn = bot.agent.hold_for_respawn_ground(&self.world);
        if bot.screen_respawn {
            return None;
        }
        let mode = bot.agent.session.mode;
        let who = super::lan::PlayerRef::Agent(name.to_owned());
        let (at, yaw, missing) = match self.respawn_point_of(&who) {
            Some(place) => place,
            None if self.keeps_levels() => {
                self.agents.players.get_mut(name)?.missing_spawn = true;
                self.respawn_elsewhere(name);
                return None;
            }
            // The single-level fallback cannot take the host along.
            None => (self.beside_host(mode), voxelcraft::session::DEFAULT_SPAWN_YAW, false),
        };
        let bot = self.agents.players.get_mut(name)?;
        let missing = std::mem::take(&mut bot.missing_spawn) || missing;
        let agent = &mut bot.agent;
        agent.respawn_at(at, yaw);
        // Hardcore's Spectate World, as the server does for `PERFORM_RESPAWN`.
        if self.hardcore {
            agent.set_mode(voxelcraft::rules::GameMode::Spectator);
        }
        if !bot.lan_guest {
            self.sync_listeners();
            self.local_respawn_sound(&who);
        }
        Some(missing)
    }

    /// Only the single-level fallback takes other players along on host
    /// travel. A command can give each of them a destination.
    pub(super) fn relocate_agents(&mut self) {
        let sent = std::mem::take(&mut self.command_arrivals);
        let fallback = !self.keeps_levels();
        let follows = |b: &Bot| b.follows_host || (fallback && b.active && !b.lan_guest);
        if !self.agents.players.values().any(follows) {
            return;
        }
        let beside = self.beside_host(voxelcraft::rules::GameMode::Survival);
        for bot in self.agents.players.values_mut().filter(|b| follows(b)) {
            bot.follows_host = false;
            let to = sent.iter().find(|(id, _)| *id == bot.id).map(|t| t.1);
            // A same-level End gateway also relocates local followers.
            bot.agent.session.stop_riding(&mut self.mobs.entities);
            let at = to.unwrap_or(beside);
            bot.agent.session.player.pos = at;
            bot.agent.previous_pos = at;
            bot.agent.session.player.vel = DVec3::ZERO;
            // `/tp` keeps the distance fallen (`performTeleport`).
            match to {
                Some(_) => bot.agent.session.vitals.arrive_at(at.y),
                None => bot.agent.session.vitals.reset_fall_at(at.y),
            }
            bot.agent.remaining = 0;
            bot.agent.session.sleeping = None;
            bot.view.arrive();
            if let Some(reply) = bot.reply.take() {
                let _ = reply.send(json!({
                    "version": VERSION, "ok": false, "error": "host changed dimension; observe before continuing"
                }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_lists_javas_creative_tabs() {
        let tabs = super::catalog_reply("tabs").unwrap();
        let ids: Vec<&str> = tabs["tabs"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap()).collect();
        assert_eq!(ids.first(), Some(&"building_blocks"));
        assert!(ids.contains(&"spawn_eggs") && !ids.contains(&"op_blocks"));
        let eggs = super::catalog_reply("tab:spawn_eggs creeper").unwrap();
        let names: Vec<&str> = eggs["items"].as_array().unwrap().iter().map(|i| i["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["creeper spawn egg"]);
        assert!(super::catalog_reply("tab:nothing").is_err());
        // A plain query is the old flat list.
        assert!(super::catalog_reply("stone").unwrap()["items"].as_array().unwrap().len() > 1);
        assert_eq!(
            voxelcraft::agent::Command::parse("hotbar save 3")
                .ok()
                .map(|c| matches!(c, voxelcraft::agent::Command::Hotbar(false, 2))),
            Some(true)
        );
        assert!(voxelcraft::agent::Command::parse("hotbar load 10").is_err());
    }

    #[test]
    fn host_travel_interrupts_a_timed_action_with_a_versioned_reply() {
        use crate::app::server::tests::{open_test_server, start_cli_request};

        let (mut game, dir) = open_test_server("cli-host-travel");
        game.server = None;
        game.agents.insert("Agent".into(), Agent::new(game.session.player.pos));
        let response = start_cli_request(&mut game, "wait 40");
        let bot = game.agents.players.get_mut("Agent").unwrap();
        assert!(bot.reply.is_some());
        assert_eq!(bot.agent.remaining, 40);
        bot.follows_host = true;
        game.relocate_agents();
        let reply = response();
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["version"], VERSION);
        assert_eq!(reply["error"], "host changed dimension; observe before continuing");
        assert!(game.agents.players["Agent"].reply.is_none());
        assert_eq!(game.agents.players["Agent"].agent.remaining, 0);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn debug_stick_cli_click_checks_current_access_and_replies_once() {
        use crate::app::server::tests::{cli_request, open_test_server, start_cli_request};
        use crate::inventory::Stack;
        use crate::item::Item;
        use crate::world::block::Block;

        let (mut game, dir) = open_test_server("debug-stick-cli");
        game.server = None;
        game.allow_commands = true;
        game.agents.cheats = true;
        game.world.load_test_column(glam::IVec2::ZERO, 63);
        let cell = IVec3::new(6, 65, 4);
        assert!(game.world.set_block(cell, Block::LOG));
        let mut agent = Agent::new(DVec3::new(4.5, 64., 4.5));
        agent.set_mode(voxelcraft::rules::GameMode::Creative);
        agent.session.inventory.slots[0] = Some(Stack::new(Item::DEBUG_STICK, 1));
        game.agents.insert("Agent".into(), agent);
        let blocked = start_cli_request(&mut game, "mine 1");
        // The host moved into the ray after the command arrived.
        game.session.player.pos = DVec3::new(5.5, 64., 4.5);
        game.tick_agents();
        let reply = blocked();
        assert!(reply.get("message").is_none(), "{reply}");
        assert_eq!(game.world.get_block(cell), Some(Block::LOG));
        game.session.player.pos.x = 7.5;
        let select = cli_request(&mut game, "attack");
        assert_eq!(select["message"], r#"selected "axis" (y)"#, "{select}");
        let observe = cli_request(&mut game, "observe");
        assert_eq!(observe["ok"], true, "{observe}");
        assert!(observe.get("message").is_none());
        game.tick_agents();
        game.agents.cheats = false;
        let use_denied = cli_request(&mut game, "place");
        assert!(use_denied.get("message").is_none());
        assert_eq!(game.world.get_block(cell), Some(Block::LOG));
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_cli_operator_needs_listener_access_for_the_spawn_exemption() {
        use crate::app::server::tests::{cli_request, open_test_server, start_cli_request};
        use crate::{inventory::Stack, item::Item, world::block::Block};
        let (mut game, dir) = open_test_server("cli-spawn");
        game.allow_commands = true;
        game.agents.cheats = false;
        game.world.load_test_column(glam::IVec2::ZERO, 63);
        let wall = IVec3::new(6, 65, 4);
        game.world_spawn = wall;
        assert!(game.world.set_block(wall, Block::LOG));
        let mut player = Agent::new(DVec3::new(4.5, 64., 4.5));
        player.set_mode(voxelcraft::rules::GameMode::Creative);
        player.session.inventory.slots[0] = Some(Stack::new(Item::from_block(Block::STONE), 8));
        game.agents.insert("Agent".into(), player);
        game.run_console_command("op Agent");

        // The first command activates the profile before the first tick.
        let refused = cli_request(&mut game, "place");
        assert_eq!(refused["ok"], false, "{refused}");
        assert!(refused["error"].as_str().unwrap().contains("spawn protection"));
        assert_eq!(game.world.get_block(wall - IVec3::X), Some(Block::AIR));
        assert_eq!(game.spawn_protection_for("Agent"), Some((wall, 16)));
        let pending = start_cli_request(&mut game, "mine 1");
        game.tick_agents();
        assert_eq!(pending()["ok"], true);
        assert_eq!(game.world.get_block(wall), Some(Block::LOG));
        let session = &game.agents.players["Agent"].agent.session;
        assert_eq!(session.protected_spawn, Some((wall, 16)));
        assert!(session.inventory.get(0).is_some());

        game.agents.cheats = true;
        assert_eq!(game.spawn_protection_for("Agent"), None);
        let allowed = cli_request(&mut game, "place");
        assert_eq!(allowed["ok"], true, "{allowed}");
        assert_eq!(game.world.get_block(wall - IVec3::X), Some(Block::STONE));
        game.run_console_command("deop Agent");
        assert_eq!(game.spawn_protection_for("Agent"), None, "the last operator left the list");
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_dedicated_cli_mine_rechecks_the_operator_list_and_the_listener_limit() {
        use crate::app::server::tests::{cli_request, join_player, open_test_server, start_cli_request};
        use crate::{inventory::Stack, item::Item, world::block::Block};

        let (mut game, dir) = open_test_server("debug-stick-permissions");
        game.allow_commands = true;
        game.agents.cheats = true;
        game.world.load_test_column(glam::IVec2::ZERO, 63);
        let cell = IVec3::new(6, 65, 4);
        assert!(game.world.set_block(cell, Block::LOG));
        let mut agent = Agent::new(DVec3::new(4.5, 64., 4.5));
        agent.set_mode(voxelcraft::rules::GameMode::Creative);
        agent.session.inventory.slots[0] = Some(Stack::new(Item::DEBUG_STICK, 1));
        game.agents.insert("Agent".into(), agent);
        game.agents.players.get_mut("Agent").unwrap().active = true;
        game.run_console_command("op Agent");
        assert_eq!(game.cli_level("Agent"), PermissionLevel::Gamemasters);
        assert_eq!(game.player_level("Agent"), PermissionLevel::Gamemasters);
        let permission = |game: &mut Game| {
            let view = game.mod_view();
            let level = view.people.iter().find(|p| p.name == "Agent").unwrap().permission;
            game.take_mod_view(view);
            level
        };
        assert_eq!(permission(&mut game), 2);
        let pending = start_cli_request(&mut game, "mine 1");
        game.run_console_command("deop Agent");
        game.tick_agents();
        let reply = pending();
        assert!(reply.get("message").is_none(), "{reply}");
        assert!(!game.agents.players["Agent"].agent.session.operator);
        assert_eq!(game.world.get_block(cell), Some(Block::LOG));
        game.run_console_command("op Agent");
        game.agents.cheats = false;
        assert_eq!(game.cli_level("Agent"), PermissionLevel::All);
        game.sync_operators();
        assert!(!game.agents.players["Agent"].agent.session.operator);
        assert_eq!(game.player_level("Agent"), PermissionLevel::All);
        assert_eq!(permission(&mut game), 0);
        game.agents.cheats = true;
        let pending = start_cli_request(&mut game, "mine 1");
        game.tick_agents();
        let reply = pending();
        assert_eq!(reply["message"], r#"selected "axis" (y)"#, "{reply}");
        // The same profile joining as a guest takes its network
        // permissions. A CLI command cannot borrow the live profile.
        let id = game.agents.players["Agent"].id;
        assert_eq!(cli_request(&mut game, "leave")["ok"], true);
        game.agents.cheats = false;
        let guest = join_player(&mut game, "Agent");
        assert_eq!(game.agents.players["Agent"].id, id);
        assert_eq!(game.player_level("Agent"), PermissionLevel::Owners);
        assert_eq!(game.spawn_protection_for("Agent"), None);
        assert_eq!(permission(&mut game), 4);
        game.agents.cheats = true;
        let before = game.default_mode;
        let refused = cli_request(&mut game, "defaultgamemode adventure");
        assert_eq!(refused["ok"], false, "{refused}");
        assert_eq!(game.default_mode, before);
        drop(guest);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn saving_returns_work_and_crafting_inputs_without_mutating_live_slots() {
        use crate::inventory::{SLOTS, Stack};
        use crate::item::Item;
        let mut agents = Agents::default();
        let mut agent = Agent::new(DVec3::ZERO);
        agent.session.inventory.slots.fill(Some(Stack::new(Item::STICK, 64)));
        agent.session.work = [
            Some(Stack::new(Item::ENCHANTED_BOOK, 1)),
            Some(Stack::new(Item::LAPIS_LAZULI, 3)),
            Some(Stack::new(Item::NETHERITE_INGOT, 2)),
        ];
        agent.grid.cells[0] = Some(Stack::new(Item::DIAMOND, 1));
        agents.insert("Player2".into(), agent);
        let bot = &agents.players["Player2"];
        let grid = &bot.agent.grid;
        let text = json!([profile("Player2", bot, "overworld")]).to_string();
        let mut restored = Agents::default();
        restored.restore(&text, "overworld", DVec3::ZERO);
        restored.resume("Player2", "overworld", DVec3::ZERO).unwrap();
        let inv = &mut restored.players.get_mut("Player2").unwrap().agent.session.inventory;
        assert_eq!(inv.slots.iter().flatten().count(), SLOTS);
        assert_eq!(
            inv.take_spill(),
            bot.agent.session.work.into_iter().chain(grid.cells).flatten().collect::<Vec<_>>()
        );
        assert_eq!(restored.players["Player2"].agent.session.work, [None; 3]);
        assert!(bot.agent.session.work.iter().all(Option::is_some));
        assert!(grid.cells[0].is_some());
    }

    #[test]
    fn an_unreadable_inventory_leaves_the_saved_profile_intact() {
        for key in ["inventory", "ender_chest"] {
            let mut agents = Agents::default();
            let mut p = json!({"name":"Alex", "id":1, "dimension":"overworld", "health":15});
            p[key] = json!("damaged");
            agents.restore(&format!("[{p}]"), "overworld", DVec3::ZERO);
            assert!(agents.resume("Alex", "overworld", DVec3::ZERO).is_err());
            assert!(agents.players.is_empty());
            assert_eq!(agents.offline["Alex"], p);
        }
    }

    #[test]
    fn profiles_restore_without_reactivating_or_losing_inventory() {
        let spawn = DVec3::new(1.0, 150.0, 2.0);
        let mut agents = Agents::default();
        let mut agent = Agent::new(DVec3::new(300.0, 100.0, -250.0));
        agent.session.inventory.add(crate::item::Item::DIAMOND, 3);
        agent.creative = true;
        agent.selected = 2;
        agent.session.spawn_bed = Some(IVec3::new(4, 70, -2));
        agent.session.spawn_angle = [-135.5, 20.0];
        agent.session.player.flying = true;
        agent.session.vitals.hunger = crate::simulation::survival::Hunger::restore(8.0, 2.0, 1.0);
        agent.session.vitals.xp = crate::simulation::experience::Experience::restore(7, 4, 90);
        agent.session.vitals.time_since_rest = 123456;
        assert!(agent.session.tags.add("red"));
        // v1.5 Track 5: a split-screen player's or LAN guest's own progress.
        let biomes = voxelcraft::advancement::by_key("adventure/adventuring_time").unwrap();
        agent.session.advancements.grant(biomes, "minecraft:plains", 0);
        agent.session.stats.award(voxelcraft::session::stats::Custom::LeaveGame);
        agents.insert("builder".into(), agent);
        agents.players.get_mut("builder").unwrap().active = true;
        let text = agents.serialize("overworld");
        let mut restored = Agents::default();
        restored.restore(&text, "overworld", spawn);
        assert!(restored.players.is_empty());
        restored.resume("builder", "overworld", spawn).unwrap();
        let bot = &restored.players["builder"];
        assert_eq!(bot.id, PlayerId(1), "stable ID survives saving");
        assert!(!bot.active);
        assert!(bot.agent.session.player.flying);
        assert_eq!(bot.agent.selected, 2);
        assert_eq!(bot.agent.session.player.pos, DVec3::new(300.0, 100.0, -250.0));
        assert_eq!(bot.agent.session.inventory.get(0).unwrap().count, 3);
        assert_eq!(bot.agent.session.vitals.hunger.food, 8.0);
        assert_eq!(bot.agent.session.vitals.time_since_rest, 123456);
        assert!(bot.agent.session.tags.has("red"), "v1.4 Track 5: command tags");
        assert!(bot.agent.session.advancements.has(biomes, "minecraft:plains"), "v1.5 Track 5");
        assert_eq!(bot.agent.session.stats.get(voxelcraft::session::stats::Custom::LeaveGame), 1);
        assert_eq!(bot.agent.session.vitals.xp, crate::simulation::experience::Experience::restore(7, 4, 90));
        assert_eq!(bot.agent.session.spawn_bed, Some(IVec3::new(4, 70, -2)));
        assert_eq!(bot.agent.session.spawn_angle, [-135.5, 20.0], "v1.0 R2: the stored spawn angle");
        // v1.10 Track 1: restored with the host elsewhere, the profile stays
        // where it was in its own level, and saves it again.
        let saved_at = restored.players["builder"].agent.session.player.pos;
        restored.restore(&text, "nether", spawn);
        restored.resume("builder", "nether", spawn).unwrap();
        let bot = &restored.players["builder"];
        assert_eq!(bot.agent.session.player.pos, saved_at);
        assert_eq!(bot.dimension, Some(crate::world::terrain::Dimension::Overworld));
        assert_eq!(bot.id, PlayerId(1));
        assert!(restored.serialize("nether").contains(r#""dimension":"overworld""#));
        // A profile naming no level starts at the spawn with the host; seen
        // credits come back.
        restored.restore(r#"[{"name":"old","position":[5.0,70.0,5.0],"seen_credits":true}]"#, "nether", spawn);
        restored.resume("old", "nether", spawn).unwrap();
        assert_eq!(restored.players["old"].agent.session.player.pos, spawn);
        assert_eq!(restored.players["old"].dimension, None);
        assert!(restored.players["old"].seen_credits);
        assert!(restored.serialize("nether").contains(r#""seen_credits":true"#));
    }

    #[test]
    fn old_controller_beds_move_onto_profiles() {
        let mut agents = Agents::default();
        agents.restore(r#"[{"name":"Player2"},{"name":"Player3","bed":[9,9,9]}]"#, "overworld", DVec3::ZERO);
        agents.restore_pad_beds("Player2=1,-2,3;Player3=4,5,6;Ghost=7,8,9;Player4=a,b,c");
        agents.resume("Player2", "overworld", DVec3::ZERO).unwrap();
        agents.resume("Player3", "overworld", DVec3::ZERO).unwrap();
        assert_eq!(agents.players["Player2"].agent.session.spawn_bed, Some(IVec3::new(1, -2, 3)));
        assert_eq!(agents.players["Player3"].agent.session.spawn_bed, Some(IVec3::new(9, 9, 9)), "newer bed wins");
        assert_eq!(agents.players.len(), 2);
    }

    #[test]
    fn profiles_without_ids_get_unique_ones() {
        let spawn = DVec3::new(0.0, 100.0, 0.0);
        let text = r#"[{"name":"a","id":5},{"name":"b"},{"name":"c","id":5},{"name":"d","id":0}]"#;
        let mut agents = Agents::default();
        agents.restore(text, "overworld", spawn);
        for name in ["a", "b", "c", "d"] {
            agents.resume(name, "overworld", spawn).unwrap();
        }
        let ids: Vec<u32> = ["a", "b", "c", "d"].iter().map(|n| agents.players[*n].id.0).collect();
        assert_eq!(ids[0], 5);
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 4, "{ids:?}");
        assert!(ids.iter().all(|&id| id != 0), "{ids:?}");
    }

    #[test]
    fn the_largest_saved_id_does_not_overflow_new_ids() {
        let text = format!(r#"[{{"name":"max","id":{}}},{{"name":"old"}}]"#, u32::MAX);
        let mut agents = Agents::default();
        agents.restore(&text, "overworld", DVec3::ZERO);
        agents.insert("new".into(), Agent::new(DVec3::ZERO));
        agents.resume("max", "overworld", DVec3::ZERO).unwrap();
        agents.resume("old", "overworld", DVec3::ZERO).unwrap();
        assert_eq!(agents.players["max"].id, PlayerId(u32::MAX));
        assert_eq!(agents.players["old"].id, PlayerId(1));
        assert_eq!(agents.players["new"].id, PlayerId(2));
    }

    /// v1.10 Track 1: players in other levels or on trips keep their IDs
    /// from new profiles, and those in the game count as online (their
    /// pearls keep flying) wherever they are.
    #[test]
    fn players_elsewhere_keep_their_ids_and_count_as_online() {
        let mut agents = Agents::default();
        agents.reserve_away([(PlayerId(1), true), (PlayerId(2), false), (PlayerId(1), true)]);
        assert_eq!(agents.away_ids, vec![PlayerId(1), PlayerId(2)]);
        agents.insert("new".into(), Agent::new(DVec3::ZERO));
        assert_eq!(agents.players["new"].id, PlayerId(3));
        assert!(agents.online(PlayerId::HOST) && agents.online(PlayerId(1)));
        assert!(!agents.online(PlayerId(2)), "an inactive profile elsewhere is offline");
        assert!(!agents.online(PlayerId(3)), "an inactive profile here is offline");
        agents.players.get_mut("new").unwrap().active = true;
        assert!(agents.online(PlayerId(3)));
    }
}
