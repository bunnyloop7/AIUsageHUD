#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hud;
mod platform;
mod recover;
mod settings;
mod tray;

use aiusage_core::Store;
use aiusage_shell::hub::{self, Hub};
use aiusage_shell::i18n::{self, Lang};
use platform::Material;
use std::path::Path;
use std::sync::Arc;
use tauri::{Manager, RunEvent, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_global_shortcut::ShortcutState;

fn quit(lang: Lang, key: &str, detail: &str) -> ! {
    let body = i18n::text(lang, key).replace("{t}", detail);
    platform::alert("AIUsageHUD", &body);
    std::process::exit(1)
}

fn main() {
    let os_lang = Lang::from_locale(&platform::locale());
    #[cfg(windows)]
    if let Err(e) = tauri::webview_version() {
        quit(os_lang, "start.noWebView", &e.to_string());
    }
    let fixture = std::env::var_os("AIUSAGEHUD_FIXTURE").map(|p| hub::load_fixture(Path::new(&p)));
    let store = if fixture.is_none() {
        Store::open_default()
    } else {
        None
    };
    let built = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            hud::show(app);
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        hud::toggle(app);
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .manage(hud::Shell::new(os_lang, Material::requested()))
        .invoke_handler(tauri::generate_handler![
            hud::hud_state,
            hud::refresh,
            hud::set_pinned,
            hud::set_pill,
            hud::quit_app,
            hud::hide_hud,
            hud::open_settings,
            hud::resize_hud,
            hud::hover_hud,
            hud::drag_start,
            hud::drag_move,
            hud::drag_end,
            hud::copy_summary,
            hud::copy_login_command,
            hud::trigger_login,
            hud::set_antigravity_group,
            settings::settings_state,
            settings::patch_config,
            settings::retry_provider,
            settings::set_autostart,
            settings::open_data_dir,
            settings::close_settings,
        ])
        .on_window_event(|window, event| {
            if window.label() != hud::LABEL {
                if let WindowEvent::Focused(true) = event {
                    hud::follow_fullscreen(window.app_handle());
                }
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    hud::hide(window.app_handle());
                }
                WindowEvent::ScaleFactorChanged { .. } => {
                    let app = window.app_handle().clone();
                    let inner = app.clone();
                    let _ = app.run_on_main_thread(move || hud::place(&inner));
                }
                _ => {}
            }
        })
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let handle = app.handle().clone();
            let notified = app.handle().clone();
            let refreshed = app.handle().clone();
            let hub = Arc::new(
                Hub::new(fixture, store, move |snap, providers, all| {
                    hud::publish(&handle, snap, providers, all);
                })
                .notifying(move |notice| hud::notify(&notified, notice))
                .reporting_refresh(move |pending| hud::publish_refresh(&refreshed, pending)),
            );
            app.manage(Arc::clone(&hub));
            let config = hub.config();
            let lang = app.state::<hud::Shell>().lang(&config);
            app.manage(tray::build(app.handle(), lang, &config)?);
            if let Err(e) = hud::create(app.handle()) {
                quit(lang, "start.failed", &e.to_string());
            }
            hud::register_shortcut(app.handle(), config.shortcut.as_deref());
            hub.start();
            Ok(())
        })
        .build(tauri::generate_context!());
    match built {
        Ok(app) => app.run(|app, event| match event {
            RunEvent::ExitRequested {
                api, code: None, ..
            } => api.prevent_exit(),
            RunEvent::Exit => {
                if let Some(hub) = app.try_state::<Arc<Hub>>() {
                    hub.shutdown();
                }
            }
            _ => {}
        }),
        Err(e) => quit(os_lang, "start.failed", &e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    const HUD: &[&str] = &[
        "hud_state",
        "refresh",
        "set_pinned",
        "set_pill",
        "quit_app",
        "hide_hud",
        "open_settings",
        "resize_hud",
        "hover_hud",
        "drag_start",
        "drag_move",
        "drag_end",
        "copy_summary",
        "copy_login_command",
        "trigger_login",
        "set_antigravity_group",
        "retry_provider",
    ];
    const SETTINGS: &[&str] = &[
        "settings_state",
        "refresh",
        "patch_config",
        "retry_provider",
        "set_autostart",
        "open_data_dir",
        "close_settings",
    ];
    const SETTINGS_ONLY: &[&str] = &[
        "settings_state",
        "patch_config",
        "set_autostart",
        "open_data_dir",
        "close_settings",
    ];

    fn allowed(text: &str, window: &str) -> Vec<String> {
        let cap: Value = serde_json::from_str(text).unwrap();
        assert_eq!(cap["windows"], serde_json::json!([window]));
        let perms: Vec<&str> = cap["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(
            perms
                .iter()
                .all(|p| p.starts_with("allow-") || p.starts_with("core:event:allow-")),
            "{perms:?}"
        );
        perms
            .iter()
            .filter_map(|p| p.strip_prefix("allow-"))
            .map(|p| p.replace('-', "_"))
            .collect()
    }

    #[test]
    fn each_window_gets_only_its_own_commands() {
        let hud = allowed(include_str!("../capabilities/hud.json"), "hud");
        let settings = allowed(include_str!("../capabilities/settings.json"), "settings");
        assert_eq!(hud, HUD);
        assert_eq!(settings, SETTINGS);
        for cmd in SETTINGS_ONLY {
            assert!(!hud.iter().any(|c| c == cmd), "{cmd}");
        }
        for gone in ["update_config", "set_power"] {
            assert!(!hud.iter().chain(&settings).any(|c| c == gone), "{gone}");
        }
    }

    #[test]
    fn the_build_manifest_lists_every_command_once() {
        let build = include_str!("../build.rs");
        let mut all: Vec<&str> = HUD.iter().chain(SETTINGS).copied().collect();
        all.sort();
        all.dedup();
        for cmd in &all {
            assert_eq!(build.matches(&format!("\"{cmd}\"")).count(), 1, "{cmd}");
        }
        assert_eq!(build.matches("\",").count(), all.len());
        let conf: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(
            conf["app"]["security"]["capabilities"],
            serde_json::json!(["hud", "settings"])
        );
    }
}
