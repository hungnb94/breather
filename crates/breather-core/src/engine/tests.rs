use jiff::SignedDuration;

use super::*;
use crate::activity::{Outcome, Record};
use crate::ask::{Answer, Ask, BreakStatus, Refusal};
use crate::conditions::{CalendarEvent, Snapshot};
use crate::config::{
    Action, ActionKind, AppliesTo, Background, CalendarFilter, Condition, EventEdge, HotkeyAction,
    Limit, Minute, NaturalBreak, RuleId, RuleOutcome, StartMode,
};
use crate::theme::{ThemeChoice, ThemeId, ThemeOrder};
use crate::url::Request;
use crate::usage_store::UsageFile;

pub(super) struct Harness {
    pub engine: Engine,
    pub now: ZonedDateTime,
    /// The last menu the engine reported; `send` takes it out of the effects.
    pub menu: Option<MenuView>,
    /// The last counts to save, taken out of the effects in the same way.
    pub usage: Option<UsageFile>,
    /// Every record logged so far, taken out of the effects too.
    pub log: Vec<Record>,
}

impl Harness {
    pub fn new(config: Config) -> Self {
        Self::starting("2027-01-04T09:00:00[UTC]", config)
    }

    pub fn starting(at: &str, config: Config) -> Self {
        let now: ZonedDateTime = at.parse().unwrap();
        let engine = Engine::new(config, &now, 7);
        Self {
            engine,
            now,
            menu: None,
            usage: None,
            log: Vec::new(),
        }
    }

    pub fn skip_ahead(&mut self, secs: u64) {
        let step = SignedDuration::from_secs(i64::try_from(secs).unwrap());
        self.now = self.now.checked_add(step).unwrap();
    }

    pub fn send(&mut self, event: Event) -> Vec<Effect> {
        let mut effects = self.engine.handle(&self.now, event);
        effects.retain(|effect| match effect {
            Effect::Log(record) => {
                self.log.push(record.clone());
                false
            }
            _ => true,
        });
        if let Some(Effect::MenuChanged(menu)) = effects.last() {
            self.menu = Some(menu.clone());
            effects.pop();
        }
        if let Some(Effect::SaveUsage(usage)) = effects.last() {
            self.usage = Some(usage.clone());
            effects.pop();
        }
        effects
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
    let breaks = breaks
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
    Config {
        breaks,
        ..Config::default()
    }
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
fn a_countdown_shows_every_second_however_long_a_step_takes() {
    let mut harness = Harness::new(config_of(&[(10, 30)]));
    harness.skip_ahead(600);
    let mut shown = Vec::new();

    while let Some(Status::OnBreak { remaining, .. }) = {
        harness.tick();
        harness.menu.clone().map(|menu| menu.status)
    } {
        shown.push(remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0));
        let work = Duration::from_millis(120);
        harness.now = &harness.now + work;
        let nap = harness.engine.next_wakeup(&harness.now).unwrap();
        harness.now = &harness.now + nap;
    }

    let every: Vec<u64> = (1..=30).rev().collect();
    assert_eq!(shown, every);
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

fn running_view(effects: &[Effect]) -> BreakView {
    effects
        .iter()
        .find_map(|effect| match effect {
            Effect::ShowBreak(view) | Effect::UpdateBreak(view) => Some(view.clone()),
            _ => None,
        })
        .expect("a break is running")
}

/// A one-minute-interval break of 30 s, already on screen.
fn on_break(change: impl FnOnce(&mut BreakConfig)) -> (Harness, BreakView) {
    let mut config = config_of(&[(1, 30)]);
    change(&mut config.breaks[0]);
    let mut harness = Harness::new(config);
    harness.skip_ahead(60);
    let view = running_view(&harness.tick());
    (harness, view)
}

fn command(harness: &mut Harness, command: Command) -> Vec<Effect> {
    harness.send(Event::Command(command))
}

#[test]
fn a_random_background_is_one_color_for_a_break_and_another_for_the_next() {
    let (mut harness, first) = on_break(|b| b.appearance.background = Background::RandomColor);
    harness.skip_ahead(1);
    let later = running_view(&harness.tick());
    harness.run(29);
    harness.skip_ahead(60);
    let next = running_view(&harness.tick());

    let color = |view: &BreakView| match view.appearance.background {
        Background::Color { color } => color,
        other => panic!("a color is drawn, not {other:?}"),
    };
    assert_eq!(color(&later), color(&first));
    assert_ne!(color(&next), color(&first));
}

#[test]
fn postpone_brings_the_break_back_after_the_set_minutes() {
    let (mut harness, _) = on_break(|b| b.controls.postpone_minutes = 3);

    assert_eq!(
        command(&mut harness, Command::Postpone),
        [Effect::EndBreak(BreakId(1))]
    );
    assert_eq!(harness.run(180), log(&[(180, "show a")]));
}

#[test]
fn skip_ends_the_break_and_counts_the_full_interval() {
    let (mut harness, _) = on_break(|_| {});

    command(&mut harness, Command::Skip);

    assert_eq!(harness.run(60), log(&[(60, "show a")]));
}

#[test]
fn todays_counts_and_used_up_limits_survive_a_restart() {
    let (mut harness, _) = on_break(|b| {
        b.show_counts = true;
        b.controls.skip_limit.per_day = Some(1);
    });
    command(&mut harness, Command::Skip);
    let saved = harness.usage.clone().expect("the skip was saved");

    let mut restarted = Harness::new(harness.engine.config().clone());
    restarted.engine.restore_usage(&saved);
    restarted.skip_ahead(120);
    let view = running_view(&restarted.tick());

    assert_eq!(view.skip, Button::Disabled);
    assert_eq!(view.counts.map(|counts| counts.skipped), Some(1));
}

#[test]
fn removing_a_break_saves_the_counts_without_it() {
    let mut harness = Harness::new(config_of(&[(10, 30), (20, 30)]));
    let mut changed = harness.engine.config().clone();
    changed.remove_break(BreakId(2));

    harness.send(Event::ConfigChanged(changed));

    let saved = harness.usage.expect("the counts were saved");
    let ids: Vec<_> = saved.breaks.iter().map(|kept| kept.id).collect();
    assert_eq!(ids, [BreakId(1)]);
}

#[test]
fn themes_take_turns_and_go_on_after_a_restart() {
    let themes = ThemeChoice {
        themes: vec![ThemeId::new("clock"), ThemeId::new("reminders")],
        order: ThemeOrder::InTurn,
    };
    let (mut harness, first) = on_break(|b| b.themes = themes);
    harness.run(30);
    harness.skip_ahead(60);
    let second = running_view(&harness.tick());

    let mut restarted = Harness::new(harness.engine.config().clone());
    restarted
        .engine
        .restore_usage(&harness.usage.expect("the turn was saved"));
    restarted.skip_ahead(60);
    let third = running_view(&restarted.tick());

    let shown = [first, second, third].map(|view| (view.look.theme, view.look.round));
    let turn = |id, round| (ThemeId::new(id), round);
    assert_eq!(
        shown,
        [turn("clock", 0), turn("reminders", 0), turn("clock", 1)]
    );
}

#[test]
fn a_used_up_limit_disables_the_button_and_ignores_the_command() {
    let (mut harness, view) = on_break(|b| {
        b.controls.postpone_minutes = 1;
        b.controls.postpone_limit.per_break = Some(1);
    });
    assert_eq!(view.postpone, Button::Enabled);
    command(&mut harness, Command::Postpone);
    harness.skip_ahead(60);

    let view = running_view(&harness.tick());

    assert_eq!(view.postpone, Button::Disabled);
    assert_eq!(command(&mut harness, Command::Postpone), []);
    // Taking the break gives the per-break allowance back.
    harness.run(30);
    harness.skip_ahead(60);
    assert_eq!(running_view(&harness.tick()).postpone, Button::Enabled);
}

#[test]
fn buttons_stay_disabled_for_the_lock_seconds() {
    let (mut harness, view) = on_break(|b| {
        b.controls.lock_seconds = 5;
        b.controls.allow_end_early = true;
    });
    assert_eq!(
        (view.postpone, view.skip, view.end_early),
        (Button::Disabled, Button::Disabled, Button::Disabled)
    );
    assert_eq!(view.lock_remaining, Duration::from_secs(5));
    assert_eq!(command(&mut harness, Command::Skip), []);

    harness.skip_ahead(5);

    assert_eq!(running_view(&harness.tick()).skip, Button::Enabled);
    assert_eq!(
        command(&mut harness, Command::EndEarly),
        [Effect::EndBreak(BreakId(1))]
    );
}

#[test]
fn a_hidden_button_cannot_be_used() {
    let (mut harness, view) = on_break(|b| b.controls.show_skip = false);

    assert_eq!(
        (view.skip, view.end_early),
        (Button::Hidden, Button::Hidden)
    );
    assert_eq!(command(&mut harness, Command::Skip), []);
    assert_eq!(command(&mut harness, Command::EndEarly), []);
}

fn status(harness: &Harness) -> Status {
    harness
        .menu
        .as_ref()
        .expect("a menu was reported")
        .status
        .clone()
}

fn next(name: &str, secs: u64) -> Status {
    Status::Next {
        name: name.to_owned(),
        remaining: Duration::from_secs(secs),
    }
}

#[test]
fn the_menu_shows_the_next_break_and_its_time_left() {
    let mut harness = Harness::new(config_of(&[(20, 30), (10, 30)]));

    harness.tick();

    assert_eq!(status(&harness), next("b", 600));
    let menu = harness.menu.clone().unwrap();
    assert_eq!(
        menu.startable,
        [(BreakId(1), "a".to_owned()), (BreakId(2), "b".to_owned())]
    );
    assert!(menu.can_postpone_next && menu.can_skip_next);
}

#[test]
fn an_empty_list_reports_no_breaks() {
    let mut harness = Harness::new(config_of(&[]));

    harness.tick();

    assert_eq!(status(&harness), Status::NoBreaks);
    assert_eq!(command(&mut harness, Command::StartNext), []);
    assert_eq!(harness.engine.next_wakeup(&harness.now), None);
}

#[test]
fn start_runs_a_chosen_break_at_once() {
    let mut harness = Harness::new(config_of(&[(20, 30), (10, 30)]));

    let effects = command(&mut harness, Command::Start(BreakId(1)));

    assert_eq!(running_view(&effects).name, "a");
    assert_eq!(command(&mut harness, Command::Start(BreakId(2))), []);
    assert_eq!(harness.run(30), log(&[(30, "end 1")]));
    assert_eq!(
        running_view(&command(&mut harness, Command::StartNext)).name,
        "b"
    );
}

#[test]
fn postpone_and_skip_move_the_next_break_and_count_against_limits() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].controls.skip_limit.per_day = Some(1);
    let mut harness = Harness::new(config);

