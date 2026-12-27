use serde_json::json;

use super::registry::*;
use super::*;

fn snbt(text: &str) -> Json {
    let (v, n) = crate::agent::item_argument::snbt(text).expect("SNBT");
    assert_eq!(n, text.len());
    v
}

#[test]
fn a_notice_takes_javas_defaults() {
    let d = parse(&json!({"type": "notice", "title": "Hi"})).unwrap();
    assert_eq!(d.common.title, json!("Hi"));
    assert!(d.common.can_close_with_escape && d.common.pause);
    assert_eq!(d.common.after_action, AfterAction::Close);
    assert!(d.common.body.is_empty() && d.common.inputs.is_empty());
    let Kind::Notice { action } = &d.kind else { panic!("a notice") };
    assert_eq!(action, &Button::plain("gui.ok", 150));
    assert_eq!(d.cancel_action(), None);
    assert_eq!(d.external_title(), &json!("Hi"));
}

#[test]
fn every_type_parses() {
    let button =
        json!({"label": "Go", "tooltip": "tip", "width": 90, "action": {"type": "run_command", "command": "say hi"}});
    let c = parse(&json!({"type": "minecraft:confirmation", "title": "Sure?", "yes": button, "no": {"label": "No"}}))
        .unwrap();
    let Kind::Confirmation { yes, no } = &c.kind else { panic!() };
    assert_eq!(yes.width, 90);
    assert_eq!(yes.tooltip, Some(json!("tip")));
    assert_eq!(yes.action, Some(Action::Static(ClickEvent::RunCommand("say hi".into()))));
    assert_eq!(no.width, 150);
    assert_eq!(c.cancel_action(), None);

    let m = parse(&json!({"type": "multi_action", "title": "M", "actions": [button, {"label": "B"}],
        "exit_action": {"label": "Leave", "action": {"type": "suggest_command", "command": "/x"}}}))
    .unwrap();
    let Kind::MultiAction { actions, exit_action, columns } = &m.kind else { panic!() };
    assert_eq!((actions.len(), *columns), (2, 2));
    assert!(exit_action.is_some());
    assert_eq!(m.cancel_action(), Some(&Action::Static(ClickEvent::SuggestCommand("/x".into()))));

    let s = parse(&json!({"type": "server_links", "title": "L", "columns": 3, "button_width": 200})).unwrap();
    assert_eq!(s.kind, Kind::ServerLinks { exit_action: None, columns: 3, button_width: 200 });

    let l = parse(&json!({"type": "dialog_list", "title": "D", "dialogs": "#minecraft:quick_actions"})).unwrap();
    assert_eq!(
        l.kind,
        Kind::DialogList {
            dialogs: DialogSet::Tag("minecraft:quick_actions".into()),
            exit_action: None,
            columns: 2,
            button_width: 150
        }
    );
    let l = parse(&json!({"type": "dialog_list", "title": "D", "dialogs": ["a:b", {"type": "notice", "title": "x"}]}))
        .unwrap();
    let Kind::DialogList { dialogs: DialogSet::List(list), .. } = &l.kind else { panic!() };
    assert_eq!(list[0], DialogRef::Id("a:b".into()));
    assert!(matches!(list[1], DialogRef::Inline(_)));
    let one = parse(&json!({"type": "dialog_list", "title": "D", "dialogs": "a:b"})).unwrap();
    assert!(matches!(one.kind, Kind::DialogList { dialogs: DialogSet::List(ref l), .. } if l.len() == 1));
}

