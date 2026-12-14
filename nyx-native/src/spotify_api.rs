// Native Rust Spotify Web API + OAuth 2.0 PKCE + Spotify Connect Cross-Device Controller for Nyx Native.
// Zero WebView2, zero client secret required (public PKCE flow on 127.0.0.1:43821/callback).

#![allow(dead_code)]

use crate::am_agent::AgentTrack;
use crate::state::{ArtistDetail, CollectionCard, CollectionDetail, ShelfData};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use once_cell::sync::Lazy;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;
use std::sync::RwLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub const REDIRECT_PORT: u16 = 43821;
pub const REDIRECT_URI: &str = "http://127.0.0.1:43821/callback";
pub const DASHBOARD_URL: &str = "https://developer.spotify.com/dashboard";

const SCOPES: &str = "user-read-private user-read-email user-library-read user-library-modify \
playlist-read-private playlist-read-collaborative playlist-modify-public playlist-modify-private \
user-read-recently-played user-top-read user-read-playback-state user-modify-playback-state \
user-read-currently-playing";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyAuth {
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub expires_at: u64,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub user_name: String,
    #[serde(default)]
    pub user_avatar: String,
    #[serde(default)]
    pub product: String,
}

#[derive(Clone, Debug, Default)]
pub struct SpotifyDevice {
    pub id: String,
    pub name: String,
    pub device_type: String,
    pub is_active: bool,
    pub volume_percent: u32,
}

#[derive(Clone, Debug, Default)]
pub struct SpotifyPlaybackState {
    pub active: bool,
    pub playing: bool,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub volume: f64,
    pub shuffle: bool,
    pub repeat_mode: u8, // 0 = off, 1 = track, 2 = context
    pub now_playing: Option<AgentTrack>,
    pub device: Option<SpotifyDevice>,
}

static AUTH_STATE: Lazy<RwLock<SpotifyAuth>> = Lazy::new(|| RwLock::new(SpotifyAuth::default()));
static HTTP: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("NyxNative/0.4")
        .build()
        .unwrap_or_default()
});

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn auth_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("com.bocchi.applemusic.custom");
    let _ = fs::create_dir_all(&dir);
    dir.join("spotify_auth.json")
}

pub fn init_load_auth() {
    if let Ok(raw) = fs::read_to_string(auth_path()) {
        if let Ok(parsed) = serde_json::from_str::<SpotifyAuth>(&raw) {
            if let Ok(mut g) = AUTH_STATE.write() {
                *g = parsed;
            }
        }
    }
}

fn save_auth(auth: &SpotifyAuth) {
    if let Ok(s) = serde_json::to_string_pretty(auth) {
        let _ = fs::write(auth_path(), s);
    }
}

pub fn get_auth_snapshot() -> SpotifyAuth {
    AUTH_STATE
        .read()
        .map(|g| g.clone())
        .unwrap_or_default()
}

pub fn is_authorized() -> bool {
    let a = get_auth_snapshot();
    !a.access_token.is_empty() || !a.refresh_token.is_empty()
}

pub fn logout() {
    let cid = get_auth_snapshot().client_id;
    let fresh = SpotifyAuth {
        client_id: cid,
        ..Default::default()
    };
    if let Ok(mut g) = AUTH_STATE.write() {
        *g = fresh.clone();
    }
    save_auth(&fresh);
}

pub fn open_url_in_browser(url: &str) {
    use windows::core::HSTRING;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let op = HSTRING::from("open");
    let target = HSTRING::from(url);
    unsafe {
        let _ = ShellExecuteW(None, &op, &target, None, None, SW_SHOWNORMAL);
    }
}

fn generate_pkce_verifier() -> String {
    let mut seed = Vec::with_capacity(96);
    let t1 = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    seed.extend_from_slice(&t1.to_le_bytes());
    seed.extend_from_slice(&pid.to_le_bytes());
    let addr = (&seed as *const Vec<u8>) as usize;
    seed.extend_from_slice(&addr.to_le_bytes());
    let mut h1 = Sha256::new();
    h1.update(&seed);
    h1.update(b"nyx-spotify-pkce-1");
    let d1 = h1.finalize();
    let mut h2 = Sha256::new();
    h2.update(d1);
    h2.update(&std::time::Instant::now().elapsed().as_nanos().to_le_bytes());
    h2.update(b"nyx-spotify-pkce-2");
    let d2 = h2.finalize();
    let mut combined = Vec::with_capacity(48);
    combined.extend_from_slice(&d1);
    combined.extend_from_slice(&d2[..16]);
    URL_SAFE_NO_PAD.encode(combined)
}

fn pkce_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

