#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod am_agent;
mod am_api;
mod amp_compat;
mod bplist;
mod discord_rpc;
mod native_engine;

use discord_rpc::{DiscordActivityPayload, DiscordRpcState};
use native_engine::{EngineMode, EngineModeState, EngineStatusInfo};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    window::Color,
    AppHandle, Emitter, Listener, LogicalSize, Manager, PhysicalPosition, PhysicalSize, State,
    Theme, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_updater::UpdaterExt;

const ENGINE_BRIDGE_JS: &str = include_str!("../../ui/engine-bridge.js");
const ICON_LIGHT_RGBA: &[u8] = include_bytes!("../icons/icon-light.rgba");
#[cfg(target_os = "windows")]
const ICON_LIGHT_PNG: &[u8] = include_bytes!("../icons/icon-light.png");

#[cfg(target_os = "windows")]
mod win_icon {
    use super::ICON_LIGHT_PNG;
    use std::ffi::c_void;
    use std::sync::Mutex;

    static ACTIVE_ICONS: Mutex<(usize, usize)> = Mutex::new((0, 0));

    #[link(name = "user32")]
    extern "system" {
        fn CreateIconFromResourceEx(
            presbits: *const u8,
            dw_res_size: u32,
            f_icon: i32,
            dw_ver: u32,
            cx_desired: i32,
            cy_desired: i32,
            flags: u32,
        ) -> *mut c_void;
        fn SendMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn SetClassLongPtrW(hwnd: *mut c_void, n_index: i32, dw_new_long: isize) -> usize;
        fn DestroyIcon(hicon: *mut c_void) -> i32;
    }

    pub fn apply_light_icon(hwnd: *mut c_void) {
        let png = ICON_LIGHT_PNG;
        unsafe {
            let h_big = CreateIconFromResourceEx(
                png.as_ptr(),
                png.len() as u32,
                1,
                0x00030000,
                64,
                64,
                0,
            );
            let h_small = CreateIconFromResourceEx(
                png.as_ptr(),
                png.len() as u32,
                1,
                0x00030000,
                32,
                32,
                0,
            );
            if !h_big.is_null() {
                SendMessageW(hwnd, 0x0080, 1, h_big as isize); // WM_SETICON, ICON_BIG
                SetClassLongPtrW(hwnd, -14, h_big as isize); // GCLP_HICON
            }
            if !h_small.is_null() {
                SendMessageW(hwnd, 0x0080, 0, h_small as isize); // WM_SETICON, ICON_SMALL
                SetClassLongPtrW(hwnd, -34, h_small as isize); // GCLP_HICONSM
            }
            if let Ok(mut prev) = ACTIVE_ICONS.lock() {
                let (old_big, old_small) = *prev;
                *prev = (h_big as usize, h_small as usize);
                if old_big != 0 {
                    DestroyIcon(old_big as *mut c_void);
                }
                if old_small != 0 {
                    DestroyIcon(old_small as *mut c_void);
                }
            }
        }
    }
}

#[derive(Default, Clone, Copy, Serialize, Deserialize)]
struct SavedWindowBounds {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    maximized: bool,
}

struct WindowBoundsState(Mutex<Option<SavedWindowBounds>>);

struct CloseToTrayState(AtomicBool);

#[derive(Default, Clone, Copy)]
struct MiniState {
    enabled: bool,
    capsule_shape: bool,
    base_w: f64,
    base_h: f64,
    last_w: f64,
    last_h: f64,
    adjusting: bool,
}

struct MiniModeState(Mutex<MiniState>);

fn window_state_path(app: &AppHandle) -> Option<PathBuf> {
    let dir = app.path().app_data_dir().ok()?;
    let _ = fs::create_dir_all(&dir);
    Some(dir.join("window-state.json"))
}

fn load_window_bounds(app: &AppHandle) -> Option<SavedWindowBounds> {
    let path = window_state_path(app)?;
    let raw = fs::read_to_string(path).ok()?;
    let parsed: SavedWindowBounds = serde_json::from_str(&raw).ok()?;
    if parsed.width < 940 || parsed.width > 5120 || parsed.height < 640 || parsed.height > 2880 {
        return None;
    }
    Some(parsed)
}

fn save_window_bounds_to_disk(app: &AppHandle, bounds: SavedWindowBounds) {
    if bounds.width < 940 || bounds.height < 640 {
        return;
    }
    if let Some(path) = window_state_path(app) {
        if let Ok(json) = serde_json::to_string_pretty(&bounds) {
            let _ = fs::write(path, json);
        }
    }
}

fn persist_current_window_bounds(app: &AppHandle) {
    let is_mini = app
        .state::<MiniModeState>()
        .0
        .lock()
        .map(|s| s.enabled)
        .unwrap_or(false);
    let mut to_save = app
        .state::<WindowBoundsState>()
        .0
        .lock()
        .ok()
        .and_then(|g| *g);

    if !is_mini {
        if let Some(win) = app.get_webview_window("main") {
            let is_max = win.is_maximized().unwrap_or(false);
            if is_max {
                if let Some(ref mut b) = to_save {
                    b.maximized = true;
                } else {
                    to_save = Some(SavedWindowBounds {
                        x: 100,
                        y: 100,
                        width: 1280,
                        height: 820,
                        maximized: true,
                    });
                }
            } else if let (Ok(pos), Ok(size)) = (win.outer_position(), win.inner_size()) {
                if size.width >= 940 && size.height >= 640 {
                    let b = SavedWindowBounds {
                        x: pos.x,
                        y: pos.y,
                        width: size.width,
                        height: size.height,
                        maximized: false,
                    };
                    if let Ok(mut g) = app.state::<WindowBoundsState>().0.lock() {
                        *g = Some(b);
                    }
                    to_save = Some(b);
                }
            }
        }
    }

    if let Some(bounds) = to_save {
        save_window_bounds_to_disk(app, bounds);
    }
}