#[test]
fn bodies_and_inputs_parse_with_their_defaults() {
    let d = parse(&json!({
        "type": "notice", "title": "T", "external_title": "Ext",
        "body": [
            {"type": "plain_message", "contents": {"text": "Hello"}},
            {"type": "item", "item": {"id": "minecraft:diamond", "count": 3}, "description": "Shiny", "width": 32},
            {"type": "item", "item": "stone", "description": {"contents": "Rock", "width": 50}, "show_tooltip": false}
        ],
        "inputs": [
            {"type": "text", "key": "name", "label": "Name"},
            {"type": "text", "key": "bio", "label": "Bio", "max_length": 100, "multiline": {"max_lines": 4}},
            {"type": "boolean", "key": "ok", "label": "OK?"},
            {"type": "single_option", "key": "pick", "label": "Pick", "options": ["a", {"id": "b", "display": "Bee", "initial": true}]},
            {"type": "number_range", "key": "n", "label": "N", "start": 0, "end": 10, "step": 1}
        ]
    }))
    .unwrap();
    assert_eq!(d.external_title(), &json!("Ext"));
    assert_eq!(d.common.body[0], Body::Message(Message { contents: json!({"text": "Hello"}), width: 200 }));
    let Body::Item { item, description, show_decorations, show_tooltip, width, height } = &d.common.body[1] else {
        panic!()
    };
    assert_eq!((item.item, item.count), (crate::item::Item::DIAMOND, 3));
    assert_eq!(description, &Some(Message { contents: json!("Shiny"), width: 200 }));
    assert!(*show_decorations && *show_tooltip);
    assert_eq!((*width, *height), (32, 16));
    let Body::Item { description, show_tooltip, .. } = &d.common.body[2] else { panic!() };
    assert_eq!(description, &Some(Message { contents: json!("Rock"), width: 50 }));
    assert!(!show_tooltip);
    let keys: Vec<&str> = d.common.inputs.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys, ["name", "bio", "ok", "pick", "n"]);
    let Control::Text { width, label_visible, initial, max_length, multiline, .. } = &d.common.inputs[0].control else {
        panic!()
    };
    assert_eq!((*width, *label_visible, initial.as_str(), *max_length, *multiline), (200, true, "", 32, None));
    let Control::Text { multiline, .. } = &d.common.inputs[1].control else { panic!() };
    assert_eq!(*multiline, Some((Some(4), None)));
    assert_eq!(d.common.inputs[2].control.initial_value(), Value::Boolean { on: false, text: "false".into() });
    assert_eq!(d.common.inputs[3].control.initial_value(), Value::Choice("b".into()));
    assert_eq!(d.common.inputs[4].control.initial_value(), Value::Number(5.0));
}

#[test]
fn dialog_items_report_bad_components_instead_of_silently_losing_the_others() {
    let notice = |components| {
        json!({
            "type": "notice", "title": "Prize",
            "body": {"type": "item", "item": {"id": "diamond", "components": components}}
        })
    };
    let d = parse(&notice(json!({"minecraft:custom_name": "Prize", "repair_cost": 2}))).unwrap();
    let Body::Item { item, .. } = &d.common.body[0] else { panic!() };
    assert_eq!(item.name.as_str(), Some("Prize"));
    assert_eq!(item.repair_cost, 2);
    let escaped = "Prize\r\u{0001}名";
    let d = parse(&notice(json!({"custom_name": escaped}))).unwrap();
    let Body::Item { item, .. } = &d.common.body[0] else { panic!() };
    assert_eq!(item.name.as_str(), Some(escaped));
    let mixed = notice(json!({"custom_name": "Prize", "unknown": 2}));
    assert!(parse(&mixed).unwrap_err().contains("unknown"));
    assert!(parse(&notice(json!([]))).is_err());
    assert!(parse_item(&json!("diamond[repair_cost=1]")).is_err());
    assert!(parse(&notice(json!({"damage=3,repair_cost": 2}))).is_err());
    assert!(parse(&notice(json!({"!damage": 2}))).is_err());
    assert!(parse(&notice(json!({"!damage": {}}))).is_ok());
}

