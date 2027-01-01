use crate::platform::{self, Accessibility, Material, Signal};
use crate::recover::{Loss, Recovery};
use crate::settings;
use crate::tray::Tray;
use aiusage_core::config::{Invalid, Language, Rejected};
use aiusage_core::providers::login_command;
use aiusage_core::{HudConfig, ProviderId, SnapshotDTO};
use aiusage_shell::fullscreen::{AutoHide, Turn};
use aiusage_shell::hub::{Cause, Change, Hub};
use aiusage_shell::i18n::Lang;
use aiusage_shell::notice::Notification;
use aiusage_shell::placement::{self, Anchor, Rect, Screen, Side};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, Manager, Monitor, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

pub const LABEL: &str = "hud";
const WIDTH: f64 = 264.0;
const START_HEIGHT: f64 = 140.0;
const MIN_SIDE: f64 = 20.0;
const MAX_SIDE: f64 = 640.0;
const CLOSE_WAIT: Duration = Duration::from_secs(5);
const CLOSE_STEP: Duration = Duration::from_millis(20);

#[derive(Clone, Copy)]
struct Frame {
    size: (f64, f64),
    text: f64,
    home: Option<(Anchor, Rect)>,
    side: Option<Side>,
    grab: Option<(f64, f64)>,
}

pub struct Shell {
    os_lang: Lang,
    pub material: Material,
    frame: Mutex<Frame>,
    shown: AtomicBool,
    auto_hide: Mutex<AutoHide>,
    shortcut_error: Mutex<Option<String>>,
    star: Mutex<Option<ProviderId>>,
    recovery: Mutex<Recovery>,
}

impl Shell {
    pub fn new(os_lang: Lang, material: Material) -> Shell {
        Shell {
            os_lang,
            material,
            frame: Mutex::new(Frame {
                size: (WIDTH, START_HEIGHT),
                text: 1.0,
                home: None,
                side: None,
                grab: None,
            }),
            shown: AtomicBool::new(false),
            auto_hide: Mutex::new(AutoHide::default()),
            shortcut_error: Mutex::new(None),
            star: Mutex::new(None),
            recovery: Mutex::new(Recovery::default()),
        }
    }

    fn frame(&self) -> MutexGuard<'_, Frame> {
        self.frame.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn auto_hide(&self) -> MutexGuard<'_, AutoHide> {
        self.auto_hide
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn recovery(&self) -> MutexGuard<'_, Recovery> {
        self.recovery.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn shortcut_error(&self) -> Option<String> {
        self.shortcut_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn lang(&self, config: &HudConfig) -> Lang {
        lang_for(self.os_lang, config.language)
    }
}

pub fn lang_for(os: Lang, chosen: Language) -> Lang {
    match chosen {
        Language::Ko => Lang::Ko,
        Language::En => Lang::En,
        Language::Auto => os,
    }
}

pub fn platform_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else {
        "windows"
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudState {
    lang: Lang,
    material: Material,
    platform: &'static str,
    providers: Vec<ProviderId>,
    snapshots: Vec<SnapshotDTO>,
    config: HudConfig,
    accessibility: Accessibility,
}

#[derive(Clone, Serialize)]
struct Lineup<'a> {
    providers: &'a [ProviderId],
    snapshots: &'a [SnapshotDTO],
}

#[derive(Clone, Serialize)]
struct ConfigEvent<'a> {
    lang: Lang,
    config: &'a HudConfig,
}

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LABEL)
}

fn screens(app: &AppHandle) -> Vec<Screen> {
    let monitors = app.available_monitors().unwrap_or_default();
    let primary = app.primary_monitor().ok().flatten();
    let ids = platform::monitor_ids();
    let raw: Vec<(Option<String>, String)> = monitors
        .iter()
        .map(|m| {
            let id = platform::match_key(m).and_then(|k| {
                ids.iter()
                    .find(|(mk, _)| *mk == k)
                    .map(|(_, id)| id.clone())
            });
            let s = m.scale_factor().max(0.1);
            let size = m.size();
            let work = platform::monitor_rect(m);
            let name = m.name().map_or("", String::as_str);
            let logical = (f64::from(size.width) / s, f64::from(size.height) / s);
            (id, placement::fallback_key(name, logical, (work.x, work.y)))
        })
        .collect();
    monitors
        .iter()
        .zip(placement::monitor_keys(&raw))
        .map(|(m, key)| Screen {
            key,
            ..area(m, primary.as_ref())
        })
        .collect()
}

