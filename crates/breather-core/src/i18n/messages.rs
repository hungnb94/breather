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
    NextBreakIn: "Next: {name} in {time}", "Tiếp theo: {name} sau {time}", "下一个：{name}，{time} 后";
    OnBreakLeft: "{name}: {time} left", "{name}: còn {time}", "{name}：还剩 {time}";
    Paused: "Paused", "Đang tạm dừng", "已暂停";
    PausedLeft: "Paused for {time}", "Tạm dừng thêm {time}", "暂停中，还剩 {time}";
    NothingScheduled: "No break scheduled", "Chưa hẹn giờ nghỉ nào", "没有已安排的休息";
    StartNextBreak: "Start Next Break", "Nghỉ lượt tiếp theo ngay", "开始下一个休息";
    StartBreak: "Start Break", "Bắt đầu nghỉ", "开始休息";
    PostponeNextBreak: "Postpone Next Break", "Hoãn lượt nghỉ tiếp theo", "推迟下一个休息";
    SkipNextBreak: "Skip Next Break", "Bỏ qua lượt nghỉ tiếp theo", "跳过下一个休息";
    Pause: "Pause", "Tạm dừng", "暂停";
    PauseMinutes: "For {minutes} Minutes", "Trong {minutes} phút", "{minutes} 分钟";
    PauseOneHour: "For 1 Hour", "Trong 1 giờ", "1 小时";
    PauseHours: "For {hours} Hours", "Trong {hours} giờ", "{hours} 小时";
    PauseUntilResumed: "Until I Resume", "Đến khi tôi tiếp tục", "直到手动继续";
    Resume: "Resume", "Tiếp tục", "继续";
    Reset: "Reset Breaks", "Đặt lại giờ nghỉ", "重置休息";
    MinutesShort: "{minutes} min", "{minutes} phút", "{minutes} 分钟";
    Postpone: "Postpone", "Hoãn", "推迟";
    Skip: "Skip", "Bỏ qua", "跳过";
    EndBreak: "End Break", "Kết thúc", "结束休息";
    ButtonsUnlockIn: "Buttons unlock in {time}", "Nút mở khóa sau {time}", "{time} 后可使用按钮";
}
