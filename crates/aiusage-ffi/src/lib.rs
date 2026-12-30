#![allow(clippy::missing_safety_doc)]

use aiusage_core::config::Offset;
use aiusage_core::headline::tool_name;
use aiusage_core::{ProviderId, SnapshotDTO, Store};
use aiusage_shell::hub::{self, Cause, Hub};
use aiusage_shell::i18n::Lang;
use aiusage_shell::notice::Notification;
use aiusage_shell::{donut, i18n};
use serde_json::{Value, json};
use std::ffi::{CStr, CString, c_char, c_void};
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::ptr;
use std::sync::{Arc, Mutex};

pub const ABI_VERSION: u32 = 1;
const DONUT_BYTES: usize = (donut::SIZE * donut::SIZE * 4) as usize;
const TEMPLATE_FILL: [u8; 4] = [0, 0, 0, 255];
const TEMPLATE_TRACK: [u8; 4] = [0, 0, 0, 90];

pub type AiusageCallback = extern "C" fn(*mut c_void, *const c_char);

pub struct AiusageHub {
    hub: Arc<Hub>,
    gate: Arc<Mutex<bool>>,
}

struct Userdata(*mut c_void);

unsafe impl Send for Userdata {}
unsafe impl Sync for Userdata {}

impl Userdata {
    fn get(&self) -> *mut c_void {
        self.0
    }
}

fn guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    panic::catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

unsafe fn text<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(ptr) }.to_str().ok()
}

fn owned(value: &Value) -> *mut c_char {
    CString::new(value.to_string()).map_or(ptr::null_mut(), CString::into_raw)
}

fn event(snap: Option<&SnapshotDTO>, providers: &[ProviderId], all: &[SnapshotDTO]) -> Value {
    json!({
        "kind": if snap.is_some() { "snapshot" } else { "lineup" },
        "snapshot": snap,
        "providers": providers,
        "snapshots": all,
    })
}

fn notice_event(notice: &Notification) -> Value {
    let text = |lang| {
        let (title, body) = notice.message(lang);
        json!({"title": title, "body": body})
    };
    let mut providers: Vec<ProviderId> = notice.alerts.iter().map(|a| a.provider).collect();
    providers.dedup();
    json!({
        "kind": "notify",
        "snapshot": null,
        "providers": providers,
        "snapshots": [],
        "onlyHidden": notice.only_hidden,
        "notice": {"ko": text(Lang::Ko), "en": text(Lang::En)},
    })
}

fn refresh_event(pending: &[ProviderId]) -> Value {
    json!({
        "kind": "refresh",
        "snapshot": null,
        "providers": pending,
        "snapshots": [],
    })
}

fn failure(error: &str) -> *mut c_char {
    owned(&json!({"ok": false, "error": error}))
}

