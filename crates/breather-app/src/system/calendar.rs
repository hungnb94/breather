//! The events of the user's calendars, read on a thread of their own. Nothing
//! of them is written anywhere.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, SystemTime};

use block2::RcBlock;
use breather_core::conditions::CalendarEvent;
use jiff::Timestamp;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::Bool;
use objc2::{MainThreadMarker, msg_send};
use objc2_event_kit::{
    EKAuthorizationStatus, EKEntityType, EKEvent, EKEventStatus, EKEventStore,
    EKEventStoreChangedNotification, EKParticipantStatus,
};
use objc2_foundation::{NSBundle, NSDate, NSError, NSNotificationCenter, NSString};

use super::post_on_main;
use super::presence::Observer;

/// Posted on the main thread when the events were read.
pub const CALENDAR_READ: &str = "io.github.hungnb94.breather.calendarRead";

/// How far ahead events are read.
const AHEAD: Duration = Duration::from_secs(48 * 3600);
/// After this long the window has moved enough to be read again.
const READ_AGAIN: Duration = Duration::from_secs(24 * 3600);

/// Whether the events may be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// macOS has not asked the user yet.
    NotAsked,
    Granted,
    /// Refused, restricted, or only allowed to add events.
    Refused,
    /// Without the texts of a bundle's Info.plist macOS ends the process that
    /// asks.
    NotInBundle,
}

pub fn access() -> Access {
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        return Access::NotInBundle;
    }
    // SAFETY: a class method that takes a plain value.
    let status = unsafe { EKEventStore::authorizationStatusForEntityType(EKEntityType::Event) };
    access_of(status)
}

fn access_of(status: EKAuthorizationStatus) -> Access {
    match status {
        EKAuthorizationStatus::NotDetermined => Access::NotAsked,
        EKAuthorizationStatus::FullAccess => Access::Granted,
        _ => Access::Refused,
    }
}

/// A calendar as the user picks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarInfo {
    pub id: String,
    /// Its name and that of its account.
    pub title: String,
}

/// What Settings shows about the calendars.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub access: Access,
    /// Empty until they were read.
    pub calendars: Vec<CalendarInfo>,
}

#[derive(Default)]
struct Reading {
    events: Vec<CalendarEvent>,
    calendars: Vec<CalendarInfo>,
}

enum Job {
    Read,
    /// Let macOS ask the user, which it does only once. The sender brings the
    /// read that follows the answer.
    Ask(Sender<Job>),
}

/// The calendar thread, which ends when this is dropped.
pub struct Calendar {
    jobs: Sender<Job>,
    read: Receiver<Reading>,
    calendars: Vec<CalendarInfo>,
    read_at: SystemTime,
    /// Reads again when the calendars change.
    _changed: Observer,
}

impl Calendar {
    /// Starts the thread and the first read. Never asks for permission.
    pub fn watch(mtm: MainThreadMarker) -> Self {
        let (jobs, taken) = mpsc::channel();
        let (results, read) = mpsc::channel();
        thread::spawn(move || serve(taken, &results));
        let again = jobs.clone();
        let changed = Observer::on_main_queue(
            mtm,
            &NSNotificationCenter::defaultCenter(),
            // SAFETY: a constant that EventKit initialises before any code of
            // the process runs.
            unsafe { EKEventStoreChangedNotification },
            move || drop(again.send(Job::Read)),
        );
        let mut calendar = Self {
            jobs,
            read,
            calendars: Vec::new(),
            read_at: SystemTime::UNIX_EPOCH,
            _changed: changed,
        };
        calendar.refresh();
        calendar
    }

    pub fn refresh(&mut self) {
        self.read_at = SystemTime::now();
        // The thread ends only after `jobs` is dropped.
        let _ = self.jobs.send(Job::Read);
    }

    pub fn ask(&self) {
        let _ = self.jobs.send(Job::Ask(self.jobs.clone()));
    }

    /// The calendars of the latest read taken.
    pub fn calendars(&self) -> &[CalendarInfo] {
        &self.calendars
    }

