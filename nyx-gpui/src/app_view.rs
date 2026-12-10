// Nyx Native GPUI Interface — Zero WebView2, GPU-rendered Apple Music desktop client.
// Features: Vector SVG iconography, dynamic artwork accent & ambient glow, Dark/Light themes,
// Apple Music Sing word-by-word karaoke lyrics with auto-scroll, Discover/Charts, Artist Detail,
// Love/Unlove ratings, Discord Rich Presence, and direct AMPLibraryAgent lossless playback.

use crate::am_agent::{self, AgentTrack, NativePlaybackSnapshot};
use crate::am_api::{self, LyricLine, TimedWord};
use crate::amp_compat;
use crate::art_cache;
use crate::discord_rpc::{self, DiscordActivityPayload, DiscordRpcState};
use crate::settings::{self, GpuiSettings};
use gpui::prelude::FluentBuilder;
use gpui::*;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const GREEN_OK: u32 = 0x34d399;
const AMBER_WARN: u32 = 0xf59e0b;
const RED_ERR: u32 = 0xf43f5e;
const HEART_PINK: u32 = 0xfb7185;

#[derive(Clone, Copy)]
struct ThemeColors {
    is_light: bool,
    bg_root: u32,
    bg_sidebar: u32,
    bg_surface: u32,
    bg_card: u32,
    bg_card_hover: u32,
    bg_dock: u32,
    bg_immersive: u32,
    accent: u32,
    accent_strong: u32,
    accent_soft: u32,
    ambient_glow: u32,
    text_primary: u32,
    text_secondary: u32,
    text_muted: u32,
    border_subtle: u32,
    border_bright: u32,
    hover_wash: u32,
    track_unfilled: u32,
    play_btn_bg: u32,
    play_btn_fg: u32,
    lyric_past: u32,
    lyric_upcoming: u32,
    lyric_word_pending: u32,
}

fn blend_rgb(base: u32, tint: (u8, u8, u8), weight: f32) -> u32 {
    let w = weight.clamp(0.0, 1.0);
    let br = ((base >> 16) & 0xff) as f32;
    let bg = ((base >> 8) & 0xff) as f32;
    let bb = (base & 0xff) as f32;
    let r = (br * (1.0 - w) + (tint.0 as f32) * w).round().clamp(0.0, 255.0) as u32;
    let g = (bg * (1.0 - w) + (tint.1 as f32) * w).round().clamp(0.0, 255.0) as u32;
    let b = (bb * (1.0 - w) + (tint.2 as f32) * w).round().clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | b
}

fn darken_rgb(color: u32, factor: f32) -> u32 {
    let r = ((((color >> 16) & 0xff) as f32) * factor).round().clamp(0.0, 255.0) as u32;
    let g = ((((color >> 8) & 0xff) as f32) * factor).round().clamp(0.0, 255.0) as u32;
    let b = (((color & 0xff) as f32) * factor).round().clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | b
}

fn compute_theme(settings: &GpuiSettings, dominant: Option<(u8, u8, u8)>) -> ThemeColors {
    let is_light = settings.light_theme;
    let (accent, accent_soft, ambient_glow) = if settings.dynamic_accent {
        if let Some(rgb_dom) = dominant {
            art_cache::tune_accent_for_theme(rgb_dom, is_light)
        } else if is_light {
            (0x4f46e5, 0x4f46e520, 0x4f46e514)
        } else {
            (0x818cf8, 0x6366f130, 0x6366f124)
        }
    } else if is_light {
        (0x4f46e5, 0x4f46e520, 0x4f46e514)
    } else {
        (0x818cf8, 0x6366f130, 0x6366f124)
    };

    let accent_strong = if is_light {
        accent
    } else {
        darken_rgb(accent, 0.82)
    };

    if is_light {
        let bg_imm = if settings.ambient_glow {
            dominant
                .map(|d| blend_rgb(0xf4f6fb, d, 0.11))
                .unwrap_or(0xf2f4fa)
        } else {
            0xf4f6fb
        };
        ThemeColors {
            is_light: true,
            bg_root: 0xf4f6fb,
            bg_sidebar: 0xebedf5,
            bg_surface: 0xffffff,
            bg_card: 0xffffff,
            bg_card_hover: 0xedf0f9,
            bg_dock: 0xffffffeb,
            bg_immersive: bg_imm,
            accent,
            accent_strong,
            accent_soft,
            ambient_glow,
            text_primary: 0x121521,
            text_secondary: 0x4c546d,
            text_muted: 0x7b839c,
            border_subtle: 0x0f172a14,
            border_bright: 0x0f172a26,
            hover_wash: 0x0f172a0d,
            track_unfilled: 0x0f172a22,
            play_btn_bg: 0x121521,
            play_btn_fg: 0xffffff,
            lyric_past: 0x1215214a,
            lyric_upcoming: 0x1215216e,
            lyric_word_pending: 0x12152158,
        }
    } else {
        let bg_imm = if settings.ambient_glow {
            dominant
                .map(|d| blend_rgb(0x0b0d14, d, 0.18))
                .unwrap_or(0x0d101b)
        } else {
            0x0d101b
        };
        ThemeColors {
            is_light: false,
            bg_root: 0x0b0d14,
            bg_sidebar: 0x0f121c,
            bg_surface: 0x151927,
            bg_card: 0x181c2b,
            bg_card_hover: 0x22283d,
            bg_dock: 0x141826ee,
            bg_immersive: bg_imm,
            accent,
            accent_strong,
            accent_soft,
            ambient_glow,
            text_primary: 0xf3f4f8,
            text_secondary: 0x9aa2bc,
            text_muted: 0x66708a,
            border_subtle: 0xffffff14,
            border_bright: 0xffffff26,
            hover_wash: 0xffffff0e,
            track_unfilled: 0xffffff24,
            play_btn_bg: 0xffffff,
            play_btn_fg: 0x0b0d14,
            lyric_past: 0xffffff4a,
            lyric_upcoming: 0xffffff70,
            lyric_word_pending: 0xffffff5c,
        }
    }
}

