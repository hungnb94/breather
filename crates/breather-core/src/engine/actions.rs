//! When the actions of the breaks run.

use std::time::Duration;

use jiff::{Timestamp, ZonedDateTime};

use super::{Effect, Engine, until};
use crate::config::{Action, ActionId, BreakId, Timing};

/// An action whose moment has come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionRun {
    pub id: BreakId,
    pub break_name: String,
    pub action: Action,
}

/// An action that announces a break with a time ahead.
struct Warning<'a> {
    index: usize,
    action: &'a Action,
    due: Timestamp,
    lead: Duration,
}

impl Engine {
    pub(super) fn run_actions(&self, index: usize, timing: Timing, effects: &mut Vec<Effect>) {
        let entry = &self.config.breaks[index];
        let timed = entry.actions.iter().filter(|a| a.timing == timing);
        effects.extend(timed.map(|action| self.run(index, action)));
    }

    /// Call after the actions that ended the break's time on screen.
    pub(super) fn silence_loops(&self, index: usize, effects: &mut Vec<Effect>) {
        let entry = &self.config.breaks[index];
        if entry.actions.iter().any(Action::loops) {
            effects.push(Effect::SilenceLoops(entry.id));
        }
    }

    fn run(&self, index: usize, action: &Action) -> Effect {
        let entry = &self.config.breaks[index];
        Effect::RunAction(ActionRun {
            id: entry.id,
            break_name: entry.name.clone(),
            action: action.clone(),
        })
    }

