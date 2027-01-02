use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use breather_core::config::{BreakConfig, BreakId, Config, Rgb, RuleId, Span};
use breather_core::i18n::{Key, Language};
use jiff::tz::TimeZone;
use jiff::{Timestamp, civil};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, Message, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSColorSpace, NSColorWell, NSControl, NSControlStateValue,
    NSControlStateValueOff, NSControlStateValueOn, NSDatePicker, NSDatePickerElementFlags,
    NSDatePickerStyle, NSFont, NSImage, NSLayoutAttribute, NSPopUpButton, NSSegmentSwitchTracking,
    NSSegmentedControl, NSSlider, NSStackView, NSSwitch, NSTextField, NSTextFieldDelegate,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSDate, NSRect, NSString, NSTimer};

use super::appearance::BackgroundMarks;
use super::filling::LaterPart;
use super::group;
use super::lazy_menu::LazyMenu;
use super::preview_box::PreviewBox;
use crate::actions::ActionKey;
use crate::system::calendar;
use crate::system::timer::{self, Repeat};

const FAILURE_WIDTH: f64 = 380.0;
/// A number takes effect once nothing was typed for this long. With the delay
/// of the writer it is on disk within a second of the last key.
const TYPING_PAUSE: Duration = Duration::from_millis(500);

/// When the text of a field takes effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Takes {
    AsTyped,
    /// A number passes through other numbers while it is typed.
    AfterPause,
}

/// What happens to the page once a control has changed the configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    Stay,
    /// Other controls of the page depend on this one.
    Rebuild,
}

/// The value typed last and not applied yet.
struct Debounce<T>(Option<T>);

impl<T> Default for Debounce<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: PartialEq> Debounce<T> {
    /// Makes `value` wait. Returns another field's value that was waiting,
    /// which has to be applied now.
    fn typed(&mut self, value: T) -> Option<T> {
        self.0
            .replace(value)
            .filter(|before| self.0.as_ref() != Some(before))
    }

    fn take(&mut self) -> Option<T> {
        self.0.take()
    }
}

impl PartialEq for Binding {
    fn eq(&self, other: &Self) -> bool {
        Retained::as_ptr(&self.control) == Retained::as_ptr(&other.control)
    }
}

/// The number field that waits for the typing to stop.
#[derive(Default)]
pub struct Typing {
    waiting: RefCell<Debounce<Rc<Binding>>>,
    timer: RefCell<Option<Retained<NSTimer>>>,
}

impl Typing {
    /// Makes the field wait and calls `pause_over` once the typing stops.
    /// Returns another field, which has to be applied now.
    pub fn wait(
        &self,
        binding: Rc<Binding>,
        mtm: MainThreadMarker,
        pause_over: impl Fn() + 'static,
    ) -> Option<Rc<Binding>> {
        let other = self.waiting.borrow_mut().typed(binding);
        self.stop_timer();
        let timer = timer::schedule(mtm, TYPING_PAUSE, Repeat::Once, move |_| pause_over());
        self.timer.replace(Some(timer));
        other
    }

    pub fn is_waiting(&self, binding: &Binding) -> bool {
        self.waiting.borrow().0.as_deref() == Some(binding)
    }

    /// The field to apply without waiting any longer.
    pub fn take(&self) -> Option<Rc<Binding>> {
        self.stop_timer();
        self.waiting.borrow_mut().take()
    }

    fn stop_timer(&self) {
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
    }
}

/// The value a text field goes back to when editing ends.
type Show = Box<dyn Fn(&Config) -> Option<String>>;

/// Writes a control's value into the configuration.
type Apply = Box<dyn Fn(&NSControl, &mut Config)>;

/// A control and what it does to the configuration.
pub struct Binding {
    control: Retained<NSControl>,
    apply: Apply,
    show: Option<Show>,
    takes: Takes,
    after: After,
    /// The delegate of the menu of a pop-up that fills when it opens.
    _menu: Option<Retained<LazyMenu>>,
}

impl Binding {
    /// Puts the stored text back into a text field that shows another one.
    pub fn show_stored(&self, config: &Config) {
        if let Some(stored) = self.stored_text(config)
            && self.control.stringValue().to_string() != stored
        {
            self.control.setStringValue(&NSString::from_str(&stored));
        }
    }

