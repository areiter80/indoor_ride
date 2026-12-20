//! App-wide keyboard shortcuts: Cmd+, opens Settings and Cmd+[ goes back, as in other
//! Mac apps (Ctrl on Windows). The app decides on which screens they act; the ride screen
//! takes neither.

use egui::{Context, Key, KeyboardShortcut, Modifiers};

/// A shortcut pressed this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    /// Cmd+,
    Settings,
    /// Cmd+[
    Back,
}

const SETTINGS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Comma);
const BACK: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::OpenBracket);

/// The shortcut pressed this frame, if any, taken out of the input so nothing else acts
/// on it.
pub fn take(ctx: &Context) -> Option<Shortcut> {
    ctx.input_mut(|input| {
        if input.consume_shortcut(&SETTINGS) {
            Some(Shortcut::Settings)
        } else if input.consume_shortcut(&BACK) {
            Some(Shortcut::Back)
        } else {
            None
        }
    })
}

/// Make Cmd+[ act like Escape this frame, for the screens that go back on Escape.
pub fn press_escape(ctx: &Context) {
    ctx.input_mut(|input| {
        input.events.push(egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, RawInput};

    fn pressed(key: Key, modifiers: Modifiers) -> (Option<Shortcut>, bool) {
        let ctx = Context::default();
        let mut taken = None;
        let mut escape = false;
        let input = RawInput {
            modifiers,
            events: vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            taken = take(ctx);
            if taken == Some(Shortcut::Back) {
                press_escape(ctx);
            }
            escape = ctx.input(|i| i.key_pressed(Key::Escape));
        });
        (taken, escape)
    }

    #[test]
    fn command_comma_and_command_bracket_are_read() {
        assert_eq!(
            pressed(Key::Comma, Modifiers::COMMAND).0,
            Some(Shortcut::Settings)
        );
        assert_eq!(
            pressed(Key::OpenBracket, Modifiers::COMMAND),
            (Some(Shortcut::Back), true)
        );
    }

    #[test]
    fn the_keys_alone_are_not_shortcuts() {
        assert_eq!(pressed(Key::Comma, Modifiers::NONE), (None, false));
        assert_eq!(pressed(Key::OpenBracket, Modifiers::NONE), (None, false));
        assert_eq!(pressed(Key::OpenBracket, Modifiers::SHIFT), (None, false));
    }
}
