//! Embedded agent hosting in the desktop world. Gameplay mutations stay on the game thread.
use super::Game;
use crossbeam_channel::Sender;
use glam::{DVec3, IVec3};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use voxelcraft::{
    agent::{Agent, Command, PermissionLevel},
    control::{Host, VERSION},
    entity::{PlayerId, Target},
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
    /// Glide timing for a split-screen listener away from the host.
    pub elytra_sound: super::sound_instances::ElytraSound,
    /// v1.0 gap Track 8f: this death's message has gone out (a death from
    /// a blast or another player's hit lands outside the agent's own tick).
    pub announced: bool,
    /// v1.0 R17c: the player's Skin Customization parts and Main Hand
    /// (Java's `ClientInformation.modelCustomisation` and `mainHand`): a LAN
    /// guest's own, sent with `client_info`; Java's defaults otherwise.
    pub look: (voxelcraft::entity::player_model::ModelParts, bool),
    /// v1.1 Track 1 (PLY-03c): a respawn waits for its bed's ground to load
    /// (as the host's does), held there meanwhile; the reply goes once it's
    /// done.
    pub respawning: bool,
    /// v1.2 Track 5 (PLY-03c): a controller seat's or LAN guest's death
    /// screen respawn waiting for its bed's ground
    /// ([`Game::respawn_from_screen`]).
    pub screen_respawn: bool,
    /// v1.5 Track 6 (DEF-04): this player's skin layer this frame
    /// (`Game::update_skins`).
    pub skin_ref: voxelcraft::entity::player_model::SkinRef,
    /// v1.10 Track 1: the level this player is in when it isn't the host's
    /// (a LAN guest playing in another, or a profile that left one); `None`
    /// with the host. Saved as the profile's `dimension`.
    pub dimension: Option<crate::world::terrain::Dimension>,
    /// v1.10 Track 1: played by a LAN guest, who travels alone.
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
    fn new(id: PlayerId, mut agent: Agent) -> Self {
        agent.session.id = id;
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
            respawning: false,
            screen_respawn: false,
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
        self.players.insert(name, Bot::new(id, agent));
    }
    /// Active agents as mob targets.
    pub fn targets(&self) -> impl Iterator<Item = Target> + '_ {
        self.players.values().filter(|b| b.active).map(|b| Target {
            invulnerable: b.agent.creative || b.agent.session.mode.invulnerable(),
            last_hurt: b.agent.session.vitals.cooling_down(),
            spectator: b.agent.session.mode == voxelcraft::rules::GameMode::Spectator,
            alive: !b.agent.session.vitals.is_dead(),
            look: b.agent.session.player.forward().as_dvec3(),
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
    /// Restores valid profiles. v1.10 Track 1: each keeps the level it was
    /// saved in ([`Bot::dimension`]); one naming no level starts at `spawn`
    /// in the host's.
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
            // A pre-dimensions profile starts with the host as of load,
            // even if the host has travelled before the guest rejoins.
            if p["dimension"].as_str().and_then(crate::world::terrain::Dimension::from_name).is_none() {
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

    /// Bring a returning player into the host's level before placing them
    /// in their saved dimension. New players still get a fresh session.
    fn resume(&mut self, name: &str, dimension: &str, spawn: DVec3) -> Result<Option<&mut Bot>, &'static str> {
        if let Some(p) = self.offline.get(name) {
            let pos = p["position"]
                .as_array()
                .filter(|v| v.len() == 3)
                .and_then(|v| Some(DVec3::new(v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?)))
                .filter(|p| p.is_finite() && p.abs().max_element() <= 30_000_000.0)
                .unwrap_or(spawn);
            let level = p[voxelcraft::lan::travel::DIMENSION_KEY]
                .as_str()
                .and_then(crate::world::terrain::Dimension::from_name);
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
                Some(IVec3::new(x.as_i64()? as i32, y.as_i64()? as i32, z.as_i64()? as i32))
            };
            agent.session.spawn_bed = block_pos("bed");
            agent.session.spawn_point = block_pos("spawn_point");
            agent.session.spawn_anchor = block_pos("spawn_anchor");
            agent.session.restore_spawn_angle(p["spawn_angle"].as_str());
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
            let mut bot = Bot::new(profile_id(p).expect("reserved at load"), agent);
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
    fn agent_response(&self, agent: &Agent, radius: i32) -> Value {
        let mut state = agent.observe(&self.world, radius);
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
                state["compass"] = if overworld {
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
        json!({"ok":true,"version":VERSION,"tick":self.clock.ticks(),"time":self.day_time,"raining":self.weather.raining,"state":state})
    }
    /// Reconnect a rider when their session and level are both loaded.
    /// Guests in another level claim their seat in `place_returning_guest`.
    pub(super) fn resume_profile(&mut self, name: &str) -> Result<(), &'static str> {
        self.agents.resume(name, self.dimension.name(), self.session.player.pos)?;
        if let Some(bot) = self.agents.players.get_mut(name)
            && !bot.active
            && bot.dimension.is_none_or(|d| d == self.dimension)
        {
            bot.agent.session.player.vehicle = self.mobs.entities.resume_vehicle(bot.id);
        }
        Ok(())
    }

    /// The profile a request acts for, made if it is new.
    pub(super) fn find_agent(&mut self, name: &str) -> Result<(), String> {
        if self.pads.seated(name) || self.lan_owns(name) {
            return Err("player is controlled by a local gamepad or LAN client".into());
        }
        // A refused login must not bring a parked ride back into play.
        if !self.agents.players.get(name).is_some_and(|b| b.active)
            && self.agents.players.values().filter(|b| b.active).count() >= 8
        {
            return Err("eight agent players already active".into());
        }
        self.resume_profile(name)?;
        if !self.agents.players.contains_key(name) {
            if self.agents.players.len() + self.agents.offline.len() >= 32 {
                return Err("profile limit reached".into());
            }
            // v1.0 R17d: a new player starts in the world's default game mode.
            let mut agent = Agent::new(self.newcomer_place(self.default_mode));
            agent.set_mode(self.default_mode);
            self.agents.insert(name.to_string(), agent);
        }
        Ok(())
    }
    /// Process a bounded batch each frame. Timed commands reply once their final tick completes.
    pub(super) fn poll_agents(&mut self) {
        for _ in 0..32 {
            let Some(req) = self.agents.host.as_ref().and_then(|h| h.requests.try_recv().ok()) else {
                break;
            };
            let parsed = Command::parse(&req.command);
            let result = (|| -> Result<Option<Value>, String> {
                // v1.0 R17d: an agent is another player on the host's world:
                // `GAMEMASTER` with `--agent-cheats` while the world allows
                // commands, else level 0, where Java's commands don't exist.
                let level = PermissionLevel::guest(self.allow_commands, self.agents.cheats);
                if !level.allows(&req.command) {
                    let hint = if self.allow_commands {
                        "agent cheats disabled; host needs --agent-cheats"
                    } else {
                        "the world's Allow Cheats is off"
                    };
                    let [message, context] = voxelcraft::agent::unknown_command(&req.command);
                    return Err(format!("{message}\n{context}\n({hint})"));
                }
                // v1.4 Track 5: selectors, `/execute` and the commands built
                // on them.
                if voxelcraft::commands::handles(&req.command, &self.command_players()) {
                    self.find_agent(&req.player)?;
                    self.agents.players.get_mut(&req.player).unwrap().active = true;
                    // v1.13 Track 7: unless a mod refuses it. The player's
                    // own actions aren't commands.
                    if !self.command_typed(Some(&req.player), &req.command) {
                        return Ok(Some(json!({"ok":true,"version":VERSION,"message":""})));
                    }
                    let reply = self.run_server_command(Some(&req.player), level, &req.command);
                    self.apply_command_outputs();
                    if !reply.errors.is_empty() {
                        return Err(reply.errors.join("\n"));
                    }
                    return Ok(Some(json!({"ok":true,"version":VERSION,"message":reply.feedback.join("\n")})));
                }
                let command = parsed?;
                if let Command::DefaultGameMode(mode) = command {
                    let text = self.default_game_mode_command(mode);
                    return Ok(Some(json!({"ok":true,"version":VERSION,"message":text})));
                }
                if matches!(command, Command::Dimension(_)) {
                    return Err("dimension travel is controlled by the host in this prototype".into());
                }
                self.find_agent(&req.player)?;
                // v1.14 Track 9: a spectator's attack sees through an entity.
                if matches!(command, Command::Attack)
                    && let Some(bot) = self.agents.players.get_mut(&req.player).filter(|b| b.reply.is_none())
                {
                    bot.active = true;
                    match self.spectator_attack(Some(&req.player)) {
                        Some(false) => return Err("nothing to see through within reach".into()),
                        Some(true) => {
                            return Ok(Some(self.agent_response(&self.agents.players[&req.player].agent, 0)));
                        }
                        None => {}
                    }
                }
                let sleep = matches!(command, Command::Sleep);
                let mut bot = self.agents.players.remove(&req.player).unwrap();
                let result = (|| {
                    let observation = matches!(
                        command,
                        Command::Observe(_)
                            | Command::Players
                            | Command::Catalog(_)
                            | Command::Recipes(..)
                            | Command::Help
                    );
                    if bot.reply.is_some() && !observation && !matches!(command, Command::Leave) {
                        return Err("player has a timed action in progress".into());
                    }
                    bot.active = true;
                    let radius = if let Command::Observe(r) = command { r } else { 0 };
                    match command {
                        // v0.18 Track 4: `catalog tabs` and `catalog tab:<id> [query]`
                        // read Java's creative tabs; a plain query keeps the old list.
                        Command::Catalog(query) => return Ok(Some(catalog_reply(&query)?)),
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
                        Command::Help => {
                            return Ok(Some(json!({"ok":true,"version":VERSION,"help":voxelcraft::agent::HELP})));
                        }
                        Command::Players => {
                            return Ok(Some(
                                json!({"ok":true,"version":VERSION,"players":self.agents.players.iter().filter(|(_,b)|b.active).map(|(n,b)|json!({"name":n,"id":b.id.0,"position":b.agent.session.player.pos.to_array()})).chain(std::iter::once(json!({"name":req.player,"id":bot.id.0,"position":bot.agent.session.player.pos.to_array()}))).collect::<Vec<_>>()}),
                            ));
                        }
                        Command::Leave => {
                            bot.agent.disconnect(&self.world, &mut self.mobs.entities);
                            bot.active = false;
                            bot.agent.session.stats.award(voxelcraft::session::stats::Custom::LeaveGame);
                            self.track_leaving(&req.player, Some(&bot.agent.session));
                            if let Some(reply) = bot.reply.take() {
                                let _ = reply.send(json!({"ok":false,"error":"player left"}));
                            }
                            bot.agent.remaining = 0;
                            bot.respawning = false;
                        }
                        // Needs the bot back in the world, as a bed in the
                        // Nether explodes on everyone nearby.
                        Command::Sleep if bot.agent.session.vitals.is_dead() => {
                            return Err("player is dead; respawn first".into());
                        }
                        Command::Sleep => {}
                        // R15c (ENV-05): the End's own clock there.
                        Command::Time(t) if self.dimension == crate::world::terrain::Dimension::End => {
                            self.end_clock = (t * 24_000.0).round().max(0.0) as i64;
                        }
                        Command::TimeAdd(ticks) if self.dimension == crate::world::terrain::Dimension::End => {
                            self.end_clock = self.end_clock.saturating_add(ticks).max(0);
                        }
                        Command::Time(t) => self.day_time = t.rem_euclid(1.0),
                        Command::TimeAdd(ticks) => self.add_time_ticks(ticks),
                        Command::Weather(kind, duration) => self.apply_weather(kind, duration),
                        // v1.1 Track 1 (PLY-03c): once the bed's ground is in.
                        Command::Respawn => {
                            if !bot.agent.session.vitals.is_dead() {
                                return Err("player is alive".into());
                            }
                            bot.respawning = !self.agent_respawn(&mut bot)?;
                        }
                        // v1.10 Track 2 (UX-03c): on the targeted container's screen.
                        Command::MenuSlot(action) => self.agent_menu_click(&mut bot, action)?,
                        _ => {
                            let mut others = self.agents.positions();
                            if self.host_here() {
                                others.push(self.session.player.pos);
                            }
                            // Review S6: the rules as they are now, not as of the
                            // profile's last tick (a restored profile has had none).
                            let result = bot.agent.execute_with_rules(
                                command,
                                &self.gamerules,
                                &mut self.world,
                                &mut self.mobs.entities,
                                &others,
                            );
                            // The local CLI has no sign editor. A place can
                            // open one even when it returns a usage error.
                            // A later explicit sign command claims its own.
                            self.world.cancel_sign_edit(bot.id);
                            result?;
                        }
                    }
                    if (bot.agent.remaining > 0 || bot.respawning) && !observation {
                        bot.reply = Some(req.reply.clone());
                        Ok(None)
                    } else {
                        Ok(Some(self.agent_response(&bot.agent, radius)))
                    }
                })();
                let sign_click = bot.agent.session.has_sign_click();
                let book_use = bot.agent.book_use.take();
                self.agents.players.insert(req.player.clone(), bot);
                if sign_click {
                    self.run_sign_click(Some(&req.player), false);
                }
                if let Some(used) = book_use {
                    self.resolve_book_use(Some(&req.player), used);
                }
                if (sign_click || book_use.is_some())
                    && result.is_ok()
                    && let Some(bot) = self.agents.players.get(&req.player)
                {
                    return Ok(Some(self.agent_response(&bot.agent, 0)));
                }
                if sleep && result.is_ok() {
                    self.agent_sleep(&req.player)?;
                    return Ok(Some(self.agent_response(&self.agents.players[&req.player].agent, 0)));
                }
                result
            })();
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
    pub(super) fn tick_agents(&mut self) {
        // Agents still have source-dimension positions until arrival
        // relocates them. v1.10 Track 1: only those that came along on the
        // host's trip; a LAN guest in the level plays on.
        let waiting = self.arrival.is_some() && !self.unattended;
        if !self.unattended {
            self.join_host_level();
        }
        let attackers = self.player_attackers();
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
            bot.agent.session.protected_spawn = self.spawn_protection_for(name);
            bot.agent.tick_rules(&mut self.world, &mut self.mobs.entities, self.difficulty, &self.gamerules);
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
            // v1.0 R17c: a LAN guest's own Game Over screen chooses
            // Spectate World (the `respawn` command); CLI agents, with no
            // screen, become spectators at once.
            let guest = self.lan.bodies().any(|b| b.0 == name.as_str());
            if self.hardcore && !guest {
                bot.agent.hardcore_spectate();
            } else if self.gamerules.respawns_immediately(false) && bot.agent.session.vitals.is_dead() {
                // v1.10 Track 1: a LAN guest respawns as from its death
                // screen, in its respawn point's level
                // ([`Game::respawn_from_screen`], asked by `drive_lan`).
                if guest {
                    bot.screen_respawn = true;
                } else {
                    bot.respawning = true;
                }
            }
            // v1.1 Track 1 (PLY-03c): a respawn waiting for its bed's ground.
            if bot.respawning {
                bot.respawning = bot.agent.session.vitals.is_dead() && !self.agent_respawn(bot).unwrap_or(true);
            }
            if bot.agent.remaining == 0
                && !bot.respawning
                && let Some(reply) = bot.reply.take()
            {
                let _ = reply.send(self.agent_response(&bot.agent, 0));
            }
        }
        self.agents.players = players;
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
    /// v1.10 Track 1: a split-screen or agent player that comes into play
    /// with its profile in another level than the host's joins the host's,
    /// beside the host (they share the host's view of the world).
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

    /// v1.1 Track 1 (PLY-03c): the `respawn` command of an agent, where any
    /// player respawns ([`Game::respawn_from_screen`]); false while it waits
    /// at its bed for the ground to stream in.
    fn agent_respawn(&mut self, bot: &mut Bot) -> Result<bool, String> {
        if !bot.agent.session.vitals.is_dead() {
            return Err("player is alive".into());
        }
        if bot.agent.hold_for_respawn_ground(&self.world) {
            return Ok(false);
        }
        let (at, yaw, _) = self.respawn_place(&mut bot.agent.session);
        bot.agent.respawn_at(at, yaw);
        Ok(true)
    }

    /// Where a dead player in the host's level comes back: its respawn point
    /// in the Overworld, elsewhere beside the host.
    fn respawn_place(&mut self, session: &mut voxelcraft::session::PlayerSession) -> (DVec3, f32, bool) {
        if self.dimension == crate::world::terrain::Dimension::Overworld {
            self.respawn_point_in(session)
        } else {
            (self.beside_host(session.mode), voxelcraft::session::DEFAULT_SPAWN_YAW, false)
        }
    }

    /// The Respawn (or Spectate World) button of a controller seat's or LAN
    /// guest's death screen, as the server answers `PERFORM_RESPAWN`: at
    /// their bed (if it's still there) or the world spawn, or beside the host
    /// outside the Overworld (they share the host's dimension). v1.2 Track 5
    /// (PLY-03c): it waits, held at the bed, until the bed's ground has
    /// loaded, as the host's and CLI agents' respawns do
    /// ([`Agent::hold_for_respawn_ground`]); [`Bot::screen_respawn`] asks
    /// again each tick. Returns whether the home bed was missing once the
    /// player is back, and `None` while waiting or not dead.
    pub(super) fn respawn_from_screen(&mut self, name: &str) -> Option<bool> {
        use crate::world::terrain::Dimension;
        let overworld = self.dimension == Dimension::Overworld;
        let bot = self.agents.players.get_mut(name)?;
        if !bot.agent.session.vitals.is_dead() {
            bot.screen_respawn = false;
            return None;
        }
        // v1.10 Track 1: a LAN guest respawns in its respawn point's level
        // (its charged anchor's in the Nether, else the Overworld), going
        // there first; an anchor gone or out of charge sends it on to the
        // Overworld (`findRespawnPositionAndUseSpawnBlock`).
        let mut anchored = None;
        if self.dimension == Dimension::Nether
            && bot.lan_guest
            && let Some(anchor) = bot.agent.session.spawn_anchor
        {
            // The anchor's ground loads first, round the waiting player as a
            // bed's does (`hold_for_respawn_ground`), so an anchor far away
            // isn't taken for a missing one.
            if !self.world.ground_loaded(anchor, 1) {
                let player = &mut bot.agent.session.player;
                player.pos = anchor.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
                player.vel = DVec3::ZERO;
                bot.agent.previous_pos = player.pos;
                bot.screen_respawn = true;
                return None;
            }
            anchored = self.world.use_anchor_respawn(anchor);
            if anchored.is_none()
                && let Some(bot) = self.agents.players.get_mut(name)
            {
                // Told by [`Game::peer_respawn`].
                bot.agent.session.spawn_anchor = None;
            }
        }
        if anchored.is_none() && self.respawn_elsewhere(name) {
            return None;
        }
        let bot = self.agents.players.get_mut(name)?;
        // Outside the Overworld the bed isn't looked up (it's in another world).
        bot.screen_respawn = overworld && bot.agent.hold_for_respawn_ground(&self.world);
        if bot.screen_respawn {
            return None;
        }
        let (at, yaw, missing) = if let Some((at, yaw)) = anchored {
            (at, yaw, false)
        } else if overworld {
            self.respawn_point_of(&super::lan::PlayerRef::Agent(name.to_owned()))
        } else {
            let mode = bot.agent.session.mode;
            (self.beside_host(mode), voxelcraft::session::DEFAULT_SPAWN_YAW, false)
        };
        let agent = &mut self.agents.players.get_mut(name)?.agent;
        agent.respawn_at(at, yaw);
        // Hardcore's Spectate World, as the server does for `PERFORM_RESPAWN`.
        if self.hardcore {
            agent.set_mode(voxelcraft::rules::GameMode::Spectator);
        }
        Some(missing)
    }

    /// This initial host keeps agents in the host's active dimension, retaining inventory across travel.
    /// v1.5 Track 5: a player a command sent along arrives where it was sent.
    pub(super) fn relocate_agents(&mut self) {
        let sent = std::mem::take(&mut self.command_arrivals);
        if !self.agents.players.values().any(|b| b.follows_host || (b.active && !b.lan_guest)) {
            return;
        }
        let beside = self.beside_host(voxelcraft::rules::GameMode::Survival);
        // v1.10 Track 1: those who came along, and the split-screen and
        // agent players through a gateway; the rest are where they are.
        for bot in self.agents.players.values_mut() {
            if !std::mem::take(&mut bot.follows_host) && !(bot.active && !bot.lan_guest) {
                continue;
            }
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
                let _ = reply.send(json!({"ok":false,"error":"host changed dimension; observe before continuing"}));
            }
        }
    }
}

#[cfg(test)]
mod tests {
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

    use super::*;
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