fn pct(s: &str) -> String {
    utf8_percent_encode(s, NON_ALPHANUMERIC).to_string()
}

/// Runs full OAuth 2.0 PKCE browser login with local 127.0.0.1:43821 callback listener.
pub async fn start_oauth_pkce(client_id: String) -> Result<SpotifyAuth, String> {
    let cid = client_id.trim().to_string();
    if cid.len() < 16 {
        return Err("請先輸入有效的 Spotify Client ID".to_string());
    }
    let verifier = generate_pkce_verifier();
    let challenge = pkce_challenge(&verifier);
    let state_tok = &verifier[..16];

    let listener = TcpListener::bind(("127.0.0.1", REDIRECT_PORT))
        .await
        .map_err(|e| format!("無法監聽本機回呼埠 {REDIRECT_PORT}：{e}"))?;

    let auth_url = format!(
        "https://accounts.spotify.com/authorize?client_id={}&response_type=code&redirect_uri={}&code_challenge_method=S256&code_challenge={}&state={}&scope={}",
        pct(&cid),
        pct(REDIRECT_URI),
        pct(&challenge),
        pct(state_tok),
        pct(SCOPES),
    );
    open_url_in_browser(&auth_url);

    let accept_res = tokio::time::timeout(Duration::from_secs(180), listener.accept())
        .await
        .map_err(|_| "Spotify 登入逾時（3 分鐘），請再試一次".to_string())?
        .map_err(|e| format!("接收回呼失敗：{e}"))?;

    let (mut stream, _) = accept_res;
    let mut buf = [0u8; 4096];
    let n = stream
        .read(&mut buf)
        .await
        .map_err(|e| format!("讀取回呼失敗：{e}"))?;
    let req_str = String::from_utf8_lossy(&buf[..n]);
    let first_line = req_str.lines().next().unwrap_or("");
    let path_q = first_line.split_whitespace().nth(1).unwrap_or("");
    let query = path_q.split_once('?').map(|(_, q)| q).unwrap_or("");

    let mut code = String::new();
    let mut err_param = String::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "code" {
                code = v.to_string();
            } else if k == "error" {
                err_param = v.to_string();
            }
        }
    }

    let html = if !code.is_empty() {
        "<!doctype html><html><head><meta charset='utf-8'><title>Nyx Spotify</title></head>\
         <body style='background:#0c0e14;color:#fff;font-family:sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0'>\
         <div style='text-align:center'><h2 style='color:#1DB954'>已成功連結 Spotify！</h2><p>可以關閉此分頁並回到 Nyx。</p></div></body></html>"
    } else {
        "<!doctype html><html><head><meta charset='utf-8'><title>Nyx Spotify</title></head>\
         <body style='background:#0c0e14;color:#fff;font-family:sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0'>\
         <div style='text-align:center'><h2 style='color:#f43f5e'>Spotify 授權已取消或失敗</h2><p>請關閉分頁後在 Nyx 重試。</p></div></body></html>"
    };
    let resp_http = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        html.len(),
        html
    );
    let _ = stream.write_all(resp_http.as_bytes()).await;
    let _ = stream.shutdown().await;

    if code.is_empty() {
        return Err(if err_param.is_empty() {
            "未收到授權碼".to_string()
        } else {
            format!("Spotify 授權失敗：{err_param}")
        });
    }

    // Exchange authorization code for access + refresh tokens
    let tok_resp = HTTP
        .post("https://accounts.spotify.com/api/token")
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", REDIRECT_URI),
            ("client_id", cid.as_str()),
            ("code_verifier", verifier.as_str()),
        ])
        .send()
        .await
        .map_err(|e| format!("交換權杖失敗：{e}"))?;

    if !tok_resp.status().is_success() {
        let status = tok_resp.status();
        let body = tok_resp.text().await.unwrap_or_default();
        return Err(format!("權杖交換失敗 ({status})：{body}"));
    }
    let tv: Value = tok_resp
        .json()
        .await
        .map_err(|e| format!("解析權杖失敗：{e}"))?;

    let access_token = tv
        .get("access_token")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let refresh_token = tv
        .get("refresh_token")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let expires_in = tv.get("expires_in").and_then(Value::as_u64).unwrap_or(3600);

    let mut auth = SpotifyAuth {
        client_id: cid,
        access_token,
        refresh_token,
        expires_at: now_unix() + expires_in,
        ..Default::default()
    };

    // Fetch /v1/me profile immediately
    if let Ok(me_resp) = HTTP
        .get("https://api.spotify.com/v1/me")
        .bearer_auth(&auth.access_token)
        .send()
        .await
    {
        if let Ok(me) = me_resp.json::<Value>().await {
            auth.user_id = me.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            auth.user_name = me
                .get("display_name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(&auth.user_id)
                .to_string();
            auth.user_avatar = me
                .pointer("/images/0/url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            auth.product = me
                .get("product")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
        }
    }

    if let Ok(mut g) = AUTH_STATE.write() {
        *g = auth.clone();
    }
    save_auth(&auth);
    Ok(auth)
}

async fn ensure_valid_token() -> Result<String, String> {
    let cur = get_auth_snapshot();
    if cur.access_token.is_empty() && cur.refresh_token.is_empty() {
        return Err("尚未登入 Spotify".to_string());
    }
    if !cur.access_token.is_empty() && now_unix() + 60 < cur.expires_at {
        return Ok(cur.access_token);
    }
    if cur.refresh_token.is_empty() || cur.client_id.is_empty() {
        return Err("Spotify 登入已過期，請重新連結".to_string());
    }

    let resp = HTTP
        .post("https://accounts.spotify.com/api/token")
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", cur.refresh_token.as_str()),
            ("client_id", cur.client_id.as_str()),
        ])
        .send()
        .await
        .map_err(|e| format!("更新 Spotify 權杖失敗：{e}"))?;

    if !resp.status().is_success() {
        return Err(format!("更新 Spotify 權杖失敗 ({})", resp.status()));
    }
    let tv: Value = resp.json().await.map_err(|e| e.to_string())?;
    let new_tok = tv
        .get("access_token")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if new_tok.is_empty() {
        return Err("更新 Spotify 權杖回應無效".to_string());
    }
    let new_ref = tv
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or(cur.refresh_token.clone());
    let expires_in = tv.get("expires_in").and_then(Value::as_u64).unwrap_or(3600);

    let mut updated = cur;
    updated.access_token = new_tok.clone();
    updated.refresh_token = new_ref;
    updated.expires_at = now_unix() + expires_in;
    if let Ok(mut g) = AUTH_STATE.write() {
        *g = updated.clone();
    }
    save_auth(&updated);
    Ok(new_tok)
}

