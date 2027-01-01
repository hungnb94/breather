use std::rc::Rc;

use breather_core::config::Config;
use breather_core::i18n::{Key, Language};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSControl, NSControlStateValueOff, NSControlStateValueOn, NSFont,
    NSLayoutAttribute, NSStackView, NSTextAlignment, NSTextField, NSTextFieldDelegate,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::NSString;

const LABEL_WIDTH: f64 = 150.0;

/// The value a text field goes back to when editing ends.
type Show = Box<dyn Fn(&Config) -> Option<String>>;

/// What one control does to the configuration.
pub struct Binding {
    apply: Box<dyn Fn(&NSControl, &mut Config)>,
    show: Option<Show>,
    rebuild: bool,
}

impl Binding {
    pub fn apply(&self, control: &NSControl, config: &mut Config) {
        (self.apply)(control, config);
    }

    /// The stored text, for a text field.
    pub fn stored_text(&self, config: &Config) -> Option<String> {
        self.show.as_ref().and_then(|show| show(config))
    }

    pub fn is_text(&self) -> bool {
        self.show.is_some()
    }

    /// Whether the page has other controls after this one changed.
    pub fn rebuilds(&self) -> bool {
        self.rebuild
    }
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
    bindings: Vec<Rc<Binding>>,
}

impl<'a> Form<'a> {
    pub fn new(
        target: &'a AnyObject,
        delegate: &'a ProtocolObject<dyn NSTextFieldDelegate>,
        language: Language,
        mtm: MainThreadMarker,
    ) -> Self {
        let page = column(mtm);
        Self {
            mtm,
            language,
            target,
            delegate,
            page,
            bindings: Vec::new(),
        }
    }

    /// The page and the bindings, indexed by the tag of their controls.
    pub fn finish(self) -> (Retained<NSStackView>, Vec<Rc<Binding>>) {
        (self.page, self.bindings)
    }

    pub fn text_of(&self, key: Key) -> &'static str {
        self.language.text(key)
    }

    pub fn heading(&mut self, key: Key) {
        let heading =
            NSTextField::labelWithString(&NSString::from_str(self.text_of(key)), self.mtm);
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
        self.page.addArrangedSubview(&heading);
    }

    /// `label` on the left of `views`.
    pub fn row(&mut self, label: &str, views: &[&NSView]) {
        let row = NSStackView::new(self.mtm);
        row.setSpacing(8.0);
        let title = NSTextField::labelWithString(&NSString::from_str(label), self.mtm);
        title.setAlignment(NSTextAlignment::Right);
        fix_width(&title, LABEL_WIDTH);
        row.addArrangedSubview(&title);
        for view in views {
            row.addArrangedSubview(view);
        }
        self.page.addArrangedSubview(&row);
    }

    /// A checkbox, which shows its own label.
    pub fn checkbox(
        &mut self,
        label: &str,
        on: bool,
        apply: impl Fn(bool, &mut Config) + 'static,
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
        self.bind(&checkbox, label, Box::new(read), None, false);
        self.row("", &[&checkbox]);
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
        let value = show(config).unwrap_or_default();
        let field = NSTextField::textFieldWithString(&NSString::from_str(&value), self.mtm);
        fix_width(&field, width);
        // SAFETY: the delegate is the controller, which outlives the page.
        unsafe { field.setDelegate(Some(self.delegate)) };
        let read = move |control: &NSControl, config: &mut Config| {
            apply(&control.stringValue().to_string(), config);
        };
        self.bind(&field, label, Box::new(read), Some(Box::new(show)), false);
        // Only typing saves, so that an unchanged field never writes.
        // SAFETY: removing the action has no requirements.
        unsafe { field.setAction(None) };
        field
    }

    fn bind(
        &mut self,
        control: &NSControl,
        label: &str,
        apply: Box<dyn Fn(&NSControl, &mut Config)>,
        show: Option<Show>,
        rebuild: bool,
    ) {
        control.setTag(self.bindings.len().cast_signed());
        // SAFETY: `changed:` takes the sending control, and the target outlives
        // the page.
        unsafe {
            control.setTarget(Some(self.target));
            control.setAction(Some(sel!(changed:)));
        }
        control.setAccessibilityLabel(Some(&NSString::from_str(label)));
        self.bindings.push(Rc::new(Binding {
            apply,
            show,
            rebuild,
        }));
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

pub fn set_checked(checkbox: &NSButton, on: bool) {
    checkbox.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
}
