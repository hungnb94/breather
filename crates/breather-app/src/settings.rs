mod actions;
mod activity;
mod activity_list;
mod appearance;
mod calendar_filter;
mod chart;
mod controls;
mod file_picker;
mod form;
mod general;
mod hours;
mod natural_break;
mod recorder;
mod rules;
mod schedule;
mod sidebar;
mod start_mode;
mod theme_choice;
mod themes;

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};

use breather_core::config::{BreakConfig, BreakId, Config};
use breather_core::i18n::{Key, Language};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSBackingStoreType, NSBorderType, NSButton, NSColor, NSControl,
    NSControlTextEditingDelegate, NSDownArrowFunctionKey, NSDragOperation, NSDraggingInfo,
    NSEventModifierFlags, NSLayoutConstraint, NSPasteboardItem, NSPasteboardWriting, NSScrollView,
    NSStackView, NSTableCellView, NSTableColumn, NSTableView, NSTableViewDataSource,
    NSTableViewDelegate, NSTableViewDropOperation, NSTextField, NSTextFieldDelegate,
    NSUpArrowFunctionKey, NSView, NSWindow, NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{
    NSArray, NSIndexSet, NSNotification, NSPoint, NSRect, NSSize, NSString, ns_string,
};

use crate::notice::Notice;
use crate::runtime::{ReadLog, Runtime};
use crate::system::calendar;
use activity::ActivityViews;
use form::{Binding, FailureLine, FailureSource, Form, Page, Typing, set_checked};
use recorder::Recorder;
use sidebar::{Row, Selection};

const WINDOW: NSSize = NSSize::new(860.0, 620.0);
const SIDEBAR_WIDTH: f64 = 210.0;
const BUTTON_BAR: f64 = 76.0;
/// Carries the id of a dragged break.
const DRAGGED_BREAK: &str = "io.github.hungnb94.breather.break";

