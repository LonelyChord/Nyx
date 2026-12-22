// Embedded native Spotify Connect & Audio Engine (librespot 0.8 + Rodio/WASAPI 320kbps Ogg Vorbis).
// Single-click OAuth via Spotify's desktop client ID (zero Developer Dashboard, zero Client ID setup),
// persistent credentials cache, full Spirc playback control, and 0ms real-time PlayerEvent push!

#![allow(dead_code)]

use crate::am_agent::AgentTrack;
use crate::spotify_api::{SpotifyDevice, SpotifyPlaybackState};
use librespot_connect::{
    ConnectConfig, LoadContextOptions, LoadRequest, LoadRequestOptions, Options, PlayingTrack,
    Spirc,
};
use librespot_core::authentication::Credentials;
use librespot_core::cache::Cache;
use librespot_core::config::{DeviceType, SessionConfig};
use librespot_core::session::Session;
use librespot_metadata::audio::{AudioItem, UniqueFields};
use librespot_oauth::OAuthClientBuilder;
use librespot_playback::audio_backend;
use librespot_playback::config::{AudioFormat, Bitrate, PlayerConfig};
use librespot_playback::mixer::{self, MixerConfig};
use librespot_playback::player::{Player, PlayerEvent};
use once_cell::sync::Lazy;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

pub const EMBEDDED_DEVICE_NAME: &str = "Nyx (PC)";

const LIBRESPOT_CLIENT_ID: &str = "65b708073fc0480ea92a077233ca87bd";
const LIBRESPOT_REDIRECT_URI: &str = "http://127.0.0.1:8898/login";
const AUDIO_CACHE_LIMIT_BYTES: u64 = 256 * 1024 * 1024; // 256 MB LRU audio cache

const OAUTH_SUCCESS_HTML: &str = r#"<!doctype html>
<html lang="zh-Hant"><head><meta charset="utf-8"><title>Nyx Spotify 登入成功</title>
<style>
body{margin:0;height:100vh;display:flex;align-items:center;justify-content:center;
background:#0b1014;color:#eef2f6;font-family:"Microsoft JhengHei UI","Segoe UI",sans-serif;}
.card{background:rgba(255,255,255,0.06);border:1px solid rgba(30,215,96,0.35);
border-radius:18px;padding:30px 38px;text-align:center;box-shadow:0 20px 60px rgba(0,0,0,0.5);}
h2{margin:0 0 10px;color:#1ed760;font-size:21px;}
p{margin:0;color:rgba(238,242,246,0.75);font-size:14px;line-height:1.6;}
</style></head><body><div class="card">
<h2>Spotify 登入成功</h2>
<p>已取得 Spotify Premium 原生串流與曲庫憑證並儲存於本機。<br>現在可以關閉此分頁並回到 Nyx 開始聆聽。</p>
</div></body></html>"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmbeddedPlayerStatus {
    Disconnected,
    Authorizing,
    Connecting,
    Connected(String), // username
    Error(String),
}

struct EngineInner {
    gen: u64,
    status: EmbeddedPlayerStatus,
    session: Option<Session>,
    spirc: Option<Spirc>,
    task: Option<JoinHandle<()>>,
}

static ENGINE: Lazy<Mutex<EngineInner>> = Lazy::new(|| {
    Mutex::new(EngineInner {
        gen: 0,
        status: EmbeddedPlayerStatus::Disconnected,
        session: None,
        spirc: None,
        task: None,
    })
});

static LIVE_PLAYBACK: Lazy<Mutex<SpotifyPlaybackState>> =
    Lazy::new(|| Mutex::new(SpotifyPlaybackState::default()));
static LIVE_ANCHOR_AT: Lazy<Mutex<std::time::Instant>> =
    Lazy::new(|| Mutex::new(std::time::Instant::now()));

fn cache_root_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base
        .join("com.bocchi.applemusic.custom")
        .join("librespot_cache");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn credentials_file_path() -> PathBuf {
    cache_root_dir().join("credentials.json")
}

/// Stable 40-char hex device_id so Spotify always recognizes "Nyx (PC)" as the same device.
pub fn device_id() -> String {
    let id_path = cache_root_dir().join("device_id");
    if let Ok(existing) = fs::read_to_string(&id_path) {
        let trimmed = existing.trim();
        if trimmed.len() == 40 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
            return trimmed.to_string();
        }
    }
    let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "nyx-pc".to_string());
    let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".to_string());
    let mut hasher = Sha256::new();
    hasher.update(b"nyx-native-librespot-device-v1:");
    hasher.update(host.as_bytes());
    hasher.update(b":");
    hasher.update(user.as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().take(20).map(|b| format!("{:02x}", b)).collect();
    let _ = fs::write(&id_path, &hex);
    hex
}

