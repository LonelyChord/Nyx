// Dual-engine router & native Apple Music RPC dispatcher for Nyx.
// Coordinates `am_agent` (AMPLibraryAgent COM lossless playback) and `am_api` (direct HTTP API),
// emitting the exact `engine-state` and `engine-rpc-result` events expected by `ui/app.js`.

use crate::am_agent::{self, AgentTrack};
use crate::am_api;
use crate::amp_compat;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::RwLock;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineMode {
    Native,
    Web,
}

impl Default for EngineMode {
    fn default() -> Self {
        EngineMode::Native
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EngineConfigFile {
    #[serde(default)]
    pub mode: EngineMode,
}

pub struct EngineModeState(pub RwLock<EngineMode>);

impl EngineModeState {
    pub fn get(&self) -> EngineMode {
        self.0.read().map(|g| *g).unwrap_or(EngineMode::Native)
    }

    pub fn set(&self, mode: EngineMode) {
        if let Ok(mut g) = self.0.write() {
            *g = mode;
        }
    }
}

fn config_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|d| d.join("engine_config.json"))
}

pub fn load_engine_mode(app: &AppHandle) -> EngineMode {
    let Some(path) = config_path(app) else {
        return EngineMode::Native;
    };
    let Ok(raw) = fs::read_to_string(&path) else {
        return EngineMode::Native;
    };
    serde_json::from_str::<EngineConfigFile>(&raw)
        .map(|c| c.mode)
        .unwrap_or(EngineMode::Native)
}

pub fn save_engine_mode(app: &AppHandle, mode: EngineMode) {
    let Some(path) = config_path(app) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(s) = serde_json::to_string_pretty(&EngineConfigFile { mode }) {
        let _ = fs::write(&path, s);
    }
}

/// Script injected ONLY into the temporary `"login"` WebView2 window during native-mode sign-in.
/// Captures `musicUserToken`, `developerToken`, and `storefrontId` once Apple ID auth succeeds,
/// emits `native-login-captured`, and lets the host immediately close & destroy the WebView.
pub const LOGIN_CAPTURE_JS: &str = r#"(function () {
  if (window.top !== window.self) return;
  if (window.__NYX_LOGIN_CAPTURE__) return;
  window.__NYX_LOGIN_CAPTURE__ = true;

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

      const invoker =
        (window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke) ||
        (window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke);
      if (!invoker) return;

      sent = true;
      const payload = {
        userToken,
        developerToken: mk ? String(mk.developerToken || "").trim() : "",
        storefront: mk ? String(mk.storefrontId || "tw").trim() : "tw",
        userName: "",
        userAvatar: ""
      };
      Promise.resolve(
        invoker("plugin:event|emit", { event: "native-login-captured", payload })
      ).catch(() => { sent = false; });
    } catch (_) {}
  }

  document.addEventListener("musickitloaded", tryCapture);
  setInterval(tryCapture, 550);
})();"#;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatusInfo {
    pub mode: EngineMode,
    pub native_installed: bool,
    pub native_connected: bool,
    pub native_version: Option<String>,
    pub authorized: bool,
    pub storefront: String,
    pub sample_rate: Option<u64>,
    pub bit_depth: Option<u64>,
    pub audio_format: Option<String>,
    pub last_error: Option<String>,
}

pub fn get_engine_status(app: &AppHandle) -> EngineStatusInfo {
    let mode = app.state::<EngineModeState>().get();
    let snap = am_agent::get_snapshot();
    let install = amp_compat::detect_install_info(snap.agent_pid);
    let auth = am_api::get_auth_snapshot();
    EngineStatusInfo {
        mode,
        native_installed: install.installed,
        native_connected: snap.connected,
        native_version: snap.package_version.or(install.package_version),
        authorized: !auth.user_token.trim().is_empty(),
        storefront: auth.storefront,
        sample_rate: snap.sample_rate,
        bit_depth: snap.bit_depth,
        audio_format: snap.audio_format,
        last_error: snap.last_error,
    }
}

pub fn emit_native_state(app: &AppHandle) {
    let snap = am_agent::get_snapshot();
    let auth = am_api::get_auth_snapshot();
    let payload = json!({
        "ready": true,
        "engineMode": "native",
        "nativeConnected": snap.connected,
        "agentVersion": snap.package_version,
        "sampleRate": snap.sample_rate,
        "bitDepth": snap.bit_depth,
        "audioFormat": snap.audio_format,
        "authorized": !auth.user_token.trim().is_empty(),
        "userName": auth.user_name,
        "userAvatar": auth.user_avatar,
        "storefront": auth.storefront,
        "playing": snap.playing,
        "positionSec": snap.position_sec,
        "durationSec": snap.duration_sec,
        "volume": snap.volume,
        "shuffleMode": snap.shuffle_mode,
        "repeatMode": snap.repeat_mode,
        "nowPlaying": snap.now_playing,
        "queue": snap.queue,
    });
    let _ = app.emit_to("main", "engine-state", payload);
}

fn emit_rpc_result(app: &AppHandle, id: String, data: Value) {
    let _ = app.emit_to("main", "engine-rpc-result", json!({ "id": id, "data": data }));
}

