//! `command`: commands a mod adds, and commands it runs. What one does when
//! a player runs it is in [`crate::commands::modded`].

use super::prelude::*;
use crate::agent::PermissionLevel;
use crate::commands::modded::{self, Arg, Kind, ModCommand, Registration};
use crate::mods::{limits, values};

pub static GROUP: Group = Group { name: "command", ops: &[op("register", register).any_time(), op("run", run)] };

/// The commands of a mod, which go when it stops.
#[derive(Default)]
struct Registered(Vec<Registration>);

/// `command.register {name, description?, permission?, args? | forms?}`:
/// `{"names": [...]}`, what it can be typed as.
fn register(ctx: &mut Ctx, args: &Args) -> OpResult {
    let name = args.str("name")?;
    let start = name.starts_with(|c: char| c.is_ascii_lowercase());
    let good = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-');
    if !start || name.len() > limits::COMMAND_NAME_CHARS || !name.chars().all(good) {
        let most = limits::COMMAND_NAME_CHARS;
        return Err(format!(
            "\"name\" must be 1 to {most} of a-z, 0-9, _ and -, and start with a letter, without a slash or the mod's id"
        )
        .into());
    }
    let description = args.opt_str("description")?.unwrap_or_default();
    if description.chars().count() > limits::COMMAND_DESCRIPTION_CHARS || description.contains(char::is_control) {
        let most = limits::COMMAND_DESCRIPTION_CHARS;
        return Err(format!("\"description\" must be one line of at most {most} characters").into());
    }
    let level = PermissionLevel::from_number(args.int_or("permission", 0, 4, 0)? as u8);
    let forms = match (args.get("args"), args.get("forms")) {
        (Some(_), Some(_)) => return Err("give \"args\" or \"forms\", not both".into()),
        (Some(_), None) => vec![form(args.list("args")?, "args")?],
        (None, None) => vec![Vec::new()],
        (None, Some(_)) => {
            let list = args.list("forms")?;
            if list.is_empty() || list.len() > limits::COMMAND_FORMS {
                return Err(format!("\"forms\" must have 1 to {} forms", limits::COMMAND_FORMS).into());
            }
            let one = |(i, f): (usize, &Value)| {
                let at = format!("forms[{i}]");
                let list = f.as_array().ok_or_else(|| format!("\"{at}\" must be a list of arguments"))?;
                form(list, &at)
            };
            list.iter().enumerate().map(one).collect::<Result<_, _>>()?
        }
    };
    let choices = |a: &Arg| if let Kind::Choice(words) = &a.kind { words.len() } else { 0 };
    if forms.iter().flatten().map(choices).sum::<usize>() > limits::COMMAND_CHOICES {
        return Err(format!("a command can have {} choices in all", limits::COMMAND_CHOICES).into());
    }
    ctx.charge(20_000)?;
    let registered: &mut Registered = ctx.me.ext.get();
    if registered.0.len() >= limits::COMMANDS {
        return Err(format!("a mod can have {} commands", limits::COMMANDS).into());
    }
    let package = ctx.me.package().clone();
    let mut command = ModCommand::new(package.id(), &package.manifest().name, name, level);
    (command.description, command.forms) = (description.to_owned(), forms);
    let (registration, names) = modded::register(command)?;
    ctx.me.ext.get::<Registered>().0.push(registration);
    Ok(json!({"names": names}))
}

/// One way to write the command; `at` names it in an error.
fn form(list: &[Value], at: &str) -> Result<Vec<Arg>, OpError> {
    if list.len() > limits::COMMAND_ARGS {
        return Err(format!("\"{at}\" can have {} arguments", limits::COMMAND_ARGS).into());
    }
    let mut out: Vec<Arg> = Vec::with_capacity(list.len());
    for (i, v) in list.iter().enumerate() {
        let at = format!("{at}[{i}]");
        let wrong = |what: &str| OpError::Message(format!("\"{at}\": {what}"));
        let arg = argument(v).map_err(|e| match e {
            OpError::Message(what) => wrong(&what),
            other => other,
        })?;
        if out.iter().any(|a| a.name == arg.name) {
            return Err(wrong(&format!("there is a \"{}\" already", arg.name)));
        }
        if let Some(last) = out.last() {
            if last.kind == Kind::Greedy {
                return Err(wrong("nothing can come after a greedy argument"));
            }
            if last.optional && !arg.optional {
                return Err(wrong("only optional arguments can come after an optional one"));
            }
        }
        out.push(arg);
    }
    Ok(out)
}

