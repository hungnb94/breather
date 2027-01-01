use jiff::SignedDuration;

use super::*;

pub(super) struct Harness {
    pub engine: Engine,
    pub now: ZonedDateTime,
}

impl Harness {
    pub fn new(config: Config) -> Self {
        Self::starting("2027-01-04T09:00:00[UTC]", config)
    }

    pub fn starting(at: &str, config: Config) -> Self {
        let now: ZonedDateTime = at.parse().unwrap();
        let engine = Engine::new(config, &now, 7);
        Self { engine, now }
    }

    pub fn skip_ahead(&mut self, secs: u64) {
        let step = SignedDuration::from_secs(i64::try_from(secs).unwrap());
        self.now = self.now.checked_add(step).unwrap();
    }

    pub fn send(&mut self, event: Event) -> Vec<Effect> {
        self.engine.handle(&self.now, event)
    }

    pub fn tick(&mut self) -> Vec<Effect> {
        self.send(Event::Tick {
            idle: Duration::ZERO,
        })
    }

    /// Ticks once a second and returns what was shown or ended, with the
    /// seconds passed since the call.
    pub fn run(&mut self, secs: u64) -> Vec<(u64, String)> {
        let mut log = Vec::new();
        for second in 1..=secs {
            self.skip_ahead(1);
            for effect in self.tick() {
                match effect {
                    Effect::ShowBreak(view) => log.push((second, format!("show {}", view.name))),
                    Effect::EndBreak(id) => log.push((second, format!("end {}", id.0))),
                    _ => {}
                }
            }
        }
        log
    }
}

pub(super) fn every(minutes: u32, from: Anchor) -> Schedule {
    Schedule::Every {
        interval: Span::from_minutes(minutes),
        from,
    }
}

/// Breaks named `a`, `b`, ... with ids 1, 2, ..., given minutes between them
/// and a length in seconds.
pub(super) fn config_of(breaks: &[(u32, u32)]) -> Config {
    let mut config = Config::default();
    config.breaks = breaks
        .iter()
        .zip('a'..)
        .zip(1..)
        .map(|((&(minutes, secs), name), id)| {
            let mut entry = BreakConfig::normal(BreakId(id));
            entry.name = name.to_string();
            entry.schedule = every(minutes, Anchor::BreakEnd);
            entry.duration = Span::from_secs(secs);
            entry
        })
        .collect();
    config
}

fn log(entries: &[(u64, &str)]) -> Vec<(u64, String)> {
    entries
        .iter()
        .map(|&(second, what)| (second, what.to_owned()))
        .collect()
}

#[test]
fn a_break_starts_on_its_due_second_and_counts_again_from_its_end() {
    let mut harness = Harness::new(config_of(&[(10, 30)]));

    assert_eq!(
        harness.run(1300),
        log(&[
            (600, "show a"),
            (630, "end 1"),
            (1230, "show a"),
            (1260, "end 1")
        ])
    );
}

#[test]
fn a_start_anchor_counts_while_the_break_runs() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].schedule = every(10, Anchor::BreakStart);

    assert_eq!(
        Harness::new(config).run(1200),
        log(&[(600, "show a"), (630, "end 1"), (1200, "show a")])
    );
}

#[test]
fn the_countdown_is_reported_while_a_break_runs() {
    let mut harness = Harness::new(config_of(&[(1, 30)]));
    harness.run(60);
    harness.skip_ahead(10);

    let effects = harness.tick();

    assert!(
        matches!(&effects[..], [Effect::UpdateBreak(view)] if view.remaining == Duration::from_secs(20))
    );
}

#[test]
fn of_two_breaks_due_together_only_the_upper_one_runs() {
    let mut harness = Harness::new(config_of(&[(10, 30), (10, 5)]));

    assert_eq!(harness.run(1229), log(&[(600, "show a"), (630, "end 1")]));
    // The loser counts from the winner's end, so the two clash again.
    assert_eq!(harness.run(1), log(&[(1, "show a")]));
}

#[test]
fn an_upper_break_replaces_a_running_lower_one() {
    let mut harness = Harness::new(config_of(&[(11, 20), (10, 120)]));

    assert_eq!(
        harness.run(700),
        log(&[
            (600, "show b"),
            (660, "end 2"),
            (660, "show a"),
            (680, "end 1")
        ])
    );
    assert_eq!(harness.run(580), log(&[(580, "show b")]));
}

#[test]
fn a_lower_break_due_during_another_waits_for_its_end() {
    let mut harness = Harness::new(config_of(&[(10, 120), (11, 5)]));

    assert_eq!(
        harness.run(1380),
        log(&[(600, "show a"), (720, "end 1"), (1320, "show a")])
    );
}

#[test]
fn nothing_starts_outside_the_active_hours() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].active_hours.days = [false; 7];

    let mut harness = Harness::new(config);

    assert_eq!(harness.run(1300), log(&[]));
    assert_eq!(harness.engine.next_wakeup(&harness.now), None);
}

#[test]
fn wakeups_are_coarse_when_far_and_every_second_when_near() {
    let mut harness = Harness::new(config_of(&[(10, 30)]));
    let wakeup = |harness: &Harness| harness.engine.next_wakeup(&harness.now).unwrap().as_secs();

    assert_eq!(wakeup(&harness), 15);
    harness.skip_ahead(530);
    assert_eq!(wakeup(&harness), 10);
    harness.skip_ahead(20);
    assert_eq!(wakeup(&harness), 1);
    harness.skip_ahead(50);
    assert_eq!(wakeup(&harness), 0);
    harness.tick();
    assert_eq!(wakeup(&harness), 1);
}

#[test]
fn a_one_time_break_switches_itself_off_and_is_saved() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].schedule = Schedule::Once {
        at: "2027-01-04T09:01:00".parse().unwrap(),
    };
    let mut harness = Harness::new(config.clone());

    assert_eq!(harness.run(90), log(&[(60, "show a"), (90, "end 1")]));
    assert!(!harness.engine.config().breaks[0].enabled);

    // Its moment passed while the app was not running.
    let mut late = Harness::starting("2027-01-04T10:00:00[UTC]", config);
    assert!(matches!(&late.tick()[..], [Effect::Save(saved)] if !saved.breaks[0].enabled));
}

#[test]
fn a_config_change_keeps_untouched_countdowns() {
    let mut harness = Harness::new(config_of(&[(10, 30), (20, 30)]));
    harness.run(300);
    let mut changed = harness.engine.config().clone();
    changed.breaks[1].schedule = every(2, Anchor::BreakEnd);
    changed.rename_break(BreakId(1), "renamed");

    let effects = harness.send(Event::ConfigChanged(changed.clone()));

    assert_eq!(effects, [Effect::Save(changed)]);
    assert_eq!(
        harness.run(300),
        log(&[
            (120, "show b"),
            (150, "end 2"),
            (270, "show b"),
            (300, "end 2"),
            (300, "show renamed")
        ])
    );
}

#[test]
fn removing_or_disabling_the_running_break_ends_it() {
    for remove in [true, false] {
        let mut harness = Harness::new(config_of(&[(1, 30)]));
        harness.run(60);
        let mut changed = harness.engine.config().clone();
        if remove {
            changed.remove_break(BreakId(1));
        } else {
            changed.set_break_enabled(BreakId(1), false);
        }

        let effects = harness.send(Event::ConfigChanged(changed));

        assert!(effects.contains(&Effect::EndBreak(BreakId(1))));
        assert_eq!(harness.run(200), log(&[]));
    }
}
