//! v1.8 Track 7: the dialog screen's layout (Java's `DialogScreen`,
//! `HeaderAndFooterLayout`, `ScrollableLayout` and
//! `ButtonListDialogScreen.packControlsIntoColumns` numbers), its inputs'
//! values and their substitution into a dynamic action, the multi-line box,
//! and what each `after_action` leaves on the stack.

use serde_json::json;

use super::*;

fn dialog(v: Json) -> Arc<Dialog> {
    Arc::new(dialog::parse(&v).unwrap_or_else(|e| panic!("{v}: {e}")))
}

fn screen(v: Json) -> DialogScreen {
    DialogScreen::new(dialog(v), true)
}

const SIZE: Size = (427.0, 240.0);

#[test]
fn a_notice_centres_its_message_below_the_header_and_its_button_in_the_footer() {
    let s = screen(json!({
        "type": "minecraft:notice",
        "title": "Hello",
        "body": {"type": "minecraft:plain_message", "contents": "Hi"},
    }));
    let a = s.arrange(&Registry::builtin(), SIZE);
    // The message: 200 wide, one line plus 4 of padding above and below,
    // 30 below the 33-pixel header.
    assert_eq!(a.body.len(), 1);
    assert_eq!(a.body[0].rect, [113.0, 63.0, 200.0, 17.0]);
    assert_eq!(a.list, [0.0, 63.0, 427.0, 17.0]);
    // The footer: the 150-wide OK button, centred in the 33-pixel footer.
    assert_eq!(a.footer, vec![(0, [138.0, 213.0, 150.0, 20.0])]);
    // The header: the title then the warning button 10 to its right, the
    // pair centred.
    let tw = styled::width(&json!("Hello")).floor();
    let x = ((427.0 - (tw + 30.0)) / 2.0).floor();
    assert_eq!(a.title_x, x);
    assert_eq!(a.warning, [x + tw + 10.0, 6.0, 20.0, 20.0]);
}

#[test]
fn a_confirmation_puts_yes_and_no_eight_apart() {
    let s = screen(json!({
        "type": "minecraft:confirmation",
        "title": "Sure?",
        "yes": {"label": "Yes", "width": 100},
        "no": {"label": "No"},
    }));
    let a = s.arrange(&Registry::builtin(), SIZE);
    // 100 + 8 + 150 = 258 wide, centred: (427 - 258) / 2 = 84.
    assert_eq!(a.footer, vec![(0, [84.0, 213.0, 100.0, 20.0]), (1, [192.0, 213.0, 150.0, 20.0])]);
    assert!(a.body.is_empty());
}

#[test]
fn a_multi_action_packs_full_rows_into_columns_and_centres_the_rest() {
    let s = screen(json!({
        "type": "minecraft:multi_action",
        "title": "Pick",
        "actions": [
            {"label": "A", "width": 100},
            {"label": "B"},
            {"label": "C", "width": 60},
            {"label": "D", "width": 120},
            {"label": "E", "width": 80},
        ],
    }));
    let a = s.arrange(&Registry::builtin(), SIZE);
    // Columns as wide as their widest full-row button: A and C's 100, B
    // and D's 150, 2 apart; 252 wide at x 87. Buttons are centred in
    // their cells.
    let rects: Vec<Rect> = a.body.iter().map(|e| e.rect).collect();
    assert_eq!(
        rects,
        vec![
            [87.0, 63.0, 100.0, 20.0],
            [189.0, 63.0, 150.0, 20.0],
            [107.0, 85.0, 60.0, 20.0],
            [204.0, 85.0, 120.0, 20.0],
            // The odd one out, centred in the grid's width.
            [173.0, 107.0, 80.0, 20.0],
        ]
    );
    // No exit action: a 5-pixel footer and no buttons in it.
    assert!(a.footer.is_empty());
    assert_eq!(a.list, [0.0, 63.0, 427.0, 64.0]);
}

