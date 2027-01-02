use breather_core::config::{BreakConfig, BreakId, Config};
use breather_core::i18n::Key;
use breather_core::schedule::{ActiveHours, TimeRange};
use jiff::civil;
use jiff::tz::TimeZone;
use objc2_app_kit::{NSDatePickerElementFlags, NSView};

use super::form::{After, Form, civil_from_seconds, edit_break, seconds_from_civil};
use crate::system::clock;

const DAYS: [Key; 7] = [
    Key::Monday,
    Key::Tuesday,
    Key::Wednesday,
    Key::Thursday,
    Key::Friday,
    Key::Saturday,
    Key::Sunday,
];
const OFFICE_HOURS: TimeRange = TimeRange {
    start: civil::Time::constant(9, 0, 0, 0),
    end: civil::Time::constant(18, 0, 0, 0),
};
// Any day without a clock change; only the time of day is shown.
const PICKER_DAY: civil::Date = civil::date(2000, 1, 1);

#[derive(Debug, Clone, Copy)]
enum End {
    Start,
    End,
}

/// The range after the limit was switched on or off.
fn limited(range: Option<TimeRange>, on: bool) -> Option<TimeRange> {
    on.then(|| range.unwrap_or(OFFICE_HOURS))
}

fn edit(config: &mut Config, id: BreakId, change: impl FnOnce(&mut ActiveHours)) {
    edit_break(config, id, |entry| change(&mut entry.active_hours));
}

pub fn section(form: &mut Form<'_>, entry: &BreakConfig) {
    let id = entry.id;
    let hours = entry.active_hours;
    form.heading(Key::ActiveHoursHeading);

    let days: Vec<_> = DAYS
        .iter()
        .zip(hours.days)
        .enumerate()
        .map(|(day, (key, on))| {
            let label = form.text_of(*key);
            form.inline_checkbox(label, on, move |on, config| {
                edit(config, id, |hours| {
                    if let Some(stored) = hours.days.get_mut(day) {
                        *stored = on;
                    }
                });
            })
        })
        .collect();
    let views: Vec<&NSView> = days.iter().map(|day| -> &NSView { day }).collect();
    form.row(form.text_of(Key::Days), &views);

    let label = form.text_of(Key::LimitHours);
    form.switch(
        label,
        hours.range.is_some(),
        After::Rebuild,
        move |on, config| {
            edit(config, id, |hours| hours.range = limited(hours.range, on));
        },
    );
    if let Some(range) = hours.range {
        let zone = clock::now().time_zone().clone();
        time_picker(form, id, Key::From, range.start, End::Start, &zone);
        time_picker(form, id, Key::To, range.end, End::End, &zone);
    }
}

fn time_picker(
    form: &mut Form<'_>,
    id: BreakId,
    label: Key,
    shown: civil::Time,
    end: End,
    zone: &TimeZone,
) {
    let zone = zone.clone();
    let seconds = seconds_from_civil(PICKER_DAY.to_datetime(shown), &zone);
    form.date(
        label,
        NSDatePickerElementFlags::HourMinute,
        seconds,
        move |seconds, config| {
            let Some(time) = civil_from_seconds(seconds, &zone).map(|at| at.time()) else {
                return;
            };
            edit(config, id, |hours| {
                if let Some(range) = &mut hours.range {
                    match end {
                        End::Start => range.start = time,
                        End::End => range.end = time,
                    }
                }
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_starts_with_office_hours_and_keeps_a_chosen_range() {
        let night = TimeRange {
            start: civil::time(22, 0, 0, 0),
            end: civil::time(2, 0, 0, 0),
        };

        assert_eq!(limited(None, true), Some(OFFICE_HOURS));
        assert_eq!(limited(Some(night), true), Some(night));
        assert_eq!(limited(Some(night), false), None);
    }
}
