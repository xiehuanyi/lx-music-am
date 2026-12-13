use lx_service::Service;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::http::{header, Response, StatusCode};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Emitter, Manager};

struct AppFlags {
    quitting: AtomicBool,
}

/// Where the main window was last left, in physical pixels (the unit both the
/// window manager and `set_position` use). Kept in the service store next to the
/// other UI state rather than in a second config file.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct SavedWindow {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    #[serde(default)]
    maximized: bool,
}

fn load_window_state(svc: &Service) -> Option<SavedWindow> {
    svc.store.get("windowState").ok().and_then(|v| serde_json::from_value(v).ok())
}

fn persist_window(svc: &Service, pos: tauri::PhysicalPosition<i32>, size: tauri::PhysicalSize<u32>, maximized: bool) {
    let saved = SavedWindow { x: pos.x, y: pos.y, width: size.width, height: size.height, maximized };
    if let Ok(v) = serde_json::to_value(saved) {
        let _ = svc.store.set("windowState", &v);
    }
}

fn save_window_state(svc: &Service, window: &tauri::Window) {
    if let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) {
        persist_window(svc, pos, size, window.is_maximized().unwrap_or(false));
    }
}

fn save_webview_state(svc: &Service, window: &tauri::WebviewWindow) {
    if let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) {
        persist_window(svc, pos, size, window.is_maximized().unwrap_or(false));
    }
}

/// The Windows quick-settings media card shows the window's AppUserModelID. The
/// Start-menu shortcut already carries `app.lxmusicam.desktop`; claiming the same
/// ID for the process and giving it a friendly name keeps the card saying
/// "洛雪音乐 AM" instead of "未知应用".
#[cfg(target_os = "windows")]
fn init_windows_identity(name: &str, aumid: &str) {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_SZ,
    };
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe {
        if let Ok(exe) = std::env::current_exe() {
            let key_path = wide(&format!("Software\\Classes\\AppUserModelId\\{aumid}"));
            let mut key: HKEY = std::ptr::null_mut();
            let created = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                key_path.as_ptr(),
                0,
                std::ptr::null(),
                0,
                KEY_WRITE,
                std::ptr::null(),
                &mut key,
                std::ptr::null_mut(),
            );
            if created == 0 {
                let values = [("DisplayName", name.to_string()), ("IconUri", exe.to_string_lossy().into_owned())];
                for (property, value) in values {
                    let property = wide(property);
                    let value = wide(&value);
                    let _ = RegSetValueExW(
                        key,
                        property.as_ptr(),
                        0,
                        REG_SZ,
                        value.as_ptr() as *const u8,
                        (value.len() * 2) as u32,
                    );
                }
                RegCloseKey(key);
            }
        }
        let id = wide(aumid);
        let _ = SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
    }
}

/// The process AppUserModelID alone does not reach the media card: Windows reads
/// the AUMID from the window's shell property store. WebView2 hosts its player in
/// child windows, so stamp the ID on the main window and every child window.
#[cfg(target_os = "windows")]
fn set_window_identity(_window: &tauri::WebviewWindow, aumid: &str) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::CoTaskMemAlloc;
    use windows::Win32::System::Variant::VT_LPWSTR;
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
    use windows::core::PWSTR;
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetTopWindow, GetWindow, GetWindowThreadProcessId, GW_CHILD, GW_HWNDNEXT,
    };

    /// `PROPVARIANT::from(&str)` yields VT_BSTR, but System.AppUserModel.ID is a
    /// VT_LPWSTR string; `SetValue` silently rejects the wrong type. Build the
    /// LPWSTR variant on the COM heap so `PropVariantClear` frees it.
    unsafe fn aumid_variant(value: &str) -> Option<PROPVARIANT> {
        let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let mem = CoTaskMemAlloc(wide.len() * 2) as *mut u16;
        if mem.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), mem, wide.len());
        Some(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_LPWSTR,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 { pwszVal: PWSTR(mem) },
                }),
            },
        })
    }

    unsafe fn stamp(hwnd: HWND, aumid: &str, depth: u8) {
        if hwnd.0.is_null() || depth > 4 {
            return;
        }
        if let Ok(store) = SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd) {
            if let Some(value) = aumid_variant(aumid) {
                let _ = store.SetValue(&PKEY_AppUserModel_ID, &value);
                let _ = store.Commit();
            }
        }
        let mut child = GetWindow(hwnd, GW_CHILD).unwrap_or_default();
        while !child.0.is_null() {
            stamp(child, aumid, depth + 1);
            child = match GetWindow(child, GW_HWNDNEXT) {
                Ok(next) => next,
                Err(_) => break,
            };
        }
    }

    /// `window.hwnd()` can return Tao's hidden thread-event window, so stamp
    /// every top-level window this process owns as well as their children.
    unsafe fn stamp_process(aumid: &str) {
        let pid = std::process::id();
        let mut hwnd = match GetTopWindow(None) {
            Ok(h) => h,
            Err(_) => return,
        };
        while !hwnd.0.is_null() {
            let mut owner = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut owner));
            if owner == pid {
                stamp(hwnd, aumid, 0);
            }
            hwnd = match GetWindow(hwnd, GW_HWNDNEXT) {
                Ok(next) if !next.0.is_null() => next,
                _ => break,
            };
        }
    }

    unsafe { stamp_process(aumid) };
    // WebView2 may create further child windows after setup; stamp again a few
    // times so late-created windows still carry the identity.
    let aumid = aumid.to_string();
    std::thread::spawn(move || {
        for delay in [400u64, 1500, 4000] {
            std::thread::sleep(std::time::Duration::from_millis(delay));
            unsafe { stamp_process(&aumid) };
        }
    });
}