    command(&mut harness, Command::PostponeNext);
    assert_eq!(status(&harness), next("a", 900));

    command(&mut harness, Command::SkipNext);
    assert_eq!(status(&harness), next("a", 1500));

    command(&mut harness, Command::SkipNext);
    assert_eq!(status(&harness), next("a", 1500));
    assert!(!harness.menu.unwrap().can_skip_next);
}

#[test]
fn a_pause_freezes_the_countdown_until_resume_or_its_end() {
    let mut harness = Harness::new(config_of(&[(10, 30)]));
    harness.run(100);

    command(&mut harness, Command::Pause(None));
    assert_eq!(harness.engine.next_wakeup(&harness.now), None);
    assert_eq!(harness.run(900), log(&[]));
    command(&mut harness, Command::Resume);
    assert_eq!(status(&harness), next("a", 500));

    command(&mut harness, Command::Pause(Some(Duration::from_secs(60))));
    assert_eq!(
        status(&harness),
        Status::Paused {
            remaining: Some(Duration::from_secs(60))
        }
    );
    assert_eq!(harness.run(560), log(&[(560, "show a")]));
}

#[test]
fn reset_counts_every_break_again() {
    let mut harness = Harness::new(config_of(&[(10, 30)]));
    harness.run(400);

    command(&mut harness, Command::Reset);

    assert_eq!(status(&harness), next("a", 600));
}

fn pause_break(harness: &mut Harness, id: u64, secs: Option<u64>) -> Vec<Effect> {
    let length = secs.map(Duration::from_secs);
    let id = BreakId(id);
    command(harness, Command::PauseBreak { id, length })
}

#[test]
fn a_paused_break_waits_while_the_others_go_on() {
    let mut harness = Harness::new(config_of(&[(10, 30), (4, 30)]));
    harness.run(60);

    pause_break(&mut harness, 2, None);
    assert_eq!(status(&harness), next("a", 540));
    assert_eq!(harness.run(440), log(&[]));
    command(&mut harness, Command::ResumeBreak(BreakId(2)));

    assert_eq!(status(&harness), next("a", 100));
    assert_eq!(harness.run(40), log(&[]));
    command(&mut harness, Command::Start(BreakId(2)));
    assert_eq!(harness.run(30), log(&[(30, "end 2")]));
}

#[test]
fn a_pause_of_one_break_ends_by_itself_and_wakes_the_timer() {
    let mut harness = Harness::new(config_of(&[(1, 30)]));

    pause_break(&mut harness, 1, Some(10));

    assert_eq!(status(&harness), Status::NothingScheduled);
    assert_eq!(
        harness.engine.next_wakeup(&harness.now),
        Some(Duration::from_secs(10))
    );
    assert_eq!(harness.run(70), log(&[(70, "show a")]));
}

#[test]
fn time_paused_twice_over_is_counted_once() {
    for (single, all) in [(100, 200), (200, 100)] {
        let mut harness = Harness::new(config_of(&[(10, 30)]));
        command(&mut harness, Command::Pause(Some(Duration::from_secs(all))));
        pause_break(&mut harness, 1, Some(single));

        // Both ends pass between two ticks.
        harness.skip_ahead(300);
        harness.tick();

        assert_eq!(status(&harness), next("a", 500), "{single} {all}");
    }
    let mut harness = Harness::new(config_of(&[(10, 30)]));
    command(&mut harness, Command::Pause(None));
    pause_break(&mut harness, 1, None);
    harness.skip_ahead(100);
    command(&mut harness, Command::ResumeBreak(BreakId(1)));
    harness.skip_ahead(100);
    command(&mut harness, Command::Resume);

    assert_eq!(status(&harness), next("a", 600));
}

#[test]
fn only_the_users_resume_lets_a_break_paused_by_itself_go() {
    let mut harness = Harness::new(config_of(&[(10, 30)]));
    pause_break(&mut harness, 1, None);
    command(&mut harness, Command::Pause(Some(Duration::from_secs(60))));

    harness.run(100);
    assert_eq!(status(&harness), Status::NothingScheduled);

    command(&mut harness, Command::Resume);
    assert_eq!(status(&harness), next("a", 600));
}

#[test]
fn resetting_one_break_leaves_the_others_and_its_pause() {
    let mut harness = Harness::new(config_of(&[(10, 30), (20, 30)]));
    harness.run(100);
    pause_break(&mut harness, 1, None);

    command(&mut harness, Command::ResetBreak(BreakId(1)));
    harness.run(100);
    command(&mut harness, Command::ResumeBreak(BreakId(1)));

    assert_eq!(status(&harness), next("a", 600));
    command(&mut harness, Command::ResetBreak(BreakId(2)));
    command(&mut harness, Command::SkipNext);
    assert_eq!(status(&harness), next("a", 1200));
}

#[test]
fn switching_a_break_off_drops_its_pause() {
    let mut harness = Harness::new(config_of(&[(10, 30)]));
    pause_break(&mut harness, 1, None);
    let mut changed = harness.engine.config().clone();
    changed.set_break_enabled(BreakId(1), false);
    harness.send(Event::ConfigChanged(changed.clone()));
    changed.set_break_enabled(BreakId(1), true);
    harness.send(Event::ConfigChanged(changed));

    assert_eq!(status(&harness), next("a", 600));
}

#[test]
fn a_one_time_break_that_is_over_leaves_no_pause_behind() {
    let mut harness = fixed(Some("2027-01-04T09:30:00"));
    pause_break(&mut harness, 1, None);
    harness.skip_ahead(3600);
    command(&mut harness, Command::Start(BreakId(1)));
    harness.run(30);

    assert!(!harness.engine.config().breaks[0].enabled);
    assert_eq!(harness.menu.clone().unwrap().paused, []);
    set_once(&mut harness, "2027-01-04T11:00:30");
    assert_eq!(status(&harness), next("a", 3600));
}

#[test]
fn a_paused_break_neither_waits_to_start_nor_costs_a_lower_one_its_turn() {
    let mut harness = Harness::new(waiting_config(&[(1, 30)]));
    harness.run(60);
    assert!(menu_hold(&harness).is_some());
    pause_break(&mut harness, 1, None);
    assert_eq!(menu_hold(&harness), None);
    assert_eq!(harness.run(120), log(&[]));

    let mut config = config_of(&[(2, 30), (1, 30)]);
    config.breaks[1].skip_before_upper = Some(5);
    let mut harness = Harness::new(config);
    pause_break(&mut harness, 1, None);

    assert_eq!(harness.run(60), log(&[(60, "show b")]));
}

#[test]
fn the_menu_lists_the_paused_breaks_with_their_time_left() {
    let mut harness = Harness::new(config_of(&[(10, 30), (20, 30)]));

    pause_break(&mut harness, 2, Some(600));
    pause_break(&mut harness, 1, None);
    harness.skip_ahead(60);
    harness.tick();

    let paused = harness.menu.unwrap().paused;
    let shown: Vec<_> = paused
        .iter()
        .map(|paused| (paused.id.0, paused.name.as_str(), paused.remaining))
        .collect();
    let left = Some(Duration::from_secs(540));
    assert_eq!(shown, [(1, "a", None), (2, "b", left)]);
}

#[test]
fn the_menu_follows_the_breaks_of_a_minute_or_longer() {
    let mut harness = Harness::new(config_of(&[(60, 60), (15, 59)]));
    let long = |name: &str, secs| Some((name.to_owned(), Duration::from_secs(secs)));

    harness.tick();
    assert_eq!(status(&harness), next("b", 15 * 60));
    assert_eq!(harness.menu.clone().unwrap().next_long, long("a", 60 * 60));

    command(&mut harness, Command::Start(BreakId(2)));
    assert_eq!(harness.menu.clone().unwrap().next_long, long("a", 60 * 60));
    harness.run(59);

    command(&mut harness, Command::Start(BreakId(1)));
    assert_eq!(harness.menu.clone().unwrap().next_long, long("a", 60));
    harness.run(60);

    command(&mut harness, Command::Pause(None));
    assert_eq!(harness.menu.unwrap().next_long, None);
}

#[test]
fn a_break_can_be_made_due_after_any_minutes() {
    let mut config = config_of(&[(10, 30), (20, 30)]);
    config.breaks[1].schedule = Schedule::Manual;
    config.breaks[1].controls.postpone_limit.per_day = Some(0);
    let mut harness = Harness::new(config);
    let due = |id, minutes| Command::DueIn {
        id: BreakId(id),
        minutes,
    };

    command(&mut harness, due(2, 2));
    assert_eq!(status(&harness), next("b", 120));
    pause_break(&mut harness, 2, None);
    command(&mut harness, due(2, 3));
    assert_eq!(harness.run(180), log(&[(180, "show b")]));

    let mut harness = Harness::new(config_of(&[(10, 30)]));
    command(&mut harness, Command::Pause(None));
    command(&mut harness, due(1, 1));
    command(&mut harness, Command::Resume);
    assert_eq!(status(&harness), next("a", 600));
}