define_class!(
    // SAFETY: `NSView` may be subclassed and `FlippedView` does not implement
    // `Drop`.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    struct FlippedView;

    impl FlippedView {
        // Keeps a short page at the top of its scroll view.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

type EnabledCheckbox = Retained<NSButton>;

#[derive(Default)]
struct Views {
    window: OnceCell<Retained<NSWindow>>,
    table: RefCell<Option<Retained<NSTableView>>>,
    detail: RefCell<Option<Retained<NSScrollView>>>,
    /// The buttons that need a selected break.
    break_buttons: RefCell<Vec<Retained<NSButton>>>,
    /// The Enabled checkbox of the page, which the engine can switch off.
    enabled: RefCell<Option<EnabledCheckbox>>,
    failures: RefCell<Vec<(FailureSource, FailureLine)>>,
    /// What of the Activity page shows the log, while it is shown.
    log: RefCell<Option<ActivityViews>>,
    /// Whose page is shown.
    shown: Cell<Option<Selection>>,
    /// Kept while the control whose action replaced it still runs.
    previous_page: RefCell<Option<Retained<NSView>>>,
    /// The same for the whole content, replaced when the language changes.
    previous_content: RefCell<Option<Retained<NSView>>>,
}

struct Ivars {
    runtime: Weak<Runtime>,
    language: Cell<Language>,
    selection: Cell<Selection>,
    rows: RefCell<Vec<Row>>,
    bindings: RefCell<Vec<Rc<Binding>>>,
    typing: Typing,
    /// What the page shows of the calendars, if it does.
    calendar: RefCell<Option<calendar::Status>>,
    /// Set while the table is filled, which is not a choice of the user.
    filling: Cell<bool>,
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
    unsafe impl NSWindowDelegate for Controller {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            self.flush();
            self.stop_recording();
        }

        // The user may come back from granting access in System Settings.
        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _notification: &NSNotification) {
            self.follow_calendar();
            self.read_shown_log();
        }

        #[unsafe(method(windowDidResignKey:))]
        fn window_did_resign_key(&self, _notification: &NSNotification) {
            self.stop_recording();
        }
    }

    // SAFETY: the signature matches the protocol's.
    unsafe impl NSTableViewDataSource for Controller {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _table: &NSTableView) -> isize {
            self.ivars().rows.borrow().len().cast_signed()
        }

        #[unsafe(method(tableView:validateDrop:proposedRow:proposedDropOperation:))]
        fn validate_drop(
            &self,
            table: &NSTableView,
            _info: &ProtocolObject<dyn NSDraggingInfo>,
            row: isize,
            _operation: NSTableViewDropOperation,
        ) -> NSDragOperation {
            // Between two breaks, and never below the pages under them.
            let rows = self.ivars().rows.borrow().len();
            let breaks = rows.saturating_sub(sidebar::FIXED_ROWS);
            let row = row.clamp(0, breaks.cast_signed());
            table.setDropRow_dropOperation(row, NSTableViewDropOperation::Above);
            NSDragOperation::Move
        }

        #[unsafe(method(tableView:acceptDrop:row:dropOperation:))]
        fn accept_drop(
            &self,
            _table: &NSTableView,
            info: &ProtocolObject<dyn NSDraggingInfo>,
            row: isize,
            _operation: NSTableViewDropOperation,
        ) -> bool {
            self.drop_break(info, row)
        }
    }

    // SAFETY: the signatures match the protocol's.
    unsafe impl NSTableViewDelegate for Controller {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(
            &self,
            _table: &NSTableView,
            _column: Option<&NSTableColumn>,
            row: isize,
        ) -> Option<Retained<NSView>> {
            self.row_label(row)
        }

        #[unsafe(method_id(tableView:pasteboardWriterForRow:))]
        fn writer_for_row(
            &self,
            _table: &NSTableView,
            row: isize,
        ) -> Option<Retained<ProtocolObject<dyn NSPasteboardWriting>>> {
            self.dragged_row(row)
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _notification: &NSNotification) {
            if !self.ivars().filling.get() {
                self.follow_table();
            }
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
            self.change_list(|config| Some(Selection::Break(config.add_break(name))));
        }

        #[unsafe(method(duplicateBreak:))]
        fn duplicate_break(&self, _sender: Option<&AnyObject>) {
            let language = self.language();
            let Selection::Break(id) = self.ivars().selection.get() else {
                return;
            };
            self.change_list(|config| {
                let name = &config.break_by_id(id)?.name;
                let name = language.format(Key::BreakCopyName, &[("name", name)]);
                config.duplicate_break(id, name).map(Selection::Break)
            });
        }

        #[unsafe(method(moveBreakUp:))]
        fn move_break_up(&self, _sender: Option<&AnyObject>) {
            self.move_selected(|index| index.checked_sub(1));
        }

        #[unsafe(method(moveBreakDown:))]
        fn move_break_down(&self, _sender: Option<&AnyObject>) {
            self.move_selected(|index| Some(index + 1));
        }

        #[unsafe(method(deleteBreak:))]
        fn delete_break(&self, _sender: Option<&AnyObject>) {
            let Selection::Break(id) = self.ivars().selection.get() else {
                return;
            };
            if self.confirm_delete(id) {
                self.change_list(|config| {
                    let index = config.breaks.iter().position(|b| b.id == id)?;
                    config.remove_break(id);
                    Some(sidebar::after_removal(config, index))
                });
            }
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

fn control_of(notification: &NSNotification) -> Option<Retained<NSControl>> {
    notification.object()?.downcast::<NSControl>().ok()
}

impl Controller {
    fn language(&self) -> Language {
        self.ivars().language.get()
    }

    /// Only breaks can be dragged, not the pages under them.
    fn dragged_row(&self, row: isize) -> Option<Retained<ProtocolObject<dyn NSPasteboardWriting>>> {
        let rows = self.ivars().rows.borrow();
        let Selection::Break(id) = rows.get(usize::try_from(row).ok()?)?.selection else {
            return None;
        };
        let item = NSPasteboardItem::new();
        item.setString_forType(
            &NSString::from_str(&id.0.to_string()),
            ns_string!(DRAGGED_BREAK),
        );
        Some(ProtocolObject::from_retained(item))
    }

    fn drop_break(&self, info: &ProtocolObject<dyn NSDraggingInfo>, row: isize) -> bool {
        let dragged = info
            .draggingPasteboard()
            .stringForType(ns_string!(DRAGGED_BREAK))
            .and_then(|text| text.to_string().parse().ok());
        let (Some(id), Ok(row)) = (dragged.map(BreakId), usize::try_from(row)) else {
            return false;
        };
        self.change_list(|config| {
            let from = config.breaks.iter().position(|b| b.id == id)?;
            let to = sidebar::drop_index(from, row, config.breaks.len());
            config.move_break(id, to);
            Some(Selection::Break(id))
        });
        true
    }

    fn move_selected(&self, target: impl FnOnce(usize) -> Option<usize>) {
        let Selection::Break(id) = self.ivars().selection.get() else {
            return;
        };
        self.change_list(|config| {
            let from = config.breaks.iter().position(|b| b.id == id)?;
            config.move_break(id, target(from)?);
            Some(Selection::Break(id))
        });
    }

    fn row_label(&self, row: isize) -> Option<Retained<NSView>> {
        let rows = self.ivars().rows.borrow();
        let row = rows.get(usize::try_from(row).ok()?)?;
        let label = NSTextField::labelWithString(&NSString::from_str(&row.title), self.mtm());
        if row.dimmed {
            label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        }
        Some(centered(&label, self.mtm()))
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
        } else if applied && binding.is_text() {
            self.show_dragged(binding, &runtime.config());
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

    fn fill_sidebar(&self) {
        let Some(config) = self.config() else {
            return;
        };
        let ivars = self.ivars();
        let rows = sidebar::rows(&config, self.language());
        let mut selected = rows
            .iter()
            .position(|row| row.selection == ivars.selection.get());
        if selected.is_none() {
            ivars.selection.set(rows[0].selection);
            selected = Some(0);
        }
        ivars.rows.replace(rows);
        let Some(table) = ivars.views.table.borrow().clone() else {
            return;
        };
        ivars.filling.set(true);
        table.reloadData();
        if let Some(selected) = selected {
            table.selectRowIndexes_byExtendingSelection(
                &NSIndexSet::indexSetWithIndex(selected),
                false,
            );
        }
        ivars.filling.set(false);
        self.enable_list_buttons();
    }

    fn follow_table(&self) {
        let ivars = self.ivars();
        let Some(table) = ivars.views.table.borrow().clone() else {
            return;
        };
        let chosen = usize::try_from(table.selectedRow())
            .ok()
            .and_then(|row| ivars.rows.borrow().get(row).map(|row| row.selection));
        if let Some(selection) = chosen {
            ivars.selection.set(selection);
            self.enable_list_buttons();
            self.show_page();
        }
    }

    fn enable_list_buttons(&self) {
        let is_break = matches!(self.ivars().selection.get(), Selection::Break(_));
        let views = &self.ivars().views;
        for button in views.break_buttons.borrow().iter() {
            button.setEnabled(is_break);
        }
    }

    fn show_page(&self) {
        self.flush();
        let Some(config) = self.config() else {
            return;
        };
        let target: &AnyObject = self;
        let mut form = Form::new(
            target,
            ProtocolObject::from_ref(self),
            self.language(),
            self.mtm(),
        );
        let selection = self.ivars().selection.get();
        let mut log = None;
        let enabled = match selection {
            Selection::Break(id) => config
                .break_by_id(id)
                .map(|entry| break_page(&mut form, &config, entry, &self.ivars().runtime)),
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
                general::section(&mut form, &config);
                recorder::section(&mut form, &self.ivars().runtime);
                None
            }
        };
        let Page {
            view,
            bindings,
            failures,
            calendar,
        } = form.finish();
        self.ivars().calendar.replace(calendar);
        self.ivars().bindings.replace(bindings);
        let views = &self.ivars().views;
        views.enabled.replace(enabled);
        views.failures.replace(failures);
        let same = views.shown.replace(Some(selection)) == Some(selection);
        self.install_page(&view, same);
        views.log.replace(log);
        self.read_shown_log();
    }

    /// Asks for the log anew if the page shows it.
    fn read_shown_log(&self) {
        if self.ivars().views.log.borrow().is_some()
            && let Some(runtime) = self.ivars().runtime.upgrade()
        {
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

    /// With `keep_position` the new page is scrolled like the old one, as it
    /// shows the same thing.
    fn install_page(&self, page: &NSStackView, keep_position: bool) {
        let views = &self.ivars().views;
        let Some(scroll) = views.detail.borrow().clone() else {
            return;
        };
        // SAFETY: `initWithFrame:` is the initialiser of `NSView`.
        let document: Retained<FlippedView> = unsafe {
            msg_send![
                FlippedView::alloc(self.mtm()),
                initWithFrame: NSRect::ZERO,
            ]
        };
        document.addSubview(page);
        document.setTranslatesAutoresizingMaskIntoConstraints(false);
        page.setTranslatesAutoresizingMaskIntoConstraints(false);
        let position = scroll.contentView().bounds().origin;
        views.previous_page.replace(scroll.documentView());
        scroll.setDocumentView(Some(&document));
        let clip = scroll.contentView();
        let pins: [Retained<NSLayoutConstraint>; 6] = [
            document
                .leadingAnchor()
                .constraintEqualToAnchor(&clip.leadingAnchor()),
            document
                .topAnchor()
                .constraintEqualToAnchor(&clip.topAnchor()),
            document
                .widthAnchor()
                .constraintEqualToAnchor(&clip.widthAnchor()),
            page.leadingAnchor()
                .constraintEqualToAnchor_constant(&document.leadingAnchor(), 8.0),
            page.topAnchor()
                .constraintEqualToAnchor_constant(&document.topAnchor(), 12.0),
            document
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&page.bottomAnchor(), 12.0),
        ];
        for pin in pins {
            pin.setActive(true);
        }
        if keep_position {
            scroll.layoutSubtreeIfNeeded();
            document.scrollPoint(position);
        }
    }

    fn build_window(&self) {
        let mtm = self.mtm();
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable;
        // SAFETY: a plain window with a valid style and backing store.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::ZERO, WINDOW),
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: the controller owns the window, so closing must not release it.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setAutorecalculatesKeyViewLoop(true);
        window.setDelegate(Some(ProtocolObject::from_ref(self)));
        window.center();
        self.fill_window(&window);
        let _ = self.ivars().views.window.set(window);
    }

    /// Builds the title and the content of the window in the current language.
    fn fill_window(&self, window: &NSWindow) {
        let mtm = self.mtm();
        window.setTitle(&NSString::from_str(
            self.language().text(Key::SettingsTitle),
        ));
        let content = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, WINDOW));
        self.build_sidebar(&content);
        let detail = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            frame(
                SIDEBAR_WIDTH + 24.0,
                12.0,
                WINDOW.width - SIDEBAR_WIDTH - 36.0,
                WINDOW.height - 24.0,
            ),
        );
        detail.setHasVerticalScroller(true);
        detail.setDrawsBackground(false);
        content.addSubview(&detail);
        let views = &self.ivars().views;
        views.detail.replace(Some(detail));
        views.previous_content.replace(window.contentView());
        views.shown.set(None);
        window.setContentView(Some(&content));
    }

    fn build_sidebar(&self, content: &NSView) {
        let list = frame(
            12.0,
            BUTTON_BAR,
            SIDEBAR_WIDTH,
            WINDOW.height - BUTTON_BAR - 12.0,
        );
        let table = self.build_table(content, list);

        let add = self.list_button(Key::AddBreak, sel!(addBreak:));
        let duplicate = self.list_button(Key::Duplicate, sel!(duplicateBreak:));
        let delete = self.list_button(Key::Delete, sel!(deleteBreak:));
        self.button_row(content, 12.0, &[&add, &duplicate, &delete]);

        let up = self.list_button(Key::MoveUp, sel!(moveBreakUp:));
        let down = self.list_button(Key::MoveDown, sel!(moveBreakDown:));
        self.button_row(content, 44.0, &[&up, &down]);
        // Command-Option with the arrows moves the selected break.
        for (button, arrow) in [(&up, NSUpArrowFunctionKey), (&down, NSDownArrowFunctionKey)] {
            let key = char::from_u32(arrow).map(String::from).unwrap_or_default();
            button.setKeyEquivalent(&NSString::from_str(&key));
            button.setKeyEquivalentModifierMask(
                NSEventModifierFlags::Command | NSEventModifierFlags::Option,
            );
        }
        let views = &self.ivars().views;
        views.table.replace(Some(table));
        views
            .break_buttons
            .replace(vec![duplicate, delete, up, down]);
    }

    /// The list of breaks, which takes drags to reorder them.
    fn build_table(&self, content: &NSView, place: NSRect) -> Retained<NSTableView> {
        let mtm = self.mtm();
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), place);
        scroll.setHasVerticalScroller(true);
        scroll.setBorderType(NSBorderType::BezelBorder);
        let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), place);
        let column =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("name"));
        column.setWidth(SIDEBAR_WIDTH - 24.0);
        table.addTableColumn(&column);
        table.setHeaderView(None);
        table.setAllowsEmptySelection(false);
        table.setAccessibilityLabel(Some(&NSString::from_str(
            self.language().text(Key::BreakList),
        )));
        // SAFETY: the controller owns the window and with it the table.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        scroll.setDocumentView(Some(&table));
        content.addSubview(&scroll);

        table.registerForDraggedTypes(&NSArray::from_slice(&[ns_string!(DRAGGED_BREAK)]));
        table.setDraggingSourceOperationMask_forLocal(NSDragOperation::Move, true);
        table
    }

    /// Buttons side by side under the list. A stack gives each the width of
    /// its title in every language.
    fn button_row(&self, content: &NSView, y: f64, buttons: &[&NSButton]) {
        let row = NSStackView::new(self.mtm());
        row.setSpacing(4.0);
        row.setFrame(frame(12.0, y, SIDEBAR_WIDTH, 28.0));
        for button in buttons {
            row.addArrangedSubview(button);
        }
        content.addSubview(&row);
    }

    fn list_button(&self, title: Key, action: Sel) -> Retained<NSButton> {
        let target: &AnyObject = self;
        // SAFETY: the action takes the sender, and the controller owns the
        // window and with it the button.
        unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(self.language().text(title)),
                Some(target),
                Some(action),
                self.mtm(),
            )
        }
    }
}