async fn api_req(
    method: Method,
    path: &str,
    query: &[(&str, String)],
    body: Option<Value>,
) -> Result<Value, String> {
    let token = ensure_valid_token().await?;
    let url = if path.starts_with("http") {
        path.to_string()
    } else {
        format!("https://api.spotify.com{path}")
    };
    let mut req = HTTP.request(method, &url).bearer_auth(&token);
    if !query.is_empty() {
        req = req.query(query);
    }
    if let Some(b) = body {
        req = req.json(&b);
    }
    let resp = req.send().await.map_err(|e| format!("網路請求失敗：{e}"))?;
    let status = resp.status();
    if status.as_u16() == 204 || status.as_u16() == 202 {
        return Ok(json!({ "ok": true }));
    }
    if !status.is_success() {
        let txt = resp.text().await.unwrap_or_default();
        let msg = serde_json::from_str::<Value>(&txt)
            .ok()
            .and_then(|v| v.pointer("/error/message").and_then(Value::as_str).map(String::from))
            .unwrap_or(txt);
        if status.as_u16() == 403 {
            return Err(format!(
                "Spotify API 拒絕存取 (403)：Spotify 目前要求 Developer App 擁有者與跨裝置播控帳號皆須為 Premium，且登入信箱須加入 Dashboard 的 User Management 白名單。（原始訊息：{msg}）"
            ));
        }
        return Err(format!("Spotify API ({status}): {msg}"));
    }
    let txt = resp.text().await.unwrap_or_default();
    if txt.trim().is_empty() {
        return Ok(json!({ "ok": true }));
    }
    serde_json::from_str(&txt).map_err(|e| format!("JSON 解析失敗：{e}"))
}

// ---- Parsers into Shared Nyx Types ----

