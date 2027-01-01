use std::time::Duration;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use objc2_foundation::NSTimeZone;

// From `<time.h>`: the first keeps counting while the Mac sleeps, the second
// does not.
const CLOCK_MONOTONIC_RAW: u32 = 4;
const CLOCK_UPTIME_RAW: u32 = 8;

// SAFETY: the signature is that of `<time.h>`. The function takes any clock id
// and only returns a number, so every call is sound.
unsafe extern "C" {
    safe fn clock_gettime_nsec_np(clock: u32) -> u64;
}

/// The wall clock in the zone macOS currently uses. The name comes from
/// Foundation because jiff caches the system zone.
pub fn now() -> ZonedDateTime {
    let name = NSTimeZone::localTimeZone().name().to_string();
    let zone = TimeZone::get(&name).unwrap_or_else(|_| TimeZone::system());
    Timestamp::now().to_zoned_datetime(zone)
}

/// One reading of the wall clock and of the two clocks nobody can set.
#[derive(Debug, Clone, Copy)]
pub struct Mark {
    wall: Timestamp,
    elapsed: Duration,
    awake: Duration,
}

impl Mark {
    pub fn now() -> Self {
        let read = |clock| Duration::from_nanos(clock_gettime_nsec_np(clock));
        Self {
            wall: Timestamp::now(),
            elapsed: read(CLOCK_MONOTONIC_RAW),
            awake: read(CLOCK_UPTIME_RAW),
        }
    }

    /// How far the wall clock was set forwards, or backwards if negative,
    /// between `self` and `later`.
    pub fn clock_shift(&self, later: &Self) -> SignedDuration {
        let elapsed = later.elapsed.saturating_sub(self.elapsed);
        let elapsed = SignedDuration::try_from(elapsed).unwrap_or(SignedDuration::ZERO);
        later.wall.duration_since(self.wall) - elapsed
    }

    /// How long the Mac slept between `self` and `later`.
    pub fn slept(&self, later: &Self) -> Duration {
        let elapsed = later.elapsed.saturating_sub(self.elapsed);
        elapsed.saturating_sub(later.awake.saturating_sub(self.awake))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(wall: i64, elapsed: u64, awake: u64) -> Mark {
        Mark {
            wall: Timestamp::from_second(wall).unwrap(),
            elapsed: Duration::from_secs(elapsed),
            awake: Duration::from_secs(awake),
        }
    }

    #[test]
    fn sleeping_is_not_a_clock_change_and_setting_the_clock_is_not_sleep() {
        let start = mark(1000, 50, 40);
        let after_sleep = mark(1700, 750, 60);
        let after_setting = mark(4600, 51, 41);
        let set_back = mark(400, 51, 41);

        assert_eq!(start.clock_shift(&after_sleep), SignedDuration::ZERO);
        assert_eq!(start.slept(&after_sleep), Duration::from_secs(680));
        assert_eq!(start.clock_shift(&after_setting).as_secs(), 3599);
        assert_eq!(start.clock_shift(&set_back).as_secs(), -601);
        assert_eq!(start.slept(&after_setting), Duration::ZERO);
    }

    #[test]
    fn real_readings_show_no_change() {
        let first = Mark::now();
        let second = Mark::now();

        assert!(first.clock_shift(&second).unsigned_abs() < Duration::from_secs(1));
        assert!(first.slept(&second) < Duration::from_secs(1));
    }
}
