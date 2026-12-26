// Windows shell integration: system theme, starting with Windows, and window placement.

use crate::settings::WindowPlacement;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromRect, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY,
    RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};

/// Passed when Windows starts Nyx at sign-in: stay in the tray.
pub const TRAY_ARG: &str = "--tray";

/// Default and smallest size of the main window, in DIPs.
pub const DEFAULT_SIZE: (f32, f32) = (1280.0, 840.0);
pub const MIN_SIZE: (f32, f32) = (960.0, 660.0);

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where Task Manager records which startup apps the user switched off.
const APPROVED_KEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const RUN_VALUE: PCWSTR = w!("Nyx");

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Whether Windows is set to light apps. `None` when the setting cannot be read.
pub fn system_uses_light_theme() -> Option<bool> {
    let mut value = 0u32;
    let mut size = 4u32;
    let res = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    (res == ERROR_SUCCESS).then_some(value != 0)
}

// ---- Starting with Windows ----

fn run_command() -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let res = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            RUN_VALUE,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    };
    if res != ERROR_SUCCESS {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// The program named by a `"C:\path\nyx-native.exe" --tray` command.
fn command_exe(command: &str) -> PathBuf {
    let c = command.trim();
    let exe = match c.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        None => c.split(" --").next().unwrap_or(c),
    };
    PathBuf::from(exe.trim())
}

fn tray_command(exe: &Path) -> String {
    format!("\"{}\" {TRAY_ARG}", exe.display())
}

fn switched_off_in_task_manager() -> bool {
    let mut buf = [0u8; 32];
    let mut size = buf.len() as u32;
    let res = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            APPROVED_KEY,
            RUN_VALUE,
            RRF_RT_REG_BINARY,
            None,
            Some(buf.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    };
    // An odd first byte means disabled.
    res == ERROR_SUCCESS && size > 0 && buf[0] & 1 == 1
}

fn write_run_command(command: &str) -> Result<(), String> {
    let data = wide(command);
    let res = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            RUN_VALUE,
            REG_SZ.0,
            Some(data.as_ptr() as *const c_void),
            std::mem::size_of_val(&data[..]) as u32,
        )
    };
    res.ok().map_err(|e| e.message())
}

pub fn autostart_enabled() -> bool {
    run_command().is_some() && !switched_off_in_task_manager()
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        write_run_command(&tray_command(&exe))?;
        // Otherwise an earlier "disabled" in Task Manager would still win.
        let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED_KEY, RUN_VALUE) };
        return Ok(());
    }
    let res = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE) };
    if res == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    res.ok().map_err(|e| e.message())
}

/// Nyx is a portable app: after its folder moves, point the startup entry at the new place.
pub fn repair_autostart() {
    let Some(command) = run_command() else { return };
    if command_exe(&command).exists() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = write_run_command(&tray_command(&exe));
    }
}

// ---- Window placement ----

fn work_area(monitor: HMONITOR) -> RECT {
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GetMonitorInfoW(monitor, &mut mi);
    }
    mi.rcWork
}

fn monitor_dpi(monitor: HMONITOR) -> u32 {
    let (mut x, mut y) = (0u32, 0u32);
    match unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) } {
        Ok(()) if x >= 48 => x,
        _ => 96,
    }
}

/// Moves and shrinks `r` so that all of it lies inside `work`, but never below `min`.
pub fn fit_rect(r: RECT, work: RECT, min: (i32, i32)) -> RECT {
    let w = (r.right - r.left).min(work.right - work.left).max(min.0);
    let h = (r.bottom - r.top).min(work.bottom - work.top).max(min.1);
    let left = r.left.min(work.right - w).max(work.left);
    let top = r.top.min(work.bottom - h).max(work.top);
    RECT { left, top, right: left + w, bottom: top + h }
}

fn scaled_min(dpi: u32) -> (i32, i32) {
    let s = dpi as f32 / 96.0;
    ((MIN_SIZE.0 * s).round() as i32, (MIN_SIZE.1 * s).round() as i32)
}

