//! The Themes page.

use std::rc::{Rc, Weak};

use breather_core::i18n::{Key, Language};
use breather_core::theme::library::{PictureFit, Theme, ThemeKind};
use breather_core::theme::{REMINDERS, ThemeId, reminder_sentences, web_address};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSTextField};
use objc2_foundation::NSString;

use super::file_picker::{pick_page, pick_pictures};
use super::form::Form;
use super::theme_choice::{BUILT_IN, name_of};
use crate::notice::Notice;
use crate::runtime::Runtime;

/// Leaves a sentence on one line with its number and its Remove button.
const SENTENCE_WIDTH: f64 = 280.0;

/// Runs `act` when the button is pressed.
fn action(
    form: &mut Form<'_>,
    title: &str,
    label: &str,
    runtime: &Weak<Runtime>,
    act: impl Fn(&Rc<Runtime>) + 'static,
) -> Retained<NSButton> {
    let runtime = runtime.clone();
    form.button(title, label, true, move |_| {
        if let Some(runtime) = runtime.upgrade() {
            act(&runtime);
        }
    })
}

pub fn section(form: &mut Form<'_>, runtime: &Weak<Runtime>) {
    let Some(running) = runtime.upgrade() else {
        return;
    };
    let language = form.language;
    form.heading(Key::BuiltInThemes);
    for (id, key) in BUILT_IN {
        built_in(form, id, language.text(key), runtime);
    }

    form.heading(Key::YourThemes);
    let library = running.library();
    let themes = library.themes().iter().map(|theme| theme.id.clone());
    let unreadable = library.unreadable().iter().cloned();
    let listed: Vec<ThemeId> = themes.chain(unreadable).collect();
    if listed.is_empty() {
        form.wrapping_note(Key::NoThemes);
        new_theme_menu(form, runtime);
        return;
    }
    let last = listed.len() - 1;
    for (index, id) in listed.into_iter().enumerate() {
        let runtime = runtime.clone();
        form.later(format!("theme {id:?}"), move |form, _| {
            listed_theme(form, &id, &runtime);
            // These stand in the box of the last theme.
            if index == last {
                new_theme_menu(form, &runtime);
                form.wrapping_note(Key::NetworkNote);
            }
        });
    }
}

fn listed_theme(form: &mut Form<'_>, id: &ThemeId, runtime: &Weak<Runtime>) {
    let Some(running) = runtime.upgrade() else {
        return;
    };
    let library = running.library();
    match library.get(id) {
        Some(theme) => own(form, theme, runtime),
        None => unreadable(form, id, runtime),
    }
}

/// The kinds of theme that can be made, in the order of the menu.
const NEW_THEMES: [Key; 4] = [
    Key::NewTextTheme,
    Key::NewPictureTheme,
    Key::NewPageTheme,
    Key::NewWebTheme,
];

fn new_kind(position: usize) -> Option<ThemeKind> {
    Some(match position {
        0 => ThemeKind::Text {
            sentences: vec![String::new()],
        },
        1 => ThemeKind::Pictures {
            files: Vec::new(),
            fit: PictureFit::Whole,
        },
        2 => ThemeKind::Html {
            folder: String::new(),
            file: String::new(),
        },
        3 => ThemeKind::Web { url: String::new() },
        _ => return None,
    })
}

/// One menu, whose first entry is its title.
fn new_theme_menu(form: &mut Form<'_>, runtime: &Weak<Runtime>) {
    let label = form.text_of(Key::NewTheme);
    let mut titles = vec![label];
    titles.extend(NEW_THEMES.map(|key| form.text_of(key)));
    let name = form.text_of(Key::NewThemeName);
    let runtime = runtime.clone();
    let popup = form.inline_popup(label, &titles, 0, move |chosen, _| {
        if let Some(kind) = chosen.checked_sub(1).and_then(new_kind)
            && let Some(runtime) = runtime.upgrade()
        {
            runtime.create_theme(name, kind);
        }
    });
    form.row("", &[&popup]);
}

fn preview_button(
    form: &mut Form<'_>,
    id: ThemeId,
    name: &str,
    runtime: &Weak<Runtime>,
) -> Retained<NSButton> {
    let title = form.text_of(Key::Preview);
    let label = format!("{name}: {title}");
    action(form, title, &label, runtime, move |runtime| {
        runtime.preview_theme(&id);
    })
}