    pub fn apply(&self, config: &mut Config) {
        (self.apply)(&self.control, config);
    }

    /// The stored text, for a text field.
    pub fn stored_text(&self, config: &Config) -> Option<String> {
        self.show.as_ref().and_then(|show| show(config))
    }

    pub fn is_text(&self) -> bool {
        self.show.is_some()
    }

    /// Whether the value waits for the typing to stop.
    pub fn waits(&self) -> bool {
        self.takes == Takes::AfterPause
    }

    /// Whether the page has other controls after this one changed.
    pub fn rebuilds(&self) -> bool {
        self.after == After::Rebuild
    }
}

/// A red line that takes up room only while it says why something failed.
pub struct FailureLine {
    row: Retained<NSStackView>,
    text: Retained<NSTextField>,
}

impl FailureLine {
    /// The row is hidden, not only the text, as an empty row still has a
    /// height.
    pub fn show(&self, message: Option<String>) {
        self.row.setHidden(message.is_none());
        self.text
            .setStringValue(&NSString::from_str(&message.unwrap_or_default()));
    }
}

/// Whose failure a line shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureSource {
    Action(ActionKey),
    Rule(RuleId),
}

/// A built page and the parts of it that change later.
pub struct Page {
    pub view: Retained<NSStackView>,
    /// Indexed by the tag of their controls.
    pub bindings: Vec<Rc<Binding>>,
    /// Where the last failure of each action and rule shows.
    pub failures: Vec<(FailureSource, FailureLine)>,
    /// What the page shows of the calendars, if it does.
    pub calendar: Option<calendar::Status>,
    /// The small preview, on the page of a break that has one.
    pub preview: Option<PreviewBox>,
    pub background: Option<BackgroundMarks>,
    /// What is still to build.
    pub parts: Vec<LaterPart>,
}

/// Builds one page of Settings. Every control needs a label, which VoiceOver
/// reads.
pub struct Form<'a> {
    pub mtm: MainThreadMarker,
    pub language: Language,
    /// Takes `changed:` from every control.
    target: &'a AnyObject,
    delegate: &'a ProtocolObject<dyn NSTextFieldDelegate>,
    page: Retained<NSStackView>,
    /// Takes the rows of the group that is open.
    group: Option<Retained<NSStackView>>,
    /// What stands above the next group, which names it.
    title_above: Option<String>,
    bindings: Vec<Binding>,
    failures: Vec<(FailureSource, FailureLine)>,
    pub calendar: Option<calendar::Status>,
    pub preview: Option<PreviewBox>,
    pub background: Option<BackgroundMarks>,
    parts: Vec<LaterPart>,
    /// The tag of the first control, after those the page has already.
    first_tag: usize,
}

impl<'a> Form<'a> {
    pub fn new(
        target: &'a AnyObject,
        delegate: &'a ProtocolObject<dyn NSTextFieldDelegate>,
        language: Language,
        mtm: MainThreadMarker,
    ) -> Self {
        Self::filling(target, delegate, language, mtm, column(mtm), 0)
    }

    /// Builds into `page`, which is on a page with `first_tag` controls.
    pub fn filling(
        target: &'a AnyObject,
        delegate: &'a ProtocolObject<dyn NSTextFieldDelegate>,
        language: Language,
        mtm: MainThreadMarker,
        page: Retained<NSStackView>,
        first_tag: usize,
    ) -> Self {
        Self {
            mtm,
            language,
            target,
            delegate,
            page,
            group: None,
            title_above: None,
            bindings: Vec::new(),
            failures: Vec::new(),
            calendar: None,
            preview: None,
            background: None,
            parts: Vec::new(),
            first_tag,
        }
    }

    pub fn finish(self) -> Page {
        Page {
            view: self.page,
            bindings: self.bindings.into_iter().map(Rc::new).collect(),
            failures: self.failures,
            calendar: self.calendar,
            preview: self.preview,
            background: self.background,
            parts: self.parts,
        }
    }