#[test]
fn a_multi_action_with_an_exit_puts_it_in_the_footer() {
    let s = screen(json!({
        "type": "minecraft:multi_action",
        "title": "Pick",
        "actions": [{"label": "A"}],
        "exit_action": {"label": "Leave", "width": 200},
    }));
    let a = s.arrange(&Registry::builtin(), SIZE);
    assert_eq!(a.footer, vec![(0, [113.0, 213.0, 200.0, 20.0])]);
    // One button alone is the centred remainder of a two-column grid.
    assert_eq!(a.body[0].rect, [138.0, 63.0, 150.0, 20.0]);
}

#[test]
fn contents_too_tall_rise_into_the_margin_then_scroll() {
    let actions: Vec<Json> = (0..20).map(|i| json!({"label": format!("{i}")})).collect();
    let s = screen(json!({
        "type": "minecraft:multi_action",
        "title": "Many",
        "columns": 1,
        "actions": actions,
    }));
    let a = s.arrange(&Registry::builtin(), SIZE);
    // 20 rows of 20 with 2 between: 438 tall, more than the 240 - 33 - 5
    // = 202 between the header and the 5-pixel footer. The list fills that
    // room from the header down, and the rest scrolls.
    assert_eq!(a.list, [0.0, 33.0, 427.0, 202.0]);
    assert_eq!(a.body[0].rect[1], 33.0);
    assert_eq!(a.body[19].rect[1], 33.0 + 19.0 * 22.0);

    // A little too tall for the 30-pixel margin: it rises just enough.
    let actions: Vec<Json> = (0..8).map(|i| json!({"label": format!("{i}")})).collect();
    let s = screen(json!({"type": "minecraft:multi_action", "title": "Some", "columns": 1, "actions": actions}));
    let a = s.arrange(&Registry::builtin(), SIZE);
    // 8 * 20 + 7 * 2 = 174 tall: top = 240 - 5 - 174 = 61, under 63.
    assert_eq!(a.list, [0.0, 61.0, 427.0, 174.0]);
}

#[test]
fn inputs_stack_with_their_labels_and_boxes() {
    let s = screen(json!({
        "type": "minecraft:notice",
        "title": "Form",
        "inputs": [
            {"type": "minecraft:text", "key": "name", "label": "Name"},
            {"type": "minecraft:text", "key": "bare", "label": "Bare", "label_visible": false, "width": 100},
            {"type": "minecraft:text", "key": "story", "label": "Story", "multiline": {"max_lines": 3}},
            {"type": "minecraft:boolean", "key": "ok", "label": "OK?"},
            {"type": "minecraft:single_option", "key": "pick", "label": "Pick", "options": ["a", "b"]},
            {"type": "minecraft:number_range", "key": "n", "label": "N", "start": 0, "end": 10},
        ],
    }));
    let a = s.arrange(&Registry::builtin(), (427.0, 480.0));
    let rects: Vec<(Option<DId>, Rect)> = a.body.iter().map(|e| (e.id, e.rect)).collect();
    let lw = |s: &str| styled::width(&json!(s));
    let box_w = 17.0 + 4.0 + lw("OK?");
    assert_eq!(
        rects,
        vec![
            // The label 13 above its 200-wide box, both from the box's left.
            (None, [113.0, 63.0, lw("Name"), 9.0]),
            (Some(DId::Input(0)), [113.0, 76.0, 200.0, 20.0]),
            // 10 below: a box with no label.
            (Some(DId::Input(1)), [163.0, 106.0, 100.0, 20.0]),
            // A multi-line box three lines tall: 9 * 3 + 8.
            (None, [113.0, 136.0, lw("Story"), 9.0]),
            (Some(DId::Input(2)), [113.0, 149.0, 200.0, 35.0]),
            // The checkbox and its label, centred together.
            (Some(DId::Input(3)), [((427.0 - box_w) / 2.0f32).floor(), 194.0, box_w, 17.0]),
            (Some(DId::Input(4)), [113.0, 221.0, 200.0, 20.0]),
            (Some(DId::Input(5)), [113.0, 251.0, 200.0, 20.0]),
        ]
    );
}

