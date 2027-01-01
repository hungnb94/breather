//! Carries out the actions the break rules ask for. An action that fails never
//! holds the break up; its failure is kept for the Settings window.

mod failure;
mod sound;
mod volume;

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use breather_core::config::{ActionId, ActionKind, BreakId, Config};
use breather_core::engine::ActionRun;
use breather_core::i18n::Language;
use objc2::MainThreadMarker;

pub use failure::Failure;
use sound::Sounds;
use volume::Volume;

/// One action of one break.
pub type ActionKey = (BreakId, ActionId);

#[derive(Default)]
pub struct Actions {
    sounds: Sounds,
    volume: Volume,
    /// The last run of each action that failed.
    failures: RefCell<HashMap<ActionKey, Failure>>,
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
            ActionKind::Speak { .. }
            | ActionKind::Notify { .. }
            | ActionKind::Flash
            | ActionKind::Script { .. }
            | ActionKind::Shortcut { .. } => Ok(()),
        };
        self.record(key, result);
    }

    fn record(&self, key: ActionKey, result: Result<(), Failure>) {
        let mut failures = self.failures.borrow_mut();
        match result {
            Ok(()) => {
                failures.remove(&key);
            }
            Err(failure) => {
                eprintln!("an action failed: {}", failure.message(Language::English));
                failures.insert(key, failure);
            }
        }
    }

    pub fn silence_loops(&self, id: BreakId) {
        self.sounds.stop_loops(|(owner, _)| owner != id);
    }

    /// Silences the loops of actions that `config` no longer has.
    pub fn follow(&self, config: &Config) {
        self.sounds.stop_loops(|(id, action)| {
            config
                .break_by_id(id)
                .is_some_and(|entry| entry.actions.iter().any(|a| a.id == action && a.loops()))
        });
    }

    pub fn stop_sounds(&self, mtm: MainThreadMarker) {
        self.sounds.stop_all(Duration::ZERO, mtm);
    }
}
