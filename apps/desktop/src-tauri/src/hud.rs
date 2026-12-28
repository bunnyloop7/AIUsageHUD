use crate::hub::Hub;
use crate::i18n::Lang;
use crate::placement::{self, Rect, TOP_OFFSET};
use crate::platform::{self, Material};
use crate::tray::Tray;
use aiusage_core::{HudConfig, ProviderId, SnapshotDTO};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use tauri::{
    AppHandle, Emitter, Manager, Monitor, PhysicalPosition, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

pub const LABEL: &str = "hud";
const WIDTH: f64 = 224.0;
const START_HEIGHT: f64 = 140.0;
const MIN_SIDE: f64 = 20.0;
const MAX_SIDE: f64 = 640.0;

struct Drag {
    cursor: PhysicalPosition<f64>,
    origin: PhysicalPosition<i32>,
}

pub struct Shell {
    pub lang: Lang,
    pub material: Material,
    pinned: AtomicBool,
    shown: AtomicBool,
    drag: Mutex<Option<Drag>>,
}

impl Shell {
    pub fn new(lang: Lang, material: Material) -> Shell {
        Shell {
            lang,
            material,
            pinned: AtomicBool::new(true),
            shown: AtomicBool::new(false),
            drag: Mutex::new(None),
        }
    }

    fn pinned(&self) -> bool {
        self.pinned.load(Ordering::SeqCst)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudState {
    lang: Lang,
    material: Material,
    platform: &'static str,
    pinned: bool,
    providers: Vec<ProviderId>,
    snapshots: Vec<SnapshotDTO>,
    config: HudConfig,
    saves_config: bool,
}

#[derive(Clone, Serialize)]
struct Lineup<'a> {
    providers: &'a [ProviderId],
    snapshots: &'a [SnapshotDTO],
}

fn area(m: &Monitor) -> Rect {
    let r = m.work_area();
    Rect {
        x: r.position.x,
        y: r.position.y,
        w: r.size.width,
        h: r.size.height,
    }
}

fn current_rect(window: &WebviewWindow) -> Option<Rect> {
    let pos = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    Some(Rect {
        x: pos.x,
        y: pos.y,
        w: size.width,
        h: size.height,
    })
}

fn default_rect(window: &WebviewWindow, cur: Rect, monitor: Option<Monitor>) -> Option<Rect> {
    let monitor = monitor.or_else(|| window.primary_monitor().ok().flatten())?;
    let scale = window.scale_factor().ok().filter(|s| *s > 0.0)?;
    Some(placement::default_rect(
        area(&monitor),
        monitor.scale_factor(),
        f64::from(cur.w) / scale,
        f64::from(cur.h) / scale,
        TOP_OFFSET,
    ))
}

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LABEL)
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let material = app.state::<Shell>().material;
    let hud = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::default())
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
        .visible(false)
        .build()?;
    let handle = app.clone();
    platform::prepare(&hud, material, move || {
        let inner = handle.clone();
        let _ = handle.run_on_main_thread(move || settle(&inner));
    });
    if let Some(r) = current_rect(&hud).and_then(|cur| default_rect(&hud, cur, None)) {
        platform::set_rect(&hud, r);
    }
    Ok(())
}

pub fn publish(
    app: &AppHandle,
    snap: Option<&SnapshotDTO>,
    providers: &[ProviderId],
    all: &[SnapshotDTO],
) {
    let _ = match snap {
        Some(snap) => app.emit_to(LABEL, "snapshot", snap),
        None => app.emit_to(
            LABEL,
            "lineup",
            Lineup {
                providers,
                snapshots: all,
            },
        ),
    };
    if let (Some(tray), Some(shell)) = (app.try_state::<Tray>(), app.try_state::<Shell>()) {
        tray.update(shell.lang, all);
    }
}

pub fn settle(app: &AppHandle) {
    let Some(hud) = window(app) else {
        return;
    };
    let Some(cur) = current_rect(&hud) else {
        return;
    };
    let areas: Vec<Rect> = hud
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(area)
        .collect();
    let next = match placement::best_area(cur, &areas) {
        Some(i) => Some(placement::clamp_into(cur, areas[i])),
        None => default_rect(&hud, cur, None),
    };
    if let Some(next) = next.filter(|n| *n != cur) {
        platform::set_rect(&hud, next);
    }
}

pub fn reset_position(app: &AppHandle) {
    let Some(hud) = window(app) else {
        return;
    };
    let Some(cur) = current_rect(&hud) else {
        return;
    };
    let monitor = hud.current_monitor().ok().flatten();
    if let Some(next) = default_rect(&hud, cur, monitor) {
        platform::set_rect(&hud, next);
    }
}

