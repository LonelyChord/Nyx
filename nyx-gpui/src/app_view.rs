// Nyx Native GPUI Interface — Zero WebView2, GPU-rendered Apple Music desktop client.

use crate::am_agent::{self, AgentTrack, NativePlaybackSnapshot};
use crate::am_api::{self, LyricLine};
use crate::amp_compat;
use crate::art_cache;
use gpui::prelude::FluentBuilder;
use gpui::*;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

// ---- Palette (Nyx Obsidian + Indigo) ----
const BG_ROOT: u32 = 0x0b0d14;
const BG_SIDEBAR: u32 = 0x0f121c;
const BG_SURFACE: u32 = 0x151927;
const BG_CARD: u32 = 0x181c2b;
const BG_CARD_HOVER: u32 = 0x22283d;
const BG_DOCK: u32 = 0x141826ee;
const ACCENT: u32 = 0x818cf8;
const ACCENT_STRONG: u32 = 0x6366f1;
const ACCENT_SOFT: u32 = 0x6366f130;
const TEXT_PRIMARY: u32 = 0xf3f4f8;
const TEXT_SECONDARY: u32 = 0x9aa2bc;
const TEXT_MUTED: u32 = 0x646d87;
const BORDER_SUBTLE: u32 = 0xffffff14;
const BORDER_BRIGHT: u32 = 0xffffff24;
const GREEN_OK: u32 = 0x34d399;
const AMBER_WARN: u32 = 0xfbbf24;
const RED_ERR: u32 = 0xf87171;

#[derive(Clone, Debug, PartialEq, Eq)]
enum ActiveView {
    Home,
    Search,
    Recent,
    Songs,
    Albums,
    Detail,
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

enum UiMsg {
    HomeLoaded {
        shelves: Vec<ShelfData>,
        top_albums: Vec<CollectionCard>,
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
        albums: Vec<CollectionCard>,
        playlists: Vec<CollectionCard>,
    },
    DetailLoaded(CollectionDetail),
    LyricsLoaded {
        song_id: String,
        lines: Vec<LyricLine>,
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
                    col_type: v.get("type").and_then(Value::as_str).unwrap_or("albums").to_string(),
                    name: v.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                    subtitle: v.get("subtitle").and_then(Value::as_str).unwrap_or("").to_string(),
                    artwork: v.get("artwork").and_then(Value::as_str).unwrap_or("").to_string(),
                })
                .filter(|c| !c.id.is_empty())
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
    tx: Sender<UiMsg>,
    rx: Receiver<UiMsg>,
    focus_handle: FocusHandle,

    active_view: ActiveView,
    input_target: InputTarget,
    search_query: String,
    token_input: String,
    loading_text: Option<String>,

    // Data
    shelves: Vec<ShelfData>,
    top_albums: Vec<CollectionCard>,
    top_songs: Vec<AgentTrack>,
    playlists: Vec<CollectionCard>,
    lib_albums: Vec<CollectionCard>,
    lib_songs: Vec<AgentTrack>,
    recent_tracks: Vec<AgentTrack>,

    search_term_shown: String,
    search_songs: Vec<AgentTrack>,
    search_albums: Vec<CollectionCard>,
    search_playlists: Vec<CollectionCard>,

    detail: Option<CollectionDetail>,

    // Playback & Immersive Lyrics
    snap: NativePlaybackSnapshot,
    install_version: Option<String>,
    immersive_open: bool,
    immersive_tab: ImmersiveTab,
    lyrics_song_id: String,
    lyrics_lines: Vec<LyricLine>,
    lyrics_loading: bool,

    // UI polish
    last_art_epoch: u64,
    toast: Option<(String, bool, Instant)>,
    scroll_handle: ScrollHandle,
    lyrics_scroll_handle: ScrollHandle,
}

impl NyxAppView {
    pub fn new(rt: tokio::runtime::Handle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (tx, rx) = mpsc::channel();
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window);

        let install = amp_compat::detect_install_info(None);
        let snap = am_agent::get_snapshot();

        let view = Self {
            rt,
            tx,
            rx,
            focus_handle,
            active_view: ActiveView::Home,
            input_target: InputTarget::None,
            search_query: String::new(),
            token_input: String::new(),
            loading_text: Some("正在從 Apple Music 同步曲庫…".to_string()),
            shelves: Vec::new(),
            top_albums: Vec::new(),
            top_songs: Vec::new(),
            playlists: Vec::new(),
            lib_albums: Vec::new(),
            lib_songs: Vec::new(),
            recent_tracks: Vec::new(),
            search_term_shown: String::new(),
            search_songs: Vec::new(),
            search_albums: Vec::new(),
            search_playlists: Vec::new(),
            detail: None,
            snap,
            install_version: install.package_version,
            immersive_open: false,
            immersive_tab: ImmersiveTab::Lyrics,
            lyrics_song_id: String::new(),
            lyrics_lines: Vec::new(),
            lyrics_loading: false,
            last_art_epoch: art_cache::art_epoch(),
            toast: None,
            scroll_handle: ScrollHandle::new(),
            lyrics_scroll_handle: ScrollHandle::new(),
        };