fn argument(v: &Value) -> Result<Arg, OpError> {
    let Value::Object(fields) = v else { return Err("an argument must be an object".into()) };
    let args = Args(fields.clone());
    let name = args.str("name")?;
    let good = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+');
    if name.is_empty() || name.len() > limits::COMMAND_NAME_CHARS || !name.chars().all(good) {
        let most = limits::COMMAND_NAME_CHARS;
        return Err(format!("\"name\" must be 1 to {most} letters, digits, _, -, . and +").into());
    }
    let kind = match args.str("type")? {
        "literal" => Kind::Literal,
        "word" => Kind::Word,
        "text" => Kind::Text,
        "greedy" => Kind::Greedy,
        "int" => {
            let (min, max) =
                (args.int_or("min", i32::MIN, i32::MAX, i32::MIN)?, args.int_or("max", i32::MIN, i32::MAX, i32::MAX)?);
            if min > max {
                return Err("\"min\" is more than \"max\"".into());
            }
            Kind::Int(min, max)
        }
        "number" => {
            let (min, max) = (args.num_or("min", f64::MIN)?, args.num_or("max", f64::MAX)?);
            if min > max {
                return Err("\"min\" is more than \"max\"".into());
            }
            Kind::Number(min, max)
        }
        "bool" => Kind::Bool,
        "choice" => {
            let words = args.strs("choices")?;
            let good = |w: &&str| {
                (1..=limits::COMMAND_CHOICE_CHARS).contains(&w.chars().count())
                    && !w.contains(|c: char| c.is_whitespace() || c.is_control())
            };
            if words.is_empty() || words.len() > limits::COMMAND_CHOICES || !words.iter().all(good) {
                let (most, long) = (limits::COMMAND_CHOICES, limits::COMMAND_CHOICE_CHARS);
                return Err(format!("\"choices\" must be 1 to {most} words of at most {long} characters").into());
            }
            Kind::Choice(words.into_iter().map(str::to_owned).collect())
        }
        "player" => Kind::Player,
        "players" => Kind::Players,
        "entity" => Kind::Entity,
        "entities" => Kind::Entities,
        "pos" => Kind::Pos,
        "block_pos" => Kind::BlockPos,
        "block" => Kind::Block,
        "item" => Kind::Item,
        _ => {
            return Err("\"type\" must be literal, word, text, greedy, int, number, bool, choice, player, players, \
                 entity, entities, pos, block_pos, block or item"
                .into());
        }
    };
    if !matches!(kind, Kind::Int(..) | Kind::Number(..)) && (args.get("min").or(args.get("max"))).is_some() {
        return Err("only an int or a number has \"min\" and \"max\"".into());
    }
    if !matches!(kind, Kind::Choice(_)) && args.get("choices").is_some() {
        return Err("only a choice has \"choices\"".into());
    }
    Ok(Arg { name: name.to_owned(), kind, optional: args.bool_or("optional", false)? })
}

