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

const APP_NAME: &str = "Breather";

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
    text("Minutes", "Số phút", "分钟数"),
    text(
        "Leave it empty for all breaks.",
        "Để trống để áp dụng cho mọi giờ nghỉ.",
        "留空则应用于所有休息。",
    ),
    text(
        "Leave it empty to pause until you resume.",
        "Để trống để tạm dừng đến khi bạn tiếp tục.",
        "留空则暂停，直到你手动继续。",
    ),
    text("Postpone Break", "Hoãn giờ nghỉ", "推迟休息"),
    text(
        "Postpones the break on screen, or else the next one.",
        "Hoãn giờ nghỉ đang hiện, hoặc giờ nghỉ kế tiếp nếu không có.",
        "推迟正在显示的休息；如果没有，则推迟下一个休息。",
    ),
    text("Skip Break", "Bỏ qua giờ nghỉ", "跳过休息"),
    text(
        "Skips the break on screen.",
        "Bỏ qua giờ nghỉ đang hiện.",
        "跳过正在显示的休息。",
    ),
    text("Pause Breaks", "Tạm dừng giờ nghỉ", "暂停休息"),
    text(
        "Stops the countdown of one break or of all breaks.",
        "Dừng đếm một giờ nghỉ hoặc mọi giờ nghỉ.",
        "暂停一个或所有休息的计时。",
    ),
    text("Resume Breaks", "Tiếp tục giờ nghỉ", "继续休息计时"),
    text(
        "Ends the pause of one break or of all breaks.",
        "Kết thúc tạm dừng của một giờ nghỉ hoặc mọi giờ nghỉ.",
        "结束一个或所有休息的暂停。",
    ),
    text("Reset Breaks", "Đặt lại giờ nghỉ", "重置休息"),
    text(
        "Counts one break or all breaks again from now.",
        "Đếm lại một giờ nghỉ hoặc mọi giờ nghỉ từ bây giờ.",
        "从现在起重新计时一个或所有休息。",
    ),
    text(
        "Set When Break Is Due",
        "Đặt lúc đến giờ nghỉ",
        "设置休息到来的时间",
    ),
    text(
        "Makes a break due after some minutes from now.",
        "Cho một giờ nghỉ đến sau một số phút kể từ bây giờ.",
        "让一个休息在若干分钟后到来。",
    ),
    text(
        "Get Break Status",
        "Lấy trạng thái giờ nghỉ",
        "获取休息状态",
    ),
    text(
        "Tells whether a break is switched on, paused or on screen, and when it is due.",
        "Cho biết một giờ nghỉ có đang bật, tạm dừng hay hiện trên màn hình không, và khi nào đến.",
        "告知某个休息是否已启用、已暂停或正在显示，以及何时到来。",
    ),
    text("Break Status", "Trạng thái giờ nghỉ", "休息状态"),
    text("Name", "Tên", "名称"),
    text("Switched On", "Đang bật", "已启用"),
    text("Paused", "Đang tạm dừng", "已暂停"),
    text("On Screen", "Đang hiện", "正在显示"),
    text("Due", "Lúc đến", "到来时间"),
    text(APP_NAME, APP_NAME, APP_NAME),
    text(
        "When switched on, meets the Focus condition in the rules of Breather.",
        "Khi bật, làm điều kiện Focus trong quy tắc của Breather thỏa mãn.",
        "开启后，使 Breather 规则中的专注模式条件成立。",
    ),
    text(
        "Apply the rules for a Focus",
        "Áp dụng quy tắc cho Focus",
        "应用专注模式规则",
    ),
    text("Rules for a Focus", "Quy tắc cho Focus", "专注模式规则"),
    text("On", "Bật", "开"),
    text("Off", "Tắt", "关"),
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
    const SHOWN: [&str; 3] = ["Actions.swift", "Breaks.swift", "FocusFilter.swift"];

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
        for text in TEXTS.iter().filter(|text| text.english != APP_NAME) {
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
