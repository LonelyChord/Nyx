// Direct Rust HTTP client for Apple Music (`amp-api.music.apple.com`).
// Eliminates the need for a hidden WebView2 just to browse catalog, library, lyrics, or mutate ratings/playlists.

#![allow(dead_code)]

use crate::am_agent::{self, is_numeric_catalog_id, AgentTrack};
use base64::{engine::general_purpose, Engine as _};
use once_cell::sync::Lazy;
use percent_encoding::percent_decode_str;
use regex::Regex;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::RwLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const AMP_API_BASE: &str = "https://amp-api.music.apple.com";
const WEB_ORIGIN: &str = "https://music.apple.com";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/132.0.0.0 Safari/537.36";

static HTTP_CLIENT: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(18))
        .pool_max_idle_per_host(16)
        .tcp_nodelay(true)
        .user_agent(USER_AGENT)
        .build()
        .unwrap_or_default()
});

static JWT_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}").unwrap()
});

static SCRIPT_SRC_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(/assets/index[^"'\s<>]+\.js)"#).unwrap()
});

static HTML_TAG_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"<[^>]+>").unwrap());
static WS_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthStore {
    #[serde(default)]
    pub user_token: String,
    #[serde(default)]
    pub developer_token: String,
    #[serde(default)]
    pub dev_token_exp: Option<u64>,
    #[serde(default = "default_storefront")]
    pub storefront: String,
    #[serde(default)]
    pub user_name: String,
    #[serde(default)]
    pub user_avatar: String,
}

impl Default for AuthStore {
    fn default() -> Self {
        Self {
            user_token: String::new(),
            developer_token: String::new(),
            dev_token_exp: None,
            storefront: default_storefront(),
            user_name: String::new(),
            user_avatar: String::new(),
        }
    }
}

fn default_storefront() -> String {
    "tw".to_string()
}

static AUTH_STATE: Lazy<RwLock<AuthStore>> = Lazy::new(|| RwLock::new(AuthStore::default()));
static AUTH_DIR: Lazy<RwLock<Option<PathBuf>>> = Lazy::new(|| RwLock::new(None));

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn auth_file_path() -> Option<PathBuf> {
    let base = AUTH_DIR.read().ok().and_then(|g| g.clone()).or_else(|| {
        std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("com.bocchi.applemusic.custom"))
    })?;
    Some(base.join("am_auth.json"))
}

pub fn init_storage_dir(dir: PathBuf) {
    if let Ok(mut g) = AUTH_DIR.write() {
        *g = Some(dir);
    }
    load_auth_from_disk();
}

pub fn load_auth_from_disk() {
    let Some(path) = auth_file_path() else {
        return;
    };
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(mut parsed) = serde_json::from_str::<AuthStore>(&raw) {
            if parsed.storefront.trim().is_empty() {
                parsed.storefront = "tw".to_string();
            }
            am_agent::set_active_storefront(&parsed.storefront);
            if let Ok(mut g) = AUTH_STATE.write() {
                *g = parsed;
            }
        }
    }
}

fn save_auth_to_disk(store: &AuthStore) {
    // Tests start signed out: saving would wipe the real sign-in.
    if cfg!(test) {
        return;
    }
    let Some(path) = auth_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json_str) = serde_json::to_string_pretty(store) {
        let _ = fs::write(&path, json_str);
    }
}

pub fn get_auth_snapshot() -> AuthStore {
    let mut store = AUTH_STATE
        .read()
        .map(|g| g.clone())
        .unwrap_or_default();
    if store.storefront.trim().is_empty() {
        store.storefront = default_storefront();
    }
    store
}

pub fn is_authorized() -> bool {
    AUTH_STATE
        .read()
        .map(|g| !g.user_token.trim().is_empty())
        .unwrap_or(false)
}

pub fn normalize_user_token(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches(|c| c == '"' || c == '\'').trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut extracted = trimmed;
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("media-user-token") || lower.contains("music-user-token") {
        for part in trimmed.split(|c| c == ';' || c == '\n' || c == '\r') {
            let mut seg = part.trim();
            if seg.is_empty() {
                continue;
            }
            if seg.len() >= 7 && seg[..7].eq_ignore_ascii_case("cookie:") {
                seg = seg[7..].trim();
            }
            if let Some(pos) = seg.find(['=', ':']) {
                let k = seg[..pos].trim();
                let v = seg[pos + 1..].trim();
                if k.eq_ignore_ascii_case("media-user-token")
                    || k.eq_ignore_ascii_case("music-user-token")
                {
                    extracted = v;
                    break;
                }
            }
        }
    }
    let cleaned = extracted
        .trim()
        .trim_end_matches(';')
        .trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .trim();
    if cleaned.is_empty() {
        return String::new();
    }
    let decoded = if cleaned.contains('%') {
        percent_decode_str(cleaned)
            .decode_utf8()
            .map(|s| s.into_owned())
            .unwrap_or_else(|_| cleaned.to_string())
    } else {
        cleaned.to_string()
    };
    decoded
        .trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}

pub fn clear_user_auth() {
    if let Ok(mut g) = AUTH_STATE.write() {
        g.user_token.clear();
        g.user_name.clear();
        g.user_avatar.clear();
        save_auth_to_disk(&g);
    }
}

pub async fn set_and_verify_credentials(
    raw_user_token: &str,
    dev_token_opt: Option<&str>,
    storefront_opt: Option<&str>,
    user_name_opt: Option<&str>,
    user_avatar_opt: Option<&str>,
) -> Result<AuthStore, String> {
    let clean_tok = normalize_user_token(raw_user_token);
    if clean_tok.len() < 16 {
        return Err("無效的 media-user-token 格式".to_string());
    }

    if let Some(dt) = dev_token_opt.map(str::trim).filter(|s| s.starts_with("eyJ")) {
        let exp = decode_jwt_exp(dt);
        if let Ok(mut g) = AUTH_STATE.write() {
            g.developer_token = dt.to_string();
            g.dev_token_exp = exp;
        }
    }

    // Verify token against /v1/me/storefront (auto-detects Apple ID region!)
    let dev_tok = ensure_dev_token(false).await?;
    let resp = HTTP_CLIENT
        .get(format!("{AMP_API_BASE}/v1/me/storefront"))
        .header("Authorization", format!("Bearer {dev_tok}"))
        .header("Music-User-Token", &clean_tok)
        .header("Media-User-Token", &clean_tok)
        .header("Origin", WEB_ORIGIN)
        .header("Referer", format!("{WEB_ORIGIN}/"))
        .send()
        .await
        .map_err(|e| format!("驗證 Apple Music Token 失敗: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Apple Music Token 驗證失敗 (HTTP {})，請重新登入或確認 Token 有效",
            resp.status().as_u16()
        ));
    }
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    let detected_sf = body
        .pointer("/data/0/id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| storefront_opt.map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or("tw")
        .to_ascii_lowercase();

    am_agent::set_active_storefront(&detected_sf);
    let updated = {
        let mut g = AUTH_STATE.write().map_err(|_| "Auth lock poisoned")?;
        g.user_token = clean_tok;
        g.storefront = detected_sf;
        if let Some(name) = user_name_opt.map(str::trim).filter(|s| !s.is_empty()) {
            g.user_name = name.to_string();
        }
        if let Some(av) = user_avatar_opt.map(str::trim).filter(|s| !s.is_empty()) {
            g.user_avatar = av.to_string();
        }
        save_auth_to_disk(&g);
        g.clone()
    };
    Ok(updated)
}

