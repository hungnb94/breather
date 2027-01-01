use jiff::{ZonedDateTime, civil};
use serde::{Deserialize, Serialize};

use crate::config::Limit;

/// How often one action was used on one break: since its current occurrence
/// began, in this clock hour and on this local day.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    // A restart makes a new occurrence of every break.
    #[serde(skip)]
    occurrence: u32,
    hour: Option<((civil::Date, i8), u32)>,
    day: Option<(civil::Date, u32)>,
}

impl Usage {
    pub fn allows(&self, limit: &Limit, now: &ZonedDateTime) -> bool {
        let below = |used: u32, most: Option<u32>| most.is_none_or(|most| used < most);
        below(self.occurrence, limit.per_break)
            && below(count_in(self.hour, clock_hour(now)), limit.per_hour)
            && below(count_in(self.day, now.date()), limit.per_day)
    }

    pub fn record(&mut self, now: &ZonedDateTime) {
        let hour = clock_hour(now);
        let day = now.date();
        self.occurrence = self.occurrence.saturating_add(1);
        self.hour = Some((hour, count_in(self.hour, hour).saturating_add(1)));
        self.day = Some((day, count_in(self.day, day).saturating_add(1)));
    }

    /// How often it was used on the local day of `now`.
    pub fn today(&self, now: &ZonedDateTime) -> u32 {
        count_in(self.day, now.date())
    }

    /// The break was taken or skipped, so its per-break count starts over.
    pub fn next_occurrence(&mut self) {
        self.occurrence = 0;
    }
}

fn clock_hour(now: &ZonedDateTime) -> (civil::Date, i8) {
    (now.date(), now.hour())
}

fn count_in<P: PartialEq>(stored: Option<(P, u32)>, current: P) -> u32 {
    match stored {
        Some((period, count)) if period == current => count,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> ZonedDateTime {
        text.parse().unwrap()
    }

    #[test]
    fn each_limit_resets_with_its_own_period() {
        let limit = Limit {
            per_break: Some(1),
            per_hour: Some(2),
            per_day: Some(3),
        };
        let nine = at("2027-01-04T09:50:00[UTC]");
        let ten = at("2027-01-04T10:00:00[UTC]");
        let tomorrow = at("2027-01-05T10:00:00[UTC]");
        let mut usage = Usage::default();

        usage.record(&nine);
        assert!(!usage.allows(&limit, &nine), "per break");
        usage.next_occurrence();
        usage.record(&nine);
        usage.next_occurrence();
        assert!(!usage.allows(&limit, &nine), "per hour");
        assert!(usage.allows(&limit, &ten));
        usage.record(&ten);
        usage.next_occurrence();
        assert!(!usage.allows(&limit, &ten), "per day");
        assert!(usage.allows(&limit, &tomorrow));
    }

    #[test]
    fn todays_count_starts_over_at_midnight() {
        let mut usage = Usage::default();
        usage.record(&at("2027-01-04T09:00:00[UTC]"));
        usage.record(&at("2027-01-04T23:00:00[UTC]"));

        assert_eq!(usage.today(&at("2027-01-04T23:59:00[UTC]")), 2);
        assert_eq!(usage.today(&at("2027-01-05T00:00:00[UTC]")), 0);
    }

    #[test]
    fn no_limit_always_allows_and_zero_never_does() {
        let now = at("2027-01-04T09:00:00[UTC]");
        let none = Limit::default();
        let zero = Limit {
            per_day: Some(0),
            ..none
        };

        assert!(Usage::default().allows(&none, &now));
        assert!(!Usage::default().allows(&zero, &now));
    }
}
