//! v1.6 Track 2: `.mcfunction` parsing, macros, tags and the schedule's
//! queue, against Java 26.3 (`CommandFunction.fromLines`,
//! `StringTemplate`, `MacroFunction`, `TagLoader`, `TimerQueue`).

use super::library::compile;
use super::*;
use crate::nbt::{Compound, Tag};
use std::sync::Arc;

fn lines(f: &CommandFunction, args: Option<&Compound>) -> Vec<String> {
    rendered(&f.instantiate(args).unwrap())
}

fn rendered(lines: &library::Lines) -> Vec<String> {
    lines.iter().map(|c| format!("{c:?}")).collect()
}

fn compiled(line: &str) -> String {
    format!("{:?}", compile(line).unwrap())
}

fn args(snbt: &str) -> Compound {
    library::compound(snbt).unwrap()
}

#[test]
fn comments_blank_lines_and_continuations() {
    let text = "# a comment\n\n   say one  \r\nsay two \\\n   and \\\n  three\r# end";
    let f = CommandFunction::parse("t:f", text).unwrap();
    assert!(!f.is_macro());
    assert_eq!(lines(&f, None), [compiled("say one"), compiled("say two and three")]);
    // A plain function ignores arguments.
    assert_eq!(lines(&f, Some(&args("{a:1}"))).len(), 2);
    assert_eq!(CommandFunction::parse("t:f", "say a \\").unwrap_err(), "Line continuation at end of file");
}

#[test]
fn slashes_and_bad_commands_are_load_errors() {
    assert_eq!(
        CommandFunction::parse("t:f", "say a\n/say b").unwrap_err(),
        "Unknown or invalid command '/say b' on line 2 (did you mean 'say'? Do not use a preceding forwards slash.)"
    );
    assert_eq!(
        CommandFunction::parse("t:f", "// note").unwrap_err(),
        "Unknown or invalid command '// note' on line 1 (if you intended to make a comment, use '#' not '//')"
    );
    let e = CommandFunction::parse("t:f", "say a\n\nnotacommand x").unwrap_err();
    assert!(e.starts_with("Whilst parsing command on line 3: "), "{e}");
    assert!(e.ends_with("<--[HERE]"), "{e}");
}

#[test]
fn macro_lines_take_their_arguments() {
    let f = CommandFunction::parse("t:m", "say plain\n$say $(who) has $(n) and $(who)\n$tp @s $(x) 64 0").unwrap();
    assert!(f.is_macro());
    let a = args("{who:\"Bo\",n:3b,x:1.5d,extra:[1,2]}");
    assert_eq!(
        lines(&f, Some(&a)),
        [compiled("say plain"), compiled("say Bo has 3 and Bo"), compiled("tp @s 1.5 64 0")]
    );
    assert_eq!(f.instantiate(None).unwrap_err(), "Missing arguments to function t:m");
    assert_eq!(f.instantiate(Some(&args("{who:\"Bo\",n:1}"))).unwrap_err(), "Missing argument x to function t:m");
    // A substituted line that doesn't parse fails the call.
    let e = f.instantiate(Some(&args("{who:\"Bo\",n:1,x:\"up\"}"))).unwrap_err();
    assert!(e.starts_with("While instantiating macro t:m: Command 'tp @s up 64 0' caused error: "), "{e}");
}