fn area(m: &Monitor, primary: Option<&Monitor>) -> Screen {
    Screen {
        key: String::new(),
        work: platform::monitor_rect(m),
        unit: platform::screen_scale(m),
        primary: primary.is_some_and(|p| p.position() == m.position() && p.size() == m.size()),
    }
}

fn areas(app: &AppHandle) -> Vec<Screen> {
    let primary = app.primary_monitor().ok().flatten();
    app.available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| area(m, primary.as_ref()))
        .collect()
}

fn screen_of(screens: &[Screen], panel: Rect) -> Option<usize> {
    let areas: Vec<Rect> = screens.iter().map(|s| s.work).collect();
    placement::best_area(panel, &areas).or_else(|| screens.iter().position(|s| s.primary))
}

fn unit_of(window: &WebviewWindow, f: &Frame) -> f64 {
    platform::unit(window) * f.text
}

fn band(side: Option<Side>, unit: f64) -> Option<(Side, u32)> {
    side.map(|s| (s, placement::band_px(unit)))
}

fn panel_now(f: &Frame, unit: f64) -> Option<Rect> {
    let (anchor, work) = f.home?;
    Some(placement::shown(
        anchor,
        placement::size_px(f.size.0, f.size.1, unit),
        work,
    ))
}

fn window_of(f: &Frame, unit: f64) -> Option<Rect> {
    panel_now(f, unit).map(|panel| placement::window_rect(panel, band(f.side, unit)))
}

fn hover_side_of(f: &Frame, unit: f64) -> Option<Side> {
    let (_, work) = f.home?;
    Some(placement::hover_side(
        panel_now(f, unit)?,
        placement::band_px(unit),
        work,
    ))
}

fn room(f: &Frame, unit: f64) -> f64 {
    f.home
        .map_or(MAX_SIDE, |(_, work)| f64::from(work.w) / unit)
        .max(MIN_SIDE)
}

fn hovers(c: &HudConfig) -> bool {
    !c.pill && !c.click_through
}

fn movable(c: &HudConfig) -> bool {
    !c.click_through && !c.lock_position
}

fn snapping(c: &HudConfig, free: bool) -> bool {
    c.edge_snap && !free
}

fn ghosted(f: &mut Frame) -> Option<Frame> {
    if f.grab.is_some() {
        return None;
    }
    Some(collapse(f))
}

fn apply(hud: &WebviewWindow, f: Frame) {
    let Some(next) = window_of(&f, unit_of(hud, &f)) else {
        return;
    };
    if platform::window_rect(hud) != Some(next) {
        platform::set_rect(hud, next);
    }
}

fn hub(app: &AppHandle) -> Option<Arc<Hub>> {
    app.try_state::<Arc<Hub>>().map(|h| Arc::clone(&h))
}

pub fn place(app: &AppHandle) {
    let (Some(hud), Some(shell), Some(hub)) = (window(app), app.try_state::<Shell>(), hub(app))
    else {
        return;
    };
    let config = hub.config();
    let screens = screens(app);
    let Some((i, offset)) =
        placement::restore(&screens, &config.positions, config.last_monitor.as_deref())
    else {
        return;
    };
    let frame = {
        let mut f = shell.frame();
        if f.grab.is_some() {
            return;
        }
        let s = &screens[i];
        f.home = Some((placement::anchor_on(s, offset, config.top_offset), s.work));
        *f
    };
    apply(&hud, frame);
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let hud = build(app)?;
    finish(app, &hud);
    Ok(())
}

fn build(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let (protect, ghost) = hub(app).map_or((false, false), |h| {
        let c = h.config();
        (c.content_protection, c.click_through)
    });
    let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::default())
        .title("AIUsageHUD")
        .inner_size(WIDTH, START_HEIGHT)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focusable(false)
        .focused(false)
        .visible(false);
    #[cfg(target_os = "macos")]
    let builder = builder.accept_first_mouse(true);
    let hud = builder.build()?;
    if !platform::exists(&hud) {
        return Err(tauri::Error::WindowNotFound);
    }
    if protect {
        let _ = hud.set_content_protected(true);
    }
    if ghost {
        platform::set_click_through(&hud, true);
    }
    Ok(hud)
}

