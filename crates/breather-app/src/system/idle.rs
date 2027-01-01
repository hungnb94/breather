use std::time::Duration;

use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType};

// `kCGAnyInputEventType`, which the bindings do not name.
const ANY_INPUT: CGEventType = CGEventType(u32::MAX);

/// How long ago the user last touched the mouse or the keyboard.
pub fn since_last_input() -> Duration {
    let seconds = CGEventSource::seconds_since_last_event_type(
        CGEventSourceStateID::CombinedSessionState,
        ANY_INPUT,
    );
    Duration::try_from_secs_f64(seconds).unwrap_or(Duration::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_without_input_is_a_plausible_duration() {
        assert!(since_last_input() < Duration::from_secs(10 * 365 * 24 * 3600));
    }
}