#[unsafe(no_mangle)]
pub extern "C" fn aiusage_abi_version() -> u32 {
    guard(0, || ABI_VERSION)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aiusage_hub_create(
    fixture_path: *const c_char,
    cb: Option<AiusageCallback>,
    userdata: *mut c_void,
) -> *mut AiusageHub {
    let userdata = Userdata(userdata);
    guard(ptr::null_mut(), move || {
        let fixture = if fixture_path.is_null() {
            None
        } else {
            match unsafe { CStr::from_ptr(fixture_path) }.to_str() {
                Ok("") => None,
                Ok(path) => Some(hub::load_fixture(Path::new(path))),
                Err(_) => return ptr::null_mut(),
            }
        };
        let fixture = fixture.or_else(|| {
            std::env::var_os("AIUSAGEHUD_FIXTURE").map(|p| hub::load_fixture(Path::new(&p)))
        });
        let store = if fixture.is_none() {
            Store::open_default()
        } else {
            None
        };
        let gate = Arc::new(Mutex::new(false));
        let open = Arc::clone(&gate);
        let send = Arc::new(move |value: &dyn Fn() -> Value| {
            let Some(cb) = cb else {
                return;
            };
            let _ = panic::catch_unwind(AssertUnwindSafe(|| {
                let Ok(body) = CString::new(value().to_string()) else {
                    return;
                };
                let closed = open.lock().unwrap_or_else(|e| e.into_inner());
                if !*closed {
                    cb(userdata.get(), body.as_ptr());
                }
            }));
        });
        let events = Arc::clone(&send);
        let refreshes = Arc::clone(&send);
        let hub = Arc::new(
            Hub::new(fixture, store, move |snap, providers, all| {
                events(&|| event(snap, providers, all));
            })
            .notifying(move |notice| send(&|| notice_event(notice)))
            .reporting_refresh(move |pending| refreshes(&|| refresh_event(pending))),
        );
        hub.start();
        Box::into_raw(Box::new(AiusageHub { hub, gate }))
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aiusage_hub_destroy(hub: *mut AiusageHub) {
    if hub.is_null() {
        return;
    }
    let boxed = unsafe { Box::from_raw(hub) };
    guard((), || {
        *boxed.gate.lock().unwrap_or_else(|e| e.into_inner()) = true;
        boxed.hub.shutdown();
    });
    drop(boxed);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aiusage_hub_state_json(hub: *const AiusageHub) -> *mut c_char {
    guard(ptr::null_mut(), || {
        let Some(h) = (unsafe { hub.as_ref() }) else {
            return ptr::null_mut();
        };
        let hub = &h.hub;
        let config = hub.config();
        let tools: Vec<Value> = config
            .providers
            .iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "name": tool_name(p.id),
                    "snapshot": hub.snapshot(p.id),
                })
            })
            .collect();
        let strings: Value = serde_json::from_str(i18n::raw_strings_json()).unwrap_or(Value::Null);
        owned(&json!({
            "version": env!("CARGO_PKG_VERSION"),
            "providers": hub.providers(),
            "snapshots": hub.snapshots(),
            "config": config,
            "issue": hub.issue(),
            "dataDir": hub.data_dir().map(|d| d.display().to_string()),
            "tools": tools,
            "strings": strings,
        }))
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aiusage_hub_patch_config(
    hub: *const AiusageHub,
    patch_json: *const c_char,
) -> *mut c_char {
    guard(ptr::null_mut(), || {
        let Some(h) = (unsafe { hub.as_ref() }) else {
            return ptr::null_mut();
        };
        let Some(patch) = (unsafe { text(patch_json) }) else {
            return failure("the patch is missing or is not UTF-8 text");
        };
        let map = match serde_json::from_str::<Value>(patch) {
            Ok(Value::Object(map)) => map,
            Ok(_) => return failure("the patch must be a JSON object"),
            Err(e) => return failure(&e.to_string()),
        };
        let applied = |config| {
            owned(&json!({
                "ok": true,
                "config": config,
                "providers": h.hub.providers(),
                "snapshots": h.hub.snapshots(),
            }))
        };
        if let (1, Some(seen)) = (map.len(), map.get("acknowledge")) {
            let Ok(provider) = serde_json::from_value::<Option<ProviderId>>(seen.clone()) else {
                return failure("unknown tool");
            };
            h.hub.acknowledge(provider);
            return applied(h.hub.config());
        }
        match h.hub.patch(&map) {
            Ok(change) => applied(change.after),
            Err(rejected) => owned(&json!({"ok": false, "rejected": rejected})),
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aiusage_hub_remember_position(
    hub: *const AiusageHub,
    monitor_key: *const c_char,
    right: f64,
    top: f64,
) {
    guard((), || {
        let (Some(h), Some(key)) = (unsafe { hub.as_ref() }, unsafe { text(monitor_key) }) else {
            return;
        };
        if !right.is_finite() || !top.is_finite() {
            return;
        }
        let key = key.to_string();
        h.hub.remember(|c| {
            c.positions.insert(key.clone(), Offset { right, top });
            c.last_monitor = Some(key);
        });
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aiusage_hub_reset_position(
    hub: *const AiusageHub,
    monitor_key: *const c_char,
) {
    guard((), || {
        let (Some(h), Some(key)) = (unsafe { hub.as_ref() }, unsafe { text(monitor_key) }) else {
            return;
        };
        let key = key.to_string();
        h.hub.remember(|c| {
            c.positions.remove(&key);
            c.last_monitor = Some(key);
        });
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aiusage_hub_set_pill(hub: *const AiusageHub, pill: bool) {
    guard((), || {
        if let Some(h) = unsafe { hub.as_ref() } {
            h.hub.remember(|c| c.pill = pill);
        }
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aiusage_hub_refresh(hub: *const AiusageHub) {
    guard((), || {
        if let Some(h) = unsafe { hub.as_ref() } {
            h.hub.refresh();
        }
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aiusage_hub_retry(hub: *const AiusageHub, provider: *const c_char) {
    guard((), || {
        let (Some(h), Some(name)) = (unsafe { hub.as_ref() }, unsafe { text(provider) }) else {
            return;
        };
        if let Some(id) = ProviderId::parse(name) {
            h.hub.retry(id);
        }
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aiusage_hub_summary(
    hub: *const AiusageHub,
    provider: *const c_char,
    lang: *const c_char,
) -> *mut c_char {
    guard(ptr::null_mut(), || {
        let (Some(h), Some(name)) = (unsafe { hub.as_ref() }, unsafe { text(provider) }) else {
            return ptr::null_mut();
        };
        let lang = i18n::Lang::from_locale(unsafe { text(lang) }.unwrap_or(""));
        ProviderId::parse(name)
            .and_then(|id| h.hub.summary(id, lang))
            .and_then(|summary| CString::new(summary).ok())
            .map_or(ptr::null_mut(), CString::into_raw)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aiusage_hub_login(
    hub: *const AiusageHub,
    provider: *const c_char,
) -> *mut c_char {
    guard(ptr::null_mut(), || {
        let Some(h) = (unsafe { hub.as_ref() }) else {
            return ptr::null_mut();
        };
        let Some(id) = (unsafe { text(provider) }).and_then(ProviderId::parse) else {
            return failure("unknown tool");
        };
        match h.hub.launch_login(id) {
            Ok(()) => owned(&json!({"ok": true})),
            Err(error) => failure(&error),
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aiusage_hub_set_power(hub: *const AiusageHub, cause: u8, on: bool) {
    guard((), || {
        let Some(h) = (unsafe { hub.as_ref() }) else {
            return;
        };
        let cause = match cause {
            0 => Cause::Sleep,
            1 => Cause::Lock,
            2 => Cause::Display,
            _ => return,
        };
        h.hub.set_cause(cause, on);
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aiusage_render_donut(
    percent_or_negative: f64,
    out_rgba: *mut u8,
    out_len: usize,
) -> bool {
    guard(false, || {
        if out_rgba.is_null() || out_len < DONUT_BYTES {
            return false;
        }
        let percent = (percent_or_negative >= 0.0 && percent_or_negative.is_finite())
            .then_some(percent_or_negative);
        let rgba = donut::render(percent, TEMPLATE_FILL, TEMPLATE_TRACK);
        if rgba.len() != DONUT_BYTES {
            return false;
        }
        unsafe { ptr::copy_nonoverlapping(rgba.as_ptr(), out_rgba, DONUT_BYTES) };
        true
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aiusage_string_free(ptr: *mut c_char) {
    guard((), || {
        if !ptr.is_null() {
            drop(unsafe { CString::from_raw(ptr) });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    const HEADER: &str = include_str!("../include/aiusage_ffi.h");
    const SOURCE: &str = include_str!("lib.rs");

    #[derive(Default)]
    struct Probe {
        events: AtomicUsize,
        kinds: Mutex<Vec<String>>,
        destroyed: AtomicBool,
        late: AtomicUsize,
        inflight: AtomicUsize,
    }

    extern "C" fn record(userdata: *mut c_void, body: *const c_char) {
        let probe = unsafe { &*(userdata as *const Probe) };
        if probe.destroyed.load(Ordering::SeqCst) {
            probe.late.fetch_add(1, Ordering::SeqCst);
        }
        thread::sleep(Duration::from_millis(1));
        let text = unsafe { CStr::from_ptr(body) }.to_str().unwrap();
        let value: Value = serde_json::from_str(text).unwrap();
        let kind = value["kind"].as_str().unwrap().to_string();
        assert!(value["providers"].is_array() && value["snapshots"].is_array());
        assert_eq!(value["snapshot"].is_object(), kind == "snapshot");
        probe.kinds.lock().unwrap().push(kind);
        probe.events.fetch_add(1, Ordering::SeqCst);
    }

    extern "C" fn slow(userdata: *mut c_void, _body: *const c_char) {
        let probe = unsafe { &*(userdata as *const Probe) };
        probe.inflight.fetch_add(1, Ordering::SeqCst);
        if probe.destroyed.load(Ordering::SeqCst) {
            probe.late.fetch_add(1, Ordering::SeqCst);
        }
        thread::sleep(Duration::from_millis(100));
        probe.events.fetch_add(1, Ordering::SeqCst);
        probe.inflight.fetch_sub(1, Ordering::SeqCst);
    }

    fn fixture_path() -> CString {
        CString::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/hud_snapshots.json"
        ))
        .unwrap()
    }

    fn create(probe: &Arc<Probe>) -> *mut AiusageHub {
        let path = fixture_path();
        let userdata = Arc::as_ptr(probe) as *mut c_void;
        let hub = unsafe { aiusage_hub_create(path.as_ptr(), Some(record), userdata) };
        assert!(!hub.is_null());
        hub
    }

    fn take(ptr: *mut c_char) -> Value {
        assert!(!ptr.is_null());
        let text = unsafe { CStr::from_ptr(ptr) }.to_str().unwrap().to_string();
        unsafe { aiusage_string_free(ptr) };
        serde_json::from_str(&text).unwrap()
    }

    fn state(hub: *const AiusageHub) -> Value {
        take(unsafe { aiusage_hub_state_json(hub) })
    }

    fn patch(hub: *const AiusageHub, body: &str) -> Value {
        let body = CString::new(body).unwrap();
        take(unsafe { aiusage_hub_patch_config(hub, body.as_ptr()) })
    }

    fn pixel(img: &[u8], x: usize, y: usize) -> [u8; 4] {
        let i = (y * donut::SIZE as usize + x) * 4;
        [img[i], img[i + 1], img[i + 2], img[i + 3]]
    }

    #[test]
    fn the_abi_version_and_header_constants_match() {
        assert_eq!(aiusage_abi_version(), 1);
        assert!(HEADER.contains(&format!("#define AIUSAGE_ABI_VERSION {ABI_VERSION}\n")));
        assert!(HEADER.contains(&format!("#define AIUSAGE_DONUT_SIZE {}\n", donut::SIZE)));
        for (name, cause) in [("SLEEP", 0), ("LOCK", 1), ("DISPLAY", 2)] {
            assert!(HEADER.contains(&format!("#define AIUSAGE_CAUSE_{name} {cause}\n")));
        }
    }

    #[test]
    fn the_header_declares_every_export() {
        let exports: Vec<&str> = SOURCE
            .split("#[cfg(test)]")
            .next()
            .unwrap()
            .split("#[unsafe(no_mangle)]")
            .skip(1)
            .filter_map(|chunk| chunk.split("fn ").nth(1)?.split('(').next())
            .collect();
        assert_eq!(exports.len(), 15);
        for name in &exports {
            assert_eq!(HEADER.matches(&format!("{name}(")).count(), 1, "{name}");
            assert!(name.starts_with("aiusage_"), "{name}");
        }
        assert_eq!(HEADER.matches(");\n").count(), exports.len() + 1);
        let map = include_str!("../include/module.modulemap");
        assert!(map.contains("module CAiusageFFI") && map.contains("header \"aiusage_ffi.h\""));
    }

    #[test]
    fn a_fixture_hub_runs_its_whole_lifecycle() {
        let probe = Arc::new(Probe::default());
        let hub = create(&probe);
        let until = Instant::now() + Duration::from_secs(10);
        while probe.events.load(Ordering::SeqCst) < 5 && Instant::now() < until {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(probe.events.load(Ordering::SeqCst), 5);
        assert!(probe.kinds.lock().unwrap().iter().all(|k| k == "snapshot"));

        let s = state(hub);
        assert_eq!(s["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(s["providers"].as_array().unwrap().len(), 5);
        assert_eq!(s["snapshots"].as_array().unwrap().len(), 5);
        assert_eq!(s["issue"], json!({"kind": "session"}));
        assert_eq!(s["dataDir"], Value::Null);
        let tools = s["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 5);
        assert!(
            tools
                .iter()
                .all(|t| t["name"].is_string() && t["snapshot"].is_object())
        );
        assert_eq!(s["strings"]["en"]["tray.quit"], "Quit");
        assert_eq!(s["strings"]["ko"]["tray.quit"], "종료");
        assert!(s["config"]["warnAt"].is_number());

        let ok = patch(hub, r#"{"warnAt": 50}"#);
        assert_eq!(ok["ok"], true);
        assert_eq!(ok["config"]["warnAt"], 50.0);
        assert_eq!(ok["providers"].as_array().unwrap().len(), 5);
        assert_eq!(ok["snapshots"].as_array().unwrap().len(), 5);
        assert_eq!(probe.kinds.lock().unwrap().last().unwrap(), "lineup");
        let bad = patch(hub, r#"{"layout": "nope"}"#);
        assert_eq!(bad["ok"], false);
        assert!(bad["rejected"]["layout"].is_string());
        for body in ["not json", "[1]", "null"] {
            let out = patch(hub, body);
            assert_eq!(out["ok"], false);
            assert!(out["error"].is_string(), "{body}");
        }
        assert!(take(unsafe { aiusage_hub_patch_config(hub, ptr::null()) })["error"].is_string());
        let broken = [0xff_u8, 0xfe, 0];
        let out = take(unsafe { aiusage_hub_patch_config(hub, broken.as_ptr().cast()) });
        assert_eq!(out["ok"], false);
        assert_eq!(state(hub)["config"]["warnAt"], 50.0);

        let key = CString::new("m1").unwrap();
        let other = CString::new("m2").unwrap();
        unsafe {
            aiusage_hub_remember_position(hub, key.as_ptr(), 20.5, 130.0);
            aiusage_hub_remember_position(hub, other.as_ptr(), f64::NAN, 1.0);
            aiusage_hub_remember_position(hub, other.as_ptr(), 1.0, f64::INFINITY);
        }
        let config = &state(hub)["config"];
        assert_eq!(
            config["positions"],
            json!({"m1": {"right": 20.5, "top": 130.0}})
        );
        assert_eq!(config["lastMonitor"], "m1");
        unsafe { aiusage_hub_reset_position(hub, other.as_ptr()) };
        assert_eq!(state(hub)["config"]["lastMonitor"], "m2");
        unsafe { aiusage_hub_reset_position(hub, key.as_ptr()) };
        let config = &state(hub)["config"];
        assert_eq!(config["positions"], json!({}));
        assert_eq!(config["lastMonitor"], "m1");

        assert_eq!(state(hub)["config"]["pill"], false);
        unsafe { aiusage_hub_set_pill(hub, true) };
        assert_eq!(state(hub)["config"]["pill"], true);

        let (codex, nope) = (
            CString::new("codex").unwrap(),
            CString::new("nope").unwrap(),
        );
        unsafe {
            aiusage_hub_retry(hub, codex.as_ptr());
            aiusage_hub_retry(hub, nope.as_ptr());
            for cause in 0..4 {
                aiusage_hub_set_power(hub, cause, true);
                aiusage_hub_set_power(hub, cause, false);
            }
            aiusage_hub_refresh(hub);
        }

        let (en, ko) = (CString::new("en").unwrap(), CString::new("ko-KR").unwrap());
        let summary = |provider: &CString, lang: *const c_char| {
            let raw = unsafe { aiusage_hub_summary(hub, provider.as_ptr(), lang) };
            if raw.is_null() {
                return None;
            }
            let out = unsafe { CStr::from_ptr(raw) }.to_str().unwrap().to_string();
            unsafe { aiusage_string_free(raw) };
            Some(out)
        };
        let text = summary(&codex, en.as_ptr()).unwrap();
        assert!(
            text.starts_with("Codex") && text.contains("5h 2% used"),
            "{text}"
        );
        assert!(summary(&codex, ko.as_ptr()).unwrap().contains("2% 사용"));
        assert!(summary(&codex, ptr::null()).unwrap().contains("used"));
        assert_eq!(summary(&nope, en.as_ptr()), None);
        let login = take(unsafe { aiusage_hub_login(hub, codex.as_ptr()) });
        assert_eq!(login["ok"], false);
        assert!(login["error"].is_string());
        let unknown = take(unsafe { aiusage_hub_login(hub, nope.as_ptr()) });
        assert_eq!(unknown, json!({"ok": false, "error": "unknown tool"}));
        assert_eq!(
            take(unsafe { aiusage_hub_login(hub, ptr::null()) })["ok"],
            false
        );

        let mut img = vec![7_u8; DONUT_BYTES];
        assert!(unsafe { aiusage_render_donut(50.0, img.as_mut_ptr(), img.len()) });
        assert_eq!(pixel(&img, 16, 16), [0, 0, 0, 0]);
        assert_eq!(pixel(&img, 28, 16), TEMPLATE_FILL);
        assert_eq!(pixel(&img, 3, 16), TEMPLATE_TRACK);
        for none in [-1.0, f64::NAN, f64::INFINITY] {
            assert!(unsafe { aiusage_render_donut(none, img.as_mut_ptr(), img.len()) });
            assert_eq!(pixel(&img, 28, 16), TEMPLATE_TRACK);
        }
        assert!(!unsafe { aiusage_render_donut(50.0, img.as_mut_ptr(), DONUT_BYTES - 1) });
        assert!(!unsafe { aiusage_render_donut(50.0, ptr::null_mut(), DONUT_BYTES) });

        unsafe { aiusage_hub_destroy(hub) };
        probe.destroyed.store(true, Ordering::SeqCst);
        let after = probe.events.load(Ordering::SeqCst);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(probe.events.load(Ordering::SeqCst), after);
        assert_eq!(probe.late.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn badges_are_dismissed_through_the_config_patch_without_a_new_export() {
        let probe = Arc::new(Probe::default());
        let hub = create(&probe);
        let until = Instant::now() + Duration::from_secs(10);
        while probe.events.load(Ordering::SeqCst) < 5 && Instant::now() < until {
            thread::sleep(Duration::from_millis(5));
        }
        let alert = |v: &Value| {
            v["snapshots"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["provider"] == "antigravity")
                .map(|s| s["alert"].clone())
                .unwrap()
        };
        assert_eq!(alert(&state(hub)), "limit");
        let bad = patch(hub, r#"{"acknowledge": "nope"}"#);
        assert_eq!(bad["ok"], false);
        assert_eq!(alert(&state(hub)), "limit");
        let done = patch(hub, r#"{"acknowledge": "antigravity"}"#);
        assert_eq!(done["ok"], true);
        assert_eq!(alert(&done), Value::Null);
        assert_eq!(alert(&state(hub)), Value::Null);
        assert_eq!(patch(hub, r#"{"acknowledge": null}"#)["ok"], true);
        assert_eq!(state(hub)["config"]["notifications"], "off");
        unsafe { aiusage_hub_destroy(hub) };
    }

    #[test]
    fn notice_events_carry_both_languages_and_the_hidden_rule() {
        let notice = Notification {
            only_hidden: true,
            alerts: vec![aiusage_core::Alert {
                provider: ProviderId::Codex,
                group: String::new(),
                window: aiusage_core::WindowKind::SevenDay,
                kind: aiusage_core::AlertKind::Recovered,
                percent: 1.0,
            }],
        };
        let v = notice_event(&notice);
        assert_eq!(
            (v["kind"].as_str(), v["onlyHidden"].as_bool()),
            (Some("notify"), Some(true))
        );
        assert!(v["snapshot"].is_null() && v["snapshots"].is_array());
        assert_eq!(v["providers"], json!(["codex"]));
        assert_eq!(v["notice"]["en"]["title"], "AIUsageHUD");
        assert_eq!(
            v["notice"]["en"]["body"],
            "Codex 7d limit reset · ready to use"
        );
        assert_eq!(
            v["notice"]["ko"]["body"],
            "Codex 7d 한도 리셋 · 다시 사용 가능"
        );
    }

    #[test]
    fn refresh_events_reuse_the_existing_event_shape() {
        let busy = refresh_event(&[ProviderId::Codex]);
        assert_eq!(
            busy,
            json!({"kind": "refresh", "snapshot": null, "providers": ["codex"], "snapshots": []})
        );
        assert_eq!(refresh_event(&[])["providers"], json!([]));
    }

    #[test]
    fn no_callback_runs_after_destroy() {
        let probe = Arc::new(Probe::default());
        for _ in 0..20 {
            let hub = create(&probe);
            unsafe { aiusage_hub_destroy(hub) };
            probe.destroyed.store(true, Ordering::SeqCst);
            let after = probe.events.load(Ordering::SeqCst);
            thread::sleep(Duration::from_millis(10));
            assert_eq!(probe.events.load(Ordering::SeqCst), after);
            assert_eq!(probe.late.load(Ordering::SeqCst), 0);
            probe.destroyed.store(false, Ordering::SeqCst);
        }
    }

    #[test]
    fn destroy_waits_for_an_in_flight_callback_and_closes_the_gate() {
        let probe = Arc::new(Probe::default());
        let path = fixture_path();
        let userdata = Arc::as_ptr(&probe) as *mut c_void;
        let hub = unsafe { aiusage_hub_create(path.as_ptr(), Some(slow), userdata) };
        assert!(!hub.is_null());
        let until = Instant::now() + Duration::from_secs(10);
        while probe.inflight.load(Ordering::SeqCst) == 0 && Instant::now() < until {
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(probe.inflight.load(Ordering::SeqCst), 1);

        unsafe { aiusage_hub_destroy(hub) };
        assert_eq!(probe.inflight.load(Ordering::SeqCst), 0);
        probe.destroyed.store(true, Ordering::SeqCst);
        let after = probe.events.load(Ordering::SeqCst);
        assert!(after >= 1);
        thread::sleep(Duration::from_millis(250));
        assert_eq!(probe.events.load(Ordering::SeqCst), after);
        assert_eq!(probe.late.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn null_and_bad_pointers_are_ignored() {
        let key = CString::new("m1").unwrap();
        let none: *const AiusageHub = ptr::null();
        unsafe {
            aiusage_hub_destroy(ptr::null_mut());
            assert!(aiusage_hub_state_json(none).is_null());
            assert!(aiusage_hub_patch_config(none, key.as_ptr()).is_null());
            aiusage_hub_remember_position(none, key.as_ptr(), 1.0, 2.0);
            aiusage_hub_reset_position(none, key.as_ptr());
            aiusage_hub_set_pill(none, true);
            aiusage_hub_refresh(none);
            aiusage_hub_retry(none, key.as_ptr());
            assert!(aiusage_hub_summary(none, key.as_ptr(), key.as_ptr()).is_null());
            assert!(aiusage_hub_login(none, key.as_ptr()).is_null());
            aiusage_hub_set_power(none, 0, true);
            aiusage_string_free(ptr::null_mut());
            let broken = [b'/', 0xff, 0];
            assert!(aiusage_hub_create(broken.as_ptr().cast(), None, ptr::null_mut()).is_null());
        }

        let probe = Arc::new(Probe::default());
        let hub = create(&probe);
        unsafe {
            aiusage_hub_remember_position(hub, ptr::null(), 1.0, 2.0);
            aiusage_hub_reset_position(hub, ptr::null());
            aiusage_hub_retry(hub, ptr::null());
            assert!(aiusage_hub_summary(hub, ptr::null(), ptr::null()).is_null());
        }
        let config = &state(hub)["config"];
        assert_eq!(config["positions"], json!({}));
        assert_eq!(config["lastMonitor"], Value::Null);
        unsafe { aiusage_hub_destroy(hub) };

        let missing = CString::new("definitely/not/here.json").unwrap();
        let quiet = unsafe { aiusage_hub_create(missing.as_ptr(), None, ptr::null_mut()) };
        assert!(!quiet.is_null());
        assert_eq!(state(quiet)["providers"], json!([]));
        unsafe { aiusage_hub_destroy(quiet) };
    }
}
