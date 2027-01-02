//! The rounded box around the rows of a group, how a row is laid out, and the
//! button that opens a folded part of a page.

use std::ops::Range;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSBox, NSBoxType, NSButton, NSColor, NSImage,
    NSLayoutAttribute, NSLayoutConstraint, NSStackView, NSStackViewGravity, NSTitlePosition,
    NSView,
};
use objc2_foundation::{NSString, ns_string};

use super::form::column;

const CORNER_RADIUS: f64 = 8.0;
const BORDER_WIDTH: f64 = 1.0;
const PADDING: f64 = 12.0;
const SPACING: f64 = 8.0;
/// The room for a row in the narrowest Settings window.
pub const NARROWEST_ROW: f64 = 480.0;

/// A new box at the end of `page`, as wide as the page, which VoiceOver reads
/// as a group named `title`. Returns the box and the column that takes its
/// rows.
pub fn open(
    page: &NSStackView,
    title: Option<&str>,
    mtm: MainThreadMarker,
) -> (Retained<NSView>, Retained<NSStackView>) {
    let container = NSView::new(mtm);
    if let Some(title) = title {
        name_as_group(&container, title);
    }
    let background = NSBox::new(mtm);
    background.setBoxType(NSBoxType::Custom);
    background.setTitlePosition(NSTitlePosition::NoTitle);
    background.setBorderWidth(BORDER_WIDTH);
    background.setBorderColor(&NSColor::separatorColor());
    background.setCornerRadius(CORNER_RADIUS);
    background.setFillColor(&NSColor::controlBackgroundColor());
    let rows = column(mtm);
    for view in [&*background as &NSView, &rows] {
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        container.addSubview(view);
    }
    page.addArrangedSubview(&container);
    activate(&[
        background
            .leadingAnchor()
            .constraintEqualToAnchor(&container.leadingAnchor()),
        background
            .trailingAnchor()
            .constraintEqualToAnchor(&container.trailingAnchor()),
        background
            .topAnchor()
            .constraintEqualToAnchor(&container.topAnchor()),
        background
            .bottomAnchor()
            .constraintEqualToAnchor(&container.bottomAnchor()),
        rows.leadingAnchor()
            .constraintEqualToAnchor_constant(&container.leadingAnchor(), PADDING),
        container
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&rows.trailingAnchor(), PADDING),
        rows.topAnchor()
            .constraintEqualToAnchor_constant(&container.topAnchor(), PADDING),
        container
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&rows.bottomAnchor(), PADDING),
        container
            .widthAnchor()
            .constraintEqualToAnchor(&page.widthAnchor()),
    ]);
    (container, rows)
}

fn name_as_group(view: &NSView, title: &str) {
    view.setAccessibilityElement(true);
    // SAFETY: a constant string of AppKit.
    view.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
    view.setAccessibilityLabel(Some(&NSString::from_str(title)));
}

/// A button without a border, whose arrow says whether the part under it is
/// open. It sends `action` to `target`.
pub fn disclosure(
    title: &str,
    open: bool,
    target: &AnyObject,
    action: Sel,
    mtm: MainThreadMarker,
) -> Retained<NSButton> {
    let arrow = if open {
        ns_string!("chevron.down")
    } else {
        ns_string!("chevron.right")
    };
    let title = NSString::from_str(title);
    // SAFETY: the action takes the sender, and the target outlives the page.
    let button = unsafe {
        match NSImage::imageWithSystemSymbolName_accessibilityDescription(arrow, None) {
            Some(image) => NSButton::buttonWithTitle_image_target_action(
                &title,
                &image,
                Some(target),
                Some(action),
                mtm,
            ),
            None => {
                NSButton::buttonWithTitle_target_action(&title, Some(target), Some(action), mtm)
            }
        }
    };
    button.setBordered(false);
    button.setAccessibilityExpanded(open);
    button
}

