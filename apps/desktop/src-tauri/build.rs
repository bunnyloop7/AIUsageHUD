fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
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
        "settings_state",
        "patch_config",
        "retry_provider",
        "set_autostart",
        "open_data_dir",
        "close_settings",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("failed to prepare the Tauri build");
}
