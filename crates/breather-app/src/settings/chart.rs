//! The counts of the last 7 or 30 days as bars.

use std::cell::{OnceCell, RefCell};
use std::time::Duration;

use breather_core::activity::Record;
use breather_core::activity::app_time::Spent;
use breather_core::activity::stats::{DayStats, Stats, top_apps};
use breather_core::i18n::{Key, Language, clock as length};
use jiff::civil::Date;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSBox, NSBoxType, NSColor, NSControl, NSFont,
    NSLineBreakMode, NSPopUpButton, NSStackView, NSTextAlignment, NSTextField, NSTitlePosition,
    NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::form::{column, fix_width};
use crate::system::clock;

/// The lengths of time to choose from, in days.
const SPANS: [(u16, Key); 2] = [(7, Key::LastSevenDays), (30, Key::LastThirtyDays)];
const CHART_WIDTH: f64 = 480.0;
const BAR_HEIGHT: f64 = 120.0;
const GAP: f64 = 2.0;
/// The size of the dates under the chart.
const SMALL_TEXT: f64 = 11.0;
const AXIS_LABEL_WIDTH: f64 = 40.0;
const AXIS_HEIGHT: f64 = 14.0;
/// How many columns share one date when there are more than a week of them.
const DAYS_PER_DATE: usize = 5;
/// How many apps are listed.
const TOP_APPS: usize = 5;
const APP_NAME_WIDTH: f64 = 160.0;
const APP_BAR_WIDTH: f64 = 220.0;
const APP_BAR_HEIGHT: f64 = 10.0;

/// One of the bars stacked for a day.
struct Part {
    count: fn(&DayStats) -> u32,
    name: Key,
    color: fn() -> Retained<NSColor>,
}

/// From the bottom up.
const PARTS: [Part; 3] = [
    Part {
        count: |day| day.completed,
        name: Key::OutcomeCompleted,
        color: NSColor::systemGreenColor,
    },
    Part {
        count: |day| day.postponed,
        name: Key::OutcomePostponed,
        color: NSColor::systemOrangeColor,
    },
    Part {
        count: |day| day.skipped,
        name: Key::OutcomeSkipped,
        color: NSColor::systemRedColor,
    },
];

/// What VoiceOver reads for the column of a day.
fn day_label(day: &DayStats, language: Language) -> String {
    language.format(
        Key::DayCounts,
        &[
            ("day", &day.day.to_string()),
            ("completed", &day.completed.to_string()),
            ("postponed", &day.postponed.to_string()),
            ("skipped", &day.skipped.to_string()),
        ],
    )
}

/// The day and month, in the order the language writes them.
fn short_date(day: Date, language: Language) -> String {
    language.format(
        Key::ShortDate,
        &[
            ("day", &day.day().to_string()),
            ("month", &day.month().to_string()),
        ],
    )
}

/// The width of the column of one of `days` days.
fn column_width(days: usize) -> f64 {
    let days = days.max(1) as f64;
    ((CHART_WIDTH - GAP * (days - 1.0)) / days).floor()
}

/// Which of `days` columns are dated, and where each date starts: every one in
/// a week, else some evenly spaced that end with today.
fn axis_marks(days: usize) -> Vec<(usize, f64)> {
    let step = if days > 7 { DAYS_PER_DATE } else { 1 };
    let width = column_width(days);
    (0..days)
        .filter(|place| (days - 1 - place).is_multiple_of(step))
        .map(|place| {
            let center = place as f64 * (width + GAP) + width / 2.0;
            let start = center - AXIS_LABEL_WIDTH / 2.0;
            (place, start.clamp(0.0, CHART_WIDTH - AXIS_LABEL_WIDTH))
        })
        .collect()
}

fn rate_text(stats: &Stats, language: Language) -> String {
    let rate = stats
        .completion_rate()
        .map_or_else(|| "-".to_owned(), |rate| format!("{rate}%"));
    language.format(Key::CompletionRate, &[("rate", &rate)])
}

/// The height of a bar of `count` where `most` fills the chart.
fn height(count: u32, most: u32) -> f64 {
    BAR_HEIGHT * f64::from(count) / f64::from(most.max(1))
}

/// The counts of the breaks and the apps used longest, over one length of
/// time.
type SpanStats = (Stats, Vec<(String, u64)>);

pub struct Ivars {
    language: Language,
    /// One for each of `SPANS`.
    stats: RefCell<Vec<SpanStats>>,
    span: OnceCell<Retained<NSPopUpButton>>,
    /// Holds what is built from the chosen stats.
    body: OnceCell<Retained<NSStackView>>,
    view: OnceCell<Retained<NSStackView>>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `Chart` does not
    // implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct Chart;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for Chart {}

    impl Chart {
        #[unsafe(method(spanChanged:))]
        fn span_changed(&self, _sender: Option<&NSControl>) {
            self.draw();
        }
    }
);

