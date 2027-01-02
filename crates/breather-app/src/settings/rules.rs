//! The Rules page.

use std::cell::LazyCell;
use std::rc::{Rc, Weak};

use breather_core::config::{
    AppRef, AppliesTo, BreakId, CalendarFilter, Condition, Config, Rule, RuleId, RuleOutcome,
};
use breather_core::i18n::Key;
use objc2_app_kit::{NSAccessibility, NSView};
use objc2_foundation::NSString;

use super::calendar_filter::{self, Owner};
use super::file_picker::{pick_app, pick_file};
use super::form::{After, FailureSource, Form};
use crate::rule_text;
use crate::runtime::Runtime;
use crate::system::apps;

/// The kinds of condition that can be added, in the order of the pop-up.
const KINDS: [Key; 7] = [
    Key::AnAppIsInFront,
    Key::AnAppIsRunning,
    Key::AnAppIsFullScreen,
    Key::ScreenSaverIsOn,
    Key::DuringCalendarEvent,
    Key::AScriptSucceeds,
    Key::FocusIsOn,
];
const OUTCOMES: [Key; 3] = [Key::OutcomeSkip, Key::OutcomePostpone, Key::OutcomeRest];
const DEFAULT_POSTPONE_MINUTES: u32 = 5;

/// The apps a rule can be about.
type Running = LazyCell<Vec<AppRef>>;

/// A condition of the kind at `position` in `KINDS`.
fn new_condition(position: usize) -> Option<Condition> {
    Some(match position {
        0 => Condition::AppInFront {
            app: AppRef::default(),
        },
        1 => Condition::AppRunning {
            app: AppRef::default(),
        },
        2 => Condition::FullScreen,
        3 => Condition::ScreenSaver,
        4 => Condition::CalendarEvent {
            filter: CalendarFilter::default(),
        },
        5 => Condition::Script {
            path: String::new(),
        },
        6 => Condition::Focus,
        _ => return None,
    })
}

/// The position of the outcome in `OUTCOMES`.
fn outcome_of(outcome: RuleOutcome) -> usize {
    match outcome {
        RuleOutcome::Skip => 0,
        RuleOutcome::Postpone { .. } => 1,
        RuleOutcome::Rest => 2,
    }
}

fn switched(current: RuleOutcome, position: usize) -> RuleOutcome {
    match position {
        0 => RuleOutcome::Skip,
        1 if outcome_of(current) == 1 => current,
        1 => RuleOutcome::Postpone {
            minutes: DEFAULT_POSTPONE_MINUTES,
        },
        2 => RuleOutcome::Rest,
        _ => current,
    }
}

/// The choice between every break and chosen ones. Choosing the latter starts
/// with all of them, so that the rule does the same until one is unchecked.
fn applies_to(current: &AppliesTo, chosen: bool, config: &Config) -> AppliesTo {
    match (current, chosen) {
        (_, false) => AppliesTo::All,
        (AppliesTo::All, true) => AppliesTo::Only {
            breaks: config.breaks.iter().map(|entry| entry.id).collect(),
        },
        (only, true) => only.clone(),
    }
}

fn include(applies: &mut AppliesTo, id: BreakId, included: bool) {
    if let AppliesTo::Only { breaks } = applies {
        breaks.retain(|&other| other != id);
        if included {
            breaks.push(id);
        }
    }
}

fn edit(config: &mut Config, id: RuleId, change: impl FnOnce(&mut Rule)) {
    if let Some(rule) = config.rule_mut(id) {
        change(rule);
    }
}

pub fn section(form: &mut Form<'_>, config: &Config, runtime: &Weak<Runtime>) {
    form.heading(Key::Rules);
    if config.rules.is_empty() {
        form.wrapping_note(Key::NoRules);
    } else {
        form.wrapping_note(Key::RulesIntro);
    }
    let running: Rc<Running> = Rc::new(LazyCell::new(apps::choosable));
    for rule in &config.rules {
        let (id, running, runtime) = (rule.id, Rc::clone(&running), runtime.clone());
        form.later(format!("rule {}", id.0), move |form, config| {
            let Some(index) = config.rules.iter().position(|rule| rule.id == id) else {
                return;
            };
            one(
                form,
                config,
                index,
                &config.rules[index],
                &running,
                &runtime,
            );
            // Adding stands in the box of the last rule.
            if index + 1 == config.rules.len() {
                add_popup(form);
            }
        });
    }
    if config.rules.is_empty() {
        add_popup(form);
    }
}

fn add_popup(form: &mut Form<'_>) {
    let label = form.text_of(Key::AddRule);
    let mut titles = vec![label];
    titles.extend(KINDS.map(|key| form.text_of(key)));
    let popup = form.inline_popup(label, &titles, 0, |chosen, config| {
        if let Some(condition) = chosen.checked_sub(1).and_then(new_condition) {
            config.add_rule(condition);
        }
    });
    form.row("", &[&popup]);
}