fn icon_svg(path: &'static str, size_px: f32, color: u32) -> Svg {
    svg()
        .path(path)
        .size(px(size_px))
        .flex_shrink_0()
        .text_color(rgb(color))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ActiveView {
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
enum InputTarget {
    None,
    Search,
    Token,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ImmersiveTab {
    Lyrics,
    Queue,
}

#[derive(Clone, Debug)]
struct CollectionCard {
    id: String,
    col_type: String,
    name: String,
    subtitle: String,
    artwork: String,
}

#[derive(Clone, Debug)]
struct ArtistCard {
    id: String,
    name: String,
    subtitle: String,
    artwork: String,
}

#[derive(Clone, Debug)]
struct ShelfData {
    title: String,
    items: Vec<CollectionCard>,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
struct CollectionDetail {
    id: String,
    col_type: String,
    name: String,
    subtitle: String,
    description: String,
    artwork: String,
    tracks: Vec<AgentTrack>,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
struct ArtistDetail {
    id: String,
    name: String,
    artwork: String,
    genres: Vec<String>,
    bio: String,
    top_songs: Vec<AgentTrack>,
    albums: Vec<CollectionCard>,
    singles: Vec<CollectionCard>,
}

enum UiMsg {
    HomeLoaded {
        shelves: Vec<ShelfData>,
        top_albums: Vec<CollectionCard>,
        top_playlists: Vec<CollectionCard>,
        top_songs: Vec<AgentTrack>,
    },
    LibraryLoaded {
        playlists: Vec<CollectionCard>,
        albums: Vec<CollectionCard>,
        songs: Vec<AgentTrack>,
        recent: Vec<AgentTrack>,
    },
    SearchLoaded {
        term: String,
        songs: Vec<AgentTrack>,
        artists: Vec<ArtistCard>,
        albums: Vec<CollectionCard>,
        playlists: Vec<CollectionCard>,
    },
    DetailLoaded(CollectionDetail),
    ArtistLoaded(ArtistDetail),
    LyricsLoaded {
        song_id: String,
        lines: Vec<LyricLine>,
    },
    SongRatingLoaded {
        song_id: String,
        loved: bool,
    },
    Toast {
        text: String,
        is_error: bool,
    },
    AuthUpdated,
}

fn parse_cards(val: Option<&Value>) -> Vec<CollectionCard> {
    val.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|v| CollectionCard {
                    id: v.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                    col_type: v
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("albums")
                        .to_string(),
                    name: v.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                    subtitle: v
                        .get("subtitle")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    artwork: v
                        .get("artwork")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                })
                .filter(|c| !c.id.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn parse_artists(val: Option<&Value>) -> Vec<ArtistCard> {
    val.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|v| ArtistCard {
                    id: v.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                    name: v.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                    subtitle: v
                        .get("subtitle")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    artwork: v
                        .get("artwork")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                })
                .filter(|a| !a.id.is_empty() && !a.name.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn parse_tracks(val: Option<&Value>) -> Vec<AgentTrack> {
    val.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| serde_json::from_value::<AgentTrack>(v.clone()).ok())
                .collect()
        })
        .unwrap_or_default()
}

fn parse_timed_words(val: Option<&Value>) -> Option<Vec<TimedWord>> {
    let arr = val.and_then(Value::as_array)?;
    let words: Vec<TimedWord> = arr
        .iter()
        .filter_map(|w| {
            let text = w.get("text").and_then(Value::as_str)?.to_string();
            if text.is_empty() {
                return None;
            }
            Some(TimedWord {
                start: w.get("start").and_then(Value::as_i64),
                end: w.get("end").and_then(Value::as_i64),
                text,
            })
        })
        .collect();
    if words.is_empty() {
        None
    } else {
        Some(words)
    }
}

fn format_time(sec: f64) -> String {
    if !sec.is_finite() || sec < 0.0 {
        return "0:00".to_string();
    }
    let total = sec.floor() as u64;
    let m = total / 60;
    let s = total % 60;
    format!("{m}:{s:02}")
}

fn format_ms(ms: u64) -> String {
    format_time((ms as f64) / 1000.0)
}

pub struct NyxAppView {
    rt: tokio::runtime::Handle,
    rpc: Arc<DiscordRpcState>,
    tx: Sender<UiMsg>,
    rx: Receiver<UiMsg>,
    focus_handle: FocusHandle,

    settings: GpuiSettings,
    active_view: ActiveView,
    nav_history: Vec<ActiveView>,
    input_target: InputTarget,
    search_query: String,
    token_input: String,
    loading_text: Option<String>,

    // Data
    shelves: Vec<ShelfData>,
    top_albums: Vec<CollectionCard>,
    top_playlists: Vec<CollectionCard>,
    top_songs: Vec<AgentTrack>,
    playlists: Vec<CollectionCard>,
    lib_albums: Vec<CollectionCard>,
    lib_songs: Vec<AgentTrack>,
    recent_tracks: Vec<AgentTrack>,

    search_term_shown: String,
    search_songs: Vec<AgentTrack>,
    search_artists: Vec<ArtistCard>,
    search_albums: Vec<CollectionCard>,
    search_playlists: Vec<CollectionCard>,

    detail: Option<CollectionDetail>,
    artist_detail: Option<ArtistDetail>,

    // Playback, Ratings & Immersive Lyrics
    snap: NativePlaybackSnapshot,
    install_version: Option<String>,
    immersive_open: bool,
    immersive_tab: ImmersiveTab,
    lyrics_song_id: String,
    lyrics_lines: Vec<LyricLine>,
    lyrics_loading: bool,
    last_active_lyric_idx: Option<usize>,

    loved_song_id: String,
    is_loved: bool,
    pre_mute_volume: f64,

    // Discord RPC dedupe
    last_rpc_key: String,
    last_rpc_pos: f64,
    last_rpc_at: Option<Instant>,

    // UI polish
    last_art_epoch: u64,
    toast: Option<(String, bool, Instant)>,
    scroll_handle: ScrollHandle,
    lyrics_scroll_handle: ScrollHandle,
}

impl NyxAppView {
    pub fn new(
        rt: tokio::runtime::Handle,
        rpc: Arc<DiscordRpcState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window);

        let install = amp_compat::detect_install_info(None);
        let snap = am_agent::get_snapshot();
        let loaded_settings = settings::load_settings();

        let view = Self {
            rt,
            rpc,
            tx,
            rx,
            focus_handle,
            settings: loaded_settings,
            active_view: ActiveView::Home,
            nav_history: Vec::new(),
            input_target: InputTarget::None,
            search_query: String::new(),
            token_input: String::new(),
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
            snap,
            install_version: install.package_version,
            immersive_open: false,
            immersive_tab: ImmersiveTab::Lyrics,
            lyrics_song_id: String::new(),
            lyrics_lines: Vec::new(),
            lyrics_loading: false,
            last_active_lyric_idx: None,
            loved_song_id: String::new(),
            is_loved: false,
            pre_mute_volume: 0.7,
            last_rpc_key: String::new(),
            last_rpc_pos: 0.0,
            last_rpc_at: None,
            last_art_epoch: art_cache::art_epoch(),
            toast: None,
            scroll_handle: ScrollHandle::new(),
            lyrics_scroll_handle: ScrollHandle::new(),
        };

        view.load_home();
        if am_api::is_authorized() {
            view.load_library();
        }

        // Lightweight UI event pump (80ms for crisp karaoke word timing when playing;
        // 0% idle redraw when paused & unchanged).
        cx.spawn(async move |entity, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                let keep_going = entity.update(cx, |this, cx| {
                    if this.poll_updates() {
                        cx.notify();
                    }
                });
                if keep_going.is_err() {
                    break;
                }
            }
        })
        .detach();

        view
    }

    fn current_theme(&self) -> ThemeColors {
        let dom = self
            .snap
            .now_playing
            .as_ref()
            .and_then(|t| {
                let u = if !t.artwork_small.is_empty() {
                    t.artwork_small.as_str()
                } else {
                    t.artwork.as_str()
                };
                art_cache::get_dominant_color(u)
                    .or_else(|| art_cache::get_dominant_color(&t.artwork))
            });
        compute_theme(&self.settings, dom)
    }

    fn navigate_to(&mut self, target: ActiveView) {
        if self.active_view != target {
            self.nav_history.push(self.active_view.clone());
            if self.nav_history.len() > 24 {
                self.nav_history.remove(0);
            }
            self.active_view = target;
            self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        }
        self.immersive_open = false;
        self.input_target = InputTarget::None;
    }

    fn navigate_back(&mut self) {
        if self.immersive_open {
            self.immersive_open = false;
            return;
        }
        if let Some(prev) = self.nav_history.pop() {
            self.active_view = prev;
            self.input_target = InputTarget::None;
        }
    }

    fn save_settings_now(&self) {
        settings::save_settings(&self.settings);
    }

    fn sync_discord_rpc(&mut self, force: bool) {
        if !self.settings.discord_rpc {
            if self.last_rpc_key != "disabled" {
                self.last_rpc_key = "disabled".to_string();
                self.rpc.update(DiscordActivityPayload {
                    enabled: false,
                    client_id: discord_rpc::DEFAULT_DISCORD_APP_ID.to_string(),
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
            return;
        };
        let key = format!("{}|{}", tr.effective_id(), self.snap.playing);
        let pos = self.snap.position_sec;
        let expected_pos = self
            .last_rpc_at
            .map(|t| {
                if self.snap.playing {
                    self.last_rpc_pos + t.elapsed().as_secs_f64()
                } else {
                    self.last_rpc_pos
                }
            })
            .unwrap_or(pos);
        let seek_jumped = (pos - expected_pos).abs() > 3.0;
        let stale = self
            .last_rpc_at
            .map(|t| t.elapsed() >= Duration::from_secs(20))
            .unwrap_or(true);

        if force || key != self.last_rpc_key || (self.snap.playing && (seek_jumped || stale)) {
            self.last_rpc_key = key;
            self.last_rpc_pos = pos;
            self.last_rpc_at = Some(Instant::now());
            self.rpc.update(DiscordActivityPayload {
                enabled: true,
                client_id: discord_rpc::DEFAULT_DISCORD_APP_ID.to_string(),
                playing: self.snap.playing,
                title: tr.title.clone(),
                artist: tr.artist.clone(),
                album: tr.album.clone(),
                artwork_url: tr.artwork.clone(),
                position_sec: pos,
                duration_sec: self.snap.duration_sec.max(tr.duration_sec()),
            });
        }
    }

    fn current_active_lyric_idx(&self) -> Option<usize> {
        if self.lyrics_lines.is_empty() {
            return None;
        }
        let pos_ms = (self.snap.position_sec * 1000.0) as i64;
        let mut active: Option<usize> = None;
        for (i, line) in self.lyrics_lines.iter().enumerate() {
            if let Some(st) = line.start {
                if st <= pos_ms + 120 {
                    active = Some(i);
                }
            }
        }
        active
    }

    fn poll_updates(&mut self) -> bool {
        let mut dirty = false;

        while let Ok(msg) = self.rx.try_recv() {
            dirty = true;
            match msg {
                UiMsg::HomeLoaded {
                    shelves,
                    top_albums,
                    top_playlists,
                    top_songs,
                } => {
                    self.shelves = shelves;
                    self.top_albums = top_albums;
                    self.top_playlists = top_playlists;
                    self.top_songs = top_songs;
                    self.loading_text = None;
                }
                UiMsg::LibraryLoaded {
                    playlists,
                    albums,
                    songs,
                    recent,
                } => {
                    self.playlists = playlists;
                    self.lib_albums = albums;
                    self.lib_songs = songs;
                    self.recent_tracks = recent;
                }
                UiMsg::SearchLoaded {
                    term,
                    songs,
                    artists,
                    albums,
                    playlists,
                } => {
                    self.search_term_shown = term;
                    self.search_songs = songs;
                    self.search_artists = artists;
                    self.search_albums = albums;
                    self.search_playlists = playlists;
                    self.loading_text = None;
                }
                UiMsg::DetailLoaded(detail) => {
                    self.detail = Some(detail);
                    self.navigate_to(ActiveView::Detail);
                    self.loading_text = None;
                }
                UiMsg::ArtistLoaded(artist) => {
                    self.artist_detail = Some(artist);
                    self.navigate_to(ActiveView::Artist);
                    self.loading_text = None;
                }
                UiMsg::LyricsLoaded { song_id, lines } => {
                    if song_id == self.lyrics_song_id {
                        self.lyrics_lines = lines;
                        self.lyrics_loading = false;
                        self.last_active_lyric_idx = None;
                    }
                }
                UiMsg::SongRatingLoaded { song_id, loved } => {
                    if song_id == self.loved_song_id {
                        self.is_loved = loved;
                    }
                }
                UiMsg::Toast { text, is_error } => {
                    self.toast = Some((text, is_error, Instant::now() + Duration::from_secs(4)));
                }
                UiMsg::AuthUpdated => {
                    self.load_home();
                    self.load_library();
                }
            }
        }

        // Expire toast
        if let Some((_, _, until)) = self.toast {
            if Instant::now() >= until {
                self.toast = None;
                dirty = true;
            }
        }

        // Artwork newly cached
        let art_ep = art_cache::art_epoch();
        if art_ep != self.last_art_epoch {
            self.last_art_epoch = art_ep;
            dirty = true;
        }

        // Playback snapshot sync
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

        if fresh.playing
            || fresh.connected != self.snap.connected
            || fresh.playing != self.snap.playing
            || (fresh.position_sec - self.snap.position_sec).abs() > 0.12
            || (fresh.volume - self.snap.volume).abs() > 0.01
            || fresh.shuffle_mode != self.snap.shuffle_mode
            || fresh.repeat_mode != self.snap.repeat_mode
            || fresh.audio_format != self.snap.audio_format
            || prev_id != next_id
            || fresh.queue.len() != self.snap.queue.len()
        {
            self.snap = fresh;
            dirty = true;
        }

        // Auto-fetch lyrics & song rating whenever the active song changes
        if !next_id.is_empty() && next_id != self.lyrics_song_id {
            let cat_id = self
                .snap
                .now_playing
                .as_ref()
                .map(|t| {
                    if !t.catalog_id.is_empty() {
                        t.catalog_id.clone()
                    } else {
                        t.id.clone()
                    }
                })
                .unwrap_or_default();
            self.fetch_lyrics(next_id.clone(), cat_id.clone());
            self.fetch_song_rating(next_id, cat_id);
            dirty = true;
        }

        // Auto-scroll active lyric line smoothly when it advances
        if self.immersive_open && self.immersive_tab == ImmersiveTab::Lyrics {
            let cur_idx = self.current_active_lyric_idx();
            if cur_idx != self.last_active_lyric_idx {
                self.last_active_lyric_idx = cur_idx;
                if let Some(idx) = cur_idx {
                    self.lyrics_scroll_handle
                        .scroll_to_item(idx.saturating_sub(1));
                }
            }
        }

        self.sync_discord_rpc(false);

        dirty
    }

    fn show_toast(&mut self, text: impl Into<String>, is_error: bool) {
        self.toast = Some((
            text.into(),
            is_error,
            Instant::now() + Duration::from_secs(4),
        ));
    }

    fn load_home(&self) {
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match am_api::rpc_get_home(&json!({ "lang": "zh-TW" })).await {
                Ok(v) => {
                    let shelves = v
                        .get("shelves")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .map(|s| ShelfData {
                                    title: s
                                        .get("title")
                                        .and_then(Value::as_str)
                                        .unwrap_or("為你推薦")
                                        .to_string(),
                                    items: parse_cards(s.get("items")),
                                })
                                .filter(|s| !s.items.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    let top_albums = parse_cards(v.get("topAlbums"));
                    let top_playlists = parse_cards(v.get("topPlaylists"));
                    let top_songs = parse_tracks(v.get("topSongs"));
                    let _ = tx.send(UiMsg::HomeLoaded {
                        shelves,
                        top_albums,
                        top_playlists,
                        top_songs,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("載入首頁失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    fn load_library(&self) {
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            if let Ok(v) = am_api::rpc_get_library().await {
                let _ = tx.send(UiMsg::LibraryLoaded {
                    playlists: parse_cards(v.get("playlists")),
                    albums: parse_cards(v.get("albums")),
                    songs: parse_tracks(v.get("songs")),
                    recent: parse_tracks(v.get("recentTracks")),
                });
            }
        });
    }

    fn run_search(&mut self) {
        let term = self.search_query.trim().to_string();
        if term.is_empty() {
            return;
        }
        self.navigate_to(ActiveView::Search);
        self.loading_text = Some(format!("搜尋「{term}」中…"));
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match am_api::rpc_search(&json!({ "term": term, "lang": "zh-TW" })).await {
                Ok(v) => {
                    let _ = tx.send(UiMsg::SearchLoaded {
                        term,
                        songs: parse_tracks(v.get("songs")),
                        artists: parse_artists(v.get("artists")),
                        albums: parse_cards(v.get("albums")),
                        playlists: parse_cards(v.get("playlists")),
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

    fn open_collection(&mut self, col_type: String, id: String) {
        self.immersive_open = false;
        self.loading_text = Some("載入曲目清單中…".to_string());
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match am_api::rpc_get_collection_detail(
                &json!({ "type": col_type, "id": id, "lang": "zh-TW" }),
            )
            .await
            {
                Ok(v) => {
                    if let Some(d) = v.get("detail") {
                        let detail = CollectionDetail {
                            id: d.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                            col_type: d
                                .get("type")
                                .and_then(Value::as_str)
                                .unwrap_or("playlists")
                                .to_string(),
                            name: d.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                            subtitle: d
                                .get("subtitle")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            description: d
                                .get("description")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            artwork: d
                                .get("artwork")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            tracks: parse_tracks(d.get("tracks")),
                        };
                        let _ = tx.send(UiMsg::DetailLoaded(detail));
                    }
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("無法開啟歌單／專輯：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    fn open_artist(&mut self, artist_id: String, artist_name: String, song_catalog_id: String) {
        if artist_id.trim().is_empty()
            && artist_name.trim().is_empty()
            && song_catalog_id.trim().is_empty()
        {
            return;
        }
        self.immersive_open = false;
        let label = if !artist_name.is_empty() {
            format!("正在載入藝人「{artist_name}」…")
        } else {
            "正在載入藝人頁面…".to_string()
        };
        self.loading_text = Some(label);
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let params = json!({
                "artistId": artist_id,
                "artistName": artist_name,
                "songCatalogId": song_catalog_id,
                "lang": "zh-TW",
            });
            match am_api::rpc_get_artist_detail(&params).await {
                Ok(v) => {
                    if let Some(a) = v.get("artist") {
                        let genres = a
                            .get("genres")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(Value::as_str)
                                    .map(str::to_string)
                                    .collect()
                            })
                            .unwrap_or_default();
                        let detail = ArtistDetail {
                            id: a.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                            name: a.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                            artwork: a
                                .get("artwork")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            genres,
                            bio: a.get("bio").and_then(Value::as_str).unwrap_or("").to_string(),
                            top_songs: parse_tracks(a.get("topSongs")),
                            albums: parse_cards(a.get("albums")),
                            singles: parse_cards(a.get("singles")),
                        };
                        let _ = tx.send(UiMsg::ArtistLoaded(detail));
                    }
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("無法開啟藝人頁：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    fn fetch_lyrics(&mut self, song_id: String, catalog_id: String) {
        self.lyrics_song_id = song_id.clone();
        self.lyrics_lines.clear();
        self.lyrics_loading = true;
        self.last_active_lyric_idx = None;
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let lines = match am_api::rpc_get_lyrics(&json!({ "catalogId": catalog_id })).await {
                Ok(v) => v
                    .get("lines")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|item| {
                                Some(LyricLine {
                                    start: item.get("start").and_then(Value::as_i64),
                                    end: item.get("end").and_then(Value::as_i64),
                                    text: item
                                        .get("text")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_string(),
                                    words: parse_timed_words(item.get("words")),
                                    bg_text: item
                                        .get("bgText")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_string(),
                                    bg_words: parse_timed_words(item.get("bgWords")),
                                    is_alt_voice: item
                                        .get("isAltVoice")
                                        .and_then(Value::as_bool)
                                        .unwrap_or(false),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                Err(_) => Vec::new(),
            };
            let _ = tx.send(UiMsg::LyricsLoaded { song_id, lines });
        });
    }

    fn fetch_song_rating(&mut self, song_id: String, catalog_id: String) {
        self.loved_song_id = song_id.clone();
        self.is_loved = false;
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let loved = am_api::rpc_get_song_rating(&json!({
                "catalogId": catalog_id,
                "id": song_id,
            }))
            .await
            .ok()
            .and_then(|v| v.get("loved").and_then(Value::as_bool))
            .unwrap_or(false);
            let _ = tx.send(UiMsg::SongRatingLoaded { song_id, loved });
        });
    }

    fn toggle_love_current(&mut self) {
        let Some(ref tr) = self.snap.now_playing else {
            return;
        };
        if !am_api::is_authorized() {
            self.show_toast("請先在設定匯入 Apple Music 帳號 Token", true);
            return;
        }
        let song_id = tr.effective_id().to_string();
        let catalog_id = if !tr.catalog_id.is_empty() {
            tr.catalog_id.clone()
        } else {
            tr.id.clone()
        };
        let next_loved = !self.is_loved;
        self.is_loved = next_loved;
        self.loved_song_id = song_id.clone();
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match am_api::rpc_set_song_rating(
                &json!({ "catalogId": catalog_id, "id": song_id }),
                next_loved,
            )
            .await
            {
                Ok(_) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: if next_loved {
                            "已標記為喜愛歌曲".to_string()
                        } else {
                            "已取消喜愛標記".to_string()
                        },
                        is_error: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::SongRatingLoaded {
                        song_id,
                        loved: !next_loved,
                    });
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("更新喜愛狀態失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    fn play_tracks(&self, tracks: Vec<AgentTrack>, start_idx: usize, shuffle: bool) {
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let res = tokio::task::spawn_blocking(move || {
                am_agent::play_tracks(tracks, start_idx, shuffle, true)
            })
            .await;
            match res {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("播放失敗：{e}"),
                        is_error: true,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("播放執行緒異常：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    fn send_control(&self, action: &'static str, value: Option<f64>) {
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let res = tokio::task::spawn_blocking(move || am_agent::control(action, value)).await;
            if let Ok(Err(e)) = res {
                let _ = tx.send(UiMsg::Toast {
                    text: format!("控制失敗：{e}"),
                    is_error: true,
                });
            }
        });
    }

    fn test_agent_connection(&self) {
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match tokio::task::spawn_blocking(am_agent::connect).await {
                Ok(Ok(())) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: "原生無損服務 AMPLibraryAgent 連線成功".to_string(),
                        is_error: false,
                    });
                }
                Ok(Err(e)) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: e,
                        is_error: true,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("連線異常：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    fn verify_and_save_raw_token(&self, raw: String) {
        if raw.trim().is_empty() {
            return;
        }
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match am_api::set_and_verify_credentials(&raw, None, None, None, None).await {
                Ok(store) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("授權驗證成功（地區：{}）", store.storefront.to_uppercase()),
                        is_error: false,
                    });
                    let _ = tx.send(UiMsg::AuthUpdated);
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: e,
                        is_error: true,
                    });
                }
            }
        });
    }

    fn save_token(&mut self) {
        let raw = self.token_input.trim().to_string();
        if raw.is_empty() {
            return;
        }
        self.token_input.clear();
        self.verify_and_save_raw_token(raw);
    }

    fn import_token_from_clipboard(&mut self, cx: &mut Context<Self>) {
        if let Some(clip) = cx.read_from_clipboard().and_then(|c| c.text()) {
            let trimmed = clip.trim().to_string();
            if trimmed.len() < 16 {
                self.show_toast("剪貼簿內容看起來不是有效的 Apple Music Token", true);
                return;
            }
            self.show_toast("正在驗證剪貼簿中的 Token…", false);
            self.verify_and_save_raw_token(trimmed);
        } else {
            self.show_toast("剪貼簿目前沒有文字內容", true);
        }
    }

    fn open_browser_login(&mut self) {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", "https://music.apple.com"])
            .spawn();
        self.show_toast(
            "已開啟系統瀏覽器：登入後複製 media-user-token，再按「一鍵從剪貼簿匯入」",
            false,
        );
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let ctrl = ev.keystroke.modifiers.control;

        if key == "escape" {
            if self.immersive_open {
                self.immersive_open = false;
                cx.notify();
                return;
            }
            if self.input_target != InputTarget::None {
                self.input_target = InputTarget::None;
                cx.notify();
                return;
            }
        }

        if self.input_target == InputTarget::None {
            if key == "space" {
                self.send_control("toggle", None);
                return;
            }
            if key == "/" {
                self.input_target = InputTarget::Search;
                cx.notify();
                return;
            }
            if key == "l" && !ctrl {
                self.immersive_open = !self.immersive_open;
                cx.notify();
                return;
            }
            return;
        }

        // Text editing for Search or Token box
        if ctrl && key.eq_ignore_ascii_case("v") {
            if let Some(clip) = cx.read_from_clipboard().and_then(|c| c.text()) {
                match self.input_target {
                    InputTarget::Search => self.search_query.push_str(clip.trim()),
                    InputTarget::Token => self.token_input.push_str(clip.trim()),
                    InputTarget::None => {}
                }
                cx.notify();
            }
            return;
        }

        match key {
            "backspace" => {
                match self.input_target {
                    InputTarget::Search => {
                        self.search_query.pop();
                    }
                    InputTarget::Token => {
                        self.token_input.pop();
                    }
                    InputTarget::None => {}
                }
                cx.notify();
            }
            "enter" => {
                match self.input_target {
                    InputTarget::Search => self.run_search(),
                    InputTarget::Token => self.save_token(),
                    InputTarget::None => {}
                }
                cx.notify();
            }
            _ => {
                if !ctrl && !ev.keystroke.modifiers.alt {
                    if let Some(ref ch) = ev.keystroke.key_char {
                        if !ch.chars().all(char::is_control) {
                            match self.input_target {
                                InputTarget::Search => self.search_query.push_str(ch),
                                InputTarget::Token => self.token_input.push_str(ch),
                                InputTarget::None => {}
                            }
                            cx.notify();
                        }
                    }
                }
            }
        }
    }

    fn artwork_elem(&self, t: ThemeColors, url: &str, size_px: f32, radius_px: f32) -> Div {
        let local: Option<PathBuf> = art_cache::get_or_fetch(url, &self.rt);
        let base = div()
            .w(px(size_px))
            .h(px(size_px))
            .rounded(px(radius_px))
            .overflow_hidden()
            .bg(rgb(t.bg_card_hover))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0();
        if let Some(path) = local {
            base.child(
                img(path)
                    .w(px(size_px))
                    .h(px(size_px))
                    .rounded(px(radius_px))
                    .object_fit(ObjectFit::Cover),
            )
        } else {
            let icon_sz = (size_px * 0.36).clamp(12.0, 42.0);
            base.child(icon_svg("icons/music.svg", icon_sz, t.text_muted))
        }
    }

    fn quality_badge(&self) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(ref fmt) = self.snap.audio_format {
            parts.push(fmt.to_uppercase());
        }
        match (self.snap.bit_depth, self.snap.sample_rate) {
            (Some(bd), Some(sr)) if sr >= 1000 => {
                parts.push(format!("{bd}-bit / {:.1} kHz", (sr as f64) / 1000.0));
            }
            (_, Some(sr)) if sr >= 1000 => {
                parts.push(format!("{:.1} kHz", (sr as f64) / 1000.0));
            }
            _ => {}
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(" · "))
        }
    }

    fn render_titlebar(&self, t: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        let qual = self.quality_badge();
        let can_back = self.immersive_open || !self.nav_history.is_empty();

        div()
            .h(px(44.0))
            .w_full()
            .px(px(14.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .bg(rgb(t.bg_sidebar))
            .border_b_1()
            .border_color(rgba(t.border_subtle))
            // Left: brand + back + badges
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(7.0))
                            .bg(rgb(t.accent_strong))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon_svg("icons/brand.svg", 14.0, 0xffffff)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(t.text_primary))
                            .child("Nyx"),
                    )
                    .when(can_back, |el| {
                        el.child(
                            div()
                                .id("btn-nav-back")
                                .w(px(28.0))
                                .h(px(26.0))
                                .rounded(px(7.0))
                                .bg(rgb(t.bg_surface))
                                .border_1()
                                .border_color(rgba(t.border_subtle))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(rgb(t.bg_card_hover)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.navigate_back();
                                    cx.notify();
                                }))
                                .child(icon_svg("icons/back.svg", 14.0, t.text_primary)),
                        )
                    })
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(999.0))
                            .bg(rgba(t.accent_soft))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(t.accent))
                            .child("Native GPUI · Zero WebView2"),
                    )
                    .when_some(qual, |el, q| {
                        el.child(
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(999.0))
                                .bg(rgba(0x34d39926))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(GREEN_OK))
                                .child(q),
                        )
                    }),
            )
            // Center: native OS drag region
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            // Right: window controls
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("win-min")
                            .w(px(32.0))
                            .h(px(28.0))
                            .rounded(px(7.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgba(t.hover_wash)))
                            .on_click(|_, window, _| window.minimize_window())
                            .child(icon_svg("icons/win-min.svg", 13.0, t.text_secondary)),
                    )
                    .child(
                        div()
                            .id("win-max")
                            .w(px(32.0))
                            .h(px(28.0))
                            .rounded(px(7.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgba(t.hover_wash)))
                            .on_click(|_, window, _| window.zoom_window())
                            .child(icon_svg("icons/win-max.svg", 12.0, t.text_secondary)),
                    )
                    .child(
                        div()
                            .id("win-close")
                            .w(px(32.0))
                            .h(px(28.0))
                            .rounded(px(7.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(0xe11d48)))
                            .on_click(cx.listener(|this, _, window, _| {
                                this.rpc.shutdown();
                                am_agent::disconnect();
                                window.remove_window();
                            }))
                            .child(icon_svg("icons/win-close.svg", 13.0, t.text_secondary)),
                    ),
            )
    }

    fn render_sidebar(&self, t: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        let auth = am_api::get_auth_snapshot();
        let authed = !auth.user_token.trim().is_empty();
        let user_label = if !auth.user_name.is_empty() {
            auth.user_name.clone()
        } else if authed {
            format!("Apple Music ({})", auth.storefront.to_uppercase())
        } else {
            "尚未匯入帳號 Token".to_string()
        };

        let nav_btn =
            |id: &'static str, icon_path: &'static str, label: &'static str, target: ActiveView| {
                let active = !self.immersive_open && self.active_view == target;
                let fg = if active { t.accent } else { t.text_secondary };
                div()
                    .id(id)
                    .w_full()
                    .px(px(11.0))
                    .py(px(8.0))
                    .rounded(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .cursor_pointer()
                    .text_sm()
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .bg(if active {
                        rgba(t.accent_soft)
                    } else {
                        rgba(0x00000000)
                    })
                    .text_color(rgb(fg))
                    .hover(move |s| {
                        if active {
                            s
                        } else {
                            s.bg(rgba(t.hover_wash)).text_color(rgb(t.text_primary))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.navigate_to(target.clone());
                        cx.notify();
                    }))
                    .child(icon_svg(icon_path, 16.0, fg))
                    .child(label)
            };

        let search_focused = self.input_target == InputTarget::Search;
        let search_display = if self.search_query.is_empty() {
            if search_focused {
                "輸入關鍵字後按 Enter…".to_string()
            } else {
                "搜尋歌曲、藝人… (/)".to_string()
            }
        } else if search_focused {
            format!("{}|", self.search_query)
        } else {
            self.search_query.clone()
        };

        div()
            .w(px(240.0))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .justify_between()
            .p(px(14.0))
            .bg(rgb(t.bg_sidebar))
            .border_r_1()
            .border_color(rgba(t.border_subtle))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .overflow_hidden()
                    // Search box
                    .child(
                        div()
                            .id("sidebar-search-box")
                            .w_full()
                            .px(px(10.0))
                            .py(px(8.0))
                            .rounded(px(10.0))
                            .bg(rgb(t.bg_surface))
                            .border_1()
                            .border_color(if search_focused {
                                rgb(t.accent)
                            } else {
                                rgba(t.border_subtle)
                            })
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .cursor_text()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.input_target = InputTarget::Search;
                                this.focus_handle.focus(window);
                                cx.notify();
                            }))
                            .child(icon_svg(
                                "icons/search.svg",
                                14.0,
                                if search_focused {
                                    t.accent
                                } else {
                                    t.text_muted
                                },
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_sm()
                                    .text_color(if self.search_query.is_empty() {
                                        rgb(t.text_muted)
                                    } else {
                                        rgb(t.text_primary)
                                    })
                                    .child(search_display),
                            ),
                    )
                    // Main nav
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(nav_btn("nav-home", "icons/home.svg", "首頁", ActiveView::Home))
                            .child(nav_btn(
                                "nav-discover",
                                "icons/compass.svg",
                                "新發現與排行",
                                ActiveView::Discover,
                            ))
                            .child(nav_btn(
                                "nav-search",
                                "icons/search.svg",
                                "搜尋結果",
                                ActiveView::Search,
                            ))
                            .child(
                                div()
                                    .pt(px(10.0))
                                    .pb(px(3.0))
                                    .px(px(10.0))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(t.text_muted))
                                    .child("資料庫"),
                            )
                            .child(nav_btn(
                                "nav-recent",
                                "icons/clock.svg",
                                "最近播放",
                                ActiveView::Recent,
                            ))
                            .child(nav_btn(
                                "nav-songs",
                                "icons/music.svg",
                                "歌曲",
                                ActiveView::Songs,
                            ))
                            .child(nav_btn(
                                "nav-albums",
                                "icons/disc.svg",
                                "專輯",
                                ActiveView::Albums,
                            ))
                            .child(
                                div()
                                    .pt(px(10.0))
                                    .pb(px(3.0))
                                    .px(px(10.0))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(t.text_muted))
                                    .child("自訂"),
                            )
                            .child(nav_btn(
                                "nav-settings",
                                "icons/settings.svg",
                                "外觀與設定",
                                ActiveView::Settings,
                            )),
                    )
                    // Playlists
                    .when(!self.playlists.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    div()
                                        .pt(px(6.0))
                                        .pb(px(3.0))
                                        .px(px(10.0))
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(t.text_muted))
                                        .child("播放列表"),
                                )
                                .children(self.playlists.iter().take(9).enumerate().map(
                                    |(idx, pl)| {
                                        let pl_id = pl.id.clone();
                                        let pl_type = pl.col_type.clone();
                                        let pl_name = pl.name.clone();
                                        let pl_art = pl.artwork.clone();
                                        div()
                                            .id(("pl-nav", idx))
                                            .w_full()
                                            .px(px(10.0))
                                            .py(px(6.0))
                                            .rounded(px(9.0))
                                            .flex()
                                            .items_center()
                                            .gap(px(9.0))
                                            .cursor_pointer()
                                            .text_sm()
                                            .text_color(rgb(t.text_secondary))
                                            .hover(move |s| {
                                                s.bg(rgba(t.hover_wash))
                                                    .text_color(rgb(t.text_primary))
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_collection(pl_type.clone(), pl_id.clone());
                                                cx.notify();
                                            }))
                                            .child(self.artwork_elem(t, &pl_art, 22.0, 5.0))
                                            .child(
                                                div()
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .child(pl_name),
                                            )
                                    },
                                )),
                        )
                    }),
            )
            // Bottom User Pill
            .child(
                div()
                    .id("sidebar-user-pill")
                    .w_full()
                    .px(px(12.0))
                    .py(px(10.0))
                    .rounded(px(12.0))
                    .bg(rgb(t.bg_surface))
                    .border_1()
                    .border_color(rgba(t.border_subtle))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgb(t.bg_card_hover)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.navigate_to(ActiveView::Settings);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(9.0))
                            .h(px(9.0))
                            .rounded(px(999.0))
                            .flex_shrink_0()
                            .bg(if authed {
                                rgb(GREEN_OK)
                            } else {
                                rgb(AMBER_WARN)
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(t.text_primary))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .child(user_label),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child(if self.snap.connected {
                                        "AMPLibraryAgent 已連線"
                                    } else {
                                        "原生無損引擎就緒"
                                    }),
                            ),
                    ),
            )
    }

    fn render_card_grid(
        &self,
        t: ThemeColors,
        section_id: &'static str,
        cards: &[CollectionCard],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_wrap()
            .gap(px(16.0))
            .children(cards.iter().enumerate().map(|(i, c)| {
                let id = c.id.clone();
                let ctype = c.col_type.clone();
                let name = c.name.clone();
                let sub = c.subtitle.clone();
                let art = c.artwork.clone();
                div()
                    .id((section_id, i))
                    .w(px(176.0))
                    .p(px(11.0))
                    .rounded(px(14.0))
                    .bg(rgb(t.bg_card))
                    .border_1()
                    .border_color(rgba(t.border_subtle))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgb(t.bg_card_hover)).border_color(rgba(t.border_bright)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_collection(ctype.clone(), id.clone());
                        cx.notify();
                    }))
                    .child(self.artwork_elem(t, &art, 152.0, 10.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .overflow_hidden()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(t.text_primary))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_secondary))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .child(sub),
                            ),
                    )
            }))
    }

    fn render_artist_row(
        &self,
        t: ThemeColors,
        artists: &[ArtistCard],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_wrap()
            .gap(px(12.0))
            .children(artists.iter().take(8).enumerate().map(|(idx, a)| {
                let aid = a.id.clone();
                let name = a.name.clone();
                let name_click = a.name.clone();
                let sub = a.subtitle.clone();
                let art = a.artwork.clone();
                div()
                    .id(("search-artist", idx))
                    .px(px(12.0))
                    .py(px(9.0))
                    .rounded(px(999.0))
                    .bg(rgb(t.bg_card))
                    .border_1()
                    .border_color(rgba(t.border_subtle))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgb(t.bg_card_hover)).border_color(rgba(t.border_bright)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_artist(aid.clone(), name_click.clone(), String::new());
                        cx.notify();
                    }))
                    .child(self.artwork_elem(t, &art, 34.0, 999.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(t.text_primary))
                                    .child(name),
                            )
                            .when(!sub.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(t.text_muted))
                                        .child(sub),
                                )
                            }),
                    )
            }))
    }

    fn render_track_rows(
        &self,
        t: ThemeColors,
        list_id: &'static str,
        tracks: &[AgentTrack],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active_id = self
            .snap
            .now_playing
            .as_ref()
            .map(|tr| tr.effective_id().to_string())
            .unwrap_or_default();
        let all_tracks = tracks.to_vec();

        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .children(tracks.iter().enumerate().map(|(idx, tr)| {
                let is_now = !active_id.is_empty() && tr.effective_id() == active_id;
                let queue_clone = all_tracks.clone();
                let queue_clone_right = all_tracks.clone();
                let title = tr.title.clone();
                let artist = tr.artist.clone();
                let artist_click = tr.artist.clone();
                let song_cid = if !tr.catalog_id.is_empty() {
                    tr.catalog_id.clone()
                } else {
                    tr.id.clone()
                };
                let album = tr.album.clone();
                let dur = format_ms(tr.duration_ms);
                let art = if !tr.artwork_small.is_empty() {
                    tr.artwork_small.clone()
                } else {
                    tr.artwork.clone()
                };

                div()
                    .w_full()
                    .px(px(12.0))
                    .py(px(7.0))
                    .rounded(px(10.0))
                    .bg(if is_now {
                        rgba(t.accent_soft)
                    } else {
                        rgba(0x00000000)
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .hover(move |s| {
                        if is_now {
                            s
                        } else {
                            s.bg(rgba(t.hover_wash))
                        }
                    })
                    // Artwork + Title/Artist column (Artwork + Title plays; Artist opens Artist Detail)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .flex_1()
                            .overflow_hidden()
                            .child(
                                div()
                                    .id((list_id, idx * 3))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.play_tracks(queue_clone.clone(), idx, false);
                                        cx.notify();
                                    }))
                                    .child(self.artwork_elem(t, &art, 42.0, 8.0)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .flex_1()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .id((list_id, idx * 3 + 1))
                                            .cursor_pointer()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if is_now {
                                                rgb(t.accent)
                                            } else {
                                                rgb(t.text_primary)
                                            })
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.play_tracks(
                                                    queue_clone_right.clone(),
                                                    idx,
                                                    false,
                                                );
                                                cx.notify();
                                            }))
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .child(
                                                div()
                                                    .id((list_id, idx * 3 + 2))
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .text_color(rgb(t.text_secondary))
                                                    .whitespace_nowrap()
                                                    .overflow_hidden()
                                                    .hover(move |s| s.text_color(rgb(t.accent)))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.open_artist(
                                                            String::new(),
                                                            artist_click.clone(),
                                                            song_cid.clone(),
                                                        );
                                                        cx.notify();
                                                    }))
                                                    .child(artist),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w(px(210.0))
                            .text_xs()
                            .text_color(rgb(t.text_muted))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(album),
                    )
                    .child(
                        div()
                            .w(px(48.0))
                            .text_xs()
                            .text_color(rgb(t.text_muted))
                            .flex()
                            .justify_end()
                            .child(dur),
                    )
            }))
    }

    fn render_setting_toggle(
        &self,
        t: ThemeColors,
        id: &'static str,
        title: &'static str,
        subtitle: &'static str,
        checked: bool,
        on_toggle: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .py(px(6.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(t.text_primary))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(t.text_secondary))
                            .child(subtitle),
                    ),
            )
            .child(
                div()
                    .id(id)
                    .w(px(44.0))
                    .h(px(24.0))
                    .p(px(3.0))
                    .rounded(px(999.0))
                    .bg(if checked {
                        rgb(t.accent_strong)
                    } else {
                        rgba(t.track_unfilled)
                    })
                    .flex()
                    .items_center()
                    .justify_end()
                    .when(!checked, |el| el.justify_start())
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        on_toggle(this, cx);
                    }))
                    .child(
                        div()
                            .w(px(18.0))
                            .h(px(18.0))
                            .rounded(px(999.0))
                            .bg(rgb(0xffffff)),
                    ),
            )
    }

    fn render_main_stage(&self, t: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content = div()
            .flex()
            .flex_col()
            .gap(px(24.0))
            .p(px(28.0))
            .pb(px(128.0));

        // Subtle cover-matched ambient top glow ribbon
        if self.settings.ambient_glow && self.snap.now_playing.is_some() {
            content = content.child(
                div()
                    .w_full()
                    .h(px(4.0))
                    .rounded(px(999.0))
                    .bg(rgba(t.ambient_glow)),
            );
        }

        if let Some(ref loading) = self.loading_text {
            content = content.child(
                div()
                    .px(px(14.0))
                    .py(px(10.0))
                    .rounded(px(10.0))
                    .bg(rgba(t.accent_soft))
                    .text_sm()
                    .text_color(rgb(t.accent))
                    .child(loading.clone()),
            );
        }

        match self.active_view {
            ActiveView::Home => {
                for (si, shelf) in self.shelves.iter().take(2).enumerate() {
                    let sec_id = if si == 0 { "shelf-0" } else { "shelf-1" };
                    content = content.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.text_primary))
                                    .child(shelf.title.clone()),
                            )
                            .child(self.render_card_grid(t, sec_id, &shelf.items, cx)),
                    );
                }
                if !self.top_albums.is_empty() {
                    content = content.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.text_primary))
                                    .child("熱門專輯"),
                            )
                            .child(self.render_card_grid(t, "top-albums", &self.top_albums, cx)),
                    );
                }
                if !self.top_songs.is_empty() {
                    content = content.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.text_primary))
                                    .child("熱門歌曲"),
                            )
                            .child(self.render_track_rows(t, "top-songs", &self.top_songs, cx)),
                    );
                }
            }
            ActiveView::Discover => {
                content = content.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(icon_svg("icons/compass.svg", 22.0, t.accent))
                        .child(
                            div()
                                .text_2xl()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(t.text_primary))
                                .child("新發現與排行"),
                        ),
                );
                if !self.top_playlists.is_empty() {
                    content = content.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.text_primary))
                                    .child("精選排行榜歌單"),
                            )
                            .child(self.render_card_grid(
                                t,
                                "disc-playlists",
                                &self.top_playlists,
                                cx,
                            )),
                    );
                }
                if !self.top_albums.is_empty() {
                    content = content.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.text_primary))
                                    .child("熱門專輯榜"),
                            )
                            .child(self.render_card_grid(t, "disc-albums", &self.top_albums, cx)),
                    );
                }
                if !self.top_songs.is_empty() {
                    content = content.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.text_primary))
                                    .child("即時單曲排行"),
                            )
                            .child(self.render_track_rows(t, "disc-songs", &self.top_songs, cx)),
                    );
                }
            }
            ActiveView::Search => {
                let heading = if self.search_term_shown.is_empty() {
                    "搜尋 Apple Music".to_string()
                } else {
                    format!("搜尋「{}」", self.search_term_shown)
                };
                content = content.child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(t.text_primary))
                        .child(heading),
                );
                if self.search_songs.is_empty()
                    && self.search_albums.is_empty()
                    && self.search_artists.is_empty()
                {
                    content = content.child(
                        div()
                            .text_sm()
                            .text_color(rgb(t.text_muted))
                            .child("點左上角搜尋欄（或按 / 鍵），輸入關鍵字後按 Enter 搜尋。"),
                    );
                } else {
                    if !self.search_artists.is_empty() {
                        content = content.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(t.text_secondary))
                                        .child("藝人"),
                                )
                                .child(self.render_artist_row(t, &self.search_artists, cx)),
                        );
                    }
                    if !self.search_songs.is_empty() {
                        content = content.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(t.text_secondary))
                                        .child("歌曲"),
                                )
                                .child(self.render_track_rows(
                                    t,
                                    "search-songs",
                                    &self.search_songs,
                                    cx,
                                )),
                        );
                    }
                    if !self.search_albums.is_empty() {
                        content = content.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(t.text_secondary))
                                        .child("專輯"),
                                )
                                .child(self.render_card_grid(
                                    t,
                                    "search-albums",
                                    &self.search_albums,
                                    cx,
                                )),
                        );
                    }
                    if !self.search_playlists.is_empty() {
                        content = content.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(t.text_secondary))
                                        .child("歌單"),
                                )
                                .child(self.render_card_grid(
                                    t,
                                    "search-playlists",
                                    &self.search_playlists,
                                    cx,
                                )),
                        );
                    }
                }
            }
            ActiveView::Recent => {
                content = content
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.text_primary))
                                    .child("最近播放"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(t.text_muted))
                                    .child(format!("{} 首歌曲", self.recent_tracks.len())),
                            ),
                    )
                    .child(self.render_track_rows(t, "recent-list", &self.recent_tracks, cx));
            }
            ActiveView::Songs => {
                content = content
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.text_primary))
                                    .child("資料庫歌曲"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(t.text_muted))
                                    .child(format!("{} 首", self.lib_songs.len())),
                            ),
                    )
                    .child(self.render_track_rows(t, "lib-songs", &self.lib_songs, cx));
            }
            ActiveView::Albums => {
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(t.text_primary))
                            .child("資料庫專輯"),
                    )
                    .child(self.render_card_grid(t, "lib-albums", &self.lib_albums, cx));
            }
            ActiveView::Detail => {
                if let Some(ref d) = self.detail {
                    let tracks_play = d.tracks.clone();
                    let tracks_shuf = d.tracks.clone();
                    let sub_name = d.subtitle.clone();
                    let sub_click = d.subtitle.clone();
                    let first_cid = d
                        .tracks
                        .first()
                        .map(|tr| {
                            if !tr.catalog_id.is_empty() {
                                tr.catalog_id.clone()
                            } else {
                                tr.id.clone()
                            }
                        })
                        .unwrap_or_default();
                    content = content
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(24.0))
                                .child(self.artwork_elem(t, &d.artwork, 176.0, 14.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .flex_1()
                                        .child(
                                            div()
                                                .text_2xl()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(t.text_primary))
                                                .child(d.name.clone()),
                                        )
                                        .when(!sub_name.is_empty(), |el| {
                                            el.child(
                                                div()
                                                    .flex()
                                                    .child(
                                                        div()
                                                            .id("detail-artist-link")
                                                            .cursor_pointer()
                                                            .text_base()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(rgb(t.accent))
                                                            .hover(move |s| {
                                                                s.text_color(rgb(t.text_primary))
                                                            })
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.open_artist(
                                                                        String::new(),
                                                                        sub_click.clone(),
                                                                        first_cid.clone(),
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child(sub_name),
                                                    ),
                                            )
                                        })
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(t.text_muted))
                                                .child(format!("{} 首歌曲", d.tracks.len())),
                                        )
                                        .child(
                                            div()
                                                .pt(px(6.0))
                                                .flex()
                                                .gap(px(10.0))
                                                .child(
                                                    div()
                                                        .id("detail-play-all")
                                                        .px(px(18.0))
                                                        .py(px(9.0))
                                                        .rounded(px(999.0))
                                                        .bg(rgb(t.accent_strong))
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(7.0))
                                                        .text_sm()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(rgb(0xffffff))
                                                        .cursor_pointer()
                                                        .hover(move |s| s.bg(rgb(t.accent)))
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.play_tracks(
                                                                    tracks_play.clone(),
                                                                    0,
                                                                    false,
                                                                );
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(icon_svg(
                                                            "icons/play.svg",
                                                            14.0,
                                                            0xffffff,
                                                        ))
                                                        .child("播放全部"),
                                                )
                                                .child(
                                                    div()
                                                        .id("detail-shuffle")
                                                        .px(px(16.0))
                                                        .py(px(9.0))
                                                        .rounded(px(999.0))
                                                        .bg(rgb(t.bg_card))
                                                        .border_1()
                                                        .border_color(rgba(t.border_bright))
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(7.0))
                                                        .text_sm()
                                                        .text_color(rgb(t.text_primary))
                                                        .cursor_pointer()
                                                        .hover(move |s| s.bg(rgb(t.bg_card_hover)))
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.play_tracks(
                                                                    tracks_shuf.clone(),
                                                                    0,
                                                                    true,
                                                                );
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(icon_svg(
                                                            "icons/shuffle.svg",
                                                            14.0,
                                                            t.text_primary,
                                                        ))
                                                        .child("隨機播放"),
                                                ),
                                        ),
                                ),
                        )
                        .child(self.render_track_rows(t, "detail-tracks", &d.tracks, cx));
                }
            }
            ActiveView::Artist => {
                if let Some(ref a) = self.artist_detail {
                    let top_play = a.top_songs.clone();
                    let genres_text = a.genres.join(" · ");
                    content = content.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(24.0))
                            .child(self.artwork_elem(t, &a.artwork, 168.0, 999.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.0))
                                    .flex_1()
                                    .child(
                                        div()
                                            .text_2xl()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(t.text_primary))
                                            .child(a.name.clone()),
                                    )
                                    .when(!genres_text.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(t.accent))
                                                .child(genres_text),
                                        )
                                    })
                                    .when(!a.bio.is_empty(), |el| {
                                        let short_bio: String = a.bio.chars().take(180).collect();
                                        let bio_show = if a.bio.chars().count() > 180 {
                                            format!("{short_bio}…")
                                        } else {
                                            short_bio
                                        };
                                        el.child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(t.text_secondary))
                                                .child(bio_show),
                                        )
                                    })
                                    .when(!a.top_songs.is_empty(), |el| {
                                        el.child(
                                            div().pt(px(6.0)).flex().child(
                                                div()
                                                    .id("artist-play-top")
                                                    .px(px(18.0))
                                                    .py(px(9.0))
                                                    .rounded(px(999.0))
                                                    .bg(rgb(t.accent_strong))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(7.0))
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(0xffffff))
                                                    .cursor_pointer()
                                                    .hover(move |s| s.bg(rgb(t.accent)))
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.play_tracks(
                                                                top_play.clone(),
                                                                0,
                                                                false,
                                                            );
                                                            cx.notify();
                                                        },
                                                    ))
                                                    .child(icon_svg(
                                                        "icons/play.svg",
                                                        14.0,
                                                        0xffffff,
                                                    ))
                                                    .child("播放熱門歌曲"),
                                            ),
                                        )
                                    }),
                            ),
                    );
                    if !a.top_songs.is_empty() {
                        content = content.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(t.text_primary))
                                        .child("熱門歌曲"),
                                )
                                .child(self.render_track_rows(t, "artist-top", &a.top_songs, cx)),
                        );
                    }
                    if !a.albums.is_empty() {
                        content = content.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(14.0))
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(t.text_primary))
                                        .child("專輯"),
                                )
                                .child(self.render_card_grid(t, "artist-albums", &a.albums, cx)),
                        );
                    }
                    if !a.singles.is_empty() {
                        content = content.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(14.0))
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(t.text_primary))
                                        .child("單曲與 EP"),
                                )
                                .child(self.render_card_grid(t, "artist-singles", &a.singles, cx)),
                        );
                    }
                }
            }
            ActiveView::Settings => {
                let auth = am_api::get_auth_snapshot();
                let authed = !auth.user_token.trim().is_empty();
                let ver = self
                    .snap
                    .package_version
                    .as_deref()
                    .or(self.install_version.as_deref())
                    .unwrap_or("未知");
                let status_line = if self.snap.connected {
                    if let Some(q) = self.quality_badge() {
                        format!("已連線 AMPLibraryAgent · v{ver} · {q}")
                    } else {
                        format!("已連線 AMPLibraryAgent · v{ver}")
                    }
                } else {
                    format!("原生服務待命（點歌或按測試連線啟用）· v{ver}")
                };

                let tok_focused = self.input_target == InputTarget::Token;
                let tok_display = if self.token_input.is_empty() {
                    if tok_focused {
                        "按 Ctrl+V 貼上 media-user-token 後按 Enter…".to_string()
                    } else {
                        "手動貼上 media-user-token 或 Cookie…".to_string()
                    }
                } else {
                    format!(
                        "{} ({} 字元)",
                        "•".repeat(self.token_input.len().min(18)),
                        self.token_input.len()
                    )
                };

                let lyr_sz = self.settings.lyrics_size.round() as i32;

                content = content
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(icon_svg("icons/settings.svg", 22.0, t.accent))
                            .child(
                                div()
                                    .text_2xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.text_primary))
                                    .child("外觀與系統設定"),
                            ),
                    )
                    // Card 1: Appearance & Experience
                    .child(
                        div()
                            .p(px(20.0))
                            .rounded(px(14.0))
                            .bg(rgb(t.bg_card))
                            .border_1()
                            .border_color(rgba(t.border_subtle))
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.text_primary))
                                    .child("外觀與歌詞體驗"),
                            )
                            // Theme segmented selector
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .py(px(4.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.0))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(t.text_primary))
                                                    .child("介面色彩主題"),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(t.text_secondary))
                                                    .child("即時切換深色曜石或柔和淺色介面"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap(px(4.0))
                                            .p(px(3.0))
                                            .rounded(px(10.0))
                                            .bg(rgb(t.bg_surface))
                                            .border_1()
                                            .border_color(rgba(t.border_subtle))
                                            .child(
                                                div()
                                                    .id("theme-dark")
                                                    .px(px(12.0))
                                                    .py(px(5.0))
                                                    .rounded(px(7.0))
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .bg(if !self.settings.light_theme {
                                                        rgb(t.accent_strong)
                                                    } else {
                                                        rgba(0x00000000)
                                                    })
                                                    .text_color(if !self.settings.light_theme {
                                                        rgb(0xffffff)
                                                    } else {
                                                        rgb(t.text_secondary)
                                                    })
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.settings.light_theme = false;
                                                        this.save_settings_now();
                                                        cx.notify();
                                                    }))
                                                    .child("深色"),
                                            )
                                            .child(
                                                div()
                                                    .id("theme-light")
                                                    .px(px(12.0))
                                                    .py(px(5.0))
                                                    .rounded(px(7.0))
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .bg(if self.settings.light_theme {
                                                        rgb(t.accent_strong)
                                                    } else {
                                                        rgba(0x00000000)
                                                    })
                                                    .text_color(if self.settings.light_theme {
                                                        rgb(0xffffff)
                                                    } else {
                                                        rgb(t.text_secondary)
                                                    })
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.settings.light_theme = true;
                                                        this.save_settings_now();
                                                        cx.notify();
                                                    }))
                                                    .child("淺色"),
                                            ),
                                    ),
                            )
                            .child(self.render_setting_toggle(
                                t,
                                "toggle-dyn-accent",
                                "依專輯封面動態取色",
                                "自動萃取目前播放封面的主色調作為重點色",
                                self.settings.dynamic_accent,
                                |this, cx| {
                                    this.settings.dynamic_accent = !this.settings.dynamic_accent;
                                    this.save_settings_now();
                                    cx.notify();
                                },
                                cx,
                            ))
                            .child(self.render_setting_toggle(
                                t,
                                "toggle-ambient",
                                "封面環境光暈",
                                "在沉浸歌詞與主舞台加入柔和的封面氛圍底色",
                                self.settings.ambient_glow,
                                |this, cx| {
                                    this.settings.ambient_glow = !this.settings.ambient_glow;
                                    this.save_settings_now();
                                    cx.notify();
                                },
                                cx,
                            ))
                            .child(self.render_setting_toggle(
                                t,
                                "toggle-karaoke",
                                "Apple Music Sing 逐字歌詞",
                                "啟用音節級逐字高亮與自動滾動對齊",
                                self.settings.karaoke_words,
                                |this, cx| {
                                    this.settings.karaoke_words = !this.settings.karaoke_words;
                                    this.save_settings_now();
                                    cx.notify();
                                },
                                cx,
                            ))
                            // Lyrics font size control
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .py(px(4.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.0))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(t.text_primary))
                                                    .child("歌詞字體大小"),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(t.text_secondary))
                                                    .child("調整沉浸歌詞頁的主歌詞字號"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .id("lyr-sz-dec")
                                                    .w(px(28.0))
                                                    .h(px(28.0))
                                                    .rounded(px(8.0))
                                                    .bg(rgb(t.bg_surface))
                                                    .border_1()
                                                    .border_color(rgba(t.border_subtle))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .text_sm()
                                                    .text_color(rgb(t.text_primary))
                                                    .hover(move |s| s.bg(rgb(t.bg_card_hover)))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.settings.lyrics_size =
                                                            (this.settings.lyrics_size - 2.0)
                                                                .clamp(22.0, 36.0);
                                                        this.save_settings_now();
                                                        cx.notify();
                                                    }))
                                                    .child("-"),
                                            )
                                            .child(
                                                div()
                                                    .w(px(44.0))
                                                    .flex()
                                                    .justify_center()
                                                    .text_xs()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(t.text_primary))
                                                    .child(format!("{lyr_sz} px")),
                                            )
                                            .child(
                                                div()
                                                    .id("lyr-sz-inc")
                                                    .w(px(28.0))
                                                    .h(px(28.0))
                                                    .rounded(px(8.0))
                                                    .bg(rgb(t.bg_surface))
                                                    .border_1()
                                                    .border_color(rgba(t.border_subtle))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .text_sm()
                                                    .text_color(rgb(t.text_primary))
                                                    .hover(move |s| s.bg(rgb(t.bg_card_hover)))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.settings.lyrics_size =
                                                            (this.settings.lyrics_size + 2.0)
                                                                .clamp(22.0, 36.0);
                                                        this.save_settings_now();
                                                        cx.notify();
                                                    }))
                                                    .child("+"),
                                            ),
                                    ),
                            )
                            .child(self.render_setting_toggle(
                                t,
                                "toggle-rpc",
                                "Discord Rich Presence",
                                "在 Discord 個人狀態即時顯示正在播放的歌曲、封面與進度",
                                self.settings.discord_rpc,
                                |this, cx| {
                                    this.settings.discord_rpc = !this.settings.discord_rpc;
                                    this.save_settings_now();
                                    this.sync_discord_rpc(true);
                                    cx.notify();
                                },
                                cx,
                            )),
                    )
                    // Card 2: Native Audio Engine & Account Auth
                    .child(
                        div()
                            .p(px(20.0))
                            .rounded(px(14.0))
                            .bg(rgb(t.bg_card))
                            .border_1()
                            .border_color(rgba(t.border_subtle))
                            .flex()
                            .flex_col()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .text_base()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(t.text_primary))
                                                    .child("原生無損播放服務"),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(t.text_secondary))
                                                    .child(status_line),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("btn-test-amp")
                                            .px(px(14.0))
                                            .py(px(8.0))
                                            .rounded(px(9.0))
                                            .bg(rgb(t.accent_strong))
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xffffff))
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(rgb(t.accent)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.test_agent_connection();
                                                cx.notify();
                                            }))
                                            .child("測試連線"),
                                    ),
                            )
                            .child(
                                div()
                                    .pt(px(12.0))
                                    .border_t_1()
                                    .border_color(rgba(t.border_subtle))
                                    .flex()
                                    .flex_col()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(12.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(3.0))
                                                    .child(
                                                        div()
                                                            .text_base()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(rgb(t.text_primary))
                                                            .child(if authed {
                                                                format!(
                                                                    "Apple Music 帳號已授權（地區：{}）",
                                                                    auth.storefront.to_uppercase()
                                                                )
                                                            } else {
                                                                "匯入 Apple Music 帳號授權".to_string()
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(rgb(t.text_secondary))
                                                            .child("與主版 Nyx 共用同一份本機授權檔，無需任何內嵌 WebView 即可一鍵匯入"),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .child(
                                                        div()
                                                            .id("btn-open-browser")
                                                            .px(px(12.0))
                                                            .py(px(7.0))
                                                            .rounded(px(9.0))
                                                            .bg(rgb(t.bg_surface))
                                                            .border_1()
                                                            .border_color(rgba(t.border_bright))
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(rgb(t.text_primary))
                                                            .cursor_pointer()
                                                            .hover(move |s| {
                                                                s.bg(rgb(t.bg_card_hover))
                                                            })
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.open_browser_login();
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child("用瀏覽器登入"),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("btn-clip-import")
                                                            .px(px(12.0))
                                                            .py(px(7.0))
                                                            .rounded(px(9.0))
                                                            .bg(rgba(t.accent_soft))
                                                            .text_xs()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(rgb(t.accent))
                                                            .cursor_pointer()
                                                            .hover(move |s| {
                                                                s.bg(rgb(t.accent_strong))
                                                                    .text_color(rgb(0xffffff))
                                                            })
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.import_token_from_clipboard(
                                                                        cx,
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child("一鍵從剪貼簿匯入"),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .id("token-input-box")
                                                    .flex_1()
                                                    .px(px(12.0))
                                                    .py(px(8.0))
                                                    .rounded(px(9.0))
                                                    .bg(rgb(t.bg_surface))
                                                    .border_1()
                                                    .border_color(if tok_focused {
                                                        rgb(t.accent)
                                                    } else {
                                                        rgba(t.border_subtle)
                                                    })
                                                    .text_xs()
                                                    .text_color(if self.token_input.is_empty() {
                                                        rgb(t.text_muted)
                                                    } else {
                                                        rgb(t.text_primary)
                                                    })
                                                    .cursor_text()
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.input_target = InputTarget::Token;
                                                        this.focus_handle.focus(window);
                                                        cx.notify();
                                                    }))
                                                    .child(tok_display),
                                            )
                                            .child(
                                                div()
                                                    .id("btn-save-tok")
                                                    .px(px(14.0))
                                                    .py(px(8.0))
                                                    .rounded(px(9.0))
                                                    .bg(rgb(t.bg_surface))
                                                    .border_1()
                                                    .border_color(rgba(t.border_bright))
                                                    .text_xs()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(t.text_primary))
                                                    .cursor_pointer()
                                                    .hover(move |s| {
                                                        s.bg(rgb(t.accent_strong))
                                                            .text_color(rgb(0xffffff))
                                                    })
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.save_token();
                                                        cx.notify();
                                                    }))
                                                    .child("驗證儲存"),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .pt(px(10.0))
                                    .border_t_1()
                                    .border_color(rgba(t.border_subtle))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .text_xs()
                                    .text_color(rgb(GREEN_OK))
                                    .child(icon_svg("icons/sparkles.svg", 14.0, GREEN_OK))
                                    .child("100% 原生 Rust + GPUI（DirectX GPU 渲染）— 工作管理員中完全沒有任何 WebView2 / Chromium 進程。"),
                            ),
                    );
            }
        }

        div()
            .id("main-stage-scroll")
            .track_scroll(&self.scroll_handle)
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .child(content)
    }

    fn render_karaoke_words(
        &self,
        t: ThemeColors,
        words: &[TimedWord],
        pos_ms: i64,
        font_px: f32,
        is_bg: bool,
    ) -> Div {
        div()
            .flex()
            .flex_wrap()
            .items_baseline()
            .children(words.iter().map(|w| {
                let st = w.start.unwrap_or(0);
                let en = w.end.unwrap_or(st + 450);
                let is_sung = pos_ms >= en;
                let is_singing = pos_ms >= st && pos_ms < en;
                let color = if is_bg {
                    if is_singing {
                        rgb(t.accent)
                    } else if is_sung {
                        rgb(t.text_secondary)
                    } else {
                        rgba(t.lyric_word_pending)
                    }
                } else if is_singing {
                    rgb(t.accent)
                } else if is_sung {
                    rgb(t.text_primary)
                } else {
                    rgba(t.lyric_word_pending)
                };
                div()
                    .text_size(px(font_px))
                    .font_weight(if is_bg {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::BOLD
                    })
                    .text_color(color)
                    .child(w.text.clone())
            }))
    }

    fn render_immersive_overlay(&self, t: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        let np = self.snap.now_playing.as_ref();
        let title = np
            .map(|tr| tr.title.clone())
            .unwrap_or_else(|| "尚未播放".to_string());
        let artist = np.map(|tr| tr.artist.clone()).unwrap_or_default();
        let artist_click = artist.clone();
        let song_cid = np
            .map(|tr| {
                if !tr.catalog_id.is_empty() {
                    tr.catalog_id.clone()
                } else {
                    tr.id.clone()
                }
            })
            .unwrap_or_default();
        let album = np.map(|tr| tr.album.clone()).unwrap_or_default();
        let art = np.map(|tr| tr.artwork.as_str()).unwrap_or("");
        let qual = self.quality_badge();

        let pos_ms = (self.snap.position_sec * 1000.0) as i64;
        let active_lyric_idx = self.current_active_lyric_idx();
        let active_font = self.settings.lyrics_size.clamp(22.0, 36.0);
        let inactive_font = (active_font * 0.74).max(17.0);

        // NOTE: Direct children of `.track_scroll(&self.lyrics_scroll_handle)` so
        // `ScrollHandle::scroll_to_item(idx)` aligns directly to the active lyric line!
        let right_scroll = match self.immersive_tab {
            ImmersiveTab::Lyrics => {
                if self.lyrics_loading {
                    div()
                        .id("imm-right-scroll")
                        .track_scroll(&self.lyrics_scroll_handle)
                        .flex_1()
                        .h_full()
                        .overflow_y_scroll()
                        .pt(px(40.0))
                        .text_base()
                        .text_color(rgb(t.text_muted))
                        .child("正在載入同步歌詞…")
                } else if self.lyrics_lines.is_empty() {
                    div()
                        .id("imm-right-scroll")
                        .track_scroll(&self.lyrics_scroll_handle)
                        .flex_1()
                        .h_full()
                        .overflow_y_scroll()
                        .pt(px(40.0))
                        .text_base()
                        .text_color(rgb(t.text_muted))
                        .child("此歌曲目前沒有提供同步歌詞")
                } else {
                    div()
                        .id("imm-right-scroll")
                        .track_scroll(&self.lyrics_scroll_handle)
                        .flex_1()
                        .h_full()
                        .overflow_y_scroll()
                        .pr(px(16.0))
                        .py(px(28.0))
                        .flex()
                        .flex_col()
                        .gap(px(20.0))
                        .children(self.lyrics_lines.iter().enumerate().map(|(i, line)| {
                            let is_active = active_lyric_idx == Some(i);
                            let is_past = active_lyric_idx.is_some_and(|a| i < a);
                            let seek_sec = line.start.map(|ms| (ms as f64) / 1000.0);
                            let line_text = line.text.clone();
                            let bg_text = line.bg_text.clone();
                            let alt = line.is_alt_voice;

                            let main_el = if is_active
                                && self.settings.karaoke_words
                                && line.words.as_ref().is_some_and(|w| !w.is_empty())
                            {
                                self.render_karaoke_words(
                                    t,
                                    line.words.as_deref().unwrap_or(&[]),
                                    pos_ms,
                                    active_font,
                                    false,
                                )
                            } else {
                                div()
                                    .text_size(px(if is_active {
                                        active_font
                                    } else {
                                        inactive_font
                                    }))
                                    .font_weight(if is_active {
                                        FontWeight::BOLD
                                    } else {
                                        FontWeight::SEMIBOLD
                                    })
                                    .text_color(if is_active {
                                        rgb(t.text_primary)
                                    } else if is_past {
                                        rgba(t.lyric_past)
                                    } else {
                                        rgba(t.lyric_upcoming)
                                    })
                                    .child(line_text)
                            };

                            let bg_el = if !bg_text.is_empty() {
                                if is_active
                                    && self.settings.karaoke_words
                                    && line.bg_words.as_ref().is_some_and(|w| !w.is_empty())
                                {
                                    Some(self.render_karaoke_words(
                                        t,
                                        line.bg_words.as_deref().unwrap_or(&[]),
                                        pos_ms,
                                        (active_font * 0.56).max(14.0),
                                        true,
                                    ))
                                } else {
                                    Some(
                                        div()
                                            .text_sm()
                                            .text_color(if is_active {
                                                rgb(t.accent)
                                            } else {
                                                rgba(t.lyric_past)
                                            })
                                            .child(bg_text),
                                    )
                                }
                            } else {
                                None
                            };

                            div()
                                .id(("lyr-line", i))
                                .w_full()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(12.0))
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .when(alt, |el| el.items_end())
                                .cursor_pointer()
                                .hover(move |s| s.bg(rgba(t.hover_wash)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(sec) = seek_sec {
                                        this.send_control("seek", Some(sec));
                                        cx.notify();
                                    }
                                }))
                                .child(main_el)
                                .when_some(bg_el, |el, b| el.child(b))
                        }))
                }
            }
            ImmersiveTab::Queue => div()
                .id("imm-right-scroll")
                .track_scroll(&self.lyrics_scroll_handle)
                .flex_1()
                .h_full()
                .overflow_y_scroll()
                .pr(px(12.0))
                .py(px(12.0))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(self.snap.queue.iter().map(|q| {
                    let idx = q.queue_index;
                    let cur = q.is_current;
                    let q_title = q.track.title.clone();
                    let q_artist = q.track.artist.clone();
                    let art_url = if !q.track.artwork_small.is_empty() {
                        q.track.artwork_small.clone()
                    } else {
                        q.track.artwork.clone()
                    };
                    div()
                        .id(("imm-q", idx))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(10.0))
                        .bg(if cur {
                            rgba(t.accent_soft)
                        } else {
                            rgba(0x00000000)
                        })
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(rgba(t.hover_wash)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.rt.spawn(async move {
                                let _ = tokio::task::spawn_blocking(move || {
                                    am_agent::play_queue_index(idx)
                                })
                                .await;
                            });
                            cx.notify();
                        }))
                        .child(self.artwork_elem(t, &art_url, 40.0, 7.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if cur {
                                            rgb(t.accent)
                                        } else {
                                            rgb(t.text_primary)
                                        })
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .child(q_title),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(t.text_secondary))
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .child(q_artist),
                                ),
                        )
                })),
        };

        let has_karaoke = self
            .lyrics_lines
            .iter()
            .any(|l| l.words.as_ref().is_some_and(|w| !w.is_empty()));

        div()
            .flex_1()
            .h_full()
            .bg(rgb(t.bg_immersive))
            .flex()
            .flex_col()
            .p(px(28.0))
            .pb(px(122.0))
            .gap(px(20.0))
            // Top bar
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(4.0))
                                    .p(px(4.0))
                                    .rounded(px(999.0))
                                    .bg(rgb(t.bg_card))
                                    .border_1()
                                    .border_color(rgba(t.border_subtle))
                                    .child(
                                        div()
                                            .id("imm-tab-lyrics")
                                            .px(px(14.0))
                                            .py(px(6.0))
                                            .rounded(px(999.0))
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .cursor_pointer()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .bg(if self.immersive_tab == ImmersiveTab::Lyrics {
                                                rgba(t.accent_soft)
                                            } else {
                                                rgba(0x00000000)
                                            })
                                            .text_color(
                                                if self.immersive_tab == ImmersiveTab::Lyrics {
                                                    rgb(t.text_primary)
                                                } else {
                                                    rgb(t.text_secondary)
                                                },
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.immersive_tab = ImmersiveTab::Lyrics;
                                                cx.notify();
                                            }))
                                            .child(icon_svg(
                                                "icons/lyrics.svg",
                                                13.0,
                                                if self.immersive_tab == ImmersiveTab::Lyrics {
                                                    t.accent
                                                } else {
                                                    t.text_secondary
                                                },
                                            ))
                                            .child("即時歌詞"),
                                    )
                                    .child(
                                        div()
                                            .id("imm-tab-queue")
                                            .px(px(14.0))
                                            .py(px(6.0))
                                            .rounded(px(999.0))
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .cursor_pointer()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .bg(if self.immersive_tab == ImmersiveTab::Queue {
                                                rgba(t.accent_soft)
                                            } else {
                                                rgba(0x00000000)
                                            })
                                            .text_color(
                                                if self.immersive_tab == ImmersiveTab::Queue {
                                                    rgb(t.text_primary)
                                                } else {
                                                    rgb(t.text_secondary)
                                                },
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.immersive_tab = ImmersiveTab::Queue;
                                                cx.notify();
                                            }))
                                            .child(icon_svg(
                                                "icons/queue.svg",
                                                13.0,
                                                if self.immersive_tab == ImmersiveTab::Queue {
                                                    t.accent
                                                } else {
                                                    t.text_secondary
                                                },
                                            ))
                                            .child(format!("待播清單 ({})", self.snap.queue.len())),
                                    ),
                            )
                            .when(has_karaoke && self.settings.karaoke_words, |el| {
                                el.child(
                                    div()
                                        .px(px(10.0))
                                        .py(px(4.0))
                                        .rounded(px(999.0))
                                        .bg(rgba(t.accent_soft))
                                        .flex()
                                        .items_center()
                                        .gap(px(5.0))
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(t.accent))
                                        .child(icon_svg("icons/sparkles.svg", 12.0, t.accent))
                                        .child("Sing 逐字同步"),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("imm-close")
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(999.0))
                            .bg(rgb(t.bg_card))
                            .border_1()
                            .border_color(rgba(t.border_subtle))
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .text_xs()
                            .text_color(rgb(t.text_secondary))
                            .cursor_pointer()
                            .hover(move |s| {
                                s.bg(rgb(t.bg_card_hover)).text_color(rgb(t.text_primary))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.immersive_open = false;
                                cx.notify();
                            }))
                            .child(icon_svg("icons/down.svg", 14.0, t.text_secondary))
                            .child("收合"),
                    ),
            )
            // Body: Cover left + Lyrics/Queue right
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(px(44.0))
                    .overflow_hidden()
                    .child(
                        div()
                            .w(px(330.0))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .rounded(px(20.0))
                                    .shadow_lg()
                                    .child(self.artwork_elem(t, art, 316.0, 18.0)),
                            )
                            .child(
                                div()
                                    .pt(px(8.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .text_2xl()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(t.text_primary))
                                            .child(title),
                                    )
                                    .when(np.is_some(), |el| {
                                        el.child(
                                            div()
                                                .id("imm-love-btn")
                                                .w(px(34.0))
                                                .h(px(34.0))
                                                .rounded(px(999.0))
                                                .bg(rgb(t.bg_card))
                                                .border_1()
                                                .border_color(rgba(t.border_subtle))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(rgb(t.bg_card_hover)))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.toggle_love_current();
                                                    cx.notify();
                                                }))
                                                .child(icon_svg(
                                                    if self.is_loved {
                                                        "icons/heart-filled.svg"
                                                    } else {
                                                        "icons/heart.svg"
                                                    },
                                                    17.0,
                                                    if self.is_loved {
                                                        HEART_PINK
                                                    } else {
                                                        t.text_secondary
                                                    },
                                                )),
                                        )
                                    }),
                            )
                            .when(!artist.is_empty(), |el| {
                                el.child(
                                    div().flex().child(
                                        div()
                                            .id("imm-artist-link")
                                            .cursor_pointer()
                                            .text_base()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(t.accent))
                                            .hover(move |s| s.text_color(rgb(t.text_primary)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_artist(
                                                    String::new(),
                                                    artist_click.clone(),
                                                    song_cid.clone(),
                                                );
                                                cx.notify();
                                            }))
                                            .child(artist),
                                    ),
                                )
                            })
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(t.text_muted))
                                    .child(album),
                            )
                            .when_some(qual, |el, q| {
                                el.child(
                                    div().flex().pt(px(4.0)).child(
                                        div()
                                            .px(px(10.0))
                                            .py(px(3.0))
                                            .rounded(px(999.0))
                                            .bg(rgba(0x34d39922))
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(GREEN_OK))
                                            .child(q),
                                    ),
                                )
                            }),
                    )
                    .child(right_scroll),
            )
    }

    fn render_playbar(&self, t: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        let np = self.snap.now_playing.as_ref();
        let title = np
            .map(|tr| tr.title.clone())
            .unwrap_or_else(|| "尚未播放".to_string());
        let artist = np
            .map(|tr| tr.artist.clone())
            .unwrap_or_else(|| "點選任一曲目開始播放".to_string());
        let artist_click = np.map(|tr| tr.artist.clone()).unwrap_or_default();
        let song_cid = np
            .map(|tr| {
                if !tr.catalog_id.is_empty() {
                    tr.catalog_id.clone()
                } else {
                    tr.id.clone()
                }
            })
            .unwrap_or_default();
        let art = np
            .map(|tr| {
                if !tr.artwork_small.is_empty() {
                    tr.artwork_small.as_str()
                } else {
                    tr.artwork.as_str()
                }
            })
            .unwrap_or("");

        let pos = self.snap.position_sec;
        let dur = self.snap.duration_sec;
        let pct = if dur > 0.0 {
            (pos / dur).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let bar_w: f32 = 340.0;
        let seek_steps: usize = 34;
        let vol_w: f32 = 84.0;
        let vol_steps: usize = 12;
        let vol_pct = self.snap.volume.clamp(0.0, 1.0);
        let is_muted = vol_pct <= 0.01;

        div()
            .absolute()
            .bottom(px(18.0))
            .left(px(262.0))
            .right(px(24.0))
            .h(px(78.0))
            .px(px(18.0))
            .rounded(px(18.0))
            .bg(rgba(t.bg_dock))
            .border_1()
            .border_color(rgba(t.border_bright))
            .shadow_lg()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            // Left: artwork + title/artist + love heart
            .child(
                div()
                    .w(px(268.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .overflow_hidden()
                    .child(
                        div()
                            .id("dock-art-btn")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.immersive_open = !this.immersive_open;
                                cx.notify();
                            }))
                            .child(self.artwork_elem(t, art, 50.0, 10.0)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .flex_1()
                            .overflow_hidden()
                            .child(
                                div()
                                    .id("dock-title-btn")
                                    .cursor_pointer()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(t.text_primary))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.immersive_open = !this.immersive_open;
                                        cx.notify();
                                    }))
                                    .child(title),
                            )
                            .child(
                                div()
                                    .id("dock-artist-btn")
                                    .cursor_pointer()
                                    .text_xs()
                                    .text_color(rgb(t.text_secondary))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .hover(move |s| s.text_color(rgb(t.accent)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !artist_click.is_empty() {
                                            this.open_artist(
                                                String::new(),
                                                artist_click.clone(),
                                                song_cid.clone(),
                                            );
                                            cx.notify();
                                        }
                                    }))
                                    .child(artist),
                            ),
                    )
                    .when(np.is_some(), |el| {
                        el.child(
                            div()
                                .id("dock-love-btn")
                                .w(px(30.0))
                                .h(px(30.0))
                                .rounded(px(8.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(rgba(t.hover_wash)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_love_current();
                                    cx.notify();
                                }))
                                .child(icon_svg(
                                    if self.is_loved {
                                        "icons/heart-filled.svg"
                                    } else {
                                        "icons/heart.svg"
                                    },
                                    16.0,
                                    if self.is_loved {
                                        HEART_PINK
                                    } else {
                                        t.text_secondary
                                    },
                                )),
                        )
                    }),
            )
            // Center: transport + scrubber
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .id("btn-shuf")
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded(px(7.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(if self.snap.shuffle_mode > 0 {
                                        rgba(t.accent_soft)
                                    } else {
                                        rgba(0x00000000)
                                    })
                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let next = if this.snap.shuffle_mode > 0 {
                                            0.0
                                        } else {
                                            1.0
                                        };
                                        this.send_control("shuffle", Some(next));
                                        cx.notify();
                                    }))
                                    .child(icon_svg(
                                        "icons/shuffle.svg",
                                        15.0,
                                        if self.snap.shuffle_mode > 0 {
                                            t.accent
                                        } else {
                                            t.text_secondary
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .id("btn-prev")
                                    .w(px(30.0))
                                    .h(px(30.0))
                                    .rounded(px(8.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.send_control("prev", None);
                                        cx.notify();
                                    }))
                                    .child(icon_svg("icons/prev.svg", 17.0, t.text_primary)),
                            )
                            .child(
                                div()
                                    .id("btn-play-pause")
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded(px(999.0))
                                    .bg(rgb(t.play_btn_bg))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(rgb(t.accent)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.send_control("toggle", None);
                                        cx.notify();
                                    }))
                                    .child(icon_svg(
                                        if self.snap.playing {
                                            "icons/pause.svg"
                                        } else {
                                            "icons/play.svg"
                                        },
                                        16.0,
                                        t.play_btn_fg,
                                    )),
                            )
                            .child(
                                div()
                                    .id("btn-next")
                                    .w(px(30.0))
                                    .h(px(30.0))
                                    .rounded(px(8.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.send_control("next", None);
                                        cx.notify();
                                    }))
                                    .child(icon_svg("icons/next.svg", 17.0, t.text_primary)),
                            )
                            .child(
                                div()
                                    .id("btn-rep")
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded(px(7.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(if self.snap.repeat_mode > 0 {
                                        rgba(t.accent_soft)
                                    } else {
                                        rgba(0x00000000)
                                    })
                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let next = ((this.snap.repeat_mode + 1) % 3) as f64;
                                        this.send_control("repeat", Some(next));
                                        cx.notify();
                                    }))
                                    .child(icon_svg(
                                        if self.snap.repeat_mode == 1 {
                                            "icons/repeat-one.svg"
                                        } else {
                                            "icons/repeat.svg"
                                        },
                                        15.0,
                                        if self.snap.repeat_mode > 0 {
                                            t.accent
                                        } else {
                                            t.text_secondary
                                        },
                                    )),
                            ),
                    )
                    // Scrubber row
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .w(px(36.0))
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child(format_time(pos)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .w(px(bar_w))
                                    .h(px(14.0))
                                    .rounded(px(999.0))
                                    .overflow_hidden()
                                    .children((0..seek_steps).map(|step| {
                                        let seg_frac =
                                            (step as f64 + 0.5) / (seek_steps as f64);
                                        let filled = pct > 0.0
                                            && (step as f64) / (seek_steps as f64) <= pct;
                                        div()
                                            .id(("seek-seg", step))
                                            .w(px(bar_w / (seek_steps as f32)))
                                            .h(px(14.0))
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let d = this.snap.duration_sec;
                                                if d > 0.0 {
                                                    this.send_control("seek", Some(d * seg_frac));
                                                    cx.notify();
                                                }
                                            }))
                                            .child(div().w_full().h(px(4.0)).bg(if filled {
                                                rgb(t.accent)
                                            } else {
                                                rgba(t.track_unfilled)
                                            }))
                                    })),
                            )
                            .child(
                                div()
                                    .w(px(40.0))
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child(format_time(dur)),
                            ),
                    ),
            )
            // Right: Lyrics + Queue + Volume
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("dock-lyrics-btn")
                            .w(px(32.0))
                            .h(px(32.0))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .bg(if self.immersive_open && self.immersive_tab == ImmersiveTab::Lyrics
                            {
                                rgba(t.accent_soft)
                            } else {
                                rgba(0x00000000)
                            })
                            .hover(move |s| s.bg(rgba(t.hover_wash)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.immersive_open
                                    && this.immersive_tab == ImmersiveTab::Lyrics
                                {
                                    this.immersive_open = false;
                                } else {
                                    this.immersive_tab = ImmersiveTab::Lyrics;
                                    this.immersive_open = true;
                                }
                                cx.notify();
                            }))
                            .child(icon_svg(
                                "icons/lyrics.svg",
                                16.0,
                                if self.immersive_open
                                    && self.immersive_tab == ImmersiveTab::Lyrics
                                {
                                    t.accent
                                } else {
                                    t.text_secondary
                                },
                            )),
                    )
                    .child(
                        div()
                            .id("dock-queue-btn")
                            .w(px(32.0))
                            .h(px(32.0))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .bg(if self.immersive_open && self.immersive_tab == ImmersiveTab::Queue
                            {
                                rgba(t.accent_soft)
                            } else {
                                rgba(0x00000000)
                            })
                            .hover(move |s| s.bg(rgba(t.hover_wash)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.immersive_open && this.immersive_tab == ImmersiveTab::Queue
                                {
                                    this.immersive_open = false;
                                } else {
                                    this.immersive_tab = ImmersiveTab::Queue;
                                    this.immersive_open = true;
                                }
                                cx.notify();
                            }))
                            .child(icon_svg(
                                "icons/queue.svg",
                                16.0,
                                if self.immersive_open && self.immersive_tab == ImmersiveTab::Queue
                                {
                                    t.accent
                                } else {
                                    t.text_secondary
                                },
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id("dock-mute-btn")
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded(px(7.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.snap.volume > 0.01 {
                                            this.pre_mute_volume = this.snap.volume;
                                            this.send_control("volume", Some(0.0));
                                        } else {
                                            let restore = this.pre_mute_volume.clamp(0.15, 1.0);
                                            this.send_control("volume", Some(restore));
                                        }
                                        cx.notify();
                                    }))
                                    .child(icon_svg(
                                        if is_muted {
                                            "icons/mute.svg"
                                        } else {
                                            "icons/volume.svg"
                                        },
                                        15.0,
                                        t.text_secondary,
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .w(px(vol_w))
                                    .h(px(16.0))
                                    .rounded(px(999.0))
                                    .overflow_hidden()
                                    .children((0..vol_steps).map(|step| {
                                        let target_v = (step as f64 + 1.0) / (vol_steps as f64);
                                        let filled =
                                            (step as f64) / (vol_steps as f64) < vol_pct;
                                        div()
                                            .id(("vol-seg", step))
                                            .w(px(vol_w / (vol_steps as f32)))
                                            .h(px(16.0))
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.send_control("volume", Some(target_v));
                                                cx.notify();
                                            }))
                                            .child(div().w_full().h(px(4.0)).bg(if filled {
                                                rgb(t.text_primary)
                                            } else {
                                                rgba(t.track_unfilled)
                                            }))
                                    })),
                            ),
                    ),
            )
    }
}

