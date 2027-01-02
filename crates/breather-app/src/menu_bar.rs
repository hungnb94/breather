use std::cell::{Cell, RefCell};
use std::rc::Weak;
use std::time::Duration;

use breather_core::config::{BreakId, MenuBarOptions, RuleOutcome};
use breather_core::engine::{Command, Hold, MenuView, PausedBreak, Status};
use breather_core::i18n::{Key, Language, clock};
use breather_core::menu_title::MenuTitle;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSCellImagePosition, NSFont, NSFontWeightRegular, NSImage, NSMenu,
    NSMenuDelegate, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::NSString;

use crate::rule_text;
use crate::runtime::Runtime;

const APP_NAME: &str = "Breather";
const PAUSE_MINUTES: [u64; 4] = [15, 30, 60, 120];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Engine(Command),
    NewBreak,
    Settings,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Info(String),
    Item {
        title: String,
        action: Action,
        enabled: bool,
    },
    Submenu {
        title: String,
        symbol: &'static str,
        entries: Vec<Entry>,
    },
    Separator,
}

/// What the menu bar shows, independent of AppKit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub icon: bool,
    /// Next to the icon.
    pub title: String,
    pub paused: bool,
    pub entries: Vec<Entry>,
}

fn item(title: impl Into<String>, action: Action, enabled: bool) -> Entry {
    Entry::Item {
        title: title.into(),
        action,
        enabled,
    }
}

pub fn model(view: &MenuView, options: MenuBarOptions, language: Language) -> Model {
    let text = |key| language.text(key);
    let idle = !matches!(view.status, Status::OnBreak { .. });
    let mut entries = vec![Entry::Info(status_line(&view.status, language))];
    if let Some(hold) = &view.hold {
        entries.push(Entry::Info(hold_line(hold, language)));
    }
    entries.push(Entry::Separator);
    if view.status == Status::NoBreaks {
        entries.push(item(text(Key::NewBreak), Action::NewBreak, true));
    } else {
        entries.push(item(
            text(Key::StartNextBreak),
            Action::Engine(Command::StartNext),
            !view.startable.is_empty(),
        ));
        entries.push(Entry::Submenu {
            title: text(Key::StartBreak).to_owned(),
            symbol: "list.bullet",
            entries: view
                .startable
                .iter()
                .map(|(id, name)| start_item(*id, name))
                .collect(),
        });
        entries.push(item(
            text(Key::PostponeNextBreak),
            Action::Engine(Command::PostponeNext),
            view.can_postpone_next,
        ));
        entries.push(item(
            text(Key::SkipNextBreak),
            Action::Engine(Command::SkipNext),
            view.can_skip_next,
        ));
    }
    entries.push(pause_or_resume(&view.status, language));
    entries.extend(
        view.paused
            .iter()
            .map(|paused| resume_item(paused, language, idle)),
    );
    entries.extend([
        item(text(Key::Reset), Action::Engine(Command::Reset), idle),
        Entry::Separator,
        item(text(Key::Settings), Action::Settings, true),
        item(text(Key::QuitApp), Action::Quit, true),
    ]);
    let MenuTitle { icon, text: title } = MenuTitle::new(view, options, language);
    Model {
        icon,
        title,
        paused: matches!(view.status, Status::Paused { .. }),
        entries,
    }
}

fn symbol_of(entry: &Entry) -> Option<&'static str> {
    let action = match entry {
        Entry::Item { action, .. } => *action,
        Entry::Submenu { symbol, .. } => return Some(symbol),
        Entry::Info(_) | Entry::Separator => return None,
    };
    match action {
        Action::Engine(command) => match command {
            Command::StartNext => Some("play.circle"),
            Command::PostponeNext => Some("clock.arrow.circlepath"),
            Command::SkipNext => Some("forward.end"),
            Command::Resume | Command::ResumeBreak(_) => Some("play"),
            Command::Reset => Some("arrow.counterclockwise"),
            _ => None,
        },
        Action::NewBreak => Some("plus"),
        Action::Settings => Some("gearshape"),
        Action::Quit => Some("power"),
    }
}

