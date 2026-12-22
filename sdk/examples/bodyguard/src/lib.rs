//! `/bodyguard` hires an iron golem that goes where you go and fights
//! whoever hurts you.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use voxelcraft_mod::command::{Caller, greedy};
use voxelcraft_mod::event::{EntityDied, EntityHurt, Timer};
use voxelcraft_mod::{Answer, Handlers, Result, Uuid, Vec3, effect, entity, json, mob, storage, timer};

/// A guard doesn't chase anyone farther than this from its player.
const LEASH: f64 = 24.0;

#[derive(Serialize, Deserialize)]
struct Guard {
    golem: Uuid,
    /// Who it fights. A mob forgets that when the world closes.
    #[serde(skip)]
    enemy: Option<Uuid>,
}

/// The guard of each player who has one.
#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
struct Guards(BTreeMap<Uuid, Guard>);

voxelcraft_mod::entry!(server = start);

fn start(on: &mut Handlers<Guards>) -> Result<Guards> {
    on.command("bodyguard")
        .description("Hires an iron golem that looks after you")
        .run((), Guards::hire)
        .sub("name", greedy("new_name"), Guards::name)
        .sub("dismiss", (), Guards::dismiss);
    on.before(Guards::forgive);
    on.event(Guards::defend);
    on.event(Guards::died);
    on.event(Guards::follow);
    timer::every(20, ())?;
    Ok(storage::get("guards")?.unwrap_or_default())
}

