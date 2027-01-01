mod active_hours;

use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use crate::conditions::CalendarEvent;
use crate::config::{CalendarFilter, EventEdge, Minute, Schedule, Span};

pub use active_hours::{ActiveHours, TimeRange};

/// splitmix64; the seed is injected so that random schedules can be replayed.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    /// A number below `count`, and 0 when there is none to choose from.
    pub(crate) fn below(&mut self, count: u64) -> u64 {
        self.next_u64().checked_rem(count).unwrap_or(0)
    }

    fn between(&mut self, min: Span, max: Span) -> Span {
        let choices = u64::from(max.as_secs().saturating_sub(min.as_secs())) + 1;
        let offset = u32::try_from(self.below(choices)).unwrap_or(0);
        Span::from_secs(min.as_secs().saturating_add(offset))
    }
}

/// The first time the schedule is due when it counts from `from`. The caller
/// passes the break's start or end as the schedule's anchor asks. `events`
/// are those known of the calendars.
pub fn next_due(
    schedule: &Schedule,
    from: &ZonedDateTime,
    rng: &mut Rng,
    events: &[CalendarEvent],
) -> Option<Timestamp> {
    match schedule {
        Schedule::Every { interval, .. } => from.timestamp().checked_add(interval.duration()).ok(),
        Schedule::Random { min, max, .. } => from
            .timestamp()
            .checked_add(rng.between(*min, *max).duration())
            .ok(),
        Schedule::Once { at } => from
            .time_zone()
            .to_timestamp(*at)
            .ok()
            .filter(|at| *at > from.timestamp()),
        Schedule::Manual => None,
        Schedule::Hourly { minutes } => next_minute_mark(minutes, from),
        Schedule::Calendar { filter, at } => {
            event_marks(events, filter, *at, from.timestamp()).min()
        }
    }
}

/// The starts or ends after `from` of the events that match.
fn event_marks<'a>(
    events: &'a [CalendarEvent],
    filter: &'a CalendarFilter,
    edge: EventEdge,
    from: Timestamp,
) -> impl Iterator<Item = Timestamp> + 'a {
    events
        .iter()
        .filter(move |event| filter.matches(event))
        .map(move |event| match edge {
            EventEdge::Start => event.start,
            EventEdge::End => event.end,
        })
        .filter(move |&mark| mark > from)
}

/// Like `next_due`, but never outside `hours`. A repeating break that would
/// fall outside counts again from the next opening; a single one is dropped.
pub fn next_due_within(
    schedule: &Schedule,
    hours: &ActiveHours,
    from: &ZonedDateTime,
    rng: &mut Rng,
    events: &[CalendarEvent],
) -> Option<Timestamp> {
    let local = |at: Timestamp| at.to_zoned_datetime(from.time_zone().clone());
    if let Schedule::Calendar { filter, at } = schedule {
        // A mark outside the hours is passed over for the next one.
        return event_marks(events, filter, *at, from.timestamp())
            .filter(|&mark| hours.contains(&local(mark)))
            .min();
    }
    let mut due = next_due(schedule, from, rng, events)?;
    if hours.contains(&local(due)) {
        return Some(due);
    }
    match schedule {
        Schedule::Every { .. } | Schedule::Random { .. } => {
            let open = hours.next_open(&local(due))?;
            let counted = next_due(schedule, &local(open), rng, events)?;
            Some(if hours.contains(&local(counted)) {
                counted
            } else {
                open
            })
        }
        Schedule::Hourly { .. } => {
            // Each step reaches a later window; a month of them without a mark
            // means the hours and the minutes never meet.
            for _ in 0..32 {
                let open = hours.next_open(&local(due))?;
                let just_before = open.checked_sub(SignedDuration::from_secs(1)).ok()?;
                due = next_due(schedule, &local(just_before), rng, events)?;
                if hours.contains(&local(due)) {
                    return Some(due);
                }
            }
            None
        }
        Schedule::Once { .. } | Schedule::Manual | Schedule::Calendar { .. } => None,
    }
}

