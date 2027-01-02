mod actions;
mod activity;
mod activity_list;
mod appearance;
mod break_edits;
mod break_page;
mod calendar_filter;
mod chart;
mod controls;
mod file_picker;
mod filling;
pub mod form;
pub mod general;
mod group;
mod hours;
mod lazy_menu;
mod natural_break;
mod page_host;
mod preview_box;
mod recorder;
mod rules;
mod schedule;
pub mod schedule_text;
mod sidebar;
mod sidebar_view;
mod start_mode;
mod swatches;
mod theme_choice;
mod themes;
mod window;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use breather_core::config::{BreakId, Config};
use breather_core::i18n::{Key, Language};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSControl, NSControlTextEditingDelegate, NSMenuItem, NSMenuItemValidation, NSScrollView,
    NSSegmentedControl, NSSwitch, NSTextFieldDelegate, NSViewController, NSWindow,
    NSWindowDelegate,
};
use objc2_foundation::{NSNotification, NSString, NSTimer, ns_string};

use crate::notice::Notice;
use crate::runtime::{ReadLog, Runtime};
use crate::system::calendar;
use crate::system::timer::{self, Repeat};
use crate::window as app_window;
use activity::ActivityViews;
use appearance::BackgroundMarks;
use break_edits::Direction;
use filling::{LaterPart, Parts};
use form::{Binding, FailureLine, FailureSource, Form, Page, Typing, set_switch};
use page_host::{PageHost, Shown, Stop, Unfolded};
use preview_box::PreviewBox;
use recorder::Recorder;
use sidebar::Selection;
use sidebar_view::{ListEvent, SidebarView};
use window::ModeSwitch;

type EnabledSwitch = Retained<NSSwitch>;

#[derive(Default)]
struct Views {
    window: OnceCell<Retained<NSWindow>>,
    sidebar: RefCell<Option<Retained<SidebarView>>>,
    mode_switch: RefCell<Option<Retained<ModeSwitch>>>,
    /// Replaced with the content, whose table still points to it.
    previous_sidebar: RefCell<Option<Retained<SidebarView>>>,
    page: RefCell<Option<PageHost>>,
    /// The Enabled switch of the page, which the engine can switch off.
    enabled: RefCell<Option<EnabledSwitch>>,
    failures: RefCell<Vec<(FailureSource, FailureLine)>>,
    /// The small preview of the page, which waits for its picture.
    preview: RefCell<Option<PreviewBox>>,
    background: RefCell<Option<BackgroundMarks>>,
    parts: RefCell<Parts>,
    filling: RefCell<Option<Retained<NSTimer>>>,
    /// What of the Activity page shows the log, while it is shown.
    log: RefCell<Option<ActivityViews>>,
    /// The whole content, replaced when the language changes, kept while the
    /// control whose action replaced it still runs.
    previous_content: RefCell<Option<Retained<NSViewController>>>,
}

struct Ivars {
    runtime: Weak<Runtime>,
    language: Cell<Language>,
    selection: Cell<Selection>,
    bindings: RefCell<Vec<Rc<Binding>>>,
    typing: Typing,
    /// The log was asked for and has not come yet.
    log_asked: Cell<bool>,
    /// What the page shows of the calendars, if it does.
    calendar: RefCell<Option<calendar::Status>>,
    views: Views,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `Controller` does
    // not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Controller;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for Controller {}

    // SAFETY: every method is optional.
    unsafe impl NSControlTextEditingDelegate for Controller {}

    // SAFETY: every method is optional.
    unsafe impl NSTextFieldDelegate for Controller {}

