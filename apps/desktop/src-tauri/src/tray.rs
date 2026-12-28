use crate::donut;
use crate::hud;
use crate::i18n::{self, Lang};
use crate::platform;
use aiusage_core::{Level, SnapshotDTO};
use std::sync::{Mutex, PoisonError};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};

const TEMPLATE: bool = cfg!(target_os = "macos");

pub struct Tray {
    icon: TrayIcon<Wry>,
    pin: CheckMenuItem<Wry>,
    protect: CheckMenuItem<Wry>,
    shown: Mutex<(Option<(u32, Level)>, String)>,
}

type Top = Option<(f64, Level)>;

fn image(top: Top) -> Image<'static> {
    let (fill, track) = if TEMPLATE {
        ([0, 0, 0, 255], [0, 0, 0, 90])
    } else {
        (
            donut::color(top.map_or(Level::Normal, |(_, l)| l)),
            [142, 142, 147, 150],
        )
    };
    Image::new_owned(
        donut::render(top.map(|(p, _)| p), fill, track),
        donut::SIZE,
        donut::SIZE,
    )
}

pub fn summary(lang: Lang, snaps: &[SnapshotDTO]) -> (Top, String) {
    let mut top: Top = None;
    let mut lines = vec!["AIUsageHUD".to_string()];
    for h in snaps.iter().filter_map(|s| s.headline.as_ref()) {
        if top.is_none_or(|(p, _)| h.percent > p) {
            top = Some((h.percent, h.level));
        }
        lines.push(format!("{} {} {:.0}%", h.name, h.label, h.percent));
    }
    if top.is_none() {
        lines.push(i18n::text(lang, "tray.empty"));
    }
    (top, lines.join("\n"))
}
pub fn build(app: &AppHandle, lang: Lang, pinned: bool) -> tauri::Result<Tray> {
    let t = |key: &str| i18n::text(lang, key);
    let toggle = MenuItem::with_id(app, "toggle", t("tray.toggle"), true, None::<&str>)?;
    let pin = CheckMenuItem::with_id(app, "pin", t("tray.pin"), true, pinned, None::<&str>)?;
    let protect = CheckMenuItem::with_id(
        app,
        "protect",
        t("tray.protect"),
        platform::content_protection_supported(),
        false,
        None::<&str>,
    )?;
    let refresh = MenuItem::with_id(app, "refresh", t("tray.refresh"), true, None::<&str>)?;
    let reset = MenuItem::with_id(app, "reset", t("tray.reset"), true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", t("tray.quit"), true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &toggle,
            &pin,
            &protect,
            &PredefinedMenuItem::separator(app)?,
            &refresh,
            &reset,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    let (top, tip) = summary(lang, &[]);
    let icon = TrayIconBuilder::with_id("main")
        .icon(image(top))
        .icon_as_template(TEMPLATE)
        .tooltip(&tip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| hud::menu_action(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                hud::toggle(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(Tray {
        icon,
        pin,
        protect,
        shown: Mutex::new((None, tip)),
    })
}

impl Tray {
    pub fn update(&self, lang: Lang, snaps: &[SnapshotDTO]) {
        let (top, tip) = summary(lang, snaps);
        let key = top.map(|(p, l)| (p.round().clamp(0.0, 100.0) as u32, l));
        let mut shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
        if shown.0 != key {
            let _ = self.icon.set_icon(Some(image(top)));
            if TEMPLATE {
                let _ = self.icon.set_icon_as_template(true);
            }
            shown.0 = key;
        }
        if shown.1 != tip {
            let _ = self.icon.set_tooltip(Some(&tip));
            shown.1 = tip;
        }
    }

    pub fn pinned(&self) -> bool {
        self.pin.is_checked().unwrap_or(true)
    }

    pub fn set_pinned(&self, on: bool) {
        let _ = self.pin.set_checked(on);
    }

    pub fn protected(&self) -> bool {
        self.protect.is_checked().unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiusage_core::{ProviderId, Slot, Thresholds, UsageWindow, decorate};

    #[test]
    fn summary_lists_the_tightest_limit_per_tool() {
        let mut claude = SnapshotDTO::ok(ProviderId::Claude, 0);
        claude.five_hour = Some(UsageWindow::new(42.0, None));
        claude.seven_day = Some(UsageWindow::new(28.0, None));
        let mut ag = SnapshotDTO::ok(ProviderId::Antigravity, 0);
        ag.slots = vec![
            Slot {
                group: "Gemini Models".into(),
                five_hour: Some(UsageWindow::new(10.0, None)),
                seven_day: Some(UsageWindow::new(20.0, None)),
            },
            Slot {
                group: "Claude and GPT models".into(),
                five_hour: Some(UsageWindow::new(91.0, None)),
                seven_day: None,
            },
        ];
        let mut kiro = SnapshotDTO::ok(ProviderId::Kiro, 0);
        kiro.monthly = Some(UsageWindow::new(29.9, None));
        let mut snaps = [claude, ag, kiro];
        for s in &mut snaps {
            decorate(s, Thresholds::default());
        }
        let (top, tip) = summary(Lang::En, &snaps);
        assert_eq!(top, Some((91.0, Level::Danger)));
        assert_eq!(tip, "AIUsageHUD\nClaude 5h 42%\nAG·3P 5h 91%\nKiro Mo 30%");
        let (none, empty) = summary(Lang::Ko, &[]);
        assert_eq!(none, None);
        assert_eq!(empty, "AIUsageHUD\n아직 사용량이 없습니다");
    }
}
