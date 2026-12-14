// Official Spotify Soloist (v2.0+) Headless Native Audio Engine Integration for Nyx Native.
// Zero Chromium / zero WebView2 — spawns official `soloist.exe` hidden in background with WASAPI
// 24-bit/44.1kHz Lossless playback, auto-downloads / auto-refreshes expired 90-day builds from
// Spotify's CDN, and communicates over loopback JSON WebSocket (`--ws 127.0.0.1:0`).

#![allow(dead_code)]

use crate::am_agent::AgentTrack;
use crate::spotify_api::{SpotifyDevice, SpotifyPlaybackState};
use futures_util::{SinkExt, StreamExt};
use once_cell::sync::Lazy;
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message as WsMessage;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const SOLOIST_DOWNLOAD_URL: &str =
    "https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip";
pub const SOLOIST_DASHBOARD_URL: &str = "https://developer.spotify.com/dashboard";
pub const SOLOIST_DEVICE_NAME: &str = "Nyx (PC)";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SoloistStatus {
    NotConfigured,
    Stopped,
    Downloading,
    Starting,
    WaitingPair,
    Ready,
    Error(String),
}

struct SoloistInner {
    gen: u64,
    status: SoloistStatus,
    child: Option<Child>,
    ws_tx: Option<mpsc::UnboundedSender<String>>,
    task: Option<JoinHandle<()>>,
}

static STATE: Lazy<Mutex<SoloistInner>> = Lazy::new(|| {
    Mutex::new(SoloistInner {
        gen: 0,
        status: SoloistStatus::NotConfigured,
        child: None,
        ws_tx: None,
        task: None,
    })
});

struct LiveAnchor {
    snap: SpotifyPlaybackState,
    upcoming: Vec<AgentTrack>,
    anchor_pos_sec: f64,
    anchor_at: Instant,
    anchor_speed: f64,
}

impl LiveAnchor {
    fn new() -> Self {
        Self {
            snap: SpotifyPlaybackState::default(),
            upcoming: Vec::new(),
            anchor_pos_sec: 0.0,
            anchor_at: Instant::now(),
            anchor_speed: 0.0,
        }
    }

    fn current_pos_sec(&self) -> f64 {
        let raw = self.anchor_pos_sec + self.anchor_at.elapsed().as_secs_f64() * self.anchor_speed;
        if self.snap.duration_sec > 0.0 {
            raw.clamp(0.0, self.snap.duration_sec)
        } else {
            raw.max(0.0)
        }
    }

    fn set_anchor(&mut self, pos_ms: f64, timestamp_ms: Option<f64>, speed: f64) {
        let mut adjusted_ms = pos_ms;
        if let Some(ts) = timestamp_ms.filter(|t| *t > 1_000_000_000_000.0) {
            let now_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs_f64() * 1000.0)
                .unwrap_or(ts);
            let delta = now_ms - ts;
            // Only apply clock drift compensation when wall clocks agree within ±15s
            if delta.abs() < 15_000.0 {
                adjusted_ms += delta * speed;
            }
        }
        let sec = (adjusted_ms / 1000.0).max(0.0);
        self.anchor_pos_sec = if self.snap.duration_sec > 0.0 {
            sec.min(self.snap.duration_sec)
        } else {
            sec
        };
        self.anchor_at = Instant::now();
        self.anchor_speed = speed;
        self.snap.position_sec = self.anchor_pos_sec;
    }

    fn rebuild_queue(&mut self) {
        let mut q = Vec::with_capacity(self.upcoming.len() + 1);
        let cur_id = self
            .snap
            .now_playing
            .as_ref()
            .map(|t| t.id.clone())
            .unwrap_or_default();
        if let Some(ref cur) = self.snap.now_playing {
            q.push(cur.clone());
        }
        for (i, u) in self.upcoming.iter().enumerate() {
            if i == 0 && !cur_id.is_empty() && u.id == cur_id {
                continue;
            }
            q.push(u.clone());
        }
        self.snap.queue = q;
    }

    fn snapshot(&self) -> SpotifyPlaybackState {
        let mut s = self.snap.clone();
        s.position_sec = self.current_pos_sec();
        s
    }
}

static LIVE_PLAYBACK: Lazy<Mutex<LiveAnchor>> = Lazy::new(|| Mutex::new(LiveAnchor::new()));
static PREFERRED_QUALITY: Lazy<Mutex<String>> = Lazy::new(|| Mutex::new("lossless".to_string()));

pub fn set_preferred_quality(quality: &str) {
    let norm = match quality {
        "very-high" | "high" | "normal" => quality,
        _ => "lossless",
    };
    if let Ok(mut g) = PREFERRED_QUALITY.lock() {
        *g = norm.to_string();
    }
    let _ = write_audio_quality_prefs(norm);
}

pub fn get_preferred_quality() -> String {
    PREFERRED_QUALITY
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| "lossless".to_string())
}

pub fn quality_short_label(quality: &str) -> &'static str {
    match quality {
        "very-high" => "320k",
        "high" => "160k",
        "normal" => "96k",
        _ => "無損",
    }
}

pub fn quality_enum_code(quality: &str) -> u8 {
    match quality {
        "very-high" => 4,
        "high" => 3,
        "normal" => 2,
        _ => 5,
    }
}

