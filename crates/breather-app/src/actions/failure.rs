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
        }
    }
}