fn built_in(form: &mut Form<'_>, id: &str, name: &str, runtime: &Weak<Runtime>) {
    let preview = preview_button(form, ThemeId::new(id), name, runtime);
    if id != REMINDERS {
        form.row(name, &[&preview]);
        return;
    }
    let language = form.language;
    let title = form.text_of(Key::Duplicate);
    let label = format!("{name}: {title}");
    let copy = copy_name(language, name);
    let duplicate = action(form, title, &label, runtime, move |runtime| {
        let sentences = reminder_sentences(language);
        runtime.create_theme(&copy, ThemeKind::Text { sentences });
    });
    form.row(name, &[&preview, &duplicate]);
}

fn copy_name(language: Language, name: &str) -> String {
    language.format(Key::BreakCopyName, &[("name", name)])
}

fn own(form: &mut Form<'_>, theme: &Theme, runtime: &Weak<Runtime>) {
    let language = form.language;
    let shown = name_of(theme, language);
    form.subheading(&shown);
    name_field(form, theme, runtime);
    match &theme.kind {
        ThemeKind::Text { sentences } => sentence_rows(form, theme, sentences, runtime),
        ThemeKind::Pictures { files, fit } => picture_rows(form, theme, files, *fit, runtime),
        ThemeKind::Html { file, .. } => page_rows(form, theme, file, runtime),
        ThemeKind::Web { .. } => address_rows(form, theme, runtime),
    }
    buttons(form, theme, &shown, runtime);
}

fn name_field(form: &mut Form<'_>, theme: &Theme, runtime: &Weak<Runtime>) {
    let label = form.text_of(Key::Name);
    let (shown, edited) = (runtime.clone(), runtime.clone());
    let (id, changed) = (theme.id.clone(), theme.id.clone());
    let field = form.field(
        label,
        240.0,
        move |_| Some(shown.upgrade()?.library().get(&id)?.name.clone()),
        &Default::default(),
        move |text, _| {
            if let Some(runtime) = edited.upgrade() {
                runtime.change_theme(&changed, |theme| theme.name = text.to_owned());
            }
        },
    );
    form.row(label, &[&field]);
}

fn sentence_of(theme: &Theme, index: usize) -> Option<&str> {
    match &theme.kind {
        ThemeKind::Text { sentences } => sentences.get(index).map(String::as_str),
        _ => None,
    }
}

fn change_sentences(theme: &mut Theme, change: impl FnOnce(&mut Vec<String>)) {
    if let ThemeKind::Text { sentences } = &mut theme.kind {
        change(sentences);
    }
}

fn set_sentence(theme: &mut Theme, index: usize, text: &str) {
    change_sentences(theme, |sentences| {
        if let Some(sentence) = sentences.get_mut(index) {
            text.clone_into(sentence);
        }
    });
}

fn remove_sentence(theme: &mut Theme, index: usize) {
    change_sentences(theme, |sentences| {
        if index < sentences.len() {
            sentences.remove(index);
        }
    });
}

fn sentence_rows(
    form: &mut Form<'_>,
    theme: &Theme,
    sentences: &[String],
    runtime: &Weak<Runtime>,
) {
    let language = form.language;
    let name = name_of(theme, language);
    for index in 0..sentences.len() {
        let number = (index + 1).to_string();
        let label = language.format(Key::SentenceNumber, &[("number", &number)]);
        let (shown, edited) = (runtime.clone(), runtime.clone());
        let (id, changed) = (theme.id.clone(), theme.id.clone());
        let field = form.field(
            &format!("{name}: {label}"),
            SENTENCE_WIDTH,
            move |_| {
                let library = shown.upgrade()?;
                let library = library.library();
                sentence_of(library.get(&id)?, index).map(str::to_owned)
            },
            &Default::default(),
            move |text, _| {
                if let Some(runtime) = edited.upgrade() {
                    runtime.change_theme(&changed, |theme| set_sentence(theme, index, text));
                }
            },
        );
        let title = form.text_of(Key::Remove);
        let id = theme.id.clone();
        let remove = action(
            form,
            title,
            &format!("{name}: {label}: {title}"),
            runtime,
            move |runtime| runtime.change_theme(&id, |theme| remove_sentence(theme, index)),
        );
        form.row(&label, &[&field, &remove]);
    }
    let title = form.text_of(Key::AddSentence);
    let id = theme.id.clone();
    let add = action(
        form,
        title,
        &format!("{name}: {title}"),
        runtime,
        move |runtime| {
            runtime.change_theme(&id, |theme| {
                change_sentences(theme, |sentences| sentences.push(String::new()));
            });
        },
    );
    form.row("", &[&add]);
}

