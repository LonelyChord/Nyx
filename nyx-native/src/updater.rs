// Native GitHub Releases Auto-Updater for Nyx Native.
// Checks `LonelyChord/Nyx` releases for `native-v*` tags, streams portable zip updates
// with live progress, and performs a safe atomic swap + automatic relaunch on Windows.

#![allow(dead_code)]

use once_cell::sync::Lazy;
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

pub const REPO_OWNER: &str = "LonelyChord";
pub const REPO_NAME: &str = "Nyx";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static HTTP: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .connect_timeout(Duration::from_secs(10))
        .user_agent(format!("NyxNative/{CURRENT_VERSION}"))
        .build()
        .unwrap_or_default()
});

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub version: String,
    pub tag: String,
    pub release_url: String,
    pub download_url: String,
    pub asset_name: String,
    pub notes: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug)]
pub enum UpdateCheckResult {
    UpToDate {
        current: String,
        latest_tag: Option<String>,
    },
    Available(UpdateInfo),
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let s = raw
        .trim()
        .trim_start_matches("native-v")
        .trim_start_matches("nyx-native-v")
        .trim_start_matches('v');
    let core = s.split(['-', '+']).next().unwrap_or(s);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(candidate_tag: &str, current_ver: &str) -> bool {
    match (parse_semver(candidate_tag), parse_semver(current_ver)) {
        (Some(cand), Some(cur)) => cand > cur,
        _ => false,
    }
}

fn is_native_release_tag(tag: &str) -> bool {
    tag.starts_with("native-v") || tag.starts_with("nyx-native-v")
}

/// Checks GitHub Releases for the latest `native-v*` release with a Windows zip asset.
pub async fn check_for_updates() -> Result<UpdateCheckResult, String> {
    let url = format!(
        "https://api.github.com/repos/{REPO_OWNER}/{REPO_NAME}/releases?per_page=20"
    );
    let resp = HTTP
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("無法連線至 GitHub 檢查更新：{e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "GitHub API 回應錯誤 (HTTP {})",
            resp.status().as_u16()
        ));
    }

    let list: Value = resp
        .json()
        .await
        .map_err(|e| format!("解析更新資訊失敗：{e}"))?;
    let arr = list
        .as_array()
        .ok_or_else(|| "GitHub Releases 回傳格式異常".to_string())?;

    let mut best: Option<((u64, u64, u64), UpdateInfo)> = None;
    for rel in arr {
        if rel.get("draft").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let tag = rel
            .get("tag_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if !is_native_release_tag(tag) {
            continue;
        }
        let Some(ver_tuple) = parse_semver(tag) else {
            continue;
        };

        let assets = rel
            .get("assets")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let chosen_asset = assets.iter().find(|a| {
            let name = a.get("name").and_then(Value::as_str).unwrap_or("");
            name.ends_with(".zip") && name.to_ascii_lowercase().contains("native")
        }).or_else(|| {
            assets.iter().find(|a| {
                a.get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .ends_with(".zip")
            })
        });

        let Some(asset) = chosen_asset else {
            continue;
        };
        let download_url = asset
            .get("browser_download_url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if download_url.is_empty() {
            continue;
        }
        let asset_name = asset
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("nyx-native-update.zip")
            .to_string();
        let size_bytes = asset.get("size").and_then(Value::as_u64).unwrap_or(0);
        let release_url = rel
            .get("html_url")
            .and_then(Value::as_str)
            .unwrap_or("https://github.com/LonelyChord/Nyx/releases")
            .to_string();
        let notes = rel
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or("")
            .lines()
            .take(6)
            .collect::<Vec<_>>()
            .join("\n");

        let info = UpdateInfo {
            version: format!("{}.{}.{}", ver_tuple.0, ver_tuple.1, ver_tuple.2),
            tag: tag.to_string(),
            release_url,
            download_url,
            asset_name,
            notes,
            size_bytes,
        };

        let take = match best {
            None => true,
            Some((prev_v, _)) => ver_tuple > prev_v,
        };
        if take {
            best = Some((ver_tuple, info));
        }
    }

    let Some((_, latest)) = best else {
        return Ok(UpdateCheckResult::UpToDate {
            current: CURRENT_VERSION.to_string(),
            latest_tag: None,
        });
    };

    if is_newer_version(&latest.tag, CURRENT_VERSION) {
        Ok(UpdateCheckResult::Available(latest))
    } else {
        Ok(UpdateCheckResult::UpToDate {
            current: CURRENT_VERSION.to_string(),
            latest_tag: Some(latest.tag),
        })
    }
}