fn decode_jwt_json(seg: &str) -> Option<Value> {
    let bytes = general_purpose::URL_SAFE_NO_PAD
        .decode(seg)
        .or_else(|_| general_purpose::URL_SAFE.decode(seg))
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn decode_jwt_exp(jwt: &str) -> Option<u64> {
    let payload = jwt.split('.').nth(1)?;
    decode_jwt_json(payload)?.get("exp")?.as_u64()
}

fn extract_best_dev_token(js_text: &str, now: u64) -> Option<(String, Option<u64>)> {
    let mut best: Option<(i32, String, Option<u64>)> = None;
    let mut seen = HashSet::new();
    for m in JWT_RE.find_iter(js_text) {
        let tok = m.as_str();
        if !seen.insert(tok) {
            continue;
        }
        let parts: Vec<&str> = tok.split('.').collect();
        if parts.len() != 3 {
            continue;
        }
        let Some(hdr) = decode_jwt_json(parts[0]) else { continue };
        let Some(pay) = decode_jwt_json(parts[1]) else { continue };
        let exp = pay.get("exp").and_then(Value::as_u64);
        if let Some(ts) = exp {
            if ts <= now.saturating_add(120) {
                continue;
            }
        }
        let mut score = 0;
        if pay.get("iss").and_then(Value::as_str) == Some("AMPWebPlay") {
            score += 100;
        }
        if hdr.get("kid").and_then(Value::as_str) == Some("WebPlayKid") {
            score += 50;
        }
        if hdr.get("alg").and_then(Value::as_str) == Some("ES256") {
            score += 20;
        }
        if best.as_ref().is_none_or(|(bs, _, _)| score > *bs) {
            best = Some((score, tok.to_string(), exp));
        }
    }
    best.map(|(_, t, e)| (t, e))
}

pub async fn ensure_dev_token(force_refresh: bool) -> Result<String, String> {
    let now = now_unix_secs();
    if !force_refresh {
        if let Ok(g) = AUTH_STATE.read() {
            let valid = !g.developer_token.is_empty()
                && g.dev_token_exp.is_none_or(|exp| exp > now.saturating_add(120));
            if valid {
                return Ok(g.developer_token.clone());
            }
        }
    }

    let sf_hint = get_auth_snapshot().storefront;
    let mut storefronts = vec![sf_hint];
    for fb in ["tw", "us"] {
        if !storefronts.iter().any(|s| s == fb) {
            storefronts.push(fb.to_string());
        }
    }

    for sf in storefronts {
        let page_url = format!("{WEB_ORIGIN}/{sf}/browse");
        let Ok(resp) = HTTP_CLIENT.get(&page_url).send().await else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(html) = resp.text().await else { continue };
        let mut paths = Vec::new();
        for cap in SCRIPT_SRC_RE.captures_iter(&html) {
            let p = cap[1].to_string();
            if !paths.contains(&p) {
                paths.push(p);
            }
        }
        for p in paths {
            let url = format!("{WEB_ORIGIN}{p}");
            let Ok(js_resp) = HTTP_CLIENT.get(&url).send().await else {
                continue;
            };
            if !js_resp.status().is_success() {
                continue;
            }
            let Ok(js_text) = js_resp.text().await else { continue };
            if let Some((tok, exp)) = extract_best_dev_token(&js_text, now_unix_secs()) {
                if let Ok(mut g) = AUTH_STATE.write() {
                    g.developer_token = tok.clone();
                    g.dev_token_exp = exp;
                    save_auth_to_disk(&g);
                }
                return Ok(tok);
            }
        }
    }
    Err("無法自動取得 Apple Music Developer Token，請檢查網路連線".to_string())
}

// ---- Core HTTP request helpers ----

fn map_api_lang(lang: Option<&str>) -> Option<&'static str> {
    match lang.unwrap_or("") {
        "zh-CN" => Some("zh-Hans-CN"),
        "en" => Some("en-US"),
        "ja" => Some("ja-JP"),
        "zh-TW" => Some("zh-Hant-TW"),
        _ => None,
    }
}

pub async fn api_request(
    method: Method,
    path: &str,
    query: &[(&str, String)],
    body: Option<Value>,
    require_auth: bool,
) -> Result<Value, String> {
    let auth = get_auth_snapshot();
    if require_auth && auth.user_token.trim().is_empty() {
        return Err("請先登入 Apple Music 帳號".to_string());
    }

    for attempt in 0..2 {
        let dev_tok = ensure_dev_token(attempt > 0).await?;
        let full_url = if path.starts_with("http://") || path.starts_with("https://") {
            path.to_string()
        } else if path.starts_with('/') {
            format!("{AMP_API_BASE}{path}")
        } else {
            format!("{AMP_API_BASE}/{path}")
        };

        let mut req = HTTP_CLIENT
            .request(method.clone(), &full_url)
            .header("Authorization", format!("Bearer {dev_tok}"))
            .header("Origin", WEB_ORIGIN)
            .header("Referer", format!("{WEB_ORIGIN}/"));

        if !auth.user_token.trim().is_empty() {
            req = req
                .header("Music-User-Token", auth.user_token.trim())
                .header("Media-User-Token", auth.user_token.trim());
        }
        if !query.is_empty() {
            req = req.query(query);
        }
        if let Some(ref b) = body {
            req = req.json(b);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| format!("Apple Music API 連線失敗: {e}"))?;
        let status = resp.status();

        if status.as_u16() == 401 && attempt == 0 {
            continue;
        }
        if !status.is_success() {
            let err_text = resp.text().await.unwrap_or_default();
            if status.as_u16() == 401 || status.as_u16() == 403 {
                return Err(format!("Apple Music 授權失效 ({})，請重新登入", status.as_u16()));
            }
            return Err(format!(
                "Apple Music API 錯誤 ({}): {}",
                status.as_u16(),
                err_text.chars().take(160).collect::<String>()
            ));
        }
        if status.as_u16() == 204 || status.as_u16() == 202 {
            return Ok(json!({}));
        }
        let parsed = resp.json::<Value>().await.unwrap_or_else(|_| json!({}));
        return Ok(parsed);
    }

    Err("Apple Music API 授權失敗".to_string())
}

// ---- Normalization matching ui/engine-bridge.js ----

pub fn format_artwork(artwork_obj: Option<&Value>, size: u32) -> String {
    let Some(url) = artwork_obj.and_then(|a| a.get("url")).and_then(Value::as_str) else {
        return String::new();
    };
    let s = size.to_string();
    url.replace("{w}", &s)
        .replace("{h}", &s)
        .replace("{c}", "cc")
        .replace("{f}", "webp")
}

fn strip_simple_html(s: &str) -> String {
    let no_tags = HTML_TAG_RE.replace_all(s, " ");
    WS_RE.replace_all(&no_tags, " ").trim().to_string()
}

