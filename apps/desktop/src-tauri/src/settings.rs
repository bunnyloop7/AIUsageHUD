use crate::hud::{self, Shell};
use crate::platform::{self, Accessibility};
use aiusage_core::config::{Appearance, Rejected};
use aiusage_core::headline::tool_name;
use aiusage_core::{HudConfig, ProviderId, SnapshotDTO};
use aiusage_shell::hub::{Hub, SaveIssue};
use aiusage_shell::i18n::{self, Lang};
use serde::Serialize;
use serde_json::{Map, Value};
use std::sync::Arc;
use tauri::window::Color;
use tauri::{AppHandle, Manager, State, Theme, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::ManagerExt;

pub const LABEL: &str = "settings";
const WIDTH: f64 = 460.0;
const HEIGHT: f64 = 620.0;
const LIGHT: Color = Color(244, 244, 246, 255);
const DARK: Color = Color(30, 30, 33, 255);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    id: ProviderId,
    name: &'static str,
    snapshot: Option<SnapshotDTO>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsState {
    lang: Lang,
    platform: &'static str,
    version: &'static str,
    config: HudConfig,
    tools: Vec<Tool>,
    issue: Option<SaveIssue>,
    autostart: Option<bool>,
    shortcut_error: Option<String>,
    protection_supported: bool,
    data_dir: Option<String>,
    accessibility: Accessibility,
}

pub fn open(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        platform::activate(app);
        return;
    }
    let (lang, chosen) = app
        .try_state::<Shell>()
        .zip(app.try_state::<Arc<Hub>>())
        .map_or((Lang::En, None), |(shell, hub)| {
            let config = hub.config();
            (shell.lang(&config), theme_of(config.appearance))
        });
    let dark = chosen.or_else(|| system_theme(app)) == Some(Theme::Dark);
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("settings.html".into()))
        .title(i18n::text(lang, "settings.title"))
        .inner_size(WIDTH, HEIGHT)
        .min_inner_size(380.0, 360.0)
        .resizable(true)
        .maximizable(false)
        .center()
        .theme(chosen)
        .background_color(if dark { DARK } else { LIGHT })
        .focused(true)
        .build();
    match built {
        Ok(w) => {
            hud::watch_loss(app, &w);
            platform::activate(app);
            let _ = w.set_focus();
        }
        Err(e) => eprintln!("the settings window could not be opened: {e}"),
    }
}

fn theme_of(appearance: Appearance) -> Option<Theme> {
    match appearance {
        Appearance::Auto => None,
        Appearance::Light => Some(Theme::Light),
        Appearance::Dark => Some(Theme::Dark),
    }
}

fn system_theme(app: &AppHandle) -> Option<Theme> {
    app.get_webview_window(hud::LABEL)?.theme().ok()
}

pub fn sync(app: &AppHandle, lang: Lang, appearance: Appearance) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.set_title(&i18n::text(lang, "settings.title"));
        let _ = w.set_theme(theme_of(appearance));
    }
}

#[tauri::command]
pub fn close_settings(app: AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.close();
    }
}

#[tauri::command]
pub fn settings_state(
    app: AppHandle,
    shell: State<'_, Shell>,
    hub: State<'_, Arc<Hub>>,
) -> SettingsState {
    let config = hub.config();
    let tools = config
        .providers
        .iter()
        .map(|p| Tool {
            id: p.id,
            name: tool_name(p.id),
            snapshot: hub.snapshot(p.id),
        })
        .collect();
    SettingsState {
        lang: shell.lang(&config),
        platform: hud::platform_name(),
        version: env!("CARGO_PKG_VERSION"),
        tools,
        issue: hub.issue(),
        autostart: app.autolaunch().is_enabled().ok(),
        shortcut_error: shell.shortcut_error(),
        protection_supported: platform::content_protection_supported(),
        data_dir: hub.data_dir().map(|d| d.display().to_string()),
        accessibility: platform::accessibility(),
        config,
    }
}

#[tauri::command]
pub fn patch_config(app: AppHandle, patch: Map<String, Value>) -> Result<(), Rejected> {
    hud::change(&app, &patch)
}

#[tauri::command]
pub fn retry_provider(hub: State<'_, Arc<Hub>>, provider: ProviderId) {
    hub.retry(provider);
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let launcher = app.autolaunch();
    let done = if enabled {
        launcher.enable()
    } else {
        launcher.disable()
    };
    let state = launcher.is_enabled().map_err(|e| e.to_string())?;
    done.map(|_| state).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_data_dir(hub: State<'_, Arc<Hub>>) -> Result<(), String> {
    let dir = hub.data_dir().ok_or("no data folder in this session")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let program = if cfg!(target_os = "macos") {
        "open"
    } else {
        "explorer"
    };
    std::process::Command::new(program)
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
