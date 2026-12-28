#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod donut;
mod hub;
mod hud;
mod i18n;
mod placement;
mod platform;
mod tray;

use hub::Hub;
use i18n::Lang;
use platform::Material;
use std::path::Path;
use std::sync::Arc;
use tauri::{Manager, WindowEvent};

fn main() {
    let lang = Lang::from_locale(&platform::locale());
    let fixture = std::env::var_os("AIUSAGEHUD_FIXTURE").map(|p| hub::load_fixture(Path::new(&p)));
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            hud::show(app);
        }))
        .manage(hud::Shell::new(lang, Material::requested()))
        .invoke_handler(tauri::generate_handler![
            hud::hud_state,
            hud::refresh,
            hud::set_pinned,
            hud::hide_hud,
            hud::resize_hud,
            hud::drag_start,
            hud::drag_move,
            hud::drag_end,
        ])
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if let Some(hud) = window.app_handle().get_webview_window(hud::LABEL) {
                    platform::hide(&hud);
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let app = window.app_handle().clone();
                let inner = app.clone();
                let _ = app.run_on_main_thread(move || hud::settle(&inner));
            }
            _ => {}
        })
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let handle = app.handle().clone();
            let hub = Arc::new(Hub::new(fixture, move |snap, all| {
                hud::publish(&handle, snap, &all);
            }));
            app.manage(Arc::clone(&hub));
            let tray = tray::build(app.handle(), lang, true)?;
            app.manage(tray);
            hud::create(app.handle())?;
            hub.start();
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(e) = result {
        eprintln!("AIUsageHUD failed to start: {e}");
    }
}

#[cfg(test)]
mod tests {
    const COMMANDS: &[&str] = &[
        "hud_state",
        "refresh",
        "set_pinned",
        "hide_hud",
        "resize_hud",
        "drag_start",
        "drag_move",
        "drag_end",
    ];

    #[test]
    fn capability_allows_exactly_the_app_commands() {
        let text = include_str!("../capabilities/hud.json");
        let cap: serde_json::Value = serde_json::from_str(text).unwrap();
        let allowed: Vec<String> = cap["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p.as_str())
            .filter_map(|p| p.strip_prefix("allow-"))
            .map(|p| p.replace('-', "_"))
            .collect();
        assert_eq!(allowed, COMMANDS);
        assert_eq!(cap["windows"], serde_json::json!(["hud"]));
    }
}