/// A row at the end of `rows`: `label` at its start and `views` at its end,
/// where every control stands, also a button without a label. Only what is read
/// or ticked in a list, such as a note or a checkbox without a label, starts
/// the row. Views that do not fit side by side go on more lines.
pub fn row(
    rows: &NSStackView,
    label: Option<&NSView>,
    views: &[&NSView],
    mtm: MainThreadMarker,
) -> Retained<NSStackView> {
    let row = NSStackView::new(mtm);
    row.setSpacing(SPACING);
    let at_end = label.is_some() || only_buttons(views);
    let wrapped = wrapped(label, views, mtm);
    // The label stands on the first line of views that take several.
    if wrapped.is_some() {
        row.setAlignment(NSLayoutAttribute::FirstBaseline);
    }
    let wrapped = wrapped.as_ref().map(|column| -> [&NSView; 1] { [column] });
    let views = wrapped.as_ref().map_or(views, |column| column.as_slice());
    if let Some(label) = label {
        row.addView_inGravity(label, NSStackViewGravity::Leading);
    }
    let gravity = if at_end {
        NSStackViewGravity::Trailing
    } else {
        NSStackViewGravity::Leading
    };
    for view in views {
        row.addView_inGravity(view, gravity);
    }
    rows.addArrangedSubview(&row);
    activate(&[row
        .widthAnchor()
        .constraintEqualToAnchor(&rows.widthAnchor())]);
    row
}

/// Push buttons and menus, which have a border, unlike checkboxes.
fn only_buttons(views: &[&NSView]) -> bool {
    views.iter().all(|view| {
        view.downcast_ref::<NSButton>()
            .is_some_and(NSButton::isBordered)
    })
}

fn wrapped(
    label: Option<&NSView>,
    views: &[&NSView],
    mtm: MainThreadMarker,
) -> Option<Retained<NSStackView>> {
    // One view has nothing to share a line with.
    if views.len() < 2 {
        return None;
    }
    let taken = label.map_or(0.0, |label| label.fittingSize().width + SPACING);
    let widths: Vec<_> = views.iter().map(|view| view.fittingSize().width).collect();
    let lines = lines(&widths, SPACING, NARROWEST_ROW - taken);
    if lines.len() < 2 {
        return None;
    }
    let column = column(mtm);
    // Each line ends where the row does.
    column.setAlignment(NSLayoutAttribute::Trailing);
    for line in lines {
        let stack = NSStackView::new(mtm);
        stack.setSpacing(SPACING);
        for view in &views[line] {
            stack.addArrangedSubview(view);
        }
        column.addArrangedSubview(&stack);
    }
    Some(column)
}

/// Which views of `widths` share a line of `available`, filling each line in
/// turn. A view wider than a line has one of its own.
fn lines(widths: &[f64], spacing: f64, available: f64) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let (mut start, mut used) = (0, 0.0);
    for (index, &width) in widths.iter().enumerate() {
        if index > start && used + spacing + width > available {
            lines.push(start..index);
            start = index;
        }
        used = if index == start {
            width
        } else {
            used + spacing + width
        };
    }
    if start < widths.len() {
        lines.push(start..widths.len());
    }
    lines
}

fn activate(pins: &[Retained<NSLayoutConstraint>]) {
    for pin in pins {
        pin.setActive(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_fill_a_line_and_the_rest_go_to_the_next() {
        let widths = [100.0, 100.0, 100.0];

        assert_eq!(
            lines(&widths, 10.0, 320.0),
            std::iter::once(0..3).collect::<Vec<_>>()
        );
        assert_eq!(lines(&widths, 10.0, 319.0), [0..2, 2..3]);
        assert_eq!(lines(&widths, 10.0, 100.0), [0..1, 1..2, 2..3]);
    }

    #[test]
    fn a_view_wider_than_a_line_is_on_its_own() {
        assert_eq!(lines(&[500.0, 10.0, 10.0], 8.0, 100.0), [0..1, 1..3]);
        assert_eq!(lines(&[], 8.0, 100.0), []);
    }
}