#[test]
fn a_dialog_list_shows_its_dialogs_external_titles() {
    let registry = Registry::builtin();
    let s = screen(json!({
        "type": "minecraft:dialog_list",
        "title": "All",
        "dialogs": [
            {"type": "minecraft:notice", "title": "One", "external_title": "First"},
            {"type": "minecraft:notice", "title": "Two"},
        ],
        "button_width": 120,
    }));
    let (buttons, exit) = list_buttons(&s.dialog, &registry);
    let labels: Vec<String> = buttons.iter().map(|b| styled::text(&b.label)).collect();
    assert_eq!(labels, ["First", "Two"]);
    assert!(buttons.iter().all(|b| b.width == 120));
    assert!(exit.is_none());
    // Each opens its dialog.
    assert!(matches!(&buttons[1].action, Some(Action::Static(ClickEvent::ShowDialog(_)))));
}

#[test]
fn the_inputs_values_fill_a_dynamic_command() {
    let mut s = screen(json!({
        "type": "minecraft:multi_action",
        "title": "Form",
        "inputs": [
            {"type": "minecraft:text", "key": "name", "label": "Name", "initial": "Alex"},
            {"type": "minecraft:boolean", "key": "loud", "label": "Loud", "initial": true, "on_true": "LOUD", "on_false": "quiet"},
            {"type": "minecraft:single_option", "key": "pick", "label": "Pick",
             "options": ["a", {"id": "b", "initial": true}, "c"]},
            {"type": "minecraft:number_range", "key": "n", "label": "N", "start": 0, "end": 10, "step": 1, "initial": 4},
        ],
        "actions": [{"label": "Go", "action": {"type": "dynamic/run_command", "template": "say $(name) $(loud) $(pick) $(n)"}}],
    }));
    let values = s.values();
    assert_eq!(
        values,
        vec![
            ("name".to_string(), Value::Text("Alex".into())),
            ("loud".to_string(), Value::Boolean { on: true, text: "LOUD".into() }),
            ("pick".to_string(), Value::Choice("b".into())),
            ("n".to_string(), Value::Number(4.0)),
        ]
    );
    let Kind::MultiAction { actions, .. } = &s.dialog.kind else { unreachable!() };
    let action = actions[0].action.clone().unwrap();
    assert_eq!(action.click_event(&values), Some(ClickEvent::RunCommand("say Alex LOUD b 4".into())));

    // Changing the controls changes what goes in.
    s.controls[1] = State::Check(false);
    s.controls[2] = State::Choice(2);
    s.controls[3] = State::Slider(1.0);
    if let State::Text(f) = &mut s.controls[0] {
        *f = TextField::with_text("Steve", 32);
    }
    assert_eq!(action.click_event(&s.values()), Some(ClickEvent::RunCommand("say Steve quiet c 10".into())));
    // The labels follow the values (`options.generic_value`, `options.generic_value` for numbers).
    assert_eq!(s.label_of(2), "Pick: c");
    assert_eq!(s.label_of(3), "N: 10");
}

