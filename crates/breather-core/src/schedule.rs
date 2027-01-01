use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use crate::config::{Minute, Schedule, Span};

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

    fn between(&mut self, min: Span, max: Span) -> Span {
        let choices = u64::from(max.as_secs().saturating_sub(min.as_secs())) + 1;
        let offset = u32::try_from(self.next_u64() % choices).unwrap_or(0);
        Span::from_secs(min.as_secs().saturating_add(offset))
    }
}

/// The first time the schedule is due when it counts from `from`. The caller
/// passes the break's start or end as the schedule's anchor asks.
pub fn next_due(schedule: &Schedule, from: &ZonedDateTime, rng: &mut Rng) -> Option<Timestamp> {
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
        next_due(schedule, &from, &mut Rng::new(1)).map(|due| {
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
                    let due = next_due(&schedule, &from, &mut rng).unwrap();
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
}