impl Guards {
    /// `/bodyguard`: a new guard, in place of the old one if there is one.
    fn hire(&mut self, by: Caller, _: ()) -> Result<&'static str> {
        let player = by.a_player()?;
        if let Some(old) = self.0.remove(&player) {
            // An error means it is far away. Then it stays there.
            let _ = entity::remove(old.golem);
        }
        let golem =
            entity::summon(by.level, by.pos, "minecraft:iron_golem").data(json!({"CustomName": "Bodyguard"})).run()?;
        self.0.insert(player, Guard { golem, enemy: None });
        storage::set("guards", self)?;
        effect::sound("minecraft:entity.iron_golem.repair").at(by.level, by.pos).run()?;
        Ok("At your service")
    }

    /// `/bodyguard name <name>`
    fn name(&mut self, by: Caller, name: String) -> Result<String> {
        let guard = self.0.get(&by.a_player()?).ok_or("You have no bodyguard")?;
        entity::merge_data(guard.golem, json!({"CustomName": name}))?;
        Ok(format!("{name}, at your service"))
    }

    /// `/bodyguard dismiss`. An error is what the player reads in red.
    fn dismiss(&mut self, by: Caller, _: ()) -> Result<&'static str> {
        let guard = self.0.remove(&by.a_player()?).ok_or("You have no bodyguard")?;
        storage::set("guards", self)?;
        entity::remove(guard.golem)?;
        Ok("Farewell")
    }

    /// Before someone is hurt: a player can't hurt their own guard. This only
    /// looks at the mod's memory, since the world can't be used here.
    fn forgive(&mut self, e: &EntityHurt) -> Answer {
        let own = e.attacker.and_then(|player| self.0.get(&player));
        if own.is_some_and(|guard| guard.golem == e.entity) { Answer::Cancel } else { Answer::Allow }
    }

    /// After someone was hurt: if they have a guard, it fights back.
    fn defend(&mut self, e: EntityHurt) -> Result {
        let (Some(guard), Some(enemy)) = (self.0.get_mut(&e.entity), e.attacker) else { return Ok(()) };
        // One can hurt oneself, with an arrow shot straight up.
        if guard.enemy == Some(enemy) || enemy == e.entity {
            return Ok(());
        }
        mob::attack(guard.golem, enemy, 1.3)?;
        guard.enemy = Some(enemy);
        effect::particle("minecraft:angry_villager", e.level, e.pos + Vec3::new(0.0, 2.2, 0.0)).count(3).run()?;
        Ok(())
    }

    fn died(&mut self, e: EntityDied) -> Result {
        let before = self.0.len();
        self.0.retain(|_, guard| guard.golem != e.entity);
        if self.0.len() < before { storage::set("guards", self) } else { Ok(()) }
    }

    /// Once a second: a guard without an enemy goes to its player.
    fn follow(&mut self, _: Timer) -> Result {
        for (player, guard) in &mut self.0 {
            // An error means that the player has left, or that the guard is
            // where nothing is loaded.
            let (Ok(player), Ok(golem)) = (entity::get(*player), entity::get(guard.golem)) else { continue };
            let near = |id: &Uuid| entity::get(*id).is_ok_and(|e| e.pos.distance(player.pos) < LEASH);
            guard.enemy = guard.enemy.filter(near);
            if guard.enemy.is_some() || golem.level != player.level {
                continue;
            }
            if golem.pos.distance(player.pos) > LEASH {
                entity::teleport(golem.uuid, player.pos).run()?;
            }
            mob::move_to(golem.uuid, player.uuid).within(4.0).run()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;
    use voxelcraft_mod::Value;
    use voxelcraft_mod::command::Reply;
    use voxelcraft_mod::testing::Game;

    const ALEX: Uuid = Uuid(1);
    const GOLEM: Uuid = Uuid(2);
    const ZOMBIE: Uuid = Uuid(3);

    /// A world, and whether the zombie is in it.
    fn world() -> (Game, Rc<Cell<bool>>) {
        let mut game = Game::new();
        for (op, reply) in [
            ("entity.summon", json!(GOLEM)),
            ("entity.remove", json!(null)),
            ("entity.teleport", json!(null)),
            ("entity.merge_data", json!(true)),
            ("mob.intent", json!(null)),
            ("effect.sound", json!(1)),
            ("effect.particle", json!(1)),
        ] {
            game.reply(op, move |_| Ok(reply.clone()));
        }
        let zombie = Rc::new(Cell::new(true));
        let there = zombie.clone();
        game.reply("entity.get", move |a| {
            if a["entity"] == ZOMBIE.to_string() && !there.get() {
                return Err("no loaded entity has that UUID".into());
            }
            // The golem was left behind.
            let x = if a["entity"] == GOLEM.to_string() { 30.0 } else { 0.5 };
            Ok(json!({
                "uuid": a["entity"], "type": "minecraft:pig", "base": null, "name": "", "level": "minecraft:overworld",
                "pos": [x, 64, 0.5], "rotation": [0, 0], "velocity": null, "health": null, "max_health": null,
                "on_ground": null, "tags": [], "age": null, "passengers": [], "vehicle": null
            }))
        });
        game.start_server(start);
        (game, zombie)
    }

    fn hurt(before: bool, entity: Uuid, attacker: Uuid) -> Value {
        json!({
            "event": if before { "before.entity.hurt" } else { "entity.hurt" }, "entity": entity, "attacker": attacker,
            "type": "minecraft:player", "level": "minecraft:overworld", "pos": [0.5, 64, 0.5], "amount": 3.0,
            "cause": "minecraft:mob_attack", "dealt": 3.0
        })
    }

    /// What the guard was told since the last time.
    fn orders(game: &mut Game) -> Vec<Value> {
        game.take_calls().into_iter().filter(|c| c["op"] == "mob.intent" || c["op"] == "entity.teleport").collect()
    }

    #[test]
    fn a_guard_follows_and_fights() {
        let (mut game, zombie) = world();
        assert_eq!(game.run_command("bodyguard", None, json!({})), Err("Only a player can do that".into()));
        let none = game.run_command("bodyguard", ALEX, json!({"dismiss": true}));
        assert_eq!(none, Err("You have no bodyguard".into()));
        let hired = game.run_command("bodyguard", ALEX, json!({}));
        assert_eq!(hired, Ok(Reply::new().feedback("At your service")));
        let comes = |game: &mut Game| {
            game.take_calls();
            game.ticks(20);
            let told = orders(game);
            told.len() == 2 && told[0]["op"] == "entity.teleport" && told[1]["move_to"] == json!(ALEX)
        };
        assert!(comes(&mut game));

        game.send(hurt(false, ALEX, ZOMBIE));
        assert_eq!(orders(&mut game)[0]["attack"], json!(ZOMBIE));
        game.ticks(40);
        assert_eq!(orders(&mut game), [json!(null); 0], "it is busy");
        zombie.set(false);
        assert!(comes(&mut game));

        assert_eq!(game.send(hurt(true, GOLEM, ALEX)), Answer::Cancel);
        assert_eq!(game.send(hurt(true, GOLEM, ZOMBIE)), Answer::Allow);
        assert_eq!(game.send(hurt(true, ZOMBIE, ALEX)), Answer::Allow);
        assert!(game.trouble().is_empty(), "{:?}", game.trouble());
    }

    #[test]
    fn a_guard_is_remembered_until_it_dies() {
        let (mut game, _) = world();
        game.run_command("bodyguard", ALEX, json!({})).unwrap();
        game.start_server(start);
        let named = game.run_command("bodyguard", ALEX, json!({"name": true, "new_name": "Rocky"}));
        assert_eq!(named, Ok(Reply::new().feedback("Rocky, at your service")));
        game.send(json!({
            "event": "entity.died", "entity": GOLEM, "type": "minecraft:iron_golem", "level": "minecraft:overworld",
            "pos": [0, 64, 0], "cause": "minecraft:lava", "killer": null
        }));
        assert_eq!(game.stored("guards"), Some(json!({})));
        assert!(game.run_command("bodyguard", ALEX, json!({"name": true, "new_name": "Rocky"})).is_err());
    }
}