fn best_img(images: Option<&Value>, prefer_small: bool) -> String {
    let Some(arr) = images.and_then(Value::as_array) else {
        return String::new();
    };
    if arr.is_empty() {
        return String::new();
    }
    if prefer_small {
        arr.iter()
            .rev()
            .find_map(|x| x.get("url").and_then(Value::as_str))
            .unwrap_or("")
            .to_string()
    } else {
        arr.first()
            .and_then(|x| x.get("url"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }
}

fn parse_sp_track(v: &Value, album_fallback: Option<(&str, &str, &str)>) -> Option<AgentTrack> {
    let id = v.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    let title = v.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    if id.is_empty() || title.is_empty() {
        return None;
    }
    let artist = v
        .get("artists")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.get("name").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let alb_obj = v.get("album");
    let album = alb_obj
        .and_then(|a| a.get("name"))
        .and_then(Value::as_str)
        .or_else(|| album_fallback.map(|x| x.0))
        .unwrap_or("")
        .to_string();
    let art = alb_obj
        .map(|a| best_img(a.get("images"), false))
        .filter(|s| !s.is_empty())
        .or_else(|| album_fallback.map(|x| x.1.to_string()))
        .unwrap_or_default();
    let art_sm = alb_obj
        .map(|a| best_img(a.get("images"), true))
        .filter(|s| !s.is_empty())
        .or_else(|| album_fallback.map(|x| x.2.to_string()))
        .unwrap_or_else(|| art.clone());
    let dur = v.get("duration_ms").and_then(Value::as_u64).unwrap_or(0);

    Some(AgentTrack {
        id: id.clone(),
        catalog_id: id,
        title,
        artist,
        album,
        artwork: art,
        artwork_small: art_sm,
        bg_color: String::new(),
        duration_ms: dur,
        kind: "spotify-track".to_string(),
        audio_traits: Vec::new(),
    })
}

fn parse_sp_album_card(v: &Value) -> Option<CollectionCard> {
    let id = v.get("id").and_then(Value::as_str)?.to_string();
    let name = v.get("name").and_then(Value::as_str)?.to_string();
    let artist = v
        .get("artists")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.get("name").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    Some(CollectionCard {
        id,
        col_type: "spotify-albums".to_string(),
        name,
        subtitle: artist,
        artwork: best_img(v.get("images"), false),
    })
}

fn parse_sp_playlist_card(v: &Value) -> Option<CollectionCard> {
    let id = v.get("id").and_then(Value::as_str)?.to_string();
    let name = v.get("name").and_then(Value::as_str)?.to_string();
    let owner = v
        .pointer("/owner/display_name")
        .and_then(Value::as_str)
        .unwrap_or("Spotify")
        .to_string();
    Some(CollectionCard {
        id,
        col_type: "spotify-playlists".to_string(),
        name,
        subtitle: owner,
        artwork: best_img(v.get("images"), false),
    })
}

fn parse_sp_artist_card(v: &Value) -> Option<CollectionCard> {
    let id = v.get("id").and_then(Value::as_str)?.to_string();
    let name = v.get("name").and_then(Value::as_str)?.to_string();
    let genre = v
        .pointer("/genres/0")
        .and_then(Value::as_str)
        .unwrap_or("Spotify 藝人")
        .to_string();
    Some(CollectionCard {
        id,
        col_type: "spotify-artists".to_string(),
        name,
        subtitle: genre,
        artwork: best_img(v.get("images"), false),
    })
}

// ---- High-Level Data Loaders ----

pub async fn fetch_home() -> Result<(Vec<ShelfData>, Vec<CollectionCard>, Vec<AgentTrack>), String> {
    let q_rec = [("limit", "20".to_string())];
    let q_top = [("limit", "20".to_string()), ("time_range", "short_term".to_string())];
    let q_new = [("limit", "16".to_string())];
    let q_pl = [("limit", "12".to_string())];
    let (recent_r, top_tr_r, new_rel_r, my_pl_r) = tokio::join!(
        api_req(Method::GET, "/v1/me/player/recently-played", &q_rec, None),
        api_req(Method::GET, "/v1/me/top/tracks", &q_top, None),
        api_req(Method::GET, "/v1/browse/new-releases", &q_new, None),
        api_req(Method::GET, "/v1/me/playlists", &q_pl, None),
    );

    let mut first_err: Option<String> = None;
    let mut shelves = Vec::new();

    match my_pl_r {
        Ok(pl_v) => {
            let items: Vec<CollectionCard> = pl_v
                .get("items")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(parse_sp_playlist_card).collect())
                .unwrap_or_default();
            if !items.is_empty() {
                shelves.push(ShelfData {
                    title: "你的 Spotify 播放清單".to_string(),
                    items,
                });
            }
        }
        Err(e) => {
            if first_err.is_none() {
                first_err = Some(e);
            }
        }
    }

    // Deduplicated recent albums
    match recent_r {
        Ok(rec_v) => {
            let mut seen = std::collections::HashSet::new();
            let mut rec_albums = Vec::new();
            if let Some(arr) = rec_v.get("items").and_then(Value::as_array) {
                for it in arr {
                    if let Some(al) = it.pointer("/track/album") {
                        if let Some(c) = parse_sp_album_card(al) {
                            if seen.insert(c.id.clone()) {
                                rec_albums.push(c);
                            }
                        }
                    }
                }
            }
            if !rec_albums.is_empty() {
                shelves.push(ShelfData {
                    title: "最近常聽的專輯".to_string(),
                    items: rec_albums,
                });
            }
        }
        Err(e) => {
            if first_err.is_none() {
                first_err = Some(e);
            }
        }
    }

    let top_albums: Vec<CollectionCard> = match new_rel_r {
        Ok(v) => v
            .pointer("/albums/items")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(parse_sp_album_card).collect())
            .unwrap_or_default(),
        Err(e) => {
            if first_err.is_none() {
                first_err = Some(e);
            }
            Vec::new()
        }
    };
    if !top_albums.is_empty() {
        shelves.push(ShelfData {
            title: "最新發行".to_string(),
            items: top_albums.clone(),
        });
    }

    let top_songs: Vec<AgentTrack> = match top_tr_r {
        Ok(v) => v
            .get("items")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|x| parse_sp_track(x, None)).collect())
            .unwrap_or_default(),
        Err(e) => {
            if first_err.is_none() {
                first_err = Some(e);
            }
            Vec::new()
        }
    };

    if shelves.is_empty() && top_songs.is_empty() {
        if let Some(err) = first_err {
            return Err(err);
        }
    }

    Ok((shelves, top_albums, top_songs))
}

