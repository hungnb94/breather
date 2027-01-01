use super::Language;

/// One row per message, so a key cannot exist without all three texts.
macro_rules! messages {
    ($($key:ident: $english:literal, $vietnamese:literal, $chinese:literal;)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Key {
            $($key,)+
        }

        impl Key {
            pub const ALL: &[Self] = &[$(Self::$key),+];

            pub(super) fn text(self, language: Language) -> &'static str {
                match (self, language) {
                    $(
                        (Self::$key, Language::English) => $english,
                        (Self::$key, Language::Vietnamese) => $vietnamese,
                        (Self::$key, Language::SimplifiedChinese) => $chinese,
                    )+
                }
            }
        }
    };
}

messages! {
    QuitApp: "Quit Breather", "Thoát Breather", "退出 Breather";
    Settings: "Settings…", "Cài đặt…", "设置…";
    NoBreaks: "No breaks", "Không có giờ nghỉ", "没有休息";
    NewBreak: "New Break", "Thêm giờ nghỉ", "新建休息";
    NewBreakName: "Break", "Giờ nghỉ", "休息";
    BreakCopyName: "{name} copy", "Bản sao của {name}", "{name} 副本";
}