fn updates_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Nyx").join("updates");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Downloads the release zip with progress callbacks, extracts it to staging,
/// spawns a detached Windows updater helper script that waits for this PID to exit,
/// replaces `nyx-native.exe` + `amp_proxy.dll`, and relaunches Nyx automatically!
pub async fn download_and_prepare_update<F>(
    info: UpdateInfo,
    mut on_progress: F,
) -> Result<(), String>
where
    F: FnMut(f32) + Send,
{
    let cur_exe = std::env::current_exe()
        .map_err(|e| format!("無法取得目前執行檔路徑：{e}"))?;
    let install_dir = cur_exe
        .parent()
        .ok_or_else(|| "無法取得安裝目錄".to_string())?
        .to_path_buf();

    let dir = updates_dir();
    let zip_path = dir.join(&info.asset_name);
    let stage_dir = dir.join("staging");
    let _ = fs::remove_dir_all(&stage_dir);
    let _ = fs::create_dir_all(&stage_dir);

    on_progress(0.02);
    let mut resp = HTTP
        .get(&info.download_url)
        .send()
        .await
        .map_err(|e| format!("下載更新檔失敗：{e}"))?;

    if !resp.status().is_success() {
        return Err(format!("下載失敗 (HTTP {})", resp.status().as_u16()));
    }

    let total = resp.content_length().unwrap_or(info.size_bytes).max(1);
    let mut file = fs::File::create(&zip_path)
        .map_err(|e| format!("建立暫存更新檔失敗：{e}"))?;
    let mut downloaded = 0u64;
    let mut last_reported = 0.0f32;

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("下載中斷：{e}"))?
    {
        file.write_all(&chunk)
            .map_err(|e| format!("寫入更新檔失敗：{e}"))?;
        downloaded += chunk.len() as u64;
        let frac = ((downloaded as f64 / total as f64) as f32).clamp(0.02, 0.92);
        if frac - last_reported >= 0.02 {
            last_reported = frac;
            on_progress(frac);
        }
    }
    file.flush().ok();
    drop(file);
    on_progress(0.94);

    // Extract zip via built-in Windows PowerShell Expand-Archive (hidden window)
    let zp = zip_path.to_string_lossy().replace('\'', "''");
    let sd = stage_dir.to_string_lossy().replace('\'', "''");
    let ps_cmd = format!(
        "Expand-Archive -LiteralPath '{zp}' -DestinationPath '{sd}' -Force"
    );
    let status = tokio::task::spawn_blocking(move || {
        Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &ps_cmd,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
    })
    .await
    .map_err(|e| format!("解壓縮執行失敗：{e}"))?
    .map_err(|e| format!("啟動解壓縮失敗：{e}"))?;

    if !status.success() {
        return Err("解壓縮更新檔失敗，請手動前往 GitHub 下載".to_string());
    }

    // Locate extracted nyx-native.exe (either directly in stage_dir or one folder deeper)
    let mut src_dir = stage_dir.clone();
    if !src_dir.join("nyx-native.exe").exists() {
        if let Ok(entries) = fs::read_dir(&stage_dir) {
            for ent in entries.flatten() {
                if ent.path().is_dir() && ent.path().join("nyx-native.exe").exists() {
                    src_dir = ent.path();
                    break;
                }
            }
        }
    }
    if !src_dir.join("nyx-native.exe").exists() {
        return Err("更新壓縮檔中找不到 nyx-native.exe".to_string());
    }

    on_progress(0.98);

    // Write detached atomic-swap batch script
    let pid = std::process::id();
    let script_path = dir.join("apply_update.cmd");
    let exe_name = cur_exe
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("nyx-native.exe");
    let src_str = src_dir.to_string_lossy();
    let dst_str = install_dir.to_string_lossy();
    let zip_str = zip_path.to_string_lossy();
    let stg_str = stage_dir.to_string_lossy();

    let script = format!(
        "@echo off\r\n\
         chcp 65001 >nul\r\n\
         setlocal\r\n\
         set \"PID={pid}\"\r\n\
         :waitloop\r\n\
         tasklist /FI \"PID eq %PID%\" 2>NUL | find /I \"%PID%\" >NUL\r\n\
         if not errorlevel 1 (\r\n\
           ping -n 2 127.0.0.1 >nul\r\n\
           goto waitloop\r\n\
         )\r\n\
         ping -n 2 127.0.0.1 >nul\r\n\
         copy /Y \"{src_str}\\nyx-native.exe\" \"{dst_str}\\{exe_name}\" >nul\r\n\
         if exist \"{src_str}\\amp_proxy.dll\" copy /Y \"{src_str}\\amp_proxy.dll\" \"{dst_str}\\amp_proxy.dll\" >nul\r\n\
         start \"\" /D \"{dst_str}\" \"{dst_str}\\{exe_name}\"\r\n\
         rmdir /S /Q \"{stg_str}\" >nul 2>&1\r\n\
         del /F /Q \"{zip_str}\" >nul 2>&1\r\n\
         del /F /Q \"%~f0\" >nul 2>&1\r\n"
    );
    fs::write(&script_path, script.as_bytes())
        .map_err(|e| format!("建立更新腳本失敗：{e}"))?;

    // Launch helper detached (no console window)
    Command::new("cmd.exe")
        .args(["/C", &script_path.to_string_lossy()])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("啟動更新安裝程序失敗：{e}"))?;

    on_progress(1.0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_comparison() {
        assert_eq!(parse_semver("native-v0.4.0"), Some((0, 4, 0)));
        assert_eq!(parse_semver("native-v1.2.3-beta.1"), Some((1, 2, 3)));
        assert!(is_newer_version("native-v0.4.1", "0.4.0"));
        assert!(is_newer_version("native-v0.5.0", "0.4.9"));
        assert!(!is_newer_version("native-v0.4.0", "0.4.0"));
        assert!(!is_newer_version("native-v0.3.9", "0.4.0"));
        assert!(is_native_release_tag("native-v0.4.0"));
        assert!(!is_native_release_tag("v0.3.12"));
    }
}
