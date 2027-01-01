use serde::{Deserialize, Serialize};

/// Unique among the actions of one break.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ActionId(pub u64);

/// Something a break does besides showing its screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub id: ActionId,
    pub timing: Timing,
    pub kind: ActionKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Timing {
    BeforeStart {
        secs: u32,
    },
    Start,
    /// The break ran out or was ended early.
    End,
    Postponed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ActionKind {
    Sound {
        source: SoundSource,
        /// In percent.
        volume: u8,
        repeat: bool,
    },
    StopSound {
        fade_ms: u32,
    },
    SetVolume {
        percent: u8,
    },
    RestoreVolume,
    /// `{break}` in the text stands for the name of the break.
    Speak {
        text: String,
    },
    Notify {
        title: String,
        body: String,
    },
    Flash,
    Script {
        path: String,
    },
    Shortcut {
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SoundSource {
    System { name: String },
    File { path: String },
}

const LEAD_SECS: std::ops::RangeInclusive<u32> = 1..=24 * 3600;
const MAX_VOLUME: u8 = 100;
const MAX_SOUND_FADE_MS: u32 = 60_000;

impl Action {
    /// Whether the sound plays again and again until it is stopped. A sound
    /// for after a break plays once, as nothing would stop it.
    pub fn loops(&self) -> bool {
        matches!(self.kind, ActionKind::Sound { repeat: true, .. })
            && matches!(self.timing, Timing::BeforeStart { .. } | Timing::Start)
    }

    /// Empty texts and paths pass, as a new action is filled in after it is
    /// added; running it reports them.
    pub(super) fn is_valid(&self) -> bool {
        let timing_ok = match self.timing {
            Timing::BeforeStart { secs } => LEAD_SECS.contains(&secs),
            Timing::Start | Timing::End | Timing::Postponed | Timing::Skipped => true,
        };
        let kind_ok = match self.kind {
            ActionKind::Sound { volume, .. } => volume <= MAX_VOLUME,
            ActionKind::SetVolume { percent } => percent <= MAX_VOLUME,
            ActionKind::StopSound { fade_ms } => fade_ms <= MAX_SOUND_FADE_MS,
            _ => true,
        };
        timing_ok && kind_ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(timing: Timing, kind: ActionKind) -> Action {
        Action {
            id: ActionId(1),
            timing,
            kind,
        }
    }

    fn sound(repeat: bool) -> ActionKind {
        ActionKind::Sound {
            source: SoundSource::System {
                name: "Glass".to_owned(),
            },
            volume: 100,
            repeat,
        }
    }

    #[test]
    fn only_a_sound_before_or_during_a_break_loops() {
        assert!(action(Timing::Start, sound(true)).loops());
        assert!(action(Timing::BeforeStart { secs: 5 }, sound(true)).loops());
        assert!(!action(Timing::Start, sound(false)).loops());
        for timing in [Timing::End, Timing::Postponed, Timing::Skipped] {
            assert!(!action(timing, sound(true)).loops(), "{timing:?}");
        }
    }

    #[test]
    fn values_outside_their_range_are_not_valid() {
        assert!(action(Timing::BeforeStart { secs: 1 }, ActionKind::Flash).is_valid());
        assert!(!action(Timing::BeforeStart { secs: 0 }, ActionKind::Flash).is_valid());
        let volume = |percent| action(Timing::End, ActionKind::SetVolume { percent });
        assert!(volume(100).is_valid());
        assert!(!volume(101).is_valid());
        let fade = |fade_ms| action(Timing::End, ActionKind::StopSound { fade_ms });
        assert!(!fade(60_001).is_valid());
    }
}
