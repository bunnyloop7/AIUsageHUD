fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "hud_state",
        "refresh",
        "set_pinned",
        "hide_hud",
        "resize_hud",
        "drag_start",
        "drag_move",
        "drag_end",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("failed to prepare the Tauri build");
}