/// The table gives a row's view its whole height, where a label alone would
/// sit at the top. A cell view also turns the text light on a selected row.
fn centered(label: &NSTextField, mtm: MainThreadMarker) -> Retained<NSView> {
    let row = NSTableCellView::new(mtm);
    // SAFETY: the label is a subview of the cell, which keeps it alive.
    unsafe { row.setTextField(Some(label)) };
    label.setTranslatesAutoresizingMaskIntoConstraints(false);
    row.addSubview(label);
    for pin in [
        label
            .leadingAnchor()
            .constraintEqualToAnchor(&row.leadingAnchor()),
        label
            .trailingAnchor()
            .constraintEqualToAnchor(&row.trailingAnchor()),
        label
            .centerYAnchor()
            .constraintEqualToAnchor(&row.centerYAnchor()),
    ] {
        pin.setActive(true);
    }
    Retained::into_super(row)
}

fn frame(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

fn break_page(
    form: &mut Form<'_>,
    config: &Config,
    entry: &BreakConfig,
    runtime: &Weak<Runtime>,
) -> EnabledCheckbox {
    let id = entry.id;
    let name = form.text_of(Key::Name);
    let field = form.field(
        name,
        240.0,
        move |config| config.break_by_id(id).map(|entry| entry.name.clone()),
        config,
        move |text, config| {
            config.rename_break(id, text);
        },
    );
    form.row(name, &[&field]);
    let enabled = form.checkbox(
        form.text_of(Key::Enabled),
        entry.enabled,
        move |on, config| {
            config.set_break_enabled(id, on);
        },
    );
    schedule::section(form, config, entry, runtime);
    hours::section(form, entry);
    start_mode::section(form, config, entry);
    appearance::section(form, config, entry);
    theme_choice::section(form, entry, runtime);
    controls::section(form, config, entry);
    natural_break::section(form, config, entry);
    actions::section(form, config, entry, runtime);
    enabled
}

pub struct Settings {
    controller: Retained<Controller>,
}

impl Settings {
    pub fn new(runtime: Weak<Runtime>, language: Language, mtm: MainThreadMarker) -> Self {
        let this = Controller::alloc(mtm).set_ivars(Ivars {
            runtime,
            language: Cell::new(language),
            selection: Cell::new(Selection::General),
            rows: RefCell::default(),
            bindings: RefCell::default(),
            typing: Typing::default(),
            calendar: RefCell::default(),
            filling: Cell::new(false),
            views: Views::default(),
        });
        // SAFETY: `init` of `NSObject` takes no arguments and returns `Self`.
        let controller: Retained<Controller> = unsafe { msg_send![super(this), init] };
        if let Some(config) = controller.config()
            && let Some(first) = sidebar::rows(&config, language).first()
        {
            controller.ivars().selection.set(first.selection);
        }
        controller.build_window();
        controller.reload();
        Self { controller }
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
        NSApplication::sharedApplication(controller.mtm()).activate();
        window.makeKeyAndOrderFront(None);
    }

    /// Builds the page again after a theme came or went.
    pub fn themes_changed(&self) {
        self.controller.show_page();
    }

    pub fn log_read(&self, log: ReadLog) {
        let page = self.controller.ivars().views.log.borrow().clone();
        if let Some(page) = page {
            page.show(log);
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

    /// Brings the sidebar and the Enabled checkbox up to date, without touching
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
        if let (Some(checkbox), Some(enabled)) =
            (controller.ivars().views.enabled.borrow().as_ref(), enabled)
        {
            set_checked(checkbox, enabled);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