/// Screen rectangle for the main window: where it was, or centred on the primary monitor.
pub fn main_window_rect(saved: Option<WindowPlacement>) -> RECT {
    if let Some(p) = saved.filter(|p| p.w > 0 && p.h > 0 && p.dpi >= 48) {
        let r = RECT { left: p.x, top: p.y, right: p.x + p.w, bottom: p.y + p.h };
        let mon = unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST) };
        let dpi = monitor_dpi(mon);
        // Keep the apparent size if the display's scale was changed meanwhile.
        let scale = dpi as f32 / p.dpi as f32;
        let r = RECT {
            right: p.x + (p.w as f32 * scale).round() as i32,
            bottom: p.y + (p.h as f32 * scale).round() as i32,
            ..r
        };
        return fit_rect(r, work_area(mon), scaled_min(dpi));
    }
    let mon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    let work = work_area(mon);
    let dpi = monitor_dpi(mon);
    let s = dpi as f32 / 96.0;
    let min = scaled_min(dpi);
    let w = ((DEFAULT_SIZE.0 * s).round() as i32).min(work.right - work.left - 40).max(min.0);
    let h = ((DEFAULT_SIZE.1 * s).round() as i32).min(work.bottom - work.top - 40).max(min.1);
    let left = work.left + (work.right - work.left - w) / 2;
    let top = work.top + (work.bottom - work.top - h) / 2;
    RECT { left, top, right: left + w, bottom: top + h }
}

/// Screen rectangle for the mini player of `size` DIPs: where it was, or the bottom right
/// corner of the monitor showing `near`.
pub fn mini_window_rect(saved: Option<(i32, i32)>, near: RECT, size: (f32, f32)) -> RECT {
    let anchor = match saved {
        Some((x, y)) => RECT { left: x, top: y, right: x + 1, bottom: y + 1 },
        None => near,
    };
    let mon = unsafe { MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST) };
    let work = work_area(mon);
    let s = monitor_dpi(mon) as f32 / 96.0;
    let (w, h) = ((size.0 * s).round() as i32, (size.1 * s).round() as i32);
    let margin = (24.0 * s).round() as i32;
    let (left, top) =
        saved.unwrap_or((work.right - w - margin, work.bottom - h - margin));
    fit_rect(RECT { left, top, right: left + w, bottom: top + h }, work, (w, h))
}

/// Pixels per DIP on the monitor that shows most of `hwnd`.
pub fn window_scale(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd) }.max(48) as f32 / 96.0
}

/// Screen rectangle for the desktop lyrics, `height` DIPs high: where they were, or above the
/// lower edge of the monitor showing `near`.
pub fn caption_rect(saved: Option<(i32, i32)>, near: RECT, height: f32) -> RECT {
    let anchor = match saved {
        Some((x, y)) => RECT { left: x, top: y, right: x + 420, bottom: y + height as i32 },
        None => near,
    };
    let mon = unsafe { MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST) };
    let work = work_area(mon);
    let s = monitor_dpi(mon) as f32 / 96.0;
    let room = (work.right - work.left) as f32 / s;
    let width = (room * 0.55).clamp(420.0, 860.0).min(room);
    let (w, h) = ((width * s).round() as i32, (height * s).round() as i32);
    let (left, top) = saved.unwrap_or((
        work.left + (work.right - work.left - w) / 2,
        work.bottom - h - (48.0 * s).round() as i32,
    ));
    fit_rect(RECT { left, top, right: left + w, bottom: top + h }, work, (0, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: RECT = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };

    fn rect(left: i32, top: i32, w: i32, h: i32) -> RECT {
        RECT { left, top, right: left + w, bottom: top + h }
    }

    #[test]
    fn a_window_that_fits_stays_where_it_was() {
        let r = rect(100, 80, 1280, 840);
        assert_eq!(fit_rect(r, WORK, (960, 660)), r);
    }

    #[test]
    fn a_window_from_a_missing_monitor_comes_back_into_view() {
        assert_eq!(fit_rect(rect(2500, -900, 1280, 840), WORK, (960, 660)), rect(640, 0, 1280, 840));
        assert_eq!(fit_rect(rect(-3000, 5000, 1280, 840), WORK, (960, 660)), rect(0, 200, 1280, 840));
    }

    #[test]
    fn an_oversized_window_shrinks_but_not_below_the_minimum() {
        assert_eq!(fit_rect(rect(0, 0, 3000, 2000), WORK, (960, 660)), rect(0, 0, 1920, 1040));
        let small = rect(0, 0, 800, 600);
        assert_eq!(fit_rect(rect(50, 50, 1200, 900), small, (960, 660)), rect(0, 0, 960, 660));
    }

    #[test]
    fn startup_command_round_trips_paths_with_spaces() {
        let exe = Path::new(r"D:\My Apps\Nyx\nyx-native.exe");
        assert_eq!(command_exe(&tray_command(exe)), exe);
        assert_eq!(command_exe(r"C:\Nyx\nyx-native.exe --tray"), Path::new(r"C:\Nyx\nyx-native.exe"));
    }
}