    // SAFETY: the signature matches the protocol's.
    unsafe impl NSMenuItemValidation for Controller {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            let from = MenuOrigin {
                own: item.target().is_some(),
                key_window: self.ivars().views.window.get().is_some_and(|w| w.isKeyWindow()),
            };
            let on_break = matches!(self.ivars().selection.get(), Selection::Break(_));
            from.reaches_the_list() && (on_break || !item.action().is_some_and(needs_a_break))
        }
    }

    // SAFETY: the signature matches the protocol's.
    unsafe impl NSWindowDelegate for Controller {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            self.flush();
            self.stop_recording();
            if let Some(runtime) = self.ivars().runtime.upgrade() {
                runtime.settings_closed();
            }
        }

        // The user may come back from granting access in System Settings.
        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _notification: &NSNotification) {
            self.follow_calendar();
            if !self.ivars().log_asked.get() {
                self.read_shown_log();
            }
        }

        #[unsafe(method(windowDidResignKey:))]
        fn window_did_resign_key(&self, _notification: &NSNotification) {
            self.stop_recording();
        }
    }

    impl Controller {
        #[unsafe(method(changed:))]
        fn changed(&self, sender: &NSControl) {
            self.flush();
            if let Some(binding) = self.binding(sender) {
                self.apply(&binding);
            }
        }

        #[unsafe(method(modeChosen:))]
        fn mode_chosen(&self, sender: &NSSegmentedControl) {
            let Some(mode) = window::mode_at(sender.selectedSegment()) else {
                return;
            };
            self.flush();
            if let Some(runtime) = self.ivars().runtime.upgrade() {
                runtime.edit_config(|config| config.general.settings_mode = mode);
                self.show_page();
            }
        }

        #[unsafe(method(tabChosen:))]
        fn tab_chosen(&self, sender: &NSSegmentedControl) {
            let Some(tab) = break_page::tab_at(sender.selectedSegment()) else {
                return;
            };
            self.unfold(|unfolded| unfolded.tab = tab);
        }

        #[unsafe(method(advancedToggled:))]
        fn advanced_toggled(&self, _sender: Option<&AnyObject>) {
            self.unfold(|unfolded| unfolded.advanced = !unfolded.advanced);
        }

        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, notification: &NSNotification) {
            if let Some(control) = control_of(notification) {
                self.typed(&control);
            }
        }

        #[unsafe(method(controlTextDidEndEditing:))]
        fn editing_ended(&self, notification: &NSNotification) {
            if let Some(control) = control_of(notification) {
                self.flush();
                self.restore(&control);
            }
        }

        #[unsafe(method(addBreak:))]
        fn add_break(&self, _sender: Option<&AnyObject>) {
            let name = self.language().text(Key::NewBreakName);
            self.change_list(|config| Some(break_edits::add(config, name)));
        }

        #[unsafe(method(duplicateBreak:))]
        fn duplicate_break(&self, _sender: Option<&AnyObject>) {
            let language = self.language();
            self.change_selected(|config, id| break_edits::duplicate(config, id, language));
        }

        #[unsafe(method(moveBreakUp:))]
        fn move_break_up(&self, _sender: Option<&AnyObject>) {
            self.change_selected(|config, id| {
                break_edits::move_by_one(config, id, Direction::Up)
            });
        }

        #[unsafe(method(moveBreakDown:))]
        fn move_break_down(&self, _sender: Option<&AnyObject>) {
            self.change_selected(|config, id| {
                break_edits::move_by_one(config, id, Direction::Down)
            });
        }

        #[unsafe(method(deleteBreak:))]
        fn delete_break(&self, _sender: Option<&AnyObject>) {
            self.delete_selected();
        }
    }
);

/// What a control's edit of `before` into `after` leads to: the configuration
/// to apply, and whether the page has to be built again.
fn outcome(
    before: &Config,
    after: Config,
    is_text: bool,
    rebuilds: bool,
) -> (Option<Config>, bool) {
    let valid = after.validate().is_ok();
    // A refused value must not stay on screen, unless it is being typed.
    let rebuild = rebuilds || (!valid && !is_text);
    ((valid && after != *before).then_some(after), rebuild)
}

fn needs_a_break(action: Sel) -> bool {
    sidebar_view::break_actions()
        .iter()
        .any(|(_, of_break)| *of_break == action)
}

/// Where a menu item that edits the breaks was picked.
struct MenuOrigin {
    /// An item of a menu of Settings itself, which has Settings as its target.
    own: bool,
    key_window: bool,
}