fn finish(app: &AppHandle, hud: &WebviewWindow) {
    let material = app.state::<Shell>().material;
    let handle = app.clone();
    platform::prepare(hud, material, Arc::new(move |s| signal(&handle, s)));
    watch_loss(app, hud);
    if hub(app).is_some_and(|h| h.config().hide_in_fullscreen) {
        platform::watch_fullscreen(hud, true);
    }
    place(app);
}

pub fn watch_loss(app: &AppHandle, window: &WebviewWindow) {
    let (handle, label) = (app.clone(), window.label().to_string());
    platform::watch_loss(window, move |loss| lost(&handle, &label, loss));
}

fn lost(app: &AppHandle, label: &str, loss: Loss) {
    let Some(shell) = app.try_state::<Shell>() else {
        return;
    };
    let app = app.clone();
    match loss {
        Loss::Page => {
            let Some(wait) = shell.recovery().reload(Instant::now()) else {
                return;
            };
            let Some(lost) = app.get_webview_window(label) else {
                return;
            };
            thread::spawn(move || {
                thread::sleep(wait);
                if !platform::exists(&lost) {
                    return;
                }
                if lost.label() == LABEL {
                    settle(&app);
                }
                let _ = lost.reload();
            });
        }
        Loss::Browser => {
            let Some(wait) = shell.recovery().rebuild(Instant::now()) else {
                return;
            };
            thread::spawn(move || {
                thread::sleep(wait);
                rebuild(&app);
            });
        }
    }
}

fn settle(app: &AppHandle) {
    let (Some(hud), Some(shell)) = (window(app), app.try_state::<Shell>()) else {
        return;
    };
    let frame = {
        let mut f = shell.frame();
        f.grab = None;
        collapse(&mut f)
    };
    apply(&hud, frame);
}

fn rebuild(app: &AppHandle) {
    let shell = app.state::<Shell>();
    settle(app);
    if window(app).is_some_and(|w| platform::is_visible(&w)) {
        shell.shown.store(false, Ordering::SeqCst);
    }
    for w in app.webview_windows().values() {
        let _ = w.destroy();
    }
    let until = Instant::now() + CLOSE_WAIT;
    while !app.webview_windows().is_empty() && Instant::now() < until {
        thread::sleep(CLOSE_STEP);
    }
    let built = build(app);
    shell.recovery().rebuilt();
    match built {
        Ok(hud) => {
            let inner = app.clone();
            let _ = app.run_on_main_thread(move || {
                finish(&inner, &hud);
                follow_fullscreen(&inner);
            });
            // No window heard a wake or unlock while the HUD was away.
            if let Some(hub) = hub(app) {
                hub.set_cause(Cause::Sleep, false);
                hub.set_cause(Cause::Lock, platform::locked());
            }
        }
        Err(e) => {
            eprintln!("the HUD window could not be rebuilt, restarting: {e}");
            app.request_restart();
        }
    }
}

fn signal(app: &AppHandle, s: Signal) {
    let cause = match s {
        Signal::Display => {
            let inner = app.clone();
            let _ = app.run_on_main_thread(move || {
                place(&inner);
                follow_fullscreen(&inner);
            });
            return;
        }
        #[cfg(windows)]
        Signal::Foreground => {
            let inner = app.clone();
            let _ = app.run_on_main_thread(move || follow_fullscreen(&inner));
            return;
        }
        Signal::Sleep(on) => (Cause::Sleep, on),
        Signal::Lock(on) => (Cause::Lock, on),
        Signal::ScreenSleep(on) => (Cause::Display, on),
        #[cfg(target_os = "macos")]
        Signal::Hover(inside) => {
            let _ = app.emit_to(LABEL, "native-hover", inside);
            return;
        }
        #[cfg(target_os = "macos")]
        Signal::Accessibility(a) => {
            let _ = app.emit("accessibility", a);
            return;
        }
    };
    if let Some(hub) = hub(app) {
        hub.set_cause(cause.0, cause.1);
    }
}

fn star_moved(last: &mut Option<ProviderId>, all: &[SnapshotDTO]) -> bool {
    let now = all.iter().find(|s| s.recommended_next).map(|s| s.provider);
    std::mem::replace(last, now) != now
}

