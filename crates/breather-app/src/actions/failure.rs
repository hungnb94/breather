use breather_core::i18n::{Key, Language};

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
        status: String,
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
            Self::Exit { status, detail } => {
                let failed = language.format(Key::ProcessFailed, &[("status", status)]);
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