pub fn has_cached_credentials() -> bool {
    // Existence alone is not enough: an empty/corrupt credentials.json
    // used to send login down the cached path forever, never reaching
    // OAuth. Require the file to at least parse as JSON.
    let path = credentials_file_path();
    match fs::read_to_string(&path) {
        Ok(raw) => {
            let ok = serde_json::from_str::<serde_json::Value>(&raw).is_ok();
            if !ok {
                let _ = fs::remove_file(&path);
            }
            ok
        }
        Err(_) => false,
    }
}

pub fn get_status() -> EmbeddedPlayerStatus {
    ENGINE
        .lock()
        .map(|g| g.status.clone())
        .unwrap_or(EmbeddedPlayerStatus::Disconnected)
}

pub fn is_connected() -> bool {
    matches!(get_status(), EmbeddedPlayerStatus::Connected(_))
}

pub fn get_session() -> Option<Session> {
    ENGINE.lock().ok().and_then(|g| g.session.clone())
}

pub fn get_live_playback() -> SpotifyPlaybackState {
    let mut snap = LIVE_PLAYBACK
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    if snap.playing {
        if let Ok(at) = LIVE_ANCHOR_AT.lock() {
            let est = snap.position_sec + at.elapsed().as_secs_f64();
            snap.position_sec = if snap.duration_sec > 0.0 {
                est.clamp(0.0, snap.duration_sec)
            } else {
                est.max(0.0)
            };
        }
    }
    snap
}

pub fn self_device() -> SpotifyDevice {
    let vol_pct = LIVE_PLAYBACK
        .lock()
        .map(|g| (g.volume.clamp(0.0, 1.0) * 100.0).round() as u32)
        .unwrap_or(80);
    SpotifyDevice {
        id: device_id(),
        name: EMBEDDED_DEVICE_NAME.to_string(),
        device_type: "Computer".to_string(),
        is_active: is_connected(),
        volume_percent: vol_pct,
    }
}

fn update_status(
    gen: u64,
    new_status: EmbeddedPlayerStatus,
    on_change: &Arc<dyn Fn(EmbeddedPlayerStatus) + Send + Sync>,
) -> bool {
    let applied = if let Ok(mut g) = ENGINE.lock() {
        if g.gen == gen {
            g.status = new_status.clone();
            true
        } else {
            false
        }
    } else {
        false
    };
    if applied {
        on_change(new_status);
    }
    applied
}

/// Start embedded engine silently if reusable credentials are already cached.
pub fn start_with_cached_credentials<F, P>(
    rt: Handle,
    normalisation: bool,
    on_change: F,
    on_playback: P,
) where
    F: Fn(EmbeddedPlayerStatus) + Send + Sync + 'static,
    P: Fn(SpotifyPlaybackState) + Send + Sync + 'static,
{
    if !has_cached_credentials() {
        return;
    }
    let on_change: Arc<dyn Fn(EmbeddedPlayerStatus) + Send + Sync> = Arc::new(on_change);
    let on_playback: Arc<dyn Fn(SpotifyPlaybackState) + Send + Sync> = Arc::new(on_playback);
    let gen = {
        let Ok(mut g) = ENGINE.lock() else {
            return;
        };
        if matches!(
            g.status,
            EmbeddedPlayerStatus::Connecting
                | EmbeddedPlayerStatus::Authorizing
                | EmbeddedPlayerStatus::Connected(_)
        ) {
            return;
        }
        g.gen = g.gen.wrapping_add(1);
        g.status = EmbeddedPlayerStatus::Connecting;
        if let Some(spirc) = g.spirc.take() {
            let _ = spirc.shutdown();
        }
        g.gen
    };
    on_change(EmbeddedPlayerStatus::Connecting);

    let rt_inner = rt.clone();
    let handle = rt.spawn(async move {
        let cache = match build_cache() {
            Ok(c) => c,
            Err(e) => {
                update_status(gen, EmbeddedPlayerStatus::Error(e), &on_change);
                return;
            }
        };
        let Some(creds) = cache.credentials() else {
            // Unparseable cached credentials: remove the file so the next
            // login attempt falls through to OAuth instead of looping here.
            let _ = fs::remove_file(credentials_file_path());
            update_status(gen, EmbeddedPlayerStatus::Disconnected, &on_change);
            return;
        };
        connect_and_run(gen, creds, cache, normalisation, rt_inner, on_change, on_playback).await;
    });

    if let Ok(mut g) = ENGINE.lock() {
        if g.gen == gen {
            g.task = Some(handle);
        } else {
            handle.abort();
        }
    }
}