#[test]
fn a_break_made_due_by_the_user_shows_once_outside_the_active_hours() {
    let due = Command::DueIn {
        id: BreakId(1),
        minutes: 30,
    };
    for (active, afterwards) in [(true, next("a", 600)), (false, Status::NothingScheduled)] {
        let mut config = config_of(&[(10, 30)]);
        config.breaks[0].active_hours.days = [active; 7];
        let mut harness = Harness::new(config);
        command(&mut harness, due);

        let shown = log(&[(1800, "show a"), (1830, "end 1")]);
        assert_eq!(harness.run(1830), shown, "{active}");
        assert_eq!(status(&harness), afterwards, "{active}");
    }
}

#[test]
fn a_rule_still_acts_on_a_break_made_due_outside_the_active_hours() {
    let due = Command::DueIn {
        id: BreakId(1),
        minutes: 1,
    };
    for (outcome, expected) in [
        (RuleOutcome::Skip, log(&[])),
        (
            RuleOutcome::Postpone { minutes: 2 },
            log(&[(120, "show a")]),
        ),
    ] {
        let mut config = config_of(&[(10, 30)]);
        config.breaks[0].active_hours.days = [false; 7];
        on_full_screen(&mut config, outcome);
        let mut harness = Harness::new(config);
        full_screen(&mut harness, true);
        command(&mut harness, due);

        assert_eq!(harness.run(60), log(&[]));
        full_screen(&mut harness, false);
        assert_eq!(harness.run(120), expected);
    }
}

#[test]
fn postponing_by_minutes_is_held_to_the_limit() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].controls.postpone_limit.per_day = Some(2);
    let mut harness = Harness::new(config);
    let later = Command::PostponeFor { minutes: 2 };

    command(&mut harness, later);
    assert_eq!(status(&harness), next("a", 720));

    command(&mut harness, Command::Start(BreakId(1)));
    command(&mut harness, later);
    assert_eq!(status(&harness), next("a", 120));

    command(&mut harness, later);
    assert_eq!(status(&harness), next("a", 120));
}

fn respond(harness: &mut Harness, ask: Ask) -> Result<Answer, Refusal> {
    harness.engine.respond(&harness.now, ask).0
}

/// One of every request that names a break, naming `id`.
fn about(id: u64) -> [Ask; 5] {
    let id = BreakId(id);
    [
        Ask::Start { id: Some(id) },
        Ask::Pause {
            id: Some(id),
            minutes: None,
        },
        Ask::Resume { id: Some(id) },
        Ask::Reset { id: Some(id) },
        Ask::DueIn { id, minutes: 1 },
    ]
}

#[test]
fn minutes_outside_a_week_are_refused() {
    let mut harness = Harness::new(config_of(&[(10, 30)]));
    let id = BreakId(1);
    for minutes in [0, 10_081] {
        for ask in [
            Ask::Postpone { minutes },
            Ask::Pause {
                id: None,
                minutes: Some(minutes),
            },
            Ask::DueIn { id, minutes },
        ] {
            let answer = respond(&mut harness, ask);
            assert_eq!(answer, Err(Refusal::MinutesOutOfRange), "{ask:?}");
        }
    }
    let ask = Ask::DueIn {
        id,
        minutes: 10_080,
    };
    assert_eq!(respond(&mut harness, ask), Ok(Answer::Done));
}

#[test]
fn a_removed_or_disabled_break_is_refused() {
    let mut config = config_of(&[(10, 30), (10, 30)]);
    config.breaks[1].enabled = false;
    let mut harness = Harness::new(config);

    for (id, refusal) in [(9, Refusal::BreakGone), (2, Refusal::BreakOff)] {
        for ask in about(id) {
            assert_eq!(respond(&mut harness, ask), Err(refusal), "{ask:?}");
        }
    }
    let gone = Ask::Status { id: BreakId(9) };
    assert_eq!(respond(&mut harness, gone), Err(Refusal::BreakGone));
    let off = Ask::Status { id: BreakId(2) };
    assert!(matches!(
        respond(&mut harness, off),
        Ok(Answer::Status(BreakStatus { enabled: false, .. }))
    ));
}

#[test]
fn a_start_is_refused_while_a_break_is_shown_or_nobody_can_see_it() {
    let start = Ask::Start { id: None };
    let mut harness = Harness::new(config_of(&[(10, 30)]));
    let (answer, effects) = harness.engine.respond(&harness.now, start);
    assert_eq!(answer, Ok(Answer::Done));
    assert_eq!(running_view(&effects).name, "a");
    assert_eq!(respond(&mut harness, start), Err(Refusal::BreakOnScreen));

    let mut harness = Harness::new(config_of(&[(10, 30)]));
    harness.send(Event::Away);
    assert_eq!(respond(&mut harness, start), Err(Refusal::UserAway));

    let mut harness = Harness::new(config_of(&[]));
    assert_eq!(respond(&mut harness, start), Err(Refusal::NothingScheduled));
}

#[test]
fn a_break_on_screen_is_postponed_and_skipped_only_with_its_buttons() {
    type Change = fn(&mut BreakConfig);
    let cases: [(Change, Refusal); 3] = [
        (
            |b| {
                b.controls.show_postpone = false;
                b.controls.show_skip = false;
            },
            Refusal::NotOffered,
        ),
        (|b| b.controls.lock_seconds = 60, Refusal::Locked),
        (
            |b| {
                b.controls.postpone_limit.per_day = Some(0);
                b.controls.skip_limit.per_day = Some(0);
            },
            Refusal::NoneLeft,
        ),
    ];
    for (change, refusal) in cases {
        let (mut harness, _) = on_break(change);
        for ask in [Ask::Postpone { minutes: 1 }, Ask::Skip] {
            assert_eq!(respond(&mut harness, ask), Err(refusal), "{ask:?}");
        }
    }
    let (mut harness, _) = on_break(|_| {});
    assert_eq!(respond(&mut harness, Ask::Skip), Ok(Answer::Done));
    assert_eq!(respond(&mut harness, Ask::Skip), Err(Refusal::NoBreakShown));
}

#[test]
fn the_next_break_is_postponed_only_while_there_is_one_with_a_postpone_left() {
    let ask = Ask::Postpone { minutes: 3 };
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].controls.postpone_limit.per_day = Some(1);
    let mut harness = Harness::new(config);

    assert_eq!(respond(&mut harness, ask), Ok(Answer::Done));
    assert_eq!(respond(&mut harness, ask), Err(Refusal::NoneLeft));

    let mut harness = Harness::new(config_of(&[]));
    assert_eq!(respond(&mut harness, ask), Err(Refusal::NothingScheduled));
}

#[test]
fn pauses_and_resets_wait_for_the_break_on_screen_and_a_due_time_for_the_pause() {
    let id = BreakId(1);
    let due = Ask::DueIn { id, minutes: 1 };
    let (mut harness, _) = on_break(|_| {});
    for ask in [
        Ask::Pause {
            id: None,
            minutes: None,
        },
        Ask::Resume { id: None },
        Ask::Reset { id: None },
        due,
    ] {
        let answer = respond(&mut harness, ask);
        assert_eq!(answer, Err(Refusal::BreakOnScreen), "{ask:?}");
    }

    let mut harness = Harness::new(config_of(&[(10, 30)]));
    command(&mut harness, Command::Pause(None));
    assert_eq!(respond(&mut harness, due), Err(Refusal::Paused));
}

#[test]
fn one_break_is_not_resumed_while_all_are_paused() {
    let mut harness = Harness::new(config_of(&[(10, 30)]));
    pause_break(&mut harness, 1, None);
    command(&mut harness, Command::Pause(Some(Duration::from_secs(60))));
    let one = Ask::Resume {
        id: Some(BreakId(1)),
    };

    assert_eq!(respond(&mut harness, one), Err(Refusal::Paused));
    harness.run(100);
    assert_eq!(status(&harness), Status::NothingScheduled);

    assert_eq!(respond(&mut harness, one), Ok(Answer::Done));
    assert_eq!(harness.run(600), log(&[(600, "show a")]));
}

#[test]
fn the_status_says_when_a_break_comes_due_unless_it_is_paused() {
    let mut harness = Harness::new(config_of(&[(10, 30)]));
    let id = BreakId(1);
    let status = BreakStatus {
        name: "a".to_owned(),
        enabled: true,
        paused: false,
        shown: false,
        due: Some("2027-01-04T09:10:00Z".parse().unwrap()),
    };
    let ask = Ask::Status { id };
    assert_eq!(
        respond(&mut harness, ask),
        Ok(Answer::Status(status.clone()))
    );
    let listed = Answer::Breaks(vec![(id, "a".to_owned())]);
    assert_eq!(respond(&mut harness, Ask::Breaks), Ok(listed));

    let pause = Ask::Pause {
        id: Some(id),
        minutes: Some(5),
    };
    assert_eq!(respond(&mut harness, pause), Ok(Answer::Done));
    let paused = BreakStatus {
        paused: true,
        due: None,
        ..status
    };
    assert_eq!(respond(&mut harness, ask), Ok(Answer::Status(paused)));
}

/// Ticks every 5 s for `secs` while the input stays untouched, then once with
/// the user back.
fn stay_away(harness: &mut Harness, secs: u64) -> Vec<Effect> {
    let mut effects = Vec::new();
    for passed in (5..=secs).step_by(5) {
        harness.skip_ahead(5);
        effects.extend(harness.send(Event::Tick {
            idle: Duration::from_secs(passed),
        }));
    }
    effects.extend(harness.tick());
    effects
}

/// A 10-minute break with 200 s left, left alone for 300 s.
fn time_left_after_a_rest(mode: NaturalBreak) -> Status {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].natural_break = mode;
    let mut harness = Harness::new(config);
    harness.run(400);

    assert_eq!(stay_away(&mut harness, 300), []);
    status(&harness)
}

#[test]
fn a_natural_break_follows_the_choice_of_the_break() {
    assert_eq!(time_left_after_a_rest(NaturalBreak::Pause), next("a", 200));
    assert_eq!(
        time_left_after_a_rest(NaturalBreak::CountBack),
        next("a", 500)
    );
    assert_eq!(
        time_left_after_a_rest(NaturalBreak::ResetAfter { minutes: 3 }),
        next("a", 600)
    );
}