    pub fn text_of(&self, key: Key) -> &'static str {
        self.language.text(key)
    }

    /// The title of a group of rows. The next row opens its box.
    pub fn heading(&mut self, key: Key) {
        let title = self.title(self.text_of(key));
        title.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
    }

    /// A segmented control that picks a part of the page. It sends `tabChosen:`.
    pub fn tabs(&mut self, label: &str, titles: &[&str], selected: usize) {
        let titles: Vec<_> = titles
            .iter()
            .map(|title| NSString::from_str(title))
            .collect();
        let titles = NSArray::from_retained_slice(&titles);
        // SAFETY: the action takes the sender, and the target outlives the
        // page.
        let control = unsafe {
            NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                &titles,
                NSSegmentSwitchTracking::SelectOne,
                Some(self.target),
                Some(sel!(tabChosen:)),
                self.mtm,
            )
        };
        control.setSelectedSegment(selected.cast_signed());
        control.setAccessibilityLabel(Some(&NSString::from_str(label)));
        self.add(&control);
    }

    /// The button of a folded part of the page. It sends `advancedToggled:`.
    pub fn disclosure(&mut self, key: Key, open: bool) {
        let button = group::disclosure(
            self.text_of(key),
            open,
            self.target,
            sel!(advancedToggled:),
            self.mtm,
        );
        self.add(&button);
        self.title_above = Some(self.text_of(key).to_owned());
    }

    /// A view of its own under the groups.
    pub fn add(&mut self, view: &NSView) {
        self.group = None;
        self.title_above = None;
        self.page.addArrangedSubview(view);
    }

    /// A part of the page that `build` fills once the page is shown, at once
    /// if it is in view. `key` names the part from one page to the next.
    pub fn later(&mut self, key: String, build: impl FnOnce(&mut Form<'_>, &Config) + 'static) {
        let slot = column(self.mtm);
        self.add(&slot);
        slot.widthAnchor()
            .constraintEqualToAnchor(&self.page.widthAnchor())
            .setActive(true);
        self.parts.push(LaterPart {
            key,
            slot,
            build: Box::new(build),
            placeholder: None,
        });
    }

    /// The title of a group inside a section, as long as it needs to be.
    pub fn subheading(&mut self, text: &str) {
        self.title(text);
    }

    fn title(&mut self, text: &str) -> Retained<NSTextField> {
        let title = NSTextField::labelWithString(&NSString::from_str(text), self.mtm);
        self.add(&title);
        self.title_above = Some(text.to_owned());
        title
    }

    pub fn failure(&mut self, source: FailureSource, message: Option<String>) {
        let line = self.failure_line(message);
        self.failures.push((source, line));
    }

    pub fn failure_line(&mut self, message: Option<String>) -> FailureLine {
        let text = NSTextField::wrappingLabelWithString(&NSString::new(), self.mtm);
        text.setTextColor(Some(&NSColor::systemRedColor()));
        fix_width(&text, FAILURE_WIDTH);
        let row = self.row("", &[&text]);
        let line = FailureLine { row, text };
        line.show(message);
        line
    }

    /// A push button, which applies `apply` and rebuilds the page.
    pub fn button(
        &mut self,
        title: &str,
        label: &str,
        enabled: bool,
        apply: impl Fn(&mut Config) + 'static,
    ) -> Retained<NSButton> {
        // SAFETY: the target and the action are set by `bind`.
        let button = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                None,
                None,
                self.mtm,
            )
        };
        button.setEnabled(enabled);
        let pressed = move |_: &NSControl, config: &mut Config| apply(config);
        self.bind(&button, label, Box::new(pressed), None, After::Rebuild);
        button
    }

    /// `label` at the start and `views` at the end of a row of the open group.
    pub fn row(&mut self, label: &str, views: &[&NSView]) -> Retained<NSStackView> {
        let title = (!label.is_empty())
            .then(|| NSTextField::labelWithString(&NSString::from_str(label), self.mtm));
        let rows = self
            .group
            .get_or_insert_with(|| group::open(&self.page, self.title_above.as_deref(), self.mtm));
        group::row(
            rows,
            title.as_ref().map(|t| -> &NSView { t }),
            views,
            self.mtm,
        )
    }

    /// An independent setting: `label` with a switch at the end of its row.
    pub fn switch(
        &mut self,
        label: &str,
        on: bool,
        after: After,
        apply: impl Fn(bool, &mut Config) + 'static,
    ) -> Retained<NSSwitch> {
        let switch = NSSwitch::new(self.mtm);
        set_switch(&switch, on);
        let read = move |control: &NSControl, config: &mut Config| {
            if let Some(switch) = control.downcast_ref::<NSSwitch>() {
                apply(switch.state() == NSControlStateValueOn, config);
            }
        };
        self.bind(&switch, label, Box::new(read), None, after);
        self.row(label, &[&switch]);
        switch
    }

    /// A checkbox on its own row. It shows its own label.
    pub fn checkbox(
        &mut self,
        label: &str,
        on: bool,
        apply: impl Fn(bool, &mut Config) + 'static,
    ) -> Retained<NSButton> {
        let checkbox = self.inline_checkbox(label, on, apply);
        self.row("", &[&checkbox]);
        checkbox
    }

    /// A checkbox that adds or removes the controls below it.
    pub fn rebuilding_checkbox(
        &mut self,
        label: &str,
        on: bool,
        apply: impl Fn(bool, &mut Config) + 'static,
    ) -> Retained<NSButton> {
        let checkbox = self.make_checkbox(label, on, apply, After::Rebuild);
        self.row("", &[&checkbox]);
        checkbox
    }

    /// A checkbox for the caller to place in a row.
    pub fn inline_checkbox(
        &mut self,
        label: &str,
        on: bool,
        apply: impl Fn(bool, &mut Config) + 'static,
    ) -> Retained<NSButton> {
        self.make_checkbox(label, on, apply, After::Stay)
    }

    fn make_checkbox(
        &mut self,
        label: &str,
        on: bool,
        apply: impl Fn(bool, &mut Config) + 'static,
        after: After,
    ) -> Retained<NSButton> {
        // SAFETY: the target and the action are set by `bind`.
        let checkbox = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(label),
                None,
                None,
                self.mtm,
            )
        };
        set_checked(&checkbox, on);
        let read = move |control: &NSControl, config: &mut Config| {
            if let Some(checkbox) = control.downcast_ref::<NSButton>() {
                apply(checkbox.state() == NSControlStateValueOn, config);
            }
        };
        self.bind(&checkbox, label, Box::new(read), None, after);
        checkbox
    }

    /// A text field that saves as the user types. An `apply` that cannot read
    /// the text leaves the configuration alone.
    pub fn field(
        &mut self,
        label: &str,
        width: f64,
        show: impl Fn(&Config) -> Option<String> + 'static,
        config: &Config,
        apply: impl Fn(&str, &mut Config) + 'static,
    ) -> Retained<NSTextField> {
        self.text_field(label, width, show, config, apply, Takes::AsTyped)
    }

    /// Like `field`, for numbers: it saves once the typing stops.
    pub fn number(
        &mut self,
        label: &str,
        width: f64,
        show: impl Fn(&Config) -> Option<String> + 'static,
        config: &Config,
        apply: impl Fn(&str, &mut Config) + 'static,
    ) -> Retained<NSTextField> {
        self.text_field(label, width, show, config, apply, Takes::AfterPause)
    }

    fn text_field(
        &mut self,
        label: &str,
        width: f64,
        show: impl Fn(&Config) -> Option<String> + 'static,
        config: &Config,
        apply: impl Fn(&str, &mut Config) + 'static,
        takes: Takes,
    ) -> Retained<NSTextField> {
        let value = show(config).unwrap_or_default();
        let field = NSTextField::textFieldWithString(&NSString::from_str(&value), self.mtm);
        fix_width(&field, width);
        // SAFETY: the delegate is the controller, which outlives the page.
        unsafe { field.setDelegate(Some(self.delegate)) };
        let read = move |control: &NSControl, config: &mut Config| {
            apply(&control.stringValue().to_string(), config);
        };
        let show: Show = Box::new(show);
        let binding = self.bind(&field, label, Box::new(read), Some(show), After::Stay);
        binding.takes = takes;
        // Only typing saves, so that an unchanged field never writes.
        // SAFETY: removing the action has no requirements.
        unsafe { field.setAction(None) };
        field
    }

    /// Minutes and seconds of a length of time.
    pub fn span(
        &mut self,
        label: Key,
        config: &Config,
        get: impl Fn(&Config) -> Option<Span> + Copy + 'static,
        set: impl Fn(Span, &mut Config) + Clone + 'static,
    ) {
        let label = self.text_of(label);
        let mut part = |unit: Key, part: Part| {
            let unit = self.text_of(unit);
            let set = set.clone();
            let field = self.number(
                &format!("{label} ({unit})"),
                60.0,
                move |config| get(config).map(|span| part.of(span).to_string()),
                config,
                move |text, config| {
                    let changed = get(config)
                        .zip(text.trim().parse().ok())
                        .and_then(|(span, value)| part.replaced(span, value));
                    if let Some(span) = changed {
                        set(span, config);
                    }
                },
            );
            (
                field,
                NSTextField::labelWithString(&NSString::from_str(unit), self.mtm),
            )
        };
        let (minutes, minutes_unit) = part(Key::MinutesUnit, Part::Minutes);
        let (seconds, seconds_unit) = part(Key::SecondsUnit, Part::Seconds);
        self.row(label, &[&minutes, &minutes_unit, &seconds, &seconds_unit]);
    }

    /// A pop-up menu. Choosing rebuilds the page, as other controls may follow.
    pub fn popup(
        &mut self,
        label: Key,
        titles: &[&str],
        selected: usize,
        apply: impl Fn(usize, &mut Config) + 'static,
    ) {
        let label = self.text_of(label);
        let popup = self.inline_popup(label, titles, selected, apply);
        self.row(label, &[&popup]);
    }

    /// A pop-up menu for the caller to place in a row.
    pub fn inline_popup(
        &mut self,
        label: &str,
        titles: &[&str],
        selected: usize,
        apply: impl Fn(usize, &mut Config) + 'static,
    ) -> Retained<NSPopUpButton> {
        let popup = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(self.mtm),
            NSRect::ZERO,
            false,
        );
        for title in titles {
            popup.addItemWithTitle(&NSString::from_str(title));
        }
        popup.selectItemAtIndex(selected.cast_signed());
        let read = move |control: &NSControl, config: &mut Config| {
            let chosen = control
                .downcast_ref::<NSPopUpButton>()
                .and_then(|popup| usize::try_from(popup.indexOfSelectedItem()).ok());
            if let Some(chosen) = chosen {
                apply(chosen, config);
            }
        };
        self.bind(&popup, label, Box::new(read), None, After::Rebuild);
        popup
    }

    /// Like `inline_popup`, for a long list, which the pop-up takes only when
    /// it opens.
    pub fn long_popup(
        &mut self,
        label: &str,
        titles: Vec<String>,
        selected: usize,
        apply: impl Fn(usize, &mut Config) + 'static,
    ) -> Retained<NSPopUpButton> {
        let popup = self.inline_popup(label, &[], 0, apply);
        let menu = LazyMenu::install(&popup, titles, selected, self.mtm);
        if let Some(binding) = self.bindings.last_mut() {
            binding._menu = Some(menu);
        }
        popup
    }

    /// A date or time picker, which works in seconds since 1970.
    pub fn date(
        &mut self,
        label: Key,
        elements: NSDatePickerElementFlags,
        shown: i64,
        apply: impl Fn(i64, &mut Config) + 'static,
    ) {
        let label = self.text_of(label);
        let picker = NSDatePicker::initWithFrame(NSDatePicker::alloc(self.mtm), NSRect::ZERO);
        picker.setDatePickerStyle(NSDatePickerStyle::TextFieldAndStepper);
        picker.setDatePickerElements(elements);
        picker.setDateValue(&NSDate::dateWithTimeIntervalSince1970(shown as f64));
        let read = move |control: &NSControl, config: &mut Config| {
            if let Some(picker) = control.downcast_ref::<NSDatePicker>() {
                apply(picker.dateValue().timeIntervalSince1970() as i64, config);
            }
        };
        self.bind(&picker, label, Box::new(read), None, After::Stay);
        self.row(label, &[&picker]);
    }

    /// A button that shows `picture` alone, which applies `apply` and rebuilds
    /// the page. VoiceOver reads `label`, and whether it is the `chosen` one.
    pub fn picture_button(
        &mut self,
        picture: &NSImage,
        label: &str,
        chosen: bool,
        apply: impl Fn(&mut Config) + 'static,
    ) -> Retained<NSButton> {
        // SAFETY: the target and the action are set by `bind`.
        let button =
            unsafe { NSButton::buttonWithImage_target_action(picture, None, None, self.mtm) };
        button.setBordered(false);
        button.setAccessibilitySelected(chosen);
        let pressed = move |_: &NSControl, config: &mut Config| apply(config);
        self.bind(&button, label, Box::new(pressed), None, After::Rebuild);
        button
    }

    /// A color well for the caller to place in a row.
    pub fn inline_color(
        &mut self,
        label: &str,
        shown: Rgb,
        apply: impl Fn(Rgb, &mut Config) + 'static,
    ) -> Retained<NSColorWell> {
        let well = NSColorWell::initWithFrame(NSColorWell::alloc(self.mtm), NSRect::ZERO);
        let part = |value: u8| f64::from(value) / 255.0;
        well.setColor(&NSColor::colorWithSRGBRed_green_blue_alpha(
            part(shown.red),
            part(shown.green),
            part(shown.blue),
            1.0,
        ));
        fix_width(&well, 60.0);
        let read = move |control: &NSControl, config: &mut Config| {
            let chosen = control
                .downcast_ref::<NSColorWell>()
                .and_then(|well| rgb(&well.color()));
            if let Some(chosen) = chosen {
                apply(chosen, config);
            }
        };
        self.bind(&well, label, Box::new(read), None, After::Stay);
        well
    }

    /// A slider from 10 to 100 with its value next to it.
    pub fn percent(&mut self, label: Key, shown: u8, apply: impl Fn(u8, &mut Config) + 'static) {
        let label = self.text_of(label);
        // SAFETY: the target and the action are set by `bind`.
        let slider = unsafe {
            NSSlider::sliderWithValue_minValue_maxValue_target_action(
                f64::from(shown),
                10.0,
                100.0,
                None,
                None,
                self.mtm,
            )
        };
        fix_width(&slider, 200.0);
        let percent = |value: u8| NSString::from_str(&format!("{value}%"));
        let value = NSTextField::labelWithString(&percent(shown), self.mtm);
        let shown_value = value.clone();
        let read = move |control: &NSControl, config: &mut Config| {
            let chosen = control.doubleValue().round() as u8;
            shown_value.setStringValue(&percent(chosen));
            apply(chosen, config);
        };
        self.bind(&slider, label, Box::new(read), None, After::Stay);
        self.row(label, &[&slider, &value]);
    }

    pub fn note(&mut self, key: Key) {
        let note = NSTextField::labelWithString(&NSString::from_str(self.text_of(key)), self.mtm);
        style_as_note(&note);
        self.row("", &[&note]);
    }

    /// A note that breaks into lines, for one too long for a line.
    pub fn wrapping_note(&mut self, key: Key) {
        let text = NSString::from_str(self.text_of(key));
        let note = NSTextField::wrappingLabelWithString(&text, self.mtm);
        note.setPreferredMaxLayoutWidth(FAILURE_WIDTH);
        fix_width(&note, FAILURE_WIDTH);
        style_as_note(&note);
        self.row("", &[&note]);
    }

    fn bind(
        &mut self,
        control: &NSControl,
        label: &str,
        apply: Apply,
        show: Option<Show>,
        after: After,
    ) -> &mut Binding {
        control.setTag((self.first_tag + self.bindings.len()).cast_signed());
        // SAFETY: `changed:` takes the sending control, and the target outlives
        // the page.
        unsafe {
            control.setTarget(Some(self.target));
            control.setAction(Some(sel!(changed:)));
        }
        control.setAccessibilityLabel(Some(&NSString::from_str(label)));
        self.bindings.push(Binding {
            control: control.retain(),
            apply,
            show,
            takes: Takes::AsTyped,
            after,
            _menu: None,
        });
        let last = self.bindings.len() - 1;
        &mut self.bindings[last]
    }
}