/// One-click Spotify login: opens browser for 1-time OAuth (or reuses cached credentials)
/// and starts the native "Nyx (PC)" Spotify engine.
pub fn authorize_and_start<F, P>(
    rt: Handle,
    normalisation: bool,
    on_change: F,
    on_playback: P,
) where
    F: Fn(EmbeddedPlayerStatus) + Send + Sync + 'static,
    P: Fn(SpotifyPlaybackState) + Send + Sync + 'static,
{
    if has_cached_credentials() {
        start_with_cached_credentials(rt, normalisation, on_change, on_playback);
        return;
    }

    let on_change: Arc<dyn Fn(EmbeddedPlayerStatus) + Send + Sync> = Arc::new(on_change);
    let on_playback: Arc<dyn Fn(SpotifyPlaybackState) + Send + Sync> = Arc::new(on_playback);
    let gen = {
        let Ok(mut g) = ENGINE.lock() else {
            return;
        };
        if matches!(
            g.status,
            EmbeddedPlayerStatus::Authorizing | EmbeddedPlayerStatus::Connecting
        ) {
            return;
        }
        g.gen = g.gen.wrapping_add(1);
        g.status = EmbeddedPlayerStatus::Authorizing;
        if let Some(spirc) = g.spirc.take() {
            let _ = spirc.shutdown();
        }
        if let Some(old) = g.task.take() {
            old.abort();
        }
        g.gen
    };
    on_change(EmbeddedPlayerStatus::Authorizing);

    let rt_inner = rt.clone();
    let handle = rt.spawn(async move {
        let token_res = tokio::task::spawn_blocking(move || {
            let client = OAuthClientBuilder::new(
                LIBRESPOT_CLIENT_ID,
                LIBRESPOT_REDIRECT_URI,
                vec!["streaming"],
            )
            .open_in_browser()
            .with_custom_message(OAUTH_SUCCESS_HTML)
            .build()
            .map_err(|e| format!("無法建立 Spotify 授權用戶端：{}", e))?;

            client
                .get_access_token()
                .map_err(|e| format!("Spotify 授權失敗或逾時：{}", e))
        })
        .await;

        let access_token = match token_res {
            Ok(Ok(tok)) => tok.access_token,
            Ok(Err(msg)) => {
                update_status(gen, EmbeddedPlayerStatus::Error(msg), &on_change);
                return;
            }
            Err(e) => {
                update_status(
                    gen,
                    EmbeddedPlayerStatus::Error(format!("授權執行緒異常：{}", e)),
                    &on_change,
                );
                return;
            }
        };

        if !update_status(gen, EmbeddedPlayerStatus::Connecting, &on_change) {
            return;
        }

        let cache = match build_cache() {
            Ok(c) => c,
            Err(e) => {
                update_status(gen, EmbeddedPlayerStatus::Error(e), &on_change);
                return;
            }
        };
        let creds = Credentials::with_access_token(access_token);
        connect_and_run(gen, creds, cache, normalisation, rt_inner, on_change, on_playback).await;
    });

    if let Ok(mut g) = ENGINE.lock() {
        if g.gen == gen {
            g.task = Some(handle);
        } else {
            handle.abort();
        }
    }
}

fn build_cache() -> Result<Cache, String> {
    let root = cache_root_dir();
    let audio_dir = root.join("audio");
    Cache::new(
        Some(root.clone()),
        Some(root),
        Some(audio_dir),
        Some(AUDIO_CACHE_LIMIT_BYTES),
    )
    .map_err(|e| format!("無法初始化 librespot 快取目錄：{}", e))
}