fn find_track_index(
    tracks: &[AgentTrack],
    wanted_id: &str,
    wanted_cat: &str,
    wanted_title: &str,
    wanted_artist: &str,
) -> Option<usize> {
    if !wanted_id.is_empty() || !wanted_cat.is_empty() {
        if let Some(idx) = tracks.iter().position(|t| {
            (!wanted_id.is_empty() && (t.id == wanted_id || t.catalog_id == wanted_id))
                || (!wanted_cat.is_empty() && (t.id == wanted_cat || t.catalog_id == wanted_cat))
        }) {
            return Some(idx);
        }
    }
    if !wanted_title.is_empty() {
        let wt = wanted_title.to_lowercase();
        let wa = wanted_artist.to_lowercase();
        if let Some(idx) = tracks.iter().position(|t| {
            t.title.trim().to_lowercase() == wt
                && (wa.is_empty() || t.artist.trim().to_lowercase() == wa)
        }) {
            return Some(idx);
        }
    }
    None
}

fn random_index(len: usize) -> usize {
    if len <= 1 {
        return 0;
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as usize)
        .unwrap_or(0);
    nanos % len
}

pub fn dispatch_native_rpc(app: AppHandle, id: String, method: String, params: Value) {
    tauri::async_runtime::spawn(async move {
        let result = execute_native_rpc(&app, &method, &params).await;
        match result {
            Ok(data) => emit_rpc_result(&app, id, data),
            Err(err) => emit_rpc_result(&app, id, json!({ "ok": false, "error": err })),
        }
    });
}