impl MenuOrigin {
    /// A shortcut of the main menu also gets to Settings through the main
    /// window, while the user looks at a break screen over it.
    fn reaches_the_list(&self) -> bool {
        self.own || self.key_window
    }
}

fn control_of(notification: &NSNotification) -> Option<Retained<NSControl>> {
    notification.object()?.downcast::<NSControl>().ok()
}

impl Controller {
    fn language(&self) -> Language {
        self.ivars().language.get()
    }

    fn delete_selected(&self) {
        let Selection::Break(id) = self.ivars().selection.get() else {
            return;
        };
        if self.confirm_delete(id) {
            self.change_list(|config| break_edits::delete(config, id));
        }
    }

    fn change_selected(&self, change: impl FnOnce(&mut Config, BreakId) -> Option<Selection>) {
        let Selection::Break(id) = self.ivars().selection.get() else {
            return;
        };
        self.change_list(|config| change(config, id));
    }

    fn config(&self) -> Option<Config> {
        self.ivars()
            .runtime
            .upgrade()
            .map(|runtime| runtime.config())
    }

    fn binding(&self, control: &NSControl) -> Option<Rc<Binding>> {
        let tag = usize::try_from(control.tag()).ok()?;
        self.ivars().bindings.borrow().get(tag).cloned()
    }

    /// A key was typed into a text field.
    fn typed(&self, control: &NSControl) {
        let Some(binding) = self.binding(control) else {
            return;
        };
        if !binding.waits() {
            self.apply(&binding);
            return;
        }
        let controller = self.retain();
        let other = self
            .ivars()
            .typing
            .wait(binding, self.mtm(), move || controller.flush());
        if let Some(other) = other {
            self.apply(&other);
        }
    }

    /// Takes the keyboard from a shortcut being recorded, which gives the
    /// global shortcuts back.
    fn stop_recording(&self) {
        let Some(window) = self.ivars().views.window.get() else {
            return;
        };
        let recording = window
            .firstResponder()
            .is_some_and(|responder| responder.downcast_ref::<Recorder>().is_some());
        if recording {
            window.makeFirstResponder(None);
        }
    }

    /// Applies the number that still waits for the typing to stop.
    fn flush(&self) {
        if let Some(binding) = self.ivars().typing.take() {
            self.apply(&binding);
        }
    }

    fn apply(&self, binding: &Binding) {
        let Some(runtime) = self.ivars().runtime.upgrade() else {
            return;
        };
        let before = runtime.config();
        let mut config = before.clone();
        binding.apply(&mut config);
        let (changed, rebuild) = outcome(&before, config, binding.is_text(), binding.rebuilds());
        let applied = changed.is_some();
        if let Some(config) = changed {
            runtime.apply_config(config);
        }
        if rebuild {
            self.show_page();
        } else if applied {
            let config = runtime.config();
            if binding.is_text() {
                self.show_dragged(binding, &config);
            }
            self.show_appearance(&config);
        }
    }

    /// Brings what shows the appearance up to date on a page that is not built
    /// again.
    fn show_appearance(&self, config: &Config) {
        let Selection::Break(id) = self.ivars().selection.get() else {
            return;
        };
        let Some(entry) = config.break_by_id(id) else {
            return;
        };
        if let Some(preview) = self.ivars().views.preview.borrow_mut().as_mut() {
            preview.paint(entry.appearance, self.mtm());
        }
        if let Some(marks) = self.ivars().views.background.borrow().as_ref() {
            marks.show(entry.appearance.background);
        }
    }

    /// Updates the fields whose values an edit of `edited` moved along, but
    /// not one the user is typing in.
    fn show_dragged(&self, edited: &Binding, config: &Config) {
        let typing = &self.ivars().typing;
        for other in self.ivars().bindings.borrow().iter() {
            if other.as_ref() != edited && !typing.is_waiting(other) {
                other.show_stored(config);
            }
        }
    }

    fn restore(&self, control: &NSControl) {
        if let Some((binding, config)) = self.binding(control).zip(self.config()) {
            binding.show_stored(&config);
        }
    }

