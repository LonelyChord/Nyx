// Immediate-Mode Direct2D + Direct3D11 HLSL UI Renderer & Hit-Testing Engine
// Canonical Mainline Nyx Layout × AM-Light Optical Liquid Glass, FP16 Aurora,
// Continuous-Curvature Squircles, Zero-Top-Halo Shadows, and Hardware-Blurred Spring1D Lyrics.

#![allow(dead_code)]

use crate::am_agent::{AgentTrack, QueueEdit};
use crate::am_api::{self, TimedWord};
use crate::gpu::{color_rgba, GlassParams, GpuEngine};
use crate::icons::{draw_icon, Icon};
use crate::lyrics_ext::LyricsSourcePref;
use crate::moon::{self as tones, Shades};
use crate::physics::{cjk_stroke_attenuation, lerp, lerp_clamped, RectF};
use crate::state::{
    format_ms, format_time, rgb_f32_to_u32, ActivePlatform, ActiveView, AppState, CollectionCard,
    DragTarget, FlightTarget, ImmersiveTab, InputField, LibrarySort, LibraryStatus,
    PageTransitionDir, PlaylistModalKind, SearchStatus, SleepTimer, SortOrder, TrackOrigin,
    SettingsTab, UpdateStatus, LYRIC_LEAD_MS, QUEUE_PITCH, QUEUE_TOP, SLEEP_MINUTES, SONG_STRIPS,
};
use crate::spotify_api;
use crate::spotify_player::EmbeddedPlayerStatus;
use crate::spotify_soloist::{self, SoloistStatus};
use crate::updater;
use std::sync::Arc;
use std::time::Instant;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows_numerics::{Matrix3x2, Vector2};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_DRAW_TEXT_OPTIONS_NO_SNAP, D2D1_ELLIPSE,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};

mod actions;
pub mod caption;
mod chrome;
mod immersive;
mod mini;
mod moon;
mod motion;
mod overlays;
mod pages;
mod settings;

pub use actions::handle_action;
pub use mini::MINI_SIZE;
use chrome::{
    playbar_rect, render_playbar_capsule, render_sidebar_content, render_sidebar_user_pill, render_topbar,
};
use immersive::{
    render_artwork_flight, render_cinema_overlay, render_immersive_glass_chrome,
    render_immersive_overlay,
};
use motion::{draw_song_cover, text_swap};
use overlays::{
    render_lyrics_source_menu, render_playlist_menu, render_playlist_modal, render_sleep_menu,
    render_spotify_device_menu, render_track_context_menu,
};
use pages::render_main_stage;

const SIDEBAR_W: f32 = 238.0;
/// Width of the sidebar when it only shows icons.
const SIDEBAR_RAIL_W: f32 = 68.0;
const TOPBAR_H: f32 = 44.0;
const HEART_PINK: u32 = 0xfb7185;
const GREEN_OK: u32 = 0x30d158;
const RED_ERR: u32 = 0xf43f5e;
const APPLE_RED: u32 = 0xfa2d48;
const SPOTIFY_GREEN: u32 = 0x1db954;

