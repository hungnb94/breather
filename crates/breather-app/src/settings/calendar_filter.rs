//! Which events of which calendars count.

use std::rc::Weak;

use breather_core::config::{BreakId, CalendarFilter, Condition, Config, RuleId, Schedule};
use breather_core::i18n::Key;
use objc2_app_kit::{NSAccessibility, NSWorkspace};
use objc2_foundation::{NSString, NSURL, ns_string};

use super::form::Form;
use crate::runtime::Runtime;
use crate::system::calendar::{self, Access};

/// What the filter belongs to.
#[derive(Debug, Clone, Copy)]
pub enum Owner {
    Rule(RuleId),
    /// The calendar schedule of a break.
    Break(BreakId),
}

fn filter_of(config: &Config, owner: Owner) -> Option<&CalendarFilter> {
    match owner {
        Owner::Rule(id) => match &config.rules.iter().find(|rule| rule.id == id)?.condition {
            Condition::CalendarEvent { filter } => Some(filter),
            _ => None,
        },
        Owner::Break(id) => match &config.break_by_id(id)?.schedule {
            Schedule::Calendar { filter, .. } => Some(filter),
            _ => None,
        },
    }
}

fn edit(config: &mut Config, owner: Owner, change: impl FnOnce(&mut CalendarFilter)) {
    match owner {
        Owner::Rule(id) => {
            if let Some(rule) = config.rule_mut(id)
                && let Condition::CalendarEvent { filter } = &mut rule.condition
            {
                change(filter);
            }
        }
        Owner::Break(id) => {
            if let Some(entry) = config.break_mut(id)
                && let Schedule::Calendar { filter, .. } = &mut entry.schedule
            {
                change(filter);
            }
        }
    }
}

fn check(filter: &mut CalendarFilter, calendar: &str, on: bool) {
    filter.calendars.retain(|id| id != calendar);
    if on {
        filter.calendars.push(calendar.to_owned());
    }
}

/// The reason the events are not read, and what can be done about it.
fn reason(access: Access) -> Option<(Key, Option<Key>)> {
    match access {
        Access::Granted => None,
        Access::NotAsked => Some((Key::CalendarNotAsked, Some(Key::AllowCalendarAccess))),
        Access::Refused => Some((Key::CalendarRefused, Some(Key::OpenSystemSettings))),
        Access::NotInBundle => Some((Key::CalendarNotInBundle, None)),
    }
}

fn open_privacy_settings() {
    let page =
        ns_string!("x-apple.systempreferences:com.apple.preference.security?Privacy_Calendars");
    if let Some(url) = NSURL::URLWithString(page) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// `name` sets the controls apart for VoiceOver.
pub fn rows(
    form: &mut Form<'_>,
    config: &Config,
    owner: Owner,
    name: &str,
    runtime: &Weak<Runtime>,
) {
    let (Some(filter), Some(running)) = (filter_of(config, owner), runtime.upgrade()) else {
        return;
    };
    let status = running.calendar_status();
    access_rows(form, status.access, name, runtime);

    let label = form.text_of(Key::Calendars);
    let missing: Vec<&String> = filter
        .calendars
        .iter()
        .filter(|&id| status.calendars.iter().all(|known| known.id != *id))
        .collect();
    let unknown = form.text_of(Key::UnknownCalendar);
    let listed = status
        .calendars
        .iter()
        .map(|known| (&known.id, known.title.as_str()))
        .chain(missing.into_iter().map(|id| (id, unknown)));
    let mut first = label;
    for (id, title) in listed {
        let on = filter.calendars.contains(id);
        let id = id.clone();
        let checkbox = form.inline_checkbox(title, on, move |on, config| {
            edit(config, owner, |filter| check(filter, &id, on));
        });
        let spoken = NSString::from_str(&format!("{name}: {label}: {title}"));
        checkbox.setAccessibilityLabel(Some(&spoken));
        form.row(std::mem::take(&mut first), &[&checkbox]);
    }
    form.wrapping_note(Key::CalendarsNote);

    let label = form.text_of(Key::Keywords);
    let field = form.field(
        &format!("{name}: {label}"),
        320.0,
        move |config| filter_of(config, owner).map(|filter| filter.keywords.clone()),
        config,
        move |typed, config| {
            let typed = calendar::composed(&NSString::from_str(typed));
            edit(config, owner, |filter| filter.keywords = typed);
        },
    );
    form.row(label, &[&field]);
    form.wrapping_note(Key::KeywordsNote);
    form.calendar = Some(status);
}

fn access_rows(form: &mut Form<'_>, access: Access, name: &str, runtime: &Weak<Runtime>) {
    let Some((why, remedy)) = reason(access) else {
        return;
    };
    let why = form.text_of(why).to_owned();
    form.failure_line(Some(why));
    let Some(remedy) = remedy else {
        return;
    };
    let runtime = runtime.clone();
    let title = form.text_of(remedy);
    let button = form.button(title, &format!("{name}: {title}"), true, move |_| {
        if access == Access::Refused {
            open_privacy_settings();
        } else if let Some(runtime) = runtime.upgrade() {
            runtime.ask_for_calendar();
        }
    });
    form.row("", &[&button]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calendar_is_checked_once_and_unchecked() {
        let mut filter = CalendarFilter::default();

        check(&mut filter, "work", true);
        check(&mut filter, "work", true);
        check(&mut filter, "home", true);
        check(&mut filter, "work", false);

        assert_eq!(filter.calendars, ["home"]);
    }

    #[test]
    fn a_reason_shows_unless_the_events_can_be_read() {
        assert_eq!(reason(Access::Granted), None);
        assert_eq!(
            reason(Access::Refused),
            Some((Key::CalendarRefused, Some(Key::OpenSystemSettings)))
        );
        assert!(reason(Access::NotAsked).is_some());
        assert!(reason(Access::NotInBundle).is_some_and(|(_, remedy)| remedy.is_none()));
    }

    #[test]
    fn only_the_calendar_condition_of_a_rule_has_a_filter() {
        let mut config = Config::default();
        let calendar = config.add_rule(Condition::CalendarEvent {
            filter: CalendarFilter::default(),
        });
        let other = config.add_rule(Condition::FullScreen);

        edit(&mut config, Owner::Rule(calendar), |filter| {
            filter.keywords = "call".to_owned();
        });

        let keywords = |id| filter_of(&config, Owner::Rule(id)).map(|f| f.keywords.as_str());
        assert_eq!(keywords(calendar), Some("call"));
        assert_eq!(keywords(other), None);
    }
}