#[test]
fn an_ignored_rest_does_not_delay_the_break() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].natural_break = NaturalBreak::Ignore;
    let mut harness = Harness::new(config);
    harness.run(400);

    let effects = stay_away(&mut harness, 200);

    assert_eq!(running_view(&effects).name, "a");
}

#[test]
fn under_half_a_minute_without_input_is_not_a_rest() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].natural_break = NaturalBreak::Pause;
    let mut harness = Harness::new(config);

    stay_away(&mut harness, 25);

    assert_eq!(status(&harness), next("a", 575));
}

/// Sleeps for `secs`, as the shell reports it.
fn sleep(harness: &mut Harness, secs: u64) -> Vec<Effect> {
    let mut effects = harness.send(Event::Away);
    harness.skip_ahead(secs);
    effects.extend(harness.send(Event::Woke {
        slept: Duration::from_secs(secs),
    }));
    effects
}

#[test]
fn sleeping_counts_as_a_rest() {
    let mut harness = Harness::new(config_of(&[(60, 600)]));
    harness.run(3000);

    sleep(&mut harness, 11 * 60);

    assert_eq!(status(&harness), next("a", 3600));
    assert_eq!(harness.run(10), log(&[]));
}

#[test]
fn nothing_starts_while_the_screens_are_off() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].natural_break = NaturalBreak::Ignore;
    let mut harness = Harness::new(config);
    harness.run(500);

    harness.send(Event::Away);

    assert_eq!(harness.engine.next_wakeup(&harness.now), None);
    assert_eq!(harness.run(200), log(&[]));
    harness.send(Event::Woke {
        slept: Duration::ZERO,
    });
    assert_eq!(harness.run(1), log(&[(1, "show a")]));
}

#[test]
fn a_break_that_ran_out_during_sleep_is_over_on_wake() {
    let mut harness = Harness::new(config_of(&[(1, 30)]));
    harness.run(60);

    let effects = sleep(&mut harness, 100);

    assert_eq!(effects, [Effect::EndBreak(BreakId(1))]);
}

#[test]
fn a_fixed_time_missed_during_sleep_does_not_fire_late() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].schedule = Schedule::Hourly {
        minutes: vec![Minute::try_from(30).unwrap()],
    };
    let mut harness = Harness::new(config);

    sleep(&mut harness, 45 * 60);

    assert_eq!(status(&harness), next("a", 45 * 60));
    assert_eq!(harness.run(10), log(&[]));
}

#[test]
fn a_clock_change_keeps_countdowns_and_follows_fixed_times() {
    let mut config = config_of(&[(10, 30), (10, 30)]);
    config.breaks[1].schedule = Schedule::Once {
        at: "2027-01-04T11:00:00".parse().unwrap(),
    };
    let mut harness = Harness::new(config);
    harness.run(100);

    harness.skip_ahead(3600);
    harness.send(Event::ClockChanged {
        shift: SignedDuration::from_secs(3600),
    });

    assert_eq!(status(&harness), next("a", 500));
    assert_eq!(harness.run(500), log(&[(500, "show a")]));
}

#[test]
fn a_new_time_zone_moves_a_one_time_break() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].schedule = Schedule::Once {
        at: "2027-01-04T18:00:00".parse().unwrap(),
    };
    let mut harness = Harness::new(config);
    let zone = jiff::tz::TimeZone::get("Asia/Ho_Chi_Minh").unwrap();
    harness.now = harness.now.with_time_zone(zone);

    harness.send(Event::ClockChanged {
        shift: SignedDuration::ZERO,
    });

    // 09:00 UTC is 16:00 there.
    assert_eq!(status(&harness), next("a", 2 * 3600));
}

/// One break at half past every hour, or once at `at`, with 5-minute postpones.
fn fixed(at: Option<&str>) -> Harness {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].schedule = at.map_or_else(
        || Schedule::Hourly {
            minutes: vec![Minute::try_from(30).unwrap()],
        },
        |at| Schedule::Once {
            at: at.parse().unwrap(),
        },
    );
    Harness::new(config)
}

fn pause_and_resume(harness: &mut Harness) {
    command(harness, Command::Pause(None));
    command(harness, Command::Resume);
}

fn set_clock_forward(harness: &mut Harness, secs: i64) {
    let shift = SignedDuration::from_secs(secs);
    harness.now = harness.now.checked_add(shift).unwrap();
    harness.send(Event::ClockChanged { shift });
}

#[test]
fn a_pause_of_one_break_keeps_its_length_when_the_clock_is_set() {
    for shift in [7200, -7200] {
        for all in [None, Some(Duration::from_secs(30))] {
            let mut harness = Harness::new(config_of(&[(10, 30)]));
            harness.run(100);
            if all.is_some() {
                command(&mut harness, Command::Pause(all));
            }
            pause_break(&mut harness, 1, Some(60));

            set_clock_forward(&mut harness, shift);

            let paused = &harness.menu.as_ref().unwrap().paused;
            assert_eq!(paused[0].remaining, Some(Duration::from_secs(60)));
            harness.run(59);
            assert_eq!(status(&harness), Status::NothingScheduled);
            harness.run(1);
            assert_eq!(status(&harness), next("a", 500), "{shift} {all:?}");
        }
    }
}

#[test]
fn a_skipped_hourly_break_stays_skipped_after_resume_and_a_clock_change() {
    let mut harness = fixed(None);
    command(&mut harness, Command::SkipNext);
    assert_eq!(status(&harness), next("a", 5400));
    harness.skip_ahead(300);

    pause_and_resume(&mut harness);
    assert_eq!(status(&harness), next("a", 5100));

    set_clock_forward(&mut harness, 60);
    assert_eq!(status(&harness), next("a", 5040));
}

#[test]
fn a_clock_set_far_back_forgets_the_skipped_time() {
    let mut harness = fixed(None);
    command(&mut harness, Command::SkipNext);

    set_clock_forward(&mut harness, -24 * 3600);

    assert_eq!(status(&harness), next("a", 1800));
}

#[test]
fn a_postponed_fixed_time_survives_resume_and_a_clock_change() {
    for (at, ahead) in [(None, 2100), (Some("2027-01-04T18:00:00"), 9 * 3600 + 300)] {
        let mut harness = fixed(at);
        command(&mut harness, Command::PostponeNext);
        assert_eq!(status(&harness), next("a", ahead));
        harness.skip_ahead(300);

        pause_and_resume(&mut harness);
        assert_eq!(status(&harness), next("a", ahead - 300));

        set_clock_forward(&mut harness, 60);
        assert_eq!(status(&harness), next("a", ahead - 360));
    }
}

#[test]
fn a_break_postponed_on_screen_counts_down_for_fixed_schedules_too() {
    for at in [None, Some("2027-01-04T09:30:00")] {
        let mut harness = fixed(at);
        harness.run(1800);
        command(&mut harness, Command::Postpone);

        command(&mut harness, Command::Pause(None));
        harness.skip_ahead(600);
        command(&mut harness, Command::Resume);
        assert_eq!(status(&harness), next("a", 300));

        set_clock_forward(&mut harness, 3600);
        assert_eq!(status(&harness), next("a", 300));
        assert!(harness.engine.config().breaks[0].enabled);
    }
}

fn set_once(harness: &mut Harness, at: &str) -> Vec<Effect> {
    let mut config = harness.engine.config().clone();
    config.breaks[0].schedule = Schedule::Once {
        at: at.parse().unwrap(),
    };
    harness.send(Event::ConfigChanged(config))
}

#[test]
fn editing_a_one_time_break_through_the_past_keeps_it_on() {
    let mut harness = fixed(Some("2027-01-04T17:00:00"));

    set_once(&mut harness, "2027-01-04T08:00:00");
    assert!(harness.engine.config().breaks[0].enabled);
    assert_eq!(status(&harness), Status::NothingScheduled);

    set_once(&mut harness, "2027-01-05T09:00:00");
    assert_eq!(status(&harness), next("a", 24 * 3600));
}

#[test]
fn a_new_time_switches_a_one_time_break_that_is_over_on_again() {
    let mut harness = fixed(Some("2027-01-04T09:01:00"));
    harness.run(90);
    assert!(!harness.engine.config().breaks[0].enabled);

    let effects = set_once(&mut harness, "2027-01-04T10:00:00");

    assert!(matches!(&effects[..], [Effect::Save(saved)] if saved.breaks[0].enabled));
    assert_eq!(status(&harness), next("a", 3510));
}

#[test]
fn a_new_time_leaves_a_break_the_user_switched_off() {
    let mut harness = fixed(Some("2027-01-04T17:00:00"));
    let mut config = harness.engine.config().clone();
    config.set_break_enabled(BreakId(1), false);
    harness.send(Event::ConfigChanged(config));

    set_once(&mut harness, "2027-01-04T18:00:00");

    assert!(!harness.engine.config().breaks[0].enabled);
}

#[test]
fn sleep_past_the_end_of_a_pause_counts_as_a_rest() {
    for tick_before_wake in [false, true] {
        let mut harness = Harness::new(config_of(&[(10, 30)]));
        harness.run(540);
        command(&mut harness, Command::Pause(Some(Duration::from_secs(900))));
        harness.skip_ahead(300);
        harness.send(Event::Away);
        harness.skip_ahead(9 * 3600);
        if tick_before_wake {
            harness.tick();
        }

        harness.send(Event::Woke {
            slept: Duration::from_secs(9 * 3600),
        });

        assert_eq!(status(&harness), next("a", 600));
    }
}

#[test]
fn reset_gives_the_per_break_allowance_back() {
    let (mut harness, _) = on_break(|b| {
        b.controls.postpone_minutes = 1;
        b.controls.postpone_limit.per_break = Some(1);
    });
    command(&mut harness, Command::Postpone);
    assert!(!harness.menu.as_ref().unwrap().can_postpone_next);

    command(&mut harness, Command::Reset);

    assert!(harness.menu.unwrap().can_postpone_next);
}

/// `fixed(None)` at another moment, with `mode` for the time away.
fn hourly_at(at: &str, mode: NaturalBreak) -> Harness {
    let mut config = fixed(None).engine.config().clone();
    config.breaks[0].natural_break = mode;
    Harness::starting(at, config)
}

