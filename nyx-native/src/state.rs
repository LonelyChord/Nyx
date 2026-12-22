// Application State, Async Apple Music API / Artwork Decoder, Monotonic 240Hz Playhead,
// and Persistent Settings for Nyx Native.

#![allow(dead_code)]

use crate::am_agent::{self, AgentTrack, NativePlaybackSnapshot};
use crate::am_api::{self, LyricLine};
use crate::art_cache;
use crate::discord_rpc::{DiscordActivityPayload, DiscordRpcState, DEFAULT_DISCORD_APP_ID};
use crate::lyrics_ext::{LyricsSourcePref, TranslationSourcePref};
use crate::physics::{AnimTrack, EaseKind, RectF, Spring1D, SPRING_LYRIC_BLUR, SPRING_LYRIC_FOCUS, SPRING_LYRIC_SCROLL, SPRING_PAGE_SCROLL, SPRING_PRESS_IN, SPRING_PRESS_OUT};
use crate::settings::{self, GpuiSettings};
use crate::spotify_api::{self, SpotifyAuth, SpotifyDevice, SpotifyPlaybackState};
use crate::spotify_player::{self, EmbeddedPlayerStatus};
use crate::spotify_soloist::{self, SoloistStatus};
use crate::updater::{self, UpdateCheckResult, UpdateInfo};
use crate::win_audio::{self, AudioDeviceInfo};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivePlatform {
    AppleMusic,
    Spotify,
}

#[derive(Clone, Debug, Default)]
pub struct PlatformCache {
    pub shelves: Vec<ShelfData>,
    pub top_albums: Vec<CollectionCard>,
    pub top_playlists: Vec<CollectionCard>,
    pub top_songs: Vec<AgentTrack>,
    pub playlists: Vec<CollectionCard>,
    pub lib_albums: Vec<CollectionCard>,
    pub lib_songs: Vec<AgentTrack>,
    pub recent_tracks: Vec<AgentTrack>,
    pub loaded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveView {
    Home,
    Discover,
    Search,
    Recent,
    Songs,
    Albums,
    Detail,
    Artist,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImmersiveTab {
    Lyrics,
    Queue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputField {
    None,
    Search,
    DisplayName,
    AvatarUrl,
    NewPlaylistName,
    SpotifyClientId,
    AppleToken,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragTarget {
    None,
    DockSeek,
    DockVol,
    CinemaSeek,
    CinemaVol,
    LyricsScroll,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlightTarget {
    ImmersiveCover,
    DockCover,
    CinemaCover,
    DetailHero,
    Card(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageTransitionDir {
    Forward,
    Back,
    Tab,
}

#[derive(Clone, Debug)]
pub struct ArtworkFlight {
    pub from_rect: RectF,
    pub from_radius: f32,
    pub to_radius: f32,
    pub artwork_url: String,
    pub target: FlightTarget,
    pub track: AnimTrack,
}

#[derive(Clone, Debug)]
pub struct CollectionCard {
    pub id: String,
    pub col_type: String,
    pub name: String,
    pub subtitle: String,
    pub artwork: String,
}

#[derive(Clone, Debug)]
pub struct ShelfData {
    pub title: String,
    pub items: Vec<CollectionCard>,
}

#[derive(Clone, Debug)]
pub struct CollectionDetail {
    pub id: String,
    pub col_type: String,
    pub name: String,
    pub subtitle: String,
    pub artwork: String,
    pub tracks: Vec<AgentTrack>,
}

#[derive(Clone, Debug)]
pub struct ArtistDetail {
    pub id: String,
    pub name: String,
    pub artwork: String,
    pub genres: Vec<String>,
    pub bio: String,
    pub station_id: String,
    pub top_songs: Vec<AgentTrack>,
    pub albums: Vec<CollectionCard>,
    pub singles: Vec<CollectionCard>,
}

#[derive(Clone, Debug)]
pub struct TextSelection {
    pub id: u64,
    pub text: String,
    pub anchor: usize,
    pub caret: usize,
}

#[derive(Clone, Debug)]
pub struct TrackMenuState {
    pub track: AgentTrack,
    pub x: f32,
    pub y: f32,
    pub show_playlists: bool,
    pub opened_at: Instant,
}

#[derive(Clone, Debug)]
pub struct CreatePlaylistModal {
    pub pending_track: Option<AgentTrack>,
    pub opened_at: Instant,
}

pub struct DecodedArt {
    pub url: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate(Option<String>),
    Available(UpdateInfo),
    Downloading(UpdateInfo, f32),
    Error(String),
}

pub enum UiMsg {
    HomeLoaded {
        platform: ActivePlatform,
        shelves: Vec<ShelfData>,
        top_albums: Vec<CollectionCard>,
        top_playlists: Vec<CollectionCard>,
        top_songs: Vec<AgentTrack>,
    },
    LibraryLoaded {
        platform: ActivePlatform,
        playlists: Vec<CollectionCard>,
        albums: Vec<CollectionCard>,
        songs: Vec<AgentTrack>,
        recent: Vec<AgentTrack>,
    },
    SearchLoaded {
        gen: u64,
        platform: ActivePlatform,
        term: String,
        songs: Vec<AgentTrack>,
        artists: Vec<CollectionCard>,
        albums: Vec<CollectionCard>,
        playlists: Vec<CollectionCard>,
    },
    SpotifyAuthDone(Result<SpotifyAuth, String>),
    SpotifyPlaybackLoaded {
        gen: u64,
        state: SpotifyPlaybackState,
    },
    SpotifyDevicesLoaded(Vec<SpotifyDevice>),
    SpotifyEngineStatus(EmbeddedPlayerStatus),
    SoloistStatus(SoloistStatus),
    DetailLoaded {
        gen: u64,
        detail: CollectionDetail,
    },
    ArtistLoaded {
        gen: u64,
        artist: ArtistDetail,
    },
    LyricsLoaded {
        gen: u64,
        is_final: bool,
        song_id: String,
        lines: Vec<LyricLine>,
        lyrics_source: String,
        translation_source: String,
    },
    SongRatingLoaded {
        song_id: String,
        loved: bool,
        // Local-toggle sequence captured when the fetch started; if a newer
        // local toggle for this song landed meanwhile, this result is stale.
        toggle_seq: u64,
        // Bumped on platform switch / Spotify logout so in-flight rating
        // results from the previous session cannot resurrect loved state.
        epoch: u64,
    },
    TrackRatingUpdated {
        song_id: String,
        catalog_id: String,
        loved: bool,
        toggle_seq: u64,
        epoch: u64,
    },
    PlaylistCreated {
        platform: ActivePlatform,
        card: CollectionCard,
    },
    // Home/library load failure: keep previously loaded content instead of
    // overwriting it with empty lists, and clear the loading flag.
    ContentLoadFailed {
        platform: ActivePlatform,
        message: String,
    },
    ArtDecoded(DecodedArt),
    ArtDecodeFailed(String),
    ProfileSynced,
    FontsReady,
    AppleAuthDone(Result<am_api::AuthStore, String>),
    UpdateChecked {
        silent: bool,
        result: Result<UpdateCheckResult, String>,
    },
    UpdateProgress(f32),
    UpdateReadyToRestart,
    UpdateFailed(String),
    SpotifyError(String),
    Toast {
        text: String,
        is_error: bool,
    },
}


/// Playback commands are executed strictly in submission order by a single
/// worker task (see `run_playback_queue`), so rapid play/pause/next/seek/
/// volume clicks can no longer race each other via independent spawns.
pub(crate) enum PlaybackCmd {
    SpotifyControl {
        action: String,
        value: Option<f64>,
        starting_play: bool,
    },
    AppleControl {
        action: String,
        value: Option<f64>,
    },
    SpotifyPlayTracks {
        tracks: Vec<AgentTrack>,
        start_index: usize,
        shuffle: bool,
        pref_dev: Option<String>,
    },
    ApplePlayTracks {
        tracks: Vec<AgentTrack>,
        start_index: usize,
        shuffle: bool,
    },
    SpotifyPlayCollection {
        col_type: String,
        id: String,
        pref_dev: Option<String>,
    },
    ApplePlayCollection {
        col_type: String,
        id: String,
        is_station: bool,
    },
    SpotifyQueueIndex {
        idx: usize,
    },
    SpotifyTransfer {
        device_id: String,
        device_name: String,
        play_now: bool,
    },
}

impl PlaybackCmd {
    /// Seek/volume commands coalesce: only the latest pending value of the
    /// same kind on the same platform is worth sending to the engine.
    fn coalesce_key(&self) -> Option<(&'static str, &'static str)> {
        match self {
            PlaybackCmd::SpotifyControl { action, .. } if action == "seek" => {
                Some(("spotify", "seek"))
            }
            PlaybackCmd::SpotifyControl { action, .. } if action == "volume" => {
                Some(("spotify", "volume"))
            }
            PlaybackCmd::AppleControl { action, .. } if action == "seek" => {
                Some(("apple", "seek"))
            }
            PlaybackCmd::AppleControl { action, .. } if action == "volume" => {
                Some(("apple", "volume"))
            }
            _ => None,
        }
    }
}

fn next_playback_seq(seq: &AtomicU64) -> u64 {
    seq.fetch_add(1, Ordering::SeqCst) + 1
}

/// Delayed authoritative playback refresh after a control/play command.
/// Detached from the command queue so the sleep does not block later
/// commands; the generation is assigned when the fetch starts, so a newer
/// push event or poll arriving in between wins over this refresh.
fn spawn_spotify_playback_refresh(
    tx: Sender<UiMsg>,
    seq: Arc<AtomicU64>,
    delay: Duration,
) {
    tokio::spawn(async move {
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        let gen = next_playback_seq(&seq);
        if let Ok(pb) = spotify_api::get_playback_state().await {
            let _ = tx.send(UiMsg::SpotifyPlaybackLoaded { gen, state: pb });
        }
    });
}

async fn run_playback_queue(
    mut rx: tokio::sync::mpsc::UnboundedReceiver<PlaybackCmd>,
    tx: Sender<UiMsg>,
    sp_seq: Arc<AtomicU64>,
) {
    let mut pending: VecDeque<PlaybackCmd> = VecDeque::new();
    loop {
        let cmd = match pending.pop_front() {
            Some(c) => c,
            None => match rx.recv().await {
                Some(c) => c,
                None => return,
            },
        };
        // Drain everything already queued and drop superseded seek/volume
        // values (a later same-kind command in the queue wins).
        while let Ok(c) = rx.try_recv() {
            pending.push_back(c);
        }
        let cmd = if let Some(key) = cmd.coalesce_key() {
            if pending.iter().any(|c| c.coalesce_key() == Some(key)) {
                continue;
            }
            cmd
        } else {
            cmd
        };
        match cmd {
            PlaybackCmd::SpotifyControl {
                action,
                value,
                starting_play,
            } => {
                if starting_play {
                    let _ =
                        tokio::task::spawn_blocking(|| am_agent::control("pause", None)).await;
                }
                match spotify_api::control(&action, value).await {
                    Ok(_) => {
                        if !spotify_soloist::is_ready() {
                            spawn_spotify_playback_refresh(
                                tx.clone(),
                                Arc::clone(&sp_seq),
                                Duration::from_millis(320),
                            );
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("Spotify 控制失敗：{e}"),
                            is_error: true,
                        });
                        spawn_spotify_playback_refresh(
                            tx.clone(),
                            Arc::clone(&sp_seq),
                            Duration::ZERO,
                        );
                    }
                }
            }
            PlaybackCmd::AppleControl { action, value } => {
                let _ = tokio::task::spawn_blocking(move || am_agent::control(&action, value))
                    .await;
            }
            PlaybackCmd::SpotifyPlayTracks {
                tracks,
                start_index,
                shuffle,
                pref_dev,
            } => {
                let _ = tokio::task::spawn_blocking(|| am_agent::control("pause", None)).await;
                match spotify_api::play_tracks(&tracks, start_index, shuffle, pref_dev.as_deref())
                    .await
                {
                    Ok(_) => spawn_spotify_playback_refresh(
                        tx.clone(),
                        Arc::clone(&sp_seq),
                        Duration::from_millis(450),
                    ),
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("Spotify 播放失敗：{e}"),
                            is_error: true,
                        });
                    }
                }
            }
            PlaybackCmd::ApplePlayTracks {
                tracks,
                start_index,
                shuffle,
            } => {
                let res = tokio::task::spawn_blocking(move || {
                    am_agent::play_tracks(tracks, start_index, shuffle, true)
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
                if let Err(e) = res {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("播放失敗：{e}"),
                        is_error: true,
                    });
                }
            }
            PlaybackCmd::SpotifyPlayCollection {
                col_type,
                id,
                pref_dev,
            } => {
                let _ = tokio::task::spawn_blocking(|| am_agent::control("pause", None)).await;
                match spotify_api::play_collection(&col_type, &id, pref_dev.as_deref()).await {
                    Ok(_) => spawn_spotify_playback_refresh(
                        tx.clone(),
                        Arc::clone(&sp_seq),
                        Duration::from_millis(450),
                    ),
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("Spotify 播放失敗：{e}"),
                            is_error: true,
                        });
                    }
                }
            }
            PlaybackCmd::ApplePlayCollection {
                col_type,
                id,
                is_station,
            } => {
                let res: Result<Vec<AgentTrack>, String> = if is_station {
                    am_api::fetch_station_tracks(&id).await
                } else {
                    am_api::fetch_collection_tracks(&col_type, &id, Some("zh-TW"), 5)
                        .await
                        .map(|(_obj, tr)| tr)
                };
                match res {
                    Ok(tracks) => {
                        if !tracks.is_empty() {
                            let play_res = tokio::task::spawn_blocking(move || {
                                am_agent::play_tracks(tracks, 0, false, true)
                            })
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()));
                            if let Err(e) = play_res {
                                let _ = tx.send(UiMsg::Toast {
                                    text: format!("播放失敗：{e}"),
                                    is_error: true,
                                });
                            }
                        } else {
                            let _ = tx.send(UiMsg::Toast {
                                text: "目前沒有可播放的曲目".to_string(),
                                is_error: true,
                            });
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("無法播放：{e}"),
                            is_error: true,
                        });
                    }
                }
            }
            PlaybackCmd::SpotifyQueueIndex { idx } => {
                if let Err(e) = spotify_soloist::play_queue_index(idx) {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("切換待播曲目失敗：{e}"),
                        is_error: true,
                    });
                }
            }
            PlaybackCmd::SpotifyTransfer {
                device_id,
                device_name,
                play_now,
            } => match spotify_api::transfer_playback(&device_id, play_now).await {
                Ok(_) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("已切換 Spotify 播放裝置至「{device_name}」"),
                        is_error: false,
                    });
                    spawn_spotify_playback_refresh(
                        tx.clone(),
                        Arc::clone(&sp_seq),
                        Duration::from_millis(450),
                    );
                    let tx_dev = tx.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(450)).await;
                        if let Ok(devs) = spotify_api::get_devices().await {
                            let _ = tx_dev.send(UiMsg::SpotifyDevicesLoaded(devs));
                        }
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("切換裝置失敗：{e}"),
                        is_error: true,
                    });
                }
            },
        }
    }
}