pub fn publish(
    app: &AppHandle,
    snap: Option<&SnapshotDTO>,
    providers: &[ProviderId],
    all: &[SnapshotDTO],
) {
    let moved = app.try_state::<Shell>().is_some_and(|shell| {
        star_moved(
            &mut shell.star.lock().unwrap_or_else(PoisonError::into_inner),
            all,
        )
    });
    let _ = match snap {
        Some(snap) if !moved => app.emit("snapshot", snap),
        _ => app.emit(
            "lineup",
            Lineup {
                providers,
                snapshots: all,
            },
        ),
    };
    if let (Some(tray), Some(shell), Some(hub)) =
        (app.try_state::<Tray>(), app.try_state::<Shell>(), hub(app))
    {
        tray.update(shell.lang(&hub.config()), all);
    }
}

pub fn publish_refresh(app: &AppHandle, pending: &[ProviderId]) {
    let _ = app.emit("refreshing", !pending.is_empty());
}

pub fn notify(app: &AppHandle, notice: &Notification) {
    let (handle, notice) = (app.clone(), notice.clone());
    let _ = app.run_on_main_thread(move || {
        let visible = window(&handle).is_some_and(|w| platform::is_visible(&w))
            || handle
                .try_state::<Shell>()
                .is_some_and(|shell| shell.auto_hide().holding());
        if !notice.due(visible) {
            return;
        }
        if let (Some(tray), Some(shell), Some(hub)) = (
            handle.try_state::<Tray>(),
            handle.try_state::<Shell>(),
            hub(&handle),
        ) {
            let (title, body) = notice.message(shell.lang(&hub.config()));
            if !tray.notify(&title, &body) {
                eprintln!("an OS notification could not be shown; the badges remain");
            }
        }
    });
}

pub fn announce(app: &AppHandle, config: &HudConfig) {
    let Some(shell) = app.try_state::<Shell>() else {
        return;
    };
    let lang = shell.lang(config);
    if let Some(tray) = app.try_state::<Tray>() {
        tray.sync(lang, config);
    }
    settings::sync(app, lang, config.appearance);
    let _ = app.emit("config", ConfigEvent { lang, config });
}

pub fn register_shortcut(app: &AppHandle, key: Option<&str>) {
    let keys = app.global_shortcut();
    let _ = keys.unregister_all();
    let error = key.and_then(|k| keys.register(k).err().map(|e| e.to_string()));
    if let Some(e) = &error {
        eprintln!("the global shortcut could not be registered: {e}");
    }
    if let Some(shell) = app.try_state::<Shell>() {
        *shell
            .shortcut_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = error;
    }
}

pub fn check_shortcut(patch: &Map<String, Value>) -> Result<(), Rejected> {
    match patch.get("shortcut").and_then(Value::as_str) {
        Some(s) if !s.trim().is_empty() && s.trim().parse::<Shortcut>().is_err() => Err(
            Rejected::from([("shortcut".to_string(), Invalid::Shortcut)]),
        ),
        _ => Ok(()),
    }
}

pub fn change(app: &AppHandle, patch: &Map<String, Value>) -> Result<(), Rejected> {
    check_shortcut(patch)?;
    let Some(hub) = hub(app) else {
        return Ok(());
    };
    let c = hub.patch(patch)?;
    applied(app, &c);
    Ok(())
}

fn applied(app: &AppHandle, c: &Change) {
    let (before, after) = (&c.before, &c.after);
    if let Some(hud) = window(app) {
        if before.pinned != after.pinned {
            platform::set_pinned(&hud, after.pinned);
        }
        if before.content_protection != after.content_protection {
            let _ = hud.set_content_protected(after.content_protection);
        }
        if before.click_through != after.click_through {
            platform::set_click_through(&hud, after.click_through);
            if after.click_through
                && let Some(frame) = app
                    .try_state::<Shell>()
                    .and_then(|shell| ghosted(&mut shell.frame()))
            {
                apply(&hud, frame);
            }
        }
    }
    if before.hide_in_fullscreen != after.hide_in_fullscreen {
        let (inner, on) = (app.clone(), after.hide_in_fullscreen);
        let _ = app.run_on_main_thread(move || fullscreen_setting(&inner, on));
    }
    if before.shortcut != after.shortcut {
        register_shortcut(app, after.shortcut.as_deref());
    }
    if before.top_offset != after.top_offset {
        place(app);
    }
    announce(app, after);
}

pub fn reset_position(app: &AppHandle) {
    let (Some(hud), Some(shell), Some(hub)) = (window(app), app.try_state::<Shell>(), hub(app))
    else {
        return;
    };
    let frame = *shell.frame();
    let unit = unit_of(&hud, &frame);
    let screens = screens(app);
    let Some(i) = panel_now(&frame, unit).and_then(|p| screen_of(&screens, p)) else {
        return;
    };
    let key = screens[i].key.clone();
    hub.remember(|c| {
        c.positions.remove(&key);
        c.last_monitor = Some(key.clone());
    });
    place(app);
}

