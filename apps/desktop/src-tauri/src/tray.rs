use crate::hud;
use crate::platform;
use aiusage_core::summary::percent_number;
use aiusage_core::{AlertKind, HudConfig, Level, SnapshotDTO, Status};
use aiusage_shell::donut;
use aiusage_shell::i18n::{self, Lang};
use std::sync::{Mutex, PoisonError};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};

const TEMPLATE: bool = cfg!(target_os = "macos");
const TIP_LIMIT: usize = 127;

pub struct Tray {
    icon: TrayIcon<Wry>,
    pin: CheckMenuItem<Wry>,
    protect: CheckMenuItem<Wry>,
    ghost: CheckMenuItem<Wry>,
    lock: CheckMenuItem<Wry>,
    clear: MenuItem<Wry>,
    items: Vec<(MenuItem<Wry>, &'static str)>,
    lang: Mutex<Lang>,
    shown: Mutex<(Mark, String)>,
}

const ITEMS: [(&str, &str); 5] = [
    ("toggle", "tray.toggle"),
    ("settings", "tray.settings"),
    ("refresh", "tray.refresh"),
    ("reset", "tray.reset"),
    ("quit", "tray.quit"),
];

type Top = Option<(f64, Level)>;
type Mark = (Option<(u32, Level)>, Option<AlertKind>);

const RECOVERED: [u8; 4] = [34, 197, 94, 255];

fn image(top: Top, badge: Option<AlertKind>) -> Image<'static> {
    let (fill, track) = if TEMPLATE {
        ([0, 0, 0, 255], [0, 0, 0, 90])
    } else {
        (
            donut::color(top.map_or(Level::Normal, |(_, l)| l)),
            [142, 142, 147, 150],
        )
    };
    let mut rgba = donut::render(top.map(|(p, _)| p), fill, track);
    if let Some(kind) = badge {
        let color = match kind {
            _ if TEMPLATE => fill,
            AlertKind::Limit => donut::color(Level::Danger),
            AlertKind::Recovered => RECOVERED,
        };
        donut::badge(&mut rgba, color);
    }
    Image::new_owned(rgba, donut::SIZE, donut::SIZE)
}

fn current(s: &SnapshotDTO) -> bool {
    s.status == Status::Ok && !s.stale && !s.locked
}

fn tooltip(lang: Lang, snaps: &[SnapshotDTO], compact: bool) -> String {
    let t = |key: &str| {
        let suffix = if compact { ".short" } else { "" };
        i18n::text(lang, &format!("{key}{suffix}"))
    };
    let separator = if compact { " " } else { " · " };
    let mut lines = vec!["AIUsageHUD".to_string()];
    let mut known = false;
    for (s, h) in snaps
        .iter()
        .filter_map(|s| s.headline.as_ref().map(|h| (s, h)))
    {
        known |= current(s);
        let name = if compact { &h.short } else { &h.name };
        let mut line = format!("{name} {} {}%", h.label, percent_number(h.percent));
        let stale = (!current(s)).then_some("tray.stale");
        let alert = s.alert.map(|kind| match kind {
            AlertKind::Limit => "tray.alert.limit",
            AlertKind::Recovered => "tray.alert.recovered",
        });
        for key in stale.into_iter().chain(alert) {
            line = format!("{line}{separator}{}", t(key));
        }
        lines.push(line);
    }
    if lines.len() == 1 {
        lines.push(i18n::text(lang, "tray.empty"));
    } else if !known {
        lines.insert(1, t("tray.unknown"));
    }
    lines.join("\n")
}

pub fn summary(lang: Lang, snaps: &[SnapshotDTO]) -> (Top, String) {
    let mut top: Top = None;
    for h in snaps
        .iter()
        .filter(|s| current(s))
        .filter_map(|s| s.headline.as_ref())
    {
        if top.is_none_or(|(p, _)| h.percent > p) {
            top = Some((h.percent, h.level));
        }
    }
    let mut tip = tooltip(lang, snaps, false);
    if tip.encode_utf16().count() > TIP_LIMIT {
        tip = tooltip(lang, snaps, true);
    }
    (top, tip)
}

pub fn badge(snaps: &[SnapshotDTO]) -> Option<AlertKind> {
    let mut alerts = snaps.iter().filter_map(|s| s.alert);
    let first = alerts.next()?;
    if first == AlertKind::Limit || alerts.any(|k| k == AlertKind::Limit) {
        Some(AlertKind::Limit)
    } else {
        Some(first)
    }
}