fn audio_item_to_agent_track(item: &AudioItem) -> AgentTrack {
    let id = item
        .track_id
        .to_id()
        .unwrap_or_else(|_| item.uri.rsplit(':').next().unwrap_or("").to_string());
    let (artist, album) = match &item.unique_fields {
        UniqueFields::Track { artists, album, .. } => {
            let names = artists
                .0
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            (names, album.clone())
        }
        UniqueFields::Local { artists, album, .. } => (
            artists.clone().unwrap_or_default(),
            album.clone().unwrap_or_default(),
        ),
        UniqueFields::Episode { show_name, .. } => (show_name.clone(), String::new()),
    };

    let artwork = item
        .covers
        .iter()
        .max_by_key(|c| c.width)
        .map(|c| c.url.clone())
        .unwrap_or_default();
    let artwork_small = item
        .covers
        .iter()
        .min_by_key(|c| c.width)
        .map(|c| c.url.clone())
        .unwrap_or_else(|| artwork.clone());

    AgentTrack {
        id: id.clone(),
        catalog_id: id,
        title: item.name.clone(),
        artist,
        album,
        artwork,
        artwork_small,
        bg_color: String::new(),
        duration_ms: item.duration_ms as u64,
        kind: "spotify-track".to_string(),
        audio_traits: vec!["320k".to_string()],
    }
}