    /// The events of the latest read since the last call.
    pub fn take(&mut self) -> Option<Vec<CalendarEvent>> {
        if is_stale(self.read_at, SystemTime::now()) {
            self.refresh();
        }
        let latest = self.read.try_iter().last()?;
        self.calendars = latest.calendars;
        Some(latest.events)
    }
}

/// Also true when the clock was set back to before the read.
fn is_stale(read_at: SystemTime, now: SystemTime) -> bool {
    now.duration_since(read_at)
        .map_or(true, |age| age >= READ_AGAIN)
}

fn serve(jobs: Receiver<Job>, results: &Sender<Reading>) {
    let mut store: Option<Retained<EKEventStore>> = None;
    let mut granted = false;
    let mut next = None;
    while let Some(job) = next.take().or_else(|| jobs.recv().ok()) {
        if matches!(job, Job::Read) {
            next = after_reads(&jobs);
        }
        let open = autoreleasepool(|_| {
            let access = access();
            if access == Access::NotInBundle {
                return results.send(Reading::default()).is_ok();
            }
            // SAFETY: `init` takes no arguments; the store stays on this thread.
            let store = store.get_or_insert_with(|| unsafe { EKEventStore::new() });
            match job {
                Job::Ask(again) => {
                    ask(store, again);
                    true
                }
                Job::Read => {
                    let now_granted = access == Access::Granted;
                    if now_granted && !granted {
                        // A store made before the permission sees nothing.
                        // SAFETY: nothing read from the store is kept.
                        unsafe { store.reset() };
                    }
                    granted = now_granted;
                    let reading = if granted {
                        Reading {
                            events: read(store),
                            calendars: calendars(store),
                        }
                    } else {
                        Reading::default()
                    };
                    results.send(reading).is_ok()
                }
            }
        });
        if !open {
            break;
        }
        post_on_main(CALENDAR_READ);
    }
}

/// Takes the reads that wait already, as one read answers them all, and returns
/// the job behind them. A sync of the calendars tells of many changes at once.
fn after_reads(jobs: &Receiver<Job>) -> Option<Job> {
    jobs.try_iter().find(|job| !matches!(job, Job::Read))
}

fn ask(store: &EKEventStore, again: Sender<Job>) {
    // The answer shows in `access`; a refusal needs no other handling.
    let answered = RcBlock::new(move |_: Bool, _: *mut NSError| {
        let _ = again.send(Job::Read);
    });
    // SAFETY: the block is copied by EventKit and captures only a sender, which
    // may be used from any queue.
    unsafe { store.requestFullAccessToEventsWithCompletion(RcBlock::as_ptr(&answered)) };
}

fn read(store: &EKEventStore) -> Vec<CalendarEvent> {
    let now = NSDate::now();
    let end = NSDate::dateWithTimeIntervalSinceNow(AHEAD.as_secs_f64());
    // SAFETY: both dates live during the call, and no calendars mean all.
    let found = unsafe {
        let predicate = store.predicateForEventsWithStartDate_endDate_calendars(&now, &end, None);
        store.eventsMatchingPredicate(&predicate)
    };
    found
        .iter()
        .filter_map(|event| taken_part_in(&event))
        .collect()
}

/// Every calendar that holds events, by title.
fn calendars(store: &EKEventStore) -> Vec<CalendarInfo> {
    // SAFETY: plain getters of calendars their store still holds.
    let mut found: Vec<CalendarInfo> = unsafe {
        let calendars = store.calendarsForEntityType(EKEntityType::Event);
        calendars
            .iter()
            .map(|calendar| {
                let name = calendar.title().to_string();
                let title = match calendar.source() {
                    Some(source) => format!("{name} ({})", source.title()),
                    None => name,
                };
                CalendarInfo {
                    id: calendar.calendarIdentifier().to_string(),
                    title,
                }
            })
            .collect()
    };
    found.sort_by_cached_key(|calendar| calendar.title.to_lowercase());
    found
}

/// An event that stands for time the user is busy with it.
fn counts(all_day: bool, canceled: bool, declined: bool) -> bool {
    !(all_day || canceled || declined)
}

