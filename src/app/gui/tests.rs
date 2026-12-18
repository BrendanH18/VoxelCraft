//! The toolkit driven the way players drive it: mouse, keyboard and the
//! controller adapter (`Nav`), against a test screen.

use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use super::*;

/// A clipboard that stays in the test.
#[derive(Default)]
pub(in crate::app) struct Memory(pub Option<String>);

impl Clipboard for Memory {
    fn get(&mut self) -> Option<String> {
        self.0.clone()
    }
    fn set(&mut self, text: &str) {
        self.0 = Some(text.to_string());
    }
}

#[derive(Default)]
pub(in crate::app) struct TestHost {
    pub clicks: u32,
    pub log: Vec<String>,
    pub volume: f32,
}

impl Host for TestHost {
    type Out = &'static str;
    fn click(&mut self) {
        self.clicks += 1;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Id {
    A,
    B,
    Volume,
    Name,
    Off,
    Row(usize),
    Quit,
}

struct Test {
    name: TextField,
    rows: usize,
}

const SIZE: Size = (400.0, 300.0);

impl Test {
    fn new(rows: usize) -> Self {
        Self { name: TextField::new(10), rows }
    }
}

impl Screen<TestHost> for Test {
    type Id = Id;

    fn title(&self, _: &TestHost) -> String {
        "Test".into()
    }

    fn widgets(&self, host: &TestHost, _: Size) -> Vec<Widget<Id>> {
        let mut w = vec![
            Widget::button(Id::A, [10.0, 10.0, 100.0, 20.0], "A"),
            Widget::button(Id::B, [120.0, 10.0, 100.0, 20.0], "B"),
            Widget::slider(Id::Volume, [10.0, 40.0, 100.0, 20.0], "Volume", host.volume, 10),
            Widget::field(Id::Name, [120.0, 40.0, 100.0, 20.0]),
            Widget::button(Id::Off, [230.0, 40.0, 100.0, 20.0], "Off").enabled(false).tooltip("Never"),
        ];
        for i in 0..self.rows {
            w.push(Widget::button(Id::Row(i), [10.0, 100.0 + i as f32 * 25.0, 100.0, 20.0], "Row").scrolling());
        }
        w.push(Widget::button(Id::Quit, [10.0, 270.0, 100.0, 20.0], "Quit"));
        w
    }

    fn list(&self, _: &TestHost, _: Size) -> Option<Rect> {
        Some([0.0, 100.0, 400.0, 150.0])
    }

    fn activate(&mut self, host: &mut TestHost, id: Id) -> Step<TestHost> {
        host.log.push(format!("{id:?}"));
        match id {
            Id::B => Step::push(Test::new(0)),
            Id::Quit => Step::Out("quit"),
            Id::Row(9) => Step::Close,
            _ => Step::Stay,
        }
    }

    fn slide(&mut self, host: &mut TestHost, _: Id, t: f32) {
        host.volume = (t * 10.0).round() / 10.0;
    }

    fn field(&mut self, id: Id) -> Option<&mut TextField> {
        (id == Id::Name).then_some(&mut self.name)
    }

    fn field_ref(&self, id: Id) -> Option<&TextField> {
        (id == Id::Name).then_some(&self.name)
    }
}

fn stack(rows: usize) -> (Stack<TestHost>, TestHost) {
    let mut stack = Stack::with_clipboard(Box::new(Memory::default()));
    stack.open(Test::new(rows));
    (stack, TestHost::default())
}

fn key(code: KeyCode) -> Key {
    Key::new(code)
}

fn focused(stack: &Stack<TestHost>) -> Option<usize> {
    stack.entries.last().and_then(|e| e.focus)
}

fn field_text(stack: &mut Stack<TestHost>, host: &TestHost) -> String {
    let entry = stack.entries.last_mut().unwrap();
    entry.screen.field_at(host, SIZE, 3).unwrap().text().to_string()
}

#[test]
fn tab_cycles_focus_skipping_disabled_widgets_and_wraps() {
    let (mut stack, mut host) = stack(0);
    let mut order = Vec::new();
    for _ in 0..6 {
        stack.key(&mut host, &key(KeyCode::Tab), SIZE);
        order.push(focused(&stack).unwrap());
    }
    // A, B, Volume, Name, Quit (Off is disabled), then back to A.
    assert_eq!(order, [0, 1, 2, 3, 5, 0]);
    let back = Key { shift: true, ..key(KeyCode::Tab) };
    stack.key(&mut host, &back, SIZE);
    assert_eq!(focused(&stack), Some(5));
}

#[test]
fn arrows_and_the_d_pad_move_to_the_nearest_widget_that_way() {
    let (mut stack, mut host) = stack(0);
    stack.nav(&mut host, Nav::Down, SIZE);
    assert_eq!(focused(&stack), Some(0), "the first press focuses the first widget");
    stack.nav(&mut host, Nav::Right, SIZE);
    assert_eq!(focused(&stack), Some(1));
    stack.key(&mut host, &key(KeyCode::ArrowDown), SIZE);
    assert_eq!(focused(&stack), Some(3), "straight down, to the field under B");
    stack.nav(&mut host, Nav::Right, SIZE);
    assert_eq!(focused(&stack), Some(3), "disabled widgets are skipped; nothing else to the right");
    stack.nav(&mut host, Nav::Up, SIZE);
    assert_eq!(focused(&stack), Some(1));
}

#[test]
fn enter_space_a_and_clicks_activate_and_back_closes() {
    let (mut stack, mut host) = stack(0);
    stack.key(&mut host, &key(KeyCode::Enter), SIZE);
    assert!(host.log.is_empty(), "nothing focused yet");
    stack.key(&mut host, &key(KeyCode::Tab), SIZE);
    stack.key(&mut host, &key(KeyCode::Enter), SIZE);
    stack.key(&mut host, &key(KeyCode::Space), SIZE);
    stack.nav(&mut host, Nav::Activate, SIZE);
    let repeat = Key { repeat: true, ..key(KeyCode::Enter) };
    stack.key(&mut host, &repeat, SIZE);
    assert_eq!(host.log, ["A", "A", "A"], "a held key doesn't repeat activation");
    stack.mouse_moved(&mut host, (15.0, 15.0), SIZE);
    stack.mouse_button(&mut host, MouseButton::Left, true, SIZE);
    stack.mouse_moved(&mut host, (235.0, 45.0), SIZE);
    stack.mouse_button(&mut host, MouseButton::Left, true, SIZE);
    assert_eq!(host.log.len(), 4, "disabled widgets ignore clicks");
    assert_eq!(host.clicks, 4, "every activation clicks");
    // B opens a second screen; Escape and the controller's B both go back.
    stack.mouse_moved(&mut host, (125.0, 15.0), SIZE);
    stack.mouse_button(&mut host, MouseButton::Left, true, SIZE);
    assert_eq!(stack.entries.len(), 2);
    stack.key(&mut host, &key(KeyCode::Escape), SIZE);
    assert_eq!(stack.entries.len(), 1);
    stack.nav(&mut host, Nav::Back, SIZE);
    assert!(!stack.is_open());
}

#[test]
fn screens_keep_their_focus_while_another_is_on_top() {
    let (mut stack, mut host) = stack(0);
    stack.nav(&mut host, Nav::Down, SIZE);
    stack.nav(&mut host, Nav::Right, SIZE);
    stack.nav(&mut host, Nav::Activate, SIZE);
    assert_eq!(stack.entries.len(), 2);
    assert_eq!(focused(&stack), None, "a new screen starts unfocused");
    stack.nav(&mut host, Nav::Back, SIZE);
    assert_eq!(focused(&stack), Some(1), "back on B");
}

#[test]
fn sliders_step_with_arrows_and_follow_the_mouse() {
    let (mut stack, mut host) = stack(0);
    for _ in 0..3 {
        stack.key(&mut host, &key(KeyCode::Tab), SIZE);
    }
    stack.key(&mut host, &key(KeyCode::ArrowRight), SIZE);
    stack.nav(&mut host, Nav::Right, SIZE);
    assert!((host.volume - 0.2).abs() < 1e-6, "{}", host.volume);
    stack.key(&mut host, &key(KeyCode::ArrowLeft), SIZE);
    assert!((host.volume - 0.1).abs() < 1e-6);
    for _ in 0..5 {
        stack.nav(&mut host, Nav::Left, SIZE);
    }
    assert_eq!(host.volume, 0.0, "clamped at the bottom");
    assert_eq!(focused(&stack), Some(2), "left and right don't leave a slider");
    // Press on the track and drag past the end.
    stack.mouse_moved(&mut host, (60.0, 50.0), SIZE);
    stack.mouse_button(&mut host, MouseButton::Left, true, SIZE);
    assert!((host.volume - 0.5).abs() < 1e-6, "{}", host.volume);
    stack.mouse_moved(&mut host, (500.0, 200.0), SIZE);
    assert_eq!(host.volume, 1.0);
    stack.mouse_button(&mut host, MouseButton::Left, false, SIZE);
    stack.mouse_moved(&mut host, (10.0, 50.0), SIZE);
    assert_eq!(host.volume, 1.0, "released: no longer dragging");
}

#[test]
fn sliders_reached_by_arrows_wait_for_enter_before_adjusting() {
    let (mut stack, mut host) = stack(0);
    stack.nav(&mut host, Nav::Down, SIZE);
    stack.nav(&mut host, Nav::Down, SIZE);
    assert_eq!(focused(&stack), Some(2), "on the slider");
    stack.nav(&mut host, Nav::Right, SIZE);
    assert_eq!((focused(&stack), host.volume), (Some(3), 0.0), "Right moves on, as in Java");
    stack.nav(&mut host, Nav::Left, SIZE);
    stack.nav(&mut host, Nav::Activate, SIZE);
    stack.nav(&mut host, Nav::Right, SIZE);
    assert_eq!((focused(&stack), host.volume), (Some(2), 0.1), "A starts adjusting");
    assert!(host.log.is_empty() && host.clicks == 0, "a slider doesn't activate or click");
    stack.key(&mut host, &key(KeyCode::Enter), SIZE);
    stack.key(&mut host, &key(KeyCode::ArrowRight), SIZE);
    assert_eq!((focused(&stack), host.volume), (Some(3), 0.1), "Enter stops adjusting");
}

#[test]
fn text_fields_edit_select_and_use_the_clipboard() {
    let (mut stack, mut host) = stack(0);
    stack.mouse_moved(&mut host, (150.0, 50.0), SIZE);
    stack.mouse_button(&mut host, MouseButton::Left, true, SIZE);
    assert_eq!(focused(&stack), Some(3), "clicking a field focuses it");
    stack.key(&mut host, &Key::typed("hello world!"), SIZE);
    assert_eq!(field_text(&mut stack, &host), "hello worl", "ten characters at most");
    let shift_left = Key { shift: true, ..key(KeyCode::ArrowLeft) };
    for _ in 0..4 {
        stack.key(&mut host, &shift_left, SIZE);
    }
    let cmd = |code| Key { command: true, ..key(code) };
    stack.key(&mut host, &cmd(KeyCode::KeyX), SIZE);
    assert_eq!(field_text(&mut stack, &host), "hello ");
    stack.key(&mut host, &key(KeyCode::Home), SIZE);
    stack.key(&mut host, &cmd(KeyCode::KeyV), SIZE);
    assert_eq!(field_text(&mut stack, &host), "worlhello ");
    stack.key(&mut host, &cmd(KeyCode::KeyA), SIZE);
    stack.key(&mut host, &cmd(KeyCode::KeyC), SIZE);
    stack.key(&mut host, &Key::typed("é\u{3b1}?"), SIZE);
    assert_eq!(
        field_text(&mut stack, &host),
        "é?",
        "typing replaces the selection; characters the font lacks are dropped"
    );
    stack.key(&mut host, &key(KeyCode::Backspace), SIZE);
    stack.key(&mut host, &key(KeyCode::Backspace), SIZE);
    stack.key(&mut host, &cmd(KeyCode::KeyV), SIZE);
    assert_eq!(field_text(&mut stack, &host), "worlhello ");
    let word_back = Key { alt: true, ..key(KeyCode::Backspace) };
    stack.key(&mut host, &word_back, SIZE);
    assert_eq!(field_text(&mut stack, &host), "");
    // Space types in a field instead of activating, Enter activates it, and
    // Up and Down leave it.
    stack.key(&mut host, &Key { text: Some(" ".into()), ..key(KeyCode::Space) }, SIZE);
    assert_eq!(field_text(&mut stack, &host), " ");
    stack.key(&mut host, &key(KeyCode::Enter), SIZE);
    assert_eq!(host.log, ["Name"]);
    stack.key(&mut host, &key(KeyCode::ArrowUp), SIZE);
    assert_eq!(focused(&stack), Some(1));
}

#[test]
fn the_caret_moves_by_characters_words_and_ends() {
    let mut clip = Memory::default();
    let mut field = TextField::with_text("one two three", 32);
    let k = |code| Key::new(code);
    assert_eq!(field.cursor(), 13);
    field.key(&Key { command: true, ..k(KeyCode::ArrowLeft) }, &mut clip);
    assert_eq!(field.cursor(), 8);
    field.key(&Key { alt: true, ..k(KeyCode::ArrowLeft) }, &mut clip);
    assert_eq!(field.cursor(), 4);
    field.key(&Key { shift: true, ..k(KeyCode::End) }, &mut clip);
    assert_eq!(field.selected(), "two three");
    field.key(&k(KeyCode::ArrowLeft), &mut clip);
    assert_eq!((field.cursor(), field.selected()), (4, ""), "left collapses a selection to its start");
    field.key(&k(KeyCode::Delete), &mut clip);
    assert_eq!(field.text(), "one wo three");
    field.key(&Key { command: true, ..k(KeyCode::Delete) }, &mut clip);
    assert_eq!(field.text(), "one three");
    // Clicks land on the nearest character boundary.
    field.click(4.0);
    assert_eq!(field.cursor(), 0);
    field.click(4.0 + Ui::text_width("one") + 1.0);
    assert_eq!(field.cursor(), 3);
    field.click(1000.0);
    assert_eq!(field.cursor(), 9);
}

#[test]
fn accented_text_edits_by_whole_characters() {
    let mut clip = Memory::default();
    let k = |code| Key::new(code);
    let typed = |s: &str| Key { text: Some(s.to_string()), ..Key::new(KeyCode::KeyA) };
    let mut field = TextField::with_text("Żółw", 32);
    assert_eq!(field.cursor(), "Żółw".len(), "the caret is a byte index at the end");
    field.key(&typed("ę"), &mut clip);
    assert_eq!(field.text(), "Żółwę");
    // Left, Backspace and Delete step over two-byte characters whole.
    field.key(&k(KeyCode::ArrowLeft), &mut clip);
    field.key(&k(KeyCode::ArrowLeft), &mut clip);
    assert_eq!(field.cursor(), "Żół".len());
    field.key(&k(KeyCode::Backspace), &mut clip);
    assert_eq!(field.text(), "Żówę");
    field.key(&k(KeyCode::Delete), &mut clip);
    assert_eq!(field.text(), "Żóę");
    field.key(&Key { shift: true, ..k(KeyCode::Home) }, &mut clip);
    assert_eq!(field.selected(), "Żó");
    field.key(&Key { command: true, ..k(KeyCode::KeyX) }, &mut clip);
    assert_eq!((field.text(), clip.0.as_deref()), ("ę", Some("Żó")));
    field.key(&k(KeyCode::End), &mut clip);
    field.key(&Key { command: true, ..k(KeyCode::KeyV) }, &mut clip);
    assert_eq!(field.text(), "ęŻó");
    // Characters the font lacks and controls are dropped; the limit counts characters.
    let mut short = TextField::new(3);
    short.insert("a\u{3b1}§\nßŒđx");
    assert_eq!(short.text(), "aßŒ");
    // Clicks land on character boundaries, by the shared measurement.
    short.click(4.0 + Ui::text_width("aß") + 1.0);
    assert_eq!(short.cursor(), "aß".len());
    short.click(4.0 + Ui::text_width("a") + 2.0);
    assert_eq!(short.cursor(), "a".len());
    // Drawing a field wider than its text area cuts on boundaries too.
    let mut ui = Ui::with_scale(800.0, 600.0, 2.0);
    let long = TextField::with_text(&"Ðé".repeat(40), 100);
    long.draw(&mut ui, [0.0, 0.0, 60.0, 20.0], true, true, true);
    // So does the anvil's plain box, with the caret at the start (Home).
    let mut name = TextField::with_text(&"é".repeat(30), 50);
    name.key(&k(KeyCode::Home), &mut clip);
    name.draw_plain(&mut ui, [0.0, 0.0, 103.0, 12.0], true);
}

#[test]
fn a_width_limited_field_refuses_text_past_it_but_keeps_what_it_was_given() {
    let mut clip = Memory::default();
    let typed = |s: &str| Key { text: Some(s.to_string()), ..Key::new(KeyCode::KeyA) };
    // A sign line: 90 pixels by Java's `Font.width`. 15 letters of 6 fit.
    let mut line = TextField::new(384).max_width(90);
    for _ in 0..20 {
        line.key(&typed("É"), &mut clip);
    }
    assert_eq!(line.text().chars().count(), 15);
    assert_eq!(voxelcraft::font::width(line.text()), 90);
    // A paste that would overflow is refused whole, as Java's `TextFieldHelper`.
    let mut line = TextField::new(384).max_width(90);
    line.insert("Hello");
    line.insert(" there, a much longer greeting");
    assert_eq!(line.text(), "Hello");
    // Text opened from a sign that is already wider stays whole.
    let wide = "W".repeat(16);
    let mut line = TextField::with_text(&wide, 384).max_width(90);
    assert_eq!(line.text(), wide);
    line.key(&typed("i"), &mut clip);
    assert_eq!(line.text(), wide, "but grows no wider");
    line.key(&Key::new(KeyCode::Backspace), &mut clip);
    assert_eq!(line.text().len(), 15);
}

#[test]
fn lists_scroll_to_keep_focus_in_view_and_hide_rows_outside() {
    let (mut stack, mut host) = stack(10);
    let shape = |stack: &Stack<TestHost>, host: &TestHost| {
        let e = stack.entries.last().unwrap();
        e.screen.shape(host, SIZE, e.scroll)
    };
    let s = shape(&stack, &host);
    let shown: Vec<bool> = s.slots[5..15].iter().map(|s| s.shown).collect();
    // A 150-pixel list fits six 25-pixel rows.
    assert_eq!(shown, [true, true, true, true, true, true, false, false, false, false]);
    assert!(s.max_scroll > 0.0);
    // Tabbing to the last row scrolls it into view.
    for _ in 0..14 {
        stack.key(&mut host, &key(KeyCode::Tab), SIZE);
    }
    assert_eq!(focused(&stack), Some(14));
    let s = shape(&stack, &host);
    assert!(s.slots[14].shown && !s.slots[5].shown, "scrolled to the last row");
    // A hidden row can't be clicked through.
    stack.wheel(&mut host, (0.0, 100.0), SIZE);
    assert_eq!(stack.entries.last().unwrap().scroll, 0.0, "clamped at the top");
    stack.wheel(&mut host, (0.0, -100.0), SIZE);
    assert_eq!(stack.entries.last().unwrap().scroll, s.max_scroll, "clamped at the bottom");
    stack.mouse_moved(&mut host, (20.0, 105.0), SIZE);
    stack.mouse_button(&mut host, MouseButton::Left, true, SIZE);
    assert_eq!(host.log, ["Row(4)"], "the row now at the top of the list");
    // A step's Out reaches the caller, and Close empties the stack.
    stack.mouse_moved(&mut host, (20.0, 275.0), SIZE);
    assert_eq!(stack.mouse_button(&mut host, MouseButton::Left, true, SIZE), Some("quit"));
    stack.key(&mut host, &key(KeyCode::Tab), SIZE);
    for _ in 0..20 {
        stack.nav(&mut host, Nav::Down, SIZE);
    }
    stack.nav(&mut host, Nav::Up, SIZE);
    stack.nav(&mut host, Nav::Activate, SIZE);
    assert!(!stack.is_open(), "row 9 closes everything");
}

#[test]
fn the_scroll_bar_follows_the_mouse() {
    let (mut stack, mut host) = stack(20);
    let max = stack.peek(&host, SIZE).0.max_scroll;
    let scroll = |stack: &Stack<TestHost>| stack.entries.last().unwrap().scroll;
    let (bar, thumb) = scroll_bar([0.0, 100.0, 400.0, 150.0], 0.0, max).unwrap();
    assert_eq!((bar[0] + bar[2], bar[1], bar[3]), (399.0, 100.0, 150.0), "down the list's right edge");
    assert!(thumb[3] >= 24.0 && thumb[3] < 150.0 / 2.0, "sized to the part that shows: {thumb:?}");
    // Held by the middle of its thumb, the list moves with the mouse, off
    // the bar too, and no further than its ends.
    let x = bar[0] + 1.0;
    stack.mouse_moved(&mut host, (x, 100.0 + thumb[3] / 2.0), SIZE);
    stack.mouse_button(&mut host, MouseButton::Left, true, SIZE);
    assert_eq!(scroll(&stack), 0.0, "nothing jumps when it's picked up");
    stack.mouse_moved(&mut host, (x - 200.0, 175.0), SIZE);
    assert!((scroll(&stack) - max / 2.0).abs() < 1.0, "half way: {} of {max}", scroll(&stack));
    stack.mouse_moved(&mut host, (x, 900.0), SIZE);
    assert_eq!(scroll(&stack), max);
    stack.mouse_button(&mut host, MouseButton::Left, false, SIZE);
    stack.mouse_moved(&mut host, (x, 100.0), SIZE);
    assert_eq!(scroll(&stack), max, "let go");
    // A press beside the thumb brings it there.
    stack.mouse_button(&mut host, MouseButton::Left, true, SIZE);
    assert_eq!(scroll(&stack), 0.0);
    stack.mouse_button(&mut host, MouseButton::Left, false, SIZE);
    // Rows may reach up to the bar: a press just left of it isn't the bar's.
    stack.mouse_moved(&mut host, (bar[0] - 1.0, 240.0), SIZE);
    stack.mouse_button(&mut host, MouseButton::Left, true, SIZE);
    assert_eq!(scroll(&stack), 0.0, "the list stays put");
    assert!(host.log.is_empty() && host.clicks == 0, "no row was clicked: {:?}", host.log);
    // A list that fits has no bar to catch a click.
    assert!(scroll_bar([0.0, 100.0, 400.0, 150.0], 0.0, 0.0).is_none());
    // A 640 x 480 window's GUI is 320 wide: the bar of 310-pixel rows with
    // Java's gap beside them would be past its edge.
    let (bar, _) = scroll_bar(on_screen([5.0, 49.0, 324.0, 131.0], 320.0), 0.0, max).unwrap();
    assert_eq!((bar[0], bar[2]), (315.0, 4.0));
    assert_eq!(on_screen([45.0, 49.0, 324.0, 131.0], 400.0)[2], 324.0, "a wider window has the room");
}

#[test]
fn options_show_their_name_and_value_apart_where_both_fit() {
    assert_eq!(name_and_value("GUI Scale: Auto", 150.0), Some(("GUI Scale", "Auto")));
    assert_eq!(name_and_value("Clouds: Fancy: Fast", 190.0), Some(("Clouds", "Fancy: Fast")), "the first colon");
    assert_eq!(name_and_value("Video Settings...", 150.0), None);
    let long = "Simulation Distance: 10 Chunks";
    assert_eq!(name_and_value(long, 150.0), None, "too wide for a column in a small window: it scrolls");
    assert!(name_and_value(long, 190.0).is_some());
}

/// A slider's line and knob stay below its label at every value, and the
/// knob is under the mouse that put it there.
#[test]
fn a_sliders_knob_never_covers_its_label() {
    let rect = [10.0, 40.0, 150.0, BUTTON_H];
    for i in 0..=10 {
        let t = i as f32 / 10.0;
        let mut ui = Ui::with_scale(400.0, 300.0, 1.0);
        let look = Look { enabled: true, ..Look::default() };
        draw_slider(&mut ui, rect, "", t, look, Role::Option);
        // The knob is the last rectangle drawn.
        let knob = &ui.verts[ui.verts.len() - 6..];
        let xs = knob.iter().map(|v| (v.pos[0] + 1.0) * 200.0);
        let ys = knob.iter().map(|v| (1.0 - v.pos[1]) * 150.0);
        let (x0, x1) = (xs.clone().fold(f32::MAX, f32::min), xs.fold(f32::MIN, f32::max));
        let top = ys.fold(f32::MAX, f32::min);
        // The label's 8 rows end 13 pixels down.
        assert!(top >= rect[1] + 13.0, "at {t}: {top}");
        assert!((slider_t(rect, (x0 + x1) / 2.0) - t).abs() < 0.01, "at {t}: {x0}..{x1}");
    }
}

#[test]
fn confirm_runs_its_action_on_the_screen_below() {
    let (mut stack, mut host) = stack(0);
    stack.open(Confirm::new("Sure?", vec!["Really?".into()], "Yes", |h: &mut TestHost| {
        h.log.push("deleted".into());
        Step::push(Notice::new("Done", vec!["It's gone.".into()]))
    }));
    stack.nav(&mut host, Nav::Down, SIZE);
    stack.nav(&mut host, Nav::Right, SIZE);
    stack.nav(&mut host, Nav::Activate, SIZE);
    assert_eq!(stack.entries.len(), 1, "Cancel goes back");
    assert!(host.log.is_empty());
    stack.open(Confirm::new("Sure?", vec![], "Yes", |h: &mut TestHost| {
        h.log.push("deleted".into());
        Step::push(Notice::new("Done", vec!["It's gone.".into()]))
    }));
    stack.nav(&mut host, Nav::Down, SIZE);
    stack.nav(&mut host, Nav::Activate, SIZE);
    assert_eq!(host.log, ["deleted"]);
    assert_eq!(stack.entries.len(), 2, "the notice replaced the question");
    // Notices focus their button, so one press dismisses them.
    stack.key(&mut host, &key(KeyCode::Enter), SIZE);
    assert_eq!(stack.entries.len(), 1);
}

#[test]
fn drawing_every_screen_state_is_safe() {
    let (mut stack, mut host) = stack(10);
    let mut ui = Ui::with_scale(800.0, 600.0, 2.0);
    stack.draw(&host, &mut ui);
    stack.mouse_moved(&mut host, (235.0, 45.0), SIZE);
    stack.draw(&host, &mut ui);
    stack.key(&mut host, &key(KeyCode::Tab), SIZE);
    stack.draw(&host, &mut ui);
    stack.open(Notice::new("Couldn't open the world", vec!["x".repeat(400)]));
    stack.draw(&host, &mut ui);
    assert!(!ui.verts.is_empty());
}

#[test]
fn controller_buttons_map_to_menu_navigation() {
    use gilrs::Button as B;
    assert_eq!(Nav::from_pad(B::DPadUp), Some(Nav::Up));
    assert_eq!(Nav::from_pad(B::South), Some(Nav::Activate));
    assert_eq!(Nav::from_pad(B::East), Some(Nav::Back));
    assert_eq!(Nav::from_pad(B::Start), None, "Start joins split-screen");
}

#[test]
fn text_helpers_fit_and_wrap() {
    assert_eq!(fit("short", 100.0), "short");
    let long = fit("Survival, in the Nether - 12 minutes ago (My_Long_World_Name)", 200.0);
    assert!(long.ends_with("...") && Ui::text_width(&long) <= 200.0, "{long}");
    let lines = wrap("the quick brown fox jumps over the lazy dog", 60.0);
    assert!(lines.len() > 1 && lines.iter().all(|l| Ui::text_width(l) <= 60.0), "{lines:?}");
}

/// v1.0 gap Track 8c: a screen Java's portal closes (`isAllowedInPortal`
/// false) closes as Escape closes it, taking the screens under it too; a
/// pause screen stays.
#[test]
fn a_portal_closes_screens_not_allowed_in_it() {
    struct Sign;
    impl Screen<TestHost> for Sign {
        type Id = Id;
        fn title(&self, _: &TestHost) -> String {
            "Sign".into()
        }
        fn widgets(&self, _: &TestHost, _: Size) -> Vec<Widget<Id>> {
            Vec::new()
        }
        fn activate(&mut self, _: &mut TestHost, _: Id) -> Step<TestHost> {
            Step::Stay
        }
        fn back(&mut self, host: &mut TestHost) -> Step<TestHost> {
            host.log.push("kept the text".into());
            Step::Pop
        }
        fn allowed_in_portal(&self) -> bool {
            false
        }
    }
    let mut host = TestHost::default();
    let mut stack: Stack<TestHost> = Stack::with_clipboard(Box::new(Memory::default()));
    stack.open(Test::new(0));
    assert_eq!(stack.close_for_portal(&mut host), None);
    assert!(stack.is_open(), "a pause screen stays");
    stack.open(Sign);
    stack.close_for_portal(&mut host);
    assert_eq!(host.log, ["kept the text"]);
    assert!(!stack.is_open(), "Java's setScreen(null) leaves nothing open");
}

/// v1.0 gap Track 8d: `Minecraft.isPaused` reads the current screen's
/// `isPauseScreen` only, and `isAllowedInPortal` follows it: a screen that
/// isn't a pause screen (the sign editor) on top of a pause screen doesn't
/// pause, and closes in a portal.
#[test]
fn only_a_pause_screen_on_top_pauses() {
    struct Sign;
    impl Screen<TestHost> for Sign {
        type Id = Id;
        fn title(&self, _: &TestHost) -> String {
            "Sign".into()
        }
        fn widgets(&self, _: &TestHost, _: Size) -> Vec<Widget<Id>> {
            Vec::new()
        }
        fn activate(&mut self, _: &mut TestHost, _: Id) -> Step<TestHost> {
            Step::Stay
        }
        fn pauses(&self) -> bool {
            false
        }
    }
    let mut host = TestHost::default();
    let mut stack: Stack<TestHost> = Stack::with_clipboard(Box::new(Memory::default()));
    assert!(!stack.pauses(), "nothing open");
    stack.open(Test::new(0));
    assert!(stack.pauses());
    stack.open(Sign);
    assert!(!stack.pauses(), "the top screen decides");
    stack.close_for_portal(&mut host);
    assert!(!stack.is_open());
}

/// R4: four lines that Enter walks through as the sign editor's do
/// (`AbstractSignEditScreen.keyPressed`: `line + 1 & 3`), without
/// activating anything.
struct Lines([TextField; 4]);

impl Screen<TestHost> for Lines {
    type Id = usize;

    fn title(&self, _: &TestHost) -> String {
        "Lines".into()
    }

    fn widgets(&self, _: &TestHost, _: Size) -> Vec<Widget<usize>> {
        (0..4).map(|i| Widget::field(i, [10.0, 10.0 + i as f32 * 20.0, 100.0, 18.0])).collect()
    }

    fn activate(&mut self, host: &mut TestHost, id: usize) -> Step<TestHost> {
        host.log.push(format!("activate {id}"));
        Step::Stay
    }

    fn field(&mut self, id: usize) -> Option<&mut TextField> {
        self.0.get_mut(id)
    }

    fn field_ref(&self, id: usize) -> Option<&TextField> {
        self.0.get(id)
    }

    fn initial_focus(&self) -> Option<usize> {
        Some(0)
    }

    fn enter_focus(&self, id: usize) -> Option<usize> {
        Some((id + 1) & 3)
    }
}

#[test]
fn enter_moves_to_the_next_line_where_a_screen_asks_for_it() {
    let mut stack = Stack::with_clipboard(Box::new(Memory::default()));
    let mut host = TestHost::default();
    stack.open(Lines(std::array::from_fn(|_| TextField::new(15))));
    stack.key(&mut host, &Key::typed("a"), SIZE);
    assert_eq!(focused(&stack), Some(0), "the first line starts focused");
    for expected in [1, 2, 3, 0] {
        stack.key(&mut host, &key(KeyCode::Enter), SIZE);
        assert_eq!(focused(&stack), Some(expected));
    }
    stack.key(&mut host, &Key::typed("b"), SIZE);
    assert!(host.log.is_empty(), "Enter activates nothing: {:?}", host.log);
    let entry = stack.entries.last_mut().unwrap();
    assert_eq!(entry.screen.field_at(&host, SIZE, 0).unwrap().text(), "ab");
}

/// v1.4 Track 3: a screen that follows the mouse itself, as the advancement
/// screen drags its tree.
#[test]
fn a_screen_can_take_the_pointer_and_the_wheel() {
    struct Map;
    impl Screen<TestHost> for Map {
        type Id = ();
        fn title(&self, _: &TestHost) -> String {
            String::new()
        }
        fn widgets(&self, _: &TestHost, _: Size) -> Vec<Widget<()>> {
            Vec::new()
        }
        fn activate(&mut self, _: &mut TestHost, (): ()) -> Step<TestHost> {
            Step::Stay
        }
        fn pointer(&mut self, host: &mut TestHost, (x, _): (f32, f32), held: bool, _: Size) {
            host.log.push(format!("{x} {held}"));
        }
        fn wheel(&mut self, host: &mut TestHost, (right, up): (f32, f32)) -> bool {
            host.log.push(format!("wheel {right} {up}"));
            true
        }
    }
    let mut host = TestHost::default();
    let mut stack = Stack::with_clipboard(Box::new(Memory::default()));
    stack.open(Map);
    stack.mouse_moved(&mut host, (5.0, 5.0), SIZE);
    stack.mouse_button(&mut host, MouseButton::Left, true, SIZE);
    stack.mouse_moved(&mut host, (9.0, 5.0), SIZE);
    stack.mouse_button(&mut host, MouseButton::Left, false, SIZE);
    stack.tick(&mut host, SIZE);
    stack.wheel(&mut host, (1.0, -2.0), SIZE);
    assert_eq!(host.log, ["5 false", "9 true", "9 false", "wheel 1 -2"]);
}
