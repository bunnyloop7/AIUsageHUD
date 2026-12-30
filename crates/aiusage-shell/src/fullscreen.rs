use crate::placement::Rect;

#[derive(Clone, Copy, Debug)]
pub struct Foreground<'a> {
    pub class: &'a str,
    pub own: bool,
    pub visible: bool,
    pub minimized: bool,
    pub maximized_with_caption: bool,
    pub rect: Rect,
}

const PASSING: [&str; 7] = [
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "MultitaskingViewFrame",
    "XamlExplorerHostIslandWindow",
    "ForegroundStaging",
];
const DESKTOP: [&str; 2] = ["Progman", "WorkerW"];

pub fn verdict(fg: &Foreground, monitor: Rect) -> Option<bool> {
    if fg.own || !fg.visible || PASSING.contains(&fg.class) {
        return None;
    }
    let ordinary = fg.minimized || fg.maximized_with_caption || DESKTOP.contains(&fg.class);
    Some(!ordinary && covers(fg.rect, monitor))
}

fn covers(window: Rect, monitor: Rect) -> bool {
    let end = |start: i32, len: u32| i64::from(start) + i64::from(len);
    monitor.w > 0
        && monitor.h > 0
        && window.x <= monitor.x
        && window.y <= monitor.y
        && end(window.x, window.w) >= end(monitor.x, monitor.w)
        && end(window.y, window.h) >= end(monitor.y, monitor.h)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Hide,
    Restore,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AutoHide {
    covered: bool,
    held: bool,
    allowed: bool,
}

impl AutoHide {
    pub fn observe(&mut self, covered: bool, visible: bool) -> Option<Turn> {
        self.covered = covered;
        if !covered {
            self.allowed = false;
            return std::mem::take(&mut self.held).then_some(Turn::Restore);
        }
        if self.allowed || !visible {
            return None;
        }
        self.held = true;
        Some(Turn::Hide)
    }

    pub fn shown_by_user(&mut self) {
        self.held = false;
        self.allowed = self.covered;
    }

    pub fn hidden_by_user(&mut self) {
        self.held = false;
    }

    pub fn release(&mut self) -> Option<Turn> {
        std::mem::take(self).held.then_some(Turn::Restore)
    }

    pub fn holding(&self) -> bool {
        self.held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        x: 0,
        y: 0,
        w: 1920,
        h: 1080,
    };

    fn app(rect: Rect) -> Foreground<'static> {
        Foreground {
            class: "Chrome_WidgetWin_1",
            own: false,
            visible: true,
            minimized: false,
            maximized_with_caption: false,
            rect,
        }
    }

    #[test]
    fn only_a_window_covering_the_whole_monitor_is_fullscreen() {
        assert_eq!(verdict(&app(SCREEN), SCREEN), Some(true));
        let bleeding = Rect {
            x: -8,
            y: -8,
            w: 1936,
            h: 1096,
        };
        assert_eq!(verdict(&app(bleeding), SCREEN), Some(true));
        let above_taskbar = Rect {
            h: 1032,
            ..bleeding
        };
        assert_eq!(verdict(&app(above_taskbar), SCREEN), Some(false));
        let short = Rect { w: 1919, ..SCREEN };
        assert_eq!(verdict(&app(short), SCREEN), Some(false));
    }

    #[test]
    fn a_fullscreen_window_on_another_monitor_does_not_count() {
        let other = Rect { x: 1920, ..SCREEN };
        assert_eq!(verdict(&app(other), SCREEN), Some(false));
        assert_eq!(verdict(&app(SCREEN), other), Some(false));
    }

    #[test]
    fn a_maximized_or_minimized_window_is_not_fullscreen() {
        let bleeding = Rect {
            x: -8,
            y: -8,
            w: 1936,
            h: 1096,
        };
        let maximized = Foreground {
            maximized_with_caption: true,
            ..app(bleeding)
        };
        assert_eq!(verdict(&maximized, SCREEN), Some(false));
        let minimized = Foreground {
            minimized: true,
            ..app(SCREEN)
        };
        assert_eq!(verdict(&minimized, SCREEN), Some(false));
    }

    #[test]
    fn the_desktop_is_never_fullscreen() {
        for class in ["Progman", "WorkerW"] {
            let desktop = Foreground {
                class,
                ..app(SCREEN)
            };
            assert_eq!(verdict(&desktop, SCREEN), Some(false), "{class}");
        }
    }

    #[test]
    fn the_taskbar_switchers_and_own_windows_leave_the_last_answer() {
        for class in [
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
            "NotifyIconOverflowWindow",
            "TopLevelWindowForOverflowXamlIsland",
            "MultitaskingViewFrame",
            "XamlExplorerHostIslandWindow",
            "ForegroundStaging",
        ] {
            let passing = Foreground {
                class,
                ..app(SCREEN)
            };
            assert_eq!(verdict(&passing, SCREEN), None, "{class}");
        }
        let own = Foreground {
            own: true,
            ..app(SCREEN)
        };
        assert_eq!(verdict(&own, SCREEN), None);
        let unseen = Foreground {
            visible: false,
            ..app(SCREEN)
        };
        assert_eq!(verdict(&unseen, SCREEN), None);
    }

    #[test]
    fn a_shown_hud_hides_for_fullscreen_and_comes_back_once() {
        let mut auto = AutoHide::default();
        assert_eq!(auto.observe(false, true), None);
        assert_eq!(auto.observe(true, true), Some(Turn::Hide));
        assert!(auto.holding());
        assert_eq!(auto.observe(true, false), None);
        assert_eq!(auto.observe(false, false), Some(Turn::Restore));
        assert!(!auto.holding());
        assert_eq!(auto.observe(false, true), None);
    }

    #[test]
    fn a_hud_the_user_hid_stays_hidden() {
        let mut auto = AutoHide::default();
        auto.hidden_by_user();
        assert_eq!(auto.observe(true, false), None);
        assert_eq!(auto.observe(false, false), None);
    }

    #[test]
    fn showing_during_fullscreen_wins_until_fullscreen_ends() {
        let mut auto = AutoHide::default();
        assert_eq!(auto.observe(true, true), Some(Turn::Hide));
        auto.shown_by_user();
        assert!(!auto.holding());
        assert_eq!(auto.observe(true, true), None);
        assert_eq!(auto.observe(false, true), None);
        assert_eq!(auto.observe(true, true), Some(Turn::Hide));
    }

    #[test]
    fn hiding_after_an_override_is_remembered() {
        let mut auto = AutoHide::default();
        assert_eq!(auto.observe(true, true), Some(Turn::Hide));
        auto.shown_by_user();
        auto.hidden_by_user();
        assert_eq!(auto.observe(true, false), None);
        assert_eq!(auto.observe(false, false), None);
    }

    #[test]
    fn turning_the_setting_off_returns_only_what_it_hid() {
        let mut auto = AutoHide::default();
        assert_eq!(auto.release(), None);
        assert_eq!(auto.observe(true, true), Some(Turn::Hide));
        assert_eq!(auto.release(), Some(Turn::Restore));
        assert_eq!(auto.release(), None);
        auto.hidden_by_user();
        assert_eq!(auto.observe(true, false), None);
        assert_eq!(auto.release(), None);
    }
}