#[test]
fn macro_instantiations_are_cached() {
    let f = CommandFunction::parse("t:m", "say plain\n$say $(who)").unwrap();
    let arguments = args("{who:\"Bo\"}");
    let first = f.instantiate(Some(&arguments)).unwrap();
    let repeated = f.instantiate(Some(&arguments)).unwrap();
    assert!(Arc::ptr_eq(&first, &repeated));
    assert_eq!(rendered(&first), [compiled("say plain"), compiled("say Bo")]);
    assert_eq!(f.cached(), 1);

    let different = f.instantiate(Some(&args("{who:\"Ada\"}"))).unwrap();
    assert!(!Arc::ptr_eq(&first, &different));
    assert_eq!(rendered(&different), [compiled("say plain"), compiled("say Ada")]);
    assert_eq!(f.cached(), 2);

    let f = CommandFunction::parse("t:m", "$say $(n)").unwrap();
    let mut original = Vec::new();
    for n in 0..8 {
        original.push(f.instantiate(Some(&args(&format!("{{n:{n}}}")))).unwrap());
    }
    let touched = f.instantiate(Some(&args("{n:0}"))).unwrap();
    assert!(Arc::ptr_eq(&original[0], &touched));
    f.instantiate(Some(&args("{n:8}"))).unwrap();

    let retained = f.instantiate(Some(&args("{n:0}"))).unwrap();
    assert!(Arc::ptr_eq(&original[0], &retained));
    let evicted = f.instantiate(Some(&args("{n:1}"))).unwrap();
    assert!(!Arc::ptr_eq(&original[1], &evicted));
    assert_eq!(rendered(&evicted), [compiled("say 1")]);
    assert_eq!(f.cached(), 8);

    let f = CommandFunction::parse("t:m", "$tp @s $(x) 64 0").unwrap();
    let invalid = args("{x:\"up\"}");
    let first_error = f.instantiate(Some(&invalid)).unwrap_err();
    let second_error = f.instantiate(Some(&invalid)).unwrap_err();
    assert_eq!(first_error, second_error);
    assert!(first_error.starts_with("While instantiating macro t:m: Command 'tp @s up 64 0' caused error: "));
    assert_eq!(f.cached(), 0);
    assert_eq!(f.instantiate(Some(&args("{}"))).unwrap_err(), "Missing argument x to function t:m");
    assert_eq!(f.cached(), 0);

    let f = CommandFunction::parse("t:f", "say plain").unwrap();
    f.instantiate(None).unwrap();
    assert_eq!(f.cached(), 0);
}

#[test]
fn macro_template_errors() {
    let e = |text: &str| CommandFunction::parse("t:m", text).unwrap_err();
    assert_eq!(e("$say $(a"), "Can't parse function line 1: 'say $(a': Unterminated macro variable");
    assert_eq!(e("$say $(a-b)"), "Can't parse function line 1: 'say $(a-b)': Invalid macro variable name 'a-b'");
    assert_eq!(e("$say hi $"), "Can't parse function line 1: 'say hi $': No variables in macro");
    let t = Template::parse("$(a)$(b) x $ y").unwrap();
    assert_eq!(t.variables(), ["a", "b"]);
    assert_eq!(t.substitute(&["1", "2"]).unwrap(), "12 x $ y");
}

#[test]
fn macro_values_are_stringified_as_java_does() {
    assert_eq!(stringify(&Tag::Int(7)), "7");
    assert_eq!(stringify(&Tag::Byte(-3)), "-3");
    assert_eq!(stringify(&Tag::Short(12)), "12");
    assert_eq!(stringify(&Tag::Long(1 << 40)), "1099511627776");
    assert_eq!(stringify(&Tag::String("a b".into())), "a b");
    assert_eq!(stringify(&Tag::Double(1.5)), "1.5");
    assert_eq!(stringify(&Tag::Double(100.0)), "100");
    assert_eq!(stringify(&Tag::Double(1e20)), "100000000000000000000");
    assert_eq!(stringify(&Tag::Double(1e-20)), "0");
    // `(double) 0.1f`, cut to 15 places.
    assert_eq!(stringify(&Tag::Float(0.1)), "0.100000001490116");
    assert_eq!(stringify(&Tag::Double(-2.25)), "-2.25");
    assert_eq!(decimal(0.123_456_789_012_345_67), "0.123456789012346");
    assert_eq!(stringify(&Tag::Compound(args("{a:1}"))), "{a:1}");
}

#[test]
fn identifiers_default_to_minecraft() {
    assert_eq!(identifier("foo").as_deref(), Some("minecraft:foo"));
    assert_eq!(identifier("pack:dir/fn").as_deref(), Some("pack:dir/fn"));
    assert_eq!(identifier(":x").as_deref(), Some("minecraft:x"));
    assert_eq!(identifier("Pack:x"), None);
    assert_eq!(identifier("a:b:c"), None);
}