fn taken_part_in(event: &EKEvent) -> Option<CalendarEvent> {
    // SAFETY: plain getters of an event its store still holds.
    unsafe {
        let declined = event.attendees().is_some_and(|attendees| {
            attendees.iter().any(|attendee| {
                attendee.isCurrentUser()
                    && attendee.participantStatus() == EKParticipantStatus::Declined
            })
        });
        let canceled = event.status() == EKEventStatus::Canceled;
        if !counts(event.isAllDay(), canceled, declined) {
            return None;
        }
        // The header leaves the nullability of these three open, and the
        // bindings panic on nil.
        let title: Option<Retained<NSString>> = msg_send![event, title];
        let start: Option<Retained<NSDate>> = msg_send![event, startDate];
        let end: Option<Retained<NSDate>> = msg_send![event, endDate];
        let (start, end) = span(start, end)?;
        Some(CalendarEvent {
            calendar: event.calendar()?.calendarIdentifier().to_string(),
            title: text_of(title),
            location: text_of(event.location()),
            notes: text_of(event.notes()),
            url: text_of(event.URL().and_then(|url| url.absoluteString())),
            start,
            end,
        })
    }
}

/// The form keywords are compared in, so that an accented letter matches
/// however it was typed.
pub fn composed(text: &NSString) -> String {
    text.precomposedStringWithCanonicalMapping().to_string()
}

/// Empty for a text the event does not have.
fn text_of(field: Option<Retained<NSString>>) -> String {
    field.map_or_else(String::new, |text| composed(&text))
}

/// `None` without both times, as such an event can time nothing.
fn span(
    start: Option<Retained<NSDate>>,
    end: Option<Retained<NSDate>>,
) -> Option<(Timestamp, Timestamp)> {
    let (start, end) = (start?, end?);
    Some((timestamp(&start)?, timestamp(&end)?))
}

fn timestamp(date: &NSDate) -> Option<Timestamp> {
    Timestamp::from_second(date.timeIntervalSince1970() as i64).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_that_wait_are_done_as_one() {
        let (sender, jobs) = mpsc::channel();
        for job in [Job::Read, Job::Read, Job::Ask(sender.clone()), Job::Read] {
            sender.send(job).unwrap();
        }

        assert!(matches!(after_reads(&jobs), Some(Job::Ask(_))));
        assert!(after_reads(&jobs).is_none());
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn only_full_access_lets_the_events_be_read() {
        for (status, access) in [
            (EKAuthorizationStatus::NotDetermined, Access::NotAsked),
            (EKAuthorizationStatus::Restricted, Access::Refused),
            (EKAuthorizationStatus::Denied, Access::Refused),
            (EKAuthorizationStatus::FullAccess, Access::Granted),
            (EKAuthorizationStatus::WriteOnly, Access::Refused),
        ] {
            assert_eq!(access_of(status), access, "{status:?}");
        }
    }

    #[test]
    fn a_test_is_not_in_a_bundle_and_never_asks() {
        assert_eq!(access(), Access::NotInBundle);
    }

    #[test]
    fn whole_day_canceled_and_declined_events_do_not_count() {
        assert!(counts(false, false, false));
        for (all_day, canceled, declined) in [
            (true, false, false),
            (false, true, false),
            (false, false, true),
        ] {
            assert!(!counts(all_day, canceled, declined));
        }
    }

    #[test]
    fn an_event_without_a_title_or_a_time_is_read_without_a_panic() {
        let date = || Some(NSDate::dateWithTimeIntervalSince1970(60.0));
        let minute = Timestamp::from_second(60).unwrap();

        assert_eq!(text_of(None), "");
        assert_eq!(span(date(), date()), Some((minute, minute)));
        assert_eq!(span(None, date()), None);
        assert_eq!(span(date(), None), None);
    }

    #[test]
    fn texts_are_composed() {
        let decomposed = NSString::from_str("Ho\u{323}p");

        assert_eq!(composed(&decomposed), "H\u{1ecd}p");
    }

    #[test]
    fn a_read_is_renewed_after_a_day_or_a_clock_set_back() {
        let read_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let after = |secs| read_at + Duration::from_secs(secs);

        assert!(!is_stale(read_at, after(0)));
        assert!(!is_stale(read_at, after(24 * 3600 - 1)));
        assert!(is_stale(read_at, after(24 * 3600)));
        assert!(is_stale(read_at, read_at - Duration::from_secs(1)));
    }
}
