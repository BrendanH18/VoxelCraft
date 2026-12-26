//! A reload has two boundaries. Report bad data to the command's own
//! caller before returning, but wait for the app to restore every level's
//! players before changing the advancement and recipe indices they use.
//! Nothing is read from disk at that second boundary.

use std::sync::Arc;

use super::{DataPackConfig, DataPacks, PackManager, Repository, load};
use crate::commands::function::FunctionLibrary;
use crate::crafting::book::RecipeId;
use crate::dialog::Registry;
use crate::loot_data::Registries;
use crate::session::PlayerSession;

/// The names behind the old install's indices. Capture once for all
/// sessions, including players between dimensions. This also works for
/// guests receiving the host's data in parts.
pub struct PreviousIds {
    advancements: Vec<String>,
    extra_recipes: Vec<String>,
}

impl PreviousIds {
    pub fn capture() -> Self {
        Self {
            advancements: crate::advancement::all().iter().map(|a| a.key.clone()).collect(),
            extra_recipes: RecipeId::all().skip(RecipeId::builtin_count()).map(|id| id.name().to_string()).collect(),
        }
    }

    /// Rebind both saved progress and events earned earlier this tick.
    /// Serializing and re-reading would discard pending rewards and toasts.
    pub fn rebind(&self, session: &mut PlayerSession) {
        session.advancements.rebind(&self.advancements);
        session.recipe_book.rebind(&self.extra_recipes);
    }
}

/// The server's views of the files activated together by a reload.
#[derive(Debug)]
pub struct ReloadResources {
    pub functions: FunctionLibrary,
    pub loot: Arc<Registries>,
    pub dialogs: Registry,
}

#[derive(Debug)]
pub(super) struct Candidate {
    repository: Repository,
    config: DataPackConfig,
    recovery: Option<DataPackConfig>,
    packs: Arc<DataPacks>,
    loot: Registries,
    dialogs: Registry,
}

impl DataPacks {
    /// 26.4's reloadable registries include recipes and advancements as
    /// well as loot data. Individual failed functions and tag files are
    /// logged and left out by their loaders. They don't fail the reload.
    pub(super) fn validate_reload(&self, problems: &mut Vec<String>) -> (Registries, Registry) {
        self.check_reads(problems);
        self.check_registries(&["dispense_behavior", "block_sound_set"], problems);
        let dialogs = Registry::from_packs(self, problems);
        let loot = Registries::from_packs(self);
        problems.extend(loot.errors.iter().cloned());
        let issues = super::game_loot::validation(self, &loot);
        if !issues.is_empty() {
            log::warn!("Found validation problems in loot data:\n{}", crate::loot_data::validate::report(&issues));
        }
        problems.extend(issues.iter().filter(|p| p.error).map(|p| format!("loot data at {p}")));
        super::active::check_overlays(self, problems);
        (loot, dialogs)
    }
}

impl Candidate {
    fn prepare(repository: Repository, config: DataPackConfig) -> Result<Self, Vec<String>> {
        let packs = Arc::new(load(&repository));
        let mut problems = Vec::new();
        let (loot, dialogs) = packs.validate_reload(&mut problems);
        if !problems.is_empty() {
            return Err(problems);
        }
        Ok(Self { repository, config, recovery: None, packs, loot, dialogs })
    }
}

impl PackManager {
    /// Vanilla-only recovery for a world with no saved selection.
    pub fn safe_mode(dir: &std::path::Path) -> Self {
        Self::recover(dir, DataPackConfig::default())
    }

    /// Load only vanilla. Keep the saved order and exclusions for the next
    /// ordinary open or explicit reload. No mod data is available in this
    /// session, even after a successful reload.
    pub fn recover(dir: &std::path::Path, saved: DataPackConfig) -> Self {
        let mut manager = Self::none();
        manager.repository = Repository::new(Some(dir.join(super::DATAPACK_DIR)));
        manager.repository.reload();
        manager.repository.set_selected(&manager.config.enabled);
        manager.recovery = Some(saved);
        manager
    }

    /// Open a playable world. Unlike the low-level loader for pack
    /// inspection, this never installs a partial selection. All startup
    /// checks read the bytes that the game will actually use.
    pub fn open_world(
        dir: &std::path::Path,
        saved: &DataPackConfig,
        mods: &[Arc<crate::mods::Mod>],
    ) -> Result<(Self, Arc<Registries>, Registry), Vec<String>> {
        let mut manager = Self::open_with(Some(dir), saved, mods);
        let mut problems = manager.repository.discovery_problems(&saved.enabled);
        let dimensions = manager.packs.check_static_registries(&mut problems);
        let (loot, dialogs) = manager.packs.validate_reload(&mut problems);
        if !problems.is_empty() {
            return Err(problems);
        }
        manager.dimensions = dimensions.register().map_err(|e| vec![e])?;
        let loot = Arc::new(loot);
        manager.checked_loot = Some(loot.clone());
        Ok((manager, loot, dialogs))
    }