fn parse_card(v: &Value, default_type: &str) -> Option<CollectionCard> {
    let id = v.get("id").and_then(Value::as_str)?.to_string();
    let name = v.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    if id.is_empty() || name.is_empty() {
        return None;
    }
    Some(CollectionCard {
        id,
        col_type: v
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or(default_type)
            .to_string(),
        name,
        subtitle: v
            .get("subtitle")
            .or_else(|| v.get("artist"))
            .or_else(|| v.get("curator"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        artwork: v
            .get("artwork")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    })
}

fn parse_track(v: &Value) -> Option<AgentTrack> {
    let id = v.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    let title = v
        .get("title")
        .or_else(|| v.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if title.is_empty() {
        return None;
    }
    let art = v
        .get("artwork")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let art_sm = v
        .get("artworkSmall")
        .and_then(Value::as_str)
        .unwrap_or(&art)
        .to_string();
    Some(AgentTrack {
        id: id.clone(),
        catalog_id: v
            .get("catalogId")
            .and_then(Value::as_str)
            .unwrap_or(&id)
            .to_string(),
        title,
        artist: v
            .get("artist")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        album: v
            .get("album")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        artwork: art,
        artwork_small: art_sm,
        bg_color: v
            .get("bgColor")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        duration_ms: v
            .get("durationMs")
            .or_else(|| v.get("durationMillis"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
        kind: v
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("songs")
            .to_string(),
        audio_traits: v
            .get("audioTraits")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

pub fn format_time(sec: f64) -> String {
    let s = sec.max(0.0).floor() as u64;
    let m = s / 60;
    let rem = s % 60;
    format!("{m}:{rem:02}")
}

pub fn format_ms(ms: u64) -> String {
    format_time((ms as f64) / 1000.0)
}

fn rgb_u32_to_f32(c: u32) -> [f32; 3] {
    [
        ((c >> 16) & 0xff) as f32 / 255.0,
        ((c >> 8) & 0xff) as f32 / 255.0,
        (c & 0xff) as f32 / 255.0,
    ]
}

pub fn rgb_f32_to_u32(c: [f32; 3]) -> u32 {
    let r = (c[0].clamp(0.0, 1.0) * 255.0).round() as u32;
    let g = (c[1].clamp(0.0, 1.0) * 255.0).round() as u32;
    let b = (c[2].clamp(0.0, 1.0) * 255.0).round() as u32;
    (r << 16) | (g << 8) | b
}

pub struct AppState {
    pub rt: tokio::runtime::Handle,
    pub rpc: Arc<DiscordRpcState>,
    pub tx: Sender<UiMsg>,
    pub rx: Receiver<UiMsg>,

    pub settings: GpuiSettings,
    pub active_platform: ActivePlatform,
    pub apple_cache: PlatformCache,
    pub spotify_cache: PlatformCache,
    pub spotify_client_id_input: String,
    pub spotify_auth_in_progress: bool,
    pub spotify_devices: Vec<SpotifyDevice>,
    pub spotify_active_device: Option<SpotifyDevice>,
    pub spotify_device_menu_open: bool,
    pub spotify_error: Option<String>,
    pub sp_engine_status: EmbeddedPlayerStatus,
    pub soloist_status: SoloistStatus,
    pub soloist_key_edit_open: bool,
    pub settings_am_expanded: bool,
    pub settings_sp_expanded: bool,
    pub last_sp_poll_at: Instant,
    pub apple_token_input: String,
    pub apple_auth_in_progress: bool,
    pub apple_manual_token_open: bool,
    pub update_status: UpdateStatus,
    pub request_quit_for_update: bool,
    pub active_view: ActiveView,
    pub nav_history: Vec<ActiveView>,
    pub nav_scroll_history: Vec<f32>,
    pub detail_source_card_key: Option<String>,
    pub focused_input: InputField,
    pub search_query: String,
    pub display_name_input: String,
    pub avatar_url_input: String,
    pub new_playlist_input: String,
    pub audio_device: AudioDeviceInfo,
    pub loading_text: Option<String>,

    // Content data
    pub shelves: Vec<ShelfData>,
    pub top_albums: Vec<CollectionCard>,
    pub top_playlists: Vec<CollectionCard>,
    pub top_songs: Vec<AgentTrack>,
    pub playlists: Vec<CollectionCard>,
    pub lib_albums: Vec<CollectionCard>,
    pub lib_songs: Vec<AgentTrack>,
    pub recent_tracks: Vec<AgentTrack>,
    pub search_term_shown: String,
    pub search_songs: Vec<AgentTrack>,
    pub search_artists: Vec<CollectionCard>,
    pub search_albums: Vec<CollectionCard>,
    pub search_playlists: Vec<CollectionCard>,
    pub detail: Option<CollectionDetail>,
    pub artist_detail: Option<ArtistDetail>,
    // Request generations: only the latest issued request of each kind may
    // apply its result (stale async completions are dropped).
    pub detail_gen: u64,
    pub artist_gen: u64,
    pub search_gen: u64,
    pub lyrics_gen: u64,
    // Monotonic sequence for Spotify playback states (polls, refreshes and
    // engine push events share it) plus the newest sequence applied so far.
    pub sp_playback_seq: Arc<AtomicU64>,
    pub sp_playback_applied_seq: u64,
    // Serialized playback command queue (see PlaybackCmd).
    pub playback_cmd_tx: tokio::sync::mpsc::UnboundedSender<PlaybackCmd>,
    // While set and unexpired, optimistic shuffle/repeat values in `snap`
    // win over server snapshots that may not have caught up yet.
    pub shuffle_repeat_hold_until: Option<Instant>,

    // Playback & Monotonic 240Hz Clock
    pub snap: NativePlaybackSnapshot,
    pub snap_synced_at: Instant,
    pub last_agent_pos_sec: f64,
    pub last_poll_at: Instant,
    pub scrub_preview_sec: Option<f64>,
    pub seek_hold_until: Option<Instant>,
    pub last_vol_ipc_at: Instant,
    pub loved_song_id: String,
    pub is_loved: bool,
    pub pre_mute_volume: f64,
    pub show_remaining_time: bool,

    // Immersive / Cinema / Lyrics state
    pub immersive_open: bool,
    pub cinema_mode: bool,
    pub cinema_right_collapsed: bool,
    pub immersive_tab: ImmersiveTab,
    pub lyrics_song_id: String,
    pub lyrics_source: String,
    pub lyrics_source_pref: LyricsSourcePref,
    pub lyrics_source_menu: Option<(f32, f32, bool)>,
    pub translation_source: String,
    pub translation_source_pref: TranslationSourcePref,
    pub translation_source_menu: Option<(f32, f32, bool)>,
    pub lyrics_lines: Vec<LyricLine>,
    pub lyrics_loading: bool,
    pub lyric_focus_springs: Vec<Spring1D>,
    pub lyric_blur_springs: Vec<Spring1D>,
    pub lyrics_scroll_spring: Spring1D,
    pub lyrics_scroll_max: f32,
    pub lyrics_scroll_initialized: bool,
    pub manual_lyrics_scroll_until: Option<Instant>,
    pub hovered_lyric_idx: Option<usize>,

    // Page & Sidebar scrolling (smooth 240Hz Spring1D!)
    pub page_scroll: Spring1D,
    pub page_scroll_max: f32,
    pub sidebar_scroll: Spring1D,
    pub sidebar_scroll_max: f32,
    pub queue_scroll: Spring1D,
    pub queue_scroll_max: f32,

    // Continuity FLIP & Springs
    pub last_frame_at: Instant,
    pub imm_track: AnimTrack,
    pub cinema_track: AnimTrack,
    pub cinema_collapse_track: AnimTrack,
    pub imm_tab_pill_track: AnimTrack,
    pub page_trans_track: AnimTrack,
    pub page_trans_dir: PageTransitionDir,
    pub imm_anim: f32,
    pub cinema_anim: f32,
    pub cinema_collapse_anim: f32,
    pub imm_tab_pill_anim: f32,
    pub page_trans_anim: f32,
    pub need_stage_snapshot: bool,
    pub artwork_flight: Option<ArtworkFlight>,
    pub play_press_spring: Spring1D,
    pub play_pressed: bool,
    pub fluid_phase: f32,

    // Smooth Dynamic Jewel Accent
    pub accent_ink_cur: [f32; 3],
    pub accent_solid_cur: [f32; 3],
    pub orb2_cur: [f32; 3],

    // Cached layout rects for FLIP & sliders
    pub rect_dock_cover: Option<RectF>,
    pub rect_imm_cover: Option<RectF>,
    pub rect_cin_cover: Option<RectF>,
    pub rect_detail_hero: Option<RectF>,
    pub rect_dock_seek: Option<RectF>,
    pub rect_dock_vol: Option<RectF>,
    pub rect_cin_seek: Option<RectF>,
    pub rect_cin_vol: Option<RectF>,
    pub rect_lyrics_track: Option<RectF>,
    pub card_rects: HashMap<String, RectF>,

    // Pointer interaction & Floating Menus / Modals
    pub mouse_x: f32,
    pub mouse_y: f32,
    pub drag_target: DragTarget,
    pub text_selection: Option<TextSelection>,
    pub input_all_selected: bool,
    pub loved_ids: HashSet<String>,
    pub track_menu: Option<TrackMenuState>,
    pub create_playlist_modal: Option<CreatePlaylistModal>,

    // Loved/rating sequencing: each local toggle takes a sequence number
    // recorded per song id, so stale rating fetches and rollbacks from an
    // earlier toggle cannot overwrite a newer local toggle. `loved_epoch`
    // invalidates in-flight rating results across platform switch/logout.
    pub loved_toggle_counter: u64,
    pub loved_local_seq: HashMap<String, u64>,
    pub loved_epoch: u64,

    // Async Artwork Decode Deduplication
    pub art_decode_requested: HashSet<String>,
    // Failed artwork URLs with failure time: retried after a TTL instead of
    // being negatively cached for the whole session.
    pub art_failed_at: HashMap<String, Instant>,
    // Bounds concurrent artwork download/decode tasks.
    pub art_semaphore: Arc<tokio::sync::Semaphore>,
    pub pending_gpu_art: Vec<DecodedArt>,
    pub clear_blur_lyrics_flag: bool,
    pub reload_fonts_flag: bool,

    // Discord RPC dedupe
    last_rpc_key: String,
    last_rpc_pos: f64,
    last_rpc_at: Option<Instant>,

    // Toast
    pub toast: Option<(String, bool, Instant, Instant)>,
}

fn empty_playback_snap(volume: f64) -> NativePlaybackSnapshot {
    NativePlaybackSnapshot {
        connected: false,
        agent_pid: None,
        package_version: None,
        playing: false,
        position_sec: 0.0,
        duration_sec: 0.0,
        volume,
        shuffle_mode: 0,
        repeat_mode: 0,
        now_playing: None,
        queue: Vec::new(),
        sample_rate: None,
        bit_depth: None,
        audio_format: None,
        last_error: None,
    }
}

impl AppState {
    pub fn new(rt: tokio::runtime::Handle, rpc: Arc<DiscordRpcState>) -> Self {
        let (tx, rx) = mpsc::channel();
        let loaded_settings = settings::load_settings();
        spotify_api::init_load_auth();
        let saved_sp_cid = spotify_soloist::load_api_key();
        let init_platform = if loaded_settings.active_platform == "spotify" {
            ActivePlatform::Spotify
        } else {
            ActivePlatform::AppleMusic
        };
        let saved_vol = loaded_settings.volume.clamp(0.0, 1.0);
        am_agent::set_initial_volume(saved_vol);
        am_agent::set_audio_quality(&loaded_settings.audio_quality);
        spotify_soloist::set_preferred_quality(&loaded_settings.spotify_audio_quality);
        crate::sound_check::set_enabled(loaded_settings.sound_check);
        let mut snap = am_agent::get_snapshot();
        snap.volume = saved_vol;
        let init_pos = snap.position_sec;
        let init_name = loaded_settings.display_name.clone();
        let init_avatar = loaded_settings.avatar_url.clone();
        let audio_device = win_audio::get_default_output_device();
        let def_ink = if loaded_settings.light_theme {
            0x4338ca
        } else {
            0x818cf8
        };
        let def_solid = 0x4f46e5;
        let now = Instant::now();
        let sp_playback_seq = Arc::new(AtomicU64::new(0));
        let (playback_cmd_tx, playback_cmd_rx) =
            tokio::sync::mpsc::unbounded_channel::<PlaybackCmd>();
        rt.spawn(run_playback_queue(
            playback_cmd_rx,
            tx.clone(),
            Arc::clone(&sp_playback_seq),
        ));

        let state = Self {
            rt,
            rpc,
            tx,
            rx,
            settings: loaded_settings,
            active_platform: init_platform,
            apple_cache: PlatformCache::default(),
            spotify_cache: PlatformCache::default(),
            spotify_client_id_input: saved_sp_cid,
            spotify_auth_in_progress: false,
            spotify_devices: Vec::new(),
            spotify_active_device: None,
            spotify_device_menu_open: false,
            spotify_error: None,
            sp_engine_status: EmbeddedPlayerStatus::Disconnected,
            soloist_status: if spotify_soloist::has_api_key() {
                SoloistStatus::Stopped
            } else {
                SoloistStatus::NotConfigured
            },
            soloist_key_edit_open: false,
            settings_am_expanded: init_platform == ActivePlatform::AppleMusic,
            settings_sp_expanded: init_platform == ActivePlatform::Spotify,
            last_sp_poll_at: now - Duration::from_secs(5),
            apple_token_input: String::new(),
            apple_auth_in_progress: false,
            apple_manual_token_open: false,
            update_status: UpdateStatus::Idle,
            request_quit_for_update: false,
            active_view: ActiveView::Home,
            nav_history: Vec::new(),
            nav_scroll_history: Vec::new(),
            detail_source_card_key: None,
            focused_input: InputField::None,
            search_query: String::new(),
            display_name_input: init_name,
            avatar_url_input: init_avatar,
            new_playlist_input: String::new(),
            audio_device,
            loading_text: Some("正在從 Apple Music 同步曲庫…".to_string()),
            shelves: Vec::new(),
            top_albums: Vec::new(),
            top_playlists: Vec::new(),
            top_songs: Vec::new(),
            playlists: Vec::new(),
            lib_albums: Vec::new(),
            lib_songs: Vec::new(),
            recent_tracks: Vec::new(),
            search_term_shown: String::new(),
            search_songs: Vec::new(),
            search_artists: Vec::new(),
            search_albums: Vec::new(),
            search_playlists: Vec::new(),
            detail: None,
            artist_detail: None,
            detail_gen: 0,
            artist_gen: 0,
            search_gen: 0,
            lyrics_gen: 0,
            sp_playback_seq,
            sp_playback_applied_seq: 0,
            playback_cmd_tx,
            shuffle_repeat_hold_until: None,
            snap,
            snap_synced_at: now,
            last_agent_pos_sec: init_pos,
            last_poll_at: now - Duration::from_secs(1),
            scrub_preview_sec: None,
            seek_hold_until: None,
            last_vol_ipc_at: now - Duration::from_secs(1),
            loved_song_id: String::new(),
            is_loved: false,
            pre_mute_volume: if saved_vol > 0.05 { saved_vol } else { 0.7 },
            show_remaining_time: true,
            immersive_open: false,
            cinema_mode: false,
            cinema_right_collapsed: false,
            immersive_tab: ImmersiveTab::Lyrics,
            lyrics_song_id: String::new(),
            lyrics_source: String::new(),
            lyrics_source_pref: LyricsSourcePref::Auto,
            lyrics_source_menu: None,
            translation_source: String::new(),
            translation_source_pref: TranslationSourcePref::Auto,
            translation_source_menu: None,
            lyrics_lines: Vec::new(),
            lyrics_loading: false,
            lyric_focus_springs: Vec::new(),
            lyric_blur_springs: Vec::new(),
            lyrics_scroll_spring: Spring1D::settled(0.0),
            lyrics_scroll_max: 0.0,
            lyrics_scroll_initialized: false,
            manual_lyrics_scroll_until: None,
            hovered_lyric_idx: None,
            page_scroll: Spring1D::settled(0.0),
            page_scroll_max: 0.0,
            sidebar_scroll: Spring1D::settled(0.0),
            sidebar_scroll_max: 0.0,
            queue_scroll: Spring1D::settled(0.0),
            queue_scroll_max: 0.0,
            last_frame_at: now,
            imm_track: AnimTrack::settled(0.0, now),
            cinema_track: AnimTrack::settled(0.0, now),
            cinema_collapse_track: AnimTrack::settled(0.0, now),
            imm_tab_pill_track: AnimTrack::settled(0.0, now),
            page_trans_track: AnimTrack::settled(1.0, now),
            page_trans_dir: PageTransitionDir::Tab,
            imm_anim: 0.0,
            cinema_anim: 0.0,
            cinema_collapse_anim: 0.0,
            imm_tab_pill_anim: 0.0,
            page_trans_anim: 1.0,
            need_stage_snapshot: false,
            artwork_flight: None,
            play_press_spring: Spring1D::settled(1.0),
            play_pressed: false,
            fluid_phase: 0.0,
            accent_ink_cur: rgb_u32_to_f32(def_ink),
            accent_solid_cur: rgb_u32_to_f32(def_solid),
            orb2_cur: rgb_u32_to_f32(0x5c80ff),
            rect_dock_cover: None,
            rect_imm_cover: None,
            rect_cin_cover: None,
            rect_detail_hero: None,
            rect_dock_seek: None,
            rect_dock_vol: None,
            rect_cin_seek: None,
            rect_cin_vol: None,
            rect_lyrics_track: None,
            card_rects: HashMap::new(),
            mouse_x: -1.0,
            mouse_y: -1.0,
            drag_target: DragTarget::None,
            text_selection: None,
            input_all_selected: false,
            loved_ids: HashSet::new(),
            track_menu: None,
            create_playlist_modal: None,
            loved_toggle_counter: 0,
            loved_local_seq: HashMap::new(),
            loved_epoch: 0,
            art_decode_requested: HashSet::new(),
            art_failed_at: HashMap::new(),
            art_semaphore: Arc::new(tokio::sync::Semaphore::new(8)),
            pending_gpu_art: Vec::new(),
            clear_blur_lyrics_flag: false,
            reload_fonts_flag: true,
            last_rpc_key: String::new(),
            last_rpc_pos: 0.0,
            last_rpc_at: None,
            toast: None,
        };

        state.load_home();
        state.ensure_fonts_for_settings(false);
        if am_api::is_authorized() {
            state.load_library();
        }
        state
    }

    pub fn smooth_position_sec(&self) -> f64 {
        if let Some(preview) = self.scrub_preview_sec {
            return if self.snap.duration_sec > 0.0 {
                preview.clamp(0.0, self.snap.duration_sec)
            } else {
                preview.max(0.0)
            };
        }
        let base = self.snap.position_sec;
        let est = if self.snap.playing {
            let elapsed = self.snap_synced_at.elapsed().as_secs_f64();
            if self.active_platform == ActivePlatform::Spotify && spotify_soloist::is_ready() {
                base + elapsed
            } else if self.active_platform == ActivePlatform::Spotify {
                base + elapsed.min(3.5)
            } else {
                base + elapsed.min(1.5)
            }
        } else {
            base
        };
        if self.snap.duration_sec > 0.0 {
            est.clamp(0.0, self.snap.duration_sec)
        } else {
            est.max(0.0)
        }
    }

    pub fn current_art_url(&self) -> String {
        self.snap
            .now_playing
            .as_ref()
            .map(|tr| {
                if !tr.artwork.is_empty() {
                    tr.artwork.clone()
                } else {
                    tr.artwork_small.clone()
                }
            })
            .unwrap_or_default()
    }

    /// Requests async background download + RGBA decode of an artwork URL or local path.
    /// Main thread NEVER blocks on disk I/O or JPEG/PNG decoding!
    pub fn ensure_art_loaded(&mut self, url: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty() || self.art_decode_requested.contains(trimmed) {
            return;
        }
        // Negative cache with TTL: a failed URL may be retried after 60s
        // (e.g. transient network failure) instead of staying blank forever.
        if let Some(failed_at) = self.art_failed_at.get(trimmed) {
            if failed_at.elapsed() < Duration::from_secs(60) {
                return;
            }
        }
        self.art_failed_at.remove(trimmed);
        if self.art_failed_at.len() > 512 {
            self.art_failed_at
                .retain(|_, t| t.elapsed() < Duration::from_secs(60));
        }
        self.art_decode_requested.insert(trimmed.to_string());
        let key = trimmed.to_string();
        let tx = self.tx.clone();
        let rt = self.rt.clone();
        let semaphore = Arc::clone(&self.art_semaphore);
        rt.spawn(async move {
            // Bound concurrent artwork download/decode work; extra requests
            // wait here instead of all hitting disk/network at once.
            let _permit = semaphore.acquire_owned().await;
            let raw_bytes: Option<Vec<u8>> = if key.starts_with("data:image/") {
                key.find("base64,").and_then(|pos| {
                    use base64::Engine as _;
                    let b64 = key[pos + 7..].trim();
                    base64::engine::general_purpose::STANDARD.decode(b64).ok()
                })
            } else if key.starts_with("http://") || key.starts_with("https://") {
                // Use existing disk cache via art_cache::get_or_fetch
                let mut found = None;
                for _ in 0..45 {
                    if let Some(p) = art_cache::get_or_fetch(&key, &tokio::runtime::Handle::current()) {
                        found = Some(p);
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(80)).await;
                }
                found.and_then(|p| fs::read(&p).ok())
            } else {
                let clean = key.trim().trim_matches('"').trim_matches('\'');
                let p = PathBuf::from(clean);
                if p.exists() { fs::read(&p).ok() } else { None }
            };

            if let Some(bytes) = raw_bytes {
                let key_c = key.clone();
                let decoded = tokio::task::spawn_blocking(move || {
                    let img = image::load_from_memory(&bytes).ok()?;
                    // Cap decoded texture at 512x512 for razor-sharp covers with tiny VRAM!
                    let img = if img.width() > 512 || img.height() > 512 {
                        img.thumbnail(512, 512)
                    } else {
                        img
                    };
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    Some(DecodedArt {
                        url: key_c,
                        width: w,
                        height: h,
                        rgba: rgba.into_raw(),
                    })
                })
                .await
                .ok()
                .flatten();
                if let Some(d) = decoded {
                    let _ = tx.send(UiMsg::ArtDecoded(d));
                    return;
                }
            }
            let _ = tx.send(UiMsg::ArtDecodeFailed(key));
        });
    }

    pub fn target_palette(&self) -> (u32, u32, u32) {
        if self.active_platform == ActivePlatform::Spotify {
            let def_ink = if self.settings.light_theme { 0x15803d } else { 0x1db954 };
            let def_solid = 0x1db954;
            let def_orb2 = 0x16a34a;
            if !self.settings.dynamic_accent || self.snap.now_playing.is_none() {
                return (def_ink, def_solid, def_orb2);
            }
        }
        let def_ink = if self.settings.light_theme {
            0x4338ca
        } else {
            0x818cf8
        };
        let def_solid = 0x4f46e5;
        let def_orb2 = 0x5c80ff;

        if !self.settings.dynamic_accent {
            return (def_ink, def_solid, def_orb2);
        }
        let Some(ref tr) = self.snap.now_playing else {
            return (def_ink, def_solid, def_orb2);
        };
        let is_light = self.settings.light_theme;
        let u_small = if !tr.artwork_small.is_empty() {
            tr.artwork_small.as_str()
        } else {
            tr.artwork.as_str()
        };
        let pal = art_cache::get_palette(u_small).or_else(|| art_cache::get_palette(&tr.artwork));
        let primary = art_cache::parse_hex_rgb(&tr.bg_color)
            .and_then(|rgb| art_cache::boost_and_tune_accent(rgb, is_light))
            .or_else(|| pal.and_then(|(p1, _)| art_cache::boost_and_tune_accent(p1, is_light)));
        let orb2 = pal
            .and_then(|(_, p2)| art_cache::boost_and_tune_accent(p2, is_light))
            .map(|(ink, _)| ink)
            .unwrap_or(def_orb2);
        if let Some((ink, solid)) = primary {
            (ink, solid, orb2)
        } else {
            (def_ink, def_solid, orb2)
        }
    }

    pub fn current_active_lyric_idx(&self) -> Option<usize> {
        if self.lyrics_lines.is_empty() {
            return None;
        }
        let pos_ms = (self.smooth_position_sec() * 1000.0) as i64 + 140;
        let mut active = None;
        for (i, line) in self.lyrics_lines.iter().enumerate() {
            if let Some(st) = line.start {
                if pos_ms >= st {
                    active = Some(i);
                } else {
                    break;
                }
            }
        }
        active
    }

    /// Polls async UI messages & `AMPLibraryAgent` COM snapshot (every 60ms) with
    /// monotonic drift-corrected playhead clock. Returns true if visual redraw is needed.
    pub fn poll_updates(&mut self) -> bool {
        let mut dirty = false;
        while let Ok(msg) = self.rx.try_recv() {
            dirty = true;
            match msg {
                UiMsg::HomeLoaded {
                    platform,
                    shelves,
                    top_albums,
                    top_playlists,
                    top_songs,
                } => {
                    // A Spotify load issued before logout must not resurrect
                    // cleared content when it lands afterwards.
                    if platform == ActivePlatform::Spotify && !spotify_api::is_authorized() {
                        continue;
                    }
                    if platform == ActivePlatform::Spotify {
                        self.spotify_error = None;
                    }
                    if platform == self.active_platform {
                        self.shelves = shelves;
                        self.top_albums = top_albums;
                        self.top_playlists = top_playlists;
                        self.top_songs = top_songs;
                        self.loading_text = None;
                        match platform {
                            ActivePlatform::AppleMusic => self.apple_cache.loaded = true,
                            ActivePlatform::Spotify => self.spotify_cache.loaded = true,
                        }
                    } else {
                        let c = match platform {
                            ActivePlatform::AppleMusic => &mut self.apple_cache,
                            ActivePlatform::Spotify => &mut self.spotify_cache,
                        };
                        c.shelves = shelves;
                        c.top_albums = top_albums;
                        c.top_playlists = top_playlists;
                        c.top_songs = top_songs;
                        c.loaded = true;
                    }
                }
                UiMsg::LibraryLoaded {
                    platform,
                    playlists,
                    albums,
                    songs,
                    recent,
                } => {
                    if platform == ActivePlatform::Spotify && !spotify_api::is_authorized() {
                        continue;
                    }
                    if platform == self.active_platform {
                        self.playlists = playlists;
                        self.lib_albums = albums;
                        self.lib_songs = songs;
                        self.recent_tracks = recent;
                        self.loading_text = None;
                    } else {
                        let c = match platform {
                            ActivePlatform::AppleMusic => &mut self.apple_cache,
                            ActivePlatform::Spotify => &mut self.spotify_cache,
                        };
                        c.playlists = playlists;
                        c.lib_albums = albums;
                        c.lib_songs = songs;
                        c.recent_tracks = recent;
                    }
                }
                UiMsg::SearchLoaded {
                    gen,
                    platform,
                    term,
                    songs,
                    artists,
                    albums,
                    playlists,
                } => {
                    if gen == self.search_gen
                        && term == self.search_term_shown
                        && platform == self.active_platform
                    {
                        self.search_term_shown = term;
                        self.search_songs = songs;
                        self.search_artists = artists;
                        self.search_albums = albums;
                        self.search_playlists = playlists;
                        self.loading_text = None;
                    }
                }
                UiMsg::SpotifyAuthDone(res) => {
                    self.spotify_auth_in_progress = false;
                    match res {
                        Ok(auth) => {
                            if !auth.user_avatar.is_empty() {
                                self.ensure_art_loaded(&auth.user_avatar);
                            }
                            let now = Instant::now();
                            self.toast = Some((
                                format!("已連結 Spotify 帳戶：{}", auth.user_name),
                                false,
                                now,
                                now + Duration::from_secs(4),
                            ));
                            self.spotify_cache.loaded = false;
                            if self.active_platform == ActivePlatform::Spotify {
                                self.load_home();
                                self.load_library();
                                self.poll_spotify_playback_now();
                                self.refresh_spotify_devices();
                            }
                        }
                        Err(e) => {
                            let now = Instant::now();
                            self.toast = Some((
                                format!("Spotify 登入失敗：{e}"),
                                true,
                                now,
                                now + Duration::from_secs(5),
                            ));
                        }
                    }
                }
                UiMsg::SpotifyPlaybackLoaded { gen, state: sp } => {
                    // Drop out-of-order polls/refreshes: a newer playback
                    // state (poll or engine push event) was already applied.
                    if gen > self.sp_playback_applied_seq {
                        self.sp_playback_applied_seq = gen;
                    }
                    if gen == self.sp_playback_applied_seq
                        && self.active_platform == ActivePlatform::Spotify
                        && spotify_api::is_authorized()
                    {
                        let now = Instant::now();
                        let prev_id = self
                            .snap
                            .now_playing
                            .as_ref()
                            .map(|t| t.effective_id().to_string())
                            .unwrap_or_default();
                        let next_id = sp
                            .now_playing
                            .as_ref()
                            .map(|t| t.effective_id().to_string())
                            .unwrap_or_default();
                        let dragging_seek = matches!(
                            self.drag_target,
                            DragTarget::DockSeek | DragTarget::CinemaSeek
                        );
                        let dragging_vol = matches!(
                            self.drag_target,
                            DragTarget::DockVol | DragTarget::CinemaVol
                        );
                        let in_seek_hold = self.seek_hold_until.is_some_and(|u| now < u);
                        let prev_playing = self.snap.playing;
                        let est_pos = self.smooth_position_sec();
                        self.snap.connected = sp.active;
                        self.snap.playing = sp.playing;
                        self.snap.duration_sec = sp.duration_sec;
                        let hold_shuffle_repeat = self
                            .shuffle_repeat_hold_until
                            .is_some_and(|until| now < until);
                        if !hold_shuffle_repeat {
                            self.snap.shuffle_mode = if sp.shuffle { 1 } else { 0 };
                            self.snap.repeat_mode = sp.repeat_mode;
                        }
                        let sp_q = self.settings.spotify_audio_quality.as_str();
                        let sp_lossless = spotify_soloist::is_ready() && sp_q == "lossless";
                        self.snap.audio_format = if sp.active {
                            Some(if spotify_soloist::is_ready() {
                                match sp_q {
                                    "very-high" => "Ogg 320k".to_string(),
                                    "high" => "Ogg 160k".to_string(),
                                    "normal" => "Ogg 96k".to_string(),
                                    _ => "Lossless".to_string(),
                                }
                            } else {
                                "Spotify".to_string()
                            })
                        } else {
                            None
                        };
                        self.snap.bit_depth = if sp.active && sp_lossless {
                            Some(24)
                        } else {
                            None
                        };
                        self.snap.sample_rate = if sp.active && sp_lossless {
                            Some(44100)
                        } else {
                            None
                        };
                        if !dragging_vol && sp.active {
                            self.snap.volume = sp.volume;
                        }
                        if !dragging_seek && (!in_seek_hold || prev_id != next_id) {
                            let track_changed = prev_id != next_id;
                            let state_changed = prev_playing != sp.playing;
                            let drift = (sp.position_sec - est_pos).abs();
                            let drift_thresh = if spotify_soloist::is_ready() { 0.03 } else { 0.25 };
                            let stale_anchor = now.duration_since(self.snap_synced_at) >= Duration::from_secs(2);
                            if track_changed || state_changed || !sp.playing || drift > drift_thresh || stale_anchor {
                                self.snap.position_sec = sp.position_sec;
                                self.snap_synced_at = now;
                                self.last_agent_pos_sec = sp.position_sec;
                            }
                        }
                        if !sp.queue.is_empty() {
                            self.snap.queue = sp
                                .queue
                                .into_iter()
                                .enumerate()
                                .map(|(i, tr)| crate::am_agent::QueueTrackItem {
                                    track: tr,
                                    queue_index: i,
                                    is_current: i == 0,
                                })
                                .collect();
                        } else if let Some(ref np) = sp.now_playing {
                            // Authoritative empty queue with a now-playing
                            // track: replace any stale queue instead of
                            // keeping rows from a previous context.
                            let stale = self.snap.queue.first().map_or(true, |q| {
                                q.track.effective_id() != np.effective_id()
                            });
                            if stale {
                                self.snap.queue = vec![crate::am_agent::QueueTrackItem {
                                    track: np.clone(),
                                    queue_index: 0,
                                    is_current: true,
                                }];
                            }
                        } else {
                            // Nothing playing and no queue: clear stale rows
                            // so they cannot be clicked into a wrong index.
                            self.snap.queue.clear();
                        }
                        self.snap.now_playing = sp.now_playing;
                        self.spotify_active_device = sp.device;
                        if spotify_soloist::is_ready() {
                            let sc_id = if next_id.is_empty() {
                                String::new()
                            } else {
                                format!("sp:{next_id}")
                            };
                            crate::sound_check::update_state(
                                &sc_id,
                                self.snap.playing,
                                self.snap.volume,
                                spotify_soloist::child_pid(),
                                crate::sound_check::SoundCheckTarget::Spotify,
                            );
                        }
                        if !next_id.is_empty() && next_id != self.lyrics_song_id {
                            if let Some(ref t) = self.snap.now_playing.clone() {
                                self.fetch_lyrics(
                                    next_id.clone(),
                                    next_id.clone(),
                                    t.title.clone(),
                                    t.artist.clone(),
                                    t.duration_ms,
                                );
                                self.fetch_song_rating(next_id, t.id.clone());
                            }
                        }
                        self.sync_discord_rpc(false);
                    }
                }
                UiMsg::SpotifyDevicesLoaded(devs) => {
                    if !spotify_api::is_authorized() {
                        continue;
                    }
                    if let Some(act) = devs.iter().find(|d| d.is_active).cloned() {
                        self.spotify_active_device = Some(act);
                    }
                    self.spotify_devices = devs;
                }
                UiMsg::SpotifyEngineStatus(st) => {
                    let prev = std::mem::replace(&mut self.sp_engine_status, st.clone());
                    let now = Instant::now();
                    match st {
                        EmbeddedPlayerStatus::Authorizing => {
                            self.spotify_auth_in_progress = true;
                            self.toast = Some((
                                "已開啟瀏覽器，請完成一次性 Spotify 授權…".to_string(),
                                false,
                                now,
                                now + Duration::from_secs(5),
                            ));
                        }
                        EmbeddedPlayerStatus::Connecting => {
                            self.spotify_auth_in_progress = true;
                        }
                        EmbeddedPlayerStatus::Connected(_) => {
                            self.spotify_auth_in_progress = false;
                            let freshly_connected =
                                !matches!(prev, EmbeddedPlayerStatus::Connected(_));
                            if freshly_connected {
                                self.spotify_cache.loaded = false;
                                self.spotify_error = None;
                                let tx = self.tx.clone();
                                self.rt.spawn(async move {
                                    let res = spotify_api::refresh_profile_from_session().await;
                                    let _ = tx.send(UiMsg::SpotifyAuthDone(res));
                                });
                            }
                            self.refresh_spotify_devices();
                            if self.active_platform == ActivePlatform::Spotify {
                                self.poll_spotify_playback_now();
                            }
                        }
                        EmbeddedPlayerStatus::Error(msg) => {
                            self.spotify_auth_in_progress = false;
                            self.toast = Some((msg, true, now, now + Duration::from_secs(6)));
                        }
                        EmbeddedPlayerStatus::Disconnected => {
                            self.spotify_auth_in_progress = false;
                            if matches!(prev, EmbeddedPlayerStatus::Connected(_)) {
                                self.refresh_spotify_devices();
                            }
                        }
                    }
                }
                UiMsg::SoloistStatus(st) => {
                    let prev = std::mem::replace(&mut self.soloist_status, st.clone());
                    let now = Instant::now();
                    match st {
                        SoloistStatus::Downloading => {
                            self.toast = Some((
                                "正在從 Spotify 官方下載 Soloist 無損音訊引擎…".to_string(),
                                false,
                                now,
                                now + Duration::from_secs(6),
                            ));
                        }
                        SoloistStatus::WaitingPair => {
                            if !matches!(prev, SoloistStatus::WaitingPair | SoloistStatus::Ready) {
                                self.toast = Some((
                                    "Soloist 已啟動！請在手機／網頁 Spotify 點選裝置「Nyx Soloist」完成一次性配對"
                                        .to_string(),
                                    false,
                                    now,
                                    now + Duration::from_secs(8),
                                ));
                            }
                            self.refresh_spotify_devices();
                        }
                        SoloistStatus::Ready => {
                            self.soloist_key_edit_open = false;
                            if !matches!(prev, SoloistStatus::Ready) {
                                self.toast = Some((
                                    "Spotify Soloist 無損引擎「Nyx Soloist」已就緒，可直接出聲播放！"
                                        .to_string(),
                                    false,
                                    now,
                                    now + Duration::from_secs(4),
                                ));
                            }
                            self.refresh_spotify_devices();
                        }
                        SoloistStatus::Error(msg) => {
                            self.toast = Some((msg, true, now, now + Duration::from_secs(7)));
                        }
                        SoloistStatus::Stopped | SoloistStatus::NotConfigured | SoloistStatus::Starting => {}
                    }
                }
                UiMsg::DetailLoaded { gen, detail } => {
                    // Only the latest detail request may apply, and only
                    // while the user is still on that detail page; a stale
                    // completion must not yank navigation back here.
                    if gen == self.detail_gen {
                        self.loading_text = None;
                        if self.active_view == ActiveView::Detail {
                            self.detail = Some(detail);
                        }
                    }
                }
                UiMsg::ArtistLoaded { gen, artist } => {
                    if gen == self.artist_gen {
                        self.loading_text = None;
                        if self.active_view == ActiveView::Artist {
                            self.artist_detail = Some(artist);
                        }
                    }
                }
                UiMsg::LyricsLoaded {
                    gen,
                    is_final,
                    song_id,
                    lines,
                    lyrics_source,
                    translation_source,
                } => {
                    if gen == self.lyrics_gen && song_id == self.lyrics_song_id {
                        let same_count =
                            !self.lyrics_lines.is_empty() && self.lyrics_lines.len() == lines.len();
                        if !same_count {
                            self.lyric_focus_springs = vec![Spring1D::settled(0.0); lines.len()];
                            self.lyric_blur_springs = vec![Spring1D::settled(2.2); lines.len()];
                            if self.lyrics_lines.is_empty() {
                                self.lyrics_scroll_spring.snap(0.0);
                                self.lyrics_scroll_initialized = false;
                            }
                            self.hovered_lyric_idx = None;
                        }
                        self.lyrics_lines = lines;
                        self.lyrics_source = lyrics_source;
                        self.translation_source = translation_source;
                        // Partial (progress) results keep the loading flag
                        // until the final result for this generation lands.
                        if is_final {
                            self.lyrics_loading = false;
                        }
                        self.clear_blur_lyrics_flag = true;
                    }
                }
                UiMsg::SongRatingLoaded {
                    song_id,
                    loved,
                    toggle_seq,
                    epoch,
                } => {
                    // Drop results from before a platform switch/logout, and
                    // fetches that started before a newer local toggle.
                    let local_seq = self
                        .loved_local_seq
                        .get(&song_id)
                        .copied()
                        .unwrap_or(0);
                    if epoch == self.loved_epoch && local_seq <= toggle_seq {
                        if loved {
                            self.loved_ids.insert(song_id.clone());
                        } else {
                            self.loved_ids.remove(&song_id);
                        }
                        if song_id == self.loved_song_id {
                            self.is_loved = loved;
                        }
                    }
                }
                UiMsg::TrackRatingUpdated {
                    song_id,
                    catalog_id,
                    loved,
                    toggle_seq,
                    epoch,
                } => {
                    // Rollback of a failed toggle: only apply if no newer
                    // local toggle for this song has superseded it.
                    let local_seq = [&song_id, &catalog_id]
                        .iter()
                        .filter_map(|k| self.loved_local_seq.get(*k).copied())
                        .max()
                        .unwrap_or(0);
                    if epoch != self.loved_epoch || local_seq > toggle_seq {
                        continue;
                    }
                    for k in [&song_id, &catalog_id] {
                        if !k.is_empty() {
                            if loved {
                                self.loved_ids.insert(k.clone());
                            } else {
                                self.loved_ids.remove(k);
                            }
                        }
                    }
                    let is_curr = self.snap.now_playing.as_ref().is_some_and(|np| {
                        let np_eff = np.effective_id();
                        (!song_id.is_empty() && (np_eff == song_id || np.id == song_id))
                            || (!catalog_id.is_empty()
                                && (np_eff == catalog_id || np.catalog_id == catalog_id))
                    });
                    if is_curr {
                        self.is_loved = loved;
                    }
                }
                UiMsg::PlaylistCreated { platform, card } => {
                    // Route to the platform the playlist was created on, even
                    // if the user switched platforms while it was in flight.
                    if platform == ActivePlatform::Spotify && !spotify_api::is_authorized() {
                        continue;
                    }
                    let list = if platform == self.active_platform {
                        &mut self.playlists
                    } else {
                        match platform {
                            ActivePlatform::AppleMusic => &mut self.apple_cache.playlists,
                            ActivePlatform::Spotify => &mut self.spotify_cache.playlists,
                        }
                    };
                    if !list.iter().any(|c| c.id == card.id) {
                        list.insert(0, card);
                    }
                }
                UiMsg::ContentLoadFailed { platform, message } => {
                    // Keep whatever content is already shown; only surface
                    // the failure and clear the loading flag.
                    if platform == self.active_platform {
                        self.loading_text = None;
                        let now = Instant::now();
                        self.toast = Some((
                            message,
                            true,
                            now,
                            now + Duration::from_secs(5),
                        ));
                    }
                }
                UiMsg::ArtDecoded(d) => {
                    self.art_failed_at.remove(&d.url);
                    self.pending_gpu_art.push(d);
                }
                UiMsg::ArtDecodeFailed(url) => {
                    self.art_decode_requested.remove(&url);
                    self.art_failed_at.insert(url, Instant::now());
                }
                UiMsg::ProfileSynced => {
                    let av = am_api::get_auth_snapshot().user_avatar;
                    if !av.is_empty() {
                        self.ensure_art_loaded(&av);
                    }
                }
                UiMsg::FontsReady => {
                    self.reload_fonts_flag = true;
                }
                UiMsg::AppleAuthDone(res) => {
                    self.apple_auth_in_progress = false;
                    match res {
                        Ok(auth) => {
                            self.apple_token_input.clear();
                            self.apple_manual_token_open = false;
                            if self.focused_input == InputField::AppleToken {
                                self.focused_input = InputField::None;
                            }
                            if !auth.user_avatar.is_empty() {
                                self.ensure_art_loaded(&auth.user_avatar);
                            }
                            let sf = auth.storefront.to_ascii_uppercase();
                            let who = if auth.user_name.is_empty() {
                                format!("地區：{sf}")
                            } else {
                                format!("{}（{sf}）", auth.user_name)
                            };
                            let now = Instant::now();
                            self.toast = Some((
                                format!("已登入 Apple Music：{who}"),
                                false,
                                now,
                                now + Duration::from_secs(4),
                            ));
                            self.apple_cache.loaded = false;
                            if self.active_platform == ActivePlatform::AppleMusic {
                                self.loading_text = Some("正在從 Apple Music 同步曲庫…".to_string());
                                self.load_home();
                                self.load_library();
                            }
                        }
                        Err(e) => {
                            let now = Instant::now();
                            self.toast = Some((
                                e,
                                true,
                                now,
                                now + Duration::from_secs(4),
                            ));
                        }
                    }
                }
                UiMsg::UpdateChecked { silent, result } => match result {
                    Ok(UpdateCheckResult::Available(info)) => {
                        let ver = info.version.clone();
                        self.update_status = UpdateStatus::Available(info);
                        let now = Instant::now();
                        self.toast = Some((
                            format!("發現新版本 v{ver}，可至「外觀與設定」一鍵更新"),
                            false,
                            now,
                            now + Duration::from_secs(5),
                        ));
                    }
                    Ok(UpdateCheckResult::UpToDate { latest_tag, .. }) => {
                        self.update_status = UpdateStatus::UpToDate(latest_tag.clone());
                        if !silent {
                            let now = Instant::now();
                            self.toast = Some((
                                format!("目前已是最新版本（v{}）", updater::CURRENT_VERSION),
                                false,
                                now,
                                now + Duration::from_secs(3),
                            ));
                        }
                    }
                    Err(e) => {
                        self.update_status = UpdateStatus::Error(e.clone());
                        if !silent {
                            let now = Instant::now();
                            self.toast = Some((
                                e,
                                true,
                                now,
                                now + Duration::from_secs(4),
                            ));
                        }
                    }
                },
                UiMsg::UpdateProgress(p) => {
                    if let UpdateStatus::Downloading(ref info, _) = self.update_status {
                        let info_c = info.clone();
                        self.update_status = UpdateStatus::Downloading(info_c, p);
                    }
                }
                UiMsg::UpdateReadyToRestart => {
                    self.request_quit_for_update = true;
                }
                UiMsg::UpdateFailed(e) => {
                    self.update_status = UpdateStatus::Error(e.clone());
                    let now = Instant::now();
                    self.toast = Some((e, true, now, now + Duration::from_secs(5)));
                }
                UiMsg::SpotifyError(e) => {
                    self.spotify_error = Some(e.clone());
                    if self.active_platform == ActivePlatform::Spotify {
                        self.loading_text = None;
                    }
                    let now = Instant::now();
                    self.toast = Some((e, true, now, now + Duration::from_secs(5)));
                }
                UiMsg::Toast { text, is_error } => {
                    let now = Instant::now();
                    if is_error {
                        self.loading_text = None;
                    }
                    self.toast = Some((text, is_error, now, now + Duration::from_secs(4)));
                }
            }
        }

        let now = Instant::now();
        if let Some((_, _, _, until)) = self.toast {
            if now >= until {
                self.toast = None;
                dirty = true;
            }
        }

        if self.active_platform == ActivePlatform::AppleMusic
            && now.duration_since(self.last_poll_at) >= Duration::from_millis(60)
        {
            self.last_poll_at = now;
            let fresh = am_agent::get_snapshot();
            let prev_id = self
                .snap
                .now_playing
                .as_ref()
                .map(|t| t.effective_id().to_string())
                .unwrap_or_default();
            let next_id = fresh
                .now_playing
                .as_ref()
                .map(|t| t.effective_id().to_string())
                .unwrap_or_default();

            let est_pos = self.smooth_position_sec();
            let track_changed = prev_id != next_id;
            let state_changed = fresh.connected != self.snap.connected
                || fresh.playing != self.snap.playing
                || fresh.shuffle_mode != self.snap.shuffle_mode
                || fresh.repeat_mode != self.snap.repeat_mode
                || fresh.audio_format != self.snap.audio_format
                || track_changed
                || fresh.queue.len() != self.snap.queue.len();
            let dragging_seek = matches!(self.drag_target, DragTarget::DockSeek | DragTarget::CinemaSeek);
            let dragging_vol = matches!(self.drag_target, DragTarget::DockVol | DragTarget::CinemaVol);
            let in_seek_hold = self.seek_hold_until.is_some_and(|until| now < until);
            let vol_changed = !dragging_vol && (fresh.volume - self.snap.volume).abs() > 0.01;
            let agent_pos_moved = (fresh.position_sec - self.last_agent_pos_sec).abs() > 0.005;

            if state_changed || vol_changed || agent_pos_moved {
                let keep_shuffle = self.snap.shuffle_mode;
                let keep_repeat = self.snap.repeat_mode;
                let keep_vol = self.snap.volume;
                let keep_pos = self.snap.position_sec;
                let keep_synced = self.snap_synced_at;
                let agent_pos = fresh.position_sec;
                self.snap = fresh;
                if self
                    .shuffle_repeat_hold_until
                    .is_some_and(|until| now < until)
                {
                    self.snap.shuffle_mode = keep_shuffle;
                    self.snap.repeat_mode = keep_repeat;
                }
                if dragging_vol {
                    self.snap.volume = keep_vol;
                }
                if dragging_seek || (in_seek_hold && !track_changed) {
                    self.snap.position_sec = keep_pos;
                    self.snap_synced_at = keep_synced;
                } else if track_changed || state_changed {
                    self.snap_synced_at = now;
                    self.last_agent_pos_sec = agent_pos;
                } else if agent_pos_moved {
                    self.last_agent_pos_sec = agent_pos;
                    if self.snap.playing {
                        let drift = agent_pos - est_pos;
                        if drift.abs() > 0.45 {
                            self.snap.position_sec = agent_pos;
                            self.snap_synced_at = now;
                        } else if drift > 0.0 {
                            self.snap.position_sec = est_pos + drift * 0.35;
                            self.snap_synced_at = now;
                        } else if drift < -0.18 {
                            self.snap.position_sec = est_pos + drift * 0.12;
                            self.snap_synced_at = now;
                        } else {
                            self.snap.position_sec = est_pos;
                            self.snap_synced_at = now;
                        }
                    } else {
                        self.snap.position_sec = agent_pos;
                        self.snap_synced_at = now;
                    }
                } else {
                    self.snap.position_sec = keep_pos;
                    self.snap_synced_at = keep_synced;
                }
                dirty = true;
            }

            if !next_id.is_empty() && next_id != self.lyrics_song_id {
                let (cat_id, title, artist, dur_ms) = self
                    .snap
                    .now_playing
                    .as_ref()
                    .map(|t| {
                        let c = if !t.catalog_id.is_empty() {
                            t.catalog_id.clone()
                        } else {
                            t.id.clone()
                        };
                        let d = if t.duration_ms > 0 {
                            t.duration_ms
                        } else {
                            (self.snap.duration_sec * 1000.0).round() as u64
                        };
                        (c, t.title.clone(), t.artist.clone(), d)
                    })
                    .unwrap_or_default();
                self.fetch_lyrics(next_id.clone(), cat_id.clone(), title, artist, dur_ms);
                self.fetch_song_rating(next_id.clone(), cat_id);
                dirty = true;
            }

            crate::sound_check::update_state(
                &next_id,
                self.snap.playing,
                self.snap.volume,
                self.snap.agent_pid,
                crate::sound_check::SoundCheckTarget::AppleMusic,
            );
            self.sync_discord_rpc(false);
        } else if self.active_platform == ActivePlatform::Spotify
            && spotify_api::is_authorized()
            && now.duration_since(self.last_sp_poll_at)
                >= if spotify_soloist::is_ready() {
                    Duration::from_secs(12)
                } else {
                    Duration::from_millis(2000)
                }
        {
            self.last_sp_poll_at = now;
            self.poll_spotify_playback_now();
        }

        dirty
    }

    /// Advances all 240Hz springs, Continuity FLIP tracks, dynamic colors, and scroll physics.
    /// Returns `true` if another VSync frame should be rendered immediately (0% idle CPU when false!).
    pub fn step_animations(&mut self) -> bool {
        let now = Instant::now();
        let raw_dt = now.duration_since(self.last_frame_at).as_secs_f32();
        let dt = if raw_dt < 0.0005 {
            0.0
        } else {
            self.last_frame_at = now;
            raw_dt.min(0.033)
        };

        let mut active = false;

        self.imm_anim = self.imm_track.sample(now);
        if self.imm_track.is_active(now) {
            active = true;
        }
        self.cinema_anim = self.cinema_track.sample(now);
        if self.cinema_track.is_active(now) {
            active = true;
        }
        self.cinema_collapse_anim = self.cinema_collapse_track.sample(now);
        if self.cinema_collapse_track.is_active(now) {
            active = true;
        }
        self.imm_tab_pill_anim = self.imm_tab_pill_track.sample(now);
        if self.imm_tab_pill_track.is_active(now) {
            active = true;
        }
        self.page_trans_anim = self.page_trans_track.sample(now);
        if self.page_trans_track.is_active(now) {
            active = true;
        }
        if let Some(ref f) = self.artwork_flight {
            if f.track.is_active(now) {
                active = true;
            } else {
                self.artwork_flight = None;
            }
        }

        // Smooth dynamic jewel accent lerp
        let (ink_u32, solid_u32, orb2_u32) = self.target_palette();
        let ink_t = rgb_u32_to_f32(ink_u32);
        let solid_t = rgb_u32_to_f32(solid_u32);
        let orb2_t = rgb_u32_to_f32(orb2_u32);
        let c_step = 1.0 - (-6.5 * dt).exp();
        for i in 0..3 {
            if (self.accent_ink_cur[i] - ink_t[i]).abs() > 0.002 {
                self.accent_ink_cur[i] += (ink_t[i] - self.accent_ink_cur[i]) * c_step;
                active = true;
            } else {
                self.accent_ink_cur[i] = ink_t[i];
            }
            if (self.accent_solid_cur[i] - solid_t[i]).abs() > 0.002 {
                self.accent_solid_cur[i] += (solid_t[i] - self.accent_solid_cur[i]) * c_step;
                active = true;
            } else {
                self.accent_solid_cur[i] = solid_t[i];
            }
            if (self.orb2_cur[i] - orb2_t[i]).abs() > 0.002 {
                self.orb2_cur[i] += (orb2_t[i] - self.orb2_cur[i]) * c_step;
                active = true;
            } else {
                self.orb2_cur[i] = orb2_t[i];
            }
        }

        // Living FP16 aurora phase + smooth 240Hz playback clock
        if self.snap.playing {
            if self.settings.ambient_glow && self.settings.fluid_motion {
                self.fluid_phase = (self.fluid_phase + dt * 0.42) % (std::f32::consts::TAU * 8.0);
            }
            active = true;
        }

        let speed = self.settings.anim_speed;
        let dt_spring = if speed <= 0.01 {
            1.0
        } else {
            (dt * speed.clamp(0.4, 2.5)).min(0.08)
        };
        let dt_scroll = if speed <= 0.01 {
            1.0
        } else {
            (dt * speed.clamp(0.65, 2.2)).min(0.08)
        };

        // Smooth 240Hz wheel scroll springs
        if self.page_scroll.step(dt_scroll, SPRING_PAGE_SCROLL, 0.25, 1.0) {
            active = true;
        }
        if self.sidebar_scroll.step(dt_scroll, SPRING_PAGE_SCROLL, 0.25, 1.0) {
            active = true;
        }
        if self.queue_scroll.step(dt_scroll, SPRING_PAGE_SCROLL, 0.25, 1.0) {
            active = true;
        }

        // Tactile Play/Pause press spring
        self.play_press_spring
            .set_target(if self.play_pressed { 0.92 } else { 1.0 });
        let pp = if self.play_pressed {
            SPRING_PRESS_IN
        } else {
            SPRING_PRESS_OUT
        };
        if self.play_press_spring.step(dt_spring, pp, 0.001, 0.005) {
            active = true;
        }

        // AM-Light second-order Spring1D per-line lyrics focus & true Gaussian blur springs
        if (self.imm_anim > 0.05 || self.cinema_anim > 0.05) && !self.lyrics_lines.is_empty() {
            let n = self.lyrics_lines.len();
            if self.lyric_focus_springs.len() != n {
                self.lyric_focus_springs = vec![Spring1D::settled(0.0); n];
                self.lyric_blur_springs = vec![Spring1D::settled(2.2); n];
            }
            let active_idx = self.current_active_lyric_idx();
            let hov = self.hovered_lyric_idx;
            for i in 0..n {
                let is_act = active_idx == Some(i);
                let is_hov = hov == Some(i);
                let dist = active_idx.map(|a| a.abs_diff(i)).unwrap_or(99);
                self.lyric_focus_springs[i].set_target(if is_act { 1.0 } else { 0.0 });
                let t_blur = if is_act || is_hov {
                    0.0
                } else {
                    match dist {
                        1 => 1.5,
                        2 => 2.5,
                        3 => 3.5,
                        _ => 4.5,
                    }
                };
                self.lyric_blur_springs[i].set_target(t_blur);
                if self.lyric_focus_springs[i].step(dt_spring, SPRING_LYRIC_FOCUS, 0.002, 0.01) {
                    active = true;
                }
                if self.lyric_blur_springs[i].step(dt_spring, SPRING_LYRIC_BLUR, 0.02, 0.05) {
                    active = true;
                }
            }
            if self.lyrics_scroll_spring.step(dt_scroll, SPRING_LYRIC_SCROLL, 0.25, 1.0) {
                active = true;
            }
        }

        if let Some((_, _, started, until)) = self.toast {
            if now.duration_since(started).as_secs_f32() < 0.35
                || until.saturating_duration_since(now).as_secs_f32() < 0.35
            {
                active = true;
            }
        }
        if let Some(ref m) = self.track_menu {
            if now.duration_since(m.opened_at).as_secs_f32() < 0.24 {
                active = true;
            }
        }
        if let Some(ref m) = self.create_playlist_modal {
            if now.duration_since(m.opened_at).as_secs_f32() < 0.24 {
                active = true;
            }
        }

        active
    }

    // ---- Navigation & Continuity Transitions ----

    #[inline]
    pub fn anim_dur(&self, base_s: f32) -> f32 {
        let spd = self.settings.anim_speed;
        if spd <= 0.01 {
            0.001
        } else {
            (base_s / spd.clamp(0.4, 2.5)).max(0.02)
        }
    }

    /// Returns the currently highlighted text slice (UTF-16 accurate) or active input text when selected.
    pub fn selected_text_string(&self) -> Option<String> {
        if let Some(ref sel) = self.text_selection {
            let lo = sel.anchor.min(sel.caret);
            let hi = sel.anchor.max(sel.caret);
            if hi > lo {
                let u16s: Vec<u16> = sel.text.encode_utf16().collect();
                let hi_c = hi.min(u16s.len());
                let lo_c = lo.min(hi_c);
                if hi_c > lo_c {
                    return Some(String::from_utf16_lossy(&u16s[lo_c..hi_c]));
                }
            }
        }
        if self.input_all_selected {
            let s = match self.focused_input {
                InputField::Search => self.search_query.as_str(),
                InputField::DisplayName => self.display_name_input.as_str(),
                InputField::AvatarUrl => self.avatar_url_input.as_str(),
                InputField::NewPlaylistName => self.new_playlist_input.as_str(),
                InputField::SpotifyClientId => self.spotify_client_id_input.as_str(),
                InputField::AppleToken => self.apple_token_input.as_str(),
                InputField::None => "",
            };
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
        None
    }

    pub fn trigger_page_transition(&mut self, dir: PageTransitionDir, dur_s: f32) {
        let now = Instant::now();
        self.need_stage_snapshot = true;
        self.page_trans_dir = dir;
        self.page_trans_track = AnimTrack::settled(0.0, now);
        self.page_trans_track
            .set_target(1.0, self.anim_dur(dur_s), EaseKind::NyxSpring, now);
        self.page_trans_anim = 0.0;
    }

    pub fn navigate_to(&mut self, view: ActiveView) {
        self.text_selection = None;
        let dir = if matches!(view, ActiveView::Detail | ActiveView::Artist) {
            PageTransitionDir::Forward
        } else {
            PageTransitionDir::Tab
        };
        if self.active_view != view {
            if !self.immersive_open && !self.cinema_mode {
                self.trigger_page_transition(dir, if dir == PageTransitionDir::Forward { 0.40 } else { 0.30 });
            }
            self.nav_history.push(self.active_view);
            self.nav_scroll_history.push(self.page_scroll.pos);
            if self.nav_history.len() > 24 {
                self.nav_history.remove(0);
                self.nav_scroll_history.remove(0);
            }
            self.active_view = view;
            self.page_scroll.snap(0.0);
        }
        if self.immersive_open || self.cinema_mode {
            self.set_immersive(false);
        }
        self.focused_input = InputField::None;
        self.input_all_selected = false;
    }

    pub fn navigate_back(&mut self) {
        let Some(prev) = self.nav_history.pop() else {
            return;
        };
        self.text_selection = None;
        let prev_scroll = self.nav_scroll_history.pop().unwrap_or(0.0);
        let leaving_detail = self.active_view == ActiveView::Detail;

        // Launch reverse 1:1 Shared-Element FLIP from Detail Hero -> Origin Card!
        if leaving_detail && self.settings.anim_speed > 0.01 {
            if let (Some(from_rect), Some(ref detail)) = (self.rect_detail_hero, &self.detail) {
                let target_key = self.detail_source_card_key.clone().filter(|k| self.card_rects.contains_key(k));
                if let Some(key) = target_key {
                    let now = Instant::now();
                    let to_r = if key.starts_with("sb:") { 6.0 } else { 10.0 };
                    let dur = self.anim_dur(0.40);
                    self.artwork_flight = Some(ArtworkFlight {
                        from_rect,
                        from_radius: 16.0,
                        to_radius: to_r,
                        artwork_url: detail.artwork.clone(),
                        target: FlightTarget::Card(key),
                        track: {
                            let mut t = AnimTrack::settled(0.0, now);
                            t.set_target(1.0, dur, EaseKind::NyxSpring, now);
                            t
                        },
                    });
                }
            }
        }

        self.trigger_page_transition(PageTransitionDir::Back, 0.38);
        self.active_view = prev;
        self.page_scroll.snap(prev_scroll);
        self.focused_input = InputField::None;
        self.input_all_selected = false;
    }

    pub fn set_immersive(&mut self, open: bool) {
        let now = Instant::now();
        if open == self.immersive_open && !self.cinema_mode {
            return;
        }
        self.text_selection = None;
        let art_url = self.current_art_url();
        let d_imm = self.anim_dur(0.42);
        let d_cin = self.anim_dur(0.38);
        if open {
            if !art_url.is_empty() && self.settings.anim_speed > 0.01 {
                if let Some(from) = self.rect_dock_cover {
                    let df = self.anim_dur(0.44);
                    self.artwork_flight = Some(ArtworkFlight {
                        from_rect: from,
                        from_radius: 9.0,
                        to_radius: 18.0,
                        artwork_url: art_url,
                        target: FlightTarget::ImmersiveCover,
                        track: {
                            let mut t = AnimTrack::settled(0.0, now);
                            t.set_target(1.0, df, EaseKind::NyxSpring, now);
                            t
                        },
                    });
                }
            }
            self.immersive_open = true;
            self.cinema_mode = false;
            self.imm_track.set_target(1.0, d_imm, EaseKind::NyxSpring, now);
            self.cinema_track.set_target(0.0, d_cin, EaseKind::NyxSpring, now);
        } else {
            let from = if self.cinema_mode {
                self.rect_cin_cover.or(self.rect_imm_cover)
            } else {
                self.rect_imm_cover
            };
            if !art_url.is_empty() && self.settings.anim_speed > 0.01 {
                if let Some(fr) = from {
                    let df = self.anim_dur(0.42);
                    self.artwork_flight = Some(ArtworkFlight {
                        from_rect: fr,
                        from_radius: if self.cinema_mode { 16.0 } else { 18.0 },
                        to_radius: 9.0,
                        artwork_url: art_url,
                        target: FlightTarget::DockCover,
                        track: {
                            let mut t = AnimTrack::settled(0.0, now);
                            t.set_target(1.0, df, EaseKind::NyxSpring, now);
                            t
                        },
                    });
                }
            }
            self.immersive_open = false;
            self.cinema_mode = false;
            self.imm_track.set_target(0.0, d_cin, EaseKind::NyxSpring, now);
            self.cinema_track.set_target(0.0, d_cin, EaseKind::NyxSpring, now);
        }
    }

    pub fn set_cinema(&mut self, open: bool) {
        let now = Instant::now();
        if open == self.cinema_mode {
            return;
        }
        self.text_selection = None;
        let art_url = self.current_art_url();
        if open {
            if !art_url.is_empty() && self.settings.anim_speed > 0.01 {
                let from = self.rect_imm_cover.or(self.rect_dock_cover);
                if let Some(fr) = from {
                    let df = self.anim_dur(0.48);
                    self.artwork_flight = Some(ArtworkFlight {
                        from_rect: fr,
                        from_radius: if self.immersive_open { 18.0 } else { 9.0 },
                        to_radius: 16.0,
                        artwork_url: art_url,
                        target: FlightTarget::CinemaCover,
                        track: {
                            let mut t = AnimTrack::settled(0.0, now);
                            t.set_target(1.0, df, EaseKind::NyxSpring, now);
                            t
                        },
                    });
                }
            }
            self.immersive_open = true;
            self.cinema_mode = true;
            let d1 = self.anim_dur(0.36);
            let d2 = self.anim_dur(0.46);
            self.imm_track.set_target(1.0, d1, EaseKind::NyxSpring, now);
            self.cinema_track.set_target(1.0, d2, EaseKind::NyxSpring, now);
            self.audio_device = win_audio::get_default_output_device();
        } else {
            if !art_url.is_empty() && self.settings.anim_speed > 0.01 {
                if let Some(fr) = self.rect_cin_cover {
                    let df = self.anim_dur(0.44);
                    self.artwork_flight = Some(ArtworkFlight {
                        from_rect: fr,
                        from_radius: 16.0,
                        to_radius: 18.0,
                        artwork_url: art_url,
                        target: FlightTarget::ImmersiveCover,
                        track: {
                            let mut t = AnimTrack::settled(0.0, now);
                            t.set_target(1.0, df, EaseKind::NyxSpring, now);
                            t
                        },
                    });
                }
            }
            self.cinema_mode = false;
            let d2 = self.anim_dur(0.42);
            self.cinema_track.set_target(0.0, d2, EaseKind::NyxSpring, now);
        }
    }

    pub fn set_immersive_tab(&mut self, tab: ImmersiveTab) {
        let now = Instant::now();
        self.immersive_tab = tab;
        let target = if tab == ImmersiveTab::Queue { 1.0 } else { 0.0 };
        let dur = self.anim_dur(0.36);
        self.imm_tab_pill_track
            .set_target(target, dur, EaseKind::PillSpring, now);
    }

    pub fn toggle_cinema_panel(&mut self, tab: ImmersiveTab) {
        let now = Instant::now();
        if !self.cinema_right_collapsed && self.immersive_tab == tab {
            self.cinema_right_collapsed = true;
            let dur = self.anim_dur(0.44);
            self.cinema_collapse_track
                .set_target(1.0, dur, EaseKind::NyxSpring, now);
        } else {
            self.set_immersive_tab(tab);
            if self.cinema_right_collapsed {
                self.cinema_right_collapsed = false;
                let dur = self.anim_dur(0.44);
                self.cinema_collapse_track
                    .set_target(0.0, dur, EaseKind::NyxSpring, now);
            }
        }
    }

    // ---- Sliders & Lyrics Scrollbar (SetCapture 240Hz Dragging) ----

    pub fn apply_slider(&mut self, target: DragTarget, mouse_x: f32, mouse_y: f32) {
        if target == DragTarget::LyricsScroll {
            let Some(r) = self.rect_lyrics_track else {
                return;
            };
            if r.h <= 1.0 || self.lyrics_scroll_max <= 0.0 {
                return;
            }
            let frac = ((mouse_y - r.y) / r.h).clamp(0.0, 1.0);
            let next = frac * self.lyrics_scroll_max;
            self.lyrics_scroll_spring.snap(next);
            self.lyrics_scroll_initialized = true;
            self.manual_lyrics_scroll_until = Some(Instant::now() + Duration::from_secs(5));
            return;
        }
        let rect = match target {
            DragTarget::DockSeek => self.rect_dock_seek,
            DragTarget::DockVol => self.rect_dock_vol,
            DragTarget::CinemaSeek => self.rect_cin_seek,
            DragTarget::CinemaVol => self.rect_cin_vol,
            DragTarget::LyricsScroll | DragTarget::None => None,
        };
        let Some(r) = rect else { return; };
        if r.w <= 1.0 {
            return;
        }
        let frac = ((mouse_x - r.x) / r.w).clamp(0.0, 1.0) as f64;
        match target {
            DragTarget::DockSeek | DragTarget::CinemaSeek => {
                if self.snap.duration_sec > 0.0 {
                    self.scrub_preview_sec = Some(self.snap.duration_sec * frac);
                    self.manual_lyrics_scroll_until = None;
                }
            }
            DragTarget::DockVol | DragTarget::CinemaVol => {
                self.snap.volume = frac;
                self.settings.volume = frac;
                let now = Instant::now();
                if now.duration_since(self.last_vol_ipc_at) >= Duration::from_millis(35) {
                    self.last_vol_ipc_at = now;
                    self.send_control("volume", Some(frac));
                }
            }
            DragTarget::LyricsScroll | DragTarget::None => {}
        }
    }

    pub fn finish_drag(&mut self) {
        let target = self.drag_target;
        self.drag_target = DragTarget::None;
        match target {
            DragTarget::DockSeek | DragTarget::CinemaSeek => {
                if let Some(sec) = self.scrub_preview_sec.take() {
                    let now = Instant::now();
                    self.manual_lyrics_scroll_until = None;
                    self.snap.position_sec = sec;
                    self.snap_synced_at = now;
                    self.last_agent_pos_sec = sec;
                    self.seek_hold_until = Some(now + Duration::from_millis(450));
                    self.send_control("seek", Some(sec));
                }
            }
            DragTarget::DockVol | DragTarget::CinemaVol => {
                self.last_vol_ipc_at = Instant::now();
                self.settings.volume = self.snap.volume.clamp(0.0, 1.0);
                self.save_settings();
                self.send_control("volume", Some(self.snap.volume));
            }
            DragTarget::LyricsScroll => {
                self.manual_lyrics_scroll_until = Some(Instant::now() + Duration::from_secs(4));
            }
            DragTarget::None => {}
        }
    }

    // ---- Dual-Platform Switcher (Apple Music <-> Spotify) ----

    pub fn switch_platform(&mut self, target: ActivePlatform) {
        if self.active_platform == target {
            return;
        }
        // Save outgoing platform cache
        let outgoing = PlatformCache {
            shelves: std::mem::take(&mut self.shelves),
            top_albums: std::mem::take(&mut self.top_albums),
            top_playlists: std::mem::take(&mut self.top_playlists),
            top_songs: std::mem::take(&mut self.top_songs),
            playlists: std::mem::take(&mut self.playlists),
            lib_albums: std::mem::take(&mut self.lib_albums),
            lib_songs: std::mem::take(&mut self.lib_songs),
            recent_tracks: std::mem::take(&mut self.recent_tracks),
            loaded: match self.active_platform {
                ActivePlatform::AppleMusic => self.apple_cache.loaded,
                ActivePlatform::Spotify => self.spotify_cache.loaded,
            },
        };
        match self.active_platform {
            ActivePlatform::AppleMusic => self.apple_cache = outgoing,
            ActivePlatform::Spotify => self.spotify_cache = outgoing,
        }

        // Swap in target platform cache
        let incoming = match target {
            ActivePlatform::AppleMusic => std::mem::take(&mut self.apple_cache),
            ActivePlatform::Spotify => std::mem::take(&mut self.spotify_cache),
        };
        let was_loaded = incoming.loaded;
        self.shelves = incoming.shelves;
        self.top_albums = incoming.top_albums;
        self.top_playlists = incoming.top_playlists;
        self.top_songs = incoming.top_songs;
        self.playlists = incoming.playlists;
        self.lib_albums = incoming.lib_albums;
        self.lib_songs = incoming.lib_songs;
        self.recent_tracks = incoming.recent_tracks;
        match target {
            ActivePlatform::AppleMusic => self.apple_cache.loaded = was_loaded,
            ActivePlatform::Spotify => self.spotify_cache.loaded = was_loaded,
        }

        self.active_platform = target;
        self.settings.active_platform = match target {
            ActivePlatform::AppleMusic => "apple".to_string(),
            ActivePlatform::Spotify => "spotify".to_string(),
        };
        self.save_settings();

        self.nav_history.clear();
        self.nav_scroll_history.clear();
        self.detail = None;
        self.artist_detail = None;
        self.track_menu = None;
        self.create_playlist_modal = None;
        // Loved/lyrics state belongs to the outgoing platform's track;
        // don't let it bleed into the incoming platform.
        self.loved_song_id.clear();
        self.is_loved = false;
        self.loved_epoch += 1;
        self.lyrics_loading = false;
        self.lyric_focus_springs.clear();
        self.lyric_blur_springs.clear();
        self.hovered_lyric_idx = None;
        self.spotify_device_menu_open = false;
        self.search_songs.clear();
        self.search_artists.clear();
        self.search_albums.clear();
        self.search_playlists.clear();
        self.search_term_shown.clear();
        self.active_view = ActiveView::Home;
        self.detail_gen += 1;
        self.artist_gen += 1;
        self.search_gen += 1;
        self.lyrics_gen += 1;
        self.page_scroll.snap(0.0);
        self.sidebar_scroll.snap(0.0);
        if self.immersive_open || self.cinema_mode {
            self.set_immersive(false);
        }
        self.trigger_page_transition(PageTransitionDir::Tab, 0.34);

        match target {
            ActivePlatform::AppleMusic => {
                self.snap = am_agent::get_snapshot();
                self.snap_synced_at = Instant::now();
                self.lyrics_song_id.clear();
                self.lyrics_lines.clear();
                self.lyrics_source.clear();
                self.translation_source.clear();
                if !was_loaded {
                    self.loading_text = Some("正在從 Apple Music 同步曲庫…".to_string());
                    self.load_home();
                    self.load_library();
                } else {
                    self.loading_text = None;
                }
            }
            ActivePlatform::Spotify => {
                let hydrated = if spotify_soloist::is_ready() {
                    Some(spotify_soloist::get_live_playback())
                } else if spotify_player::is_connected() {
                    Some(spotify_player::get_live_playback())
                } else {
                    None
                };
                self.lyrics_song_id.clear();
                self.lyrics_lines.clear();
                self.lyrics_source.clear();
                self.translation_source.clear();
                if let Some(sp) = hydrated.filter(|p| p.now_playing.is_some() || p.active) {
                    let now = Instant::now();
                    let sp_q = self.settings.spotify_audio_quality.as_str();
                    let sp_lossless = spotify_soloist::is_ready() && sp_q == "lossless";
                    self.snap = empty_playback_snap(sp.volume.clamp(0.0, 1.0));
                    self.snap.connected = sp.active;
                    self.snap.playing = sp.playing;
                    self.snap.position_sec = sp.position_sec;
                    self.snap.duration_sec = sp.duration_sec;
                    self.snap.shuffle_mode = if sp.shuffle { 1 } else { 0 };
                    self.snap.repeat_mode = sp.repeat_mode;
                    self.snap.audio_format = if sp.active {
                        Some(if spotify_soloist::is_ready() {
                            match sp_q {
                                "very-high" => "Ogg 320k".to_string(),
                                "high" => "Ogg 160k".to_string(),
                                "normal" => "Ogg 96k".to_string(),
                                _ => "Lossless".to_string(),
                            }
                        } else {
                            "Spotify".to_string()
                        })
                    } else {
                        None
                    };
                    self.snap.bit_depth = if sp.active && sp_lossless {
                        Some(24)
                    } else {
                        None
                    };
                    self.snap.sample_rate = if sp.active && sp_lossless {
                        Some(44100)
                    } else {
                        None
                    };
                    self.snap.queue = sp
                        .queue
                        .into_iter()
                        .enumerate()
                        .map(|(i, tr)| crate::am_agent::QueueTrackItem {
                            track: tr,
                            queue_index: i,
                            is_current: i == 0,
                        })
                        .collect();
                    let np_clone = sp.now_playing.clone();
                    self.snap.now_playing = sp.now_playing;
                    self.spotify_active_device = sp.device;
                    self.snap_synced_at = now;
                    self.last_agent_pos_sec = sp.position_sec;
                    if let Some(t) = np_clone {
                        let tid = t.effective_id().to_string();
                        if !tid.is_empty() {
                            if spotify_soloist::is_ready() {
                                crate::sound_check::update_state(
                                    &format!("sp:{tid}"),
                                    self.snap.playing,
                                    self.snap.volume,
                                    spotify_soloist::child_pid(),
                                    crate::sound_check::SoundCheckTarget::Spotify,
                                );
                            }
                            self.fetch_lyrics(
                                tid.clone(),
                                tid.clone(),
                                t.title,
                                t.artist,
                                t.duration_ms,
                            );
                            self.fetch_song_rating(tid, t.id);
                        }
                    }
                } else {
                    self.snap = empty_playback_snap(self.settings.volume.clamp(0.0, 1.0));
                    self.snap_synced_at = Instant::now();
                }
                if spotify_api::is_authorized() {
                    if !was_loaded {
                        self.loading_text = Some("正在從 Spotify 同步曲庫…".to_string());
                        self.load_home();
                        self.load_library();
                    } else {
                        self.loading_text = None;
                    }
                    self.poll_spotify_playback_now();
                    self.refresh_spotify_devices();
                } else {
                    self.loading_text = None;
                }
            }
        }
    }

    pub fn start_spotify_login(&mut self) {
        self.start_embedded_spotify();
    }

    pub fn check_for_updates(&mut self, silent: bool) {
        if matches!(
            self.update_status,
            UpdateStatus::Checking | UpdateStatus::Downloading(_, _)
        ) {
            return;
        }
        self.update_status = UpdateStatus::Checking;
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            if silent {
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
            let result = updater::check_for_updates().await;
            let _ = tx.send(UiMsg::UpdateChecked { silent, result });
        });
    }

    pub fn start_download_update(&mut self) {
        let info = match self.update_status.clone() {
            UpdateStatus::Available(i) => i,
            _ => return,
        };
        self.update_status = UpdateStatus::Downloading(info.clone(), 0.01);
        let now = Instant::now();
        self.toast = Some((
            format!("開始下載 v{}，完成後將自動重啟套用更新…", info.version),
            false,
            now,
            now + Duration::from_secs(4),
        ));
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let tx_p = tx.clone();
            match updater::download_and_prepare_update(info, move |frac| {
                let _ = tx_p.send(UiMsg::UpdateProgress(frac));
            })
            .await
            {
                Ok(()) => {
                    let _ = tx.send(UiMsg::UpdateReadyToRestart);
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::UpdateFailed(e));
                }
            }
        });
    }

    pub fn start_apple_webview_login(&mut self, clear_cookies: bool) {
        if self.apple_auth_in_progress || crate::apple_login::is_login_window_open() {
            return;
        }
        self.apple_auth_in_progress = true;
        let now = Instant::now();
        self.toast = Some((
            "正在開啟 Apple Music 官方登入視窗，完成登入後將自動關閉…".to_string(),
            false,
            now,
            now + Duration::from_secs(4),
        ));
        let tx = self.tx.clone();
        let rt = self.rt.clone();
        crate::apple_login::launch_login_window(clear_cookies, move |capture_res| match capture_res
        {
            Ok(payload) => {
                rt.spawn(async move {
                    let dev_opt = if payload.developer_token.is_empty() {
                        None
                    } else {
                        Some(payload.developer_token.as_str())
                    };
                    let sf_opt = if payload.storefront.is_empty() {
                        None
                    } else {
                        Some(payload.storefront.as_str())
                    };
                    let res = am_api::set_and_verify_credentials(
                        &payload.user_token,
                        dev_opt,
                        sf_opt,
                        None,
                        None,
                    )
                    .await;
                    let _ = tx.send(UiMsg::AppleAuthDone(res));
                });
            }
            Err(e) => {
                let _ = tx.send(UiMsg::AppleAuthDone(Err(e)));
            }
        });
    }

    pub fn submit_apple_manual_token(&mut self) {
        if self.apple_auth_in_progress {
            return;
        }
        let raw = self.apple_token_input.trim().to_string();
        if raw.len() < 16 {
            let now = Instant::now();
            self.toast = Some((
                "請貼上有效的 media-user-token（或含 media-user-token 的 Cookie）".to_string(),
                true,
                now,
                now + Duration::from_secs(4),
            ));
            return;
        }
        self.apple_auth_in_progress = true;
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let res = am_api::set_and_verify_credentials(&raw, None, None, None, None).await;
            let _ = tx.send(UiMsg::AppleAuthDone(res));
        });
    }

    pub fn logout_apple(&mut self) {
        am_api::clear_user_auth();
        self.apple_cache = PlatformCache::default();
        self.loved_ids.clear();
        if self.active_platform == ActivePlatform::AppleMusic {
            self.shelves.clear();
            self.top_albums.clear();
            self.top_playlists.clear();
            self.top_songs.clear();
            self.playlists.clear();
            self.lib_albums.clear();
            self.lib_songs.clear();
            self.recent_tracks.clear();
            self.loading_text = None;
        }
        let now = Instant::now();
        self.toast = Some((
            "已登出 Apple Music 帳戶".to_string(),
            false,
            now,
            now + Duration::from_secs(3),
        ));
    }

    pub fn auto_start_embedded_spotify(&mut self) {
        if !spotify_player::has_cached_credentials() {
            return;
        }
        let tx_st = self.tx.clone();
        let tx_pb = self.tx.clone();
        let seq_pb = Arc::clone(&self.sp_playback_seq);
        let norm = self.settings.sound_check;
        spotify_player::start_with_cached_credentials(
            self.rt.clone(),
            norm,
            move |st| {
                let _ = tx_st.send(UiMsg::SpotifyEngineStatus(st));
            },
            move |pb| {
                let gen = next_playback_seq(&seq_pb);
                let _ = tx_pb.send(UiMsg::SpotifyPlaybackLoaded { gen, state: pb });
            },
        );
    }

    pub fn start_embedded_spotify(&mut self) {
        let tx_st = self.tx.clone();
        let tx_pb = self.tx.clone();
        let seq_pb = Arc::clone(&self.sp_playback_seq);
        let norm = self.settings.sound_check;
        spotify_player::authorize_and_start(
            self.rt.clone(),
            norm,
            move |st| {
                let _ = tx_st.send(UiMsg::SpotifyEngineStatus(st));
            },
            move |pb| {
                let gen = next_playback_seq(&seq_pb);
                let _ = tx_pb.send(UiMsg::SpotifyPlaybackLoaded { gen, state: pb });
            },
        );
    }

    pub fn stop_embedded_spotify(&mut self) {
        spotify_player::shutdown();
        self.sp_engine_status = EmbeddedPlayerStatus::Disconnected;
        let now = Instant::now();
        self.toast = Some((
            "已停止內建 Spotify 音訊引擎".to_string(),
            false,
            now,
            now + Duration::from_secs(3),
        ));
        self.refresh_spotify_devices();
    }

    pub fn auto_start_soloist(&mut self) {
        if !spotify_soloist::has_api_key() {
            return;
        }
        let key = spotify_soloist::load_api_key();
        self.spotify_client_id_input = key.clone();
        self.launch_soloist_with_key(key);
    }

    pub fn start_soloist(&mut self) {
        let key = self.spotify_client_id_input.trim().to_string();
        let effective = if key.len() >= 12 {
            key
        } else {
            spotify_soloist::load_api_key()
        };
        if effective.len() < 12 {
            let now = Instant::now();
            self.toast = Some((
                "請先貼上有效的 Spotify Soloist API Key".to_string(),
                true,
                now,
                now + Duration::from_secs(4),
            ));
            return;
        }
        self.soloist_key_edit_open = false;
        self.focused_input = InputField::None;
        spotify_player::release_spirc_for_soloist();
        self.launch_soloist_with_key(effective);
    }

    fn launch_soloist_with_key(&mut self, key: String) {
        let tx_st = self.tx.clone();
        let tx_pb = self.tx.clone();
        let seq_pb = Arc::clone(&self.sp_playback_seq);
        let init_vol = self.settings.volume.clamp(0.0, 1.0);
        spotify_soloist::start(
            self.rt.clone(),
            key,
            init_vol,
            move |st| {
                let _ = tx_st.send(UiMsg::SoloistStatus(st));
            },
            move |pb| {
                let gen = next_playback_seq(&seq_pb);
                let _ = tx_pb.send(UiMsg::SpotifyPlaybackLoaded { gen, state: pb });
            },
        );
    }

    pub fn stop_soloist(&mut self) {
        spotify_soloist::shutdown();
        self.soloist_status = if spotify_soloist::has_api_key() {
            SoloistStatus::Stopped
        } else {
            SoloistStatus::NotConfigured
        };
        let now = Instant::now();
        self.toast = Some((
            "已停止 Spotify Soloist 音訊引擎".to_string(),
            false,
            now,
            now + Duration::from_secs(3),
        ));
        self.refresh_spotify_devices();
    }

    pub fn logout_spotify(&mut self) {
        // Invalidate every in-flight async result that could resurrect
        // Spotify state after the clear below: generation counters for
        // detail/artist/search/lyrics, playback sequence, loved epoch.
        // Home/library/device/playlist results are additionally dropped in
        // poll_updates while Spotify is unauthorized.
        self.detail_gen += 1;
        self.artist_gen += 1;
        self.search_gen += 1;
        self.lyrics_gen += 1;
        self.loved_epoch += 1;
        self.sp_playback_applied_seq = next_playback_seq(&self.sp_playback_seq);
        spotify_soloist::clear_user_session();
        spotify_player::disconnect_and_clear();
        self.sp_engine_status = EmbeddedPlayerStatus::Disconnected;
        self.soloist_status = if spotify_soloist::has_api_key() {
            SoloistStatus::Stopped
        } else {
            SoloistStatus::NotConfigured
        };
        self.spotify_auth_in_progress = false;
        spotify_api::logout();
        self.spotify_cache = PlatformCache::default();
        self.spotify_devices.clear();
        self.spotify_active_device = None;
        self.spotify_device_menu_open = false;
        self.spotify_error = None;
        // Loved ids from both platforms share one set; clearing it is the
        // only way to guarantee no Spotify loved state survives logout.
        // The current track's rating is re-fetched on next playback.
        self.loved_ids.clear();
        self.loved_local_seq.clear();
        if self.active_platform == ActivePlatform::Spotify {
            self.shelves.clear();
            self.top_albums.clear();
            self.top_playlists.clear();
            self.top_songs.clear();
            self.playlists.clear();
            self.lib_albums.clear();
            self.lib_songs.clear();
            self.recent_tracks.clear();
            self.search_songs.clear();
            self.search_artists.clear();
            self.search_albums.clear();
            self.search_playlists.clear();
            self.search_term_shown.clear();
            self.detail = None;
            self.artist_detail = None;
            self.track_menu = None;
            self.create_playlist_modal = None;
            self.lyrics_song_id.clear();
            self.lyrics_lines.clear();
            self.lyrics_source.clear();
            self.translation_source.clear();
            self.lyrics_loading = false;
            self.lyric_focus_springs.clear();
            self.lyric_blur_springs.clear();
            self.hovered_lyric_idx = None;
            self.loved_song_id.clear();
            self.is_loved = false;
            self.loading_text = None;
            self.snap = empty_playback_snap(self.settings.volume.clamp(0.0, 1.0));
            self.snap_synced_at = Instant::now();
        }
        let now = Instant::now();
        self.toast = Some((
            "已登出 Spotify 帳戶".to_string(),
            false,
            now,
            now + Duration::from_secs(3),
        ));
    }

    pub fn poll_spotify_playback_now(&self) {
        if !spotify_api::is_authorized() {
            return;
        }
        if spotify_soloist::is_ready() {
            spotify_soloist::request_state_sync();
            return;
        }
        let tx = self.tx.clone();
        // Sequence assigned at request time: if a newer poll or engine push
        // event lands first, this result is dropped as stale on arrival.
        let gen = next_playback_seq(&self.sp_playback_seq);
        self.rt.spawn(async move {
            if let Ok(pb) = spotify_api::get_playback_state().await {
                let _ = tx.send(UiMsg::SpotifyPlaybackLoaded { gen, state: pb });
            }
        });
    }

    pub fn refresh_spotify_devices(&self) {
        if !spotify_api::is_authorized() {
            return;
        }
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            if let Ok(devs) = spotify_api::get_devices().await {
                let _ = tx.send(UiMsg::SpotifyDevicesLoaded(devs));
            }
        });
    }

    pub fn transfer_spotify_device(&mut self, device_id: String, device_name: String) {
        self.spotify_device_menu_open = false;
        let play_now = self.snap.playing;
        let _ = self.playback_cmd_tx.send(PlaybackCmd::SpotifyTransfer {
            device_id,
            device_name,
            play_now,
        });
    }

    // ---- Dual-Platform API & Playback Controls ----

    pub fn send_control(&mut self, action: &str, value: Option<f64>) {
        // Optimistic shuffle/repeat: update the snapshot immediately so a
        // rapid second click computes its target from the new value instead
        // of re-sending the same one. Server snapshots are held off for a
        // short window (see shuffle_repeat_hold_until) until they catch up.
        match action {
            "shuffle" => {
                if let Some(v) = value {
                    self.snap.shuffle_mode = if v > 0.5 { 1 } else { 0 };
                    self.shuffle_repeat_hold_until =
                        Some(Instant::now() + Duration::from_millis(2500));
                }
            }
            "repeat" => {
                if let Some(v) = value {
                    self.snap.repeat_mode = v.round().clamp(0.0, 2.0) as u8;
                    self.shuffle_repeat_hold_until =
                        Some(Instant::now() + Duration::from_millis(2500));
                }
            }
            _ => {}
        }
        if self.active_platform == ActivePlatform::Spotify {
            let sp_act = if action == "toggle" {
                let cur = self.smooth_position_sec();
                let next_play = !self.snap.playing;
                self.snap.position_sec = cur;
                self.snap.playing = next_play;
                self.snap_synced_at = Instant::now();
                if next_play { "play" } else { "pause" }
            } else {
                action
            }
            .to_string();
            let starting_play = sp_act == "play";
            let _ = self.playback_cmd_tx.send(PlaybackCmd::SpotifyControl {
                action: sp_act,
                value,
                starting_play,
            });
            return;
        }
        let will_play_am = action == "play" || (action == "toggle" && !self.snap.playing);
        if will_play_am {
            spotify_soloist::pause_local();
            spotify_player::pause_local();
        }
        let _ = self.playback_cmd_tx.send(PlaybackCmd::AppleControl {
            action: action.to_string(),
            value,
        });
    }

    pub fn play_tracks(&mut self, tracks: Vec<AgentTrack>, start_index: usize, shuffle: bool) {
        if self.active_platform == ActivePlatform::Spotify {
            let pref_dev = self
                .spotify_active_device
                .as_ref()
                .map(|d| d.id.clone())
                .or_else(|| {
                    self.spotify_devices
                        .iter()
                        .find(|d| d.name == spotify_player::EMBEDDED_DEVICE_NAME)
                        .map(|d| d.id.clone())
                });
            let _ = self.playback_cmd_tx.send(PlaybackCmd::SpotifyPlayTracks {
                tracks,
                start_index,
                shuffle,
                pref_dev,
            });
            return;
        }
        // Pause Spotify in background if linked or embedded engine is running
        spotify_soloist::pause_local();
        spotify_player::pause_local();
        if spotify_api::is_authorized() {
            let _ = self.playback_cmd_tx.send(PlaybackCmd::SpotifyControl {
                action: "pause".to_string(),
                value: None,
                starting_play: false,
            });
        }
        let _ = self.playback_cmd_tx.send(PlaybackCmd::ApplePlayTracks {
            tracks,
            start_index,
            shuffle,
        });
    }

    pub fn play_collection_now(&self, col_type: String, id: String) {
        if self.active_platform == ActivePlatform::Spotify || col_type.starts_with("spotify-") {
            let pref_dev = self
                .spotify_active_device
                .as_ref()
                .map(|d| d.id.clone())
                .or_else(|| {
                    self.spotify_devices
                        .iter()
                        .find(|d| d.name == spotify_player::EMBEDDED_DEVICE_NAME)
                        .map(|d| d.id.clone())
                });
            let _ = self
                .playback_cmd_tx
                .send(PlaybackCmd::SpotifyPlayCollection {
                    col_type,
                    id,
                    pref_dev,
                });
            return;
        }
        let is_station = col_type == "stations" || col_type == "station" || id.starts_with("ra.");
        spotify_soloist::pause_local();
        spotify_player::pause_local();
        if is_station {
            let _ = self.tx.send(UiMsg::Toast {
                text: "正在啟動電台…".to_string(),
                is_error: false,
            });
        }
        let _ = self
            .playback_cmd_tx
            .send(PlaybackCmd::ApplePlayCollection {
                col_type,
                id,
                is_station,
            });
    }

    pub fn play_spotify_queue_index(&mut self, idx: usize) {
        let _ = self
            .playback_cmd_tx
            .send(PlaybackCmd::SpotifyQueueIndex { idx });
    }

    pub fn open_collection(&mut self, card: CollectionCard, card_key: Option<&str>) {
        if card.col_type == "spotify-artist"
            || card.col_type == "artists"
            || card.col_type == "artist"
        {
            self.open_artist(card.name, Some(card.id));
            return;
        }
        if card.col_type == "stations" || card.col_type == "station" || card.id.starts_with("ra.") {
            self.play_collection_now("stations".to_string(), card.id);
            return;
        }
        let now = Instant::now();
        self.detail_source_card_key = card_key.map(String::from);
        if let Some(key) = card_key {
            if self.settings.anim_speed > 0.01 {
                if let Some(fr) = self.card_rects.get(key).copied() {
                    let from_r = if key.starts_with("sb:") { 6.0 } else { 10.0 };
                    let dur = self.anim_dur(0.42);
                    self.artwork_flight = Some(ArtworkFlight {
                        from_rect: fr,
                        from_radius: from_r,
                        to_radius: 16.0,
                        artwork_url: card.artwork.clone(),
                        target: FlightTarget::DetailHero,
                        track: {
                            let mut t = AnimTrack::settled(0.0, now);
                            t.set_target(1.0, dur, EaseKind::NyxSpring, now);
                            t
                        },
                    });
                }
            }
        }
        let same_detail = self.active_view == ActiveView::Detail;
        // Explicit loading flag: detail placeholder has empty tracks, so
        // without this an empty-but-loaded detail looks like endless loading.
        self.loading_text = Some(format!("正在載入「{}」…", card.name));
        self.detail = Some(CollectionDetail {
            id: card.id.clone(),
            col_type: card.col_type.clone(),
            name: card.name.clone(),
            subtitle: card.subtitle.clone(),
            artwork: card.artwork.clone(),
            tracks: Vec::new(),
        });
        if same_detail {
            self.trigger_page_transition(PageTransitionDir::Forward, 0.36);
            self.page_scroll.snap(0.0);
            if self.immersive_open || self.cinema_mode {
                self.set_immersive(false);
            }
        } else {
            self.navigate_to(ActiveView::Detail);
        }
        self.detail_gen += 1;
        let gen = self.detail_gen;
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify
            || card.col_type.starts_with("spotify-");
        let ctype = card.col_type;
        let cid = card.id;
        let fallback_name = card.name;
        let fallback_sub = card.subtitle;
        let fallback_art = card.artwork;
        self.rt.spawn(async move {
            if is_sp {
                match spotify_api::fetch_collection_detail(&ctype, &cid).await {
                    Ok(detail) => {
                        let _ = tx.send(UiMsg::DetailLoaded { gen, detail });
                    }
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("載入失敗：{e}"),
                            is_error: true,
                        });
                    }
                }
                return;
            }
            match am_api::rpc_get_collection_detail(&json!({ "type": ctype, "id": cid })).await {
                Ok(resp) => {
                    let v = resp.get("detail").unwrap_or(&resp);
                    let tracks: Vec<AgentTrack> = v
                        .get("tracks")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(parse_track).collect())
                        .unwrap_or_default();
                    let detail = CollectionDetail {
                        id: cid,
                        col_type: ctype,
                        name: v
                            .get("name")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&fallback_name)
                            .to_string(),
                        subtitle: v
                            .get("subtitle")
                            .or_else(|| v.get("artist"))
                            .or_else(|| v.get("curator"))
                            .and_then(Value::as_str)
                            .unwrap_or(&fallback_sub)
                            .to_string(),
                        artwork: v
                            .get("artwork")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&fallback_art)
                            .to_string(),
                        tracks,
                    };
                    let _ = tx.send(UiMsg::DetailLoaded { gen, detail });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("載入失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    pub fn load_home(&self) {
        let tx = self.tx.clone();
        let plat = self.active_platform;
        if plat == ActivePlatform::Spotify {
            if !spotify_api::is_authorized() {
                return;
            }
            self.rt.spawn(async move {
                match spotify_api::fetch_home().await {
                    Ok((shelves, top_albums, top_playlists, top_songs)) => {
                        let _ = tx.send(UiMsg::HomeLoaded {
                            platform: ActivePlatform::Spotify,
                            shelves,
                            top_albums,
                            top_playlists,
                            top_songs,
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(UiMsg::SpotifyError(e));
                    }
                }
            });
            return;
        }
        self.rt.spawn(async move {
            let empty = json!({});
            let (home_res, prof) = tokio::join!(
                am_api::rpc_get_home(&empty),
                am_api::fetch_user_profile(),
            );
            if prof.is_some() {
                let _ = tx.send(UiMsg::ProfileSynced);
            }
            let home_v = match home_res {
                Ok(v) => Some(v),
                Err(e) => {
                    // Don't overwrite existing home content with empties.
                    let _ = tx.send(UiMsg::ContentLoadFailed {
                        platform: ActivePlatform::AppleMusic,
                        message: format!("Apple Music 首頁載入失敗：{e}"),
                    });
                    return;
                }
            };
            let mut shelves = Vec::new();
            if let Some(ref h) = home_v {
                if let Some(arr) = h.get("shelves").and_then(Value::as_array) {
                    for sh in arr {
                        let title = sh
                            .get("title")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let items: Vec<CollectionCard> = sh
                            .get("items")
                            .and_then(Value::as_array)
                            .map(|a| a.iter().filter_map(|x| parse_card(x, "playlists")).collect())
                            .unwrap_or_default();
                        if !title.is_empty() && !items.is_empty() {
                            shelves.push(ShelfData { title, items });
                        }
                    }
                }
            }
            let top_albums = home_v
                .as_ref()
                .and_then(|d| d.get("topAlbums").and_then(Value::as_array))
                .map(|a| a.iter().filter_map(|x| parse_card(x, "albums")).collect())
                .unwrap_or_default();
            let top_playlists = home_v
                .as_ref()
                .and_then(|d| d.get("topPlaylists").and_then(Value::as_array))
                .map(|a| a.iter().filter_map(|x| parse_card(x, "playlists")).collect())
                .unwrap_or_default();
            let top_songs = home_v
                .as_ref()
                .and_then(|d| d.get("topSongs").and_then(Value::as_array))
                .map(|a| a.iter().filter_map(parse_track).collect())
                .unwrap_or_default();
            let _ = tx.send(UiMsg::HomeLoaded {
                platform: ActivePlatform::AppleMusic,
                shelves,
                top_albums,
                top_playlists,
                top_songs,
            });
        });
    }

    pub fn load_library(&self) {
        let tx = self.tx.clone();
        if self.active_platform == ActivePlatform::Spotify {
            if !spotify_api::is_authorized() {
                return;
            }
            self.rt.spawn(async move {
                match spotify_api::fetch_library().await {
                    Ok((playlists, albums, songs, recent)) => {
                        let _ = tx.send(UiMsg::LibraryLoaded {
                            platform: ActivePlatform::Spotify,
                            playlists,
                            albums,
                            songs,
                            recent,
                        });
                    }
                    Err(e) => {
                        // Surface failure and clear loading instead of
                        // silently leaving the spinner up forever.
                        let _ = tx.send(UiMsg::ContentLoadFailed {
                            platform: ActivePlatform::Spotify,
                            message: format!("Spotify 曲庫載入失敗：{e}"),
                        });
                    }
                }
            });
            return;
        }
        self.rt.spawn(async move {
            let lib = match am_api::rpc_get_library().await {
                Ok(v) => Some(v),
                Err(e) => {
                    let _ = tx.send(UiMsg::ContentLoadFailed {
                        platform: ActivePlatform::AppleMusic,
                        message: format!("Apple Music 曲庫載入失敗：{e}"),
                    });
                    return;
                }
            };
            let playlists = lib
                .as_ref()
                .and_then(|v| v.get("playlists").and_then(Value::as_array))
                .map(|a| a.iter().filter_map(|x| parse_card(x, "library-playlists")).collect())
                .unwrap_or_default();
            let albums = lib
                .as_ref()
                .and_then(|v| v.get("albums").and_then(Value::as_array))
                .map(|a| a.iter().filter_map(|x| parse_card(x, "library-albums")).collect())
                .unwrap_or_default();
            let songs = lib
                .as_ref()
                .and_then(|v| v.get("songs").and_then(Value::as_array))
                .map(|a| a.iter().filter_map(parse_track).collect())
                .unwrap_or_default();
            let recent = lib
                .as_ref()
                .and_then(|v| v.get("recentTracks").and_then(Value::as_array))
                .map(|a| a.iter().filter_map(parse_track).collect())
                .unwrap_or_default();
            let _ = tx.send(UiMsg::LibraryLoaded {
                platform: ActivePlatform::AppleMusic,
                playlists,
                albums,
                songs,
                recent,
            });
        });
    }

    pub fn run_search(&mut self) {
        let term = self.search_query.trim().to_string();
        if term.is_empty() {
            return;
        }
        self.navigate_to(ActiveView::Search);
        self.search_gen += 1;
        let gen = self.search_gen;
        self.search_term_shown = term.clone();
        self.loading_text = Some(format!("搜尋「{term}」…"));
        let tx = self.tx.clone();
        let plat = self.active_platform;
        if plat == ActivePlatform::Spotify {
            self.rt.spawn(async move {
                match spotify_api::search(&term).await {
                    Ok((songs, artists, albums, playlists)) => {
                        let _ = tx.send(UiMsg::SearchLoaded {
                            gen,
                            platform: ActivePlatform::Spotify,
                            term,
                            songs,
                            artists,
                            albums,
                            playlists,
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("Spotify 搜尋失敗：{e}"),
                            is_error: true,
                        });
                    }
                }
            });
            return;
        }
        self.rt.spawn(async move {
            match am_api::rpc_search(&json!({ "term": term })).await {
                Ok(v) => {
                    let songs = v
                        .get("songs")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(parse_track).collect())
                        .unwrap_or_default();
                    let artists = v
                        .get("artists")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(|x| parse_card(x, "artists")).collect())
                        .unwrap_or_default();
                    let albums = v
                        .get("albums")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(|x| parse_card(x, "albums")).collect())
                        .unwrap_or_default();
                    let playlists = v
                        .get("playlists")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(|x| parse_card(x, "playlists")).collect())
                        .unwrap_or_default();
                    let _ = tx.send(UiMsg::SearchLoaded {
                        gen,
                        platform: ActivePlatform::AppleMusic,
                        term,
                        songs,
                        artists,
                        albums,
                        playlists,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("搜尋失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    /// Opens the full Apple Music Artist Detail page (avatar, genres, bio, station, top songs, albums & singles).
    pub fn open_artist(&mut self, artist_name: String, artist_id: Option<String>) {
        let clean_name = artist_name.trim().to_string();
        if clean_name.is_empty() && artist_id.as_deref().unwrap_or("").is_empty() {
            return;
        }
        let same_artist = self.active_view == ActiveView::Artist;
        self.artist_detail = Some(ArtistDetail {
            id: artist_id.clone().unwrap_or_default(),
            name: clean_name.clone(),
            artwork: String::new(),
            genres: Vec::new(),
            bio: String::new(),
            station_id: String::new(),
            top_songs: Vec::new(),
            albums: Vec::new(),
            singles: Vec::new(),
        });
        self.loading_text = Some(format!("正在載入藝人「{clean_name}」…"));
        if same_artist {
            self.trigger_page_transition(PageTransitionDir::Forward, 0.36);
            self.page_scroll.snap(0.0);
            if self.immersive_open || self.cinema_mode {
                self.set_immersive(false);
            }
        } else {
            self.navigate_to(ActiveView::Artist);
        }

        self.artist_gen += 1;
        let gen = self.artist_gen;
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify;
        self.rt.spawn(async move {
            if is_sp {
                match spotify_api::fetch_artist_detail(&clean_name, artist_id.as_deref()).await {
                    Ok(detail) => {
                        let _ = tx.send(UiMsg::ArtistLoaded { gen, artist: detail });
                    }
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("無法載入 Spotify 藝人頁面：{e}"),
                            is_error: true,
                        });
                    }
                }
                return;
            }
            let params = json!({
                "artistId": artist_id.unwrap_or_default(),
                "artistName": clean_name,
                "lang": "zh-TW"
            });
            match am_api::rpc_get_artist_detail(&params).await {
                Ok(resp) => {
                    let a = resp.get("artist").unwrap_or(&resp);
                    let detail = ArtistDetail {
                        id: a.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                        name: a
                            .get("name")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&clean_name)
                            .to_string(),
                        artwork: a.get("artwork").and_then(Value::as_str).unwrap_or("").to_string(),
                        genres: a
                            .get("genres")
                            .and_then(Value::as_array)
                            .map(|arr| arr.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                            .unwrap_or_default(),
                        bio: a.get("bio").and_then(Value::as_str).unwrap_or("").to_string(),
                        station_id: a.get("stationId").and_then(Value::as_str).unwrap_or("").to_string(),
                        top_songs: a
                            .get("topSongs")
                            .and_then(Value::as_array)
                            .map(|arr| arr.iter().filter_map(parse_track).collect())
                            .unwrap_or_default(),
                        albums: a
                            .get("albums")
                            .and_then(Value::as_array)
                            .map(|arr| arr.iter().filter_map(|x| parse_card(x, "albums")).collect())
                            .unwrap_or_default(),
                        singles: a
                            .get("singles")
                            .and_then(Value::as_array)
                            .map(|arr| arr.iter().filter_map(|x| parse_card(x, "albums")).collect())
                            .unwrap_or_default(),
                    };
                    let _ = tx.send(UiMsg::ArtistLoaded { gen, artist: detail });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("無法載入藝人頁面：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    pub fn refetch_current_lyrics(&mut self) {
        if let Some(t) = self.snap.now_playing.clone() {
            let sid = t.effective_id().to_string();
            let cid = if !t.catalog_id.is_empty() {
                t.catalog_id
            } else {
                t.id
            };
            let d = if t.duration_ms > 0 {
                t.duration_ms
            } else {
                (self.snap.duration_sec * 1000.0).round() as u64
            };
            self.fetch_lyrics(sid, cid, t.title, t.artist, d);
        }
    }

    pub fn fetch_lyrics(
        &mut self,
        song_id: String,
        catalog_id: String,
        title: String,
        artist: String,
        duration_ms: u64,
    ) {
        self.lyrics_song_id = song_id.clone();
        self.lyrics_source.clear();
        self.translation_source.clear();
        self.lyrics_lines.clear();
        self.lyric_focus_springs.clear();
        self.lyric_blur_springs.clear();
        self.lyrics_scroll_spring.snap(0.0);
        self.lyrics_scroll_initialized = false;
        self.hovered_lyric_idx = None;
        self.lyrics_loading = true;
        self.lyrics_gen += 1;
        let gen = self.lyrics_gen;
        self.clear_blur_lyrics_flag = true;
        let want_translation = self.settings.lyrics_translation;
        let want_third_party = self.settings.third_party_lyrics;
        let source_pref = self.lyrics_source_pref;
        let tr_pref = self.translation_source_pref;
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let tx_prog = tx.clone();
            let sid_prog = song_id.clone();
            let final_res = crate::lyrics_ext::resolve_enhanced_lyrics(
                catalog_id,
                title,
                artist,
                duration_ms,
                want_translation,
                want_third_party,
                source_pref,
                tr_pref,
                move |partial| {
                    let _ = tx_prog.send(UiMsg::LyricsLoaded {
                        gen,
                        is_final: false,
                        song_id: sid_prog.clone(),
                        lines: partial.lines,
                        lyrics_source: partial.lyrics_source,
                        translation_source: partial.translation_source,
                    });
                },
            )
            .await;
            let _ = tx.send(UiMsg::LyricsLoaded {
                gen,
                is_final: true,
                song_id,
                lines: final_res.lines,
                lyrics_source: final_res.lyrics_source,
                translation_source: final_res.translation_source,
            });
        });
    }

    pub fn fetch_song_rating(&mut self, song_id: String, catalog_id: String) {
        self.loved_song_id = song_id.clone();
        self.is_loved = self.loved_ids.contains(&song_id) || self.loved_ids.contains(&catalog_id);
        // Capture the newest local-toggle sequence for this song; if the
        // user toggles while the fetch is in flight, the result is dropped
        // instead of overwriting the optimistic local state.
        let toggle_seq = [&song_id, &catalog_id]
            .iter()
            .filter_map(|k| self.loved_local_seq.get(*k).copied())
            .max()
            .unwrap_or(0);
        let epoch = self.loved_epoch;
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify;
        self.rt.spawn(async move {
            if is_sp {
                let loved = spotify_api::check_saved_track(&song_id).await;
                let _ = tx.send(UiMsg::SongRatingLoaded {
                    song_id,
                    loved,
                    toggle_seq,
                    epoch,
                });
                return;
            }
            let params = if !catalog_id.is_empty() {
                json!({ "catalogId": catalog_id, "id": song_id })
            } else {
                json!({ "id": song_id })
            };
            if let Ok(v) = am_api::rpc_get_song_rating(&params).await {
                let loved = v.get("loved").and_then(Value::as_bool).unwrap_or(false);
                let _ = tx.send(UiMsg::SongRatingLoaded {
                    song_id,
                    loved,
                    toggle_seq,
                    epoch,
                });
            }
        });
    }

    pub fn is_track_loved(&self, track: &AgentTrack) -> bool {
        let is_curr = self.snap.now_playing.as_ref().is_some_and(|np| {
            !track.effective_id().is_empty() && np.effective_id() == track.effective_id()
        });
        if is_curr {
            return self.is_loved;
        }
        (!track.id.is_empty() && self.loved_ids.contains(&track.id))
            || (!track.catalog_id.is_empty() && self.loved_ids.contains(&track.catalog_id))
    }

    pub fn toggle_love_track(&mut self, track: AgentTrack) {
        let next = !self.is_track_loved(&track);
        let song_id = track.id.clone();
        let catalog_id = track.catalog_id.clone();
        let title = track.title.clone();
        self.loved_toggle_counter += 1;
        let toggle_seq = self.loved_toggle_counter;
        let epoch = self.loved_epoch;
        for k in [song_id.clone(), catalog_id.clone(), track.effective_id().to_string()] {
            if !k.is_empty() {
                self.loved_local_seq.insert(k, toggle_seq);
            }
        }
        for k in [&song_id, &catalog_id] {
            if !k.is_empty() {
                if next {
                    self.loved_ids.insert(k.clone());
                } else {
                    self.loved_ids.remove(k);
                }
            }
        }
        let is_curr = self.snap.now_playing.as_ref().is_some_and(|np| {
            !track.effective_id().is_empty() && np.effective_id() == track.effective_id()
        });
        if is_curr {
            self.is_loved = next;
        }
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify || track.kind == "spotify-track";
        self.rt.spawn(async move {
            let res: Result<(), String> = if is_sp {
                spotify_api::set_saved_track(&song_id, next).await
            } else {
                let params = if !catalog_id.is_empty() {
                    json!({ "catalogId": catalog_id, "id": song_id })
                } else {
                    json!({ "id": song_id })
                };
                am_api::rpc_set_song_rating(&params, next).await.map(|_| ())
            };
            match res {
                Ok(_) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: if next {
                            format!("已喜愛「{title}」")
                        } else {
                            format!("已取消喜愛「{title}」")
                        },
                        is_error: false,
                    });
                }
                Err(e) => {
                    // Roll back the optimistic toggle (handler drops this
                    // if a newer toggle has since superseded it).
                    let _ = tx.send(UiMsg::TrackRatingUpdated {
                        song_id,
                        catalog_id,
                        loved: !next,
                        toggle_seq,
                        epoch,
                    });
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("更新喜愛狀態失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    pub fn toggle_love_current(&mut self) {
        if let Some(tr) = self.snap.now_playing.clone() {
            self.toggle_love_track(tr);
        }
    }

    pub fn open_track_menu(&mut self, track: AgentTrack, x: f32, y: f32) {
        self.create_playlist_modal = None;
        self.track_menu = Some(TrackMenuState {
            track,
            x,
            y,
            show_playlists: false,
            opened_at: Instant::now(),
        });
    }

    pub fn open_create_playlist_modal(&mut self, pending_track: Option<AgentTrack>) {
        self.track_menu = None;
        self.new_playlist_input.clear();
        self.focused_input = InputField::NewPlaylistName;
        self.input_all_selected = false;
        self.create_playlist_modal = Some(CreatePlaylistModal {
            pending_track,
            opened_at: Instant::now(),
        });
    }

    pub fn add_track_to_playlist(
        &mut self,
        playlist_id: String,
        playlist_name: String,
        track: AgentTrack,
    ) {
        self.track_menu = None;
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify || track.kind == "spotify-track";
        let title = track.title.clone();
        let cid = track.catalog_id.clone();
        let tid = track.id.clone();
        let kind = track.kind.clone();
        self.rt.spawn(async move {
            let res: Result<(), String> = if is_sp {
                spotify_api::add_track_to_playlist(&playlist_id, &tid).await
            } else {
                let params = json!({
                    "playlistId": playlist_id,
                    "catalogId": cid,
                    "id": tid,
                    "type": kind,
                });
                am_api::rpc_add_to_playlist(&params).await.map(|_| ())
            };
            match res {
                Ok(_) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("已將「{title}」加入「{playlist_name}」"),
                        is_error: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("加入歌單失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    pub fn submit_create_playlist(&mut self) {
        let name = self.new_playlist_input.trim().to_string();
        if name.is_empty() {
            let now = Instant::now();
            self.toast = Some((
                "請輸入播放列表名稱".to_string(),
                true,
                now,
                now + Duration::from_secs(3),
            ));
            return;
        }
        let pending = self
            .create_playlist_modal
            .take()
            .and_then(|m| m.pending_track);
        self.new_playlist_input.clear();
        self.focused_input = InputField::None;
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify;
        self.rt.spawn(async move {
            if is_sp {
                match spotify_api::create_playlist(&name, pending.as_ref().map(|t| t.id.as_str())).await {
                    Ok(card_opt) => {
                        if let Some(card) = card_opt {
                            let _ = tx.send(UiMsg::PlaylistCreated {
                                platform: ActivePlatform::Spotify,
                                card,
                            });
                        }
                        let msg = if let Some(ref tr) = pending {
                            format!("已建立 Spotify 歌單「{name}」並加入「{}」", tr.title)
                        } else {
                            format!("已建立 Spotify 歌單「{name}」")
                        };
                        let _ = tx.send(UiMsg::Toast { text: msg, is_error: false });
                    }
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("建立 Spotify 歌單失敗：{e}"),
                            is_error: true,
                        });
                    }
                }
                return;
            }
            let mut params = json!({ "name": name });
            if let Some(ref tr) = pending {
                params["trackId"] = json!(tr.id);
                params["catalogId"] = json!(tr.catalog_id);
                params["trackType"] = json!(tr.kind);
            }
            match am_api::rpc_create_playlist(&params).await {
                Ok(v) => {
                    if let Some(card) = v
                        .get("playlist")
                        .and_then(|p| parse_card(p, "library-playlists"))
                    {
                        let _ = tx.send(UiMsg::PlaylistCreated {
                            platform: ActivePlatform::AppleMusic,
                            card,
                        });
                    }
                    let msg = if let Some(ref tr) = pending {
                        format!("已建立「{name}」並加入「{}」", tr.title)
                    } else {
                        format!("已建立播放列表「{name}」")
                    };
                    let _ = tx.send(UiMsg::Toast {
                        text: msg,
                        is_error: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("建立播放列表失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    pub fn add_to_library(
        &mut self,
        col_type: String,
        id: String,
        catalog_id: String,
        label: String,
    ) {
        self.track_menu = None;
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify || col_type.starts_with("spotify-");
        self.rt.spawn(async move {
            let res: Result<(), String> = if is_sp {
                spotify_api::add_to_library(&col_type, &id).await
            } else {
                let params = json!({
                    "type": col_type,
                    "id": id,
                    "catalogId": catalog_id,
                });
                am_api::rpc_add_to_library(&params).await.map(|_| ())
            };
            match res {
                Ok(_) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("已將「{label}」加入資料庫"),
                        is_error: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("加入資料庫失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    pub fn queue_track_action(&mut self, track: AgentTrack, play_next: bool) {
        self.track_menu = None;
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify || track.kind == "spotify-track";
        let title = track.title.clone();
        self.rt.spawn(async move {
            let res = if is_sp {
                spotify_api::queue_track(&track.id).await
            } else {
                tokio::task::spawn_blocking(move || am_agent::queue_track(track, play_next))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
            };
            match res {
                Ok(_) => {
                    let _ = tx.send(UiMsg::Toast {
                        // Spotify's queue API only appends; there is no
                        // insert-next, so don't claim play-next there.
                        // Apple goes through am_agent::queue_track, which
                        // honours the play_next flag.
                        text: if play_next && !is_sp {
                            format!("已將「{title}」排入下一首播放")
                        } else if play_next {
                            format!("已將「{title}」加入待播清單（Spotify 不支援插隊至下一首）")
                        } else {
                            format!("已將「{title}」加入待播清單末尾")
                        },
                        is_error: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("加入待播清單失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    pub fn toggle_mute(&mut self) {
        if self.snap.volume > 0.01 {
            self.pre_mute_volume = self.snap.volume;
            self.snap.volume = 0.0;
            self.settings.volume = 0.0;
            self.save_settings();
            self.send_control("volume", Some(0.0));
        } else {
            let v = self.pre_mute_volume.max(0.35);
            self.snap.volume = v;
            self.settings.volume = v;
            self.save_settings();
            self.send_control("volume", Some(v));
        }
    }

    pub fn set_audio_quality(&mut self, quality: String) {
        self.settings.audio_quality = quality.clone();
        am_agent::set_audio_quality(&quality);
        self.save_settings();
        let label = match quality.as_str() {
            "aac" => "高品質 AAC（256kbps）",
            "lossless" => "無損 ALAC（最高 24-bit/48kHz）",
            "atmos" => "空間音訊／杜比全景聲",
            _ => "高解析度無損（最高 24-bit/192kHz）",
        };
        let now = Instant::now();
        self.toast = Some((
            format!("Apple Music 音質已設為「{label}」（將於下首或重播生效）"),
            false,
            now,
            now + Duration::from_secs(3),
        ));
    }

    pub fn set_spotify_audio_quality(&mut self, quality: String) {
        self.settings.spotify_audio_quality = quality.clone();
        self.save_settings();
        let label = match quality.as_str() {
            "very-high" => "極高（Ogg 320 kbps）",
            "high" => "高（Ogg 160 kbps）",
            "normal" => "標準（Ogg 96 kbps）",
            _ => "無損 FLAC（24-bit/44.1kHz）",
        };
        let restart = matches!(
            self.soloist_status,
            SoloistStatus::Ready | SoloistStatus::Starting | SoloistStatus::WaitingPair
        );
        if restart {
            self.stop_soloist();
        }
        spotify_soloist::set_preferred_quality(&quality);
        if restart {
            self.start_soloist();
        }
        let now = Instant::now();
        self.toast = Some((
            if restart {
                format!("Spotify 音質已設為「{label}」，正在重啟 Soloist 引擎套用…")
            } else {
                format!("Spotify 音質已設為「{label}」")
            },
            false,
            now,
            now + Duration::from_secs(4),
        ));
    }

    pub fn toggle_sound_check(&mut self) {
        self.settings.sound_check = !self.settings.sound_check;
        crate::sound_check::set_enabled(self.settings.sound_check);
        self.save_settings();
        let now = Instant::now();
        self.toast = Some((
            if self.settings.sound_check {
                "已開啟音量平衡（自動均衡曲目響度）".to_string()
            } else {
                "已關閉音量平衡（還原原始輸出電平）".to_string()
            },
            false,
            now,
            now + Duration::from_secs(3),
        ));
    }

    pub fn sync_discord_rpc(&mut self, force: bool) {
        if !self.settings.discord_rpc {
            if !self.last_rpc_key.is_empty() {
                self.last_rpc_key.clear();
                self.rpc.update(DiscordActivityPayload {
                    enabled: false,
                    client_id: DEFAULT_DISCORD_APP_ID.to_string(),
                    playing: false,
                    title: String::new(),
                    artist: String::new(),
                    album: String::new(),
                    artwork_url: String::new(),
                    position_sec: 0.0,
                    duration_sec: 0.0,
                });
            }
            return;
        }
        let Some(ref tr) = self.snap.now_playing else {
            if !self.last_rpc_key.is_empty() {
                self.last_rpc_key.clear();
                self.rpc.update(DiscordActivityPayload {
                    enabled: false,
                    client_id: DEFAULT_DISCORD_APP_ID.to_string(),
                    playing: false,
                    title: String::new(),
                    artist: String::new(),
                    album: String::new(),
                    artwork_url: String::new(),
                    position_sec: 0.0,
                    duration_sec: 0.0,
                });
            }
            return;
        };
        let key = format!("{}|{}", tr.effective_id(), self.snap.playing);
        let pos = self.smooth_position_sec();
        let now = Instant::now();
        let pos_jumped = (pos - self.last_rpc_pos).abs() > 3.0;
        let stale = self
            .last_rpc_at
            .map(|t| now.duration_since(t) > Duration::from_secs(12))
            .unwrap_or(true);
        if !force && key == self.last_rpc_key && !pos_jumped && !stale {
            return;
        }
        self.last_rpc_key = key;
        self.last_rpc_pos = pos;
        self.last_rpc_at = Some(now);
        self.rpc.update(DiscordActivityPayload {
            enabled: true,
            client_id: DEFAULT_DISCORD_APP_ID.to_string(),
            title: tr.title.clone(),
            artist: tr.artist.clone(),
            album: tr.album.clone(),
            artwork_url: tr.artwork.clone(),
            duration_sec: self.snap.duration_sec,
            position_sec: pos,
            playing: self.snap.playing,
        });
    }

    pub fn fonts_cache_dir() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let dir = base.join("Nyx").join("fonts");
        let _ = fs::create_dir_all(&dir);
        dir
    }

    /// Downloads & disk-caches Google Fonts TTFs for the selected CJK / Latin presets
    /// into `%LOCALAPPDATA%\Nyx\fonts\` and hot-reloads DirectWrite with zero restart!
    pub fn ensure_fonts_for_settings(&self, notify_toast: bool) {
        let mut wanted: Vec<(&'static str, &'static str)> = Vec::new();
        match self.settings.english_font.as_str() {
            "plus-jakarta" => wanted.push((
                "PlusJakartaSans-VF.ttf",
                "https://raw.githubusercontent.com/google/fonts/main/ofl/plusjakartasans/PlusJakartaSans%5Bwght%5D.ttf",
            )),
            "inter" => wanted.push((
                "Inter-VF.ttf",
                "https://raw.githubusercontent.com/google/fonts/main/ofl/inter/Inter%5Bopsz%2Cwght%5D.ttf",
            )),
            _ => {}
        }
        if self.settings.font_family == "zen-maru" {
            wanted.push((
                "ZenMaruGothic-Regular.ttf",
                "https://raw.githubusercontent.com/google/fonts/main/ofl/zenmarugothic/ZenMaruGothic-Regular.ttf",
            ));
            wanted.push((
                "ZenMaruGothic-Medium.ttf",
                "https://raw.githubusercontent.com/google/fonts/main/ofl/zenmarugothic/ZenMaruGothic-Medium.ttf",
            ));
            wanted.push((
                "ZenMaruGothic-Bold.ttf",
                "https://raw.githubusercontent.com/google/fonts/main/ofl/zenmarugothic/ZenMaruGothic-Bold.ttf",
            ));
        }

        let dir = Self::fonts_cache_dir();
        let missing: Vec<(&'static str, &'static str)> = wanted
            .into_iter()
            .filter(|(name, _)| {
                !fs::metadata(dir.join(name))
                    .map(|m| m.len() > 4096)
                    .unwrap_or(false)
            })
            .collect();
        if missing.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        if notify_toast {
            let _ = tx.send(UiMsg::Toast {
                text: "正在下載並套用字體…".to_string(),
                is_error: false,
            });
        }
        self.rt.spawn(async move {
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(25))
                .build()
                .unwrap_or_default();
            let mut any_ok = false;
            for (name, url) in missing {
                let dst = dir.join(name);
                let tmp = dir.join(format!("{name}.tmp"));
                if let Ok(resp) = client.get(url).send().await {
                    if resp.status().is_success() {
                        if let Ok(bytes) = resp.bytes().await {
                            if bytes.len() > 4096 && fs::write(&tmp, &bytes).is_ok() {
                                let _ = fs::rename(&tmp, &dst);
                                any_ok = true;
                            }
                        }
                    }
                }
            }
            if any_ok {
                let _ = tx.send(UiMsg::FontsReady);
                if notify_toast {
                    let _ = tx.send(UiMsg::Toast {
                        text: "字體已下載並即時套用".to_string(),
                        is_error: false,
                    });
                }
            }
        });
    }

    pub fn save_settings(&self) {
        settings::save_settings(&self.settings);
    }
}