#[derive(Clone, Debug)]
pub enum UiAction {
    None,
    Occlude,
    Nav(ActiveView),
    Back,
    FocusInput(InputField),
    SearchFor(String),
    ClearRecentSearches,
    SetLibraryOrder(SortOrder),
    ClearLibraryFilter,
    ClearSearch,
    OpenCollection(CollectionCard, Option<String>),
    OpenArtist {
        name: String,
        id: Option<String>,
    },
    PlayCollection(String, String),
    PlayTrack {
        tracks: Arc<Vec<AgentTrack>>,
        idx: usize,
        shuffle: bool,
    },
    PlayQueueIdx(usize),
    TogglePlay,
    Prev,
    Next,
    ToggleShuffle,
    CycleRepeat,
    ToggleLove,
    ToggleLoveTrack(AgentTrack),
    OpenTrackMenu(AgentTrack, f32, f32, TrackOrigin),
    OpenPlaylistMenu(CollectionCard, f32, f32),
    ClosePlaylistMenu,
    EditQueue(QueueEdit),
    /// Row of `snap.queue`.
    StartQueueDrag(usize),
    RemoveFromPlaylist(CollectionCard, AgentTrack),
    CloseTrackMenu,
    ToggleMenuPlaylists,
    AddTrackToPlaylist {
        playlist_id: String,
        playlist_name: String,
        track: AgentTrack,
    },
    OpenPlaylistModal(PlaylistModalKind),
    ClosePlaylistModal,
    SubmitPlaylistModal,
    AddToLibrary {
        col_type: String,
        id: String,
        catalog_id: String,
        label: String,
    },
    QueueTrack {
        track: AgentTrack,
        play_next: bool,
    },
    StartTrackRadio(AgentTrack),
    CopyText(String),
    ToggleMute,
    ToggleTimeMode,
    ToggleImmersive,
    SetImmersive(bool),
    SetCinema(bool),
    SetImmersiveTab(ImmersiveTab),
    ToggleCinemaPanel(ImmersiveTab),
    SeekTo(f64),
    StartDrag(DragTarget),
    WinMin,
    WinMax,
    WinClose,
    QuitApp,
    ToggleSidebar,
    SetMiniMode(bool),
    /// Top right corner of the menu.
    ToggleSleepMenu(f32, f32),
    CloseSleepMenu,
    SetSleepMinutes(u64),
    SetSleepEndOfTrack,
    CancelSleepTimer,
    /// Milliseconds to shift the lyrics by; `None` removes the correction.
    AdjustLyricsOffset(Option<i32>),
    FollowSystemTheme,
    ToggleAutostart,
    SetLightTheme(bool),
    /// `glass` or `moon`.
    SetStyle(&'static str),
    /// Plays a queue entry from its cover strip on the song page.
    PlayStrip(usize, RectF),
    SetAccent(u8),
    SetLyricLayout(usize, u8),
    RecordKey(usize),
    ResetKeys,
    ToggleDynamicAccent,
    ToggleAmbientGlow,
    ToggleFluidMotion,
    ToggleKaraoke,
    ToggleLyricsTranslation,
    ToggleDesktopLyrics,
    ToggleDesktopLyricsLock,
    QueueSelectMode,
    QueueSelect(usize),
    QueueAll,
    QueueApply(bool),
    ToggleCrispLyrics,
    FollowLyrics,
    SettingsSection(SettingsTab),
    ToggleThirdPartyLyrics,
    ToggleDiscordRpc,
    AdjustLyricsSize(f32),
    SetFontFamily(String),
    SetEnglishFont(String),
    SetAnimSpeed(f32),
    SetFrameRate(u16),
    SetAudioQuality(String),
    SetSpotifyAudioQuality(String),
    ToggleSettingsApple,
    ToggleSettingsSpotify,
    ToggleCloseToTray,
    ApplyProfile,
    SwitchPlatform(ActivePlatform),
    StartSpotifyLogin,
    LogoutSpotify,
    OpenExternalUrl(String),
    ToggleSpotifyDeviceMenu,
    CloseSpotifyDeviceMenu,
    RefreshSpotifyDevices,
    TransferSpotifyDevice(String, String),
    StartEmbeddedSpotify,
    StopEmbeddedSpotify,
    SyncSoloist,
    StartSoloist,
    StopSoloist,
    ToggleSoloistKeyEdit,
    StartAppleLogin(bool),
    SubmitAppleManualToken,
    ToggleAppleManualToken,
    LogoutApple,
    CheckForUpdates,
    DownloadAndInstallUpdate,
    RefreshSpotifyHome,
    ToggleLyricsSourceMenu(f32, f32, bool),
    CloseLyricsSourceMenu,
    SetLyricsSourcePref(LyricsSourcePref),
}

#[derive(Clone, Debug)]
pub struct HitRegion {
    pub rect: RectF,
    pub action: UiAction,
    pub cursor_hand: bool,
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub is_light: bool,
    /// The moon style: solid surfaces without glass, shadows or borders around them.
    pub flat: bool,
    /// Text and icons on top of `accent_solid`.
    pub on_accent: D2D1_COLOR_F,
    pub alpha: f32,
    pub shell_tint: D2D1_COLOR_F,
    pub frame_bg: D2D1_COLOR_F,
    pub frame_border: D2D1_COLOR_F,
    pub card_bg: D2D1_COLOR_F,
    pub card_hover: D2D1_COLOR_F,
    pub input_bg: D2D1_COLOR_F,
    pub text_primary: D2D1_COLOR_F,
    pub text_secondary: D2D1_COLOR_F,
    pub text_muted: D2D1_COLOR_F,
    pub accent_ink: D2D1_COLOR_F,
    pub accent_solid: D2D1_COLOR_F,
    pub accent_soft: D2D1_COLOR_F,
    pub border_subtle: D2D1_COLOR_F,
    pub border_bright: D2D1_COLOR_F,
    pub hover_wash: D2D1_COLOR_F,
    pub slider_track: D2D1_COLOR_F,
    pub slider_fill: D2D1_COLOR_F,
    pub play_knob: D2D1_COLOR_F,
    pub glass_tint_rgb: [f32; 3],
    pub accent_solid_rgb: [f32; 3],
    pub accent_ink_u32: u32,
}

impl Palette {
    pub fn scaled(mut self, a: f32) -> Self {
        let a = a.clamp(0.0, 1.0);
        self.alpha *= a;
        self.frame_bg.a *= a;
        self.frame_border.a *= a;
        self.card_bg.a *= a;
        self.card_hover.a *= a;
        self.input_bg.a *= a;
        self.text_primary.a *= a;
        self.text_secondary.a *= a;
        self.text_muted.a *= a;
        self.accent_ink.a *= a;
        self.accent_solid.a *= a;
        self.on_accent.a *= a;
        self.accent_soft.a *= a;
        self.border_subtle.a *= a;
        self.border_bright.a *= a;
        self.hover_wash.a *= a;
        self.slider_track.a *= a;
        self.slider_fill.a *= a;
        self.play_knob.a *= a;
        self
    }
}

/// Discover page wording: (page, albums, songs). Apple Music serves real charts, while Spotify
/// only offers albums and tracks picked from the user's own home feed.
fn discover_labels(platform: ActivePlatform) -> (&'static str, &'static str, &'static str) {
    match platform {
        ActivePlatform::AppleMusic => ("新發現與排行", "熱門專輯", "熱門單曲"),
        ActivePlatform::Spotify => ("為你推薦", "推薦專輯", "你可能想聽"),
    }
}

#[inline]
fn smoothstep01(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn build_moon_palette(state: &AppState) -> Palette {
    let is_light = state.settings.light_theme;
    let s = Shades::new(state.tone, is_light);
    let rgb = |c: D2D1_COLOR_F| [c.r, c.g, c.b];
    // Translucent, so that hovered and selected rows show on the page and on menus alike.
    let wash = |a: f32| tones::with_alpha(s.ink, a);
    Palette {
        is_light,
        flat: true,
        on_accent: s.on_pop,
        alpha: 1.0,
        shell_tint: s.base,
        frame_bg: s.base,
        frame_border: tones::with_alpha(s.line, 0.0),
        card_bg: s.raised,
        card_hover: s.raised,
        input_bg: s.panel,
        text_primary: s.ink,
        text_secondary: s.dim,
        text_muted: tones::with_alpha(s.dim, 0.92),
        accent_ink: s.pop,
        accent_solid: s.pop,
        accent_soft: tones::with_alpha(s.lit, if is_light { 0.26 } else { 0.17 }),
        border_subtle: tones::with_alpha(s.line, 0.55),
        border_bright: s.line,
        hover_wash: wash(0.08),
        slider_track: s.line,
        slider_fill: s.pop,
        play_knob: s.pop,
        glass_tint_rgb: rgb(s.panel),
        accent_solid_rgb: rgb(s.pop),
        accent_ink_u32: tones::to_u32(s.pop),
    }
}

fn build_palette(state: &AppState) -> Palette {
    if state.is_moon() {
        return build_moon_palette(state);
    }
    let is_light = state.settings.light_theme;
    let accent_ink_u32 = rgb_f32_to_u32(state.accent_ink_cur);
    let accent_solid_u32 = rgb_f32_to_u32(state.accent_solid_cur);
    if is_light {
        Palette {
            is_light: true,
            flat: false,
            on_accent: color_rgba(0xffffff, 1.0),
            alpha: 1.0,
            shell_tint: color_rgba(0xf4f6fc, 0.36),
            frame_bg: color_rgba(0xf9fafe, 0.90),
            frame_border: color_rgba(0xffffff, 0.82),
            card_bg: color_rgba(0xffffff, 0.88),
            card_hover: color_rgba(0xffffff, 0.98),
            input_bg: color_rgba(0xffffff, 0.84),
            text_primary: color_rgba(0x11141c, 1.0),
            text_secondary: color_rgba(0x3f4556, 0.92),
            text_muted: color_rgba(0x525a6e, 0.88),
            accent_ink: color_rgba(accent_ink_u32, 1.0),
            accent_solid: color_rgba(accent_solid_u32, 1.0),
            accent_soft: color_rgba(accent_solid_u32, 0.14),
            border_subtle: color_rgba(0x0f172a, 0.08),
            border_bright: color_rgba(0x0f172a, 0.16),
            hover_wash: color_rgba(0x0f172a, 0.07),
            slider_track: color_rgba(0x0f172a, 0.16),
            slider_fill: color_rgba(0x141720, 0.88),
            play_knob: color_rgba(0x141720, 1.0),
            glass_tint_rgb: [0.97, 0.98, 1.0],
            accent_solid_rgb: state.accent_solid_cur,
            accent_ink_u32,
        }
    } else {
        // AM-Light Two-Layer Material Discipline:
        // Crisp obsidian content surfaces (#101013 / #1A1A1F / #24242B, #F5F5F7 / #9A9AA2)
        // reserving optical Liquid Glass strictly for floating chrome!
        Palette {
            is_light: false,
            flat: false,
            on_accent: color_rgba(0xffffff, 1.0),
            alpha: 1.0,
            shell_tint: color_rgba(0x0b0b0f, 0.44),
            frame_bg: color_rgba(0x121218, 0.86),
            frame_border: color_rgba(0xffffff, 0.10),
            card_bg: color_rgba(0x1a1a20, 0.94),
            card_hover: color_rgba(0x24242c, 0.98),
            input_bg: color_rgba(0x1c1c23, 0.92),
            text_primary: color_rgba(0xf5f5f7, 1.0),
            text_secondary: color_rgba(0xb6b6c0, 0.95),
            text_muted: color_rgba(0x9494a0, 0.95),
            accent_ink: color_rgba(accent_ink_u32, 1.0),
            accent_solid: color_rgba(accent_solid_u32, 1.0),
            accent_soft: color_rgba(accent_solid_u32, 0.24),
            border_subtle: color_rgba(0xffffff, 0.075),
            border_bright: color_rgba(0xffffff, 0.16),
            hover_wash: color_rgba(0xffffff, 0.08),
            slider_track: color_rgba(0xffffff, 0.20),
            slider_fill: color_rgba(0xf5f5f7, 0.94),
            play_knob: color_rgba(0xf5f5f7, 1.0),
            glass_tint_rgb: [0.09, 0.09, 0.12],
            accent_solid_rgb: state.accent_solid_cur,
            accent_ink_u32,
        }
    }
}

fn fnv1a64(s: &str, a: u64, b: u64) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ a.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ b;
    for byte in s.as_bytes() {
        h ^= *byte as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[derive(Clone, Debug)]
pub struct SelectableText {
    pub id: u64,
    pub rect: RectF,
    pub text: String,
    pub size_px: f32,
    pub weight: u32,
    pub wrap: bool,
    pub align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
    pub is_input: bool,
}

/// What a right click opens a menu for.
#[derive(Clone, Debug)]
pub enum ContextTarget {
    Track(AgentTrack, TrackOrigin),
    Playlist(CollectionCard),
}

pub struct UiFrame {
    pub hits: Vec<HitRegion>,
    pub selectables: Vec<SelectableText>,
    pub context_targets: Vec<(RectF, ContextTarget)>,
    pub drag_caption_rect: RectF,
    pub main_stage_rect: RectF,
    pub sidebar_scroll_rect: RectF,
    pub lyrics_rect: RectF,
    /// Name of the hovered control and the control it belongs to.
    tooltip: Option<(RectF, String)>,
}

impl Default for UiFrame {
    fn default() -> Self {
        Self {
            hits: Vec::with_capacity(160),
            selectables: Vec::with_capacity(64),
            context_targets: Vec::with_capacity(64),
            drag_caption_rect: RectF::default(),
            main_stage_rect: RectF::default(),
            sidebar_scroll_rect: RectF::default(),
            lyrics_rect: RectF::default(),
            tooltip: None,
        }
    }
}

impl UiFrame {
    fn push_hit(&mut self, rect: RectF, action: UiAction, cursor_hand: bool) {
        self.hits.push(HitRegion {
            rect,
            action,
            cursor_hand,
        });
    }

    fn push_context(&mut self, rect: RectF, target: ContextTarget) {
        self.context_targets.push((rect, target));
    }

    pub fn hit_context(&self, x: f32, y: f32) -> Option<ContextTarget> {
        self.context_targets
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
            .map(|(_, target)| target.clone())
    }

    #[allow(clippy::too_many_arguments)]
    fn push_selectable(
        &mut self,
        id: u64,
        rect: RectF,
        text: &str,
        size_px: f32,
        weight: u32,
        wrap: bool,
        align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
        is_input: bool,
    ) {
        if text.is_empty() && !is_input {
            return;
        }
        self.selectables.push(SelectableText {
            id,
            rect,
            text: text.to_string(),
            size_px,
            weight,
            wrap,
            align,
            is_input,
        });
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<&HitRegion> {
        for h in self.hits.iter().rev() {
            if h.rect.contains(x, y) {
                return Some(h);
            }
        }
        None
    }

    pub fn hit_selectable(&self, x: f32, y: f32) -> Option<&SelectableText> {
        for s in self.selectables.iter().rev() {
            if x >= s.rect.x - 5.0
                && x <= s.rect.right() + 5.0
                && y >= s.rect.y
                && y <= s.rect.bottom()
            {
                return Some(s);
            }
        }
        None
    }
}

/// Draws text while also supporting mouse drag highlighting (`Ctrl+C` copy!) via DirectWrite HitTestTextRange.
#[allow(clippy::too_many_arguments)]
fn draw_selectable_text(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    frame: &mut UiFrame,
    sel_tag: &str,
    text: &str,
    rect: RectF,
    size_px: f32,
    weight: u32,
    color: D2D1_COLOR_F,
    wrap: bool,
    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
) {
    if text.is_empty() {
        return;
    }
    let id = fnv1a64(sel_tag, text.len() as u64, size_px.to_bits() as u64);
    if let Some(ref sel) = state.text_selection {
        if sel.id == id && sel.anchor != sel.caret {
            let mut hl = pal.accent_solid;
            hl.a = if pal.is_light { 0.30 } else { 0.44 };
            gpu.draw_text_selection_highlight(
                text,
                rect,
                size_px,
                weight,
                wrap,
                align,
                sel.anchor,
                sel.caret,
                hl,
            );
        }
    }
    gpu.draw_text(text, rect, size_px, weight, color, wrap, align, false);
    frame.push_selectable(id, rect, text, size_px, weight, wrap, align, false);
}

/// Renders one complete 240Hz frame of Nyx Native (Direct3D11 HLSL + Direct2D 1.1 + DirectWrite)
/// and returns the exact front-to-back hit-test list.
pub fn render_frame(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    is_maximized: bool,
) -> UiFrame {
    // Upload any freshly decoded artwork bitmaps from background tokio workers
    if !state.pending_gpu_art.is_empty() {
        let items: Vec<_> = state.pending_gpu_art.drain(..).collect();
        for item in items {
            let evicted =
                gpu.upload_art_rgba(item.url, item.width, item.height, &item.rgba, &item.mips);
            for key in evicted {
                state.art_decode_requested.remove(&key);
            }
        }
    }
    if state.reload_fonts_flag {
        state.reload_fonts_flag = false;
        let dir = AppState::fonts_cache_dir();
        gpu.reload_custom_fonts(&dir);
        state.lyric_heights.clear();
    }
    gpu.set_font_preset(&state.settings.font_family, &state.settings.english_font);
    if state.clear_blur_lyrics_flag {
        state.clear_blur_lyrics_flag = false;
        state.lyric_heights.clear();
        gpu.clear_blurred_lyrics_cache();
    }
    // Freeze the clean pre-playbar snapshot of the previous page in 0.015ms GPU CopyResource
    // whenever a Forward / Back / Tab navigation begins!
    if state.need_stage_snapshot {
        state.need_stage_snapshot = false;
        state.stage_snap_rect = state.stage_rect;
        gpu.freeze_stage_snapshot();
    }

    let w = gpu.width_dip();
    let h = gpu.height_dip();
    if state.is_moon() && !state.mini_mode && state.begin_song_wipe() {
        state.stage_snap_rect = RectF::new(0.0, 0.0, w, h);
        gpu.freeze_stage_snapshot();
    }
    let pal = build_palette(state);
    gpu.flat_panel = pal.flat.then(|| Shades::new(state.tone, pal.is_light).panel);
    let mut frame = UiFrame::default();
    state.begin_hover_frame();

    let np_art = state.current_art_url();
    if !np_art.is_empty() {
        state.ensure_art_loaded(&np_art);
    }

    if state.mini_mode {
        // No picture of the song page to change over from once the window is large again.
        state.song_shown.clear();
        mini::render_mini_player(gpu, state, pal, &np_art, &mut frame);
        return frame;
    }

    let win_r = if is_maximized { 0.0 } else { 14.0 };
    if pal.flat {
        moon::render_moon_shell(gpu, state, pal, win_r, &mut frame);
    } else {
        render_glass_shell(gpu, state, pal, &np_art, win_r, &mut frame);
    }

    // ---- LAYER 3: 1:1 Shared-Element FLIP Flying Artwork ----
    render_artwork_flight(gpu, state, pal);

    // ---- LAYER 3.5: True Frosted Optical Liquid Glass Floating Menus & Modals ----
    let menu_open = state.track_menu.is_some()
        || state.playlist_menu.is_some()
        || state.playlist_modal.is_some()
        || state.spotify_device_menu_open
        || state.lyrics_source_menu.is_some()
        || state.sleep_menu.is_some();
    if menu_open {
        gpu.capture_and_blur_backdrop();
    }
    let untimed = state.spotify_device_menu_open || state.lyrics_source_menu.is_some() || state.sleep_menu.is_some();
    state.menu_shown_at = if untimed && !pal.flat { state.menu_shown_at.or(Some(Instant::now())) } else { None };
    let opened = (state.track_menu.as_ref().map(|m| (m.opened_at, 0.18)))
        .or(state.playlist_menu.as_ref().map(|m| (m.opened_at, 0.18)))
        .or(state.playlist_modal.as_ref().map(|m| (m.opened_at, 0.22)))
        .or(state.menu_shown_at.map(|at| (at, 0.24)));
    let menu_t = opened.map_or(1.0, |(at, dur)| state.menu_progress(at, dur));
    let fading = !pal.flat && menu_t < 0.99;
    if fading {
        gpu.push_fade(RectF::new(0.0, 0.0, w, h), menu_t);
    }
    if state.track_menu.is_some() {
        render_track_context_menu(gpu, state, pal, w, h, &mut frame);
    }
    if state.playlist_menu.is_some() {
        render_playlist_menu(gpu, state, pal, w, h, &mut frame);
    }
    if state.playlist_modal.is_some() {
        render_playlist_modal(gpu, state, pal, w, h, &mut frame);
    }
    if state.spotify_device_menu_open {
        render_spotify_device_menu(gpu, state, pal, w, h, &mut frame);
    }
    if state.lyrics_source_menu.is_some() {
        render_lyrics_source_menu(gpu, state, pal, w, h, &mut frame);
    }
    if state.sleep_menu.is_some() {
        render_sleep_menu(gpu, state, pal, w, h, &mut frame);
    }
    if fading {
        gpu.pop_clip();
    }

    if let Some((anchor, text)) = frame.tooltip.take() {
        if !menu_open && state.cinema_anim < 0.005 {
            render_tooltip(gpu, pal, anchor, &text);
        }
    }

    // ---- LAYER 4: Toast Notification ----
    render_toast(gpu, state, pal, RectF::new(w - 310.0, 54.0, 286.0, 40.0), &mut frame);

    // Subtle 1px outer window squircle hairline
    if !is_maximized {
        stroke_window_edge(gpu, pal, win_r);
    }

    frame
}

/// Everything below the menus in the glass style: aurora, sidebar, page, playbar and cinema mode.
fn render_glass_shell(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    np_art: &str,
    win_r: f32,
    frame: &mut UiFrame,
) {
    let (w, h) = (gpu.width_dip(), gpu.height_dip());
    // ---- LAYER 0: 30Hz FP16 Living Multi-Current Rotating Aurora + TPDF Dither + Borderless Window Squircle ----
    gpu.render_aurora_backdrop(
        np_art,
        state.fluid_phase,
        pal.is_light,
        state.settings.ambient_glow,
        state.cinema_anim,
        state.accent_solid_cur,
        state.orb2_cur,
        win_r,
    );

    let window = RectF::new(0.0, 0.0, w, h);
    let imm = state.imm_anim.clamp(0.0, 1.0);
    let cin = state.cinema_anim.clamp(0.0, 1.0);
    let imm_moving = imm > 0.005 && imm < 0.995;
    let cin_moving = cin > 0.005 && cin < 0.995;
    if imm_moving || cin_moving {
        // Panels that are still growing bring their own background with them.
        gpu.keep_base();
    }

    // Sidebar, top bar, page area and playbar. Cinema mode covers all of it.
    let mut song_panel = window;
    if cin < 0.995 {
        gpu.fill_squircle(window, win_r, pal.shell_tint);
        render_topbar(gpu, state, pal, w, frame, 1.0);
        let sb_w = sidebar_w(state);
        let sb_rect = RectF::new(0.0, 0.0, sb_w, h);
        render_sidebar_content(gpu, state, pal, sb_rect, frame, 1.0);

        // Floating Apple-Squircle Page Frame (`.page-frame`, mr=12, mb=12, rounded=20)
        let frame_rect = RectF::new(
            sb_w + 2.0,
            TOPBAR_H,
            (w - sb_w - 14.0).max(200.0),
            (h - TOPBAR_H - 12.0).max(200.0),
        );
        frame.main_stage_rect = frame_rect;
        state.stage_rect = frame_rect;
        // The song page grows out of the playbar, over the page that is open.
        song_panel = RectF::lerp(playbar_rect(frame_rect), frame_rect, imm);
        let song_radius = lerp(22.0, 20.0, imm);

        gpu.draw_directional_shadow(frame_rect, 20.0, 0.90, pal.is_light, None, 0.72);
        if imm < 0.995 {
            gpu.fill_squircle(frame_rect, 20.0, pal.frame_bg);
        }

        gpu.push_clip(frame_rect);
        if imm < 0.995 {
            render_page(gpu, state, pal, frame_rect, frame);
            if imm_moving {
                let dim = if pal.is_light { 0.10 } else { 0.38 };
                gpu.fill_squircle(frame_rect, 20.0, color_rgba(0x05060c, dim * smoothstep01(imm / 0.7)));
            }
        }

        let song_a = smoothstep01((imm - 0.20) / 0.62) * smoothstep01(1.0 - cin / 0.60);
        if imm > 0.005 {
            // Clear glass at first, then the background of the song page.
            let solid = smoothstep01(imm / 0.60);
            if imm_moving {
                gpu.capture_and_blur_backdrop();
                gpu.draw_directional_shadow(song_panel, song_radius, 0.90, pal.is_light, None, 0.90);
                gpu.draw_liquid_glass(GlassParams {
                    rect: song_panel,
                    radius: song_radius,
                    is_light: pal.is_light,
                    tint_rgb: pal.glass_tint_rgb,
                    tint_strength: if pal.is_light { 0.46 } else { 0.54 },
                    refraction_px: 14.0,
                    dispersion_px: 1.8,
                    accent_rgb: pal.accent_solid_rgb,
                    accent_mix: 0.30,
                    extra_glow: 0.15,
                });
                gpu.fill_with_base(song_panel, song_radius, solid);
                let mut tint = pal.shell_tint;
                tint.a *= solid;
                gpu.fill_squircle(song_panel, song_radius, tint);
                gpu.push_clip(song_panel);
            }
            render_immersive_overlay(gpu, state, pal, frame_rect, (song_panel, song_radius, solid), song_a, frame);
            if imm_moving {
                gpu.pop_clip();
                gpu.stroke_squircle(song_panel, song_radius, pal.frame_border, 1.0);
            }
        }
        gpu.pop_clip();
        gpu.stroke_squircle(frame_rect, 20.0, pal.frame_border, 1.0);

        // Capture the live frame (scrolling cards, lyrics, aurora) for the glass on top of it.
        gpu.capture_and_blur_backdrop();
        render_sidebar_user_pill(gpu, state, pal, sb_rect, frame);
        if song_a > 0.02 {
            // The buttons at the top ride on the edge of the panel.
            if song_a < 0.99 {
                gpu.push_fade(RectF::new(song_panel.x, song_panel.y, song_panel.w, 70.0), song_a);
            }
            render_immersive_glass_chrome(gpu, state, pal, song_panel, frame);
            if song_a < 0.99 {
                gpu.pop_clip();
            }
        }
        render_playbar_capsule(gpu, state, pal, frame_rect, frame);
    }

    // Cinema mode: the song page opens up to the edges of the window.
    if cin > 0.005 {
        let panel = RectF::lerp(song_panel, window, cin);
        let radius = lerp(20.0, win_r, cin);
        let solid = smoothstep01(cin / 0.55);
        if cin_moving {
            gpu.draw_directional_shadow(panel, radius, 1.0, pal.is_light, None, 0.9 * solid * (1.0 - cin));
            gpu.fill_with_base(panel, radius, solid);
            gpu.push_clip(panel);
        }
        render_cinema_overlay(gpu, state, pal, (panel, radius, solid), frame);
        if cin_moving {
            gpu.pop_clip();
            gpu.stroke_squircle(panel, radius, pal.scaled(1.0 - cin).frame_border, 1.0);
        }
    }
}

/// The page picked in the sidebar. During a page change the old one stays behind it as a
/// picture that goes out of focus, so there is never a moment with nothing to see.
fn render_page(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    stage: RectF,
    frame: &mut UiFrame,
) {
    let pt = state.page_trans_anim.clamp(0.0, 1.0);
    if pt >= 0.995 {
        render_main_stage(gpu, state, pal, stage, frame);
        return;
    }
    let up = state.page_trans_sign;
    let (scale, out_dx, out_dy, in_dx, in_dy) = match state.page_trans_dir {
        PageTransitionDir::Forward => (1.0 - 0.05 * pt, -26.0 * pt, 0.0, 34.0, 0.0),
        PageTransitionDir::Back => (1.0 + 0.04 * pt, 30.0 * pt, 0.0, -26.0, 0.0),
        PageTransitionDir::Tab => (1.0 - 0.02 * pt, 0.0, -26.0 * pt * up, 0.0, 22.0 * up),
    };
    // Going back, the cover flies out of the old page, so its picture has to make way sooner.
    let hold = if state.page_trans_dir == PageTransitionDir::Back { 0.45 } else { 0.62 };
    let out_a = smoothstep01(1.0 - (pt - 0.06) / hold);
    let blur = smoothstep01(pt / 0.40);
    gpu.draw_stage_defocused(state.stage_snap_rect, out_a, blur, scale, out_dx, out_dy);

    // Know where the cover lands from the first frame on, for the flight towards it.
    if state.active_view == ActiveView::Detail {
        let base_y = stage.y + 26.0 - state.page_scroll.pos;
        state.rect_detail_hero = Some(RectF::new(stage.x + 30.0, base_y, 210.0, 210.0));
    }
    let in_a = smoothstep01((pt - 0.08) / 0.56);
    if in_a > 0.01 {
        let rest = (1.0 - pt).powi(2);
        let moved = RectF::new(stage.x + in_dx * rest, stage.y + in_dy * rest, stage.w, stage.h);
        render_main_stage(gpu, state, pal.scaled(in_a), moved, frame);
    }
}


fn stroke_window_edge(gpu: &mut GpuEngine, pal: Palette, radius: f32) {
    let (w, h) = (gpu.width_dip(), gpu.height_dip());
    let (rgb, a) = if pal.is_light { (0x0f172a, 0.12) } else { (0xffffff, 0.14) };
    gpu.stroke_squircle(RectF::new(0.5, 0.5, w - 1.0, h - 1.0), radius, color_rgba(rgb, a), 1.0);
}

fn sidebar_w(state: &AppState) -> f32 {
    lerp(SIDEBAR_W, SIDEBAR_RAIL_W, state.sidebar_anim)
}

/// Small label to the right of `anchor`.
fn render_tooltip(gpu: &mut GpuEngine, pal: Palette, anchor: RectF, text: &str) {
    let tw = gpu.measure_text(text, 12.0, 600).min(260.0);
    let r = RectF::new(anchor.right() + 10.0, anchor.y + anchor.h * 0.5 - 14.0, tw + 22.0, 28.0);
    gpu.draw_directional_shadow(r, 9.0, 0.45, pal.is_light, None, 0.8);
    let bg = gpu
        .flat_panel
        .unwrap_or(color_rgba(if pal.is_light { 0xffffff } else { 0x26262e }, 0.98));
    gpu.fill_squircle(r, 9.0, bg);
    gpu.stroke_squircle(r, 9.0, pal.border_bright, 1.0);
    gpu.draw_text(
        text,
        RectF::new(r.x + 11.0, r.y, tw + 2.0, r.h),
        12.0,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
}

fn render_toast(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    rest: RectF,
    frame: &mut UiFrame,
) {
    let Some((ref msg, is_err, started, until)) = state.toast else {
        return;
    };
    let now = Instant::now();
    let enter = crate::physics::nyx_spring(now.duration_since(started).as_secs_f32() / 0.28);
    let exit = (until.saturating_duration_since(now).as_secs_f32() / 0.28).clamp(0.0, 1.0);
    let op = enter.min(exit);
    let tr = RectF::new(rest.x, rest.y + (1.0 - enter) * -10.0, rest.w, rest.h);
    let bg = if is_err {
        color_rgba(if pal.is_light { 0xfef2f2 } else { 0x3b151e }, 0.94 * op)
    } else {
        color_rgba(if pal.is_light { 0xecfdf5 } else { 0x142420 }, 0.94 * op)
    };
    let bd = color_rgba(if is_err { RED_ERR } else { GREEN_OK }, 0.85 * op);
    gpu.fill_squircle(tr, 12.0, bg);
    gpu.stroke_squircle(tr, 12.0, bd, 1.0);
    let mut tc = pal.text_primary;
    tc.a *= op;
    gpu.draw_text(
        msg,
        tr.inset(14.0, 4.0),
        13.0,
        500,
        tc,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    frame.push_hit(tr, UiAction::Occlude, false);
}

/// Place on a progress bar under the pointer, and the time in the song there.
fn scrub_target(x: f32, bar: RectF, duration: f64) -> Option<(f32, f64)> {
    if bar.w <= 0.0 || !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let fraction = ((x - bar.x) / bar.w).clamp(0.0, 1.0);
    Some((bar.x + bar.w * fraction, duration * fraction as f64))
}

/// Text sung at `ms`.
fn preview_line(lines: &[am_api::LyricLine], ms: i64) -> Option<&str> {
    let line = lines.iter().rev().find(|l| l.start.is_some_and(|s| s <= ms))?;
    if line.end.is_some_and(|end| end <= ms) || line.text.trim().is_empty() {
        return None;
    }
    Some(line.text.trim())
}

/// Time and lyric at the pointer while it is on a progress bar.
fn seek_hint(gpu: &mut GpuEngine, state: &AppState, pal: Palette, bar: RectF, drag: DragTarget) {
    if !bar.contains(state.mouse_x, state.mouse_y) && state.drag_target != drag {
        return;
    }
    let Some((x, sec)) = scrub_target(state.mouse_x, bar, state.snap.duration_sec) else { return };
    let ms = (sec * 1000.0).round() as i64 + state.lyrics_offset_ms();
    let line = preview_line(&state.lyrics_lines, ms);
    let width = if line.is_none() {
        76.0
    } else if state.mini_mode {
        194.0
    } else {
        256.0
    };
    let left = (x - width * 0.5).clamp(6.0, (gpu.width_dip() - width - 6.0).max(6.0));
    let (left, top) = if state.mini_mode {
        (bar.x, 14.0)
    } else if drag == DragTarget::DockSeek {
        (left, bar.y - 84.0)
    } else {
        (left, bar.y - 36.0)
    };
    let bubble = RectF::new(left, top, width, 32.0);
    let (bg, ink) = if pal.is_light { (0xfaf9ff, 0x181822) } else { (0x20202c, 0xffffff) };
    gpu.fill_squircle(bubble, 12.0, color_rgba(bg, 0.98 * pal.alpha));
    gpu.stroke_squircle(bubble, 12.0, color_rgba(ink, 0.16 * pal.alpha), 1.0);
    let clock_w = if line.is_some() { 68.0 } else { width };
    gpu.draw_text(
        &format_time(sec),
        RectF::new(left, bubble.y, clock_w, 32.0),
        12.0,
        700,
        color_rgba(ink, pal.alpha),
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        true,
    );
    if let Some(text) = line {
        gpu.draw_text(
            text,
            RectF::new(left + clock_w, bubble.y, width - clock_w - 10.0, 32.0),
            12.5,
            500,
            color_rgba(ink, 0.86 * pal.alpha),
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
    }
    gpu.fill_squircle(RectF::new(x - 1.0, bar.y + 2.0, 2.0, 14.0), 1.0, pal.text_primary);
}

#[allow(clippy::too_many_arguments)]
fn draw_slider(
    gpu: &mut GpuEngine,
    rect: RectF,
    frac: f32,
    track_h: f32,
    knob_d: f32,
    track_col: D2D1_COLOR_F,
    fill_col: D2D1_COLOR_F,
    knob_col: D2D1_COLOR_F,
    active: bool,
) {
    gpu.begin_d2d();
    let cy = rect.y + rect.h * 0.5;
    let th = if active { track_h + 1.2 } else { track_h };
    let tr = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: rect.x,
            top: cy - th * 0.5,
            right: rect.right(),
            bottom: cy + th * 0.5,
        },
        radiusX: th * 0.5,
        radiusY: th * 0.5,
    };
    gpu.set_brush(track_col);
    unsafe {
        gpu.dc.FillRoundedRectangle(&tr, &gpu.brush);
    }
    let fw = (rect.w * frac.clamp(0.0, 1.0)).max(0.0);
    if fw > 0.5 {
        let fr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.x,
                top: cy - th * 0.5,
                right: rect.x + fw,
                bottom: cy + th * 0.5,
            },
            radiusX: th * 0.5,
            radiusY: th * 0.5,
        };
        gpu.set_brush(fill_col);
        unsafe {
            gpu.dc.FillRoundedRectangle(&fr, &gpu.brush);
        }
    }
    let kd = if active { knob_d + 2.0 } else { knob_d };
    let kx = (rect.x + fw).clamp(rect.x + kd * 0.5, rect.right() - kd * 0.5);
    gpu.set_brush(knob_col);
    unsafe {
        gpu.dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: kx, Y: cy },
                radiusX: kd * 0.5,
                radiusY: kd * 0.5,
            },
            &gpu.brush,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_bar_ends_at_its_edges_and_ignores_live_streams() {
        let bar = RectF::new(30.0, 0.0, 100.0, 18.0);
        assert_eq!(scrub_target(-5.0, bar, 90.0), Some((30.0, 0.0)));
        assert_eq!(scrub_target(80.0, bar, 90.0), Some((80.0, 45.0)));
        assert_eq!(scrub_target(140.0, bar, 90.0), Some((130.0, 90.0)));
        assert_eq!(scrub_target(40.0, bar, 0.0), None);
    }

    #[test]
    fn no_lyric_is_shown_between_two_lines() {
        let lines = [am_api::LyricLine {
            start: Some(500),
            end: Some(1200),
            text: " verse ".into(),
            words: None,
            bg_text: String::new(),
            bg_words: None,
            is_alt_voice: false,
            translation: String::new(),
        }];
        assert_eq!(preview_line(&lines, 499), None);
        assert_eq!(preview_line(&lines, 500), Some("verse"));
        assert_eq!(preview_line(&lines, 1200), None);
    }
}
