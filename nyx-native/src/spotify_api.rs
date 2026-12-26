// 100% Native librespot Spotify Backend for Nyx Native.
// Zero public Spotify Web API (api.spotify.com/v1), zero Developer Dashboard, zero Client ID,
// zero 429 rate limits. Everything runs directly over Spotify's first-party SpClient + Extended
// Metadata Protobuf + Spirc native Connect protocol!

#![allow(dead_code)]

use crate::am_agent::AgentTrack;
use crate::spotify_player;
use crate::spotify_soloist;
use crate::state::{ArtistDetail, CollectionCard, CollectionDetail, ShelfData};
use futures_util::StreamExt;
use librespot_core::session::Session;
use librespot_core::SpotifyUri;
use librespot_metadata::album::Album;
use librespot_metadata::artist::Artist;
use librespot_metadata::image::Images;

use librespot_metadata::track::Track;
use librespot_metadata::Metadata;
use librespot_protocol::extended_metadata::{BatchedEntityRequest, EntityRequest, ExtensionQuery};
use librespot_protocol::extension_kind::ExtensionKind;
use librespot_protocol::metadata as proto_meta;
use librespot_protocol::playlist4_external::{
    self as proto_pl4, SelectedListContent as ProtoSelectedListContent,
};
use once_cell::sync::Lazy;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use protobuf::{EnumOrUnknown, Message, MessageField};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyAuth {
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
    pub queue: Vec<AgentTrack>,
}

static AUTH_STATE: Lazy<RwLock<SpotifyAuth>> = Lazy::new(|| RwLock::new(SpotifyAuth::default()));
static HTTP: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("Spotify/1.2.48.405 Win32_x86_64/0")
        .build()
        .unwrap_or_default()
});

fn profile_cache_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("com.bocchi.applemusic.custom");
    let _ = fs::create_dir_all(&dir);
    dir.join("spotify_profile.json")
}

pub fn init_load_auth() {
    if let Ok(raw) = fs::read_to_string(profile_cache_path()) {
        if let Ok(parsed) = serde_json::from_str::<SpotifyAuth>(&raw) {
            if let Ok(mut g) = AUTH_STATE.write() {
                *g = parsed;
            }
        }
    }
}

fn save_profile(auth: &SpotifyAuth) {
    if let Ok(mut g) = AUTH_STATE.write() {
        *g = auth.clone();
    }
    if let Ok(s) = serde_json::to_string_pretty(auth) {
        let _ = fs::write(profile_cache_path(), s);
    }
}

pub fn get_auth_snapshot() -> SpotifyAuth {
    AUTH_STATE
        .read()
        .map(|g| g.clone())
        .unwrap_or_default()
}

pub fn is_authorized() -> bool {
    spotify_player::is_connected() || spotify_player::has_cached_credentials()
}

