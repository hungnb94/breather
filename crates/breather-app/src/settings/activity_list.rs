//! The log as a table, newest first, for all days or one.

use std::cell::{Cell, OnceCell, RefCell};
use std::time::Duration;

use breather_core::activity::{Record, on_day};
use breather_core::i18n::{Key, Language, clock};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBorderType, NSButton, NSControl, NSControlStateValueOn,
    NSControlTextEditingDelegate, NSDatePicker, NSDatePickerElementFlags, NSDatePickerStyle,
    NSLineBreakMode, NSScrollView, NSStackView, NSTableColumn, NSTableView, NSTableViewDataSource,
    NSTableViewDelegate, NSTextField, NSUserInterfaceItemIdentification, NSView,
};
use objc2_foundation::{NSDate, NSPoint, NSRect, NSSize, NSString, ns_string};

use super::form::{civil_from_seconds, column};

const LIST: NSSize = NSSize::new(480.0, 280.0);
/// The columns of the table and their widths.
const COLUMNS: [(Key, f64); 4] = [
    (Key::ColumnStarted, 130.0),
    (Key::ColumnBreak, 130.0),
    (Key::ColumnLength, 60.0),
    (Key::ColumnResult, 110.0),
];

/// The text of the cell of `record` in the column `index`.
fn cell_text(record: &Record, index: usize, language: Language) -> String {
    match index {
        0 => {
            let at = record.start;
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                at.year(),
                at.month(),
                at.day(),
                at.hour(),
                at.minute()
            )
        }
        1 => record.name.clone(),
        2 => clock(Duration::from_secs(record.secs.into())),
        _ => language.text(record.outcome.key()).to_owned(),
    }
}

pub struct Ivars {
    language: Language,
    records: RefCell<Vec<Record>>,
    /// The places in `records` of the rows of the table.
    shown: RefCell<Vec<usize>>,
    only_day: OnceCell<Retained<NSButton>>,
    day: OnceCell<Retained<NSDatePicker>>,
    table: OnceCell<Retained<NSTableView>>,
    /// Says why the table is empty.
    status: OnceCell<Retained<NSTextField>>,
    view: OnceCell<Retained<NSStackView>>,
    loading: Cell<bool>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `LogList` does
    // not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct LogList;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for LogList {}

    // SAFETY: the signature matches the protocol's.
    unsafe impl NSTableViewDataSource for LogList {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _table: &NSTableView) -> isize {
            self.ivars().shown.borrow().len().cast_signed()
        }
    }

    // SAFETY: every method is optional.
    unsafe impl NSControlTextEditingDelegate for LogList {}

    // SAFETY: the signature matches the protocol's.
    unsafe impl NSTableViewDelegate for LogList {
        // Only the rows in sight are built.
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(
            &self,
            table: &NSTableView,
            column: Option<&NSTableColumn>,
            row: isize,
        ) -> Option<Retained<NSView>> {
            column.and_then(|column| self.cell(table, column, row))
        }
    }

    impl LogList {
        #[unsafe(method(filterChanged:))]
        fn filter_changed(&self, _sender: Option<&NSControl>) {
            self.refill();
        }
    }
);

