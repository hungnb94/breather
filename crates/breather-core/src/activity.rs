//! What happened to the breaks, as far as it is logged.

pub mod store;

use jiff::SignedDuration;
use jiff::civil::DateTime;
use serde::{Deserialize, Serialize};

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