fn one(
    form: &mut Form<'_>,
    config: &Config,
    index: usize,
    rule: &Rule,
    running: &Running,
    runtime: &Weak<Runtime>,
) {
    let id = rule.id;
    let condition = rule_text::condition(&rule.condition, form.language);
    // Sets the controls of one rule apart for VoiceOver.
    let name = format!("{}. {condition}", index + 1);
    form.subheading(&name);

    let title = form.text_of(Key::Enabled);
    let enabled = form.switch(title, rule.enabled, After::Stay, move |on, config| {
        edit(config, id, |rule| rule.enabled = on);
    });
    enabled.setAccessibilityLabel(Some(&NSString::from_str(&format!("{name}: {title}"))));

    match &rule.condition {
        Condition::AppInFront { app } | Condition::AppRunning { app } => {
            app_rows(form, id, app, &name, running, runtime);
        }
        Condition::Script { .. } => script_rows(form, config, id, &name, runtime),
        Condition::CalendarEvent { .. } => {
            calendar_filter::rows(form, config, Owner::Rule(id), &name, runtime);
        }
        Condition::Focus => form.wrapping_note(Key::FocusRuleNote),
        Condition::FullScreen | Condition::ScreenSaver => {}
    }
    outcome_rows(form, config, rule, &name);
    break_rows(form, config, rule, &name);

    order_buttons(form, config, index, id, &name);
}

/// Moves the rule up or down, or deletes it.
fn order_buttons(form: &mut Form<'_>, config: &Config, index: usize, id: RuleId, name: &str) {
    let button = |form: &mut Form<'_>, title: Key, enabled: bool, apply| {
        let title = form.text_of(title);
        form.button(title, &format!("{name}: {title}"), enabled, apply)
    };
    let move_to = |to: usize| {
        Box::new(move |config: &mut Config| config.move_rule(id, to)) as Box<dyn Fn(&mut Config)>
    };
    let up = button(
        form,
        Key::MoveUp,
        index > 0,
        move_to(index.saturating_sub(1)),
    );
    let last = index + 1 == config.rules.len();
    let down = button(form, Key::MoveDown, !last, move_to(index + 1));
    let remove = button(
        form,
        Key::Delete,
        true,
        Box::new(move |config: &mut Config| config.remove_rule(id)),
    );
    let buttons: [&NSView; 3] = [&up, &down, &remove];
    form.row("", &buttons);
}

fn set_app(config: &mut Config, id: RuleId, chosen: AppRef) {
    edit(config, id, |rule| {
        if let Condition::AppInFront { app } | Condition::AppRunning { app } = &mut rule.condition {
            *app = chosen;
        }
    });
}

/// A pop-up of the running apps and a button for one from a file.
fn app_rows(
    form: &mut Form<'_>,
    id: RuleId,
    current: &AppRef,
    name: &str,
    running: &[AppRef],
    runtime: &Weak<Runtime>,
) {
    let label = form.text_of(Key::RuleApp);
    let selected = running
        .iter()
        .position(|app| app.bundle_id == current.bundle_id)
        .map_or(0, |at| at + 1);
    let mut titles = vec![form.text_of(Key::ChooseRunningApp).to_owned()];
    titles.extend(running.iter().map(|app| app.name.clone()));
    let listed = running.to_vec();
    let popup = form.long_popup(
        &format!("{name}: {label}"),
        titles,
        selected,
        move |position, config| {
            if let Some(app) = position.checked_sub(1).and_then(|at| listed.get(at)) {
                set_app(config, id, app.clone());
            }
        },
    );
    form.row(label, &[&popup]);

    let (mtm, runtime) = (form.mtm, runtime.clone());
    let title = form.text_of(Key::ChooseAppFile);
    let choose = form.button(title, &format!("{name}: {title}"), true, move |_| {
        // As for a script file, the app goes into a fresh copy.
        if let Some(app) = pick_app(mtm)
            && let Some(runtime) = runtime.upgrade()
        {
            runtime.edit_config(|config| set_app(config, id, app));
        }
    });
    form.row("", &[&choose]);
}

fn script_path(config: &Config, id: RuleId) -> Option<&String> {
    match &config.rule_by_id(id)?.condition {
        Condition::Script { path } => Some(path),
        _ => None,
    }
}

fn set_script(config: &mut Config, id: RuleId, typed: String) {
    edit(config, id, |rule| {
        if let Condition::Script { path } = &mut rule.condition {
            *path = typed;
        }
    });
}

