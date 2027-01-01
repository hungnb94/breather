use breather_core::i18n::{Key, Language};

/// Why an action did not do its work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    SoundMissing(String),
    SoundRefused(String),
}

impl Failure {
    pub fn message(&self, language: Language) -> String {
        match self {
            Self::SoundMissing(name) => language.format(Key::SoundMissing, &[("name", name)]),
            Self::SoundRefused(name) => language.format(Key::SoundRefused, &[("name", name)]),
        }
    }
}
