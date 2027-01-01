//! Whether an app fills a screen. macOS has no call that answers this for
//! every kind of full screen.

use objc2::MainThreadMarker;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSApplication, NSApplicationPresentationOptions, NSScreen};
use objc2_core_graphics::{
    CGWindowListCopyWindowInfo, CGWindowListOption, kCGNullWindowID, kCGWindowBounds,
    kCGWindowLayer, kCGWindowOwnerPID,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSRect, ns_string};

/// A rectangle in the coordinates of the window list, which start at the top
/// left of the primary screen.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Area {
    /// `frame` counts from the bottom left of a primary screen that is
    /// `primary_height` high.
    fn of_screen(frame: NSRect, primary_height: f64) -> Self {
        Self {
            x: frame.origin.x,
            y: primary_height - frame.origin.y - frame.size.height,
            width: frame.size.width,
            height: frame.size.height,
        }
    }

    // A maximized window leaves the menu bar out, so only an exact cover
    // counts.
    fn covers_exactly(self, screen: Self) -> bool {
        let close = |a: f64, b: f64| (a - b).abs() < 0.5;
        close(self.x, screen.x)
            && close(self.y, screen.y)
            && close(self.width, screen.width)
            && close(self.height, screen.height)
    }
}

/// Whether the app in front is in full screen, or a window of another app
/// covers a whole screen.
pub fn any(mtm: MainThreadMarker) -> bool {
    let options = NSApplication::sharedApplication(mtm).currentSystemPresentationOptions();
    options.contains(NSApplicationPresentationOptions::FullScreen) || a_window_covers_a_screen(mtm)
}

/// Reads only the frame, layer and owner of the windows, which needs no
/// permission to record the screen.
fn a_window_covers_a_screen(mtm: MainThreadMarker) -> bool {
    let frames: Vec<NSRect> = NSScreen::screens(mtm)
        .iter()
        .map(|screen| screen.frame())
        .collect();
    let Some(primary) = frames.first() else {
        return false;
    };
    let primary_height = primary.size.height;
    let screens: Vec<Area> = frames
        .iter()
        .map(|&frame| Area::of_screen(frame, primary_height))
        .collect();
    let on_screen =
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(windows) = CGWindowListCopyWindowInfo(on_screen, kCGNullWindowID) else {
        return false;
    };
    let windows: &AnyObject = (*windows).as_ref();
    let Some(windows) = windows.downcast_ref::<NSArray>() else {
        return false;
    };
    let own = i64::from(std::process::id());
    windows.iter().any(|window| {
        window
            .downcast_ref::<NSDictionary>()
            .and_then(|window| other_app_window(window, own))
            .is_some_and(|area| screens.iter().any(|&screen| area.covers_exactly(screen)))
    })
}

/// The area of an ordinary window of another process.
fn other_app_window(window: &NSDictionary, own: i64) -> Option<Area> {
    // SAFETY: the keys are constants that Core Graphics initialises before any
    // code of the process runs.
    let (layer, owner, bounds) = unsafe { (kCGWindowLayer, kCGWindowOwnerPID, kCGWindowBounds) };
    let number = |key: &AnyObject| {
        let value = window.objectForKey(key)?;
        Some(value.downcast_ref::<NSNumber>()?.as_i64())
    };
    if number(layer.as_ref())? != 0 || number(owner.as_ref())? == own {
        return None;
    }
    let bounds = window.objectForKey(bounds.as_ref())?;
    let bounds = bounds.downcast_ref::<NSDictionary>()?;
    let side = |key: &AnyObject| {
        let value = bounds.objectForKey(key)?;
        Some(value.downcast_ref::<NSNumber>()?.as_f64())
    };
    Some(Area {
        x: side(ns_string!("X"))?,
        y: side(ns_string!("Y"))?,
        width: side(ns_string!("Width"))?,
        height: side(ns_string!("Height"))?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::{NSPoint, NSSize};

    fn frame(x: f64, y: f64, width: f64, height: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
    }

    fn area(x: f64, y: f64, width: f64, height: f64) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_screen_is_measured_from_the_top_of_the_primary_one() {
        assert_eq!(
            Area::of_screen(frame(0.0, 0.0, 1440.0, 900.0), 900.0),
            area(0.0, 0.0, 1440.0, 900.0)
        );
        assert_eq!(
            Area::of_screen(frame(1440.0, -180.0, 1920.0, 1080.0), 900.0),
            area(1440.0, 0.0, 1920.0, 1080.0)
        );
    }

    #[test]
    fn a_maximized_window_does_not_cover_the_screen() {
        let screen = area(0.0, 0.0, 1440.0, 900.0);

        assert!(screen.covers_exactly(screen));
        assert!(!area(0.0, 25.0, 1440.0, 875.0).covers_exactly(screen));
    }
}