    fn change_list(&self, change: impl FnOnce(&mut Config) -> Option<Selection>) {
        let Some(runtime) = self.ivars().runtime.upgrade() else {
            return;
        };
        self.flush();
        let mut config = runtime.config();
        let Some(selection) = change(&mut config) else {
            return;
        };
        self.ivars().selection.set(selection);
        runtime.apply_config(config);
        self.reload();
    }

    fn confirm_delete(&self, id: BreakId) -> bool {
        let language = self.language();
        let Some(config) = self.config() else {
            return false;
        };
        let Some(entry) = config.break_by_id(id) else {
            return false;
        };
        let question = Notice {
            title: language.format(Key::DeleteBreakTitle, &[("name", &entry.name)]),
            detail: language.text(Key::DeleteBreakDetail).to_owned(),
        };
        let buttons = [language.text(Key::Delete), language.text(Key::Cancel)];
        question.ask(&buttons, self.mtm()) == Some(0)
    }

    fn reload(&self) {
        self.fill_sidebar();
        self.show_page();
    }

    fn follow_list(&self, event: ListEvent) {
        match event {
            ListEvent::Chosen(selection) => {
                self.ivars().selection.set(selection);
                self.show_page();
            }
            ListEvent::Dropped(id, row) => {
                self.change_list(|config| break_edits::drop_at(config, id, row));
            }
            ListEvent::DeleteAsked => self.delete_selected(),
        }
    }

    fn fill_sidebar(&self) {
        let Some(config) = self.config() else {
            return;
        };
        let ivars = self.ivars();
        let rows = sidebar::rows(&config, self.language());
        let chosen = Some(ivars.selection.get());
        if !rows.iter().any(|row| row.selection == chosen)
            && let Some(first) = rows.iter().find_map(|row| row.selection)
        {
            ivars.selection.set(first);
        }
        if let Some(sidebar) = ivars.views.sidebar.borrow().as_ref() {
            sidebar.show(rows, ivars.selection.get());
        }
    }

    fn build_sidebar(&self) -> Retained<SidebarView> {
        let controller = objc2::rc::Weak::from_retained(&self.retain());
        let on_event = move |event| {
            if let Some(controller) = controller.load() {
                controller.follow_list(event);
            }
        };
        let target: &AnyObject = self;
        SidebarView::new(target, self.language(), on_event, self.mtm())
    }

    fn show_page(&self) {
        self.flush();
        let Some(config) = self.config() else {
            return;
        };
        if let Some(switch) = self.ivars().views.mode_switch.borrow().as_ref() {
            switch.show(config.general.settings_mode);
        }
        let target: &AnyObject = self;
        let mut form = Form::new(
            target,
            ProtocolObject::from_ref(self),
            self.language(),
            self.mtm(),
        );
        let selection = self.ivars().selection.get();
        let unfolded = self.unfolded();
        let shown = Shown {
            selection,
            mode: config.general.settings_mode,
            tab: unfolded.tab,
        };
        let views = &self.ivars().views;
        let keeps = views
            .page
            .borrow()
            .as_ref()
            .is_some_and(|host| host.keeps_position(shown));
        let heights = if keeps {
            views.parts.borrow().heights()
        } else {
            HashMap::new()
        };
        let mut log = None;
        let enabled = match selection {
            Selection::Break(id) => config.break_by_id(id).map(|entry| {
                break_page::build(&mut form, &config, entry, unfolded, &self.ivars().runtime)
            }),
            Selection::Themes => {
                themes::section(&mut form, &self.ivars().runtime);
                None
            }
            Selection::Activity => {
                log = Some(activity::section(&mut form, &config, &self.ivars().runtime));
                None
            }
            Selection::Rules => {
                rules::section(&mut form, &config, &self.ivars().runtime);
                None
            }
            Selection::General => {
                general::section(&mut form, &config, &self.ivars().runtime);
                recorder::section(&mut form, &self.ivars().runtime);
                None
            }
        };
        let Page {
            view,
            bindings,
            failures,
            calendar,
            preview,
            background,
            parts,
        } = form.finish();
        self.ivars().calendar.replace(calendar);
        self.ivars().bindings.replace(bindings);
        self.stop_filling();
        views.parts.replace(Parts::new(parts, &heights));
        views.enabled.replace(enabled);
        views.failures.replace(failures);
        views.preview.replace(preview);
        views.background.replace(background);
        if let Some(host) = views.page.borrow().as_ref() {
            host.install(shown, &view, self.mtm(), |scroll, top| {
                self.fill_in_view(scroll, top);
            });
        }
        views.log.replace(log);
        self.read_shown_log();
        self.fill_later();
    }