const FIVE_MINUTE_RESET: NaturalBreak = NaturalBreak::ResetAfter { minutes: 5 };

#[test]
fn a_long_rest_drops_the_mark_close_after_the_return() {
    let mut harness = hourly_at("2027-01-04T09:10:00[UTC]", FIVE_MINUTE_RESET);

    stay_away(&mut harness, 19 * 60);

    // Back at 9:29: 9:30 is dropped, and 10:30 is next.
    assert_eq!(status(&harness), next("a", 61 * 60));
    assert_eq!(harness.run(61 * 60), log(&[(61 * 60, "show a")]));
}

#[test]
fn a_rest_well_before_a_mark_keeps_it() {
    let mut harness = hourly_at("2027-01-04T08:35:00[UTC]", FIVE_MINUTE_RESET);

    stay_away(&mut harness, 10 * 60);

    assert_eq!(status(&harness), next("a", 45 * 60));
}

#[test]
fn a_mark_stays_unless_the_rest_is_long_enough_and_counts() {
    for (mode, rest) in [
        (FIVE_MINUTE_RESET, 3 * 60),
        (NaturalBreak::Ignore, 19 * 60),
        (NaturalBreak::Pause, 19 * 60),
        (NaturalBreak::CountBack, 19 * 60),
    ] {
        let mut harness = hourly_at("2027-01-04T09:10:00[UTC]", mode);

        stay_away(&mut harness, rest);

        assert_eq!(status(&harness), next("a", 20 * 60 - rest), "{mode:?}");
    }
}

#[test]
fn sleep_drops_a_close_mark_like_any_rest() {
    let mut harness = hourly_at("2027-01-04T09:10:00[UTC]", FIVE_MINUTE_RESET);

    sleep(&mut harness, 19 * 60);

    assert_eq!(status(&harness), next("a", 61 * 60));
}

#[test]
fn a_mark_dropped_by_a_rest_stays_dropped_after_resume_and_a_clock_change() {
    // Marks 10 minutes apart on average: 9:30 and 9:31 are both too close.
    let mut config = hourly_at("2027-01-04T09:00:00[UTC]", FIVE_MINUTE_RESET)
        .engine
        .config()
        .clone();
    config.breaks[0].schedule = Schedule::Hourly {
        minutes: [0, 10, 20, 30, 31, 50]
            .map(|minute| Minute::try_from(minute).unwrap())
            .to_vec(),
    };
    let mut harness = Harness::starting("2027-01-04T09:21:00[UTC]", config);
    stay_away(&mut harness, 8 * 60);
    assert_eq!(status(&harness), next("a", 21 * 60));

    pause_and_resume(&mut harness);
    assert_eq!(status(&harness), next("a", 21 * 60));

    set_clock_forward(&mut harness, 30);
    assert_eq!(status(&harness), next("a", 21 * 60 - 30));
}

#[test]
fn a_long_rest_replaces_a_break_postponed_on_screen() {
    let mut harness = hourly_at("2027-01-04T09:00:00[UTC]", FIVE_MINUTE_RESET);
    harness.run(1800);
    command(&mut harness, Command::Postpone);

    assert_eq!(stay_away(&mut harness, 5 * 60), []);

    assert_eq!(status(&harness), next("a", 55 * 60));
}

#[test]
fn a_one_time_break_due_during_sleep_shows_on_return() {
    let mut harness = fixed(Some("2027-01-04T09:30:00"));

    assert_eq!(sleep(&mut harness, 3600), []);

    assert_eq!(harness.run(1), log(&[(1, "show a")]));
    harness.run(30);
    assert!(!harness.engine.config().breaks[0].enabled);
}

#[test]
fn a_clock_report_ahead_of_the_wake_keeps_a_one_time_break() {
    let mut harness = fixed(Some("2027-01-04T09:30:00"));
    harness.send(Event::Away);
    harness.skip_ahead(3600);

    harness.send(Event::ClockChanged {
        shift: SignedDuration::from_secs(2),
    });
    harness.send(Event::Woke {
        slept: Duration::from_secs(3600),
    });

    assert_eq!(harness.run(1), log(&[(1, "show a")]));
}

#[test]
fn a_clock_report_right_after_the_wake_keeps_a_one_time_break() {
    let mut harness = fixed(Some("2027-01-04T09:30:00"));
    sleep(&mut harness, 3600);

    harness.send(Event::ClockChanged {
        shift: SignedDuration::from_secs(2),
    });

    assert_eq!(harness.run(1), log(&[(1, "show a")]));
}

#[test]
fn a_start_command_shows_nothing_while_the_screens_are_off() {
    let mut harness = Harness::new(config_of(&[(10, 30)]));
    harness.send(Event::Away);

    assert_eq!(command(&mut harness, Command::StartNext), []);
    assert_eq!(command(&mut harness, Command::Start(BreakId(1))), []);
}

#[test]
fn a_shortcut_presses_the_running_break_or_the_next_one() {
    let mut harness = Harness::new(config_of(&[(1, 30)]));
    let meant =
        |harness: &Harness| HotkeyAction::ALL.map(|action| harness.engine.command_for(action));

    assert_eq!(
        meant(&harness),
        [
            Command::StartNext,
            Command::PostponeNext,
            Command::SkipNext,
            Command::TogglePause
        ]
    );
    harness.run(60);
    assert_eq!(
        meant(&harness),
        [
            Command::StartNext,
            Command::Postpone,
            Command::Skip,
            Command::TogglePause
        ]
    );
}

#[test]
fn toggling_the_pause_pauses_and_resumes() {
    let mut harness = Harness::new(config_of(&[(10, 30)]));

    command(&mut harness, Command::TogglePause);
    assert_eq!(status(&harness), Status::Paused { remaining: None });
    command(&mut harness, Command::TogglePause);
    assert_eq!(status(&harness), next("a", 600));
}

#[test]
fn a_url_starts_an_enabled_break_by_its_name() {
    let mut config = config_of(&[(10, 30), (10, 30)]);
    config.breaks[1].enabled = false;
    let harness = Harness::new(config);
    let asked = |name: &str| {
        harness.engine.command_asked(&Request::Start {
            name: Some(name.to_owned()),
        })
    };

    assert_eq!(asked("a"), Some(Command::Start(BreakId(1))));
    assert_eq!(asked("b"), None);
    assert_eq!(asked("c"), None);
    assert_eq!(harness.engine.command_asked(&Request::Settings), None);
}

#[test]
fn a_url_skip_is_held_to_the_limit() {
    let (mut harness, _) = on_break(|b| b.controls.skip_limit.per_day = Some(0));
    let asked = harness.engine.command_asked(&Request::Skip).unwrap();

    assert_eq!(asked, Command::Skip);
    assert_eq!(command(&mut harness, asked), []);
    assert!(matches!(status(&harness), Status::OnBreak { .. }));
}

/// Adds a rule that holds while an app runs full screen.
fn on_full_screen(config: &mut Config, outcome: RuleOutcome) -> RuleId {
    let id = config.add_rule(Condition::FullScreen);
    config.rule_mut(id).unwrap().outcome = outcome;
    id
}

fn full_screen(harness: &mut Harness, full_screen: bool) {
    harness.send(Event::Conditions(Snapshot {
        full_screen,
        ..Snapshot::default()
    }));
}

#[test]
fn a_skip_rule_passes_the_break_without_using_a_skip() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].controls.skip_limit = Limit {
        per_day: Some(1),
        ..Limit::default()
    };
    config.breaks[0].actions = vec![Action {
        id: ActionId(1),
        timing: Timing::Skipped,
        kind: ActionKind::Flash,
    }];
    on_full_screen(&mut config, RuleOutcome::Skip);
    let mut harness = Harness::new(config);
    full_screen(&mut harness, true);
    harness.skip_ahead(600);

    assert_eq!(harness.tick(), []);
    assert_eq!(status(&harness), next("a", 600));
    assert!(harness.menu.as_ref().unwrap().can_skip_next);
}

#[test]
fn a_postpone_rule_moves_the_break_for_as_long_as_it_holds() {
    let mut config = config_of(&[(10, 30)]);
    on_full_screen(&mut config, RuleOutcome::Postpone { minutes: 3 });
    let mut harness = Harness::new(config);
    full_screen(&mut harness, true);

    assert_eq!(harness.run(780), log(&[]));
    full_screen(&mut harness, false);
    assert_eq!(harness.run(180), log(&[(180, "show a")]));
}

#[test]
fn the_upper_rule_wins_and_a_rule_covers_only_its_breaks() {
    let mut config = config_of(&[(10, 30), (10, 5)]);
    let postpone = on_full_screen(&mut config, RuleOutcome::Postpone { minutes: 1 });
    on_full_screen(&mut config, RuleOutcome::Skip);
    config.rule_mut(postpone).unwrap().breaks = AppliesTo::Only {
        breaks: vec![BreakId(1)],
    };
    let mut harness = Harness::new(config);
    full_screen(&mut harness, true);
    harness.skip_ahead(600);

    assert_eq!(harness.tick(), []);
    assert_eq!(status(&harness), next("a", 60));
}

#[test]
fn a_ruled_out_break_does_not_cost_the_one_below_its_turn() {
    let mut config = config_of(&[(10, 30), (10, 5)]);
    let skip = on_full_screen(&mut config, RuleOutcome::Skip);
    config.rule_mut(skip).unwrap().breaks = AppliesTo::Only {
        breaks: vec![BreakId(1)],
    };
    let mut harness = Harness::new(config);
    full_screen(&mut harness, true);

    assert_eq!(harness.run(600), log(&[(600, "show b")]));
}

#[test]
fn a_disabled_rule_and_a_start_of_the_users_are_not_held_back() {
    let mut config = config_of(&[(10, 30)]);
    let skip = on_full_screen(&mut config, RuleOutcome::Skip);
    let mut harness = Harness::new(config.clone());
    full_screen(&mut harness, true);

    let effects = command(&mut harness, Command::StartNext);
    assert!(matches!(effects.first(), Some(Effect::ShowBreak(_))));

    config.rule_mut(skip).unwrap().enabled = false;
    let mut harness = Harness::new(config);
    full_screen(&mut harness, true);
    assert_eq!(harness.run(600), log(&[(600, "show a")]));
}