#[derive(Debug, Clone, Copy)]
enum Part {
    Minutes,
    Seconds,
}

impl Part {
    fn of(self, span: Span) -> u32 {
        match self {
            Self::Minutes => span.as_secs() / 60,
            Self::Seconds => span.as_secs() % 60,
        }
    }

    /// `span` with this part set to `value`. `None` for seconds that would
    /// spill into the minutes, which would change the other field while typing.
    fn replaced(self, span: Span, value: u32) -> Option<Span> {
        let secs = match self {
            Self::Minutes => value.checked_mul(60)?.checked_add(span.as_secs() % 60)?,
            Self::Seconds if value < 60 => span.as_secs() / 60 * 60 + value,
            Self::Seconds => return None,
        };
        Some(Span::from_secs(secs))
    }
}

pub fn style_as_note(note: &NSTextField) {
    note.setFont(Some(&NSFont::systemFontOfSize(
        NSFont::smallSystemFontSize(),
    )));
    note.setTextColor(Some(&NSColor::secondaryLabelColor()));
}

/// The sRGB parts of a color. `None` for a pattern, which has none.
fn rgb(color: &NSColor) -> Option<Rgb> {
    let color = color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    let byte = |part: f64| (part * 255.0).round().clamp(0.0, 255.0) as u8;
    Some(Rgb {
        red: byte(color.redComponent()),
        green: byte(color.greenComponent()),
        blue: byte(color.blueComponent()),
    })
}

