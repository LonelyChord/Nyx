// AMPLibraryAgent version detection and playback command table compatibility.
// The command numbers moved in 1.1792 and again in 1.1795.15106.

#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::fmt;

pub const MODERN_MIN_PACKAGE_VERSION: QuadVersion = QuadVersion(1, 1792, 0, 0);
/// First build known to use the later numbers.
pub const SHIFTED_MIN_PACKAGE_VERSION: QuadVersion = QuadVersion(1, 1795, 15106, 0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct QuadVersion(pub u16, pub u16, pub u16, pub u16);

impl QuadVersion {
    pub fn parse(raw: &str) -> Option<Self> {
        let mut parts = raw.trim().split('.');
        let a = parts.next()?.parse::<u16>().ok()?;
        let b = parts.next()?.parse::<u16>().ok()?;
        let c = parts.next()?.parse::<u16>().ok()?;
        let d = parts.next()?.parse::<u16>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self(a, b, c, d))
    }
}

impl fmt::Display for QuadVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}.{}", self.0, self.1, self.2, self.3)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackCommandTable {
    pub start_or_queue_playback: u32,
    pub play: u32,
    pub pause: u32,
    pub stop: u32,
    pub skip_previous: u32,
    pub skip_next: u32,
    pub set_shuffle_mode: u32,
    pub set_repeat_mode: u32,
    pub set_position: u32,
    pub set_position_with_confirmation: u32,
    pub set_volume: u32,
    pub get_lyrics: u32,
    pub get_play_queue_state: u32,
    pub get_prefs: u32,
    pub set_prefs: u32,
}

impl PlaybackCommandTable {
    pub const LEGACY_PRE_11792: Self = Self {
        start_or_queue_playback: 5000,
        play: 5001,
        pause: 5002,
        stop: 5003,
        skip_previous: 5006,
        skip_next: 5007,
        set_shuffle_mode: 5008,
        set_repeat_mode: 5009,
        set_position: 5010,
        set_position_with_confirmation: 5011,
        set_volume: 5013,
        get_lyrics: 5023,
        get_play_queue_state: 5025,
        get_prefs: 5031,
        set_prefs: 5032,
    };

    pub const MODERN_11792_PLUS: Self = Self {
        start_or_queue_playback: 5000,
        play: 5001,
        pause: 5002,
        stop: 5003,
        skip_previous: 5006,
        skip_next: 5007,
        set_shuffle_mode: 5008,
        set_repeat_mode: 5009,
        set_position: 5010,
        set_position_with_confirmation: 5011,
        set_volume: 5013,
        get_lyrics: 5028,
        get_play_queue_state: 5030,
        get_prefs: 5036,
        set_prefs: 5037,
    };

    pub const SHIFTED_11795_PLUS: Self = Self {
        start_or_queue_playback: 5000,
        play: 5001,
        pause: 5002,
        stop: 5003,
        skip_previous: 5006,
        skip_next: 5007,
        set_shuffle_mode: 5008,
        set_repeat_mode: 5009,
        set_position: 5010,
        set_position_with_confirmation: 5011,
        set_volume: 5015,
        get_lyrics: 5029,
        get_play_queue_state: 5031,
        get_prefs: 5037,
        set_prefs: 5038,
    };