#[test]
fn a_skip_rule_switches_a_one_time_break_off() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].schedule = Schedule::Once {
        at: "2027-01-04T09:10:00".parse().unwrap(),
    };
    on_full_screen(&mut config, RuleOutcome::Skip);
    let mut harness = Harness::new(config);
    full_screen(&mut harness, true);
    harness.skip_ahead(600);

    harness.tick();

    assert!(!harness.engine.config().breaks[0].enabled);
}

#[test]
fn a_ruled_out_break_is_not_announced() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].actions = vec![Action {
        id: ActionId(1),
        timing: Timing::BeforeStart { secs: 60 },
        kind: ActionKind::Flash,
    }];
    on_full_screen(&mut config, RuleOutcome::Skip);
    let mut harness = Harness::new(config);
    full_screen(&mut harness, true);
    harness.skip_ahead(500);

    assert_eq!(
        harness.engine.next_wakeup(&harness.now).unwrap().as_secs(),
        15
    );
    harness.skip_ahead(50);
    assert_eq!(harness.tick(), []);
}

/// One break of ten minutes under a rest rule.
fn resting(mode: NaturalBreak) -> Harness {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].natural_break = mode;
    on_full_screen(&mut config, RuleOutcome::Rest);
    Harness::new(config)
}

#[test]
fn a_rest_rule_moves_the_countdown_while_it_holds() {
    let mut harness = resting(NaturalBreak::Pause);
    full_screen(&mut harness, true);
    harness.run(300);
    full_screen(&mut harness, false);

    assert_eq!(harness.run(600), log(&[(600, "show a")]));
}

#[test]
fn a_rest_rule_holds_a_due_break_until_it_ends() {
    let mut harness = resting(NaturalBreak::ResetAfter { minutes: 5 });
    harness.run(590);
    full_screen(&mut harness, true);

    assert_eq!(harness.run(110), log(&[]));
    assert_eq!(
        harness.engine.next_wakeup(&harness.now),
        Some(Duration::from_secs(15))
    );
    full_screen(&mut harness, false);
    assert_eq!(harness.run(1), log(&[(1, "show a")]));
}

#[test]
fn a_long_enough_rest_by_rule_counts_the_break_again() {
    let mut harness = resting(NaturalBreak::ResetAfter { minutes: 5 });
    harness.run(590);
    full_screen(&mut harness, true);

    assert_eq!(harness.run(410), log(&[]));
    full_screen(&mut harness, false);
    assert_eq!(harness.run(601), log(&[(601, "show a")]));
}

#[test]
fn a_rest_rule_does_nothing_for_a_break_that_ignores_rests() {
    let mut harness = resting(NaturalBreak::Ignore);
    full_screen(&mut harness, true);

    assert_eq!(harness.run(600), log(&[(600, "show a")]));
}

#[test]
fn a_one_time_break_waits_for_the_rest_rule_to_end() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].schedule = Schedule::Once {
        at: "2027-01-04T09:10:00".parse().unwrap(),
    };
    on_full_screen(&mut config, RuleOutcome::Rest);
    let mut harness = Harness::new(config);
    full_screen(&mut harness, true);

    assert_eq!(harness.run(900), log(&[]));
    full_screen(&mut harness, false);
    assert_eq!(harness.run(1), log(&[(1, "show a")]));
}

#[test]
fn time_under_a_rule_is_not_counted_again_as_time_without_input() {
    let mut harness = resting(NaturalBreak::Pause);
    full_screen(&mut harness, true);
    harness.run(100);
    full_screen(&mut harness, false);
    for (step, idle) in [(1, 20), (20, 41)] {
        harness.skip_ahead(step);
        harness.send(Event::Tick {
            idle: Duration::from_secs(idle),
        });
    }

    // 99 s under the rule and the 21 s without input that followed it.
    assert_eq!(status(&harness), next("a", 599));
}

#[test]
fn a_held_break_is_postponed_from_now() {
    let mut harness = resting(NaturalBreak::ResetAfter { minutes: 60 });
    harness.run(590);
    full_screen(&mut harness, true);
    harness.run(100);

    command(&mut harness, Command::PostponeNext);

    assert_eq!(status(&harness), next("a", 300));
}

#[test]
fn a_rest_rule_silences_the_announcement_of_the_break() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].actions = vec![Action {
        id: ActionId(1),
        timing: Timing::BeforeStart { secs: 60 },
        kind: ActionKind::Flash,
    }];
    on_full_screen(&mut config, RuleOutcome::Rest);
    let mut harness = Harness::new(config);
    harness.run(550);

    let effects = harness.send(Event::Conditions(Snapshot {
        full_screen: true,
        ..Snapshot::default()
    }));

    assert_eq!(effects, [Effect::SilenceLoops(BreakId(1))]);
}

fn script_rule(config: &mut Config, path: &str, outcome: RuleOutcome) -> RuleId {
    let id = config.add_rule(Condition::Script {
        path: path.to_owned(),
    });
    config.rule_mut(id).unwrap().outcome = outcome;
    id
}

/// The rules and run numbers of the scripts asked for.
fn asked(effects: &[Effect]) -> Vec<(RuleId, u64)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::CheckScript { rule, check, .. } => Some((*rule, *check)),
            _ => None,
        })
        .collect()
}

fn answer(harness: &mut Harness, (rule, check): (RuleId, u64), matched: bool) -> Vec<Effect> {
    harness.send(Event::ScriptAnswered {
        rule,
        check,
        matched,
    });
    harness.tick()
}

/// A break of ten minutes that has just come due and asked its script.
fn asking(outcome: RuleOutcome) -> (Harness, (RuleId, u64)) {
    let mut config = config_of(&[(10, 30)]);
    let rule = script_rule(&mut config, "/tmp/check.sh", outcome);
    let mut harness = Harness::new(config);
    harness.skip_ahead(600);
    let effects = harness.tick();
    assert_eq!(asked(&effects), [(rule, 1)]);
    assert_eq!(effects.len(), 1);
    (harness, (rule, 1))
}

#[test]
fn a_break_waits_for_its_script_and_follows_the_answer() {
    let (mut harness, run) = asking(RuleOutcome::Skip);
    assert!(harness.engine.next_wakeup(&harness.now).unwrap() <= SCRIPT_LIMIT);
    assert_eq!(harness.tick(), []);

    assert_eq!(answer(&mut harness, run, true), []);
    assert_eq!(status(&harness), next("a", 600));

    let (mut harness, run) = asking(RuleOutcome::Skip);
    let effects = answer(&mut harness, run, false);
    assert!(matches!(effects.first(), Some(Effect::ShowBreak(_))));
}

#[test]
fn a_silent_script_does_not_match_and_its_late_answer_is_dropped() {
    let (mut harness, run) = asking(RuleOutcome::Skip);

    assert_eq!(harness.run(5), log(&[(5, "show a")]));
    assert!(matches!(
        &answer(&mut harness, run, true)[..],
        [] | [Effect::UpdateBreak(_)]
    ));
}

#[test]
fn breaks_due_together_share_one_run_of_each_script() {
    let mut config = config_of(&[(10, 30), (10, 5)]);
    let first = script_rule(&mut config, "/tmp/one.sh", RuleOutcome::Skip);
    let second = script_rule(&mut config, "/tmp/two.sh", RuleOutcome::Skip);
    on_full_screen(&mut config, RuleOutcome::Skip);
    script_rule(&mut config, "/tmp/below.sh", RuleOutcome::Skip);
    let mut harness = Harness::new(config);
    full_screen(&mut harness, true);
    harness.skip_ahead(600);

    // Only those above the rule that already holds, all at once.
    assert_eq!(asked(&harness.tick()), [(first, 1), (second, 2)]);
    assert_eq!(asked(&answer(&mut harness, (first, 1), false)), []);
    assert_eq!(asked(&answer(&mut harness, (second, 2), false)), []);
    assert_eq!(status(&harness), next("a", 600));
}

#[test]
fn a_break_below_one_that_is_asking_keeps_its_turn() {
    let mut config = config_of(&[(10, 30), (10, 5)]);
    let rule = script_rule(&mut config, "/tmp/check.sh", RuleOutcome::Skip);
    config.rule_mut(rule).unwrap().breaks = AppliesTo::Only {
        breaks: vec![BreakId(1)],
    };
    let mut harness = Harness::new(config);
    harness.skip_ahead(600);
    harness.tick();

    let effects = answer(&mut harness, (rule, 1), true);

    assert!(matches!(effects.first(), Some(Effect::ShowBreak(view)) if view.name == "b"));
}

#[test]
fn a_rest_by_script_is_asked_again_every_minute_until_it_ends() {
    let (mut harness, run) = asking(RuleOutcome::Rest);
    assert_eq!(answer(&mut harness, run, true), []);

    let mut runs = Vec::new();
    for second in 1..=64 {
        harness.skip_ahead(1);
        let effects = harness.tick();
        runs.extend(asked(&effects).into_iter().map(|run| (second, run)));
    }
    assert_eq!(runs, [(60, (run.0, 2))]);

    // The default choice counts again only after ten minutes of rest.
    let effects = answer(&mut harness, (run.0, 2), false);
    assert!(matches!(effects.first(), Some(Effect::ShowBreak(_))));
}

#[test]
fn a_pause_or_an_absence_drops_the_question() {
    for interrupt in [Event::Command(Command::Pause(None)), Event::Away] {
        let (mut harness, run) = asking(RuleOutcome::Skip);
        harness.send(interrupt);
        harness.tick();

        assert_eq!(answer(&mut harness, run, true), []);
        assert_eq!(harness.engine.script_deadline(), None);
    }
}

fn hold(harness: &Harness) -> Option<Hold> {
    harness.menu.as_ref().unwrap().hold.clone()
}

