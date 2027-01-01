use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use objc2_foundation::NSTimeZone;

/// The wall clock in the zone macOS currently uses. The name comes from
/// Foundation because jiff caches the system zone.
pub fn now() -> ZonedDateTime {
    let name = NSTimeZone::localTimeZone().name().to_string();
    let zone = TimeZone::get(&name).unwrap_or_else(|_| TimeZone::system());
    Timestamp::now().to_zoned_datetime(zone)
}
