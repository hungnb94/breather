use std::time::Duration;

use jiff::{SignedDuration, Timestamp};

use crate::config::NaturalBreak;

/// Shorter stretches without input are not a rest.
pub const AWAY_AFTER: Duration = Duration::from_secs(30);

/// A stretch without input that is still going on.
#[derive(Debug, Clone, Copy)]
pub struct Rest {
    since: Timestamp,
    credited: Duration,
}

impl Rest {
    pub fn starting(since: Timestamp) -> Self {
        Self {
            since,
            credited: Duration::ZERO,
        }
    }

    pub fn since(&self) -> Timestamp {
        self.since
    }

    /// Follows the wall clock when it is set to another time.
    pub fn shift(&mut self, by: SignedDuration) {
        self.since = self.since.checked_add(by).unwrap_or(self.since);
    }

    /// Up to here the rest has been handed out.
    pub fn credited_until(&self) -> Timestamp {
        self.since.checked_add(self.credited).unwrap_or(self.since)
    }

    /// Moves the rest's end to `end` and returns the part not yet applied,
    /// with the total so far.
    pub fn extend_to(&mut self, end: Timestamp) -> (Duration, Duration) {
        let total = end.duration_since(self.since).unsigned_abs();
        let total = if end > self.since {
            total
        } else {
            Duration::ZERO
        };
        let new = total.saturating_sub(self.credited);
        self.credited += new;
        (new, total)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Credit {
    Due(Timestamp),
    /// The rest stands for the break: count a full interval again.
    CountAgain,
}

/// Whether a rest of `total` is long enough to stand for the break.
pub fn replaces_break(mode: NaturalBreak, total: Duration) -> bool {
    matches!(mode, NaturalBreak::ResetAfter { minutes }
        if total >= Duration::from_secs(u64::from(minutes) * 60))
}

/// What `new` more seconds of a rest of `total` do to a countdown that runs
/// out at `due` and counts `cycle` in full.
pub fn credit(
    mode: NaturalBreak,
    due: Timestamp,
    cycle: Duration,
    (new, total): (Duration, Duration),
    now: Timestamp,
) -> Credit {
    let later = |by: Duration| due.checked_add(by).unwrap_or(due);
    match mode {
        NaturalBreak::Ignore => Credit::Due(due),
        NaturalBreak::Pause => Credit::Due(later(new)),
        NaturalBreak::CountBack => {
            // Frozen, then run backwards, but never beyond a full interval.
            let full = now.checked_add(cycle).unwrap_or(due);
            Credit::Due(later(new * 2).min(full).max(later(new)))
        }
        NaturalBreak::ResetAfter { .. } => {
            if replaces_break(mode, total) {
                Credit::CountAgain
            } else {
                Credit::Due(due)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: i64) -> Timestamp {
        Timestamp::from_second(secs).unwrap()
    }

    fn secs(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    #[test]
    fn each_choice_moves_the_countdown_its_own_way() {
        let apply = |mode| credit(mode, at(1000), secs(600), (secs(100), secs(100)), at(500));

        assert_eq!(apply(NaturalBreak::Ignore), Credit::Due(at(1000)));
        assert_eq!(apply(NaturalBreak::Pause), Credit::Due(at(1100)));
        assert_eq!(apply(NaturalBreak::CountBack), Credit::Due(at(1100)));
        assert_eq!(
            apply(NaturalBreak::ResetAfter { minutes: 2 }),
            Credit::Due(at(1000))
        );
        assert_eq!(
            apply(NaturalBreak::ResetAfter { minutes: 1 }),
            Credit::CountAgain
        );
    }

    #[test]
    fn counting_back_gains_time_up_to_a_full_interval() {
        let back = |new| {
            credit(
                NaturalBreak::CountBack,
                at(1000),
                secs(600),
                (secs(new), secs(new)),
                at(700),
            )
        };

        assert_eq!(back(50), Credit::Due(at(1100)));
        assert_eq!(back(200), Credit::Due(at(1300)));
    }

    #[test]
    fn a_rest_hands_out_each_second_once() {
        let mut rest = Rest::starting(at(100));

        assert_eq!(rest.extend_to(at(140)), (secs(40), secs(40)));
        assert_eq!(rest.extend_to(at(155)), (secs(15), secs(55)));
        assert_eq!(rest.extend_to(at(150)), (secs(0), secs(50)));
    }
}