    fn fill_in_view(&self, scroll: &NSScrollView, top: f64) {
        let parts = &self.ivars().views.parts;
        while !parts.borrow().is_done() {
            scroll.layoutSubtreeIfNeeded();
            let Some(part) = self.take_in_view(scroll, top) else {
                break;
            };
            self.fill(part);
        }
    }

    fn take_in_view(&self, scroll: &NSScrollView, top: f64) -> Option<LaterPart> {
        let document = scroll.documentView()?;
        // A window that was never laid out has no height yet.
        let height = match scroll.contentView().bounds().size.height {
            height if height > 0.0 => height,
            _ => window::FIRST_SIZE.height,
        };
        let mut parts = self.ivars().views.parts.borrow_mut();
        parts.take_in_view(&document, top, top + height)
    }

    fn fill(&self, part: LaterPart) {
        let Some(config) = self.config() else {
            return;
        };
        let target: &AnyObject = self;
        let mut form = Form::filling(
            target,
            ProtocolObject::from_ref(self),
            self.language(),
            self.mtm(),
            part.slot,
            self.ivars().bindings.borrow().len(),
        );
        if let Some(placeholder) = part.placeholder {
            placeholder.setActive(false);
        }
        (part.build)(&mut form, &config);
        let Page {
            bindings,
            failures,
            calendar,
            ..
        } = form.finish();
        self.ivars().bindings.borrow_mut().extend(bindings);
        self.ivars().views.failures.borrow_mut().extend(failures);
        if calendar.is_some() {
            self.ivars().calendar.replace(calendar);
        }
    }

    fn fill_later(&self) {
        if self.ivars().views.parts.borrow().is_done() {
            return;
        }
        let controller = self.retain();
        let next = move |_: &NSTimer| controller.fill_next();
        let timer = timer::schedule(self.mtm(), filling::PAUSE, Repeat::Once, next);
        self.ivars().views.filling.replace(Some(timer));
    }

    fn fill_next(&self) {
        let views = &self.ivars().views;
        let Some(scroll) = views.page.borrow().as_ref().map(PageHost::scroll) else {
            return;
        };
        let top = scroll.contentView().bounds().origin.y;
        let part = self
            .take_in_view(&scroll, top)
            .or_else(|| views.parts.borrow_mut().take_first());
        if let Some(part) = part {
            self.fill(part);
        }
        if !views.parts.borrow().is_done() {
            self.fill_later();
        } else if let Some(window) = views.window.get() {
            // The parts came after the order of the Tab key was made.
            window.recalculateKeyViewLoop();
        }
    }

    fn stop_filling(&self) {
        if let Some(timer) = self.ivars().views.filling.take() {
            timer.invalidate();
        }
    }

    fn unfolded(&self) -> Unfolded {
        let host = self.ivars().views.page.borrow();
        host.as_ref()
            .map_or_else(Unfolded::default, PageHost::unfolded)
    }

    fn unfold(&self, change: impl FnOnce(&mut Unfolded)) {
        let mut unfolded = self.unfolded();
        change(&mut unfolded);
        if let Some(host) = self.ivars().views.page.borrow().as_ref() {
            host.unfold(unfolded);
        }
        self.show_page();
    }