/// Update Spotify Soloist's per-user `prefs` bitrate keys (`5`=Lossless FLAC, `4`=320k, `3`=160k, `2`=96k).
pub fn write_audio_quality_prefs(quality: &str) -> Result<(), String> {
    let code = quality_enum_code(quality);
    let users_dir = data_dir().join("settings").join("Users");
    let Ok(entries) = fs::read_dir(&users_dir) else {
        return Ok(());
    };
    for ent in entries.flatten() {
        let p = ent.path();
        if !p.is_dir() {
            continue;
        }
        let prefs_path = p.join("prefs");
        let existing = fs::read_to_string(&prefs_path).unwrap_or_default();
        let mut lines: Vec<String> = Vec::new();
        let mut saw_non_metered = false;
        let mut saw_base = false;
        for line in existing.lines() {
            if line.starts_with("audio.play_bitrate_non_metered_enumeration=") {
                lines.push(format!("audio.play_bitrate_non_metered_enumeration={code}"));
                saw_non_metered = true;
            } else if line.starts_with("audio.play_bitrate_enumeration=") {
                lines.push(format!("audio.play_bitrate_enumeration={code}"));
                saw_base = true;
            } else {
                lines.push(line.to_string());
            }
        }
        if !saw_non_metered {
            lines.push(format!("audio.play_bitrate_non_metered_enumeration={code}"));
        }
        if !saw_base {
            lines.push(format!("audio.play_bitrate_enumeration={code}"));
        }
        let mut out = lines.join("\n");
        if !out.ends_with('\n') {
            out.push('\n');
        }
        fs::write(&prefs_path, out).map_err(|e| format!("寫入 Soloist 音質設定失敗：{e}"))?;
    }
    Ok(())
}

/// Ask Soloist over local loopback WebSocket for a fresh WASAPI playback position snapshot.
pub fn request_state_sync() {
    if is_ready() {
        let _ = send_ws_json(json!({ "type": "get_state" }));
    }
}

fn app_data_root() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("com.bocchi.applemusic.custom");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn local_bin_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Nyx").join("soloist");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn binary_path() -> PathBuf {
    local_bin_dir().join("soloist.exe")
}

fn data_dir() -> PathBuf {
    let d = app_data_root().join("soloist_data");
    let _ = fs::create_dir_all(&d);
    d
}

fn cache_dir() -> PathBuf {
    let d = local_bin_dir().join("cache");
    let _ = fs::create_dir_all(&d);
    d
}

fn key_file_path() -> PathBuf {
    app_data_root().join("soloist_api_key.txt")
}

pub fn load_api_key() -> String {
    fs::read_to_string(key_file_path())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

pub fn save_api_key(key: &str) {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        let _ = fs::remove_file(key_file_path());
    } else {
        let _ = fs::write(key_file_path(), trimmed);
    }
}

pub fn has_api_key() -> bool {
    load_api_key().len() >= 12
}

pub fn get_status() -> SoloistStatus {
    STATE
        .lock()
        .map(|g| g.status.clone())
        .unwrap_or(SoloistStatus::NotConfigured)
}

pub fn is_ready() -> bool {
    matches!(get_status(), SoloistStatus::Ready)
}

pub fn is_running() -> bool {
    matches!(
        get_status(),
        SoloistStatus::Downloading
            | SoloistStatus::Starting
            | SoloistStatus::WaitingPair
            | SoloistStatus::Ready
    )
}

pub fn get_live_playback() -> SpotifyPlaybackState {
    LIVE_PLAYBACK
        .lock()
        .map(|g| g.snapshot())
        .unwrap_or_default()
}

pub fn self_device() -> SpotifyDevice {
    let vol_pct = LIVE_PLAYBACK
        .lock()
        .map(|g| (g.snap.volume.clamp(0.0, 1.0) * 100.0).round() as u32)
        .unwrap_or(75);
    SpotifyDevice {
        id: "soloist-local".to_string(),
        name: SOLOIST_DEVICE_NAME.to_string(),
        device_type: format!("Soloist · {}", quality_short_label(&get_preferred_quality())),
        is_active: is_ready(),
        volume_percent: vol_pct,
    }
}

fn set_status(
    gen: u64,
    st: SoloistStatus,
    on_change: &Arc<dyn Fn(SoloistStatus) + Send + Sync>,
) -> bool {
    let ok = if let Ok(mut g) = STATE.lock() {
        if g.gen == gen {
            g.status = st.clone();
            true
        } else {
            false
        }
    } else {
        false
    };
    if ok {
        on_change(st);
    }
    ok
}

fn kill_child_locked(g: &mut SoloistInner) {
    g.ws_tx = None;
    if let Some(mut ch) = g.child.take() {
        let _ = ch.kill();
        let _ = ch.wait();
    }
}

/// Start (or auto-download & start) the headless official Spotify Soloist daemon + WS bridge.
pub fn start<F, P>(rt: Handle, api_key: String, initial_volume_0_1: f64, on_change: F, on_playback: P)
where
    F: Fn(SoloistStatus) + Send + Sync + 'static,
    P: Fn(SpotifyPlaybackState) + Send + Sync + 'static,
{
    let key = api_key.trim().to_string();
    if key.len() < 12 {
        on_change(SoloistStatus::Error(
            "請先貼上有效的 Spotify Soloist API Key".to_string(),
        ));
        return;
    }
    save_api_key(&key);

    let on_change: Arc<dyn Fn(SoloistStatus) + Send + Sync> = Arc::new(on_change);
    let on_playback: Arc<dyn Fn(SpotifyPlaybackState) + Send + Sync> = Arc::new(on_playback);

    let gen = {
        let Ok(mut g) = STATE.lock() else {
            return;
        };
        g.gen = g.gen.wrapping_add(1);
        kill_child_locked(&mut g);
        if let Some(old) = g.task.take() {
            old.abort();
        }
        g.status = SoloistStatus::Starting;
        g.gen
    };

    let init_vol = (initial_volume_0_1.clamp(0.0, 1.0) * 100.0).round() as u32;
    let handle = rt.spawn(async move {
        run_soloist_lifecycle(gen, key, init_vol, on_change, on_playback).await;
    });

    if let Ok(mut g) = STATE.lock() {
        if g.gen == gen {
            g.task = Some(handle);
        } else {
            handle.abort();
        }
    }
}

