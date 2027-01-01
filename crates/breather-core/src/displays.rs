use crate::config::ScreenScope;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    pub id: u32,
    pub frame: Frame,
    /// The one the user is working on.
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Overlay {
    pub display: u32,
    pub frame: Frame,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OverlayChange {
    Open(Overlay),
    Move(Overlay),
    Close { display: u32 },
}

/// What turns the `open` overlays into the ones a break with `scope` needs on
/// `displays`. With `ScreenScope::Active` an overlay stays on its display even
/// when another one becomes active.
pub fn reconcile(open: &[Overlay], displays: &[Display], scope: ScreenScope) -> Vec<OverlayChange> {
    let covered = |display: &Display| open.iter().any(|overlay| overlay.display == display.id);
    let wanted: Vec<&Display> = match scope {
        ScreenScope::All => displays.iter().collect(),
        ScreenScope::Active => displays
            .iter()
            .find(|display| covered(display))
            .or_else(|| displays.iter().find(|display| display.active))
            .or_else(|| displays.first())
            .into_iter()
            .collect(),
    };

    let closed = open
        .iter()
        .filter(|overlay| !wanted.iter().any(|display| display.id == overlay.display))
        .map(|overlay| OverlayChange::Close {
            display: overlay.display,
        });
    let changed = wanted.iter().filter_map(|display| {
        let target = Overlay {
            display: display.id,
            frame: display.frame,
        };
        match open.iter().find(|overlay| overlay.display == display.id) {
            None => Some(OverlayChange::Open(target)),
            Some(overlay) if overlay.frame != display.frame => Some(OverlayChange::Move(target)),
            Some(_) => None,
        }
    });
    closed.chain(changed).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(x: f64) -> Frame {
        Frame {
            x,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        }
    }

    fn display(id: u32, x: f64, active: bool) -> Display {
        Display {
            id,
            frame: frame(x),
            active,
        }
    }

    fn overlay(display: u32, x: f64) -> Overlay {
        Overlay {
            display,
            frame: frame(x),
        }
    }

    #[test]
    fn all_screens_follow_plugging_unplugging_and_moving() {
        let displays = [display(1, 0.0, true), display(3, 1920.0, false)];
        let open = [overlay(1, 100.0), overlay(2, 1920.0)];

        assert_eq!(
            reconcile(&open, &displays, ScreenScope::All),
            [
                OverlayChange::Close { display: 2 },
                OverlayChange::Move(overlay(1, 0.0)),
                OverlayChange::Open(overlay(3, 1920.0)),
            ]
        );
        assert_eq!(
            reconcile(
                &[overlay(1, 0.0), overlay(3, 1920.0)],
                &displays,
                ScreenScope::All
            ),
            []
        );
    }

    #[test]
    fn the_active_screen_gets_the_only_overlay_and_keeps_it() {
        let displays = [display(1, 0.0, false), display(2, 1920.0, true)];
        let scope = ScreenScope::Active;

        assert_eq!(
            reconcile(&[], &displays, scope),
            [OverlayChange::Open(overlay(2, 1920.0))]
        );
        assert_eq!(reconcile(&[overlay(1, 0.0)], &displays, scope), []);
        assert_eq!(
            reconcile(&[overlay(3, 0.0)], &displays, scope),
            [
                OverlayChange::Close { display: 3 },
                OverlayChange::Open(overlay(2, 1920.0)),
            ]
        );
    }

    #[test]
    fn without_an_active_flag_the_first_screen_is_used_and_none_closes_all() {
        let displays = [display(5, 0.0, false)];

        assert_eq!(
            reconcile(&[], &displays, ScreenScope::Active),
            [OverlayChange::Open(overlay(5, 0.0))]
        );
        assert_eq!(
            reconcile(&[overlay(5, 0.0)], &[], ScreenScope::All),
            [OverlayChange::Close { display: 5 }]
        );
    }
}