        view.load_home();
        if am_api::is_authorized() {
            view.load_library();
        }

        // Lightweight UI event pump (100ms): drains async RPC replies, artwork cache updates,
        // and advances playhead only when playing (0% idle GPU redraw when paused).
        cx.spawn(async move |entity, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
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

    fn poll_updates(&mut self) -> bool {
        let mut dirty = false;

        while let Ok(msg) = self.rx.try_recv() {
            dirty = true;
            match msg {
                UiMsg::HomeLoaded {
                    shelves,
                    top_albums,
                    top_songs,
                } => {
                    self.shelves = shelves;
                    self.top_albums = top_albums;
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
                    albums,
                    playlists,
                } => {
                    self.search_term_shown = term;
                    self.search_songs = songs;
                    self.search_albums = albums;
                    self.search_playlists = playlists;
                    self.loading_text = None;
                }
                UiMsg::DetailLoaded(detail) => {
                    self.detail = Some(detail);
                    self.active_view = ActiveView::Detail;
                    self.loading_text = None;
                }
                UiMsg::LyricsLoaded { song_id, lines } => {
                    if song_id == self.lyrics_song_id {
                        self.lyrics_lines = lines;
                        self.lyrics_loading = false;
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
            || (fresh.position_sec - self.snap.position_sec).abs() > 0.15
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

        // Auto-fetch lyrics whenever the active song changes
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
            self.fetch_lyrics(next_id, cat_id);
            dirty = true;
        }

        dirty
    }

    #[allow(dead_code)]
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
                    let top_songs = parse_tracks(v.get("topSongs"));
                    let _ = tx.send(UiMsg::HomeLoaded {
                        shelves,
                        top_albums,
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
        self.active_view = ActiveView::Search;
        self.immersive_open = false;
        self.loading_text = Some(format!("搜尋「{term}」中…"));
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match am_api::rpc_search(&json!({ "term": term, "lang": "zh-TW" })).await {
                Ok(v) => {
                    let _ = tx.send(UiMsg::SearchLoaded {
                        term,
                        songs: parse_tracks(v.get("songs")),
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

    fn fetch_lyrics(&mut self, song_id: String, catalog_id: String) {
        self.lyrics_song_id = song_id.clone();
        self.lyrics_lines.clear();
        self.lyrics_loading = true;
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
                                    words: None,
                                    bg_text: item
                                        .get("bgText")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_string(),
                                    bg_words: None,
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

    fn save_token(&mut self) {
        let raw = self.token_input.trim().to_string();
        if raw.is_empty() {
            return;
        }
        self.token_input.clear();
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

    fn artwork_elem(&self, url: &str, size_px: f32, radius_px: f32) -> Div {
        let local: Option<PathBuf> = art_cache::get_or_fetch(url, &self.rt);
        let base = div()
            .w(px(size_px))
            .h(px(size_px))
            .rounded(px(radius_px))
            .overflow_hidden()
            .bg(rgb(BG_CARD_HOVER))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0();
        if let Some(path) = local {
            base.child(
                img(path)
                    .w(px(size_px))
                    .h(px(size_px))
                    .object_fit(ObjectFit::Cover),
            )
        } else {
            base.text_color(rgb(TEXT_MUTED))
                .text_sm()
                .child("♪")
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

    fn render_titlebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let qual = self.quality_badge();
        div()
            .h(px(42.0))
            .w_full()
            .px(px(16.0))
            .flex()
            .items_center()
            .justify_between()
            .bg(rgb(BG_SIDEBAR))
            .border_b_1()
            .border_color(rgba(BORDER_SUBTLE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded(px(6.0))
                            .bg(rgb(ACCENT_STRONG))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xffffff))
                            .child("N"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(TEXT_PRIMARY))
                            .child("Nyx"),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(999.0))
                            .bg(rgba(ACCENT_SOFT))
                            .text_xs()
                            .text_color(rgb(ACCENT))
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
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("win-min")
                            .w(px(30.0))
                            .h(px(26.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .text_color(rgb(TEXT_SECONDARY))
                            .hover(|s| s.bg(rgba(0xffffff14)).text_color(rgb(TEXT_PRIMARY)))
                            .on_click(|_, window, _| window.minimize_window())
                            .child("—"),
                    )
                    .child(
                        div()
                            .id("win-max")
                            .w(px(30.0))
                            .h(px(26.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .text_color(rgb(TEXT_SECONDARY))
                            .hover(|s| s.bg(rgba(0xffffff14)).text_color(rgb(TEXT_PRIMARY)))
                            .on_click(|_, window, _| window.zoom_window())
                            .child("□"),
                    )
                    .child(
                        div()
                            .id("win-close")
                            .w(px(30.0))
                            .h(px(26.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .text_color(rgb(TEXT_SECONDARY))
                            .hover(|s| s.bg(rgb(0xe11d48)).text_color(rgb(0xffffff)))
                            .on_click(cx.listener(|_, _, window, _| {
                                am_agent::disconnect();
                                window.remove_window();
                            }))
                            .child("✕"),
                    ),
            )
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let auth = am_api::get_auth_snapshot();
        let authed = !auth.user_token.trim().is_empty();
        let user_label = if !auth.user_name.is_empty() {
            auth.user_name.clone()
        } else if authed {
            format!("Apple Music ({})", auth.storefront.to_uppercase())
        } else {
            "尚未匯入帳號 Token".to_string()
        };

        let nav_btn = |id: &'static str, label: &'static str, target: ActiveView| {
            let active = !self.immersive_open && self.active_view == target;
            div()
                .id(id)
                .w_full()
                .px(px(12.0))
                .py(px(9.0))
                .rounded(px(10.0))
                .cursor_pointer()
                .text_sm()
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .bg(if active {
                    rgba(ACCENT_SOFT)
                } else {
                    rgba(0x00000000)
                })
                .text_color(if active {
                    rgb(ACCENT)
                } else {
                    rgb(TEXT_SECONDARY)
                })
                .hover(|s| {
                    if active {
                        s
                    } else {
                        s.bg(rgba(0xffffff0d)).text_color(rgb(TEXT_PRIMARY))
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.active_view = target.clone();
                    this.immersive_open = false;
                    this.input_target = InputTarget::None;
                    cx.notify();
                }))
                .child(label)
        };

        let search_focused = self.input_target == InputTarget::Search;
        let search_display = if self.search_query.is_empty() {
            if search_focused {
                "輸入關鍵字後按 Enter…".to_string()
            } else {
                "搜尋歌曲、專輯… (按 /)".to_string()
            }
        } else if search_focused {
            format!("{}|", self.search_query)
        } else {
            self.search_query.clone()
        };

        div()
            .w(px(236.0))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .justify_between()
            .p(px(14.0))
            .bg(rgb(BG_SIDEBAR))
            .border_r_1()
            .border_color(rgba(BORDER_SUBTLE))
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
                            .px(px(12.0))
                            .py(px(8.0))
                            .rounded(px(10.0))
                            .bg(rgb(BG_SURFACE))
                            .border_1()
                            .border_color(if search_focused {
                                rgb(ACCENT)
                            } else {
                                rgba(BORDER_SUBTLE)
                            })
                            .cursor_text()
                            .text_sm()
                            .text_color(if self.search_query.is_empty() {
                                rgb(TEXT_MUTED)
                            } else {
                                rgb(TEXT_PRIMARY)
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.input_target = InputTarget::Search;
                                this.focus_handle.focus(window);
                                cx.notify();
                            }))
                            .child(search_display),
                    )
                    // Main nav
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(nav_btn("nav-home", "首頁", ActiveView::Home))
                            .child(nav_btn("nav-search", "搜尋結果", ActiveView::Search))
                            .child(
                                div()
                                    .pt(px(10.0))
                                    .pb(px(4.0))
                                    .px(px(10.0))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(TEXT_MUTED))
                                    .child("資料庫"),
                            )
                            .child(nav_btn("nav-recent", "最近播放", ActiveView::Recent))
                            .child(nav_btn("nav-songs", "歌曲", ActiveView::Songs))
                            .child(nav_btn("nav-albums", "專輯", ActiveView::Albums))
                            .child(
                                div()
                                    .pt(px(10.0))
                                    .pb(px(4.0))
                                    .px(px(10.0))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(TEXT_MUTED))
                                    .child("系統"),
                            )
                            .child(nav_btn("nav-settings", "外觀與設定", ActiveView::Settings)),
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
                                        .pt(px(8.0))
                                        .pb(px(4.0))
                                        .px(px(10.0))
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(TEXT_MUTED))
                                        .child("播放列表"),
                                )
                                .children(self.playlists.iter().take(10).enumerate().map(
                                    |(idx, pl)| {
                                        let pl_id = pl.id.clone();
                                        let pl_type = pl.col_type.clone();
                                        let pl_name = pl.name.clone();
                                        let pl_art = pl.artwork.clone();
                                        div()
                                            .id(("pl-nav", idx))
                                            .w_full()
                                            .px(px(10.0))
                                            .py(px(7.0))
                                            .rounded(px(9.0))
                                            .flex()
                                            .items_center()
                                            .gap(px(9.0))
                                            .cursor_pointer()
                                            .text_sm()
                                            .text_color(rgb(TEXT_SECONDARY))
                                            .hover(|s| {
                                                s.bg(rgba(0xffffff0d)).text_color(rgb(TEXT_PRIMARY))
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_collection(pl_type.clone(), pl_id.clone());
                                                cx.notify();
                                            }))
                                            .child(self.artwork_elem(&pl_art, 22.0, 5.0))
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
                    .bg(rgb(BG_SURFACE))
                    .border_1()
                    .border_color(rgba(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(BG_CARD_HOVER)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.active_view = ActiveView::Settings;
                        this.immersive_open = false;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(9.0))
                            .h(px(9.0))
                            .rounded(px(999.0))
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
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child(user_label),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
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
                    .bg(rgb(BG_CARD))
                    .border_1()
                    .border_color(rgba(BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(BG_CARD_HOVER)).border_color(rgba(BORDER_BRIGHT)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_collection(ctype.clone(), id.clone());
                        cx.notify();
                    }))
                    .child(self.artwork_elem(&art, 152.0, 10.0))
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
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_SECONDARY))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .child(sub),
                            ),
                    )
            }))
    }

    fn render_track_rows(
        &self,
        list_id: &'static str,
        tracks: &[AgentTrack],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active_id = self
            .snap
            .now_playing
            .as_ref()
            .map(|t| t.effective_id().to_string())
            .unwrap_or_default();
        let all_tracks = tracks.to_vec();

        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .children(tracks.iter().enumerate().map(|(idx, tr)| {
                let is_now = !active_id.is_empty() && tr.effective_id() == active_id;
                let queue_clone = all_tracks.clone();
                let title = tr.title.clone();
                let artist = tr.artist.clone();
                let album = tr.album.clone();
                let dur = format_ms(tr.duration_ms);
                let art = if !tr.artwork_small.is_empty() {
                    tr.artwork_small.clone()
                } else {
                    tr.artwork.clone()
                };

                div()
                    .id((list_id, idx))
                    .w_full()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(10.0))
                    .bg(if is_now {
                        rgba(ACCENT_SOFT)
                    } else {
                        rgba(0x00000000)
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .cursor_pointer()
                    .hover(|s| {
                        if is_now {
                            s
                        } else {
                            s.bg(rgba(0xffffff0c))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.play_tracks(queue_clone.clone(), idx, false);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .flex_1()
                            .overflow_hidden()
                            .child(self.artwork_elem(&art, 42.0, 8.0))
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
                                            .text_color(if is_now {
                                                rgb(ACCENT)
                                            } else {
                                                rgb(TEXT_PRIMARY)
                                            })
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(TEXT_SECONDARY))
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .child(artist),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w(px(220.0))
                            .text_xs()
                            .text_color(rgb(TEXT_MUTED))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(album),
                    )
                    .child(
                        div()
                            .w(px(48.0))
                            .text_xs()
                            .text_color(rgb(TEXT_MUTED))
                            .flex()
                            .justify_end()
                            .child(dur),
                    )
            }))
    }

    fn render_main_stage(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content = div()
            .flex()
            .flex_col()
            .gap(px(24.0))
            .p(px(28.0))
            .pb(px(124.0));

        if let Some(ref loading) = self.loading_text {
            content = content.child(
                div()
                    .px(px(14.0))
                    .py(px(10.0))
                    .rounded(px(10.0))
                    .bg(rgba(ACCENT_SOFT))
                    .text_sm()
                    .text_color(rgb(ACCENT))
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
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child(shelf.title.clone()),
                            )
                            .child(self.render_card_grid(sec_id, &shelf.items, cx)),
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
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child("熱門專輯"),
                            )
                            .child(self.render_card_grid("top-albums", &self.top_albums, cx)),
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
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child("熱門歌曲"),
                            )
                            .child(self.render_track_rows("top-songs", &self.top_songs, cx)),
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
                        .text_color(rgb(TEXT_PRIMARY))
                        .child(heading),
                );
                if self.search_songs.is_empty() && self.search_albums.is_empty() {
                    content = content.child(
                        div()
                            .text_sm()
                            .text_color(rgb(TEXT_MUTED))
                            .child("點左上角搜尋欄（或按 / 鍵），輸入關鍵字後按 Enter 搜尋。"),
                    );
                } else {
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
                                        .text_color(rgb(TEXT_SECONDARY))
                                        .child("歌曲"),
                                )
                                .child(self.render_track_rows("search-songs", &self.search_songs, cx)),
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
                                        .text_color(rgb(TEXT_SECONDARY))
                                        .child("專輯"),
                                )
                                .child(self.render_card_grid("search-albums", &self.search_albums, cx)),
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
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child("最近播放"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(format!("{} 首歌曲", self.recent_tracks.len())),
                            ),
                    )
                    .child(self.render_track_rows("recent-list", &self.recent_tracks, cx));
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
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child("資料庫歌曲"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(format!("{} 首", self.lib_songs.len())),
                            ),
                    )
                    .child(self.render_track_rows("lib-songs", &self.lib_songs, cx));
            }
            ActiveView::Albums => {
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(TEXT_PRIMARY))
                            .child("資料庫專輯"),
                    )
                    .child(self.render_card_grid("lib-albums", &self.lib_albums, cx));
            }
            ActiveView::Detail => {
                if let Some(ref d) = self.detail {
                    let tracks_play = d.tracks.clone();
                    let tracks_shuf = d.tracks.clone();
                    content = content
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(22.0))
                                .child(self.artwork_elem(&d.artwork, 168.0, 14.0))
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
                                                .text_color(rgb(TEXT_PRIMARY))
                                                .child(d.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_base()
                                                .text_color(rgb(ACCENT))
                                                .child(d.subtitle.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(TEXT_MUTED))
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
                                                        .py(px(8.0))
                                                        .rounded(px(999.0))
                                                        .bg(rgb(ACCENT_STRONG))
                                                        .text_sm()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(rgb(0xffffff))
                                                        .cursor_pointer()
                                                        .hover(|s| s.bg(rgb(ACCENT)))
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.play_tracks(tracks_play.clone(), 0, false);
                                                            cx.notify();
                                                        }))
                                                        .child("▶ 播放全部"),
                                                )
                                                .child(
                                                    div()
                                                        .id("detail-shuffle")
                                                        .px(px(16.0))
                                                        .py(px(8.0))
                                                        .rounded(px(999.0))
                                                        .bg(rgb(BG_CARD))
                                                        .border_1()
                                                        .border_color(rgba(BORDER_BRIGHT))
                                                        .text_sm()
                                                        .text_color(rgb(TEXT_PRIMARY))
                                                        .cursor_pointer()
                                                        .hover(|s| s.bg(rgb(BG_CARD_HOVER)))
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.play_tracks(tracks_shuf.clone(), 0, true);
                                                            cx.notify();
                                                        }))
                                                        .child("⇄ 隨機播放"),
                                                ),
                                        ),
                                ),
                        )
                        .child(self.render_track_rows("detail-tracks", &d.tracks, cx));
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
                        "點此貼上 media-user-token 或完整 Cookie…".to_string()
                    }
                } else {
                    format!("{} ({} 字元)", "•".repeat(self.token_input.len().min(20)), self.token_input.len())
                };

                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(TEXT_PRIMARY))
                            .child("外觀與系統設定（純原生 GPUI）"),
                    )
                    .child(
                        div()
                            .p(px(20.0))
                            .rounded(px(14.0))
                            .bg(rgb(BG_CARD))
                            .border_1()
                            .border_color(rgba(BORDER_SUBTLE))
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
                                                    .text_color(rgb(TEXT_PRIMARY))
                                                    .child("原生無損播放服務"),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(TEXT_SECONDARY))
                                                    .child(status_line),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("btn-test-amp")
                                            .px(px(14.0))
                                            .py(px(8.0))
                                            .rounded(px(9.0))
                                            .bg(rgb(ACCENT_STRONG))
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xffffff))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgb(ACCENT)))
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
                                    .border_color(rgba(BORDER_SUBTLE))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(12.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .text_base()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(TEXT_PRIMARY))
                                                    .child(if authed {
                                                        format!("Apple Music 帳號已授權（地區：{}）", auth.storefront.to_uppercase())
                                                    } else {
                                                        "匯入 Apple Music media-user-token".to_string()
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(TEXT_SECONDARY))
                                                    .child("與主版 Nyx 共用同一份本機授權檔；也可點右側欄位 Ctrl+V 更新 Token"),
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
                                                    .w(px(260.0))
                                                    .px(px(12.0))
                                                    .py(px(8.0))
                                                    .rounded(px(9.0))
                                                    .bg(rgb(BG_SURFACE))
                                                    .border_1()
                                                    .border_color(if tok_focused {
                                                        rgb(ACCENT)
                                                    } else {
                                                        rgba(BORDER_SUBTLE)
                                                    })
                                                    .text_xs()
                                                    .text_color(if self.token_input.is_empty() {
                                                        rgb(TEXT_MUTED)
                                                    } else {
                                                        rgb(TEXT_PRIMARY)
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
                                                    .bg(rgb(BG_CARD_HOVER))
                                                    .border_1()
                                                    .border_color(rgba(BORDER_BRIGHT))
                                                    .text_xs()
                                                    .text_color(rgb(TEXT_PRIMARY))
                                                    .cursor_pointer()
                                                    .hover(|s| s.bg(rgb(ACCENT_STRONG)))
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
                                    .pt(px(12.0))
                                    .border_t_1()
                                    .border_color(rgba(BORDER_SUBTLE))
                                    .text_xs()
                                    .text_color(rgb(GREEN_OK))
                                    .child("✓ 本執行檔為 100% 原生 Rust + GPUI（DirectX GPU 渲染），工作管理員中完全沒有任何 WebView2 / Chromium 進程。"),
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

    fn render_immersive_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let np = self.snap.now_playing.as_ref();
        let title = np.map(|t| t.title.clone()).unwrap_or_else(|| "尚未播放".to_string());
        let artist = np.map(|t| t.artist.clone()).unwrap_or_default();
        let album = np.map(|t| t.album.clone()).unwrap_or_default();
        let art = np.map(|t| t.artwork.as_str()).unwrap_or("");
        let qual = self.quality_badge();

        let pos_ms = (self.snap.position_sec * 1000.0) as i64;
        let mut active_lyric_idx: Option<usize> = None;
        for (i, line) in self.lyrics_lines.iter().enumerate() {
            if let Some(st) = line.start {
                if st <= pos_ms + 120 {
                    active_lyric_idx = Some(i);
                }
            }
        }

        let right_pane = match self.immersive_tab {
            ImmersiveTab::Lyrics => {
                if self.lyrics_loading {
                    div()
                        .text_base()
                        .text_color(rgb(TEXT_MUTED))
                        .child("正在載入同步歌詞…")
                } else if self.lyrics_lines.is_empty() {
                    div()
                        .text_base()
                        .text_color(rgb(TEXT_MUTED))
                        .child("此歌曲目前沒有提供同步歌詞")
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(18.0))
                        .py(px(28.0))
                        .children(self.lyrics_lines.iter().enumerate().map(|(i, line)| {
                            let is_active = active_lyric_idx == Some(i);
                            let is_past = active_lyric_idx.is_some_and(|a| i < a);
                            let seek_sec = line.start.map(|ms| (ms as f64) / 1000.0);
                            let line_text = line.text.clone();
                            let bg_text = line.bg_text.clone();
                            div()
                                .id(("lyr-line", i))
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(sec) = seek_sec {
                                        this.send_control("seek", Some(sec));
                                        cx.notify();
                                    }
                                }))
                                .child(
                                    div()
                                        .text_size(if is_active { px(28.0) } else { px(21.0) })
                                        .font_weight(if is_active {
                                            FontWeight::BOLD
                                        } else {
                                            FontWeight::SEMIBOLD
                                        })
                                        .text_color(if is_active {
                                            rgb(0xffffff)
                                        } else if is_past {
                                            rgba(0xffffff55)
                                        } else {
                                            rgba(0xffffff77)
                                        })
                                        .child(line_text),
                                )
                                .when(!bg_text.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .text_sm()
                                            .text_color(if is_active {
                                                rgb(ACCENT)
                                            } else {
                                                rgba(0xffffff44)
                                            })
                                            .child(bg_text),
                                    )
                                })
                        }))
                }
            }
            ImmersiveTab::Queue => {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .py(px(12.0))
                    .children(self.snap.queue.iter().map(|q| {
                        let idx = q.queue_index;
                        let cur = q.is_current;
                        let title = q.track.title.clone();
                        let artist = q.track.artist.clone();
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
                                rgba(ACCENT_SOFT)
                            } else {
                                rgba(0x00000000)
                            })
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xffffff10)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.rt.spawn(async move {
                                    let _ = tokio::task::spawn_blocking(move || {
                                        am_agent::play_queue_index(idx)
                                    })
                                    .await;
                                });
                                cx.notify();
                            }))
                            .child(self.artwork_elem(&art_url, 40.0, 7.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if cur {
                                                rgb(ACCENT)
                                            } else {
                                                rgb(TEXT_PRIMARY)
                                            })
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(TEXT_SECONDARY))
                                            .child(artist),
                                    ),
                            )
                    }))
            }
        };

        div()
            .flex_1()
            .h_full()
            .bg(rgb(0x0d101b))
            .flex()
            .flex_col()
            .p(px(28.0))
            .pb(px(120.0))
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
                            .gap(px(6.0))
                            .p(px(4.0))
                            .rounded(px(999.0))
                            .bg(rgb(BG_CARD))
                            .border_1()
                            .border_color(rgba(BORDER_SUBTLE))
                            .child(
                                div()
                                    .id("imm-tab-lyrics")
                                    .px(px(14.0))
                                    .py(px(6.0))
                                    .rounded(px(999.0))
                                    .cursor_pointer()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .bg(if self.immersive_tab == ImmersiveTab::Lyrics {
                                        rgba(ACCENT_SOFT)
                                    } else {
                                        rgba(0x00000000)
                                    })
                                    .text_color(if self.immersive_tab == ImmersiveTab::Lyrics {
                                        rgb(TEXT_PRIMARY)
                                    } else {
                                        rgb(TEXT_SECONDARY)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.immersive_tab = ImmersiveTab::Lyrics;
                                        cx.notify();
                                    }))
                                    .child("即時歌詞"),
                            )
                            .child(
                                div()
                                    .id("imm-tab-queue")
                                    .px(px(14.0))
                                    .py(px(6.0))
                                    .rounded(px(999.0))
                                    .cursor_pointer()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .bg(if self.immersive_tab == ImmersiveTab::Queue {
                                        rgba(ACCENT_SOFT)
                                    } else {
                                        rgba(0x00000000)
                                    })
                                    .text_color(if self.immersive_tab == ImmersiveTab::Queue {
                                        rgb(TEXT_PRIMARY)
                                    } else {
                                        rgb(TEXT_SECONDARY)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.immersive_tab = ImmersiveTab::Queue;
                                        cx.notify();
                                    }))
                                    .child(format!("待播清單 ({})", self.snap.queue.len())),
                            ),
                    )
                    .child(
                        div()
                            .id("imm-close")
                            .px(px(14.0))
                            .py(px(6.0))
                            .rounded(px(999.0))
                            .bg(rgb(BG_CARD))
                            .border_1()
                            .border_color(rgba(BORDER_SUBTLE))
                            .text_xs()
                            .text_color(rgb(TEXT_SECONDARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(BG_CARD_HOVER)).text_color(rgb(TEXT_PRIMARY)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.immersive_open = false;
                                cx.notify();
                            }))
                            .child("⌄ 收合"),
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
                            .gap(px(12.0))
                            .child(self.artwork_elem(art, 310.0, 18.0))
                            .child(
                                div()
                                    .pt(px(6.0))
                                    .text_2xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_base()
                                    .text_color(rgb(ACCENT))
                                    .child(artist),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(album),
                            )
                            .when_some(qual, |el, q| {
                                el.child(
                                    div()
                                        .flex()
                                        .pt(px(4.0))
                                        .child(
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
                    .child(
                        div()
                            .id("imm-right-scroll")
                            .track_scroll(&self.lyrics_scroll_handle)
                            .flex_1()
                            .h_full()
                            .overflow_y_scroll()
                            .pr(px(12.0))
                            .child(right_pane),
                    ),
            )
    }

    fn render_playbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let np = self.snap.now_playing.as_ref();
        let title = np.map(|t| t.title.clone()).unwrap_or_else(|| "尚未播放".to_string());
        let artist = np.map(|t| t.artist.clone()).unwrap_or_else(|| "點選任一曲目開始播放".to_string());
        let art = np
            .map(|t| {
                if !t.artwork_small.is_empty() {
                    t.artwork_small.as_str()
                } else {
                    t.artwork.as_str()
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
        let vol_w: f32 = 88.0;
        let vol_pct = self.snap.volume.clamp(0.0, 1.0);

        div()
            .absolute()
            .bottom(px(18.0))
            .left(px(260.0))
            .right(px(24.0))
            .h(px(78.0))
            .px(px(18.0))
            .rounded(px(18.0))
            .bg(rgba(BG_DOCK))
            .border_1()
            .border_color(rgba(BORDER_BRIGHT))
            .shadow_lg()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            // Left: track info (click to toggle immersive)
            .child(
                div()
                    .id("dock-track-btn")
                    .w(px(250.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .overflow_hidden()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.immersive_open = !this.immersive_open;
                        cx.notify();
                    }))
                    .child(self.artwork_elem(art, 50.0, 10.0))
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
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_SECONDARY))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .child(artist),
                            ),
                    ),
            )
            // Center: transport + progress bar
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .id("btn-shuf")
                                    .px(px(6.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .text_sm()
                                    .text_color(if self.snap.shuffle_mode > 0 {
                                        rgb(ACCENT)
                                    } else {
                                        rgb(TEXT_SECONDARY)
                                    })
                                    .hover(|s| s.text_color(rgb(TEXT_PRIMARY)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let next = if this.snap.shuffle_mode > 0 { 0.0 } else { 1.0 };
                                        this.send_control("shuffle", Some(next));
                                        cx.notify();
                                    }))
                                    .child("⇄"),
                            )
                            .child(
                                div()
                                    .id("btn-prev")
                                    .px(px(6.0))
                                    .py(px(4.0))
                                    .cursor_pointer()
                                    .text_base()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .hover(|s| s.text_color(rgb(ACCENT)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.send_control("prev", None);
                                        cx.notify();
                                    }))
                                    .child("‹‹"),
                            )
                            .child(
                                div()
                                    .id("btn-play-pause")
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded(px(999.0))
                                    .bg(rgb(0xffffff))
                                    .text_color(rgb(0x0b0d14))
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(0xe2e8f0)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.send_control("toggle", None);
                                        cx.notify();
                                    }))
                                    .child(if self.snap.playing { "❚❚" } else { "▶" }),
                            )
                            .child(
                                div()
                                    .id("btn-next")
                                    .px(px(6.0))
                                    .py(px(4.0))
                                    .cursor_pointer()
                                    .text_base()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .hover(|s| s.text_color(rgb(ACCENT)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.send_control("next", None);
                                        cx.notify();
                                    }))
                                    .child("››"),
                            )
                            .child(
                                div()
                                    .id("btn-rep")
                                    .px(px(6.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .text_sm()
                                    .text_color(if self.snap.repeat_mode > 0 {
                                        rgb(ACCENT)
                                    } else {
                                        rgb(TEXT_SECONDARY)
                                    })
                                    .hover(|s| s.text_color(rgb(TEXT_PRIMARY)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let next = ((this.snap.repeat_mode + 1) % 3) as f64;
                                        this.send_control("repeat", Some(next));
                                        cx.notify();
                                    }))
                                    .child(if self.snap.repeat_mode == 1 {
                                        "↻1"
                                    } else {
                                        "↻"
                                    }),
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
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(format_time(pos)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(0.0))
                                    .w(px(bar_w))
                                    .h(px(14.0))
                                    .children((0..20usize).map(|step| {
                                        let seg_frac = (step as f64 + 0.5) / 20.0;
                                        let filled = (step as f64) / 20.0 <= pct;
                                        div()
                                            .id(("seek-seg", step))
                                            .w(px(bar_w / 20.0))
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
                                            .child(
                                                div()
                                                    .w_full()
                                                    .h(px(4.0))
                                                    .bg(if filled {
                                                        rgb(ACCENT)
                                                    } else {
                                                        rgba(0xffffff24)
                                                    }),
                                            )
                                    })),
                            )
                            .child(
                                div()
                                    .w(px(40.0))
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(format_time(dur)),
                            ),
                    ),
            )
            // Right: Lyrics toggle + Volume
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .id("dock-lyrics-btn")
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(8.0))
                            .cursor_pointer()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .bg(if self.immersive_open {
                                rgba(ACCENT_SOFT)
                            } else {
                                rgba(0xffffff0c)
                            })
                            .text_color(if self.immersive_open {
                                rgb(ACCENT)
                            } else {
                                rgb(TEXT_SECONDARY)
                            })
                            .hover(|s| s.text_color(rgb(TEXT_PRIMARY)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.immersive_open = !this.immersive_open;
                                cx.notify();
                            }))
                            .child("歌詞"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child("VOL"))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .w(px(vol_w))
                                    .h(px(16.0))
                                    .children((0..10usize).map(|step| {
                                        let target_v = (step as f64 + 1.0) / 10.0;
                                        let filled = (step as f64) / 10.0 < vol_pct;
                                        div()
                                            .id(("vol-seg", step))
                                            .w(px(vol_w / 10.0))
                                            .h(px(16.0))
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.send_control("volume", Some(target_v));
                                                cx.notify();
                                            }))
                                            .child(
                                                div()
                                                    .w_full()
                                                    .h(px(4.0))
                                                    .bg(if filled {
                                                        rgb(0xffffff)
                                                    } else {
                                                        rgba(0xffffff24)
                                                    }),
                                            )
                                    })),
                            ),
                    ),
            )
    }
}