#[test]
fn the_menu_names_the_rule_that_acts_on_the_next_break() {
    let mut harness = resting(NaturalBreak::Pause);
    harness.tick();
    assert_eq!(hold(&harness), None);

    full_screen(&mut harness, true);

    assert_eq!(
        hold(&harness),
        Some(Hold::Rule {
            condition: Condition::FullScreen,
            outcome: RuleOutcome::Rest,
        })
    );
}

#[test]
fn the_menu_says_that_a_script_is_being_asked() {
    let (mut harness, run) = asking(RuleOutcome::Rest);
    assert_eq!(hold(&harness), Some(Hold::CheckingScript));

    answer(&mut harness, run, true);

    assert!(matches!(hold(&harness), Some(Hold::Rule { .. })));
}

#[test]
fn the_menu_says_that_the_user_is_resting() {
    for (mode, expected) in [
        (NaturalBreak::Pause, Some(Hold::Resting)),
        (NaturalBreak::Ignore, None),
    ] {
        let mut harness = resting(mode);
        harness.skip_ahead(60);

        harness.send(Event::Tick {
            idle: Duration::from_secs(40),
        });

        assert_eq!(hold(&harness), expected, "{mode:?}");
    }
}

fn calendar_break(at: EventEdge) -> Config {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].schedule = Schedule::Calendar {
        filter: CalendarFilter::default(),
        at,
    };
    config
}

/// Tells the engine of one event, given in seconds from now.
fn hear_of_event(harness: &mut Harness, start: i64, end: i64) {
    let now = harness.now.timestamp();
    let at = |secs| now + SignedDuration::from_secs(secs);
    let event = CalendarEvent {
        calendar: "work".to_owned(),
        title: "call".to_owned(),
        location: String::new(),
        notes: String::new(),
        url: String::new(),
        start: at(start),
        end: at(end),
    };
    harness.send(Event::Conditions(Snapshot {
        events: vec![event],
        ..Snapshot::default()
    }));
}

#[test]
fn a_calendar_break_follows_its_event_when_it_moves() {
    let mut harness = Harness::new(calendar_break(EventEdge::End));
    harness.tick();
    assert_eq!(status(&harness), Status::NothingScheduled);

    hear_of_event(&mut harness, 60, 300);
    assert_eq!(status(&harness), next("a", 300));
    hear_of_event(&mut harness, 60, 120);

    assert_eq!(harness.run(400), log(&[(120, "show a"), (150, "end 1")]));
}

#[test]
fn a_skipped_event_does_not_come_due_again() {
    let mut harness = Harness::new(calendar_break(EventEdge::Start));
    hear_of_event(&mut harness, 60, 300);

    command(&mut harness, Command::SkipNext);
    hear_of_event(&mut harness, 60, 400);

    assert_eq!(harness.run(100), log(&[]));
}

#[test]
fn a_postponed_calendar_break_keeps_its_time_when_the_event_changes() {
    let mut harness = Harness::new(calendar_break(EventEdge::Start));
    hear_of_event(&mut harness, 60, 300);
    command(&mut harness, Command::PostponeNext);

    hear_of_event(&mut harness, 30, 300);

    assert_eq!(status(&harness), next("a", 360));
}

#[test]
fn an_event_that_starts_during_sleep_does_not_fire_late() {
    let mut harness = Harness::new(calendar_break(EventEdge::Start));
    hear_of_event(&mut harness, 60, 300);

    sleep(&mut harness, 600);

    assert_eq!(harness.run(100), log(&[]));
}

fn waiting_config(breaks: &[(u32, u32)]) -> Config {
    let mut config = config_of(breaks);
    config.breaks[0].start = StartMode::WhenIdle;
    config
}

fn idle(harness: &mut Harness, secs: u64) -> Vec<Effect> {
    harness.skip_ahead(1);
    harness.send(Event::Tick {
        idle: Duration::from_secs(secs),
    })
}

fn menu_hold(harness: &Harness) -> Option<Hold> {
    harness.menu.as_ref().and_then(|menu| menu.hold.clone())
}

#[test]
fn a_waiting_break_starts_once_the_user_pauses() {
    let mut harness = Harness::new(waiting_config(&[(1, 30)]));
    harness.run(60);

    assert_eq!(
        menu_hold(&harness),
        Some(Hold::WaitingForIdle {
            at_most: Duration::from_secs(60)
        })
    );
    assert!(idle(&mut harness, 14).is_empty());
    assert!(matches!(
        idle(&mut harness, 15).first(),
        Some(Effect::ShowBreak(_))
    ));
    assert_eq!(menu_hold(&harness), None);
}

#[test]
fn a_waiting_break_starts_after_a_minute_at_the_latest() {
    let mut harness = Harness::new(waiting_config(&[(1, 30)]));

    assert_eq!(harness.run(130), log(&[(120, "show a")]));
}

#[test]
fn a_break_below_a_waiting_one_keeps_its_turn_until_that_one_starts() {
    let mut harness = Harness::new(waiting_config(&[(1, 30), (1, 10)]));
    harness.run(70);

    command(&mut harness, Command::SkipNext);

    assert_eq!(harness.run(1), log(&[(1, "show b")]));
}

#[test]
fn skipping_a_waiting_break_ends_the_wait() {
    let mut harness = Harness::new(waiting_config(&[(1, 30)]));
    harness.run(70);

    command(&mut harness, Command::SkipNext);

    assert_eq!(menu_hold(&harness), None);
    assert_eq!(status(&harness), next("a", 60));
}

#[test]
fn a_pause_ends_the_wait_and_a_new_one_counts_in_full() {
    let mut harness = Harness::new(waiting_config(&[(1, 30)]));
    harness.run(90);

    command(&mut harness, Command::Pause(None));
    command(&mut harness, Command::Resume);

    assert_eq!(harness.run(70), log(&[(61, "show a")]));
}

fn asking_config(limit: Limit) -> Config {
    let mut config = config_of(&[(1, 30)]);
    config.breaks[0].start = StartMode::Ask { secs: 20 };
    config.breaks[0].controls.skip_limit = limit;
    config
}

#[test]
fn an_asked_break_starts_by_itself_after_its_seconds() {
    let mut harness = Harness::new(asking_config(Limit::default()));
    harness.run(59);
    harness.skip_ahead(1);

    let effects = harness.tick();

    assert!(matches!(
        &effects[..],
        [Effect::AskToStart(view)] if view.remaining == Duration::from_secs(20)
            && view.skip == Button::Enabled
    ));
    assert_eq!(menu_hold(&harness), Some(Hold::Asking));
    assert_eq!(harness.run(20), log(&[(20, "show a")]));
}

#[test]
fn answering_the_question_closes_it() {
    for (answer, shows) in [
        (Command::StartNext, true),
        (Command::PostponeNext, false),
        (Command::SkipNext, false),
    ] {
        let mut harness = Harness::new(asking_config(Limit::default()));
        harness.run(60);

        let effects = command(&mut harness, answer);

        assert!(effects.contains(&Effect::EndPrompt), "{answer:?}");
        let shown = effects.iter().any(|e| matches!(e, Effect::ShowBreak(_)));
        assert_eq!(shown, shows, "{answer:?}");
    }
}

#[test]
fn a_used_up_skip_is_greyed_and_going_away_closes_the_question() {
    let mut harness = Harness::new(asking_config(Limit {
        per_day: Some(0),
        ..Limit::default()
    }));
    harness.run(59);
    harness.skip_ahead(1);

    let asked = harness.tick();

    assert!(matches!(
        &asked[..],
        [Effect::AskToStart(view)] if view.skip == Button::Disabled
    ));
    assert_eq!(harness.send(Event::Away), [Effect::EndPrompt]);
}

fn staying(allow_end_early: bool) -> Harness {
    let mut config = config_of(&[(1, 30)]);
    config.breaks[0].stay_until_ended = true;
    config.breaks[0].controls.allow_end_early = allow_end_early;
    config.breaks[0].controls.lock_seconds = 300;
    let mut harness = Harness::new(config);
    harness.run(60);
    harness
}

#[test]
fn a_break_that_stays_is_left_only_with_end_break() {
    let mut harness = staying(false);
    harness.skip_ahead(1);
    let running = running_view(&harness.tick());
    assert_eq!(running.end_early, Button::Disabled);
    assert!(command(&mut harness, Command::EndEarly).is_empty());

    assert_eq!(harness.run(100), log(&[]));
    harness.skip_ahead(1);
    let view = running_view(&harness.tick());

    assert_eq!(view.remaining, Duration::ZERO);
    assert_eq!(
        (view.postpone, view.skip, view.end_early),
        (Button::Hidden, Button::Hidden, Button::Enabled)
    );
    assert_eq!(view.lock_remaining, Duration::ZERO);
    let ended = command(&mut harness, Command::EndEarly);
    assert!(ended.contains(&Effect::EndBreak(BreakId(1))));
    assert_eq!(status(&harness), next("a", 60));
}

#[test]
fn a_break_that_stays_survives_sleep_without_spinning_the_timer() {
    let mut harness = staying(true);

    sleep(&mut harness, 3600);

    assert!(matches!(status(&harness), Status::OnBreak { .. }));
    assert_eq!(harness.engine.next_wakeup(&harness.now), None);
}

#[test]
fn only_a_break_that_ran_its_full_time_counts_as_completed() {
    let mut config = config_of(&[(1, 30)]);
    config.breaks[0].show_counts = true;
    config.breaks[0].controls.allow_end_early = true;
    let mut harness = Harness::new(config);
    harness.run(100);

    for pressed in [Command::EndEarly, Command::Skip, Command::Postpone] {
        command(&mut harness, Command::StartNext);
        command(&mut harness, pressed);
    }
    let view = running_view(&command(&mut harness, Command::StartNext));

    assert_eq!(
        view.counts,
        Some(Counts {
            postponed: 1,
            skipped: 1,
            completed: 1,
        })
    );
}