async fn ensure_binary(force_redownload: bool) -> Result<PathBuf, String> {
    let exe = binary_path();
    if !force_redownload && exe.is_file() {
        return Ok(exe);
    }
    let dir = local_bin_dir();
    let zip_path = dir.join("soloist_release_windows_x86_64.zip");

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .user_agent("NyxNative/0.5")
        .build()
        .map_err(|e| format!("建立下載連線失敗：{e}"))?;

    let resp = client
        .get(SOLOIST_DOWNLOAD_URL)
        .send()
        .await
        .map_err(|e| format!("下載 Spotify Soloist 失敗：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Spotify Soloist 官方下載伺服器回應 {}",
            resp.status().as_u16()
        ));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("讀取 Soloist 壓縮檔失敗：{e}"))?;
    fs::write(&zip_path, &bytes).map_err(|e| format!("寫入 Soloist 暫存檔失敗：{e}"))?;

    let zip_clone = zip_path.clone();
    let dir_clone = dir.clone();
    let extract_res = tokio::task::spawn_blocking(move || {
        let script = format!(
            "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
            zip_clone.to_string_lossy().replace('\'', "''"),
            dir_clone.to_string_lossy().replace('\'', "''")
        );
        Command::new("powershell.exe")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
    })
    .await
    .map_err(|e| format!("解壓執行緒異常：{e}"))?
    .map_err(|e| format!("無法執行 PowerShell 解壓：{e}"))?;

    let _ = fs::remove_file(&zip_path);
    if !extract_res.status.success() || !exe.is_file() {
        let stderr = String::from_utf8_lossy(&extract_res.stderr);
        return Err(format!("解壓 soloist.exe 失敗：{}", stderr.trim()));
    }
    Ok(exe)
}

