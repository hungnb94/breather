//! Carries out the actions the break rules ask for. An action that fails never
//! holds the break up; its failure is kept for the Settings window.

mod failure;
mod flash;
mod notifications;
mod report;
mod script;
mod sound;
mod speech;
mod volume;

use std::cell::RefCell;
use std::collections::HashMap;
use std::process::Command;
use std::time::Duration;

use breather_core::config::{ActionId, ActionKind, BreakId, Config, RuleId};
use breather_core::engine::{ActionRun, SCRIPT_LIMIT};
use breather_core::i18n::Language;
use objc2::MainThreadMarker;

pub use failure::Failure;
use flash::Flash;
use notifications::Notifications;
use report::Reports;
pub use script::ScriptAnswer;
use script::{Answers, Processes};
use sound::Sounds;
use speech::Speech;
use volume::Volume;

/// One action of one break.
pub type ActionKey = (BreakId, ActionId);

/// Posted on the main thread when an action failed after `run` returned.
pub const FAILED_LATER: &str = "io.github.hungnb94.breather.actionFailed";

/// Posted on the main thread when the script of a rule has answered.
pub const SCRIPT_CHECKED: &str = "io.github.hungnb94.breather.scriptChecked";

#[derive(Default)]
pub struct Actions {
    sounds: Sounds,
    volume: Volume,
    speech: Speech,
    notifications: Notifications,
    reports: Reports,
    flash: Flash,
    processes: Processes,
    answers: Answers,
    /// The last run of each action that failed.
    failures: RefCell<HashMap<ActionKey, Failure>>,
    /// The scripts of rules that could not be run, with their paths.
    rule_failures: RefCell<HashMap<RuleId, (String, Failure)>>,
}

impl Actions {
    pub fn run(&self, run: &ActionRun, mtm: MainThreadMarker) {
        let key = (run.id, run.action.id);
        let result = match &run.action.kind {
            ActionKind::Sound { source, volume, .. } => {
                self.sounds.play(key, source, *volume, run.action.loops())
            }
            ActionKind::StopSound { fade_ms } => {
                let fade = Duration::from_millis(u64::from(*fade_ms));
                self.sounds.stop_all(fade, mtm);
                Ok(())
            }
            ActionKind::SetVolume { percent } => self.volume.set(*percent),
            ActionKind::RestoreVolume => self.volume.restore(),
            ActionKind::Speak { text } => self.speech.speak(text, &run.break_name),
            ActionKind::Notify { title, body } => {
                self.notifications
                    .send(title, body, self.reports.reporter(key))
            }
            ActionKind::Flash => {
                self.flash.pulse(mtm);
                Ok(())
            }
            ActionKind::Script { path } => self.launch(script::script(path), run, key),
            ActionKind::Shortcut { name } => self.launch(script::shortcut(name), run, key),
        };
        self.record(key, result);
    }

    fn launch(
        &self,
        command: Result<Command, Failure>,
        run: &ActionRun,
        key: ActionKey,
    ) -> Result<(), Failure> {
        let reporter = self.reports.reporter(key);
        let (name, timing) = (&run.break_name, run.action.timing);
        self.processes
            .start(command?, name, timing, script::LIMIT, reporter)
    }

    /// Runs the script of a rule; its answer comes out of `script_answers`.
    pub fn check_script(&self, rule: RuleId, check: u64, path: &str) {
        let answer = self.answers.answer_to(rule, check);
        let started = match script::script(path) {
            Ok(command) => self.processes.check(command, SCRIPT_LIMIT, answer),
            Err(failure) => {
                answer(false);
                Err(failure)
            }
        };
        let mut failures = self.rule_failures.borrow_mut();
        match started {
            Ok(()) => {
                failures.remove(&rule);
            }
            Err(failure) => {
                eprintln!(
                    "a rule script cannot run: {}",
                    failure.message(Language::English)
                );
                failures.insert(rule, (path.to_owned(), failure));
            }
        }
    }

    /// Why the script at `path` of the rule could not be run, if it is still
    /// the one that was tried.
    pub fn rule_failure(&self, rule: RuleId, path: &str) -> Option<Failure> {
        let failures = self.rule_failures.borrow();
        let (tried, failure) = failures.get(&rule)?;
        (tried == path).then(|| failure.clone())
    }

    pub fn script_answers(&self) -> impl Iterator<Item = ScriptAnswer> + '_ {
        self.answers.take()
    }

    fn record(&self, key: ActionKey, result: Result<(), Failure>) {
        match result {
            Ok(()) => {
                self.failures.borrow_mut().remove(&key);
            }
            Err(failure) => self.keep(key, failure),
        }
    }

    fn keep(&self, key: ActionKey, failure: Failure) {
        eprintln!("an action failed: {}", failure.message(Language::English));
        self.failures.borrow_mut().insert(key, failure);
    }

    /// Takes in the failures reported since the last call.
    pub fn collect_reports(&self) {
        for (key, failure) in self.reports.take() {
            self.keep(key, failure);
        }
    }

    pub fn failure(&self, action: ActionKey) -> Option<Failure> {
        self.failures.borrow().get(&action).cloned()
    }

    pub fn ask_to_notify(&self) {
        self.notifications.ask_permission();
    }

    pub fn silence_loops(&self, id: BreakId) {
        self.sounds.stop_loops(|(owner, _)| owner != id);
    }

    /// Silences the loops of actions that `config` no longer has, and forgets
    /// the failures of removed ones.
    pub fn follow(&self, config: &Config) {
        let find = |(id, action): ActionKey| {
            let entry = config.break_by_id(id)?;
            entry.actions.iter().find(|a| a.id == action)
        };
        self.sounds
            .stop_loops(|key| find(key).is_some_and(|action| action.loops()));
        self.failures
            .borrow_mut()
            .retain(|&key, _| find(key).is_some());
    }

    pub fn stop_scripts(&self) {
        self.processes.stop_all();
    }

    pub fn stop_sounds(&self, mtm: MainThreadMarker) {
        self.sounds.stop_all(Duration::ZERO, mtm);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_script_that_cannot_run_is_remembered_for_its_path() {
        let actions = Actions::default();
        let rule = RuleId(1);
        let missing = "/nowhere/on-call.sh";

        actions.check_script(rule, 1, missing);

        assert_eq!(
            actions.rule_failure(rule, missing),
            Some(Failure::FileMissing(missing.to_owned()))
        );
        assert_eq!(actions.rule_failure(rule, "/other.sh"), None);
    }
}