impl Chart {
    pub fn new(language: Language, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            language,
            stats: RefCell::default(),
            span: OnceCell::new(),
            body: OnceCell::new(),
            view: OnceCell::new(),
        });
        // SAFETY: `init` of `NSObject` takes no arguments and returns `Self`.
        let chart: Retained<Self> = unsafe { msg_send![super(this), init] };
        chart.build(mtm);
        chart
    }

    pub fn view(&self) -> &NSView {
        self.ivars().view.get_or_init(|| column(self.mtm()))
    }

    pub fn show(&self, records: &[Record], apps: &[Spent]) {
        let today: Date = clock::now().date();
        let stats = SPANS.map(|(days, _)| {
            let top = top_apps(apps, today, days, TOP_APPS);
            (Stats::new(records, today, days), top)
        });
        self.ivars().stats.replace(stats.into());
        self.draw();
    }

    fn build(&self, mtm: MainThreadMarker) {
        let ivars = self.ivars();
        let popup =
            NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
        for (_, title) in SPANS {
            popup.addItemWithTitle(&NSString::from_str(ivars.language.text(title)));
        }
        let label = ivars.language.text(Key::StatisticsSpan);
        popup.setAccessibilityLabel(Some(&NSString::from_str(label)));
        let target: &AnyObject = self;
        // SAFETY: the action takes the sender, and the page keeps the chart as
        // long as its controls.
        unsafe {
            popup.setTarget(Some(target));
            popup.setAction(Some(sel!(spanChanged:)));
        }
        let body = column(mtm);
        let view = ivars.view.get_or_init(|| column(mtm));
        view.addArrangedSubview(&popup);
        view.addArrangedSubview(&body);
        // Each is set here only.
        let _ = ivars.span.set(popup);
        let _ = ivars.body.set(body);
    }

    fn draw(&self) {
        let ivars = self.ivars();
        let (Some(popup), Some(body)) = (ivars.span.get(), ivars.body.get()) else {
            return;
        };
        let stats = ivars.stats.borrow();
        let chosen = usize::try_from(popup.indexOfSelectedItem()).unwrap_or(0);
        let Some((stats, apps)) = stats.get(chosen) else {
            return;
        };
        for old in body.arrangedSubviews() {
            old.removeFromSuperview();
        }
        let (mtm, language) = (self.mtm(), ivars.language);
        let text = |value: &str| NSTextField::labelWithString(&NSString::from_str(value), mtm);
        body.addArrangedSubview(&text(&rate_text(stats, language)));
        body.addArrangedSubview(&legend(language, mtm));
        body.addArrangedSubview(&bars(stats, language, mtm));
        body.addArrangedSubview(&axis(stats, language, mtm));
        let ends = stats.days.first().zip(stats.days.last());
        if let Some((first, last)) = ends {
            let small = text(&format!("{} – {}", first.day, last.day));
            small.setFont(Some(&NSFont::systemFontOfSize(SMALL_TEXT)));
            body.addArrangedSubview(&small);
        }
        if !apps.is_empty() {
            body.addArrangedSubview(&text(language.text(Key::TopApps)));
            let longest = apps.first().map_or(1, |(_, secs)| *secs);
            for (name, secs) in apps {
                body.addArrangedSubview(&app_row(name, *secs, longest, mtm));
            }
        }
    }
}

/// Names the colors, as text, which does not rest on the color alone.
fn legend(language: Language, mtm: MainThreadMarker) -> Retained<NSStackView> {
    let row = NSStackView::new(mtm);
    row.setSpacing(12.0);
    for (place, part) in PARTS.iter().enumerate() {
        // The order of the names is that of the bars from the bottom up.
        let name = format!("{}. {}", place + 1, language.text(part.name));
        let label = NSTextField::labelWithString(&NSString::from_str(&name), mtm);
        label.setTextColor(Some(&(part.color)()));
        row.addArrangedSubview(&label);
    }
    row
}

fn bars(stats: &Stats, language: Language, mtm: MainThreadMarker) -> Retained<NSStackView> {
    let row = NSStackView::new(mtm);
    row.setSpacing(GAP);
    let width = column_width(stats.days.len());
    let most = stats
        .days
        .iter()
        .map(|day| PARTS.iter().map(|part| (part.count)(day)).sum())
        .max()
        .unwrap_or(0);
    for day in &stats.days {
        row.addArrangedSubview(&day_column(day, width, most, language, mtm));
    }
    row
}

/// The dates under the columns. VoiceOver reads the day with each column.
fn axis(stats: &Stats, language: Language, mtm: MainThreadMarker) -> Retained<NSView> {
    let size = NSSize::new(CHART_WIDTH, AXIS_HEIGHT);
    let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, size));
    fix_width(&view, CHART_WIDTH);
    view.heightAnchor()
        .constraintEqualToConstant(AXIS_HEIGHT)
        .setActive(true);
    for (place, start) in axis_marks(stats.days.len()) {
        let date = short_date(stats.days[place].day, language);
        let label = NSTextField::labelWithString(&NSString::from_str(&date), mtm);
        label.setFont(Some(&NSFont::systemFontOfSize(SMALL_TEXT)));
        label.setAlignment(NSTextAlignment::Center);
        label.setFrame(NSRect::new(
            NSPoint::new(start, 0.0),
            NSSize::new(AXIS_LABEL_WIDTH, AXIS_HEIGHT),
        ));
        label.setAccessibilityElement(false);
        view.addSubview(&label);
    }
    view
}