fn key_of(action: Action) -> &'static str {
    match action {
        Action::Settings => ",",
        Action::Quit => "q",
        Action::Engine(_) | Action::NewBreak => "",
    }
}

fn start_item(id: BreakId, name: &str) -> Entry {
    item(name, Action::Engine(Command::Start(id)), true)
}

fn pause_or_resume(status: &Status, language: Language) -> Entry {
    if matches!(status, Status::Paused { .. }) {
        let title = language.text(Key::Resume);
        return item(title, Action::Engine(Command::Resume), true);
    }
    let idle = !matches!(status, Status::OnBreak { .. });
    Entry::Submenu {
        title: language.text(Key::Pause).to_owned(),
        symbol: "pause",
        entries: pause_entries(language, idle),
    }
}

fn resume_item(paused: &PausedBreak, language: Language, enabled: bool) -> Entry {
    let name = paused.name.as_str();
    let title = match paused.remaining {
        Some(left) => {
            let values = [("name", name), ("time", &clock(left))];
            language.format(Key::ResumeBreakLeft, &values)
        }
        None => language.format(Key::ResumeBreak, &[("name", name)]),
    };
    let resume = Action::Engine(Command::ResumeBreak(paused.id));
    item(title, resume, enabled)
}

fn pause_entries(language: Language, enabled: bool) -> Vec<Entry> {
    let pause = |length| Action::Engine(Command::Pause(length));
    let mut entries: Vec<Entry> = PAUSE_MINUTES
        .iter()
        .map(|&minutes| {
            let title = match minutes {
                60 => language.text(Key::PauseOneHour).to_owned(),
                m if m > 60 => {
                    language.format(Key::PauseHours, &[("hours", &(m / 60).to_string())])
                }
                m => language.format(Key::PauseMinutes, &[("minutes", &m.to_string())]),
            };
            let length = Duration::from_secs(minutes * 60);
            item(title, pause(Some(length)), enabled)
        })
        .collect();
    entries.push(item(
        language.text(Key::PauseUntilResumed),
        pause(None),
        enabled,
    ));
    entries
}

fn status_line(status: &Status, language: Language) -> String {
    match status {
        Status::NoBreaks => language.text(Key::NoBreaks).to_owned(),
        Status::Paused { remaining: None } => language.text(Key::Paused).to_owned(),
        Status::Paused {
            remaining: Some(left),
        } => language.format(Key::PausedLeft, &[("time", &clock(*left))]),
        Status::OnBreak { name, remaining } => language.format(
            Key::OnBreakLeft,
            &[("time", &clock(*remaining)), ("name", name)],
        ),
        Status::Next { name, remaining } => language.format(
            Key::NextBreakIn,
            &[("time", &clock(*remaining)), ("name", name)],
        ),
        Status::NothingScheduled => language.text(Key::NothingScheduled).to_owned(),
    }
}

fn hold_line(hold: &Hold, language: Language) -> String {
    match hold {
        Hold::Rule { condition, outcome } => {
            let key = match outcome {
                RuleOutcome::Skip => Key::HeldToSkip,
                RuleOutcome::Postpone { .. } => Key::HeldToPostpone,
                RuleOutcome::Rest => Key::HeldAsRest,
            };
            let condition = rule_text::condition(condition, language);
            language.format(key, &[("condition", &condition)])
        }
        Hold::CheckingScript => language.text(Key::CheckingRuleScript).to_owned(),
        Hold::Resting => language.text(Key::CountingAsRest).to_owned(),
        Hold::Asking => language.text(Key::AskingToStart).to_owned(),
        Hold::WaitingForIdle { at_most } => {
            language.format(Key::WaitingForIdle, &[("time", &clock(*at_most))])
        }
    }
}

