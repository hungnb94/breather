//! How long each app was in front, by day. It is counted when the app in
//! front changes and on the ticks there are, never with a timer of its own.

use std::collections::BTreeMap;
use std::time::Duration;

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use crate::config::AppRef;

/// Time without input after which nobody is taken to use the app.
const UNUSED_AFTER: Duration = Duration::from_secs(5 * 60);
/// How often what was counted is handed out to be saved.
const SAVE_EVERY: Duration = Duration::from_secs(5 * 60);

/// Time in one app on one day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spent {
    pub day: Date,
    pub app: AppRef,
    pub secs: u32,
}

/// Counts the time of the app in front. Each change first counts the time up
/// to it; `idle` is how long there was no input then.
#[derive(Debug)]
pub struct Meter {
    front: Option<AppRef>,
    away: bool,
    on_break: bool,
    since: Timestamp,
    /// By day and bundle id: the name of the app and its time.
    totals: BTreeMap<(Date, String), (String, Duration)>,
    taken_at: Timestamp,
}

impl Meter {
    pub fn new(now: &ZonedDateTime, front: Option<AppRef>) -> Self {
        Self {
            front,
            away: false,
            on_break: false,
            since: now.timestamp(),
            totals: BTreeMap::new(),
            taken_at: now.timestamp(),
        }
    }

    pub fn switch(&mut self, now: &ZonedDateTime, idle: Duration, front: Option<AppRef>) {
        self.count(now, idle);
        self.front = front;
    }

    pub fn set_away(&mut self, now: &ZonedDateTime, idle: Duration, away: bool) {
        self.count(now, idle);
        self.away = away;
    }

    pub fn set_break(&mut self, now: &ZonedDateTime, idle: Duration, on_break: bool) {
        self.count(now, idle);
        self.on_break = on_break;
    }

    /// Goes on from `now` without counting what came before, which a clock set
    /// to another time says nothing about.
    pub fn skip_to(&mut self, now: &ZonedDateTime) {
        self.since = now.timestamp();
        self.taken_at = now.timestamp();
    }

    /// Counts up to `now` the time the app in front was used.
    pub fn count(&mut self, now: &ZonedDateTime, idle: Duration) {
        let from = std::mem::replace(&mut self.since, now.timestamp());
        let Some(app) = self.front.as_ref().filter(|_| !self.away && !self.on_break) else {
            return;
        };
        let unused = SignedDuration::try_from(idle.saturating_sub(UNUSED_AFTER));
        let until = unused
            .ok()
            .and_then(|unused| now.timestamp().checked_sub(unused).ok())
            .unwrap_or(from);
        let mut from = from;
        while from < until {
            let day = from.to_zoned_datetime(now.time_zone().clone()).date();
            // Where the day ends, if that is before what is counted to.
            let next = day
                .tomorrow()
                .and_then(|next| next.to_zoned_datetime(now.time_zone().clone()))
                .map(|midnight| midnight.timestamp())
                .ok()
                .filter(|&midnight| midnight > from && midnight < until)
                .unwrap_or(until);
            let total = self
                .totals
                .entry((day, app.bundle_id.clone()))
                .or_insert_with(|| (app.name.clone(), Duration::ZERO));
            total.1 += next.duration_since(from).unsigned_abs();
            from = next;
        }
    }

    /// What was counted, once five minutes have passed since the last time.
    pub fn take_due(&mut self, now: &ZonedDateTime) -> Vec<Spent> {
        let waited = now.timestamp().duration_since(self.taken_at);
        if waited.unsigned_abs() < SAVE_EVERY {
            return Vec::new();
        }
        self.take(now)
    }

    /// All that was counted, in whole seconds.
    pub fn take(&mut self, now: &ZonedDateTime) -> Vec<Spent> {
        self.taken_at = now.timestamp();
        std::mem::take(&mut self.totals)
            .into_iter()
            .filter_map(|((day, bundle_id), (name, time))| {
                let secs = u32::try_from(time.as_secs()).unwrap_or(u32::MAX);
                let app = AppRef { bundle_id, name };
                (secs > 0).then_some(Spent { day, app, secs })
            })
            .collect()
    }

    /// Forgets what was counted and not handed out.
    pub fn discard(&mut self) {
        self.totals.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: &str) -> ZonedDateTime {
        format!("{time}[UTC]").parse().unwrap()
    }

    fn app(id: &str) -> Option<AppRef> {
        Some(AppRef {
            bundle_id: id.to_owned(),
            name: id.to_uppercase(),
        })
    }

    fn taken(meter: &mut Meter, now: &str) -> Vec<(String, String, u32)> {
        meter
            .take(&at(now))
            .into_iter()
            .map(|spent| (spent.day.to_string(), spent.app.name, spent.secs))
            .collect()
    }

    fn entry(day: &str, name: &str, secs: u32) -> (String, String, u32) {
        (day.to_owned(), name.to_owned(), secs)
    }

    const NO_IDLE: Duration = Duration::ZERO;

    #[test]
    fn each_app_gets_the_time_it_was_in_front() {
        let mut meter = Meter::new(&at("2027-01-04T09:00:00"), app("a"));

        meter.switch(&at("2027-01-04T09:01:00"), NO_IDLE, app("b"));
        meter.switch(&at("2027-01-04T09:03:00"), NO_IDLE, app("a"));

        assert_eq!(
            taken(&mut meter, "2027-01-04T09:03:00"),
            [entry("2027-01-04", "A", 60), entry("2027-01-04", "B", 120)]
        );
        assert_eq!(taken(&mut meter, "2027-01-04T09:03:00"), []);
    }

    #[test]
    fn the_day_is_split_at_midnight() {
        let mut meter = Meter::new(&at("2027-01-04T23:59:00"), app("a"));

        meter.count(&at("2027-01-05T00:02:00"), NO_IDLE);

        assert_eq!(
            taken(&mut meter, "2027-01-05T00:02:00"),
            [entry("2027-01-04", "A", 60), entry("2027-01-05", "A", 120)]
        );
    }

    #[test]
    fn nothing_counts_while_away_on_a_break_or_long_without_input() {
        let mut meter = Meter::new(&at("2027-01-04T09:00:00"), app("a"));

        meter.set_away(&at("2027-01-04T09:01:00"), NO_IDLE, true);
        meter.set_away(&at("2027-01-04T10:00:00"), NO_IDLE, false);
        meter.set_break(&at("2027-01-04T10:01:00"), NO_IDLE, true);
        meter.set_break(&at("2027-01-04T10:11:00"), NO_IDLE, false);
        // No input since 10:12: five more minutes count, and no more.
        meter.count(&at("2027-01-04T10:30:00"), Duration::from_secs(18 * 60));

        assert_eq!(
            taken(&mut meter, "2027-01-04T10:30:00"),
            [entry("2027-01-04", "A", 60 + 60 + 6 * 60)]
        );
    }

    #[test]
    fn totals_are_handed_out_every_five_minutes_at_most() {
        let mut meter = Meter::new(&at("2027-01-04T09:00:00"), app("a"));

        meter.count(&at("2027-01-04T09:04:59"), NO_IDLE);
        assert_eq!(meter.take_due(&at("2027-01-04T09:04:59")), []);
        meter.count(&at("2027-01-04T09:05:00"), NO_IDLE);
        assert_eq!(meter.take_due(&at("2027-01-04T09:05:00")).len(), 1);
    }
}
