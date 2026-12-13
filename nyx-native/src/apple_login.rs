// On-demand ephemeral WebView2 Apple Music login window for Nyx Native.
// Zero resident WebView2 overhead: the browser process is created ONLY when the user clicks
// "登入 Apple Music", automatically captures `media-user-token` (via both CookieManager for
// HttpOnly cookies and MusicKit JS), and immediately destroys the window & WebView2 process.

#![allow(dead_code)]

use std::cell::RefCell;
use std::fs;
use std::mem::size_of;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2Controller,
    ICoreWebView2_2,
};
use webview2_com::{
    take_pwstr, AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, GetCookiesCompletedHandler,
    WebMessageReceivedEventHandler,
};
use windows::core::{w, HSTRING, Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetWindowLongPtrW, KillTimer, LoadCursorW, LoadIconW, PostMessageW, PostQuitMessage,
    RegisterClassExW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, ShowWindow,
    TranslateMessage, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, IDC_ARROW, MSG, SW_SHOW, WM_CLOSE,
    WM_DESTROY, WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

const TIMER_COOKIE_POLL: usize = 101;
const DWMWA_USE_IMMERSIVE_DARK_MODE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(20);

static REGISTER_ONCE: Once = Once::new();
static LOGIN_OPEN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug)]
pub struct AppleLoginPayload {
    pub user_token: String,
    pub developer_token: String,
    pub storefront: String,
}

const LOGIN_CAPTURE_JS: &str = r#"(function () {
  if (window.top !== window.self) return;
  if (window.__NYX_AM_LOGIN_WATCH__) return;
  window.__NYX_AM_LOGIN_WATCH__ = true;

  let sent = false;
  function readCookieToken() {
    try {
      const m = document.cookie.match(/(?:^|;\s*)media-user-token=([^;]+)/);
      return m && m[1] ? decodeURIComponent(m[1]).trim() : "";
    } catch (_) {
      return "";
    }
  }

  function tryCapture() {
    if (sent) return;
    try {
      const mk = window.MusicKit && typeof window.MusicKit.getInstance === "function"
        ? window.MusicKit.getInstance()
        : null;
      const mkTok = mk && mk.isAuthorized ? String(mk.musicUserToken || "").trim() : "";
      const userToken = mkTok || readCookieToken();
      if (!userToken || userToken.length < 16) return;
      if (!window.chrome || !window.chrome.webview) return;

      sent = true;
      window.chrome.webview.postMessage(JSON.stringify({
        userToken,
        developerToken: mk ? String(mk.developerToken || "").trim() : "",
        storefront: mk ? String(mk.storefrontId || "").trim() : ""
      }));
    } catch (_) {}
  }

  document.addEventListener("musickitloaded", tryCapture);
  setInterval(tryCapture, 550);
})();"#;

struct LoginWinState {
    hwnd: HWND,
    controller: Option<ICoreWebView2Controller>,
    webview: Option<ICoreWebView2>,
    captured: Option<Result<AppleLoginPayload, String>>,
    clear_cookies: bool,
    poll_busy: bool,
}

fn webview_user_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Nyx").join("am_login_webview");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn is_login_window_open() -> bool {
    LOGIN_OPEN.load(Ordering::SeqCst)
}

/// Spawns an ephemeral WebView2 window on its own STA thread to sign into `music.apple.com`.
/// Captures `media-user-token`, destroys the WebView2 window immediately, and invokes `on_done`.
pub fn launch_login_window<F>(clear_cookies: bool, on_done: F)
where
    F: FnOnce(Result<AppleLoginPayload, String>) + Send + 'static,
{
    if LOGIN_OPEN.swap(true, Ordering::SeqCst) {
        return;
    }

    std::thread::Builder::new()
        .name("nyx-am-login".to_string())
        .spawn(move || {
            let result = run_login_window_sta(clear_cookies);
            LOGIN_OPEN.store(false, Ordering::SeqCst);
            on_done(result);
        })
        .ok();
}