pub fn show(app: &AppHandle) {
    if let (Some(hud), Some(hub)) = (window(app), hub(app)) {
        if let Some(shell) = app.try_state::<Shell>() {
            shell.auto_hide().shown_by_user();
        }
        place(app);
        platform::show(&hud, hub.config().pinned);
    }
}

fn collapse(f: &mut Frame) -> Frame {
    f.side = None;
    *f
}

pub fn hide(app: &AppHandle) {
    let Some(hud) = window(app) else {
        return;
    };
    if let Some(shell) = app.try_state::<Shell>() {
        shell.auto_hide().hidden_by_user();
    }
    conceal(app, &hud);
}

fn conceal(app: &AppHandle, hud: &WebviewWindow) {
    platform::hide(hud);
    if let Some(shell) = app.try_state::<Shell>() {
        let frame = collapse(&mut shell.frame());
        if frame.grab.is_none() {
            apply(hud, frame);
        }
    }
    let _ = app.emit("hidden", ());
}

fn take_turn(app: &AppHandle, hud: &WebviewWindow, turn: Option<Turn>, pinned: bool) {
    match turn {
        Some(Turn::Hide) => conceal(app, hud),
        Some(Turn::Restore) => {
            place(app);
            platform::restore(hud, pinned);
        }
        None => {}
    }
}

pub fn follow_fullscreen(app: &AppHandle) {
    let (Some(hud), Some(shell), Some(hub)) = (window(app), app.try_state::<Shell>(), hub(app))
    else {
        return;
    };
    let config = hub.config();
    if !config.hide_in_fullscreen || shell.frame().grab.is_some() {
        return;
    }
    let Some(covered) = platform::fullscreen_over(&hud) else {
        return;
    };
    let turn = shell
        .auto_hide()
        .observe(covered, platform::is_visible(&hud));
    take_turn(app, &hud, turn, config.pinned);
}

fn fullscreen_setting(app: &AppHandle, on: bool) {
    let (Some(hud), Some(shell), Some(hub)) = (window(app), app.try_state::<Shell>(), hub(app))
    else {
        return;
    };
    platform::watch_fullscreen(&hud, on);
    if on {
        follow_fullscreen(app);
    } else {
        let turn = shell.auto_hide().release();
        take_turn(app, &hud, turn, hub.config().pinned);
    }
}

pub fn toggle(app: &AppHandle) {
    match window(app) {
        Some(hud) if platform::is_visible(&hud) => hide(app),
        Some(_) => show(app),
        None => {}
    }
}

fn tray_check(app: &AppHandle, key: &str, read: impl Fn(&Tray) -> bool) {
    let Some(on) = app.try_state::<Tray>().map(|t| read(&t)) else {
        return;
    };
    let mut patch = Map::new();
    patch.insert(key.to_string(), json!(on));
    if change(app, &patch).is_err()
        && let Some(hub) = hub(app)
    {
        announce(app, &hub.config());
    }
}

pub fn menu_action(app: &AppHandle, id: &str) {
    match id {
        "toggle" => toggle(app),
        "settings" => settings::open(app),
        "pin" => tray_check(app, "pinned", Tray::pinned),
        "protect" => tray_check(app, "contentProtection", Tray::protected),
        "clickThrough" => tray_check(app, "clickThrough", Tray::click_through),
        "lockPosition" => tray_check(app, "lockPosition", Tray::lock_position),
        "refresh" => {
            if let Some(hub) = hub(app) {
                hub.refresh();
            }
        }
        "reset" => reset_position(app),
        "clearAlerts" => {
            if let Some(hub) = hub(app) {
                hub.acknowledge(None);
            }
        }
        "quit" => quit_app(app.clone()),
        _ => {}
    }
}

#[tauri::command]
pub fn hud_state(shell: State<'_, Shell>, hub: State<'_, Arc<Hub>>) -> HudState {
    let config = hub.config();
    hub.republish_refresh();
    HudState {
        lang: shell.lang(&config),
        material: shell.material,
        platform: platform_name(),
        providers: hub.providers(),
        snapshots: hub.snapshots(),
        config,
        accessibility: platform::accessibility(),
    }
}

#[tauri::command]
pub fn refresh(hub: State<'_, Arc<Hub>>) {
    hub.refresh();
}

