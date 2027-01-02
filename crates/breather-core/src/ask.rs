//! What another app may ask of the breaks, and what it gets back.

use std::ops::RangeInclusive;
use std::time::Duration;

use jiff::Timestamp;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use crate::config::BreakId;
use crate::i18n::{Key, Language};

/// Up to a week, for Shortcuts and for URLs.
pub(crate) const ASKED_MINUTES: RangeInclusive<u32> = 1..=7 * 24 * 60;

pub(crate) fn length_of(minutes: u32) -> Duration {
    Duration::from_secs(u64::from(minutes) * 60)
}

/// What arrives from outside the app, as a JSON object that `ask` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub enum Request {
    /// A Focus with the filter of Breather went on or off.
    Focus { active: bool },
    #[serde(untagged)]
    Engine(Ask),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub enum Ask {
    Breaks,
    Status {
        id: BreakId,
    },
    /// Without an id, the next break.
    Start {
        id: Option<BreakId>,
    },
    /// The running break, or else the next one.
    Postpone {
        #[serde(deserialize_with = "minutes")]
        minutes: u32,
    },
    Skip,
    /// Without an id every break, without minutes until resumed.
    Pause {
        id: Option<BreakId>,
        #[serde(default, deserialize_with = "optional_minutes")]
        minutes: Option<u32>,
    },
    Resume {
        id: Option<BreakId>,
    },
    Reset {
        id: Option<BreakId>,
    },
    DueIn {
        id: BreakId,
        #[serde(deserialize_with = "minutes")]
        minutes: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Done,
    Breaks(Vec<(BreakId, String)>),
    Status(BreakStatus),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreakStatus {
    pub name: String,
    pub enabled: bool,
    pub paused: bool,
    pub shown: bool,
    /// `None` while it is not counting towards a time.
    pub due: Option<Timestamp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Malformed,
    NotReady,
    MinutesOutOfRange,
    BreakGone,
    BreakOff,
    NoBreakShown,
    BreakOnScreen,
    Locked,
    NoneLeft,
    NotOffered,
    NothingScheduled,
    Paused,
    UserAway,
}

impl Refusal {
    pub fn text(self, language: Language) -> &'static str {
        language.text(match self {
            Self::Malformed => Key::RefusedMalformed,
            Self::NotReady => Key::RefusedNotReady,
            Self::MinutesOutOfRange => Key::RefusedMinutes,
            Self::BreakGone => Key::RefusedBreakGone,
            Self::BreakOff => Key::RefusedBreakOff,
            Self::NoBreakShown => Key::RefusedNoBreakShown,
            Self::BreakOnScreen => Key::RefusedBreakOnScreen,
            Self::Locked => Key::RefusedLocked,
            Self::NoneLeft => Key::RefusedNoneLeft,
            Self::NotOffered => Key::RefusedNotOffered,
            Self::NothingScheduled => Key::NothingScheduled,
            Self::Paused => Key::RefusedPaused,
            Self::UserAway => Key::RefusedUserAway,
        })
    }
}

impl Request {
    pub fn from_json(bytes: &[u8]) -> Result<Self, Refusal> {
        serde_json::from_slice(bytes).map_err(|_| Refusal::Malformed)
    }
}

/// The reply to a request, with a refusal said in `language`.
pub fn reply_json(answer: &Result<Answer, Refusal>, language: Language) -> String {
    let reply = match answer {
        Ok(Answer::Done) => json!({ "answer": "done" }),
        Ok(Answer::Breaks(breaks)) => {
            let listed: Vec<Value> = breaks
                .iter()
                .map(|(id, name)| json!({ "id": id.0, "name": name }))
                .collect();
            json!({ "answer": "breaks", "breaks": listed })
        }
        Ok(Answer::Status(status)) => json!({
            "answer": "status",
            "name": status.name,
            "enabled": status.enabled,
            "paused": status.paused,
            "shown": status.shown,
            "due": status.due.map(Timestamp::as_second),
        }),
        Err(refusal) => json!({ "answer": "refused", "reason": refusal.text(language) }),
    };
    reply.to_string()
}

// A number outside `u32` is still a number of minutes, to be refused as out of
// range rather than as unreadable.
fn minutes<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    i64::deserialize(deserializer).map(saturated)
}

