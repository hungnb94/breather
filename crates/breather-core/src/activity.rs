//! What happened to the breaks, as far as it is logged.

pub mod stats;
pub mod store;

use jiff::SignedDuration;
use jiff::civil::{Date, DateTime};
use serde::{Deserialize, Serialize};

use crate::i18n::Key;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// Of the break, as it was then.
    pub name: String,
    /// When it started, by the clock on the wall.
    pub start: DateTime,
    /// How far that clock was ahead of UTC.
    pub offset_secs: i32,
    /// How long it was on screen, or how long the natural break lasted.
    pub secs: u32,
    pub outcome: Outcome,
}

impl Record {
    /// The start in UTC, which orders records made in different time zones.
    fn start_utc(&self) -> DateTime {
        let ahead = SignedDuration::from_secs(self.offset_secs.into());
        self.start.saturating_sub(ahead)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Completed,
    EndedEarly,
    Postponed,
    Skipped,
    SkippedByRule,
    NaturalBreak,
}

impl Outcome {
    /// What the outcome is called.
    pub fn key(self) -> Key {
        match self {
            Self::Completed => Key::OutcomeCompleted,
            Self::EndedEarly => Key::OutcomeEndedEarly,
            Self::Postponed => Key::OutcomePostponed,
            Self::Skipped => Key::OutcomeSkipped,
            Self::SkippedByRule => Key::OutcomeSkippedByRule,
            Self::NaturalBreak => Key::OutcomeNaturalBreak,
        }
    }
}

/// The places in `records` of those that started on `day`, or of all.
pub fn on_day(records: &[Record], day: Option<Date>) -> Vec<usize> {
    let chosen = |record: &Record| day.is_none_or(|day| record.start.date() == day);
    let places = records.iter().enumerate();
    places
        .filter(|(_, record)| chosen(record))
        .map(|(place, _)| place)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_day_or_all_of_them_are_chosen() {
        let on = |start: &str| Record {
            name: String::new(),
            start: start.parse().unwrap(),
            offset_secs: 0,
            secs: 0,
            outcome: Outcome::Completed,
        };
        let records = [
            on("2027-01-05T00:00:00"),
            on("2027-01-04T23:59:59"),
            on("2027-01-04T00:00:00"),
        ];

        assert_eq!(on_day(&records, None), [0, 1, 2]);
        assert_eq!(on_day(&records, "2027-01-04".parse().ok()), [1, 2]);
        assert_eq!(on_day(&records, "2027-01-03".parse().ok()), [0_usize; 0]);
    }
}
