//! The Activity page.

use std::rc::Weak;

use breather_core::config::Config;
use breather_core::i18n::{Key, Language};
use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::activity_list::LogList;
use super::chart::Chart;
use super::file_picker::pick_destination;
use super::form::{After, Form};
use crate::notice::Notice;
use crate::runtime::{ReadLog, Runtime};

/// The parts of the page that are filled once the log has been read.
#[derive(Clone)]
pub struct ActivityViews {
    chart: Retained<Chart>,
    list: Retained<LogList>,
}

impl ActivityViews {
    pub fn show(&self, log: ReadLog) {
        if let Ok(logged) = &log {
            self.chart.show(&logged.records, &logged.apps);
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
        After::Stay,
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
    let chart = Chart::new(form.language, form.mtm);
    form.add(chart.view());
    let list = LogList::new(form.language, form.mtm);
    form.add(list.view());
    log_buttons(form, runtime);
    ActivityViews { chart, list }
}

fn log_buttons(form: &mut Form<'_>, runtime: &Weak<Runtime>) {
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
    form.row("", &[&export, &delete]);
}

fn confirm_delete_all(language: Language, mtm: MainThreadMarker) -> bool {
    let question = Notice {
        title: language.text(Key::DeleteAllActivityTitle).to_owned(),
        detail: language.text(Key::DeleteAllActivityDetail).to_owned(),
    };
    let buttons = [language.text(Key::Delete), language.text(Key::Cancel)];
    question.ask(&buttons, mtm) == Some(0)
}