pub async fn fetch_library(
) -> Result<(Vec<CollectionCard>, Vec<CollectionCard>, Vec<AgentTrack>, Vec<AgentTrack>), String> {
    let q_pl = [("limit", "50".to_string())];
    let q_al = [("limit", "40".to_string())];
    let q_tr = [("limit", "50".to_string())];
    let q_rec = [("limit", "30".to_string())];
    let (pl_r, al_r, tr_r, rec_r) = tokio::join!(
        api_req(Method::GET, "/v1/me/playlists", &q_pl, None),
        api_req(Method::GET, "/v1/me/albums", &q_al, None),
        api_req(Method::GET, "/v1/me/tracks", &q_tr, None),
        api_req(Method::GET, "/v1/me/player/recently-played", &q_rec, None),
    );

    let playlists: Vec<CollectionCard> = pl_r
        .ok()
        .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
        .map(|a| a.iter().filter_map(parse_sp_playlist_card).collect())
        .unwrap_or_default();
    let albums: Vec<CollectionCard> = al_r
        .ok()
        .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.get("album").and_then(parse_sp_album_card))
                .collect()
        })
        .unwrap_or_default();
    let songs: Vec<AgentTrack> = tr_r
        .ok()
        .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.get("track").and_then(|t| parse_sp_track(t, None)))
                .collect()
        })
        .unwrap_or_default();
    let recent: Vec<AgentTrack> = rec_r
        .ok()
        .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.get("track").and_then(|t| parse_sp_track(t, None)))
                .collect()
        })
        .unwrap_or_default();

    Ok((playlists, albums, songs, recent))
}

pub async fn search(
    term: &str,
) -> Result<(Vec<AgentTrack>, Vec<CollectionCard>, Vec<CollectionCard>, Vec<CollectionCard>), String> {
    let v = api_req(
        Method::GET,
        "/v1/search",
        &[
            ("q", term.to_string()),
            ("type", "track,artist,album,playlist".to_string()),
            ("limit", "15".to_string()),
        ],
        None,
    )
    .await?;

    let songs: Vec<AgentTrack> = v
        .pointer("/tracks/items")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| parse_sp_track(x, None)).collect())
        .unwrap_or_default();
    let artists: Vec<CollectionCard> = v
        .pointer("/artists/items")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(parse_sp_artist_card).collect())
        .unwrap_or_default();
    let albums: Vec<CollectionCard> = v
        .pointer("/albums/items")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(parse_sp_album_card).collect())
        .unwrap_or_default();
    let playlists: Vec<CollectionCard> = v
        .pointer("/playlists/items")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(parse_sp_playlist_card).collect())
        .unwrap_or_default();

    Ok((songs, artists, albums, playlists))
}