    fn warnings(&self) -> impl Iterator<Item = Warning<'_>> {
        let breaks = self.config.breaks.iter().zip(&self.slots).enumerate();
        breaks.flat_map(|(index, (entry, slot))| {
            entry.actions.iter().filter_map(move |action| {
                let Timing::BeforeStart { secs } = action.timing else {
                    return None;
                };
                Some(Warning {
                    index,
                    action,
                    due: slot.coming_due()?,
                    lead: Duration::from_secs(u64::from(secs)),
                })
            })
        })
    }

    /// The warnings that still have to run. A break below the running one will
    /// lose its turn and one a rule keeps off screen will not show, so neither
    /// is announced.
    fn pending_warnings<'a>(&'a self, now: &'a ZonedDateTime) -> impl Iterator<Item = Warning<'a>> {
        let running = self.running_index();
        self.warnings().filter(move |warning| {
            running.is_none_or(|running| warning.index < running)
                && !self.warned.contains(&self.key(warning))
                && !self.ruled_out(warning.index, now)
                && !self.gives_way(warning.index, warning.due, now)
        })
    }

    fn key(&self, warning: &Warning<'_>) -> (BreakId, ActionId) {
        (self.slots[warning.index].id, warning.action.id)
    }

    /// When the next warning has to run.
    pub(super) fn next_warning(&self, now: &ZonedDateTime) -> Option<Timestamp> {
        self.pending_warnings(now)
            .filter_map(|warning| {
                let lead = jiff::SignedDuration::try_from(warning.lead).ok()?;
                warning.due.checked_sub(lead).ok()
            })
            .min()
    }

    /// Runs the warnings whose time has come, once for each time a break comes
    /// due. One whose break was moved away again is forgotten, so that it runs
    /// anew, and its sound is silenced. While away, all are forgotten.
    pub(super) fn warn(&mut self, zoned: &ZonedDateTime, effects: &mut Vec<Effect>) {
        let now = zoned.timestamp();
        if self.away_since.is_some() {
            self.withdraw_warnings(|_| false, effects);
            return;
        }
        let paused = self.pause.is_some();
        let still_ahead: Vec<_> = self
            .warnings()
            .filter(|warning| {
                !paused
                    && until(now, warning.due) <= warning.lead
                    && !self.rests_by_rule(warning.index, zoned)
            })
            .map(|warning| self.key(&warning))
            .collect();
        self.withdraw_warnings(|key| still_ahead.contains(key), effects);
        if paused {
            return;
        }
        let mut fired = Vec::new();
        for warning in self.pending_warnings(zoned) {
            let left = until(now, warning.due);
            if !left.is_zero() && left <= warning.lead {
                effects.push(self.run(warning.index, warning.action));
                fired.push(self.key(&warning));
            }
        }
        self.warned.extend(fired);
    }

    /// Forgets the warnings that `keep` refuses and silences their breaks.
    fn withdraw_warnings(
        &mut self,
        keep: impl Fn(&(BreakId, ActionId)) -> bool,
        effects: &mut Vec<Effect>,
    ) {
        let mut silenced = Vec::new();
        self.warned.retain(|key| {
            let kept = keep(key);
            if !kept && !silenced.contains(&key.0) {
                silenced.push(key.0);
            }
            kept
        });
        effects.extend(silenced.into_iter().map(Effect::SilenceLoops));
    }

    /// The break is on screen or over, so its next time is announced anew.
    pub(super) fn forget_warnings(&mut self, id: BreakId) {
        self.warned.retain(|(warned, _)| *warned != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ActionKind, Anchor, Config, SoundSource};
    use crate::engine::tests::{Harness, config_of, every};
    use crate::engine::{Command, Event};

    const TIMINGS: [Timing; 5] = [
        Timing::BeforeStart { secs: 10 },
        Timing::Start,
        Timing::End,
        Timing::Postponed,
        Timing::Skipped,
    ];

    /// A one-minute break of 30 s with one action for every timing.
    fn config() -> Config {
        let mut config = config_of(&[(1, 30)]);
        config.breaks[0].actions = TIMINGS
            .iter()
            .zip(1..)
            .map(|(&timing, id)| Action {
                id: ActionId(id),
                timing,
                kind: ActionKind::Flash,
            })
            .collect();
        config
    }

    fn fired(effects: &[Effect]) -> Vec<String> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::RunAction(run) => Some(match run.action.timing {
                    Timing::BeforeStart { .. } => "before".to_owned(),
                    timing => format!("{timing:?}").to_lowercase(),
                }),
                Effect::SilenceLoops(_) => Some("silence".to_owned()),
                _ => None,
            })
            .collect()
    }

    fn run(harness: &mut Harness, secs: u64) -> Vec<(u64, String)> {
        let mut log = Vec::new();
        for second in 1..=secs {
            harness.skip_ahead(1);
            for what in fired(&harness.tick()) {
                log.push((second, what));
            }
        }
        log
    }

    fn command(harness: &mut Harness, command: Command) -> Vec<String> {
        fired(&harness.send(Event::Command(command)))
    }

    fn at(entries: &[(u64, &str)]) -> Vec<(u64, String)> {
        entries
            .iter()
            .map(|&(second, what)| (second, what.to_owned()))
            .collect()
    }

    #[test]
    fn actions_run_before_the_start_at_the_start_and_at_the_end() {
        let mut harness = Harness::new(config());

        assert_eq!(
            run(&mut harness, 100),
            at(&[(50, "before"), (60, "start"), (90, "end")])
        );
    }

    #[test]
    fn a_break_ends_on_time_while_the_screens_are_off() {
        let mut harness = Harness::new(config());
        run(&mut harness, 70);
        harness.send(Event::Away);

        assert_eq!(
            harness.engine.next_wakeup(&harness.now),
            Some(Duration::from_secs(1))
        );
        assert_eq!(run(&mut harness, 20), at(&[(20, "end")]));
        assert_eq!(harness.engine.next_wakeup(&harness.now), None);
    }

    #[test]
    fn a_warning_is_silenced_when_the_screens_switch_off() {
        let mut harness = Harness::new(config());
        run(&mut harness, 55);

        assert_eq!(fired(&harness.send(Event::Away)), ["silence"]);
        assert_eq!(fired(&harness.send(Event::Away)), [""; 0]);
    }

    #[test]
    fn the_timer_wakes_for_a_warning() {
        let mut config = config();
        config.breaks[0].schedule = every(10, Anchor::BreakEnd);
        config.breaks[0].actions[0].timing = Timing::BeforeStart { secs: 300 };
        let harness = Harness::new(config);

        let wakeup = harness.engine.next_wakeup(&harness.now);

        assert_eq!(wakeup, Some(Duration::from_secs(15)));
        let mut near = harness;
        near.skip_ahead(299);
        assert_eq!(
            near.engine.next_wakeup(&near.now),
            Some(Duration::from_secs(1))
        );
    }

    #[test]
    fn ending_early_runs_the_end_and_skipping_does_not() {
        let mut config = config();
        config.breaks[0].controls.allow_end_early = true;
        for (pressed, expected) in [(Command::EndEarly, "end"), (Command::Skip, "skipped")] {
            let mut harness = Harness::new(config.clone());
            run(&mut harness, 60);

            assert_eq!(command(&mut harness, pressed), [expected]);
        }
    }

    #[test]
    fn postponing_runs_its_action_and_warns_again() {
        let mut harness = Harness::new(config());
        run(&mut harness, 60);

        assert_eq!(command(&mut harness, Command::Postpone), ["postponed"]);
        assert_eq!(
            run(&mut harness, 300),
            at(&[(290, "before"), (300, "start")])
        );
    }

    #[test]
    fn a_warned_break_that_is_moved_away_is_silenced_and_warns_again() {
        for (moved, expected) in [
            (Command::SkipNext, &["skipped", "silence"][..]),
            (Command::PostponeNext, &["postponed", "silence"]),
            (Command::Pause(None), &["silence"]),
        ] {
            let mut harness = Harness::new(config());
            run(&mut harness, 55);

            assert_eq!(command(&mut harness, moved), expected, "{moved:?}");
        }
        let mut harness = Harness::new(config());
        run(&mut harness, 55);
        command(&mut harness, Command::Pause(None));
        harness.skip_ahead(100);

        assert_eq!(command(&mut harness, Command::Resume), ["before"]);
    }

    #[test]
    fn loops_are_silenced_after_the_actions_that_may_fade_them() {
        for (pressed, expected) in [
            (Command::EndEarly, "end"),
            (Command::Skip, "skipped"),
            (Command::Postpone, "postponed"),
        ] {
            let mut config = config();
            config.breaks[0].controls.allow_end_early = true;
            config.breaks[0].actions.push(Action {
                id: ActionId(9),
                timing: Timing::BeforeStart { secs: 1 },
                kind: ActionKind::Sound {
                    source: SoundSource::System {
                        name: "Glass".to_owned(),
                    },
                    volume: 100,
                    repeat: true,
                },
            });
            let mut harness = Harness::new(config);
            run(&mut harness, 60);

            assert_eq!(command(&mut harness, pressed), [expected, "silence"]);
        }
    }

    #[test]
    fn a_replaced_break_runs_its_end() {
        let mut config = config_of(&[(2, 30), (1, 300)]);
        config.breaks[1].actions = vec![Action {
            id: ActionId(1),
            timing: Timing::End,
            kind: ActionKind::RestoreVolume,
        }];

        assert_eq!(run(&mut Harness::new(config), 125), at(&[(120, "end")]));
    }
}
