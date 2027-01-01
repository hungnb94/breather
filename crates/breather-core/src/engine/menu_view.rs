use std::time::Duration;

use jiff::ZonedDateTime;

use super::{Engine, until};
use crate::config::BreakId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// The list of breaks is empty.
    NoBreaks,
    /// `None` until the user resumes.
    Paused {
        remaining: Option<Duration>,
    },
    OnBreak {
        name: String,
        remaining: Duration,
    },
    Next {
        name: String,
        remaining: Duration,
    },
    /// No enabled break has a time ahead.
    NothingScheduled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuView {
    pub status: Status,
    /// The breaks that can be started now, in list order.
    pub startable: Vec<(BreakId, String)>,
    pub can_postpone_next: bool,
    pub can_skip_next: bool,
}

impl Engine {
    pub(super) fn menu_view(&self, now: &ZonedDateTime) -> MenuView {
        let next = self.next_index().filter(|_| self.running.is_none());
        MenuView {
            status: self.status(now),
            startable: self
                .config
                .breaks
                .iter()
                .filter(|entry| entry.enabled && self.running.is_none())
                .map(|entry| (entry.id, entry.name.clone()))
                .collect(),
            can_postpone_next: next.is_some_and(|index| self.may_postpone(index, now)),
            can_skip_next: next.is_some_and(|index| self.may_skip(index, now)),
        }
    }

    fn status(&self, now: &ZonedDateTime) -> Status {
        let now = now.timestamp();
        if self.config.breaks.is_empty() {
            return Status::NoBreaks;
        }
        if let Some(running) = self.running
            && let Some(entry) = self.config.break_by_id(running.id)
        {
            return Status::OnBreak {
                name: entry.name.clone(),
                remaining: until(now, running.ends),
            };
        }
        if let Some(pause) = self.pause {
            return Status::Paused {
                remaining: pause.until.map(|end| until(now, end)),
            };
        }
        self.next_index()
            .and_then(|index| {
                let due = self.slots[index].due?;
                Some(Status::Next {
                    name: self.config.breaks[index].name.clone(),
                    remaining: until(now, due),
                })
            })
            .unwrap_or(Status::NothingScheduled)
    }
}
