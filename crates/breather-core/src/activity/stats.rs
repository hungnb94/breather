//! The counts of the last days.

use jiff::civil::Date;
use jiff::{ToSpan, Unit};

use std::collections::BTreeMap;

use super::app_time::Spent;
use super::{Outcome, Record};

/// What the user did with the breaks of one day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayStats {
    pub day: Date,
    pub completed: u32,
    pub postponed: u32,
    pub skipped: u32,
    pub ended_early: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    /// Every day asked for, the oldest first.
    pub days: Vec<DayStats>,
}

impl Stats {
    /// The counts of the `length` days up to `today`. A break a rule skipped
    /// and a natural one are not the user's doing and are left out.
    pub fn new(records: &[Record], today: Date, length: u16) -> Self {
        let mut days: Vec<_> = (0..i32::from(length))
            .rev()
            .map(|back| DayStats {
                day: today.saturating_sub(back.days()),
                completed: 0,
                postponed: 0,
                skipped: 0,
                ended_early: 0,
            })
            .collect();
        for record in records {
            let Ok(back) = record.start.date().until((Unit::Day, today)) else {
                continue;
            };
            let place = usize::try_from(back.get_days())
                .ok()
                .and_then(|back| days.len().checked_sub(back + 1));
            let Some(day) = place.and_then(|place| days.get_mut(place)) else {
                continue;
            };
            match record.outcome {
                Outcome::Completed => day.completed += 1,
                Outcome::Postponed => day.postponed += 1,
                Outcome::Skipped => day.skipped += 1,
                Outcome::EndedEarly => day.ended_early += 1,
                Outcome::SkippedByRule | Outcome::NaturalBreak => {}
            }
        }
        Self { days }
    }

    fn total(&self, count: impl Fn(&DayStats) -> u32) -> u64 {
        self.days.iter().map(|day| u64::from(count(day))).sum()
    }

    /// The percentage of breaks that were completed, of those that were
    /// completed, ended early or skipped. A postponed break comes back, so it
    /// does not count. `None` when there is no such break.
    pub fn completion_rate(&self) -> Option<u8> {
        let completed = self.total(|day| day.completed);
        let over = completed + self.total(|day| day.ended_early) + self.total(|day| day.skipped);
        let percent = (completed * 100 + over / 2).checked_div(over)?;
        u8::try_from(percent).ok()
    }
}

/// The `most` apps used longest in the `length` days up to `today`, by name,
/// with their seconds.
pub fn top_apps(spent: &[Spent], today: Date, length: u16, most: usize) -> Vec<(String, u64)> {
    let first = today.saturating_sub((i32::from(length) - 1).days());
    let mut totals: BTreeMap<&str, (&str, u64)> = BTreeMap::new();
    for one in spent
        .iter()
        .filter(|one| (first..=today).contains(&one.day))
    {
        let total = totals.entry(&one.app.bundle_id).or_default();
        *total = (&one.app.name, total.1 + u64::from(one.secs));
    }
    let mut apps: Vec<_> = totals
        .into_values()
        .map(|(name, secs)| (name.to_owned(), secs))
        .collect();
    apps.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    apps.truncate(most);
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(start: &str, outcome: Outcome) -> Record {
        Record {
            name: String::new(),
            start: start.parse().unwrap(),
            offset_secs: 0,
            secs: 0,
            outcome,
        }
    }

    #[test]
    fn each_day_counts_what_the_user_did() {
        let records = [
            record("2027-01-07T09:00:00", Outcome::Completed),
            record("2027-01-07T10:00:00", Outcome::Skipped),
            record("2027-01-07T11:00:00", Outcome::SkippedByRule),
            record("2027-01-05T09:00:00", Outcome::Postponed),
            record("2027-01-01T00:00:00", Outcome::EndedEarly),
            // Before the week, and after today.
            record("2026-12-31T23:59:59", Outcome::Completed),
            record("2027-01-08T00:00:00", Outcome::Completed),
        ];

        let week = Stats::new(&records, "2027-01-07".parse().unwrap(), 7);

        let counts: Vec<_> = week
            .days
            .iter()
            .map(|d| (d.completed, d.postponed, d.skipped, d.ended_early))
            .collect();
        let none = (0, 0, 0, 0);
        assert_eq!(
            counts,
            [
                (0, 0, 0, 1),
                none,
                none,
                none,
                (0, 1, 0, 0),
                none,
                (1, 0, 1, 0)
            ]
        );
        assert_eq!(week.days[0].day, "2027-01-01".parse().unwrap());
        assert_eq!(week.completion_rate(), Some(33));
    }

    #[test]
    fn the_apps_used_longest_come_first() {
        let spent = |day: &str, name: &str, secs| Spent {
            day: day.parse().unwrap(),
            app: crate::config::AppRef {
                bundle_id: name.to_lowercase(),
                name: name.to_owned(),
            },
            secs,
        };
        let spent = [
            spent("2027-01-01", "A", 10),
            spent("2027-01-07", "A", 5),
            spent("2027-01-07", "B", 20),
            spent("2027-01-07", "C", 1),
            spent("2026-12-31", "C", 99),
        ];

        let top = top_apps(&spent, "2027-01-07".parse().unwrap(), 7, 2);

        assert_eq!(top, [("B".to_owned(), 20), ("A".to_owned(), 15)]);
    }

    #[test]
    fn with_no_break_there_is_no_rate() {
        let postponed = [record("2027-01-07T09:00:00", Outcome::Postponed)];

        let stats = Stats::new(&postponed, "2027-01-07".parse().unwrap(), 30);

        assert_eq!(stats.days.len(), 30);
        assert_eq!(stats.completion_rate(), None);
    }
}
