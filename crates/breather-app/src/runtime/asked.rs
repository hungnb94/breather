use std::rc::Rc;

use breather_core::ask::{Answer, Ask, Request};

use super::{Job, Runtime};
use crate::shortcuts::Reply;
use crate::system::clock;

impl Runtime {
    /// Does what Shortcuts or a Focus asks. The answer may come later, as a
    /// request waits like an event while effects run.
    pub fn asked(self: &Rc<Self>, request: Request, reply: Reply) {
        match request {
            Request::Focus { active } => {
                if let Some(conditions) = self.conditions.borrow_mut().as_mut() {
                    conditions.set_focus(active);
                }
                self.tick();
                reply.send(&Ok(Answer::Done), self.language.get());
            }
            Request::Engine(ask) => {
                self.tick();
                self.run(Job::Asked(ask, reply));
            }
        }
    }

    pub(super) fn answer(&self, ask: Ask, reply: Reply) {
        let (answer, effects) = self.engine.borrow_mut().respond(&clock::now(), ask);
        self.carry_out(effects);
        reply.send(&answer, self.language.get());
    }
}
