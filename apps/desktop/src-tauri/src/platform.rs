use crate::recover::Loss;
use aiusage_shell::placement::Rect;
use tauri::{Monitor, WebviewWindow};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Material {
    Frosted,
    #[cfg(target_os = "macos")]
    Native,
}

impl Material {
    #[cfg(target_os = "macos")]
    pub fn requested() -> Material {
        match std::env::var("AIUSAGEHUD_MATERIAL") {
            Ok(v) if v.trim().eq_ignore_ascii_case("native") => Material::Native,
            _ => Material::Frosted,
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub fn requested() -> Material {
        Material::Frosted
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Accessibility {
    pub reduce_transparency: bool,
    pub increase_contrast: bool,
    pub reduce_motion: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Display,
    #[cfg(windows)]
    Foreground,
    Sleep(bool),
    Lock(bool),
    ScreenSleep(bool),
    #[cfg(target_os = "macos")]
    Hover(bool),
    #[cfg(target_os = "macos")]
    Accessibility(Accessibility),
}

pub type OnSignal = std::sync::Arc<dyn Fn(Signal) + Send + Sync>;

pub fn monitor_rect(m: &Monitor) -> Rect {
    let r = m.work_area();
    let unit = screen_scale(m);
    let s = m.scale_factor() / unit;
    Rect {
        x: (f64::from(r.position.x) / s).round() as i32,
        y: (f64::from(r.position.y) / s).round() as i32,
        w: (f64::from(r.size.width) / s).round() as u32,
        h: (f64::from(r.size.height) / s).round() as u32,
    }
}

pub fn window_rect(window: &WebviewWindow) -> Option<Rect> {
    let pos = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    let s = window.scale_factor().ok().filter(|s| *s > 0.0)? / unit(window);
    Some(Rect {
        x: (f64::from(pos.x) / s).round() as i32,
        y: (f64::from(pos.y) / s).round() as i32,
        w: (f64::from(size.width) / s).round() as u32,
        h: (f64::from(size.height) / s).round() as u32,
    })
}

#[cfg(any(windows, test))]
pub fn ghost_style(ex: u32, on: bool) -> u32 {
    const TRANSPARENT: u32 = 0x0000_0020;
    const LAYERED: u32 = 0x0008_0000;
    if on {
        ex | TRANSPARENT | LAYERED
    } else {
        ex & !(TRANSPARENT | LAYERED)
    }
}

#[cfg(any(windows, test))]
pub fn tool_style(ex: u32) -> u32 {
    const APPWINDOW: u32 = 0x0004_0000;
    const TOOLWINDOW: u32 = 0x0000_0080;
    const NOACTIVATE: u32 = 0x0800_0000;
    (ex & !APPWINDOW) | TOOLWINDOW | NOACTIVATE
}

#[cfg(windows)]
pub use self::windows::*;

#[cfg(target_os = "macos")]
pub use self::mac::*;

#[cfg(windows)]
mod windows {
    use super::{Accessibility, Loss, Material, OnSignal, Rect, Signal, ghost_style, tool_style};
    use aiusage_shell::fullscreen::{self, Foreground};
    use std::cell::RefCell;
    use std::sync::OnceLock;
    use tauri::{AppHandle, Monitor, WebviewWindow};
    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
    use windows_sys::Win32::Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
        DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
        DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME,
        DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS,
        QueryDisplayConfig,
    };
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_CLOAKED, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmGetWindowAttribute,
        DwmSetWindowAttribute,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows_sys::Win32::System::Power::{
        POWERBROADCAST_SETTING, RegisterPowerSettingNotification,
    };
    use windows_sys::Win32::System::RemoteDesktop::{
        NOTIFY_FOR_THIS_SESSION, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTSFreeMemory,
        WTSINFOEXW, WTSQuerySessionInformationW, WTSRegisterSessionNotification, WTSSessionInfoEx,
    };
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
    use windows_sys::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
    use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
    use windows_sys::Win32::UI::Shell::{
        DefSubclassProc, NIF_INFO, NIIF_INFO, NIIF_RESPECT_QUIET_TIME, NIM_MODIFY,
        NIN_BALLOONUSERCLICK, NOTIFYICONDATAW, SetWindowSubclass, Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DEVICE_NOTIFY_WINDOW_HANDLE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND,
        GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW,
        GetWindowRect, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IsIconic, IsWindowVisible, IsZoomed,
        LWA_ALPHA, MA_NOACTIVATE, MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW, OBJID_WINDOW,
        PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND, PBT_POWERSETTINGCHANGE,
        SPI_SETWORKAREA, STYLESTRUCT, SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetLayeredWindowAttributes,
        SetWindowLongPtrW, SetWindowPos, ShowWindow, WINEVENT_OUTOFCONTEXT,
        WINEVENT_SKIPOWNPROCESS, WM_DISPLAYCHANGE, WM_MOUSEACTIVATE, WM_POWERBROADCAST,
        WM_SETTINGCHANGE, WM_STYLECHANGING, WM_WTSSESSION_CHANGE, WS_CAPTION, WTS_SESSION_LOCK,
        WTS_SESSION_UNLOCK,
    };

    const CAPTURE_EXCLUSION_BUILD: u32 = 19041;
    /// The callback message `tray-icon` registers for its notification icon.
    const TRAY_CALLBACK: u32 = 6002;
    const LANG_KOREAN: u16 = 0x12;
    const SUBCLASS_ID: usize = 0x4855_4400;

    thread_local! {
        static SIGNAL: RefCell<Option<OnSignal>> = const { RefCell::new(None) };
        static HOOKS: RefCell<Vec<HWINEVENTHOOK>> = const { RefCell::new(Vec::new()) };
    }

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

    pub fn content_protection_supported() -> bool {
        build() >= CAPTURE_EXCLUSION_BUILD
    }

    pub fn accessibility() -> Accessibility {
        Accessibility::default()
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

    fn display_power(lparam: LPARAM) -> Option<Signal> {
        if lparam == 0 {
            return None;
        }
        let setting = unsafe { &*(lparam as *const POWERBROADCAST_SETTING) };
        let g = setting.PowerSetting;
        let want = GUID_CONSOLE_DISPLAY_STATE;
        let same = (g.data1, g.data2, g.data3, g.data4)
            == (want.data1, want.data2, want.data3, want.data4);
        (same && setting.DataLength >= 1).then(|| Signal::ScreenSleep(setting.Data[0] == 0))
    }

    fn signal_of(msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<Signal> {
        match (msg, wparam as u32) {
            (WM_POWERBROADCAST, PBT_POWERSETTINGCHANGE) => display_power(lparam),
            (WM_DISPLAYCHANGE, _) => Some(Signal::Display),
            (WM_SETTINGCHANGE, SPI_SETWORKAREA) => Some(Signal::Display),
            (WM_POWERBROADCAST, PBT_APMSUSPEND) => Some(Signal::Sleep(true)),
            (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) => {
                Some(Signal::Sleep(false))
            }
            (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => Some(Signal::Lock(true)),
            (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => Some(Signal::Lock(false)),
            _ => None,
        }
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
        if msg == WM_STYLECHANGING && wparam as i32 == GWL_EXSTYLE && lparam != 0 {
            let style = unsafe { &mut *(lparam as *mut STYLESTRUCT) };
            style.styleNew = tool_style(style.styleNew);
        }
        if let Some(signal) = signal_of(msg, wparam, lparam)
            && data != 0
        {
            let on = unsafe { &*(data as *const OnSignal) };
            on(signal);
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    pub fn watch_loss(window: &WebviewWindow, on: impl Fn(Loss) + Send + 'static) {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_PROCESS_FAILED_KIND,
            COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
            COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
        };
        use webview2_com::ProcessFailedEventHandler;
        let _ = window.with_webview(move |view| {
            let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                if let Some(args) = args {
                    unsafe { args.ProcessFailedKind(&mut kind)? };
                    match kind {
                        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => {
                            on(Loss::Browser);
                        }
                        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => on(Loss::Page),
                        _ => {}
                    }
                }
                Ok(())
            }));
            let mut token = 0;
            let watched = unsafe {
                view.controller()
                    .CoreWebView2()
                    .and_then(|core| core.add_ProcessFailed(&handler, &mut token))
            };
            if let Err(e) = watched {
                eprintln!("web view failures could not be watched: {e}");
            }
        });
    }

    pub fn alert(title: &str, body: &str) {
        let text = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text(body).as_ptr(),
                text(title).as_ptr(),
                MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
            );
        }
    }

    fn enforce_style(hwnd: HWND) {
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if tool_style(ex) != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, tool_style(ex) as isize);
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
        }
    }

    pub fn prepare(window: &WebviewWindow, _material: Material, on: OnSignal) {
        let Some(hwnd) = handle(window) else {
            return;
        };
        SIGNAL.set(Some(on.clone()));
        let data = Box::into_raw(Box::new(on)) as usize;
        unsafe {
            SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, data);
            WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
            RegisterPowerSettingNotification(
                hwnd,
                &GUID_CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            );
            let corner = DWMWCP_DONOTROUND;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corner).cast(),
                size_of_val(&corner) as u32,
            );
        }
        enforce_style(hwnd);
    }

    unsafe extern "system" fn foreground_changed(
        _hook: HWINEVENTHOOK,
        event: u32,
        hwnd: HWND,
        object: i32,
        child: i32,
        _thread: u32,
        _time: u32,
    ) {
        if event == EVENT_OBJECT_LOCATIONCHANGE
            && (object != OBJID_WINDOW || child != 0 || hwnd != unsafe { GetForegroundWindow() })
        {
            return;
        }
        if let Some(on) = SIGNAL.with_borrow(Clone::clone) {
            on(Signal::Foreground);
        }
    }

    pub fn watch_fullscreen(_window: &WebviewWindow, on: bool) {
        HOOKS.with_borrow_mut(|hooks| {
            if !on {
                for hook in hooks.drain(..) {
                    unsafe { UnhookWinEvent(hook) };
                }
                return;
            }
            if !hooks.is_empty() {
                return;
            }
            for event in [EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_LOCATIONCHANGE] {
                let hook = unsafe {
                    SetWinEventHook(
                        event,
                        event,
                        std::ptr::null_mut(),
                        Some(foreground_changed),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                    )
                };
                if hook.is_null() {
                    eprintln!("full-screen windows could not be watched");
                } else {
                    hooks.push(hook);
                }
            }
        });
    }

    fn rect_of(r: windows_sys::Win32::Foundation::RECT) -> Rect {
        Rect {
            x: r.left,
            y: r.top,
            w: (r.right - r.left).max(0) as u32,
            h: (r.bottom - r.top).max(0) as u32,
        }
    }

    pub fn fullscreen_over(window: &WebviewWindow) -> Option<bool> {
        let hud = handle(window)?;
        let front = unsafe { GetForegroundWindow() };
        if front.is_null() {
            return None;
        }
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..unsafe { std::mem::zeroed() }
        };
        let monitor = unsafe { MonitorFromWindow(hud, MONITOR_DEFAULTTONEAREST) };
        let mut bounds = unsafe { std::mem::zeroed() };
        if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0
            || unsafe { GetWindowRect(front, &mut bounds) } == 0
        {
            return None;
        }
        let mut class = [0u16; 128];
        let mut cloaked = 0u32;
        let (length, style, zoomed) = unsafe {
            DwmGetWindowAttribute(
                front,
                DWMWA_CLOAKED as u32,
                (&raw mut cloaked).cast(),
                size_of_val(&cloaked) as u32,
            );
            (
                GetClassNameW(front, class.as_mut_ptr(), class.len() as i32),
                GetWindowLongPtrW(front, GWL_STYLE) as u32,
                IsZoomed(front) != 0,
            )
        };
        let class = String::from_utf16_lossy(&class[..length.max(0) as usize]);
        let front = Foreground {
            class: &class,
            own: front == hud,
            visible: cloaked == 0 && unsafe { IsWindowVisible(front) } != 0,
            minimized: unsafe { IsIconic(front) } != 0,
            maximized_with_caption: zoomed && style & WS_CAPTION == WS_CAPTION,
            rect: rect_of(bounds),
        };
        fullscreen::verdict(&front, rect_of(info.rcMonitor))
    }

    pub fn restore(window: &WebviewWindow, pinned: bool) {
        let Some(hwnd) = handle(window) else {
            return;
        };
        enforce_style(hwnd);
        unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        if pinned {
            set_pinned(window, true);
        }
    }

    pub fn show(window: &WebviewWindow, pinned: bool) {
        let Some(hwnd) = handle(window) else {
            return;
        };
        enforce_style(hwnd);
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

    /// The window library reports a window it failed to create as built.
    pub fn exists(window: &WebviewWindow) -> bool {
        handle(window).is_some()
    }

    pub fn is_visible(window: &WebviewWindow) -> bool {
        handle(window).is_some_and(|hwnd| unsafe { IsWindowVisible(hwnd) != 0 })
    }

    pub fn set_pinned(window: &WebviewWindow, pinned: bool) {
        if let Some(hwnd) = handle(window) {
            enforce_style(hwnd);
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

    pub fn locked() -> bool {
        let mut data: *mut u16 = std::ptr::null_mut();
        let mut size = 0u32;
        unsafe {
            if WTSQuerySessionInformationW(
                std::ptr::null_mut(),
                WTS_CURRENT_SESSION,
                WTSSessionInfoEx,
                &mut data,
                &mut size,
            ) == 0
                || data.is_null()
            {
                return false;
            }
            let locked = size as usize >= size_of::<WTSINFOEXW>() && {
                let info = data.cast::<WTSINFOEXW>().read_unaligned();
                info.Level == 1
                    && info.Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_LOCK as i32
            };
            WTSFreeMemory(data.cast());
            locked
        }
    }

    /// `set_ignore_cursor_events` would hide the HUD: the window library never
    /// learns that `show` made it visible without activating it.
    pub fn set_click_through(window: &WebviewWindow, on: bool) {
        let Some(hwnd) = handle(window) else {
            return;
        };
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ghost_style(ex, on) as isize);
            if on {
                SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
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

    pub fn unit(window: &WebviewWindow) -> f64 {
        window
            .scale_factor()
            .ok()
            .filter(|s| *s > 0.0)
            .unwrap_or(1.0)
    }

    pub fn screen_scale(m: &Monitor) -> f64 {
        m.scale_factor()
    }

    pub fn cursor(app: &AppHandle) -> Option<(f64, f64)> {
        app.cursor_position().ok().map(|p| (p.x, p.y))
    }

    pub fn match_key(m: &Monitor) -> Option<String> {
        m.name().cloned()
    }

    fn wide(text: &[u16]) -> String {
        let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
        String::from_utf16_lossy(&text[..end])
    }

    fn device_info<T>(
        info: &mut T,
        kind: i32,
        adapter: windows_sys::Win32::Foundation::LUID,
        id: u32,
    ) -> bool {
        let header = info as *mut T as *mut DISPLAYCONFIG_DEVICE_INFO_HEADER;
        unsafe {
            (*header).r#type = kind;
            (*header).size = size_of::<T>() as u32;
            (*header).adapterId = adapter;
            (*header).id = id;
            DisplayConfigGetDeviceInfo(header) == 0
        }
    }

    pub fn monitor_ids() -> Vec<(String, String)> {
        let (mut paths_len, mut modes_len) = (0u32, 0u32);
        if unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths_len, &mut modes_len)
        } != 0
        {
            return Vec::new();
        }
        let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> =
            vec![unsafe { std::mem::zeroed() }; paths_len as usize];
        let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> =
            vec![unsafe { std::mem::zeroed() }; modes_len as usize];
        if unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut paths_len,
                paths.as_mut_ptr(),
                &mut modes_len,
                modes.as_mut_ptr(),
                std::ptr::null_mut(),
            )
        } != 0
        {
            return Vec::new();
        }
        paths.truncate(paths_len as usize);
        paths
            .iter()
            .filter_map(|p| {
                let mut source: DISPLAYCONFIG_SOURCE_DEVICE_NAME = unsafe { std::mem::zeroed() };
                let mut target: DISPLAYCONFIG_TARGET_DEVICE_NAME = unsafe { std::mem::zeroed() };
                let ok = device_info(
                    &mut source,
                    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    p.sourceInfo.adapterId,
                    p.sourceInfo.id,
                ) && device_info(
                    &mut target,
                    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    p.targetInfo.adapterId,
                    p.targetInfo.id,
                );
                let id = wide(&target.monitorDevicePath);
                (ok && !id.is_empty()).then(|| (wide(&source.viewGdiDeviceName), id))
            })
            .collect()
    }

    pub fn balloon(tray: HWND, title: &str, body: &str) -> bool {
        fn fill<const N: usize>(into: &mut [u16; N], text: &str) {
            for (slot, unit) in into.iter_mut().zip(text.encode_utf16().take(N - 1)) {
                *slot = unit;
            }
        }
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = tray;
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
        fill(&mut data.szInfoTitle, title);
        fill(&mut data.szInfo, body);
        (1..=8).any(|id| {
            data.uID = id;
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) != 0 }
        })
    }

    unsafe extern "system" fn tray_subclass(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        data: usize,
    ) -> LRESULT {
        if msg == TRAY_CALLBACK && lparam as u32 == NIN_BALLOONUSERCLICK && data != 0 {
            let on = unsafe { &*(data as *const Box<dyn Fn()>) };
            on();
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    pub fn watch_balloon_click(tray: HWND, on: impl Fn() + 'static) {
        let on: Box<dyn Fn()> = Box::new(on);
        let data = Box::into_raw(Box::new(on)) as usize;
        unsafe { SetWindowSubclass(tray, Some(tray_subclass), SUBCLASS_ID, data) };
    }

    pub fn activate(_app: &AppHandle) {}

    pub fn copy_text(window: &WebviewWindow, text: &str) -> Result<(), String> {
        use windows_sys::Win32::Foundation::GlobalFree;
        use windows_sys::Win32::System::DataExchange::{
            CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
        };
        use windows_sys::Win32::System::Memory::{
            GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
        };
        const CF_UNICODETEXT: u32 = 13;
        let owner = handle(window).ok_or_else(|| "the HUD window is not ready".to_string())?;
        let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        let opened = (0..10).any(|attempt| {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            unsafe { OpenClipboard(owner) != 0 }
        });
        if !opened {
            return Err("the clipboard is in use by another app".into());
        }
        let copied = unsafe {
            let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * size_of::<u16>());
            let dst = if mem.is_null() {
                std::ptr::null_mut()
            } else {
                GlobalLock(mem).cast::<u16>()
            };
            if dst.is_null() {
                if !mem.is_null() {
                    GlobalFree(mem);
                }
                false
            } else {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
                GlobalUnlock(mem);
                let placed =
                    EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT, mem).is_null();
                if !placed {
                    GlobalFree(mem);
                }
                placed
            }
        };
        unsafe { CloseClipboard() };
        if copied {
            Ok(())
        } else {
            Err("the text could not be placed on the clipboard".into())
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{Accessibility, Loss, Material, OnSignal, Rect, Signal};
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{
        AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    };
    use objc2_app_kit::{
        NSApplication, NSApplicationDidChangeScreenParametersNotification, NSEvent, NSScreen,
        NSTrackingArea, NSTrackingAreaOptions, NSWindow, NSWindowCollectionBehavior, NSWindowLevel,
        NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
        NSWorkspaceDidWakeNotification, NSWorkspaceScreensDidSleepNotification,
        NSWorkspaceScreensDidWakeNotification, NSWorkspaceWillSleepNotification,
    };
    use objc2_foundation::{
        NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSNotificationName,
        NSObject, NSPoint, NSRect, NSSize, NSString,
    };
    use std::ffi::{c_char, c_void};
    use std::ptr::NonNull;
    use tauri::window::{Effect, EffectState, EffectsBuilder};
    use tauri::{AppHandle, LogicalPosition, Monitor, WebviewWindow};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CgRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGGetActiveDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
        fn CGDisplayBounds(display: u32) -> CgRect;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn CGDisplayCreateUUIDFromDisplayID(display: u32) -> *const c_void;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFUUIDCreateString(alloc: *const c_void, uuid: *const c_void) -> *const c_void;
        fn CFStringGetCString(s: *const c_void, buf: *mut c_char, size: isize, enc: u32) -> u8;
        fn CFRelease(cf: *const c_void);
    }

    const UTF8: u32 = 0x0800_0100;
    const MAX_DISPLAYS: usize = 32;
    const FLOATING_LEVEL: NSWindowLevel = 5;
    const NORMAL_LEVEL: NSWindowLevel = 0;

    pub fn content_protection_supported() -> bool {
        true
    }

    pub fn locale() -> String {
        objc2_foundation::NSLocale::preferredLanguages()
            .firstObject()
            .map(|s| s.to_string())
            .unwrap_or_default()
    }

    pub fn accessibility() -> Accessibility {
        let workspace = NSWorkspace::sharedWorkspace();
        Accessibility {
            reduce_transparency: workspace.accessibilityDisplayShouldReduceTransparency(),
            increase_contrast: workspace.accessibilityDisplayShouldIncreaseContrast(),
            reduce_motion: workspace.accessibilityDisplayShouldReduceMotion(),
        }
    }

    pub fn watch_loss(_window: &WebviewWindow, _on: impl Fn(Loss) + Send + 'static) {}

    pub fn alert(title: &str, body: &str) {
        eprintln!("{title}: {body}");
    }

    fn watch(center: &NSNotificationCenter, name: &NSNotificationName, act: impl Fn() + 'static) {
        let block = RcBlock::new(move |_: NonNull<NSNotification>| act());
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
        };
        std::mem::forget(token);
    }

    fn observe(
        center: &NSNotificationCenter,
        name: &NSNotificationName,
        on: &OnSignal,
        signal: Signal,
    ) {
        let on = on.clone();
        watch(center, name, move || on(signal));
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = OnSignal]
        struct Tracker;

        impl Tracker {
            #[unsafe(method(mouseEntered:))]
            fn entered(&self, _event: &NSEvent) {
                (self.ivars())(Signal::Hover(true));
            }

            #[unsafe(method(mouseExited:))]
            fn exited(&self, _event: &NSEvent) {
                (self.ivars())(Signal::Hover(false));
            }
        }
    );

    fn track(ns: &NSWindow, mtm: MainThreadMarker, on: OnSignal) {
        let Some(view) = ns.contentView() else {
            return;
        };
        let tracker: Retained<Tracker> =
            unsafe { msg_send![super(Tracker::alloc(mtm).set_ivars(on)), init] };
        let owner: &AnyObject = tracker.as_ref();
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                NSTrackingAreaOptions::MouseEnteredAndExited
                    | NSTrackingAreaOptions::ActiveAlways
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(owner),
                None,
            )
        };
        view.addTrackingArea(&area);
        std::mem::forget(tracker);
    }

    pub fn watch_fullscreen(window: &WebviewWindow, on: bool) {
        on_main(window, move |ns, _| {
            let mut behavior = ns.collectionBehavior();
            behavior.set(NSWindowCollectionBehavior::FullScreenAuxiliary, !on);
            behavior.set(NSWindowCollectionBehavior::FullScreenNone, on);
            ns.setCollectionBehavior(behavior);
        });
    }

    pub fn fullscreen_over(_window: &WebviewWindow) -> Option<bool> {
        None
    }

    pub fn restore(window: &WebviewWindow, pinned: bool) {
        show(window, pinned);
    }

    fn join_spaces(ns: &NSWindow) {
        ns.setCollectionBehavior(
            (ns.collectionBehavior() - NSWindowCollectionBehavior::MoveToActiveSpace)
                | NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
    }

    fn on_main(
        window: &WebviewWindow,
        act: impl FnOnce(&NSWindow, MainThreadMarker) + Send + 'static,
    ) {
        if let Some(mtm) = MainThreadMarker::new() {
            if let Some(ns) = ns_window(window) {
                act(ns, mtm);
            }
            return;
        }
        let target = window.clone();
        let _ = window.run_on_main_thread(move || {
            if let (Some(mtm), Some(ns)) = (MainThreadMarker::new(), ns_window(&target)) {
                act(ns, mtm);
            }
        });
    }

    pub fn prepare(window: &WebviewWindow, material: Material, on: OnSignal) {
        if material == Material::Native {
            let _ = window.set_effects(
                EffectsBuilder::new()
                    .effect(Effect::HudWindow)
                    .state(EffectState::Active)
                    .radius(8.0)
                    .build(),
            );
        }
        let hover = on.clone();
        on_main(window, move |ns, mtm| {
            join_spaces(ns);
            track(ns, mtm, hover);
        });
        let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
        let distributed = NSDistributedNotificationCenter::defaultCenter();
        let local = NSNotificationCenter::defaultCenter();
        unsafe {
            observe(
                &workspace,
                NSWorkspaceWillSleepNotification,
                &on,
                Signal::Sleep(true),
            );
            observe(
                &workspace,
                NSWorkspaceDidWakeNotification,
                &on,
                Signal::Sleep(false),
            );
            observe(
                &workspace,
                NSWorkspaceScreensDidSleepNotification,
                &on,
                Signal::ScreenSleep(true),
            );
            observe(
                &workspace,
                NSWorkspaceScreensDidWakeNotification,
                &on,
                Signal::ScreenSleep(false),
            );
            observe(
                &local,
                NSApplicationDidChangeScreenParametersNotification,
                &on,
                Signal::Display,
            );
            let changed = on.clone();
            watch(
                &workspace,
                NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
                move || changed(Signal::Accessibility(accessibility())),
            );
        }
        observe(
            &distributed,
            &NSString::from_str("com.apple.screenIsLocked"),
            &on,
            Signal::Lock(true),
        );
        observe(
            &distributed,
            &NSString::from_str("com.apple.screenIsUnlocked"),
            &on,
            Signal::Lock(false),
        );
    }

    fn ns_window(window: &WebviewWindow) -> Option<&NSWindow> {
        let ptr = window.ns_window().ok()?;
        (!ptr.is_null()).then(|| unsafe { &*ptr.cast::<NSWindow>() })
    }

    fn level(pinned: bool) -> NSWindowLevel {
        if pinned { FLOATING_LEVEL } else { NORMAL_LEVEL }
    }

    pub fn show(window: &WebviewWindow, pinned: bool) {
        on_main(window, move |ns, _| {
            ns.setLevel(level(pinned));
            ns.orderFrontRegardless();
        });
    }

    pub fn hide(window: &WebviewWindow) {
        let _ = window.hide();
    }

    pub fn exists(window: &WebviewWindow) -> bool {
        window.ns_window().is_ok()
    }

    pub fn is_visible(window: &WebviewWindow) -> bool {
        window.is_visible().unwrap_or(false)
    }

    pub fn locked() -> bool {
        false
    }

    pub fn set_click_through(window: &WebviewWindow, on: bool) {
        let _ = window.set_ignore_cursor_events(on);
    }

    pub fn set_pinned(window: &WebviewWindow, pinned: bool) {
        on_main(window, move |ns, _| ns.setLevel(level(pinned)));
    }

    pub fn set_rect(window: &WebviewWindow, r: Rect) {
        let target = window.clone();
        let _ = window.run_on_main_thread(move || {
            let Some(mtm) = MainThreadMarker::new() else {
                return;
            };
            let Some(height) = NSScreen::screens(mtm)
                .firstObject()
                .map(|s| s.frame().size.height)
            else {
                return;
            };
            if let Some(ns) = ns_window(&target) {
                let frame = NSRect::new(
                    NSPoint::new(f64::from(r.x), height - f64::from(r.y) - f64::from(r.h)),
                    NSSize::new(f64::from(r.w), f64::from(r.h)),
                );
                ns.setFrame_display(frame, true);
            }
        });
    }

    pub fn move_to(window: &WebviewWindow, x: i32, y: i32) {
        let _ = window.set_position(LogicalPosition::new(x, y));
    }

    pub fn unit(_window: &WebviewWindow) -> f64 {
        1.0
    }

    pub fn screen_scale(_m: &Monitor) -> f64 {
        1.0
    }

    pub fn cursor(app: &AppHandle) -> Option<(f64, f64)> {
        let p = app.cursor_position().ok()?;
        let s = app.primary_monitor().ok().flatten()?.scale_factor();
        (s > 0.0).then_some((p.x / s, p.y / s))
    }

    fn origin_key(x: f64, y: f64) -> String {
        format!("{},{}", x.round(), y.round())
    }

    pub fn match_key(m: &Monitor) -> Option<String> {
        let s = m.scale_factor();
        let p = m.position();
        (s > 0.0).then(|| origin_key(f64::from(p.x) / s, f64::from(p.y) / s))
    }

    fn uuid(display: u32) -> Option<String> {
        unsafe {
            let id = CGDisplayCreateUUIDFromDisplayID(display);
            if id.is_null() {
                return None;
            }
            let text = CFUUIDCreateString(std::ptr::null(), id);
            CFRelease(id);
            if text.is_null() {
                return None;
            }
            let mut buf = [0 as c_char; 64];
            let ok = CFStringGetCString(text, buf.as_mut_ptr(), buf.len() as isize, UTF8) != 0;
            CFRelease(text);
            ok.then(|| {
                std::ffi::CStr::from_ptr(buf.as_ptr())
                    .to_string_lossy()
                    .into_owned()
            })
        }
    }

    pub fn monitor_ids() -> Vec<(String, String)> {
        let mut ids = [0u32; MAX_DISPLAYS];
        let mut count = 0u32;
        if unsafe { CGGetActiveDisplayList(MAX_DISPLAYS as u32, ids.as_mut_ptr(), &mut count) } != 0
        {
            return Vec::new();
        }
        ids[..(count as usize).min(MAX_DISPLAYS)]
            .iter()
            .filter_map(|&d| {
                let b = unsafe { CGDisplayBounds(d) };
                uuid(d).map(|u| (origin_key(b.x, b.y), u))
            })
            .collect()
    }

    pub fn copy_text(_window: &WebviewWindow, text: &str) -> Result<(), String> {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut child = Command::new("/usr/bin/pbcopy")
            .env("LANG", "en_US.UTF-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("the clipboard could not be reached: {e}"))?;
        let written = child
            .stdin
            .take()
            .ok_or_else(|| "the clipboard could not be reached".to_string())
            .and_then(|mut pipe| pipe.write_all(text.as_bytes()).map_err(|e| e.to_string()));
        let status = child.wait().map_err(|e| e.to_string())?;
        written?;
        if status.success() {
            Ok(())
        } else {
            Err("the text could not be placed on the clipboard".into())
        }
    }

    pub fn activate(app: &AppHandle) {
        let _ = app.run_on_main_thread(|| {
            if let Some(mtm) = MainThreadMarker::new() {
                #[allow(deprecated)]
                NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_style_hides_from_alt_tab_and_never_activates() {
        assert_eq!(tool_style(0x0004_0000), 0x0800_0080);
        assert_eq!(tool_style(0x0800_0080), 0x0800_0080);
        assert_eq!(tool_style(0x0004_0108), 0x0800_0188);
    }

    #[test]
    fn hud_style_keeps_click_through_bits() {
        const TRANSPARENT: u32 = 0x0000_0020;
        const LAYERED: u32 = 0x0008_0000;
        let ghost = tool_style(TRANSPARENT | LAYERED | 0x0004_0000);
        assert_eq!(ghost & TRANSPARENT, TRANSPARENT);
        assert_eq!(ghost & LAYERED, LAYERED);
        assert_eq!(ghost, 0x0808_00a0);
        assert_eq!(tool_style(ghost), ghost);
        assert_eq!(tool_style(LAYERED) & TRANSPARENT, 0);
        assert_eq!(ghost_style(0x0800_0088, true), 0x0808_00a8);
        assert_eq!(ghost_style(0x0808_00a8, false), 0x0800_0088);
    }
}