#[test]
fn a_break_gives_way_to_one_above_that_comes_soon() {
    let mut config = config_of(&[(12, 30), (10, 10)]);
    config.breaks[1].skip_before_upper = Some(3);

    assert_eq!(
        Harness::new(config).run(750),
        log(&[(720, "show a"), (750, "end 1")])
    );
}

#[test]
fn a_break_can_count_again_after_one_above_it_ends() {
    // The upper one comes every 10 minutes and keeps restarting the other.
    for (restarts, shown_at) in [(false, Some(900)), (true, None)] {
        let mut config = config_of(&[(10, 30), (15, 10)]);
        config.breaks[1].restart_after_upper = restarts;
        let log = Harness::new(config).run(1240);

        let second = log.iter().find(|(_, what)| what == "show b");

        assert_eq!(second.map(|(at, _)| *at), shown_at, "{restarts}");
    }
}

#[test]
fn a_rule_that_starts_to_hold_closes_the_question() {
    let mut config = asking_config(Limit::default());
    let rule = config.add_rule(Condition::FullScreen);
    config.rule_mut(rule).unwrap().outcome = RuleOutcome::Rest;
    config.breaks[0].natural_break = NaturalBreak::Pause;
    let mut harness = Harness::new(config);
    harness.run(60);

    harness.send(Event::Conditions(Snapshot {
        full_screen: true,
        ..Snapshot::default()
    }));

    assert!(harness.tick().contains(&Effect::EndPrompt));
}

#[test]
fn time_without_input_while_a_break_is_asked_about_is_not_a_rest() {
    for (mode, last_input) in [
        (NaturalBreak::Pause, 110),
        (NaturalBreak::CountBack, 110),
        (NaturalBreak::ResetAfter { minutes: 1 }, 80),
    ] {
        let mut config = config_of(&[(2, 30)]);
        config.breaks[0].start = StartMode::Ask { secs: 60 };
        config.breaks[0].natural_break = mode;
        let mut harness = Harness::new(config);

        let mut shown_at = None;
        for second in 1..=180_u64 {
            harness.skip_ahead(1);
            let effects = harness.send(Event::Tick {
                idle: Duration::from_secs(second.saturating_sub(last_input)),
            });
            if matches!(effects.first(), Some(Effect::ShowBreak(_))) {
                shown_at = Some(second);
                break;
            }
            assert!(!effects.contains(&Effect::EndPrompt), "{mode:?} {second}");
        }

        assert_eq!(shown_at, Some(180), "{mode:?}");
    }
}

#[test]
fn time_without_input_while_a_break_waits_for_a_pause_is_not_a_rest() {
    let mut config = waiting_config(&[(1, 30)]);
    config.breaks[0].natural_break = NaturalBreak::Pause;
    let mut harness = Harness::new(config);
    harness.run(60);

    assert!(matches!(
        idle(&mut harness, 40).first(),
        Some(Effect::ShowBreak(_))
    ));
}

#[test]
fn a_break_does_not_give_way_to_one_a_rule_keeps_off_screen() {
    for outcome in [RuleOutcome::Skip, RuleOutcome::Postpone { minutes: 5 }] {
        let mut config = config_of(&[(12, 30), (10, 10)]);
        config.breaks[1].skip_before_upper = Some(3);
        let rule = on_full_screen(&mut config, outcome);
        config.rule_mut(rule).unwrap().breaks = AppliesTo::Only {
            breaks: vec![BreakId(1)],
        };
        let mut harness = Harness::new(config);
        full_screen(&mut harness, true);

        assert_eq!(
            harness.run(750),
            log(&[(600, "show b"), (610, "end 2")]),
            "{outcome:?}"
        );
    }
}

#[test]
fn the_menu_keeps_naming_the_rule_while_its_script_is_asked_again() {
    let (mut harness, run) = asking(RuleOutcome::Rest);
    answer(&mut harness, run, true);

    harness.run(60);

    assert!(harness.engine.script_deadline().is_some());
    assert!(matches!(hold(&harness), Some(Hold::Rule { .. })));
}

#[test]
fn a_script_asked_later_does_not_make_the_break_wait_longer() {
    let mut config = config_of(&[(10, 30)]);
    let above = script_rule(&mut config, "/tmp/above.sh", RuleOutcome::Skip);
    on_full_screen(&mut config, RuleOutcome::Rest);
    let below = script_rule(&mut config, "/tmp/below.sh", RuleOutcome::Skip);
    let mut harness = Harness::new(config);
    harness.skip_ahead(599);
    full_screen(&mut harness, true);
    harness.skip_ahead(1);
    assert_eq!(asked(&harness.tick()), [(above, 1)]);
    answer(&mut harness, (above, 1), false);
    harness.skip_ahead(4);
    full_screen(&mut harness, false);
    assert_eq!(asked(&harness.tick()), [(below, 2)]);

    assert_eq!(harness.run(1), log(&[(1, "show a")]));
}

fn logged(harness: &Harness) -> Vec<(String, u32, Outcome)> {
    let records = harness.log.iter();
    records
        .map(|record| (record.name.clone(), record.secs, record.outcome))
        .collect()
}

fn entry(name: &str, secs: u32, outcome: Outcome) -> (String, u32, Outcome) {
    (name.to_owned(), secs, outcome)
}

#[test]
fn a_break_is_logged_with_the_time_it_was_on_screen() {
    let mut config = config_of(&[(10, 30)]);
    config.breaks[0].controls.allow_end_early = true;
    let mut harness = Harness::new(config);

    harness.run(630);
    harness.send(Event::Command(Command::StartNext));
    harness.skip_ahead(7);
    harness.send(Event::Command(Command::EndEarly));

    assert_eq!(
        logged(&harness),
        [
            entry("a", 30, Outcome::Completed),
            entry("a", 7, Outcome::EndedEarly)
        ]
    );
    let first = &harness.log[0];
    assert_eq!(first.start, "2027-01-04T09:10:00".parse().unwrap());
    assert_eq!(first.offset_secs, 0);
}

#[test]
fn putting_off_and_skipping_are_logged_on_screen_and_off_it() {
    let mut harness = Harness::new(config_of(&[(10, 30)]));

    harness.send(Event::Command(Command::StartNext));
    harness.skip_ahead(3);
    harness.send(Event::Command(Command::Postpone));
    harness.send(Event::Command(Command::StartNext));
    harness.skip_ahead(4);
    harness.send(Event::Command(Command::Skip));
    harness.send(Event::Command(Command::PostponeNext));
    harness.send(Event::Command(Command::SkipNext));

    assert_eq!(
        logged(&harness),
        [
            entry("a", 3, Outcome::Postponed),
            entry("a", 4, Outcome::Skipped),
            entry("a", 0, Outcome::Postponed),
            entry("a", 0, Outcome::Skipped)
        ]
    );
}

#[test]
fn a_break_cut_short_by_quitting_is_logged_once() {
    let mut harness = Harness::new(config_of(&[(10, 30)]));
    harness.send(Event::Command(Command::StartNext));
    harness.skip_ahead(5);

    assert_eq!(harness.send(Event::Quitting), []);
    assert_eq!(harness.send(Event::Quitting), []);

    assert_eq!(logged(&harness), [entry("a", 5, Outcome::EndedEarly)]);
}

#[test]
fn quitting_counts_a_break_that_stayed_past_its_time() {
    let mut harness = staying(true);
    let completions =
        |harness: &Harness| harness.usage.as_ref().expect("saved").breaks[0].completions;
    let before = completions(&harness);
    harness.skip_ahead(40);

    assert_eq!(harness.send(Event::Quitting), []);

    assert_ne!(completions(&harness), before);
    assert_eq!(logged(&harness), [entry("a", 40, Outcome::Completed)]);
}

#[test]
fn a_replaced_or_removed_break_ended_early() {
    let mut harness = Harness::new(config_of(&[(10, 30), (9, 600)]));
    harness.run(605);
    let mut config = harness.engine.config().clone();
    config.breaks.remove(0);
    harness.send(Event::ConfigChanged(config));

    assert_eq!(
        logged(&harness),
        [
            entry("b", 60, Outcome::EndedEarly),
            entry("a", 5, Outcome::EndedEarly)
        ]
    );
}

#[test]
fn a_break_that_ran_out_during_sleep_is_logged_to_its_end() {
    let mut harness = Harness::new(config_of(&[(10, 30)]));
    harness.send(Event::Command(Command::StartNext));

    sleep(&mut harness, 3600);

    assert_eq!(logged(&harness), [entry("a", 30, Outcome::Completed)]);
}

#[test]
fn a_natural_break_is_logged_once_when_the_rest_is_over() {
    let mut config = config_of(&[(60, 30), (20, 10)]);
    config.breaks[0].natural_break = NaturalBreak::ResetAfter { minutes: 2 };
    config.breaks[1].natural_break = NaturalBreak::ResetAfter { minutes: 1 };
    let mut harness = Harness::new(config);

    for idle in 1..=300 {
        harness.skip_ahead(1);
        harness.send(Event::Tick {
            idle: Duration::from_secs(idle),
        });
    }
    assert_eq!(logged(&harness), []);
    harness.skip_ahead(1);
    harness.tick();
    harness.tick();

    // Without input up to the second of the tick that saw it again.
    assert_eq!(logged(&harness), [entry("a", 301, Outcome::NaturalBreak)]);
    assert_eq!(harness.log[0].start, "2027-01-04T09:00:00".parse().unwrap());
}

#[test]
fn a_rest_too_short_for_any_break_is_not_logged() {
    let mut config = config_of(&[(60, 30)]);
    config.breaks[0].natural_break = NaturalBreak::ResetAfter { minutes: 2 };
    let mut harness = Harness::new(config);

    sleep(&mut harness, 60);
    harness.tick();

    assert_eq!(logged(&harness), []);
}

#[test]
fn nothing_is_logged_while_the_log_is_off() {
    let mut config = config_of(&[(10, 30)]);
    config.general.activity.log = false;
    let mut harness = Harness::new(config);

    harness.run(630);
    harness.send(Event::Command(Command::SkipNext));

    assert_eq!(logged(&harness), []);
    assert!(harness.usage.is_some());
}
