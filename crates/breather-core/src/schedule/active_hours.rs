use jiff::{SignedDuration, Timestamp, ZonedDateTime, civil};
use serde::{Deserialize, Serialize};

/// A daily window. An `end` before `start` runs past midnight, and equal ends
/// mean the whole day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeRange {
    pub start: civil::Time,
    pub end: civil::Time,
}

/// When a break may start on its own. A window past midnight belongs to the
/// day it starts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveHours {
    /// Monday first.
    pub days: [bool; 7],
    pub range: Option<TimeRange>,
}

impl Default for ActiveHours {
    fn default() -> Self {
        Self {
            days: [true; 7],
            range: None,
        }
    }
}

impl ActiveHours {
    pub fn contains(&self, at: &ZonedDateTime) -> bool {
        let today = usize::from(at.weekday().to_monday_zero_offset().unsigned_abs());
        let time = at.time();
        match self.range {
            Some(TimeRange { start, end }) if start < end => {
                self.days[today] && start <= time && time < end
            }
            Some(TimeRange { start, end }) if start > end => {
                let yesterday = (today + 6) % 7;
                (self.days[today] && time >= start) || (self.days[yesterday] && time < end)
            }
            _ => self.days[today],
        }
    }

    /// The first moment from `from` on that lies inside the hours. `None` when
    /// no day is selected.
    pub fn next_open(&self, from: &ZonedDateTime) -> Option<Timestamp> {
        let now = from.timestamp();
        if self.contains(from) {
            return Some(now);
        }
        let zone = from.time_zone();
        let opening = self
            .range
            .map_or(civil::Time::midnight(), |range| range.start);
        let daily = std::iter::successors(Some(from.date()), |date| date.tomorrow().ok())
            .take(9)
            .filter_map(|date| zone.to_timestamp(date.to_datetime(opening)).ok());
        // A window can also open on a clock change that skips its start.
        let horizon = now.checked_add(SignedDuration::from_hours(9 * 24)).ok()?;
        let changes = zone
            .following(now)
            .map(|transition| transition.timestamp())
            .take_while(|at| *at < horizon);
        daily
            .chain(changes)
            .filter(|at| *at >= now && self.contains(&at.to_zoned_datetime(zone.clone())))
            .min()
    }
}