fn library(functions: &[(&str, &str)], tags: &[(&str, &str)]) -> FunctionLibrary {
    FunctionLibrary::from_sources(
        functions.iter().map(|(a, b)| (a.to_string(), b.to_string())),
        tags.iter().map(|(a, b)| (a.to_string(), b.to_string())),
    )
}

fn ids(lib: &FunctionLibrary, tag: &str) -> Vec<String> {
    lib.tag(tag).iter().map(|f| f.id.clone()).collect()
}

#[test]
fn tags_resolve_nested_entries_in_order_once() {
    let lib = library(
        &[("p:a", "say a"), ("p:b", "say b"), ("c", "say c"), ("p:bad", "/say")],
        &[
            ("p:inner", r#"{"values":["p:b","c"]}"#),
            ("p:outer", r##"{"values":["p:a","#p:inner","p:b",{"id":"p:gone","required":false}]}"##),
            ("p:broken", r#"{"values":["p:a","p:gone"]}"#),
            ("p:uses_broken", r##"{"values":["#p:broken"]}"##),
        ],
    );
    assert_eq!(ids(&lib, "p:outer"), ["p:a", "p:b", "minecraft:c"]);
    assert!(lib.function("p:bad").is_none(), "a function that fails to load is left out");
    assert!(lib.errors.iter().any(|e| e.starts_with("Failed to load function p:bad: Unknown or invalid command")));
    assert!(lib.tag("p:broken").is_empty());
    assert!(lib.errors.contains(&"Couldn't load tag p:broken as it is missing following references: p:gone".into()));
    assert!(lib.tag("p:uses_broken").is_empty());
    assert!(lib.tag("p:unknown").is_empty());
}

#[test]
fn the_schedule_orders_by_time_then_scheduling() {
    let mut s = Schedule::default();
    s.schedule("a", 20, ScheduledCallback::Function("a".into()));
    s.schedule("b", 10, ScheduledCallback::Function("b".into()));
    s.schedule("#t", 10, ScheduledCallback::Tag("t".into()));
    // One event per id and time.
    s.schedule("a", 20, ScheduledCallback::Function("other".into()));
    s.schedule("a", 30, ScheduledCallback::Function("a".into()));
    let order: Vec<(&str, i64)> = s.events().iter().map(|e| (e.id.as_str(), e.trigger_time)).collect();
    assert_eq!(order, [("b", 10), ("#t", 10), ("a", 20), ("a", 30)]);
    assert_eq!(s.ids().collect::<Vec<_>>(), ["#t", "a", "b"]);

    let saved = Schedule::deserialize(&s.serialize());
    assert_eq!(saved.events().iter().map(|e| (&e.id, e.trigger_time, &e.callback)).collect::<Vec<_>>(), {
        s.events().iter().map(|e| (&e.id, e.trigger_time, &e.callback)).collect::<Vec<_>>()
    });
    assert!(Schedule::deserialize("not nbt").is_empty());

    assert!(s.pop_due(9).is_none());
    assert_eq!(s.pop_due(15).unwrap().id, "b");
    assert_eq!(s.pop_due(15).unwrap().callback, ScheduledCallback::Tag("t".into()));
    assert!(s.pop_due(15).is_none());
    assert_eq!(s.remove("a"), 2);
    assert_eq!(s.remove("a"), 0);
    assert!(s.is_empty());
}

#[test]
fn a_late_event_keeps_its_row_as_java_does() {
    // `TimerQueue.tick` removes the row at the current tick, not the
    // event's: a late event's id still blocks that time and still counts.
    let mut s = Schedule::default();
    s.schedule("a", 5, ScheduledCallback::Function("a".into()));
    assert_eq!(s.pop_due(7).unwrap().trigger_time, 5);
    s.schedule("a", 5, ScheduledCallback::Function("a".into()));
    assert!(s.is_empty());
    assert_eq!(s.remove("a"), 1);
}
