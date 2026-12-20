//! The OpenBikeControl message formats this app uses: Button State (read) and App
//! Information (written). Written from the protocol's BLE.md and PROTOCOL.md (MIT,
//! github.com/OpenBikeControl/openbikecontrol-protocol, commit fe4d0be).

use thiserror::Error;

/** Button State messages start with this. */
const BUTTON_STATE: u8 = 0x01;
/** App Information messages start with this, then the format version. */
const APP_INFO: u8 = 0x04;
const APP_INFO_VERSION: u8 = 0x01;
/** App Information strings are at most this long. */
const MAX_TEXT: usize = 32;

/**
 * One button's new state. 0 is released, 1 pressed, 2 to 255 an analog position (2 the
 * least, 255 the most).
 */
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ButtonChange {
    pub id: u8,
    pub state: u8,
}

impl ButtonChange {
    /** Pressed, or an analog input pushed at all. */
    pub fn is_down(&self) -> bool {
        self.state != 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ButtonStateError {
    #[error("empty Button State message")]
    Empty,
    #[error("not a Button State message (type {0:#04x})")]
    WrongType(u8),
    #[error("a button without a state in {0:02x?}")]
    Unpaired(Vec<u8>),
}

/**
 * The buttons a Button State notification changed, in the order it lists them:
 * `[0x01, id, state, id, state, ...]`.
 */
pub fn parse_button_state(value: &[u8]) -> Result<Vec<ButtonChange>, ButtonStateError> {
    let (&kind, pairs) = value.split_first().ok_or(ButtonStateError::Empty)?;
    if kind != BUTTON_STATE {
        return Err(ButtonStateError::WrongType(kind));
    }
    if pairs.len() % 2 != 0 {
        return Err(ButtonStateError::Unpaired(value.to_vec()));
    }
    Ok(pairs
        .chunks_exact(2)
        .map(|pair| ButtonChange {
            id: pair[0],
            state: pair[1],
        })
        .collect())
}

/**
 * The App Information message: `[0x04, 0x01, len, app id, len, version, count, ids]`.
 * Strings longer than 32 bytes are cut at a character boundary; more than 255 buttons are
 * cut to 255.
 */
pub fn encode_app_info(app_id: &str, version: &str, buttons: &[u8]) -> Vec<u8> {
    let mut message = vec![APP_INFO, APP_INFO_VERSION];
    for text in [app_id, version] {
        let text = truncate(text, MAX_TEXT);
        message.push(text.len() as u8);
        message.extend_from_slice(text.as_bytes());
    }
    let buttons = &buttons[..buttons.len().min(usize::from(u8::MAX))];
    message.push(buttons.len() as u8);
    message.extend_from_slice(buttons);
    message
}

fn truncate(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_and_a_release_are_read_in_order() {
        assert_eq!(
            parse_button_state(&[0x01, 0x01, 0x01, 0x02, 0x00]).unwrap(),
            vec![
                ButtonChange { id: 1, state: 1 },
                ButtonChange { id: 2, state: 0 }
            ]
        );
    }

    #[test]
    fn an_analog_value_is_down_and_zero_is_up() {
        let changes = parse_button_state(&[0x01, 0x10, 0x80, 0x11, 0x00]).unwrap();
        assert!(changes[0].is_down());
        assert!(!changes[1].is_down());
    }

    #[test]
    fn a_message_with_no_buttons_is_empty() {
        assert_eq!(parse_button_state(&[0x01]).unwrap(), vec![]);
    }

    #[test]
    fn malformed_messages_are_errors() {
        assert_eq!(parse_button_state(&[]), Err(ButtonStateError::Empty));
        assert_eq!(
            parse_button_state(&[0x03, 0x01, 0x01]),
            Err(ButtonStateError::WrongType(0x03))
        );
        assert!(matches!(
            parse_button_state(&[0x01, 0x01, 0x01, 0x02]),
            Err(ButtonStateError::Unpaired(_))
        ));
    }

    #[test]
    fn app_info_matches_the_protocol_example() {
        let expected = [
            0x04, 0x01, 0x05, b'z', b'w', b'i', b'f', b't', 0x06, b'1', b'.', b'5', b'2', b'.',
            b'0', 0x04, 0x01, 0x02, 0x10, 0x14,
        ];
        assert_eq!(
            encode_app_info("zwift", "1.52.0", &[0x01, 0x02, 0x10, 0x14]),
            expected
        );
    }

    #[test]
    fn long_app_info_strings_are_cut_to_32_bytes() {
        let long = "é".repeat(20); // 40 bytes
        let message = encode_app_info(&long, "", &[]);
        assert_eq!(message[2], 32);
        assert!(std::str::from_utf8(&message[3..35]).is_ok());
        assert_eq!(&message[35..], &[0, 0]);
    }
}