pub fn seconds_from_civil(at: civil::DateTime, zone: &TimeZone) -> i64 {
    zone.to_timestamp(at).map_or(0, |at| at.as_second())
}

/// The local date and time of `seconds` since 1970, to the minute.
pub fn civil_from_seconds(seconds: i64, zone: &TimeZone) -> Option<civil::DateTime> {
    let at = Timestamp::from_second(seconds - seconds.rem_euclid(60)).ok()?;
    Some(zone.to_datetime(at))
}

/// Changes the break with `id`, if it is still there.
pub fn edit_break(config: &mut Config, id: BreakId, change: impl FnOnce(&mut BreakConfig)) {
    if let Some(entry) = config.break_mut(id) {
        change(entry);
    }
}

pub fn column(mtm: MainThreadMarker) -> Retained<NSStackView> {
    let column = NSStackView::new(mtm);
    column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    column.setAlignment(NSLayoutAttribute::Leading);
    column.setSpacing(8.0);
    column
}

pub fn fix_width(view: &NSView, width: f64) {
    view.widthAnchor()
        .constraintEqualToConstant(width)
        .setActive(true);
}

pub fn set_switch(switch: &NSSwitch, on: bool) {
    switch.setState(state_of(on));
}

fn set_checked(checkbox: &NSButton, on: bool) {
    checkbox.setState(state_of(on));
}