#[test]
fn the_multi_line_box_keeps_to_its_limits() {
    let key = |code: KeyCode, text: Option<&str>| Key {
        code,
        text: text.map(str::to_string),
        repeat: false,
        shift: false,
        command: false,
        alt: false,
    };
    let mut m = MultiLine::new("ab", 5, Some(2), 200.0);
    m.key(&key(KeyCode::KeyC, Some("c")));
    m.key(&key(KeyCode::Enter, None));
    m.key(&key(KeyCode::KeyD, Some("d")));
    assert_eq!(m.text, "abc\nd");
    // Five characters is the limit.
    m.key(&key(KeyCode::KeyE, Some("e")));
    assert_eq!(m.text, "abc\nd");
    m.key(&key(KeyCode::Backspace, None));
    m.key(&key(KeyCode::Backspace, None));
    assert_eq!(m.text, "abc");
    // Two lines is the limit too.
    m.key(&key(KeyCode::Enter, None));
    m.key(&key(KeyCode::Enter, None));
    assert_eq!(m.text, "abc\n");
    // Moving up and home, then typing, edits the first line.
    m.key(&key(KeyCode::ArrowUp, None));
    m.key(&key(KeyCode::Home, None));
    m.key(&key(KeyCode::KeyZ, Some("z")));
    assert_eq!(m.text, "zabc\n");
    // A long line wraps at the box's inner width and counts as more lines.
    let mut narrow = MultiLine::new("", 100, Some(2), 30.0);
    narrow.key(&key(KeyCode::KeyA, Some("aaaa aaaa aaaa aaaa aaaa")));
    assert!(narrow.spans().len() <= 2);
    assert!(narrow.text.len() < 24);
}

#[test]
fn after_actions_close_stay_or_wait() {
    assert!(matches!(After::of(AfterAction::Close).step(&true.into()), Step::Pop));
    assert!(matches!(After::of(AfterAction::None).step(&true.into()), Step::Stay));
    assert!(matches!(After::of(AfterAction::WaitForResponse).step(&true.into()), Step::Replace(_)));
}

#[test]
fn signed_commands_are_the_ones_with_signed_arguments() {
    assert!(signed("say hi"));
    assert!(signed("msg Alex hi"));
    assert!(!signed("time set day"));
    assert!(!signed("say"));
}

/// Compare the glyphs drawn by the screen, including its title and buttons,
/// without depending on their positions or colours.
#[track_caller]
fn assert_prompt<H: gui::Host>(host: &H, step: Step<H>, lines: &[&str]) -> gui::Stack<H> {
    let mut stack = gui::Stack::default();
    stack.run(step);
    let mut actual = Ui::with_scale(SIZE.0, SIZE.1, 1.0);
    stack.draw(host, &mut actual);
    let mut expected = Ui::with_scale(SIZE.0, SIZE.1, 1.0);
    for line in lines {
        expected.text(0.0, 0.0, line, WHITE);
    }
    let glyphs = actual.verts.iter().filter(|v| v.layer == crate::render::ui::GLYPH);
    assert!(glyphs.map(|v| v.uv).eq(expected.verts.iter().map(|v| v.uv)), "expected {lines:?}");
    stack
}

#[test]
fn link_confirmation_draws_the_question_warning_and_copy_label() {
    let host = crate::app::options::tests::Host::default();
    let url = "https://example.org/a%20b";
    let step = Step::push(LinkConfirm::new(url.into(), || Step::Stay));
    assert_prompt(
        &host,
        step,
        &[
            "Open this website in your browser?",
            url,
            "Only open links from people you trust.",
            "Yes",
            "Copy to Clipboard",
            "No",
        ],
    );
}

#[test]
fn signed_command_confirmation_draws_the_command_and_offers_the_right_action() {
    use crate::app::mods::tests::Folder;
    use crate::app::startup::WorldData;
    use voxelcraft::resource_pack::lang;

    if !crate::app::isolated_pack_test() {
        return;
    }
    let folder = Folder::new("confirm-command");
    let args = crate::parse_args_from(["--screenshot", "unused.png"].map(String::from)).unwrap();
    let shell = folder.shell(Arc::new(voxelcraft::mods::Installed::none()), false);
    let mut game = Game::start(shell, &args, &folder.0, "world", None, WorldData::guest());
    let command = "/me waves 50%";
    let click = || Some(ClickEvent::RunCommand(command.into()));
    let step = game.dialog_click(click(), After::Stay, &true.into());
    assert_prompt(
        &game,
        step,
        &[
            "Confirm Command Execution",
            "This command sends a chat message in your name.",
            "Review it before sending.",
            "Command: me waves 50%",
            "Copy to Clipboard",
            "Back",
        ],
    );

    lang::set([("multiplayer.confirm_command.signature_required".into(), "100%%: %1$s".into())].into());
    let step = game.dialog_click(click(), After::Close, &true.into());
    let mut stack =
        assert_prompt(&game, step, &["Confirm Command Execution", "100%: me waves 50%", "Copy to Chat Screen", "Back"]);
    stack.nav(&mut game, gui::Nav::Down, SIZE);
    stack.nav(&mut game, gui::Nav::Activate, SIZE);
    assert!(game.console.open);
    assert_eq!(game.console.input, command);
}

