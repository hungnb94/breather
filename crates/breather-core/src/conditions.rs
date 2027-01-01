//! What the Mac is doing, as far as the rules care.

use std::fmt;

use jiff::Timestamp;

use crate::config::{CalendarFilter, Condition, Config, Schedule};

/// The facts the conditions are tested against.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// The bundle id of the app in front.
    pub front_app: Option<String>,
    /// The bundle ids of the running apps that a rule asks about.
    pub running_apps: Vec<String>,
    pub full_screen: bool,
    pub screen_saver: bool,
    /// A Focus with the filter of Breather is on.
    pub focus: bool,
    pub events: Vec<CalendarEvent>,
}

/// An event the user takes part in, with its texts in composed form.
#[derive(Clone, PartialEq, Eq)]
pub struct CalendarEvent {
    /// The identifier of its calendar.
    pub calendar: String,
    pub title: String,
    pub location: String,
    pub notes: String,
    pub url: String,
    pub start: Timestamp,
    pub end: Timestamp,
}

// What the user has planned stays out of logs and panic messages.
impl fmt::Debug for CalendarEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CalendarEvent")
            .field("start", &self.start)
            .field("end", &self.end)
            .finish_non_exhaustive()
    }
}

/// What has to be watched for the enabled rules and breaks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Needs {
    pub front_app: bool,
    /// The bundle ids to look for among the running apps, sorted.
    pub apps: Vec<String>,
    pub full_screen: bool,
    pub screen_saver: bool,
    pub calendar: bool,
}

impl Snapshot {
    /// Whether `condition` holds at `now`. A script has to be asked instead,
    /// so it never holds here.
    pub fn meets(&self, condition: &Condition, now: Timestamp) -> bool {
        match condition {
            Condition::AppInFront { app } => {
                app.is_chosen() && self.front_app.as_ref() == Some(&app.bundle_id)
            }
            Condition::AppRunning { app } => {
                app.is_chosen() && self.running_apps.contains(&app.bundle_id)
            }
            Condition::FullScreen => self.full_screen,
            Condition::ScreenSaver => self.screen_saver,
            Condition::Focus => self.focus,
            Condition::CalendarEvent { filter } => self
                .events
                .iter()
                .any(|event| event.start <= now && now < event.end && filter.matches(event)),
            Condition::Script { .. } => false,
        }
    }
}

impl CalendarFilter {
    /// Whether the event is in one of the calendars and holds one of the
    /// keywords, in any case.
    pub fn matches(&self, event: &CalendarEvent) -> bool {
        if !self.calendars.is_empty() && !self.calendars.contains(&event.calendar) {
            return false;
        }
        let mut words = self
            .keywords
            .split(',')
            .map(str::trim)
            .filter(|word| !word.is_empty())
            .peekable();
        if words.peek().is_none() {
            return true;
        }
        let texts = [&event.title, &event.location, &event.notes, &event.url]
            .map(|text| text.to_lowercase());
        words.any(|word| {
            let word = word.to_lowercase();
            texts.iter().any(|text| text.contains(&word))
        })
    }
}

impl Config {
    pub fn needs(&self) -> Needs {
        let mut needs = Needs::default();
        for rule in self.rules.iter().filter(|rule| rule.enabled) {
            match &rule.condition {
                Condition::AppInFront { app } => needs.front_app |= app.is_chosen(),
                Condition::AppRunning { app } if app.is_chosen() => {
                    needs.apps.push(app.bundle_id.clone());
                }
                Condition::FullScreen => needs.full_screen = true,
                Condition::ScreenSaver => needs.screen_saver = true,
                Condition::CalendarEvent { .. } => needs.calendar = true,
                // The filter reports by itself, so nothing is watched for it.
                Condition::Focus | Condition::AppRunning { .. } | Condition::Script { .. } => {}
            }
        }
        needs.calendar |= self
            .breaks
            .iter()
            .any(|entry| entry.enabled && matches!(entry.schedule, Schedule::Calendar { .. }));
        needs.apps.sort_unstable();
        needs.apps.dedup();
        needs
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppRef, EventEdge};

    fn at(secs: i64) -> Timestamp {
        Timestamp::from_second(secs).unwrap()
    }

