//! v1.14 Track 9: `--press`, how a capture shows what a key does. Each
//! chord goes the way a player's keys go, once the scene has settled.

use winit::event::ElementState;

use super::Game;
use super::keys::Input;

/// Keys held one after another: `f3+b`, `mouse.left`. One that ends in `+`
/// is still held when the picture is taken (`f3+f4+`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chord {
    keys: Vec<Input>,
    hold: bool,
}

impl Chord {
    /// Keys by Java's names for them (`key.keyboard.f3` without the start).
    pub fn parse(text: &str) -> Option<Self> {
        let (names, hold) = text.strip_suffix('+').map_or((text, false), |rest| (rest, true));
        let key = |name: &str| {
            let device = if name.starts_with("mouse.") { "key." } else { "key.keyboard." };
            Input::parse(&format!("{device}{name}")).filter(|&i| i != Input::Unbound)
        };
        let keys = names.split('+').map(key).collect::<Option<Vec<_>>>()?;
        Some(Self { keys, hold })
    }
}

impl Game {
    /// Presses each chord in turn, as if the window had the mouse.
    pub(super) fn press_scripted_keys(&mut self) {
        let grabbed = std::mem::replace(&mut self.mouse_grabbed, true);
        for chord in std::mem::take(&mut self.scripted_keys) {
            for &input in &chord.keys {
                match input {
                    Input::Key(code) if self.debug_key_event(code, ElementState::Pressed, false) => continue,
                    Input::Key(code) => self.on_key(code),
                    _ => self.on_press(input),
                }
                self.keys.insert(input);
            }
            for &input in chord.keys.iter().rev().filter(|_| !chord.hold) {
                self.keys.remove(&input);
                match input {
                    Input::Key(code) if self.debug_key_event(code, ElementState::Released, false) => {}
                    _ => self.on_release(input),
                }
            }
        }
        // A held hand (or a single mining tap) still has work in the
        // gameplay tick. Without the virtual grab it cancels item use and
        // drops queued mining. A screen may already have freed the mouse.
        if !self.body.left_held && !self.body.right_held && !self.body.mine_pressed {
            self.mouse_grabbed = grabbed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::event::MouseButton;
    use winit::keyboard::KeyCode as K;

    #[test]
    fn chords_are_read_by_javas_key_names() {
        let chord = |keys: &[Input], hold| Some(Chord { keys: keys.to_vec(), hold });
        assert_eq!(Chord::parse("f3+b"), chord(&[Input::Key(K::F3), Input::Key(K::KeyB)], false));
        assert_eq!(Chord::parse("f3+f4+"), chord(&[Input::Key(K::F3), Input::Key(K::F4)], true));
        assert_eq!(Chord::parse("1"), chord(&[Input::Key(K::Digit1)], false));
        assert_eq!(Chord::parse("mouse.left"), chord(&[Input::Mouse(MouseButton::Left)], false));
        for bad in ["", "+", "f3++b", "nothing", "unknown"] {
            assert_eq!(Chord::parse(bad), None, "{bad}");
        }
    }

    /// The scripted keys do what a player's do: F3's text, the hitboxes,
    /// and the switcher while F3 is held.
    #[test]
    fn they_reach_the_game() {
        let (mut game, dir) = crate::app::server::tests::open_test_server("scripted-keys");
        game.server = None;
        game.session.set_mode(crate::app::GameMode::Creative);
        game.scripted_keys = ["f3+b", "2", "f3+f4+"].map(|k| Chord::parse(k).unwrap()).to_vec();
        game.press_scripted_keys();
        assert!(game.console.lines.iter().any(|l| l.as_str().contains("Hitboxes: shown")));
        assert_eq!(game.body.actions.selected, 1);
        assert!(game.debug.switching());
        assert!(!game.mouse_grabbed && game.scripted_keys.is_empty());
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_paused_capture_after_a_key_press_does_not_require_a_game_tick() {
        use crate::app::ScreenshotState;
        let (mut game, dir) = crate::app::server::tests::open_test_server("paused-press");
        game.server = None;
        game.screenshot = Some("unused.png".into());
        game.open_menu();
        game.screenshot_state = ScreenshotState::Pressed(game.client_ticks);
        // A shared game keeps ticking while the host looks at the menu.
        assert!(!game.simulation_paused());
        assert!(!game.screenshot_done());
        assert_eq!(game.screenshot_state, ScreenshotState::Pressed(game.client_ticks));
        game.lan.host = None;
        assert!(game.simulation_paused());
        assert!(!game.screenshot_done());
        assert_eq!(game.screenshot_state, ScreenshotState::Settling);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}
