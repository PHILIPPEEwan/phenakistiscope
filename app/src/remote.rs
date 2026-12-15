//! The buttons of a TV remote, and the keyboard keys that stand for them.
//!
//! Every screen reacts to these actions rather than to raw keys, so a key can
//! be added in one place, and the phone remote (#81) can send the same actions
//! as the keyboard.

use gtk::gdk;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    /// Enter: chooses the focused item.
    Activate,
    /// Returns to the previous screen, or closes what is open over it.
    Back,
    PlayPause,
    ToggleFullscreen,
}

impl Action {
    pub fn from_key(key: gdk::Key) -> Option<Self> {
        use gdk::Key;
        let action = match key {
            Key::Up | Key::KP_Up => Self::Up,
            Key::Down | Key::KP_Down => Self::Down,
            Key::Left | Key::KP_Left => Self::Left,
            Key::Right | Key::KP_Right => Self::Right,
            Key::Return | Key::KP_Enter | Key::ISO_Enter => Self::Activate,
            // Back is the key of multimedia keyboards and of many remotes seen
            // as a keyboard.
            Key::Escape | Key::BackSpace | Key::Back => Self::Back,
            Key::space | Key::AudioPlay | Key::AudioPause => Self::PlayPause,
            Key::F11 => Self::ToggleFullscreen,
            _ => return None,
        };
        Some(action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gdk::Key;

    #[test]
    fn maps_arrows_and_the_keypad_alike() {
        assert_eq!(Action::from_key(Key::Up), Some(Action::Up));
        assert_eq!(Action::from_key(Key::KP_Up), Some(Action::Up));
        assert_eq!(Action::from_key(Key::KP_Left), Some(Action::Left));
    }

    #[test]
    fn maps_every_back_key() {
        for key in [Key::Escape, Key::BackSpace, Key::Back] {
            assert_eq!(Action::from_key(key), Some(Action::Back), "{key:?}");
        }
    }

    #[test]
    fn maps_enter_and_play() {
        assert_eq!(Action::from_key(Key::Return), Some(Action::Activate));
        assert_eq!(Action::from_key(Key::KP_Enter), Some(Action::Activate));
        assert_eq!(Action::from_key(Key::space), Some(Action::PlayPause));
        assert_eq!(Action::from_key(Key::AudioPlay), Some(Action::PlayPause));
    }

    #[test]
    fn ignores_other_keys() {
        assert_eq!(Action::from_key(Key::a), None);
        assert_eq!(Action::from_key(Key::Tab), None);
    }
}
