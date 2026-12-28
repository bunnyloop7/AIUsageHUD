use crate::placement::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Material {
    Frosted,
    Native,
}

impl Material {
    pub fn requested() -> Material {
        match std::env::var("AIUSAGEHUD_MATERIAL") {
            Ok(v) if v.trim().eq_ignore_ascii_case("native") && native_supported() => {
                Material::Native
            }
            _ => Material::Frosted,
        }
    }
}

#[cfg(windows)]
pub use self::windows::*;

#[cfg(not(windows))]
pub use self::other::*;

#[cfg(windows)]
mod windows {
    use super::{Material, Rect};
    use std::sync::OnceLock;
    use tauri::WebviewWindow;
    use tauri::window::{Effect, EffectsBuilder};
    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND, DwmSetWindowAttribute,
    };
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IsWindowVisible,
        MA_NOACTIVATE, SPI_SETWORKAREA, SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowLongPtrW,
        SetWindowPos, ShowWindow, WM_DISPLAYCHANGE, WM_MOUSEACTIVATE, WM_SETTINGCHANGE,
        WS_EX_NOACTIVATE,
    };

    const NATIVE_BUILD: u32 = 22621;
    const CAPTURE_EXCLUSION_BUILD: u32 = 19041;
    const LANG_KOREAN: u16 = 0x12;
    const SUBCLASS_ID: usize = 0x4855_4400;

    type Notify = Box<dyn Fn() + Send + Sync>;

    fn build() -> u32 {
        static BUILD: OnceLock<u32> = OnceLock::new();
        *BUILD.get_or_init(|| {
            let mut info = OSVERSIONINFOW {
                dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
                ..unsafe { std::mem::zeroed() }
            };
            if unsafe { RtlGetVersion(&mut info) } == 0 {
                info.dwBuildNumber
            } else {
                0
            }
        })
    }

    pub fn native_supported() -> bool {
        build() >= NATIVE_BUILD
    }

    pub fn content_protection_supported() -> bool {
        build() >= CAPTURE_EXCLUSION_BUILD
    }

    pub fn locale() -> String {
        let lang = unsafe { GetUserDefaultUILanguage() };
        if lang & 0x3ff == LANG_KOREAN {
            "ko"
        } else {
            "en"
        }
        .to_string()
    }

    fn handle(window: &WebviewWindow) -> Option<HWND> {
        window.hwnd().ok().map(|h| h.0 as HWND)
    }

    unsafe extern "system" fn subclass(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        data: usize,
    ) -> LRESULT {
        if msg == WM_MOUSEACTIVATE {
            return MA_NOACTIVATE as LRESULT;
        }
        if (msg == WM_DISPLAYCHANGE
            || (msg == WM_SETTINGCHANGE && wparam == SPI_SETWORKAREA as usize))
            && data != 0
        {
            let notify = unsafe { &*(data as *const Notify) };
            notify();
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    pub fn prepare(
        window: &WebviewWindow,
        material: Material,
        on_display_change: impl Fn() + Send + Sync + 'static,
    ) {
        let Some(hwnd) = handle(window) else {
            return;
        };
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if ex & WS_EX_NOACTIVATE as isize == 0 {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE as isize);
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            let notify: Notify = Box::new(on_display_change);
            let data = Box::into_raw(Box::new(notify)) as usize;
            SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, data);
            let corner = match material {
                Material::Frosted => DWMWCP_DONOTROUND,
                Material::Native => DWMWCP_ROUND,
            };
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corner).cast(),
                size_of_val(&corner) as u32,
            );
        }
        if material == Material::Native {
            let _ = window.set_effects(EffectsBuilder::new().effect(Effect::Acrylic).build());
        }
    }

    pub fn show(window: &WebviewWindow, pinned: bool) {
        let Some(hwnd) = handle(window) else {
            return;
        };
        unsafe {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetWindowPos(
                hwnd,
                if pinned { HWND_TOPMOST } else { HWND_TOP },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    pub fn hide(window: &WebviewWindow) {
        if let Some(hwnd) = handle(window) {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
        }
    }

    pub fn is_visible(window: &WebviewWindow) -> bool {
        handle(window).is_some_and(|hwnd| unsafe { IsWindowVisible(hwnd) != 0 })
    }

    pub fn set_pinned(window: &WebviewWindow, pinned: bool) {
        if let Some(hwnd) = handle(window) {
            unsafe {
                SetWindowPos(
                    hwnd,
                    if pinned { HWND_TOPMOST } else { HWND_NOTOPMOST },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    pub fn set_rect(window: &WebviewWindow, r: Rect) {
        if let Some(hwnd) = handle(window) {
            unsafe {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    r.x,
                    r.y,
                    r.w as i32,
                    r.h as i32,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }

    pub fn move_to(window: &WebviewWindow, x: i32, y: i32) {
        if let Some(hwnd) = handle(window) {
            unsafe {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }
}

#[cfg(not(windows))]
mod other {
    use super::{Material, Rect};
    use tauri::window::{Effect, EffectState, EffectsBuilder};
    use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

    pub fn native_supported() -> bool {
        cfg!(target_os = "macos")
    }

    pub fn content_protection_supported() -> bool {
        true
    }

    #[cfg(target_os = "macos")]
    pub fn locale() -> String {
        objc2_foundation::NSLocale::preferredLanguages()
            .firstObject()
            .map(|s| s.to_string())
            .unwrap_or_default()
    }

    #[cfg(not(target_os = "macos"))]
    pub fn locale() -> String {
        std::env::var("LANG").unwrap_or_default()
    }

    pub fn prepare(
        window: &WebviewWindow,
        material: Material,
        _on_display_change: impl Fn() + Send + Sync + 'static,
    ) {
        if material == Material::Native {
            let _ = window.set_effects(
                EffectsBuilder::new()
                    .effect(Effect::HudWindow)
                    .state(EffectState::Active)
                    .radius(8.0)
                    .build(),
            );
        }
    }

    #[cfg(target_os = "macos")]
    pub fn show(window: &WebviewWindow, pinned: bool) {
        let _ = window.set_always_on_top(pinned);
        let target = window.clone();
        let _ = window.run_on_main_thread(move || {
            if let Ok(ptr) = target.ns_window()
                && !ptr.is_null()
            {
                let ns_window = unsafe { &*ptr.cast::<objc2_app_kit::NSWindow>() };
                ns_window.orderFrontRegardless();
            }
        });
    }

    #[cfg(not(target_os = "macos"))]
    pub fn show(window: &WebviewWindow, pinned: bool) {
        let _ = window.set_always_on_top(pinned);
        let _ = window.show();
    }

    pub fn hide(window: &WebviewWindow) {
        let _ = window.hide();
    }

    pub fn is_visible(window: &WebviewWindow) -> bool {
        window.is_visible().unwrap_or(false)
    }

    pub fn set_pinned(window: &WebviewWindow, pinned: bool) {
        let _ = window.set_always_on_top(pinned);
    }

    pub fn set_rect(window: &WebviewWindow, r: Rect) {
        let _ = window.set_size(PhysicalSize::new(r.w, r.h));
        let _ = window.set_position(PhysicalPosition::new(r.x, r.y));
    }

    pub fn move_to(window: &WebviewWindow, x: i32, y: i32) {
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
}
