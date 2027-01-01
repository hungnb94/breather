use std::rc::Weak;

use breather_core::config::{
    Anchor, BreakConfig, CalendarFilter, Config, EventEdge, Minute, Schedule, Span,
};
use breather_core::i18n::Key;
use jiff::civil;
use objc2_app_kit::NSDatePickerElementFlags;

use super::calendar_filter::{self, Owner};
use super::form::{Form, civil_from_seconds, edit_break, seconds_from_civil};
use crate::runtime::Runtime;
use crate::system::clock;

const KINDS: [Key; 6] = [
    Key::ScheduleEvery,
    Key::ScheduleRandom,
    Key::ScheduleOnce,
    Key::ScheduleManual,
    Key::ScheduleHourly,
    Key::ScheduleCalendar,
];
const EDGES: [EventEdge; 2] = [EventEdge::Start, EventEdge::End];
const ANCHORS: [Anchor; 2] = [Anchor::BreakStart, Anchor::BreakEnd];

/// The position of the schedule's kind in `KINDS`.
fn kind_of(schedule: &Schedule) -> usize {
    match schedule {
        Schedule::Every { .. } => 0,
        Schedule::Random { .. } => 1,
        Schedule::Once { .. } => 2,
        Schedule::Manual => 3,
        Schedule::Hourly { .. } => 4,
        Schedule::Calendar { .. } => 5,
    }
}

/// `current` turned into another kind, keeping what the two have in common.
/// `soon` is the moment a new one-time break is set to.
fn switched(current: &Schedule, kind: usize, soon: civil::DateTime) -> Schedule {
    if kind == kind_of(current) {
        return current.clone();
    }
    let (interval, from) = match *current {
        Schedule::Every { interval, from } => (interval, from),
        Schedule::Random { max, from, .. } => (max, from),
        _ => (Span::from_minutes(60), Anchor::BreakEnd),
    };
    match kind {
        0 => Schedule::Every { interval, from },
        1 => Schedule::Random {
            min: interval,
            max: interval,
            from,
        },
        2 => Schedule::Once { at: soon },
        4 => Schedule::Hourly {
            minutes: vec![Minute::default()],
        },
        5 => Schedule::Calendar {
            filter: CalendarFilter::default(),
            at: EventEdge::Start,
        },
        _ => Schedule::Manual,
    }
}

/// One hour after `at`, in whole minutes as the date picker shows it.
fn an_hour_after(at: civil::DateTime) -> civil::DateTime {
    let later = at.saturating_add(jiff::Span::new().hours(1));
    civil::datetime(
        later.year(),
        later.month(),
        later.day(),
        later.hour(),
        later.minute(),
        0,
        0,
    )
}