pub fn build(app: &AppHandle, lang: Lang, config: &HudConfig) -> tauri::Result<Tray> {
    let t = |key: &str| i18n::text(lang, key);
    let mut items = Vec::new();
    for (id, key) in ITEMS {
        items.push((MenuItem::with_id(app, id, t(key), true, None::<&str>)?, key));
    }
    let pin = CheckMenuItem::with_id(app, "pin", t("tray.pin"), true, config.pinned, None::<&str>)?;
    let protect = CheckMenuItem::with_id(
        app,
        "protect",
        t("tray.protect"),
        platform::content_protection_supported(),
        config.content_protection,
        None::<&str>,
    )?;
    let ghost = CheckMenuItem::with_id(
        app,
        "clickThrough",
        t("tray.clickThrough"),
        true,
        config.click_through,
        None::<&str>,
    )?;
    let lock = CheckMenuItem::with_id(
        app,
        "lockPosition",
        t("tray.lockPosition"),
        true,
        config.lock_position,
        None::<&str>,
    )?;
    let clear = MenuItem::with_id(
        app,
        "clearAlerts",
        t("tray.clearAlerts"),
        false,
        None::<&str>,
    )?;
    let [toggle, settings, refresh, reset, quit] = [0, 1, 2, 3, 4].map(|i| &items[i].0);
    let menu = Menu::with_items(
        app,
        &[
            toggle,
            settings,
            &pin,
            &protect,
            &ghost,
            &lock,
            &PredefinedMenuItem::separator(app)?,
            &clear,
            refresh,
            reset,
            &PredefinedMenuItem::separator(app)?,
            quit,
        ],
    )?;
    let (top, tip) = summary(lang, &[]);
    let icon = TrayIconBuilder::with_id("main")
        .icon(image(top, None))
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
    #[cfg(windows)]
    {
        let handle = app.clone();
        icon.with_inner_tray_icon(move |icon| {
            platform::watch_balloon_click(icon.window_handle(), move || hud::show(&handle));
        })?;
    }
    Ok(Tray {
        icon,
        pin,
        protect,
        ghost,
        lock,
        clear,
        items,
        lang: Mutex::new(lang),
        shown: Mutex::new(((None, None), tip)),
    })
}