    /// Asks for the log anew if the page shows it.
    fn read_shown_log(&self) {
        if self.ivars().views.log.borrow().is_some()
            && let Some(runtime) = self.ivars().runtime.upgrade()
        {
            self.ivars().log_asked.set(true);
            runtime.read_log();
        }
    }

    /// Builds the page again if what it shows of the calendars has changed.
    fn follow_calendar(&self) {
        let shown = self.ivars().calendar.borrow().clone();
        if let (Some(shown), Some(runtime)) = (shown, self.ivars().runtime.upgrade())
            && runtime.calendar_status() != shown
        {
            self.show_page();
        }
    }

    fn build_window(&self) {
        let window = window::build(ProtocolObject::from_ref(self), self.mtm());
        self.fill_window(&window);
        window::remember_frame(&window);
        let _ = self.ivars().views.window.set(window);
    }

    /// Builds the title and the content of the window in the current language.
    fn fill_window(&self, window: &NSWindow) {
        let mtm = self.mtm();
        window.setTitle(&NSString::from_str(
            self.language().text(Key::SettingsTitle),
        ));
        let target: &AnyObject = self;
        let mode_switch = ModeSwitch::install(window, target, self.language(), mtm);
        let sidebar = self.build_sidebar();
        let page = PageHost::new(self.unfolded(), mtm);
        let content = window::content(sidebar.view(), page.view(), mtm);
        let views = &self.ivars().views;
        views
            .previous_sidebar
            .replace(views.sidebar.replace(Some(sidebar)));
        views.page.replace(Some(page));
        views.mode_switch.replace(Some(mode_switch));
        views
            .previous_content
            .replace(window.contentViewController());
        // A window takes the size of a new content controller.
        let frame = window.frame();
        window.setContentViewController(Some(&content));
        window.setFrame_display(frame, true);
    }
}

/// Where the user was in Settings, to open it there again.
#[derive(Debug, Clone, Copy)]
pub struct Place {
    selection: Selection,
    page: Option<Stop>,
}

pub struct Settings {
    controller: Retained<Controller>,
}

impl Settings {
    /// Opens at the first break without a `place`.
    pub fn new(
        runtime: Weak<Runtime>,
        language: Language,
        place: Option<Place>,
        mtm: MainThreadMarker,
    ) -> Self {
        let this = Controller::alloc(mtm).set_ivars(Ivars {
            runtime,
            language: Cell::new(language),
            selection: Cell::new(Selection::General),
            bindings: RefCell::default(),
            typing: Typing::default(),
            log_asked: Cell::new(false),
            calendar: RefCell::default(),
            views: Views::default(),
        });
        // SAFETY: `init` of `NSObject` takes no arguments and returns `Self`.
        let controller: Retained<Controller> = unsafe { msg_send![super(this), init] };
        if let Some(place) = place {
            controller.ivars().selection.set(place.selection);
        } else if let Some(config) = controller.config()
            && let Some(first) = sidebar::rows(&config, language)
                .iter()
                .find_map(|row| row.selection)
        {
            controller.ivars().selection.set(first);
        }
        controller.build_window();
        if let Some(stop) = place.and_then(|place| place.page)
            && let Some(page) = controller.ivars().views.page.borrow().as_ref()
        {
            page.resume(stop);
        }
        Self { controller }
    }

    /// Lets go of the window, which takes more memory than the rest of the
    /// app.
    pub fn release(&self) -> Place {
        let controller = &self.controller;
        controller.stop_filling();
        if let Some(window) = controller.ivars().views.window.get() {
            // The next window takes the name while this one may still be there.
            window.setFrameAutosaveName(ns_string!(""));
        }
        Place {
            selection: controller.ivars().selection.get(),
            page: controller
                .ivars()
                .views
                .page
                .borrow()
                .as_ref()
                .map(PageHost::stop),
        }
    }

    pub fn is_visible(&self) -> bool {
        let window = self.controller.ivars().views.window.get();
        window.is_some_and(|window| window.isVisible())
    }

    /// Rebuilds the open window in another language.
    pub fn relocalize(&self, language: Language) {
        let controller = &self.controller;
        controller.ivars().language.set(language);
        if let Some(window) = controller.ivars().views.window.get() {
            controller.fill_window(window);
            controller.reload();
        }
    }