/// v1.8 integration: a dialog may ask for any number of columns; the grid
/// has no more than it has buttons.
#[test]
fn a_list_asking_for_more_columns_than_buttons_lays_out_its_buttons() {
    let s = screen(json!({
        "type": "minecraft:multi_action",
        "title": "x",
        "columns": 2_000_000_000,
        "actions": [{"label": "a"}, {"label": "b"}],
    }));
    let a = s.arrange(&Registry::builtin(), SIZE);
    assert!(!a.body.is_empty());
}

/// v1.8 integration: the waiting screen is a dialog, so it takes the next
/// dialog and `clearDialog` itself.
#[test]
fn the_waiting_screen_takes_the_answer() {
    let waiting = Waiting::new(true);
    assert!(matches!(waiting.answer(None), Step::Stay));
    assert!(matches!(waiting.answer(Some(Incoming::Clear)), Step::Pop));
    let next = dialog(json!({"type": "minecraft:notice", "title": "Next"}));
    assert!(matches!(waiting.answer(Some(Incoming::Show(next))), Step::Replace(_)));
}

/// v1.8 integration: a message's click event names its action as text
/// components do, without `minecraft:`.
#[test]
fn a_body_message_click_reads_a_components_action_name() {
    let run = json!({"text": "go", "click_event": {"action": "run_command", "command": "/say hi"}});
    assert!(matches!(body_click(&run), Some(ClickEvent::RunCommand(c)) if c == "/say hi"));
    let nested = json!(["a ", {"text": "b", "click_event": {"action": "copy_to_clipboard", "value": "v"}}]);
    assert!(matches!(body_click(&nested), Some(ClickEvent::CopyToClipboard(v)) if v == "v"));
    assert!(body_click(&json!({"text": "plain"})).is_none());
    assert!(body_click(&json!({"text": "x", "click_event": {"action": "open_file", "path": "/x"}})).is_none());
}

/// v1.10 Track 6 (DEF-03): a mouse click runs the event of the span under
/// it (`ClickableStyleFinder`), on the centred line, and nothing where no
/// span with an event is.
#[test]
fn a_body_message_click_runs_the_clicked_spans_event() {
    let v = json!([
        "",
        {"text": "aaaa", "click_event": {"action": "run_command", "command": "/a"}},
        {"text": "bbbb", "click_event": {"action": "run_command", "command": "/b"}},
        "cccc",
    ]);
    let adv = |c| voxelcraft::text::advance(c, false) as f32;
    let line = 4.0 * (adv('a') + adv('b') + adv('c'));
    let left = ((200.0 - line) / 2.0).floor();
    let at = |x: f32, y: f32| span_click(&v, 200.0, (left + x, y));
    assert!(matches!(at(1.0, 4.0), Some(ClickEvent::RunCommand(c)) if c == "/a"));
    assert!(matches!(at(4.0 * adv('a') + 1.0, 4.0), Some(ClickEvent::RunCommand(c)) if c == "/b"));
    // The plain span, beside the line, below it: nothing.
    assert!(at(4.0 * (adv('a') + adv('b')) + 1.0, 4.0).is_none());
    assert!(at(-5.0, 4.0).is_none());
    assert!(at(1.0, 12.0).is_none());
    // The keyboard still takes the first span's event.
    assert!(matches!(body_click(&v), Some(ClickEvent::RunCommand(c)) if c == "/a"));
}