const FITS: [PictureFit; 2] = [PictureFit::Whole, PictureFit::Fill];

fn set_fit(theme: &mut Theme, chosen: PictureFit) {
    if let ThemeKind::Pictures { fit, .. } = &mut theme.kind {
        *fit = chosen;
    }
}

fn remove_picture(theme: &mut Theme, file: &str) {
    if let ThemeKind::Pictures { files, .. } = &mut theme.kind {
        files.retain(|kept| kept != file);
    }
}

fn picture_rows(
    form: &mut Form<'_>,
    theme: &Theme,
    files: &[String],
    fit: PictureFit,
    runtime: &Weak<Runtime>,
) {
    let language = form.language;
    let name = name_of(theme, language);
    for (index, file) in files.iter().enumerate() {
        let number = (index + 1).to_string();
        let label = language.format(Key::PictureNumber, &[("number", &number)]);
        let title = form.text_of(Key::Remove);
        let (id, removed) = (theme.id.clone(), file.clone());
        let remove = action(
            form,
            title,
            &format!("{name}: {label}: {title}"),
            runtime,
            move |runtime| runtime.change_theme(&id, |theme| remove_picture(theme, &removed)),
        );
        form.row(&label, &[&remove]);
    }
    let title = form.text_of(Key::AddPictures);
    let (id, mtm) = (theme.id.clone(), form.mtm);
    let add = action(
        form,
        title,
        &format!("{name}: {title}"),
        runtime,
        move |runtime| {
            let sources = pick_pictures(mtm);
            if !sources.is_empty() {
                runtime.add_pictures(&id, sources);
            }
        },
    );
    form.row("", &[&add]);

    let titles = [
        form.text_of(Key::PictureWhole),
        form.text_of(Key::PictureFill),
    ];
    let label = form.text_of(Key::PictureSize);
    let (id, changed) = (theme.id.clone(), runtime.clone());
    let selected = usize::from(fit == PictureFit::Fill);
    let popup = form.inline_popup(
        &format!("{name}: {label}"),
        &titles,
        selected,
        move |chosen, _| {
            if let (Some(runtime), Some(&fit)) = (changed.upgrade(), FITS.get(chosen)) {
                runtime.change_theme(&id, |theme| set_fit(theme, fit));
            }
        },
    );
    form.row(label, &[&popup]);
}

fn page_rows(form: &mut Form<'_>, theme: &Theme, file: &str, runtime: &Weak<Runtime>) {
    let name = name_of(theme, form.language);
    let title = form.text_of(Key::ChoosePage);
    let (id, mtm) = (theme.id.clone(), form.mtm);
    let choose = action(
        form,
        title,
        &format!("{name}: {title}"),
        runtime,
        move |runtime| {
            if let Some(source) = pick_page(mtm) {
                runtime.set_page(&id, source);
            }
        },
    );
    let chosen = NSTextField::labelWithString(&NSString::from_str(file), form.mtm);
    let label = form.text_of(Key::PageFile);
    form.row(label, &[&chosen, &choose]);
    form.wrapping_note(Key::PageCopyNote);
}

/// Keeps an address a break may show; any other text leaves the theme with
/// none.
fn set_address(theme: &mut Theme, typed: &str) {
    if let ThemeKind::Web { url } = &mut theme.kind {
        *url = web_address(typed).unwrap_or_default();
    }
}

fn address_rows(form: &mut Form<'_>, theme: &Theme, runtime: &Weak<Runtime>) {
    let name = name_of(theme, form.language);
    let label = form.text_of(Key::WebAddress);
    let (shown, edited) = (runtime.clone(), runtime.clone());
    let (id, changed) = (theme.id.clone(), theme.id.clone());
    // It saves once the typing stops, so that half an address is not kept.
    let field = form.number(
        &format!("{name}: {label}"),
        320.0,
        move |_| match &shown.upgrade()?.library().get(&id)?.kind {
            ThemeKind::Web { url } => Some(url.clone()),
            _ => None,
        },
        &Default::default(),
        move |text, _| {
            if let Some(runtime) = edited.upgrade() {
                runtime.change_theme(&changed, |theme| set_address(theme, text));
            }
        },
    );
    form.row(label, &[&field]);
    form.wrapping_note(Key::WebAddressNote);
}