/// Restores a saved window, but only where it would still be reachable: a
/// monitor may have been unplugged since, or the resolution may have changed.
fn restore_window(window: &tauri::WebviewWindow, saved: SavedWindow) {
    let monitors = window.available_monitors().unwrap_or_default();
    let (mut width, mut height) = (saved.width.max(900), saved.height.max(600));
    let (mut x, mut y) = (saved.x, saved.y);
    let reachable = monitors.iter().any(|m| {
        let p = m.position();
        let s = m.size();
        x + width as i32 > p.x + 80
            && x < p.x + s.width as i32 - 80
            && y + height as i32 > p.y
            && y < p.y + s.height as i32 - 40
    });
    if !reachable {
        if let Some(m) = monitors.first() {
            let p = m.position();
            let s = m.size();
            width = width.min(s.width).max(900);
            height = height.min(s.height).max(600);
            x = p.x + (s.width as i32 - width as i32) / 2;
            y = p.y + (s.height as i32 - height as i32) / 2;
        }
    }
    let _ = window.set_size(tauri::PhysicalSize::new(width, height));
    let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
    if saved.maximized {
        let _ = window.maximize();
    }
}

fn show_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Closing only hides the window: music keeps playing, the app stays in the
/// Dock (clicking it brings the window back) and in the menu bar / tray.
fn hide_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
}

/// Single entry point for the UI; see `lx_service::Service::call` for commands.
#[tauri::command]
async fn call(cmd: String, args: Option<Value>, svc: tauri::State<'_, Arc<Service>>) -> Result<Value, String> {
    svc.call(&cmd, args.unwrap_or(Value::Null)).await.map_err(|e| format!("{e:#}"))
}

/// Opens an http(s) link in the system browser. Tauri denies `target="_blank"`
/// navigations by default, so links like a source's homepage go through here.
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    let url = tauri::Url::parse(url.trim()).map_err(|e| format!("无效的链接：{e}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("只能打开 http(s) 链接".into());
    }
    let url = url.as_str();
    // Each opener gets the URL as a single argv entry; no shell parses it.
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(url).spawn().map(drop).map_err(|e| format!("无法打开浏览器：{e}"))
}

