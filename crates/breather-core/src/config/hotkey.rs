use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modifiers {
    pub command: bool,
    pub option: bool,
    pub control: bool,
    pub shift: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    /// The virtual key code of macOS, which names a place on the keyboard.
    pub key_code: u16,
    pub modifiers: Modifiers,
    /// What the key is called on the keyboard it was recorded with.
    pub key: String,
}

/// What a global shortcut does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    StartNext,
    Postpone,
    Skip,
    Pause,
}

impl HotkeyAction {
    pub const ALL: [Self; 4] = [Self::StartNext, Self::Postpone, Self::Skip, Self::Pause];
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    start_next: Option<Hotkey>,
    postpone: Option<Hotkey>,
    skip: Option<Hotkey>,
    pause: Option<Hotkey>,
}

impl Hotkeys {
    pub fn get(&self, action: HotkeyAction) -> Option<&Hotkey> {
        match action {
            HotkeyAction::StartNext => self.start_next.as_ref(),
            HotkeyAction::Postpone => self.postpone.as_ref(),
            HotkeyAction::Skip => self.skip.as_ref(),
            HotkeyAction::Pause => self.pause.as_ref(),
        }
    }

    pub fn set(&mut self, action: HotkeyAction, hotkey: Option<Hotkey>) {
        let slot = match action {
            HotkeyAction::StartNext => &mut self.start_next,
            HotkeyAction::Postpone => &mut self.postpone,
            HotkeyAction::Skip => &mut self.skip,
            HotkeyAction::Pause => &mut self.pause,
        };
        *slot = hotkey;
    }

    pub fn is_empty(&self) -> bool {
        HotkeyAction::ALL
            .iter()
            .all(|&action| self.get(action).is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_action_has_its_own_shortcut() {
        let mut hotkeys = Hotkeys::default();
        assert!(hotkeys.is_empty());
        let hotkey = Hotkey {
            key_code: 11,
            modifiers: Modifiers {
                command: true,
                ..Modifiers::default()
            },
            key: "B".to_owned(),
        };

        hotkeys.set(HotkeyAction::Skip, Some(hotkey.clone()));

        for action in HotkeyAction::ALL {
            let expected = (action == HotkeyAction::Skip).then_some(&hotkey);
            assert_eq!(hotkeys.get(action), expected);
        }
        assert!(!hotkeys.is_empty());
    }
}