fn buttons(form: &mut Form<'_>, theme: &Theme, name: &str, runtime: &Weak<Runtime>) {
    let language = form.language;
    let title = form.text_of(Key::Duplicate);
    let copy = copy_name(language, name);
    let id = theme.id.clone();
    let duplicate = action(
        form,
        title,
        &format!("{name}: {title}"),
        runtime,
        move |runtime| runtime.duplicate_theme(&id, &copy),
    );
    let delete = delete_button(form, &theme.id, name, runtime);
    let preview = preview_button(form, theme.id.clone(), name, runtime);
    form.row("", &[&preview, &duplicate, &delete]);
}

fn delete_button(
    form: &mut Form<'_>,
    id: &ThemeId,
    name: &str,
    runtime: &Weak<Runtime>,
) -> Retained<NSButton> {
    let language = form.language;
    let mtm = form.mtm;
    let title = form.text_of(Key::Delete);
    let id = id.clone();
    let question = name.to_owned();
    action(
        form,
        title,
        &format!("{name}: {title}"),
        runtime,
        move |runtime| {
            if confirm_delete(&question, language, mtm) {
                runtime.trash_theme(&id);
            }
        },
    )
}

fn confirm_delete(name: &str, language: Language, mtm: MainThreadMarker) -> bool {
    let question = Notice {
        title: language.format(Key::DeleteThemeTitle, &[("name", name)]),
        detail: language.text(Key::DeleteThemeDetail).to_owned(),
    };
    let buttons = [language.text(Key::Delete), language.text(Key::Cancel)];
    question.ask(&buttons, mtm) == Some(0)
}

fn unreadable(form: &mut Form<'_>, id: &ThemeId, runtime: &Weak<Runtime>) {
    let name = format!("{} ({})", form.text_of(Key::ThemeUnreadable), id.as_str());
    form.subheading(&name);
    let delete = delete_button(form, id, &name, runtime);
    form.row("", &[&delete]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(sentences: &[&str]) -> Theme {
        Theme {
            id: ThemeId::new("u1"),
            name: "Words".to_owned(),
            kind: ThemeKind::Text {
                sentences: sentences.iter().map(|&s| s.to_owned()).collect(),
            },
        }
    }

    #[test]
    fn every_entry_of_the_menu_makes_a_theme_of_its_own_kind() {
        let kinds: Vec<_> = (0..NEW_THEMES.len()).filter_map(new_kind).collect();

        assert!(matches!(
            kinds.as_slice(),
            [
                ThemeKind::Text { .. },
                ThemeKind::Pictures { .. },
                ThemeKind::Html { .. },
                ThemeKind::Web { .. },
            ]
        ));
        assert_eq!(new_kind(NEW_THEMES.len()), None);
    }

    #[test]
    fn a_picture_is_removed_by_its_name_and_the_fit_changed() {
        let mut theme = with(&[]);
        theme.kind = ThemeKind::Pictures {
            files: vec!["image-1.png".to_owned(), "image-2.png".to_owned()],
            fit: PictureFit::Whole,
        };

        remove_picture(&mut theme, "image-1.png");
        set_fit(&mut theme, PictureFit::Fill);

        let expected = ThemeKind::Pictures {
            files: vec!["image-2.png".to_owned()],
            fit: PictureFit::Fill,
        };
        assert_eq!(theme.kind, expected);
    }

    #[test]
    fn an_address_that_may_not_be_shown_is_not_kept() {
        let mut theme = with(&[]);
        theme.kind = ThemeKind::Web { url: String::new() };
        let url = |theme: &Theme| match &theme.kind {
            ThemeKind::Web { url } => url.clone(),
            _ => unreachable!("a web theme"),
        };

        set_address(&mut theme, "example.org");
        assert_eq!(url(&theme), "https://example.org");
        set_address(&mut theme, "http://example.org");
        assert_eq!(url(&theme), "");
    }

    #[test]
    fn a_sentence_is_changed_or_removed_by_its_place() {
        let mut theme = with(&["a", "b"]);

        set_sentence(&mut theme, 1, "c");
        set_sentence(&mut theme, 9, "nowhere");
        assert_eq!(theme, with(&["a", "c"]));

        remove_sentence(&mut theme, 0);
        remove_sentence(&mut theme, 9);
        assert_eq!(theme, with(&["c"]));
        assert_eq!(sentence_of(&theme, 0), Some("c"));
        assert_eq!(sentence_of(&theme, 1), None);
    }
}
