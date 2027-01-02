//! The list of breaks and pages beside the page of Settings, which takes drags
//! to reorder the breaks, its context menu and the buttons under it.

use std::cell::{Cell, OnceCell, RefCell};

use breather_core::config::BreakId;
use breather_core::i18n::{Key, Language};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBorderType, NSButton, NSColor, NSControlTextEditingDelegate,
    NSDeleteCharacter, NSDeleteFunctionKey, NSDragOperation, NSDraggingInfo, NSEvent, NSFont,
    NSImage, NSImageView, NSLineBreakMode, NSMenu, NSMenuDelegate, NSMenuItem, NSPasteboardItem,
    NSPasteboardWriting, NSPopUpButton, NSScrollView, NSStackView, NSTableCellView, NSTableColumn,
    NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSTableViewDropOperation, NSTextField,
    NSView,
};
use objc2_foundation::{
    NSArray, NSIndexSet, NSNotification, NSPoint, NSRect, NSSize, NSString, ns_string,
};

use super::sidebar::{self, Row, Selection};

pub const SIDEBAR_WIDTH: f64 = 220.0;
const SIDE_MARGIN: f64 = 8.0;
const END_MARGIN: f64 = 12.0;
const LIST_WIDTH: f64 = SIDEBAR_WIDTH - 2.0 * SIDE_MARGIN;
const LINE_HEIGHT: f64 = 24.0;
const TWO_LINE_HEIGHT: f64 = 36.0;
const SYMBOL_WIDTH: f64 = 20.0;
const CELL_SPACING: f64 = 4.0;
const BUTTON_SPACING: f64 = 4.0;
/// Carries the id of a dragged break.
const DRAGGED_BREAK: &str = "io.github.hungnb94.breather.break";

/// Whether a key typed into the list deletes the selected break.
fn deletes_break(typed: &str) -> bool {
    let mut typed = typed.chars().map(u32::from);
    let (Some(key), None) = (typed.next(), typed.next()) else {
        return false;
    };
    key == NSDeleteCharacter || key == NSDeleteFunctionKey
}

define_class!(
    // SAFETY: `NSTableView` may be subclassed and `BreakTable` does not
    // implement `Drop`.
    #[unsafe(super(NSTableView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Box<dyn Fn()>]
    struct BreakTable;

    impl BreakTable {
        // Only the focused list gets the key, not a field being typed in.
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let typed = event.charactersIgnoringModifiers();
            if typed.is_some_and(|typed| deletes_break(&typed.to_string())) {
                (self.ivars())();
            } else {
                // SAFETY: the signature matches that of `NSResponder`.
                unsafe { msg_send![super(self), keyDown: event] }
            }
        }
    }
);