pub fn serialize_media_item(item: &Value) -> Option<AgentTrack> {
    if !item.is_object() {
        return None;
    }
    let attr = item.get("attributes").unwrap_or(&Value::Null);
    let pp = attr.get("playParams").unwrap_or(&Value::Null);
    let id = item
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let catalog_id = pp
        .get("catalogId")
        .and_then(Value::as_str)
        .or_else(|| pp.get("id").and_then(Value::as_str))
        .unwrap_or(&id)
        .to_string();
    let kind = item
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("songs")
        .to_string();
    let title = attr
        .get("name")
        .and_then(Value::as_str)
        .or_else(|| item.get("title").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    let artist = attr
        .get("artistName")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let album = attr
        .get("albumName")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let duration_ms = attr
        .get("durationInMillis")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let artwork_obj = attr.get("artwork");
    let artwork = format_artwork(artwork_obj, 520);
    let artwork_small = format_artwork(artwork_obj, 120);
    let bg_color = artwork_obj
        .and_then(|a| a.get("bgColor"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| format!("#{s}"))
        .unwrap_or_default();
    let audio_traits = attr
        .get("audioTraits")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    Some(AgentTrack {
        id,
        catalog_id,
        kind,
        title,
        artist,
        album,
        duration_ms,
        artwork,
        artwork_small,
        bg_color,
        audio_traits,
    })
}

fn normalize_songs_json(arr: Option<&Vec<Value>>) -> Vec<Value> {
    arr.map(|list| {
        list.iter()
            .filter_map(serialize_media_item)
            .map(|t| serde_json::to_value(t).unwrap_or(Value::Null))
            .collect()
    })
    .unwrap_or_default()
}

fn normalize_collection(arr: Option<&Vec<Value>>, default_type: &str) -> Vec<Value> {
    let Some(list) = arr else {
        return Vec::new();
    };
    list.iter()
        .map(|item| {
            let attr = item.get("attributes").unwrap_or(&Value::Null);
            let col_type = item
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or(default_type);
            let ed_short = attr
                .pointer("/editorialNotes/short")
                .or_else(|| attr.pointer("/editorialNotes/tagline"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let subtitle = attr
                .get("artistName")
                .or_else(|| attr.get("curatorName"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| {
                    if col_type == "stations" {
                        strip_simple_html(ed_short)
                    } else {
                        String::new()
                    }
                });
            json!({
                "id": item.get("id").and_then(Value::as_str).unwrap_or(""),
                "type": col_type,
                "name": attr.get("name").and_then(Value::as_str).unwrap_or(""),
                "subtitle": subtitle,
                "artwork": format_artwork(attr.get("artwork"), 320),
                "canEdit": attr.get("canEdit").and_then(Value::as_bool).unwrap_or(false),
                "trackCount": attr.get("trackCount").and_then(Value::as_u64).unwrap_or(0),
                "playParams": attr.get("playParams").cloned().unwrap_or(Value::Null),
            })
        })
        .collect()
}

fn normalize_artists(arr: Option<&Vec<Value>>) -> Vec<Value> {
    let Some(list) = arr else {
        return Vec::new();
    };
    const GENERIC: &[&str] = &["Music", "音樂", "音乐", "ミュージック"];
    list.iter()
        .map(|item| {
            let attr = item.get("attributes").unwrap_or(&Value::Null);
            let genre = attr
                .get("genreNames")
                .and_then(Value::as_array)
                .and_then(|g| {
                    g.iter()
                        .filter_map(Value::as_str)
                        .find(|s| !s.is_empty() && !GENERIC.contains(s))
                })
                .unwrap_or("");
            json!({
                "id": item.get("id").and_then(Value::as_str).unwrap_or(""),
                "type": "artists",
                "name": attr.get("name").and_then(Value::as_str).unwrap_or(""),
                "subtitle": genre,
                "artwork": format_artwork(attr.get("artwork"), 320),
            })
        })
        .collect()
}

// ---- TTML lyrics parser (supports both word-by-word Sing syllable TTML and line TTML) ----

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimedWord {
    pub start: Option<i64>,
    pub end: Option<i64>,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub start: Option<i64>,
    pub end: Option<i64>,
    pub text: String,
    pub words: Option<Vec<TimedWord>>,
    #[serde(default)]
    pub bg_text: String,
    pub bg_words: Option<Vec<TimedWord>>,
    #[serde(default)]
    pub is_alt_voice: bool,
    #[serde(default)]
    pub translation: String,
}

fn unescape_xml(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = s
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'");
    // Numeric character references &#NNN; / &#xHHH;
    static NUM_ENT_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"&#(x[0-9A-Fa-f]+|[0-9]+);").unwrap());
    if out.contains("&#") {
        out = NUM_ENT_RE
            .replace_all(&out, |caps: &regex::Captures| {
                let raw = &caps[1];
                let code = if let Some(hex) = raw.strip_prefix('x').or_else(|| raw.strip_prefix('X')) {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    raw.parse::<u32>().ok()
                };
                code.and_then(char::from_u32)
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| caps[0].to_string())
            })
            .into_owned();
    }
    out
}

fn parse_ttml_time_ms(raw: &str) -> Option<i64> {
    let clean = raw.trim();
    if clean.is_empty() {
        return None;
    }
    if let Some(ms) = clean.strip_suffix("ms") {
        return ms.trim().parse::<f64>().ok().map(|v| v.round() as i64);
    }
    if let Some(sec) = clean.strip_suffix('s') {
        return sec
            .trim()
            .parse::<f64>()
            .ok()
            .map(|v| (v * 1000.0).round() as i64);
    }
    let parts: Option<Vec<f64>> = clean.split(':').map(|p| p.trim().parse::<f64>().ok()).collect();
    let parts = parts?;
    match parts.len() {
        3 => Some(((parts[0] * 3600.0 + parts[1] * 60.0 + parts[2]) * 1000.0).round() as i64),
        2 => Some(((parts[0] * 60.0 + parts[1]) * 1000.0).round() as i64),
        1 => Some((parts[0] * 1000.0).round() as i64),
        _ => None,
    }
}

fn extract_xml_attr(attrs: &str, name: &str) -> Option<String> {
    let needle_eq = format!("{name}=\"");
    if let Some(pos) = attrs.find(&needle_eq) {
        let rest = &attrs[pos + needle_eq.len()..];
        if let Some(end) = rest.find('"') {
            return Some(unescape_xml(&rest[..end]));
        }
    }
    let needle_sq = format!("{name}='");
    if let Some(pos) = attrs.find(&needle_sq) {
        let rest = &attrs[pos + needle_sq.len()..];
        if let Some(end) = rest.find('\'') {
            return Some(unescape_xml(&rest[..end]));
        }
    }
    None
}

fn lang_zh_priority(lang: &str) -> u8 {
    let l = lang.to_ascii_lowercase();
    if l.contains("hant") || l.contains("tw") || l.contains("hk") || l.contains("mo") {
        3
    } else if l.starts_with("zh") || l.contains("hans") || l.contains("cn") {
        2
    } else if l.is_empty() {
        1
    } else {
        0
    }
}

fn parse_p_fragment(
    frag: &str,
    capture_bg: bool,
) -> (String, Vec<TimedWord>, String, Vec<TimedWord>, String, u8) {
    let mut text = String::new();
    let mut words: Vec<TimedWord> = Vec::new();
    let mut bg_text = String::new();
    let mut bg_words: Vec<TimedWord> = Vec::new();
    let mut trans_text = String::new();
    let mut trans_prio: u8 = 0;
    let mut pos = 0usize;
    let bytes = frag.as_bytes();

    while pos < bytes.len() {
        if let Some(rel_lt) = frag[pos..].find('<') {
            let chunk = unescape_xml(&frag[pos..pos + rel_lt]);
            if !chunk.is_empty() {
                text.push_str(&chunk);
                if let Some(last) = words.last_mut() {
                    last.text.push_str(&chunk);
                }
            }
            pos += rel_lt;
            let Some(rel_gt) = frag[pos..].find('>') else {
                break;
            };
            let tag_inner = &frag[pos + 1..pos + rel_gt];
            pos += rel_gt + 1;

            if tag_inner.starts_with('/') {
                continue;
            }
            let self_closing = tag_inner.ends_with('/');
            let tag_trim = tag_inner.trim_end_matches('/').trim();
            let tag_name = tag_trim.split_whitespace().next().unwrap_or("");
            if tag_name != "span" || self_closing {
                continue;
            }

            // Find matching </span> with balanced nesting depth
            let content_start = pos;
            let mut depth = 1usize;
            let mut scan = pos;
            let mut content_end = frag.len();
            while scan < frag.len() && depth > 0 {
                let next_open = frag[scan..].find("<span");
                let next_close = frag[scan..].find("</span>");
                match (next_open, next_close) {
                    (Some(o), Some(c)) if o < c => {
                        let abs_o = scan + o;
                        if let Some(gt) = frag[abs_o..].find('>') {
                            if !frag[abs_o..abs_o + gt].ends_with('/') {
                                depth += 1;
                            }
                            scan = abs_o + gt + 1;
                        } else {
                            break;
                        }
                    }
                    (_, Some(c)) => {
                        let abs_c = scan + c;
                        depth -= 1;
                        if depth == 0 {
                            content_end = abs_c;
                            pos = abs_c + "</span>".len();
                            break;
                        }
                        scan = abs_c + "</span>".len();
                    }
                    _ => {
                        pos = frag.len();
                        break;
                    }
                }
            }

            let role = extract_xml_attr(tag_trim, "ttm:role")
                .or_else(|| extract_xml_attr(tag_trim, "role"))
                .unwrap_or_default();
            let inner = &frag[content_start..content_end];
            if role == "x-translation" {
                let lang = extract_xml_attr(tag_trim, "xml:lang")
                    .or_else(|| extract_xml_attr(tag_trim, "lang"))
                    .unwrap_or_default();
                let prio = lang_zh_priority(&lang);
                let clean = unescape_xml(&HTML_TAG_RE.replace_all(inner, "")).trim().to_string();
                if !clean.is_empty() && (trans_text.is_empty() || prio >= trans_prio) {
                    trans_text = clean;
                    trans_prio = prio;
                }
                continue;
            }
            if role == "x-roman" {
                continue;
            }

            if capture_bg && role == "x-bg" {
                let (bt, bw, _, _, _, _) = parse_p_fragment(inner, false);
                let clean_bt = bt.trim();
                if !clean_bt.is_empty() {
                    if !bg_text.is_empty() {
                        bg_text.push(' ');
                    }
                    bg_text.push_str(clean_bt);
                    bg_words.extend(bw);
                }
                continue;
            }

            if inner.contains("<span") {
                let (sub_t, sub_w, sub_bt, sub_bw, sub_tr, sub_tp) = parse_p_fragment(inner, capture_bg);
                text.push_str(&sub_t);
                words.extend(sub_w);
                if !sub_bt.is_empty() {
                    if !bg_text.is_empty() {
                        bg_text.push(' ');
                    }
                    bg_text.push_str(&sub_bt);
                    bg_words.extend(sub_bw);
                }
                if !sub_tr.is_empty() && (trans_text.is_empty() || sub_tp >= trans_prio) {
                    trans_text = sub_tr;
                    trans_prio = sub_tp;
                }
            } else {
                let begin = extract_xml_attr(tag_trim, "begin").and_then(|s| parse_ttml_time_ms(&s));
                let end = extract_xml_attr(tag_trim, "end").and_then(|s| parse_ttml_time_ms(&s));
                let wt = unescape_xml(&HTML_TAG_RE.replace_all(inner, ""));
                text.push_str(&wt);
                if !wt.is_empty() {
                    if begin.is_some() {
                        words.push(TimedWord {
                            start: begin,
                            end,
                            text: wt,
                        });
                    } else if let Some(last) = words.last_mut() {
                        last.text.push_str(&wt);
                    }
                }
            }
        } else {
            let chunk = unescape_xml(&frag[pos..]);
            if !chunk.is_empty() {
                text.push_str(&chunk);
                if let Some(last) = words.last_mut() {
                    last.text.push_str(&chunk);
                }
            }
            break;
        }
    }
    (text, words, bg_text, bg_words, trans_text, trans_prio)
}

fn extract_ttml_head_translations(ttml: &str) -> std::collections::HashMap<String, String> {
    static TR_BLOCK_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?s)<translation\b([^>]*)>(.*?)</translation>").unwrap());
    static TR_TEXT_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?s)<text\b([^>]*)>(.*?)</text>").unwrap());
    let mut best_prio: u8 = 0;
    let mut map = std::collections::HashMap::new();
    for cap in TR_BLOCK_RE.captures_iter(ttml) {
        let attrs = &cap[1];
        let body = &cap[2];
        let lang = extract_xml_attr(attrs, "xml:lang")
            .or_else(|| extract_xml_attr(attrs, "lang"))
            .unwrap_or_default();
        let prio = lang_zh_priority(&lang);
        if prio == 0 && !map.is_empty() {
            continue;
        }
        if prio >= best_prio {
            let mut cur = std::collections::HashMap::new();
            for tc in TR_TEXT_RE.captures_iter(body) {
                if let Some(k) = extract_xml_attr(&tc[1], "for") {
                    let v = unescape_xml(&HTML_TAG_RE.replace_all(&tc[2], "")).trim().to_string();
                    if !k.is_empty() && !v.is_empty() {
                        cur.insert(k, v);
                    }
                }
            }
            if !cur.is_empty() {
                best_prio = prio;
                map = cur;
            }
        }
    }
    map
}