/// `command.run {command, as?, at?}`: `{result, feedback, errors}`.
fn run(ctx: &mut Ctx, args: &Args) -> OpResult {
    let line = args.str("command")?;
    if line.len() > limits::COMMAND_LINE || line.contains(char::is_control) {
        return Err(format!("\"command\" must be one line of at most {} bytes", limits::COMMAND_LINE).into());
    }
    ctx.charge(limits::COMMAND_RUN_FUEL + limits::LINE_FUEL * line.len() as u64)?;
    let spawn = ctx.view()?.spawn;
    let entity = match args.opt_str("as")? {
        None => None,
        Some(id) => {
            let fuel = values::look_fuel(ctx.server()?);
            ctx.charge(fuel)?;
            let found = values::find_target(ctx.server()?, id);
            Some(found.ok_or("no player or loaded entity has the UUID in \"as\"")?)
        }
    };
    let mut source = ctx.server()?.mod_source(entity, spawn);
    match args.get("at") {
        None => {}
        Some(Value::Object(at)) => {
            let at = Args(at.clone());
            if at.get("level").is_some() {
                source.dimension = at.level("level")?;
            }
            if at.get("pos").is_some() {
                source.pos = at.pos("pos")?;
            }
            if at.get("rotation").is_some() {
                let turn: Option<Vec<f64>> = at.list("rotation")?.iter().map(super::number).collect();
                let Some(&[yaw, pitch]) = turn.as_deref() else {
                    return Err("\"rotation\" must be two numbers, [yaw, pitch]".into());
                };
                source.rotation = [yaw, pitch];
            }
        }
        Some(_) => return Err("\"at\" must be an object with \"level\", \"pos\" or \"rotation\"".into()),
    }
    // A line can name items and tags without end, also through a function's
    // macros.
    values::room()?;
    let fuel = ctx.fuel_left();
    let ran = ctx.server()?.run_for_mod(&source, line, fuel);
    if ran.left == 0 {
        // It was stopped for want of fuel, and so is the mod.
        return Err(OpError::OutOfFuel);
    }
    ctx.charge(fuel.saturating_sub(ran.left))?;
    Ok(json!({"result": ran.result, "feedback": ran.feedback, "errors": ran.errors}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(v: Value) -> Result<Arg, String> {
        argument(&v).map_err(|e| match e {
            OpError::Message(text) => text,
            OpError::OutOfFuel => "out of fuel".into(),
        })
    }

    #[test]
    fn an_argument_is_read_or_refused() {
        let arg = |kind, optional| Ok(Arg { name: "a".into(), kind, optional });
        assert_eq!(read(json!({"type": "word", "name": "a"})), arg(Kind::Word, false));
        assert_eq!(read(json!({"type": "word", "name": "a", "optional": true})), arg(Kind::Word, true));
        assert_eq!(read(json!({"type": "int", "name": "a", "min": 1})), arg(Kind::Int(1, i32::MAX), false));
        assert_eq!(read(json!({"type": "number", "name": "a", "max": 0.5})), arg(Kind::Number(f64::MIN, 0.5), false));
        let choice = json!({"type": "choice", "name": "a", "choices": ["x", "minecraft:y"]});
        assert_eq!(read(choice), arg(Kind::Choice(vec!["x".into(), "minecraft:y".into()]), false));
        for bad in [
            json!(null),
            json!("word"),
            json!({"type": "word"}),
            json!({"name": "a"}),
            json!({"type": "words", "name": "a"}),
            json!({"type": "word", "name": ""}),
            json!({"type": "word", "name": "a b"}),
            json!({"type": "word", "name": "é"}),
            json!({"type": "word", "name": "a".repeat(33)}),
            json!({"type": "word", "name": "a", "min": 1}),
            json!({"type": "word", "name": "a", "choices": ["x"]}),
            json!({"type": "word", "name": "a", "optional": 1}),
            json!({"type": "int", "name": "a", "min": 2, "max": 1}),
            json!({"type": "int", "name": "a", "min": 0.5}),
            json!({"type": "int", "name": "a", "max": 3_000_000_000u64}),
            json!({"type": "number", "name": "a", "min": 2, "max": 1}),
            json!({"type": "number", "name": "a", "min": "1"}),
            json!({"type": "choice", "name": "a"}),
            json!({"type": "choice", "name": "a", "choices": []}),
            json!({"type": "choice", "name": "a", "choices": [""]}),
            json!({"type": "choice", "name": "a", "choices": ["a b"]}),
            json!({"type": "choice", "name": "a", "choices": ["a\u{0}"]}),
            json!({"type": "choice", "name": "a", "choices": [1]}),
            json!({"type": "choice", "name": "a", "choices": ["x".repeat(65)]}),
        ] {
            assert!(read(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_form_keeps_its_order() {
        let word = |name: &str| json!({"type": "word", "name": name});
        let optional = |name: &str| json!({"type": "word", "name": name, "optional": true});
        let greedy = json!({"type": "greedy", "name": "rest"});
        assert!(form(&[], "args").is_ok());
        assert!(form(&[word("a"), optional("b"), optional("c")], "args").is_ok());
        assert!(form(&[word("a"), greedy.clone()], "args").is_ok());
        let error = |list: &[Value]| match form(list, "forms[2]") {
            Err(OpError::Message(text)) => text,
            other => panic!("{other:?}"),
        };
        assert_eq!(error(&[word("a"), word("a")]), "\"forms[2][1]\": there is a \"a\" already");
        assert_eq!(error(&[greedy, word("a")]), "\"forms[2][1]\": nothing can come after a greedy argument");
        assert_eq!(
            error(&[optional("a"), word("b")]),
            "\"forms[2][1]\": only optional arguments can come after an optional one"
        );
        let many: Vec<Value> = (0..17).map(|i| word(&format!("a{i}"))).collect();
        assert_eq!(error(&many), "\"forms[2]\" can have 16 arguments");
    }
}