impl Tray {
    pub fn update(&self, lang: Lang, snaps: &[SnapshotDTO]) {
        let (top, tip) = summary(lang, snaps);
        let mark = badge(snaps);
        let key = (
            top.map(|(p, l)| (p.round().clamp(0.0, 100.0) as u32, l)),
            mark,
        );
        let mut shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
        if shown.0 != key {
            let _ = self.icon.set_icon(Some(image(top, mark)));
            let _ = self.clear.set_enabled(mark.is_some());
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

    pub fn sync(&self, lang: Lang, config: &HudConfig) {
        let _ = self.pin.set_checked(config.pinned);
        let _ = self.protect.set_checked(config.content_protection);
        let _ = self.ghost.set_checked(config.click_through);
        let _ = self.lock.set_checked(config.lock_position);
        let mut current = self.lang.lock().unwrap_or_else(PoisonError::into_inner);
        if *current != lang {
            *current = lang;
            for (item, key) in &self.items {
                let _ = item.set_text(i18n::text(lang, key));
            }
            let _ = self.pin.set_text(i18n::text(lang, "tray.pin"));
            let _ = self.protect.set_text(i18n::text(lang, "tray.protect"));
            let _ = self.ghost.set_text(i18n::text(lang, "tray.clickThrough"));
            let _ = self.lock.set_text(i18n::text(lang, "tray.lockPosition"));
            let _ = self.clear.set_text(i18n::text(lang, "tray.clearAlerts"));
        }
    }

    #[cfg(windows)]
    pub fn notify(&self, title: &str, body: &str) -> bool {
        let (title, body) = (title.to_string(), body.to_string());
        self.icon
            .with_inner_tray_icon(move |icon| {
                platform::balloon(icon.window_handle(), &title, &body)
            })
            .unwrap_or(false)
    }

    #[cfg(not(windows))]
    pub fn notify(&self, _title: &str, _body: &str) -> bool {
        false
    }

    pub fn protected(&self) -> bool {
        self.protect.is_checked().unwrap_or(false)
    }

    pub fn click_through(&self) -> bool {
        self.ghost.is_checked().unwrap_or(false)
    }

    pub fn lock_position(&self) -> bool {
        self.lock.is_checked().unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiusage_core::{Look, Pace, ProviderId, Slot, Status, UsageWindow, decorate};

    #[test]
    fn alerts_mark_the_badge_and_name_the_tool_in_the_tooltip() {
        let mut snaps = [
            SnapshotDTO::ok(ProviderId::Claude, 0),
            SnapshotDTO::ok(ProviderId::Codex, 0),
        ];
        for s in &mut snaps {
            s.five_hour = Some(UsageWindow::new(1.0, None));
            decorate(s, Look::default(), &Pace::default(), 0);
        }
        assert_eq!(badge(&snaps), None);
        snaps[1].alert = Some(AlertKind::Recovered);
        assert_eq!(badge(&snaps), Some(AlertKind::Recovered));
        snaps[0].alert = Some(AlertKind::Limit);
        assert_eq!(badge(&snaps), Some(AlertKind::Limit));
        assert_eq!(
            summary(Lang::En, &snaps).1,
            "AIUsageHUD\nClaude 5h 1% · limit warning\nCodex 5h 1% · reset"
        );
        let plain = image(summary(Lang::En, &snaps).0, None);
        assert_ne!(
            image(summary(Lang::En, &snaps).0, badge(&snaps)).rgba(),
            plain.rgba()
        );
    }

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
            decorate(s, Look::default(), &Pace::default(), 0);
        }
        let (top, tip) = summary(Lang::En, &snaps);
        assert_eq!(top, Some((91.0, Level::Danger)));
        assert_eq!(tip, "AIUsageHUD\nClaude 5h 42%\nAG·3P 5h 91%\nKiro Mo 30%");
        let (none, empty) = summary(Lang::Ko, &[]);
        assert_eq!(none, None);
        assert_eq!(empty, "AIUsageHUD\n아직 사용량이 없습니다");
    }

    fn five_hour(provider: ProviderId, percent: f64, stale: bool) -> SnapshotDTO {
        let mut s = SnapshotDTO::ok(provider, 0);
        s.five_hour = Some(UsageWindow::new(percent, None));
        s.stale = stale;
        decorate(&mut s, Look::default(), &Pace::default(), 0);
        s
    }

    #[test]
    fn only_current_observations_drive_the_gauge() {
        let mut snaps = [
            five_hour(ProviderId::Claude, 99.0, true),
            five_hour(ProviderId::Codex, 42.0, false),
        ];
        let (top, tip) = summary(Lang::En, &snaps);
        assert_eq!(top, Some((42.0, Level::Normal)));
        assert_eq!(tip, "AIUsageHUD\nClaude 5h 99% · stale\nCodex 5h 42%");
        assert_eq!(
            summary(Lang::Ko, &snaps).1,
            "AIUsageHUD\nClaude 5h 99% · 오래됨\nCodex 5h 42%"
        );

        snaps[0].stale = false;
        snaps[0].locked = true;
        assert_eq!(summary(Lang::En, &snaps), (top, tip.clone()));
        snaps[0].locked = false;
        snaps[0].status = Status::Error;
        assert_eq!(summary(Lang::En, &snaps), (top, tip));

        snaps[0].status = Status::Ok;
        let (top, tip) = summary(Lang::En, &snaps);
        assert_eq!(top, Some((99.0, Level::Danger)));
        assert_eq!(tip, "AIUsageHUD\nClaude 5h 99%\nCodex 5h 42%");
    }

    #[test]
    fn all_stale_leaves_the_gauge_unknown() {
        let snaps = [five_hour(ProviderId::Claude, 99.0, true)];
        let (top, tip) = summary(Lang::En, &snaps);
        assert_eq!(top, None);
        assert_eq!(
            tip,
            "AIUsageHUD\nCurrent usage unknown\nClaude 5h 99% · stale"
        );
        assert_eq!(
            summary(Lang::Ko, &snaps).1,
            "AIUsageHUD\n현재 사용량 미상\nClaude 5h 99% · 오래됨"
        );
        assert_eq!(image(top, None).rgba(), image(None, None).rgba());
    }

    #[test]
    fn long_tooltips_fit_windows_without_losing_stale_marks() {
        let mut snaps = [
            ProviderId::Claude,
            ProviderId::Codex,
            ProviderId::Antigravity,
            ProviderId::Kiro,
            ProviderId::Opencode,
        ]
        .map(|id| {
            let mut s = five_hour(ProviderId::Claude, 100.0, false);
            s.provider = id;
            let h = s.headline.as_mut().unwrap();
            (h.name, h.short) = ("OpenCode".into(), "OC".into());
            s.stale = true;
            s.alert = Some(AlertKind::Limit);
            s
        });
        for alert in [AlertKind::Limit, AlertKind::Recovered] {
            for s in &mut snaps {
                s.alert = Some(alert);
            }
            for (lang, mark) in [(Lang::Ko, "오래됨"), (Lang::En, "old")] {
                let tip = summary(lang, &snaps).1;
                assert!(tip.encode_utf16().count() <= TIP_LIMIT, "{tip}");
                let rows: Vec<_> = tip.lines().filter(|l| l.contains('%')).collect();
                assert_eq!(rows.len(), 5, "{tip}");
                assert!(rows.iter().all(|l| l.contains(mark)), "{tip}");
            }
        }
    }

    #[test]
    fn tooltips_never_round_a_partial_limit_to_an_end() {
        for (used, shown) in [
            (0.0, "0%"),
            (0.4, "<1%"),
            (0.9, "<1%"),
            (1.0, "1%"),
            (42.5, "43%"),
            (99.0, "99%"),
            (99.6, ">99%"),
            (100.0, "100%"),
        ] {
            let snaps = [five_hour(ProviderId::Codex, used, false)];
            let (top, tip) = summary(Lang::En, &snaps);
            assert_eq!(tip, format!("AIUsageHUD\nCodex 5h {shown}"));
            assert_eq!(top.map(|(p, _)| p), Some(used));
        }
    }
}
