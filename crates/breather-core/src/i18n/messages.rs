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
    Ok: "OK", "OK", "好";
    Retry: "Try Again", "Thử lại", "重试";
    SettingsRestoredTitle: "Your settings were restored from the backup", "Đã khôi phục cài đặt từ bản sao lưu", "已从备份恢复设置";
    SettingsRestored: "The configuration file was missing or damaged.", "Tệp cấu hình bị thiếu hoặc hỏng.", "配置文件缺失或已损坏。";
    SettingsResetTitle: "Your settings could not be recovered", "Không khôi phục được cài đặt", "无法恢复设置";
    SettingsReset: "Neither the configuration file nor its backup could be used, so Breather starts with the default breaks.", "Không dùng được cả tệp cấu hình lẫn bản sao lưu, nên Breather khởi động với các giờ nghỉ mặc định.", "配置文件及其备份均无法使用，Breather 将使用默认休息启动。";
    DamagedFilesKept: "The damaged files were kept:\n{files}", "Các tệp hỏng được giữ lại:\n{files}", "损坏的文件已保留：\n{files}";
    SettingsUnreadableTitle: "Your settings cannot be read", "Không đọc được cài đặt", "无法读取设置";
    SettingsUnreadable: "Nothing was changed on disk.\n\n{error}", "Không có gì trên đĩa bị thay đổi.\n\n{error}", "磁盘上的内容未作任何更改。\n\n{error}";
    SettingsNotSavedTitle: "Your settings were not saved", "Cài đặt chưa được lưu", "设置未保存";
    SettingsNotSaved: "Recent changes may be lost when Breather quits.\n\n{error}", "Các thay đổi gần đây có thể mất khi thoát Breather.\n\n{error}", "退出 Breather 后，最近的更改可能会丢失。\n\n{error}";
    SettingsTitle: "Breather Settings", "Cài đặt Breather", "Breather 设置";
    General: "General", "Chung", "通用";
    BreakList: "Breaks", "Giờ nghỉ", "休息";
    AddBreak: "Add", "Thêm", "添加";
    Duplicate: "Duplicate", "Nhân bản", "复制";
    Delete: "Delete", "Xóa", "删除";
    Cancel: "Cancel", "Hủy", "取消";
    DeleteBreakTitle: "Delete “{name}”?", "Xóa “{name}”?", "删除“{name}”？";
    DeleteBreakDetail: "This cannot be undone.", "Không thể hoàn tác.", "此操作无法撤销。";
    Name: "Name", "Tên", "名称";
    Enabled: "Enabled", "Bật", "启用";
    BreakOff: "{name} (off)", "{name} (tắt)", "{name}（已停用）";
    Edit: "Edit", "Sửa", "编辑";
    Undo: "Undo", "Hoàn tác", "撤销";
    Redo: "Redo", "Làm lại", "重做";
    Cut: "Cut", "Cắt", "剪切";
    Copy: "Copy", "Sao chép", "拷贝";
    Paste: "Paste", "Dán", "粘贴";
    SelectAll: "Select All", "Chọn tất cả", "全选";
    CloseWindow: "Close Window", "Đóng cửa sổ", "关闭窗口";
    MoveUp: "Move Up", "Lên", "上移";
    MoveDown: "Move Down", "Xuống", "下移";
    Schedule: "Schedule", "Lịch", "日程";
    Duration: "Break length", "Thời lượng nghỉ", "休息时长";
    MinutesUnit: "min", "phút", "分";
    SecondsUnit: "s", "giây", "秒";
    Repeats: "Repeats", "Kiểu lịch", "重复方式";
    ScheduleEvery: "At a fixed interval", "Lặp đều", "固定间隔";
    ScheduleRandom: "At a random interval", "Ngẫu nhiên trong khoảng", "随机间隔";
    ScheduleOnce: "Once", "Một lần", "仅一次";
    ScheduleManual: "Only manually", "Thủ công", "仅手动";
    ScheduleHourly: "At set minutes of each hour", "Theo mốc phút trong giờ", "每小时的固定时刻";
    Interval: "Every", "Mỗi", "每隔";
    AtLeast: "At least", "Ít nhất", "最短";
    AtMost: "At most", "Nhiều nhất", "最长";
    CountFrom: "Count from", "Tính từ", "计时起点";
    FromBreakStart: "When the break starts", "Lúc bắt đầu nghỉ", "休息开始时";
    FromBreakEnd: "When the break ends", "Lúc kết thúc nghỉ", "休息结束时";
    DateAndTime: "Date and time", "Ngày giờ", "日期和时间";
    MinutesPastHour: "Minutes past the hour", "Các phút trong giờ", "每小时的第几分钟";
    ManualHint: "This break starts only from the menu.", "Giờ nghỉ này chỉ bắt đầu từ menu.", "此休息只能从菜单启动。";
    ActiveHoursHeading: "When it may start", "Khi nào được tự bắt đầu", "允许自动开始的时间";
    Days: "Days", "Các ngày", "星期";
    Monday: "Mon", "T2", "周一";
    Tuesday: "Tue", "T3", "周二";
    Wednesday: "Wed", "T4", "周三";
    Thursday: "Thu", "T5", "周四";
    Friday: "Fri", "T6", "周五";
    Saturday: "Sat", "T7", "周六";
    Sunday: "Sun", "CN", "周日";
    LimitHours: "Only between two times", "Chỉ trong một khung giờ", "仅限指定时段";
    From: "From", "Từ", "从";
    To: "To", "Đến", "到";
    AppearanceHeading: "Break screen", "Màn hình nghỉ", "休息画面";
    Cover: "Cover", "Phủ", "覆盖";
    AllScreens: "All screens", "Mọi màn hình", "所有屏幕";
    ActiveScreen: "Only the screen in use", "Chỉ màn hình đang dùng", "仅当前屏幕";
    BackgroundKind: "Background", "Nền", "背景";
    BackgroundColor: "Solid color", "Màu đơn sắc", "纯色";
    BackgroundBlur: "Blur", "Làm mờ", "模糊";
    Color: "Color", "Màu", "颜色";
    Opacity: "Background opacity", "Độ đậm của nền", "背景不透明度";
    FadeIn: "Fade in (seconds)", "Hiện dần (giây)", "淡入（秒）";
    FadeOut: "Fade out (seconds)", "Mờ dần (giây)", "淡出（秒）";
    ControlsHeading: "Buttons and limits", "Nút và giới hạn", "按钮与限制";
    ShowPostpone: "Show Postpone", "Hiện nút Hoãn", "显示“推迟”按钮";
    ShowSkip: "Show Skip", "Hiện nút Bỏ qua", "显示“跳过”按钮";
    AllowEndEarly: "Allow ending the break early", "Cho phép kết thúc sớm", "允许提前结束休息";
    PostponeFor: "Postpone by (min)", "Hoãn thêm (phút)", "推迟时长（分钟）";
    LockFor: "Lock buttons for (s)", "Khóa nút đầu giờ (giây)", "按钮锁定（秒）";
    PostponeLimit: "Postpones allowed", "Số lần được hoãn", "可推迟次数";
    SkipLimit: "Skips allowed", "Số lần được bỏ qua", "可跳过次数";
    PerBreak: "per break", "mỗi lượt", "每次休息";
    PerHour: "per hour", "mỗi giờ", "每小时";
    PerDay: "per day", "mỗi ngày", "每天";
    LimitHint: "Leave a field empty for no limit.", "Để trống nếu không giới hạn.", "留空表示不限制。";
    NaturalHeading: "Natural breaks", "Nghỉ tự nhiên", "自然休息";
    WhenIdle: "While you are away", "Khi bạn không thao tác", "离开电脑时";
    NaturalIgnore: "Keep counting down", "Bỏ qua, vẫn đếm", "忽略，继续计时";
    NaturalPause: "Stop the countdown", "Dừng đếm", "暂停计时";
    NaturalCountBack: "Count back up", "Đếm lùi lại", "倒回计时";
    NaturalReset: "Start over after a while", "Đếm lại từ đầu sau một lúc", "一段时间后重新计时";
    ResetAfterMinutes: "Start over after (min)", "Đếm lại sau (phút)", "重新计时前（分钟）";
    NaturalOnTime: "Always show on time", "Luôn hiện đúng giờ", "始终准时显示";
    NaturalSkipNext: "Skip the next one after a rest", "Bỏ lần kế tiếp nếu vừa nghỉ đủ lâu", "刚休息过则跳过下一次";
    RestedMinutes: "Long enough is (min)", "Nghỉ đủ (phút)", "休息满（分钟）";
    LaunchAtLogin: "Open at login", "Mở khi đăng nhập", "登录时打开";
    HideDockIcon: "Hide the Dock icon", "Ẩn biểu tượng trên Dock", "隐藏程序坞图标";
    LanguageChoice: "Language", "Ngôn ngữ", "语言";
    SystemLanguage: "System language", "Theo hệ thống", "跟随系统";
    LoginItemFailedTitle: "“Open at login” could not be changed", "Không đổi được “Mở khi đăng nhập”", "无法更改“登录时打开”";
    SoundMissing: "Sound not found: {name}", "Không tìm thấy âm thanh: {name}", "找不到声音：{name}";
    SoundRefused: "The sound could not be played: {name}", "Không phát được âm thanh: {name}", "无法播放声音：{name}";
    NoVolumeControl: "The sound output has no volume control", "Thiết bị âm thanh không chỉnh được âm lượng", "声音输出设备无法调节音量";
    VolumeFailed: "The volume could not be changed (error {code})", "Không đổi được âm lượng (lỗi {code})", "无法更改音量（错误 {code}）";
    NothingToSay: "There is no text to speak", "Chưa có câu để đọc", "没有可朗读的内容";
    NotInBundle: "Notifications work only when Breather runs from its app bundle", "Thông báo chỉ hoạt động khi Breather chạy từ gói ứng dụng", "仅当 Breather 从应用包运行时才能发送通知";
    NotificationFailed: "The notification was not shown: {error}", "Không hiện được thông báo: {error}", "未能显示通知：{error}";
    FileMissing: "File not found: {path}", "Không tìm thấy tệp: {path}", "找不到文件：{path}";
    NotExecutable: "This file cannot be run: {path}", "Không chạy được tệp này: {path}", "无法运行此文件：{path}";
    NoShortcut: "Enter the name of a shortcut", "Hãy nhập tên phím tắt trong Shortcuts", "请输入快捷指令名称";
    NotStarted: "It could not be started: {error}", "Không khởi chạy được: {error}", "无法启动：{error}";
    ProcessFailed: "It ended with an error (exit code {code})", "Kết thúc với lỗi (mã thoát {code})", "运行出错（退出码 {code}）";
    ProcessKilled: "It was stopped by signal {signal}", "Bị dừng bởi tín hiệu {signal}", "被信号 {signal} 终止";
    TimedOut: "Stopped after 60 seconds", "Đã dừng sau 60 giây", "60 秒后已停止";
    ActionsHeading: "Actions", "Hành động", "动作";
    AddAction: "Add an action…", "Thêm hành động…", "添加动作…";
    ActionSound: "Play a sound", "Phát âm thanh", "播放声音";
    ActionStopSound: "Stop or fade sounds", "Dừng hoặc giảm dần âm thanh", "停止或淡出声音";
    ActionSetVolume: "Set the volume", "Đặt âm lượng", "设置音量";
    ActionRestoreVolume: "Restore the volume", "Khôi phục âm lượng", "恢复音量";
    ActionSpeak: "Speak a sentence", "Đọc một câu", "朗读一句话";
    ActionNotify: "Show a notification", "Hiện thông báo", "显示通知";
    ActionFlash: "Flash the screen", "Nháy màn hình", "屏幕闪烁";
    ActionScript: "Run a script", "Chạy script", "运行脚本";
    ActionShortcut: "Run a shortcut", "Chạy phím tắt Shortcuts", "运行快捷指令";
    ActionWhen: "When", "Thời điểm", "时机";
    TimingBefore: "Before the start", "Trước khi bắt đầu", "开始之前";
    TimingStart: "At the start", "Lúc bắt đầu", "开始时";
    TimingEnd: "At the end", "Lúc kết thúc", "结束时";
    TimingPostponed: "When postponed", "Khi hoãn", "推迟时";
    TimingSkipped: "When skipped", "Khi bỏ qua", "跳过时";
    TryAction: "Try", "Chạy thử", "试运行";
    DefaultSpeech: "Time for {break}", "Đến giờ {break}", "{break}时间到了";
    VolumePercent: "Volume (%)", "Âm lượng (%)", "音量（%）";
    SpokenText: "Sentence", "Câu đọc", "朗读内容";
    BreakPlaceholder: "{break} stands for the name of the break.", "{break} được thay bằng tên giờ nghỉ.", "{break} 会替换为休息名称。";
    NotificationTitle: "Title", "Tiêu đề", "标题";
    NotificationBody: "Message", "Nội dung", "内容";
    ScriptFile: "Script", "Script", "脚本";
    ShortcutName: "Shortcut name", "Tên phím tắt", "快捷指令名称";
    RepeatSound: "Repeat until the break ends", "Lặp tới khi hết giờ nghỉ", "重复播放直到休息结束";
    SoundSource: "Sound from", "Nguồn âm thanh", "声音来源";
    SystemSound: "System sound", "Âm hệ thống", "系统声音";
    SoundFile: "Sound file", "Tệp âm thanh", "声音文件";
    ChooseFile: "Choose…", "Chọn tệp…", "选取…";
    ShortcutsHeading: "Keyboard shortcuts", "Phím tắt", "键盘快捷键";
    ShortcutStartNext: "Start next break", "Nghỉ lượt kế ngay", "开始下一个休息";
    ShortcutPause: "Pause or resume", "Tạm dừng/tiếp tục", "暂停或继续";
    RecordShortcut: "Record shortcut", "Đặt phím tắt", "设置快捷键";
    TypeShortcut: "Type a shortcut…", "Nhấn tổ hợp phím…", "请按下组合键…";
    ShortcutTaken: "{keys} is already in use", "{keys} đã được dùng", "{keys} 已被占用";
    ShortcutHint: "Esc cancels, Delete clears.", "Esc để hủy, Delete để xóa.", "按 Esc 取消，按 Delete 清除。";
    AppIsInFront: "{app} is in front", "{app} đang ở trước", "{app} 位于最前";
    AppIsRunning: "{app} is running", "{app} đang mở", "{app} 正在运行";
    AnAppIsFullScreen: "An app is full screen", "Có app đang toàn màn hình", "有应用处于全屏";
    ScreenSaverIsOn: "The screen saver is on", "Màn hình chờ đang chạy", "屏幕保护程序已启动";
    DuringCalendarEvent: "A calendar event", "Đang trong sự kiện lịch", "正在进行日历事件";
    ScriptMatches: "Script {name} succeeds", "Script {name} chạy thành công", "脚本 {name} 成功";
    HeldToSkip: "{condition}: will be skipped", "{condition}: sẽ bỏ qua", "{condition}：将跳过";
    HeldToPostpone: "{condition}: will be postponed", "{condition}: sẽ hoãn", "{condition}：将推迟";
    HeldAsRest: "{condition}: counts as a rest", "{condition}: tính là đang nghỉ", "{condition}：视为正在休息";
    CheckingRuleScript: "Checking a rule’s script…", "Đang hỏi script của rule…", "正在检查规则脚本…";
    CountingAsRest: "You are resting", "Đang nghỉ", "正在休息中";
    Rules: "Rules", "Quy tắc", "规则";
    RulesIntro: "When a break is due, the first rule from the top that holds decides.", "Khi đến giờ nghỉ, quy tắc đúng đầu tiên tính từ trên xuống sẽ quyết định.", "休息时间到时，由从上往下第一条成立的规则决定。";
    AddRule: "Add a rule…", "Thêm quy tắc…", "添加规则…";
    AnAppIsInFront: "An app is in front", "Một app đang ở trước", "某个应用位于最前";
    AnAppIsRunning: "An app is running", "Một app đang mở", "某个应用正在运行";
    RuleApp: "App", "App", "应用";
    ChooseRunningApp: "Choose a running app…", "Chọn app đang mở…", "选择运行中的应用…";
    ChooseAppFile: "Choose from a file…", "Chọn từ tệp…", "从文件选取…";
    AScriptSucceeds: "A script succeeds", "Script chạy thành công", "脚本运行成功";
    RuleThen: "Then", "Thì", "则";
    OutcomeSkip: "Skip the break", "Bỏ qua lượt nghỉ", "跳过本次休息";
    OutcomePostpone: "Postpone the break", "Hoãn lượt nghỉ", "推迟本次休息";
    OutcomeRest: "Count as a rest", "Coi như đang nghỉ", "视为正在休息";
    RulePostponeMinutes: "Postpone by (min)", "Hoãn (phút)", "推迟（分钟）";
    RuleBreaks: "Applies to", "Áp dụng cho", "适用于";
    AllBreaks: "Every break", "Mọi giờ nghỉ", "所有休息";
    ChosenBreaks: "Chosen breaks", "Giờ nghỉ được chọn", "所选休息";
    RestRuleNote: "A break that ignores natural rests is not affected.", "Giờ nghỉ bỏ qua nghỉ tự nhiên không bị ảnh hưởng.", "忽略自然休息的休息不受影响。";
    ScriptRuleNote: "The script runs only when a break is due and has 5 seconds. With “Count as a rest” it is asked again every minute.", "Script chỉ chạy khi đến giờ nghỉ và có 5 giây. Với “Coi như đang nghỉ”, script được hỏi lại mỗi phút.", "脚本仅在休息时间到时运行，限时 5 秒。选择“视为正在休息”时，每分钟再次运行。";
    Calendars: "Calendars", "Lịch", "日历";
    CalendarsNote: "With none checked, every calendar counts.", "Không đánh dấu lịch nào thì tính mọi lịch.", "未勾选任何日历时，所有日历都计入。";
    UnknownCalendar: "A calendar that is not there now", "Lịch hiện không còn", "当前不存在的日历";
    Keywords: "Keywords", "Từ khóa", "关键词";
    KeywordsNote: "Comma separated, looked for in the title, location, notes and URL. Empty matches every event. All-day, canceled and declined events are left out.", "Cách nhau bằng dấu phẩy, tìm trong tiêu đề, địa điểm, ghi chú và URL. Để trống thì khớp mọi sự kiện. Bỏ qua sự kiện cả ngày, đã hủy hoặc đã từ chối.", "用逗号分隔，在标题、地点、备注和网址中查找。留空则匹配所有事件。全天、已取消和已拒绝的事件不计入。";
    CalendarNotAsked: "Breather has not been allowed to read your calendars yet.", "Breather chưa được phép đọc lịch của bạn.", "Breather 尚未获准读取你的日历。";
    CalendarRefused: "Breather may not read your calendars. Allow full access in System Settings, under Privacy & Security, Calendars.", "Breather không được đọc lịch của bạn. Hãy cho phép truy cập đầy đủ trong Cài đặt hệ thống, mục Quyền riêng tư & Bảo mật, Lịch.", "Breather 无法读取你的日历。请在系统设置的“隐私与安全性”的“日历”中允许完全访问。";
    CalendarNotInBundle: "Calendars can be read only when Breather runs from its app bundle.", "Chỉ đọc được lịch khi Breather chạy từ gói ứng dụng.", "仅当 Breather 从应用包运行时才能读取日历。";
    AllowCalendarAccess: "Allow Access…", "Cho phép truy cập…", "允许访问…";
    OpenSystemSettings: "Open System Settings", "Mở Cài đặt hệ thống", "打开系统设置";
    ScheduleCalendar: "By calendar events", "Theo sự kiện lịch", "按日历事件";
    BreakComesDue: "Break is due", "Đến giờ nghỉ khi", "休息时间";
    WhenEventStarts: "When the event starts", "Sự kiện bắt đầu", "事件开始时";
    WhenEventEnds: "When the event ends", "Sự kiện kết thúc", "事件结束时";
    WhenDue: "When due", "Khi đến giờ", "到时间后";
    StartRightAway: "Start right away", "Bắt đầu ngay", "立即开始";
    StartWhenIdle: "Wait until you pause", "Chờ khi bạn ngừng tay", "等你停下手";
    StartWhenIdleNote: "Starts after 15 seconds without input, and after 60 seconds at the latest.", "Bắt đầu sau 15 giây không thao tác, chậm nhất là sau 60 giây.", "无操作 15 秒后开始，最迟 60 秒后开始。";
    WaitingForIdle: "Waiting for you to pause: at most {time}", "Đang chờ bạn ngừng tay: tối đa {time}", "等你停下手：最多 {time}";
}
