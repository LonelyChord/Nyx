// Official Spotify Soloist (v2.0+) Headless Native Audio Engine Integration for Nyx Native.
// Zero Chromium / zero WebView2 — spawns official `soloist.exe` hidden in background with WASAPI
// 24-bit/44.1kHz Lossless playback, auto-downloads / auto-refreshes expired 90-day builds from
// Spotify's CDN, and communicates over loopback JSON WebSocket (`--ws 127.0.0.1:0`).

#![allow(dead_code)]

use crate::am_agent::{apply_queue_edit, AgentTrack, QueueEdit};
use crate::spotify_api::{SpotifyDevice, SpotifyPlaybackState};
use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use once_cell::sync::Lazy;
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

struct JobHandle(isize);

static SOLOIST_JOB: Lazy<Option<JobHandle>> = Lazy::new(|| unsafe {
    let Ok(job) = CreateJobObjectW(None, None) else {
        return None;
    };
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let res = SetInformationJobObject(
        job,
        JobObjectExtendedLimitInformation,
        &info as *const _ as *const std::ffi::c_void,
        std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
    );
    if res.is_err() {
        let _ = CloseHandle(job);
        return None;
    }
    Some(JobHandle(job.0 as isize))
});

fn assign_child_to_job(child: &Child) {
    if let Some(ref jh) = *SOLOIST_JOB {
        unsafe {
            let job = HANDLE(jh.0 as *mut std::ffi::c_void);
            let proc_handle = HANDLE(child.as_raw_handle() as *mut std::ffi::c_void);
            let _ = AssignProcessToJobObject(job, proc_handle);
        }
    }
}

fn dpapi_protect(plain: &[u8]) -> Option<String> {
    if plain.is_empty() {
        return None;
    }
    let mut in_buf = plain.to_vec();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: in_buf.len() as u32,
        pbData: in_buf.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if CryptProtectData(
            &in_blob,
            windows::core::PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .is_err()
        {
            return None;
        }
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let b64 = base64::engine::general_purpose::STANDARD.encode(slice);
        let _ = LocalFree(Some(HLOCAL(out_blob.pbData as *mut std::ffi::c_void)));
        Some(format!("dpapi:{b64}"))
    }
}

fn dpapi_unprotect(encoded: &str) -> Option<String> {
    let b64 = encoded.strip_prefix("dpapi:")?;
    let mut bytes = base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok()?;
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if CryptUnprotectData(
            &in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .is_err()
        {
            return None;
        }
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let res = String::from_utf8(slice.to_vec()).ok();
        let _ = LocalFree(Some(HLOCAL(out_blob.pbData as *mut std::ffi::c_void)));
        res
    }
}

