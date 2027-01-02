use breather_core::config::{BreakConfig, BreakId, Config, Controls, Limit};
use breather_core::i18n::Key;
use objc2_app_kit::{
    NSLayoutConstraintOrientation, NSLayoutPriorityDefaultHigh, NSStackView, NSTextField, NSView,
};
use objc2_foundation::NSString;

use super::form::{After, Form, edit_break};

#[derive(Debug, Clone, Copy)]
enum Action {
    Postpone,
    Skip,
}

#[derive(Debug, Clone, Copy)]
enum Period {
    Break,
    Hour,
    Day,
}

impl Action {
    fn limit(self, controls: &Controls) -> Limit {
        match self {
            Self::Postpone => controls.postpone_limit,
            Self::Skip => controls.skip_limit,
        }
    }

    fn limit_mut(self, controls: &mut Controls) -> &mut Limit {
        match self {
            Self::Postpone => &mut controls.postpone_limit,
            Self::Skip => &mut controls.skip_limit,
        }
    }
}

impl Period {
    fn of(self, limit: Limit) -> Option<u32> {
        match self {
            Self::Break => limit.per_break,
            Self::Hour => limit.per_hour,
            Self::Day => limit.per_day,
        }
    }

    fn set(self, limit: &mut Limit, most: Option<u32>) {
        match self {
            Self::Break => limit.per_break = most,
            Self::Hour => limit.per_hour = most,
            Self::Day => limit.per_day = most,
        }
    }
}

/// An empty text turns the choice off. `None` when the text is not a count.
pub(super) fn parse_optional_count(text: &str) -> Option<Option<u32>> {
    let text = text.trim();
    if text.is_empty() {
        Some(None)
    } else {
        text.parse().ok().map(Some)
    }
}

fn edit(config: &mut Config, id: BreakId, change: impl FnOnce(&mut Controls)) {
    edit_break(config, id, |entry| change(&mut entry.controls));
}

fn switch(form: &mut Form<'_>, id: BreakId, label: Key, on: bool, set: fn(&mut BreakConfig, bool)) {
    let label = form.text_of(label);
    form.switch(label, on, After::Stay, move |on, config| {
        edit_break(config, id, |entry| set(entry, on));
    });
}

pub fn show_postpone(form: &mut Form<'_>, entry: &BreakConfig) {
    let on = entry.controls.show_postpone;
    switch(form, entry.id, Key::ShowPostpone, on, |entry, on| {
        entry.controls.show_postpone = on;
    });
}

pub fn show_skip(form: &mut Form<'_>, entry: &BreakConfig) {
    let on = entry.controls.show_skip;
    switch(form, entry.id, Key::ShowSkip, on, |entry, on| {
        entry.controls.show_skip = on;
    });
}

pub fn allow_end_early(form: &mut Form<'_>, entry: &BreakConfig) {
    let on = entry.controls.allow_end_early;
    switch(form, entry.id, Key::AllowEndEarly, on, |entry, on| {
        entry.controls.allow_end_early = on;
    });
}

pub fn stay_until_ended(form: &mut Form<'_>, entry: &BreakConfig) {
    let on = entry.stay_until_ended;
    switch(form, entry.id, Key::StayUntilEnded, on, |entry, on| {
        entry.stay_until_ended = on;
    });
}

pub fn show_counts(form: &mut Form<'_>, entry: &BreakConfig) {
    let on = entry.show_counts;
    switch(form, entry.id, Key::ShowCounts, on, |entry, on| {
        entry.show_counts = on;
    });
}

pub fn postpone_minutes(form: &mut Form<'_>, config: &Config, entry: &BreakConfig) {
    number_field(
        form,
        config,
        entry.id,
        Key::PostponeFor,
        |controls| controls.postpone_minutes,
        |controls, value| controls.postpone_minutes = value,
    );
}

pub fn lock_seconds(form: &mut Form<'_>, config: &Config, entry: &BreakConfig) {
    number_field(
        form,
        config,
        entry.id,
        Key::LockFor,
        |controls| controls.lock_seconds,
        |controls, value| controls.lock_seconds = value,
    );
}

pub fn postpone_limit(form: &mut Form<'_>, config: &Config, entry: &BreakConfig) {
    limit_row(form, config, entry.id, Key::PostponeLimit, Action::Postpone);
}

pub fn skip_limit(form: &mut Form<'_>, config: &Config, entry: &BreakConfig) {
    limit_row(form, config, entry.id, Key::SkipLimit, Action::Skip);
    form.note(Key::LimitHint);
}

fn number_field(
    form: &mut Form<'_>,
    config: &Config,
    id: BreakId,
    label: Key,
    get: fn(&Controls) -> u32,
    set: fn(&mut Controls, u32),
) {
    let label = form.text_of(label);
    let field = form.number(
        label,
        60.0,
        move |config| Some(get(&config.break_by_id(id)?.controls).to_string()),
        config,
        move |text, config| {
            if let Ok(value) = text.trim().parse() {
                edit(config, id, |controls| set(controls, value));
            }
        },
    );
    form.row(label, &[&field]);
}

/// One field for each period, each followed by the period's name.
fn limit_row(form: &mut Form<'_>, config: &Config, id: BreakId, label: Key, action: Action) {
    let label = form.text_of(label);
    let periods = [
        (Period::Break, Key::PerBreak),
        (Period::Hour, Key::PerHour),
        (Period::Day, Key::PerDay),
    ];
    let mut pairs = Vec::with_capacity(periods.len());
    for (period, unit) in periods {
        let unit = form.text_of(unit);
        let field = form.number(
            &format!("{label} {unit}"),
            44.0,
            move |config| {
                let limit = action.limit(&config.break_by_id(id)?.controls);
                Some(period.of(limit).map_or_else(String::new, |n| n.to_string()))
            },
            config,
            move |text, config| {
                if let Some(most) = parse_optional_count(text) {
                    edit(config, id, |controls| {
                        period.set(action.limit_mut(controls), most);
                    });
                }
            },
        );
        let unit = NSTextField::labelWithString(&NSString::from_str(unit), form.mtm);
        // A field stays on one line with its unit.
        let pair = NSStackView::new(form.mtm);
        pair.addArrangedSubview(&field);
        pair.addArrangedSubview(&unit);
        // Room that is left stands before the pairs, not between two.
        pair.setHuggingPriority_forOrientation(
            NSLayoutPriorityDefaultHigh,
            NSLayoutConstraintOrientation::Horizontal,
        );
        pairs.push(pair);
    }
    let views: Vec<&NSView> = pairs.iter().map(|pair| -> &NSView { pair }).collect();
    form.row(label, &views);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_limit_is_no_limit_and_zero_is_a_limit() {
        assert_eq!(parse_optional_count(""), Some(None));
        assert_eq!(parse_optional_count(" 0 "), Some(Some(0)));
        assert_eq!(parse_optional_count("3"), Some(Some(3)));
        assert_eq!(parse_optional_count("-1"), None);
        assert_eq!(parse_optional_count("x"), None);
    }

    #[test]
    fn each_field_changes_its_own_limit() {
        let mut controls = BreakConfig::normal(BreakId(1)).controls;

        Period::Hour.set(Action::Skip.limit_mut(&mut controls), Some(2));

        assert_eq!(Period::Hour.of(Action::Skip.limit(&controls)), Some(2));
        assert_eq!(Period::Day.of(Action::Skip.limit(&controls)), None);
        assert_eq!(Action::Postpone.limit(&controls), Limit::default());
    }
}