/// Whether `new` differs from `old` in nothing but texts and enabled states, so
/// that an open menu can be updated in place.
fn same_shape(old: &[Entry], new: &[Entry]) -> bool {
    old.len() == new.len()
        && old.iter().zip(new).all(|pair| match pair {
            (Entry::Info(_), Entry::Info(_)) | (Entry::Separator, Entry::Separator) => true,
            (Entry::Item { action: a, .. }, Entry::Item { action: b, .. }) => a == b,
            (Entry::Submenu { entries: a, .. }, Entry::Submenu { entries: b, .. }) => {
                same_shape(a, b)
            }
            _ => false,
        })
}

struct TargetIvars {
    runtime: Weak<Runtime>,
    /// Indexed by the tag of a menu item.
    actions: RefCell<Vec<Action>>,
    open: Cell<bool>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `MenuTarget` does
    // not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = TargetIvars]
    struct MenuTarget;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for MenuTarget {}

    // SAFETY: the signature matches the protocol's.
    unsafe impl NSMenuDelegate for MenuTarget {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, _menu: &NSMenu) {
            if let Some(runtime) = self.ivars().runtime.upgrade() {
                runtime.tick();
                runtime.fill_menu();
            }
        }

        #[unsafe(method(menuWillOpen:))]
        fn menu_will_open(&self, _menu: &NSMenu) {
            self.ivars().open.set(true);
        }

        #[unsafe(method(menuDidClose:))]
        fn menu_did_close(&self, _menu: &NSMenu) {
            self.ivars().open.set(false);
        }
    }

    impl MenuTarget {
        #[unsafe(method(chosen:))]
        fn chosen(&self, sender: &NSMenuItem) {
            let action = usize::try_from(sender.tag())
                .ok()
                .and_then(|tag| self.ivars().actions.borrow().get(tag).copied());
            if let (Some(action), Some(runtime)) = (action, self.ivars().runtime.upgrade()) {
                runtime.run_action(action);
            }
        }
    }
);

pub struct MenuBar {
    mtm: MainThreadMarker,
    status_item: Retained<NSStatusItem>,
    menu: Retained<NSMenu>,
    target: Retained<MenuTarget>,
    options: Cell<MenuBarOptions>,
    language: Cell<Language>,
    view: RefCell<Option<MenuView>>,
    shown: RefCell<Option<Model>>,
    /// What the items of the menu say, which is brought up to date only for a
    /// menu that is open or about to open.
    filled: RefCell<Vec<Entry>>,
}

impl MenuBar {
    pub fn new(
        runtime: Weak<Runtime>,
        options: MenuBarOptions,
        language: Language,
        mtm: MainThreadMarker,
    ) -> Self {
        let this = MenuTarget::alloc(mtm).set_ivars(TargetIvars {
            runtime,
            actions: RefCell::default(),
            open: Cell::new(false),
        });
        // SAFETY: `init` of `NSObject` takes no arguments and returns `Self`.
        let target: Retained<MenuTarget> = unsafe { msg_send![super(this), init] };
        let status_item =
            NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        menu.setDelegate(Some(ProtocolObject::from_ref(&*target)));
        status_item.setMenu(Some(&menu));
        status_item.setVisible(options.shown);
        // The icon names the item only while it is shown.
        if let Some(button) = status_item.button(mtm) {
            button.setAccessibilityLabel(Some(&NSString::from_str(APP_NAME)));
            button.setFont(Some(&title_font()));
        }
        Self {
            mtm,
            status_item,
            menu,
            target,
            options: Cell::new(options),
            language: Cell::new(language),
            view: RefCell::default(),
            shown: RefCell::default(),
            filled: RefCell::default(),
        }
    }

    pub fn set_language(&self, language: Language) {
        self.language.set(language);
        self.redraw();
    }