impl BreakTable {
    fn new(frame: NSRect, on_delete: Box<dyn Fn()>, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(on_delete);
        // SAFETY: `initWithFrame:` is the initialiser of `NSTableView`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

/// What can be done with the selected break, offered by the "more" button and
/// by the context menu of a break.
pub fn break_actions() -> [(Key, Sel); 4] {
    [
        (Key::Duplicate, sel!(duplicateBreak:)),
        (Key::MoveUp, sel!(moveBreakUp:)),
        (Key::MoveDown, sel!(moveBreakDown:)),
        (Key::Delete, sel!(deleteBreak:)),
    ]
}

/// What the user did with the list.
#[derive(Debug, Clone, Copy)]
pub enum ListEvent {
    Chosen(Selection),
    /// A break was dragged above the row with this number.
    Dropped(BreakId, usize),
    /// The delete key was pressed in the list.
    DeleteAsked,
}

pub struct Ivars {
    language: Language,
    on_event: Box<dyn Fn(ListEvent)>,
    rows: RefCell<Vec<Row>>,
    /// Set while the table is filled, which is not a choice of the user.
    filling: Cell<bool>,
    view: Retained<NSView>,
    table: OnceCell<Retained<NSTableView>>,
    /// The button that needs a selected break.
    more_button: OnceCell<Retained<NSPopUpButton>>,
    context_items: OnceCell<Vec<Retained<NSMenuItem>>>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `SidebarView` does
    // not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct SidebarView;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for SidebarView {}

    // SAFETY: the signature matches the protocol's.
    unsafe impl NSTableViewDataSource for SidebarView {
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
            let rows = self.ivars().rows.borrow();
            let breaks = rows
                .iter()
                .filter(|row| matches!(row.selection, Some(Selection::Break(_))))
                .count();
            let row = sidebar::drop_row(usize::try_from(row).unwrap_or(0), breaks);
            table.setDropRow_dropOperation(row.cast_signed(), NSTableViewDropOperation::Above);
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

        #[unsafe(method_id(tableView:pasteboardWriterForRow:))]
        fn writer_for_row(
            &self,
            _table: &NSTableView,
            row: isize,
        ) -> Option<Retained<ProtocolObject<dyn NSPasteboardWriting>>> {
            self.dragged_row(row)
        }
    }

    // SAFETY: the signature matches the protocol's.
    unsafe impl NSMenuDelegate for SidebarView {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, _menu: &NSMenu) {
            self.follow_right_click();
        }
    }

    // SAFETY: every method is optional.
    unsafe impl NSControlTextEditingDelegate for SidebarView {}

    // SAFETY: the signatures match the protocol's.
    unsafe impl NSTableViewDelegate for SidebarView {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(
            &self,
            _table: &NSTableView,
            _column: Option<&NSTableColumn>,
            row: isize,
        ) -> Option<Retained<NSView>> {
            self.row_cell(row)
        }

        #[unsafe(method(tableView:heightOfRow:))]
        fn height_of_row(&self, _table: &NSTableView, row: isize) -> f64 {
            let two_lines = usize::try_from(row).ok().is_some_and(|row| {
                let rows = self.ivars().rows.borrow();
                rows.get(row).is_some_and(|row| row.detail.is_some())
            });
            if two_lines {
                TWO_LINE_HEIGHT
            } else {
                LINE_HEIGHT
            }
        }

        #[unsafe(method(tableView:isGroupRow:))]
        fn is_group_row(&self, _table: &NSTableView, row: isize) -> bool {
            self.selection_at(row).is_none()
        }

        #[unsafe(method(tableView:shouldSelectRow:))]
        fn should_select_row(&self, _table: &NSTableView, row: isize) -> bool {
            self.selection_at(row).is_some()
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _notification: &NSNotification) {
            if !self.ivars().filling.get() {
                self.follow_table();
            }
        }
    }
);

impl SidebarView {
    /// `target` takes the actions of the
    /// buttons and keeps the sidebar as long as they are shown.
    pub fn new(
        target: &AnyObject,
        language: Language,
        on_event: impl Fn(ListEvent) + 'static,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            language,
            on_event: Box::new(on_event),
            rows: RefCell::default(),
            filling: Cell::new(false),
            view: NSView::new(mtm),
            table: OnceCell::new(),
            more_button: OnceCell::new(),
            context_items: OnceCell::new(),
        });
        // SAFETY: `init` of `NSObject` takes no arguments and returns `Self`.
        let sidebar: Retained<Self> = unsafe { msg_send![super(this), init] };
        sidebar.build(target);
        sidebar
    }

    pub fn view(&self) -> &NSView {
        &self.ivars().view
    }

    /// Fills the list and selects the row of `selection`.
    pub fn show(&self, rows: Vec<Row>, selection: Selection) {
        let selected = rows.iter().position(|row| row.selection == Some(selection));
        let ivars = self.ivars();
        ivars.rows.replace(rows);
        let Some(table) = ivars.table.get() else {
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
        self.enable_more(selection);
    }

    fn follow_table(&self) {
        let ivars = self.ivars();
        let Some(table) = ivars.table.get() else {
            return;
        };
        if let Some(selection) = self.selection_at(table.selectedRow()) {
            self.enable_more(selection);
            (ivars.on_event)(ListEvent::Chosen(selection));
        }
    }

    /// `None` for the title of a group and for a row that is not there.
    fn selection_at(&self, row: isize) -> Option<Selection> {
        let rows = self.ivars().rows.borrow();
        rows.get(usize::try_from(row).ok()?)?.selection
    }

    fn enable_more(&self, selection: Selection) {
        if let Some(button) = self.ivars().more_button.get() {
            button.setEnabled(matches!(selection, Selection::Break(_)));
        }
    }

    /// Selects the break that was right-clicked, so the context menu acts on
    /// it. Anywhere else the menu has nothing to show.
    fn follow_right_click(&self) {
        let ivars = self.ivars();
        let Some(table) = ivars.table.get() else {
            return;
        };
        let row = table.clickedRow();
        let on_break = matches!(self.selection_at(row), Some(Selection::Break(_)));
        for item in ivars.context_items.get().into_iter().flatten() {
            item.setHidden(!on_break);
        }
        if let (true, Ok(row)) = (on_break, usize::try_from(row)) {
            table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
        }
    }

    /// Only breaks can be dragged, not the pages under them.
    fn dragged_row(&self, row: isize) -> Option<Retained<ProtocolObject<dyn NSPasteboardWriting>>> {
        let Selection::Break(id) = self.selection_at(row)? else {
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
        (self.ivars().on_event)(ListEvent::Dropped(id, row));
        true
    }

    fn row_cell(&self, row: isize) -> Option<Retained<NSView>> {
        let rows = self.ivars().rows.borrow();
        let row = rows.get(usize::try_from(row).ok()?)?;
        Some(cell(row, self.mtm()))
    }

    fn build(&self, target: &AnyObject) {
        let (list, table) = self.build_table();
        let add = self.add_button(target);
        let more = self.more_button(target);
        let buttons = self.button_row(&[&add, &more]);
        self.place(&list, &buttons);

        let menu = NSMenu::new(self.mtm());
        let items = self.break_items(target);
        for item in &items {
            menu.addItem(item);
        }
        menu.setDelegate(Some(ProtocolObject::from_ref(self)));
        // SAFETY: the table keeps the menu, and the controller keeps the
        // sidebar, its delegate, as long as the table.
        unsafe { table.setMenu(Some(&menu)) };
        // Each is set here only.
        let _ = self.ivars().table.set(table);
        let _ = self.ivars().more_button.set(more);
        let _ = self.ivars().context_items.set(items);
    }

    /// The table and the scroll view around it.
    fn build_table(&self) -> (Retained<NSScrollView>, Retained<NSTableView>) {
        let mtm = self.mtm();
        let place = NSRect::new(NSPoint::ZERO, NSSize::new(LIST_WIDTH, LIST_WIDTH));
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), place);
        scroll.setHasVerticalScroller(true);
        scroll.setBorderType(NSBorderType::BezelBorder);
        let sidebar = objc2::rc::Weak::from_retained(&self.retain());
        let on_delete = move || {
            if let Some(sidebar) = sidebar.load() {
                (sidebar.ivars().on_event)(ListEvent::DeleteAsked);
            }
        };
        let table = Retained::into_super(BreakTable::new(place, Box::new(on_delete), mtm));
        let column =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("name"));
        column.setWidth(LIST_WIDTH - 8.0);
        table.addTableColumn(&column);
        table.setHeaderView(None);
        table.setAllowsEmptySelection(false);
        table.setFloatsGroupRows(false);
        table.setAccessibilityLabel(Some(&NSString::from_str(
            self.ivars().language.text(Key::BreakList),
        )));
        // SAFETY: the controller keeps the sidebar as long as the table.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        scroll.setDocumentView(Some(&table));

        table.registerForDraggedTypes(&NSArray::from_slice(&[ns_string!(DRAGGED_BREAK)]));
        table.setDraggingSourceOperationMask_forLocal(NSDragOperation::Move, true);
        (scroll, table)
    }

    /// Buttons side by side. A stack gives each the width of its title in
    /// every language.
    fn button_row(&self, buttons: &[&NSButton]) -> Retained<NSStackView> {
        let row = NSStackView::new(self.mtm());
        row.setSpacing(BUTTON_SPACING);
        for button in buttons {
            row.addArrangedSubview(button);
        }
        row
    }

    /// The list above the row of buttons.
    fn place(&self, list: &NSView, buttons: &NSView) {
        let pane = &self.ivars().view;
        for view in [list, buttons] {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            pane.addSubview(view);
            view.leadingAnchor()
                .constraintEqualToAnchor_constant(&pane.leadingAnchor(), SIDE_MARGIN)
                .setActive(true);
        }
        for pin in [
            list.trailingAnchor()
                .constraintEqualToAnchor_constant(&pane.trailingAnchor(), -SIDE_MARGIN),
            list.topAnchor()
                .constraintEqualToAnchor_constant(&pane.topAnchor(), END_MARGIN),
            buttons
                .topAnchor()
                .constraintEqualToAnchor_constant(&list.bottomAnchor(), SIDE_MARGIN),
            pane.bottomAnchor()
                .constraintEqualToAnchor_constant(&buttons.bottomAnchor(), END_MARGIN),
        ] {
            pin.setActive(true);
        }
    }

    fn add_button(&self, target: &AnyObject) -> Retained<NSButton> {
        // SAFETY: the action takes the sender, and the controller owns the
        // window and with it the button.
        let button = unsafe {
            NSButton::buttonWithTitle_target_action(
                ns_string!("+"),
                Some(target),
                Some(sel!(addBreak:)),
                self.mtm(),
            )
        };
        let name = NSString::from_str(self.ivars().language.text(Key::AddBreak));
        button.setAccessibilityLabel(Some(&name));
        button.setToolTip(Some(&name));
        button
    }

    /// A pull-down menu, whose first entry is its title.
    fn more_button(&self, target: &AnyObject) -> Retained<NSPopUpButton> {
        let button = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(self.mtm()),
            NSRect::ZERO,
            true,
        );
        button.addItemWithTitle(ns_string!("\u{22ef}"));
        if let Some(menu) = button.menu() {
            for item in self.break_items(target) {
                menu.addItem(&item);
            }
        }
        let name = NSString::from_str(self.ivars().language.text(Key::MoreActions));
        button.setAccessibilityLabel(Some(&name));
        button.setToolTip(Some(&name));
        button
    }

    /// A menu item for each of `break_actions`.
    fn break_items(&self, target: &AnyObject) -> Vec<Retained<NSMenuItem>> {
        let language = self.ivars().language;
        break_actions()
            .into_iter()
            .map(|(title, action)| {
                // SAFETY: the action takes the sender.
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(self.mtm()),
                        &NSString::from_str(language.text(title)),
                        Some(action),
                        ns_string!(""),
                    )
                };
                // SAFETY: the controller owns the window and with it the menu.
                unsafe { item.setTarget(Some(target)) };
                item
            })
            .collect()
    }
}

