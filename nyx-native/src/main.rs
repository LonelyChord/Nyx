#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code)]

mod shared;
pub(crate) use shared::{
    am_agent, am_api, amp_compat, art_cache, bplist, discord_rpc, settings, win_audio,
};

mod apple_login;
mod desktop;
mod floating;
mod gpu;
mod icons;
mod lyrics_ext;
mod moon;
mod pacing;
mod personal;
mod physics;
mod smtc;
mod spotify_api;
mod spotify_player;
mod spotify_soloist;
mod squircle;
mod state;
mod tray_popup;
mod ui;
mod updater;

use crate::discord_rpc::DiscordRpcState;
use crate::gpu::GpuEngine;
use crate::settings::WindowPlacement;
use crate::state::{ActivePlatform, AppState, DragTarget, ImmersiveTab, InputField, TextSelection};
use crate::ui::{SelectableText, UiAction, UiFrame};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, GlobalFree, ERROR_ALREADY_EXISTS, HANDLE, HGLOBAL, HWND, LPARAM,
    LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, ScreenToClient, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT,
    VK_BACK, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_F11, VK_LEFT, VK_MEDIA_NEXT_TRACK,
    VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP, VK_MENU, VK_RETURN, VK_RIGHT,
    VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    FindWindowW, GetClientRect, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, HICON, IsIconic, IsWindowVisible, IsZoomed, LoadCursorW,
    LoadIconW, MessageBoxW, MsgWaitForMultipleObjectsEx, PeekMessageW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetCursor, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, CS_DBLCLKS, CS_HREDRAW,
    ASFW_ANY, CS_VREDRAW, GWLP_USERDATA, GWL_STYLE, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT,
    HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_IBEAM, MB_ICONERROR, MB_OK,
    MINMAXINFO, MSG, MWMO_INPUTAVAILABLE, NCCALCSIZE_PARAMS, PM_REMOVE, QS_ALLINPUT, SIZE_MINIMIZED,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_MAXIMIZE, SW_RESTORE,
    SW_SHOW, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
    WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_DPICHANGED,
    WM_ENDSESSION, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCLBUTTONDBLCLK, WM_SETTINGCHANGE,
    WM_MOUSEWHEEL, WM_NCCALCSIZE, WM_NCHITTEST, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_SETCURSOR, WM_SIZE, WM_SYSKEYDOWN, WM_XBUTTONDOWN, WNDCLASSEXW, WS_CLIPCHILDREN,
    WS_EX_NOREDIRECTIONBITMAP, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_KILLFOCUS: u32 = 0x0008;
const WM_NCMOUSEMOVE: u32 = 0x00A0;
const WM_NCMOUSELEAVE: u32 = 0x02A2;
const WM_IME_STARTCOMPOSITION: u32 = 0x010D;
const WM_IME_COMPOSITION: u32 = 0x010F;

// The windows crate build does not enable Win32_UI_Input_Ime, so declare
// the four imm32 entry points directly instead of touching Cargo.toml.
// Signatures per Win32 docs: HIMC is an opaque handle, the FORM structs
// are plain C structs, all coordinates are client-area physical pixels.
#[repr(C)]
struct CompositionForm {
    dw_style: u32,
    pt_current_pos: POINT,
    rc_area: RECT,
}

#[repr(C)]
struct CandidateForm {
    dw_index: u32,
    dw_style: u32,
    pt_current_pos: POINT,
    rc_area: RECT,
}

#[link(name = "imm32")]
extern "system" {
    fn ImmGetContext(hwnd: HWND) -> *mut core::ffi::c_void;
    fn ImmReleaseContext(hwnd: HWND, himc: *mut core::ffi::c_void) -> i32;
    fn ImmSetCompositionWindow(himc: *mut core::ffi::c_void, form: *const CompositionForm) -> i32;
    fn ImmSetCandidateWindow(himc: *mut core::ffi::c_void, form: *const CandidateForm) -> i32;
    fn ImmGetVirtualKey(hwnd: HWND) -> u32;
    fn ImmAssociateContextEx(hwnd: HWND, himc: *mut core::ffi::c_void, flags: u32) -> i32;
}

const IACE_DEFAULT: u32 = 0x0010;
const CFS_POINT: u32 = 0x0002;
const CFS_CANDIDATEPOS: u32 = 0x0040;

/// Byte index in `s` corresponding to UTF-16 code-unit index `idx`
/// (selection anchor/caret are UTF-16 indices, matching DirectWrite).
fn utf16_idx_to_byte(s: &str, idx: usize) -> usize {
    let mut units = 0usize;
    for (byte, ch) in s.char_indices() {
        if units >= idx {
            return byte;
        }
        units += ch.len_utf16();
    }
    s.len()
}
const WM_TRAYICON: u32 = WM_APP + 1;
const WM_NYX_ACTIVATE: u32 = WM_APP + 2;
const WM_SMTC_WAKE: u32 = WM_APP + 3;
const TRAY_ICON_ID: u32 = 1;
const TRAY_CMD_SHOW: usize = 1001;
const TRAY_CMD_TOGGLE: usize = 1002;
const TRAY_CMD_NEXT: usize = 1003;
const TRAY_CMD_PREV: usize = 1004;
const TRAY_CMD_QUIT: usize = 1005;

const CF_UNICODETEXT: u32 = 13;
// Registered "TaskbarCreated" broadcast: Explorer restart wipes tray icons,
// this message tells us to re-add ours. 0 = not registered yet.
static TASKBAR_CREATED_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn add_tray_icon(hwnd: HWND, icon: HICON) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAYICON,
        hIcon: icon,
        ..Default::default()
    };
    let tip = "Nyx — Apple Music & Spotify";
    for (i, u) in tip.encode_utf16().take(127).enumerate() {
        nid.szTip[i] = u;
    }
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

fn remove_tray_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("com.bocchi.applemusic.custom");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn fps_log_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Nyx");
    let _ = fs::create_dir_all(&dir);
    dir.join("native_fps_diag.log")
}

fn show_fatal_error(msg: &str) {
    let title: Vec<u16> = "Nyx 啟動失敗\0".encode_utf16().collect();
    let body: Vec<u16> = format!("{msg}\0").encode_utf16().collect();
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(body.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn read_clipboard_text(hwnd: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return None;
        }
        let result = (|| {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let ptr = GlobalLock(HGLOBAL(h.0 as _)) as *const u16;
            if ptr.is_null() {
                return None;
            }
            // Bound the scan by the actual allocation size: clipboard data
            // from another app is not guaranteed to be NUL-terminated.
            let max_units = (GlobalSize(HGLOBAL(h.0 as _)) / size_of::<u16>()).min(4096);
            let mut len = 0usize;
            while len < max_units && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let s = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(HGLOBAL(h.0 as _));
            Some(s)
        })();
        let _ = CloseClipboard();
        result
    }
}

pub(crate) fn write_clipboard_text(hwnd: HWND, text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let byte_len = wide.len() * size_of::<u16>();
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        // Allocate and fill first; only empty the clipboard once the new
        // data is ready, so a failure does not destroy the user's copy.
        let ok = if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) {
            let dst = GlobalLock(hmem) as *mut u16;
            if !dst.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
                let _ = GlobalUnlock(hmem);
                let _ = EmptyClipboard();
                let placed = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0))).is_ok();
                if !placed {
                    let _ = GlobalFree(Some(hmem));
                }
                placed
            } else {
                let _ = GlobalFree(Some(hmem));
                false
            }
        } else {
            false
        };
        let _ = CloseClipboard();
        ok
    }
}

struct PendingTextSelect {
    target: SelectableText,
    down_x: f32,
    down_y: f32,
    anchor: usize,
    deferred_action: UiAction,
}

struct WindowCtx {
    hwnd: HWND,
    gpu: GpuEngine,
    state: AppState,
    last_frame: UiFrame,
    dpr: f32,
    dirty: bool,
    pending_resize: Option<(u32, u32)>,
    hover_hand: bool,
    hover_ibeam: bool,
    pending_sel: Option<PendingTextSelect>,
    selecting_text: bool,
    tracking_leave: bool,
    force_quit: bool,
    should_quit: bool,
    tray_icon: Option<HICON>,
    drag_finishing: bool,
    occluded_until: Option<Instant>,
    /// High surrogate from the previous WM_CHAR, awaiting its low half
    /// (astral-plane characters arrive as two WM_CHAR messages).
    pending_high_surrogate: Option<u16>,
    ime_disabled: bool,
    /// Maximise the window when it is first shown (it started hidden in the tray).
    maximize_on_show: bool,
    /// The window currently has the shape of the mini player.
    is_mini: bool,
}

