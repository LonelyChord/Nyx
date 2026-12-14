// Embedded headless Spotify Connect receiver (librespot 0.8 + Rodio/WASAPI 320kbps Ogg Vorbis).
// Turns nyx-native.exe itself into a native "Nyx (PC)" Spotify Connect audio output device so
// Spotify Premium users can stream directly from Nyx without opening the official Spotify client.

#![allow(dead_code)]

use librespot_connect::{
    ConnectConfig, LoadRequest, LoadRequestOptions, PlayingTrack, Spirc,
};
use librespot_core::authentication::Credentials;
use librespot_core::cache::Cache;
use librespot_core::config::{DeviceType, SessionConfig};
use librespot_core::session::Session;
use librespot_oauth::OAuthClientBuilder;
use librespot_playback::audio_backend;
use librespot_playback::config::{AudioFormat, Bitrate, PlayerConfig};
use librespot_playback::mixer::{self, MixerConfig};
use librespot_playback::player::Player;
use once_cell::sync::Lazy;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

pub const EMBEDDED_DEVICE_NAME: &str = "Nyx (PC)";

// Standard librespot desktop OAuth client ID (supports the `streaming` scope without needing
// a user-registered Developer App for the audio engine itself).
const LIBRESPOT_CLIENT_ID: &str = "65b708073fc0480ea92a077233ca87bd";
const LIBRESPOT_REDIRECT_URI: &str = "http://127.0.0.1:8898/login";
const AUDIO_CACHE_LIMIT_BYTES: u64 = 256 * 1024 * 1024; // 256 MB LRU cache

const OAUTH_SUCCESS_HTML: &str = r#"<!doctype html>
<html lang="zh-Hant"><head><meta charset="utf-8"><title>Nyx 內建 Spotify 引擎</title>
<style>
body{margin:0;height:100vh;display:flex;align-items:center;justify-content:center;
background:#0b1014;color:#eef2f6;font-family:"Microsoft JhengHei UI","Segoe UI",sans-serif;}
.card{background:rgba(255,255,255,0.06);border:1px solid rgba(30,215,96,0.35);
border-radius:18px;padding:30px 38px;text-align:center;box-shadow:0 20px 60px rgba(0,0,0,0.5);}
h2{margin:0 0 10px;color:#1ed760;font-size:21px;}
p{margin:0;color:rgba(238,242,246,0.75);font-size:14px;line-height:1.6;}
</style></head><body><div class="card">
<h2>Nyx (PC) 內建音訊引擎授權成功</h2>
<p>已取得 Spotify Premium 串流憑證並儲存於本機。<br>現在可以關閉此分頁並回到 Nyx 直接聆聽。</p>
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
    spirc: Option<Spirc>,
    task: Option<JoinHandle<()>>,
}

static ENGINE: Lazy<Mutex<EngineInner>> = Lazy::new(|| {
    Mutex::new(EngineInner {
        gen: 0,
        status: EmbeddedPlayerStatus::Disconnected,
        spirc: None,
        task: None,
    })
});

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

/// Stable 40-char hex device_id so Spotify always recognizes "Nyx (PC)" as the same device
/// across restarts instead of accumulating ghost devices.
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
    credentials_file_path().is_file()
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

/// Start embedded receiver silently if reusable credentials are already cached.
pub fn start_with_cached_credentials<F>(rt: Handle, normalisation: bool, on_change: F)
where
    F: Fn(EmbeddedPlayerStatus) + Send + Sync + 'static,
{
    if !has_cached_credentials() {
        return;
    }
    let on_change: Arc<dyn Fn(EmbeddedPlayerStatus) + Send + Sync> = Arc::new(on_change);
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
            update_status(gen, EmbeddedPlayerStatus::Disconnected, &on_change);
            return;
        };
        connect_and_run(gen, creds, cache, normalisation, rt_inner, on_change).await;
    });

    if let Ok(mut g) = ENGINE.lock() {
        if g.gen == gen {
            g.task = Some(handle);
        } else {
            handle.abort();
        }
    }
}

