//! The rounded box around the rows of a group, and how a row is laid out.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSBox, NSBoxType, NSColor, NSLayoutConstraint, NSStackView, NSStackViewGravity,
    NSTitlePosition, NSView,
};

use super::form::column;

const CORNER_RADIUS: f64 = 8.0;
const BORDER_WIDTH: f64 = 1.0;
const PADDING: f64 = 12.0;
const SPACING: f64 = 8.0;

/// A new box at the end of `page`, as wide as the page. Returns the column
/// that takes its rows.
pub fn open(page: &NSStackView, mtm: MainThreadMarker) -> Retained<NSStackView> {
    let container = NSView::new(mtm);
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
    rows
}

/// A row at the end of `rows`: `label` at its start and `views` at its end.
/// Without a label the views start the row.
pub fn row(
    rows: &NSStackView,
    label: Option<&NSView>,
    views: &[&NSView],
    mtm: MainThreadMarker,
) -> Retained<NSStackView> {
    let row = NSStackView::new(mtm);
    row.setSpacing(SPACING);
    let gravity = match label {
        Some(label) => {
            row.addView_inGravity(label, NSStackViewGravity::Leading);
            NSStackViewGravity::Trailing
        }
        None => NSStackViewGravity::Leading,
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

fn activate(pins: &[Retained<NSLayoutConstraint>]) {
    for pin in pins {
        pin.setActive(true);
    }
}