fn position_is_on_screen(win: &tauri::WebviewWindow, x: i32, y: i32, w: u32, h: u32) -> bool {
    let Ok(monitors) = win.available_monitors() else {
        return false;
    };
    let cx = x + (w as i32) / 2;
    let cy = y + (h as i32) / 2;
    monitors.into_iter().any(|m| {
        let pos = m.position();
        let size = m.size();
        cx >= pos.x
            && cx <= pos.x + size.width as i32
            && cy >= pos.y
            && cy <= pos.y + size.height as i32
    })
}

fn show_and_focus_main(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn build_tray_menu(
    app: &AppHandle,
    show_label: &str,
    play_label: &str,
    prev_label: &str,
    next_label: &str,
    quit_label: &str,
) -> tauri::Result<Menu<tauri::Wry>> {
    let item_show = MenuItem::with_id(app, "tray_show", show_label, true, None::<&str>)?;
    let item_play = MenuItem::with_id(app, "tray_play_pause", play_label, true, None::<&str>)?;
    let item_prev = MenuItem::with_id(app, "tray_prev", prev_label, true, None::<&str>)?;
    let item_next = MenuItem::with_id(app, "tray_next", next_label, true, None::<&str>)?;
    let item_sep = PredefinedMenuItem::separator(app)?;
    let item_quit = MenuItem::with_id(app, "tray_quit", quit_label, true, None::<&str>)?;
    Menu::with_items(
        app,
        &[&item_show, &item_play, &item_prev, &item_next, &item_sep, &item_quit],
    )
}

fn opaque_bg_color(is_light: bool) -> Color {
    if is_light {
        Color(242, 244, 250, 255)
    } else {
        Color(13, 14, 19, 255)
    }
}

#[tauri::command]
fn set_app_theme(app: AppHandle, theme: String) -> Result<(), String> {
    let is_light = theme == "light";
    let native_theme = if is_light { Theme::Light } else { Theme::Dark };

    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_theme(Some(native_theme));
        let _ = win.set_background_color(Some(opaque_bg_color(is_light)));
    }
    if let Some(engine) = app.get_webview_window("engine") {
        let _ = engine.set_theme(Some(native_theme));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
mod win_acrylic {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const u8) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *mut c_void;
    }

    #[repr(C)]
    struct AccentPolicy {
        accent_state: u32,
        accent_flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }

    #[repr(C)]
    struct WindowCompositionAttribData {
        attrib: u32,
        pv_data: *mut c_void,
        cb_data: usize,
    }

    pub fn set_acrylic(hwnd: *mut c_void, active: bool, r: u8, g: u8, b: u8, a: u8) {
        type SetWcaFn =
            unsafe extern "system" fn(*mut c_void, *mut WindowCompositionAttribData) -> i32;
        unsafe {
            let user32 = LoadLibraryA(b"user32.dll\0".as_ptr());
            if user32.is_null() {
                return;
            }
            let proc = GetProcAddress(user32, b"SetWindowCompositionAttribute\0".as_ptr());
            if proc.is_null() {
                return;
            }
            let set_wca: SetWcaFn = std::mem::transmute(proc);
            let mut policy = if active {
                let alpha = if a == 0 { 1 } else { a };
                AccentPolicy {
                    accent_state: 4, // ACCENT_ENABLE_ACRYLICBLURBEHIND
                    accent_flags: 0,
                    gradient_color: (r as u32)
                        | ((g as u32) << 8)
                        | ((b as u32) << 16)
                        | ((alpha as u32) << 24),
                    animation_id: 0,
                }
            } else {
                AccentPolicy {
                    accent_state: 0, // ACCENT_DISABLED
                    accent_flags: 0,
                    gradient_color: 0,
                    animation_id: 0,
                }
            };
            let mut data = WindowCompositionAttribData {
                attrib: 0x13, // WCA_ACCENT_POLICY
                pv_data: &mut policy as *mut _ as *mut c_void,
                cb_data: std::mem::size_of::<AccentPolicy>(),
            };
            set_wca(hwnd, &mut data);
        }
    }
}