impl Render for NyxAppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .relative()
            .size_full()
            .bg(rgb(BG_ROOT))
            .text_color(rgb(TEXT_PRIMARY))
            .flex()
            .flex_col()
            .overflow_hidden()
            // Custom titlebar
            .child(self.render_titlebar(cx))
            // Main workspace (Sidebar + Stage or Immersive)
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .overflow_hidden()
                    .child(self.render_sidebar(cx))
                    .child(if self.immersive_open {
                        self.render_immersive_overlay(cx).into_any_element()
                    } else {
                        self.render_main_stage(cx).into_any_element()
                    }),
            )
            // Floating playbar dock
            .child(self.render_playbar(cx))
            // Floating toast banner
            .when_some(self.toast.clone(), |el, (msg, is_err, _)| {
                el.child(
                    div()
                        .absolute()
                        .top(px(54.0))
                        .right(px(24.0))
                        .px(px(16.0))
                        .py(px(10.0))
                        .rounded(px(10.0))
                        .bg(if is_err { rgb(0x3b151e) } else { rgb(0x162420) })
                        .border_1()
                        .border_color(if is_err { rgb(RED_ERR) } else { rgb(GREEN_OK) })
                        .text_sm()
                        .text_color(rgb(TEXT_PRIMARY))
                        .shadow_md()
                        .child(msg),
                )
            })
    }
}