unsafe extern "system" fn login_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<LoginWinState>;
    match msg {
        WM_SIZE => {
            if !ptr.is_null() {
                let st = &*ptr;
                if let Ok(g) = st.try_borrow() {
                    if let Some(ref ctrl) = g.controller {
                        let mut rc = RECT::default();
                        if GetClientRect(hwnd, &mut rc).is_ok() {
                            let _ = ctrl.SetBounds(rc);
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_COOKIE_POLL && !ptr.is_null() {
                let st_ref = Rc::from_raw(ptr);
                // Keep Rc alive for the window lifetime
                let st_clone = Rc::clone(&st_ref);
                let _ = Rc::into_raw(st_ref);
                poll_cookies_once(st_clone);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = KillTimer(Some(hwnd), TIMER_COOKIE_POLL);
            if !ptr.is_null() {
                let st = &*ptr;
                if let Ok(mut g) = st.try_borrow_mut() {
                    if let Some(ctrl) = g.controller.take() {
                        let _ = ctrl.Close();
                    }
                    g.webview = None;
                }
            }
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(Some(hwnd), TIMER_COOKIE_POLL);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn poll_cookies_once(state: Rc<RefCell<LoginWinState>>) {
    let webview_opt = {
        let Ok(mut g) = state.try_borrow_mut() else {
            return;
        };
        if g.captured.is_some() || g.poll_busy {
            return;
        }
        let Some(wv) = g.webview.clone() else {
            return;
        };
        g.poll_busy = true;
        Some(wv)
    };
    let Some(wv) = webview_opt else {
        return;
    };
    let Ok(wv2) = wv.cast::<ICoreWebView2_2>() else {
        if let Ok(mut g) = state.try_borrow_mut() {
            g.poll_busy = false;
        }
        return;
    };
    let Ok(cm) = (unsafe { wv2.CookieManager() }) else {
        if let Ok(mut g) = state.try_borrow_mut() {
            g.poll_busy = false;
        }
        return;
    };

    let st_cb = Rc::clone(&state);
    let handler = GetCookiesCompletedHandler::create(Box::new(move |hr, list_opt| {
        let mut found_tok: Option<String> = None;
        if hr.is_ok() {
            if let Some(list) = list_opt {
                let mut count = 0u32;
                if unsafe { list.Count(&mut count) }.is_ok() {
                    for i in 0..count {
                        if let Ok(cookie) = unsafe { list.GetValueAtIndex(i) } {
                            let mut name_pw = PWSTR::null();
                            let mut val_pw = PWSTR::null();
                            if unsafe { cookie.Name(&mut name_pw) }.is_ok()
                                && unsafe { cookie.Value(&mut val_pw) }.is_ok()
                            {
                                let name = take_pwstr(name_pw);
                                let val = take_pwstr(val_pw);
                                if name.eq_ignore_ascii_case("media-user-token")
                                    && val.trim().len() >= 16
                                {
                                    found_tok = Some(val.trim().to_string());
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Ok(mut g) = st_cb.try_borrow_mut() {
            g.poll_busy = false;
            if g.captured.is_none() {
                if let Some(tok) = found_tok {
                    g.captured = Some(Ok(AppleLoginPayload {
                        user_token: tok,
                        developer_token: String::new(),
                        storefront: String::new(),
                    }));
                    let hwnd = g.hwnd;
                    unsafe {
                        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
        }
        Ok(())
    }));

    let res = unsafe { cm.GetCookies(w!("https://music.apple.com"), &handler) };
    if res.is_err() {
        if let Ok(mut g) = state.try_borrow_mut() {
            g.poll_busy = false;
        }
    }
}

fn run_login_window_sta(clear_cookies: bool) -> Result<AppleLoginPayload, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = OleInitialize(None);
    }

    let res = run_login_window_inner(clear_cookies);

    unsafe {
        OleUninitialize();
        CoUninitialize();
    }
    res
}

fn run_login_window_inner(clear_cookies: bool) -> Result<AppleLoginPayload, String> {
    let hinstance = unsafe {
        GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW 失敗: {e}"))?
    };
    let class_name = w!("NyxAppleLoginWindowClass");

    REGISTER_ONCE.call_once(|| {
        let icon = unsafe { LoadIconW(Some(hinstance.into()), PCWSTR(1 as *const u16)).ok() };
        let cursor = unsafe { LoadCursorW(None, IDC_ARROW).ok() };
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(login_wnd_proc),
            hInstance: hinstance.into(),
            hIcon: icon.unwrap_or_default(),
            hIconSm: icon.unwrap_or_default(),
            hCursor: cursor.unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        unsafe {
            RegisterClassExW(&wc);
        }
    });

    // Center 1040x760 popup on primary monitor
    let mon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GetMonitorInfoW(mon, &mut mi);
    }
    let work = mi.rcWork;
    let w = 1040i32.min(work.right - work.left - 40).max(780);
    let h = 760i32.min(work.bottom - work.top - 40).max(580);
    let x = work.left + (work.right - work.left - w) / 2;
    let y = work.top + (work.bottom - work.top - h) / 2;

    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            class_name,
            w!("登入 Apple Music — Nyx（登入完成後將自動關閉）"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(hinstance.into()),
            None,
        )
        .map_err(|e| format!("建立登入視窗失敗: {e}"))?
    };

    // Dark Win11 titlebar
    unsafe {
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const std::ffi::c_void,
            size_of::<i32>() as u32,
        );
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }

    let state = Rc::new(RefCell::new(LoginWinState {
        hwnd,
        controller: None,
        webview: None,
        captured: None,
        clear_cookies,
        poll_busy: false,
    }));
    let raw_state = Rc::into_raw(Rc::clone(&state));
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_state as isize);
    }

    let user_data = HSTRING::from(webview_user_data_dir().as_os_str());
    let st_env = Rc::clone(&state);
    let env_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
        move |hr, env_opt| {
            if let Err(e) = hr {
                if let Ok(mut g) = st_env.try_borrow_mut() {
                    g.captured = Some(Err(format!(
                        "無法啟動 WebView2（請確認系統已安裝 Microsoft Edge WebView2 Runtime）: {e}"
                    )));
                    let hw = g.hwnd;
                    unsafe {
                        let _ = PostMessageW(Some(hw), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
                return Ok(());
            }
            let Some(env) = env_opt else {
                return Ok(());
            };
            let st_ctrl = Rc::clone(&st_env);
            let ctrl_handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                move |hr2, ctrl_opt| {
                    if let Err(e) = hr2 {
                        if let Ok(mut g) = st_ctrl.try_borrow_mut() {
                            g.captured = Some(Err(format!("建立 WebView2 控制器失敗: {e}")));
                            let hw = g.hwnd;
                            unsafe {
                                let _ = PostMessageW(Some(hw), WM_CLOSE, WPARAM(0), LPARAM(0));
                            }
                        }
                        return Ok(());
                    }
                    let Some(ctrl) = ctrl_opt else {
                        return Ok(());
                    };
                    let Ok(wv) = (unsafe { ctrl.CoreWebView2() }) else {
                        return Ok(());
                    };
                    let (hw, should_clear) = {
                        let mut g = st_ctrl.borrow_mut();
                        let mut rc = RECT::default();
                        unsafe {
                            let _ = GetClientRect(g.hwnd, &mut rc);
                            let _ = ctrl.SetBounds(rc);
                            let _ = ctrl.SetIsVisible(true);
                        }
                        g.controller = Some(ctrl);
                        g.webview = Some(wv.clone());
                        (g.hwnd, g.clear_cookies)
                    };

                    if should_clear {
                        if let Ok(wv2) = wv.cast::<ICoreWebView2_2>() {
                            if let Ok(cm) = unsafe { wv2.CookieManager() } {
                                let _ = unsafe { cm.DeleteAllCookies() };
                            }
                        }
                    }

                    // Listen for postMessage from injected MusicKit/cookie watcher
                    let st_msg = Rc::clone(&st_ctrl);
                    let msg_handler = WebMessageReceivedEventHandler::create(Box::new(
                        move |_wv, args_opt| {
                            let Some(args) = args_opt else {
                                return Ok(());
                            };
                            let mut pw = PWSTR::null();
                            if unsafe { args.TryGetWebMessageAsString(&mut pw) }.is_ok() {
                                let raw = take_pwstr(pw);
                                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                                    let tok = v
                                        .get("userToken")
                                        .and_then(|x| x.as_str())
                                        .unwrap_or("")
                                        .trim()
                                        .to_string();
                                    let dev = v
                                        .get("developerToken")
                                        .and_then(|x| x.as_str())
                                        .unwrap_or("")
                                        .trim()
                                        .to_string();
                                    let sf = v
                                        .get("storefront")
                                        .and_then(|x| x.as_str())
                                        .unwrap_or("")
                                        .trim()
                                        .to_string();
                                    if tok.len() >= 16 {
                                        if let Ok(mut g) = st_msg.try_borrow_mut() {
                                            if g.captured.is_none() {
                                                g.captured = Some(Ok(AppleLoginPayload {
                                                    user_token: tok,
                                                    developer_token: dev,
                                                    storefront: sf,
                                                }));
                                                let hw2 = g.hwnd;
                                                unsafe {
                                                    let _ = PostMessageW(
                                                        Some(hw2),
                                                        WM_CLOSE,
                                                        WPARAM(0),
                                                        LPARAM(0),
                                                    );
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            Ok(())
                        },
                    ));
                    let mut token = 0i64;
                    let _ = unsafe { wv.add_WebMessageReceived(&msg_handler, &mut token) };

                    let js_h = HSTRING::from(LOGIN_CAPTURE_JS);
                    let js_done =
                        AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                            |_, _| Ok(()),
                        ));
                    let _ = unsafe { wv.AddScriptToExecuteOnDocumentCreated(&js_h, &js_done) };

                    // Also poll HttpOnly cookies every 900ms via native CookieManager
                    unsafe {
                        let _ = SetTimer(Some(hw), TIMER_COOKIE_POLL, 900, None);
                    }

                    let _ = unsafe { wv.Navigate(w!("https://music.apple.com/tw/home")) };
                    Ok(())
                },
            ));
            let _ = unsafe { env.CreateCoreWebView2Controller(hwnd, &ctrl_handler) };
            Ok(())
        },
    ));

    let init_hr = unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &user_data,
            None,
            &env_handler,
        )
    };
    if let Err(e) = init_hr {
        unsafe {
            let _ = DestroyWindow(hwnd);
            let _ = Rc::from_raw(raw_state);
        }
        return Err(format!(
            "啟動 WebView2 登入環境失敗（請確認已安裝 Edge WebView2 Runtime）: {e}"
        ));
    }

    // Dedicated Win32 STA message pump until window closes
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = Rc::from_raw(raw_state);
    }

    let final_res = state
        .borrow_mut()
        .captured
        .take()
        .unwrap_or_else(|| Err("已取消 Apple Music 登入".to_string()));
    final_res
}