#[tauri::command]
pub fn set_pinned(app: AppHandle, pinned: bool) -> Result<(), Rejected> {
    let mut patch = Map::new();
    patch.insert("pinned".into(), json!(pinned));
    change(&app, &patch)
}

#[tauri::command]
pub fn set_pill(app: AppHandle, shell: State<'_, Shell>, hub: State<'_, Arc<Hub>>, pill: bool) {
    if pill {
        shell.frame().side = None;
    }
    hub.remember(|c| c.pill = pill);
    announce(&app, &hub.config());
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub fn hide_hud(app: AppHandle) {
    hide(&app);
}

#[tauri::command]
pub async fn open_settings(app: AppHandle) {
    settings::open(&app);
}

#[tauri::command]
pub fn copy_summary(
    window: WebviewWindow,
    shell: State<'_, Shell>,
    hub: State<'_, Arc<Hub>>,
    provider: ProviderId,
) -> Result<(), String> {
    let lang = shell.lang(&hub.config());
    let text = hub
        .summary(provider, lang)
        .ok_or_else(|| "there is nothing to copy for this tool yet".to_string())?;
    platform::copy_text(&window, &text)
}

#[tauri::command]
pub fn copy_login_command(window: WebviewWindow, provider: ProviderId) -> Result<(), String> {
    platform::copy_text(&window, &login_command(provider))
}

#[tauri::command]
pub async fn trigger_login(hub: State<'_, Arc<Hub>>, provider: ProviderId) -> Result<(), String> {
    hub.launch_login(provider)
}

#[tauri::command]
pub fn set_antigravity_group(app: AppHandle, group: Option<String>) -> Result<(), Rejected> {
    let mut patch = Map::new();
    patch.insert("antigravityGroup".into(), json!(group));
    change(&app, &patch)
}

#[tauri::command]
pub fn resize_hud(
    window: WebviewWindow,
    shell: State<'_, Shell>,
    hub: State<'_, Arc<Hub>>,
    width: f64,
    height: f64,
    scale: f64,
    seen: Option<ProviderId>,
) -> f64 {
    if seen.is_some() {
        hub.acknowledge(seen);
    }
    let screen = window.scale_factor().unwrap_or(1.0);
    let (frame, unit) = {
        let mut f = shell.frame();
        if f.grab.is_none() {
            f.text = placement::text_scale(scale, screen);
        }
        let unit = unit_of(&window, &f);
        let limit = room(&f, unit);
        if !(width.is_finite() && height.is_finite()) {
            return limit;
        }
        f.size = (
            width.clamp(MIN_SIDE, limit),
            height.clamp(MIN_SIDE, MAX_SIDE),
        );
        (*f, unit)
    };
    if frame.grab.is_none() {
        apply(&window, frame);
    }
    if !shell.shown.swap(true, Ordering::SeqCst) {
        platform::show(&window, hub.config().pinned);
        follow_fullscreen(window.app_handle());
    }
    room(&frame, unit)
}

#[tauri::command]
pub fn hover_hud(
    app: AppHandle,
    window: WebviewWindow,
    shell: State<'_, Shell>,
    hub: State<'_, Arc<Hub>>,
    inside: bool,
) -> Option<Side> {
    let config = hub.config();
    if config.click_through {
        let mut f = shell.frame();
        if f.grab.is_none() {
            f.side = None;
        }
        return None;
    }
    let frame = *shell.frame();
    if frame.grab.is_some() {
        return frame.side;
    }
    let unit = unit_of(&window, &frame);
    let side = if !inside {
        let still = platform::cursor(&app)
            .zip(platform::window_rect(&window))
            .is_some_and(|((x, y), r)| r.contains(x, y));
        frame.side.filter(|_| still)
    } else if !hovers(&config) || !platform::is_visible(&window) {
        None
    } else if frame.side.is_some() {
        frame.side
    } else {
        hover_side_of(&frame, unit)
    };
    let mut f = shell.frame();
    if f.grab.is_none() {
        f.side = side;
    }
    f.side
}

#[tauri::command]
pub fn drag_start(shell: State<'_, Shell>, hub: State<'_, Arc<Hub>>, x: f64, y: f64) {
    if x.is_finite() && y.is_finite() && movable(&hub.config()) {
        shell.frame().grab = Some((x, y));
    }
}

#[tauri::command]
pub fn drag_move(
    app: AppHandle,
    window: WebviewWindow,
    shell: State<'_, Shell>,
    hub: State<'_, Arc<Hub>>,
    free: bool,
) {
    let frame = *shell.frame();
    let Some(grab) = frame.grab else {
        return;
    };
    let Some(cursor) = platform::cursor(&app) else {
        return;
    };
    let unit = unit_of(&window, &frame);
    let (mut x, mut y) = placement::drag_origin(cursor, grab, unit);
    let config = hub.config();
    if snapping(&config, free)
        && let Some(win) = platform::window_rect(&window)
    {
        let next = placement::snap_window(
            Rect { x, y, ..win },
            band(frame.side, unit),
            &areas(&app),
            config.top_offset,
        );
        (x, y) = (next.x, next.y);
    }
    platform::move_to(&window, x, y);
}

#[tauri::command]
pub fn drag_end(
    app: AppHandle,
    window: WebviewWindow,
    shell: State<'_, Shell>,
    hub: State<'_, Arc<Hub>>,
    free: bool,
) -> Option<Side> {
    let frame = {
        let mut f = shell.frame();
        if f.grab.take().is_none() {
            return f.side;
        }
        *f
    };
    let unit = unit_of(&window, &frame);
    let Some(win) = platform::window_rect(&window) else {
        return frame.side;
    };
    let mut panel = placement::panel_of(win, band(frame.side, unit));
    let screens = screens(&app);
    let config = hub.config();
    if snapping(&config, free) {
        panel = placement::snap_panel(panel, &screens, config.top_offset);
    }
    let Some(i) = screen_of(&screens, panel) else {
        return frame.side;
    };
    let s = &screens[i];
    let settled = placement::clamp_into(panel, s.work);
    let offset = placement::offset_of(settled, s);
    hub.remember(|c| {
        c.positions.insert(s.key.clone(), offset);
        c.last_monitor = Some(s.key.clone());
    });
    let side = frame
        .side
        .map(|_| placement::hover_side(settled, placement::band_px(unit), s.work));
    {
        let mut f = shell.frame();
        f.home = Some((placement::anchor_of(settled), s.work));
        f.side = side;
    }
    follow_fullscreen(&app);
    side
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moved_star_resends_the_whole_lineup() {
        let star = |p: ProviderId, on: bool| SnapshotDTO {
            recommended_next: on,
            ..SnapshotDTO::ok(p, 0)
        };
        let mut last = None;
        assert!(!star_moved(&mut last, &[star(ProviderId::Codex, false)]));
        let codex = [
            star(ProviderId::Claude, false),
            star(ProviderId::Codex, true),
        ];
        assert!(star_moved(&mut last, &codex));
        assert!(!star_moved(&mut last, &codex));
        let claude = [
            star(ProviderId::Claude, true),
            star(ProviderId::Codex, false),
        ];
        assert!(star_moved(&mut last, &claude));
        assert_eq!(last, Some(ProviderId::Claude));
        assert!(star_moved(&mut last, &[star(ProviderId::Claude, false)]));
        assert_eq!(last, None);
    }

    #[test]
    fn language_setting_overrides_the_system() {
        assert_eq!(lang_for(Lang::Ko, Language::Auto), Lang::Ko);
        assert_eq!(lang_for(Lang::Ko, Language::En), Lang::En);
        assert_eq!(lang_for(Lang::En, Language::Ko), Lang::Ko);
    }

    #[test]
    fn bad_shortcuts_are_refused_before_saving() {
        let patch = |v: Value| v.as_object().cloned().unwrap();
        assert!(check_shortcut(&patch(json!({"shortcut": "Ctrl+Alt+U"}))).is_ok());
        assert!(check_shortcut(&patch(json!({"shortcut": "CmdOrCtrl+Shift+F12"}))).is_ok());
        assert!(check_shortcut(&patch(json!({"shortcut": null}))).is_ok());
        assert_eq!(
            check_shortcut(&patch(json!({"shortcut": "Ctrl+Nope"}))).unwrap_err(),
            Rejected::from([("shortcut".to_string(), Invalid::Shortcut)])
        );
    }

    const WORK: Rect = Rect {
        x: 0,
        y: 0,
        w: 1920,
        h: 1032,
    };

    fn bottom_frame() -> (Frame, Screen) {
        let screen = Screen {
            key: "a".into(),
            work: WORK,
            unit: 1.0,
            primary: true,
        };
        let dropped = Rect {
            x: 1200,
            y: 1032 - 116,
            w: 264,
            h: 116,
        };
        let frame = Frame {
            size: (WIDTH, 116.0),
            text: 1.0,
            home: Some((placement::anchor_of(dropped), WORK)),
            side: None,
            grab: None,
        };
        (frame, screen)
    }

    #[test]
    fn the_panel_follows_its_content_without_leaving_the_work_area() {
        let (mut f, screen) = bottom_frame();
        let first = window_of(&f, 1.0).unwrap();
        let saved = placement::offset_of(first, &screen);
        for height in [163.0, 116.0, 163.0] {
            f.size.1 = height;
            let panel = panel_now(&f, 1.0).unwrap();
            assert_eq!(placement::clamp_into(panel, WORK), panel);
            f.side = hover_side_of(&f, 1.0);
            assert_eq!(f.side, Some(Side::Above));
            let win = window_of(&f, 1.0).unwrap();
            assert_eq!(placement::clamp_into(win, WORK), win);
            f.side = None;
        }
        f.size.1 = 116.0;
        assert_eq!(window_of(&f, 1.0), Some(first));
        assert_eq!(f.home.map(|h| h.0), Some(placement::anchor_of(first)));

        let mut restarted = Frame {
            size: (WIDTH, START_HEIGHT),
            text: 1.0,
            home: Some((placement::anchor_on(&screen, Some(saved), 120.0), WORK)),
            side: None,
            grab: None,
        };
        assert_eq!(restarted.home, f.home);
        restarted.size.1 = 163.0;
        f.size.1 = 163.0;
        assert_eq!(window_of(&restarted, 1.0), window_of(&f, 1.0));
        assert_eq!(window_of(&restarted, 1.0).unwrap().y, 1032 - 163);
    }

    #[test]
    fn a_wide_pill_is_limited_to_the_work_area_and_keeps_its_right_edge() {
        let (mut f, _) = bottom_frame();
        assert_eq!(room(&f, 1.0), 1920.0);
        assert_eq!(room(&f, 1.5), 1280.0);
        f.home = None;
        assert_eq!(room(&f, 1.0), MAX_SIDE);
        let (mut f, _) = bottom_frame();
        let right = window_of(&f, 1.0).map(|r| r.x + r.w as i32);
        f.size = (318.0, 28.0);
        let pill = window_of(&f, 1.0).unwrap();
        assert_eq!((pill.w, pill.h), (318, 28));
        assert_eq!(Some(pill.x + pill.w as i32), right);
    }

    #[test]
    fn hiding_drops_the_toolbar_band() {
        let (mut f, _) = bottom_frame();
        f.side = Some(Side::Below);
        assert_eq!(window_of(&f, 1.0).map(|r| r.h), Some(140));
        let hidden = collapse(&mut f);
        assert_eq!(f.side, None);
        assert_eq!(window_of(&hidden, 1.0).map(|r| r.h), Some(116));
        assert_eq!(hover_side_of(&hidden, 1.0), Some(Side::Above));
    }

    #[test]
    fn ghost_mode_drops_the_band_and_blocks_dragging() {
        let base = HudConfig::default();
        assert!(hovers(&base) && movable(&base));
        let ghost = HudConfig {
            click_through: true,
            ..HudConfig::default()
        };
        assert!(!hovers(&ghost) && !movable(&ghost));
        let locked = HudConfig {
            lock_position: true,
            ..HudConfig::default()
        };
        assert!(hovers(&locked) && !movable(&locked));
        let pill = HudConfig {
            pill: true,
            ..HudConfig::default()
        };
        assert!(!hovers(&pill) && movable(&pill));

        let (mut f, _) = bottom_frame();
        f.side = Some(Side::Above);
        let shrunk = ghosted(&mut f).unwrap();
        assert_eq!(f.side, None);
        assert_eq!(window_of(&shrunk, 1.0).map(|r| r.h), Some(116));
        f.side = Some(Side::Above);
        f.grab = Some((4.0, 4.0));
        assert!(ghosted(&mut f).is_none());
        assert_eq!(f.side, Some(Side::Above));
    }

    #[test]
    fn dragging_snaps_only_when_enabled_and_shift_is_up() {
        let off = HudConfig::default();
        let on = HudConfig {
            edge_snap: true,
            ..HudConfig::default()
        };
        assert!(!snapping(&off, false) && !snapping(&off, true));
        assert!(snapping(&on, false));
        assert!(!snapping(&on, true));
    }
}
