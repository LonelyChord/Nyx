// Application State, Async Apple Music API / Artwork Decoder, Monotonic 240Hz Playhead,
// and Persistent Settings for Nyx Native.

#![allow(dead_code)]

use crate::am_agent::{self, AgentTrack, NativePlaybackSnapshot, QueueEdit};
use crate::am_api::{self, LyricLine};
use crate::art_cache;
use crate::desktop;
use crate::discord_rpc::{DiscordActivityPayload, DiscordRpcState, DEFAULT_DISCORD_APP_ID};
use crate::lyrics_ext::LyricsSourcePref;
use crate::moon::Tone;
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

mod actions;
mod animation;
mod library;
mod moon;
mod motion;
mod platform;
mod playback_queue;
mod polling;
mod sleep;

pub use animation::LYRIC_LEAD_MS;
pub use sleep::{SleepTimer, SLEEP_MINUTES};
pub use moon::SONG_STRIPS;
pub use motion::{HoverFade, NavPill, SongFace, SongText};
pub use library::{LibrarySort, LibraryStatus, LibraryView, SortOrder};
pub(crate) use playback_queue::PlaybackCmd;
use playback_queue::{next_playback_seq, run_playback_queue};
use polling::{parse_card, parse_track};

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
    pub lib_albums: Arc<Vec<CollectionCard>>,
    pub lib_songs: Arc<Vec<AgentTrack>>,
    pub recent_tracks: Arc<Vec<AgentTrack>>,
    pub library_status: LibraryStatus,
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
    LibraryFilter,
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
    QueueRow,
}

/// Height of a queue row including its gap, and the space above the first row.
pub const QUEUE_PITCH: f32 = 58.0;
pub const QUEUE_TOP: f32 = 12.0;

/// A queue row being dragged to a new place. Rows are indices into `snap.queue`.
#[derive(Clone, Debug)]
pub struct QueueDrag {
    pub from: usize,
    pub to: usize,
    pub id: String,
    /// Pointer distance from the top of the row.
    pub grab_dy: f32,
    /// Eased offsets of the other rows making room.
    pub shifts: Vec<f32>,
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
    /// The user may rename this playlist and change its songs.
    pub can_edit: bool,
}

/// State of the search for `search_term_shown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchStatus {
    Loading,
    Done,
    Failed,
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
    pub tracks: Arc<Vec<AgentTrack>>,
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
    pub origin: TrackOrigin,
    pub opened_at: Instant,
}

/// The list a track menu was opened from, when songs can be removed from it.
#[derive(Clone, Debug, Default)]
pub enum TrackOrigin {
    #[default]
    None,
    Queue(usize),
    Playlist(CollectionCard),
}

#[derive(Clone, Debug)]
pub struct PlaylistMenuState {
    pub card: CollectionCard,
    pub x: f32,
    pub y: f32,
    pub opened_at: Instant,
}

#[derive(Clone, Debug)]
pub enum PlaylistModalKind {
    Create { pending_track: Option<AgentTrack> },
    Rename(CollectionCard),
    Delete(CollectionCard),
}

#[derive(Clone, Debug)]
pub struct PlaylistModal {
    pub kind: PlaylistModalKind,
    pub opened_at: Instant,
}

#[derive(Clone, Debug)]
pub enum PlaylistChange {
    Renamed(String),
    Deleted,
    TrackRemoved(String),
}

/// The first shelf of the home page in the moon style: one large tile beside a grid.
pub struct Mosaic {
    /// Collection id shown large.
    pub big: String,
    /// Collection the user last started from Nyx.
    pub played: String,
    pub big_on_right: bool,
    /// Where each tile was, relative to the mosaic, when the current move began.
    pub from: HashMap<String, RectF>,
    pub last: HashMap<String, RectF>,
    pub track: AnimTrack,
}