pub async fn fetch_collection_detail(
    col_type: &str,
    id: &str,
) -> Result<CollectionDetail, String> {
    if col_type.contains("album") {
        let v = api_req(Method::GET, &format!("/v1/albums/{id}"), &[], None).await?;
        let name = v.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        let art = best_img(v.get("images"), false);
        let art_sm = best_img(v.get("images"), true);
        let subtitle = v
            .get("artists")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.get("name").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let tracks: Vec<AgentTrack> = v
            .pointer("/tracks/items")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| parse_sp_track(x, Some((&name, &art, &art_sm))))
                    .collect()
            })
            .unwrap_or_default();
        Ok(CollectionDetail {
            id: id.to_string(),
            col_type: "spotify-albums".to_string(),
            name,
            subtitle,
            artwork: art,
            tracks,
        })
    } else {
        let v = api_req(Method::GET, &format!("/v1/playlists/{id}"), &[], None).await?;
        let name = v.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        let subtitle = v
            .pointer("/owner/display_name")
            .and_then(Value::as_str)
            .unwrap_or("Spotify")
            .to_string();
        let art = best_img(v.get("images"), false);
        let tracks: Vec<AgentTrack> = v
            .pointer("/tracks/items")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.get("track").and_then(|t| parse_sp_track(t, None)))
                    .collect()
            })
            .unwrap_or_default();
        Ok(CollectionDetail {
            id: id.to_string(),
            col_type: "spotify-playlists".to_string(),
            name,
            subtitle,
            artwork: art,
            tracks,
        })
    }
}

pub async fn fetch_artist_detail(
    artist_name: &str,
    artist_id: Option<&str>,
) -> Result<ArtistDetail, String> {
    let mut aid = artist_id.unwrap_or("").trim().to_string();
    if aid.is_empty() && !artist_name.trim().is_empty() {
        let first_name = artist_name.split(',').next().unwrap_or(artist_name).trim();
        let sr = api_req(
            Method::GET,
            "/v1/search",
            &[
                ("q", first_name.to_string()),
                ("type", "artist".to_string()),
                ("limit", "3".to_string()),
            ],
            None,
        )
        .await?;
        aid = sr
            .pointer("/artists/items/0/id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
    }
    if aid.is_empty() {
        return Err("找不到該 Spotify 藝人".to_string());
    }

    let p_info = format!("/v1/artists/{aid}");
    let p_top = format!("/v1/artists/{aid}/top-tracks");
    let p_alb = format!("/v1/artists/{aid}/albums");
    let q_alb = [("include_groups", "album".to_string()), ("limit", "20".to_string())];
    let q_sgl = [("include_groups", "single".to_string()), ("limit", "20".to_string())];
    let (info_r, top_r, alb_r, sgl_r) = tokio::join!(
        api_req(Method::GET, &p_info, &[], None),
        api_req(Method::GET, &p_top, &[], None),
        api_req(Method::GET, &p_alb, &q_alb, None),
        api_req(Method::GET, &p_alb, &q_sgl, None),
    );

    let info = info_r?;
    let name = info
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(artist_name)
        .to_string();
    let artwork = best_img(info.get("images"), false);
    let genres: Vec<String> = info
        .get("genres")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).take(4).collect())
        .unwrap_or_default();
    let followers = info
        .pointer("/followers/total")
        .and_then(Value::as_u64)
        .map(|n| format!("Spotify 追蹤人數：{n}"))
        .unwrap_or_default();

    let top_songs: Vec<AgentTrack> = top_r
        .ok()
        .and_then(|v| v.get("tracks").and_then(Value::as_array).cloned())
        .map(|a| a.iter().filter_map(|x| parse_sp_track(x, None)).collect())
        .unwrap_or_default();
    let albums: Vec<CollectionCard> = alb_r
        .ok()
        .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
        .map(|a| a.iter().filter_map(parse_sp_album_card).collect())
        .unwrap_or_default();
    let singles: Vec<CollectionCard> = sgl_r
        .ok()
        .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
        .map(|a| a.iter().filter_map(parse_sp_album_card).collect())
        .unwrap_or_default();

    Ok(ArtistDetail {
        id: aid,
        name,
        artwork,
        genres,
        bio: followers,
        station_id: String::new(),
        top_songs,
        albums,
        singles,
    })
}

// ---- Spotify Connect Playback & Cross-Device Control ----

pub async fn get_playback_state() -> Result<SpotifyPlaybackState, String> {
    let v = api_req(Method::GET, "/v1/me/player", &[], None).await?;
    if v.get("item").is_none() {
        return Ok(SpotifyPlaybackState::default());
    }
    let playing = v.get("is_playing").and_then(Value::as_bool).unwrap_or(false);
    let pos_ms = v.get("progress_ms").and_then(Value::as_u64).unwrap_or(0);
    let now_playing = v.get("item").and_then(|t| parse_sp_track(t, None));
    let dur_ms = now_playing.as_ref().map(|t| t.duration_ms).unwrap_or(0);
    let shuffle = v.get("shuffle_state").and_then(Value::as_bool).unwrap_or(false);
    let repeat_mode = match v.get("repeat_state").and_then(Value::as_str).unwrap_or("off") {
        "track" => 1,
        "context" => 2,
        _ => 0,
    };
    let dev = v.get("device").map(|d| SpotifyDevice {
        id: d.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
        name: d.get("name").and_then(Value::as_str).unwrap_or("Spotify 裝置").to_string(),
        device_type: d.get("type").and_then(Value::as_str).unwrap_or("Computer").to_string(),
        is_active: d.get("is_active").and_then(Value::as_bool).unwrap_or(true),
        volume_percent: d.get("volume_percent").and_then(Value::as_u64).unwrap_or(75) as u32,
    });
    let volume = dev
        .as_ref()
        .map(|d| (d.volume_percent as f64) / 100.0)
        .unwrap_or(0.75);

    Ok(SpotifyPlaybackState {
        active: true,
        playing,
        position_sec: (pos_ms as f64) / 1000.0,
        duration_sec: (dur_ms as f64) / 1000.0,
        volume,
        shuffle,
        repeat_mode,
        now_playing,
        device: dev,
    })
}

