//! The Activity page.

use std::rc::Weak;

use breather_core::config::Config;
use breather_core::engine::Command;
use breather_core::i18n::{Key, Language};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSStackView, NSTextField, NSView};
use objc2_foundation::NSString;

use super::activity_list::LogList;
use super::chart::Chart;
use super::file_picker::pick_destination;
use super::form::{After, Form, column, style_as_note};
use crate::menu_bar::Action;
use crate::notice::Notice;
use crate::runtime::{ReadLog, Runtime};

const EMPTY_TEXT_WIDTH: f64 = 380.0;

/// Which parts of the page show, going by what there is to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Visible {
    /// The sentence and the button of an empty log.
    empty: bool,
    chart: bool,
    list: bool,
    /// Export and Delete All.
    buttons: bool,
}

fn visible(records_empty: bool, apps_empty: bool) -> Visible {
    let anything = !(records_empty && apps_empty);
    Visible {
        empty: records_empty,
        chart: anything,
        list: !records_empty,
        buttons: anything,
    }
}

/// The parts of the page that are filled once the log has been read.
#[derive(Clone)]
pub struct ActivityViews {
    chart: Retained<Chart>,
    list: Retained<LogList>,
    empty: Retained<NSStackView>,
    buttons: Retained<NSStackView>,
}

impl ActivityViews {
    pub fn show(&self, log: ReadLog) {
        if let Ok(logged) = &log {
            self.chart.show(&logged.records, &logged.apps);
            let visible = visible(logged.records.is_empty(), logged.apps.is_empty());
            self.empty.setHidden(!visible.empty);
            self.chart.view().setHidden(!visible.chart);
            self.list.view().setHidden(!visible.list);
            self.buttons.setHidden(!visible.buttons);
        }
        self.list.show(log.map(|logged| logged.records));
    }
}

pub fn section(form: &mut Form<'_>, config: &Config, runtime: &Weak<Runtime>) -> ActivityViews {
    form.heading(Key::Activity);
    let label = form.text_of(Key::LogBreaks);
    form.switch(
        label,
        config.general.activity.log,
        After::Rebuild,
        |on, config| {
            config.general.activity.log = on;
        },
    );
    form.wrapping_note(Key::LogNote);
    let label = form.text_of(Key::CountAppTime);
    form.switch(
        label,
        config.general.activity.apps,
        After::Stay,
        |on, config| {
            config.general.activity.apps = on;
        },
    );
    form.wrapping_note(Key::AppTimeNote);
    let empty = empty_log(form, config, runtime);
    form.add(&empty);
    let chart = Chart::new(form.language, form.mtm);
    form.add(chart.view());
    let list = LogList::new(form.language, form.mtm);
    form.add(list.view());
    let buttons = log_buttons(form, runtime);
    ActivityViews {
        chart,
        list,
        empty,
        buttons,
    }
}

/// Hidden until the log turns out to have nothing.
fn empty_log(
    form: &mut Form<'_>,
    config: &Config,
    runtime: &Weak<Runtime>,
) -> Retained<NSStackView> {
    let text = NSString::from_str(form.text_of(Key::NoActivity));
    let note = NSTextField::wrappingLabelWithString(&text, form.mtm);
    note.setPreferredMaxLayoutWidth(EMPTY_TEXT_WIDTH);
    style_as_note(&note);
    let runtime = runtime.clone();
    let button = if config.general.activity.log {
        let title = form.text_of(Key::StartNextBreak);
        let startable = config.breaks.iter().any(|entry| entry.enabled);
        form.button(title, title, startable, move |_| {
            if let Some(runtime) = runtime.upgrade() {
                runtime.run_action(Action::Engine(Command::StartNext));
            }
        })
    } else {
        let title = form.text_of(Key::TurnOnLog);
        form.button(title, title, true, |config| {
            config.general.activity.log = true;
        })
    };
    let view = column(form.mtm);
    view.addArrangedSubview(&note);
    view.addArrangedSubview(&button);
    view.setHidden(true);
    view
}

fn log_buttons(form: &mut Form<'_>, runtime: &Weak<Runtime>) -> Retained<NSStackView> {
    let (language, mtm) = (form.language, form.mtm);
    let title = form.text_of(Key::ExportActivity);
    let exported = runtime.clone();
    let export = form.button(title, title, true, move |_| {
        if let Some(path) = pick_destination("breather-log.csv", mtm)
            && let Some(runtime) = exported.upgrade()
        {
            runtime.export_log(path);
        }
    });
    let title = form.text_of(Key::DeleteAllActivity);
    let runtime = runtime.clone();
    let delete = form.button(title, title, true, move |_| {
        if let Some(runtime) = runtime.upgrade()
            && confirm_delete_all(language, mtm)
        {
            runtime.clear_log();
        }
    });
    let buttons = NSStackView::new(mtm);
    for button in [&*export as &NSView, &delete] {
        buttons.addArrangedSubview(button);
    }
    form.add(&buttons);
    buttons
}

fn confirm_delete_all(language: Language, mtm: MainThreadMarker) -> bool {
    let question = Notice {
        title: language.text(Key::DeleteAllActivityTitle).to_owned(),
        detail: language.text(Key::DeleteAllActivityDetail).to_owned(),
    };
    let buttons = [language.text(Key::Delete), language.text(Key::Cancel)];
    question.ask(&buttons, mtm) == Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_log_explains_itself_and_keeps_the_app_time() {
        let nothing = visible(true, true);
        assert!(nothing.empty);
        assert!(!nothing.chart && !nothing.list && !nothing.buttons);

        let app_time_only = visible(true, false);
        assert!(app_time_only.empty && app_time_only.chart && app_time_only.buttons);
        assert!(!app_time_only.list);

        let logged = visible(false, true);
        assert!(!logged.empty);
        assert!(logged.chart && logged.list && logged.buttons);
    }
}
