//! What another app may ask of the breaks, and what it gets back.

use jiff::Timestamp;

use crate::config::BreakId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
        minutes: u32,
    },
    Skip,
    /// Without an id every break, without minutes until resumed.
    Pause {
        id: Option<BreakId>,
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

/// Why nothing was done.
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