/// Records where the window is, so the next launch opens it there.
fn remember_placement(ctx: &mut WindowCtx) {
    if ctx.is_mini {
        let mut r = RECT::default();
        let ok = unsafe { !IsIconic(ctx.hwnd).as_bool() && GetWindowRect(ctx.hwnd, &mut r).is_ok() };
        if ok && ctx.state.settings.mini_pos != Some((r.left, r.top)) {
            ctx.state.settings.mini_pos = Some((r.left, r.top));
            ctx.state.save_settings();
        }
        return;
    }
    let mut wp = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        if GetWindowPlacement(ctx.hwnd, &mut wp).is_err() {
            return;
        }
        let mon = MonitorFromWindow(ctx.hwnd, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(mon, &mut mi);
    }
    // The normal position is relative to the work area, not to the screen.
    let dx = mi.rcWork.left - mi.rcMonitor.left;
    let dy = mi.rcWork.top - mi.rcMonitor.top;
    let r = wp.rcNormalPosition;
    let maximized = ctx.maximize_on_show
        || unsafe { IsZoomed(ctx.hwnd).as_bool() }
        || (unsafe { IsIconic(ctx.hwnd).as_bool() } && wp.flags.contains(WPF_RESTORETOMAXIMIZED));
    let placement = Some(WindowPlacement {
        x: r.left + dx,
        y: r.top + dy,
        w: r.right - r.left,
        h: r.bottom - r.top,
        dpi: unsafe { GetDpiForWindow(ctx.hwnd) },
        maximized,
    });
    if ctx.state.settings.window != placement {
        ctx.state.settings.window = placement;
        ctx.state.save_settings();
    }
}

/// Brings the window back from the tray or taskbar, keeping it maximised if it was.
fn show_main_window(ctx: &mut WindowCtx) {
    unsafe {
        let how = if std::mem::take(&mut ctx.maximize_on_show) {
            SW_MAXIMIZE
        } else if IsIconic(ctx.hwnd).as_bool() {
            SW_RESTORE
        } else {
            SW_SHOW
        };
        let _ = ShowWindow(ctx.hwnd, how);
        let _ = SetForegroundWindow(ctx.hwnd);
    }
    ctx.dirty = true;
}

/// Moves the window first and sizes it afterwards: crossing to a monitor with another scale
/// makes Windows resize it on the way.
fn place_window(hwnd: HWND, after: HWND, r: RECT) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(after),
            r.left,
            r.top,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let _ = SetWindowPos(
            hwnd,
            Some(after),
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// Turns the window into the mini player or back, following `state.mini_mode`.
fn apply_mini_mode(ctx: &mut WindowCtx) {
    let hwnd = ctx.hwnd;
    let resizable = (WS_THICKFRAME | WS_MAXIMIZEBOX).0 as isize;
    remember_placement(ctx);
    if ctx.state.mini_mode {
        unsafe {
            if IsZoomed(hwnd).as_bool() {
                // Restoring draws a frame at the normal size, which is no place for the mini view.
                ctx.state.mini_mode = false;
                let _ = ShowWindow(hwnd, SW_RESTORE);
                ctx.state.mini_mode = true;
            }
            let mut near = RECT::default();
            let _ = GetWindowRect(hwnd, &mut near);
            ctx.is_mini = true;
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            SetWindowLongPtrW(hwnd, GWL_STYLE, style & !resizable);
            let r = desktop::mini_window_rect(ctx.state.settings.mini_pos, near, ui::MINI_SIZE);
            place_window(hwnd, HWND_TOPMOST, r);
        }
    } else {
        ctx.is_mini = false;
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            SetWindowLongPtrW(hwnd, GWL_STYLE, style | resizable);
        }
        let saved = ctx.state.settings.window;
        place_window(hwnd, HWND_NOTOPMOST, desktop::main_window_rect(saved));
        if saved.is_some_and(|p| p.maximized) {
            unsafe {
                let _ = ShowWindow(hwnd, SW_MAXIMIZE);
            }
        }
    }
    ctx.dirty = true;
}

impl WindowCtx {
    fn active_input_str(&self) -> Option<&str> {
        match self.state.focused_input {
            InputField::None => None,
            InputField::Search => Some(&self.state.search_query),
            InputField::DisplayName => Some(&self.state.display_name_input),
            InputField::AvatarUrl => Some(&self.state.avatar_url_input),
            InputField::NewPlaylistName => Some(&self.state.new_playlist_input),
            InputField::LibraryFilter => Some(&self.state.library_filter),
            InputField::SpotifyClientId => Some(&self.state.spotify_client_id_input),
            InputField::AppleToken => Some(&self.state.apple_token_input),
        }
    }

    /// Consume the current input selection for an edit operation.
    /// Returns the byte range in the focused input's buffer that the
    /// edit should replace/delete, or None for a plain caret edit.
    /// A drag-selection only counts if its snapshot text still matches
    /// the buffer exactly; a stale selection (e.g. selected lyric text)
    /// is cleared but never deletes buffer content.
    fn consume_input_selection(&mut self) -> Option<(usize, usize)> {
        let all = self.state.input_all_selected;
        let sel = self.state.text_selection.take();
        self.state.input_all_selected = false;
        let buf = self.active_input_str()?;
        if all {
            return Some((0, buf.len()));
        }
        let sel = sel?;
        if sel.anchor == sel.caret || sel.text != buf {
            return None;
        }
        let lo = sel.anchor.min(sel.caret);
        let hi = sel.anchor.max(sel.caret);
        Some((utf16_idx_to_byte(buf, lo), utf16_idx_to_byte(buf, hi)))
    }

    fn active_input_mut(&mut self) -> Option<&mut String> {
        match self.state.focused_input {
            InputField::None => None,
            InputField::Search => Some(&mut self.state.search_query),
            InputField::DisplayName => Some(&mut self.state.display_name_input),
            InputField::AvatarUrl => Some(&mut self.state.avatar_url_input),
            InputField::NewPlaylistName => Some(&mut self.state.new_playlist_input),
            InputField::LibraryFilter => Some(&mut self.state.library_filter),
            InputField::SpotifyClientId => Some(&mut self.state.spotify_client_id_input),
            InputField::AppleToken => Some(&mut self.state.apple_token_input),
        }
    }
}

#[inline]
fn signed_x(lparam: LPARAM) -> i32 {
    (lparam.0 & 0xffff) as i16 as i32
}

#[inline]
fn signed_y(lparam: LPARAM) -> i32 {
    ((lparam.0 >> 16) & 0xffff) as i16 as i32
}

/// Position the IME composition/candidate windows at the focused
/// input's caret. Without this the candidate window appears at the
/// window's top-left corner instead of next to the search box.
/// Caret x is estimated from the buffer text width (editing appends at
/// the end); there is no public text-measure API on GpuEngine, so this
/// is an approximation clamped inside the input rect.
fn position_ime_at_caret(ctx: &WindowCtx) {
    let buf = match ctx.active_input_str() {
        Some(b) => b,
        None => return,
    };
    let inputs: Vec<_> = ctx
        .last_frame
        .selectables
        .iter()
        .filter(|s| s.is_input)
        .collect();
    // The search page is drawn after the sidebar and shows the caret when both have a box.
    let target = inputs
        .iter()
        .rev()
        .find(|s| s.text == buf)
        .or_else(|| inputs.first());
    let target = match target {
        Some(t) => *t,
        None => return,
    };
    let est_w: f32 = buf
        .chars()
        .map(|c| {
            if (c as u32) > 0x2E7F {
                target.size_px
            } else {
                target.size_px * 0.55
            }
        })
        .sum();
    let caret_x = (target.rect.x + est_w).clamp(target.rect.x, (target.rect.right() - 2.0).max(target.rect.x));
    let px = |v: f32| (v * ctx.dpr).round() as i32;
    let area = RECT {
        left: px(target.rect.x),
        top: px(target.rect.y),
        right: px(target.rect.right()),
        bottom: px(target.rect.bottom()),
    };
    unsafe {
        let himc = ImmGetContext(ctx.hwnd);
        if himc.is_null() {
            return;
        }
        let comp = CompositionForm {
            dw_style: CFS_POINT,
            pt_current_pos: POINT {
                x: px(caret_x),
                y: px(target.rect.y),
            },
            rc_area: area,
        };
        let _ = ImmSetCompositionWindow(himc, &comp);
        let cand = CandidateForm {
            dw_index: 0,
            dw_style: CFS_CANDIDATEPOS,
            pt_current_pos: POINT {
                x: px(caret_x),
                y: px(target.rect.bottom()),
            },
            rc_area: area,
        };
        let _ = ImmSetCandidateWindow(himc, &cand);
        let _ = ImmReleaseContext(ctx.hwnd, himc);
    }
}

/// Turns the input method of the window on or off.
fn set_ime_enabled(hwnd: HWND, on: bool) {
    let flags = if on { IACE_DEFAULT } else { 0 };
    unsafe {
        let _ = ImmAssociateContextEx(hwnd, core::ptr::null_mut(), flags);
    }
}