    pub fn set_options(&self, options: MenuBarOptions) {
        self.options.set(options);
        self.status_item.setVisible(options.shown);
        self.redraw();
    }

    fn redraw(&self) {
        let view = self.view.borrow().clone();
        if let Some(view) = view {
            self.show(view);
        }
    }

    pub fn show(&self, view: MenuView) {
        let model = model(&view, self.options.get(), self.language.get());
        self.view.replace(Some(view));
        self.render(model);
    }

    fn render(&self, model: Model) {
        let previous = self.shown.replace(Some(model.clone()));
        if previous.as_ref() == Some(&model) {
            return;
        }
        if let Some(button) = self.status_item.button(self.mtm) {
            let icon_changed = previous.as_ref().is_none_or(|previous| {
                (previous.icon, previous.paused) != (model.icon, model.paused)
            });
            if icon_changed {
                let image = model.icon.then(|| icon(model.paused)).flatten();
                button.setImage(image.as_deref());
                button.setImagePosition(NSCellImagePosition::ImageLeading);
            }
            let title_changed = previous
                .as_ref()
                .is_none_or(|previous| previous.title != model.title);
            if title_changed {
                button.setTitle(&NSString::from_str(&model.title));
            }
        }
        if self.target.ivars().open.get() {
            self.fill_menu();
        }
    }

    /// Brings the items of the menu up to date.
    pub fn fill_menu(&self) {
        let shown = self.shown.borrow();
        let Some(Model { entries, .. }) = shown.as_ref() else {
            return;
        };
        let filled = self.filled.replace(entries.clone());
        if filled == *entries {
            return;
        }
        if same_shape(&filled, entries) {
            update(&self.menu, &filled, entries);
            return;
        }
        let mut actions = Vec::new();
        self.menu.removeAllItems();
        self.fill(&self.menu, entries, &mut actions);
        self.target.ivars().actions.replace(actions);
    }

    fn fill(&self, menu: &NSMenu, entries: &[Entry], actions: &mut Vec<Action>) {
        for entry in entries {
            let added = match entry {
                Entry::Separator => NSMenuItem::separatorItem(self.mtm),
                Entry::Info(title) => {
                    let added = self.titled(title);
                    added.setEnabled(false);
                    added
                }
                Entry::Item {
                    title,
                    action,
                    enabled,
                } => {
                    let added = self.command_item(title, *action, actions);
                    added.setEnabled(*enabled);
                    added
                }
                Entry::Submenu { title, entries, .. } => {
                    let added = self.titled(title);
                    let submenu = NSMenu::new(self.mtm);
                    submenu.setAutoenablesItems(false);
                    self.fill(&submenu, entries, actions);
                    added.setSubmenu(Some(&submenu));
                    added.setEnabled(!entries.is_empty());
                    added
                }
            };
            if let Some(symbol) = symbol_of(entry) {
                added.setImage(symbol_image(symbol).as_deref());
                keep_image_visible(&added);
            }
            menu.addItem(&added);
        }
    }

    /// An item that runs `action`, which it keeps at the end of `actions`.
    fn command_item(
        &self,
        title: &str,
        action: Action,
        actions: &mut Vec<Action>,
    ) -> Retained<NSMenuItem> {
        let added = self.titled(title);
        added.setKeyEquivalent(&NSString::from_str(key_of(action)));
        added.setTag(actions.len().cast_signed());
        actions.push(action);
        // SAFETY: `chosen:` takes the sending item, and the target lives as
        // long as the menu.
        unsafe {
            added.setTarget(Some(&self.target));
            added.setAction(Some(sel!(chosen:)));
        }
        added
    }

    fn titled(&self, title: &str) -> Retained<NSMenuItem> {
        let added = NSMenuItem::new(self.mtm);
        added.setTitle(&NSString::from_str(title));
        added
    }
}