fn query_param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| lx_core::urlencoding::decode(v).map(|s| s.into_owned()).ok()).flatten()
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "windows")]
    init_windows_identity("洛雪音乐 AM", "app.lxmusicam.desktop");

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // lximg://localhost/?u=<cover url>[&s=<source>&px=<size>]  — covers through the Rust cache, with CORS so
        // the UI can sample colours from them.
        .register_asynchronous_uri_scheme_protocol("lxaudio", |ctx, request, responder| {
            let svc = ctx.app_handle().state::<Arc<Service>>().inner().clone();
            // lxaudio://localhost/?k=<cache key> or lxaudio://localhost/local?k=<token>; used
            // on Windows/Linux only if the loopback server could not start.
            let route = match request.uri().path() {
                "/local" => "/local",
                _ => "/audio",
            };
            let url = format!("{route}?{}", request.uri().query().unwrap_or_default());
            let range = request.headers().get(header::RANGE).and_then(|v| v.to_str().ok()).map(|s| s.to_string());
            let head = request.method() == tauri::http::Method::HEAD;
            tauri::async_runtime::spawn(async move {
                let resp = match svc.loopback(&url, range.as_deref(), head).await {
                    Some(Ok(body)) => {
                        let cl = if head { body.end.saturating_sub(body.start).saturating_add(1) } else { body.bytes.len() as u64 };
                        let mut b = Response::builder()
                            .status(StatusCode::from_u16(body.status).unwrap_or(StatusCode::OK))
                            .header(header::CONTENT_TYPE, body.mime.as_str())
                            .header(header::ACCEPT_RANGES, "bytes")
                            .header(header::CONTENT_LENGTH, cl);
                        if body.status == 206 {
                            b = b.header(header::CONTENT_RANGE, format!("bytes {}-{}/{}", body.start, body.end, body.total));
                        }
                        b.body(body.bytes)
                    }
                    _ => Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new()),
                };
                responder.respond(resp.unwrap_or_else(|_| Response::builder().status(StatusCode::INTERNAL_SERVER_ERROR).body(Vec::new()).expect("resp")));
            });
        })
        .register_asynchronous_uri_scheme_protocol("lximg", |ctx, request, responder| {
            let svc = ctx.app_handle().state::<Arc<Service>>().inner().clone();
            let q = request.uri().query().unwrap_or_default().to_string();
            let url = query_param(&q, "u").unwrap_or_default();
            let source = query_param(&q, "s");
            let px = query_param(&q, "px").and_then(|p| p.parse::<u32>().ok());
            tauri::async_runtime::spawn(async move {
                let resp = match svc.image_sized(&url, source.as_deref(), px).await {
                    Ok((bytes, ct)) => Response::builder()
                        .header(header::CONTENT_TYPE, ct)
                        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                        .header(header::CACHE_CONTROL, "max-age=604800")
                        .body(bytes),
                    Err(e) => Response::builder()
                        .status(StatusCode::BAD_GATEWAY)
                        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                        .body(e.to_string().into_bytes()),
                };
                responder.respond(resp.expect("response"));
            });
        })
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            let svc = Arc::new(Service::new(dir)?);
            if let Err(e) = svc.start_audio_loopback() {
                eprintln!("audio loopback: {e:#}");
            }
            app.manage(svc.clone());
            app.manage(AppFlags { quitting: AtomicBool::new(false) });
            if let Some(window) = app.get_webview_window("main") {
                #[cfg(target_os = "windows")]
                set_window_identity(&window, "app.lxmusicam.desktop");
                if let Some(saved) = load_window_state(&svc) {
                    restore_window(&window, saved);
                }
            }
            tauri::async_runtime::spawn(async move { svc.restore().await });

            let show = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
            let play = MenuItem::with_id(app, "play", "播放 / 暂停", true, None::<&str>)?;
            let next = MenuItem::with_id(app, "next", "下一首", true, None::<&str>)?;
            let prev = MenuItem::with_id(app, "prev", "上一首", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出洛雪音乐", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(app, &[&show, &sep, &play, &next, &prev, &sep, &quit])?;
            let mut tray = TrayIconBuilder::with_id("menu-bar")
                .menu(&menu)
                .tooltip("洛雪音乐 AM")
                .show_menu_on_left_click(true)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => show_main(app),
                    "play" => {
                        let _ = app.emit("tray", "play-pause");
                    }
                    "next" => {
                        let _ = app.emit("tray", "next");
                    }
                    "prev" => {
                        let _ = app.emit("tray", "prev");
                    }
                    "quit" => {
                        app.state::<AppFlags>().quitting.store(true, Ordering::Relaxed);
                        app.exit(0);
                    }
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.state::<AppFlags>().quitting.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(svc) = window.app_handle().try_state::<Arc<Service>>() {
                    save_window_state(svc.inner().as_ref(), window);
                }
                api.prevent_close();
                hide_main(&window.app_handle());
            }
        })
        .invoke_handler(tauri::generate_handler![call, open_url])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, _event| {
            // Quitting from the tray never raises CloseRequested, so persist the
            // window bounds here as well before the process goes away.
            if matches!(_event, tauri::RunEvent::Exit) {
                if let Some(w) = _app.get_webview_window("main") {
                    if let Some(svc) = _app.try_state::<Arc<Service>>() {
                        save_webview_state(svc.inner().as_ref(), &w);
                    }
                }
            }
            // Clicking the Dock icon brings the hidden window back (macOS only;
            // elsewhere the tray menu's "显示主窗口" does).
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                show_main(_app);
            }
        });
}
