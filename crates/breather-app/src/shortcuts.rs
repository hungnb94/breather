//! Where the Shortcuts app and the Focus settings of macOS reach Breather. The
//! Swift code in `shortcuts/` calls `breather_ask`, declared in `breather.h`.

use std::cell::RefCell;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use breather_core::ask::{Answer, Refusal, Request, reply_json};
use breather_core::i18n::Language;
use objc2::MainThreadMarker;

use crate::system;

type Answered = unsafe extern "C" fn(context: *mut c_void, bytes: *const u8, len: usize);
type Handler = Rc<dyn Fn(Request, Reply)>;

/// Answers exactly once: dropped unsent, also by a panic, it says that the app
/// is not ready. Whoever asked would wait forever without an answer.
pub struct Reply {
    context: *mut c_void,
    /// `None` once it was called.
    answered: Option<Answered>,
}

impl Reply {
    pub fn send(mut self, answer: &Result<Answer, Refusal>, language: Language) {
        self.deliver(answer, language);
    }

    fn deliver(&mut self, answer: &Result<Answer, Refusal>, language: Language) {
        let Some(answered) = self.answered.take() else {
            return;
        };
        let json = reply_json(answer, language);
        // SAFETY: the caller of `breather_ask` promised that `answered` can be
        // called once with `context`. `json` outlives the call.
        unsafe { answered(self.context, json.as_ptr(), json.len()) };
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        if self.answered.is_some() {
            self.deliver(&Err(Refusal::NotReady), system_language());
        }
    }
}

enum Desk {
    /// macOS can start the app to run an action, which then asks before the
    /// configuration is loaded.
    Waiting(Vec<(Request, Reply)>),
    Open(Handler),
    Closed,
}

thread_local! {
    /// Only the one of the main thread is used.
    static DESK: RefCell<Desk> = const { RefCell::new(Desk::Waiting(Vec::new())) };
}

#[cfg(feature = "shortcuts")]
// SAFETY: the signature is the one in `shortcuts/Bridge.swift`. It only starts a
// task, so no call of it can be unsound.
unsafe extern "C" {
    safe fn breather_report_focus();
}

/// Hands `handler` every request that waited and those to come. Whether a Focus
/// is on already comes soon after, as a request of its own.
pub fn open(handler: impl Fn(Request, Reply) + 'static) {
    DESK.with(|desk| open_desk(desk, Rc::new(handler)));
    #[cfg(feature = "shortcuts")]
    breather_report_focus();
}

/// Refuses every request that waits and those to come.
pub fn close() {
    DESK.with(|desk| drop(desk.replace(Desk::Closed)));
}

fn open_desk(desk: &RefCell<Desk>, handler: Handler) {
    let before = desk.replace(Desk::Open(Rc::clone(&handler)));
    if let Desk::Waiting(waiting) = before {
        for (request, reply) in waiting {
            handler(request, reply);
        }
    }
}

fn receive(desk: &RefCell<Desk>, request: Request, reply: Reply) {
    // The desk is not borrowed while the handler runs, as more can be asked
    // meanwhile.
    let handler = match &mut *desk.borrow_mut() {
        Desk::Waiting(waiting) => {
            waiting.push((request, reply));
            return;
        }
        Desk::Open(handler) => Rc::clone(handler),
        Desk::Closed => return,
    };
    handler(request, reply);
}

fn system_language() -> Language {
    Language::resolve(None, &system::preferred_languages())
}

/// # Safety
///
/// `bytes` is null or points to `len` bytes that can be read.
unsafe fn read(bytes: *const u8, len: usize) -> Result<Request, Refusal> {
    if bytes.is_null() || isize::try_from(len).is_err() {
        return Err(Refusal::Malformed);
    }
    // SAFETY: not null and not too long, as checked; the rest is promised by
    // the caller.
    Request::from_json(unsafe { std::slice::from_raw_parts(bytes, len) })
}