pub fn logout() {
    spotify_player::disconnect_and_clear();
    if let Ok(mut g) = AUTH_STATE.write() {
        *g = SpotifyAuth::default();
    }
    let _ = fs::remove_file(profile_cache_path());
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

/// Wait briefly for librespot's session to finish connecting (e.g. during cold app startup).
async fn require_session() -> Result<Session, String> {
    if let Some(s) = spotify_player::get_session() {
        return Ok(s);
    }
    for _ in 0..45 {
        if let Some(s) = spotify_player::get_session() {
            return Ok(s);
        }
        if !matches!(
            spotify_player::get_status(),
            spotify_player::EmbeddedPlayerStatus::Connecting
                | spotify_player::EmbeddedPlayerStatus::Authorizing
        ) && !spotify_player::has_cached_credentials()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
    Err("尚未連線至 Spotify，請先點選「透過瀏覽器登入 Spotify」".to_string())
}

async fn spclient_json_get(session: &Session, path: &str) -> Result<Value, String> {
    let sp = session.spclient();
    let base = sp
        .base_url()
        .await
        .map_err(|e| format!("解析 Spotify 伺服器失敗：{e}"))?;
    let tok = session
        .login5()
        .auth_token()
        .await
        .map_err(|e| format!("取得 Spotify 驗證憑證失敗：{e}"))?;
    let ctok = sp.client_token().await.unwrap_or_default();

    let url = format!("{base}{path}");
    let mut req = HTTP
        .get(&url)
        .bearer_auth(&tok.access_token)
        .header("accept", "application/json");
    if !ctok.is_empty() {
        req = req.header("client-token", ctok);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Spotify 連線失敗：{e}"))?;
    let st = resp.status();
    let txt = resp.text().await.unwrap_or_default();
    if !st.is_success() {
        return Err(format!("Spotify 內部介面回應 {} ({})", st.as_u16(), path));
    }
    serde_json::from_str(&txt).map_err(|e| format!("解析 Spotify 回應失敗：{e}"))
}

async fn spclient_json_post(session: &Session, path: &str, body: Value) -> Result<Value, String> {
    let sp = session.spclient();
    let base = sp
        .base_url()
        .await
        .map_err(|e| format!("解析 Spotify 伺服器失敗：{e}"))?;
    let tok = session
        .login5()
        .auth_token()
        .await
        .map_err(|e| format!("取得 Spotify 驗證憑證失敗：{e}"))?;
    let ctok = sp.client_token().await.unwrap_or_default();

    let url = format!("{base}{path}");
    let mut req = HTTP
        .post(&url)
        .bearer_auth(&tok.access_token)
        .header("accept", "application/json")
        .json(&body);
    if !ctok.is_empty() {
        req = req.header("client-token", ctok);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Spotify 連線失敗：{e}"))?;
    let st = resp.status();
    let txt = resp.text().await.unwrap_or_default();
    if !st.is_success() {
        return Err(format!("Spotify 內部介面回應 {} ({})", st.as_u16(), path));
    }
    if txt.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(&txt).map_err(|e| format!("解析 Spotify 回應失敗：{e}"))
}

async fn spclient_proto_post<M: Message>(
    session: &Session,
    path: &str,
    msg: &M,
) -> Result<Vec<u8>, String> {
    let sp = session.spclient();
    let base = sp
        .base_url()
        .await
        .map_err(|e| format!("解析 Spotify 伺服器失敗：{e}"))?;
    let tok = session
        .login5()
        .auth_token()
        .await
        .map_err(|e| format!("取得 Spotify 驗證憑證失敗：{e}"))?;
    let ctok = sp.client_token().await.unwrap_or_default();
    let body = msg
        .write_to_bytes()
        .map_err(|e| format!("序列化歌單請求失敗：{e}"))?;

    let url = format!("{base}{path}");
    let mut req = HTTP
        .post(&url)
        .bearer_auth(&tok.access_token)
        .header("content-type", "application/x-protobuf")
        .header("accept", "application/x-protobuf")
        .body(body);
    if !ctok.is_empty() {
        req = req.header("client-token", ctok);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Spotify 連線失敗：{e}"))?;
    let st = resp.status();
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("讀取 Spotify 回應失敗：{e}"))?;
    if !st.is_success() {
        return Err(format!("Spotify 歌單服務回應 {} ({})", st.as_u16(), path));
    }
    Ok(bytes.to_vec())
}

fn build_add_items_changes(
    uris: &[String],
    base_revision: Option<Vec<u8>>,
    username: &str,
    now_ms: i64,
    add_first: bool,
) -> proto_pl4::ListChanges {
    let items: Vec<proto_pl4::Item> = uris
        .iter()
        .map(|u| proto_pl4::Item {
            uri: Some(u.clone()),
            attributes: MessageField::some(proto_pl4::ItemAttributes {
                timestamp: Some(now_ms),
                ..Default::default()
            }),
            ..Default::default()
        })
        .collect();
    let add = proto_pl4::Add {
        items,
        add_first: if add_first { Some(true) } else { None },
        add_last: if !add_first { Some(true) } else { None },
        ..Default::default()
    };
    let op = proto_pl4::Op {
        kind: Some(EnumOrUnknown::new(proto_pl4::op::Kind::ADD)),
        add: MessageField::some(add),
        ..Default::default()
    };
    build_list_changes(vec![op], base_revision, username, now_ms)
}

fn remove_uri_op(uri: &str) -> proto_pl4::Op {
    proto_pl4::Op {
        kind: Some(EnumOrUnknown::new(proto_pl4::op::Kind::REM)),
        rem: MessageField::some(proto_pl4::Rem {
            items: vec![proto_pl4::Item {
                uri: Some(uri.to_string()),
                ..Default::default()
            }],
            items_as_key: Some(true),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn rename_op(name: &str) -> proto_pl4::Op {
    proto_pl4::Op {
        kind: Some(EnumOrUnknown::new(
            proto_pl4::op::Kind::UPDATE_LIST_ATTRIBUTES,
        )),
        update_list_attributes: MessageField::some(proto_pl4::UpdateListAttributes {
            new_attributes: MessageField::some(proto_pl4::ListAttributesPartialState {
                values: MessageField::some(proto_pl4::ListAttributes {
                    name: Some(name.to_string()),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn build_list_changes(
    ops: Vec<proto_pl4::Op>,
    base_revision: Option<Vec<u8>>,
    username: &str,
    now_ms: i64,
) -> proto_pl4::ListChanges {
    let delta = proto_pl4::Delta {
        base_version: base_revision.clone(),
        ops,
        info: MessageField::some(proto_pl4::ChangeInfo {
            user: Some(username.to_string()),
            timestamp: Some(now_ms),
            ..Default::default()
        }),
        ..Default::default()
    };
    proto_pl4::ListChanges {
        base_revision,
        deltas: vec![delta],
        want_resulting_revisions: Some(true),
        ..Default::default()
    }
}

/// The body for a new playlist is a bare `OpList`. The server also accepts `ListChanges`
/// and `ListUpdateRequest`, but then creates a playlist without a name.
fn build_create_playlist(
    name: &str,
    first_track_uri: Option<&str>,
    now_ms: i64,
) -> proto_pl4::OpList {
    let mut ops = vec![rename_op(name)];
    if let Some(uri) = first_track_uri.map(str::trim).filter(|s| !s.is_empty()) {
        ops.push(proto_pl4::Op {
            kind: Some(EnumOrUnknown::new(proto_pl4::op::Kind::ADD)),
            add: MessageField::some(proto_pl4::Add {
                items: vec![proto_pl4::Item {
                    uri: Some(uri.to_string()),
                    attributes: MessageField::some(proto_pl4::ItemAttributes {
                        timestamp: Some(now_ms),
                        ..Default::default()
                    }),
                    ..Default::default()
                }],
                add_last: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        });
    }
    proto_pl4::OpList {
        ops,
        ..Default::default()
    }
}

fn country_code(session: &Session) -> String {
    let c = session.country();
    if c.len() == 2 {
        c
    } else {
        "TW".to_string()
    }
}

fn image_url_from_images(images: &Images, prefer_small: bool) -> String {
    let picked = if prefer_small {
        images.iter().min_by_key(|i| i.width)
    } else {
        images.iter().max_by_key(|i| i.width)
    };
    picked
        .and_then(|img| img.id.to_base16().ok())
        .map(|hex| format!("https://i.scdn.co/image/{hex}"))
        .unwrap_or_default()
}

/// Loads a playlist as Spotify sends it. librespot's own `Playlist` type rejects the
/// whole answer when it cannot read a revision, which current answers always trigger.
async fn fetch_playlist(session: &Session, playlist_id: &str) -> Option<ProtoSelectedListContent> {
    let Ok(SpotifyUri::Playlist { id, .. }) =
        SpotifyUri::from_uri(&format!("spotify:playlist:{playlist_id}"))
    else {
        return None;
    };
    let bytes = session.spclient().get_playlist(&id).await.ok()?;
    ProtoSelectedListContent::parse_from_bytes(&bytes).ok()
}

/// Uris of the entries of a list that start with `prefix`.
fn list_uris<'a>(
    list: &'a ProtoSelectedListContent,
    prefix: &'a str,
) -> impl Iterator<Item = String> + 'a {
    list.contents
        .items
        .iter()
        .map(|item| item.uri())
        .filter(move |uri| uri.starts_with(prefix))
        .map(str::to_string)
}

fn image_url_from_playlist(pl: &ProtoSelectedListContent) -> String {
    if let Some(ps) = pl.attributes.picture_size.last() {
        if !ps.url().is_empty() {
            return ps.url().to_string();
        }
    }
    if !pl.attributes.picture().is_empty() {
        let hex: String = pl
            .attributes
            .picture()
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect();
        return format!("https://i.scdn.co/image/{hex}");
    }
    String::new()
}

/// The name to show, or `None` for a playlist that should stay hidden.
fn playlist_name(pl: &ProtoSelectedListContent, username: &str) -> Option<String> {
    match pl.attributes.name() {
        // Earlier versions of Nyx created playlists without a name.
        "" if may_edit_playlist(pl, username) => Some("未命名的播放列表".to_string()),
        "" => None,
        name => Some(name.to_string()),
    }
}

/// Whether the user may rename a playlist and change its songs.
fn may_edit_playlist(pl: &ProtoSelectedListContent, username: &str) -> bool {
    // Spotify may leave the capabilities out, so the owner always counts.
    let owned = !username.is_empty() && pl.owner_username() == username;
    owned || (pl.capabilities.can_edit_items() && pl.capabilities.can_edit_metadata())
}

fn spotify_image_uri_to_url(raw: &str) -> String {
    if raw.starts_with("http://") || raw.starts_with("https://") {
        raw.to_string()
    } else if let Some(rest) = raw.strip_prefix("spotify:image:") {
        format!("https://i.scdn.co/image/{rest}")
    } else {
        String::new()
    }
}

fn uri_base62_id(uri: &str) -> String {
    uri.rsplit(':').next().unwrap_or("").to_string()
}

fn track_to_agent(tr: &Track) -> AgentTrack {
    let id = tr.id.to_id().unwrap_or_default();
    let artist = tr
        .artists
        .iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let art = image_url_from_images(&tr.album.covers, false);
    let art_sm = image_url_from_images(&tr.album.covers, true);
    AgentTrack {
        id: id.clone(),
        catalog_id: id,
        title: tr.name.clone(),
        artist,
        album: tr.album.name.clone(),
        artwork: art.clone(),
        artwork_small: if art_sm.is_empty() { art } else { art_sm },
        bg_color: String::new(),
        duration_ms: tr.duration.max(0) as u64,
        kind: "spotify-track".to_string(),
        audio_traits: vec!["320k".to_string()],
    }
}

fn album_to_card(al: &Album) -> CollectionCard {
    let id = al.id.to_id().unwrap_or_default();
    let subtitle = al
        .artists
        .iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let art = image_url_from_images(&al.covers, false);
    CollectionCard {
        id,
        col_type: "spotify-album".to_string(),
        name: al.name.clone(),
        subtitle,
        artwork: art,
        can_edit: false,
    }
}

fn artist_to_card(ar: &Artist) -> CollectionCard {
    let id = ar.id.to_id().unwrap_or_default();
    let art = if !ar.portrait_group.is_empty() {
        image_url_from_images(&ar.portrait_group, false)
    } else {
        image_url_from_images(&ar.portraits, false)
    };
    CollectionCard {
        id,
        col_type: "spotify-artist".to_string(),
        name: ar.name.clone(),
        subtitle: "Spotify 藝人".to_string(),
        artwork: art,
        can_edit: false,
    }
}

/// Batch-fetch up to N tracks in 1-2 protobuf HTTP calls via SpClient Extended Metadata.
async fn batch_fetch_tracks(session: &Session, track_uris: &[String]) -> Vec<Track> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let unique: Vec<String> = track_uris
        .iter()
        .filter(|u| u.starts_with("spotify:track:") && seen.insert((*u).clone()))
        .cloned()
        .collect();

    for chunk in unique.chunks(40) {
        let req = BatchedEntityRequest {
            entity_request: chunk
                .iter()
                .map(|uri| EntityRequest {
                    entity_uri: uri.clone(),
                    query: vec![ExtensionQuery {
                        extension_kind: EnumOrUnknown::new(ExtensionKind::TRACK_V4),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        if let Ok(resp) = session.spclient().get_extended_metadata(req).await {
            for arr in resp.extended_metadata {
                for data in arr.extension_data {
                    if let Some(any) = data.extension_data.as_ref() {
                        if let Ok(msg) = proto_meta::Track::parse_from_bytes(&any.value) {
                            if let Ok(tr) = Track::try_from(&msg) {
                                if !tr.name.is_empty() {
                                    out.push(tr);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

async fn batch_fetch_albums(session: &Session, album_uris: &[String]) -> Vec<Album> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let unique: Vec<String> = album_uris
        .iter()
        .filter(|u| u.starts_with("spotify:album:") && seen.insert((*u).clone()))
        .cloned()
        .collect();

    for chunk in unique.chunks(40) {
        let req = BatchedEntityRequest {
            entity_request: chunk
                .iter()
                .map(|uri| EntityRequest {
                    entity_uri: uri.clone(),
                    query: vec![ExtensionQuery {
                        extension_kind: EnumOrUnknown::new(ExtensionKind::ALBUM_V4),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        if let Ok(resp) = session.spclient().get_extended_metadata(req).await {
            for arr in resp.extended_metadata {
                for data in arr.extension_data {
                    if let Some(any) = data.extension_data.as_ref() {
                        if let Ok(msg) = proto_meta::Album::parse_from_bytes(&any.value) {
                            if let Ok(al) = Album::try_from(&msg) {
                                if !al.name.is_empty() {
                                    out.push(al);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

async fn batch_fetch_artists(session: &Session, artist_uris: &[String]) -> Vec<Artist> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let unique: Vec<String> = artist_uris
        .iter()
        .filter(|u| u.starts_with("spotify:artist:") && seen.insert((*u).clone()))
        .cloned()
        .collect();

    for chunk in unique.chunks(30) {
        let req = BatchedEntityRequest {
            entity_request: chunk
                .iter()
                .map(|uri| EntityRequest {
                    entity_uri: uri.clone(),
                    query: vec![ExtensionQuery {
                        extension_kind: EnumOrUnknown::new(ExtensionKind::ARTIST_V4),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        if let Ok(resp) = session.spclient().get_extended_metadata(req).await {
            for arr in resp.extended_metadata {
                for data in arr.extension_data {
                    if let Some(any) = data.extension_data.as_ref() {
                        if let Ok(msg) = proto_meta::Artist::parse_from_bytes(&any.value) {
                            if let Ok(ar) = Artist::try_from(&msg) {
                                if !ar.name.is_empty() {
                                    out.push(ar);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

/// Refresh user display name & avatar directly from SpClient user-profile-view.
pub async fn refresh_profile_from_session() -> Result<SpotifyAuth, String> {
    let session = require_session().await?;
    let user = session.username();
    let bytes = session
        .spclient()
        .get_user_profile(&user, Some(10), Some(10))
        .await
        .map_err(|e| format!("讀取 Spotify 個人資料失敗：{e}"))?;
    let v: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    let auth = SpotifyAuth {
        user_id: user.clone(),
        user_name: v
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(&user)
            .to_string(),
        user_avatar: v
            .get("image_url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        product: "premium".to_string(),
    };
    save_profile(&auth);
    Ok(auth)
}

fn parse_homeview_card(item: &Value) -> Option<CollectionCard> {
    let uri = item
        .pointer("/target/uri")
        .or_else(|| item.pointer("/events/click/data/uri"))
        .or_else(|| item.pointer("/metadata/uri"))
        .and_then(Value::as_str)?;
    let col_type = if uri.starts_with("spotify:album:") {
        "spotify-album"
    } else if uri.starts_with("spotify:playlist:") {
        "spotify-playlist"
    } else if uri.starts_with("spotify:artist:") {
        "spotify-artist"
    } else {
        return None;
    };
    let id = uri_base62_id(uri);
    let name = item
        .pointer("/text/title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if id.is_empty() || name.is_empty() {
        return None;
    }
    let subtitle = item
        .pointer("/text/subtitle")
        .or_else(|| item.pointer("/metadata/label"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let raw_img = item
        .pointer("/images/main/uri")
        .and_then(Value::as_str)
        .unwrap_or("");
    let artwork = spotify_image_uri_to_url(raw_img);
    Some(CollectionCard {
        id,
        col_type: col_type.to_string(),
        name,
        subtitle,
        artwork,
        can_edit: false,
    })
}

async fn fetch_recently_played_raw(session: &Session) -> (Vec<String>, Vec<String>, Vec<String>) {
    let user = session.username();
    let path = format!("/recently-played/v3/user/{user}/recently-played?limit=30&filter=default&format=json");
    let mut track_uris = Vec::new();
    let mut album_uris = Vec::new();
    let mut playlist_uris = Vec::new();

    if let Ok(v) = spclient_json_get(session, &path).await {
        if let Some(arr) = v.get("playContexts").and_then(Value::as_array) {
            for item in arr {
                if let Some(t) = item.get("lastPlayedTrackUri").and_then(Value::as_str) {
                    if t.starts_with("spotify:track:") {
                        track_uris.push(t.to_string());
                    }
                }
                if let Some(u) = item.get("uri").and_then(Value::as_str) {
                    if u.starts_with("spotify:album:") {
                        album_uris.push(u.to_string());
                    } else if u.starts_with("spotify:playlist:") {
                        playlist_uris.push(u.to_string());
                    }
                }
            }
        }
    }
    (track_uris, album_uris, playlist_uris)
}

pub async fn fetch_home() -> Result<
    (
        Vec<ShelfData>,
        Vec<CollectionCard>,
        Vec<CollectionCard>,
        Vec<AgentTrack>,
    ),
    String,
> {
    let session = require_session().await?;
    let cc = country_code(&session);
    let home_path = format!(
        "/homeview/v1/home?country={cc}&catalogue=premium&locale=zh_TW&platform=desktop"
    );

    let (home_res, recent_raw) = tokio::join!(
        spclient_json_get(&session, &home_path),
        fetch_recently_played_raw(&session)
    );

    let mut shelves: Vec<ShelfData> = Vec::new();
    let mut top_albums: Vec<CollectionCard> = Vec::new();
    let mut top_playlists: Vec<CollectionCard> = Vec::new();
    let mut seen_albums = HashSet::new();
    let mut seen_playlists = HashSet::new();

    if let Ok(hv) = home_res {
        if let Some(body) = hv.get("body").and_then(Value::as_array) {
            let mut cur_title = String::new();
            let mut cur_items: Vec<CollectionCard> = Vec::new();

            for entry in body {
                let comp = entry
                    .pointer("/component/id")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if comp.contains("sectionHeader") || comp.contains("header") {
                    if !cur_items.is_empty() && shelves.len() < 10 {
                        shelves.push(ShelfData {
                            title: if cur_title.is_empty() {
                                "為你推薦".to_string()
                            } else {
                                cur_title.clone()
                            },
                            items: std::mem::take(&mut cur_items),
                        });
                    }
                    cur_title = entry
                        .pointer("/text/title")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                } else if let Some(card) = parse_homeview_card(entry) {
                    if card.col_type == "spotify-album"
                        && seen_albums.insert(card.id.clone())
                        && top_albums.len() < 18
                    {
                        top_albums.push(card.clone());
                    } else if card.col_type == "spotify-playlist"
                        && seen_playlists.insert(card.id.clone())
                        && top_playlists.len() < 18
                    {
                        top_playlists.push(card.clone());
                    }
                    if cur_items.len() < 14 {
                        cur_items.push(card);
                    }
                }
            }
            if !cur_items.is_empty() && shelves.len() < 10 {
                shelves.push(ShelfData {
                    title: if cur_title.is_empty() {
                        "為你推薦".to_string()
                    } else {
                        cur_title
                    },
                    items: cur_items,
                });
            }
        }
    }

    // Resolve recently played tracks for top_songs section on Explore & Home
    let (recent_track_uris, _, _) = recent_raw;
    let resolved_recent = batch_fetch_tracks(&session, &recent_track_uris).await;
    let mut top_songs: Vec<AgentTrack> = resolved_recent.iter().map(track_to_agent).collect();

    // If user hasn't played anything yet, seed top_songs from the first playlist/album in homeview
    if top_songs.is_empty() {
        if let Some(first_pl) = top_playlists.first() {
            if let Some(pl) = fetch_playlist(&session, &first_pl.id).await {
                let uris: Vec<String> = list_uris(&pl, "spotify:track:").take(15).collect();
                top_songs = batch_fetch_tracks(&session, &uris)
                    .await
                    .iter()
                    .map(track_to_agent)
                    .collect();
            }
        }
    }

    Ok((shelves, top_albums, top_playlists, top_songs))
}

pub async fn fetch_library() -> Result<
    (
        Vec<CollectionCard>,
        Vec<CollectionCard>,
        Vec<AgentTrack>,
        Vec<AgentTrack>,
    ),
    String,
> {
    let session = require_session().await?;
    let user = session.username();

    // Page through the rootlist and the collection instead of truncating at
    // 80 playlists / 60 collection items. Caps guard against runaway loops;
    // a failed later page keeps what was already fetched (logged, not silent).
    const MAX_LIBRARY_ITEMS: usize = 10_000;
    let mut playlist_ids: Vec<String> = Vec::new();
    let mut seen_pl = HashSet::new();
    {
        let mut offset: usize = 0;
        loop {
            match session.spclient().get_rootlist(offset, Some(80)).await {
                Ok(bytes) => {
                    let mut page_items = 0usize;
                    match ProtoSelectedListContent::parse_from_bytes(&bytes) {
                        Ok(list) => {
                            page_items = list.contents.items.len();
                            for uri in list_uris(&list, "spotify:playlist:") {
                                let id = uri_base62_id(&uri);
                                if seen_pl.insert(id.clone()) {
                                    playlist_ids.push(id);
                                }
                            }
                        }
                        Err(e) => eprintln!("[spotify] unreadable rootlist: {e}"),
                    }
                    if page_items < 80 || playlist_ids.len() >= MAX_LIBRARY_ITEMS {
                        break;
                    }
                    offset += 80;
                }
                Err(e) => {
                    eprintln!("[spotify] rootlist page at offset {offset} failed: {e}");
                    break;
                }
            }
        }
    }

    let mut liked_track_uris: Vec<String> = Vec::new();
    let mut saved_album_uris: Vec<String> = Vec::new();
    {
        let mut offset: u64 = 0;
        let mut prev_first_uri = String::new();
        loop {
            let page = spclient_json_post(
                &session,
                "/collection/v2/paging",
                json!({ "username": user, "set": "collection", "limit": 60, "offset": offset }),
            )
            .await;
            match page {
                Ok(cv) => {
                    let items = cv
                        .get("items")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    // If the endpoint ignores offset it would return the same
                    // first page forever; detect that and stop.
                    let first_uri = items
                        .first()
                        .and_then(|it| it.get("uri"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    if offset > 0 && !first_uri.is_empty() && first_uri == prev_first_uri {
                        break;
                    }
                    prev_first_uri = first_uri;
                    for it in &items {
                        if let Some(u) = it.get("uri").and_then(Value::as_str) {
                            if u.starts_with("spotify:track:") {
                                liked_track_uris.push(u.to_string());
                            } else if u.starts_with("spotify:album:") {
                                saved_album_uris.push(u.to_string());
                            }
                        }
                    }
                    if items.len() < 60
                        || liked_track_uris.len() + saved_album_uris.len() >= MAX_LIBRARY_ITEMS
                    {
                        break;
                    }
                    offset += items.len() as u64;
                }
                Err(e) => {
                    eprintln!("[spotify] collection page at offset {offset} failed: {e}");
                    break;
                }
            }
        }
    }

    let (recent_raw, profile_res) = tokio::join!(
        fetch_recently_played_raw(&session),
        session.spclient().get_user_profile(&user, Some(20), Some(10)),
    );

    // 1. Playlists from rootlist + public profile playlists
    let mut playlists: Vec<CollectionCard> = Vec::new();
    let mut profile_art: HashMap<String, String> = HashMap::new();
    if let Ok(pbytes) = profile_res {
        if let Ok(pv) = serde_json::from_slice::<Value>(&pbytes) {
            if let Some(arr) = pv.get("public_playlists").and_then(Value::as_array) {
                for p in arr {
                    let uri = p.get("uri").and_then(Value::as_str).unwrap_or("");
                    let id = uri_base62_id(uri);
                    let name = p.get("name").and_then(Value::as_str).unwrap_or("");
                    let art = spotify_image_uri_to_url(
                        p.get("image_url").and_then(Value::as_str).unwrap_or(""),
                    );
                    profile_art.insert(id.clone(), art.clone());
                    if !id.is_empty() && !name.is_empty() && seen_pl.insert(id.clone()) {
                        playlists.push(CollectionCard {
                            id,
                            col_type: "spotify-playlist".to_string(),
                            name: name.to_string(),
                            subtitle: "Spotify 播放列表".to_string(),
                            artwork: art,
                            can_edit: false,
                        });
                    }
                }
            }
        }
    }

    let fetched_playlists: Vec<(CollectionCard, Option<String>)> = futures_util::stream::iter(
        playlist_ids.into_iter().map(|pid| {
            let sess = session.clone();
            async move {
                let pl = fetch_playlist(&sess, &pid).await?;
                let name = playlist_name(&pl, &sess.username())?;
                let first_track = list_uris(&pl, "spotify:track:").next();
                let card = CollectionCard {
                    id: pid,
                    col_type: "spotify-playlist".to_string(),
                    name,
                    subtitle: format!("{} 首歌曲", pl.length().max(0)),
                    artwork: image_url_from_playlist(&pl),
                    can_edit: may_edit_playlist(&pl, &sess.username()),
                };
                Some((card, first_track))
            }
        }),
    )
    // In order, so the sidebar matches Spotify.
    .buffered(6)
    .filter_map(|x| async move { x })
    .collect()
    .await;
    // Playlists without a cover of their own show their first song's.
    let mut without_art: Vec<(usize, String)> = Vec::new();
    for (mut card, first_track) in fetched_playlists {
        if card.artwork.is_empty() {
            card.artwork = profile_art.remove(&card.id).unwrap_or_default();
        }
        if let (true, Some(uri)) = (card.artwork.is_empty(), first_track) {
            without_art.push((playlists.len(), uri));
        }
        playlists.push(card);
    }
    if !without_art.is_empty() {
        let uris: Vec<String> = without_art.iter().map(|(_, uri)| uri.clone()).collect();
        let art: HashMap<String, String> = batch_fetch_tracks(&session, &uris)
            .await
            .iter()
            .map(track_to_agent)
            .map(|t| (t.id, t.artwork))
            .collect();
        for (i, uri) in without_art {
            if let Some(url) = art.get(&uri_base62_id(&uri)) {
                playlists[i].artwork = url.clone();
            }
        }
    }

    // 2. Liked songs + saved albums (context-resolve fallback if paging was empty)
    if liked_track_uris.is_empty() {
        let col_uri = format!("spotify:user:{user}:collection");
        if let Ok(ctx) = session.spclient().get_context(&col_uri).await {
            for p in &ctx.pages {
                for t in &p.tracks {
                    if let Some(u) = t.uri.as_deref() {
                        if u.starts_with("spotify:track:")
                            && !liked_track_uris.iter().any(|x| x == u)
                        {
                            liked_track_uris.push(u.to_string());
                            if liked_track_uris.len() >= 10_000 {
                                break;
                            }
                        }
                    }
                }
                if liked_track_uris.len() >= 10_000 {
                    break;
                }
            }
        }
    }

    let (recent_track_uris, recent_album_uris, _) = recent_raw;
    for au in recent_album_uris {
        if !saved_album_uris.contains(&au) {
            saved_album_uris.push(au);
        }
    }

    let (liked_tracks, recent_tracks, resolved_albums) = tokio::join!(
        batch_fetch_tracks(&session, &liked_track_uris),
        batch_fetch_tracks(&session, &recent_track_uris),
        batch_fetch_albums(&session, &saved_album_uris),
    );

    let songs: Vec<AgentTrack> = liked_tracks.iter().map(track_to_agent).collect();
    let recent: Vec<AgentTrack> = recent_tracks.iter().map(track_to_agent).collect();
    let albums: Vec<CollectionCard> = resolved_albums.iter().map(album_to_card).collect();

    Ok((playlists, albums, songs, recent))
}

pub async fn search(
    term: &str,
) -> Result<
    (
        Vec<AgentTrack>,
        Vec<CollectionCard>,
        Vec<CollectionCard>,
        Vec<CollectionCard>,
    ),
    String,
> {
    let session = require_session().await?;
    let trimmed = term.trim();
    if trimmed.is_empty() {
        return Ok((Vec::new(), Vec::new(), Vec::new(), Vec::new()));
    }
    let query_slug = trimmed
        .split_whitespace()
        .map(|part| utf8_percent_encode(part, NON_ALPHANUMERIC).to_string())
        .collect::<Vec<_>>()
        .join("+");
    let ctx = session
        .spclient()
        .get_context(&format!("spotify:search:{query_slug}"))
        .await
        .map_err(|e| e.to_string())?;

    let track_uris: Vec<String> = ctx
        .pages
        .iter()
        .flat_map(|p| p.tracks.iter())
        .filter_map(|t| t.uri.as_ref())
        .filter(|u| u.starts_with("spotify:track:"))
        .take(35)
        .cloned()
        .collect();

    let resolved_tracks = batch_fetch_tracks(&session, &track_uris).await;
    let songs: Vec<AgentTrack> = resolved_tracks.iter().map(track_to_agent).collect();

    let mut album_uris = Vec::new();
    let mut artist_uris = Vec::new();
    let mut seen_al = HashSet::new();
    let mut seen_ar = HashSet::new();
    for tr in &resolved_tracks {
        if let Ok(au) = tr.album.id.to_uri() {
            if seen_al.insert(au.clone()) && album_uris.len() < 12 {
                album_uris.push(au);
            }
        }
        for ar in tr.artists.iter() {
            if let Ok(aru) = ar.id.to_uri() {
                if seen_ar.insert(aru.clone()) && artist_uris.len() < 10 {
                    artist_uris.push(aru);
                }
            }
        }
    }

    let (resolved_albums, resolved_artists) = tokio::join!(
        batch_fetch_albums(&session, &album_uris),
        batch_fetch_artists(&session, &artist_uris),
    );
    let albums: Vec<CollectionCard> = resolved_albums.iter().map(album_to_card).collect();
    let artists: Vec<CollectionCard> = resolved_artists.iter().map(artist_to_card).collect();

    Ok((songs, artists, albums, Vec::new()))
}

pub async fn fetch_collection_detail(
    col_type: &str,
    id: &str,
) -> Result<CollectionDetail, String> {
    let session = require_session().await?;
    if col_type.contains("album") {
        let uri = SpotifyUri::from_uri(&format!("spotify:album:{id}"))
            .map_err(|e| format!("無效的 Spotify 專輯 ID：{e}"))?;
        let al = Album::get(&session, &uri)
            .await
            .map_err(|e| format!("讀取 Spotify 專輯失敗：{e}"))?;
        let track_uris: Vec<String> = al
            .tracks()
            .filter_map(|u| u.to_uri().ok())
            .collect();
        let resolved = batch_fetch_tracks(&session, &track_uris).await;
        let art = image_url_from_images(&al.covers, false);
        let subtitle = al
            .artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let tracks: Vec<AgentTrack> = resolved
            .iter()
            .map(|tr| {
                let mut a = track_to_agent(tr);
                if a.artwork.is_empty() {
                    a.artwork = art.clone();
                    a.artwork_small = art.clone();
                }
                if a.album.is_empty() {
                    a.album = al.name.clone();
                }
                a
            })
            .collect();
        Ok(CollectionDetail {
            id: id.to_string(),
            col_type: "spotify-album".to_string(),
            name: al.name,
            subtitle,
            artwork: art,
            tracks: Arc::new(tracks),
        })
    } else {
        let uri_str = format!("spotify:playlist:{id}");
        if let Some(pl) = fetch_playlist(&session, id).await {
            let track_uris: Vec<String> = list_uris(&pl, "spotify:track:").take(10_000).collect();
            let resolved = batch_fetch_tracks(&session, &track_uris).await;
            // Generated mixes come without songs and need the fallback below,
            // but the user's own playlist may simply be empty.
            let own_empty =
                pl.length() == 0 && may_edit_playlist(&pl, &session.username());
            if !resolved.is_empty() || own_empty {
                let tracks: Vec<AgentTrack> = resolved.iter().map(track_to_agent).collect();
                let art = image_url_from_playlist(&pl);
                let fallback_art = tracks
                    .first()
                    .map(|t| t.artwork.clone())
                    .unwrap_or_default();
                return Ok(CollectionDetail {
                    id: id.to_string(),
                    col_type: "spotify-playlist".to_string(),
                    name: playlist_name(&pl, &session.username()).unwrap_or_default(),
                    subtitle: format!("{} 首歌曲", tracks.len()),
                    artwork: if art.is_empty() { fallback_art } else { art },
                    tracks: Arc::new(tracks),
                });
            }
        }
        // Fallback for algorithmic Radio / Daily Mix / Personalized playlists via SpClient context-resolve
        let ctx = session
            .spclient()
            .get_context(&uri_str)
            .await
            .map_err(|e| format!("讀取 Spotify 歌單失敗：{e}"))?;
        let track_uris: Vec<String> = ctx
            .pages
            .iter()
            .flat_map(|p| p.tracks.iter())
            .filter_map(|t| t.uri.as_ref())
            .filter(|u| u.starts_with("spotify:track:"))
            .take(10_000)
            .cloned()
            .collect();
        let resolved = batch_fetch_tracks(&session, &track_uris).await;
        let tracks: Vec<AgentTrack> = resolved.iter().map(track_to_agent).collect();
        let ctx_name = ctx
            .metadata
            .get("context_description")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Spotify 合輯".to_string());
        let ctx_art = ctx
            .metadata
            .get("image_url")
            .map(|s| spotify_image_uri_to_url(s))
            .filter(|s| !s.is_empty())
            .or_else(|| tracks.first().map(|t| t.artwork.clone()))
            .unwrap_or_default();
        Ok(CollectionDetail {
            id: id.to_string(),
            col_type: "spotify-playlist".to_string(),
            name: ctx_name,
            subtitle: format!("{} 首歌曲", tracks.len()),
            artwork: ctx_art,
            tracks: Arc::new(tracks),
        })
    }
}

pub async fn fetch_artist_detail(
    artist_name: &str,
    artist_id: Option<&str>,
) -> Result<ArtistDetail, String> {
    let session = require_session().await?;
    let aid = if let Some(id) = artist_id.filter(|s| !s.is_empty()) {
        id.to_string()
    } else {
        let (_, artists, _, _) = search(artist_name).await?;
        artists
            .first()
            .map(|a| a.id.clone())
            .ok_or_else(|| format!("在 Spotify 找不到藝人「{artist_name}」"))?
    };

    let uri = SpotifyUri::from_uri(&format!("spotify:artist:{aid}"))
        .map_err(|e| format!("無效的 Spotify 藝人 ID：{e}"))?;
    let ar = Artist::get(&session, &uri)
        .await
        .map_err(|e| format!("讀取 Spotify 藝人資料失敗：{e}"))?;

    let cc = country_code(&session);
    let top_track_uris: Vec<String> = ar
        .top_tracks
        .iter()
        .find(|t| t.country.eq_ignore_ascii_case(&cc))
        .or_else(|| ar.top_tracks.first())
        .map(|t| {
            t.tracks
                .iter()
                .take(15)
                .filter_map(|u| u.to_uri().ok())
                .collect()
        })
        .unwrap_or_default();

    let album_uris: Vec<String> = ar
        .albums
        .current_releases()
        .take(14)
        .filter_map(|u| u.to_uri().ok())
        .collect();
    let single_uris: Vec<String> = ar
        .singles
        .current_releases()
        .take(12)
        .filter_map(|u| u.to_uri().ok())
        .collect();

    let (top_tracks_res, albums_res, singles_res) = tokio::join!(
        batch_fetch_tracks(&session, &top_track_uris),
        batch_fetch_albums(&session, &album_uris),
        batch_fetch_albums(&session, &single_uris),
    );

    let artwork = if !ar.portrait_group.is_empty() {
        image_url_from_images(&ar.portrait_group, false)
    } else {
        image_url_from_images(&ar.portraits, false)
    };
    let bio = ar
        .biographies
        .first()
        .map(|b| b.text.clone())
        .unwrap_or_default();

    Ok(ArtistDetail {
        id: aid,
        name: if ar.name.is_empty() {
            artist_name.to_string()
        } else {
            ar.name
        },
        artwork,
        genres: vec!["Spotify".to_string()],
        bio,
        station_id: String::new(),
        top_songs: top_tracks_res.iter().map(track_to_agent).collect(),
        albums: albums_res.iter().map(album_to_card).collect(),
        singles: singles_res.iter().map(album_to_card).collect(),
    })
}

/// Read live playback state: prefers official Soloist WS state, then local librespot,
/// falling back to SpClient connect-state/v1/cluster if another device was last active.
pub async fn get_playback_state() -> Result<SpotifyPlaybackState, String> {
    if spotify_soloist::is_ready() {
        let sol = spotify_soloist::get_live_playback();
        if sol.active && sol.now_playing.is_some() {
            return Ok(sol);
        }
    }
    let live = spotify_player::get_live_playback();
    if live.active && live.now_playing.is_some() {
        return Ok(live);
    }
    let session = require_session().await?;
    let v = spclient_json_get(&session, "/connect-state/v1/cluster").await?;
    let ps = match v.get("player_state") {
        Some(p) => p,
        None => return Ok(live),
    };
    let track = ps.get("track");
    let uri = track
        .and_then(|t| t.get("uri"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let now_playing = if uri.starts_with("spotify:track:") {
        let id = uri_base62_id(uri);
        let meta = track.and_then(|t| t.get("metadata"));
        let title = meta
            .and_then(|m| m.get("title"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let artist = meta
            .and_then(|m| m.get("artist_name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let album = meta
            .and_then(|m| m.get("album_title"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let art = spotify_image_uri_to_url(
            meta.and_then(|m| m.get("image_large_url").or_else(|| m.get("image_url")))
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
        let art_sm = spotify_image_uri_to_url(
            meta.and_then(|m| m.get("image_small_url"))
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
        let dur_ms = ps
            .get("duration")
            .and_then(|d| d.as_u64().or_else(|| d.as_str().and_then(|s| s.parse().ok())))
            .unwrap_or(0);
        if !title.is_empty() {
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
                audio_traits: vec!["320k".to_string()],
            })
        } else {
            None
        }
    } else {
        None
    };

    let is_paused = ps.get("is_paused").and_then(Value::as_bool).unwrap_or(true);
    let is_playing = ps.get("is_playing").and_then(Value::as_bool).unwrap_or(false) && !is_paused;
    let raw_pos_ms = ps
        .get("position_as_of_timestamp")
        .and_then(|p| p.as_u64().or_else(|| p.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(0) as f64;
    let ts_ms = ps
        .get("timestamp")
        .and_then(|t| t.as_u64().or_else(|| t.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(0) as f64;
    let speed = ps
        .get("playback_speed")
        .and_then(Value::as_f64)
        .unwrap_or(if is_playing { 1.0 } else { 0.0 });
    let dur_ms = ps
        .get("duration")
        .and_then(|d| d.as_u64().or_else(|| d.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(0);
    let mut pos_ms = raw_pos_ms;
    if is_playing && ts_ms > 1_000_000_000_000.0 && speed > 0.0 {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(ts_ms);
        let delta = now_ms - ts_ms;
        if (-5_000.0..=3_600_000.0).contains(&delta) {
            pos_ms = (raw_pos_ms + delta * speed).max(0.0);
        }
    }
    if dur_ms > 0 {
        pos_ms = pos_ms.min(dur_ms as f64);
    }
    let opts = ps.get("options");
    let shuffle = opts
        .and_then(|o| o.get("shuffling_context"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let rep_tr = opts
        .and_then(|o| o.get("repeating_track"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let rep_ctx = opts
        .and_then(|o| o.get("repeating_context"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let (playing, position_sec, duration_sec) = connect_clock(
        now_playing.is_some(),
        is_playing,
        pos_ms / 1000.0,
        dur_ms as f64 / 1000.0,
    );
    Ok(SpotifyPlaybackState {
        active: now_playing.is_some(),
        playing,
        position_sec,
        duration_sec,
        volume: live.volume.max(0.05),
        shuffle,
        repeat_mode: if rep_tr {
            1
        } else if rep_ctx {
            2
        } else {
            0
        },
        now_playing,
        device: Some(spotify_player::self_device()),
        queue: Vec::new(),
    })
}

/// Spotify Connect can keep the clock of the last device after its song is gone.
fn connect_clock(has_song: bool, playing: bool, position: f64, duration: f64) -> (bool, f64, f64) {
    if has_song {
        (playing, position, duration)
    } else {
        (false, 0.0, 0.0)
    }
}

pub async fn get_devices() -> Result<Vec<SpotifyDevice>, String> {
    let mut devs = Vec::new();
    let self_id = spotify_player::device_id();
    let soloist_on = spotify_soloist::is_running();
    if soloist_on {
        devs.push(spotify_soloist::self_device());
    } else if spotify_player::is_connected() {
        devs.push(spotify_player::self_device());
    }
    if let Ok(session) = require_session().await {
        if let Ok(v) = spclient_json_get(&session, "/connect-state/v1/cluster").await {
            let active_id = v
                .get("active_device_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            if let Some(map) = v.get("devices").and_then(Value::as_object) {
                for (id, d) in map {
                    let name = d
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("Spotify 裝置")
                        .to_string();
                    // Soloist ("Nyx Soloist") and librespot ("Nyx (PC)") are
                    // distinct devices. Never merge the librespot cluster
                    // entry into the Soloist entry (that rewrote Soloist's id
                    // and broke transfer back to it); keep "soloist-local" so
                    // transfer_playback routes to the Soloist engine.
                    if soloist_on && name == spotify_soloist::SOLOIST_DEVICE_NAME {
                        if let Some(first) = devs.first_mut() {
                            first.is_active = active_id.is_empty() || active_id == id;
                        }
                        continue;
                    }
                    if id == &self_id {
                        if !soloist_on {
                            if let Some(first) = devs.first_mut() {
                                first.is_active = active_id.is_empty() || active_id == id;
                            }
                        }
                        continue;
                    }
                    let dtype = d
                        .get("device_type")
                        .and_then(Value::as_str)
                        .unwrap_or("Device")
                        .to_string();
                    let vol = d
                        .get("volume")
                        .and_then(Value::as_u64)
                        .map(|raw| ((raw as f64 / 65535.0) * 100.0).round() as u32)
                        .unwrap_or(80);
                    devs.push(SpotifyDevice {
                        id: id.clone(),
                        name,
                        device_type: dtype,
                        is_active: active_id == id,
                        volume_percent: vol,
                    });
                }
            }
        }
    }
    Ok(devs)
}

pub async fn transfer_playback(device_id: &str, _play: bool) -> Result<(), String> {
    if device_id == "soloist-local" {
        return spotify_soloist::control("play", None);
    }
    let self_id = spotify_player::device_id();
    if device_id == self_id {
        return spotify_player::control_local("play", None);
    }
    let session = require_session().await?;
    session
        .spclient()
        .transfer(&self_id, device_id, None)
        .await
        .map_err(|e| format!("切換 Spotify 裝置失敗：{e}"))?;
    Ok(())
}

pub async fn play_tracks(
    tracks: &[AgentTrack],
    start_idx: usize,
    shuffle: bool,
    _preferred_device: Option<&str>,
) -> Result<(), String> {
    // Map start_idx through the empty-id filter so filtering cannot shift
    // playback to the wrong song; no 100-track truncation (Soloist queues in
    // windows, librespot loads the full list). Cap only as a runaway guard,
    // keeping a window around the start track if it is ever hit.
    const MAX_PLAY_TRACKS: usize = 10_000;
    let mut uris: Vec<String> = Vec::new();
    let mut mapped_start: Option<usize> = None;
    for (i, t) in tracks.iter().enumerate() {
        if t.id.is_empty() {
            continue;
        }
        if mapped_start.is_none() && i >= start_idx {
            mapped_start = Some(uris.len());
        }
        uris.push(format!("spotify:track:{}", t.id));
    }
    let mut start_idx = mapped_start.unwrap_or_else(|| uris.len().saturating_sub(1));
    if uris.len() > MAX_PLAY_TRACKS {
        let lo = start_idx.saturating_sub(100).min(uris.len() - MAX_PLAY_TRACKS);
        uris = uris[lo..lo + MAX_PLAY_TRACKS].to_vec();
        start_idx -= lo;
    }
    if spotify_soloist::is_ready() {
        let kept: Vec<_> = tracks.iter().filter(|t| !t.id.is_empty()).cloned().collect();
        let kept = if kept.len() > MAX_PLAY_TRACKS {
            let lo = start_idx.saturating_sub(100).min(kept.len() - MAX_PLAY_TRACKS);
            kept[lo..lo + MAX_PLAY_TRACKS].to_vec()
        } else { kept };
        let idx = start_idx.min(kept.len().saturating_sub(1));
        return spotify_soloist::play_tracks(&kept, idx, shuffle);
    }
    spotify_player::play_tracks_direct(uris, start_idx, shuffle)
}

pub async fn play_collection(
    col_type: &str,
    id: &str,
    _preferred_device: Option<&str>,
) -> Result<(), String> {
    let uri = if col_type.contains("album") {
        format!("spotify:album:{id}")
    } else if col_type.contains("artist") {
        format!("spotify:artist:{id}")
    } else {
        format!("spotify:playlist:{id}")
    };
    // Spotify's own logic: load the context on the device; the queue
    // (context tracks + manual queue) then lives in Spotify and syncs
    // to the phone. Own-queue play_tracks is only for track clicks.
    if spotify_soloist::is_ready() {
        return spotify_soloist::play_context(&uri, false);
    }
    spotify_player::play_context_direct(uri, 0, false)
}

pub async fn control(action: &str, value: Option<f64>) -> Result<(), String> {
    if spotify_soloist::is_ready() {
        return spotify_soloist::control(action, value);
    }
    spotify_player::control_local(action, value)
}

/// Queues a song. Returns whether it went in right after the current one.
pub async fn queue_track(track: &AgentTrack, play_next: bool) -> Result<bool, String> {
    if spotify_soloist::is_ready() {
        return spotify_soloist::queue_track(track, play_next);
    }
    Err("純 librespot 模式暫不支援插入待播清單，請於設定頁啟用 Soloist 引擎".to_string())
}

pub async fn check_saved_track(track_id: &str) -> bool {
    let Ok(session) = require_session().await else {
        return false;
    };
    let user = session.username();
    let res = spclient_json_post(
        &session,
        "/collection/v2/contains",
        json!({
            "username": user,
            "set": "collection",
            "items": [format!("spotify:track:{track_id}")]
        }),
    )
    .await;
    res.ok()
        .and_then(|v| v.get("found").and_then(|f| f.get(0)).and_then(Value::as_bool))
        .unwrap_or(false)
}

pub async fn set_saved_track(track_id: &str, saved: bool) -> Result<(), String> {
    let session = require_session().await?;
    let user = session.username();
    let now_s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    spclient_json_post(
        &session,
        "/collection/v2/write",
        json!({
            "username": user,
            "set": "collection",
            "items": [{
                "uri": format!("spotify:track:{track_id}"),
                "added_at": now_s,
                "removed": !saved
            }]
        }),
    )
    .await?;
    Ok(())
}

fn unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

async fn playlist_revision(session: &Session, playlist_id: &str) -> Option<Vec<u8>> {
    fetch_playlist(session, playlist_id).await?.revision
}

async fn rootlist_revision(session: &Session) -> Option<Vec<u8>> {
    let bytes = session.spclient().get_rootlist(0, Some(1)).await.ok()?;
    ProtoSelectedListContent::parse_from_bytes(&bytes).ok()?.revision
}

async fn post_playlist_changes(
    session: &Session,
    playlist_id: &str,
    changes: &proto_pl4::ListChanges,
) -> Result<(), String> {
    let path = format!("/playlist/v2/playlist/{playlist_id}/changes");
    spclient_proto_post(session, &path, changes).await.map(|_| ())
}

/// The rootlist is the user's list of playlists.
async fn post_rootlist_changes(
    session: &Session,
    changes: &proto_pl4::ListChanges,
) -> Result<(), String> {
    let user = utf8_percent_encode(&session.username(), NON_ALPHANUMERIC).to_string();
    let path = format!("/playlist/v2/user/{user}/rootlist/changes");
    spclient_proto_post(session, &path, changes).await.map(|_| ())
}

pub async fn add_track_to_playlist(playlist_id: &str, track_id: &str) -> Result<(), String> {
    let session = require_session().await?;
    let base_rev = playlist_revision(&session, playlist_id).await;
    let uris = [format!("spotify:track:{track_id}")];
    let changes =
        build_add_items_changes(&uris, base_rev, &session.username(), unix_ms(), false);
    post_playlist_changes(&session, playlist_id, &changes).await
}

pub async fn remove_track_from_playlist(playlist_id: &str, track_id: &str) -> Result<(), String> {
    let session = require_session().await?;
    let base_rev = playlist_revision(&session, playlist_id).await;
    let op = remove_uri_op(&format!("spotify:track:{track_id}"));
    let changes = build_list_changes(vec![op], base_rev, &session.username(), unix_ms());
    post_playlist_changes(&session, playlist_id, &changes).await
}

pub async fn rename_playlist(playlist_id: &str, name: &str) -> Result<(), String> {
    let session = require_session().await?;
    let base_rev = playlist_revision(&session, playlist_id).await;
    let changes =
        build_list_changes(vec![rename_op(name)], base_rev, &session.username(), unix_ms());
    post_playlist_changes(&session, playlist_id, &changes).await
}

/// Takes a playlist out of the user's library, which is also how Spotify deletes one's own.
pub async fn delete_playlist(playlist_id: &str) -> Result<(), String> {
    let session = require_session().await?;
    let base_rev = rootlist_revision(&session).await;
    let op = remove_uri_op(&format!("spotify:playlist:{playlist_id}"));
    let changes = build_list_changes(vec![op], base_rev, &session.username(), unix_ms());
    post_rootlist_changes(&session, &changes).await
}

pub async fn create_playlist(
    name: &str,
    first_track_id: Option<&str>,
) -> Result<Option<CollectionCard>, String> {
    let session = require_session().await?;
    let user = session.username();
    let now_ms = unix_ms();
    let first_uri = first_track_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("spotify:track:{s}"));
    let create_req =
        build_create_playlist(name, first_uri.as_deref(), now_ms);
    let resp = spclient_proto_post(&session, "/playlist/v2/playlist", &create_req).await?;
    let reply = proto_pl4::CreateListReply::parse_from_bytes(&resp)
        .map_err(|e| format!("解析新建歌單回應失敗：{e}"))?;
    let uri = reply.uri.unwrap_or_default();
    if uri.is_empty() {
        return Err("Spotify 未回傳新歌單識別碼".to_string());
    }
    let pl_id = uri_base62_id(&uri);
    let root_rev = rootlist_revision(&session).await;
    let root_changes = build_add_items_changes(&[uri], root_rev, &user, now_ms, true);
    post_rootlist_changes(&session, &root_changes).await?;
    Ok(Some(CollectionCard {
        id: pl_id,
        col_type: "spotify-playlist".to_string(),
        name: name.to_string(),
        subtitle: get_auth_snapshot().user_name,
        artwork: String::new(),
        can_edit: true,
    }))
}

pub async fn fetch_track_radio(track_id: &str) -> Result<(String, Vec<AgentTrack>), String> {
    let session = require_session().await?;
    let track_uri_str = format!("spotify:track:{track_id}");
    let track_uri = SpotifyUri::from_uri(&track_uri_str)
        .map_err(|e| format!("無效的 Spotify 曲目 ID：{e}"))?;

    // Primary path: Spotify's inspiredby-mix seed-to-playlist endpoint
    if let Ok(bytes) = session.spclient().get_radio_for_track(&track_uri).await {
        if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
            let pl_uri = v
                .pointer("/mediaItems/0/uri")
                .or_else(|| v.get("uri"))
                .or_else(|| v.get("playlistUri"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if !pl_uri.is_empty() {
                let pl_id = uri_base62_id(pl_uri);
                if !pl_id.is_empty() {
                    if let Ok(detail) = fetch_collection_detail("playlists", &pl_id).await {
                        if !detail.tracks.is_empty() {
                            return Ok((detail.name, Arc::unwrap_or_clone(detail.tracks)));
                        }
                    }
                }
            }
        }
    }

    // Fallback path: radio-apollo v3 station
    if let Ok(bytes) = session
        .spclient()
        .get_apollo_station("tracks", &track_uri_str, Some(30), vec![], true)
        .await
    {
        if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
            let mut uris = Vec::new();
            for key in ["tracks", "next_tracks"] {
                if let Some(arr) = v.get(key).and_then(Value::as_array) {
                    for it in arr {
                        if let Some(u) = it.get("uri").and_then(Value::as_str) {
                            if u.starts_with("spotify:track:") {
                                uris.push(u.to_string());
                            }
                        }
                    }
                }
            }
            if !uris.is_empty() {
                let tracks: Vec<AgentTrack> = batch_fetch_tracks(&session, &uris)
                    .await
                    .iter()
                    .map(track_to_agent)
                    .collect();
                if !tracks.is_empty() {
                    return Ok((String::new(), tracks));
                }
            }
        }
    }

    Err("此歌曲暫時無法建立電台".to_string())
}

pub async fn add_to_library(col_type: &str, id: &str) -> Result<(), String> {
    let session = require_session().await?;
    let user = session.username();
    let now_s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let uri = if col_type.contains("album") {
        format!("spotify:album:{id}")
    } else if col_type.contains("artist") {
        format!("spotify:artist:{id}")
    } else {
        format!("spotify:playlist:{id}")
    };
    spclient_json_post(
        &session,
        "/collection/v2/write",
        json!({
            "username": user,
            "set": "collection",
            "items": [{
                "uri": uri,
                "added_at": now_s,
                "removed": false
            }]
        }),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_without_a_song_shows_no_progress() {
        assert_eq!(connect_clock(false, true, 20.0, 205.0), (false, 0.0, 0.0));
        assert_eq!(connect_clock(true, false, 20.0, 205.0), (false, 20.0, 205.0));
    }

    #[test]
    fn playlist_add_changes_protobuf_roundtrip() {
        let uris = vec!["spotify:track:4uLU6hMCjMI75M1A2tKUQC".to_string()];
        let rev = vec![0x01, 0x02, 0x03, 0x04];
        let msg = build_add_items_changes(&uris, Some(rev.clone()), "testuser", 1_700_000_000_000, false);
        let bytes = msg.write_to_bytes().expect("serialize ListChanges");
        let parsed = proto_pl4::ListChanges::parse_from_bytes(&bytes).expect("parse ListChanges");
        assert_eq!(parsed.base_revision.as_deref(), Some(rev.as_slice()));
        assert_eq!(parsed.want_resulting_revisions, Some(true));
        assert_eq!(parsed.deltas.len(), 1);
        let d = &parsed.deltas[0];
        assert_eq!(d.base_version.as_deref(), Some(rev.as_slice()));
        assert_eq!(d.info.user.as_deref(), Some("testuser"));
        assert_eq!(d.info.timestamp, Some(1_700_000_000_000));
        assert_eq!(d.ops.len(), 1);
        let op = &d.ops[0];
        assert_eq!(op.kind.and_then(|k| k.enum_value().ok()), Some(proto_pl4::op::Kind::ADD));
        assert_eq!(op.add.add_last, Some(true));
        assert_eq!(op.add.add_first, None);
        assert_eq!(op.add.items.len(), 1);
        assert_eq!(op.add.items[0].uri.as_deref(), Some("spotify:track:4uLU6hMCjMI75M1A2tKUQC"));

        let first_msg = build_add_items_changes(&uris, None, "testuser", 42, true);
        let first_parsed = proto_pl4::ListChanges::parse_from_bytes(&first_msg.write_to_bytes().unwrap()).unwrap();
        assert_eq!(first_parsed.deltas[0].ops[0].add.add_first, Some(true));
        assert_eq!(first_parsed.deltas[0].ops[0].add.add_last, None);
    }

    #[test]
    fn playlist_lists_survive_unreadable_revisions() {
        let item = |uri: &str| proto_pl4::Item { uri: Some(uri.into()), ..Default::default() };
        let msg = ProtoSelectedListContent {
            // Not a 16 byte id, which librespot refuses.
            resulting_revisions: vec![vec![1; 24]],
            owner_username: Some("alice".into()),
            contents: MessageField::some(proto_pl4::ListItems {
                items: vec![
                    item("spotify:playlist:a"),
                    item("spotify:start-group:1:x"),
                    item("spotify:playlist:b"),
                ],
                pos: Some(0),
                truncated: Some(false),
                ..Default::default()
            }),
            ..Default::default()
        };
        let list =
            ProtoSelectedListContent::parse_from_bytes(&msg.write_to_bytes().unwrap()).unwrap();
        let ids: Vec<String> = list_uris(&list, "spotify:playlist:").collect();
        assert_eq!(ids, ["spotify:playlist:a", "spotify:playlist:b"]);
        assert!(may_edit_playlist(&list, "alice"));
        assert!(!may_edit_playlist(&list, "bob"));
        assert!(!may_edit_playlist(&list, ""));
    }

    #[test]
    fn playlist_remove_and_rename_changes_protobuf_roundtrip() {
        let ops = vec![remove_uri_op("spotify:track:abc"), rename_op("新名稱")];
        let msg = build_list_changes(ops, Some(vec![9, 8]), "alice", 7);
        let parsed = proto_pl4::ListChanges::parse_from_bytes(&msg.write_to_bytes().unwrap()).unwrap();
        assert_eq!(parsed.base_revision.as_deref(), Some(&[9u8, 8][..]));
        let ops = &parsed.deltas[0].ops;
        assert_eq!(ops[0].kind.and_then(|k| k.enum_value().ok()), Some(proto_pl4::op::Kind::REM));
        assert_eq!(ops[0].rem.items_as_key, Some(true));
        assert_eq!(ops[0].rem.items[0].uri.as_deref(), Some("spotify:track:abc"));
        // A position would make Spotify remove whatever is there instead.
        assert_eq!((ops[0].rem.from_index, ops[0].rem.length), (None, None));
        assert_eq!(
            ops[1].update_list_attributes.new_attributes.values.name.as_deref(),
            Some("新名稱")
        );
    }

    #[test]
    fn playlist_create_protobuf_roundtrip() {
        let roundtrip = |name: &str, track: Option<&str>| {
            let bytes = build_create_playlist(name, track, 12345).write_to_bytes().unwrap();
            proto_pl4::OpList::parse_from_bytes(&bytes).unwrap().ops
        };
        let empty = roundtrip("Nyx Mix", None);
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0].update_list_attributes.new_attributes.values.name(), "Nyx Mix");

        let seeded = roundtrip("Seeded", Some("spotify:track:abc123"));
        assert_eq!(seeded.len(), 2);
        assert_eq!(seeded[1].add.items[0].uri(), "spotify:track:abc123");
        assert_eq!(seeded[1].add.add_last, Some(true));
    }
}
