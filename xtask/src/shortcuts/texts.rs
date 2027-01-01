//! What the Swift code shows, in the languages of the app. macOS reads these
//! texts itself, so they follow the language of the system.

struct Text {
    /// The literal in the Swift code, which is also the key.
    english: &'static str,
    vietnamese: &'static str,
    chinese: &'static str,
}

const fn text(english: &'static str, vietnamese: &'static str, chinese: &'static str) -> Text {
    Text {
        english,
        vietnamese,
        chinese,
    }
}

const TEXTS: &[Text] = &[
    text("Break", "Giờ nghỉ", "休息"),
    text("Start Break", "Bắt đầu nghỉ", "开始休息"),
    text(
        "Starts a break now.",
        "Bắt đầu một giờ nghỉ ngay.",
        "立即开始休息。",
    ),
    text(
        "Leave it empty for the next break.",
        "Để trống để chọn giờ nghỉ kế tiếp.",
        "留空则为下一个休息。",
    ),
];

/// Each language with its `Localizable.strings`.
pub fn tables() -> [(&'static str, String); 3] {
    [
        ("en", table(|text| text.english)),
        ("vi", table(|text| text.vietnamese)),
        ("zh-Hans", table(|text| text.chinese)),
    ]
}

fn table(translated: impl Fn(&Text) -> &'static str) -> String {
    TEXTS
        .iter()
        .map(|text| format!("\"{}\" = \"{}\";\n", text.english, translated(text)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;
    use std::process::Command;

    use crate::bundle::run;

    /// Every literal in these files is shown to the user.
    const SHOWN: [&str; 2] = ["Actions.swift", "Breaks.swift"];

    fn literals(source: &str) -> Vec<&str> {
        source
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .flat_map(|line| line.split('"').skip(1).step_by(2))
            .collect()
    }

    #[test]
    fn the_table_has_exactly_the_texts_of_the_swift_code() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../shortcuts");
        let sources = SHOWN.map(|name| std::fs::read_to_string(folder.join(name)).unwrap());

        let shown: BTreeSet<_> = sources.iter().flat_map(|source| literals(source)).collect();

        let listed: BTreeSet<_> = TEXTS.iter().map(|text| text.english).collect();
        assert_eq!(shown, listed);
        assert_eq!(listed.len(), TEXTS.len(), "a text is listed twice");
    }

    #[test]
    fn every_text_is_translated() {
        for text in TEXTS {
            for translated in [text.vietnamese, text.chinese] {
                assert!(!translated.is_empty(), "{}", text.english);
                assert_ne!(translated, text.english);
            }
        }
    }

    #[test]
    fn macos_can_read_every_table() {
        let dir = tempfile::tempdir().unwrap();
        for (language, strings) in tables() {
            let file = dir.path().join(format!("{language}.strings"));
            std::fs::write(&file, strings).unwrap();
            run(Command::new("plutil").args(["-lint", "-s"]).arg(file)).unwrap();
        }
    }
}