pub fn parse_ttml_lyrics(ttml: &str) -> Vec<LyricLine> {
    if ttml.trim().is_empty() {
        return Vec::new();
    }
    static P_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?s)<p\b([^>]*)>(.*?)</p>").unwrap());
    let head_tr = extract_ttml_head_translations(ttml);

    let mut primary_agent = String::new();
    let mut lines = Vec::new();

    for cap in P_RE.captures_iter(ttml) {
        let attrs = &cap[1];
        let body = &cap[2];
        let begin = extract_xml_attr(attrs, "begin").and_then(|s| parse_ttml_time_ms(&s));
        let end = extract_xml_attr(attrs, "end").and_then(|s| parse_ttml_time_ms(&s));
        let agent = extract_xml_attr(attrs, "ttm:agent")
            .or_else(|| extract_xml_attr(attrs, "agent"))
            .unwrap_or_default();
        let key = extract_xml_attr(attrs, "itunes:key")
            .or_else(|| extract_xml_attr(attrs, "key"))
            .unwrap_or_default();
        if !agent.is_empty() && primary_agent.is_empty() {
            primary_agent = agent.clone();
        }
        let is_alt_voice = !agent.is_empty()
            && !primary_agent.is_empty()
            && agent != primary_agent
            && agent != "v1000";

        let (main_text, main_words, bg_text, bg_words, inline_tr, _) = parse_p_fragment(body, true);

        let clean_text = main_text.trim().to_string();
        let clean_bg = bg_text.trim().to_string();
        if clean_text.is_empty() && clean_bg.is_empty() {
            continue;
        }
        let translation = if !inline_tr.is_empty() {
            inline_tr
        } else if !key.is_empty() {
            head_tr.get(&key).cloned().unwrap_or_default()
        } else {
            String::new()
        };

        let has_main = !clean_text.is_empty();
        lines.push(LyricLine {
            start: begin,
            end,
            text: if has_main { clean_text } else { clean_bg.clone() },
            words: if !main_words.is_empty() {
                Some(main_words)
            } else {
                None
            },
            bg_text: if has_main && !clean_bg.is_empty() {
                clean_bg
            } else {
                String::new()
            },
            bg_words: if has_main && !bg_words.is_empty() {
                Some(bg_words)
            } else {
                None
            },
            is_alt_voice,
            translation,
        });
    }

    lines.sort_by_key(|l| l.start.unwrap_or(0));
    lines
}

// ---- High-level RPC handlers ----