fn optional_minutes<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    Option::<i64>::deserialize(deserializer).map(|minutes| minutes.map(saturated))
}

fn saturated(minutes: i64) -> u32 {
    u32::try_from(minutes.max(0)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(json: &str) -> Result<Request, Refusal> {
        Request::from_json(json.as_bytes())
    }

    #[test]
    fn every_request_is_read() {
        let id = BreakId(2);
        let some = Some(id);
        for (json, ask) in [
            (r#"{"ask":"breaks"}"#, Ask::Breaks),
            (r#"{"ask":"status","id":2}"#, Ask::Status { id }),
            (r#"{"ask":"start"}"#, Ask::Start { id: None }),
            (r#"{"ask":"start","id":2}"#, Ask::Start { id: some }),
            (
                r#"{"ask":"postpone","minutes":5}"#,
                Ask::Postpone { minutes: 5 },
            ),
            (r#"{"ask":"skip"}"#, Ask::Skip),
            (
                r#"{"ask":"pause","id":null,"minutes":null}"#,
                Ask::Pause {
                    id: None,
                    minutes: None,
                },
            ),
            (
                r#"{"ask":"pause","id":2,"minutes":9}"#,
                Ask::Pause {
                    id: some,
                    minutes: Some(9),
                },
            ),
            (r#"{"ask":"resume","id":2}"#, Ask::Resume { id: some }),
            (r#"{"ask":"reset"}"#, Ask::Reset { id: None }),
            (
                r#"{"ask":"due_in","id":2,"minutes":1}"#,
                Ask::DueIn { id, minutes: 1 },
            ),
        ] {
            assert_eq!(read(json), Ok(Request::Engine(ask)), "{json}");
        }
        assert_eq!(
            read(r#"{"ask":"focus","active":true}"#),
            Ok(Request::Focus { active: true })
        );
    }

    #[test]
    fn minutes_of_any_size_stay_minutes() {
        for (given, minutes) in [("-1", 0), ("5000000000", u32::MAX)] {
            let json = format!(r#"{{"ask":"postpone","minutes":{given}}}"#);

            let read = read(&json);

            assert_eq!(read, Ok(Request::Engine(Ask::Postpone { minutes })));
        }
    }

    #[test]
    fn what_cannot_be_read_is_refused() {
        for json in [
            "",
            "null",
            "[]",
            "{}",
            "{\"ask\":",
            r#"{"ask":"dance"}"#,
            r#"{"ask":"status"}"#,
            r#"{"ask":"status","id":"2"}"#,
            r#"{"ask":"postpone","minutes":1.5}"#,
            r#"{"ask":"focus"}"#,
        ] {
            assert_eq!(read(json), Err(Refusal::Malformed), "{json}");
        }
        assert_eq!(Request::from_json(&[0xff, 0xfe]), Err(Refusal::Malformed));
    }

    #[test]
    fn a_reply_says_what_was_found_or_why_nothing_was_done() {
        let replied = |answer| {
            let json = reply_json(&answer, Language::Vietnamese);
            serde_json::from_str::<Value>(&json).unwrap()
        };
        let status = BreakStatus {
            name: "a\"b".to_owned(),
            enabled: true,
            paused: false,
            shown: false,
            due: Timestamp::from_second(60).ok(),
        };

        assert_eq!(replied(Ok(Answer::Done)), json!({ "answer": "done" }));
        assert_eq!(
            replied(Ok(Answer::Breaks(vec![(BreakId(1), "a".to_owned())]))),
            json!({ "answer": "breaks", "breaks": [{ "id": 1, "name": "a" }] })
        );
        assert_eq!(
            replied(Ok(Answer::Status(status))),
            json!({
                "answer": "status", "name": "a\"b", "enabled": true,
                "paused": false, "shown": false, "due": 60,
            })
        );
        assert_eq!(
            replied(Err(Refusal::BreakGone)),
            json!({
                "answer": "refused",
                "reason": Refusal::BreakGone.text(Language::Vietnamese),
            })
        );
    }
}