fn next_minute_mark(minutes: &[Minute], from: &ZonedDateTime) -> Option<Timestamp> {
    let now = from.timestamp();
    let into_hour = SignedDuration::new(
        i64::from(from.minute()) * 60 + i64::from(from.second()),
        from.subsec_nanosecond(),
    );
    let hour_start = now.checked_sub(into_hour).ok()?;
    // Stepping in absolute hours keeps the local minute across clock changes.
    (0..3_i64)
        .flat_map(|hour| {
            minutes
                .iter()
                .map(move |minute| hour * 3600 + i64::from(minute.get()) * 60)
        })
        .filter_map(|offset| {
            hour_start
                .checked_add(SignedDuration::from_secs(offset))
                .ok()
        })
        .filter(|mark| *mark > now)
        .min()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Anchor;

    fn at(text: &str) -> ZonedDateTime {
        text.parse().unwrap()
    }

    fn due(schedule: &Schedule, from: &str) -> Option<String> {
        let from = at(from);
        next_due(schedule, &from, &mut Rng::new(1), &[]).map(|due| {
            due.to_zoned_datetime(from.time_zone().clone())
                .datetime()
                .to_string()
        })
    }

    fn hourly(minutes: &[u8]) -> Schedule {
        Schedule::Hourly {
            minutes: minutes
                .iter()
                .map(|&m| Minute::try_from(m).unwrap())
                .collect(),
        }
    }

    const NOW: &str = "2027-01-04T09:10:30[UTC]";

    #[test]
    fn every_counts_from_the_given_moment_for_both_anchors() {
        for from in [Anchor::BreakStart, Anchor::BreakEnd] {
            let schedule = Schedule::Every {
                interval: Span::from_minutes(60),
                from,
            };
            assert_eq!(due(&schedule, NOW).unwrap(), "2027-01-04T10:10:30");
        }
    }

    #[test]
    fn random_stays_within_its_bounds_and_repeats_with_the_seed() {
        let schedule = Schedule::Random {
            min: Span::from_minutes(20),
            max: Span::from_minutes(40),
            from: Anchor::BreakEnd,
        };
        let from = at(NOW);
        let sample = |seed| {
            let mut rng = Rng::new(seed);
            (0..200)
                .map(|_| {
                    let due = next_due(&schedule, &from, &mut rng, &[]).unwrap();
                    due.duration_since(from.timestamp()).as_secs()
                })
                .collect::<Vec<_>>()
        };

        let spans = sample(5);
        assert!(spans.iter().all(|secs| (1200..=2400).contains(secs)));
        assert!(spans.iter().any(|secs| *secs != spans[0]));
        assert_eq!(spans, sample(5));
    }

    #[test]
    fn once_is_due_only_while_it_is_ahead() {
        let schedule = Schedule::Once {
            at: "2027-01-04T12:00:00".parse().unwrap(),
        };

        assert_eq!(due(&schedule, NOW).unwrap(), "2027-01-04T12:00:00");
        assert_eq!(due(&schedule, "2027-01-04T12:00:00[UTC]"), None);
        assert_eq!(due(&schedule, "2027-01-05T08:00:00[UTC]"), None);
    }

    #[test]
    fn manual_is_never_due() {
        assert_eq!(due(&Schedule::Manual, NOW), None);
    }

    #[test]
    fn hourly_takes_the_next_mark_strictly_ahead() {
        let schedule = hourly(&[45, 0]);

        assert_eq!(due(&schedule, NOW).unwrap(), "2027-01-04T09:45:00");
        assert_eq!(
            due(&schedule, "2027-01-04T09:45:00[UTC]").unwrap(),
            "2027-01-04T10:00:00"
        );
        assert_eq!(
            due(&hourly(&[5]), "2027-01-04T23:30:00[UTC]").unwrap(),
            "2027-01-05T00:05:00"
        );
    }

    #[test]
    fn hourly_keeps_its_minute_across_a_clock_change() {
        let before_gap = "2027-03-14T01:50:00[America/New_York]";

        assert_eq!(
            due(&hourly(&[10]), before_gap).unwrap(),
            "2027-03-14T03:10:00"
        );
    }

    fn hours(days: [bool; 7], range: Option<(i8, i8)>) -> ActiveHours {
        ActiveHours {
            days,
            range: range.map(|(start, end)| TimeRange {
                start: jiff::civil::Time::constant(start, 0, 0, 0),
                end: jiff::civil::Time::constant(end, 0, 0, 0),
            }),
        }
    }

    // 2027-01-04 is a Monday.
    const MONDAY_ONLY: [bool; 7] = [true, false, false, false, false, false, false];

    #[test]
    fn the_window_and_the_weekday_both_limit() {
        let office = hours(MONDAY_ONLY, Some((9, 17)));
        let open = |text| office.contains(&at(text));

        assert!(open("2027-01-04T09:00:00[UTC]"));
        assert!(!open("2027-01-04T08:59:59[UTC]"));
        assert!(!open("2027-01-04T17:00:00[UTC]"));
        assert!(!open("2027-01-05T10:00:00[UTC]"));
    }

    #[test]
    fn a_window_past_midnight_belongs_to_its_first_day() {
        let night = hours(MONDAY_ONLY, Some((22, 2)));

        assert!(night.contains(&at("2027-01-04T23:00:00[UTC]")));
        assert!(night.contains(&at("2027-01-05T01:59:00[UTC]")));
        assert!(!night.contains(&at("2027-01-05T02:00:00[UTC]")));
        assert!(!night.contains(&at("2027-01-04T01:00:00[UTC]")));
    }

    fn opening(hours: ActiveHours, from: &str) -> Option<String> {
        let from = at(from);
        hours.next_open(&from).map(|open| {
            open.to_zoned_datetime(from.time_zone().clone())
                .datetime()
                .to_string()
        })
    }

    #[test]
    fn next_open_finds_the_following_week_and_skipped_starts() {
        assert_eq!(
            opening(
                hours(MONDAY_ONLY, Some((9, 17))),
                "2027-01-04T18:00:00[UTC]"
            )
            .unwrap(),
            "2027-01-11T09:00:00"
        );
        // 02:00 does not exist on this day.
        assert_eq!(
            opening(
                hours([true; 7], Some((2, 4))),
                "2027-03-14T01:00:00[America/New_York]"
            )
            .unwrap(),
            "2027-03-14T03:00:00"
        );
        assert_eq!(
            opening(hours([false; 7], None), "2027-01-04T18:00:00[UTC]"),
            None
        );
    }

    fn due_within(schedule: &Schedule, hours: ActiveHours, from: &str) -> Option<String> {
        let from = at(from);
        next_due_within(schedule, &hours, &from, &mut Rng::new(1), &[]).map(|due| {
            due.to_zoned_datetime(from.time_zone().clone())
                .datetime()
                .to_string()
        })
    }

    fn event(title: &str, start: &str, end: &str) -> CalendarEvent {
        CalendarEvent {
            calendar: "work".to_owned(),
            title: title.to_owned(),
            location: String::new(),
            notes: String::new(),
            url: String::new(),
            start: at(start).timestamp(),
            end: at(end).timestamp(),
        }
    }

    #[test]
    fn a_calendar_schedule_takes_the_next_matching_start_or_end() {
        let events = [
            event(
                "call",
                "2027-01-04T11:00:00[UTC]",
                "2027-01-04T12:00:00[UTC]",
            ),
            event(
                "lunch",
                "2027-01-04T09:30:00[UTC]",
                "2027-01-04T10:00:00[UTC]",
            ),
            event(
                "call",
                "2027-01-04T08:00:00[UTC]",
                "2027-01-04T09:45:00[UTC]",
            ),
        ];
        let mark = |edge, hours: ActiveHours| {
            let schedule = Schedule::Calendar {
                filter: CalendarFilter {
                    calendars: Vec::new(),
                    keywords: "call".to_owned(),
                },
                at: edge,
            };
            let from = at(NOW);
            next_due_within(&schedule, &hours, &from, &mut Rng::new(1), &events)
        };
        let time = |text| Some(at(text).timestamp());

        assert_eq!(
            mark(EventEdge::Start, ActiveHours::default()),
            time("2027-01-04T11:00:00[UTC]")
        );
        assert_eq!(
            mark(EventEdge::End, ActiveHours::default()),
            time("2027-01-04T09:45:00[UTC]")
        );
        // The end outside the hours is passed over.
        assert_eq!(
            mark(EventEdge::End, hours([true; 7], Some((10, 17)))),
            time("2027-01-04T12:00:00[UTC]")
        );
    }

    #[test]
    fn nothing_is_due_outside_the_hours() {
        let office = hours([true; 7], Some((9, 17)));
        let every = Schedule::Every {
            interval: Span::from_minutes(60),
            from: Anchor::BreakEnd,
        };
        let evening = "2027-01-04T16:30:00[UTC]";

        assert_eq!(
            due_within(&every, office, evening).unwrap(),
            "2027-01-05T10:00:00"
        );
        assert_eq!(
            due_within(&hourly(&[45]), office, "2027-01-04T17:00:00[UTC]").unwrap(),
            "2027-01-05T09:45:00"
        );
        assert_eq!(
            due_within(&hourly(&[0]), office, "2027-01-04T16:30:00[UTC]").unwrap(),
            "2027-01-05T09:00:00"
        );
        let once = Schedule::Once {
            at: "2027-01-04T20:00:00".parse().unwrap(),
        };
        assert_eq!(due_within(&once, office, evening), None);
    }
}