pub async fn rpc_get_home(params: &Value) -> Result<Value, String> {
    let auth = get_auth_snapshot();
    let sf = &auth.storefront;
    let api_lang = map_api_lang(params.get("lang").and_then(Value::as_str));

    let mut rec_q = vec![("limit", "8".to_string())];
    let mut chart_q = vec![
        ("types", "songs,albums,playlists".to_string()),
        ("limit", "12".to_string()),
    ];
    if let Some(l) = api_lang {
        rec_q.push(("l", l.to_string()));
        chart_q.push(("l", l.to_string()));
    }

    let rec_fut = async {
        if !auth.user_token.trim().is_empty() {
            api_request(Method::GET, "/v1/me/recommendations", &rec_q, None, true)
                .await
                .unwrap_or_else(|_| json!({ "data": [] }))
        } else {
            json!({ "data": [] })
        }
    };
    let chart_fut = async {
        api_request(
            Method::GET,
            &format!("/v1/catalog/{sf}/charts"),
            &chart_q,
            None,
            false,
        )
        .await
        .unwrap_or_else(|_| json!({ "results": {} }))
    };

    let (recs, charts) = tokio::join!(rec_fut, chart_fut);

    let mut shelves = Vec::new();
    let mut discovered_name: Option<String> = None;
    if let Some(groups) = recs.get("data").and_then(Value::as_array) {
        for g in groups.iter().take(5) {
            let title = g
                .pointer("/attributes/title/stringForDisplay")
                .and_then(Value::as_str)
                .unwrap_or("為你推薦");
            let items = normalize_collection(
                g.pointer("/relationships/contents/data").and_then(Value::as_array),
                "playlists",
            );
            if auth.user_name.is_empty() && discovered_name.is_none() {
                for it in &items {
                    if let Some(sub) = it.get("subtitle").and_then(Value::as_str) {
                        if let Some(rest) = sub.strip_prefix("專屬") {
                            if let Some((nm, _)) = rest.split_once('的') {
                                let nm = nm.trim();
                                if !nm.is_empty() {
                                    discovered_name = Some(nm.to_string());
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            if !items.is_empty() {
                shelves.push(json!({ "title": title, "items": items }));
            }
        }
    }

    if let Some(nm) = discovered_name {
        if let Ok(mut g) = AUTH_STATE.write() {
            if g.user_name.is_empty() {
                g.user_name = nm;
                save_auth_to_disk(&g);
            }
        }
    }

    let top_songs = normalize_songs_json(charts.pointer("/results/songs/0/data").and_then(Value::as_array));
    let top_albums = normalize_collection(
        charts.pointer("/results/albums/0/data").and_then(Value::as_array),
        "albums",
    );
    let top_playlists = normalize_collection(
        charts.pointer("/results/playlists/0/data").and_then(Value::as_array),
        "playlists",
    );

    Ok(json!({
        "ok": true,
        "shelves": shelves,
        "topSongs": top_songs,
        "topAlbums": top_albums,
        "topPlaylists": top_playlists,
    }))
}

pub async fn rpc_search(params: &Value) -> Result<Value, String> {
    let term = params
        .get("term")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if term.is_empty() {
        return Ok(json!({
            "ok": true,
            "songs": [],
            "artists": [],
            "albums": [],
            "playlists": [],
            "stations": [],
        }));
    }
    let sf = get_auth_snapshot().storefront;
    let mut q = vec![
        ("term", term.to_string()),
        ("types", "songs,artists,albums,playlists,stations".to_string()),
        ("limit", "16".to_string()),
    ];
    if let Some(l) = map_api_lang(params.get("lang").and_then(Value::as_str)) {
        q.push(("l", l.to_string()));
    }
    let res = api_request(
        Method::GET,
        &format!("/v1/catalog/{sf}/search"),
        &q,
        None,
        false,
    )
    .await?;
    let r = res.get("results").unwrap_or(&Value::Null);
    Ok(json!({
        "ok": true,
        "songs": normalize_songs_json(r.pointer("/songs/data").and_then(Value::as_array)),
        "artists": normalize_artists(r.pointer("/artists/data").and_then(Value::as_array)),
        "albums": normalize_collection(r.pointer("/albums/data").and_then(Value::as_array), "albums"),
        "playlists": normalize_collection(r.pointer("/playlists/data").and_then(Value::as_array), "playlists"),
        "stations": normalize_collection(r.pointer("/stations/data").and_then(Value::as_array), "stations"),
    }))
}

const LIBRARY_PAGE: usize = 100;
/// Guards against a runaway loop; far above any real library.
const MAX_LIBRARY_ITEMS: usize = 50_000;

/// Offsets of the pages after the first, for a list of `total` items.
fn remaining_offsets(first_len: usize, total: usize) -> Vec<usize> {
    if first_len == 0 {
        return Vec::new();
    }
    (first_len..total.min(MAX_LIBRARY_ITEMS)).step_by(first_len).collect()
}

async fn library_page(path: &str, limit: usize, offset: usize) -> Result<Value, String> {
    let q = [("limit", limit.to_string()), ("offset", offset.to_string())];
    let mut attempt = 0;
    loop {
        match api_request(Method::GET, path, &q, None, true).await {
            Ok(v) => return Ok(v),
            Err(e) if attempt == 2 => return Err(e),
            Err(_) => {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(400 * attempt)).await;
            }
        }
    }
}

fn page_items(page: &Value) -> Vec<Value> {
    page.get("data").and_then(Value::as_array).cloned().unwrap_or_default()
}

fn has_next_page(page: &Value) -> bool {
    page.get("next").and_then(Value::as_str).is_some_and(|n| !n.is_empty())
}

/// Loads the pages after `first`. The flag is false when a page could not be loaded.
async fn library_rest(path: &str, first: &Value) -> (Vec<Value>, bool) {
    use futures_util::StreamExt;

    let mut items = page_items(first);
    let step = items.len();
    if step == 0 || !has_next_page(first) {
        return (items, true);
    }
    let mut complete = true;
    if let Some(total) = first.pointer("/meta/total").and_then(Value::as_u64) {
        let pages: Vec<Result<Value, String>> =
            futures_util::stream::iter(remaining_offsets(step, total as usize))
                .map(|offset| library_page(path, step, offset))
                .buffered(4)
                .collect()
                .await;
        for page in pages {
            match page {
                Ok(p) => items.extend(page_items(&p)),
                Err(_) => complete = false,
            }
        }
        return (items, complete);
    }
    while items.len() < MAX_LIBRARY_ITEMS {
        let Ok(page) = library_page(path, step, items.len()).await else {
            complete = false;
            break;
        };
        let more = page_items(&page);
        let done = more.is_empty() || !has_next_page(&page);
        items.extend(more);
        if done {
            break;
        }
    }
    (items, complete)
}

/// Loads the whole library. `on_first` gets the first page of every list when more follow.
pub async fn rpc_get_library(on_first: impl Fn(Value)) -> Result<Value, String> {
    if !is_authorized() {
        return Ok(json!({
            "ok": true,
            "playlists": [],
            "albums": [],
            "songs": [],
            "recentTracks": [],
        }));
    }
    const PLAYLISTS: &str = "/v1/me/library/playlists";
    const ALBUMS: &str = "/v1/me/library/albums";
    const SONGS: &str = "/v1/me/library/songs";
    let q_rc = [("limit", "30".to_string())];
    let (pl, al, sg, rc) = tokio::join!(
        library_page(PLAYLISTS, LIBRARY_PAGE, 0),
        library_page(ALBUMS, LIBRARY_PAGE, 0),
        library_page(SONGS, LIBRARY_PAGE, 0),
        api_request(Method::GET, "/v1/me/recent/played/tracks", &q_rc, None, true),
    );
    if let (Err(e), Err(_), Err(_)) = (&pl, &al, &sg) {
        return Err(e.clone());
    }
    let first_ok = pl.is_ok() && al.is_ok() && sg.is_ok();
    let [pl, al, sg, rc] = [pl, al, sg, rc].map(|r| r.unwrap_or_else(|_| json!({ "data": [] })));
    let recent = normalize_songs_json(Some(&page_items(&rc)));
    let bundle = |pl: &Vec<Value>, al: &Vec<Value>, sg: &Vec<Value>, complete: bool| {
        json!({
            "ok": true,
            "complete": complete,
            "playlists": normalize_collection(Some(pl), "library-playlists"),
            "albums": normalize_collection(Some(al), "library-albums"),
            "songs": normalize_songs_json(Some(sg)),
            "recentTracks": recent,
        })
    };
    if [&pl, &al, &sg].into_iter().any(has_next_page) {
        on_first(bundle(&page_items(&pl), &page_items(&al), &page_items(&sg), true));
    }
    let ((pl, pl_ok), (al, al_ok), (sg, sg_ok)) = tokio::join!(
        library_rest(PLAYLISTS, &pl),
        library_rest(ALBUMS, &al),
        library_rest(SONGS, &sg),
    );
    Ok(bundle(&pl, &al, &sg, first_ok && pl_ok && al_ok && sg_ok))
}

pub async fn rpc_get_recent_tracks(params: &Value) -> Result<Value, String> {
    if !is_authorized() {
        return Ok(json!({ "ok": true, "tracks": [] }));
    }
    let mut q = vec![("limit", "30".to_string())];
    if let Some(l) = map_api_lang(params.get("lang").and_then(Value::as_str)) {
        q.push(("l", l.to_string()));
    }
    let rc = api_request(Method::GET, "/v1/me/recent/played/tracks", &q, None, true)
        .await
        .unwrap_or_else(|_| json!({ "data": [] }));
    Ok(json!({
        "ok": true,
        "tracks": normalize_songs_json(rc.get("data").and_then(Value::as_array)),
    }))
}

/// Follow-up pages read for one album or playlist.
pub const MAX_TRACK_PAGES: usize = 50;

pub async fn fetch_collection_tracks(
    col_type: &str,
    col_id: &str,
    lang: Option<&str>,
    max_pages: usize,
) -> Result<(Value, Vec<AgentTrack>), String> {
    let sf = get_auth_snapshot().storefront;
    let is_user_lib = col_type.starts_with("library-");
    let path = match col_type {
        "library-playlists" => format!("/v1/me/library/playlists/{col_id}"),
        "library-albums" => format!("/v1/me/library/albums/{col_id}"),
        "albums" | "album" => format!("/v1/catalog/{sf}/albums/{col_id}"),
        _ => format!("/v1/catalog/{sf}/playlists/{col_id}"),
    };
    let mut q = vec![("include", "tracks".to_string()), ("extend", "audioTraits".to_string())];
    if let Some(l) = map_api_lang(lang) {
        q.push(("l", l.to_string()));
    }
    let res = api_request(Method::GET, &path, &q, None, is_user_lib).await?;
    let obj = res
        .pointer("/data/0")
        .cloned()
        .ok_or_else(|| "找不到專輯或歌單內容".to_string())?;
    let mut raw_tracks = obj
        .pointer("/relationships/tracks/data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut next_url = obj
        .pointer("/relationships/tracks/next")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut page = 0;
    while !next_url.is_empty() && page < max_pages {
        page += 1;
        let Ok(page_res) = api_request(Method::GET, &next_url, &[], None, is_user_lib).await else {
            break;
        };
        if let Some(arr) = page_res.get("data").and_then(Value::as_array) {
            if arr.is_empty() {
                break;
            }
            raw_tracks.extend(arr.iter().cloned());
        } else {
            break;
        }
        next_url = page_res
            .get("next")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
    }

    let tracks: Vec<AgentTrack> = raw_tracks.iter().filter_map(serialize_media_item).collect();
    Ok((obj, tracks))
}

pub async fn rpc_get_collection_detail(params: &Value) -> Result<Value, String> {
    let col_type = params.get("type").and_then(Value::as_str).unwrap_or("playlists");
    let col_id = params.get("id").and_then(Value::as_str).unwrap_or("");
    let lang = params.get("lang").and_then(Value::as_str);
    let (obj, tracks) = fetch_collection_tracks(col_type, col_id, lang, MAX_TRACK_PAGES).await?;
    let attr = obj.get("attributes").unwrap_or(&Value::Null);
    let tracks_json: Vec<Value> = tracks
        .into_iter()
        .map(|t| serde_json::to_value(t).unwrap_or(Value::Null))
        .collect();
    Ok(json!({
        "ok": true,
        "detail": {
            "id": obj.get("id").and_then(Value::as_str).unwrap_or(col_id),
            "type": obj.get("type").and_then(Value::as_str).unwrap_or(col_type),
            "name": attr.get("name").and_then(Value::as_str).unwrap_or(""),
            "subtitle": attr.get("artistName").or_else(|| attr.get("curatorName")).and_then(Value::as_str).unwrap_or(""),
            "description": attr.pointer("/description/standard").or_else(|| attr.pointer("/description/short")).and_then(Value::as_str).unwrap_or(""),
            "artwork": format_artwork(attr.get("artwork"), 600),
            "tracks": tracks_json,
        }
    }))
}

pub async fn rpc_get_artist_detail(params: &Value) -> Result<Value, String> {
    let sf = get_auth_snapshot().storefront;
    let api_lang = map_api_lang(params.get("lang").and_then(Value::as_str));
    let wanted_name = params.get("artistName").and_then(Value::as_str).unwrap_or("").trim();
    let wanted_lower = wanted_name.to_lowercase();
    let mut resolved_id = params
        .get("artistId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let pick_best = |list: Option<&Vec<Value>>| -> String {
        let Some(arr) = list else { return String::new() };
        if !wanted_lower.is_empty() {
            if let Some(exact) = arr.iter().find(|a| {
                a.pointer("/attributes/name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_lowercase()
                    == wanted_lower
            }) {
                if let Some(id) = exact.get("id").and_then(Value::as_str) {
                    return id.to_string();
                }
            }
        }
        arr.first()
            .and_then(|a| a.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };

    if resolved_id.is_empty() {
        let mut song_cid = params
            .get("songCatalogId")
            .or_else(|| params.get("songId"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if song_cid.starts_with("i.") {
            if let Ok(r) = api_request(Method::GET, &format!("/v1/me/library/songs/{song_cid}/catalog"), &[], None, true).await {
                song_cid = r.pointer("/data/0/id").and_then(Value::as_str).unwrap_or("").to_string();
            }
        }
        if !song_cid.is_empty() {
            if let Ok(r) = api_request(Method::GET, &format!("/v1/catalog/{sf}/songs/{song_cid}/artists"), &[], None, false).await {
                resolved_id = pick_best(r.get("data").and_then(Value::as_array));
            }
        }
    }

    if resolved_id.is_empty() {
        if let Some(alb) = params.get("albumId").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            let mut alb_cid = alb.to_string();
            if alb_cid.starts_with("l.") {
                if let Ok(r) = api_request(Method::GET, &format!("/v1/me/library/albums/{alb_cid}/catalog"), &[], None, true).await {
                    alb_cid = r.pointer("/data/0/id").and_then(Value::as_str).unwrap_or("").to_string();
                }
            }
            if !alb_cid.is_empty() {
                if let Ok(r) = api_request(Method::GET, &format!("/v1/catalog/{sf}/albums/{alb_cid}/artists"), &[], None, false).await {
                    resolved_id = pick_best(r.get("data").and_then(Value::as_array));
                }
            }
        }
    }

    if resolved_id.is_empty() && !wanted_name.is_empty() {
        let mut q = vec![
            ("term", wanted_name.to_string()),
            ("types", "artists".to_string()),
            ("limit", "5".to_string()),
        ];
        if let Some(l) = api_lang {
            q.push(("l", l.to_string()));
        }
        if let Ok(r) = api_request(Method::GET, &format!("/v1/catalog/{sf}/search"), &q, None, false).await {
            resolved_id = pick_best(r.pointer("/results/artists/data").and_then(Value::as_array));
        }
    }

    if resolved_id.is_empty() {
        return Err("找不到該藝人的資料頁面".to_string());
    }

    let mut q = vec![
        ("views", "top-songs,full-albums,singles".to_string()),
        ("include", "albums,station".to_string()),
    ];
    if let Some(l) = api_lang {
        q.push(("l", l.to_string()));
    }
    let res = match api_request(Method::GET, &format!("/v1/catalog/{sf}/artists/{resolved_id}"), &q, None, false).await {
        Ok(v) if v.pointer("/data/0").is_some() => v,
        _ => {
            let mut fq = vec![("include", "albums,station".to_string())];
            if let Some(l) = api_lang {
                fq.push(("l", l.to_string()));
            }
            api_request(Method::GET, &format!("/v1/catalog/{sf}/artists/{resolved_id}"), &fq, None, false).await?
        }
    };

    let obj = res.pointer("/data/0").ok_or_else(|| "找不到該藝人的資料頁面".to_string())?;
    let attr = obj.get("attributes").unwrap_or(&Value::Null);
    const GENERIC: &[&str] = &["Music", "音樂", "音乐", "ミュージック"];
    let genres: Vec<String> = attr
        .get("genreNames")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .filter(|g| !g.is_empty() && !GENERIC.contains(g))
                .take(3)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let bio = attr
        .pointer("/editorialNotes/standard")
        .or_else(|| attr.pointer("/editorialNotes/short"))
        .and_then(Value::as_str)
        .map(strip_simple_html)
        .unwrap_or_default();
    let station_id = obj
        .pointer("/relationships/station/data/0/id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut top_songs = normalize_songs_json(obj.pointer("/views/top-songs/data").and_then(Value::as_array));
    top_songs.truncate(15);

    let raw_full = obj
        .pointer("/views/full-albums/data")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .or_else(|| obj.pointer("/relationships/albums/data").and_then(Value::as_array));
    let raw_singles = obj.pointer("/views/singles/data").and_then(Value::as_array);

    let dedupe = |list: Option<&Vec<Value>>| -> Vec<Value> {
        let mut seen = HashSet::new();
        normalize_collection(list, "albums")
            .into_iter()
            .filter(|c| {
                let id = c.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                !id.is_empty() && seen.insert(id)
            })
            .collect()
    };
    let albums = dedupe(raw_full);
    let album_ids: HashSet<String> = albums
        .iter()
        .filter_map(|a| a.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    let singles: Vec<Value> = dedupe(raw_singles)
        .into_iter()
        .filter(|s| {
            s.get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| !album_ids.contains(id))
        })
        .collect();

    Ok(json!({
        "ok": true,
        "artist": {
            "id": obj.get("id").and_then(Value::as_str).unwrap_or(&resolved_id),
            "name": attr.get("name").and_then(Value::as_str).unwrap_or(wanted_name),
            "artwork": format_artwork(attr.get("artwork"), 600),
            "genres": genres,
            "bio": bio,
            "stationId": station_id,
            "topSongs": top_songs,
            "albums": albums,
            "singles": singles,
        }
    }))
}

pub async fn rpc_get_lyrics(params: &Value) -> Result<Value, String> {
    let mut song_id = params
        .get("catalogId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if song_id.is_empty() {
        return Ok(json!({ "ok": true, "lines": [] }));
    }
    if song_id.starts_with("i.") && is_authorized() {
        if let Ok(r) = api_request(Method::GET, &format!("/v1/me/library/songs/{song_id}/catalog"), &[], None, true).await {
            if let Some(cid) = r.pointer("/data/0/id").and_then(Value::as_str) {
                song_id = cid.to_string();
            }
        }
    }
    if !is_numeric_catalog_id(&song_id) {
        return Ok(json!({ "ok": true, "lines": [] }));
    }

    let sf = get_auth_snapshot().storefront;
    let mut ttml = String::new();
    let q_loc = [
        ("extend", "ttmlLocalizations".to_string()),
        ("l", "zh-Hant".to_string()),
    ];
    if let Ok(syl) = api_request(
        Method::GET,
        &format!("/v1/catalog/{sf}/songs/{song_id}/syllable-lyrics"),
        &q_loc,
        None,
        is_authorized(),
    )
    .await
    {
        if let Some(t) = syl
            .pointer("/data/0/attributes/ttmlLocalizations")
            .or_else(|| syl.pointer("/data/0/attributes/ttml"))
            .and_then(Value::as_str)
        {
            ttml = t.to_string();
        }
    }
    if ttml.is_empty() {
        if let Ok(res) = api_request(
            Method::GET,
            &format!("/v1/catalog/{sf}/songs/{song_id}/lyrics"),
            &q_loc,
            None,
            is_authorized(),
        )
        .await
        {
            if let Some(t) = res
                .pointer("/data/0/attributes/ttmlLocalizations")
                .or_else(|| res.pointer("/data/0/attributes/ttml"))
                .and_then(Value::as_str)
            {
                ttml = t.to_string();
            }
        }
    }
    let lines = parse_ttml_lyrics(&ttml);
    Ok(json!({ "ok": true, "lines": lines }))
}

// ---- Mutations (ratings, library, playlists) ----

pub async fn rpc_add_to_playlist(params: &Value) -> Result<Value, String> {
    let playlist_id = params.get("playlistId").and_then(Value::as_str).unwrap_or("").trim();
    let track_id = params
        .get("catalogId")
        .or_else(|| params.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if playlist_id.is_empty() || track_id.is_empty() {
        return Err("缺少歌單或歌曲識別碼".to_string());
    }
    let is_lib = track_id.starts_with("i.")
        || (params.get("catalogId").and_then(Value::as_str).unwrap_or("").is_empty()
            && params.get("type").and_then(Value::as_str) == Some("library-songs"));
    let track_type = if is_lib { "library-songs" } else { "songs" };
    let path = format!("/v1/me/library/playlists/{playlist_id}/tracks");
    let res = api_request(
        Method::POST,
        &path,
        &[],
        Some(json!({ "data": [{ "id": track_id, "type": track_type }] })),
        true,
    )
    .await;
    if res.is_err() {
        if let Some(fb) = params.get("id").and_then(Value::as_str).map(str::trim) {
            if fb.starts_with("i.") && fb != track_id {
                api_request(
                    Method::POST,
                    &path,
                    &[],
                    Some(json!({ "data": [{ "id": fb, "type": "library-songs" }] })),
                    true,
                )
                .await?;
                return Ok(json!({ "ok": true }));
            }
        }
        res?;
    }
    Ok(json!({ "ok": true }))
}

pub async fn rpc_create_playlist(params: &Value) -> Result<Value, String> {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("").trim();
    if name.is_empty() {
        return Err("請輸入播放列表名稱".to_string());
    }
    let mut body = json!({ "attributes": { "name": name } });
    if let Some(tid) = params.get("trackId").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        let tr_id = params
            .get("catalogId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(tid);
        let is_lib = tr_id.starts_with("i.")
            || params.get("trackType").and_then(Value::as_str) == Some("library-songs");
        body["relationships"] = json!({
            "tracks": { "data": [{ "id": tr_id, "type": if is_lib { "library-songs" } else { "songs" } }] }
        });
    }
    let created = api_request(Method::POST, "/v1/me/library/playlists", &[], Some(body), true).await?;
    let pl = created
        .pointer("/data/0")
        .map(|v| normalize_collection(Some(&vec![v.clone()]), "library-playlists").into_iter().next())
        .flatten();
    Ok(json!({ "ok": true, "playlist": pl }))
}

fn playlist_path(id: &str) -> Result<String, String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) {
        return Err("播放列表識別碼無效".to_string());
    }
    Ok(format!("/v1/me/library/playlists/{id}"))
}

pub async fn rename_playlist(id: &str, name: &str) -> Result<(), String> {
    let body = json!({ "attributes": { "name": name } });
    api_request(Method::PATCH, &playlist_path(id)?, &[], Some(body), true)
        .await
        .map(|_| ())
}

pub async fn delete_playlist(id: &str) -> Result<(), String> {
    api_request(Method::DELETE, &playlist_path(id)?, &[], None, true)
        .await
        .map(|_| ())
}

/// Removes every occurrence of a song; `track_id` is its id inside the library (`i.…`).
pub async fn remove_track_from_playlist(id: &str, track_id: &str) -> Result<(), String> {
    if !track_id.starts_with("i.") {
        return Err("這首歌還沒有同步到資料庫，請稍後再試".to_string());
    }
    let q = [
        ("ids[library-songs]", track_id.to_string()),
        ("mode", "all".to_string()),
    ];
    api_request(Method::DELETE, &format!("{}/tracks", playlist_path(id)?), &q, None, true)
        .await
        .map(|_| ())
}

pub async fn rpc_add_to_library(params: &Value) -> Result<Value, String> {
    let col_type = params.get("type").and_then(Value::as_str).unwrap_or("songs");
    let target_id = params
        .get("catalogId")
        .or_else(|| params.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if target_id.is_empty() {
        return Err("缺少項目識別碼".to_string());
    }
    let key = match col_type {
        "albums" | "album" => "ids[albums]",
        "playlists" | "playlist" => "ids[playlists]",
        _ => "ids[songs]",
    };
    api_request(
        Method::POST,
        "/v1/me/library",
        &[(key, target_id.to_string())],
        None,
        true,
    )
    .await?;
    Ok(json!({ "ok": true }))
}

pub async fn rpc_set_song_rating(params: &Value, loved: bool) -> Result<Value, String> {
    let primary = params
        .get("catalogId")
        .or_else(|| params.get("id"))
        .or_else(|| params.get("songId"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let fallback = params
        .get("id")
        .or_else(|| params.get("songId"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if primary.is_empty() {
        return Err("缺少歌曲識別碼".to_string());
    }
    let try_rate = |target_id: String| async move {
        let rtype = if target_id.starts_with("i.") {
            "library-songs"
        } else {
            "songs"
        };
        let path = format!("/v1/me/ratings/{rtype}/{target_id}");
        if loved {
            api_request(
                Method::PUT,
                &path,
                &[],
                Some(json!({ "type": "ratings", "attributes": { "value": 1 } })),
                true,
            )
            .await
        } else {
            api_request(Method::DELETE, &path, &[], None, true).await
        }
    };
    if let Err(e) = try_rate(primary.to_string()).await {
        if !fallback.is_empty() && fallback != primary {
            try_rate(fallback.to_string()).await?;
        } else {
            return Err(e);
        }
    }
    Ok(json!({ "ok": true, "loved": loved }))
}

pub async fn rpc_get_song_rating(params: &Value) -> Result<Value, String> {
    if !is_authorized() {
        return Ok(json!({ "ok": true, "loved": false }));
    }
    let target_id = params
        .get("catalogId")
        .or_else(|| params.get("id"))
        .or_else(|| params.get("songId"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if target_id.is_empty() {
        return Ok(json!({ "ok": true, "loved": false }));
    }
    let rtype = if target_id.starts_with("i.") {
        "library-songs"
    } else {
        "songs"
    };
    let res = api_request(Method::GET, &format!("/v1/me/ratings/{rtype}/{target_id}"), &[], None, true)
        .await
        .ok();
    let val = res
        .as_ref()
        .and_then(|v| v.pointer("/data/0/attributes/value"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    Ok(json!({ "ok": true, "loved": val == 1 }))
}

// ---- Playback track resolvers for AMPLibraryAgent ----

pub async fn resolve_tracks_by_ids(ids: &[String]) -> Result<Vec<AgentTrack>, String> {
    let sf = get_auth_snapshot().storefront;
    let mut catalog_ids = Vec::new();
    let mut lib_ids = Vec::new();
    for id in ids {
        let t = id.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with("i.") {
            lib_ids.push(t.to_string());
        } else {
            catalog_ids.push(t.to_string());
        }
    }

    let mut by_id: HashMap<String, AgentTrack> = HashMap::new();
    for chunk in catalog_ids.chunks(50) {
        let joined = chunk.join(",");
        if let Ok(res) = api_request(
            Method::GET,
            &format!("/v1/catalog/{sf}/songs"),
            &[("ids", joined), ("extend", "audioTraits".to_string())],
            None,
            false,
        )
        .await
        {
            if let Some(arr) = res.get("data").and_then(Value::as_array) {
                for item in arr {
                    if let Some(tr) = serialize_media_item(item) {
                        by_id.insert(tr.id.clone(), tr.clone());
                        if !tr.catalog_id.is_empty() {
                            by_id.insert(tr.catalog_id.clone(), tr);
                        }
                    }
                }
            }
        }
    }
    if !lib_ids.is_empty() && is_authorized() {
        for chunk in lib_ids.chunks(50) {
            let joined = chunk.join(",");
            if let Ok(res) = api_request(
                Method::GET,
                "/v1/me/library/songs",
                &[("ids", joined)],
                None,
                true,
            )
            .await
            {
                if let Some(arr) = res.get("data").and_then(Value::as_array) {
                    for item in arr {
                        if let Some(tr) = serialize_media_item(item) {
                            by_id.insert(tr.id.clone(), tr);
                        }
                    }
                }
            }
        }
    }

    let mut out = Vec::with_capacity(ids.len());
    for raw in ids {
        let t = raw.trim();
        if let Some(tr) = by_id.get(t) {
            out.push(tr.clone());
        } else if !t.is_empty() {
            out.push(AgentTrack {
                id: t.to_string(),
                catalog_id: if is_numeric_catalog_id(t) { t.to_string() } else { String::new() },
                kind: "songs".to_string(),
                ..Default::default()
            });
        }
    }
    Ok(out)
}

pub async fn fetch_station_tracks(station_id: &str) -> Result<Vec<AgentTrack>, String> {
    let sf = get_auth_snapshot().storefront;
    let mut tracks = Vec::new();
    let mut seen = HashSet::new();
    if is_authorized() {
        for _ in 0..2 {
            let res = api_request(
                Method::POST,
                &format!("/v1/me/stations/next-tracks/{station_id}"),
                &[("limit", "10".to_string()), ("extend", "audioTraits".to_string())],
                None,
                true,
            )
            .await;
            let Ok(v) = res else { break };
            let mut added = 0;
            if let Some(arr) = v.get("data").and_then(Value::as_array) {
                for item in arr {
                    if let Some(tr) = serialize_media_item(item) {
                        if seen.insert(tr.effective_id().to_string()) {
                            tracks.push(tr);
                            added += 1;
                        }
                    }
                }
            }
            if added == 0 {
                break;
            }
        }
    }
    if tracks.is_empty() {
        let res = api_request(
            Method::GET,
            &format!("/v1/catalog/{sf}/stations/{station_id}"),
            &[("include", "next-tracks".to_string()), ("extend", "audioTraits".to_string())],
            None,
            false,
        )
        .await?;
        if let Some(arr) = res.pointer("/data/0/relationships/next-tracks/data").and_then(Value::as_array) {
            for item in arr {
                if let Some(tr) = serialize_media_item(item) {
                    tracks.push(tr);
                }
            }
        }
    }
    if tracks.is_empty() {
        return Err("此電台目前沒有可播放曲目".to_string());
    }
    Ok(tracks)
}

pub async fn resolve_track_station(catalog_id: &str, id: &str) -> Result<(String, String, Vec<AgentTrack>), String> {
    let sf = get_auth_snapshot().storefront;
    let mut song_id = if !catalog_id.trim().is_empty() {
        catalog_id.trim().to_string()
    } else {
        id.trim().to_string()
    };
    if song_id.is_empty() {
        return Err("缺少歌曲識別碼".to_string());
    }
    if song_id.starts_with("i.") && is_authorized() {
        if let Ok(r) = api_request(Method::GET, &format!("/v1/me/library/songs/{song_id}/catalog"), &[], None, true).await {
            if let Some(cid) = r.pointer("/data/0/id").and_then(Value::as_str) {
                song_id = cid.to_string();
            }
        }
    }
    let st_res = api_request(
        Method::GET,
        &format!("/v1/catalog/{sf}/songs/{song_id}/station"),
        &[],
        None,
        false,
    )
    .await?;
    let st = st_res
        .pointer("/data/0")
        .ok_or_else(|| "此歌曲暫時無法建立電台".to_string())?;
    let st_id = st
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| "此歌曲暫時無法建立電台".to_string())?
        .to_string();
    let st_name = st
        .pointer("/attributes/name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let tracks = fetch_station_tracks(&st_id).await?;
    Ok((st_id, st_name, tracks))
}

/// Fetches the signed-in Apple Music user's profile avatar & name from
/// `/v1/me/social/profile` (with `/v1/me/account` fallback) and persists into `am_auth.json`.
pub async fn fetch_user_profile() -> Option<(String, String)> {
    if !is_authorized() {
        return None;
    }
    let mut found_name = String::new();
    let mut found_avatar = String::new();

    if let Ok(v) = api_request(Method::GET, "/v1/me/social/profile", &[], None, true).await {
        if let Some(attr) = v.pointer("/data/0/attributes") {
            if let Some(nm) = attr
                .get("name")
                .or_else(|| attr.get("handle"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                found_name = nm.to_string();
            }
            let av = format_artwork(attr.get("artwork"), 160);
            if !av.is_empty() {
                found_avatar = av;
            }
        }
    }

    if found_avatar.is_empty() {
        if let Ok(v) = api_request(Method::GET, "/v1/me/account", &[], None, true).await {
            if let Some(attr) = v.pointer("/data/0/attributes") {
                let av = format_artwork(attr.get("avatarArtwork"), 160);
                if !av.is_empty() {
                    found_avatar = av;
                }
            }
        }
    }

    if !found_name.is_empty() || !found_avatar.is_empty() {
        if let Ok(mut g) = AUTH_STATE.write() {
            let mut changed = false;
            if g.user_name.is_empty() && !found_name.is_empty() {
                g.user_name = found_name.clone();
                changed = true;
            }
            if !found_avatar.is_empty() && g.user_avatar != found_avatar {
                g.user_avatar = found_avatar.clone();
                changed = true;
            }
            if changed {
                save_auth_to_disk(&g);
            }
        }
        return Some((found_name, found_avatar));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_paging_covers_every_item_once() {
        assert_eq!(remaining_offsets(100, 250), [100, 200]);
        assert_eq!(remaining_offsets(100, 200), [100]);
        assert_eq!(remaining_offsets(25, 60), [25, 50]);
        assert!(remaining_offsets(5, 5).is_empty());
        assert!(remaining_offsets(0, 5).is_empty());
        assert_eq!(remaining_offsets(100, usize::MAX).len(), MAX_LIBRARY_ITEMS / 100 - 1);
    }

    #[test]
    fn normalize_user_token_variants() {
        assert_eq!(normalize_user_token("  abc1234567890123456  "), "abc1234567890123456");
        assert_eq!(
            normalize_user_token("Cookie: foo=1; media-user-token=tok%2Bval%3D%3D; bar=2"),
            "tok+val=="
        );
        assert_eq!(
            normalize_user_token("Music-User-Token: \"myToken1234567890\""),
            "myToken1234567890"
        );
    }

    #[test]
    fn parse_syllable_and_line_ttml() {
        let ttml = r#"<tt><body><div>
          <p begin="00:01.500" end="00:04.000" ttm:agent="v1">
            <span begin="1.5s" end="2.2s">Without a soul </span>
            <span ttm:role="x-bg"><span begin="2.5s" end="3.0s">(Wi</span><span begin="3.0s" end="3.9s">thout)</span></span>
          </p>
          <p begin="00:05.000" end="00:07.000" ttm:agent="v2">Second voice</p>
        </div></body></tt>"#;
        let lines = parse_ttml_lyrics(ttml);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].start, Some(1500));
        assert_eq!(lines[0].text, "Without a soul");
        assert_eq!(lines[0].bg_text, "(Without)");
        assert_eq!(lines[0].bg_words.as_ref().unwrap().len(), 2);
        assert!(!lines[0].is_alt_voice);
        assert_eq!(lines[1].text, "Second voice");
        assert!(lines[1].is_alt_voice);
    }
}
