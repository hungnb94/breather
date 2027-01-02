//! The schedule of a break in one line.

use breather_core::config::{BreakConfig, EventEdge, Schedule, Span};
use breather_core::i18n::{Key, Language};
use jiff::civil;

/// How long the break is and when it comes, such as "10 min every 60 min".
pub fn summary(entry: &BreakConfig, language: Language) -> String {
    let length = length_of(entry.duration, language);
    let say = |key, values: &[(&str, &str)]| {
        let mut all = vec![("length", length.as_str())];
        all.extend_from_slice(values);
        language.format(key, &all)
    };
    match &entry.schedule {
        Schedule::Every { interval, .. } => {
            let interval = length_of(*interval, language);
            say(Key::SummaryEvery, &[("interval", &interval)])
        }
        Schedule::Random { min, max, .. } => {
            let min = length_of(*min, language);
            let max = length_of(*max, language);
            say(Key::SummaryRandom, &[("min", &min), ("max", &max)])
        }
        Schedule::Once { at } => say(Key::SummaryOnce, &[("time", &moment(*at))]),
        Schedule::Manual => say(Key::SummaryManual, &[]),
        Schedule::Hourly { minutes } => {
            let minutes: Vec<_> = minutes.iter().map(|m| format!(":{:02}", m.get())).collect();
            say(Key::SummaryHourly, &[("minutes", &minutes.join(", "))])
        }
        Schedule::Calendar { at, .. } => match at {
            EventEdge::Start => say(Key::SummaryEventStarts, &[]),
            EventEdge::End => say(Key::SummaryEventEnds, &[]),
        },
    }
}

/// Whole minutes and the seconds left over, without the part that is zero.
fn length_of(span: Span, language: Language) -> String {
    let (minutes, seconds) = (span.as_secs() / 60, span.as_secs() % 60);
    let minutes = (minutes > 0)
        .then(|| language.format(Key::MinutesShort, &[("minutes", &minutes.to_string())]));
    let seconds = (seconds > 0 || minutes.is_none())
        .then(|| language.format(Key::SecondsShort, &[("seconds", &seconds.to_string())]));
    let parts: Vec<_> = minutes.into_iter().chain(seconds).collect();
    parts.join(" ")
}

fn moment(at: civil::DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        at.year(),
        at.month(),
        at.day(),
        at.hour(),
        at.minute()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use breather_core::config::{Anchor, BreakId, CalendarFilter, Minute};

    fn english(seconds: u32, schedule: Schedule) -> String {
        let mut entry = BreakConfig::normal(BreakId(1));
        entry.duration = Span::from_secs(seconds);
        entry.schedule = schedule;
        summary(&entry, Language::English)
    }

    #[test]
    fn every_kind_of_schedule_has_its_line() {
        let from = Anchor::BreakEnd;
        let every = Schedule::Every {
            interval: Span::from_minutes(60),
            from,
        };
        let random = Schedule::Random {
            min: Span::from_minutes(20),
            max: Span::from_minutes(40),
            from,
        };
        let once = Schedule::Once {
            at: civil::date(2027, 1, 4).at(9, 5, 0, 0),
        };
        let hourly = Schedule::Hourly {
            minutes: [0, 30]
                .map(|minute| Minute::try_from(minute).unwrap())
                .to_vec(),
        };
        let calendar = |at| Schedule::Calendar {
            filter: CalendarFilter::default(),
            at,
        };

        for (schedule, line) in [
            (every, "10 min every 60 min"),
            (random, "10 min every 20 min to 40 min"),
            (once, "10 min once at 2027-01-04 09:05"),
            (Schedule::Manual, "10 min, only manually"),
            (hourly, "10 min at :00, :30"),
            (calendar(EventEdge::Start), "10 min when an event starts"),
            (calendar(EventEdge::End), "10 min when an event ends"),
        ] {
            assert_eq!(english(600, schedule), line);
        }
    }

    #[test]
    fn a_length_leaves_out_the_part_that_is_zero() {
        let length = |seconds| length_of(Span::from_secs(seconds), Language::English);

        assert_eq!(length(15), "15 s");
        assert_eq!(length(90), "1 min 30 s");
        assert_eq!(length(600), "10 min");
        assert_eq!(length(0), "0 s");
    }
}
