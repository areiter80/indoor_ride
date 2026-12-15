//! The ride's keys: turn key presses into the actions the key map in `settings.toml`
//! names. BikeControl sends its buttons as the same key presses.

use egui::{Event, InputState, Key, Modifiers};

use crate::storage::settings::{KeySettings, RideKey};

/// The ride actions whose keys were pressed this frame, in order.
///
/// A held key's repeats don't count, nor a key pressed with Command, Control or Alt, so
/// shortcuts such as Cmd+Q stay the system's.
pub fn pressed(input: &InputState, keys: &KeySettings) -> Vec<RideKey> {
    input
        .events
        .iter()
        .filter_map(|event| match event {
            Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if !shortcut(*modifiers) => action_for(*key, keys),
            _ => None,
        })
        .collect()
}

/// The action `key` does, if any.
pub fn action_for(key: Key, keys: &KeySettings) -> Option<RideKey> {
    RideKey::ALL
        .into_iter()
        .find(|action| Key::from_name(keys.key(*action)) == Some(key))
}

fn shortcut(modifiers: Modifiers) -> bool {
    modifiers.command || modifiers.ctrl || modifiers.alt || modifiers.mac_cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::settings::{is_key_name, NAMED_KEYS};
    use egui::{Context, RawInput};

    /// Every key name the settings allow is one egui knows, under that same name.
    #[test]
    fn every_allowed_key_name_is_an_egui_key() {
        let letters = ('A'..='Z').map(String::from);
        let digits = ('0'..='9').map(String::from);
        let f_keys = (1..=20).map(|n| format!("F{n}"));
        let named = NAMED_KEYS.iter().map(|n| n.to_string());
        for name in letters.chain(digits).chain(f_keys).chain(named) {
            assert!(is_key_name(&name), "{name}");
            let key = Key::from_name(&name).unwrap_or_else(|| panic!("{name} isn't a key"));
            assert_eq!(key.name(), name);
        }
    }

    fn key(key: Key, repeat: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers,
        }
    }

    fn pressed_in(events: Vec<Event>, keys: &KeySettings) -> Vec<RideKey> {
        let ctx = Context::default();
        let mut found = Vec::new();
        let _ = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| found = ctx.input(|input| pressed(input, keys)),
        );
        found
    }

    #[test]
    fn mapped_presses_become_actions_and_others_are_ignored() {
        let keys = KeySettings::default();
        let found = pressed_in(
            vec![
                key(Key::Space, false, Modifiers::NONE),
                key(Key::ArrowUp, false, Modifiers::NONE),
                key(Key::ArrowUp, true, Modifiers::NONE),
                key(Key::Q, false, Modifiers::NONE),
                key(Key::E, false, Modifiers::COMMAND),
                key(Key::E, false, Modifiers::ALT),
                key(Key::PageDown, false, Modifiers::SHIFT),
                Event::Key {
                    key: Key::S,
                    physical_key: None,
                    pressed: false,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
            ],
            &keys,
        );
        assert_eq!(
            found,
            [
                RideKey::PauseResume,
                RideKey::IntensityUp1,
                RideKey::IntensityDown5
            ]
        );
    }

    #[test]
    fn the_key_map_in_settings_decides() {
        let keys = KeySettings {
            skip_step: "F13".to_string(),
            ..KeySettings::default()
        };
        assert_eq!(action_for(Key::F13, &keys), Some(RideKey::SkipStep));
        assert_eq!(action_for(Key::S, &keys), None);
        assert_eq!(action_for(Key::M, &keys), Some(RideKey::SwitchMode));
    }
}