fn apply_mini_backdrop(
    win: &tauri::WebviewWindow,
    translucent_window: bool,
    gaussian_blur: bool,
    capsule_shape: bool,
    is_light: bool,
) {
    let need_transparent_surface = translucent_window || capsule_shape;
    let bg = if need_transparent_surface {
        Color(0, 0, 0, 0)
    } else {
        opaque_bg_color(is_light)
    };
    let _ = win.set_background_color(Some(bg));
    let _ = win.set_shadow(!capsule_shape);
    #[cfg(target_os = "windows")]
    {
        let win_clone = win.clone();
        let enable_acrylic = translucent_window && gaussian_blur && !capsule_shape;
        let _ = win.run_on_main_thread(move || {
            let _ = win_clone.set_background_color(Some(bg));
            if let Ok(hwnd) = win_clone.hwnd() {
                let (r, g, b, a) = if is_light {
                    (250, 252, 255, 18)
                } else {
                    (16, 18, 24, 24)
                };
                win_acrylic::set_acrylic(hwnd.0, enable_acrylic, r, g, b, a);
            }
        });
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (translucent_window, gaussian_blur, capsule_shape, is_light);
}

#[tauri::command]
fn set_mini_backdrop(
    app: AppHandle,
    mini_state: State<MiniModeState>,
    translucent_window: bool,
    gaussian_blur: bool,
    capsule_shape: bool,
    is_light: bool,
) -> Result<(), String> {
    let win = app
        .get_webview_window("main")
        .ok_or_else(|| "找不到主視窗".to_string())?;
    if let Ok(mut st) = mini_state.0.lock() {
        if st.enabled {
            let base_w = if capsule_shape { 388.0 } else { 368.0 };
            let base_h = 152.0;
            let shape_changed = st.capsule_shape != capsule_shape;
            st.capsule_shape = capsule_shape;
            st.base_w = base_w;
            st.base_h = base_h;
            if shape_changed {
                let scale = (st.last_h / base_h).clamp(0.8, 1.5);
                let tw = (base_w * scale).round();
                let th = (base_h * scale).round();
                st.last_w = tw;
                st.last_h = th;
                st.adjusting = true;
                let _ = win.set_min_size(Some(LogicalSize::new((base_w * 0.8).round(), (base_h * 0.8).round())));
                let _ = win.set_max_size(Some(LogicalSize::new((base_w * 1.5).round(), (base_h * 1.5).round())));
                let _ = win.set_size(LogicalSize::new(tw, th));
                st.adjusting = false;
            }
        }
    }
    apply_mini_backdrop(&win, translucent_window, gaussian_blur, capsule_shape, is_light);
    Ok(())
}

#[tauri::command]
fn set_mini_mode(
    app: AppHandle,
    bounds_state: State<WindowBoundsState>,
    mini_state: State<MiniModeState>,
    enabled: bool,
    always_on_top: bool,
    translucent_window: bool,
    gaussian_blur: bool,
    capsule_shape: bool,
    is_light: bool,
) -> Result<(), String> {
    let win = app
        .get_webview_window("main")
        .ok_or_else(|| "找不到主視窗".to_string())?;

    if enabled {
        let was_maximized = win.is_maximized().unwrap_or(false);
        if was_maximized {
            if let Ok(mut b) = bounds_state.0.lock() {
                if let Some(ref mut prev) = *b {
                    prev.maximized = true;
                } else {
                    *b = Some(SavedWindowBounds {
                        x: 100,
                        y: 100,
                        width: 1280,
                        height: 820,
                        maximized: true,
                    });
                }
            }
            let _ = win.unmaximize();
        } else if let (Ok(pos), Ok(size)) = (win.outer_position(), win.inner_size()) {
            if size.width > 500 && size.height > 300 {
                if let Ok(mut b) = bounds_state.0.lock() {
                    *b = Some(SavedWindowBounds {
                        x: pos.x,
                        y: pos.y,
                        width: size.width,
                        height: size.height,
                        maximized: false,
                    });
                }
            }
        }
        let base_w = if capsule_shape { 388.0 } else { 368.0 };
        let base_h = 152.0;
        if let Ok(mut st) = mini_state.0.lock() {
            st.enabled = true;
            st.capsule_shape = capsule_shape;
            st.base_w = base_w;
            st.base_h = base_h;
            st.last_w = base_w;
            st.last_h = base_h;
            st.adjusting = true;
        }
        let _ = win.set_min_size(Some(LogicalSize::new((base_w * 0.8).round(), (base_h * 0.8).round())));
        let _ = win.set_max_size(Some(LogicalSize::new((base_w * 1.5).round(), (base_h * 1.5).round())));
        let _ = win.set_size(LogicalSize::new(base_w, base_h));
        let _ = win.set_always_on_top(always_on_top);
        if let Ok(mut st) = mini_state.0.lock() {
            st.adjusting = false;
        }
        apply_mini_backdrop(&win, translucent_window, gaussian_blur, capsule_shape, is_light);
    } else {
        if let Ok(mut st) = mini_state.0.lock() {
            st.enabled = false;
            st.capsule_shape = false;
            st.adjusting = false;
        }
        apply_mini_backdrop(&win, false, false, false, is_light);
        let _ = win.set_always_on_top(false);
        let _ = win.set_max_size(None::<LogicalSize<f64>>);
        let _ = win.set_min_size(Some(LogicalSize::new(940.0, 640.0)));
        let prev = bounds_state.0.lock().ok().and_then(|g| *g);
        if let Some(prev) = prev {
            let _ = win.set_size(PhysicalSize::new(prev.width, prev.height));
            if position_is_on_screen(&win, prev.x, prev.y, prev.width, prev.height) {
                let _ = win.set_position(PhysicalPosition::new(prev.x, prev.y));
            }
            if prev.maximized {
                let _ = win.maximize();
            }
        } else {
            let _ = win.set_size(LogicalSize::new(1280.0, 820.0));
        }
    }
    Ok(())
}

#[tauri::command]
fn set_close_to_tray(tray_state: State<CloseToTrayState>, enabled: bool) -> Result<(), String> {
    tray_state.0.store(enabled, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
fn set_tray_labels(
    app: AppHandle,
    show: String,
    play: String,
    prev: String,
    next: String,
    quit: String,
) -> Result<(), String> {
    if let Some(tray) = app.tray_by_id("nyx-tray") {
        let menu = build_tray_menu(&app, &show, &play, &prev, &next, &quit)
            .map_err(|e| e.to_string())?;
        tray.set_menu(Some(menu)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

const WEBVIEW_BROWSER_ARGS: &str = "--enable-gpu-rasterization --ignore-gpu-blocklist";

fn spawn_web_engine_window(app: &AppHandle) -> Result<(), String> {
    if app.get_webview_window("engine").is_some() {
        return Ok(());
    }
    let engine_url: tauri::Url = "https://music.apple.com"
        .parse()
        .map_err(|e| format!("無效網址: {e}"))?;
    let engine_win = WebviewWindowBuilder::new(app, "engine", WebviewUrl::External(engine_url))
        .title("Nyx · Apple Music 帳號登入")
        .inner_size(1024.0, 720.0)
        .visible(false)
        .skip_taskbar(true)
        .theme(Some(Theme::Dark))
        .additional_browser_args(WEBVIEW_BROWSER_ARGS)
        .center()
        .initialization_script(ENGINE_BRIDGE_JS)
        .build()
        .map_err(|e| e.to_string())?;

    let engine_ref = engine_win.clone();
    engine_win.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = engine_ref.hide();
        }
    });
    Ok(())
}

fn open_temp_login_window(app: &AppHandle) -> Result<(), String> {
    if let Some(existing) = app.get_webview_window("login") {
        let _ = existing.show();
        let _ = existing.set_focus();
        return Ok(());
    }
    let login_url: tauri::Url = "https://music.apple.com"
        .parse()
        .map_err(|e| format!("無效網址: {e}"))?;
    let login_win = WebviewWindowBuilder::new(app, "login", WebviewUrl::External(login_url))
        .title("Nyx · 登入 Apple Music（登入完成後將自動關閉視窗）")
        .inner_size(1024.0, 740.0)
        .visible(true)
        .theme(Some(Theme::Dark))
        .background_color(opaque_bg_color(false))
        .additional_browser_args(WEBVIEW_BROWSER_ARGS)
        .center()
        .initialization_script(native_engine::LOGIN_CAPTURE_JS)
        .build()
        .map_err(|e| e.to_string())?;
    let _ = login_win.set_focus();
    Ok(())
}

#[tauri::command]
fn get_engine_status(app: AppHandle) -> EngineStatusInfo {
    native_engine::get_engine_status(&app)
}

#[tauri::command]
async fn set_engine_mode(app: AppHandle, mode: String) -> Result<EngineStatusInfo, String> {
    let target = match mode.trim().to_ascii_lowercase().as_str() {
        "web" => EngineMode::Web,
        _ => EngineMode::Native,
    };
    let current = app.state::<EngineModeState>().get();
    app.state::<EngineModeState>().set(target);
    native_engine::save_engine_mode(&app, target);

    if target == EngineMode::Native {
        if let Some(engine) = app.get_webview_window("engine") {
            let _ = engine.eval("window.__AM_ENGINE_BRIDGE__ && window.__AM_ENGINE_BRIDGE__.pause();");
            let _ = engine.destroy();
        }
        let app_bg = app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = am_api::ensure_dev_token(false).await;
            native_engine::emit_native_state(&app_bg);
        });
        native_engine::emit_native_state(&app);
    } else if current != EngineMode::Web || app.get_webview_window("engine").is_none() {
        let _ = tokio::task::spawn_blocking(am_agent::disconnect).await;
        if let Some(login) = app.get_webview_window("login") {
            let _ = login.destroy();
        }
        spawn_web_engine_window(&app)?;
    }

    Ok(native_engine::get_engine_status(&app))
}

#[tauri::command]
async fn save_native_user_token(app: AppHandle, raw_token: String) -> Result<EngineStatusInfo, String> {
    am_api::set_and_verify_credentials(&raw_token, None, None, None, None).await?;
    if app.state::<EngineModeState>().get() == EngineMode::Native {
        native_engine::emit_native_state(&app);
    }
    Ok(native_engine::get_engine_status(&app))
}

#[tauri::command]
async fn test_native_agent(app: AppHandle) -> Result<EngineStatusInfo, String> {
    tokio::task::spawn_blocking(am_agent::connect)
        .await
        .map_err(|e| e.to_string())??;
    if app.state::<EngineModeState>().get() == EngineMode::Native {
        native_engine::emit_native_state(&app);
    }
    Ok(native_engine::get_engine_status(&app))
}

#[tauri::command]
async fn reload_engine(app: AppHandle) -> Result<(), String> {
    if app.state::<EngineModeState>().get() == EngineMode::Native {
        let _ = tokio::task::spawn_blocking(|| {
            am_agent::disconnect();
            let _ = am_agent::connect();
        })
        .await;
        let _ = am_api::ensure_dev_token(true).await;
        native_engine::emit_native_state(&app);
        return Ok(());
    }
    let engine = app
        .get_webview_window("engine")
        .ok_or_else(|| "找不到引擎視窗".to_string())?;
    engine.eval("window.location.reload();").map_err(|e| e.to_string())
}

#[tauri::command]
fn set_always_on_top(app: AppHandle, always_on_top: bool) -> Result<(), String> {
    let win = app
        .get_webview_window("main")
        .ok_or_else(|| "找不到主視窗".to_string())?;
    win.set_always_on_top(always_on_top).map_err(|e| e.to_string())
}

#[tauri::command]
fn engine_rpc(app: AppHandle, id: String, method: String, params: Value) -> Result<(), String> {
    if app.state::<EngineModeState>().get() == EngineMode::Native {
        native_engine::dispatch_native_rpc(app, id, method, params);
        return Ok(());
    }
    let engine = app
        .get_webview_window("engine")
        .ok_or_else(|| "引擎視窗尚未就緒".to_string())?;

    let payload = serde_json::json!({
        "id": id,
        "method": method,
        "params": params,
    });
    let serialized = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    let script = format!(
        "window.__AM_ENGINE_BRIDGE__ && window.__AM_ENGINE_BRIDGE__.handleRpc({});",
        serialized
    );
    engine.eval(&script).map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_engine_visible(app: AppHandle, visible: bool) -> Result<(), String> {
    if app.state::<EngineModeState>().get() == EngineMode::Native {
        if visible {
            return open_temp_login_window(&app);
        } else {
            if let Some(login) = app.get_webview_window("login") {
                let _ = login.destroy();
            }
            return Ok(());
        }
    }
    let engine = app
        .get_webview_window("engine")
        .ok_or_else(|| "找不到引擎視窗".to_string())?;
    if visible {
        engine.show().map_err(|e| e.to_string())?;
        engine.set_focus().map_err(|e| e.to_string())?;
    } else {
        engine.hide().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn open_official_lossless(app: AppHandle) -> Result<(), String> {
    if app.state::<EngineModeState>().get() == EngineMode::Native {
        am_agent::disconnect();
    } else if let Some(engine) = app.get_webview_window("engine") {
        let _ = engine.eval("window.__AM_ENGINE_BRIDGE__ && window.__AM_ENGINE_BRIDGE__.pause();");
    }
    Command::new("explorer.exe")
        .arg("shell:AppsFolder\\AppleInc.AppleMusicWin_nzyj5cx40ttqa!App")
        .spawn()
        .map_err(|e| format!("無法開啟官方 Apple Music: {}", e))?;
    Ok(())
}

#[tauri::command]
fn update_discord_rpc(
    rpc_state: State<DiscordRpcState>,
    enabled: bool,
    client_id: String,
    playing: bool,
    title: String,
    artist: String,
    album: String,
    artwork_url: String,
    position_sec: f64,
    duration_sec: f64,
) -> Result<(), String> {
    rpc_state.update(DiscordActivityPayload {
        enabled,
        client_id,
        playing,
        title,
        artist,
        album,
        artwork_url,
        position_sec,
        duration_sec,
    });
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateInfo {
    version: String,
    current_version: String,
    body: String,
    date: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateProgressPayload {
    stage: String,
    downloaded: u64,
    total: Option<u64>,
}

#[tauri::command]
fn get_app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
async fn check_for_update(app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let update = updater.check().await.map_err(|e| e.to_string())?;
    Ok(update.map(|u| UpdateInfo {
        version: u.version.clone(),
        current_version: u.current_version.clone(),
        body: u.body.clone().unwrap_or_default(),
        date: u.date.map(|d| d.to_string()).unwrap_or_default(),
    }))
}

#[tauri::command]
#[allow(unreachable_code)]
async fn install_update(app: AppHandle) -> Result<(), String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let update = updater
        .check()
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "No update available".to_string())?;

    let mut downloaded: u64 = 0;
    let mut last_emitted: u64 = 0;
    let app_dl = app.clone();
    let app_done = app.clone();

    update
        .download_and_install(
            move |chunk_length, content_length| {
                downloaded = downloaded.saturating_add(chunk_length as u64);
                let enough_delta = downloaded.saturating_sub(last_emitted) >= 65536;
                let reached_end = content_length.map_or(false, |t| downloaded >= t);
                if last_emitted == 0 || enough_delta || reached_end {
                    last_emitted = downloaded;
                    let _ = app_dl.emit(
                        "nyx-update-progress",
                        UpdateProgressPayload {
                            stage: "downloading".to_string(),
                            downloaded,
                            total: content_length,
                        },
                    );
                }
            },
            move || {
                let _ = app_done.emit(
                    "nyx-update-progress",
                    UpdateProgressPayload {
                        stage: "installing".to_string(),
                        downloaded: 0,
                        total: None,
                    },
                );
            },
        )
        .await
        .map_err(|e| e.to_string())?;

    app.state::<DiscordRpcState>().shutdown();
    app.restart();
    Ok(())
}

#[derive(Serialize, Clone)]
struct AudioDeviceInfo {
    id: String,
    name: String,
    kind: String,
    #[serde(rename = "isDefault")]
    is_default: bool,
}

#[cfg(target_os = "windows")]
mod win_audio {
    use super::AudioDeviceInfo;
    use std::collections::HashSet;
    use std::ffi::c_void;

    const HKEY_LOCAL_MACHINE: isize = 0x8000_0002u32 as isize;
    const RRF_RT_REG_SZ: u32 = 0x0000_0002;
    const DRV_QUERYFUNCTIONINSTANCEID: u32 = 0x0811;
    const DRV_QUERYFUNCTIONINSTANCEIDSIZE: u32 = 0x0812;
    const CLSCTX_INPROC_SERVER: u32 = 0x1;
    const COINIT_APARTMENTTHREADED: u32 = 0x2;

    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const CLSID_POLICY_CONFIG_CLIENT: Guid = Guid {
        data1: 0x870a_f99c,
        data2: 0x171d,
        data3: 0x4f9e,
        data4: [0xaf, 0x0d, 0xe6, 0x3d, 0xf4, 0x0c, 0x2b, 0xc9],
    };

    const IID_POLICY_CONFIG: Guid = Guid {
        data1: 0xf867_9f50,
        data2: 0x850a,
        data3: 0x41cf,
        data4: [0x9c, 0x72, 0x43, 0x0f, 0x29, 0x02, 0x90, 0xc8],
    };

    #[link(name = "winmm")]
    extern "system" {
        fn waveOutGetNumDevs() -> u32;
        fn waveOutMessage(hwo: *mut c_void, u_msg: u32, dw1: usize, dw2: usize) -> u32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            hkey: isize,
            lp_sub_key: *const u16,
            lp_value: *const u16,
            dw_flags: u32,
            pdw_type: *mut u32,
            pv_data: *mut c_void,
            pcb_data: *mut u32,
        ) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
        fn CoUninitialize();
        fn CoCreateInstance(
            rclsid: *const Guid,
            p_unk_outer: *mut c_void,
            dw_cls_context: u32,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_reg_sz(sub_key: &str, value_name: &str) -> Option<String> {
        let sub_w = to_wide(sub_key);
        let val_w = to_wide(value_name);
        let mut bytes: u32 = 0;
        let rc = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                sub_w.as_ptr(),
                val_w.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut bytes,
            )
        };
        if rc != 0 || bytes < 2 || bytes > 4096 {
            return None;
        }
        let mut buf = vec![0u16; (bytes as usize + 1) / 2];
        let rc2 = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                sub_w.as_ptr(),
                val_w.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut c_void,
                &mut bytes,
            )
        };
        if rc2 != 0 {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let text = String::from_utf16_lossy(&buf[..end]).trim().to_string();
        if text.is_empty() { None } else { Some(text) }
    }

    fn query_endpoint_id(idx: usize) -> Option<String> {
        let mut size_bytes: u32 = 0;
        let rc1 = unsafe {
            waveOutMessage(
                idx as *mut c_void,
                DRV_QUERYFUNCTIONINSTANCEIDSIZE,
                (&mut size_bytes as *mut u32) as usize,
                0,
            )
        };
        if rc1 != 0 || size_bytes < 4 || size_bytes > 2048 {
            return None;
        }
        let mut buf = vec![0u16; (size_bytes as usize + 1) / 2 + 1];
        let rc2 = unsafe {
            waveOutMessage(
                idx as *mut c_void,
                DRV_QUERYFUNCTIONINSTANCEID,
                buf.as_mut_ptr() as usize,
                size_bytes as usize,
            )
        };
        if rc2 != 0 {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let id = String::from_utf16_lossy(&buf[..end]).trim().to_string();
        if id.is_empty() { None } else { Some(id) }
    }

    fn build_device_info(endpoint_id: String, is_default: bool) -> AudioDeviceInfo {
        let guid = endpoint_id
            .rsplit('.')
            .next()
            .filter(|g| g.starts_with('{') && g.ends_with('}'));

        let name = if let Some(g) = guid {
            let props_key = format!(
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render\{}\Properties",
                g
            );
            let p2 = read_reg_sz(&props_key, "{a45c254e-df1c-4efd-8020-67d146a850e0},2");
            let p6 = read_reg_sz(&props_key, "{b3f8fa53-0004-438e-9003-51a46e139bfc},6");
            let p14 = read_reg_sz(&props_key, "{a45c254e-df1c-4efd-8020-67d146a850e0},14");
            match (p2, p6, p14) {
                (Some(role), Some(dev), _) => {
                    if dev.to_lowercase().contains(&role.to_lowercase()) {
                        dev
                    } else {
                        format!("{} · {}", role, dev)
                    }
                }
                (_, Some(dev), _) => dev,
                (_, _, Some(full)) => full,
                (Some(role), None, None) => role,
                _ => String::new(),
            }
        } else {
            String::new()
        };

        let lower = name.to_lowercase();
        let kind = if lower.contains("headphone")
            || lower.contains("headset")
            || lower.contains("airpod")
            || lower.contains("earpod")
            || lower.contains("buds")
            || lower.contains("耳機")
            || lower.contains("耳机")
            || lower.contains("頭戴")
            || lower.contains("ヘッドホン")
        {
            "headphones"
        } else if lower.contains("hdmi")
            || lower.contains("display")
            || lower.contains("monitor")
            || lower.contains("nvidia")
            || lower.contains("amd high definition")
            || lower.contains("螢幕")
            || lower.contains("显示器")
        {
            "display"
        } else {
            "speaker"
        };

        AudioDeviceInfo {
            id: endpoint_id,
            name,
            kind: kind.to_string(),
            is_default,
        }
    }

    pub fn list_output_devices() -> Vec<AudioDeviceInfo> {
        let count = unsafe { waveOutGetNumDevs() } as usize;
        let mut seen = HashSet::new();
        let mut list = Vec::with_capacity(count);
        for idx in 0..count {
            if let Some(ep_id) = query_endpoint_id(idx) {
                if seen.insert(ep_id.clone()) {
                    list.push(build_device_info(ep_id, idx == 0));
                }
            }
        }
        list
    }

    pub fn get_default_output_device() -> AudioDeviceInfo {
        if let Some(ep_id) = query_endpoint_id(0) {
            return build_device_info(ep_id, true);
        }
        AudioDeviceInfo {
            id: String::new(),
            name: String::new(),
            kind: "speaker".to_string(),
            is_default: true,
        }
    }

    pub fn set_default_output_device(device_id: &str) -> Result<(), String> {
        if device_id.trim().is_empty() {
            return Err("Empty audio device ID".to_string());
        }
        let wide_id = to_wide(device_id.trim());
        unsafe {
            let hr_init = CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED);
            let need_uninit = hr_init == 0 || hr_init == 1; // S_OK or S_FALSE

            let mut obj: *mut c_void = std::ptr::null_mut();
            let hr_create = CoCreateInstance(
                &CLSID_POLICY_CONFIG_CLIENT,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_POLICY_CONFIG,
                &mut obj,
            );
            if hr_create < 0 || obj.is_null() {
                if need_uninit {
                    CoUninitialize();
                }
                return Err(format!("CoCreateInstance failed: 0x{:08X}", hr_create as u32));
            }

            let vtbl = *(obj as *const *const *const c_void);
            let release_fn: extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(*vtbl.add(2));
            let set_default_fn: extern "system" fn(*mut c_void, *const u16, i32) -> i32 =
                std::mem::transmute(*vtbl.add(13));

            let mut last_hr = 0i32;
            for role in [0i32, 1i32, 2i32] {
                let hr = set_default_fn(obj, wide_id.as_ptr(), role);
                if hr < 0 {
                    last_hr = hr;
                }
            }
            release_fn(obj);
            if need_uninit {
                CoUninitialize();
            }

            if last_hr < 0 {
                Err(format!("SetDefaultEndpoint failed: 0x{:08X}", last_hr as u32))
            } else {
                Ok(())
            }
        }
    }
}

#[tauri::command]
fn get_audio_output_device() -> AudioDeviceInfo {
    #[cfg(target_os = "windows")]
    {
        win_audio::get_default_output_device()
    }
    #[cfg(not(target_os = "windows"))]
    {
        AudioDeviceInfo {
            id: String::new(),
            name: String::new(),
            kind: "speaker".to_string(),
            is_default: true,
        }
    }
}

#[tauri::command]
fn list_audio_output_devices() -> Vec<AudioDeviceInfo> {
    #[cfg(target_os = "windows")]
    {
        win_audio::list_output_devices()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

#[tauri::command]
fn set_audio_output_device(id: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win_audio::set_default_output_device(&id)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = id;
        Ok(())
    }
}

#[cfg(target_os = "windows")]
fn ensure_valid_webview2_runtime() {
    if std::env::var_os("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER").is_some() {
        return;
    }
    fn find_valid_ver_dir(base: &std::path::Path) -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = fs::read_dir(base)
            .ok()?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_dir() && p.join("msedgewebview2.exe").is_file())
            .collect();
        candidates.sort();
        candidates.pop()
    }

    let sys_base = PathBuf::from(r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application");
    if find_valid_ver_dir(&sys_base).is_some() {
        return;
    }
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let user_base = PathBuf::from(local_app_data)
            .join("Microsoft")
            .join("EdgeWebView")
            .join("Application");
        if let Some(valid_dir) = find_valid_ver_dir(&user_base) {
            std::env::set_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", &valid_dir);
        }
    }
}

fn main() {
    #[cfg(target_os = "windows")]
    {
        // Initialize DCOM security BEFORE WebView2/COM initializes so MSIX AppContainer
        // `AMPLibraryAgent.exe` can deliver reverse `IPlaybackEventDelegate` callbacks.
        let _ = am_agent::init_process_com_security();
        ensure_valid_webview2_runtime();
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(WindowBoundsState(Mutex::new(None)))
        .manage(CloseToTrayState(AtomicBool::new(true)))
        .manage(MiniModeState(Mutex::new(MiniState::default())))
        .manage(EngineModeState(RwLock::new(EngineMode::Native)))
        .manage(DiscordRpcState::spawn())
        .invoke_handler(tauri::generate_handler![
            engine_rpc,
            set_engine_visible,
            reload_engine,
            open_official_lossless,
            get_engine_status,
            set_engine_mode,
            save_native_user_token,
            test_native_agent,
            set_mini_mode,
            set_mini_backdrop,
            set_always_on_top,
            set_close_to_tray,
            set_tray_labels,
            set_app_theme,
            update_discord_rpc,
            get_app_version,
            check_for_update,
            install_update,
            get_audio_output_device,
            list_audio_output_devices,
            set_audio_output_device,
        ])
        .setup(|app| {
            if let Ok(data_dir) = app.path().app_data_dir() {
                am_api::init_storage_dir(data_dir);
            }
            let initial_mode = native_engine::load_engine_mode(app.handle());
            app.state::<EngineModeState>().set(initial_mode);

            // Push live AMPLibraryAgent playback events straight to the UI window
            let cb_app = app.handle().clone();
            am_agent::set_state_callback(Arc::new(move || {
                if cb_app.state::<EngineModeState>().get() == EngineMode::Native {
                    native_engine::emit_native_state(&cb_app);
                }
            }));

            // Listen for temporary login window token capture -> verify, save, and immediately destroy WebView
            let login_app = app.handle().clone();
            app.listen("native-login-captured", move |event| {
                let raw = event.payload().to_string();
                let app_h = login_app.clone();
                tauri::async_runtime::spawn(async move {
                    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
                        return;
                    };
                    let ut = val.get("userToken").and_then(Value::as_str).unwrap_or("");
                    let dt = val.get("developerToken").and_then(Value::as_str);
                    let sf = val.get("storefront").and_then(Value::as_str);
                    let nm = val.get("userName").and_then(Value::as_str);
                    let av = val.get("userAvatar").and_then(Value::as_str);
                    if am_api::set_and_verify_credentials(ut, dt, sf, nm, av)
                        .await
                        .is_ok()
                    {
                        if let Some(login_win) = app_h.get_webview_window("login") {
                            let _ = login_win.destroy();
                        }
                        if app_h.state::<EngineModeState>().get() == EngineMode::Native {
                            native_engine::emit_native_state(&app_h);
                        }
                        let _ = app_h.emit_to("main", "native-login-done", serde_json::json!({ "ok": true }));
                    }
                });
            });

            // Lightweight playhead sync ticker (only emits while actively playing in Native mode)
            let tick_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut interval = tokio::time::interval(std::time::Duration::from_millis(1200));
                loop {
                    interval.tick().await;
                    if tick_app.state::<EngineModeState>().get() == EngineMode::Native {
                        if am_agent::get_snapshot().playing {
                            native_engine::emit_native_state(&tick_app);
                        }
                    }
                }
            });

            // 1. Main custom UI window (loads fast local HTML/CSS/JS)
            let browser_args = WEBVIEW_BROWSER_ARGS;

            let main_win = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Nyx")
                .inner_size(1280.0, 820.0)
                .min_inner_size(940.0, 640.0)
                .decorations(false)
                .transparent(true)
                .theme(Some(Theme::Dark))
                .additional_browser_args(browser_args)
                .center()
                .build()?;

            // Restore previously saved normal window bounds if valid & visible on current display
            if let Some(saved) = load_window_bounds(app.handle()) {
                if let Ok(mut g) = app.state::<WindowBoundsState>().0.lock() {
                    *g = Some(saved);
                }
                let _ = main_win.set_size(PhysicalSize::new(saved.width, saved.height));
                if position_is_on_screen(&main_win, saved.x, saved.y, saved.width, saved.height) {
                    let _ = main_win.set_position(PhysicalPosition::new(saved.x, saved.y));
                }
                if saved.maximized {
                    let _ = main_win.maximize();
                }
            }

            let _ = main_win.set_background_color(Some(opaque_bg_color(false)));
            let _ = main_win.set_icon(tauri::image::Image::new(ICON_LIGHT_RGBA, 256, 256));
            #[cfg(target_os = "windows")]
            if let Ok(hwnd) = main_win.hwnd() {
                win_icon::apply_light_icon(hwnd.0);
            }

            // System Tray with playback controls and restore/quit actions
            let tray_menu = build_tray_menu(
                app.handle(),
                "顯示 Nyx",
                "播放 / 暫停",
                "上一首",
                "下一首",
                "完全退出",
            )?;

            let _tray = TrayIconBuilder::with_id("nyx-tray")
                .icon(tauri::image::Image::new(ICON_LIGHT_RGBA, 256, 256))
                .tooltip("Nyx")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "tray_show" => show_and_focus_main(app),
                    "tray_play_pause" => {
                        if app.state::<EngineModeState>().get() == EngineMode::Native {
                            let app_h = app.clone();
                            tauri::async_runtime::spawn(async move {
                                let _ = tokio::task::spawn_blocking(|| am_agent::control("toggle", None)).await;
                                native_engine::emit_native_state(&app_h);
                            });
                        } else if let Some(engine) = app.get_webview_window("engine") {
                            let _ = engine.eval("window.__AM_ENGINE_BRIDGE__ && window.__AM_ENGINE_BRIDGE__.handleRpc({ id: 'tray', method: 'togglePlay', params: {} });");
                        }
                    }
                    "tray_prev" => {
                        if app.state::<EngineModeState>().get() == EngineMode::Native {
                            let app_h = app.clone();
                            tauri::async_runtime::spawn(async move {
                                let _ = tokio::task::spawn_blocking(|| am_agent::control("prev", None)).await;
                                native_engine::emit_native_state(&app_h);
                            });
                        } else if let Some(engine) = app.get_webview_window("engine") {
                            let _ = engine.eval("window.__AM_ENGINE_BRIDGE__ && window.__AM_ENGINE_BRIDGE__.handleRpc({ id: 'tray', method: 'previous', params: {} });");
                        }
                    }
                    "tray_next" => {
                        if app.state::<EngineModeState>().get() == EngineMode::Native {
                            let app_h = app.clone();
                            tauri::async_runtime::spawn(async move {
                                let _ = tokio::task::spawn_blocking(|| am_agent::control("next", None)).await;
                                native_engine::emit_native_state(&app_h);
                            });
                        } else if let Some(engine) = app.get_webview_window("engine") {
                            let _ = engine.eval("window.__AM_ENGINE_BRIDGE__ && window.__AM_ENGINE_BRIDGE__.handleRpc({ id: 'tray', method: 'next', params: {} });");
                        }
                    }
                    "tray_quit" => {
                        persist_current_window_bounds(app);
                        am_agent::disconnect();
                        app.state::<DiscordRpcState>().shutdown();
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| match event {
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                    | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } => {
                        show_and_focus_main(tray.app_handle());
                    }
                    _ => {}
                })
                .build(app)?;

            let app_handle = app.handle().clone();
            let main_win_evt = main_win.clone();
            main_win.on_window_event(move |event| match event {
                WindowEvent::CloseRequested { api, .. } => {
                    persist_current_window_bounds(&app_handle);
                    let hide_to_tray = app_handle
                        .state::<CloseToTrayState>()
                        .0
                        .load(Ordering::Relaxed);
                    if hide_to_tray {
                        api.prevent_close();
                        let _ = main_win_evt.hide();
                    } else {
                        am_agent::disconnect();
                        app_handle.state::<DiscordRpcState>().shutdown();
                        app_handle.exit(0);
                    }
                }
                WindowEvent::Moved(phys_pos) => {
                    let is_mini = app_handle
                        .state::<MiniModeState>()
                        .0
                        .lock()
                        .map(|s| s.enabled)
                        .unwrap_or(false);
                    if !is_mini && !main_win_evt.is_maximized().unwrap_or(false) {
                        if let Ok(size) = main_win_evt.inner_size() {
                            if size.width >= 940 && size.height >= 640 {
                                if let Ok(mut g) = app_handle.state::<WindowBoundsState>().0.lock() {
                                    *g = Some(SavedWindowBounds {
                                        x: phys_pos.x,
                                        y: phys_pos.y,
                                        width: size.width,
                                        height: size.height,
                                        maximized: false,
                                    });
                                }
                            }
                        }
                    }
                }
                WindowEvent::Resized(phys_size) => {
                    let mini_state = app_handle.state::<MiniModeState>();
                    let Ok(mut st) = mini_state.0.lock() else {
                        return;
                    };
                    if !st.enabled {
                        drop(st);
                        if !main_win_evt.is_maximized().unwrap_or(false)
                            && phys_size.width >= 940
                            && phys_size.height >= 640
                        {
                            if let Ok(pos) = main_win_evt.outer_position() {
                                if let Ok(mut g) = app_handle.state::<WindowBoundsState>().0.lock() {
                                    *g = Some(SavedWindowBounds {
                                        x: pos.x,
                                        y: pos.y,
                                        width: phys_size.width,
                                        height: phys_size.height,
                                        maximized: false,
                                    });
                                }
                            }
                        }
                        return;
                    }
                    if st.adjusting || st.base_w <= 0.0 || st.base_h <= 0.0 {
                        return;
                    }
                    let dpi = main_win_evt.scale_factor().unwrap_or(1.0).max(0.5);
                    let lw = phys_size.width as f64 / dpi;
                    let lh = phys_size.height as f64 / dpi;
                    let dw = (lw - st.last_w).abs();
                    let dh = (lh - st.last_h).abs();
                    let raw_scale = if dw >= dh {
                        lw / st.base_w
                    } else {
                        lh / st.base_h
                    };
                    let scale = raw_scale.clamp(0.8, 1.5);
                    let tw = (st.base_w * scale).round();
                    let th = (st.base_h * scale).round();
                    let need_resize = (lw - tw).abs() > 1.5 || (lh - th).abs() > 1.5;
                    if need_resize {
                        st.adjusting = true;
                        st.last_w = tw;
                        st.last_h = th;
                        drop(st);
                        let _ = main_win_evt.set_size(LogicalSize::new(tw, th));
                        if let Ok(mut st2) = mini_state.0.lock() {
                            st2.adjusting = false;
                        }
                    } else {
                        st.last_w = lw;
                        st.last_h = lh;
                    }
                }
                _ => {}
            });

            // 2. Playback backend boot:
            // - Native mode (default): zero hidden Apple Music WebView2 / Widevine!
            // - Web mode (optional fallback): spawn hidden MusicKit WebView2 window.
            if initial_mode == EngineMode::Web {
                spawn_web_engine_window(app.handle())?;
            } else {
                let boot_app = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = am_api::ensure_dev_token(false).await;
                    native_engine::emit_native_state(&boot_app);
                });
            }

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