pub fn show(app: &AppHandle) {
    if let (Some(hud), Some(shell)) = (window(app), app.try_state::<Shell>()) {
        platform::show(&hud, shell.pinned());
        settle(app);
    }
}

pub fn toggle(app: &AppHandle) {
    match window(app) {
        Some(hud) if platform::is_visible(&hud) => platform::hide(&hud),
        Some(_) => show(app),
        None => {}
    }
}

fn pin(app: &AppHandle, on: bool) {
    if let Some(shell) = app.try_state::<Shell>() {
        shell.pinned.store(on, Ordering::SeqCst);
    }
    if let Some(hud) = window(app) {
        platform::set_pinned(&hud, on);
    }
    if let Some(tray) = app.try_state::<Tray>() {
        tray.set_pinned(on);
    }
    let _ = app.emit_to(LABEL, "pinned", on);
}

pub fn menu_action(app: &AppHandle, id: &str) {
    match id {
        "toggle" => toggle(app),
        "pin" => {
            if let Some(tray) = app.try_state::<Tray>() {
                pin(app, tray.pinned());
            }
        }
        "protect" => {
            if let (Some(tray), Some(hud)) = (app.try_state::<Tray>(), window(app)) {
                let _ = hud.set_content_protected(tray.protected());
            }
        }
        "refresh" => {
            if let Some(hub) = app.try_state::<Arc<Hub>>() {
                hub.refresh();
            }
        }
        "reset" => reset_position(app),
        "quit" => app.exit(0),
        _ => {}
    }
}

#[tauri::command]
pub fn hud_state(shell: State<'_, Shell>, hub: State<'_, Arc<Hub>>) -> HudState {
    HudState {
        lang: shell.lang,
        material: shell.material,
        platform: if cfg!(target_os = "macos") {
            "macos"
        } else {
            "windows"
        },
        pinned: shell.pinned(),
        providers: hub.providers(),
        snapshots: hub.snapshots(),
        config: hub.config(),
        saves_config: hub.saves_config(),
    }
}

#[tauri::command]
pub fn refresh(hub: State<'_, Arc<Hub>>) {
    hub.refresh();
}

#[tauri::command]
pub fn retry_provider(hub: State<'_, Arc<Hub>>, provider: ProviderId) {
    hub.retry(provider);
}

#[tauri::command]
pub fn update_config(hub: State<'_, Arc<Hub>>, config: HudConfig) -> Result<(), String> {
    hub.update_config(config)
}

#[tauri::command]
pub fn set_power(hub: State<'_, Arc<Hub>>, suspended: bool) {
    hub.set_suspended(suspended);
}

#[tauri::command]
pub fn set_pinned(app: AppHandle, pinned: bool) {
    pin(&app, pinned);
}

#[tauri::command]
pub fn hide_hud(window: WebviewWindow) {
    platform::hide(&window);
}

#[tauri::command]
pub fn resize_hud(window: WebviewWindow, shell: State<'_, Shell>, width: f64, height: f64) {
    if !(width.is_finite() && height.is_finite()) {
        return;
    }
    let (width, height) = (
        width.clamp(MIN_SIDE, MAX_SIDE),
        height.clamp(MIN_SIDE, MAX_SIDE),
    );
    let (Some(cur), Ok(scale)) = (current_rect(&window), window.scale_factor()) else {
        return;
    };
    let next = placement::anchor_resize(cur, width, height, scale);
    if next != cur {
        platform::set_rect(&window, next);
    }
    if !shell.shown.swap(true, Ordering::SeqCst) {
        platform::show(&window, shell.pinned());
    }
}

#[tauri::command]
pub fn drag_start(window: WebviewWindow, shell: State<'_, Shell>) {
    if let (Ok(cursor), Ok(origin)) = (window.cursor_position(), window.outer_position()) {
        *shell.drag.lock().unwrap_or_else(PoisonError::into_inner) = Some(Drag { cursor, origin });
    }
}

#[tauri::command]
pub fn drag_move(window: WebviewWindow, shell: State<'_, Shell>) {
    let drag = shell.drag.lock().unwrap_or_else(PoisonError::into_inner);
    if let (Some(d), Ok(now)) = (drag.as_ref(), window.cursor_position()) {
        let x = f64::from(d.origin.x) + (now.x - d.cursor.x).round();
        let y = f64::from(d.origin.y) + (now.y - d.cursor.y).round();
        platform::move_to(&window, x as i32, y as i32);
    }
}

#[tauri::command]
pub fn drag_end(app: AppHandle, shell: State<'_, Shell>) {
    if shell
        .drag
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
        .is_some()
    {
        settle(&app);
    }
}