/// A symbol and one or two lines. The table gives a row's view its whole
/// height, and a cell view turns its content light on a selected row.
fn cell(row: &Row, mtm: MainThreadMarker) -> Retained<NSView> {
    let cell = NSTableCellView::new(mtm);
    cell.setAccessibilityLabel(Some(&NSString::from_str(&spoken(row))));
    let title = line(&row.title, mtm);
    if row.selection.is_none() {
        title.setFont(Some(&NSFont::boldSystemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
    }
    if row.dimmed || row.selection.is_none() {
        title.setTextColor(Some(&NSColor::secondaryLabelColor()));
    }
    // SAFETY: the label becomes a subview of the cell, which keeps it alive.
    unsafe { cell.setTextField(Some(&title)) };
    cell.addSubview(&title);

    let symbol = row.symbol.and_then(|name| {
        NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)
    });
    let leading = match symbol {
        Some(image) => {
            add_symbol(&cell, &image, mtm);
            SYMBOL_WIDTH + CELL_SPACING
        }
        None => 0.0,
    };

    let detail = row.detail.as_deref().map(|text| {
        let detail = line(text, mtm);
        detail.setFont(Some(&NSFont::systemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
        detail.setTextColor(Some(&NSColor::secondaryLabelColor()));
        cell.addSubview(&detail);
        detail
    });
    for label in std::iter::once(&title).chain(&detail) {
        label
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&cell.leadingAnchor(), leading)
            .setActive(true);
        label
            .trailingAnchor()
            .constraintEqualToAnchor(&cell.trailingAnchor())
            .setActive(true);
    }
    match &detail {
        Some(detail) => {
            title
                .bottomAnchor()
                .constraintEqualToAnchor(&cell.centerYAnchor())
                .setActive(true);
            detail
                .topAnchor()
                .constraintEqualToAnchor(&cell.centerYAnchor())
                .setActive(true);
        }
        None => title
            .centerYAnchor()
            .constraintEqualToAnchor(&cell.centerYAnchor())
            .setActive(true),
    }
    Retained::into_super(cell)
}

/// What VoiceOver reads of a row.
fn spoken(row: &Row) -> String {
    match &row.detail {
        Some(detail) => format!("{}, {detail}", row.title),
        None => row.title.clone(),
    }
}

/// The symbol at the start of `cell`.
fn add_symbol(cell: &NSTableCellView, symbol: &NSImage, mtm: MainThreadMarker) {
    let image = NSImageView::imageViewWithImage(symbol, mtm);
    // SAFETY: the image view becomes a subview of the cell, which keeps it
    // alive.
    unsafe { cell.setImageView(Some(&image)) };
    image.setAccessibilityElement(false);
    image.setTranslatesAutoresizingMaskIntoConstraints(false);
    cell.addSubview(&image);
    for pin in [
        image
            .leadingAnchor()
            .constraintEqualToAnchor(&cell.leadingAnchor()),
        image
            .centerYAnchor()
            .constraintEqualToAnchor(&cell.centerYAnchor()),
        image.widthAnchor().constraintEqualToConstant(SYMBOL_WIDTH),
    ] {
        pin.setActive(true);
    }
}

/// A label that is cut short, with the whole of it in its tooltip.
fn line(text: &str, mtm: MainThreadMarker) -> Retained<NSTextField> {
    let text = NSString::from_str(text);
    let label = NSTextField::labelWithString(&text, mtm);
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    label.setToolTip(Some(&text));
    label.setTranslatesAutoresizingMaskIntoConstraints(false);
    label
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_read_with_its_second_line() {
        let row = |detail: Option<&str>| Row {
            selection: None,
            title: "Micro".to_owned(),
            detail: detail.map(str::to_owned),
            symbol: None,
            dimmed: false,
        };

        assert_eq!(spoken(&row(None)), "Micro");
        assert_eq!(spoken(&row(Some("15 s"))), "Micro, 15 s");
    }
    use objc2::ClassType;

    #[test]
    fn the_class_matches_what_the_table_declares() {
        // Registering a class checks every method against its protocol.
        let _ = SidebarView::class();
        let _ = BreakTable::class();
    }

    #[test]
    fn only_a_delete_key_deletes_a_break() {
        assert!(deletes_break("\u{7f}"));
        assert!(deletes_break("\u{f728}"));
        assert!(!deletes_break("d"));
        assert!(!deletes_break("\u{7f}\u{7f}"));
        assert!(!deletes_break(""));
    }
}