/// The font of the menu bar with digits of one width. The item would change its
/// size with nearly every second otherwise, which macOS lays out anew.
fn title_font() -> Retained<NSFont> {
    let size = NSFont::menuBarFontOfSize(0.0).pointSize();
    // SAFETY: the weight is a constant that AppKit initialises before any code
    // of the process runs.
    let weight = unsafe { NSFontWeightRegular };
    NSFont::monospacedDigitSystemFontOfSize_weight(size, weight)
}

fn symbol_image(symbol: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(symbol), None)
}

/// From macOS 27 AppKit hides the images of menu items unless asked not to.
fn keep_image_visible(item: &NSMenuItem) {
    // `NSMenuItemImageVisibilityVisible`.
    const VISIBLE: isize = 1;
    let setter = sel!(setPreferredImageVisibility:);
    if item.respondsToSelector(setter) {
        // SAFETY: the item has the method, which takes an `NSInteger` enum.
        let _: () = unsafe { msg_send![item, setPreferredImageVisibility: VISIBLE] };
    }
}

fn icon(paused: bool) -> Option<Retained<NSImage>> {
    let symbol = if paused {
        "pause.circle"
    } else {
        "cup.and.saucer"
    };
    NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(symbol),
        Some(&NSString::from_str(APP_NAME)),
    )
}