pub async fn get_devices() -> Result<Vec<SpotifyDevice>, String> {
    let v = api_req(Method::GET, "/v1/me/player/devices", &[], None).await?;
    let devs = v
        .get("devices")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|d| {
                    let id = d.get("id").and_then(Value::as_str)?.to_string();
                    Some(SpotifyDevice {
                        id,
                        name: d.get("name").and_then(Value::as_str).unwrap_or("Spotify").to_string(),
                        device_type: d.get("type").and_then(Value::as_str).unwrap_or("Computer").to_string(),
                        is_active: d.get("is_active").and_then(Value::as_bool).unwrap_or(false),
                        volume_percent: d.get("volume_percent").and_then(Value::as_u64).unwrap_or(75) as u32,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(devs)
}

pub async fn transfer_playback(device_id: &str, play: bool) -> Result<(), String> {
    api_req(
        Method::PUT,
        "/v1/me/player",
        &[],
        Some(json!({ "device_ids": [device_id], "play": play })),
    )
    .await?;
    Ok(())
}

async fn resolve_target_device(preferred: Option<&str>) -> Option<String> {
    if let Some(p) = preferred.filter(|s| !s.is_empty()) {
        return Some(p.to_string());
    }
    let devs = get_devices().await.ok()?;
    let embedded_id = crate::spotify_player::device_id();
    devs.iter()
        .find(|d| d.is_active)
        .or_else(|| {
            devs.iter().find(|d| {
                d.name == crate::spotify_player::EMBEDDED_DEVICE_NAME || d.id == embedded_id
            })
        })
        .or_else(|| devs.first())
        .map(|d| d.id.clone())
}

pub async fn play_tracks(
    tracks: &[AgentTrack],
    start_idx: usize,
    shuffle: bool,
    preferred_device: Option<&str>,
) -> Result<(), String> {
    let uris: Vec<String> = tracks
        .iter()
        .filter(|t| !t.id.is_empty())
        .take(100)
        .map(|t| format!("spotify:track:{}", t.id))
        .collect();
    if uris.is_empty() {
        return Err("沒有可播放的 Spotify 曲目".to_string());
    }
    let dev_id = resolve_target_device(preferred_device).await;
    let q: Vec<(&str, String)> = dev_id
        .as_ref()
        .map(|id| vec![("device_id", id.clone())])
        .unwrap_or_default();
    let _ = api_req(
        Method::PUT,
        "/v1/me/player/shuffle",
        &[("state", if shuffle { "true".into() } else { "false".into() })],
        None,
    )
    .await;
    let pos = start_idx.min(uris.len().saturating_sub(1));
    let res = api_req(
        Method::PUT,
        "/v1/me/player/play",
        &q,
        Some(json!({ "uris": uris.clone(), "offset": { "position": pos } })),
    )
    .await;
    if let Err(e) = res {
        if (e.contains("404") || e.contains("NO_ACTIVE_DEVICE"))
            && crate::spotify_player::is_connected()
            && crate::spotify_player::play_tracks_direct(uris, pos)
        {
            return Ok(());
        }
        return Err(if e.contains("404") || e.contains("NO_ACTIVE_DEVICE") {
            "找不到線上 Spotify 裝置，請在右上角裝置選單啟動內建「Nyx (PC)」或開啟其他裝置的 Spotify"
                .to_string()
        } else {
            e
        });
    }
    Ok(())
}

pub async fn play_collection(
    col_type: &str,
    id: &str,
    preferred_device: Option<&str>,
) -> Result<(), String> {
    let uri = if col_type.contains("album") {
        format!("spotify:album:{id}")
    } else {
        format!("spotify:playlist:{id}")
    };
    let dev_id = resolve_target_device(preferred_device).await;
    let q: Vec<(&str, String)> = dev_id
        .as_ref()
        .map(|d| vec![("device_id", d.clone())])
        .unwrap_or_default();
    let res = api_req(
        Method::PUT,
        "/v1/me/player/play",
        &q,
        Some(json!({ "context_uri": uri.clone() })),
    )
    .await;
    if let Err(e) = res {
        if (e.contains("404") || e.contains("NO_ACTIVE_DEVICE"))
            && crate::spotify_player::is_connected()
            && crate::spotify_player::play_context_direct(uri, 0)
        {
            return Ok(());
        }
        return Err(e);
    }
    Ok(())
}

pub async fn control(action: &str, value: Option<f64>) -> Result<(), String> {
    match action {
        "play" => {
            api_req(Method::PUT, "/v1/me/player/play", &[], None).await?;
        }
        "pause" => {
            api_req(Method::PUT, "/v1/me/player/pause", &[], None).await?;
        }
        "next" => {
            api_req(Method::POST, "/v1/me/player/next", &[], None).await?;
        }
        "prev" => {
            api_req(Method::POST, "/v1/me/player/previous", &[], None).await?;
        }
        "seek" => {
            let ms = (value.unwrap_or(0.0).max(0.0) * 1000.0).round() as u64;
            api_req(Method::PUT, "/v1/me/player/seek", &[("position_ms", ms.to_string())], None).await?;
        }
        "volume" => {
            let pct = (value.unwrap_or(0.75).clamp(0.0, 1.0) * 100.0).round() as u32;
            api_req(Method::PUT, "/v1/me/player/volume", &[("volume_percent", pct.to_string())], None).await?;
        }
        "shuffle" => {
            let on = value.unwrap_or(0.0) > 0.5;
            api_req(Method::PUT, "/v1/me/player/shuffle", &[("state", if on { "true".into() } else { "false".into() })], None).await?;
        }
        "repeat" => {
            let mode = match value.unwrap_or(0.0).round() as u8 {
                1 => "track",
                2 => "context",
                _ => "off",
            };
            api_req(Method::PUT, "/v1/me/player/repeat", &[("state", mode.to_string())], None).await?;
        }
        _ => {}
    }
    Ok(())
}

pub async fn queue_track(track_id: &str) -> Result<(), String> {
    api_req(
        Method::POST,
        "/v1/me/player/queue",
        &[("uri", format!("spotify:track:{track_id}"))],
        None,
    )
    .await?;
    Ok(())
}

pub async fn check_saved_track(track_id: &str) -> bool {
    api_req(
        Method::GET,
        "/v1/me/tracks/contains",
        &[("ids", track_id.to_string())],
        None,
    )
    .await
    .ok()
    .and_then(|v| v.get(0).and_then(Value::as_bool))
    .unwrap_or(false)
}

pub async fn set_saved_track(track_id: &str, saved: bool) -> Result<(), String> {
    let m = if saved { Method::PUT } else { Method::DELETE };
    api_req(m, "/v1/me/tracks", &[("ids", track_id.to_string())], None).await?;
    Ok(())
}

pub async fn add_track_to_playlist(playlist_id: &str, track_id: &str) -> Result<(), String> {
    api_req(
        Method::POST,
        &format!("/v1/playlists/{playlist_id}/tracks"),
        &[],
        Some(json!({ "uris": [format!("spotify:track:{track_id}")] })),
    )
    .await?;
    Ok(())
}

pub async fn create_playlist(name: &str, track_id: Option<&str>) -> Result<Option<CollectionCard>, String> {
    let uid = get_auth_snapshot().user_id;
    if uid.is_empty() {
        return Err("無法取得 Spotify 使用者 ID".to_string());
    }
    let created = api_req(
        Method::POST,
        &format!("/v1/users/{uid}/playlists"),
        &[],
        Some(json!({ "name": name, "public": false })),
    )
    .await?;
    let card = parse_sp_playlist_card(&created);
    if let (Some(ref c), Some(tid)) = (&card, track_id) {
        if !tid.is_empty() {
            let _ = add_track_to_playlist(&c.id, tid).await;
        }
    }
    Ok(card)
}

pub async fn add_to_library(col_type: &str, id: &str) -> Result<(), String> {
    if col_type.contains("album") {
        api_req(Method::PUT, "/v1/me/albums", &[("ids", id.to_string())], None).await?;
    } else if col_type.contains("playlist") {
        api_req(Method::PUT, &format!("/v1/playlists/{id}/followers"), &[], Some(json!({}))).await?;
    } else {
        api_req(Method::PUT, "/v1/me/tracks", &[("ids", id.to_string())], None).await?;
    }
    Ok(())
}
