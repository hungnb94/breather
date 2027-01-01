//! What happened to the breaks, as far as it is logged.

pub mod app_time;
pub mod stats;
pub mod store;

use std::path::Path;

use jiff::SignedDuration;
use jiff::civil::{Date, DateTime};
use serde::{Deserialize, Serialize};

use crate::i18n::{Key, Language};
use crate::store::StoreError;
use crate::store::atomic::write_atomically;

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

/// The records as a table that spreadsheets open: UTF-8 with a byte order
/// mark, quoted as RFC 4180 says.
pub fn to_csv(records: &[Record], language: Language) -> String {
    let header = [
        Key::ColumnStarted,
        Key::ColumnUtcOffset,
        Key::ColumnBreak,
        Key::ColumnSeconds,
        Key::ColumnResult,
    ];
    let mut csv = String::from('\u{feff}');
    push_row(&mut csv, header.map(|key| language.text(key).to_owned()));
    for record in records {
        push_row(
            &mut csv,
            [
                record.start.strftime("%Y-%m-%d %H:%M:%S").to_string(),
                utc_offset(record.offset_secs),
                as_plain_text(&record.name),
                record.secs.to_string(),
                language.text(record.outcome.key()).to_owned(),
            ],
        );
    }
    csv
}

/// Writes the table of `records` to `path`, which holds all of it or what it
/// held before.
pub fn write_csv(path: &Path, records: &[Record], language: Language) -> Result<(), StoreError> {
    write_atomically(path, to_csv(records, language).as_bytes())
}

/// `name` with a `'` before it when a spreadsheet would run it as a formula.
fn as_plain_text(name: &str) -> String {
    let formula = name.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let mark = if formula { "'" } else { "" };
    format!("{mark}{name}")
}

/// `+07:00`, to the minute.
fn utc_offset(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let minutes = seconds.unsigned_abs() / 60;
    format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60)
}

fn push_row<const N: usize>(csv: &mut String, fields: [String; N]) {
    for (place, field) in fields.iter().enumerate() {
        if place > 0 {
            csv.push(',');
        }
        if field.contains([',', '"', '\r', '\n']) {
            csv.push('"');
            csv.push_str(&field.replace('"', "\"\""));
            csv.push('"');
        } else {
            csv.push_str(field);
        }
    }
    csv.push_str("\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_marked_quoted_and_written() {
        let record = Record {
            name: "Mắt, \"20-20\"\n眼睛".to_owned(),
            start: "2027-01-04T09:05:07".parse().unwrap(),
            offset_secs: -(3 * 3600 + 30 * 60),
            secs: 20,
            outcome: Outcome::Completed,
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log.csv");

        write_csv(&path, &[record], Language::English).unwrap();

        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "\u{feff}Started,UTC offset,Break,Seconds,Result\r\n\
             2027-01-04 09:05:07,-03:30,\"Mắt, \"\"20-20\"\"\n眼睛\",20,Completed\r\n"
        );
    }

    #[test]
    fn a_name_is_never_a_formula() {
        let named = |name: &str| Record {
            name: name.to_owned(),
            start: "2027-01-04T09:05:07".parse().unwrap(),
            offset_secs: -3600,
            secs: 20,
            outcome: Outcome::Completed,
        };
        for name in ["=1+1", "+1", "-1", "@SUM(A1)", "\tx", "\rx"] {
            let csv = to_csv(&[named(name)], Language::English);

            assert!(csv.contains(&format!("'{name}")), "{csv:?}");
            assert!(csv.contains(",-01:00,"), "{csv:?}");
        }
        let csv = to_csv(&[named("a=1")], Language::English);
        assert!(csv.contains(",a=1,"), "{csv:?}");
    }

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