fn script_rows(
    form: &mut Form<'_>,
    config: &Config,
    id: RuleId,
    name: &str,
    runtime: &Weak<Runtime>,
) {
    let label = form.text_of(Key::ScriptFile);
    let field = form.field(
        &format!("{name}: {label}"),
        320.0,
        move |config| script_path(config, id).cloned(),
        config,
        move |typed, config| set_script(config, id, typed.to_owned()),
    );
    form.row(label, &[&field]);

    let failure = runtime
        .upgrade()
        .and_then(|runtime| runtime.rule_failure(id));
    let message = failure.map(|failure| failure.message(form.language));
    let (mtm, runtime) = (form.mtm, runtime.clone());
    let title = form.text_of(Key::ChooseFile);
    let choose = form.button(title, &format!("{name}: {title}"), true, move |_| {
        // The panel stays up for a while, in which the configuration can
        // change, so the file goes into a fresh copy of it.
        if let Some(path) = pick_file(mtm)
            && let Some(runtime) = runtime.upgrade()
        {
            runtime.edit_config(|config| set_script(config, id, path));
        }
    });
    form.row("", &[&choose]);
    form.failure(FailureSource::Rule(id), message);
    form.wrapping_note(Key::ScriptRuleNote);
}

fn outcome_rows(form: &mut Form<'_>, config: &Config, rule: &Rule, name: &str) {
    let id = rule.id;
    let then = form.text_of(Key::RuleThen);
    let titles = OUTCOMES.map(|key| form.text_of(key));
    let popup = form.inline_popup(
        &format!("{name}: {then}"),
        &titles,
        outcome_of(rule.outcome),
        move |position, config| {
            edit(config, id, |rule| {
                rule.outcome = switched(rule.outcome, position);
            });
        },
    );
    form.row(then, &[&popup]);
    match rule.outcome {
        RuleOutcome::Postpone { .. } => {
            let label = form.text_of(Key::RulePostponeMinutes);
            let field = form.number(
                &format!("{name}: {label}"),
                60.0,
                move |config| match config.rule_by_id(id)?.outcome {
                    RuleOutcome::Postpone { minutes } => Some(minutes.to_string()),
                    _ => None,
                },
                config,
                move |text, config| {
                    if let Ok(minutes) = text.trim().parse() {
                        edit(config, id, |rule| {
                            rule.outcome = RuleOutcome::Postpone { minutes };
                        });
                    }
                },
            );
            form.row(label, &[&field]);
        }
        RuleOutcome::Rest => form.wrapping_note(Key::RestRuleNote),
        RuleOutcome::Skip => {}
    }
}

fn break_rows(form: &mut Form<'_>, config: &Config, rule: &Rule, name: &str) {
    let id = rule.id;
    let label = form.text_of(Key::RuleBreaks);
    let titles = [
        form.text_of(Key::AllBreaks),
        form.text_of(Key::ChosenBreaks),
    ];
    let chosen = matches!(rule.breaks, AppliesTo::Only { .. });
    let popup = form.inline_popup(
        &format!("{name}: {label}"),
        &titles,
        usize::from(chosen),
        move |position, config| {
            if let Some(current) = config.rule_by_id(id) {
                let applies = applies_to(&current.breaks, position == 1, config);
                edit(config, id, |rule| rule.breaks = applies);
            }
        },
    );
    form.row(label, &[&popup]);
    if !chosen {
        return;
    }
    for entry in &config.breaks {
        let break_id = entry.id;
        let included = rule.breaks.includes(break_id);
        let checkbox = form.inline_checkbox(&entry.name, included, move |on, config| {
            edit(config, id, |rule| include(&mut rule.breaks, break_id, on));
        });
        let spoken = NSString::from_str(&format!("{name}: {}", entry.name));
        checkbox.setAccessibilityLabel(Some(&spoken));
        form.row("", &[&checkbox]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_and_outcome_can_be_chosen() {
        for position in 0..KINDS.len() {
            assert!(new_condition(position).is_some(), "{position}");
        }
        assert_eq!(new_condition(KINDS.len()), None);
        for position in 0..OUTCOMES.len() {
            assert_eq!(outcome_of(switched(RuleOutcome::Skip, position)), position);
        }
        let postpone = RuleOutcome::Postpone { minutes: 9 };
        assert_eq!(switched(postpone, 1), postpone);
    }

    #[test]
    fn choosing_breaks_starts_with_all_of_them() {
        let config = Config::default();
        let mut applies = applies_to(&AppliesTo::All, true, &config);
        assert!(applies.includes(BreakId(1)) && applies.includes(BreakId(2)));

        include(&mut applies, BreakId(1), false);

        assert_eq!(applies_to(&applies, true, &config), applies);
        assert!(!applies.includes(BreakId(1)));
        assert_eq!(applies_to(&applies, false, &config), AppliesTo::All);
    }
}