/// A list such as `0, 30`, sorted and without repeats.
fn parse_minutes(text: &str) -> Option<Vec<Minute>> {
    let mut minutes = text
        .split([',', '，', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| Minute::try_from(part.parse::<u8>().ok()?).ok())
        .collect::<Option<Vec<_>>>()?;
    minutes.sort_unstable();
    minutes.dedup();
    (!minutes.is_empty()).then_some(minutes)
}

fn format_minutes(minutes: &[Minute]) -> String {
    let minutes: Vec<String> = minutes.iter().map(|m| m.get().to_string()).collect();
    minutes.join(", ")
}

fn set_schedule(config: &mut Config, entry: &BreakConfig, schedule: Schedule) {
    edit_break(config, entry.id, |entry| entry.schedule = schedule);
}

pub fn section(form: &mut Form<'_>, config: &Config, entry: &BreakConfig, runtime: &Weak<Runtime>) {
    let id = entry.id;
    form.heading(Key::Schedule);
    form.span(
        Key::Duration,
        config,
        move |config| config.break_by_id(id).map(|entry| entry.duration),
        move |span, config| {
            edit_break(config, id, |entry| entry.duration = span);
        },
    );

    let zone = clock::now().time_zone().clone();
    let titles = KINDS.map(|key| form.text_of(key));
    form.popup(
        Key::Repeats,
        &titles,
        kind_of(&entry.schedule),
        move |kind, config| {
            edit_break(config, id, |entry| {
                // Taken when chosen: the page may have been open for hours.
                let soon = an_hour_after(clock::now().datetime());
                entry.schedule = switched(&entry.schedule, kind, soon);
            });
        },
    );

    match &entry.schedule {
        Schedule::Every { from, .. } => {
            interval_field(form, config, entry, Key::Interval, Bound::Interval);
            anchor_popup(form, entry, *from);
        }
        Schedule::Random { from, .. } => {
            interval_field(form, config, entry, Key::AtLeast, Bound::Min);
            interval_field(form, config, entry, Key::AtMost, Bound::Max);
            anchor_popup(form, entry, *from);
        }
        Schedule::Once { at } => {
            let entry = entry.clone();
            let shown = seconds_from_civil(*at, &zone);
            form.date(
                Key::DateAndTime,
                NSDatePickerElementFlags::YearMonthDay | NSDatePickerElementFlags::HourMinute,
                shown,
                move |seconds, config| {
                    if let Some(at) = civil_from_seconds(seconds, &zone) {
                        set_schedule(config, &entry, Schedule::Once { at });
                    }
                },
            );
        }
        Schedule::Hourly { .. } => {
            let label = form.text_of(Key::MinutesPastHour);
            let owner = entry.clone();
            let field = form.number(
                label,
                160.0,
                move |config| match &config.break_by_id(id)?.schedule {
                    Schedule::Hourly { minutes } => Some(format_minutes(minutes)),
                    _ => None,
                },
                config,
                move |text, config| {
                    if let Some(minutes) = parse_minutes(text) {
                        set_schedule(config, &owner, Schedule::Hourly { minutes });
                    }
                },
            );
            form.row(label, &[&field]);
        }
        Schedule::Manual => form.note(Key::ManualHint),
        Schedule::Calendar { at, .. } => {
            edge_popup(form, entry, *at);
            let name = form.text_of(Key::Schedule);
            calendar_filter::rows(form, config, Owner::Break(id), name, runtime);
        }
    }
    // The first break has none above it.
    if config.breaks.first().is_some_and(|first| first.id != id) {
        upper_rows(form, config, entry);
    }
}

/// An empty text turns the choice off. `None` when it is not a number.
fn parse_within(text: &str) -> Option<Option<u32>> {
    let text = text.trim();
    if text.is_empty() {
        Some(None)
    } else {
        text.parse().ok().map(Some)
    }
}

/// How the break goes by the breaks above it.
fn upper_rows(form: &mut Form<'_>, config: &Config, entry: &BreakConfig) {
    let id = entry.id;
    let label = form.text_of(Key::SkipBeforeUpper);
    let field = form.number(
        label,
        60.0,
        move |config| {
            let within = config.break_by_id(id)?.skip_before_upper;
            Some(within.map_or_else(String::new, |minutes| minutes.to_string()))
        },
        config,
        move |text, config| {
            if let Some(within) = parse_within(text) {
                edit_break(config, id, |entry| entry.skip_before_upper = within);
            }
        },
    );
    form.row(label, &[&field]);
    form.wrapping_note(Key::SkipBeforeUpperNote);
    if matches!(
        entry.schedule,
        Schedule::Every { .. } | Schedule::Random { .. }
    ) {
        let label = form.text_of(Key::RestartAfterUpper);
        form.checkbox(label, entry.restart_after_upper, move |on, config| {
            edit_break(config, id, |entry| entry.restart_after_upper = on);
        });
    }
}

#[derive(Debug, Clone, Copy)]
enum Bound {
    Interval,
    Min,
    Max,
}

fn bound_of(schedule: &Schedule, bound: Bound) -> Option<Span> {
    match (schedule, bound) {
        (Schedule::Every { interval, .. }, Bound::Interval) => Some(*interval),
        (Schedule::Random { min, .. }, Bound::Min) => Some(*min),
        (Schedule::Random { max, .. }, Bound::Max) => Some(*max),
        _ => None,
    }
}

fn set_bound(schedule: &mut Schedule, bound: Bound, span: Span) {
    match (schedule, bound) {
        (Schedule::Every { interval, .. }, Bound::Interval) => *interval = span,
        // One end of a range drags the other along, so that it stays a range.
        (Schedule::Random { min, max, .. }, Bound::Min) => {
            *min = span;
            *max = span.max(*max);
        }
        (Schedule::Random { min, max, .. }, Bound::Max) => {
            *max = span;
            *min = span.min(*min);
        }
        _ => {}
    }
}

fn interval_field(
    form: &mut Form<'_>,
    config: &Config,
    entry: &BreakConfig,
    label: Key,
    bound: Bound,
) {
    let id = entry.id;
    form.span(
        label,
        config,
        move |config| bound_of(&config.break_by_id(id)?.schedule, bound),
        move |span, config| {
            edit_break(config, id, |entry| {
                set_bound(&mut entry.schedule, bound, span);
            });
        },
    );
}

fn anchor_popup(form: &mut Form<'_>, entry: &BreakConfig, from: Anchor) {
    let id = entry.id;
    let titles = [
        form.text_of(Key::FromBreakStart),
        form.text_of(Key::FromBreakEnd),
    ];
    let selected = usize::from(from == Anchor::BreakEnd);
    form.popup(Key::CountFrom, &titles, selected, move |index, config| {
        let Some(chosen) = ANCHORS.get(index) else {
            return;
        };
        edit_break(config, id, |entry| {
            if let Schedule::Every { from, .. } | Schedule::Random { from, .. } =
                &mut entry.schedule
            {
                *from = *chosen;
            }
        });
    });
}

fn edge_popup(form: &mut Form<'_>, entry: &BreakConfig, at: EventEdge) {
    let id = entry.id;
    let titles = [
        form.text_of(Key::WhenEventStarts),
        form.text_of(Key::WhenEventEnds),
    ];
    let selected = usize::from(at == EventEdge::End);
    form.popup(
        Key::BreakComesDue,
        &titles,
        selected,
        move |index, config| {
            let Some(chosen) = EDGES.get(index) else {
                return;
            };
            edit_break(config, id, |entry| {
                if let Schedule::Calendar { at, .. } = &mut entry.schedule {
                    *at = *chosen;
                }
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn soon() -> civil::DateTime {
        civil::date(2027, 1, 4).at(10, 0, 0, 0)
    }

    #[test]
    fn switching_the_kind_keeps_the_interval_and_the_anchor() {
        let every = Schedule::Every {
            interval: Span::from_minutes(25),
            from: Anchor::BreakStart,
        };

        let random = switched(&every, 1, soon());

        assert_eq!(
            random,
            Schedule::Random {
                min: Span::from_minutes(25),
                max: Span::from_minutes(25),
                from: Anchor::BreakStart,
            }
        );
        assert_eq!(switched(&random, 0, soon()), every);
        assert_eq!(switched(&every, 2, soon()), Schedule::Once { at: soon() });
        for (kind, _) in KINDS.iter().enumerate() {
            assert_eq!(kind_of(&switched(&every, kind, soon())), kind);
        }
    }

    #[test]
    fn an_hour_ahead_crosses_midnight_and_drops_the_seconds() {
        let late = civil::date(2027, 1, 4).at(23, 30, 59, 7);

        assert_eq!(an_hour_after(late), civil::date(2027, 1, 5).at(0, 30, 0, 0));
    }

    #[test]
    fn one_end_of_a_random_range_drags_the_other() {
        let minutes = Span::from_minutes;
        let mut schedule = Schedule::Random {
            min: minutes(10),
            max: minutes(20),
            from: Anchor::BreakEnd,
        };
        let range = |schedule: &Schedule| {
            (
                bound_of(schedule, Bound::Min),
                bound_of(schedule, Bound::Max),
            )
        };

        set_bound(&mut schedule, Bound::Min, minutes(30));
        assert_eq!(range(&schedule), (Some(minutes(30)), Some(minutes(30))));

        set_bound(&mut schedule, Bound::Max, minutes(5));
        assert_eq!(range(&schedule), (Some(minutes(5)), Some(minutes(5))));

        set_bound(&mut schedule, Bound::Max, minutes(8));
        assert_eq!(range(&schedule), (Some(minutes(5)), Some(minutes(8))));
    }

    #[test]
    fn an_empty_time_before_an_upper_break_turns_the_choice_off() {
        assert_eq!(parse_within(" "), Some(None));
        assert_eq!(parse_within(" 5 "), Some(Some(5)));
        assert_eq!(parse_within("x"), None);
    }

    #[test]
    fn a_minute_list_is_read_sorted_or_not_at_all() {
        let shown = |text| parse_minutes(text).map(|minutes| format_minutes(&minutes));

        assert_eq!(shown("30, 0,30").as_deref(), Some("0, 30"));
        assert_eq!(shown("15，45, ").as_deref(), Some("15, 45"));
        assert_eq!(shown("60"), None);
        assert_eq!(shown("a"), None);
        assert_eq!(shown(" , "), None);
    }
}