fn state_of(on: bool) -> NSControlStateValue {
    if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_waits_until_the_typing_stops_or_another_field_takes_over() {
        let mut typing = Debounce::default();

        assert_eq!(typing.typed(1), None);
        assert_eq!(typing.typed(1), None);
        assert_eq!(typing.typed(2), Some(1));
        assert_eq!(typing.take(), Some(2));
        assert_eq!(typing.take(), None);
    }

    #[test]
    fn minutes_and_seconds_change_separately() {
        let span = Span::from_secs(75);

        assert_eq!((Part::Minutes.of(span), Part::Seconds.of(span)), (1, 15));
        assert_eq!(Part::Minutes.replaced(span, 10), Some(Span::from_secs(615)));
        assert_eq!(Part::Seconds.replaced(span, 0), Some(Span::from_secs(60)));
        assert_eq!(Part::Seconds.replaced(span, 60), None);
        assert_eq!(Part::Minutes.replaced(span, u32::MAX), None);
    }

    #[test]
    fn a_picked_color_is_stored_in_srgb() {
        let color = NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 0.5, 0.0, 1.0);

        let expected = Rgb {
            red: 255,
            green: 128,
            blue: 0,
        };
        assert_eq!(rgb(&color), Some(expected));
    }

    #[test]
    fn a_picked_time_is_local_and_whole_minutes() {
        let zone = TimeZone::fixed(jiff::tz::offset(7));
        let at = civil::date(2027, 1, 4).at(10, 30, 0, 0);

        let seconds = seconds_from_civil(at, &zone);

        assert_eq!(civil_from_seconds(seconds + 42, &zone), Some(at));
    }
}