/// Changes the items that differ. `entries` has the shape of `filled`, which
/// `menu` shows.
fn update(menu: &NSMenu, filled: &[Entry], entries: &[Entry]) {
    for (index, (old, entry)) in filled.iter().zip(entries).enumerate() {
        if old == entry {
            continue;
        }
        let Some(shown) = menu.itemAtIndex(index.cast_signed()) else {
            return;
        };
        match entry {
            Entry::Separator => {}
            Entry::Info(title) => shown.setTitle(&NSString::from_str(title)),
            Entry::Item { title, enabled, .. } => {
                shown.setTitle(&NSString::from_str(title));
                shown.setEnabled(*enabled);
            }
            Entry::Submenu { title, entries, .. } => {
                shown.setTitle(&NSString::from_str(title));
                if let (Some(submenu), Entry::Submenu { entries: old, .. }) = (shown.submenu(), old)
                {
                    update(&submenu, old, entries);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(status: Status) -> MenuView {
        MenuView {
            status,
            startable: vec![(BreakId(1), "Normal".to_owned())],
            can_postpone_next: true,
            can_skip_next: false,
            hold: None,
            paused: Vec::new(),
            next_long: None,
        }
    }

    fn actions(entries: &[Entry]) -> Vec<(Action, bool)> {
        entries
            .iter()
            .flat_map(|entry| match entry {
                Entry::Item {
                    action, enabled, ..
                } => vec![(*action, *enabled)],
                Entry::Submenu { entries, .. } => actions(entries),
                Entry::Info(_) | Entry::Separator => vec![],
            })
            .collect()
    }

    fn next(seconds: u64) -> Status {
        Status::Next {
            name: "Micro".to_owned(),
            remaining: Duration::from_secs(seconds),
        }
    }

    #[test]
    fn the_menu_shows_the_next_break_and_every_command() {
        let shown = model(
            &view(next(754)),
            MenuBarOptions::default(),
            Language::English,
        );

        assert_eq!(shown.title, "13 min");
        assert_eq!(shown.entries[0], Entry::Info("Next: Micro in 12:34".into()));
        let found = actions(&shown.entries);
        for (command, enabled) in [
            (Command::StartNext, true),
            (Command::Start(BreakId(1)), true),
            (Command::PostponeNext, true),
            (Command::SkipNext, false),
            (Command::Pause(Some(Duration::from_secs(900))), true),
            (Command::Pause(None), true),
            (Command::Reset, true),
        ] {
            assert!(
                found.contains(&(Action::Engine(command), enabled)),
                "{command:?}"
            );
        }
        assert!(found.contains(&(Action::Settings, true)));
        assert!(found.contains(&(Action::Quit, true)));
    }

    #[test]
    fn a_held_break_says_why_and_counts_nothing_down() {
        let mut held = view(next(0));
        held.hold = Some(Hold::Rule {
            condition: breather_core::config::Condition::FullScreen,
            outcome: RuleOutcome::Rest,
        });

        let shown = model(&held, MenuBarOptions::default(), Language::English);

        assert_eq!(shown.title, "");
        assert_eq!(
            shown.entries[1],
            Entry::Info("An app is full screen: counts as a rest".into())
        );
    }

    #[test]
    fn a_pause_offers_resume_and_an_empty_list_offers_a_new_break() {
        let paused = model(
            &view(Status::Paused { remaining: None }),
            MenuBarOptions::default(),
            Language::English,
        );
        assert!(actions(&paused.entries).contains(&(Action::Engine(Command::Resume), true)));

        let mut empty = view(Status::NoBreaks);
        empty.startable.clear();
        let shown = model(&empty, MenuBarOptions::default(), Language::English);
        assert_eq!(shown.entries[0], Entry::Info("No breaks".into()));
        assert!(actions(&shown.entries).contains(&(Action::NewBreak, true)));
        assert!(
            !actions(&shown.entries)
                .iter()
                .any(|(action, _)| *action == Action::Engine(Command::StartNext))
        );
    }

    #[test]
    fn a_paused_break_can_be_resumed_from_the_menu() {
        let mut held = view(next(754));
        let paused = |id, name: &str, secs: Option<u64>| PausedBreak {
            id: BreakId(id),
            name: name.to_owned(),
            remaining: secs.map(Duration::from_secs),
        };
        held.paused = vec![paused(2, "Micro", Some(754)), paused(3, "Walk", None)];

        let shown = model(&held, MenuBarOptions::default(), Language::English);

        for (id, title) in [(2, "Resume Micro (12:34 left)"), (3, "Resume Walk")] {
            let resume = Action::Engine(Command::ResumeBreak(BreakId(id)));
            assert!(
                shown.entries.contains(&item(title, resume, true)),
                "{title}"
            );
        }
    }

    #[test]
    fn every_entry_of_the_menu_itself_has_a_symbol_that_exists() {
        let mut empty = view(Status::NoBreaks);
        empty.startable.clear();
        let mut held = view(Status::Paused { remaining: None });
        held.paused = vec![PausedBreak {
            id: BreakId(2),
            name: "Walk".to_owned(),
            remaining: None,
        }];

        for view in [view(next(30)), empty, held] {
            let shown = model(&view, MenuBarOptions::default(), Language::English);
            let commands = shown
                .entries
                .iter()
                .filter(|entry| !matches!(entry, Entry::Info(_) | Entry::Separator));
            for entry in commands {
                let symbol = symbol_of(entry);

                assert!(symbol.and_then(symbol_image).is_some(), "{entry:?}");
            }
        }
    }

    #[test]
    fn only_settings_and_quit_have_keys() {
        assert_eq!(key_of(Action::Settings), ",");
        assert_eq!(key_of(Action::Quit), "q");
        assert_eq!(key_of(Action::NewBreak), "");
        assert_eq!(key_of(Action::Engine(Command::Reset)), "");
    }

    #[test]
    fn a_countdown_step_keeps_the_shape_of_the_menu() {
        let before = model(
            &view(next(30)),
            MenuBarOptions::default(),
            Language::English,
        );
        let after = model(
            &view(next(29)),
            MenuBarOptions::default(),
            Language::English,
        );
        let paused = model(
            &view(Status::Paused { remaining: None }),
            MenuBarOptions::default(),
            Language::English,
        );

        assert_eq!(after.title, "0:29");
        assert!(same_shape(&before.entries, &after.entries));
        assert!(!same_shape(&before.entries, &paused.entries));
    }
}