impl Render for NyxAppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.current_theme();

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .relative()
            .size_full()
            .bg(rgb(t.bg_root))
            .text_color(rgb(t.text_primary))
            .flex()
            .flex_col()
            .overflow_hidden()
            // Custom titlebar with native OS drag region
            .child(self.render_titlebar(t, cx))
            // Main workspace (Sidebar + Stage or Immersive)
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .overflow_hidden()
                    .child(self.render_sidebar(t, cx))
                    .child(if self.immersive_open {
                        self.render_immersive_overlay(t, cx).into_any_element()
                    } else {
                        self.render_main_stage(t, cx).into_any_element()
                    }),
            )
            // Floating playbar dock
            .child(self.render_playbar(t, cx))
            // Floating toast banner
            .when_some(self.toast.clone(), |el, (msg, is_err, _)| {
                let bg_toast = if is_err {
                    if t.is_light { 0xfef2f2 } else { 0x3b151e }
                } else if t.is_light {
                    0xecfdf5
                } else {
                    0x162420
                };
                el.child(
                    div()
                        .absolute()
                        .top(px(54.0))
                        .right(px(24.0))
                        .px(px(16.0))
                        .py(px(10.0))
                        .rounded(px(10.0))
                        .bg(rgb(bg_toast))
                        .border_1()
                        .border_color(if is_err { rgb(RED_ERR) } else { rgb(GREEN_OK) })
                        .text_sm()
                        .text_color(rgb(t.text_primary))
                        .shadow_md()
                        .child(msg),
                )
            })
    }
}
