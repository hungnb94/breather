//! The events of the user's calendars, read on a thread of their own. Nothing
//! of them is written anywhere.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, SystemTime};

use block2::RcBlock;
use breather_core::conditions::CalendarEvent;
use jiff::Timestamp;
use objc2::MainThreadMarker;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::Bool;
use objc2_event_kit::{
    EKAuthorizationStatus, EKEntityType, EKEvent, EKEventStatus, EKEventStore,
    EKEventStoreChangedNotification, EKParticipantStatus,
};
use objc2_foundation::{NSBundle, NSDate, NSError, NSNotificationCenter, NSString};

use super::post_on_main;
use super::presence::Observer;

/// Posted on the main thread when the events were read.
pub const CALENDAR_READ: &str = "local.breather.Breather.calendarRead";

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

enum Job {
    Read,
    /// Let macOS ask the user, which it does only once. The sender brings the
    /// read that follows the answer.
    Ask(Sender<Job>),
}

/// The calendar thread, which ends when this is dropped.
pub struct Calendar {
    jobs: Sender<Job>,
    read: Receiver<Vec<CalendarEvent>>,
    read_at: SystemTime,
    /// Reads again when the calendars change.
    _changed: Observer,
}

impl Calendar {
    /// Starts the thread and the first read. Never asks for permission.
    pub fn watch(mtm: MainThreadMarker) -> Self {
        let (jobs, taken) = mpsc::channel();
        let (events, read) = mpsc::channel();
        thread::spawn(move || serve(taken, &events));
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

    /// The events of the latest read since the last call.
    pub fn take(&mut self) -> Option<Vec<CalendarEvent>> {
        if is_stale(self.read_at, SystemTime::now()) {
            self.refresh();
        }
        self.read.try_iter().last()
    }
}

/// Also true when the clock was set back to before the read.
fn is_stale(read_at: SystemTime, now: SystemTime) -> bool {
    now.duration_since(read_at)
        .map_or(true, |age| age >= READ_AGAIN)
}

fn serve(jobs: Receiver<Job>, events: &Sender<Vec<CalendarEvent>>) {
    let mut store: Option<Retained<EKEventStore>> = None;
    let mut granted = false;
    for job in jobs {
        let open = autoreleasepool(|_| {
            let access = access();
            if access == Access::NotInBundle {
                return events.send(Vec::new()).is_ok();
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
                    let read = if granted { read(store) } else { Vec::new() };
                    events.send(read).is_ok()
                }
            }
        });
        if !open {
            break;
        }
        post_on_main(CALENDAR_READ);
    }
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
        Some(CalendarEvent {
            calendar: event.calendar()?.calendarIdentifier().to_string(),
            title: composed(&event.title()),
            location: event.location().map_or_else(String::new, |s| composed(&s)),
            notes: event.notes().map_or_else(String::new, |s| composed(&s)),
            url: event
                .URL()
                .and_then(|url| url.absoluteString())
                .map_or_else(String::new, |s| composed(&s)),
            start: timestamp(&event.startDate())?,
            end: timestamp(&event.endDate())?,
        })
    }
}

/// The form keywords are compared in, so that an accented letter matches
/// however it was typed.
fn composed(text: &NSString) -> String {
    text.precomposedStringWithCanonicalMapping().to_string()
}

fn timestamp(date: &NSDate) -> Option<Timestamp> {
    Timestamp::from_second(date.timeIntervalSince1970() as i64).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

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