    /// Every table, in the order to try when the expected one does not answer.
    pub const ALL: [Self; 3] = [
        Self::MODERN_11792_PLUS,
        Self::SHIFTED_11795_PLUS,
        Self::LEGACY_PRE_11792,
    ];
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AmpInstallInfo {
    pub installed: bool,
    pub package_version: Option<String>,
    pub profile: String,
    pub cmd_table: PlaybackCommandTable,
}

/// Inspects the running `AMPLibraryAgent.exe` executable path (or WindowsApps registry) to
/// pick the right command table profile.
pub fn detect_install_info(agent_pid: Option<u32>) -> AmpInstallInfo {
    let ver = agent_pid
        .and_then(extract_package_version_from_pid)
        .or_else(detect_package_version_from_windowsapps);

    match ver {
        Some(v) if v < MODERN_MIN_PACKAGE_VERSION => AmpInstallInfo {
            installed: true,
            package_version: Some(v.to_string()),
            profile: "LegacyPre11792".to_string(),
            cmd_table: PlaybackCommandTable::LEGACY_PRE_11792,
        },
        Some(v) if v >= SHIFTED_MIN_PACKAGE_VERSION => AmpInstallInfo {
            installed: true,
            package_version: Some(v.to_string()),
            profile: "Shifted11795Plus".to_string(),
            cmd_table: PlaybackCommandTable::SHIFTED_11795_PLUS,
        },
        Some(v) => AmpInstallInfo {
            installed: true,
            package_version: Some(v.to_string()),
            profile: "Modern11792Plus".to_string(),
            cmd_table: PlaybackCommandTable::MODERN_11792_PLUS,
        },
        None => AmpInstallInfo {
            installed: agent_pid.is_some(),
            package_version: None,
            profile: "Modern11792Plus".to_string(),
            cmd_table: PlaybackCommandTable::MODERN_11792_PLUS,
        },
    }
}

fn parse_version_from_path_str(path: &str) -> Option<QuadVersion> {
    const PREFIX: &str = "AppleInc.AppleMusicWin_";
    let idx = path.find(PREFIX)?;
    let rest = &path[idx + PREFIX.len()..];
    let ver_str = rest.split('_').next()?;
    QuadVersion::parse(ver_str)
}

#[cfg(target_os = "windows")]
fn extract_package_version_from_pid(pid: u32) -> Option<QuadVersion> {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn QueryFullProcessImageNameW(
            h_process: *mut c_void,
            flags: u32,
            exe_name: *mut u16,
            size: *mut u32,
        ) -> i32;
        fn CloseHandle(h: *mut c_void) -> i32;
    }

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        let _ = CloseHandle(h);
        if ok == 0 || len == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        parse_version_from_path_str(&path)
    }
}

#[cfg(not(target_os = "windows"))]
fn extract_package_version_from_pid(_pid: u32) -> Option<QuadVersion> {
    None
}

#[cfg(target_os = "windows")]
fn detect_package_version_from_windowsapps() -> Option<QuadVersion> {
    // Check AppX package registration in HKCU Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages
    // or fallback to scanning %LOCALAPPDATA%\Packages\AppleInc.AppleMusicWin_*
    use std::ffi::c_void;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            hkey: isize,
            subkey: *const u16,
            options: u32,
            sam: u32,
            result: *mut isize,
        ) -> i32;
        fn RegEnumKeyExW(
            hkey: isize,
            index: u32,
            name: *mut u16,
            name_len: *mut u32,
            reserved: *mut u32,
            class: *mut u16,
            class_len: *mut u32,
            last_write: *mut c_void,
        ) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }

    const HKEY_CURRENT_USER: isize = -2147483647i32 as isize;
    const KEY_READ: u32 = 0x20019;
    let subkey: Vec<u16> =
        "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages\0"
            .encode_utf16()
            .collect();

    let mut best: Option<QuadVersion> = None;
    unsafe {
        let mut hkey: isize = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) == 0 {
            let mut idx = 0u32;
            let mut buf = [0u16; 260];
            loop {
                let mut len = buf.len() as u32;
                let rc = RegEnumKeyExW(
                    hkey,
                    idx,
                    buf.as_mut_ptr(),
                    &mut len,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
                if rc != 0 {
                    break;
                }
                idx += 1;
                let name = String::from_utf16_lossy(&buf[..len as usize]);
                if let Some(v) = parse_version_from_path_str(&name) {
                    if best.map_or(true, |b| v > b) {
                        best = Some(v);
                    }
                }
            }
            let _ = RegCloseKey(hkey);
        }
    }
    best
}

#[cfg(not(target_os = "windows"))]
fn detect_package_version_from_windowsapps() -> Option<QuadVersion> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_builds_sort_after_the_renumbering() {
        let old = QuadVersion::parse("1.1795.14598.0").unwrap();
        let new = QuadVersion::parse("1.1795.15106.0").unwrap();
        assert!(old >= MODERN_MIN_PACKAGE_VERSION && old < SHIFTED_MIN_PACKAGE_VERSION);
        assert!(new >= SHIFTED_MIN_PACKAGE_VERSION);
    }
}