#[test]
fn snbt_dialogs_parse_as_json_ones_do() {
    let v = snbt(r#"{type:"minecraft:notice",title:"Hi",pause:0b,after_action:"none",can_close_with_escape:false}"#);
    let d = parse(&v).unwrap();
    assert!(!d.common.pause && !d.common.can_close_with_escape);
    assert_eq!(d.common.after_action, AfterAction::None);
}

#[test]
fn java_validation_errors() {
    let e = |v: Json| parse(&v).unwrap_err();
    assert_eq!(
        e(json!({"type": "notice", "title": "x", "after_action": "none"})),
        "Dialogs that pause the game must use after_action values that unpause it after user action!"
    );
    assert!(parse(&json!({"type": "notice", "title": "x", "after_action": "none", "pause": false})).is_ok());
    assert_eq!(e(json!({"type": "notice"})), "No key title in MapLike");
    assert!(e(json!({"type": "nope", "title": "x"})).contains("minecraft:dialog_type"));
    assert_eq!(e(json!({"type": "multi_action", "title": "x", "actions": []})), "List must have contents");
    assert!(
        e(json!({"type": "notice", "title": "x", "action": {"label": "a", "width": 0}})).contains("outside of range")
    );
    assert!(
        e(json!({"type": "notice", "title": "x", "action": {"label": "a", "width": 1025}}))
            .contains("outside of range")
    );
    let input = |i: Json| e(json!({"type": "notice", "title": "x", "inputs": [i]}));
    assert_eq!(input(json!({"type": "text", "key": "a b", "label": "l"})), "a b is not a valid input name");
    assert_eq!(
        input(json!({"type": "text", "key": "a", "label": "l", "initial": "toolong", "max_length": 3})),
        "Default text length exceeds allowed size"
    );
    assert_eq!(
        input(
            json!({"type": "single_option", "key": "a", "label": "l", "options": [{"id": "x", "initial": true}, {"id": "y", "initial": true}]})
        ),
        "Multiple initial values"
    );
    assert_eq!(
        input(json!({"type": "number_range", "key": "a", "label": "l", "start": 0, "end": 5, "initial": 9})),
        "Initial value 9 is outside of range [0, 5]"
    );
    assert!(
        input(json!({"type": "number_range", "key": "a", "label": "l", "start": 0, "end": 5, "step": 0}))
            .contains("positive")
    );
    let action = |a: Json| e(json!({"type": "notice", "title": "x", "action": {"label": "a", "action": a}}));
    assert!(action(json!({"type": "change_page"})).contains("No key page"));
    for page in [0, -1, i64::from(i32::MAX) + 1] {
        assert!(action(json!({"type": "change_page", "page": page})).contains("positive"));
    }
    assert_eq!(action(json!({"type": "open_file", "path": "/etc"})), "Click event type not allowed: OPEN_FILE");
    assert!(action(json!({"type": "open_url", "url": "file:///x"})).contains("Unsupported protocol"));
    assert_eq!(
        action(json!({"type": "dynamic/run_command", "template": "say hi"})),
        "Failed to parse template say hi: No variables in macro"
    );
    assert_eq!(
        action(json!({"type": "dynamic/run_command", "template": "say $(a"})),
        "Failed to parse template say $(a: Unterminated macro variable"
    );
}

#[test]
fn templates_substitute_the_inputs_values() {
    let t = Template::parse("say $(name) is $(age) $(missing)!").unwrap();
    let values = [("name".to_string(), Value::Text("Al \"x\" 'y' \\".into())), ("age".to_string(), Value::Number(7.5))];
    let args: Vec<(&str, String)> = values.iter().map(|(k, v)| (k.as_str(), v.substitution())).collect();
    assert_eq!(t.instantiate(&args), r#"say Al \"x\" \'y\' \\ is 7.5 !"#);
    let a = Action::RunTemplate(t);
    assert_eq!(a.click_event(&values), Some(ClickEvent::RunCommand(r#"say Al \"x\" \'y\' \\ is 7.5 !"#.into())));
    // `dynamic/custom`: the additions and each input's tag.
    let c =
        Action::Custom { id: "pack:send".into(), additions: Some(json!({"extra": 1}).as_object().unwrap().clone()) };
    let values = [
        ("t".to_string(), Value::Text("hi".into())),
        ("b".to_string(), Value::Boolean { on: true, text: "yes".into() }),
        ("n".to_string(), Value::Number(2.0)),
    ];
    assert_eq!(
        c.click_event(&values),
        Some(ClickEvent::Custom {
            id: "pack:send".into(),
            payload: Some(json!({"extra": 1, "t": "hi", "b": true, "n": 2.0}))
        })
    );
    assert_eq!(escape_without_quotes("a\nb\u{1}"), "a\\nb\\x01");
}

#[test]
fn number_ranges_snap_to_steps_as_javas_do() {
    let r = Range { start: 0.0, end: 10.0, initial: Some(3.0), step: Some(2.0) };
    assert_eq!(r.initial_slider(), 0.3);
    assert_eq!(r.scaled(0.3), 3.0);
    assert_eq!(r.scaled(0.42), 5.0);
    assert_eq!(r.scaled(0.0), 1.0);
    // Past the end: one step back inside.
    assert_eq!(r.scaled(1.0), 9.0);
    let free = Range { start: -1.0, end: 1.0, initial: None, step: None };
    assert_eq!(free.initial_slider(), 0.5);
    assert_eq!(free.scaled(0.75), 0.5);
    let flat = Range { start: 4.0, end: 4.0, initial: None, step: None };
    assert_eq!(flat.initial_slider(), 0.5);
    assert_eq!(number_text(5.0), "5");
    assert_eq!(number_text(0.25), "0.25");
    assert_eq!(number_text(-2.5), "-2.5");
    assert_eq!(number_text(1.0e-4), "1.0E-4");
}

#[test]
fn the_registry_has_javas_built_in_dialogs_and_tags() {
    let r = Registry::builtin();
    assert_eq!(r.ids().collect::<Vec<_>>(), [CUSTOM_OPTIONS, QUICK_ACTIONS, SERVER_LINKS]);
    assert!(r.tag(PAUSE_SCREEN_ADDITIONS_TAG).is_empty() && r.tag(QUICK_ACTIONS_TAG).is_empty());
    let q = r.get(QUICK_ACTIONS).unwrap();
    assert_eq!(q.common.title, json!({"translate": "menu.quick_actions.title"}));
    let Kind::DialogList { exit_action, columns, button_width, .. } = &q.kind else { panic!() };
    assert_eq!((*columns, *button_width), (1, 310));
    assert_eq!(exit_action.as_ref().map(|b| b.width), Some(200));
    assert_eq!(r.pause_addition(false), None);
    assert_eq!(r.pause_addition(true), r.get(SERVER_LINKS).cloned());
    assert_eq!(r.quick_action(), None);
}

fn pack(files: &[(&str, Json)]) -> crate::datapack::DataPacks {
    let files = files.iter().map(|(p, v)| (p.to_string(), v.to_string().into_bytes()));
    crate::datapack::DataPacks::from_packs(vec![crate::datapack::LoadedPack::from_files("file/t", files)])
}

#[test]
fn data_packs_add_dialogs_and_tags() {
    let notice = json!({"type": "notice", "title": "One"});
    let packs = pack(&[
        ("t/dialog/one.json", notice.clone()),
        ("t/dialog/sub/two.json", json!({"type": "notice", "title": "Two"})),
        ("t/dialog/bad.json", json!({"type": "notice"})),
        ("minecraft/tags/dialog/quick_actions.json", json!({"values": ["t:one"]})),
        ("minecraft/tags/dialog/pause_screen_additions.json", json!({"values": ["t:one", "t:sub/two"]})),
    ]);
    let mut warnings = Vec::new();
    let r = Registry::from_packs(&packs, &mut warnings);
    assert_eq!(warnings, ["Couldn't parse dialog t:bad: No key title in MapLike"]);
    assert!(r.get("t:one").is_some() && r.get("t:sub/two").is_some() && r.get("t:bad").is_none());
    assert_eq!(r.quick_action().map(|d| d.common.title.clone()), Some(json!("One")));
    assert_eq!(r.pause_addition(false), r.get(CUSTOM_OPTIONS).cloned());
    let list = r.get(CUSTOM_OPTIONS).unwrap();
    let Kind::DialogList { dialogs, .. } = &list.kind else { panic!() };
    assert_eq!(r.set(dialogs).len(), 2);
    // A guest's copy is the same registry.
    let copy = Registry::from_lan(&r.to_lan());
    assert_eq!(copy, r);
}

#[test]
fn component_text_resolves_translations() {
    assert_eq!(text::plain(&json!({"translate": "gui.ok"})), "Ok");
    assert_eq!(
        text::plain(&json!({"translate": "options.generic_value", "with": ["Speed", {"text": "5"}]})),
        "Speed: 5"
    );
    assert_eq!(text::plain(&json!(["a", {"text": "b"}])), "ab");
    assert_eq!(text::plain(&json!({"translate": "no.such", "fallback": "Fell"})), "Fell");
    assert_eq!(text::plain(&json!({"keybind": "key.quickActions"})), "G");
    let click =
        json!({"text": "x", "extra": [{"text": "y", "click_event": {"action": "run_command", "command": "/say"}}]});
    assert_eq!(text::first_click(&click).and_then(|c| c["command"].as_str()), Some("/say"));
}