impl LogList {
    pub fn new(language: Language, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            language,
            records: RefCell::default(),
            shown: RefCell::default(),
            only_day: OnceCell::new(),
            day: OnceCell::new(),
            table: OnceCell::new(),
            status: OnceCell::new(),
            view: OnceCell::new(),
            loading: Cell::new(true),
        });
        // SAFETY: `init` of `NSObject` takes no arguments and returns `Self`.
        let list: Retained<Self> = unsafe { msg_send![super(this), init] };
        list.build(mtm);
        list
    }

    pub fn view(&self) -> &NSView {
        self.ivars().view.get_or_init(|| column(self.mtm()))
    }

    /// Takes the log as it was read, or why it could not be.
    pub fn show(&self, log: Result<Vec<Record>, String>) {
        self.ivars().loading.set(false);
        match log {
            Ok(records) => {
                self.ivars().records.replace(records);
                self.refill();
            }
            Err(error) => {
                if let Some(status) = self.ivars().status.get() {
                    status.setStringValue(&NSString::from_str(&error));
                    status.setHidden(false);
                }
            }
        }
    }

    fn build(&self, mtm: MainThreadMarker) {
        let ivars = self.ivars();
        let language = ivars.language;
        let target: &AnyObject = self;
        let title = NSString::from_str(language.text(Key::OnlyOneDay));
        // SAFETY: the action takes the sender, and the page keeps the list as
        // long as its controls.
        let only_day = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &title,
                Some(target),
                Some(sel!(filterChanged:)),
                mtm,
            )
        };
        let day = NSDatePicker::initWithFrame(NSDatePicker::alloc(mtm), NSRect::ZERO);
        day.setDatePickerStyle(NSDatePickerStyle::TextFieldAndStepper);
        day.setDatePickerElements(NSDatePickerElementFlags::YearMonthDay);
        day.setDateValue(&NSDate::now());
        day.setAccessibilityLabel(Some(&title));
        // SAFETY: as for the checkbox.
        unsafe {
            day.setTarget(Some(target));
            day.setAction(Some(sel!(filterChanged:)));
        }
        let filter = NSStackView::new(mtm);
        filter.addArrangedSubview(&only_day);
        filter.addArrangedSubview(&day);

        let table = self.build_table(mtm);
        let scroll =
            NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::new(NSPoint::ZERO, LIST));
        scroll.setHasVerticalScroller(true);
        scroll.setBorderType(NSBorderType::BezelBorder);
        scroll.setDocumentView(Some(&table));
        scroll
            .widthAnchor()
            .constraintEqualToConstant(LIST.width)
            .setActive(true);
        scroll
            .heightAnchor()
            .constraintEqualToConstant(LIST.height)
            .setActive(true);

        let status =
            NSTextField::labelWithString(&NSString::from_str(language.text(Key::LogLoading)), mtm);
        let view = ivars.view.get_or_init(|| column(mtm));
        view.addArrangedSubview(&filter);
        view.addArrangedSubview(&scroll);
        view.addArrangedSubview(&status);
        // Each is set here only.
        let _ = ivars.only_day.set(only_day);
        let _ = ivars.day.set(day);
        let _ = ivars.table.set(table);
        let _ = ivars.status.set(status);
        self.enable_day();
    }

    fn build_table(&self, mtm: MainThreadMarker) -> Retained<NSTableView> {
        let language = self.ivars().language;
        let table =
            NSTableView::initWithFrame(NSTableView::alloc(mtm), NSRect::new(NSPoint::ZERO, LIST));
        for (index, (key, width)) in COLUMNS.into_iter().enumerate() {
            let column = NSTableColumn::initWithIdentifier(
                NSTableColumn::alloc(mtm),
                &NSString::from_str(&index.to_string()),
            );
            column.setTitle(&NSString::from_str(language.text(key)));
            column.setWidth(width);
            table.addTableColumn(&column);
        }
        table.setAccessibilityLabel(Some(&NSString::from_str(language.text(Key::Activity))));
        // SAFETY: the page keeps the list as long as the table.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        table
    }

    fn chosen_day(&self) -> Option<Date> {
        let ivars = self.ivars();
        if ivars.only_day.get()?.state() != NSControlStateValueOn {
            return None;
        }
        let seconds = ivars.day.get()?.dateValue().timeIntervalSince1970() as i64;
        Some(civil_from_seconds(seconds, &TimeZone::system())?.date())
    }

    fn enable_day(&self) {
        let ivars = self.ivars();
        if let (Some(only_day), Some(day)) = (ivars.only_day.get(), ivars.day.get()) {
            day.setEnabled(only_day.state() == NSControlStateValueOn);
        }
    }

    fn refill(&self) {
        self.enable_day();
        let ivars = self.ivars();
        let shown = on_day(&ivars.records.borrow(), self.chosen_day());
        let empty = shown.is_empty();
        ivars.shown.replace(shown);
        if let Some(status) = ivars.status.get()
            && !ivars.loading.get()
        {
            status.setStringValue(&NSString::from_str(ivars.language.text(Key::LogEmpty)));
            status.setHidden(!empty);
        }
        if let Some(table) = ivars.table.get() {
            table.reloadData();
        }
    }

    fn new_label(&self) -> Retained<NSTextField> {
        let label = NSTextField::labelWithString(ns_string!(""), self.mtm());
        label.setIdentifier(Some(ns_string!("cell")));
        label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        label
    }

    fn cell(
        &self,
        table: &NSTableView,
        column: &NSTableColumn,
        row: isize,
    ) -> Option<Retained<NSView>> {
        let ivars = self.ivars();
        let index: usize = column.identifier().to_string().parse().ok()?;
        let place = *ivars.shown.borrow().get(usize::try_from(row).ok()?)?;
        let text = cell_text(ivars.records.borrow().get(place)?, index, ivars.language);
        let text = NSString::from_str(&text);
        // SAFETY: the owner is not used, and only labels are made under this
        // identifier.
        let reused = unsafe { table.makeViewWithIdentifier_owner(ns_string!("cell"), None) };
        let label = reused
            .and_then(|view| view.downcast::<NSTextField>().ok())
            .unwrap_or_else(|| self.new_label());
        label.setStringValue(&text);
        // What the column cuts off can still be read.
        label.setToolTip(Some(&text));
        Some(Retained::into_super(Retained::into_super(label)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::group::NARROWEST_ROW;
    use breather_core::activity::Outcome;
    use objc2::ClassType;
    use objc2_app_kit::{NSFont, NSFontAttributeName, NSStringDrawing};
    use objc2_foundation::NSDictionary;

    #[test]
    fn the_class_matches_what_the_table_declares() {
        // Registering a class checks every method against its protocol.
        let _ = LogList::class();
    }

    #[test]
    fn the_columns_fit_the_narrowest_window() {
        // The table adds room around each column.
        let columns: f64 = COLUMNS.iter().map(|(_, width)| width + 10.0).sum();

        assert!(columns <= LIST.width, "{columns}");
        const { assert!(LIST.width <= NARROWEST_ROW) };
    }

    #[test]
    fn a_date_is_whole_in_its_column() {
        // Every digit of the system font is at most as wide as a zero.
        let widest = NSString::from_str("0000-00-00 00:00");
        let font = NSFont::systemFontOfSize(NSFont::systemFontSize());
        // SAFETY: a constant string of AppKit, used for the type it names.
        let (key, font): (_, &AnyObject) = (unsafe { NSFontAttributeName }, &font);
        let attributes = NSDictionary::from_slices(&[key], &[font]);

        // SAFETY: the attributes hold a font under the key of a font.
        let size = unsafe { widest.sizeWithAttributes(Some(&attributes)) };

        // A label keeps two points free at each side.
        assert!(size.width + 4.0 <= COLUMNS[0].1, "{}", size.width);
    }

    #[test]
    fn a_row_says_when_which_how_long_and_how_it_ended() {
        let record = Record {
            name: "Micro".to_owned(),
            start: "2027-01-04T09:05:07".parse().unwrap(),
            offset_secs: 0,
            secs: 75,
            outcome: Outcome::EndedEarly,
        };

        let row: Vec<_> = (0..COLUMNS.len())
            .map(|index| cell_text(&record, index, Language::English))
            .collect();

        assert_eq!(row, ["2027-01-04 09:05", "Micro", "1:15", "Ended early"]);
    }
}