fn is_loopback_addr(addr: &str) -> bool {
    let trimmed = addr.trim().trim_start_matches('[').trim_end_matches(']');
    if trimmed.eq_ignore_ascii_case("localhost") {
        return true;
    }
    trimmed
        .parse::<std::net::IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const SOLOIST_DOWNLOAD_URL: &str =
    "https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip";
pub const SOLOIST_DASHBOARD_URL: &str = "https://developer.spotify.com/dashboard";
// Distinct from the librespot device name ("Nyx (PC)") so the two engines are
// distinguishable in Spotify's Connect device list during pairing.
pub const SOLOIST_DEVICE_NAME: &str = "Nyx Soloist";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SoloistStatus {
    NotConfigured,
    Stopped,
    Downloading,
    Starting,
    Reconnecting(u32),
    WaitingPair,
    Ready,
    Error(String),
}

struct SoloistInner {
    gen: u64,
    status: SoloistStatus,
    // Last auth_state.logged_in for the current generation. playback_state
    // alone must not mark the engine Ready before pairing is confirmed.
    logged_in: bool,
    child: Option<Child>,
    ws_tx: Option<mpsc::UnboundedSender<String>>,
    task: Option<JoinHandle<()>>,
}

static STATE: Lazy<Mutex<SoloistInner>> = Lazy::new(|| {
    Mutex::new(SoloistInner {
        gen: 0,
        status: SoloistStatus::NotConfigured,
        logged_in: false,
        child: None,
        ws_tx: None,
        task: None,
    })
});

/// Songs asked for with `get_queue`.
const QUEUE_WINDOW: usize = 25;
/// Upcoming songs shown in the queue panel.
const MAX_QUEUE_SHOWN: usize = 100;

#[derive(Debug, PartialEq, Eq)]
enum EngineMove {
    Follow,
    PlayOwnNext,
    Stop,
}

/// Where to find the songs behind the part of a context queue that Soloist reported.
#[derive(Clone, Debug)]
struct ContextRest {
    uri: Option<String>,
    shuffle: bool,
    truncated: bool,
    own_id: String,
    /// Played or already listed.
    skip: Vec<String>,
}

impl ContextRest {
    fn pick(&self, tracks: &[AgentTrack]) -> Vec<AgentTrack> {
        if self.shuffle {
            let mut rest: Vec<AgentTrack> =
                tracks.iter().filter(|t| !self.skip.contains(&t.id)).cloned().collect();
            shuffle_uris(&mut rest);
            return rest;
        }
        let last = self.skip.last();
        match tracks.iter().position(|t| Some(&t.id) == last) {
            Some(at) => tracks[at + 1..].to_vec(),
            None => Vec::new(),
        }
    }
}

fn track_uri(t: &AgentTrack) -> String {
    format!("spotify:track:{}", t.id)
}

struct LiveAnchor {
    snap: SpotifyPlaybackState,
    upcoming: Vec<AgentTrack>,
    // Full track list of the current play_tracks session plus the index now
    // playing, so "prev" can step before the original start_idx and shuffle
    // can be undone. pending_uris are the not-yet-queued remainder: Soloist's
    // manual queue is fed in windows (see refill_queue) instead of only the
    // first 12 tracks, which used to stop playback at track 14.
    session_uris: Vec<String>,
    session_tracks: Vec<AgentTrack>,
    session_idx: usize,
    played_since_start: usize,
    pending_uris: Vec<String>,
    pending_tracks: Vec<AgentTrack>,
    expecting_id: Option<String>,
    refill_inflight: bool,
    /// Track Nyx's own queue is on; differs from the playing track when Soloist moved by itself.
    own_id: String,
    /// Songs of this session already played, for stepping back.
    history: Vec<AgentTrack>,
    /// The user changed the queue, so Soloist's leftover songs must not play after it.
    edited: bool,
    /// What `play_context` started, and the songs heard from it so far.
    context_uri: Option<String>,
    context_played: Vec<AgentTrack>,
    anchor_pos_sec: f64,
    anchor_at: Instant,
    anchor_speed: f64,
    seek_hold_until: Option<Instant>,
    seek_hold_sec: f64,
}

impl LiveAnchor {
    fn new() -> Self {
        Self {
            snap: SpotifyPlaybackState::default(),
            upcoming: Vec::new(),
            session_uris: Vec::new(),
            session_tracks: Vec::new(),
            session_idx: 0,
            played_since_start: 0,
            pending_uris: Vec::new(),
            pending_tracks: Vec::new(),
            expecting_id: None,
            refill_inflight: false,
            own_id: String::new(),
            history: Vec::new(),
            edited: false,
            context_uri: None,
            context_played: Vec::new(),
            anchor_pos_sec: 0.0,
            anchor_at: Instant::now(),
            anchor_speed: 0.0,
            seek_hold_until: None,
            seek_hold_sec: 0.0,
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
            if (-5_000.0..=3_600_000.0).contains(&delta) {
                adjusted_ms = (pos_ms + delta * speed).max(0.0);
            }
        }
        let sec = (adjusted_ms / 1000.0).max(0.0);
        if let Some(until) = self.seek_hold_until {
            if Instant::now() < until {
                if (sec - self.seek_hold_sec).abs() > 2.5 {
                    return;
                }
                self.seek_hold_until = None;
            } else {
                self.seek_hold_until = None;
            }
        }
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
        if !self.session_tracks.is_empty() {
            // Nyx owns this queue (Soloist has no clear-queue command, so
            // add_to_queue would append behind the previous session).
            q.extend(self.pending_tracks.iter().take(MAX_QUEUE_SHOWN).cloned());
            self.snap.queue = q;
            return;
        }
        for (i, u) in self.upcoming.iter().enumerate() {
            if i == 0 && !cur_id.is_empty() && u.id == cur_id {
                continue;
            }
            q.push(u.clone());
        }
        self.snap.queue = q;
    }

    fn sync_pending_uris(&mut self) {
        self.pending_uris = self.pending_tracks.iter().map(track_uri).collect();
    }

    /// Hands the queue back to Soloist.
    fn release_queue(&mut self) {
        self.session_uris.clear();
        self.session_tracks.clear();
        self.session_idx = 0;
        self.played_since_start = 0;
        self.pending_uris.clear();
        self.pending_tracks.clear();
        self.expecting_id = None;
        self.refill_inflight = false;
        self.own_id.clear();
        self.history.clear();
        self.edited = false;
    }

    /// Takes over the queue Soloist was playing from a context, so it can be edited.
    /// Soloist only reports the next few songs; the returned value tells where to find the rest.
    fn adopt_queue(&mut self) -> Result<Option<ContextRest>, String> {
        if !self.session_tracks.is_empty() {
            return Ok(None);
        }
        let current = self
            .snap
            .now_playing
            .clone()
            .ok_or_else(|| "目前沒有播放中的歌曲".to_string())?;
        let mut upcoming = self.upcoming.clone();
        if upcoming.first().is_some_and(|t| t.id == current.id) {
            upcoming.remove(0);
        }
        upcoming.retain(|t| !t.id.is_empty());
        let mut played = std::mem::take(&mut self.context_played);
        if played.last().is_some_and(|t| t.id == current.id) {
            played.pop();
        }
        let skip = played
            .iter()
            .chain(std::iter::once(&current))
            .chain(&upcoming)
            .map(|t| t.id.clone())
            .collect();
        let rest = ContextRest {
            uri: self.context_uri.take(),
            shuffle: self.snap.shuffle,
            truncated: upcoming.len() + 1 >= QUEUE_WINDOW,
            own_id: current.id.clone(),
            skip,
        };
        self.release_queue();
        self.own_id = current.id.clone();
        self.history = played;
        self.session_tracks = std::iter::once(current).chain(upcoming.iter().cloned()).collect();
        self.session_uris = self.session_tracks.iter().map(track_uri).collect();
        self.pending_tracks = upcoming;
        self.sync_pending_uris();
        // Stepping back past `history` is left to Soloist.
        self.played_since_start = 1;
        self.rebuild_queue();
        Ok(Some(rest))
    }

    fn edit_queue(&mut self, edit: &QueueEdit) -> Result<Option<ContextRest>, String> {
        let rest = self.adopt_queue()?;
        let current = self
            .snap
            .now_playing
            .clone()
            .ok_or_else(|| "目前沒有播放中的歌曲".to_string())?;
        let mut queue: Vec<AgentTrack> = std::iter::once(current)
            .chain(std::mem::take(&mut self.pending_tracks))
            .collect();
        let res = apply_queue_edit(&mut queue, 1, edit);
        self.pending_tracks = queue.split_off(1);
        self.edited |= res.is_ok();
        self.sync_pending_uris();
        self.rebuild_queue();
        res.map(|_| rest)
    }

    /// Moves to the next song of Nyx's own queue and returns it.
    fn advance(&mut self) -> Option<AgentTrack> {
        if self.pending_tracks.is_empty() {
            return None;
        }
        let next = self.pending_tracks.remove(0);
        self.step_to(&next);
        self.expecting_id = Some(next.id.clone());
        self.rebuild_queue();
        Some(next)
    }

    fn step_to(&mut self, next: &AgentTrack) {
        if let Some(cur) = self.snap.now_playing.as_ref().filter(|t| t.id == self.own_id) {
            self.history.push(cur.clone());
        }
        if let Some(pos) = self.session_tracks.iter().position(|t| t.id == next.id) {
            self.session_idx = pos;
        }
        self.own_id = next.id.clone();
        self.played_since_start += 1;
        self.sync_pending_uris();
    }

    /// Steps back in Nyx's own queue; the current song becomes the next one again.
    fn step_back(&mut self) -> Option<AgentTrack> {
        let prev = self.history.pop()?;
        if let Some(cur) = self.snap.now_playing.clone().filter(|t| t.id == self.own_id) {
            self.pending_tracks.insert(0, cur);
        }
        if let Some(pos) = self.session_tracks.iter().position(|t| t.id == prev.id) {
            self.session_idx = pos;
        }
        self.own_id = prev.id.clone();
        self.expecting_id = Some(prev.id.clone());
        self.sync_pending_uris();
        self.rebuild_queue();
        Some(prev)
    }

    /// Decides what to do after Soloist reported `track` as the new one.
    /// `ended` means the previous song had played to its end.
    fn on_engine_track(&mut self, track: &AgentTrack, ended: bool) -> EngineMove {
        let id = track.id.as_str();
        if self.session_tracks.is_empty() {
            if self.context_played.last().is_none_or(|last| last.id != id) {
                self.context_played.push(track.clone());
            }
            return EngineMove::Follow;
        }
        if self.expecting_id.is_some() || self.own_id == id {
            return EngineMove::Follow;
        }
        if self.pending_tracks.first().is_some_and(|t| t.id == id) {
            // Soloist happened to go where our queue goes next.
            let next = self.pending_tracks.remove(0);
            self.history.extend(
                self.session_tracks.iter().find(|t| t.id == self.own_id).cloned(),
            );
            self.own_id = next.id.clone();
            self.played_since_start += 1;
            self.sync_pending_uris();
            self.rebuild_queue();
            return EngineMove::Follow;
        }
        if !ended {
            // Skipped from another device: yield the queue instead of fighting it.
            self.release_queue();
            self.rebuild_queue();
            return EngineMove::Follow;
        }
        if !self.pending_tracks.is_empty() {
            return EngineMove::PlayOwnNext;
        }
        if self.edited {
            return EngineMove::Stop;
        }
        EngineMove::Follow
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
        let existing = if prefs_path.exists() {
            fs::read_to_string(&prefs_path)
                .map_err(|e| format!("讀取 Soloist 音質設定檔失敗（檔案可能被鎖定）：{e}"))?
        } else {
            String::new()
        };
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
        let tmp_path = p.join("prefs.nyx.tmp");
        fs::write(&tmp_path, out).map_err(|e| format!("寫入 Soloist 音質暫存檔失敗：{e}"))?;
        if prefs_path.exists() {
            let bak_path = p.join("prefs.nyx.bak");
            let _ = fs::remove_file(&bak_path);
            let _ = fs::rename(&prefs_path, &bak_path);
            if let Err(e) = fs::rename(&tmp_path, &prefs_path) {
                let _ = fs::rename(&bak_path, &prefs_path);
                let _ = fs::remove_file(&tmp_path);
                return Err(format!("替換 Soloist 音質設定檔失敗：{e}"));
            }
            let _ = fs::remove_file(&bak_path);
        } else {
            fs::rename(&tmp_path, &prefs_path)
                .map_err(|e| format!("寫入 Soloist 音質設定失敗：{e}"))?;
        }
    }
    Ok(())
}

/// Asks Soloist for its sign-in and playback state. False when it is not connected.
pub fn probe() -> bool {
    if send_ws_json(json!({ "type": "get_auth_state" })).is_err() {
        return false;
    }
    request_state_sync();
    true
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

/// Port that Soloist wrote for its local WebSocket, once it is up.
fn published_port(dir: &Path) -> Option<u16> {
    fs::read_to_string(dir.join("ws.port")).ok()?.trim().parse().ok().filter(|port| *port > 0)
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
    let raw = match fs::read_to_string(key_file_path()) {
        Ok(s) => s.trim().to_string(),
        Err(_) => return String::new(),
    };
    if raw.starts_with("dpapi:") {
        dpapi_unprotect(&raw)
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    } else {
        raw
    }
}

pub fn save_api_key(key: &str) {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        let _ = fs::remove_file(key_file_path());
    } else if let Some(enc) = dpapi_protect(trimmed.as_bytes()) {
        let _ = fs::write(key_file_path(), enc);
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

pub fn child_pid() -> Option<u32> {
    STATE
        .lock()
        .ok()
        .and_then(|g| g.child.as_ref().map(|c| c.id()))
}

pub fn is_running() -> bool {
    matches!(
        get_status(),
        SoloistStatus::Downloading
            | SoloistStatus::Starting
            | SoloistStatus::Reconnecting(_)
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
            if g.status == st {
                return true;
            }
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
    g.logged_in = false;
    if let Some(mut ch) = g.child.take() {
        let _ = ch.kill();
        let _ = ch.wait();
    }
}

/// Clear stale live playback after a disconnect/crash and notify the UI, so
/// it does not keep showing the old track as playing. Session/queue state
/// is dropped too; a restarted engine repopulates from get_state/get_queue.
fn clear_live_playback(on_playback: &Arc<dyn Fn(SpotifyPlaybackState) + Send + Sync>) {
    let snap = if let Ok(mut st) = LIVE_PLAYBACK.lock() {
        *st = LiveAnchor::new();
        st.snapshot()
    } else {
        SpotifyPlaybackState::default()
    };
    on_playback(snap);
}

/// Terminate a leftover soloist.exe from a previous Nyx run, identified via
/// the pid file Soloist writes into its data dir. Conservative: only kills
/// when the pid file parses, the process is not this process / not the
/// child we currently own, and its full image path matches our soloist.exe
/// exactly (case-insensitive) — a reused pid belonging to anything else is
/// left alone.
fn kill_orphan_soloist(exe: &std::path::Path, ddir: &std::path::Path) {
    let pid_file = ddir.join("soloist.pid");
    let Ok(raw) = fs::read_to_string(&pid_file) else {
        return;
    };
    let Ok(pid) = raw.trim().parse::<u32>() else {
        return;
    };
    if pid == 0 || pid == std::process::id() {
        return;
    }
    if let Ok(g) = STATE.lock() {
        if g.child.as_ref().map(|c| c.id()) == Some(pid) {
            return;
        }
    }
    let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE;
    let Ok(handle) = (unsafe { OpenProcess(access, false, pid) }) else {
        // Already gone (or not ours to touch): drop the stale pid file.
        let _ = fs::remove_file(&pid_file);
        return;
    };
    let mut buf = vec![0u16; 4096];
    let mut len = buf.len() as u32;
    let queried = unsafe {
        QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
    }
    .is_ok()
        && len > 0;
    let image_matches = queried && {
        let image = String::from_utf16_lossy(&buf[..len as usize]);
        let norm = |p: &str| p.replace('/', "\\").to_lowercase();
        norm(&image) == norm(&exe.to_string_lossy())
    };
    if image_matches {
        unsafe {
            let _ = TerminateProcess(handle, 1);
            let _ = WaitForSingleObject(handle, 3000);
        }
        let _ = fs::remove_file(&pid_file);
    }
    unsafe {
        let _ = CloseHandle(handle);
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

    on_change(SoloistStatus::Starting);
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
    let stage_dir = dir.join("staging_extract");
    let _ = fs::remove_dir_all(&stage_dir);
    fs::create_dir_all(&stage_dir).map_err(|e| format!("建立 Soloist 暫存目錄失敗：{e}"))?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .user_agent("NyxNative/0.6")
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
    let stage_clone = stage_dir.clone();
    let extract_res = tokio::task::spawn_blocking(move || {
        let zp = zip_clone.to_string_lossy().replace('\'', "''");
        let sd = stage_clone.to_string_lossy().replace('\'', "''");
        let script = format!(
            "$ErrorActionPreference='Stop'; \
             Add-Type -AssemblyName System.IO.Compression.FileSystem; \
             $dest = [System.IO.Path]::GetFullPath('{sd}'); \
             if (-not $dest.EndsWith([System.IO.Path]::DirectorySeparatorChar)) {{ $dest += [System.IO.Path]::DirectorySeparatorChar }}; \
             $z = [System.IO.Compression.ZipFile]::OpenRead('{zp}'); \
             try {{ \
               foreach ($e in $z.Entries) {{ \
                 $full = [System.IO.Path]::GetFullPath([System.IO.Path]::Combine($dest, $e.FullName)); \
                 if (-not $full.StartsWith($dest, [System.StringComparison]::OrdinalIgnoreCase)) {{ \
                   throw ('Unsafe ZIP path: ' + $e.FullName) \
                 }}; \
                 if ($e.FullName.EndsWith('/') -or $e.FullName.EndsWith('\\')) {{ \
                   [System.IO.Directory]::CreateDirectory($full) | Out-Null \
                 }} else {{ \
                   [System.IO.Directory]::CreateDirectory([System.IO.Path]::GetDirectoryName($full)) | Out-Null; \
                   [System.IO.Compression.ZipFileExtensions]::ExtractToFile($e, $full, $true) \
                 }} \
               }} \
             }} finally {{ $z.Dispose() }}"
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
    let staged_exe = stage_dir.join("soloist.exe");
    if !extract_res.status.success() || !staged_exe.is_file() {
        let stderr = String::from_utf8_lossy(&extract_res.stderr);
        let _ = fs::remove_dir_all(&stage_dir);
        return Err(format!("解壓 soloist.exe 失敗：{}", stderr.trim()));
    }

    let bak_exe = dir.join("soloist.exe.bak");
    let had_old = exe.is_file();
    if had_old {
        let _ = fs::remove_file(&bak_exe);
        if let Err(e) = fs::rename(&exe, &bak_exe) {
            let _ = fs::remove_dir_all(&stage_dir);
            return Err(format!("無法替換舊版 soloist.exe（檔案可能被佔用）：{e}"));
        }
    }

    if let Err(e) = fs::rename(&staged_exe, &exe) {
        if had_old {
            let _ = fs::rename(&bak_exe, &exe);
        }
        let _ = fs::remove_dir_all(&stage_dir);
        return Err(format!("安裝新版 soloist.exe 失敗：{e}"));
    }

    if let Ok(entries) = fs::read_dir(&stage_dir) {
        for ent in entries.flatten() {
            let src = ent.path();
            let dst = dir.join(ent.file_name());
            if src.is_file() {
                let _ = fs::remove_file(&dst);
                let _ = fs::rename(&src, &dst);
            }
        }
    }
    let _ = fs::remove_file(&bak_exe);
    let _ = fs::remove_dir_all(&stage_dir);
    Ok(exe)
}

fn auth_reply(event: &Value) -> Option<bool> {
    if event.get("type")?.as_str()? != "auth_state" {
        return None;
    }
    event.get("logged_in")?.as_bool()
}

fn retry_delay(attempt: u32) -> Option<Duration> {
    [1, 2, 4, 8, 15].get(attempt.checked_sub(1)? as usize).copied().map(Duration::from_secs)
}

fn socket_stale(confirmed: bool, age: Duration, silent: Duration) -> bool {
    let limit = Duration::from_secs(18);
    (!confirmed && age >= limit) || silent >= limit
}

/// The clock also runs while the computer sleeps, so a long gap between two checks
/// says nothing about Soloist. It gets the full time to answer again.
fn was_asleep(since_last_check: Duration) -> bool {
    since_last_check >= Duration::from_secs(10)
}

/// Serves one connection until it fails, closes or stops answering. A device that is not paired
/// yet does answer, so it may wait for as long as it takes.
async fn watch_socket<S>(
    mut socket: tokio_tungstenite::WebSocketStream<S>,
    mut rx: mpsc::UnboundedReceiver<String>,
    mut receive: impl FnMut(&Value),
) where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut started = Instant::now();
    let mut last_reply = started;
    let mut last_tick = started;
    let mut confirmed = false;
    let mut signed_in = false;
    let mut beat = 0u32;
    loop {
        let outgoing = tokio::select! {
            _ = tick.tick() => {
                let now = Instant::now();
                if was_asleep(now.duration_since(last_tick)) {
                    started = now;
                    last_reply = now;
                }
                last_tick = now;
                if socket_stale(confirmed, started.elapsed(), last_reply.elapsed()) { break; }
                beat = beat.wrapping_add(1);
                if !signed_in {
                    WsMessage::Text(json!({"type":"get_auth_state"}).to_string().into())
                } else if beat % 3 == 1 {
                    // Auth changes may only be published once. The WebSocket itself
                    // can prove liveness without another account state transition.
                    WsMessage::Ping(Default::default())
                } else if beat % 3 == 2 || LIVE_PLAYBACK.lock().is_ok_and(|st| st.snap.playing) {
                    WsMessage::Text(json!({"type":"get_state"}).to_string().into())
                } else { continue; }
            }
            msg = rx.recv() => match msg { Some(msg) => WsMessage::Text(msg.into()), None => break },
            incoming = socket.next() => {
                match incoming {
                    Some(Ok(WsMessage::Text(text))) => {
                        if let Ok(v) = serde_json::from_str::<Value>(&text) {
                            last_reply = Instant::now();
                            if let Some(ok) = auth_reply(&v) {
                                confirmed = true;
                                signed_in = ok;
                            }
                            if signed_in || auth_reply(&v).is_some() { receive(&v); }
                        }
                    }
                    Some(Ok(WsMessage::Pong(_) | WsMessage::Ping(_))) => last_reply = Instant::now(),
                    Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
                continue;
            }
        };
        let write = socket.send(outgoing);
        if !matches!(tokio::time::timeout(Duration::from_secs(4), write).await, Ok(Ok(()))) {
            break;
        }
    }
}

async fn run_soloist_lifecycle(
    gen: u64,
    api_key: String,
    init_vol: u32,
    on_change: Arc<dyn Fn(SoloistStatus) + Send + Sync>,
    on_playback: Arc<dyn Fn(SpotifyPlaybackState) + Send + Sync>,
) {
    let mut force_redownload = !binary_path().is_file();
    let mut redownloaded_once = false;
    let mut consecutive_failures: u32 = 0;

    loop {
        if force_redownload {
            if !set_status(gen, SoloistStatus::Downloading, &on_change) {
                return;
            }
        } else if !set_status(gen, SoloistStatus::Starting, &on_change) {
            return;
        }

        let exe = match ensure_binary(force_redownload).await {
            Ok(p) => {
                force_redownload = false;
                p
            }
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
        let addr_file = ddir.join("ws.addr");
        let _ = fs::remove_file(ddir.join("ws.port"));
        let _ = fs::remove_file(&addr_file);
        // A leftover soloist.exe from a previous run would hold the device
        // registration and fight the new instance for pairing.
        kill_orphan_soloist(&exe, &ddir);

        // Provision API key via stdin so it is never exposed in the daemon's
        // command-line arguments (visible via WMI / Process Explorer).
        if let Err(e) = provision_api_key(&exe, &ddir, &api_key) {
            set_status(gen, SoloistStatus::Error(e), &on_change);
            return;
        }

        let spawn_res = Command::new(&exe)
            .args([
                "--device-name",
                SOLOIST_DEVICE_NAME,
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

        let mut child = match spawn_res {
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

        assign_child_to_job(&child);

        let stderr_tail: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
        if let Some(mut se) = child.stderr.take() {
            let tail_clone = Arc::clone(&stderr_tail);
            std::thread::spawn(move || {
                let mut buf = [0u8; 2048];
                loop {
                    match se.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let chunk = String::from_utf8_lossy(&buf[..n]);
                            if let Ok(mut t) = tail_clone.lock() {
                                t.push_str(&chunk);
                                if t.len() > 8192 {
                                    let cut = t.len() - 4096;
                                    let safe_cut = t
                                        .char_indices()
                                        .find(|(i, _)| *i >= cut)
                                        .map(|(i, _)| i)
                                        .unwrap_or(0);
                                    t.drain(..safe_cut);
                                }
                            }
                        }
                    }
                }
            });
        }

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

        let mut ws_port: Option<u16> = None;
        let mut exited_code: Option<(i32, String)> = None;
        for _ in 0..55 {
            tokio::time::sleep(Duration::from_millis(150)).await;
            if let Some(port) = published_port(&ddir) {
                ws_port = Some(port);
                break;
            }
            if let Ok(mut g) = STATE.lock() {
                if g.gen != gen {
                    return;
                }
                if let Some(ref mut ch) = g.child {
                    if let Ok(Some(st)) = ch.try_wait() {
                        let code = st.code().unwrap_or(-1);
                        let err_txt = stderr_tail
                            .lock()
                            .map(|t| t.clone())
                            .unwrap_or_default();
                        g.child = None;
                        exited_code = Some((code, err_txt));
                        break;
                    }
                }
            }
        }

        if let Some((code, err_txt)) = exited_code {
            if code == 10 && !redownloaded_once {
                redownloaded_once = true;
                force_redownload = true;
                continue;
            }
            clear_live_playback(&on_playback);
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

        let Some(mut port) = ws_port else {
            if let Ok(mut g) = STATE.lock() {
                if g.gen == gen {
                    kill_child_locked(&mut g);
                }
            }
            clear_live_playback(&on_playback);
            set_status(
                gen,
                SoloistStatus::Error("Soloist 本地 WebSocket 啟動逾時".to_string()),
                &on_change,
            );
            return;
        };

        let raw_addr = fs::read_to_string(&addr_file)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && is_loopback_addr(s))
            .unwrap_or_else(|| "127.0.0.1".to_string());


        // Two short reconnects to the same owned process before a cold restart.
        let mut warm_attempts = 0;
        loop {
            let ws_url = format!("ws://{raw_addr}:{port}");
            let handshake =
                tokio::time::timeout(Duration::from_secs(5), tokio_tungstenite::connect_async(&ws_url)).await;
            if let Ok(Ok((socket, _))) = handshake {
                let connected_at = Instant::now();
                let (tx, rx) = mpsc::unbounded_channel::<String>();
                {
                    let Ok(mut g) = STATE.lock() else { return };
                    if g.gen != gen {
                        return;
                    }
                    g.ws_tx = Some(tx);
                }
                watch_socket(socket, rx, |v| handle_ws_event(gen, v, &on_change, &on_playback)).await;
                if connected_at.elapsed() >= Duration::from_secs(60) {
                    consecutive_failures = 0;
                    warm_attempts = 0;
                }
            }
            consecutive_failures += 1;
            let delay = retry_delay(consecutive_failures);
            let warm = {
                let Ok(mut g) = STATE.lock() else { return };
                if g.gen != gen {
                    return;
                }
                g.ws_tx = None;
                g.logged_in = false;
                let alive = g.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
                let warm = alive && warm_attempts < 2 && delay.is_some();
                if !warm {
                    kill_child_locked(&mut g);
                }
                warm
            };
            let Some(delay) = delay else {
                set_status(
                    gen,
                    SoloistStatus::Error("Soloist 無回應，請在「連線」分頁重試".into()),
                    &on_change,
                );
                clear_live_playback(&on_playback);
                return;
            };
            if !set_status(gen, SoloistStatus::Reconnecting(consecutive_failures), &on_change) {
                return;
            }
            if warm {
                warm_attempts += 1;
                let paused = LIVE_PLAYBACK.lock().ok().map(|mut st| {
                    let pos = st.current_pos_sec();
                    st.seek_hold_until = None;
                    st.snap.playing = false;
                    st.snap.active = false;
                    st.set_anchor(pos * 1000.0, None, 0.0);
                    st.snapshot()
                });
                if let Some(snap) = paused {
                    on_playback(snap);
                }
            } else {
                clear_live_playback(&on_playback);
            }
            tokio::time::sleep(delay).await;
            if !warm {
                break;
            }
            if let Some(fresh) = published_port(&ddir) {
                port = fresh;
            } else {
                if let Ok(mut g) = STATE.lock() {
                    if g.gen != gen {
                        return;
                    }
                    kill_child_locked(&mut g);
                }
                clear_live_playback(&on_playback);
                break;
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
        audio_traits: if get_preferred_quality() == "lossless" {
            vec!["lossless".to_string()]
        } else {
            Vec::new()
        },
    })
}


const QUEUE_REFILL_AT: usize = 6;

fn shuffle_uris<T>(uris: &mut [T]) {
    // Fisher-Yates with a xorshift64* seeded from the clock; no rand crate.
    let mut seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15)
        | 1;
    for i in (1..uris.len()).rev() {
        seed ^= seed >> 12;
        seed ^= seed << 25;
        seed ^= seed >> 27;
        let r = seed.wrapping_mul(0x2545_F491_4F6C_DD1D);
        uris.swap(i, (r % (i as u64 + 1)) as usize);
    }
}

fn uri_track_id(uri: &str) -> &str {
    uri.rsplit(':').next().unwrap_or(uri)
}

/// Feed the next window of pending tracks into Soloist's manual queue when it
/// runs low. Called from queue_changed / track_changed; refill_inflight
/// prevents duplicate sends before Soloist echoes the updated queue.
fn maybe_refill_queue(_upcoming_len: usize) {}

fn handle_ws_event(
    gen: u64,
    v: &Value,
    on_change: &Arc<dyn Fn(SoloistStatus) + Send + Sync>,
    on_playback: &Arc<dyn Fn(SpotifyPlaybackState) + Send + Sync>,
) {
    if !STATE.lock().is_ok_and(|g| g.gen == gen) {
        return;
    }
    let ev_type = v.get("type").and_then(Value::as_str).unwrap_or("");
    match ev_type {
        "auth_state" => {
            let Some(logged_in) = auth_reply(v) else { return };
            let previous = {
                let Ok(mut g) = STATE.lock() else { return };
                if g.gen != gen {
                    return;
                }
                std::mem::replace(&mut g.logged_in, logged_in)
            };
            let next = if logged_in { SoloistStatus::Ready } else { SoloistStatus::WaitingPair };
            if !set_status(gen, next, on_change) {
                return;
            }
            if logged_in && !previous {
                let _ = send_ws_json(json!({ "type": "get_state" }));
                let _ = send_ws_json(json!({ "type": "command", "command": "get_queue", "limit": 25 }));
            } else if !logged_in && (previous || get_live_playback().now_playing.is_some()) {
                clear_live_playback(on_playback);
            }
        }
        "playback_state" => {
            let (snap_opt, need_queue) = {
                let Ok(mut st) = LIVE_PLAYBACK.lock() else {
                    return;
                };
                let prev_id = st
                    .snap
                    .now_playing
                    .as_ref()
                    .map(|t| t.id.clone())
                    .unwrap_or_default();
                if let Some(status) = v.get("status").and_then(Value::as_str) {
                    st.snap.playing = status.eq_ignore_ascii_case("playing");
                    st.snap.active =
                        !status.eq_ignore_ascii_case("idle") || v.get("item").is_some_and(|i| !i.is_null());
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
                let new_id = st
                    .snap
                    .now_playing
                    .as_ref()
                    .map(|t| t.id.clone())
                    .unwrap_or_default();
                let track_changed = !new_id.is_empty() && new_id != prev_id;
                let need_q = track_changed || (st.upcoming.is_empty() && !new_id.is_empty());
                (Some(st.snapshot()), need_q)
            };
            if let Some(snap) = snap_opt {
                on_playback(snap);
            }
            if need_queue {
                let _ = send_ws_json(json!({ "type": "command", "command": "get_queue", "limit": 25 }));
            }
        }
        "track_changed" => {
            if let Some(item) = v.get("item").filter(|i| i.is_object()) {
                if let Some(tr) = parse_soloist_item(item) {
                    let (snap, prev_remaining) = {
                        let Ok(mut st) = LIVE_PLAYBACK.lock() else {
                            return;
                        };
                        let prev_remaining = st.snap.duration_sec - st.current_pos_sec();
                        let same_track = st
                            .snap
                            .now_playing
                            .as_ref()
                            .is_some_and(|p| p.id == tr.id);
                        if st.expecting_id.as_deref() == Some(tr.id.as_str()) {
                            st.expecting_id = None;
                        }
                        if !same_track {
                            if let Some(next) = st.session_uris.get(st.session_idx + 1) {
                                if uri_track_id(next) == tr.id {
                                    st.session_idx += 1;
                                    st.played_since_start += 1;
                                }
                            }
                        }
                        st.snap.duration_sec = tr.duration_ms as f64 / 1000.0;
                        st.snap.now_playing = Some(tr.clone());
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
                        (st.snapshot(), prev_remaining)
                    };
                    on_playback(snap);
                    // At a natural end Soloist advances into its own leftover queue;
                    // while Nyx owns the queue, its next song plays instead.
                    let next_move = LIVE_PLAYBACK
                        .lock()
                        .map(|mut st| st.on_engine_track(&tr, prev_remaining <= 3.0))
                        .unwrap_or(EngineMove::Follow);
                    match next_move {
                        EngineMove::Follow => {}
                        EngineMove::PlayOwnNext => {
                            if let Some(uri) = advance_own_queue() {
                                let _ = send_ws_json(json!({ "type": "command", "command": "activate" }));
                                let _ = send_ws_json(json!({ "type": "command", "command": "play", "uri": uri }));
                            }
                        }
                        EngineMove::Stop => {
                            let _ = send_ws_json(json!({ "type": "command", "command": "pause" }));
                        }
                    }
                    // Reset inflight here too: if a queue_changed echo was
                    // lost, refill must not stall for the rest of the session.
                    let upcoming_len = LIVE_PLAYBACK
                        .lock()
                        .map(|mut g| {
                            g.refill_inflight = false;
                            g.upcoming.len()
                        })
                        .unwrap_or(usize::MAX);
                    maybe_refill_queue(upcoming_len);
                    let _ = send_ws_json(json!({ "type": "command", "command": "get_queue", "limit": 25 }));
                    tokio::spawn(async {
                        tokio::time::sleep(Duration::from_millis(400)).await;
                        request_state_sync();
                    });
                }
            }
        }
        "playback_changed" => {
            if let Some(status) = v.get("status").and_then(Value::as_str) {
                let playing = status.eq_ignore_ascii_case("playing");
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
                    tokio::spawn(async {
                        tokio::time::sleep(Duration::from_millis(400)).await;
                        request_state_sync();
                    });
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
                    let explicit_spd = v
                        .pointer("/position/speed")
                        .or_else(|| v.get("speed"))
                        .and_then(Value::as_f64);
                    let spd = explicit_spd.unwrap_or(if st.snap.playing { 1.0 } else { 0.0 });
                    if explicit_spd.is_some() {
                        st.snap.playing = spd > 0.01;
                    }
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
            let upcoming_len = upcoming.len();
            let snap = {
                let Ok(mut st) = LIVE_PLAYBACK.lock() else {
                    return;
                };
                st.upcoming = upcoming;
                st.refill_inflight = false;
                st.rebuild_queue();
                st.snapshot()
            };
            on_playback(snap);
            maybe_refill_queue(upcoming_len);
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
                "Soloist 音訊引擎尚未就緒，請確認已完成手機／網頁版 Spotify 選取「Nyx Soloist」配對"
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

/// Pop the next own-queue track and mark it expected; returns its URI.
fn advance_own_queue() -> Option<String> {
    LIVE_PLAYBACK.lock().ok()?.advance().as_ref().map(track_uri)
}

fn play_uri(uri: &str) -> Result<(), String> {
    let _ = send_ws_json(json!({ "type": "command", "command": "activate" }));
    send_ws_json(json!({ "type": "command", "command": "play", "uri": uri }))
}

/// Appends the songs that follow the part Soloist reported when Nyx took the queue over.
/// Returns false when the end of the list could not be recovered.
async fn append_context_rest(rest: ContextRest) -> bool {
    let kept_all = !rest.truncated;
    let mut parts = rest.uri.as_deref().unwrap_or("").rsplit(':');
    let (Some(id), Some(kind @ ("album" | "playlist"))) = (parts.next(), parts.next()) else {
        return kept_all;
    };
    let Ok(detail) = crate::spotify_api::fetch_collection_detail(kind, id).await else {
        return kept_all;
    };
    if !rest.shuffle && !detail.tracks.iter().any(|t| Some(&t.id) == rest.skip.last()) {
        return kept_all;
    }
    let more = rest.pick(&detail.tracks);
    let Ok(mut st) = LIVE_PLAYBACK.lock() else {
        return false;
    };
    // Something else was started while the list loaded.
    if !st.session_tracks.first().is_some_and(|t| t.id == rest.own_id) {
        return true;
    }
    st.session_uris.extend(more.iter().map(track_uri));
    st.session_tracks.extend(more.iter().cloned());
    st.pending_tracks.extend(more);
    st.sync_pending_uris();
    st.rebuild_queue();
    true
}

/// Removes or moves an upcoming song. Returns false when songs beyond the visible part of
/// the queue were lost.
pub async fn edit_queue(edit: QueueEdit) -> Result<bool, String> {
    if !is_ready() {
        return Err("Soloist 尚未就緒".to_string());
    }
    let rest = LIVE_PLAYBACK
        .lock()
        .map_err(|_| "無法存取待播清單".to_string())?
        .edit_queue(&edit)?;
    Ok(match rest {
        Some(rest) => append_context_rest(rest).await,
        None => true,
    })
}

pub fn play_tracks(tracks: &[AgentTrack], start_idx: usize, shuffle: bool) -> Result<(), String> {
    if !is_ready() {
        return Err(if matches!(get_status(), SoloistStatus::WaitingPair) {
            "請先在手機或網頁 Spotify 的裝置列表點選「Nyx Soloist」完成一次性配對！".to_string()
        } else {
            "請先於「外觀與設定」貼上 Spotify Soloist API Key 啟動官方無損音訊引擎".to_string()
        });
    }
    let tracks: Vec<AgentTrack> = tracks.iter().filter(|t| !t.id.is_empty()).cloned().collect();
    if tracks.is_empty() {
        return Err("沒有可播放的 Spotify 曲目".to_string());
    }
    let uris: Vec<String> = tracks.iter().map(|t| format!("spotify:track:{}", t.id)).collect();
    let idx = start_idx.min(tracks.len().saturating_sub(1));
    // Nyx owns the queue: Soloist has no clear-queue command and
    // add_to_queue appends behind the previous session's queue, so only
    // the start track is sent; next/natural-end advance pending_tracks.
    let mut upcoming: Vec<AgentTrack> = tracks[idx + 1..].to_vec();
    if shuffle {
        shuffle_uris(&mut upcoming);
    }
    if let Ok(mut st) = LIVE_PLAYBACK.lock() {
        // Keep whatever was queued before, behind the new session.
        let old_tail: Vec<AgentTrack> = if !st.pending_tracks.is_empty() {
            st.pending_tracks.clone()
        } else {
            st.upcoming.clone()
        };
        upcoming.extend(old_tail.into_iter().filter(|t| !t.id.is_empty() && t.id != tracks[idx].id));
        st.session_uris = uris.clone();
        st.session_tracks = tracks.clone();
        st.session_idx = idx;
        st.played_since_start = 0;
        st.pending_tracks = upcoming;
        st.sync_pending_uris();
        st.own_id = tracks[idx].id.clone();
        st.history.clear();
        st.edited = false;
        st.context_uri = None;
        st.context_played.clear();
        st.expecting_id = Some(tracks[idx].id.clone());
        st.refill_inflight = false;
        st.rebuild_queue();
    }
    let _ = send_ws_json(json!({ "type": "command", "command": "activate" }));
    let _ = send_ws_json(json!({ "type": "command", "command": "set_shuffle", "enabled": shuffle }));
    send_ws_json(json!({
        "type": "command",
        "command": "play",
        "uri": uris[idx]
    }))?;
    Ok(())
}

pub fn play_context(uri: &str, shuffle: bool) -> Result<(), String> {
    if !is_ready() {
        return Err(if matches!(get_status(), SoloistStatus::WaitingPair) {
            "請先在手機或網頁 Spotify 的裝置列表點選「Nyx Soloist」完成一次性配對！".to_string()
        } else {
            "請先於「外觀與設定」貼上 Spotify Soloist API Key 啟動官方無損音訊引擎".to_string()
        });
    }
    if let Ok(mut st) = LIVE_PLAYBACK.lock() {
        st.release_queue();
        st.context_uri = Some(uri.to_string());
        st.context_played.clear();
    }
    let _ = send_ws_json(json!({ "type": "command", "command": "activate" }));
    let _ = send_ws_json(json!({ "type": "command", "command": "set_shuffle", "enabled": shuffle }));
    send_ws_json(json!({
        "type": "command",
        "command": "play",
        "uri": uri
    }))
}

/// Queues a song. Returns whether it went in right after the current one.
pub fn queue_track(track: &AgentTrack, play_next: bool) -> Result<bool, String> {
    if !is_ready() {
        return Err("Soloist 尚未就緒".to_string());
    }
    if let Ok(mut st) = LIVE_PLAYBACK.lock() {
        if !st.session_tracks.is_empty() {
            let at = if play_next { 0 } else { st.pending_tracks.len() };
            st.pending_tracks.insert(at, track.clone());
            st.sync_pending_uris();
            st.rebuild_queue();
            return Ok(play_next);
        }
    }
    send_ws_json(json!({
        "type": "command",
        "command": "add_to_queue",
        "uri": track_uri(track)
    }))?;
    let _ = send_ws_json(json!({ "type": "command", "command": "get_queue", "limit": 25 }));
    Ok(false)
}

pub fn control(action: &str, value: Option<f64>) -> Result<(), String> {
    if !is_ready() {
        return Err(if matches!(get_status(), SoloistStatus::WaitingPair) {
            "請先在手機或網頁 Spotify 的裝置列表點選「Nyx Soloist」完成一次性配對！".to_string()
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
            if let Some(uri) = advance_own_queue() {
                return play_uri(&uri);
            }
            if LIVE_PLAYBACK.lock().is_ok_and(|st| st.edited) {
                return Err("待播清單沒有下一首了".to_string());
            }
            let _ = send_ws_json(json!({ "type": "command", "command": "activate" }));
            let res = send_ws_json(json!({ "type": "command", "command": "skip_next" }));
            if res.is_ok() {
                let _ = send_ws_json(json!({ "type": "command", "command": "get_queue", "limit": 25 }));
            }
            res
        }
        "prev" => {
            let own_prev = LIVE_PLAYBACK.lock().ok().and_then(|mut st| {
                if st.session_tracks.is_empty() || st.history.is_empty() {
                    return None;
                }
                if st.current_pos_sec() >= 3.0 {
                    return Some(None);
                }
                Some(st.step_back().as_ref().map(track_uri))
            });
            match own_prev {
                Some(Some(uri)) => return play_uri(&uri),
                Some(None) => return control("seek", Some(0.0)),
                None => {}
            }
            // Soloist's own history starts at the track play_tracks began
            // with, so stepping before start_idx needs an explicit replay of
            // the previous track from the retained session list. Only do
            // this near the track start (otherwise prev means "restart").
            let replay: Option<(Vec<AgentTrack>, usize)> = LIVE_PLAYBACK.lock().ok().and_then(|st| {
                if st.played_since_start == 0
                    && st.session_idx > 0
                    && st.current_pos_sec() < 3.0
                    && !st.session_tracks.is_empty()
                {
                    Some((st.session_tracks.clone(), st.session_idx - 1))
                } else {
                    None
                }
            });
            if let Some((uris, idx)) = replay {
                return play_tracks(&uris, idx, false);
            }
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
                st.seek_hold_sec = sec;
                st.seek_hold_until = Some(Instant::now() + Duration::from_millis(1200));
            }
            send_ws_json(json!({ "type": "command", "command": "seek", "position_ms": ms }))
        }
        "volume" => {
            let pct = (value.unwrap_or(0.75).clamp(0.0, 1.0) * 100.0).round() as u32;
            send_ws_json(json!({ "type": "command", "command": "set_volume", "volume": pct }))
        }
        "shuffle" => {
            let en = value.unwrap_or(0.0) > 0.5;
            // The manual queue itself is not shuffled by Soloist; shuffle the
            // not-yet-queued remainder (already-queued window keeps its order)
            // and restore session order when shuffle is turned back off.
            if let Ok(mut st) = LIVE_PLAYBACK.lock() {
                if en {
                    shuffle_uris(&mut st.pending_tracks);
                } else if !st.session_tracks.is_empty() {
                    let order: std::collections::HashMap<String, usize> = st
                        .session_tracks
                        .iter()
                        .enumerate()
                        .map(|(i, t)| (t.id.clone(), i))
                        .collect();
                    st.pending_tracks
                        .sort_by_key(|t| order.get(&t.id).copied().unwrap_or(usize::MAX));
                }
                st.sync_pending_uris();
                st.rebuild_queue();
            }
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
        other => Err(format!("未知 Soloist control action：{other}")),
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
    let (rest, next) = {
        let mut st = LIVE_PLAYBACK
            .lock()
            .map_err(|_| "無法存取待播清單".to_string())?;
        let rest = st.adopt_queue()?;
        if idx > st.pending_tracks.len() {
            return Err("待播清單已經變動，請再試一次".to_string());
        }
        st.pending_tracks.drain(..idx - 1);
        (rest, st.advance())
    };
    if let Some(rest) = rest {
        tokio::spawn(append_context_rest(rest));
    }
    play_uri(&next.as_ref().map(track_uri).unwrap_or_default())
}

pub fn shutdown() {
    if let Ok(mut st) = LIVE_PLAYBACK.lock() {
        st.session_uris.clear();
        st.session_tracks.clear();
        st.pending_uris.clear();
        st.pending_tracks.clear();
        st.expecting_id = None;
        st.refill_inflight = false;
    }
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

fn provision_api_key(exe: &Path, ddir: &Path, api_key: &str) -> Result<(), String> {
    let mut child = Command::new(exe)
        .args([
            "setup-api-key",
            "--data-dir",
            &ddir.to_string_lossy(),
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("啟動 soloist setup-api-key 失敗：{e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(format!("{api_key}\n").as_bytes())
            .map_err(|e| format!("寫入 Soloist API Key 失敗：{e}"))?;
        let _ = stdin.flush();
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("等待 soloist setup-api-key 失敗：{e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("請確認 API Key 格式正確");
        return Err(format!("設定 Soloist API Key 失敗：{detail}"));
    }
    Ok(())
}

pub fn clear_user_session() {
    shutdown();
    if let Ok(mut st) = LIVE_PLAYBACK.lock() {
        *st = LiveAnchor::new();
    }
    let users_dir = data_dir().join("settings").join("Users");
    let _ = fs::remove_dir_all(&users_dir);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paired_socket_does_not_need_repeated_login_events() {
        let age = Duration::from_secs(300);
        let recent = Duration::from_secs(5);
        assert!(!socket_stale(true, age, recent));
        assert!(socket_stale(false, age, recent));
        assert!(socket_stale(true, age, Duration::from_secs(18)));
    }

    #[test]
    fn sleep_is_told_apart_from_a_late_check() {
        assert!(!was_asleep(Duration::from_secs(2)));
        assert!(!was_asleep(Duration::from_secs(6)));
        assert!(was_asleep(Duration::from_secs(600)));
    }

    #[test]
    fn bounded_retry_schedule() {
        assert_eq!((1..=5).map(|i| retry_delay(i).unwrap().as_secs()).collect::<Vec<_>>(), [1, 2, 4, 8, 15]);
        assert_eq!(retry_delay(6), None);
        assert_eq!(retry_delay(0), None);
    }

    #[test]
    fn device_presence_is_not_login() {
        assert_eq!(
            auth_reply(&json!({"type":"playback_state","device":{"name":"Nyx Soloist"},"is_active":true})),
            None
        );
        assert_eq!(auth_reply(&json!({"type":"auth_state","logged_in":"true"})), None);
        assert_eq!(auth_reply(&json!({"type":"auth_state","logged_in":false})), Some(false));
    }

    #[tokio::test]
    async fn socket_only_forwards_playback_between_login_and_logout() {
        use tokio_tungstenite::{tungstenite::protocol::Role, WebSocketStream};
        let (a, b) = tokio::io::duplex(8192);
        let client = WebSocketStream::from_raw_socket(a, Role::Client, None).await;
        let mut server = WebSocketStream::from_raw_socket(b, Role::Server, None).await;
        let (_tx, rx) = mpsc::unbounded_channel();
        let mut observed = Vec::new();
        let watch = watch_socket(client, rx, |v| observed.push(v["seq"].as_u64().unwrap()));
        let peer = async {
            let request = server.next().await.unwrap().unwrap().into_text().unwrap();
            assert_eq!(serde_json::from_str::<Value>(&request).unwrap()["type"], "get_auth_state");
            for event in [
                json!({"seq":1,"type":"playback_state","device_id":"foreign"}),
                json!({"seq":2,"type":"auth_state","logged_in":false}),
                json!({"seq":3,"type":"playback_state","status":"playing"}),
                json!({"seq":4,"type":"auth_state","logged_in":true}),
                json!({"seq":5,"type":"playback_state","status":"playing"}),
                json!({"seq":6,"type":"auth_state","logged_in":false}),
                json!({"seq":7,"type":"playback_state","status":"playing"}),
            ] {
                server.send(WsMessage::Text(event.to_string().into())).await.unwrap();
            }
            server.close(None).await.unwrap();
        };
        tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(watch, peer);
        })
        .await
        .unwrap();
        assert_eq!(observed, [2, 4, 5, 6]);
    }

    fn song(id: &str) -> AgentTrack {
        AgentTrack {
            id: id.to_string(),
            catalog_id: id.to_string(),
            title: id.to_uppercase(),
            ..Default::default()
        }
    }

    fn ids(list: &[AgentTrack]) -> String {
        list.iter().map(|t| t.id.as_str()).collect::<Vec<_>>().join("")
    }

    /// `current` playing from a context, with `upcoming` reported by Soloist.
    fn context(current: &str, upcoming: &str) -> LiveAnchor {
        let mut st = LiveAnchor::new();
        st.snap.now_playing = Some(song(current));
        st.upcoming = upcoming.chars().map(|c| song(&c.to_string())).collect();
        st.context_uri = Some("spotify:playlist:p".to_string());
        st.rebuild_queue();
        st
    }

    fn remove(index: usize, id: &str) -> QueueEdit {
        QueueEdit::Remove { index, id: id.to_string() }
    }

    #[test]
    fn editing_a_context_queue_takes_it_over() {
        let mut st = context("a", "bcd");
        let rest = st.edit_queue(&remove(2, "c")).unwrap().expect("context rest");
        assert_eq!(ids(&st.snap.queue), "abd");
        assert!(!rest.truncated);
        let all: Vec<AgentTrack> = "xabcdef".chars().map(|c| song(&c.to_string())).collect();
        assert_eq!(ids(&rest.pick(&all)), "ef");
        let shuffled = ContextRest { shuffle: true, ..rest };
        assert_eq!(shuffled.pick(&all).len(), 3);

        let mv = QueueEdit::Move { from: 2, to: 1, id: "d".to_string() };
        assert!(st.edit_queue(&mv).unwrap().is_none());
        assert_eq!(ids(&st.snap.queue), "adb");
    }

    #[test]
    fn own_queue_survives_songs_soloist_plays_by_itself() {
        let mut st = context("a", "bcd");
        st.edit_queue(&remove(1, "b")).unwrap();
        // The song ended and Soloist went on to the removed one.
        assert_eq!(st.on_engine_track(&song("b"), true), EngineMove::PlayOwnNext);
        assert_eq!(st.advance().unwrap().id, "c");
        st.snap.now_playing = Some(song("c"));
        st.expecting_id = None;
        assert_eq!(st.on_engine_track(&song("c"), false), EngineMove::Follow);
        // It then agrees with our queue.
        assert_eq!(st.on_engine_track(&song("d"), true), EngineMove::Follow);
        st.snap.now_playing = Some(song("d"));
        st.rebuild_queue();
        assert_eq!(ids(&st.snap.queue), "d");
        assert_eq!(st.on_engine_track(&song("e"), true), EngineMove::Stop);
    }

    #[test]
    fn skipping_on_another_device_releases_the_queue() {
        let mut st = context("a", "bcd");
        st.edit_queue(&remove(1, "b")).unwrap();
        assert_eq!(st.on_engine_track(&song("z"), false), EngineMove::Follow);
        assert!(st.session_tracks.is_empty() && !st.edited);
    }

    #[test]
    fn stepping_back_puts_the_current_song_first_in_line() {
        let mut st = context("a", "bcd");
        st.adopt_queue().unwrap();
        st.advance().unwrap();
        st.snap.now_playing = Some(song("b"));
        assert_eq!(st.step_back().unwrap().id, "a");
        st.snap.now_playing = Some(song("a"));
        st.rebuild_queue();
        assert_eq!(ids(&st.snap.queue), "abcd");
        assert!(st.step_back().is_none());
    }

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

    #[test]
    fn anchor_extrapolates_beyond_15_seconds() {
        let mut a = LiveAnchor::new();
        a.snap.duration_sec = 240.0;
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs_f64()
            * 1000.0;
        a.set_anchor(0.0, Some(now_ms - 45_000.0), 1.0);
        let pos = a.current_pos_sec();
        assert!((pos - 45.0).abs() < 1.0, "expected ~45.0s, got {pos}");
    }

    #[test]
    fn port_is_read_only_once_it_is_valid() {
        let dir = std::env::temp_dir().join(format!("nyx-port-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let port = dir.join("ws.port");
        let _ = fs::remove_file(&port);
        assert_eq!(published_port(&dir), None);
        for (text, expected) in [("", None), ("0", None), ("x", None), ("43718\n", Some(43718))] {
            fs::write(&port, text).unwrap();
            assert_eq!(published_port(&dir), expected);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn loopback_addr_check_accepts_only_local() {
        assert!(is_loopback_addr("127.0.0.1"));
        assert!(is_loopback_addr("localhost"));
        assert!(is_loopback_addr("::1"));
        assert!(is_loopback_addr(" [::1] "));
        assert!(!is_loopback_addr("0.0.0.0"));
        assert!(!is_loopback_addr("192.168.1.10"));
        assert!(!is_loopback_addr("example.com"));
        assert!(!is_loopback_addr(""));
    }

    #[test]
    fn quality_enum_code_mapping() {
        assert_eq!(quality_enum_code("lossless"), 5);
        assert_eq!(quality_enum_code("very-high"), 4);
        assert_eq!(quality_enum_code("high"), 3);
        assert_eq!(quality_enum_code("normal"), 2);
        assert_eq!(quality_enum_code("unknown"), 5);
    }
}
