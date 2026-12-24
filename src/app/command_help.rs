//! Chat and server-console help. Java 26.4's HelpCommand asks for smart
//! usage at the root or at the command the caller named, and sends each
//! line to that caller alone. Here the parsers share no command tree, so
//! we describe the forms they actually accept, including desktop commands.

use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::modded;
use voxelcraft::text::{GRAY, RED, Text};

use super::Game;
use super::server_admin::{Caller, DEDICATED};

/// Commands the desktop handles outside the shared command parser.
/// The host's own save-all takes no arguments.
const HOST: [&str; 8] = ["catalog", "dimension", "observe", "players", "pvp", "save-all", "splitscreen", "trade"];

impl Game {
    /// The same sorted, slashless roots for help and completion. A CLI
    /// agent's actions (and its help text) belong to its own interface.
    pub(super) fn available_commands(&self, level: PermissionLevel, caller: Caller<'_>) -> Vec<&'static str> {
        let dedicated = self.server.is_some();
        let lan_guest = !dedicated && matches!(caller, Caller::Guest(_));
        let mut roots = voxelcraft::commands::roots().to_vec();
        roots.extend(["help", "kick"]);
        if dedicated {
            roots.extend(DEDICATED);
        } else if caller == Caller::Host {
            roots.extend(HOST);
        }
        roots.retain(|&root| match root {
            // An agent's bare place and recipe-book click need no
            // permission. In chat only the command forms are usable.
            "place" => level.allows("place feature"),
            "recipe" => level.allows("recipe give"),
            "seed" if dedicated => level >= PermissionLevel::Gamemasters,
            // A direct /time or /weather on LAN also bypasses the
            // shared world-command path that nested commands use.
            "time" | "weather" if lan_guest => false,
            _ if lan_guest && voxelcraft::commands::WorldCommand::host_only(root) => false,
            // A guest's agent accepts /say but sends no announcement.
            "say" if matches!(caller, Caller::Guest(_)) => false,
            // These always require the caller's own entity.
            "teammsg" | "tm" | "trigger" if caller == Caller::Server => false,
            _ => level.allows(root),
        });
        roots.sort_unstable();
        roots.dedup();
        roots
    }

    /// v1.13 Track 7: [`Game::available_commands`] and the mods', which go
    /// by the names [`modded::words`] offers for what is typed.
    pub(super) fn command_words(&self, level: PermissionLevel, caller: Caller<'_>, typed: &str) -> Vec<String> {
        let mut words: Vec<String> = self.available_commands(level, caller).into_iter().map(str::to_owned).collect();
        if modded::any() {
            words.extend(modded::words(typed).into_iter().filter(|w| level.allows(w)));
            words.sort_unstable();
        }
        words
    }

    /// As for the other commands, errors reach even a player with feedback
    /// off. The console always hears its own successes.
    pub(super) fn help_command(&self, level: PermissionLevel, caller: Caller<'_>, input: &str) -> Option<Vec<Text>> {
        let mut words = input.trim().trim_start_matches('/').split_whitespace();
        if words.next() != Some("help") {
            return None;
        }
        let roots = self.available_commands(level, caller);
        let requested = words.next().map(|word| word.strip_prefix('/').unwrap_or(word));
        // v1.13 Track 7.
        let added = requested.and_then(modded::find).filter(|c| c.level <= level && words.clone().next().is_none());
        if added.is_none() && requested.is_some_and(|root| !roots.contains(&root)) || words.next().is_some() {
            return Some(vec![Text::colored("Unknown command or insufficient permissions", RED)]);
        }
        if caller != Caller::Server && !self.gamerules.bool("send_command_feedback") {
            return Some(Vec::new());
        }
        if let (Some(command), Some(root)) = (added, requested) {
            let about = (!command.description.is_empty()).then(|| Text::colored(&command.description, GRAY));
            return Some(command.usage().iter().map(|args| usage(root, args)).chain(about).collect());
        }
        Some(match requested {
            Some(root) => forms(root, level, caller).iter().map(|args| usage(root, args)).collect(),
            None => {
                let ours = |root: &str| overview(root, forms(root, level, caller));
                let theirs = |root: &str, command: &modded::ModCommand| {
                    let forms = command.usage();
                    overview(root, &forms.iter().map(String::as_str).collect::<Vec<_>>())
                };
                let words = self.command_words(level, caller, "");
                words.iter().map(|w| modded::find(w).map_or_else(|| ours(w), |c| theirs(w, &c))).collect()
            }
        })
    }
}

fn usage(root: &str, args: &str) -> Text {
    Text::plain(if args.is_empty() { format!("/{root}") } else { format!("/{root} {args}") })
}

/// One chat message per root keeps even the operator's full list in
/// scrollback. Branching commands show their alternatives at a glance.
fn overview(root: &str, forms: &[&str]) -> Text {
    if let [args] = forms {
        return usage(root, args);
    }
    let mut branches: Vec<_> = forms.iter().filter_map(|form| form.split_whitespace().next()).collect();
    branches.dedup();
    match branches.as_slice() {
        [common] => usage(root, &format!("{common} ...")),
        _ => usage(root, &format!("({})", branches.join("|"))),
    }
}

/// Argument forms after the root. Keep aliases together, and omit the
/// implicit-player shortcuts when the server itself is asking.
fn forms(root: &str, level: PermissionLevel, caller: Caller<'_>) -> &'static [&'static str] {
    let server = caller == Caller::Server;
    match root {
        "help" => &["[<command>]"],
        "list" => &["[uuids]"],
        "me" | "say" | "teammsg" | "tm" => &["<message>"],
        "msg" | "tell" | "tellraw" | "w" => &["<targets> <message>"],
        "random" if !level.allows("random reset") => &["value <range>", "roll <range>"],
        "random" => &[
            "value <range> [<sequence>]",
            "roll <range> [<sequence>]",
            "reset (<sequence>|*) [<seed> [<includeWorldSeed> [<includeSequenceId>]]]",
        ],
        "trigger" => &["<objective> [(add|set) <value>]"],

        // Desktop commands.
        "catalog" => &["[<query>]"],
        "dimension" => &["(overworld|nether|end|<namespace:path>)"],
        "observe" => &["[0..2]"],
        "players" => &[""],
        "pvp" => &["(on|off)"],
        "splitscreen" => &["[<player>|off|side|stacked]"],
        "trade" => &["[1..10]"],

        // Operator commands.
        "ban" | "kick" => &["<targets> [<reason>]"],
        "ban-ip" => &["(<address>|<player>) [<reason>]"],
        "banlist" => &["[players|ips]"],
        "deop" | "op" | "pardon" => &["<targets>"],
        "pardon-ip" => &["<address>"],
        "save-all" if caller == Caller::Host => &[""],
        "save-all" => &["[flush]"],
        "save-off" | "save-on" | "stop" => &[""],
        "setidletimeout" => &["<minutes>"],
        "whitelist" => &["on", "off", "list", "reload", "add <targets>", "remove <targets>"],

        // Shared commands.
        "advancement" => &[
            "(grant|revoke) <targets> everything",
            "(grant|revoke) <targets> only <advancement> [<criterion>]",
            "(grant|revoke) <targets> (from|through|until) <advancement>",
        ],
        "attribute" => &[
            "<target> <attribute> get [<scale>]",
            "<target> <attribute> base (get [<scale>]|reset|set <value>)",
            "<target> <attribute> modifier add <id> <value> (add_value|add_multiplied_base|add_multiplied_total)",
            "<target> <attribute> modifier remove <id>",
            "<target> <attribute> modifier value get <id> [<scale>]",
        ],
        "bossbar" => &[
            "add <id> <name>",
            "get <id> (max|players|value|visible)",
            "list",
            "remove <id>",
            "set <id> (color|max|name|style|value|visible) <value>",
            "set <id> players [<targets>]",
        ],
        "clear" if server => &["<targets> [<item> [<maxCount>]]"],
        "clear" => &["[<targets> [<item> [<maxCount>]]]"],
        "clone" => &[
            "[from <dimension>] <begin> <end> [to <dimension>] <destination> [strict] [replace|masked|filtered <filter>] [normal|force|move]",
        ],
        "compute" => &[
            "default (float <provider> [<scale>]|integer <provider>)",
            "block <pos> (float <provider> [<scale>]|integer <provider>)",
            "entity <target> (float <provider> [<scale>]|integer <provider>)",
        ],
        "damage" => &["<target> <amount> [<damageType> [at <pos>|by <entity> [from <cause>]]]"],
        "data" => &[
            "get (block <pos>|entity <target>|storage <id>) [<path> [<scale>]]",
            "merge (block <pos>|entity <target>|storage <id>) <nbt>",
            "modify (block <pos>|entity <target>|storage <id>) <path> (append|insert <index>|merge|prepend|set) <source>",
            "remove (block <pos>|entity <target>|storage <id>) <path>",
        ],
        "datapack" => {
            const PACKS: [&str; 4] = [
                "list [available|enabled]",
                "enable <name> [first|last|before <existing>|after <existing>]",
                "disable <name>",
                "create <id> <description>",
            ];
            if level.allows("datapack create") { &PACKS } else { &PACKS[..3] }
        }
        "defaultgamemode" => &["(survival|creative|adventure|spectator)"],
        "dialog" => &["show <targets> <dialog>", "clear <targets>"],
        "difficulty" => &["(peaceful|easy|normal|hard)"],
        "effect" => {
            const GIVE: &str = "give <targets> <effect> [(<seconds>|infinite) [<amplifier> [<hideParticles>]]]";
            if server { &[GIVE, "clear <targets> [<effect>]"] } else { &[GIVE, "clear [<targets> [<effect>]]"] }
        }
        "enchant" => &["<targets> <enchantment> [<level>]"],
        "execute" => &[
            "run <command>",
            "as <targets> run <command>",
            "at <targets> run <command>",
            "in <dimension> run <command>",
            "positioned (<pos>|as <targets>|over <heightmap>) run <command>",
            "rotated (<yaw> <pitch>|as <targets>) run <command>",
            "facing (<pos>|entity <targets> (eyes|feet)) run <command>",
            "align <axes> run <command>",
            "anchored (eyes|feet) run <command>",
            "on <relation> run <command>",
            "summon <entity> run <command>",
            "if <condition> [run <command>]",
            "unless <condition> [run <command>]",
            "store (result|success) <destination> run <command>",
        ],
        "experience" | "xp" => &[
            "add <targets> <amount> [points|levels]",
            "set <targets> <amount> [points|levels]",
            "query <player> (points|levels)",
        ],
        "fill" => &["<from> <to> <block> [destroy|hollow|keep|outline|strict|replace [<filter>]]"],
        "fillbiome" => &["<from> <to> <biome> [replace <filter>]"],
        "forceload" => &["add <from> [<to>]", "query [<pos>]", "remove <from> [<to>]", "remove all"],
        "function" => &["<name> [<arguments>|with (block <pos>|entity <target>|storage <id>) [<path>]]"],
        "gamemode" if server => &["(survival|creative|adventure|spectator) <targets>"],
        "gamemode" => &["(survival|creative|adventure|spectator) [<targets>]"],
        "gamerule" => &["<rule> [<value>]"],
        "give" => &["<targets> <item> [<count>]"],
        "item" => &[
            "modify (block <pos>|entity <targets>) <slots> <modifier>",
            "(fill|override|replace) (block <pos>|entity <targets>) <slots> with <item> [<count>]",
            "(fill|override|replace) (block <pos>|entity <targets>) <slots> from <source> <sourceSlots> [<modifier>]",
        ],
        "kill" if server => &["<targets>"],
        "kill" => &["[<targets>]"],
        "locate" => &["structure <structure>", "biome <biome>"],
        "loot" => &[
            "give <players> (loot <table>|kill <target>|mine <pos> [<tool>]|fish <table> <pos> [<tool>])",
            "insert <pos> <source>",
            "spawn <pos> <source>",
            "replace (block <pos>|entity <targets>) <slot> [<count>] <source>",
        ],
        "particle" => &["<name> [<pos> [<delta> <speed> <count> [(force|normal) [<viewers>]]]]"],
        "place" => &[
            "feature <feature> [<pos>]",
            "template <template> [<pos> [<rotation> [<mirror> [<integrity> [<seed> [strict]]]]]]",
        ],
        "playsound" if server => &["<sound> <source> <targets> [<pos> [<volume> [<pitch> [<minVolume>]]]]"],
        "playsound" => &["<sound> [<source> [<targets> [<pos> [<volume> [<pitch> [<minVolume>]]]]]]"],
        "recipe" => &["give <targets> (<recipe>|*)", "take <targets> (<recipe>|*)"],
        "reload" | "seed" => &[""],
        "return" => &["<value>", "fail", "run <command>"],
        "ride" => &["<target> mount <vehicle>", "<target> dismount"],
        "rotate" => &["<target> (<yaw> <pitch>|facing <pos>|facing entity <entity> [eyes|feet])"],
        "schedule" => &["function <function> <time> [append|replace]", "clear <function>"],
        "scoreboard" => &[
            "objectives list",
            "objectives add <objective> <criteria> [<displayName>]",
            "objectives remove <objective>",
            "objectives modify <objective> <option> <value>",
            "objectives setdisplay <slot> [<objective>]",
            "players list [<target>]",
            "players get <target> <objective>",
            "players enable <targets> <objective>",
            "players (set|add|remove) <targets> <objective> <score>",
            "players reset <targets> [<objective>]",
            "players operation <targets> <objective> <operation> <source> <sourceObjective>",
            "players display (name|numberformat) <targets> <objective> [<value>]",
        ],
        "setblock" => &["<pos> <block> [destroy|keep|replace|strict]"],
        "setworldspawn" => &["[<pos> [<yaw> <pitch>]]"],
        "spawnpoint" if server => &["<targets> [<pos> [<yaw> <pitch>]]"],
        "spawnpoint" => &["[<targets> [<pos> [<yaw> <pitch>]]]"],
        "spectate" if server => &["<target> <player>"],
        "spectate" => &["[<target> [<player>]]"],
        "spreadplayers" => &["<center> <spreadDistance> <maxRange> [under <maxHeight>] <respectTeams> <targets>"],
        "stopsound" => &["<targets> [<source> [<sound>]|* <sound>]"],
        "stopwatch" => &["create <id>", "query <id> [<scale>]", "remove <id>", "restart <id>"],
        "summon" => &["<entity> [<pos> [<nbt>]]"],
        "swing" if server => &["<targets> [(mainhand|offhand) [<animation> [<duration>]]]"],
        "swing" => &["[<targets> [(mainhand|offhand) [<animation> [<duration>]]]]"],
        "tag" => &["<targets> (add|remove) <name>", "<targets> list"],
        "team" => {
            const TEAM: [&str; 8] = [
                "join <team>",
                "join <team> <members>",
                "add <team> [<displayName>]",
                "empty <team>",
                "leave <members>",
                "list [<team>]",
                "modify <team> <option> <value>",
                "remove <team>",
            ];
            if server { &TEAM[1..] } else { &TEAM }
        }
        "teleport" | "tp" => {
            const TELEPORT: [&str; 4] = [
                "<destination>",
                "<location>",
                "<targets> <destination>",
                "<targets> <x> <y> <z> [<yaw> <pitch>|facing <pos>|facing entity <entity> [eyes|feet]]",
            ];
            if server { &TELEPORT[2..] } else { &TELEPORT }
        }
        "tick" => &["query", "freeze", "unfreeze", "rate <rate>", "step [<time>|stop]", "sprint (<time>|stop)"],
        "time" => &["set (day|noon|night|midnight|<time>)", "add <time>", "query (daytime|day|gametime)"],
        "title" => &[
            "<targets> (clear|reset)",
            "<targets> (title|subtitle|actionbar) <text>",
            "<targets> times <fadeIn> <stay> <fadeOut>",
        ],
        "waypoint" => {
            &["list", "modify <target> color (<color>|hex <rgb>|reset)", "modify <target> style (set <style>|reset)"]
        }
        "weather" => &["(clear|rain|thunder) [<duration>]"],
        "worldborder" => &[
            "add <distance> [<time>]",
            "set <distance> [<time>]",
            "get",
            "center <x> <z>",
            "damage (amount|buffer) <value>",
            "warning (distance|time) <value>",
        ],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxelcraft::lan::{Packet, chat_packet};

    /// v1.13 Track 7: a mod can't take the name of any of them.
    #[test]
    fn every_command_of_the_game_is_kept_from_mods() {
        let roots = voxelcraft::commands::roots().iter().chain(&HOST).chain(&DEDICATED).chain(&["help", "kick"]);
        for root in roots {
            assert!(modded::reserved(root), "{root}");
        }
    }

    #[test]
    fn all_registered_commands_have_usage_that_fits_chat_and_the_wire() {
        for caller in [Caller::Host, Caller::Guest("Alex"), Caller::Server] {
            let mut roots = voxelcraft::commands::roots().to_vec();
            roots.extend(["help", "kick"]);
            roots.extend_from_slice(if caller == Caller::Host { &HOST[..] } else { &DEDICATED[..] });
            assert!(roots.len() < super::super::console::CHAT_HISTORY);
            for root in roots {
                let args = forms(root, PermissionLevel::Owners, caller);
                assert!(!args.is_empty(), "missing usage for /{root}");
                let lines = args.iter().map(|form| usage(root, form)).chain([overview(root, args)]);
                for line in lines {
                    let Packet::Chat(sent) = chat_packet(&line) else { panic!("unexpected packet for {line}") };
                    assert_eq!(line, sent, "truncated /{root}");
                    assert!(!sent.contains('\n'));
                }
            }
        }
    }
}