/// Takes a request as JSON and calls `answered` exactly once with `context` and
/// the reply, which is only valid during that call. Off the main thread the
/// request is refused.
///
/// # Safety
///
/// `request` is null or points to `len` bytes that can be read during the call.
/// `answered` can be called once with `context`, now or later.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn breather_ask(
    request: *const u8,
    len: usize,
    context: *mut c_void,
    answered: Option<Answered>,
) {
    let reply = Reply { context, answered };
    let handled = catch_unwind(AssertUnwindSafe(move || {
        if MainThreadMarker::new().is_none() {
            return;
        }
        // SAFETY: promised by the caller.
        match unsafe { read(request, len) } {
            Ok(request) => DESK.with(|desk| receive(desk, request, reply)),
            Err(refusal) => reply.send(&Err(refusal), system_language()),
        }
    }));
    if handled.is_err() {
        eprintln!("a request from Shortcuts or a Focus failed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use breather_core::ask::Ask;

    type Replies = RefCell<Vec<String>>;

    unsafe extern "C" fn note(context: *mut c_void, bytes: *const u8, len: usize) {
        // SAFETY: every test passes its own `Replies`, and the reply is valid
        // during this call.
        let (replies, bytes) = unsafe {
            (
                &*context.cast::<Replies>().cast_const(),
                std::slice::from_raw_parts(bytes, len),
            )
        };
        let reply = String::from_utf8(bytes.to_vec()).unwrap();
        replies.borrow_mut().push(reply);
    }

    fn context(replies: &Replies) -> *mut c_void {
        std::ptr::from_ref(replies).cast_mut().cast()
    }

    fn reply_to(replies: &Replies) -> Reply {
        Reply {
            context: context(replies),
            answered: Some(note),
        }
    }

    fn refused(refusal: Refusal) -> String {
        reply_json(&Err(refusal), system_language())
    }

    fn done() -> String {
        reply_json(&Ok(Answer::Done), Language::English)
    }

    const SKIP: Request = Request::Engine(Ask::Skip);
    const FOCUS: Request = Request::Focus { active: true };

    #[test]
    fn a_reply_is_given_once_whether_sent_dropped_or_lost_in_a_panic() {
        let replies = Replies::default();

        reply_to(&replies).send(&Ok(Answer::Done), Language::English);
        drop(reply_to(&replies));
        let reply = reply_to(&replies);
        let panicked = catch_unwind(AssertUnwindSafe(move || {
            let _reply = reply;
            panic!("expected by the test");
        }));

        assert!(panicked.is_err());
        let not_ready = refused(Refusal::NotReady);
        assert_eq!(*replies.borrow(), [done(), not_ready.clone(), not_ready]);
    }

    #[test]
    fn requests_wait_in_order_until_the_app_is_ready() {
        let replies = Replies::default();
        let desk = RefCell::new(Desk::Waiting(Vec::new()));
        receive(&desk, SKIP, reply_to(&replies));
        receive(&desk, FOCUS, reply_to(&replies));
        assert!(replies.borrow().is_empty());

        let seen = Rc::new(RefCell::new(Vec::new()));
        let handled = Rc::clone(&seen);
        open_desk(
            &desk,
            Rc::new(move |request, reply| {
                handled.borrow_mut().push(request);
                reply.send(&Ok(Answer::Done), Language::English);
            }),
        );
        receive(&desk, SKIP, reply_to(&replies));

        assert_eq!(*seen.borrow(), [SKIP, FOCUS, SKIP]);
        assert_eq!(*replies.borrow(), [done(), done(), done()]);
    }

    #[test]
    fn a_closed_app_refuses_what_waits_and_what_comes() {
        let replies = Replies::default();
        let desk = RefCell::new(Desk::Waiting(Vec::new()));
        receive(&desk, SKIP, reply_to(&replies));

        drop(desk.replace(Desk::Closed));
        receive(&desk, SKIP, reply_to(&replies));

        let not_ready = refused(Refusal::NotReady);
        assert_eq!(*replies.borrow(), [not_ready.clone(), not_ready]);
    }

    #[test]
    fn bytes_that_cannot_be_read_are_refused() {
        let json = br#"{"ask":"skip"}"#;
        // SAFETY: each pointer is null or points to `len` bytes, except for the
        // length that is refused before anything is read.
        unsafe {
            assert_eq!(read(json.as_ptr(), json.len()), Ok(SKIP));
            for (bytes, len) in [
                (std::ptr::null(), 4),
                (json.as_ptr(), 0),
                (json.as_ptr(), usize::MAX),
            ] {
                assert_eq!(read(bytes, len), Err(Refusal::Malformed));
            }
        }
    }

    #[test]
    fn a_request_off_the_main_thread_is_refused_at_once() {
        let replies = Replies::default();
        let json = br#"{"ask":"skip"}"#;

        // SAFETY: `json` and `replies` outlive the call, which answers at once.
        unsafe { breather_ask(json.as_ptr(), json.len(), context(&replies), Some(note)) };
        // SAFETY: nothing is read or called.
        unsafe { breather_ask(std::ptr::null(), 0, std::ptr::null_mut(), None) };

        assert_eq!(*replies.borrow(), [refused(Refusal::NotReady)]);
    }
}