    fn app(bundle_id: &str) -> AppRef {
        AppRef {
            bundle_id: bundle_id.to_owned(),
            name: "App".to_owned(),
        }
    }

    fn event() -> CalendarEvent {
        CalendarEvent {
            calendar: "work".to_owned(),
            title: "Họp ĐỘI".to_owned(),
            location: "Room 4".to_owned(),
            notes: "bring notes".to_owned(),
            url: "https://meet.example/abc".to_owned(),
            start: at(100),
            end: at(200),
        }
    }

    fn filter(calendars: &[&str], keywords: &str) -> CalendarFilter {
        CalendarFilter {
            calendars: calendars.iter().map(|&id| id.to_owned()).collect(),
            keywords: keywords.to_owned(),
        }
    }

    #[test]
    fn a_keyword_is_found_in_any_text_and_any_case() {
        for keywords in ["", " , ", "đội", "ROOM", "Notes", "meet.example", "x, họp"] {
            assert!(filter(&[], keywords).matches(&event()), "{keywords:?}");
        }
        assert!(!filter(&[], "lunch").matches(&event()));
        assert!(filter(&["home", "work"], "").matches(&event()));
        assert!(!filter(&["home"], "họp").matches(&event()));
    }

    #[test]
    fn an_event_holds_from_its_start_until_its_end() {
        let snapshot = Snapshot {
            events: vec![event()],
            ..Snapshot::default()
        };
        let condition = Condition::CalendarEvent {
            filter: CalendarFilter::default(),
        };

        for (secs, holds) in [(99, false), (100, true), (199, true), (200, false)] {
            assert_eq!(snapshot.meets(&condition, at(secs)), holds, "{secs}");
        }
    }

    #[test]
    fn an_app_not_chosen_yet_matches_nothing() {
        let snapshot = Snapshot {
            front_app: Some(String::new()),
            running_apps: vec![String::new(), "a".to_owned()],
            ..Snapshot::default()
        };
        let running = |id| Condition::AppRunning { app: app(id) };

        assert!(!snapshot.meets(&Condition::AppInFront { app: app("") }, at(0)));
        assert!(!snapshot.meets(&running(""), at(0)));
        assert!(snapshot.meets(&running("a"), at(0)));
        assert!(!snapshot.meets(&running("b"), at(0)));
    }

    #[test]
    fn a_focus_rule_holds_while_the_filter_is_on_and_watches_nothing() {
        let mut snapshot = Snapshot::default();
        assert!(!snapshot.meets(&Condition::Focus, at(0)));
        snapshot.focus = true;
        assert!(snapshot.meets(&Condition::Focus, at(0)));

        let mut config = Config::default();
        config.add_rule(Condition::Focus);
        assert_eq!(config.needs(), Needs::default());
    }

    #[test]
    fn only_enabled_rules_are_watched_for() {
        let mut config = Config::default();
        assert_eq!(config.needs(), Needs::default());
        for id in ["b", "a", "b", ""] {
            config.add_rule(Condition::AppRunning { app: app(id) });
        }
        config.add_rule(Condition::AppInFront { app: app("c") });
        config.add_rule(Condition::FullScreen);
        let off = config.add_rule(Condition::ScreenSaver);
        config.rule_mut(off).unwrap().enabled = false;

        assert_eq!(
            config.needs(),
            Needs {
                front_app: true,
                apps: vec!["a".to_owned(), "b".to_owned()],
                full_screen: true,
                ..Needs::default()
            }
        );
    }

    #[test]
    fn an_enabled_calendar_break_watches_the_calendar() {
        let mut config = Config::default();
        config.breaks[0].schedule = Schedule::Calendar {
            filter: CalendarFilter::default(),
            at: EventEdge::End,
        };
        assert!(config.needs().calendar);

        config.breaks[0].enabled = false;
        assert!(!config.needs().calendar);
    }

    #[test]
    fn an_event_keeps_its_texts_out_of_the_debug_output() {
        let shown = format!("{:?}", event());

        for text in ["Họp", "Room", "bring", "meet.example"] {
            assert!(!shown.contains(text), "{shown}");
        }
    }
}