    pub fn show(&self) {
        let controller = &self.controller;
        let Some(window) = controller.ivars().views.window.get() else {
            return;
        };
        if !window.isVisible() {
            controller.reload();
        }
        app_window::bring_to_front(window, controller.mtm());
    }

    /// Shows a configuration that was changed outside this window.
    pub fn reload(&self) {
        self.controller.reload();
    }

    /// Builds the page again after a theme came or went.
    pub fn themes_changed(&self) {
        self.controller.show_page();
    }

    pub fn log_read(&self, log: ReadLog) {
        self.controller.ivars().log_asked.set(false);
        let page = self.controller.ivars().views.log.borrow().clone();
        if let Some(page) = page {
            page.show(log);
        }
    }

    pub fn show_loaded(&self) {
        if let Some(preview) = self.controller.ivars().views.preview.borrow_mut().as_mut() {
            preview.show_loaded();
        }
    }

    pub fn calendar_changed(&self) {
        self.controller.follow_calendar();
    }

    /// Brings the failure lines of the actions and rules up to date.
    pub fn show_failures(&self) {
        let ivars = self.controller.ivars();
        let Some(runtime) = ivars.runtime.upgrade() else {
            return;
        };
        for (source, line) in ivars.views.failures.borrow().iter() {
            let failure = match *source {
                FailureSource::Action(action) => runtime.action_failure(action),
                FailureSource::Rule(id) => runtime.rule_failure(id),
            };
            let message = failure.map(|failure| failure.message(ivars.language.get()));
            line.show(message);
        }
    }

    /// Applies what is still being typed. Call before the app quits.
    pub fn flush(&self) {
        self.controller.flush();
    }

    /// Brings the sidebar and the Enabled switch up to date, without touching
    /// a field the user may be typing in.
    pub fn config_saved(&self) {
        let controller = &self.controller;
        controller.fill_sidebar();
        let Selection::Break(id) = controller.ivars().selection.get() else {
            return;
        };
        let enabled = controller
            .config()
            .and_then(|config| config.break_by_id(id).map(|entry| entry.enabled));
        if let (Some(switch), Some(enabled)) =
            (controller.ivars().views.enabled.borrow().as_ref(), enabled)
        {
            set_switch(switch, enabled);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::{ClassType, sel};

    #[test]
    fn the_controller_class_matches_what_its_protocols_declare() {
        // Registering a class checks every method against its protocol.
        let _ = Controller::class();
    }

    #[test]
    fn the_controller_answers_every_action_of_the_break_menus() {
        for (title, action) in sidebar_view::break_actions() {
            assert!(Controller::class().responds_to(action), "{title:?}");
        }
    }

    #[test]
    fn a_new_break_needs_no_selected_break() {
        assert!(needs_a_break(sel!(duplicateBreak:)));
        assert!(!needs_a_break(sel!(addBreak:)));
    }

    #[test]
    fn a_shortcut_leaves_the_breaks_alone_unless_settings_has_the_keyboard() {
        let reaches = |own, key_window| MenuOrigin { own, key_window }.reaches_the_list();

        assert!(!reaches(false, false));
        assert!(reaches(false, true));
        assert!(reaches(true, false));
    }

    #[test]
    fn a_value_out_of_range_is_not_applied() {
        let before = Config::default();
        let mut after = before.clone();
        after.breaks[0].controls.postpone_minutes = 0;

        assert_eq!(outcome(&before, after.clone(), true, false), (None, false));
        assert_eq!(outcome(&before, after, false, false), (None, true));
    }

    #[test]
    fn only_a_change_is_applied() {
        let before = Config::default();
        let mut after = before.clone();
        after.breaks[0].controls.postpone_minutes = 9;

        assert_eq!(
            outcome(&before, after.clone(), true, false),
            (Some(after), false)
        );
        assert_eq!(outcome(&before, before.clone(), false, true), (None, true));
    }
}