pub struct DecodedArt {
    pub url: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Successively halved copies (`width`, `height`, `rgba`), largest first, so small covers
    /// are never minified straight from the full-size bitmap.
    pub mips: Vec<(u32, u32, Vec<u8>)>,
    pub tone: Tone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Appearance,
    Lyrics,
    Services,
    General,
    Shortcuts,
    Connections,
    About,
}

impl SettingsTab {
    pub const ALL: [(Self, &'static str); 7] = [
        (Self::Appearance, "外觀與動態"),
        (Self::Lyrics, "歌詞"),
        (Self::Services, "帳號與音質"),
        (Self::General, "一般"),
        (Self::Shortcuts, "快捷鍵"),
        (Self::Connections, "連線"),
        (Self::About, "關於"),
    ];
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
        status: LibraryStatus,
    },
    LibraryFailed {
        platform: ActivePlatform,
        message: String,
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
    SearchFailed {
        gen: u64,
        message: String,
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
    PlaylistChanged {
        platform: ActivePlatform,
        id: String,
        change: PlaylistChange,
    },
    RadioTracksReady {
        platform: ActivePlatform,
        name: String,
        tracks: Vec<AgentTrack>,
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
    /// Started at sign-in: the network is up, so the first loads can go ahead.
    NetworkReady,
    SpotifyError(String),
    SmtcCmd(crate::smtc::SmtcCommand),
    Toast {
        text: String,
        is_error: bool,
    },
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
    pub lib_albums: Arc<Vec<CollectionCard>>,
    pub lib_songs: Arc<Vec<AgentTrack>>,
    pub recent_tracks: Arc<Vec<AgentTrack>>,
    pub library_status: LibraryStatus,
    pub library_filter: String,
    pub album_order: SortOrder,
    pub song_order: SortOrder,
    pub album_view: LibraryView<CollectionCard>,
    pub song_view: LibraryView<AgentTrack>,
    pub search_term_shown: String,
    pub search_songs: Vec<AgentTrack>,
    pub search_artists: Vec<CollectionCard>,
    pub search_albums: Vec<CollectionCard>,
    pub search_playlists: Vec<CollectionCard>,
    pub search_status: SearchStatus,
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
    pub lyrics_fetched_with_translation: bool,
    pub lyrics_lines: Vec<LyricLine>,
    pub lyrics_loading: bool,
    pub lyric_focus_springs: Vec<Spring1D>,
    pub lyric_blur_springs: Vec<Spring1D>,
    pub lyrics_scroll_spring: Spring1D,
    pub lyrics_scroll_max: f32,
    pub lyrics_scroll_initialized: bool,
    /// Songs picked in the queue while several are selected.
    pub queue_selection: Option<selection::Selection>,
    pub desktop_lyrics_locked_at: Option<Instant>,
    pub settings_section: SettingsTab,
    /// Shortcut in `personal::KEYS` that waits for its new key.
    pub record_key: Option<usize>,
    /// Whether the Apple Music player is connected, and whether it reported an error.
    pub apple_flags: (bool, bool),
    /// Top, height, scale, unscaled text height and translation height of each line.
    pub lyric_geometry: Vec<[f32; 5]>,
    /// Measured heights of each line and its translation, for `lyric_measure_key`.
    pub lyric_heights: Vec<(f32, f32)>,
    pub lyric_measure_key: (u32, u32, bool),
    pub last_transport_frame: Instant,
    pub manual_lyrics_scroll_until: Option<Instant>,
    /// 0 while the lyrics follow the song, 1 while they are read.
    pub lyrics_reading: f32,
    pub hovered_lyric_idx: Option<usize>,

    // Page & Sidebar scrolling (smooth 240Hz Spring1D!)
    pub page_scroll: Spring1D,
    pub page_scroll_max: f32,
    pub sidebar_scroll: Spring1D,
    pub sidebar_scroll_max: f32,
    /// 0 = full sidebar, 1 = icons only.
    pub sidebar_track: AnimTrack,
    pub sidebar_anim: f32,
    /// Page area of the last frame, and of the frozen page during a transition.
    pub stage_rect: RectF,
    pub stage_snap_rect: RectF,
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
    /// 1 when the new page is further down the sidebar than the old one, otherwise -1.
    pub page_trans_sign: f32,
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

    // Glass style
    pub song_face: SongFace,
    pub hover_fades: HashMap<String, HoverFade>,
    pub nav_pill: NavPill,
    /// Song, loading state and line count of the lyrics on screen, and how far they have faded in.
    pub lyrics_sheet: (String, bool, usize),
    pub lyrics_track: AnimTrack,
    /// When the open menu appeared, for menus that do not keep it themselves.
    pub menu_shown_at: Option<Instant>,

    // Smooth Dynamic Jewel Accent
    pub accent_ink_cur: [f32; 3],
    pub accent_solid_cur: [f32; 3],
    pub orb2_cur: [f32; 3],

    // Moon style
    /// Hues of every cover decoded so far, by URL.
    pub cover_tones: HashMap<String, Tone>,
    pub tone: Tone,
    /// Song the song page last showed, and the wipe that brings in the next one.
    pub song_shown: String,
    pub song_wipe: AnimTrack,
    pub song_wipe_center: (f32, f32),
    /// Cover in the 接下來 strips that was clicked, where the next wipe starts.
    pub strip_clicked: Option<(RectF, Instant)>,
    /// The strips as drawn last, and how wide each wants to be.
    pub strip_rects: Vec<RectF>,
    pub strip_widths: Vec<Spring1D>,
    pub mosaic: Mosaic,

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
    pub queue_drag: Option<QueueDrag>,
    /// Row just dropped and its remaining distance to its place.
    pub queue_settle: Option<(usize, f32)>,
    pub rect_queue_area: Option<RectF>,
    pub text_selection: Option<TextSelection>,
    pub input_all_selected: bool,
    pub loved_ids: HashSet<String>,
    pub track_menu: Option<TrackMenuState>,
    pub playlist_menu: Option<PlaylistMenuState>,
    pub playlist_modal: Option<PlaylistModal>,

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

    // Windows Native SMTC bridge
    pub(crate) smtc: Option<crate::smtc::SmtcBridge>,
    pub(crate) smtc_platform: ActivePlatform,

    // Toast
    pub toast: Option<(String, bool, Instant, Instant)>,

    pub sleep_timer: Option<SleepTimer>,
    pub sleep_label_shown: String,
    /// Top right corner of the open sleep timer menu.
    pub sleep_menu: Option<(f32, f32)>,
    /// Whether Windows starts Nyx at sign-in.
    pub autostart: bool,
    /// Show the small always-on-top player instead of the full window.
    pub mini_mode: bool,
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
        queue_rev: 0,
        sample_rate: None,
        bit_depth: None,
        audio_format: None,
        last_error: None,
    }
}

mod selection;

impl AppState {
    pub fn new(rt: tokio::runtime::Handle, rpc: Arc<DiscordRpcState>) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut loaded_settings = settings::load_settings();
        spotify_api::init_load_auth();
        let saved_sp_cid = spotify_soloist::load_api_key();
        let init_platform = if loaded_settings.active_platform == "spotify" {
            ActivePlatform::Spotify
        } else {
            ActivePlatform::AppleMusic
        };
        if loaded_settings.follow_system_theme {
            if let Some(light) = desktop::system_uses_light_theme() {
                loaded_settings.light_theme = light;
            }
        }
        let saved_vol = loaded_settings.volume.clamp(0.0, 1.0);
        am_agent::set_initial_volume(saved_vol);
        am_agent::set_audio_quality(&loaded_settings.audio_quality);
        spotify_soloist::set_preferred_quality(&loaded_settings.spotify_audio_quality);
        let mut snap = am_agent::get_snapshot();
        snap.volume = saved_vol;
        let init_pos = snap.position_sec;
        let init_sidebar = if loaded_settings.sidebar_collapsed { 1.0 } else { 0.0 };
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
            lib_albums: Arc::default(),
            lib_songs: Arc::default(),
            recent_tracks: Arc::default(),
            library_status: LibraryStatus::default(),
            library_filter: String::new(),
            album_order: SortOrder::default(),
            song_order: SortOrder::default(),
            album_view: LibraryView::default(),
            song_view: LibraryView::default(),
            search_term_shown: String::new(),
            search_songs: Vec::new(),
            search_artists: Vec::new(),
            search_albums: Vec::new(),
            search_playlists: Vec::new(),
            search_status: SearchStatus::Done,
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
            lyrics_fetched_with_translation: false,
            lyrics_lines: Vec::new(),
            lyrics_loading: false,
            lyric_focus_springs: Vec::new(),
            lyric_blur_springs: Vec::new(),
            lyrics_scroll_spring: Spring1D::settled(0.0),
            lyrics_scroll_max: 0.0,
            lyrics_scroll_initialized: false,
            queue_selection: None,
            desktop_lyrics_locked_at: None,
            settings_section: SettingsTab::Appearance,
            record_key: None,
            apple_flags: (false, false),
            lyric_geometry: Vec::new(),
            lyric_heights: Vec::new(),
            lyric_measure_key: (0, 0, false),
            last_transport_frame: now,
            manual_lyrics_scroll_until: None,
            lyrics_reading: 1.0,
            hovered_lyric_idx: None,
            page_scroll: Spring1D::settled(0.0),
            page_scroll_max: 0.0,
            sidebar_scroll: Spring1D::settled(0.0),
            sidebar_scroll_max: 0.0,
            sidebar_track: AnimTrack::settled(init_sidebar, now),
            sidebar_anim: init_sidebar,
            stage_rect: RectF::default(),
            stage_snap_rect: RectF::default(),
            queue_scroll: Spring1D::settled(0.0),
            queue_scroll_max: 0.0,
            last_frame_at: now,
            imm_track: AnimTrack::settled(0.0, now),
            cinema_track: AnimTrack::settled(0.0, now),
            cinema_collapse_track: AnimTrack::settled(0.0, now),
            imm_tab_pill_track: AnimTrack::settled(0.0, now),
            page_trans_track: AnimTrack::settled(1.0, now),
            page_trans_dir: PageTransitionDir::Tab,
            page_trans_sign: 1.0,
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
            song_face: SongFace::new(now),
            hover_fades: HashMap::new(),
            nav_pill: NavPill::new(now),
            lyrics_sheet: Default::default(),
            lyrics_track: AnimTrack::settled(1.0, now),
            menu_shown_at: None,
            accent_ink_cur: rgb_u32_to_f32(def_ink),
            accent_solid_cur: rgb_u32_to_f32(def_solid),
            orb2_cur: rgb_u32_to_f32(0x5c80ff),
            cover_tones: HashMap::new(),
            tone: Tone::default(),
            song_shown: String::new(),
            song_wipe: AnimTrack::settled(1.0, now),
            song_wipe_center: (0.0, 0.0),
            strip_clicked: None,
            strip_rects: Vec::new(),
            strip_widths: vec![Spring1D::settled(1.0); SONG_STRIPS],
            mosaic: Mosaic::new(now),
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
            queue_drag: None,
            queue_settle: None,
            rect_queue_area: None,
            text_selection: None,
            input_all_selected: false,
            loved_ids: HashSet::new(),
            track_menu: None,
            playlist_menu: None,
            playlist_modal: None,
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
            smtc: None,
            smtc_platform: init_platform,
            toast: None,
            sleep_timer: None,
            sleep_label_shown: String::new(),
            sleep_menu: None,
            autostart: desktop::autostart_enabled(),
            mini_mode: false,
        };

        state.ensure_fonts_for_settings(false);
        state
    }


    pub fn save_settings(&self) {
        settings::save_settings(&self.settings);
    }
}
