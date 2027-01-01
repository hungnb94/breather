mod messages;

use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use messages::Key;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "en")]
    English,
    #[serde(rename = "vi")]
    Vietnamese,
    #[serde(rename = "zh-Hans")]
    SimplifiedChinese,
}

impl Language {
    pub const ALL: [Self; 3] = [Self::English, Self::Vietnamese, Self::SimplifiedChinese];

    /// The user's choice, or else the first preferred language of the system,
    /// given as BCP 47 tags.
    pub fn resolve(choice: Option<Self>, preferred: &[impl AsRef<str>]) -> Self {
        choice.unwrap_or_else(|| {
            preferred
                .first()
                .map_or(Self::English, |tag| Self::from_tag(tag.as_ref()))
        })
    }

    fn from_tag(tag: &str) -> Self {
        let mut parts = tag.split(['-', '_']);
        match parts.next() {
            Some("vi") => Self::Vietnamese,
            // There is no Traditional Chinese table, so only Simplified matches.
            Some("zh") => match parts.next() {
                None | Some("Hans" | "CN" | "SG") => Self::SimplifiedChinese,
                Some(_) => Self::English,
            },
            _ => Self::English,
        }
    }

    pub fn text(self, key: Key) -> &'static str {
        key.text(self)
    }

    /// `text` with each `{name}` placeholder replaced by its value.
    pub fn format(self, key: Key, values: &[(&str, &str)]) -> String {
        values
            .iter()
            .fold(self.text(key).to_owned(), |text, (name, value)| {
                text.replace(&format!("{{{name}}}"), value)
            })
    }
}

/// `m:ss`, or `h:mm:ss` from an hour on. A started second counts in full, so a
/// countdown shows zero only when it is over.
pub fn clock(left: Duration) -> String {
    let secs = left.as_secs() + u64::from(left.subsec_nanos() > 0);
    let (hours, minutes, seconds) = (secs / 3600, secs / 60 % 60, secs % 60);
    if hours == 0 {
        format!("{minutes}:{seconds:02}")
    } else {
        format!("{hours}:{minutes:02}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(text: &str) -> Vec<&str> {
        let mut found: Vec<_> = text
            .split('{')
            .skip(1)
            .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
            .collect();
        found.sort_unstable();
        found
    }

    #[test]
    fn every_language_has_every_key_with_the_same_placeholders() {
        for &key in Key::ALL {
            let expected = placeholders(Language::English.text(key));
            for language in Language::ALL {
                let text = language.text(key);
                assert!(!text.trim().is_empty(), "{key:?} is empty in {language:?}");
                assert_eq!(placeholders(text), expected, "{key:?} in {language:?}");
            }
        }
    }

    #[test]
    fn the_first_system_language_decides_unless_the_user_chose() {
        let resolve = |tags: &[&str]| Language::resolve(None, tags);

        assert_eq!(resolve(&["vi-VN", "en-US"]), Language::Vietnamese);
        for tag in ["zh-Hans-VN", "zh-CN", "zh-SG", "zh_Hans"] {
            assert_eq!(resolve(&[tag]), Language::SimplifiedChinese, "{tag}");
        }
        for tag in ["zh-Hant-TW", "zh-TW", "zh-HK", "fr-FR", ""] {
            assert_eq!(resolve(&[tag]), Language::English, "{tag}");
        }
        assert_eq!(resolve(&[]), Language::English);
        assert_eq!(
            Language::resolve(Some(Language::Vietnamese), &["zh-CN"]),
            Language::Vietnamese
        );
    }

    #[test]
    fn a_countdown_rounds_up_to_whole_seconds() {
        let shown = |millis| clock(Duration::from_millis(millis));

        assert_eq!(shown(0), "0:00");
        assert_eq!(shown(1), "0:01");
        assert_eq!(shown(754_000), "12:34");
        assert_eq!(shown(3_600_000), "1:00:00");
    }

    #[test]
    fn format_fills_placeholders() {
        assert_eq!(
            Language::English.format(Key::BreakCopyName, &[("name", "Micro")]),
            "Micro copy"
        );
    }
}