async fn run_soloist_lifecycle(
    gen: u64,
    api_key: String,
    init_vol: u32,
    on_change: Arc<dyn Fn(SoloistStatus) + Send + Sync>,
    on_playback: Arc<dyn Fn(SpotifyPlaybackState) + Send + Sync>,
) {
    let mut force_redownload = !binary_path().is_file();

    for attempt in 0..2 {
        if force_redownload {
            if !set_status(gen, SoloistStatus::Downloading, &on_change) {
                return;
            }
        } else if !set_status(gen, SoloistStatus::Starting, &on_change) {
            return;
        }

        let exe = match ensure_binary(force_redownload).await {
            Ok(p) => p,
            Err(e) => {
                set_status(gen, SoloistStatus::Error(e), &on_change);
                return;
            }
        };

        if !set_status(gen, SoloistStatus::Starting, &on_change) {
            return;
        }

        let ddir = data_dir();
        let cdir = cache_dir();
        let _ = write_audio_quality_prefs(&get_preferred_quality());
        let port_file = ddir.join("ws.port");
        let addr_file = ddir.join("ws.addr");
        let _ = fs::remove_file(&port_file);
        let _ = fs::remove_file(&addr_file);

        let spawn_res = Command::new(&exe)
            .args([
                "--device-name",
                SOLOIST_DEVICE_NAME,
                "--api-key",
                &api_key,
                "--data-dir",
                &ddir.to_string_lossy(),
                "--cache-dir",
                &cdir.to_string_lossy(),
                "--cache-size",
                "256",
                "--initial-volume",
                &init_vol.clamp(0, 100).to_string(),
                "--ws",
                "127.0.0.1:0",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn();

        let child = match spawn_res {
            Ok(c) => c,
            Err(e) => {
                set_status(
                    gen,
                    SoloistStatus::Error(format!("啟動 soloist.exe 失敗：{e}")),
                    &on_change,
                );
                return;
            }
        };

        let stored = if let Ok(mut g) = STATE.lock() {
            if g.gen == gen {
                g.child = Some(child);
                true
            } else {
                let mut c = child;
                let _ = c.kill();
                false
            }
        } else {
            let mut c = child;
            let _ = c.kill();
            false
        };
        if !stored {
            return;
        }

        // Wait up to 8s for soloist.exe to bind loopback WS port & write ws.port
        let mut ws_port: Option<u16> = None;
        let mut exited_code: Option<(i32, String)> = None;
        for _ in 0..55 {
            tokio::time::sleep(Duration::from_millis(150)).await;
            if let Ok(raw) = fs::read_to_string(&port_file) {
                if let Ok(p) = raw.trim().parse::<u16>() {
                    if p > 0 {
                        ws_port = Some(p);
                        break;
                    }
                }
            }
            if let Ok(mut g) = STATE.lock() {
                if g.gen != gen {
                    return;
                }
                if let Some(ref mut ch) = g.child {
                    if let Ok(Some(st)) = ch.try_wait() {
                        let code = st.code().unwrap_or(-1);
                        let mut err_txt = String::new();
                        if let Some(mut se) = ch.stderr.take() {
                            let _ = se.read_to_string(&mut err_txt);
                        }
                        g.child = None;
                        exited_code = Some((code, err_txt));
                        break;
                    }
                }
            }
        }

        if let Some((code, err_txt)) = exited_code {
            // Exit code 10 = 90-day Soloist binary expired -> auto-redownload once!
            if code == 10 && attempt == 0 {
                force_redownload = true;
                continue;
            }
            let detail = err_txt
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("請確認 Soloist API Key 是否有效且為 Spotify Premium 帳戶");
            set_status(
                gen,
                SoloistStatus::Error(format!("Soloist 啟動中止 (code {code})：{detail}")),
                &on_change,
            );
            return;
        }

        let Some(port) = ws_port else {
            if let Ok(mut g) = STATE.lock() {
                if g.gen == gen {
                    kill_child_locked(&mut g);
                }
            }
            set_status(
                gen,
                SoloistStatus::Error("Soloist 本地 WebSocket 啟動逾時".to_string()),
                &on_change,
            );
            return;
        };

        let addr = fs::read_to_string(&addr_file)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "127.0.0.1".to_string());
        let ws_url = format!("ws://{addr}:{port}");

        match tokio_tungstenite::connect_async(&ws_url).await {
            Ok((ws_stream, _)) => {
                let (mut ws_write, mut ws_read) = ws_stream.split();
                let (tx, mut rx) = mpsc::unbounded_channel::<String>();

                let stored_tx = if let Ok(mut g) = STATE.lock() {
                    if g.gen == gen {
                        g.ws_tx = Some(tx.clone());
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if !stored_tx {
                    return;
                }

                // Request initial snapshots right after connecting
                let _ = tx.send(json!({ "type": "get_auth_state" }).to_string());
                let _ = tx.send(json!({ "type": "get_state" }).to_string());
                let _ = tx.send(
                    json!({ "type": "command", "command": "get_queue", "limit": 25 }).to_string(),
                );
                let _ = set_status(gen, SoloistStatus::WaitingPair, &on_change);

                let writer = tokio::spawn(async move {
                    while let Some(msg) = rx.recv().await {
                        if ws_write.send(WsMessage::Text(msg.into())).await.is_err() {
                            break;
                        }
                    }
                });

                // Lightweight local loopback clock-sync heartbeat while playing so lyrics stay
                // locked to the WASAPI audio buffer across network buffering or device latency.
                let hb_tx = tx.clone();
                let heartbeat = tokio::spawn(async move {
                    let mut iv = tokio::time::interval(Duration::from_secs(4));
                    iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    iv.tick().await;
                    loop {
                        iv.tick().await;
                        let is_playing = LIVE_PLAYBACK
                            .lock()
                            .map(|g| g.snap.playing)
                            .unwrap_or(false);
                        if is_playing {
                            if hb_tx
                                .send(json!({ "type": "get_state" }).to_string())
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
                });

                while let Some(frame) = ws_read.next().await {
                    let Ok(msg) = frame else {
                        break;
                    };
                    if let WsMessage::Text(txt) = msg {
                        if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                            handle_ws_event(gen, &v, &on_change, &on_playback);
                        }
                    } else if matches!(msg, WsMessage::Close(_)) {
                        break;
                    }
                }

                heartbeat.abort();
                writer.abort();
                if let Ok(mut g) = STATE.lock() {
                    if g.gen == gen {
                        kill_child_locked(&mut g);
                        g.status = SoloistStatus::Stopped;
                        drop(g);
                        on_change(SoloistStatus::Stopped);
                    }
                }
                return;
            }
            Err(e) => {
                if let Ok(mut g) = STATE.lock() {
                    if g.gen == gen {
                        kill_child_locked(&mut g);
                    }
                }
                set_status(
                    gen,
                    SoloistStatus::Error(format!("連線至 Soloist WebSocket 失敗：{e}")),
                    &on_change,
                );
                return;
            }
        }
    }
}

fn cover_from_visual(vis: Option<&Value>) -> (String, String) {
    let Some(v) = vis else {
        return (String::new(), String::new());
    };
    let cov = v.get("cover").unwrap_or(v);
    if let Some(arr) = cov.as_array() {
        let find_size = |want: &[&str]| -> String {
            for sz in want {
                if let Some(u) = arr.iter().find_map(|entry| {
                    let s = entry.get("size").and_then(Value::as_str).unwrap_or("");
                    if s.eq_ignore_ascii_case(sz) {
                        entry
                            .get("url")
                            .or_else(|| entry.get("uri"))
                            .and_then(Value::as_str)
                            .map(normalize_img_url)
                            .filter(|u| !u.is_empty())
                    } else {
                        None
                    }
                }) {
                    return u;
                }
            }
            arr.iter()
                .rev()
                .find_map(|entry| {
                    entry
                        .get("url")
                        .or_else(|| entry.get("uri"))
                        .and_then(Value::as_str)
                        .map(normalize_img_url)
                        .filter(|u| !u.is_empty())
                })
                .unwrap_or_default()
        };
        let big = find_size(&["xlarge", "large", "default", "small"]);
        let sm = find_size(&["small", "default", "large", "xlarge"]);
        return (big.clone(), if sm.is_empty() { big } else { sm });
    }
    if let Some(s) = cov.as_str() {
        let u = normalize_img_url(s);
        return (u.clone(), u);
    }
    let pick = |keys: &[&str]| -> String {
        for k in keys {
            if let Some(s) = cov.get(*k).and_then(Value::as_str) {
                let u = normalize_img_url(s);
                if !u.is_empty() {
                    return u;
                }
            }
        }
        String::new()
    };
    let big = pick(&["xlarge", "large", "default", "small", "url", "uri"]);
    let sm = pick(&["small", "default", "large", "xlarge", "url", "uri"]);
    (big.clone(), if sm.is_empty() { big } else { sm })
}

fn normalize_img_url(raw: &str) -> String {
    let t = raw.trim();
    if t.starts_with("http://") || t.starts_with("https://") {
        t.to_string()
    } else if let Some(rest) = t.strip_prefix("spotify:image:") {
        format!("https://i.scdn.co/image/{rest}")
    } else {
        String::new()
    }
}

fn parse_soloist_item(item: &Value) -> Option<AgentTrack> {
    let uri = item.get("uri").and_then(Value::as_str).unwrap_or("");
    let id = uri.rsplit(':').next().unwrap_or("").to_string();
    let dec = item.get("decorations").unwrap_or(item);
    let title = dec
        .pointer("/identity/name")
        .or_else(|| item.pointer("/identity/name"))
        .or_else(|| item.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if id.is_empty() || title.is_empty() {
        return None;
    }
    let artist = dec
        .get("creators")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    c.pointer("/entity/decorations/identity/name")
                        .or_else(|| c.pointer("/entity/identity/name"))
                        .or_else(|| c.pointer("/decorations/identity/name"))
                        .or_else(|| c.pointer("/identity/name"))
                        .or_else(|| c.get("name"))
                        .and_then(Value::as_str)
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let album = dec
        .pointer("/parent/entity/identity/name")
        .or_else(|| dec.pointer("/parent/entity/decorations/identity/name"))
        .or_else(|| dec.pointer("/parent/identity/name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let (mut art, mut art_sm) = cover_from_visual(
        dec.get("visual_identity")
            .or_else(|| dec.pointer("/parent/entity/visual_identity"))
            .or_else(|| dec.pointer("/parent/entity/decorations/visual_identity")),
    );
    if art.is_empty() {
        let (p_art, p_sm) = cover_from_visual(
            dec.pointer("/parent/entity/visual_identity")
                .or_else(|| dec.pointer("/parent/entity/decorations/visual_identity")),
        );
        art = p_art;
        art_sm = p_sm;
    }
    let dur_ms = dec
        .pointer("/playback/duration_ms")
        .or_else(|| item.get("duration_ms"))
        .and_then(Value::as_u64)
        .unwrap_or(0);

    Some(AgentTrack {
        id: id.clone(),
        catalog_id: id,
        title,
        artist,
        album,
        artwork: art.clone(),
        artwork_small: if art_sm.is_empty() { art } else { art_sm },
        bg_color: String::new(),
        duration_ms: dur_ms,
        kind: "spotify-track".to_string(),
        audio_traits: vec!["lossless".to_string()],
    })
}

fn handle_ws_event(
    gen: u64,
    v: &Value,
    on_change: &Arc<dyn Fn(SoloistStatus) + Send + Sync>,
    on_playback: &Arc<dyn Fn(SpotifyPlaybackState) + Send + Sync>,
) {
    let ev_type = v.get("type").and_then(Value::as_str).unwrap_or("");
    match ev_type {
        "auth_state" => {
            let logged_in = v.get("logged_in").and_then(Value::as_bool).unwrap_or(false);
            let next = if logged_in {
                SoloistStatus::Ready
            } else {
                SoloistStatus::WaitingPair
            };
            set_status(gen, next, on_change);
            if logged_in {
                let _ = send_ws_json(json!({ "type": "get_state" }));
                let _ = send_ws_json(json!({ "type": "command", "command": "get_queue", "limit": 25 }));
            }
        }
        "playback_state" => {
            set_status(gen, SoloistStatus::Ready, on_change);
            let snap_opt = {
                let Ok(mut st) = LIVE_PLAYBACK.lock() else {
                    return;
                };
                if let Some(status) = v.get("status").and_then(Value::as_str) {
                    st.snap.playing = status == "playing";
                    st.snap.active =
                        status != "idle" || v.get("item").is_some_and(|i| !i.is_null());
                }
                if let Some(item) = v.get("item").filter(|i| i.is_object()) {
                    if let Some(tr) = parse_soloist_item(item) {
                        st.snap.duration_sec = tr.duration_ms as f64 / 1000.0;
                        st.snap.now_playing = Some(tr);
                        st.snap.active = true;
                    }
                }
                if let Some(pos_ms) = v
                    .pointer("/position/position_ms")
                    .or_else(|| v.get("position_ms"))
                    .and_then(Value::as_f64)
                {
                    let ts = v
                        .pointer("/position/timestamp_ms")
                        .or_else(|| v.get("timestamp_ms"))
                        .and_then(Value::as_f64);
                    let spd = v
                        .pointer("/position/speed")
                        .or_else(|| v.get("speed"))
                        .and_then(Value::as_f64)
                        .unwrap_or(if st.snap.playing { 1.0 } else { 0.0 });
                    st.set_anchor(pos_ms, ts, spd);
                }
                if let Some(vol) = v.get("volume").and_then(Value::as_f64) {
                    st.snap.volume = (vol / 100.0).clamp(0.0, 1.0);
                }
                if let Some(opts) = v.get("options") {
                    if let Some(sh) = opts.get("shuffle").and_then(Value::as_bool) {
                        st.snap.shuffle = sh;
                    }
                    if let Some(rep) = opts.get("repeat").and_then(Value::as_str) {
                        st.snap.repeat_mode = match rep {
                            "track" => 1,
                            "context" => 2,
                            _ => 0,
                        };
                    }
                }
                st.snap.device = Some(SpotifyDevice {
                    id: "soloist-local".to_string(),
                    name: SOLOIST_DEVICE_NAME.to_string(),
                    device_type: format!("Soloist · {}", quality_short_label(&get_preferred_quality())),
                    is_active: true,
                    volume_percent: (st.snap.volume * 100.0).round() as u32,
                });
                st.rebuild_queue();
                Some(st.snapshot())
            };
            if let Some(snap) = snap_opt {
                on_playback(snap);
            }
            let _ = send_ws_json(json!({ "type": "command", "command": "get_queue", "limit": 25 }));
        }
        "track_changed" => {
            if let Some(item) = v.get("item").filter(|i| i.is_object()) {
                if let Some(tr) = parse_soloist_item(item) {
                    let snap = {
                        let Ok(mut st) = LIVE_PLAYBACK.lock() else {
                            return;
                        };
                        let same_track = st
                            .snap
                            .now_playing
                            .as_ref()
                            .is_some_and(|p| p.id == tr.id);
                        st.snap.duration_sec = tr.duration_ms as f64 / 1000.0;
                        st.snap.now_playing = Some(tr);
                        st.snap.active = true;
                        let spd = if st.snap.playing { 1.0 } else { 0.0 };
                        if let Some(pos_ms) = v
                            .pointer("/position/position_ms")
                            .or_else(|| v.get("position_ms"))
                            .and_then(Value::as_f64)
                        {
                            let ts = v
                                .pointer("/position/timestamp_ms")
                                .or_else(|| v.get("timestamp_ms"))
                                .and_then(Value::as_f64);
                            st.set_anchor(pos_ms, ts, spd);
                        } else if !same_track {
                            st.set_anchor(0.0, None, spd);
                        }
                        st.snap.device = Some(SpotifyDevice {
                            id: "soloist-local".to_string(),
                            name: SOLOIST_DEVICE_NAME.to_string(),
                            device_type: format!("Soloist · {}", quality_short_label(&get_preferred_quality())),
                            is_active: true,
                            volume_percent: (st.snap.volume * 100.0).round() as u32,
                        });
                        st.rebuild_queue();
                        st.snapshot()
                    };
                    on_playback(snap);
                    let _ = send_ws_json(json!({ "type": "command", "command": "get_queue", "limit": 25 }));
                }
            }
        }
        "playback_changed" => {
            if let Some(status) = v.get("status").and_then(Value::as_str) {
                let playing = status == "playing";
                let snap = {
                    let Ok(mut st) = LIVE_PLAYBACK.lock() else {
                        return;
                    };
                    st.snap.playing = playing;
                    if status == "playing" || status == "paused" || status == "buffering" {
                        st.snap.active = true;
                    }
                    if let Some(pos_ms) = v
                        .pointer("/position/position_ms")
                        .or_else(|| v.get("position_ms"))
                        .and_then(Value::as_f64)
                    {
                        let ts = v
                            .pointer("/position/timestamp_ms")
                            .or_else(|| v.get("timestamp_ms"))
                            .and_then(Value::as_f64);
                        let spd = v
                            .pointer("/position/speed")
                            .or_else(|| v.get("speed"))
                            .and_then(Value::as_f64)
                            .unwrap_or(if playing { 1.0 } else { 0.0 });
                        st.set_anchor(pos_ms, ts, spd);
                    } else {
                        let cur_sec = st.current_pos_sec();
                        st.anchor_pos_sec = cur_sec;
                        st.anchor_at = Instant::now();
                        st.anchor_speed = if playing { 1.0 } else { 0.0 };
                        st.snap.position_sec = cur_sec;
                    }
                    st.snapshot()
                };
                on_playback(snap);
                if playing {
                    let _ = send_ws_json(json!({ "type": "get_state" }));
                }
            }
        }
        "position_sync" => {
            if let Some(pos_ms) = v
                .pointer("/position/position_ms")
                .or_else(|| v.get("position_ms"))
                .and_then(Value::as_f64)
            {
                let snap = {
                    let Ok(mut st) = LIVE_PLAYBACK.lock() else {
                        return;
                    };
                    let ts = v
                        .pointer("/position/timestamp_ms")
                        .or_else(|| v.get("timestamp_ms"))
                        .and_then(Value::as_f64);
                    let spd = v
                        .pointer("/position/speed")
                        .or_else(|| v.get("speed"))
                        .and_then(Value::as_f64)
                        .unwrap_or(if st.snap.playing { 1.0 } else { 0.0 });
                    st.snap.playing = spd > 0.01;
                    st.set_anchor(pos_ms, ts, spd);
                    st.snapshot()
                };
                on_playback(snap);
            }
        }
        "queue_changed" => {
            let upcoming: Vec<AgentTrack> = v
                .get("upcoming")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|entry| {
                            let item = entry.get("item").unwrap_or(entry);
                            parse_soloist_item(item)
                        })
                        .collect()
                })
                .unwrap_or_default();
            let snap = {
                let Ok(mut st) = LIVE_PLAYBACK.lock() else {
                    return;
                };
                st.upcoming = upcoming;
                st.rebuild_queue();
                st.snapshot()
            };
            on_playback(snap);
        }
        "volume_changed" => {
            if let Some(vol) = v.get("volume").and_then(Value::as_f64) {
                let snap = {
                    let Ok(mut st) = LIVE_PLAYBACK.lock() else {
                        return;
                    };
                    let v_norm = (vol / 100.0).clamp(0.0, 1.0);
                    st.snap.volume = v_norm;
                    if let Some(ref mut d) = st.snap.device {
                        d.volume_percent = (v_norm * 100.0).round() as u32;
                    }
                    st.snapshot()
                };
                on_playback(snap);
            }
        }
        "options_changed" => {
            let snap = {
                let Ok(mut st) = LIVE_PLAYBACK.lock() else {
                    return;
                };
                let opts = v.get("options").unwrap_or(v);
                if let Some(sh) = opts.get("shuffle").and_then(Value::as_bool) {
                    st.snap.shuffle = sh;
                }
                if let Some(rep) = opts.get("repeat").and_then(Value::as_str) {
                    st.snap.repeat_mode = match rep {
                        "track" => 1,
                        "context" => 2,
                        _ => 0,
                    };
                }
                st.snapshot()
            };
            on_playback(snap);
        }
        _ => {}
    }
}

fn send_ws_json(payload: Value) -> Result<(), String> {
    let tx = STATE
        .lock()
        .ok()
        .and_then(|g| g.ws_tx.clone())
        .ok_or_else(|| {
            if has_api_key() {
                "Soloist 音訊引擎尚未就緒，請確認已完成手機／網頁版 Spotify 選取「Nyx (PC)」配對"
                    .to_string()
            } else {
                "請先到「外觀與設定」貼上 Spotify Soloist API Key 以啟用官方無損出聲引擎"
                    .to_string()
            }
        })?;
    tx.send(payload.to_string())
        .map_err(|_| "Soloist 本地 WebSocket 連線已中斷".to_string())
}

pub fn pause_local() {
    if is_ready() {
        let _ = send_ws_json(json!({ "type": "command", "command": "pause" }));
    }
}

pub fn play_tracks(uris: &[String], start_idx: usize, shuffle: bool) -> Result<(), String> {
    if !is_ready() {
        return Err(if matches!(get_status(), SoloistStatus::WaitingPair) {
            "請先在手機或網頁 Spotify 的裝置列表點選「Nyx (PC)」完成一次性配對！".to_string()
        } else {
            "請先於「外觀與設定」貼上 Spotify Soloist API Key 啟動官方無損音訊引擎".to_string()
        });
    }
    if uris.is_empty() {
        return Err("沒有可播放的 Spotify 曲目".to_string());
    }
    let idx = start_idx.min(uris.len().saturating_sub(1));
    let _ = send_ws_json(json!({ "type": "command", "command": "activate" }));
    let _ = send_ws_json(json!({ "type": "command", "command": "set_shuffle", "enabled": shuffle }));
    send_ws_json(json!({
        "type": "command",
        "command": "play",
        "uri": uris[idx]
    }))?;
    // Queue upcoming tracks so playback flows naturally through the album/playlist
    for u in uris.iter().skip(idx + 1).take(12) {
        let _ = send_ws_json(json!({
            "type": "command",
            "command": "add_to_queue",
            "uri": u
        }));
    }
    let _ = send_ws_json(json!({ "type": "command", "command": "get_queue", "limit": 25 }));
    Ok(())
}

pub fn play_context(uri: &str, shuffle: bool) -> Result<(), String> {
    if !is_ready() {
        return Err(if matches!(get_status(), SoloistStatus::WaitingPair) {
            "請先在手機或網頁 Spotify 的裝置列表點選「Nyx (PC)」完成一次性配對！".to_string()
        } else {
            "請先於「外觀與設定」貼上 Spotify Soloist API Key 啟動官方無損音訊引擎".to_string()
        });
    }
    let _ = send_ws_json(json!({ "type": "command", "command": "activate" }));
    let _ = send_ws_json(json!({ "type": "command", "command": "set_shuffle", "enabled": shuffle }));
    send_ws_json(json!({
        "type": "command",
        "command": "play",
        "uri": uri
    }))
}

pub fn queue_track(uri: &str) -> Result<(), String> {
    if !is_ready() {
        return Err("Soloist 尚未就緒".to_string());
    }
    let res = send_ws_json(json!({
        "type": "command",
        "command": "add_to_queue",
        "uri": uri
    }));
    if res.is_ok() {
        let _ = send_ws_json(json!({ "type": "command", "command": "get_queue", "limit": 25 }));
    }
    res
}

pub fn control(action: &str, value: Option<f64>) -> Result<(), String> {
    if !is_ready() {
        return Err(if matches!(get_status(), SoloistStatus::WaitingPair) {
            "請先在手機或網頁 Spotify 的裝置列表點選「Nyx (PC)」完成一次性配對！".to_string()
        } else {
            "Soloist 音訊引擎尚未就緒".to_string()
        });
    }
    match action {
        "play" => {
            let _ = send_ws_json(json!({ "type": "command", "command": "activate" }));
            send_ws_json(json!({ "type": "command", "command": "play" }))
        }
        "pause" => send_ws_json(json!({ "type": "command", "command": "pause" })),
        "toggle" => {
            let playing = LIVE_PLAYBACK.lock().map(|g| g.snap.playing).unwrap_or(false);
            if playing {
                send_ws_json(json!({ "type": "command", "command": "pause" }))
            } else {
                let _ = send_ws_json(json!({ "type": "command", "command": "activate" }));
                send_ws_json(json!({ "type": "command", "command": "play" }))
            }
        }
        "next" => {
            let _ = send_ws_json(json!({ "type": "command", "command": "activate" }));
            let res = send_ws_json(json!({ "type": "command", "command": "skip_next" }));
            if res.is_ok() {
                let _ = send_ws_json(json!({ "type": "command", "command": "get_queue", "limit": 25 }));
            }
            res
        }
        "prev" => {
            let _ = send_ws_json(json!({ "type": "command", "command": "activate" }));
            let res = send_ws_json(json!({ "type": "command", "command": "skip_prev" }));
            if res.is_ok() {
                let _ = send_ws_json(json!({ "type": "command", "command": "get_queue", "limit": 25 }));
            }
            res
        }
        "seek" => {
            let sec = value.unwrap_or(0.0).max(0.0);
            let ms = (sec * 1000.0).round() as u64;
            if let Ok(mut st) = LIVE_PLAYBACK.lock() {
                st.anchor_pos_sec = sec;
                st.anchor_at = Instant::now();
                st.snap.position_sec = sec;
            }
            send_ws_json(json!({ "type": "command", "command": "seek", "position_ms": ms }))
        }
        "volume" => {
            let pct = (value.unwrap_or(0.75).clamp(0.0, 1.0) * 100.0).round() as u32;
            send_ws_json(json!({ "type": "command", "command": "set_volume", "volume": pct }))
        }
        "shuffle" => {
            let en = value.unwrap_or(0.0) > 0.5;
            send_ws_json(json!({ "type": "command", "command": "set_shuffle", "enabled": en }))
        }
        "repeat" => match value.unwrap_or(0.0).round() as u8 {
            1 => send_ws_json(json!({
                "type": "command",
                "command": "set_repeat_track",
                "enabled": true
            })),
            2 => {
                let _ = send_ws_json(json!({
                    "type": "command",
                    "command": "set_repeat_track",
                    "enabled": false
                }));
                send_ws_json(json!({
                    "type": "command",
                    "command": "set_repeat_context",
                    "enabled": true
                }))
            }
            _ => {
                let _ = send_ws_json(json!({
                    "type": "command",
                    "command": "set_repeat_track",
                    "enabled": false
                }));
                send_ws_json(json!({
                    "type": "command",
                    "command": "set_repeat_context",
                    "enabled": false
                }))
            }
        },
        _ => Ok(()),
    }
}

pub fn play_queue_index(idx: usize) -> Result<(), String> {
    if !is_ready() {
        return Err("Soloist 尚未就緒".to_string());
    }
    if idx == 0 {
        return control("play", None);
    }
    if idx == 1 {
        return control("next", None);
    }
    let uris: Vec<String> = LIVE_PLAYBACK
        .lock()
        .map(|g| {
            g.snap
                .queue
                .iter()
                .skip(idx)
                .filter(|t| !t.id.is_empty())
                .map(|t| format!("spotify:track:{}", t.id))
                .collect()
        })
        .unwrap_or_default();
    if uris.is_empty() {
        return Err("待播清單索引無效".to_string());
    }
    play_tracks(&uris, 0, false)
}

pub fn shutdown() {
    if let Ok(mut g) = STATE.lock() {
        g.gen = g.gen.wrapping_add(1);
        kill_child_locked(&mut g);
        if let Some(t) = g.task.take() {
            t.abort();
        }
        g.status = if has_api_key() {
            SoloistStatus::Stopped
        } else {
            SoloistStatus::NotConfigured
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_soloist_v2_playback_item() {
        let raw = r#"{"uri":"spotify:track:4U18VEyWj8y6xGcVtgZWT3","entity_type":"track","decorations":{"identity":{"name":"Symbol III : ▽"},"visual_identity":{"cover":[{"url":"https://i.scdn.co/image/small_id","size":"small"},{"url":"https://i.scdn.co/image/large_id","size":"large"},{"url":"https://i.scdn.co/image/xlarge_id","size":"xlarge"}]},"parent":{"entity":{"uri":"spotify:album:2aTNEqQhVHhYVITfUmZ09D","entity_type":"album","decorations":{"identity":{"name":"Symbol III : ▽"}}}},"creators":[{"entity":{"uri":"spotify:artist:5BKIH2Kwc6LbetG04Boai7","entity_type":"artist","decorations":{"identity":{"name":"Ave Mujica"}}}}],"playback":{"duration_ms":256293,"content_ratings":[]}}}"#;
        let v: Value = serde_json::from_str(raw).unwrap();
        let tr = parse_soloist_item(&v).expect("should parse track");
        assert_eq!(tr.id, "4U18VEyWj8y6xGcVtgZWT3");
        assert_eq!(tr.title, "Symbol III : ▽");
        assert_eq!(tr.artist, "Ave Mujica");
        assert_eq!(tr.album, "Symbol III : ▽");
        assert_eq!(tr.artwork, "https://i.scdn.co/image/xlarge_id");
        assert_eq!(tr.artwork_small, "https://i.scdn.co/image/small_id");
        assert_eq!(tr.duration_ms, 256293);
    }
}