async fn connect_and_run(
    gen: u64,
    credentials: Credentials,
    _initial_cache: Cache,
    normalisation: bool,
    rt: Handle,
    on_change: Arc<dyn Fn(EmbeddedPlayerStatus) + Send + Sync>,
    on_playback: Arc<dyn Fn(SpotifyPlaybackState) + Send + Sync>,
) {
    let mut consecutive_failures: u32 = 0;
    const MAX_RECONNECTS: u32 = 6;

    loop {
        if !ENGINE.lock().map(|g| g.gen == gen).unwrap_or(false) {
            return;
        }
        let cache = match Cache::new(Some(cache_root_dir()), None, None, None) {
            Ok(c) => c,
            Err(e) => {
                update_status(
                    gen,
                    EmbeddedPlayerStatus::Error(format!("建立快取失敗：{e}")),
                    &on_change,
                );
                return;
            }
        };

        let mut session_config = SessionConfig::default();
        session_config.device_id = device_id();

        let initial_volume = cache.volume().unwrap_or(52428); // ~80%
        let session = Session::new(session_config, Some(cache));
        let connected_at = std::time::Instant::now();

        if crate::spotify_soloist::has_api_key() {
            if let Err(e) = session.connect(credentials.clone(), true).await {
                let err_str = e.to_string();
                let is_bad_cred = err_str.to_lowercase().contains("badcredentials")
                    || err_str.to_lowercase().contains("login");
                if is_bad_cred {
                    let _ = fs::remove_file(credentials_file_path());
                    update_status(
                        gen,
                        EmbeddedPlayerStatus::Error(
                            "Spotify 憑證已失效，請重新點選「登入 Spotify」".to_string(),
                        ),
                        &on_change,
                    );
                    return;
                }
                consecutive_failures += 1;
                if consecutive_failures > MAX_RECONNECTS {
                    update_status(
                        gen,
                        EmbeddedPlayerStatus::Error(format!("Spotify 連線失敗：{err_str}")),
                        &on_change,
                    );
                    return;
                }
                let backoff = (2u64 << (consecutive_failures - 1).min(4)).min(30);
                tokio::time::sleep(Duration::from_secs(backoff)).await;
                continue;
            }
            let username = session.username();
            let stored = if let Ok(mut g) = ENGINE.lock() {
                if g.gen == gen {
                    g.session = Some(session.clone());
                    g.spirc = None;
                    g.status = EmbeddedPlayerStatus::Connected(username.clone());
                    true
                } else {
                    session.shutdown();
                    false
                }
            } else {
                session.shutdown();
                false
            };
            if !stored {
                return;
            }
            on_change(EmbeddedPlayerStatus::Connected(username));
            while !session.is_invalid() {
                let still_mine = ENGINE.lock().map(|g| g.gen == gen).unwrap_or(false);
                if !still_mine {
                    session.shutdown();
                    return;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            let still_mine = if let Ok(mut g) = ENGINE.lock() {
                if g.gen == gen {
                    g.session = None;
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if !still_mine {
                return;
            }
            if connected_at.elapsed() >= Duration::from_secs(30) {
                consecutive_failures = 0;
            }
            consecutive_failures += 1;
            if consecutive_failures > MAX_RECONNECTS {
                if let Ok(mut g) = ENGINE.lock() {
                    if g.gen == gen {
                        g.task = None;
                        g.status = EmbeddedPlayerStatus::Disconnected;
                    }
                }
                on_change(EmbeddedPlayerStatus::Disconnected);
                return;
            }
            let backoff = (2u64 << (consecutive_failures - 1).min(4)).min(30);
            tokio::time::sleep(Duration::from_secs(backoff)).await;
            continue;
        }

        let Some(backend) = audio_backend::find(None) else {
            update_status(
                gen,
                EmbeddedPlayerStatus::Error("找不到系統音訊輸出後端 (Rodio)".into()),
                &on_change,
            );
            return;
        };

        let Some(mixer_fn) = mixer::find(None) else {
            update_status(
                gen,
                EmbeddedPlayerStatus::Error("找不到混音器 (SoftMixer)".into()),
                &on_change,
            );
            return;
        };

        let mixer = match mixer_fn(MixerConfig::default()) {
            Ok(m) => m,
            Err(e) => {
                update_status(
                    gen,
                    EmbeddedPlayerStatus::Error(format!("混音器初始化失敗：{}", e)),
                    &on_change,
                );
                return;
            }
        };

        let mut player_config = PlayerConfig::default();
        player_config.bitrate = match crate::spotify_soloist::get_preferred_quality().as_str() {
            "normal" => Bitrate::Bitrate96,
            "high" => Bitrate::Bitrate160,
            _ => Bitrate::Bitrate320,
        };
        player_config.gapless = true;
        player_config.normalisation = normalisation;
        player_config.position_update_interval = Some(Duration::from_millis(500));

        let audio_format = AudioFormat::F32;
        let player = Player::new(
            player_config,
            session.clone(),
            mixer.get_soft_volume(),
            move || (backend)(None, audio_format),
        );
        let mut event_rx = player.get_player_event_channel();

        let connect_config = ConnectConfig {
            name: EMBEDDED_DEVICE_NAME.to_string(),
            device_type: DeviceType::Computer,
            is_group: false,
            initial_volume,
            disable_volume: false,
            volume_steps: 64,
        };

        let (spirc, spirc_task) =
            match Spirc::new(connect_config, session.clone(), credentials.clone(), player, mixer).await {
                Ok(pair) => pair,
                Err(e) => {
                let err_str = e.to_string();
                let friendly = if err_str.to_lowercase().contains("premium") {
                    "Spotify 原生串流引擎僅支援 Spotify Premium 會員帳號".to_string()
                } else if err_str.to_lowercase().contains("badcredentials")
                    || err_str.to_lowercase().contains("login")
                {
                    let _ = fs::remove_file(credentials_file_path());
                    "Spotify 憑證已失效，請重新點選「登入 Spotify」".to_string()
                } else {
                    format!("Spotify 連線失敗：{}", err_str)
                };
                update_status(gen, EmbeddedPlayerStatus::Error(friendly), &on_change);
                return;
            }
        };

    let username = session.username();
    let stored = if let Ok(mut g) = ENGINE.lock() {
        if g.gen == gen {
            g.session = Some(session.clone());
            g.spirc = Some(spirc);
            g.status = EmbeddedPlayerStatus::Connected(username.clone());
            true
        } else {
            let _ = spirc.shutdown();
            false
        }
    } else {
        let _ = spirc.shutdown();
        false
    };

    if !stored {
        return;
    }

    if let Ok(mut lp) = LIVE_PLAYBACK.lock() {
        lp.volume = (initial_volume as f64 / 65535.0).clamp(0.0, 1.0);
        lp.device = Some(SpotifyDevice {
            id: device_id(),
            name: EMBEDDED_DEVICE_NAME.to_string(),
            device_type: "Computer".to_string(),
            is_active: true,
            volume_percent: (lp.volume * 100.0).round() as u32,
        });
    }

    // Spawn 0ms real-time PlayerEvent listener so Nyx UI updates instantaneously without polling!
    let on_playback_ev = Arc::clone(&on_playback);
    let ev_task = rt.spawn(async move {
        while let Some(ev) = event_rx.recv().await {
            let snap_opt = {
                let Ok(mut lp) = LIVE_PLAYBACK.lock() else {
                    continue;
                };
                let mut changed = true;
                match ev {
                    PlayerEvent::TrackChanged { audio_item } => {
                        let tr = audio_item_to_agent_track(&audio_item);
                        lp.duration_sec = tr.duration_ms as f64 / 1000.0;
                        lp.now_playing = Some(tr);
                        lp.active = true;
                        lp.device = Some(SpotifyDevice {
                            id: device_id(),
                            name: EMBEDDED_DEVICE_NAME.to_string(),
                            device_type: "Computer".to_string(),
                            is_active: true,
                            volume_percent: (lp.volume * 100.0).round() as u32,
                        });
                    }
                    PlayerEvent::Playing { position_ms, .. } => {
                        lp.active = true;
                        lp.playing = true;
                        lp.position_sec = position_ms as f64 / 1000.0;
                        if let Ok(mut at) = LIVE_ANCHOR_AT.lock() {
                            *at = std::time::Instant::now();
                        }
                    }
                    PlayerEvent::Paused { position_ms, .. } => {
                        lp.active = true;
                        lp.playing = false;
                        lp.position_sec = position_ms as f64 / 1000.0;
                        if let Ok(mut at) = LIVE_ANCHOR_AT.lock() {
                            *at = std::time::Instant::now();
                        }
                    }
                    PlayerEvent::Stopped { .. } => {
                        lp.playing = false;
                        if let Ok(mut at) = LIVE_ANCHOR_AT.lock() {
                            *at = std::time::Instant::now();
                        }
                    }
                    PlayerEvent::Seeked { position_ms, .. }
                    | PlayerEvent::PositionCorrection { position_ms, .. }
                    | PlayerEvent::PositionChanged { position_ms, .. } => {
                        lp.active = true;
                        lp.position_sec = position_ms as f64 / 1000.0;
                        if let Ok(mut at) = LIVE_ANCHOR_AT.lock() {
                            *at = std::time::Instant::now();
                        }
                    }
                    PlayerEvent::VolumeChanged { volume } => {
                        let v = (volume as f64 / 65535.0).clamp(0.0, 1.0);
                        lp.volume = v;
                        if let Some(ref mut d) = lp.device {
                            d.volume_percent = (v * 100.0).round() as u32;
                        }
                    }
                    PlayerEvent::ShuffleChanged { shuffle } => {
                        lp.shuffle = shuffle;
                    }
                    PlayerEvent::RepeatChanged { context, track } => {
                        lp.repeat_mode = if track {
                            1
                        } else if context {
                            2
                        } else {
                            0
                        };
                    }
                    _ => {
                        changed = false;
                    }
                }
                if changed {
                    Some(lp.clone())
                } else {
                    None
                }
            };
            if let Some(snap) = snap_opt {
                on_playback_ev(snap);
            }
        }
    });

    on_change(EmbeddedPlayerStatus::Connected(username));

    spirc_task.await;
    ev_task.abort();

    let still_mine = if let Ok(mut g) = ENGINE.lock() {
        if g.gen == gen {
            g.session = None;
            g.spirc = None;
            true
        } else {
            false
        }
    } else {
        false
    };
    if !still_mine {
        return;
    }

    if connected_at.elapsed() >= Duration::from_secs(30) {
        consecutive_failures = 0;
    }
    consecutive_failures += 1;
    if consecutive_failures > MAX_RECONNECTS {
        if let Ok(mut g) = ENGINE.lock() {
            if g.gen == gen {
                g.task = None;
                g.status = EmbeddedPlayerStatus::Disconnected;
            }
        }
        on_change(EmbeddedPlayerStatus::Disconnected);
        return;
    }
    let backoff = (2u64 << (consecutive_failures - 1).min(4)).min(30);
    tokio::time::sleep(Duration::from_secs(backoff)).await;
    }
}

/// Immediately pause the embedded Spotify engine if it is currently active.
pub fn pause_local() {
    if let Ok(g) = ENGINE.lock() {
        if let Some(spirc) = &g.spirc {
            let _ = spirc.pause();
        }
    }
}

/// Disconnect Spirc (when handing audio output over to official Spotify Soloist) while keeping
/// the librespot Session alive for SpClient Home/Library/Search queries.
pub fn release_spirc_for_soloist() {
    if let Ok(g) = ENGINE.lock() {
        if let Some(spirc) = &g.spirc {
            let _ = spirc.disconnect(true);
        }
    }
}

/// Full local Spirc playback control (0ms latency, zero Web API calls).
pub fn control_local(action: &str, value: Option<f64>) -> Result<(), String> {
    let g = ENGINE
        .lock()
        .map_err(|_| "引擎鎖定失敗".to_string())?;
    let spirc = g
        .spirc
        .as_ref()
        .ok_or_else(|| "尚未連線至 Spotify，請先登入".to_string())?;
    let res = match action {
        "play" => {
            let _ = spirc.activate();
            spirc.play()
        }
        "pause" => spirc.pause(),
        "toggle" => spirc.play_pause(),
        "next" => spirc.next(),
        "prev" => spirc.prev(),
        "seek" => {
            let ms = (value.unwrap_or(0.0).max(0.0) * 1000.0).round() as u32;
            spirc.set_position_ms(ms)
        }
        "volume" => {
            let v = (value.unwrap_or(0.75).clamp(0.0, 1.0) * 65535.0).round() as u16;
            spirc.set_volume(v)
        }
        "shuffle" => spirc.shuffle(value.unwrap_or(0.0) > 0.5),
        "repeat" => match value.unwrap_or(0.0).round() as u8 {
            1 => {
                let _ = spirc.repeat(false);
                spirc.repeat_track(true)
            }
            2 => {
                let _ = spirc.repeat_track(false);
                spirc.repeat(true)
            }
            _ => {
                let _ = spirc.repeat_track(false);
                spirc.repeat(false)
            }
        },
        _ => Ok(()),
    };
    res.map_err(|e| format!("Spotify 播控指令失敗：{e}"))
}

/// Activate "Nyx (PC)" and load a list of track URIs directly over Spotify's native Spirc protocol.
pub fn play_tracks_direct(
    uris: Vec<String>,
    offset_idx: usize,
    shuffle: bool,
) -> Result<(), String> {
    if uris.is_empty() {
        return Err("沒有可播放的 Spotify 曲目".to_string());
    }
    let g = ENGINE
        .lock()
        .map_err(|_| "引擎鎖定失敗".to_string())?;
    let spirc = g
        .spirc
        .as_ref()
        .ok_or_else(|| "尚未連線至 Spotify，請先登入".to_string())?;
    let _ = spirc.activate();
    let idx = offset_idx.min(uris.len().saturating_sub(1)) as u32;
    let req = LoadRequest::from_tracks(
        uris,
        LoadRequestOptions {
            start_playing: true,
            seek_to: 0,
            context_options: Some(LoadContextOptions::Options(Options {
                shuffle,
                repeat: false,
                repeat_track: false,
            })),
            playing_track: Some(PlayingTrack::Index(idx)),
        },
    );
    spirc.load(req).map_err(|e| format!("Spotify 載入曲目失敗：{e}"))
}

/// Activate "Nyx (PC)" and load a context URI (album / playlist / artist) directly via Spirc.
pub fn play_context_direct(
    context_uri: String,
    offset_idx: usize,
    shuffle: bool,
) -> Result<(), String> {
    if context_uri.is_empty() {
        return Err("無效的 Spotify 資源 URI".to_string());
    }
    let g = ENGINE
        .lock()
        .map_err(|_| "引擎鎖定失敗".to_string())?;
    let spirc = g
        .spirc
        .as_ref()
        .ok_or_else(|| "尚未連線至 Spotify，請先登入".to_string())?;
    let _ = spirc.activate();
    let req = LoadRequest::from_context_uri(
        context_uri,
        LoadRequestOptions {
            start_playing: true,
            seek_to: 0,
            context_options: Some(LoadContextOptions::Options(Options {
                shuffle,
                repeat: false,
                repeat_track: false,
            })),
            playing_track: if shuffle {
                None
            } else {
                Some(PlayingTrack::Index(offset_idx as u32))
            },
        },
    );
    spirc.load(req).map_err(|e| format!("Spotify 載入合輯失敗：{e}"))
}

/// Gracefully stop the embedded Spotify Connect receiver (keeps cached credentials).
pub fn shutdown() {
    if let Ok(mut g) = ENGINE.lock() {
        g.gen = g.gen.wrapping_add(1);
        g.status = EmbeddedPlayerStatus::Disconnected;
        g.session = None;
        if let Some(spirc) = g.spirc.take() {
            let _ = spirc.shutdown();
        } else if let Some(task) = g.task.take() {
            task.abort();
        }
    }
}

/// Stop the embedded engine and delete cached librespot credentials (full Spotify logout).
pub fn disconnect_and_clear() {
    shutdown();
    if let Ok(mut lp) = LIVE_PLAYBACK.lock() {
        *lp = SpotifyPlaybackState::default();
    }
    let _ = fs::remove_file(credentials_file_path());
}
