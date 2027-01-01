use breather_core::i18n::{Key, Language};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Code(i32),
    Signal(i32),
}

impl Ended {
    fn message(self, language: Language) -> String {
        match self {
            Self::Code(code) => language.format(Key::ProcessFailed, &[("code", &code.to_string())]),
            Self::Signal(signal) => {
                language.format(Key::ProcessKilled, &[("signal", &signal.to_string())])
            }
        }
    }
}

/// Why an action did not do its work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    SoundMissing(String),
    SoundRefused(String),
    /// There is no output, or it cannot be turned up or down.
    NoVolumeControl,
    /// The status Core Audio returned.
    Volume(i32),
    NothingToSay,
    /// Notifications need the app to run from its bundle.
    NotInBundle,
    /// What macOS said, as when notifications are not allowed.
    Notification(String),
    FileMissing(String),
    /// Neither a script of a known kind nor an executable file.
    NotExecutable(String),
    NoShortcut,
    NotStarted(String),
    /// A process ended with an error; `detail` is its last line about it.
    Exit {
        ended: Ended,
        detail: String,
    },
    TimedOut,
}

impl Failure {
    pub fn message(&self, language: Language) -> String {
        match self {
            Self::SoundMissing(name) => language.format(Key::SoundMissing, &[("name", name)]),
            Self::SoundRefused(name) => language.format(Key::SoundRefused, &[("name", name)]),
            Self::NoVolumeControl => language.text(Key::NoVolumeControl).to_owned(),
            Self::Volume(status) => {
                language.format(Key::VolumeFailed, &[("code", &status.to_string())])
            }
            Self::NothingToSay => language.text(Key::NothingToSay).to_owned(),
            Self::NotInBundle => language.text(Key::NotInBundle).to_owned(),
            Self::Notification(error) => {
                language.format(Key::NotificationFailed, &[("error", error)])
            }
            Self::FileMissing(path) => language.format(Key::FileMissing, &[("path", path)]),
            Self::NotExecutable(path) => language.format(Key::NotExecutable, &[("path", path)]),
            Self::NoShortcut => language.text(Key::NoShortcut).to_owned(),
            Self::NotStarted(error) => language.format(Key::NotStarted, &[("error", error)]),
            Self::Exit { ended, detail } => {
                let failed = ended.message(language);
                if detail.is_empty() {
                    failed
                } else {
                    format!("{failed}: {detail}")
                }
            }
            Self::TimedOut => language.text(Key::TimedOut).to_owned(),
        }
    }
}