/// One element for VoiceOver, which reads the day and its counts.
fn day_column(
    day: &DayStats,
    width: f64,
    most: u32,
    language: Language,
    mtm: MainThreadMarker,
) -> Retained<NSView> {
    let size = NSSize::new(width, BAR_HEIGHT);
    let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, size));
    view.widthAnchor()
        .constraintEqualToConstant(width)
        .setActive(true);
    view.heightAnchor()
        .constraintEqualToConstant(BAR_HEIGHT)
        .setActive(true);
    let mut bottom = 0.0;
    for part in &PARTS {
        let tall = height((part.count)(day), most);
        if tall > 0.0 {
            let bar = NSBox::new(mtm);
            bar.setBoxType(NSBoxType::Custom);
            bar.setTitlePosition(NSTitlePosition::NoTitle);
            bar.setBorderWidth(0.0);
            bar.setFillColor(&(part.color)());
            bar.setFrame(NSRect::new(
                NSPoint::new(0.0, bottom),
                NSSize::new(width, tall),
            ));
            bar.setAccessibilityElement(false);
            view.addSubview(&bar);
            bottom += tall;
        }
    }
    let label = NSString::from_str(&day_label(day, language));
    view.setAccessibilityElement(true);
    // SAFETY: the role is a constant that AppKit initialises before any code
    // of the process runs.
    view.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
    view.setAccessibilityLabel(Some(&label));
    view.setToolTip(Some(&label));
    view
}

/// The name of an app, a bar and its time. VoiceOver reads the two texts.
fn app_row(name: &str, secs: u64, longest: u64, mtm: MainThreadMarker) -> Retained<NSStackView> {
    let text = |value: &str| NSTextField::labelWithString(&NSString::from_str(value), mtm);
    let label = text(name);
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    fix_width(&label, APP_NAME_WIDTH);
    let bar = NSBox::new(mtm);
    bar.setBoxType(NSBoxType::Custom);
    bar.setTitlePosition(NSTitlePosition::NoTitle);
    bar.setBorderWidth(0.0);
    bar.setFillColor(&NSColor::systemBlueColor());
    bar.setAccessibilityElement(false);
    let share = secs as f64 / longest.max(1) as f64;
    fix_width(&bar, (APP_BAR_WIDTH * share).max(2.0));
    bar.heightAnchor()
        .constraintEqualToConstant(APP_BAR_HEIGHT)
        .setActive(true);
    let row = NSStackView::new(mtm);
    row.addArrangedSubview(&label);
    row.addArrangedSubview(&bar);
    row.addArrangedSubview(&text(&length(Duration::from_secs(secs))));
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::group::NARROWEST_ROW;
    use objc2::ClassType;

    #[test]
    fn the_chart_and_the_apps_fit_the_narrowest_window() {
        const { assert!(CHART_WIDTH <= NARROWEST_ROW) };
        // The rest of an app's row is for its time.
        const { assert!(APP_NAME_WIDTH + APP_BAR_WIDTH + 80.0 <= NARROWEST_ROW) };
    }

    #[test]
    fn the_class_registers() {
        let _ = Chart::class();
    }

    #[test]
    fn a_column_reads_its_day_and_counts() {
        let day = DayStats {
            day: "2027-01-04".parse().unwrap(),
            completed: 3,
            postponed: 1,
            skipped: 2,
            ended_early: 4,
        };

        assert_eq!(
            day_label(&day, Language::English),
            "2027-01-04: 3 completed, 1 postponed, 2 skipped"
        );
        assert_eq!(height(3, 6), BAR_HEIGHT / 2.0);
        assert_eq!(height(0, 0), 0.0);
    }

    #[test]
    fn a_short_date_follows_the_language() {
        let day: Date = "2027-01-04".parse().unwrap();

        let dates = Language::ALL.map(|language| short_date(day, language));

        assert_eq!(dates, ["1/4", "4/1", "1/4"]);
    }

    #[test]
    fn dates_are_spaced_so_that_they_do_not_overlap() {
        let places =
            |days| -> Vec<usize> { axis_marks(days).iter().map(|&(place, _)| place).collect() };
        assert_eq!(places(7), [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(places(30), [4, 9, 14, 19, 24, 29]);

        for days in [7, 30] {
            let starts: Vec<_> = axis_marks(days).iter().map(|&(_, x)| x).collect();
            assert!(starts[0] >= 0.0);
            assert!(starts[starts.len() - 1] + AXIS_LABEL_WIDTH <= CHART_WIDTH);
            for pair in starts.windows(2) {
                assert!(pair[1] - pair[0] >= AXIS_LABEL_WIDTH, "{starts:?}");
            }
        }
    }

    #[test]
    fn the_rate_is_a_dash_with_nothing_to_rate() {
        let none = Stats::default();

        assert_eq!(rate_text(&none, Language::English), "Completion rate: -");
    }
}