/// IME only while a text input is focused; otherwise Zhuyin eats Space/S/R as composition
/// keys and shortcuts never fire. Runs after every batch of messages, because the focus can
/// change without anything being resized or repainted by Windows.
/// Starts over after the graphics device was removed or reset.
fn rebuild_gpu(ctx: &mut WindowCtx) {
    let mut cr = RECT::default();
    unsafe {
        let _ = GetClientRect(ctx.hwnd, &mut cr);
    }
    let w = (cr.right - cr.left).max(1) as u32;
    let h = (cr.bottom - cr.top).max(1) as u32;
    if let Ok(rebuilt) = GpuEngine::new(ctx.hwnd, w, h, ctx.dpr) {
        ctx.gpu = rebuilt;
        ctx.state.art_decode_requested.clear();
        ctx.state.pending_gpu_art.clear();
        ctx.state.reload_fonts_flag = true;
        ctx.dirty = true;
    }
}

fn sync_ime(ctx: &mut WindowCtx) {
    let disable = ctx.state.focused_input == InputField::None;
    if disable != ctx.ime_disabled {
        set_ime_enabled(ctx.hwnd, !disable);
        ctx.ime_disabled = disable;
    }
}

/// Resize (if pending) and render one frame immediately. Used from WM_SIZE /
/// WM_PAINT so drag-resize modal loops don't freeze on a stretched frame.
fn render_now(ctx: &mut WindowCtx) {
    if let Some((rw, rh)) = ctx.pending_resize.take() {
        if ctx.gpu.resize(rw, rh, ctx.dpr).is_err() {
            ctx.pending_resize = Some((rw, rh));
        }
    }
    ctx.gpu.wait_frame_latency();
    let is_max = unsafe { IsZoomed(ctx.hwnd).as_bool() };
    ctx.last_frame = ui::render_frame(&mut ctx.gpu, &mut ctx.state, is_max);
    let (_, _, device_lost, occluded) = ctx.gpu.present(true);
    if occluded {
        ctx.occluded_until = Some(Instant::now() + Duration::from_millis(250));
    }
    if device_lost {
        let mut cr = RECT::default();
        unsafe {
            let _ = GetClientRect(ctx.hwnd, &mut cr);
        }
        let rw = (cr.right - cr.left).max(1) as u32;
        let rh = (cr.bottom - cr.top).max(1) as u32;
        if let Ok(rebuilt) = GpuEngine::new(ctx.hwnd, rw, rh, ctx.dpr) {
            ctx.gpu = rebuilt;
        }
    }
    ctx.dirty = false;
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowCtx;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ctx = &mut *ptr;

    // Explorer restarted: re-add the tray icon it wiped.
    let taskbar_msg = TASKBAR_CREATED_MSG.load(std::sync::atomic::Ordering::Relaxed);
    if taskbar_msg != 0 && msg == taskbar_msg {
        if let Some(ic) = ctx.tray_icon {
            add_tray_icon(hwnd, ic);
        }
        return LRESULT(0);
    }

    match msg {
        WM_ERASEBKGND => LRESULT(1),

        WM_PAINT => {
            // DirectComposition presents on our main loop; validate update region to avoid infinite WM_PAINT.
            let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
            let _ = windows::Win32::Graphics::Gdi::BeginPaint(hwnd, &mut ps);
            let _ = windows::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
            // During drag move/resize modal loops the main loop never runs;
            // render here so content doesn't stretch/freeze until release.
            if ctx.pending_resize.is_some() {
                render_now(ctx);
            } else {
                ctx.dirty = true;
            }
            LRESULT(0)
        }

        WM_NCCALCSIZE => {
            if wparam.0 != 0 {
                if IsZoomed(hwnd).as_bool() {
                    let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
                    let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                    let mut mi = MONITORINFO {
                        cbSize: size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if GetMonitorInfoW(mon, &mut mi).as_bool() {
                        params.rgrc[0] = mi.rcWork;
                    }
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_NCHITTEST => {
            let sx = signed_x(lparam);
            let sy = signed_y(lparam);
            let mut wr = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wr);
            let border = (7.0 * ctx.dpr).round() as i32;

            if !ctx.is_mini && !IsZoomed(hwnd).as_bool() {
                let left = sx < wr.left + border;
                let right = sx >= wr.right - border;
                let top = sy < wr.top + border;
                let bottom = sy >= wr.bottom - border;
                if top && left {
                    return LRESULT(HTTOPLEFT as isize);
                }
                if top && right {
                    return LRESULT(HTTOPRIGHT as isize);
                }
                if bottom && left {
                    return LRESULT(HTBOTTOMLEFT as isize);
                }
                if bottom && right {
                    return LRESULT(HTBOTTOMRIGHT as isize);
                }
                if left {
                    return LRESULT(HTLEFT as isize);
                }
                if right {
                    return LRESULT(HTRIGHT as isize);
                }
                if top {
                    return LRESULT(HTTOP as isize);
                }
                if bottom {
                    return LRESULT(HTBOTTOM as isize);
                }
            }

            let mut pt = POINT { x: sx, y: sy };
            let _ = ScreenToClient(hwnd, &mut pt);
            let x = pt.x as f32 / ctx.dpr;
            let y = pt.y as f32 / ctx.dpr;

            if ctx.last_frame.drag_caption_rect.contains(x, y) {
                let interactive = ctx
                    .last_frame
                    .hit_test(x, y)
                    .map(|h| !matches!(h.action, UiAction::None | UiAction::Occlude))
                    .unwrap_or(false);
                if !interactive {
                    return LRESULT(HTCAPTION as isize);
                }
            }
            LRESULT(HTCLIENT as isize)
        }

        WM_SETCURSOR => {
            if (lparam.0 & 0xffff) as u32 == HTCLIENT {
                let cur_id = if ctx.hover_hand {
                    IDC_HAND
                } else if ctx.hover_ibeam {
                    IDC_IBEAM
                } else {
                    IDC_ARROW
                };
                if let Ok(cur) = LoadCursorW(None, cur_id) {
                    SetCursor(Some(cur));
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            let (min_w, min_h) = if ctx.is_mini { ui::MINI_SIZE } else { desktop::MIN_SIZE };
            mmi.ptMinTrackSize.x = (min_w * ctx.dpr).round() as i32;
            mmi.ptMinTrackSize.y = (min_h * ctx.dpr).round() as i32;
            LRESULT(0)
        }

        WM_EXITSIZEMOVE => {
            remember_placement(ctx);
            LRESULT(0)
        }

        WM_NCLBUTTONDBLCLK if ctx.is_mini => {
            ctx.state.set_mini_mode(false);
            LRESULT(0)
        }

        WM_SETTINGCHANGE => {
            let area = PCWSTR(lparam.0 as *const u16);
            if !area.is_null()
                && area.as_wide() == w!("ImmersiveColorSet").as_wide()
                && ctx.state.sync_system_theme()
            {
                ctx.dirty = true;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_ENDSESSION => {
            if wparam.0 != 0 {
                remember_placement(ctx);
            }
            LRESULT(0)
        }

        WM_SIZE => {
            if wparam.0 as u32 != SIZE_MINIMIZED {
                let w = (lparam.0 & 0xffff) as u32;
                let h = ((lparam.0 >> 16) & 0xffff) as u32;
                if w > 0 && h > 0 && (w != ctx.gpu.width_px || h != ctx.gpu.height_px) {
                    ctx.pending_resize = Some((w, h));
                    // Immediate resize+render: modal drag loop starves the
                    // main loop, so waiting would stretch the old frame.
                    render_now(ctx);
                }
            }
            LRESULT(0)
        }

        WM_DPICHANGED => {
            let new_dpi = ((wparam.0 >> 16) & 0xffff) as u32;
            if new_dpi >= 48 {
                ctx.dpr = new_dpi as f32 / 96.0;
            }
            let suggested = &*(lparam.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                None,
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            let mut cr = RECT::default();
            if GetClientRect(hwnd, &mut cr).is_ok() {
                let w = (cr.right - cr.left).max(1) as u32;
                let h = (cr.bottom - cr.top).max(1) as u32;
                ctx.pending_resize = Some((w, h));
            }
            ctx.dirty = true;
            LRESULT(0)
        }

        WM_MOUSEMOVE => {
            if !ctx.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut tme).is_ok() {
                    ctx.tracking_leave = true;
                }
            }
            let x = signed_x(lparam) as f32 / ctx.dpr;
            let y = signed_y(lparam) as f32 / ctx.dpr;
            let moved = (x - ctx.state.mouse_x).abs() > 0.01
                || (y - ctx.state.mouse_y).abs() > 0.01;
            let prev_hover = (ctx.hover_hand, ctx.hover_ibeam);
            ctx.state.mouse_x = x;
            ctx.state.mouse_y = y;

            if ctx.state.drag_target != DragTarget::None {
                let target = ctx.state.drag_target;
                ctx.state.apply_slider(target, x, y);
                ctx.hover_hand = true;
                ctx.hover_ibeam = false;
            } else if let Some(ref pend) = ctx.pending_sel {
                let dist = ((x - pend.down_x).powi(2) + (y - pend.down_y).powi(2)).sqrt();
                if !ctx.selecting_text && dist >= 4.0 {
                    ctx.selecting_text = true;
                    ctx.state.input_all_selected = false;
                }
                if ctx.selecting_text {
                    let caret = ctx.gpu.hit_test_text_point(
                        &pend.target.text,
                        pend.target.rect,
                        pend.target.size_px,
                        pend.target.weight,
                        pend.target.wrap,
                        pend.target.align,
                        x,
                        y,
                    );
                    ctx.state.text_selection = Some(TextSelection {
                        id: pend.target.id,
                        text: pend.target.text.clone(),
                        anchor: pend.anchor,
                        caret,
                    });
                    ctx.hover_hand = false;
                    ctx.hover_ibeam = true;
                }
            } else {
                let sel_hit = ctx.last_frame.hit_selectable(x, y);
                let act_hand = ctx
                    .last_frame
                    .hit_test(x, y)
                    .map(|h| h.cursor_hand)
                    .unwrap_or(false);
                if sel_hit.is_some_and(|s| s.is_input) {
                    ctx.hover_hand = false;
                    ctx.hover_ibeam = true;
                } else if act_hand {
                    ctx.hover_hand = true;
                    ctx.hover_ibeam = false;
                } else if sel_hit.is_some() {
                    ctx.hover_hand = false;
                    ctx.hover_ibeam = true;
                } else {
                    ctx.hover_hand = false;
                    ctx.hover_ibeam = false;
                }
            }
            // Only redraw when something visual can change: actual movement
            // (hover states are position-derived) or a cursor-state flip.
            // High-Hz mice otherwise force a full repaint per event.
            if moved || prev_hover != (ctx.hover_hand, ctx.hover_ibeam) {
                ctx.dirty = true;
            }
            LRESULT(0)
        }

        // The draggable part of the mini window is HTCAPTION. Track it too
        // so moving between buttons doesn't collapse the transport.
        WM_NCMOUSEMOVE if ctx.is_mini => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE | TME_NONCLIENT,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut track);
            let mut pt = POINT { x: signed_x(lparam), y: signed_y(lparam) };
            let _ = ScreenToClient(hwnd, &mut pt);
            if ctx.state.mouse_x < 0.0 || ctx.state.mouse_y < 0.0 {
                ctx.dirty = true;
            }
            ctx.state.mouse_x = pt.x as f32 / ctx.dpr;
            ctx.state.mouse_y = pt.y as f32 / ctx.dpr;
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSELEAVE | WM_NCMOUSELEAVE => {
            if msg == WM_MOUSELEAVE {
                ctx.tracking_leave = false;
            }
            if ctx.is_mini {
                let mut pt = POINT::default();
                if windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok()
                    && windows::Win32::UI::WindowsAndMessaging::WindowFromPoint(pt) == hwnd
                {
                    let _ = ScreenToClient(hwnd, &mut pt);
                    ctx.state.mouse_x = pt.x as f32 / ctx.dpr;
                    ctx.state.mouse_y = pt.y as f32 / ctx.dpr;
                    ctx.dirty = true;
                    return LRESULT(0);
                }
            }
            ctx.state.mouse_x = -1000.0;
            ctx.state.mouse_y = -1000.0;
            ctx.state.hovered_lyric_idx = None;
            ctx.hover_hand = false;
            ctx.hover_ibeam = false;
            ctx.dirty = true;
            LRESULT(0)
        }

        WM_XBUTTONDOWN => {
            let xbtn = ((wparam.0 >> 16) & 0xffff) as u16;
            if xbtn == 1 {
                if ctx.is_mini {
                    // No pages to go back through.
                } else if ctx.state.sleep_menu.is_some() {
                    ctx.state.sleep_menu = None;
                } else if ctx.state.playlist_modal.is_some() {
                    ctx.state.close_playlist_modal();
                } else if ctx.state.spotify_device_menu_open {
                    ctx.state.spotify_device_menu_open = false;
                } else if ctx.state.lyrics_source_menu.is_some() {
                    ctx.state.lyrics_source_menu = None;
                } else if ctx.state.track_menu.is_some() {
                    ctx.state.track_menu = None;
                } else if ctx.state.playlist_menu.is_some() {
                    ctx.state.playlist_menu = None;
                } else if ctx.state.queue_selection.is_some() {
                    ctx.state.queue_selection = None;
                } else if ctx.state.cinema_mode {
                    ctx.state.set_cinema(false);
                } else if ctx.state.immersive_open {
                    ctx.state.set_immersive(false);
                } else {
                    ctx.state.navigate_back();
                }
                ctx.dirty = true;
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_RBUTTONDOWN => {
            let _ = SetFocus(Some(hwnd));
            let x = signed_x(lparam) as f32 / ctx.dpr;
            let y = signed_y(lparam) as f32 / ctx.dpr;
            ctx.state.mouse_x = x;
            ctx.state.mouse_y = y;
            match ctx.last_frame.hit_context(x, y) {
                Some(ui::ContextTarget::Track(tr, origin)) => {
                    ctx.state.open_track_menu(tr, x + 210.0, y + 4.0, origin)
                }
                Some(ui::ContextTarget::Playlist(card)) => {
                    ctx.state.open_playlist_menu(card, x + 190.0, y + 4.0)
                }
                None => {
                    ctx.state.track_menu = None;
                    ctx.state.playlist_menu = None;
                }
            }
            ctx.dirty = true;
            LRESULT(0)
        }

        WM_KILLFOCUS => {
            ctx.dirty |= ctx.state.record_key.take().is_some();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            ctx.dirty |= ctx.state.record_key.take().is_some();
            let _ = SetFocus(Some(hwnd));
            let x = signed_x(lparam) as f32 / ctx.dpr;
            let y = signed_y(lparam) as f32 / ctx.dpr;
            ctx.state.mouse_x = x;
            ctx.state.mouse_y = y;
            ctx.selecting_text = false;
            ctx.pending_sel = None;

            let action = ctx
                .last_frame
                .hit_test(x, y)
                .map(|h| h.action.clone())
                .unwrap_or(UiAction::None);

            if let Some(sel_target) = ctx.last_frame.hit_selectable(x, y).cloned() {
                if !sel_target.text.is_empty() && !matches!(action, UiAction::StartDrag(_)) {
                    let anchor = ctx.gpu.hit_test_text_point(
                        &sel_target.text,
                        sel_target.rect,
                        sel_target.size_px,
                        sel_target.weight,
                        sel_target.wrap,
                        sel_target.align,
                        x,
                        y,
                    );
                    if matches!(action, UiAction::FocusInput(_)) {
                        ui::handle_action(&mut ctx.state, action, x, y, hwnd);
                        ctx.state.input_all_selected = false;
                        ctx.state.text_selection = Some(TextSelection {
                            id: sel_target.id,
                            text: sel_target.text.clone(),
                            anchor,
                            caret: anchor,
                        });
                        ctx.pending_sel = Some(PendingTextSelect {
                            target: sel_target,
                            down_x: x,
                            down_y: y,
                            anchor,
                            deferred_action: UiAction::None,
                        });
                    } else {
                        ctx.state.text_selection = None;
                        ctx.state.input_all_selected = false;
                        ctx.pending_sel = Some(PendingTextSelect {
                            target: sel_target,
                            down_x: x,
                            down_y: y,
                            anchor,
                            deferred_action: action,
                        });
                    }
                    SetCapture(hwnd);
                    ctx.dirty = true;
                    return LRESULT(0);
                }
            }

            ctx.state.text_selection = None;
            ctx.state.input_all_selected = false;
            ui::handle_action(&mut ctx.state, action, x, y, hwnd);
            ctx.dirty = true;
            LRESULT(0)
        }

        WM_LBUTTONDBLCLK => {
            let _ = SetFocus(Some(hwnd));
            let x = signed_x(lparam) as f32 / ctx.dpr;
            let y = signed_y(lparam) as f32 / ctx.dpr;
            ctx.state.mouse_x = x;
            ctx.state.mouse_y = y;
            ctx.selecting_text = false;
            ctx.pending_sel = None;

            if let Some(sel_target) = ctx.last_frame.hit_selectable(x, y).cloned() {
                if !sel_target.text.is_empty() {
                    if sel_target.is_input {
                        if let Some(h) = ctx.last_frame.hit_test(x, y) {
                            if matches!(h.action, UiAction::FocusInput(_)) {
                                ui::handle_action(&mut ctx.state, h.action.clone(), x, y, hwnd);
                            }
                        }
                        ctx.state.input_all_selected = true;
                    } else {
                        ctx.state.input_all_selected = false;
                    }
                    let u16_len = sel_target.text.encode_utf16().count();
                    ctx.state.text_selection = Some(TextSelection {
                        id: sel_target.id,
                        text: sel_target.text,
                        anchor: 0,
                        caret: u16_len,
                    });
                    ctx.dirty = true;
                    return LRESULT(0);
                }
            }

            let action = ctx
                .last_frame
                .hit_test(x, y)
                .map(|h| h.action.clone())
                .unwrap_or(UiAction::None);
            ui::handle_action(&mut ctx.state, action, x, y, hwnd);
            ctx.dirty = true;
            LRESULT(0)
        }

        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            if ctx.state.drag_target != DragTarget::None && !ctx.drag_finishing {
                // ReleaseCapture synchronously sends WM_CAPTURECHANGED back
                // into this proc; guard so finish_drag can't run twice.
                ctx.drag_finishing = true;
                let _ = ReleaseCapture();
                ctx.state.finish_drag();
                ctx.drag_finishing = false;
            }
            if let Some(pend) = ctx.pending_sel.take() {
                let _ = ReleaseCapture();
                let was_selecting = ctx.selecting_text;
                ctx.selecting_text = false;
                if !was_selecting && msg == WM_LBUTTONUP {
                    if let Some(ref s) = ctx.state.text_selection {
                        if s.anchor == s.caret {
                            ctx.state.text_selection = None;
                        }
                    }
                    if !matches!(pend.deferred_action, UiAction::None) {
                        let x = signed_x(lparam) as f32 / ctx.dpr;
                        let y = signed_y(lparam) as f32 / ctx.dpr;
                        ui::handle_action(&mut ctx.state, pend.deferred_action, x, y, hwnd);
                    }
                }
            }
            if ctx.state.play_pressed {
                ctx.state.play_pressed = false;
            }
            ctx.dirty = true;
            LRESULT(0)
        }

        WM_MOUSEWHEEL => {
            let raw_delta = ((wparam.0 >> 16) & 0xffff) as i16 as f32;
            let step = -(raw_delta / 120.0) * 108.0;
            // WM_MOUSEWHEEL lParam is in screen coordinates. Use it
            // instead of the last WM_MOUSEMOVE position, which is stale
            // when the wheel is used without moving (or after the
            // window itself moved under a stationary cursor).
            let mut pt = POINT {
                x: signed_x(lparam),
                y: signed_y(lparam),
            };
            let _ = ScreenToClient(hwnd, &mut pt);
            let x = pt.x as f32 / ctx.dpr;
            let y = pt.y as f32 / ctx.dpr;
            ctx.state.mouse_x = x;
            ctx.state.mouse_y = y;

            if ctx.is_mini {
                let step = (raw_delta / 120.0) as f64 * 0.05;
                ctx.state.set_volume(ctx.state.snap.volume + step);
                ctx.dirty = true;
                return LRESULT(0);
            }

            let in_overlay = ctx.state.imm_anim > 0.5 || ctx.state.cinema_anim > 0.5;
            if in_overlay && ctx.last_frame.lyrics_rect.contains(x, y) {
                let showing_lyrics = ctx.state.immersive_tab == ImmersiveTab::Lyrics
                    && (!ctx.state.cinema_mode || !ctx.state.cinema_right_collapsed);
                if showing_lyrics {
                    let next = (ctx.state.lyrics_scroll_spring.target + step)
                        .clamp(0.0, ctx.state.lyrics_scroll_max);
                    ctx.state.lyrics_scroll_spring.set_target(next);
                    ctx.state.begin_lyric_reading();
                } else {
                    let max_s = ctx.state.queue_scroll_max.max(0.0);
                    let next = (ctx.state.queue_scroll.target + step).clamp(0.0, max_s);
                    ctx.state.queue_scroll.set_target(next);
                }
            } else if ctx.state.cinema_anim < 0.5
                && ctx.last_frame.sidebar_scroll_rect.contains(x, y)
            {
                let max_s = ctx.state.sidebar_scroll_max.max(0.0);
                let next = (ctx.state.sidebar_scroll.target + step).clamp(0.0, max_s);
                ctx.state.sidebar_scroll.set_target(next);
            } else if !in_overlay {
                let max_s = ctx.state.page_scroll_max.max(0.0);
                let next = (ctx.state.page_scroll.target + step).clamp(0.0, max_s);
                ctx.state.page_scroll.set_target(next);
            }
            ctx.dirty = true;
            LRESULT(0)
        }

        WM_IME_STARTCOMPOSITION | WM_IME_COMPOSITION => {
            // Anchor composition/candidate windows at the caret, then
            // let the default proc drive the IME (it generates the
            // WM_CHAR result string on commit).
            position_ime_at_caret(ctx);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_CHAR => {
            // WM_CHAR carries one UTF-16 code unit: astral-plane
            // characters (rare CJK, emoji) arrive as a surrogate pair
            // across two messages and used to be dropped entirely
            // because char::from_u32 rejects surrogates.
            let unit = wparam.0 as u32;
            let ch_opt = if (0xD800..0xDC00).contains(&unit) {
                ctx.pending_high_surrogate = Some(unit as u16);
                None
            } else if (0xDC00..0xE000).contains(&unit) {
                match ctx.pending_high_surrogate.take() {
                    Some(hi) => char::decode_utf16([hi, unit as u16])
                        .next()
                        .and_then(|r| r.ok()),
                    None => None,
                }
            } else {
                ctx.pending_high_surrogate = None;
                char::from_u32(unit)
            };
            if let Some(ch) = ch_opt {
                if !ch.is_control() && ctx.state.focused_input != InputField::None {
                    // Typing replaces the selected range (drag-select
                    // or Ctrl+A), it does not append past it.
                    let range = ctx.consume_input_selection();
                    if let Some(buf) = ctx.active_input_mut() {
                        match range {
                            Some((lo, hi)) => {
                                let mut tmp = [0u8; 4];
                                buf.replace_range(lo..hi, ch.encode_utf8(&mut tmp));
                                ctx.dirty = true;
                            }
                            None => {
                                if buf.len() < 4096 {
                                    buf.push(ch);
                                    ctx.dirty = true;
                                }
                            }
                        }
                    }
                }
            }
            LRESULT(0)
        }

        WM_KEYDOWN => {
            // With a CJK IME active, keys arrive as VK_PROCESSKEY (0xE5);
            // recover the real virtual key so shortcuts work outside
            // text inputs (Space was being eaten by Zhuyin candidate UI).
            let vk = if wparam.0 as u16 == 0x00E5 && ctx.state.focused_input == InputField::None {
                let real = unsafe { ImmGetVirtualKey(hwnd) } as u16;
                if real != 0 { real } else { wparam.0 as u16 }
            } else {
                wparam.0 as u16
            };
            let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;

            if let Some(index) = ctx.state.record_key {
                if ctx.state.focused_input != InputField::None
                    || ctx.state.active_view != state::ActiveView::Settings
                    || ctx.state.settings_section != state::SettingsTab::Shortcuts
                    || ctx.state.immersive_open
                    || ctx.is_mini
                {
                    ctx.state.record_key = None;
                } else {
                    if vk == VK_CONTROL.0 || vk == 0x10 || (lparam.0 >> 30) & 1 != 0 {
                        return LRESULT(0);
                    }
                    ctx.dirty = true;
                    if vk == VK_ESCAPE.0 {
                        ctx.state.record_key = None;
                        return LRESULT(0);
                    }
                    let shifted = (GetKeyState(0x10) as u16 & 0x8000) != 0;
                    let chord = personal::chord(vk, ctrl);
                    let result = if shifted {
                        Err("不支援 Shift 組合鍵".to_string())
                    } else {
                        personal::bind(&mut ctx.state.settings.shortcuts, index, chord)
                    };
                    match result {
                        Ok(()) => {
                            ctx.state.record_key = None;
                            ctx.state.toast = None;
                            ctx.state.save_settings();
                        }
                        Err(reason) => {
                            let now = std::time::Instant::now();
                            ctx.state.toast =
                                Some((reason, true, now, now + std::time::Duration::from_secs(3)));
                        }
                    }
                    return LRESULT(0);
                }
            }

            // Global Ctrl+C copies highlighted text anywhere (Track/Detail/Artist/Immersive/Cinema/Inputs)!
            if ctrl && vk == b'C' as u16 {
                if let Some(sel_str) = ctx.state.selected_text_string() {
                    if write_clipboard_text(hwnd, &sel_str) {
                        let now = Instant::now();
                        ctx.state.toast = Some((
                            "已複製選取文字".to_string(),
                            false,
                            now,
                            now + Duration::from_secs(2),
                        ));
                        ctx.dirty = true;
                    }
                    return LRESULT(0);
                }
            }

            if vk == VK_ESCAPE.0 {
                ctx.state.text_selection = None;
                ctx.state.input_all_selected = false;
                if ctx.state.queue_drag.is_some() {
                    ctx.state.cancel_queue_drag();
                    let _ = ReleaseCapture();
                } else if ctx.is_mini {
                    ctx.state.set_mini_mode(false);
                } else if ctx.state.sleep_menu.is_some() {
                    ctx.state.sleep_menu = None;
                } else if ctx.state.playlist_modal.is_some() {
                    ctx.state.close_playlist_modal();
                } else if ctx.state.spotify_device_menu_open {
                    ctx.state.spotify_device_menu_open = false;
                } else if ctx.state.lyrics_source_menu.is_some() {
                    ctx.state.lyrics_source_menu = None;
                } else if ctx.state.track_menu.is_some() {
                    ctx.state.track_menu = None;
                } else if ctx.state.playlist_menu.is_some() {
                    ctx.state.playlist_menu = None;
                } else if ctx.state.cinema_mode {
                    ctx.state.set_cinema(false);
                } else if ctx.state.immersive_open {
                    ctx.state.set_immersive(false);
                } else {
                    if ctx.state.focused_input == InputField::LibraryFilter {
                        ctx.state.library_filter.clear();
                    }
                    ctx.state.focused_input = InputField::None;
                }
                ctx.dirty = true;
                return LRESULT(0);
            }

            if ctx.state.focused_input != InputField::None {
                if ctrl && vk == b'A' as u16 {
                    ctx.state.input_all_selected = true;
                    ctx.dirty = true;
                    return LRESULT(0);
                }
                if ctrl && vk == b'X' as u16 {
                    if let Some(sel_str) = ctx.state.selected_text_string() {
                        let _ = write_clipboard_text(hwnd, &sel_str);
                        if let Some((lo, hi)) = ctx.consume_input_selection() {
                            if hi > lo {
                                if let Some(buf) = ctx.active_input_mut() {
                                    buf.drain(lo..hi);
                                }
                            }
                        }
                        ctx.dirty = true;
                    }
                    return LRESULT(0);
                }
                if vk == VK_BACK.0 {
                    ctx.pending_high_surrogate = None;
                    match ctx.consume_input_selection() {
                        Some((lo, hi)) if hi > lo => {
                            if let Some(buf) = ctx.active_input_mut() {
                                buf.drain(lo..hi);
                            }
                        }
                        _ => {
                            if let Some(buf) = ctx.active_input_mut() {
                                buf.pop();
                            }
                        }
                    }
                    ctx.dirty = true;
                    return LRESULT(0);
                }
                if vk == VK_RETURN.0 {
                    ctx.state.input_all_selected = false;
                    match ctx.state.focused_input {
                        InputField::Search => ctx.state.run_search(),
                        InputField::DisplayName | InputField::AvatarUrl => {
                            ui::handle_action(&mut ctx.state, UiAction::ApplyProfile, 0.0, 0.0, hwnd);
                        }
                        InputField::NewPlaylistName => ctx.state.submit_playlist_modal(),
                        InputField::LibraryFilter => ctx.state.focused_input = InputField::None,
                        InputField::SpotifyClientId => ctx.state.start_soloist(),
                        InputField::AppleToken => ctx.state.submit_apple_manual_token(),
                        InputField::None => {}
                    }
                    ctx.dirty = true;
                    return LRESULT(0);
                }
                if ctrl && vk == b'V' as u16 {
                    if let Some(text) = read_clipboard_text(hwnd) {
                        let clean: String = text
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(4096)
                            .collect();
                        let range = ctx.consume_input_selection();
                        if let Some(buf) = ctx.active_input_mut() {
                            match range {
                                Some((lo, hi)) => buf.replace_range(lo..hi, &clean),
                                None => buf.push_str(&clean),
                            }
                            ctx.dirty = true;
                        }
                    }
                    return LRESULT(0);
                }
                if ctrl && vk == b'U' as u16 {
                    ctx.state.input_all_selected = false;
                    ctx.state.text_selection = None;
                    if let Some(buf) = ctx.active_input_mut() {
                        buf.clear();
                        ctx.dirty = true;
                    }
                    return LRESULT(0);
                }
            } else {
                // Playback shortcuts (no text input focused).
                let alt = (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
                let repeat = (lparam.0 >> 30) & 1 != 0;
                // Resolve app bindings only outside text fields, after editing shortcuts.
                let Some((vk, ctrl)) = personal::resolve(&ctx.state.settings.shortcuts, vk, ctrl) else {
                    return LRESULT(0);
                };
                // Search, lyrics, queue and full screen only exist in the full window.
                let needs_full = vk == VK_F11.0
                    || (ctrl && [b'F', b'K', b'L'].contains(&(vk as u8)))
                    || (!ctrl && !alt && vk == b'Q' as u16);
                if ctx.is_mini && needs_full {
                    ctx.state.set_mini_mode(false);
                }
                let handled = match vk {
                    v if ctrl && !alt && v == b'D' as u16 => {
                        if !repeat {
                            ctx.state.toggle_desktop_lyrics();
                        }
                        true
                    }
                    v if ctrl && !alt && v == b'A' as u16 && ctx.state.queue_selection.is_some() => {
                        if !repeat {
                            ctx.state.select_upcoming();
                        }
                        true
                    }
                    v if ctrl && !alt && v == b'J' as u16 && !ctx.is_mini => {
                        if !repeat {
                            ctx.state.set_immersive(true);
                            ctx.state.set_immersive_tab(ImmersiveTab::Lyrics);
                            ctx.state.manual_lyrics_scroll_until = None;
                        }
                        true
                    }
                    v if v == VK_SPACE.0 || v == VK_MEDIA_PLAY_PAUSE.0 => {
                        if !repeat { ctx.state.send_control("toggle", None); }
                        true
                    }
                    v if v == VK_F11.0 => {
                        if !repeat {
                            let open = if ctx.state.is_moon() {
                                !ctx.state.immersive_open
                            } else {
                                !ctx.state.cinema_mode
                            };
                            ctx.state.set_cinema(open);
                        }
                        true
                    }
                    v if ctrl && v == VK_TAB.0 => {
                        if !repeat {
                            let next = if ctx.state.active_platform == ActivePlatform::AppleMusic {
                                ActivePlatform::Spotify
                            } else {
                                ActivePlatform::AppleMusic
                            };
                            ctx.state.switch_platform(next);
                        }
                        true
                    }
                    v if alt && v == VK_LEFT.0 => {
                        if !repeat {
                            ctx.state.navigate_back();
                        }
                        true
                    }
                    v if v == VK_MEDIA_NEXT_TRACK.0 || (ctrl && v == VK_RIGHT.0) => {
                        if !repeat { ctx.state.send_control("next", None); }
                        true
                    }
                    v if v == VK_MEDIA_PREV_TRACK.0 || (ctrl && v == VK_LEFT.0) => {
                        if !repeat { ctx.state.send_control("prev", None); }
                        true
                    }
                    v if v == VK_MEDIA_STOP.0 => {
                        if !repeat { ctx.state.send_control("pause", None); }
                        true
                    }
                    v if v == VK_LEFT.0 => {
                        let pos = (ctx.state.smooth_position_sec() - 5.0).max(0.0);
                        ctx.state.send_control("seek", Some(pos));
                        true
                    }
                    v if v == VK_RIGHT.0 => {
                        let pos = ctx.state.smooth_position_sec() + 5.0;
                        ctx.state.send_control("seek", Some(pos));
                        true
                    }
                    v if v == VK_UP.0 => {
                        ctx.state.set_volume(ctx.state.snap.volume + 0.05);
                        true
                    }
                    v if v == VK_DOWN.0 => {
                        ctx.state.set_volume(ctx.state.snap.volume - 0.05);
                        true
                    }
                    v if ctrl && v == b'B' as u16 && !ctx.is_mini
                        && !ctx.state.cinema_mode
                        && !(ctx.state.is_moon() && ctx.state.immersive_open) =>
                    {
                        if !repeat { ctx.state.toggle_sidebar(); }
                        true
                    }
                    v if ctrl && v == b'M' as u16 => {
                        if !repeat {
                            let on = !ctx.state.mini_mode;
                            ctx.state.set_mini_mode(on);
                        }
                        true
                    }
                    v if ctrl && (v == b'F' as u16 || v == b'K' as u16) => {
                        ctx.state.focus_search();
                        true
                    }
                    v if ctrl && v == b'L' as u16 => {
                        if !repeat {
                            let open = !ctx.state.immersive_open;
                            ctx.state.set_immersive(open);
                        }
                        true
                    }
                    v if !ctrl && !alt && v == b'Q' as u16 => {
                        if !repeat {
                            if ctx.state.immersive_open
                                && ctx.state.immersive_tab == ImmersiveTab::Queue
                            {
                                ctx.state.set_immersive(false);
                            } else {
                                ctx.state.set_immersive_tab(ImmersiveTab::Queue);
                                ctx.state.set_immersive(true);
                            }
                        }
                        true
                    }
                    v if !ctrl && v == b'S' as u16 => {
                        if !repeat {
                            let next = if ctx.state.snap.shuffle_mode > 0 { 0.0 } else { 1.0 };
                            ctx.state.send_control("shuffle", Some(next));
                        }
                        true
                    }
                    v if !ctrl && v == b'R' as u16 => {
                        if !repeat {
                            let next = ((ctx.state.snap.repeat_mode + 1) % 3) as f64;
                            ctx.state.send_control("repeat", Some(next));
                        }
                        true
                    }
                    v if !ctrl && v == b'M' as u16 => {
                        if !repeat { ctx.state.toggle_mute(); }
                        true
                    }
                    _ => false,
                };
                if handled {
                    ctx.dirty = true;
                    return LRESULT(0);
                }
            }


            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_SYSKEYDOWN => {
            ctx.dirty |= ctx.state.record_key.take().is_some();
            // Windows routes Alt+<key> through WM_SYSKEYDOWN; handle Alt+Left
            // for back navigation while forwarding Alt+F4 etc. to DefWindowProcW.
            let vk = wparam.0 as u16;
            let alt = (lparam.0 & (1 << 29)) != 0;
            let repeat = (lparam.0 >> 30) & 1 != 0;
            if alt && vk == VK_LEFT.0 && ctx.state.focused_input == InputField::None {
                if !repeat {
                    ctx.state.navigate_back();
                    ctx.dirty = true;
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_NYX_ACTIVATE => {
            show_main_window(ctx);
            LRESULT(0)
        }

        WM_SMTC_WAKE => LRESULT(0),

        WM_TRAYICON => {
            let ev = (lparam.0 & 0xffff) as u32;
            match ev {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => show_main_window(ctx),
                WM_RBUTTONUP => {
                    let (title, artist) = ctx
                        .state
                        .snap
                        .now_playing
                        .as_ref()
                        .map(|t| (t.title.clone(), t.artist.clone()))
                        .unwrap_or_default();
                    tray_popup::show_tray_popup(tray_popup::TrayPopupInfo {
                        main_hwnd: hwnd,
                        title,
                        artist,
                        playing: ctx.state.snap.playing,
                        is_light: ctx.state.settings.light_theme,
                        accent_rgb: ctx.state.accent_solid_cur,
                        cmd_show: TRAY_CMD_SHOW,
                        cmd_toggle: TRAY_CMD_TOGGLE,
                        cmd_next: TRAY_CMD_NEXT,
                        cmd_prev: TRAY_CMD_PREV,
                        cmd_quit: TRAY_CMD_QUIT,
                    });
                }
                _ => {}
            }
            LRESULT(0)
        }

        WM_COMMAND => {
            match wparam.0 & 0xffff {
                TRAY_CMD_SHOW => show_main_window(ctx),
                TRAY_CMD_TOGGLE => {
                    ctx.state.send_control("toggle", None);
                }
                TRAY_CMD_NEXT => {
                    ctx.state.send_control("next", None);
                }
                TRAY_CMD_PREV => {
                    ctx.state.send_control("prev", None);
                }
                TRAY_CMD_QUIT => {
                    remember_placement(ctx);
                    ctx.force_quit = true;
                    if ctx.state.snap.playing {
                        ctx.state.send_control("pause", None);
                    }
                    remove_tray_icon(hwnd);
                    let _ = DestroyWindow(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }

        WM_CLOSE => {
            remember_placement(ctx);
            if ctx.state.settings.close_to_tray && !ctx.force_quit {
                let _ = ShowWindow(hwnd, SW_HIDE);
                return LRESULT(0);
            }
            remove_tray_icon(hwnd);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }

        WM_DESTROY => {
            remember_placement(ctx);
            tray_popup::close_tray_popup();
            remove_tray_icon(hwnd);
            ctx.should_quit = true;
            PostQuitMessage(0);
            LRESULT(0)
        }

        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

struct FpsTracker {
    enabled: bool,
    log_path: PathBuf,
    win_start: Instant,
    last_frame: Option<Instant>,
    frames: u32,
    gap_sum_ms: f64,
    gap_max_ms: f64,
    ui_sum_ms: f64,
    d2d_sum_ms: f64,
    pres_sum_ms: f64,
    dwm_sum_ms: f64,
}

impl FpsTracker {
    fn new() -> Self {
        let enabled = std::env::var("NYX_FPS_LOG")
            .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            || std::env::args().any(|a| a == "--fps-log");
        let log_path = fps_log_path();
        if enabled {
            let _ = fs::write(&log_path, "=== Nyx Native 240Hz Telemetry ===\n");
        }
        Self {
            enabled,
            log_path,
            win_start: Instant::now(),
            last_frame: None,
            frames: 0,
            gap_sum_ms: 0.0,
            gap_max_ms: 0.0,
            ui_sum_ms: 0.0,
            d2d_sum_ms: 0.0,
            pres_sum_ms: 0.0,
            dwm_sum_ms: 0.0,
        }
    }

    fn record(&mut self, mode: &str, ui_ms: f64, d2d_ms: f64, pres_ms: f64, dwm_ms: f64) {
        if !self.enabled {
            return;
        }
        let now = Instant::now();
        if let Some(prev) = self.last_frame {
            let gap = now.duration_since(prev).as_secs_f64() * 1000.0;
            if gap < 250.0 {
                self.gap_sum_ms += gap;
                if gap > self.gap_max_ms {
                    self.gap_max_ms = gap;
                }
            }
        }
        self.last_frame = Some(now);
        self.frames += 1;
        self.ui_sum_ms += ui_ms;
        self.d2d_sum_ms += d2d_ms;
        self.pres_sum_ms += pres_ms;
        self.dwm_sum_ms += dwm_ms;

        let elapsed = now.duration_since(self.win_start).as_secs_f64();
        if elapsed >= 1.0 && self.frames > 0 {
            let n = self.frames as f64;
            let fps = n / elapsed;
            let avg_gap = if self.frames > 1 {
                self.gap_sum_ms / (self.frames - 1) as f64
            } else {
                0.0
            };
            if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&self.log_path) {
                let _ = writeln!(
                    f,
                    "mode={mode} fps={fps:.1} gap={avg_gap:.2}ms(max {:.2}) ui={:.2}ms d2d={:.2}ms pres={:.2}ms dwm={:.2}ms",
                    self.gap_max_ms,
                    self.ui_sum_ms / n,
                    self.d2d_sum_ms / n,
                    self.pres_sum_ms / n,
                    self.dwm_sum_ms / n,
                );
            }
            self.win_start = now;
            self.frames = 0;
            self.gap_sum_ms = 0.0;
            self.gap_max_ms = 0.0;
            self.ui_sum_ms = 0.0;
            self.d2d_sum_ms = 0.0;
            self.pres_sum_ms = 0.0;
            self.dwm_sum_ms = 0.0;
        }
    }
}

fn current_mode_label(state: &AppState) -> &'static str {
    if state.cinema_mode {
        "cinema"
    } else if state.immersive_open {
        "immersive"
    } else {
        match state.active_view {
            crate::state::ActiveView::Home => "home",
            crate::state::ActiveView::Discover => "discover",
            crate::state::ActiveView::Search => "search",
            crate::state::ActiveView::Detail => "detail",
            crate::state::ActiveView::Artist => "artist",
            crate::state::ActiveView::Settings => "settings",
            _ => "library",
        }
    }
}

fn main() {
    let start_in_tray = std::env::args().any(|a| a == desktop::TRAY_ARG);

    // 0. Single-instance lock: prevent opening multiple Nyx windows; instead wake & focus the running one!
    let instance_mutex: Option<HANDLE> = unsafe {
        match CreateMutexW(None, false, w!("Local\\NyxNativeSingleInstanceMutex")) {
            Ok(h) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    if !start_in_tray {
                        if let Ok(existing) = FindWindowW(w!("NyxNativeWindowClass"), PCWSTR::null())
                        {
                            let _ = AllowSetForegroundWindow(ASFW_ANY);
                            let _ =
                                PostMessageW(Some(existing), WM_NYX_ACTIVATE, WPARAM(0), LPARAM(0));
                        }
                    }
                    let _ = CloseHandle(h);
                    return;
                }
                Some(h)
            }
            Err(_) => None,
        }
    };

    // 1. Per-Monitor V2 DPI Awareness & 1ms OS timer resolution
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = timeBeginPeriod(1);
    }

    // 2. Process-wide COM Security MUST run BEFORE any D3D11/D2D/DComp/Win32 COM calls
    //    so MSIX AppContainer AMPLibraryAgent.exe can deliver reverse playback delegate callbacks!
    am_agent::init_process_com_security();
    am_api::init_storage_dir(app_data_dir());

    // 3. Background tokio runtime + Discord RPC
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            show_fatal_error(&format!("建立非同步執行環境失敗：\n{e}"));
            std::process::exit(1);
        }
    };
    let rpc = Arc::new(DiscordRpcState::spawn());

    // 4. Create Borderless DirectComposition Win32 Window
    let hinstance = match unsafe { GetModuleHandleW(None) } {
        Ok(h) => h,
        Err(e) => {
            show_fatal_error(&format!("取得程式模組控制代碼失敗：\n{e}"));
            std::process::exit(1);
        }
    };
    let class_name = w!("NyxNativeWindowClass");
    let icon = unsafe { LoadIconW(Some(hinstance.into()), PCWSTR(1 as *const u16)).ok() };
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW).ok() };

    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinstance.into(),
        hIcon: icon.unwrap_or_default(),
        hIconSm: icon.unwrap_or_default(),
        hCursor: cursor.unwrap_or_default(),
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe {
        RegisterClassExW(&wc);
        let taskbar_msg = RegisterWindowMessageW(w!("TaskbarCreated"));
        if taskbar_msg != 0 {
            TASKBAR_CREATED_MSG.store(taskbar_msg, std::sync::atomic::Ordering::Relaxed);
        }
    }

    let saved_window = settings::load_settings().window;
    let init = desktop::main_window_rect(saved_window);

    let style = WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU | WS_CLIPCHILDREN;
    let hwnd = match unsafe {
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP,
            class_name,
            w!("Nyx"),
            style,
            init.left,
            init.top,
            init.right - init.left,
            init.bottom - init.top,
            None,
            None,
            Some(hinstance.into()),
            None,
        )
    } {
        Ok(h) => h,
        Err(e) => {
            show_fatal_error(&format!("建立主視窗失敗：\n{e}"));
            std::process::exit(1);
        }
    };

    // Disable Windows 11 circular corner clipping so our Apple Continuous-Curvature Squircle owns the silhouette!
    unsafe {
        let pref = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const std::ffi::c_void,
            size_of::<windows::Win32::Graphics::Dwm::DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
    }

    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let dpr = if dpi >= 48 { dpi as f32 / 96.0 } else { 1.0 };
    let mut cr = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut cr);
    }
    let cw = (cr.right - cr.left).max(1) as u32;
    let ch = (cr.bottom - cr.top).max(1) as u32;

    let gpu = match GpuEngine::new(hwnd, cw, ch, dpr) {
        Ok(g) => g,
        Err(e) => {
            show_fatal_error(&format!(
                "初始化 GPU 渲染引擎失敗（Direct3D 11 硬體與 WARP 軟體回退皆無法建立）：\n{e}"
            ));
            std::process::exit(1);
        }
    };
    let mut app_state = AppState::new(rt.handle().clone(), rpc);
    app_state.init_smtc(hwnd, WM_SMTC_WAKE);
    if start_in_tray {
        app_state.load_startup_content_when_online();
    } else {
        app_state.load_startup_content();
    }
    desktop::repair_autostart();

    let mut ctx = Box::new(WindowCtx {
        hwnd,
        gpu,
        state: app_state,
        last_frame: UiFrame::default(),
        dpr,
        dirty: true,
        pending_resize: None,
        hover_hand: false,
        hover_ibeam: false,
        pending_sel: None,
        selecting_text: false,
        tracking_leave: false,
        force_quit: false,
        should_quit: false,
        tray_icon: None,
        drag_finishing: false,
        occluded_until: None,
        pending_high_surrogate: None,
        ime_disabled: false,
        maximize_on_show: saved_window.is_some_and(|p| p.maximized),
        is_mini: false,
    });

    if let Some(ic) = icon.or_else(|| unsafe {
        LoadIconW(None, windows::Win32::UI::WindowsAndMessaging::IDI_APPLICATION).ok()
    }) {
        ctx.tray_icon = Some(ic);
        add_tray_icon(hwnd, ic);
    }

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *ctx as *mut WindowCtx) as isize);
    }

    // Render first frame before showing window so there is ZERO white/black startup flash!
    {
        let is_max = unsafe { IsZoomed(hwnd).as_bool() };
        let first_frame = ui::render_frame(&mut ctx.gpu, &mut ctx.state, is_max);
        ctx.last_frame = first_frame;
        let _ = ctx.gpu.present(false);
        ctx.dirty = false;
    }

    if !start_in_tray {
        show_main_window(&mut ctx);
    }

    let mut fps_tracker = FpsTracker::new();
    let mut msg = MSG::default();

    let mut floating = floating::FloatingLyrics::default();
    let mut clock = pacing::FrameClock::default();

    // 5. Native 240Hz DwmFlush VSync Event & Render Loop (0% idle CPU when paused)
    loop {
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == windows::Win32::UI::WindowsAndMessaging::WM_QUIT {
                    ctx.should_quit = true;
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if ctx.should_quit {
            break;
        }
        sync_ime(&mut ctx);

        if let Some((rw, rh)) = ctx.pending_resize.take() {
            if ctx.gpu.resize(rw, rh, ctx.dpr).is_err() {
                // Keep for retry next iteration (old size was restored in
                // gpu::resize); brief wait below avoids a busy spin.
                ctx.pending_resize = Some((rw, rh));
                unsafe {
                    let _ =
                        MsgWaitForMultipleObjectsEx(None, 50, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                }
            }
            ctx.dirty = true;
        }

        if ctx.state.mini_mode != ctx.is_mini {
            apply_mini_mode(&mut ctx);
        }

        let poll_dirty = ctx.state.poll_updates() | ctx.state.step_sleep_timer();
        ctx.dirty |= ctx.state.check_selection();
        ctx.dirty |= floating.sync(hwnd, &mut ctx.gpu, &mut ctx.state);
        if ctx.gpu.is_lost() {
            rebuild_gpu(&mut ctx);
            floating.reset();
        }
        if ctx.state.request_quit_for_update {
            ctx.state.request_quit_for_update = false;
            ctx.force_quit = true;
            remove_tray_icon(hwnd);
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            break;
        }
        let occluded = ctx
            .occluded_until
            .is_some_and(|until| Instant::now() < until);
        let hidden_or_min = occluded
            || unsafe { !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() };
        ctx.dirty |= poll_dirty;
        if !hidden_or_min {
            ctx.dirty |= ctx.state.step_animations();
        }

        let wants_frame = !hidden_or_min && ctx.dirty;
        let now = Instant::now();
        if wants_frame && clock.due_in(now).is_zero() {
            ctx.dirty = false;
            clock.drawn(now, pacing::interval(ctx.state.settings.frame_rate));
            // Pace to the swap chain (max 1 queued frame) before rendering,
            // for dirty frames too — not just animations.
            ctx.gpu.wait_frame_latency();
            let is_max = unsafe { IsZoomed(hwnd).as_bool() };
            let t0 = Instant::now();
            let frame = ui::render_frame(&mut ctx.gpu, &mut ctx.state, is_max);
            ctx.last_frame = frame;
            let ui_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let (d2d_ms, pres_ms, device_lost, occluded) = ctx.gpu.present(true);
            if occluded {
                ctx.occluded_until = Some(Instant::now() + Duration::from_millis(250));
            }
            if device_lost {
                rebuild_gpu(&mut ctx);
                floating.reset();
            }
            fps_tracker.record(current_mode_label(&ctx.state), ui_ms, d2d_ms, pres_ms, 0.0);
        } else {
            // Truly idle or playing in background tray: block in OS kernel -> 0% GPU & ~0% CPU!
            let idle = Duration::from_millis(if hidden_or_min { 200 } else { 50 });
            let now = Instant::now();
            let next_main = if wants_frame { clock.due_in(now) } else { Duration::MAX };
            let wait = idle.min(next_main).min(floating.next_draw_in(&ctx.state, now));
            let wait_ms = wait.as_micros().div_ceil(1000) as u32;
            unsafe {
                let _ = MsgWaitForMultipleObjectsEx(None, wait_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
    }

    ctx.state.shutdown_smtc();
    spotify_soloist::shutdown();
    spotify_player::shutdown();
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = timeEndPeriod(1);
        if let Some(h) = instance_mutex {
            let _ = CloseHandle(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_method_comes_back_after_being_switched_off() {
        unsafe {
            let hwnd = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("ime"),
                WS_POPUP,
                0,
                0,
                10,
                10,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let has_ime = || {
                let himc = ImmGetContext(hwnd);
                let found = !himc.is_null();
                if found {
                    let _ = ImmReleaseContext(hwnd, himc);
                }
                found
            };
            let at_start = has_ime();
            for _ in 0..2 {
                set_ime_enabled(hwnd, false);
                assert!(!has_ime());
                set_ime_enabled(hwnd, true);
                assert_eq!(has_ime(), at_start);
            }
            let _ = DestroyWindow(hwnd);
        }
    }
}