/// Launch 1-time browser OAuth (if no cached credentials exist) or reconnect using cache,
/// then start the headless "Nyx (PC)" Spotify Connect audio engine.
pub fn authorize_and_start<F>(rt: Handle, normalisation: bool, on_change: F)
where
    F: Fn(EmbeddedPlayerStatus) + Send + Sync + 'static,
{
    if has_cached_credentials() {
        start_with_cached_credentials(rt, normalisation, on_change);
        return;
    }

    let on_change: Arc<dyn Fn(EmbeddedPlayerStatus) + Send + Sync> = Arc::new(on_change);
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
        // librespot-oauth's callback server uses a blocking TcpListener; run it off Tokio workers.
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
                .map_err(|e| format!("Spotify 串流授權失敗或逾時：{}", e))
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
        connect_and_run(gen, creds, cache, normalisation, rt_inner, on_change).await;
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

async fn connect_and_run(
    gen: u64,
    credentials: Credentials,
    cache: Cache,
    normalisation: bool,
    _rt: Handle,
    on_change: Arc<dyn Fn(EmbeddedPlayerStatus) + Send + Sync>,
) {
    let mut session_config = SessionConfig::default();
    session_config.device_id = device_id();

    let initial_volume = cache.volume().unwrap_or(52428); // ~80% default volume
    let session = Session::new(session_config, Some(cache));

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
    player_config.bitrate = Bitrate::Bitrate320;
    player_config.gapless = true;
    player_config.normalisation = normalisation;

    // F32 matches Windows WASAPI shared mode natively (and Rodio falls back if needed).
    let audio_format = AudioFormat::F32;
    let player = Player::new(
        player_config,
        session.clone(),
        mixer.get_soft_volume(),
        move || (backend)(None, audio_format),
    );

    let connect_config = ConnectConfig {
        name: EMBEDDED_DEVICE_NAME.to_string(),
        device_type: DeviceType::Computer,
        is_group: false,
        initial_volume,
        disable_volume: false,
        volume_steps: 64,
    };

    let (spirc, spirc_task) =
        match Spirc::new(connect_config, session.clone(), credentials, player, mixer).await {
            Ok(pair) => pair,
            Err(e) => {
                let err_str = e.to_string();
                let friendly = if err_str.to_lowercase().contains("premium") {
                    "內建 Spotify 串流引擎僅支援 Spotify Premium 會員帳號".to_string()
                } else if err_str.to_lowercase().contains("badcredentials")
                    || err_str.to_lowercase().contains("login")
                {
                    // Cached credential expired or revoked — remove it so next click re-authorizes cleanly.
                    let _ = fs::remove_file(credentials_file_path());
                    "Spotify 串流憑證已失效，請再點一次「啟動內建播放器」重新授權".to_string()
                } else {
                    format!("內建 Spotify 引擎連線失敗：{}", err_str)
                };
                update_status(gen, EmbeddedPlayerStatus::Error(friendly), &on_change);
                return;
            }
        };

    let username = session.username();
    let stored = if let Ok(mut g) = ENGINE.lock() {
        if g.gen == gen {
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

    on_change(EmbeddedPlayerStatus::Connected(username));

    // Drive Spotify Connect dealer & playback loop until shutdown or remote disconnect.
    spirc_task.await;

    let should_notify = if let Ok(mut g) = ENGINE.lock() {
        if g.gen == gen {
            g.spirc = None;
            g.task = None;
            g.status = EmbeddedPlayerStatus::Disconnected;
            true
        } else {
            false
        }
    } else {
        false
    };

    if should_notify {
        on_change(EmbeddedPlayerStatus::Disconnected);
    }
}

/// Immediately pause the embedded Spotify engine if it is currently active (e.g. when switching
/// to Apple Music playback).
pub fn pause_local() {
    if let Ok(g) = ENGINE.lock() {
        if let Some(spirc) = &g.spirc {
            let _ = spirc.pause();
        }
    }
}

/// Immediately activate "Nyx (PC)" and load a list of track URIs directly over Spotify's native
/// Mercury/Connect protocol (zero delay fallback if Web API hasn't registered the device yet).
pub fn play_tracks_direct(uris: Vec<String>, offset_idx: usize) -> bool {
    if uris.is_empty() {
        return false;
    }
    if let Ok(g) = ENGINE.lock() {
        if let Some(spirc) = &g.spirc {
            let _ = spirc.activate();
            let req = LoadRequest::from_tracks(
                uris,
                LoadRequestOptions {
                    start_playing: true,
                    seek_to: 0,
                    context_options: None,
                    playing_track: Some(PlayingTrack::Index(offset_idx as u32)),
                },
            );
            return spirc.load(req).is_ok();
        }
    }
    false
}

/// Directly activate "Nyx (PC)" and load a context URI (album / playlist / artist).
pub fn play_context_direct(context_uri: String, offset_idx: usize) -> bool {
    if context_uri.is_empty() {
        return false;
    }
    if let Ok(g) = ENGINE.lock() {
        if let Some(spirc) = &g.spirc {
            let _ = spirc.activate();
            let req = LoadRequest::from_context_uri(
                context_uri,
                LoadRequestOptions {
                    start_playing: true,
                    seek_to: 0,
                    context_options: None,
                    playing_track: Some(PlayingTrack::Index(offset_idx as u32)),
                },
            );
            return spirc.load(req).is_ok();
        }
    }
    false
}

/// Gracefully stop the embedded Spotify Connect receiver (keeps cached credentials for next time).
pub fn shutdown() {
    if let Ok(mut g) = ENGINE.lock() {
        g.gen = g.gen.wrapping_add(1);
        g.status = EmbeddedPlayerStatus::Disconnected;
        if let Some(spirc) = g.spirc.take() {
            let _ = spirc.shutdown();
        } else if let Some(task) = g.task.take() {
            task.abort();
        }
    }
}

/// Stop the embedded receiver and clear cached librespot credentials (e.g. on Spotify logout).
pub fn disconnect_and_clear() {
    shutdown();
    let _ = fs::remove_file(credentials_file_path());
}