    /// Later pack commands in the same function see the selection made
    /// by earlier successful commands, even while the old data is in use.
    pub(crate) fn command_repository(&mut self) -> &mut Repository {
        match &mut self.pending {
            Some(candidate) => &mut candidate.repository,
            None => &mut self.repository,
        }
    }

    /// A recovery session can enable a single repaired pack while another
    /// remains unusable. Apply the same edit to the saved choice without
    /// treating all other temporarily absent packs as disabled.
    pub(crate) fn request_change(
        &mut self,
        selected: &[String],
        edit: impl FnOnce(&mut DataPackConfig, &Repository),
    ) -> Result<(), String> {
        let saved = self.recovery_selection().cloned();
        self.request_reload(Some(selected))?;
        if let Some(mut choice) = saved {
            let candidate = self.pending.as_mut().expect("reload prepared");
            edit(&mut choice, &candidate.repository);
            candidate.recovery = Some(choice);
        }
        Ok(())
    }

    fn recovery_selection(&self) -> Option<&DataPackConfig> {
        self.pending.as_ref().map_or(self.recovery.as_ref(), |p| p.recovery.as_ref())
    }

    /// Re-scan a private repository. A command that fails must not change
    /// the enabled list, even if a file disappeared during discovery.
    pub(crate) fn request_reload(&mut self, selected: Option<&[String]>) -> Result<(), String> {
        let (current, config) =
            self.pending.as_ref().map_or((&self.repository, &self.config), |p| (&p.repository, &p.config));
        let mut next = current.clone();
        let ids = match (selected, self.recovery_selection()) {
            (Some(ids), _) => {
                next.reload();
                ids.to_vec()
            }
            (None, Some(saved)) => {
                // Re-discover repaired packs in saved priority order. A
                // failed recovery must not commit a partial selection.
                next.configure(saved, |line| log::info!("{line}"));
                let problems = next.discovery_problems(&saved.enabled);
                if !problems.is_empty() {
                    log::warn!("Failed to reload data packs:\n{}", problems.join("\n"));
                    return Err("Reload failed; keeping old data".into());
                }
                next.selected_ids().to_vec()
            }
            (None, None) => next.discover_new(&config.disabled),
        };
        next.set_selected(&ids);
        let mut next_config = next.config();
        if selected.is_some() {
            // Reading fresh metadata for enable/disable must not implicitly
            // disable other packs just copied into the folder. They are
            // still new when the next /reload discovers them.
            next_config.disabled.retain(|id| config.disabled.contains(id) || current.is_selected(id));
        }
        let candidate = Self::check_selection(current, next, next_config, &ids).map_err(|problems| {
            log::warn!("Failed to reload data packs:\n{}", problems.join("\n"));
            "Reload failed; keeping old data".to_string()
        })?;
        self.pending = Some(Box::new(candidate));
        Ok(())
    }

    fn check_selection(
        current: &Repository,
        next: Repository,
        config: DataPackConfig,
        ids: &[String],
    ) -> Result<Candidate, Vec<String>> {
        let mut problems = next.discovery_problems(ids);
        for id in ids {
            match next.pack(id) {
                Some(p) if !p.missing_features().is_empty() => {
                    problems.push(format!("Pack {id} requires features not enabled in this world"));
                }
                // A removed pack goes away on /reload. An existing but
                // unreadable pack must not silently erase working data.
                None if !current.is_selected(id) => {
                    problems.push(format!("Could not read pack {id}"));
                }
                _ => {}
            }
        }
        if !problems.is_empty() {
            problems.extend(next.warnings);
            return Err(problems);
        }
        Candidate::prepare(next, config)
    }

    pub fn reload_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Publishes the prepared snapshot exactly once. Call after saving
    /// progress by key, before looking up ids in the new trees.
    pub fn commit_reload(&mut self) -> Option<ReloadResources> {
        let candidate = *self.pending.take()?;
        self.repository = candidate.repository;
        self.config = candidate.config;
        self.recovery = candidate.recovery;
        self.packs = candidate.packs;
        self.templates = Default::default();
        let loot = Arc::new(candidate.loot);
        self.checked_loot = Some(loot.clone());
        self.install();
        // Commands in a function resolve tag names and store indices into
        // the new recipe and advancement tables. Compile only once those
        // tables exist. A bad function is omitted, never a reload failure.
        let functions = FunctionLibrary::from_packs(&self.packs);
        Some(ReloadResources { functions, loot, dialogs: candidate.dialogs })
    }

    /// Reload immediately for callers without a running game to remap.
    pub fn reload_with<S: AsRef<str>>(&mut self, ids: &[S]) -> Result<(), String> {
        let ids: Vec<String> = ids.iter().map(|s| s.as_ref().to_owned()).collect();
        self.request_reload(Some(&ids))?;
        self.commit_reload();
        Ok(())
    }
}