async fn execute_native_rpc(app: &AppHandle, method: &str, params: &Value) -> Result<Value, String> {
    match method {
        "getState" => {
            emit_native_state(app);
            Ok(json!({ "ok": true }))
        }
        "togglePlay" => {
            tokio::task::spawn_blocking(|| am_agent::control("toggle", None))
                .await
                .map_err(|e| e.to_string())??;
            emit_native_state(app);
            Ok(json!({ "ok": true }))
        }
        "pause" => {
            tokio::task::spawn_blocking(|| am_agent::control("pause", None))
                .await
                .map_err(|e| e.to_string())??;
            emit_native_state(app);
            Ok(json!({ "ok": true }))
        }
        "next" => {
            tokio::task::spawn_blocking(|| am_agent::control("next", None))
                .await
                .map_err(|e| e.to_string())??;
            emit_native_state(app);
            Ok(json!({ "ok": true }))
        }
        "previous" => {
            tokio::task::spawn_blocking(|| am_agent::control("prev", None))
                .await
                .map_err(|e| e.to_string())??;
            emit_native_state(app);
            Ok(json!({ "ok": true }))
        }
        "seek" => {
            let sec = params.get("sec").and_then(Value::as_f64).unwrap_or(0.0);
            tokio::task::spawn_blocking(move || am_agent::control("seek", Some(sec)))
                .await
                .map_err(|e| e.to_string())??;
            emit_native_state(app);
            Ok(json!({ "ok": true }))
        }
        "setVolume" => {
            let vol = params
                .get("volume")
                .and_then(Value::as_f64)
                .unwrap_or(1.0)
                .clamp(0.0, 1.0);
            tokio::task::spawn_blocking(move || am_agent::control("volume", Some(vol)))
                .await
                .map_err(|e| e.to_string())??;
            emit_native_state(app);
            Ok(json!({ "ok": true }))
        }
        "toggleShuffle" => {
            let cur = am_agent::get_snapshot().shuffle_mode;
            let next = if cur > 0 { 0.0 } else { 1.0 };
            tokio::task::spawn_blocking(move || am_agent::control("shuffle", Some(next)))
                .await
                .map_err(|e| e.to_string())??;
            emit_native_state(app);
            Ok(json!({ "ok": true }))
        }
        "cycleRepeat" => {
            let cur = am_agent::get_snapshot().repeat_mode;
            let next = ((cur + 1) % 3) as f64;
            tokio::task::spawn_blocking(move || am_agent::control("repeat", Some(next)))
                .await
                .map_err(|e| e.to_string())??;
            emit_native_state(app);
            Ok(json!({ "ok": true }))
        }
        "playQueueIndex" => {
            let idx = params.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            tokio::task::spawn_blocking(move || am_agent::play_queue_index(idx))
                .await
                .map_err(|e| e.to_string())??;
            emit_native_state(app);
            Ok(json!({ "ok": true }))
        }
        "playItem" => {
            let kind = params.get("type").and_then(Value::as_str).unwrap_or("song");
            let target_id = params.get("id").and_then(Value::as_str).unwrap_or("").trim();
            if target_id.is_empty() {
                return Err("缺少播放項目識別碼".to_string());
            }

            if kind == "stations" || kind == "station" {
                let tracks = am_api::fetch_station_tracks(target_id).await?;
                tokio::task::spawn_blocking(move || am_agent::play_tracks(tracks, 0, false, true))
                    .await
                    .map_err(|e| e.to_string())??;
                emit_native_state(app);
                return Ok(json!({ "ok": true }));
            }

            let is_collection = matches!(
                kind,
                "albums" | "album" | "library-albums" | "playlists" | "playlist" | "library-playlists"
            );

            let tracks = if is_collection {
                let (_, tr) = am_api::fetch_collection_tracks(kind, target_id, None, 5).await?;
                tr
            } else {
                am_api::resolve_tracks_by_ids(&[target_id.to_string()]).await?
            };
            if tracks.is_empty() {
                return Err("沒有可播放的歌曲".to_string());
            }

            let shuffle = params.get("shuffle").and_then(Value::as_bool).unwrap_or(false);
            let wanted_id = params.get("songId").and_then(Value::as_str).unwrap_or("").trim();
            let wanted_cat = params.get("catalogId").and_then(Value::as_str).unwrap_or("").trim();
            let wanted_title = params.get("title").and_then(Value::as_str).unwrap_or("").trim();
            let wanted_artist = params.get("artist").and_then(Value::as_str).unwrap_or("").trim();

            let start_idx = if shuffle {
                random_index(tracks.len())
            } else if let Some(exact) =
                find_track_index(&tracks, wanted_id, wanted_cat, wanted_title, wanted_artist)
            {
                exact
            } else if let Some(sw) = params.get("startWith").and_then(Value::as_u64) {
                (sw as usize).min(tracks.len() - 1)
            } else {
                0
            };

            tokio::task::spawn_blocking(move || {
                am_agent::play_tracks(tracks, start_idx, shuffle, true)
            })
            .await
            .map_err(|e| e.to_string())??;
            emit_native_state(app);
            Ok(json!({ "ok": true }))
        }
        "playTrackList" => {
            let ids: Vec<String> = params
                .get("ids")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            if ids.is_empty() {
                return Err("沒有可播放的歌曲".to_string());
            }
            let tracks = am_api::resolve_tracks_by_ids(&ids).await?;
            if tracks.is_empty() {
                return Err("沒有可播放的歌曲".to_string());
            }
            let do_shuffle = params.get("shuffle").and_then(Value::as_bool).unwrap_or(false);
            let start_idx = if do_shuffle {
                random_index(tracks.len())
            } else {
                (params.get("startWith").and_then(Value::as_u64).unwrap_or(0) as usize)
                    .min(tracks.len() - 1)
            };
            tokio::task::spawn_blocking(move || {
                am_agent::play_tracks(tracks, start_idx, do_shuffle, true)
            })
            .await
            .map_err(|e| e.to_string())??;
            emit_native_state(app);
            Ok(json!({ "ok": true }))
        }
        "startTrackStation" => {
            let cat_id = params.get("catalogId").and_then(Value::as_str).unwrap_or("");
            let id = params.get("id").and_then(Value::as_str).unwrap_or("");
            let (st_id, st_name, tracks) = am_api::resolve_track_station(cat_id, id).await?;
            tokio::task::spawn_blocking(move || am_agent::play_tracks(tracks, 0, false, true))
                .await
                .map_err(|e| e.to_string())??;
            emit_native_state(app);
            Ok(json!({
                "ok": true,
                "stationId": st_id,
                "stationName": st_name,
            }))
        }
        "playNext" | "playLater" => {
            let play_next = method == "playNext";
            let target_id = params
                .get("catalogId")
                .or_else(|| params.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if target_id.is_empty() {
                return Err("缺少歌曲識別碼".to_string());
            }
            let tracks = am_api::resolve_tracks_by_ids(&[target_id.to_string()]).await?;
            let Some(track) = tracks.into_iter().next() else {
                return Err("找不到該歌曲".to_string());
            };
            tokio::task::spawn_blocking(move || am_agent::queue_track(track, play_next))
                .await
                .map_err(|e| e.to_string())??;
            emit_native_state(app);
            Ok(json!({ "ok": true }))
        }
        "addToPlaylist" => am_api::rpc_add_to_playlist(params).await,
        "createPlaylist" => am_api::rpc_create_playlist(params).await,
        "addToLibrary" => am_api::rpc_add_to_library(params).await,
        "loveSong" => am_api::rpc_set_song_rating(params, true).await,
        "unloveSong" => am_api::rpc_set_song_rating(params, false).await,
        "getSongRating" => am_api::rpc_get_song_rating(params).await,
        "signOut" => {
            let _ = tokio::task::spawn_blocking(|| am_agent::control("pause", None)).await;
            am_api::clear_user_auth();
            emit_native_state(app);
            Ok(json!({ "ok": true }))
        }
        "getHome" => am_api::rpc_get_home(params).await,
        "search" => am_api::rpc_search(params).await,
        "getLibrary" => am_api::rpc_get_library().await,
        "getRecentTracks" => am_api::rpc_get_recent_tracks(params).await,
        "getCollectionDetail" => am_api::rpc_get_collection_detail(params).await,
        "getArtistDetail" => am_api::rpc_get_artist_detail(params).await,
        "getLyrics" => am_api::rpc_get_lyrics(params).await,
        other => Err(format!("未知的 RPC 方法: {other}")),
    }
}
