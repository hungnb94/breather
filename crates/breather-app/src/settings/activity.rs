//! The Activity page.

use std::rc::Weak;

use breather_core::config::Config;
use breather_core::i18n::{Key, Language};
use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::activity_list::LogList;
use super::form::Form;
use crate::notice::Notice;
use crate::runtime::Runtime;

/// Builds the page and returns the list, which is filled once the log has been
/// read.
pub fn section(form: &mut Form<'_>, config: &Config, runtime: &Weak<Runtime>) -> Retained<LogList> {
    form.heading(Key::Activity);
    let label = form.text_of(Key::LogBreaks);
    form.checkbox(label, config.general.activity.log, |on, config| {
        config.general.activity.log = on;
    });
    form.wrapping_note(Key::LogNote);
    let list = LogList::new(form.language, form.mtm);
    form.add(list.view());
    delete_all_button(form, runtime);
    list
}

fn delete_all_button(form: &mut Form<'_>, runtime: &Weak<Runtime>) {
    let (language, mtm) = (form.language, form.mtm);
    let title = form.text_of(Key::DeleteAllActivity);
    let runtime = runtime.clone();
    let button = form.button(title, title, true, move |_| {
        if let Some(runtime) = runtime.upgrade()
            && confirm_delete_all(language, mtm)
        {
            runtime.clear_log();
        }
    });
    form.row("", &[&button]);
}

fn confirm_delete_all(language: Language, mtm: MainThreadMarker) -> bool {
    let question = Notice {
        title: language.text(Key::DeleteAllActivityTitle).to_owned(),
        detail: language.text(Key::DeleteAllActivityDetail).to_owned(),
    };
    let buttons = [language.text(Key::Delete), language.text(Key::Cancel)];
    question.ask(&buttons, mtm) == Some(0)
}
