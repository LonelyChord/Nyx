// Nyx Native GPUI Interface — Zero WebView2, GPU-rendered Apple Music desktop client.
// Mainline Nyx visual materiality & 60fps flowing lyrics parity:
// - Separate Dark (saturate 2.15, rich jewel glow) & Light (luminous pastel) Gaussian ambient wallpapers
// - Mainline HSL jewel accent tuning (prefers Apple Music bgColor, 12-sector hue-bucket fallback,
//   rejects muddy gray, separate WCAG-tuned accent_ink & accent_solid)
// - Specular top-rim frosted glass framing, floating glass playbar capsule & elevated Light segmented tabs
// - True 60/120fps liquid flowing lyrics: per-line spring focus morph (size + opacity + cascade),
//   character-level feathered karaoke illumination wave, and damped spring scroll centered at 42% viewport

use crate::am_agent::{self, AgentTrack, NativePlaybackSnapshot};
use crate::am_api::{self, LyricLine, TimedWord};
use crate::amp_compat;
use crate::art_cache;
use crate::discord_rpc::{self, DiscordActivityPayload, DiscordRpcState};
use crate::motion::{
    bounds_probe, keyed_bounds_probe, lerp_bounds, new_rect_map, new_rect_slot, nyx_spring,
    AnimTrack, ArtworkFlight, EaseKind, FlightTarget, RectMap, RectSlot, Spring1D,
    SPRING_LYRIC_BLUR, SPRING_LYRIC_FOCUS, SPRING_LYRIC_SCROLL, SPRING_PRESS_IN,
    SPRING_PRESS_OUT,
};
use crate::settings::{self, GpuiSettings};
use crate::win_audio::{self, AudioDeviceInfo};
use gpui::prelude::FluentBuilder;
use gpui::*;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const GREEN_OK: u32 = 0x30d158;
const RED_ERR: u32 = 0xf43f5e;
const HEART_PINK: u32 = 0xfb7185;

// ---- Math & Color Interpolation Helpers ----

fn spring_out(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(4)
}

fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

fn rgb_u32_to_f32(c: u32) -> [f32; 3] {
    [
        ((c >> 16) & 0xff) as f32,
        ((c >> 8) & 0xff) as f32,
        (c & 0xff) as f32,
    ]
}

fn f32_to_rgb_u32(c: [f32; 3]) -> u32 {
    let r = c[0].round().clamp(0.0, 255.0) as u32;
    let g = c[1].round().clamp(0.0, 255.0) as u32;
    let b = c[2].round().clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | b
}

fn with_alpha(rgb_val: u32, alpha_byte: u8) -> u32 {
    ((rgb_val & 0x00ff_ffff) << 8) | (alpha_byte as u32)
}

/// OpenType `tnum` (tabular lining figures) font so timestamps & track durations never jitter horizontally.
fn tabular_font() -> Font {
    Font {
        family: "Segoe UI Variable Text".into(),
        features: FontFeatures(Arc::new(vec![("tnum".to_string(), 1)])),
        fallbacks: None,
        weight: FontWeight::NORMAL,
        style: FontStyle::Normal,
    }
}

/// AM-Light inspired directional bottom-only cover elevation shadows:
/// negative spread pulls blur inward so the cover's top edge stays clean (0% upper halo)
/// while the lower edge casts a crisp close contact shadow + deep ambient lift.
fn cover_elevation_shadows(is_light: bool, scale: f32, accent_rgb: Option<u32>) -> Vec<BoxShadow> {
    let s = scale.clamp(0.35, 1.35);
    let close_c = if is_light { 0x0f172a18 } else { 0x00000072 };
    let far_c = if is_light { 0x0f172a20 } else { 0x0000009c };
    let mut out = vec![
        BoxShadow {
            color: rgba(close_c).into(),
            offset: point(px(0.0), px(6.0 * s)),
            blur_radius: px(14.0 * s),
            spread_radius: px(-3.0 * s),
        },
        BoxShadow {
            color: rgba(far_c).into(),
            offset: point(px(0.0), px(24.0 * s)),
            blur_radius: px(44.0 * s),
            spread_radius: px(-10.0 * s),
        },
    ];
    if let Some(acc) = accent_rgb {
        out.push(BoxShadow {
            color: rgba(with_alpha(acc, if is_light { 0x14 } else { 0x2a })).into(),
            offset: point(px(0.0), px(15.0 * s)),
            blur_radius: px(34.0 * s),
            spread_radius: px(-8.0 * s),
        });
    }
    out
}

/// AM-Light vertical-only optical glass rim (`lightDir = (0, -1)`):
/// bright curved top specular arc + soft top bevel wash + delicate bottom bounce,
/// keeping left/right sides quiet for authentic curved-bezel materiality.
fn attach_vertical_glass_rim(el: Div, is_light: bool, sheen_h: f32, inset_x: f32) -> Div {
    el.child(
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(sheen_h))
            .bg(linear_gradient(
                180.0,
                linear_color_stop(
                    rgba(if is_light { 0xffffff6e } else { 0xffffff18 }),
                    0.0,
                ),
                linear_color_stop(rgba(0xffffff00), 1.0),
            )),
    )
    .child(
        div()
            .absolute()
            .top_0()
            .left(px(inset_x))
            .right(px(inset_x))
            .h(px(1.0))
            .bg(rgba(if is_light { 0xffffffcc } else { 0xffffff42 })),
    )
    .child(
        div()
            .absolute()
            .bottom_0()
            .left(px(inset_x + 4.0))
            .right(px(inset_x + 4.0))
            .h(px(1.0))
            .bg(rgba(if is_light { 0x0f172a10 } else { 0xffffff16 })),
    )
}

/// AM-Light CJK stroke-density glow attenuation so dense kanji/kana stay crisp under frontier bloom.
#[inline]
fn cjk_stroke_attenuation(ch: char) -> f32 {
    let cp = ch as u32;
    if (0x4E00..=0x9FFF).contains(&cp)
        || (0x3400..=0x4DBF).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
    {
        0.46
    } else if (0x3040..=0x30FF).contains(&cp)
        || (0x31F0..=0x31FF).contains(&cp)
        || (0xAC00..=0xD7AF).contains(&cp)
    {
        0.58
    } else {
        1.0
    }
}

#[derive(Clone, Copy)]
struct ThemeColors {
    is_light: bool,
    bg_base: u32,
    shell_tint: u32,
    glass_top: u32,
    glass_bot: u32,
    glass_border: u32,
    capsule_top: u32,
    capsule_bot: u32,
    capsule_border: u32,
    imm_top: u32,
    imm_bot: u32,
    tab_track_bg: u32,
    tab_active_bg: u32,
    surface_card: u32,
    surface_card_hover: u32,
    surface_input: u32,
    accent: u32,       // WCAG-tuned ink/icon accent (--accent-ink)
    accent_solid: u32, // Rich saturated button fill for white text (--accent-solid)
    accent_soft: u32,
    accent_glow: u32,
    orb2_glow: u32,
    text_primary: u32,
    text_secondary: u32,
    text_muted: u32,
    border_subtle: u32,
    border_bright: u32,
    hover_wash: u32,
    slider_fill: u32,
    slider_track: u32,
    play_btn_bg: u32,
    shadow_color: u32,
    nav_active_bg: u32,
    nav_active_fg: u32,
}

fn build_theme(is_light: bool, accent_ink: u32, accent_solid: u32, orb2_rgb: u32) -> ThemeColors {
    let accent_soft = with_alpha(accent_solid, if is_light { 0x24 } else { 0x38 });
    let accent_glow = with_alpha(accent_solid, if is_light { 0x48 } else { 0x6a });
    let orb2_glow = with_alpha(orb2_rgb, if is_light { 0x36 } else { 0x54 });

    if is_light {
        ThemeColors {
            is_light: true,
            bg_base: 0xf2f4fa,
            shell_tint: 0xf4f6fc52,
            glass_top: 0xffffffda,
            glass_bot: 0xf7f9fec4,
            glass_border: 0xffffffd4,
            capsule_top: 0xfffffff4,
            capsule_bot: 0xf4f6fcf8,
            capsule_border: 0x0f172a1e,
            imm_top: 0xffffffcc,
            imm_bot: 0xf6f8fed4,
            tab_track_bg: 0x0f172a12,
            tab_active_bg: 0xffffffff,
            surface_card: 0xffffffe4,
            surface_card_hover: 0xfffffff8,
            surface_input: 0xffffffdc,
            accent: accent_ink,
            accent_solid,
            accent_soft,
            accent_glow,
            orb2_glow,
            text_primary: 0x11141c,
            text_secondary: 0x11141cbb,
            text_muted: 0x11141c8a,
            border_subtle: 0x0f172a16,
            border_bright: 0x0f172a26,
            hover_wash: 0x0f172a11,
            slider_fill: 0x141720de,
            slider_track: 0x0f172a2a,
            play_btn_bg: 0x141720,
            shadow_color: 0x0f172a1a,
            nav_active_bg: 0xffffffe6,
            nav_active_fg: accent_ink,
        }
    } else {
        // AM-Light Two-Layer Material Discipline:
        // Crisp high-contrast obsidian content surfaces (#101014 / #1A1A20 / #24242C, #F5F5F7 / #9E9EA8)
        // while reserving smoked luminous translucency for the outer shell, floating playbar, and lyrics!
        ThemeColors {
            is_light: false,
            bg_base: 0x0a0a0d,
            shell_tint: 0x0c0c1086,
            glass_top: 0x141419e6,
            glass_bot: 0x0e0e13f2,
            glass_border: 0xffffff1c,
            capsule_top: 0x1b1b22f0,
            capsule_bot: 0x111116f8,
            capsule_border: 0xffffff24,
            imm_top: 0x0c0c1054,
            imm_bot: 0x09090d78,
            tab_track_bg: 0x18181ec8,
            tab_active_bg: 0xffffff28,
            surface_card: 0x1a1a20ea,
            surface_card_hover: 0x24242cf4,
            surface_input: 0x1c1c23e8,
            accent: accent_ink,
            accent_solid,
            accent_soft,
            accent_glow,
            orb2_glow,
            text_primary: 0xf5f5f7,
            text_secondary: 0x9e9ea8e6,
            text_muted: 0x7b7b87d8,
            border_subtle: 0xffffff12,
            border_bright: 0xffffff26,
            hover_wash: 0xffffff12,
            slider_fill: 0xf5f5f7ea,
            slider_track: 0xffffff2e,
            play_btn_bg: 0xf5f5f7,
            shadow_color: 0x00000084,
            nav_active_bg: accent_soft,
            nav_active_fg: 0xf5f5f7,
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

fn icon_svg_rgba(path: &'static str, size_px: f32, color: u32) -> Svg {
    svg()
        .path(path)
        .size(px(size_px))
        .flex_shrink_0()
        .text_color(rgba(color))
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
    DisplayName,
    AvatarUrl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ImmersiveTab {
    Lyrics,
    Queue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SliderKind {
    DockSeek,
    DockVol,
    CinemaSeek,
    CinemaVol,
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
    display_name_input: String,
    avatar_url_input: String,
    audio_device: AudioDeviceInfo,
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

    // Playback, Ratings & Immersive/Cinema
    snap: NativePlaybackSnapshot,
    snap_synced_at: Instant,
    install_version: Option<String>,
    immersive_open: bool,
    cinema_mode: bool,
    immersive_tab: ImmersiveTab,
    lyrics_song_id: String,
    lyrics_lines: Vec<LyricLine>,
    lyric_focus_springs: Vec<Spring1D>, // AM-Light 2nd-order per-line focus spring [0.0..1.0]
    lyric_blur_springs: Vec<Spring1D>,  // AM-Light 2nd-order per-line optical blur spring
    lyrics_scroll_spring: Spring1D,     // AM-Light 2nd-order scroll spring (k=92, c=16)
    lyrics_scroll_initialized: bool,
    hovered_lyric_idx: Option<usize>,
    play_press_spring: Spring1D,
    play_pressed: bool,
    lyrics_loading: bool,
    last_active_lyric_idx: Option<usize>,

    loved_song_id: String,
    is_loved: bool,
    pre_mute_volume: f64,
    show_remaining_time: bool,

    // 240Hz Continuity Motion Engine & Shared-Element FLIP State
    last_frame_at: Instant,
    imm_track: AnimTrack,
    cinema_track: AnimTrack,
    cinema_right_collapsed: bool,
    cinema_collapse_track: AnimTrack,
    imm_tab_pill_track: AnimTrack,
    imm_anim: f32,
    cinema_anim: f32,
    cinema_collapse_anim: f32,
    imm_tab_pill_anim: f32,
    artwork_flight: Option<ArtworkFlight>,
    rect_dock_cover: RectSlot,
    rect_imm_cover: RectSlot,
    rect_cin_cover: RectSlot,
    rect_detail_hero: RectSlot,
    rect_imm_right: RectSlot,
    rect_cin_right: RectSlot,
    rect_dock_seek: RectSlot,
    rect_dock_vol: RectSlot,
    rect_cin_seek: RectSlot,
    rect_cin_vol: RectSlot,
    card_rects: RectMap,
    dragging_slider: Option<SliderKind>,
    scrub_preview_sec: Option<f64>,
    seek_hold_until: Option<Instant>,
    last_vol_ipc_at: Instant,
    last_agent_pos_sec: f64,
    is_animating: bool,
    fps_enabled: bool,
    fps_window_start: Instant,
    fps_last_tick: Instant,
    fps_frames: u32,
    fps_max_gap_ms: f64,
    fps_render_sum_ms: f64,
    view_anim_start: Instant,
    fluid_phase: f32,
    accent_ink_cur: [f32; 3],
    accent_solid_cur: [f32; 3],
    orb2_cur: [f32; 3],
    cur_ambient_pair: Option<(PathBuf, PathBuf)>,
    prev_ambient_pair: Option<(PathBuf, PathBuf)>,
    ambient_fade_start: Instant,
    manual_lyrics_scroll_until: Option<Instant>,

    // Discord RPC dedupe
    last_rpc_key: String,
    last_rpc_pos: f64,
    last_rpc_at: Option<Instant>,

    // UI polish
    last_art_epoch: u64,
    toast: Option<(String, bool, Instant, Instant)>,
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
        let init_display_name = loaded_settings.display_name.clone();
        let init_avatar_url = loaded_settings.avatar_url.clone();
        let audio_device = win_audio::get_default_output_device();
        let def_ink = if loaded_settings.light_theme {
            0x4338ca
        } else {
            0x818cf8
        };
        let def_solid = 0x4f46e5;
        let now = Instant::now();

        let init_pos = snap.position_sec;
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
            display_name_input: init_display_name,
            avatar_url_input: init_avatar_url,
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
            snap,
            snap_synced_at: now,
            install_version: install.package_version,
            immersive_open: false,
            cinema_mode: false,
            immersive_tab: ImmersiveTab::Lyrics,
            lyrics_song_id: String::new(),
            lyrics_lines: Vec::new(),
            lyric_focus_springs: Vec::new(),
            lyric_blur_springs: Vec::new(),
            lyrics_scroll_spring: Spring1D::settled(0.0),
            lyrics_scroll_initialized: false,
            hovered_lyric_idx: None,
            play_press_spring: Spring1D::settled(1.0),
            play_pressed: false,
            lyrics_loading: false,
            last_active_lyric_idx: None,
            loved_song_id: String::new(),
            is_loved: false,
            pre_mute_volume: 0.7,
            show_remaining_time: true,
            last_frame_at: now,
            imm_track: AnimTrack::settled(0.0, now),
            cinema_track: AnimTrack::settled(0.0, now),
            cinema_right_collapsed: false,
            cinema_collapse_track: AnimTrack::settled(0.0, now),
            imm_tab_pill_track: AnimTrack::settled(0.0, now),
            imm_anim: 0.0,
            cinema_anim: 0.0,
            cinema_collapse_anim: 0.0,
            imm_tab_pill_anim: 0.0,
            artwork_flight: None,
            rect_dock_cover: new_rect_slot(),
            rect_imm_cover: new_rect_slot(),
            rect_cin_cover: new_rect_slot(),
            rect_detail_hero: new_rect_slot(),
            rect_imm_right: new_rect_slot(),
            rect_cin_right: new_rect_slot(),
            rect_dock_seek: new_rect_slot(),
            rect_dock_vol: new_rect_slot(),
            rect_cin_seek: new_rect_slot(),
            rect_cin_vol: new_rect_slot(),
            card_rects: new_rect_map(),
            dragging_slider: None,
            scrub_preview_sec: None,
            seek_hold_until: None,
            last_vol_ipc_at: now - Duration::from_secs(1),
            last_agent_pos_sec: init_pos,
            is_animating: false,
            fps_enabled: std::env::var_os("NYX_FPS_LOG").is_some(),
            fps_window_start: now,
            fps_last_tick: now,
            fps_frames: 0,
            fps_max_gap_ms: 0.0,
            fps_render_sum_ms: 0.0,
            view_anim_start: now,
            fluid_phase: 0.0,
            accent_ink_cur: rgb_u32_to_f32(def_ink),
            accent_solid_cur: rgb_u32_to_f32(def_solid),
            orb2_cur: rgb_u32_to_f32(0x5c80ff),
            cur_ambient_pair: None,
            prev_ambient_pair: None,
            ambient_fade_start: now - Duration::from_secs(2),
            manual_lyrics_scroll_until: None,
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

        // Background RPC / snapshot pump (60ms)
        cx.spawn(async move |entity, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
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

    /// Continuous monotonic 240Hz playhead position (zero COM poll jitter + instant scrub preview!).
    fn smooth_position_sec(&self) -> f64 {
        if let Some(preview) = self.scrub_preview_sec {
            return if self.snap.duration_sec > 0.0 {
                preview.clamp(0.0, self.snap.duration_sec)
            } else {
                preview.max(0.0)
            };
        }
        let base = self.snap.position_sec;
        let est = if self.snap.playing {
            base + self.snap_synced_at.elapsed().as_secs_f64().min(1.5)
        } else {
            base
        };
        if self.snap.duration_sec > 0.0 {
            est.clamp(0.0, self.snap.duration_sec)
        } else {
            est.max(0.0)
        }
    }

    /// Exact mainline jewel palette resolver:
    /// 1) Prefers Apple Music's curated `bg_color` (boosted via mainline HSL math)
    /// 2) Falls back to 12-sector HSL Hue Histogram (never averages into muddy brown)
    /// 3) Rejects gray/taupe -> crisp Nyx Indigo fallback
    fn target_palette(&self) -> (u32, u32, u32) {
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
        let pal = art_cache::get_palette(u_small)
            .or_else(|| art_cache::get_palette(&tr.artwork));

        // 1. Try Apple Music's curated bg_color first (just like ui/app.js)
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

    /// Advances all 240Hz spring transitions, fluid aurora drift, jewel color lerps,
    /// per-line lyric focus morph, and damped spring lyric auto-scroll.
    fn step_animations(&mut self, window: &mut Window) -> ThemeColors {
        let now = Instant::now();
        let raw_dt = now.duration_since(self.last_frame_at).as_secs_f32();
        // Avoid double-stepping when an event triggers a second render in the same sub-ms
        let dt = if raw_dt < 0.0005 {
            0.0
        } else {
            self.last_frame_at = now;
            raw_dt.min(0.033)
        };

        let mut keep_animating = false;

        // 1. Continuity Apple-spring tracks (frame-rate independent up to 240Hz+)
        self.imm_anim = self.imm_track.sample(now);
        if self.imm_track.is_active(now) {
            keep_animating = true;
        }
        self.cinema_anim = self.cinema_track.sample(now);
        if self.cinema_track.is_active(now) {
            keep_animating = true;
        }
        self.cinema_collapse_anim = self.cinema_collapse_track.sample(now);
        if self.cinema_collapse_track.is_active(now) {
            keep_animating = true;
        }
        self.imm_tab_pill_anim = self.imm_tab_pill_track.sample(now);
        if self.imm_tab_pill_track.is_active(now) {
            keep_animating = true;
        }
        if let Some(ref flight) = self.artwork_flight {
            if flight.track.is_active(now) {
                keep_animating = true;
            } else {
                self.artwork_flight = None;
            }
        }

        // 3. View enter transition (360ms)
        if now.duration_since(self.view_anim_start).as_secs_f32() < 0.38 {
            keep_animating = true;
        }

        // 4. Separate Dark/Light 384x384 TPDF-dithered dual-current aurora sync + 700ms cross-fade
        if self.settings.ambient_glow {
            let desired_amb = self.snap.now_playing.as_ref().and_then(|tr| {
                let url = if !tr.artwork.is_empty() {
                    tr.artwork.as_str()
                } else {
                    tr.artwork_small.as_str()
                };
                art_cache::get_or_build_ambient_pair(url, self.settings.light_theme, &self.rt)
            });
            if desired_amb != self.cur_ambient_pair && desired_amb.is_some() {
                self.prev_ambient_pair = self.cur_ambient_pair.take();
                self.cur_ambient_pair = desired_amb;
                self.ambient_fade_start = now;
            }
            if now.duration_since(self.ambient_fade_start).as_secs_f32() < 0.72 {
                keep_animating = true;
            } else {
                self.prev_ambient_pair = None;
            }
        }

        // 5. Smooth jewel accent_ink, accent_solid & orb2 color lerp
        let (ink_u32, solid_u32, orb2_u32) = self.target_palette();
        let ink_t = rgb_u32_to_f32(ink_u32);
        let solid_t = rgb_u32_to_f32(solid_u32);
        let orb2_t = rgb_u32_to_f32(orb2_u32);
        let c_step = 1.0 - (-6.5 * dt).exp();
        let mut color_moving = false;
        for i in 0..3 {
            if (self.accent_ink_cur[i] - ink_t[i]).abs() > 0.6 {
                self.accent_ink_cur[i] = lerp_f32(self.accent_ink_cur[i], ink_t[i], c_step);
                color_moving = true;
            } else {
                self.accent_ink_cur[i] = ink_t[i];
            }
            if (self.accent_solid_cur[i] - solid_t[i]).abs() > 0.6 {
                self.accent_solid_cur[i] = lerp_f32(self.accent_solid_cur[i], solid_t[i], c_step);
                color_moving = true;
            } else {
                self.accent_solid_cur[i] = solid_t[i];
            }
            if (self.orb2_cur[i] - orb2_t[i]).abs() > 0.6 {
                self.orb2_cur[i] = lerp_f32(self.orb2_cur[i], orb2_t[i], c_step);
                color_moving = true;
            } else {
                self.orb2_cur[i] = orb2_t[i];
            }
        }
        if color_moving {
            keep_animating = true;
        }

        // 6. Fluid aurora drift & silky VSync-locked playhead motion while playing
        if self.snap.playing {
            if self.settings.ambient_glow && self.settings.fluid_motion {
                self.fluid_phase = (self.fluid_phase + dt * 0.34) % (std::f32::consts::TAU * 4.0);
            }
            keep_animating = true;
        }

        // 6b. Tactile Play/Pause button micro-compression spring (AM-Light press physics)
        self.play_press_spring
            .set_target(if self.play_pressed { 0.92 } else { 1.0 });
        let press_params = if self.play_pressed {
            SPRING_PRESS_IN
        } else {
            SPRING_PRESS_OUT
        };
        if self.play_press_spring.step(dt, press_params, 0.001, 0.005) {
            keep_animating = true;
        }

        // 7. True 240Hz AM-Light Second-Order Spring1D Focus, Optical Blur & Auto-Scroll for Lyrics
        if self.imm_anim > 0.05 && !self.lyrics_lines.is_empty() {
            let n = self.lyrics_lines.len();
            if self.lyric_focus_springs.len() != n {
                self.lyric_focus_springs = vec![Spring1D::settled(0.0); n];
                self.lyric_blur_springs = vec![Spring1D::settled(1.2); n];
            }
            let active_idx = self.current_active_lyric_idx();
            let hovered = self.hovered_lyric_idx;
            let mut springs_moving = false;
            for i in 0..n {
                let is_active = active_idx == Some(i);
                let is_hov = hovered == Some(i);
                let dist = active_idx.map(|a| a.abs_diff(i)).unwrap_or(99);
                let target_focus = if is_active { 1.0 } else { 0.0 };
                let target_blur = if is_active || is_hov {
                    0.0
                } else {
                    match dist {
                        1 => 0.58,
                        2 => 1.05,
                        _ => 1.48,
                    }
                };
                self.lyric_focus_springs[i].set_target(target_focus);
                self.lyric_blur_springs[i].set_target(target_blur);
                if self.lyric_focus_springs[i].step(dt, SPRING_LYRIC_FOCUS, 0.002, 0.01) {
                    springs_moving = true;
                }
                if self.lyric_blur_springs[i].step(dt, SPRING_LYRIC_BLUR, 0.004, 0.01) {
                    springs_moving = true;
                }
            }
            if springs_moving {
                keep_animating = true;
            }

            if self.imm_anim > 0.45 && self.immersive_tab == ImmersiveTab::Lyrics {
                let user_override = self
                    .manual_lyrics_scroll_until
                    .is_some_and(|until| now < until);
                let cur_y: f32 = self.lyrics_scroll_handle.offset().y.into();
                if user_override {
                    // Keep spring synced to manual wheel position for velvety handoff
                    self.lyrics_scroll_spring.snap(cur_y);
                    self.lyrics_scroll_initialized = true;
                } else if let Some(a_idx) = active_idx {
                    let vp = self.lyrics_scroll_handle.bounds();
                    if vp.size.height > px(40.0) {
                        if let Some(item_b) = self.lyrics_scroll_handle.bounds_for_item(a_idx) {
                            let max_h: f32 =
                                self.lyrics_scroll_handle.max_offset().height.into();
                            let item_top: f32 = item_b.top().into();
                            let item_h: f32 = item_b.size.height.into();
                            let vp_top: f32 = vp.top().into();
                            let vp_h: f32 = vp.size.height.into();
                            // Exact mainline vertical anchor: 42% viewport center
                            let desired_y = (-(item_top - vp_top - vp_h * 0.42 + item_h * 0.5))
                                .clamp(-max_h, 0.0);
                            if !self.lyrics_scroll_initialized {
                                self.lyrics_scroll_spring.snap(cur_y);
                                self.lyrics_scroll_initialized = true;
                            }
                            self.lyrics_scroll_spring.set_target(desired_y);
                            if self.lyrics_scroll_spring.step(dt, SPRING_LYRIC_SCROLL, 0.35, 1.2) {
                                let next_y = self.lyrics_scroll_spring.pos.clamp(-max_h, 0.0);
                                self.lyrics_scroll_handle
                                    .set_offset(point(px(0.0), px(next_y)));
                                keep_animating = true;
                            } else if (desired_y - cur_y).abs() > 0.5 {
                                self.lyrics_scroll_handle
                                    .set_offset(point(px(0.0), px(desired_y)));
                            }
                        }
                    }
                }
                if self.snap.playing && self.settings.karaoke_words {
                    keep_animating = true;
                }
            }
        }

        // 8. Toast enter/exit animation
        if let Some((_, _, started, until)) = self.toast {
            if now.duration_since(started).as_secs_f32() < 0.32
                || until.saturating_duration_since(now).as_secs_f32() < 0.32
            {
                keep_animating = true;
            }
        }

        self.is_animating = keep_animating;
        if keep_animating {
            window.request_animation_frame();
        }

        build_theme(
            self.settings.light_theme,
            f32_to_rgb_u32(self.accent_ink_cur),
            f32_to_rgb_u32(self.accent_solid_cur),
            f32_to_rgb_u32(self.orb2_cur),
        )
    }

    fn current_art_url(&self) -> String {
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

    fn current_flight_rect(&self, now: Instant) -> Option<(Bounds<Pixels>, f32)> {
        let f = self.artwork_flight.as_ref()?;
        let to_rect = match f.target {
            FlightTarget::ImmersiveCover => self.rect_imm_cover.get(),
            FlightTarget::DockCover => self.rect_dock_cover.get(),
            FlightTarget::CinemaCover => self.rect_cin_cover.get(),
            FlightTarget::DetailHero => self.rect_detail_hero.get(),
        }?;
        let t = f.track.sample(now);
        Some((lerp_bounds(f.from_rect, to_rect, t), lerp_f32(f.from_radius, f.to_radius, t)))
    }

    fn set_immersive(&mut self, open: bool) {
        let now = Instant::now();
        if open == self.immersive_open && !self.cinema_mode {
            return;
        }
        let art_url = self.current_art_url();
        if open {
            if !art_url.is_empty() {
                if let Some((from_rect, from_r)) = self
                    .current_flight_rect(now)
                    .or_else(|| self.rect_dock_cover.get().map(|r| (r, 9.0)))
                {
                    let mut track = AnimTrack::settled(0.0, now);
                    track.set_target(1.0, 0.40, EaseKind::NyxSpring, now);
                    self.artwork_flight = Some(ArtworkFlight {
                        from_rect,
                        from_radius: from_r,
                        to_radius: 18.0,
                        artwork_url: art_url,
                        target: FlightTarget::ImmersiveCover,
                        track,
                    });
                }
            }
            self.immersive_open = true;
            self.cinema_mode = false;
            self.cinema_track.set_target(0.0, 0.32, EaseKind::NyxSpring, now);
            self.imm_track.set_target(1.0, 0.38, EaseKind::NyxSpring, now);
        } else {
            if !art_url.is_empty() {
                let src_slot = if self.cinema_mode {
                    self.rect_cin_cover.get().map(|r| (r, 16.0))
                } else {
                    self.rect_imm_cover.get().map(|r| (r, 18.0))
                };
                if let Some((from_rect, from_r)) = self.current_flight_rect(now).or(src_slot) {
                    let mut track = AnimTrack::settled(0.0, now);
                    track.set_target(1.0, 0.32, EaseKind::NyxSpring, now);
                    self.artwork_flight = Some(ArtworkFlight {
                        from_rect,
                        from_radius: from_r,
                        to_radius: 9.0,
                        artwork_url: art_url,
                        target: FlightTarget::DockCover,
                        track,
                    });
                }
            }
            self.immersive_open = false;
            self.cinema_mode = false;
            self.cinema_track.set_target(0.0, 0.30, EaseKind::NyxSpring, now);
            self.imm_track.set_target(0.0, 0.30, EaseKind::NyxSpring, now);
        }
    }

    fn set_cinema(&mut self, open: bool) {
        let now = Instant::now();
        if open == self.cinema_mode {
            return;
        }
        let art_url = self.current_art_url();
        if open {
            self.audio_device = win_audio::get_default_output_device();
            self.cinema_right_collapsed = false;
            self.cinema_collapse_track = AnimTrack::settled(0.0, now);
            self.cinema_collapse_anim = 0.0;
            if !art_url.is_empty() {
                let src = if self.immersive_open {
                    self.rect_imm_cover.get().map(|r| (r, 18.0))
                } else {
                    self.rect_dock_cover.get().map(|r| (r, 9.0))
                };
                if let Some((from_rect, from_r)) = self.current_flight_rect(now).or(src) {
                    let mut track = AnimTrack::settled(0.0, now);
                    track.set_target(1.0, 0.50, EaseKind::NyxSpring, now);
                    self.artwork_flight = Some(ArtworkFlight {
                        from_rect,
                        from_radius: from_r,
                        to_radius: 16.0,
                        artwork_url: art_url,
                        target: FlightTarget::CinemaCover,
                        track,
                    });
                }
            }
            self.immersive_open = true;
            self.imm_track.set_target(1.0, 0.30, EaseKind::NyxSpring, now);
            self.cinema_mode = true;
            self.cinema_track.set_target(1.0, 0.50, EaseKind::NyxSpring, now);
        } else {
            if !art_url.is_empty() {
                if let Some((from_rect, from_r)) = self
                    .current_flight_rect(now)
                    .or_else(|| self.rect_cin_cover.get().map(|r| (r, 16.0)))
                {
                    let mut track = AnimTrack::settled(0.0, now);
                    track.set_target(1.0, 0.44, EaseKind::NyxSpring, now);
                    self.artwork_flight = Some(ArtworkFlight {
                        from_rect,
                        from_radius: from_r,
                        to_radius: 18.0,
                        artwork_url: art_url,
                        target: FlightTarget::ImmersiveCover,
                        track,
                    });
                }
            }
            self.cinema_mode = false;
            self.cinema_track.set_target(0.0, 0.44, EaseKind::NyxSpring, now);
        }
    }

    fn set_immersive_tab(&mut self, tab: ImmersiveTab) {
        let now = Instant::now();
        self.immersive_tab = tab;
        let target = match tab {
            ImmersiveTab::Lyrics => 0.0,
            ImmersiveTab::Queue => 1.0,
        };
        self.imm_tab_pill_track
            .set_target(target, 0.32, EaseKind::PillSpring, now);
    }

    fn toggle_cinema_tab(&mut self, tab: ImmersiveTab) {
        let now = Instant::now();
        if !self.cinema_right_collapsed && self.immersive_tab == tab {
            self.cinema_right_collapsed = true;
            self.cinema_collapse_track
                .set_target(1.0, 0.46, EaseKind::NyxSpring, now);
        } else {
            self.set_immersive_tab(tab);
            if self.cinema_right_collapsed {
                self.cinema_right_collapsed = false;
                self.cinema_collapse_track
                    .set_target(0.0, 0.46, EaseKind::NyxSpring, now);
            }
        }
    }

    fn apply_slider_position(&mut self, kind: SliderKind, mouse_x: Pixels) {
        let slot = match kind {
            SliderKind::DockSeek => &self.rect_dock_seek,
            SliderKind::DockVol => &self.rect_dock_vol,
            SliderKind::CinemaSeek => &self.rect_cin_seek,
            SliderKind::CinemaVol => &self.rect_cin_vol,
        };
        let Some(b) = slot.get() else {
            return;
        };
        let bx: f32 = b.origin.x.into();
        let bw: f32 = b.size.width.into();
        let mx: f32 = mouse_x.into();
        if bw <= 1.0 {
            return;
        }
        let frac = ((mx - bx) / bw).clamp(0.0, 1.0) as f64;
        match kind {
            SliderKind::DockSeek | SliderKind::CinemaSeek => {
                let d = self.snap.duration_sec;
                if d > 0.0 {
                    // Instant 240Hz visual scrub preview; committed cleanly to AMPLibraryAgent on release!
                    self.scrub_preview_sec = Some(d * frac);
                    self.manual_lyrics_scroll_until = None;
                }
            }
            SliderKind::DockVol | SliderKind::CinemaVol => {
                self.snap.volume = frac;
                let now = Instant::now();
                if now.duration_since(self.last_vol_ipc_at) >= Duration::from_millis(35) {
                    self.last_vol_ipc_at = now;
                    self.send_control("volume", Some(frac));
                }
            }
        }
    }

    fn handle_slider_move(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        if let Some(kind) = self.dragging_slider {
            if ev.dragging() {
                self.apply_slider_position(kind, ev.position.x);
                cx.notify();
            } else {
                self.finish_slider_drag(cx);
            }
        }
    }

    fn finish_slider_drag(&mut self, cx: &mut Context<Self>) {
        let Some(kind) = self.dragging_slider.take() else {
            return;
        };
        match kind {
            SliderKind::DockSeek | SliderKind::CinemaSeek => {
                if let Some(target) = self.scrub_preview_sec.take() {
                    let now = Instant::now();
                    self.manual_lyrics_scroll_until = None;
                    self.snap.position_sec = target;
                    self.snap_synced_at = now;
                    self.last_agent_pos_sec = target;
                    self.seek_hold_until = Some(now + Duration::from_millis(450));
                    self.send_control("seek", Some(target));
                }
            }
            SliderKind::DockVol | SliderKind::CinemaVol => {
                self.last_vol_ipc_at = Instant::now();
                self.send_control("volume", Some(self.snap.volume));
            }
        }
        cx.notify();
    }

    fn navigate_to(&mut self, target: ActiveView) {
        if self.active_view != target {
            self.nav_history.push(self.active_view.clone());
            if self.nav_history.len() > 24 {
                self.nav_history.remove(0);
            }
            self.active_view = target;
            self.view_anim_start = Instant::now();
            self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        }
        if self.immersive_open || self.cinema_mode {
            self.set_immersive(false);
        }
        self.input_target = InputTarget::None;
    }

    fn navigate_back(&mut self) {
        if self.cinema_mode {
            self.set_cinema(false);
            return;
        }
        if self.immersive_open {
            self.set_immersive(false);
            return;
        }
        if let Some(prev) = self.nav_history.pop() {
            self.active_view = prev;
            self.view_anim_start = Instant::now();
            self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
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
        let pos = self.smooth_position_sec();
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
        let pos_ms = (self.smooth_position_sec() * 1000.0) as i64;
        let mut active: Option<usize> = None;
        for (i, line) in self.lyrics_lines.iter().enumerate() {
            if let Some(st) = line.start {
                if st <= pos_ms + 140 {
                    active = Some(i);
                } else {
                    break;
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
                    let already_viewing_same = self.active_view == ActiveView::Detail
                        && self.detail.as_ref().is_some_and(|d| d.id == detail.id);
                    self.detail = Some(detail);
                    if !already_viewing_same {
                        self.navigate_to(ActiveView::Detail);
                    }
                    self.loading_text = None;
                }
                UiMsg::ArtistLoaded(artist) => {
                    self.artist_detail = Some(artist);
                    self.navigate_to(ActiveView::Artist);
                    self.loading_text = None;
                }
                UiMsg::LyricsLoaded { song_id, lines } => {
                    if song_id == self.lyrics_song_id {
                        self.lyric_focus_springs = vec![Spring1D::settled(0.0); lines.len()];
                        self.lyric_blur_springs = vec![Spring1D::settled(1.2); lines.len()];
                        self.lyrics_scroll_spring.snap(0.0);
                        self.lyrics_scroll_initialized = false;
                        self.hovered_lyric_idx = None;
                        self.lyrics_lines = lines;
                        self.lyrics_loading = false;
                        self.last_active_lyric_idx = None;
                        self.lyrics_scroll_handle.set_offset(point(px(0.0), px(0.0)));
                    }
                }
                UiMsg::SongRatingLoaded { song_id, loved } => {
                    if song_id == self.loved_song_id {
                        self.is_loved = loved;
                    }
                }
                UiMsg::Toast { text, is_error } => {
                    let now = Instant::now();
                    if is_error {
                        self.loading_text = None;
                    }
                    self.toast = Some((text, is_error, now, now + Duration::from_secs(4)));
                }
                UiMsg::AuthUpdated => {
                    self.load_home();
                    self.load_library();
                }
            }
        }

        if let Some((_, _, _, until)) = self.toast {
            if Instant::now() >= until {
                self.toast = None;
                dirty = true;
            }
        }

        let art_ep = art_cache::art_epoch();
        if art_ep != self.last_art_epoch {
            self.last_art_epoch = art_ep;
            dirty = true;
        }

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

        let now = Instant::now();
        let est_pos = self.smooth_position_sec();
        let track_changed = prev_id != next_id;
        let state_changed = fresh.connected != self.snap.connected
            || fresh.playing != self.snap.playing
            || fresh.shuffle_mode != self.snap.shuffle_mode
            || fresh.repeat_mode != self.snap.repeat_mode
            || fresh.audio_format != self.snap.audio_format
            || track_changed
            || fresh.queue.len() != self.snap.queue.len();
        let dragging_seek = matches!(
            self.dragging_slider,
            Some(SliderKind::DockSeek | SliderKind::CinemaSeek)
        );
        let dragging_vol = matches!(
            self.dragging_slider,
            Some(SliderKind::DockVol | SliderKind::CinemaVol)
        );
        let in_seek_hold = self.seek_hold_until.is_some_and(|until| now < until);
        let vol_changed = !dragging_vol && (fresh.volume - self.snap.volume).abs() > 0.01;
        let agent_pos_moved = (fresh.position_sec - self.last_agent_pos_sec).abs() > 0.005;

        if state_changed || vol_changed || agent_pos_moved {
            let keep_vol = self.snap.volume;
            let keep_pos = self.snap.position_sec;
            let keep_synced = self.snap_synced_at;
            let agent_pos = fresh.position_sec;
            self.snap = fresh;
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
                    // Monotonic drift-corrected clock: prevents backward COM polling jitter!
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
                // Same stale COM timestamp — keep monotonic clock untouched!
                self.snap.position_sec = keep_pos;
                self.snap_synced_at = keep_synced;
            }
            // Only force an out-of-phase redraw if state changed or VSync RAF isn't already running
            if state_changed || vol_changed || !self.is_animating {
                dirty = true;
            }
        }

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

        if self.immersive_open && self.immersive_tab == ImmersiveTab::Lyrics {
            let cur_idx = self.current_active_lyric_idx();
            if cur_idx != self.last_active_lyric_idx {
                self.last_active_lyric_idx = cur_idx;
                dirty = true;
            }
        }

        self.sync_discord_rpc(false);

        dirty
    }

    fn show_toast(&mut self, text: impl Into<String>, is_error: bool) {
        let now = Instant::now();
        self.toast = Some((text.into(), is_error, now, now + Duration::from_secs(4)));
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

    fn open_collection_from_card(&mut self, card: CollectionCard, card_key: String) {
        let is_station = card.col_type == "stations" || card.id.starts_with("ra.");
        if !is_station {
            let now = Instant::now();
            if let Some(from_rect) = self.card_rects.borrow().get(&card_key).copied() {
                if !card.artwork.is_empty() {
                    let mut track = AnimTrack::settled(0.0, now);
                    track.set_target(1.0, 0.40, EaseKind::NyxSpring, now);
                    self.artwork_flight = Some(ArtworkFlight {
                        from_rect,
                        from_radius: 10.0,
                        to_radius: 16.0,
                        artwork_url: card.artwork.clone(),
                        target: FlightTarget::DetailHero,
                        track,
                    });
                }
            }
            // Instant Continuity placeholder so Hero artwork & title appear on Frame 1!
            self.detail = Some(CollectionDetail {
                id: card.id.clone(),
                col_type: card.col_type.clone(),
                name: card.name.clone(),
                subtitle: card.subtitle.clone(),
                description: String::new(),
                artwork: card.artwork.clone(),
                tracks: Vec::new(),
            });
            self.navigate_to(ActiveView::Detail);
        }
        self.open_collection(card.col_type, card.id);
    }

    fn open_collection(&mut self, col_type: String, id: String) {
        if self.immersive_open || self.cinema_mode {
            self.set_immersive(false);
        }
        if col_type == "stations" || id.starts_with("ra.") {
            self.show_toast("正在啟動專屬電台…", false);
            let tx = self.tx.clone();
            self.rt.spawn(async move {
                match am_api::fetch_station_tracks(&id).await {
                    Ok(tracks) => {
                        let res = tokio::task::spawn_blocking(move || {
                            am_agent::play_tracks(tracks, 0, false, true)
                        })
                        .await;
                        if let Ok(Err(e)) = res {
                            let _ = tx.send(UiMsg::Toast {
                                text: format!("播放電台失敗：{e}"),
                                is_error: true,
                            });
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("無法開啟電台：{e}"),
                            is_error: true,
                        });
                    }
                }
            });
            return;
        }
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

    fn play_collection_now(&self, col_type: String, id: String) {
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let tracks_res = if col_type == "stations" || id.starts_with("ra.") {
                am_api::fetch_station_tracks(&id).await
            } else {
                am_api::fetch_collection_tracks(&col_type, &id, Some("zh-TW"), 4)
                    .await
                    .map(|(_, tr)| tr)
            };
            match tracks_res {
                Ok(tracks) if !tracks.is_empty() => {
                    let res = tokio::task::spawn_blocking(move || {
                        am_agent::play_tracks(tracks, 0, false, true)
                    })
                    .await;
                    if let Ok(Err(e)) = res {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("播放失敗：{e}"),
                            is_error: true,
                        });
                    }
                }
                Ok(_) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: "此歌單目前沒有可播放曲目".to_string(),
                        is_error: true,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("載入播放清單失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    fn add_to_library(&self, col_type: String, id: String, label: &'static str) {
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match am_api::rpc_add_to_library(&json!({ "type": col_type, "id": id })).await {
                Ok(_) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("已加入資料庫：{label}"),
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

    fn open_artist(&mut self, artist_id: String, artist_name: String, song_catalog_id: String) {
        if artist_id.trim().is_empty()
            && artist_name.trim().is_empty()
            && song_catalog_id.trim().is_empty()
        {
            return;
        }
        self.immersive_open = false;
        self.cinema_mode = false;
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
        self.lyric_focus_springs.clear();
        self.lyric_blur_springs.clear();
        self.lyrics_scroll_spring.snap(0.0);
        self.lyrics_scroll_initialized = false;
        self.hovered_lyric_idx = None;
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
            if self.cinema_mode {
                self.set_cinema(false);
                cx.notify();
                return;
            }
            if self.immersive_open {
                self.set_immersive(false);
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
                let next = !self.immersive_open;
                self.set_immersive(next);
                cx.notify();
                return;
            }
            if key == "f" && !ctrl && self.immersive_open {
                let next = !self.cinema_mode;
                self.set_cinema(next);
                cx.notify();
                return;
            }
            return;
        }

        if ctrl && key.eq_ignore_ascii_case("v") {
            if let Some(clip) = cx.read_from_clipboard().and_then(|c| c.text()) {
                match self.input_target {
                    InputTarget::Search => self.search_query.push_str(clip.trim()),
                    InputTarget::Token => self.token_input.push_str(clip.trim()),
                    InputTarget::DisplayName => self.display_name_input.push_str(clip.trim()),
                    InputTarget::AvatarUrl => self.avatar_url_input.push_str(clip.trim()),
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
                    InputTarget::DisplayName => {
                        self.display_name_input.pop();
                    }
                    InputTarget::AvatarUrl => {
                        self.avatar_url_input.pop();
                    }
                    InputTarget::None => {}
                }
                cx.notify();
            }
            "enter" => {
                match self.input_target {
                    InputTarget::Search => self.run_search(),
                    InputTarget::Token => self.save_token(),
                    InputTarget::DisplayName | InputTarget::AvatarUrl => {
                        self.save_profile_settings();
                    }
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
                                InputTarget::DisplayName => self.display_name_input.push_str(ch),
                                InputTarget::AvatarUrl => self.avatar_url_input.push_str(ch),
                                InputTarget::None => {}
                            }
                            cx.notify();
                        }
                    }
                }
            }
        }
    }

    fn save_profile_settings(&mut self) {
        self.settings.display_name = self.display_name_input.trim().to_string();
        self.settings.avatar_url = self
            .avatar_url_input
            .trim()
            .trim_matches('"')
            .to_string();
        self.save_settings_now();
        self.input_target = InputTarget::None;
        self.show_toast("已儲存個人顯示名稱與頭像", false);
    }

    fn resolve_avatar_path(&self, auth_avatar: &str) -> Option<PathBuf> {
        let src = if !self.settings.avatar_url.trim().is_empty() {
            self.settings.avatar_url.trim()
        } else {
            auth_avatar.trim()
        };
        if src.is_empty() {
            return None;
        }
        if src.starts_with("http://") || src.starts_with("https://") {
            return art_cache::get_or_fetch(src, &self.rt);
        }
        let p = PathBuf::from(src);
        if p.exists() {
            Some(p)
        } else {
            None
        }
    }

    fn artwork_elem(&self, t: ThemeColors, url: &str, size_px: f32, radius_px: f32) -> Div {
        let local: Option<PathBuf> = art_cache::get_or_fetch(url, &self.rt);
        let base = div()
            .w(px(size_px))
            .h(px(size_px))
            .rounded(px(radius_px))
            .overflow_hidden()
            .bg(rgba(t.surface_card_hover))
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
            base.child(icon_svg_rgba("icons/music.svg", icon_sz, t.text_muted))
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

    /// Full-window 384x384 TPDF-dithered dual-current living aurora backdrop
    /// (zero 8-bit banding + opposing organic color drift at 240Hz).
    fn render_ambient_backdrop(&self, t: ThemeColors) -> impl IntoElement {
        let phase = self.fluid_phase;
        let dx_bg = phase.sin() * 28.0;
        let dy_bg = (phase * 0.77).cos() * 22.0;
        let dx_b2 = (phase * 0.61).cos() * -42.0;
        let dy_b2 = (phase * 0.89).sin() * 34.0;
        let orb1_dx = (phase * 1.15).sin() * 72.0;
        let orb1_dy = (phase * 0.85).cos() * 48.0;
        let orb2_dx = (phase * 0.92).cos() * -68.0;
        let orb2_dy = (phase * 1.08).sin() * -52.0;

        let fade_raw = self.ambient_fade_start.elapsed().as_secs_f32() / 0.70;
        let fade_t = spring_out(fade_raw);
        let cin = self.cinema_anim;
        let imm_or_cin = self.imm_anim.max(cin);
        let base_img_op = if t.is_light {
            lerp_f32(0.86, 0.78, cin)
        } else {
            lerp_f32(0.94, 1.0, imm_or_cin)
        };
        let layer_b_op = if t.is_light {
            lerp_f32(0.22, 0.34, imm_or_cin)
        } else {
            lerp_f32(0.28, 0.44, imm_or_cin)
        };

        let vig_top = if t.is_light {
            0xffffff28
        } else if cin > 0.5 {
            0x08080c12
        } else {
            0x08080c1e
        };
        let vig_bot = if t.is_light {
            0xf5f7fd48
        } else if cin > 0.5 {
            0x08080c36
        } else {
            0x08080c62
        };

        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .bg(rgb(t.bg_base))
            .when(self.settings.ambient_glow, |el| {
                el.when_some(self.prev_ambient_pair.clone(), |el, (pa, _pb)| {
                    el.child(
                        div()
                            .absolute()
                            .left(px(-84.0 + dx_bg))
                            .top(px(-68.0 + dy_bg))
                            .right(px(-84.0 - dx_bg))
                            .bottom(px(-68.0 - dy_bg))
                            .opacity(base_img_op * (1.0 - fade_t))
                            .child(img(pa).size_full().object_fit(ObjectFit::Cover)),
                    )
                })
                .when_some(self.cur_ambient_pair.clone(), |el, (pa, pb)| {
                    el.child(
                        div()
                            .absolute()
                            .left(px(-84.0 + dx_bg))
                            .top(px(-68.0 + dy_bg))
                            .right(px(-84.0 - dx_bg))
                            .bottom(px(-68.0 - dy_bg))
                            .opacity(base_img_op * fade_t)
                            .child(img(pa).size_full().object_fit(ObjectFit::Cover)),
                    )
                    // Counter-orbiting secondary aurora current (AM-Light living depth!)
                    .child(
                        div()
                            .absolute()
                            .left(px(-96.0 + dx_b2))
                            .top(px(-82.0 + dy_b2))
                            .right(px(-96.0 - dx_b2))
                            .bottom(px(-82.0 - dy_b2))
                            .opacity(layer_b_op * fade_t)
                            .child(img(pb).size_full().object_fit(ObjectFit::Cover)),
                    )
                })
                // Fallback Gaussian BoxShadow Orbs only when no pre-baked ambient wallpaper is active
                .when(self.cur_ambient_pair.is_none(), |el| {
                    el.child(
                        div()
                            .absolute()
                            .left(px(-140.0 + orb1_dx))
                            .top(px(-140.0 + orb1_dy))
                            .w(px(220.0))
                            .h(px(220.0))
                            .rounded(px(999.0))
                            .shadow(vec![BoxShadow {
                                color: rgba(t.accent_glow).into(),
                                offset: point(px(0.0), px(0.0)),
                                blur_radius: px(220.0),
                                spread_radius: px(110.0),
                            }]),
                    )
                    .child(
                        div()
                            .absolute()
                            .right(px(-140.0 + orb2_dx))
                            .bottom(px(-150.0 + orb2_dy))
                            .w(px(240.0))
                            .h(px(240.0))
                            .rounded(px(999.0))
                            .shadow(vec![BoxShadow {
                                color: rgba(t.orb2_glow).into(),
                                offset: point(px(0.0), px(0.0)),
                                blur_radius: px(230.0),
                                spread_radius: px(115.0),
                            }]),
                    )
                })
            })
            .child(
                div().absolute().inset_0().bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgba(vig_top), 0.0),
                    linear_color_stop(rgba(vig_bot), 1.0),
                )),
            )
    }

    /// Unified Left Sidebar (shares seamless translucent shell with top bar; smoothly collapses in Cinema mode).
    fn render_sidebar(&self, t: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        let auth = am_api::get_auth_snapshot();
        let authed = !auth.user_token.trim().is_empty();
        let user_label = if !self.settings.display_name.trim().is_empty() {
            self.settings.display_name.trim().to_string()
        } else if !auth.user_name.is_empty() {
            auth.user_name.clone()
        } else if authed {
            "Apple Music".to_string()
        } else {
            "尚未登入".to_string()
        };
        let avatar_path = self.resolve_avatar_path(&auth.user_avatar);
        let user_initial = user_label
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "N".to_string());

        let cin = self.cinema_anim;
        let sb_width = 238.0 * (1.0 - cin);
        let sb_opacity = (1.0 - cin * 1.4).clamp(0.0, 1.0);

        let nav_btn =
            |id: &'static str, icon_path: &'static str, label: &'static str, target: ActiveView| {
                let active = !self.immersive_open && self.active_view == target;
                div()
                    .id(id)
                    .w_full()
                    .px(px(10.0))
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
                        rgba(t.nav_active_bg)
                    } else {
                        rgba(0x00000000)
                    })
                    .when(active && t.is_light, |el| {
                        el.shadow(vec![BoxShadow {
                            color: rgba(0x0f172a12).into(),
                            offset: point(px(0.0), px(2.0)),
                            blur_radius: px(10.0),
                            spread_radius: px(0.0),
                        }])
                    })
                    .text_color(if active {
                        rgb(t.nav_active_fg)
                    } else {
                        rgba(t.text_secondary)
                    })
                    .hover(move |s| {
                        if active {
                            s
                        } else {
                            s.bg(rgba(t.hover_wash))
                                .text_color(rgb(t.text_primary))
                                .pl(px(12.0))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.navigate_to(target.clone());
                        cx.notify();
                    }))
                    .child(icon_svg(icon_path, 16.0, t.accent))
                    .child(label)
            };

        let search_focused = self.input_target == InputTarget::Search;
        let search_display = if self.search_query.is_empty() {
            if search_focused {
                "輸入關鍵字後按 Enter…".to_string()
            } else {
                "搜尋歌曲、專輯、歌單".to_string()
            }
        } else if search_focused {
            format!("{}|", self.search_query)
        } else {
            self.search_query.clone()
        };

        let logo_asset = if t.is_light {
            "icons/logo-light.png"
        } else {
            "icons/logo-dark.png"
        };

        div()
            .w(px(sb_width))
            .h_full()
            .flex_shrink_0()
            .overflow_hidden()
            .opacity(sb_opacity)
            .flex()
            .flex_col()
            .justify_between()
            .pt(px(6.0))
            .child(
                div()
                    .w(px(238.0))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    // Brand header
                    .child(
                        div()
                            .h(px(48.0))
                            .px(px(18.0))
                            .pb(px(4.0))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .window_control_area(WindowControlArea::Drag)
                            .child(
                                div()
                                    .w(px(24.0))
                                    .h(px(24.0))
                                    .rounded(px(6.0))
                                    .overflow_hidden()
                                    .shadow(vec![BoxShadow {
                                        color: rgba(t.shadow_color).into(),
                                        offset: point(px(0.0), px(2.0)),
                                        blur_radius: px(8.0),
                                        spread_radius: px(0.0),
                                    }])
                                    .child(
                                        img(logo_asset)
                                            .w(px(24.0))
                                            .h(px(24.0))
                                            .rounded(px(6.0))
                                            .object_fit(ObjectFit::Cover),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(19.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.text_primary))
                                    .child("Nyx"),
                            ),
                    )
                    // Search pill
                    .child(
                        div().px(px(14.0)).pb(px(12.0)).child(
                            div()
                                .id("sidebar-search-box")
                                .w_full()
                                .h(px(34.0))
                                .px(px(11.0))
                                .rounded(px(10.0))
                                .bg(rgba(t.surface_input))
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
                                .child(icon_svg_rgba(
                                    "icons/search.svg",
                                    14.0,
                                    if search_focused {
                                        with_alpha(t.accent, 0xff)
                                    } else {
                                        t.text_muted
                                    },
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .text_xs()
                                        .text_color(if self.search_query.is_empty() {
                                            rgba(t.text_muted)
                                        } else {
                                            rgb(t.text_primary)
                                        })
                                        .child(search_display),
                                ),
                        ),
                    )
                    // Navigation links
                    .child(
                        div()
                            .px(px(12.0))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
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
                                    .pt(px(12.0))
                                    .pb(px(4.0))
                                    .px(px(10.0))
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgba(t.text_muted))
                                    .child("資料庫"),
                            )
                            .child(nav_btn(
                                "nav-albums",
                                "icons/disc.svg",
                                "專輯",
                                ActiveView::Albums,
                            ))
                            .child(nav_btn(
                                "nav-songs",
                                "icons/music.svg",
                                "歌曲",
                                ActiveView::Songs,
                            ))
                            .child(nav_btn(
                                "nav-recent",
                                "icons/clock.svg",
                                "最近播放",
                                ActiveView::Recent,
                            ))
                            .child(
                                div()
                                    .pt(px(12.0))
                                    .pb(px(4.0))
                                    .px(px(10.0))
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgba(t.text_muted))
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
                                .px(px(12.0))
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .pt(px(12.0))
                                        .pb(px(4.0))
                                        .px(px(10.0))
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgba(t.text_muted))
                                        .child("播放列表"),
                                )
                                .children(self.playlists.iter().take(7).enumerate().map(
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
                                            .text_color(rgba(t.text_secondary))
                                            .hover(move |s| {
                                                s.bg(rgba(t.hover_wash))
                                                    .text_color(rgb(t.text_primary))
                                                    .pl(px(12.0))
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_collection(pl_type.clone(), pl_id.clone());
                                                cx.notify();
                                            }))
                                            .child(self.artwork_elem(t, &pl_art, 22.0, 5.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .text_ellipsis()
                                                    .child(pl_name),
                                            )
                                    },
                                )),
                        )
                    }),
            )
            // Bottom Floating Glass User Pill (compact single-line matching mainline `.user-pill`)
            .child(
                div().w(px(238.0)).px(px(12.0)).pb(px(12.0)).pt(px(8.0)).child(
                    div()
                        .id("sidebar-user-pill")
                        .relative()
                        .w_full()
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(px(14.0))
                        .overflow_hidden()
                        .bg(linear_gradient(
                            160.0,
                            linear_color_stop(rgba(t.capsule_top), 0.0),
                            linear_color_stop(rgba(t.capsule_bot), 1.0),
                        ))
                        .border_1()
                        .border_color(rgba(t.capsule_border))
                        .shadow(vec![BoxShadow {
                            color: rgba(t.shadow_color).into(),
                            offset: point(px(0.0), px(8.0)),
                            blur_radius: px(22.0),
                            spread_radius: px(0.0),
                        }])
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .cursor_pointer()
                        .hover(move |s| s.border_color(rgba(t.border_bright)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.navigate_to(ActiveView::Settings);
                            cx.notify();
                        }))
                        // Vertical-only optical glass rim (bright top arc + soft bottom bounce)
                        .child(attach_vertical_glass_rim(
                            div().absolute().inset_0(),
                            t.is_light,
                            18.0,
                            12.0,
                        ))
                        .child(
                            div()
                                .relative()
                                .w(px(30.0))
                                .h(px(30.0))
                                .rounded(px(999.0))
                                .overflow_hidden()
                                .bg(rgba(if t.is_light { 0x0f172a14 } else { 0xffffff1a }))
                                .border_1()
                                .border_color(rgba(t.border_bright))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .when_some(avatar_path, |el, p| {
                                    el.child(img(p).size_full().object_fit(ObjectFit::Cover))
                                })
                                .when(self.resolve_avatar_path(&auth.user_avatar).is_none(), |el| {
                                    el.text_size(px(13.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(t.text_primary))
                                        .child(user_initial)
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(t.text_primary))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(user_label),
                        ),
                ),
            )
    }

    /// Slim seamless top bar above the floating page frame (centered Now Playing title + window controls).
    fn render_topbar(&self, t: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        let qual = self.quality_badge();
        let np_title = self
            .snap
            .now_playing
            .as_ref()
            .map(|tr| tr.title.clone())
            .unwrap_or_default();
        let show_cinema_brand = self.cinema_anim > 0.4;

        div()
            .relative()
            .h(px(44.0))
            .w_full()
            .px(px(14.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .opacity(self.cinema_anim)
                    .when(show_cinema_brand, |el| {
                        el.child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(t.text_primary))
                                .child("Nyx"),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Drag)
                    .when(!np_title.is_empty(), |el| {
                        el.child(
                            div()
                                .px(px(14.0))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(t.text_primary))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(np_title),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .when_some(qual, |el, _q| {
                        el.child(
                            div()
                                .w(px(28.0))
                                .h(px(28.0))
                                .rounded(px(8.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon_svg("icons/waveform.svg", 15.0, t.accent)),
                        )
                    })
                    .child(
                        div()
                            .id("win-min")
                            .w(px(30.0))
                            .h(px(28.0))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgba(t.hover_wash)))
                            .on_click(|_, window, _| window.minimize_window())
                            .child(icon_svg_rgba("icons/win-min.svg", 13.0, t.text_secondary)),
                    )
                    .child(
                        div()
                            .id("win-max")
                            .w(px(30.0))
                            .h(px(28.0))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgba(t.hover_wash)))
                            .on_click(|_, window, _| window.zoom_window())
                            .child(icon_svg_rgba("icons/win-max.svg", 12.0, t.text_secondary)),
                    )
                    .child(
                        div()
                            .id("win-close")
                            .w(px(30.0))
                            .h(px(28.0))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(0xe81123)))
                            .on_click(cx.listener(|this, _, window, _| {
                                this.rpc.shutdown();
                                am_agent::disconnect();
                                window.remove_window();
                            }))
                            .child(icon_svg_rgba("icons/win-close.svg", 13.0, t.text_secondary)),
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
            .gap(px(18.0))
            .children(cards.iter().enumerate().map(|(i, c)| {
                let card_clone = c.clone();
                let card_key = format!("{section_id}:{i}");
                let card_key_click = card_key.clone();
                let id_play = c.id.clone();
                let ctype_play = c.col_type.clone();
                let is_station = c.col_type == "stations" || c.id.starts_with("ra.");
                let name = c.name.clone();
                let sub = if c.subtitle.trim().is_empty() && is_station {
                    "Apple Music 電台".to_string()
                } else {
                    c.subtitle.clone()
                };
                let art = c.artwork.clone();
                let grp_name: SharedString = format!("card-{section_id}-{i}").into();
                let grp_hover = grp_name.clone();

                div()
                    .id((section_id, i * 2))
                    .group(grp_name)
                    .w(px(176.0))
                    .p(px(10.0))
                    .rounded(px(15.0))
                    .bg(rgba(t.surface_card))
                    .border_1()
                    .border_color(rgba(t.border_subtle))
                    .when(t.is_light, |el| {
                        el.shadow(vec![BoxShadow {
                            color: rgba(0x0f172a0e).into(),
                            offset: point(px(0.0), px(4.0)),
                            blur_radius: px(14.0),
                            spread_radius: px(0.0),
                        }])
                    })
                    .flex()
                    .flex_col()
                    .gap(px(9.0))
                    .cursor_pointer()
                    .hover(move |s| {
                        s.bg(rgba(t.surface_card_hover))
                            .border_color(rgba(t.border_bright))
                            .shadow(vec![BoxShadow {
                                color: rgba(t.shadow_color).into(),
                                offset: point(px(0.0), px(14.0)),
                                blur_radius: px(28.0),
                                spread_radius: px(0.0),
                            }])
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_collection_from_card(card_clone.clone(), card_key_click.clone());
                        cx.notify();
                    }))
                    .child(
                        div()
                            .relative()
                            .w(px(154.0))
                            .h(px(154.0))
                            .rounded(px(10.0))
                            .shadow(vec![BoxShadow {
                                color: rgba(if t.is_light { 0x0f172a1c } else { 0x00000084 }).into(),
                                offset: point(px(0.0), px(10.0)),
                                blur_radius: px(20.0),
                                spread_radius: px(-5.0),
                            }])
                            .child(keyed_bounds_probe(&self.card_rects, card_key))
                            .child(self.artwork_elem(t, &art, 154.0, 10.0))
                            .when(is_station, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .left(px(8.0))
                                        .top(px(8.0))
                                        .px(px(7.0))
                                        .py(px(3.0))
                                        .rounded(px(999.0))
                                        .bg(rgba(0x10121ac4))
                                        .border_1()
                                        .border_color(rgba(0xffffff2a))
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(icon_svg("icons/radio.svg", 11.0, 0xffffff))
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(0xffffff))
                                                .child("電台"),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .id((section_id, i * 2 + 1))
                                    .occlude()
                                    .absolute()
                                    .right(px(9.0))
                                    .bottom(px(9.0))
                                    .w(px(38.0))
                                    .h(px(38.0))
                                    .rounded(px(999.0))
                                    .bg(rgb(t.accent_solid))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .opacity(0.0)
                                    .group_hover(grp_hover, move |s| {
                                        s.opacity(1.0).shadow(vec![BoxShadow {
                                            color: rgba(t.accent_glow).into(),
                                            offset: point(px(0.0), px(6.0)),
                                            blur_radius: px(16.0),
                                            spread_radius: px(0.0),
                                        }])
                                    })
                                    .hover(move |s| s.bg(rgb(t.accent)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.play_collection_now(
                                            ctype_play.clone(),
                                            id_play.clone(),
                                        );
                                        cx.notify();
                                    }))
                                    .child(icon_svg("icons/play.svg", 16.0, 0xffffff)),
                            ),
                    )
                    .child(
                        div()
                            .w(px(154.0))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .overflow_hidden()
                            .child(
                                div()
                                    .w(px(154.0))
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(t.text_primary))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(name),
                            )
                            .child(
                                div()
                                    .w(px(154.0))
                                    .text_xs()
                                    .text_color(rgba(t.text_secondary))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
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
                    .py(px(8.0))
                    .rounded(px(999.0))
                    .bg(rgba(t.surface_card))
                    .border_1()
                    .border_color(rgba(t.border_subtle))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .cursor_pointer()
                    .hover(move |s| {
                        s.bg(rgba(t.surface_card_hover))
                            .border_color(rgba(t.border_bright))
                    })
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
                                        .text_color(rgba(t.text_muted))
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
        // Share track queue via Arc so rendering N rows does 0 Vec<AgentTrack> clones per frame!
        let all_tracks = Arc::new(tracks.to_vec());

        // Viewport virtualization for long lists (54px row + 4px gap = 58px/row) -> locked 240Hz!
        const ROW_PITCH: f32 = 58.0;
        let total = tracks.len();
        let (start_idx, end_idx, top_spacer, bot_spacer) = if total > 24
            && matches!(list_id, "detail-tracks" | "lib-songs" | "recent-tracks")
        {
            let header_est: f32 = if list_id == "detail-tracks" { 290.0 } else { 90.0 };
            let scroll_y: f32 = (-f32::from(self.scroll_handle.offset().y)).max(0.0);
            let vp_h: f32 = f32::from(self.scroll_handle.bounds().size.height).max(760.0);
            let rel_top = (scroll_y - header_est).max(0.0);
            let s = ((rel_top / ROW_PITCH).floor() as usize).saturating_sub(6);
            let visible_count = (vp_h / ROW_PITCH).ceil() as usize + 14;
            let e = (s + visible_count).min(total);
            let s = s.min(e);
            let top_h = (s as f32) * ROW_PITCH;
            let bot_h = ((total - e) as f32) * ROW_PITCH;
            (s, e, top_h, bot_h)
        } else {
            (0, total, 0.0, 0.0)
        };

        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .when(top_spacer > 0.5, |el| el.child(div().h(px(top_spacer)).flex_shrink_0()))
            .children(tracks[start_idx..end_idx].iter().enumerate().map(|(rel_i, tr)| {
                let idx = start_idx + rel_i;
                let is_now = !active_id.is_empty() && tr.effective_id() == active_id;
                let queue_arc = all_tracks.clone();
                let queue_arc_right = all_tracks.clone();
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
                    .h(px(54.0))
                    .px(px(12.0))
                    .rounded(px(11.0))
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
                            s.bg(rgba(t.hover_wash)).pl(px(15.0))
                        }
                    })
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
                                        this.play_tracks((*queue_arc).clone(), idx, false);
                                        cx.notify();
                                    }))
                                    .child(self.artwork_elem(t, &art, 40.0, 7.0)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .flex_1()
                                    .min_w_0()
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
                                            .text_ellipsis()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.play_tracks(
                                                    (*queue_arc_right).clone(),
                                                    idx,
                                                    false,
                                                );
                                                cx.notify();
                                            }))
                                            .child(title),
                                    )
                                    .child(
                                        div().flex().child(
                                            div()
                                                .id((list_id, idx * 3 + 2))
                                                .cursor_pointer()
                                                .text_xs()
                                                .text_color(rgba(t.text_secondary))
                                                .whitespace_nowrap()
                                                .overflow_hidden()
                                                .text_ellipsis()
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
                            .text_color(rgba(t.text_muted))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(album),
                    )
                    .child(
                        div()
                            .w(px(48.0))
                            .font(tabular_font())
                            .text_xs()
                            .text_color(rgba(t.text_muted))
                            .flex()
                            .justify_end()
                            .child(dur),
                    )
            }))
            .when(bot_spacer > 0.5, |el| el.child(div().h(px(bot_spacer)).flex_shrink_0()))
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
            .py(px(8.0))
            .border_t_1()
            .border_color(rgba(t.border_subtle))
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
                            .text_color(rgba(t.text_secondary))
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
                        rgb(t.accent_solid)
                    } else {
                        rgba(t.slider_track)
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
                            .bg(rgb(0xffffff))
                            .shadow_sm(),
                    ),
            )
    }

    fn render_main_stage(&self, t: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        let view_t = nyx_spring(self.view_anim_start.elapsed().as_secs_f32() / 0.36);
        let stage_op = (1.0 - self.imm_anim * 1.35).clamp(0.0, 1.0) * view_t;
        let enter_offset_y = (1.0 - view_t) * 14.0 - self.imm_anim * 10.0;

        let top_pad = if !self.nav_history.is_empty() {
            68.0 + enter_offset_y.max(0.0)
        } else {
            28.0 + enter_offset_y.max(0.0)
        };

        let mut content = div()
            .flex()
            .flex_col()
            .gap(px(26.0))
            .px(px(32.0))
            .pt(px(top_pad))
            .pb(px(124.0))
            .opacity(stage_op);

        let suppress_top_loading =
            self.active_view == ActiveView::Detail && self.detail.is_some();
        if let Some(ref loading) = self.loading_text {
            if !suppress_top_loading {
                content = content.child(
                    div()
                        .px(px(14.0))
                        .py(px(10.0))
                        .rounded(px(11.0))
                        .bg(rgba(t.accent_soft))
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(t.accent))
                        .child(loading.clone()),
                );
            }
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
                                    .text_size(px(19.0))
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
                                    .text_size(px(19.0))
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
                                    .text_size(px(19.0))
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
                        .text_size(px(28.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(t.text_primary))
                        .child("新發現與排行"),
                );
                if !self.top_playlists.is_empty() {
                    content = content.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .text_size(px(18.0))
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
                                    .text_size(px(18.0))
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
                                    .text_size(px(18.0))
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
                    "搜尋結果".to_string()
                } else {
                    format!("搜尋「{}」", self.search_term_shown)
                };
                content = content.child(
                    div()
                        .text_size(px(28.0))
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
                            .text_color(rgba(t.text_muted))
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
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgba(t.text_secondary))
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
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgba(t.text_secondary))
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
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgba(t.text_secondary))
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
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgba(t.text_secondary))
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
                            .gap(px(14.0))
                            .child(
                                div()
                                    .text_size(px(28.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.text_primary))
                                    .child("最近播放"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgba(t.text_secondary))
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
                            .gap(px(14.0))
                            .child(
                                div()
                                    .text_size(px(28.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.text_primary))
                                    .child("歌曲"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgba(t.text_secondary))
                                    .child(format!("{} 首", self.lib_songs.len())),
                            ),
                    )
                    .child(self.render_track_rows(t, "lib-songs", &self.lib_songs, cx));
            }
            ActiveView::Albums => {
                content = content
                    .child(
                        div()
                            .text_size(px(28.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(t.text_primary))
                            .child("專輯"),
                    )
                    .child(self.render_card_grid(t, "lib-albums", &self.lib_albums, cx));
            }
            ActiveView::Detail => {
                if let Some(ref d) = self.detail {
                    let tracks_play = d.tracks.clone();
                    let tracks_shuf = d.tracks.clone();
                    let sub_name = d.subtitle.clone();
                    let sub_click = d.subtitle.clone();
                    let col_type_add = d.col_type.clone();
                    let col_id_add = d.id.clone();
                    let is_user_lib = d.col_type.starts_with("library-");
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

                    let hide_detail_hero = self
                        .artwork_flight
                        .as_ref()
                        .is_some_and(|f| f.target == FlightTarget::DetailHero);

                    content = content
                        .child(
                            div()
                                .flex()
                                .items_end()
                                .gap(px(28.0))
                                .child(
                                    div()
                                        .relative()
                                        .rounded(px(16.0))
                                        .opacity(if hide_detail_hero { 0.0 } else { 1.0 })
                                        .shadow(cover_elevation_shadows(t.is_light, 0.85, None))
                                        .child(bounds_probe(&self.rect_detail_hero))
                                        .child(self.artwork_elem(t, &d.artwork, 210.0, 16.0)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .flex_1()
                                        .child(
                                            div()
                                                .text_size(px(30.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(t.text_primary))
                                                .child(d.name.clone()),
                                        )
                                        .when(!sub_name.is_empty(), |el| {
                                            el.child(
                                                div().flex().child(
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
                                        .when(!d.description.is_empty(), |el| {
                                            let short_desc: String =
                                                d.description.chars().take(140).collect();
                                            el.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgba(t.text_secondary))
                                                    .child(short_desc),
                                            )
                                        })
                                        .child(
                                            div()
                                                .pt(px(8.0))
                                                .flex()
                                                .flex_wrap()
                                                .items_center()
                                                .gap(px(10.0))
                                                .child(
                                                    div()
                                                        .id("detail-play-all")
                                                        .px(px(22.0))
                                                        .py(px(9.0))
                                                        .rounded(px(999.0))
                                                        .bg(rgb(t.accent_solid))
                                                        .shadow(vec![BoxShadow {
                                                            color: rgba(t.accent_glow).into(),
                                                            offset: point(px(0.0), px(8.0)),
                                                            blur_radius: px(24.0),
                                                            spread_radius: px(0.0),
                                                        }])
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(8.0))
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
                                                        .child("立即播放"),
                                                )
                                                .child(
                                                    div()
                                                        .id("detail-shuffle")
                                                        .px(px(18.0))
                                                        .py(px(9.0))
                                                        .rounded(px(999.0))
                                                        .bg(rgba(t.surface_card_hover))
                                                        .border_1()
                                                        .border_color(rgba(t.border_bright))
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(7.0))
                                                        .text_sm()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(rgb(t.text_primary))
                                                        .cursor_pointer()
                                                        .hover(move |s| s.bg(rgba(t.hover_wash)))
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
                                                )
                                                .when(!is_user_lib, |el| {
                                                    el.child(
                                                        div()
                                                            .id("detail-add-lib")
                                                            .px(px(16.0))
                                                            .py(px(9.0))
                                                            .rounded(px(999.0))
                                                            .bg(rgba(t.surface_card))
                                                            .border_1()
                                                            .border_color(rgba(t.border_subtle))
                                                            .text_sm()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(rgb(t.text_primary))
                                                            .cursor_pointer()
                                                            .hover(move |s| {
                                                                s.bg(rgba(t.surface_card_hover))
                                                            })
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.add_to_library(
                                                                        col_type_add.clone(),
                                                                        col_id_add.clone(),
                                                                        "專輯／歌單",
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child("加入資料庫"),
                                                    )
                                                }),
                                        ),
                                ),
                        )
                        .child(if d.tracks.is_empty() && self.loading_text.is_some() {
                            div()
                                .py(px(24.0))
                                .text_sm()
                                .text_color(rgba(t.text_muted))
                                .child("載入曲目清單中…")
                                .into_any_element()
                        } else {
                            self.render_track_rows(t, "detail-tracks", &d.tracks, cx)
                                .into_any_element()
                        });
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
                            .gap(px(26.0))
                            .child(
                                div()
                                    .rounded(px(999.0))
                                    .shadow(vec![BoxShadow {
                                        color: rgba(t.shadow_color).into(),
                                        offset: point(px(0.0), px(16.0)),
                                        blur_radius: px(38.0),
                                        spread_radius: px(0.0),
                                    }])
                                    .child(self.artwork_elem(t, &a.artwork, 168.0, 999.0)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.0))
                                    .flex_1()
                                    .child(
                                        div()
                                            .text_size(px(30.0))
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
                                                .text_color(rgba(t.text_secondary))
                                                .child(bio_show),
                                        )
                                    })
                                    .when(!a.top_songs.is_empty(), |el| {
                                        el.child(
                                            div().pt(px(6.0)).flex().child(
                                                div()
                                                    .id("artist-play-top")
                                                    .px(px(20.0))
                                                    .py(px(9.0))
                                                    .rounded(px(999.0))
                                                    .bg(rgb(t.accent_solid))
                                                    .shadow(vec![BoxShadow {
                                                        color: rgba(t.accent_glow).into(),
                                                        offset: point(px(0.0), px(8.0)),
                                                        blur_radius: px(22.0),
                                                        spread_radius: px(0.0),
                                                    }])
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
                                        .text_size(px(18.0))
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
                                        .text_size(px(18.0))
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
                                        .text_size(px(18.0))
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
                let dn_focused = self.input_target == InputTarget::DisplayName;
                let dn_display = if self.display_name_input.is_empty() {
                    if dn_focused {
                        "輸入自訂暱稱後按 Enter…".to_string()
                    } else if !auth.user_name.is_empty() {
                        format!("目前自動偵測：{}", auth.user_name)
                    } else {
                        "自訂左下顯示暱稱…".to_string()
                    }
                } else {
                    self.display_name_input.clone()
                };
                let av_focused = self.input_target == InputTarget::AvatarUrl;
                let av_display = if self.avatar_url_input.is_empty() {
                    if av_focused {
                        "貼上本機圖片路徑或網址後按 Enter…".to_string()
                    } else {
                        "貼上本機頭像路徑或圖片網址（支援 Ctrl+V）…".to_string()
                    }
                } else {
                    self.avatar_url_input.clone()
                };

                content = content
                    .child(
                        div()
                            .text_size(px(28.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(t.text_primary))
                            .child("外觀與設定"),
                    )
                    // Card 0: Personal Profile (Nickname & Avatar for bottom-left User Pill)
                    .child(
                        div()
                            .max_w(px(780.0))
                            .p(px(22.0))
                            .rounded(px(16.0))
                            .bg(rgba(t.surface_card))
                            .border_1()
                            .border_color(rgba(t.border_subtle))
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.accent))
                                    .child("個人顯示名稱與頭像"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .id("profile-name-input")
                                            .flex_1()
                                            .min_w_0()
                                            .h(px(36.0))
                                            .px(px(12.0))
                                            .rounded(px(10.0))
                                            .bg(rgba(t.surface_input))
                                            .border_1()
                                            .border_color(if dn_focused {
                                                rgb(t.accent)
                                            } else {
                                                rgba(t.border_subtle)
                                            })
                                            .flex()
                                            .items_center()
                                            .cursor_text()
                                            .text_xs()
                                            .text_color(if self.display_name_input.is_empty() {
                                                rgba(t.text_muted)
                                            } else {
                                                rgb(t.text_primary)
                                            })
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.input_target = InputTarget::DisplayName;
                                                this.focus_handle.focus(window);
                                                cx.notify();
                                            }))
                                            .child(dn_display),
                                    )
                                    .child(
                                        div()
                                            .id("profile-avatar-input")
                                            .flex_1()
                                            .min_w_0()
                                            .h(px(36.0))
                                            .px(px(12.0))
                                            .rounded(px(10.0))
                                            .bg(rgba(t.surface_input))
                                            .border_1()
                                            .border_color(if av_focused {
                                                rgb(t.accent)
                                            } else {
                                                rgba(t.border_subtle)
                                            })
                                            .flex()
                                            .items_center()
                                            .cursor_text()
                                            .text_xs()
                                            .text_color(if self.avatar_url_input.is_empty() {
                                                rgba(t.text_muted)
                                            } else {
                                                rgb(t.text_primary)
                                            })
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.input_target = InputTarget::AvatarUrl;
                                                this.focus_handle.focus(window);
                                                cx.notify();
                                            }))
                                            .child(av_display),
                                    )
                                    .child(
                                        div()
                                            .id("btn-save-profile")
                                            .px(px(14.0))
                                            .h(px(36.0))
                                            .rounded(px(10.0))
                                            .bg(rgb(t.accent_solid))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xffffff))
                                            .hover(move |s| s.bg(rgb(t.accent)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.save_profile_settings();
                                                cx.notify();
                                            }))
                                            .child("套用"),
                                    ),
                            ),
                    )
                    // Card 1: Appearance, Motion & Lyrics
                    .child(
                        div()
                            .max_w(px(780.0))
                            .p(px(22.0))
                            .rounded(px(16.0))
                            .bg(rgba(t.surface_card))
                            .border_1()
                            .border_color(rgba(t.border_subtle))
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .pb(px(6.0))
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.accent))
                                    .child("外觀與動效"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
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
                                                    .child("介面色彩主題"),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgba(t.text_secondary))
                                                    .child("即時切換深色曜石磨砂或純白極簡毛玻璃"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .id("theme-dark")
                                                    .px(px(12.0))
                                                    .py(px(6.0))
                                                    .rounded(px(11.0))
                                                    .border_1()
                                                    .border_color(if !self.settings.light_theme {
                                                        rgb(t.accent)
                                                    } else {
                                                        rgba(t.border_subtle)
                                                    })
                                                    .bg(if !self.settings.light_theme {
                                                        rgba(t.accent_soft)
                                                    } else {
                                                        rgba(t.surface_input)
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(7.0))
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(t.text_primary))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.settings.light_theme = false;
                                                        this.save_settings_now();
                                                        cx.notify();
                                                    }))
                                                    .child(
                                                        img("icons/logo-dark.png")
                                                            .w(px(20.0))
                                                            .h(px(20.0))
                                                            .rounded(px(5.0))
                                                            .object_fit(ObjectFit::Cover),
                                                    )
                                                    .child("深色"),
                                            )
                                            .child(
                                                div()
                                                    .id("theme-light")
                                                    .px(px(12.0))
                                                    .py(px(6.0))
                                                    .rounded(px(11.0))
                                                    .border_1()
                                                    .border_color(if self.settings.light_theme {
                                                        rgb(t.accent)
                                                    } else {
                                                        rgba(t.border_subtle)
                                                    })
                                                    .bg(if self.settings.light_theme {
                                                        rgba(t.accent_soft)
                                                    } else {
                                                        rgba(t.surface_input)
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(7.0))
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(t.text_primary))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.settings.light_theme = true;
                                                        this.save_settings_now();
                                                        cx.notify();
                                                    }))
                                                    .child(
                                                        img("icons/logo-light.png")
                                                            .w(px(20.0))
                                                            .h(px(20.0))
                                                            .rounded(px(5.0))
                                                            .object_fit(ObjectFit::Cover),
                                                    )
                                                    .child("淺色"),
                                            ),
                                    ),
                            )
                            .child(self.render_setting_toggle(
                                t,
                                "toggle-dyn-accent",
                                "依專輯封面動態取色",
                                "優先採用 Apple Music 精選主色並自動強化寶石飽和度",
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
                                "高斯模糊封面流光背景",
                                "深色高飽和流光／淺色柔白粉彩雙模式高斯模糊背景",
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
                                "toggle-fluid",
                                "動態流光漂浮動畫",
                                "播放時讓背景光暈與模糊封面緩慢流動（暫停時零耗能）",
                                self.settings.fluid_motion,
                                |this, cx| {
                                    this.settings.fluid_motion = !this.settings.fluid_motion;
                                    this.save_settings_now();
                                    cx.notify();
                                },
                                cx,
                            ))
                            .child(self.render_setting_toggle(
                                t,
                                "toggle-karaoke",
                                "流動逐字歌詞動效",
                                "啟用 60fps 逐字羽化掃光、微幅浮動與彈簧平滑捲動",
                                self.settings.karaoke_words,
                                |this, cx| {
                                    this.settings.karaoke_words = !this.settings.karaoke_words;
                                    this.save_settings_now();
                                    cx.notify();
                                },
                                cx,
                            ))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .py(px(8.0))
                                    .border_t_1()
                                    .border_color(rgba(t.border_subtle))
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
                                                    .text_color(rgba(t.text_secondary))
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
                                                    .bg(rgba(t.surface_input))
                                                    .border_1()
                                                    .border_color(rgba(t.border_subtle))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .text_sm()
                                                    .text_color(rgb(t.text_primary))
                                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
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
                                                    .w(px(46.0))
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
                                                    .bg(rgba(t.surface_input))
                                                    .border_1()
                                                    .border_color(rgba(t.border_subtle))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .text_sm()
                                                    .text_color(rgb(t.text_primary))
                                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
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
                            .max_w(px(780.0))
                            .p(px(22.0))
                            .rounded(px(16.0))
                            .bg(rgba(t.surface_card))
                            .border_1()
                            .border_color(rgba(t.border_subtle))
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t.accent))
                                    .child("原生無損引擎與帳號授權"),
                            )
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
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(t.text_primary))
                                                    .child("原生無損播放服務 (AMPLibraryAgent)"),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgba(t.text_secondary))
                                                    .child(status_line),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("btn-test-amp")
                                            .px(px(14.0))
                                            .py(px(7.0))
                                            .rounded(px(9.0))
                                            .bg(rgb(t.accent_solid))
                                            .text_xs()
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
                                                            .text_sm()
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
                                                            .text_color(rgba(t.text_secondary))
                                                            .child("與主版 Nyx 共用本機授權檔；零內嵌 WebView2"),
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
                                                            .bg(rgba(t.surface_input))
                                                            .border_1()
                                                            .border_color(rgba(t.border_bright))
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(rgb(t.text_primary))
                                                            .cursor_pointer()
                                                            .hover(move |s| {
                                                                s.bg(rgba(t.hover_wash))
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
                                                                s.bg(rgb(t.accent_solid))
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
                                                    .bg(rgba(t.surface_input))
                                                    .border_1()
                                                    .border_color(if tok_focused {
                                                        rgb(t.accent)
                                                    } else {
                                                        rgba(t.border_subtle)
                                                    })
                                                    .text_xs()
                                                    .text_color(if self.token_input.is_empty() {
                                                        rgba(t.text_muted)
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
                                                    .bg(rgba(t.surface_input))
                                                    .border_1()
                                                    .border_color(rgba(t.border_bright))
                                                    .text_xs()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(t.text_primary))
                                                    .cursor_pointer()
                                                    .hover(move |s| {
                                                        s.bg(rgb(t.accent_solid))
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
                                    .child("100% 原生 Rust + GPUI（DirectX GPU 渲染）— 零 WebView2 進程、超低記憶體佔用。"),
                            ),
                    );
            }
        }

        div()
            .id("main-stage-scroll")
            .track_scroll(&self.scroll_handle)
            .size_full()
            .overflow_y_scroll()
            .child(content)
    }

    /// 240Hz-optimized AM-Light flowing karaoke sweep:
    /// - Coalesces consecutive fully-sung & pending words into single TextElements (10x fewer nodes!)
    /// - Only expands the 1-2 actively sweeping words into per-character feathered glow + float spans
    /// - CJK stroke-density attenuation (0.46x Hanzi / 0.58x Kana / 1.0x Latin) keeps kanji crisp
    fn render_flowing_karaoke_words(
        &self,
        t: ThemeColors,
        words: &[TimedWord],
        pos_ms: i64,
        font_px: f32,
        is_bg: bool,
    ) -> Div {
        let base_alpha_pending: f32 = if t.is_light { 96.0 } else { 88.0 };
        let base_alpha_sung: f32 = if is_bg { 196.0 } else { 255.0 };
        let weight = if is_bg {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::BOLD
        };
        let sung_color = rgba(with_alpha(t.text_primary, base_alpha_sung as u8));
        let pending_color = rgba(with_alpha(t.text_primary, base_alpha_pending as u8));

        let mut children: Vec<Div> = Vec::with_capacity(8);
        let mut sung_buf = String::new();
        let mut pending_buf = String::new();

        let flush_run = |buf: &mut String, color: Rgba, out: &mut Vec<Div>| {
            if !buf.is_empty() {
                let s = std::mem::take(buf);
                out.push(
                    div()
                        .text_size(px(font_px))
                        .font_weight(weight)
                        .text_color(color)
                        .child(s),
                );
            }
        };

        for w in words {
            let st = w.start.unwrap_or(0);
            let en = w.end.unwrap_or(st + 320).max(st + 60);
            let raw_prog = (pos_ms - st) as f32 / (en - st) as f32;

            if raw_prog > 1.35 {
                flush_run(&mut pending_buf, pending_color, &mut children);
                sung_buf.push_str(&w.text);
                continue;
            }
            if raw_prog < -0.15 {
                flush_run(&mut sung_buf, sung_color, &mut children);
                pending_buf.push_str(&w.text);
                continue;
            }

            // Active sweeping word — flush static runs and expand per-character frontier wave
            flush_run(&mut sung_buf, sung_color, &mut children);
            flush_run(&mut pending_buf, pending_color, &mut children);

            let chars: Vec<char> = w.text.chars().collect();
            let n = chars.len().max(1);
            children.push(
                div()
                    .flex()
                    .items_baseline()
                    .children(chars.into_iter().enumerate().map(|(ci, ch)| {
                        let c_center = (ci as f32 + 0.5) / (n as f32);
                        let c_illum = ((raw_prog - c_center) / 0.44 + 0.5).clamp(0.0, 1.0);
                        let alpha = lerp_f32(base_alpha_pending, base_alpha_sung, c_illum)
                            .round()
                            .clamp(68.0, 255.0) as u8;

                        let wave_dist = (raw_prog - c_center).abs();
                        let crest = if !is_bg
                            && raw_prog >= -0.08
                            && raw_prog <= 1.25
                            && wave_dist < 0.48
                        {
                            ((1.0 - wave_dist / 0.48) * std::f32::consts::FRAC_PI_2).sin()
                        } else {
                            0.0
                        };
                        let lift_pb = crest * 2.8;
                        let glow_strength = if !t.is_light && crest > 0.14 {
                            crest * cjk_stroke_attenuation(ch)
                        } else {
                            0.0
                        };
                        let ch_str = ch.to_string();

                        div()
                            .relative()
                            // Visual-only vertical crest lift (NEVER alters row layout height!)
                            .top(px(-lift_pb))
                            .text_size(px(font_px))
                            .font_weight(weight)
                            .text_color(rgba(with_alpha(t.text_primary, alpha)))
                            // Local frontier peak glow (CJK stroke-density attenuated, dark mode only)
                            .when(glow_strength > 0.10, |el| {
                                let halo_a = (glow_strength * 56.0).round().clamp(0.0, 68.0) as u8;
                                let halo_c = rgba(with_alpha(0xffffff, halo_a));
                                el.child(
                                    div()
                                        .absolute()
                                        .top(px(-0.8))
                                        .left_0()
                                        .text_color(halo_c)
                                        .child(ch_str.clone()),
                                )
                            })
                            .child(ch_str)
                    })),
            );
        }
        flush_run(&mut sung_buf, sung_color, &mut children);
        flush_run(&mut pending_buf, pending_color, &mut children);

        div()
            .font_family("Segoe UI Variable Text")
            .flex()
            .flex_wrap()
            .items_baseline()
            .line_height(relative(1.30))
            .children(children)
    }

    /// Flowing line-level feathered sweep helper (kept for optional line-synced karaoke).
    #[allow(dead_code)]
    fn render_flowing_line_sweep(
        &self,
        t: ThemeColors,
        text: &str,
        line_start_ms: i64,
        line_end_ms: i64,
        pos_ms: i64,
        font_px: f32,
        focus: f32,
    ) -> Div {
        let dur = (line_end_ms - line_start_ms).max(800) as f32;
        let prog = ((pos_ms - line_start_ms) as f32 / dur).clamp(0.0, 1.15);
        let chars: Vec<char> = text.chars().collect();
        let n = chars.len().max(1);

        let min_a: f32 = lerp_f32(138.0, if t.is_light { 160.0 } else { 150.0 }, focus);
        let max_a: f32 = 255.0;

        div()
            .font_family("Segoe UI Variable Display")
            .flex()
            .flex_wrap()
            .items_baseline()
            .line_height(relative(1.26))
            .children(chars.into_iter().enumerate().map(|(ci, ch)| {
                let c_center = (ci as f32 + 0.5) / (n as f32);
                let c_illum = ((prog - c_center) / 0.24 + 0.5).clamp(0.0, 1.0);
                let alpha = lerp_f32(min_a, max_a, c_illum).round().clamp(110.0, 255.0) as u8;
                let wave_dist = (prog - c_center).abs();
                let lift_pb = if wave_dist < 0.16 && prog > 0.0 && prog < 1.05 {
                    ((1.0 - wave_dist / 0.16) * std::f32::consts::FRAC_PI_2).sin() * 1.8
                } else {
                    0.0
                };
                div()
                    .pb(px(lift_pb))
                    .text_size(px(font_px))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_color(rgba(with_alpha(t.text_primary, alpha)))
                    .child(ch.to_string())
            }))
    }

    /// 240Hz-tuned 5-tap continuous Gaussian bokeh for inactive lyrics:
    /// layout anchor doubles as the soft Gaussian core + 4 tight overlapping diagonal taps (0.62*b),
    /// halving DirectWrite & Taffy node count from 10 -> 5 per line with zero double-vision ghosting.
    fn render_bokeh_line_text(
        &self,
        t: ThemeColors,
        text: String,
        font_px: f32,
        blur_px: f32,
    ) -> Div {
        if blur_px <= 0.10 {
            return div()
                .font_family("Segoe UI Variable Text")
                .text_size(px(font_px))
                .line_height(relative(1.30))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(t.text_primary))
                .child(text);
        }

        let b = blur_px.clamp(0.25, 1.50);
        let d = b * 0.62;
        let norm = ((b - 0.25) / 1.25).clamp(0.0, 1.0);
        let core_a = lerp_f32(138.0, 92.0, norm).round() as u8;
        let diag_a = lerp_f32(34.0, 52.0, norm).round() as u8;
        let core_c = rgba(with_alpha(t.text_primary, core_a));
        let diag_c = rgba(with_alpha(t.text_primary, diag_a));

        div()
            .relative()
            .font_family("Segoe UI Variable Text")
            .text_size(px(font_px))
            .line_height(relative(1.30))
            .font_weight(FontWeight::BOLD)
            // Layout anchor IS the soft Gaussian core (saves 1 full text element per line!)
            .child(div().text_color(core_c).child(text.clone()))
            // 4 tight overlapping diagonal Gaussian taps
            .child(
                div()
                    .absolute()
                    .top(px(-d))
                    .left(px(-d))
                    .right(px(d))
                    .text_color(diag_c)
                    .child(text.clone()),
            )
            .child(
                div()
                    .absolute()
                    .top(px(-d))
                    .left(px(d))
                    .right(px(-d))
                    .text_color(diag_c)
                    .child(text.clone()),
            )
            .child(
                div()
                    .absolute()
                    .top(px(d))
                    .left(px(-d))
                    .right(px(d))
                    .text_color(diag_c)
                    .child(text.clone()),
            )
            .child(
                div()
                    .absolute()
                    .top(px(d))
                    .left(px(d))
                    .right(px(-d))
                    .text_color(diag_c)
                    .child(text),
            )
    }

    /// Shared Flowing Lyrics & Queue Panel used by both Immersive View (Image 5) and
    /// Full-Screen Cinema Mode (Image 6), featuring 8-tap Gaussian bokeh blur, crisp line/word
    /// highlighting, viewport edge dissolve, and a subtle right-edge scroll indicator thumb.
    fn render_lyrics_or_queue_panel(
        &self,
        t: ThemeColors,
        id_prefix: &'static str,
        cinema: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let pos_ms = (self.smooth_position_sec() * 1000.0) as i64;
        let active_lyric_idx = self.current_active_lyric_idx();
        // Single stable lyric font size eliminates mid-transition line-wrap/height shudder!
        // Active vs inactive hierarchy is expressed via crisp unblurred white vs Gaussian depth-of-field.
        let lyrics_font = (self.settings.lyrics_size * if cinema { 1.16 } else { 1.08 })
            .round()
            .clamp(24.0, 42.0);

        let scroll_content = match self.immersive_tab {
            ImmersiveTab::Lyrics => {
                if self.lyrics_loading {
                    div()
                        .id((id_prefix, 1usize))
                        .track_scroll(&self.lyrics_scroll_handle)
                        .size_full()
                        .overflow_y_scroll()
                        .pt(px(54.0))
                        .text_base()
                        .text_color(rgba(t.text_muted))
                        .child("正在載入同步歌詞…")
                } else if self.lyrics_lines.is_empty() {
                    div()
                        .id((id_prefix, 2usize))
                        .track_scroll(&self.lyrics_scroll_handle)
                        .size_full()
                        .overflow_y_scroll()
                        .pt(px(54.0))
                        .text_base()
                        .text_color(rgba(t.text_muted))
                        .child("此歌曲目前沒有提供歌詞")
                } else {
                    div()
                        .id((id_prefix, 3usize))
                        .track_scroll(&self.lyrics_scroll_handle)
                        .size_full()
                        .overflow_y_scroll()
                        .on_scroll_wheel(cx.listener(|this, _, _, _| {
                            this.manual_lyrics_scroll_until =
                                Some(Instant::now() + Duration::from_secs(3));
                        }))
                        .pr(px(24.0))
                        .pt(px(if cinema { 64.0 } else { 52.0 }))
                        .pb(px(if cinema { 220.0 } else { 190.0 }))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .children(self.lyrics_lines.iter().enumerate().map(|(i, line)| {
                            let focus = self
                                .lyric_focus_springs
                                .get(i)
                                .map(|s| s.pos.clamp(0.0, 1.0))
                                .unwrap_or(0.0);
                            let is_active = active_lyric_idx == Some(i);
                            let is_hovered = self.hovered_lyric_idx == Some(i);
                            let dist = active_lyric_idx.map(|a| a.abs_diff(i)).unwrap_or(99);
                            let seek_sec = line.start.map(|ms| (ms as f64) / 1000.0);
                            let line_text = line.text.clone();
                            let bg_text = line.bg_text.clone();
                            let alt = line.is_alt_voice;

                            let line_font = lyrics_font;

                            // Calibrated mainline depth-of-field progression (matches Images 5 & 6)
                            let base_op: f32 = match dist {
                                0 => 1.0,
                                1 => if t.is_light { 0.50 } else { 0.46 },
                                2 => if t.is_light { 0.36 } else { 0.30 },
                                3 => if t.is_light { 0.27 } else { 0.22 },
                                _ => if t.is_light { 0.20 } else { 0.17 },
                            };
                            let line_blur = self
                                .lyric_blur_springs
                                .get(i)
                                .map(|s| s.pos.max(0.0))
                                .unwrap_or(if is_active || is_hovered { 0.0 } else { 1.1 });

                            // Per-line smooth viewport edge dissolve + off-screen zero-text culling for locked 240Hz
                            let vp = self.lyrics_scroll_handle.bounds();
                            let (edge_fade, offscreen_cached_h) = if vp.size.height > px(60.0) {
                                if let Some(ib) = self.lyrics_scroll_handle.bounds_for_item(i) {
                                    let off_y: f32 = self.lyrics_scroll_handle.offset().y.into();
                                    let y_top: f32 = f32::from(ib.top()) + off_y;
                                    let y_bot: f32 = f32::from(ib.bottom()) + off_y;
                                    let vp_top: f32 = vp.top().into();
                                    let vp_bot: f32 = vp.bottom().into();
                                    let ih: f32 = ib.size.height.into();
                                    if !is_active
                                        && ih > 12.0
                                        && (y_bot < vp_top - 140.0 || y_top > vp_bot + 140.0)
                                    {
                                        (0.0, Some(ih))
                                    } else {
                                        let top_f = ((y_top - vp_top - 4.0) / 60.0).clamp(0.0, 1.0);
                                        let bot_f = ((vp_bot - y_bot - 6.0) / 84.0).clamp(0.0, 1.0);
                                        (top_f * bot_f, None)
                                    }
                                } else {
                                    (1.0, None)
                                }
                            } else {
                                (1.0, None)
                            };
                            if let Some(h) = offscreen_cached_h {
                                return div()
                                    .id((id_prefix, 1000usize + i))
                                    .w_full()
                                    .h(px(h))
                                    .flex_shrink_0();
                            }
                            let hover_boost = if is_hovered { 0.88 } else { 0.0 };
                            let line_opacity =
                                lerp_f32(base_op, 1.0, focus).max(hover_boost) * edge_fade;

                            // Mainline behavior: word-synced songs sweep syllable-by-syllable;
                            // line-synced songs render the active line as crisp pure-white bold!
                            let main_el = if edge_fade <= 0.005 {
                                self.render_bokeh_line_text(t, line_text, line_font, 0.0)
                            } else if (is_active || focus > 0.25)
                                && self.settings.karaoke_words
                                && line.words.as_ref().is_some_and(|w| !w.is_empty())
                            {
                                self.render_flowing_karaoke_words(
                                    t,
                                    line.words.as_deref().unwrap_or(&[]),
                                    pos_ms,
                                    line_font,
                                    false,
                                )
                            } else if is_active || is_hovered || dist > 6 {
                                self.render_bokeh_line_text(t, line_text, line_font, 0.0)
                            } else {
                                self.render_bokeh_line_text(t, line_text, line_font, line_blur)
                            };

                            let bg_el = if !bg_text.is_empty() {
                                if (is_active || focus > 0.25)
                                    && self.settings.karaoke_words
                                    && line.bg_words.as_ref().is_some_and(|w| !w.is_empty())
                                {
                                    Some(self.render_flowing_karaoke_words(
                                        t,
                                        line.bg_words.as_deref().unwrap_or(&[]),
                                        pos_ms,
                                        (line_font * 0.62).max(14.0),
                                        true,
                                    ))
                                } else {
                                    Some(
                                        div()
                                            .text_size(px((line_font * 0.62).max(14.0)))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgba(t.text_secondary))
                                            .child(bg_text),
                                    )
                                }
                            } else {
                                None
                            };

                            div()
                                .id((id_prefix, 1000usize + i))
                                .w_full()
                                .px(px(14.0))
                                .py(px(6.0))
                                .rounded(px(12.0))
                                .opacity(line_opacity)
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .when(alt, |el| el.items_end())
                                .cursor_pointer()
                                .on_hover(cx.listener(move |this, hovering: &bool, _, cx| {
                                    if *hovering {
                                        this.hovered_lyric_idx = Some(i);
                                    } else if this.hovered_lyric_idx == Some(i) {
                                        this.hovered_lyric_idx = None;
                                    }
                                    cx.notify();
                                }))
                                .hover(move |s| s.opacity(1.0).bg(rgba(t.hover_wash)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(sec) = seek_sec {
                                        this.manual_lyrics_scroll_until = None;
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
                .id((id_prefix, 4usize))
                .track_scroll(&self.lyrics_scroll_handle)
                .size_full()
                .overflow_y_scroll()
                .pr(px(16.0))
                .py(px(16.0))
                .flex()
                .flex_col()
                .gap(px(5.0))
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
                        .id((id_prefix, 5000usize + idx))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(11.0))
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
                                .flex_1()
                                .min_w_0()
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
                                        .text_ellipsis()
                                        .child(q_title),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgba(t.text_secondary))
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(q_artist),
                                ),
                        )
                })),
        };

        // Subtle floating vertical scrollbar thumb on the right edge (matches Images 5 & 6)
        let vp_h: f32 = self.lyrics_scroll_handle.bounds().size.height.into();
        let max_off: f32 = self.lyrics_scroll_handle.max_offset().height.into();
        let cur_off: f32 = (-f32::from(self.lyrics_scroll_handle.offset().y)).max(0.0);
        let thumb_metrics = if vp_h > 80.0 && max_off > 40.0 {
            let track_h = (vp_h - 48.0).max(40.0);
            let thumb_h = (track_h * (vp_h / (vp_h + max_off))).clamp(42.0, 120.0);
            let frac = (cur_off / max_off).clamp(0.0, 1.0);
            let thumb_y = 24.0 + frac * (track_h - thumb_h);
            Some((thumb_y, thumb_h))
        } else {
            None
        };

        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(scroll_content)
            .when_some(thumb_metrics, |el, (ty, th)| {
                el.child(
                    div()
                        .absolute()
                        .right(px(2.0))
                        .top(px(ty))
                        .w(px(4.0))
                        .h(px(th))
                        .rounded(px(999.0))
                        .bg(rgba(if t.is_light { 0x0f172a2a } else { 0xffffff32 })),
                )
            })
    }

    /// Immersive Lyrics & Queue Overlay matching Image 5 (inside `.page-frame` above playbar).
    fn render_immersive_overlay(&self, t: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        let imm_t = self.imm_anim;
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
        let song_cid_add = song_cid.clone();
        let album = np.map(|tr| tr.album.clone()).unwrap_or_default();
        let art = np.map(|tr| tr.artwork.as_str()).unwrap_or("");

        let cover_sz = 328.0;
        let sheet_slide_y = (1.0 - imm_t) * 16.0;
        let hide_imm_cover = self.artwork_flight.as_ref().is_some_and(|f| {
            matches!(
                f.target,
                FlightTarget::ImmersiveCover | FlightTarget::DockCover | FlightTarget::CinemaCover
            )
        });
        let pill_w: f32 = 84.0;
        let pill_left = 4.0 + self.imm_tab_pill_anim * (pill_w + 4.0);

        div()
            .id("immersive-overlay")
            .occlude()
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                this.handle_slider_move(ev, cx);
            }))
            .absolute()
            .inset_0()
            .rounded(px(20.0))
            .opacity(imm_t)
            .bg(linear_gradient(
                155.0,
                linear_color_stop(rgba(t.imm_top), 0.0),
                linear_color_stop(rgba(t.imm_bot), 1.0),
            ))
            .flex()
            .flex_col()
            .px(px(36.0))
            .pt(px(20.0 + sheet_slide_y))
            .pb(px(102.0))
            .gap(px(18.0))
            // Immersive Topbar: Elastic Sliding Segmented Pill left + Cinema & Collapse right
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .relative()
                            .flex()
                            .gap(px(4.0))
                            .p(px(4.0))
                            .rounded(px(999.0))
                            .bg(rgba(t.tab_track_bg))
                            // Fluid Elastic Sliding Active Pill (Continuity Category 07)
                            .child(
                                div()
                                    .absolute()
                                    .top(px(4.0))
                                    .bottom(px(4.0))
                                    .left(px(pill_left))
                                    .w(px(pill_w))
                                    .rounded(px(999.0))
                                    .bg(rgba(t.tab_active_bg))
                                    .when(t.is_light, |el| {
                                        el.shadow(vec![BoxShadow {
                                            color: rgba(0x0f172a18).into(),
                                            offset: point(px(0.0), px(2.0)),
                                            blur_radius: px(8.0),
                                            spread_radius: px(0.0),
                                        }])
                                    }),
                            )
                            .child(
                                div()
                                    .id("imm-tab-lyrics")
                                    .relative()
                                    .w(px(pill_w))
                                    .py(px(6.0))
                                    .rounded(px(999.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if self.immersive_tab == ImmersiveTab::Lyrics {
                                        rgb(t.text_primary)
                                    } else {
                                        rgba(t.text_secondary)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_immersive_tab(ImmersiveTab::Lyrics);
                                        cx.notify();
                                    }))
                                    .child("即時歌詞"),
                            )
                            .child(
                                div()
                                    .id("imm-tab-queue")
                                    .relative()
                                    .w(px(pill_w))
                                    .py(px(6.0))
                                    .rounded(px(999.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if self.immersive_tab == ImmersiveTab::Queue {
                                        rgb(t.text_primary)
                                    } else {
                                        rgba(t.text_secondary)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_immersive_tab(ImmersiveTab::Queue);
                                        cx.notify();
                                    }))
                                    .child("待播清單"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("imm-cinema-btn")
                                    .w(px(34.0))
                                    .h(px(34.0))
                                    .rounded(px(999.0))
                                    .bg(rgba(t.tab_track_bg))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_cinema(true);
                                        cx.notify();
                                    }))
                                    .child(icon_svg("icons/expand.svg", 15.0, t.text_primary)),
                            )
                            .child(
                                div()
                                    .id("imm-close")
                                    .w(px(34.0))
                                    .h(px(34.0))
                                    .rounded(px(999.0))
                                    .bg(rgba(t.tab_track_bg))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_immersive(false);
                                        cx.notify();
                                    }))
                                    .child(icon_svg("icons/down.svg", 16.0, t.text_primary)),
                            ),
                    ),
            )
            // Body: Cover + Metadata Left | Flowing Lyrics / Queue Right
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(px(48.0))
                    .overflow_hidden()
                    .child(
                        div()
                            .w(px(cover_sz + 6.0))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .relative()
                                    .rounded(px(18.0))
                                    .opacity(if hide_imm_cover { 0.0 } else { 1.0 })
                                    .shadow(cover_elevation_shadows(
                                        t.is_light,
                                        1.05,
                                        Some(t.accent_solid),
                                    ))
                                    .child(bounds_probe(&self.rect_imm_cover))
                                    .child(self.artwork_elem(t, art, cover_sz, 18.0)),
                            )
                            .child(
                                div()
                                    .pt(px(14.0))
                                    .text_size(px(23.0))
                                    .font_weight(FontWeight::BOLD)
                                    .line_height(relative(1.26))
                                    .text_color(rgb(t.text_primary))
                                    .child(title),
                            )
                            .when(!artist.is_empty(), |el| {
                                el.child(
                                    div().flex().child(
                                        div()
                                            .id("imm-artist-link")
                                            .cursor_pointer()
                                            .text_size(px(15.5))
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
                                    .text_size(px(13.0))
                                    .text_color(rgba(t.text_secondary))
                                    .child(album),
                            )
                            .when(np.is_some(), |el| {
                                el.child(
                                    div()
                                        .w_full()
                                        .pt(px(12.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .id("imm-add-lib")
                                                .px(px(14.0))
                                                .py(px(7.0))
                                                .rounded(px(999.0))
                                                .bg(rgba(t.tab_track_bg))
                                                .border_1()
                                                .border_color(rgba(t.border_subtle))
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(t.text_primary))
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(rgba(t.hover_wash)))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.add_to_library(
                                                        "songs".to_string(),
                                                        song_cid_add.clone(),
                                                        "歌曲",
                                                    );
                                                    cx.notify();
                                                }))
                                                .child(icon_svg(
                                                    "icons/plus.svg",
                                                    13.0,
                                                    t.text_primary,
                                                ))
                                                .child("加入資料庫"),
                                        )
                                        .child(
                                            div()
                                                .id("imm-more-btn")
                                                .w(px(32.0))
                                                .h(px(32.0))
                                                .rounded(px(999.0))
                                                .bg(rgba(t.tab_track_bg))
                                                .border_1()
                                                .border_color(rgba(t.border_subtle))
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
                                                    "icons/more.svg",
                                                    15.0,
                                                    t.text_primary,
                                                )),
                                        ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .h_full()
                            .overflow_hidden()
                            .child(bounds_probe(&self.rect_imm_right))
                            .child(self.render_lyrics_or_queue_panel(t, "imm", false, cx)),
                    ),
            )
    }

    /// Edge-to-Edge Full-Screen Cinema Player Overlay matching Image 6!
    /// Warm full-bleed ambient cover backdrop, centered top pill handle, large cover + integrated
    /// transport/scrubber/volume/audio-device controls on the left, full-height lyrics on the right.
    fn render_cinema_overlay(&self, t: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        let cin_t = self.cinema_anim;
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
        let song_cid_add = song_cid.clone();
        let album = np.map(|tr| tr.album.clone()).unwrap_or_default();
        let art = np.map(|tr| tr.artwork.as_str()).unwrap_or("");

        let pos = self.smooth_position_sec();
        let dur = self.snap.duration_sec;
        let pct = if dur > 0.0 {
            (pos / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let deck_w: f32 = 396.0;
        let fill_w = (pct * deck_w).clamp(0.0, deck_w);
        let thumb_x = (fill_w - 6.0).clamp(0.0, deck_w - 12.0);

        let vol_w: f32 = 330.0;
        let vol_pct = self.snap.volume.clamp(0.0, 1.0) as f32;
        let vol_fill_w = (vol_pct * vol_w).clamp(0.0, vol_w);
        let vol_thumb_x = (vol_fill_w - 6.0).clamp(0.0, vol_w - 12.0);
        let is_muted = vol_pct <= 0.01;
        let hide_cin_cover = self.artwork_flight.as_ref().is_some_and(|f| {
            matches!(
                f.target,
                FlightTarget::CinemaCover | FlightTarget::ImmersiveCover | FlightTarget::DockCover
            )
        });
        let coll = self.cinema_collapse_anim;
        let right_op = ((1.0 - coll * 1.45).clamp(0.0, 1.0)) * cin_t;
        let deck_rise_y = (1.0 - cin_t) * 68.0;
        let (right_flip_dx, right_flip_dy) =
            if let (Some(from_r), Some(to_r)) = (self.rect_imm_right.get(), self.rect_cin_right.get())
            {
                let fx: f32 = from_r.origin.x.into();
                let fy: f32 = from_r.origin.y.into();
                let tx: f32 = to_r.origin.x.into();
                let ty: f32 = to_r.origin.y.into();
                ((fx - tx) * (1.0 - cin_t), (fy - ty) * (1.0 - cin_t))
            } else {
                (0.0, (1.0 - cin_t) * 18.0)
            };

        let dev_icon = if self.audio_device.kind == "headphones" {
            "icons/headphones.svg"
        } else {
            "icons/speaker.svg"
        };
        let dev_label = if self.audio_device.name.is_empty() {
            "系統音訊輸出".to_string()
        } else {
            self.audio_device.name.clone()
        };

        let backdrop_veil = if t.is_light { 0xf8faff76 } else { 0x0a0b1044 };

        div()
            .id("cinema-overlay")
            .occlude()
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                this.handle_slider_move(ev, cx);
            }))
            .absolute()
            .inset_0()
            .opacity(cin_t)
            .bg(rgba(backdrop_veil))
            .flex()
            .flex_col()
            .overflow_hidden()
            // Cinema Topbar: centered pill handle + subtle right window/exit controls
            .child(
                div()
                    .relative()
                    .h(px(44.0))
                    .w_full()
                    .px(px(14.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .window_control_area(WindowControlArea::Drag),
                    )
                    // Centered pill handle (click to exit Cinema back to Immersive)
                    .child(
                        div()
                            .id("cin-top-handle")
                            .absolute()
                            .left_0()
                            .right_0()
                            .top_0()
                            .bottom_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .id("cin-handle-pill")
                                    .w(px(64.0))
                                    .h(px(26.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_cinema(false);
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .w(px(40.0))
                                            .h(px(4.0))
                                            .rounded(px(999.0))
                                            .bg(rgba(if t.is_light {
                                                0x0f172a40
                                            } else {
                                                0xffffff5c
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .opacity(0.68)
                            .hover(|s| s.opacity(1.0))
                            .child(
                                div()
                                    .id("cin-exit-btn")
                                    .w(px(30.0))
                                    .h(px(28.0))
                                    .rounded(px(8.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_cinema(false);
                                        cx.notify();
                                    }))
                                    .child(icon_svg_rgba(
                                        "icons/collapse.svg",
                                        14.0,
                                        t.text_secondary,
                                    )),
                            )
                            .child(
                                div()
                                    .id("cin-win-min")
                                    .w(px(30.0))
                                    .h(px(28.0))
                                    .rounded(px(8.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
                                    .on_click(|_, window, _| window.minimize_window())
                                    .child(icon_svg_rgba(
                                        "icons/win-min.svg",
                                        13.0,
                                        t.text_secondary,
                                    )),
                            )
                            .child(
                                div()
                                    .id("cin-win-max")
                                    .w(px(30.0))
                                    .h(px(28.0))
                                    .rounded(px(8.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
                                    .on_click(|_, window, _| window.zoom_window())
                                    .child(icon_svg_rgba(
                                        "icons/win-max.svg",
                                        12.0,
                                        t.text_secondary,
                                    )),
                            )
                            .child(
                                div()
                                    .id("cin-win-close")
                                    .w(px(30.0))
                                    .h(px(28.0))
                                    .rounded(px(8.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(0xe81123)))
                                    .on_click(cx.listener(|this, _, window, _| {
                                        this.rpc.shutdown();
                                        am_agent::disconnect();
                                        window.remove_window();
                                    }))
                                    .child(icon_svg_rgba(
                                        "icons/win-close.svg",
                                        13.0,
                                        t.text_secondary,
                                    )),
                            ),
                    ),
            )
            // Cinema Two-Column Body: Large Cover + Integrated Deck Left | Full-Height Lyrics Right
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .px(px(56.0))
                    .pb(px(28.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(1320.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(lerp_f32(64.0, 0.0, coll)))
                            .overflow_hidden()
                            // Left Column: Large Artwork + Full Integrated Controls
                            .child(
                                div()
                                    .w(px(deck_w))
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(13.0))
                                    // Large Rounded Cover (hidden while 1:1 FLIP flight is active!)
                                    .child(
                                        div()
                                            .relative()
                                            .rounded(px(16.0))
                                            .opacity(if hide_cin_cover { 0.0 } else { 1.0 })
                                            .shadow(cover_elevation_shadows(
                                                t.is_light,
                                                1.22,
                                                Some(t.accent_solid),
                                            ))
                                            .child(bounds_probe(&self.rect_cin_cover))
                                            .child(self.artwork_elem(t, art, deck_w, 16.0)),
                                    )
                                    // Meta Row: Title/Artist left + [+] [♡] [...] right (glides smoothly from dock/imm)
                                    .child(
                                        div()
                                            .pt(px(6.0 + deck_rise_y * 0.45))
                                            .w_full()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(10.0))
                                            .child(
                                                div()
                                                    .w(px(292.0))
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(2.0))
                                                    .overflow_hidden()
                                                    .child(
                                                        div()
                                                            .w(px(292.0))
                                                            .text_size(px(17.0))
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(rgb(t.text_primary))
                                                            .whitespace_nowrap()
                                                            .overflow_hidden()
                                                            .text_ellipsis()
                                                            .child(title),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("cin-artist-link")
                                                            .w(px(292.0))
                                                            .cursor_pointer()
                                                            .text_size(px(13.5))
                                                            .text_color(rgba(t.text_secondary))
                                                            .whitespace_nowrap()
                                                            .overflow_hidden()
                                                            .text_ellipsis()
                                                            .hover(move |s| {
                                                                s.text_color(rgb(t.text_primary))
                                                            })
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    if !artist_click.is_empty() {
                                                                        this.cinema_mode = false;
                                                                        this.open_artist(
                                                                            String::new(),
                                                                            artist_click.clone(),
                                                                            song_cid.clone(),
                                                                        );
                                                                        cx.notify();
                                                                    }
                                                                },
                                                            ))
                                                            .child(artist),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(4.0))
                                                    .flex_shrink_0()
                                                    .child(
                                                        div()
                                                            .id("cin-add-btn")
                                                            .w(px(28.0))
                                                            .h(px(28.0))
                                                            .rounded(px(999.0))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .cursor_pointer()
                                                            .hover(move |s| s.bg(rgba(t.hover_wash)))
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.add_to_library(
                                                                        "songs".to_string(),
                                                                        song_cid_add.clone(),
                                                                        "歌曲",
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child(icon_svg_rgba(
                                                                "icons/plus.svg",
                                                                15.0,
                                                                t.text_secondary,
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("cin-love-btn")
                                                            .w(px(28.0))
                                                            .h(px(28.0))
                                                            .rounded(px(999.0))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .cursor_pointer()
                                                            .hover(move |s| s.bg(rgba(t.hover_wash)))
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.toggle_love_current();
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child(icon_svg_rgba(
                                                                if self.is_loved {
                                                                    "icons/heart-filled.svg"
                                                                } else {
                                                                    "icons/heart.svg"
                                                                },
                                                                15.0,
                                                                if self.is_loved {
                                                                    with_alpha(HEART_PINK, 0xff)
                                                                } else {
                                                                    t.text_secondary
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("cin-more-btn")
                                                            .w(px(28.0))
                                                            .h(px(28.0))
                                                            .rounded(px(999.0))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .cursor_pointer()
                                                            .hover(move |s| s.bg(rgba(t.hover_wash)))
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.set_cinema(false);
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child(icon_svg_rgba(
                                                                "icons/more.svg",
                                                                15.0,
                                                                t.text_secondary,
                                                            )),
                                                    ),
                                            ),
                                    )
                                    // Scrubber + Time / Album / Remaining Row
                                    .child(
                                        div()
                                            .w_full()
                                            .flex()
                                            .flex_col()
                                            .gap(px(5.0))
                                            .child(
                                                div()
                                                    .id("cin-seek-bar")
                                                    .relative()
                                                    .w(px(deck_w))
                                                    .h(px(16.0))
                                                    .flex()
                                                    .items_center()
                                                    .cursor_pointer()
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                                            this.dragging_slider =
                                                                Some(SliderKind::CinemaSeek);
                                                            this.apply_slider_position(
                                                                SliderKind::CinemaSeek,
                                                                ev.position.x,
                                                            );
                                                            cx.notify();
                                                        }),
                                                    )
                                                    .child(bounds_probe(&self.rect_cin_seek))
                                                    .child(
                                                        div()
                                                            .w_full()
                                                            .h(px(4.5))
                                                            .rounded(px(999.0))
                                                            .bg(rgba(t.slider_track))
                                                            .overflow_hidden()
                                                            .child(
                                                                div()
                                                                    .w(px(fill_w))
                                                                    .h_full()
                                                                    .rounded(px(999.0))
                                                                    .bg(rgba(t.slider_fill)),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .absolute()
                                                            .left(px(thumb_x))
                                                            .top(px(2.0))
                                                            .w(px(12.0))
                                                            .h(px(12.0))
                                                            .rounded(px(999.0))
                                                            .bg(rgb(t.play_btn_bg))
                                                            .shadow_sm(),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .w_full()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px(10.0))
                                                    .child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .font(tabular_font())
                                                            .text_size(px(11.0))
                                                            .text_color(rgba(t.text_muted))
                                                            .child(format_time(pos)),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .flex()
                                                            .justify_center()
                                                            .child(
                                                                div()
                                                                    .max_w(px(286.0))
                                                                    .text_size(px(11.5))
                                                                    .font_weight(FontWeight::MEDIUM)
                                                                    .text_color(rgba(t.text_muted))
                                                                    .whitespace_nowrap()
                                                                    .overflow_hidden()
                                                                    .text_ellipsis()
                                                                    .child(album),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("cin-time-mode")
                                                            .flex_shrink_0()
                                                            .cursor_pointer()
                                                            .font(tabular_font())
                                                            .text_size(px(11.0))
                                                            .text_color(rgba(t.text_muted))
                                                            .hover(move |s| {
                                                                s.text_color(rgb(t.text_primary))
                                                            })
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.show_remaining_time =
                                                                        !this.show_remaining_time;
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child(if self.show_remaining_time
                                                                && dur > 0.0
                                                            {
                                                                format!(
                                                                    "-{}",
                                                                    format_time(
                                                                        (dur - pos).max(0.0)
                                                                    )
                                                                )
                                                            } else {
                                                                format_time(dur)
                                                            }),
                                                    ),
                                            ),
                                    )
                                    // Transport Row: Shuffle | Prev | Play/Pause | Next | Repeat
                                    .child(
                                        div()
                                            .w_full()
                                            .px(px(10.0))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .id("cin-shuf")
                                                    .w(px(34.0))
                                                    .h(px(34.0))
                                                    .rounded(px(9.0))
                                                    .bg(if self.snap.shuffle_mode > 0 {
                                                        rgba(t.tab_active_bg)
                                                    } else {
                                                        rgba(0x00000000)
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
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
                                                    .child(icon_svg_rgba(
                                                        "icons/shuffle.svg",
                                                        16.0,
                                                        if self.snap.shuffle_mode > 0 {
                                                            with_alpha(t.text_primary, 0xff)
                                                        } else {
                                                            t.text_secondary
                                                        },
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .id("cin-prev")
                                                    .w(px(38.0))
                                                    .h(px(38.0))
                                                    .rounded(px(999.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.send_control("prev", None);
                                                        cx.notify();
                                                    }))
                                                    .child(icon_svg(
                                                        "icons/prev.svg",
                                                        23.0,
                                                        t.text_primary,
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .id("cin-play")
                                                    .w(px(46.0))
                                                    .h(px(46.0))
                                                    .rounded(px(999.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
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
                                                        30.0,
                                                        t.text_primary,
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .id("cin-next")
                                                    .w(px(38.0))
                                                    .h(px(38.0))
                                                    .rounded(px(999.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.send_control("next", None);
                                                        cx.notify();
                                                    }))
                                                    .child(icon_svg(
                                                        "icons/next.svg",
                                                        23.0,
                                                        t.text_primary,
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .id("cin-rep")
                                                    .w(px(34.0))
                                                    .h(px(34.0))
                                                    .rounded(px(9.0))
                                                    .bg(if self.snap.repeat_mode > 0 {
                                                        rgba(t.tab_active_bg)
                                                    } else {
                                                        rgba(0x00000000)
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let next =
                                                            ((this.snap.repeat_mode + 1) % 3) as f64;
                                                        this.send_control("repeat", Some(next));
                                                        cx.notify();
                                                    }))
                                                    .child(icon_svg_rgba(
                                                        if self.snap.repeat_mode == 1 {
                                                            "icons/repeat-one.svg"
                                                        } else {
                                                            "icons/repeat.svg"
                                                        },
                                                        16.0,
                                                        if self.snap.repeat_mode > 0 {
                                                            with_alpha(t.text_primary, 0xff)
                                                        } else {
                                                            t.text_secondary
                                                        },
                                                    )),
                                            ),
                                    )
                                    // Volume Row
                                    .child(
                                        div()
                                            .w_full()
                                            .flex()
                                            .items_center()
                                            .gap(px(10.0))
                                            .child(
                                                div()
                                                    .id("cin-vol-mute")
                                                    .w(px(22.0))
                                                    .h(px(22.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        if this.snap.volume > 0.01 {
                                                            this.pre_mute_volume =
                                                                this.snap.volume;
                                                            this.send_control("volume", Some(0.0));
                                                        } else {
                                                            let restore =
                                                                this.pre_mute_volume.clamp(0.15, 1.0);
                                                            this.send_control(
                                                                "volume",
                                                                Some(restore),
                                                            );
                                                        }
                                                        cx.notify();
                                                    }))
                                                    .child(icon_svg_rgba(
                                                        if is_muted {
                                                            "icons/mute.svg"
                                                        } else {
                                                            "icons/volume-low.svg"
                                                        },
                                                        14.0,
                                                        t.text_muted,
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .id("cin-vol-bar")
                                                    .relative()
                                                    .w(px(vol_w))
                                                    .h(px(16.0))
                                                    .flex()
                                                    .items_center()
                                                    .cursor_pointer()
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                                            this.dragging_slider =
                                                                Some(SliderKind::CinemaVol);
                                                            this.apply_slider_position(
                                                                SliderKind::CinemaVol,
                                                                ev.position.x,
                                                            );
                                                            cx.notify();
                                                        }),
                                                    )
                                                    .child(bounds_probe(&self.rect_cin_vol))
                                                    .child(
                                                        div()
                                                            .w_full()
                                                            .h(px(4.0))
                                                            .rounded(px(999.0))
                                                            .bg(rgba(t.slider_track))
                                                            .overflow_hidden()
                                                            .child(
                                                                div()
                                                                    .w(px(vol_fill_w))
                                                                    .h_full()
                                                                    .rounded(px(999.0))
                                                                    .bg(rgba(t.slider_fill)),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .absolute()
                                                            .left(px(vol_thumb_x))
                                                            .top(px(2.0))
                                                            .w(px(12.0))
                                                            .h(px(12.0))
                                                            .rounded(px(999.0))
                                                            .bg(rgb(t.play_btn_bg))
                                                            .shadow_sm(),
                                                    ),
                                            )
                                            .child(icon_svg_rgba(
                                                "icons/volume.svg",
                                                14.0,
                                                t.text_muted,
                                            )),
                                    )
                                    // Bottom Row: Windows Audio Output Device left | Queue & Lyrics right
                                    .child(
                                        div()
                                            .w_full()
                                            .pt(px(2.0))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(10.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(7.0))
                                                    .child(icon_svg_rgba(
                                                        dev_icon,
                                                        14.0,
                                                        t.text_secondary,
                                                    ))
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .text_size(px(11.5))
                                                            .text_color(rgba(t.text_secondary))
                                                            .whitespace_nowrap()
                                                            .overflow_hidden()
                                                            .text_ellipsis()
                                                            .child(dev_label),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .flex_shrink_0()
                                                    .child(
                                                        div()
                                                            .id("cin-tab-queue")
                                                            .w(px(32.0))
                                                            .h(px(32.0))
                                                            .rounded(px(9.0))
                                                            .bg(
                                                                if !self.cinema_right_collapsed
                                                                    && self.immersive_tab
                                                                        == ImmersiveTab::Queue
                                                                {
                                                                    rgba(t.tab_active_bg)
                                                                } else {
                                                                    rgba(0x00000000)
                                                                },
                                                            )
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .cursor_pointer()
                                                            .hover(move |s| s.bg(rgba(t.hover_wash)))
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.toggle_cinema_tab(
                                                                        ImmersiveTab::Queue,
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child(icon_svg_rgba(
                                                                "icons/queue.svg",
                                                                15.0,
                                                                if !self.cinema_right_collapsed
                                                                    && self.immersive_tab
                                                                        == ImmersiveTab::Queue
                                                                {
                                                                    with_alpha(t.text_primary, 0xff)
                                                                } else {
                                                                    t.text_secondary
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("cin-tab-lyrics")
                                                            .w(px(32.0))
                                                            .h(px(32.0))
                                                            .rounded(px(9.0))
                                                            .bg(
                                                                if !self.cinema_right_collapsed
                                                                    && self.immersive_tab
                                                                        == ImmersiveTab::Lyrics
                                                                {
                                                                    rgba(t.tab_active_bg)
                                                                } else {
                                                                    rgba(0x00000000)
                                                                },
                                                            )
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .cursor_pointer()
                                                            .hover(move |s| s.bg(rgba(t.hover_wash)))
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.toggle_cinema_tab(
                                                                        ImmersiveTab::Lyrics,
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child(icon_svg_rgba(
                                                                "icons/lyrics.svg",
                                                                15.0,
                                                                if !self.cinema_right_collapsed
                                                                    && self.immersive_tab
                                                                        == ImmersiveTab::Lyrics
                                                                {
                                                                    with_alpha(t.text_primary, 0xff)
                                                                } else {
                                                                    t.text_secondary
                                                                },
                                                            )),
                                                    ),
                                            ),
                                    ),
                            )
                            // Right Column: Full-Height Flowing Lyrics / Queue (FLIP glide + collapsible)
                            .when(coll < 0.99, |el| {
                                el.child(
                                    div()
                                        .relative()
                                        .flex_1()
                                        .h_full()
                                        .opacity(right_op)
                                        .pl(px((right_flip_dx + coll * 28.0).max(-60.0)))
                                        .pt(px(right_flip_dy.max(0.0)))
                                        .overflow_hidden()
                                        .child(bounds_probe(&self.rect_cin_right))
                                        .child(
                                            self.render_lyrics_or_queue_panel(t, "cin", true, cx),
                                        ),
                                )
                            }),
                    ),
            )
    }

    /// Centered Floating Frosted Glass Playbar Capsule with 1px top specular rim
    /// and continuous 60fps smooth progress & volume sliders.
    fn render_playbar_capsule(&self, t: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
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

        let pos = self.smooth_position_sec();
        let dur = self.snap.duration_sec;
        let pct = if dur > 0.0 {
            (pos / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let bar_w: f32 = 340.0;
        let fill_w = (pct * bar_w).clamp(0.0, bar_w);
        let thumb_x = (fill_w - 5.5).clamp(0.0, bar_w - 11.0);

        let vol_w: f32 = 84.0;
        let vol_pct = self.snap.volume.clamp(0.0, 1.0) as f32;
        let vol_fill_w = (vol_pct * vol_w).clamp(0.0, vol_w);
        let vol_thumb_x = (vol_fill_w - 5.5).clamp(0.0, vol_w - 11.0);
        let is_muted = vol_pct <= 0.01;
        let hide_dock_cover = self
            .artwork_flight
            .as_ref()
            .is_some_and(|f| f.target == FlightTarget::DockCover);

        let amb_sheen_path = self.cur_ambient_pair.as_ref().map(|(a, _)| a.clone());
        let play_icon_sz = ((23.0 * self.play_press_spring.pos).clamp(19.0, 24.0) * 2.0).round() * 0.5;

        div()
            .absolute()
            .left(px(18.0))
            .right(px(18.0))
            .bottom(px(16.0))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("playbar-capsule")
                    .occlude()
                    .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                        this.handle_slider_move(ev, cx);
                    }))
                    .relative()
                    .w_full()
                    .max_w(px(880.0))
                    .h(px(70.0))
                    .px(px(16.0))
                    .rounded(px(22.0))
                    .overflow_hidden()
                    .bg(linear_gradient(
                        160.0,
                        linear_color_stop(rgba(t.capsule_top), 0.0),
                        linear_color_stop(rgba(t.capsule_bot), 1.0),
                    ))
                    .border_1()
                    .border_color(rgba(t.capsule_border))
                    .shadow(cover_elevation_shadows(t.is_light, 0.92, None))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(14.0))
                    // Internal clipped blurred ambient color sheen (gives true frosted-glass depth!)
                    .when(self.settings.ambient_glow, |el| {
                        el.when_some(amb_sheen_path, |el, p| {
                            el.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .opacity(if t.is_light { 0.14 } else { 0.22 })
                                    .child(img(p).size_full().object_fit(ObjectFit::Cover)),
                            )
                        })
                    })
                    // AM-Light vertical-only optical glass rim (bright top arc + quiet sides + soft bottom bounce)
                    .child(attach_vertical_glass_rim(
                        div().absolute().inset_0(),
                        t.is_light,
                        24.0,
                        18.0,
                    ))
                    // Left: Subtle Frosted Pill around Artwork + Title/Artist (matches mainline Image 1)
                    .child(
                        div()
                            .w(px(232.0))
                            .min_w_0()
                            .px(px(6.0))
                            .py(px(4.0))
                            .rounded(px(12.0))
                            .bg(rgba(t.surface_card))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .overflow_hidden()
                            .child(
                                div()
                                    .id("dock-art-btn")
                                    .relative()
                                    .opacity(if hide_dock_cover { 0.0 } else { 1.0 })
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let next = !this.immersive_open;
                                        this.set_immersive(next);
                                        cx.notify();
                                    }))
                                    .child(bounds_probe(&self.rect_dock_cover))
                                    .child(self.artwork_elem(t, art, 44.0, 9.0)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .id("dock-title-btn")
                                            .cursor_pointer()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(t.text_primary))
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let next = !this.immersive_open;
                                                this.set_immersive(next);
                                                cx.notify();
                                            }))
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .id("dock-artist-btn")
                                            .cursor_pointer()
                                            .text_size(px(11.5))
                                            .text_color(rgba(t.text_secondary))
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .text_ellipsis()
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
                            ),
                    )
                    // Center: Transport + Continuous Smooth Scrubber
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(12.0))
                                    .child(
                                        div()
                                            .id("btn-shuf")
                                            .w(px(28.0))
                                            .h(px(28.0))
                                            .rounded(px(999.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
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
                                            .child(icon_svg_rgba(
                                                "icons/shuffle.svg",
                                                15.0,
                                                if self.snap.shuffle_mode > 0 {
                                                    with_alpha(t.accent, 0xff)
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
                                            .rounded(px(999.0))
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
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(rgba(t.hover_wash)))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _, _, cx| {
                                                    this.play_pressed = true;
                                                    cx.notify();
                                                }),
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.play_pressed = false;
                                                this.send_control("toggle", None);
                                                cx.notify();
                                            }))
                                            .child(icon_svg(
                                                if self.snap.playing {
                                                    "icons/pause.svg"
                                                } else {
                                                    "icons/play.svg"
                                                },
                                                play_icon_sz,
                                                t.text_primary,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .id("btn-next")
                                            .w(px(30.0))
                                            .h(px(30.0))
                                            .rounded(px(999.0))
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
                                            .rounded(px(999.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(rgba(t.hover_wash)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let next = ((this.snap.repeat_mode + 1) % 3) as f64;
                                                this.send_control("repeat", Some(next));
                                                cx.notify();
                                            }))
                                            .child(icon_svg_rgba(
                                                if self.snap.repeat_mode == 1 {
                                                    "icons/repeat-one.svg"
                                                } else {
                                                    "icons/repeat.svg"
                                                },
                                                15.0,
                                                if self.snap.repeat_mode > 0 {
                                                    with_alpha(t.accent, 0xff)
                                                } else {
                                                    t.text_secondary
                                                },
                                            )),
                                    ),
                            )
                            // Continuous Smooth Scrubber Bar + Circular Thumb Knob
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(9.0))
                                    .child(
                                        div()
                                            .w(px(36.0))
                                            .font(tabular_font())
                                            .text_size(px(11.0))
                                            .text_color(rgba(t.text_secondary))
                                            .child(format_time(pos)),
                                    )
                                    .child(
                                        div()
                                            .id("dock-seek-bar")
                                            .relative()
                                            .w(px(bar_w))
                                            .h(px(16.0))
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                                    this.dragging_slider =
                                                        Some(SliderKind::DockSeek);
                                                    this.apply_slider_position(
                                                        SliderKind::DockSeek,
                                                        ev.position.x,
                                                    );
                                                    cx.notify();
                                                }),
                                            )
                                            .child(bounds_probe(&self.rect_dock_seek))
                                            .child(
                                                div()
                                                    .w_full()
                                                    .h(px(4.5))
                                                    .rounded(px(999.0))
                                                    .bg(rgba(t.slider_track))
                                                    .overflow_hidden()
                                                    .child(
                                                        div()
                                                            .w(px(fill_w))
                                                            .h_full()
                                                            .rounded(px(999.0))
                                                            .bg(rgba(t.slider_fill)),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .absolute()
                                                    .left(px(thumb_x))
                                                    .top(px(2.5))
                                                    .w(px(11.0))
                                                    .h(px(11.0))
                                                    .rounded(px(999.0))
                                                    .bg(rgb(t.play_btn_bg))
                                                    .shadow(vec![BoxShadow {
                                                        color: rgba(t.shadow_color).into(),
                                                        offset: point(px(0.0), px(1.0)),
                                                        blur_radius: px(5.0),
                                                        spread_radius: px(0.0),
                                                    }]),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("btn-time-mode")
                                            .w(px(40.0))
                                            .flex()
                                            .justify_end()
                                            .cursor_pointer()
                                            .font(tabular_font())
                                            .text_size(px(11.0))
                                            .text_color(rgba(t.text_secondary))
                                            .hover(move |s| s.text_color(rgb(t.text_primary)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.show_remaining_time =
                                                    !this.show_remaining_time;
                                                cx.notify();
                                            }))
                                            .child(if self.show_remaining_time && dur > 0.0 {
                                                format!("-{}", format_time((dur - pos).max(0.0)))
                                            } else {
                                                format_time(dur)
                                            }),
                                    ),
                            ),
                    )
                    // Right: Love Heart + Lyrics + Queue + Volume (matches mainline Image 1)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .when(np.is_some(), |el| {
                                el.child(
                                    div()
                                        .id("dock-love-btn")
                                        .w(px(28.0))
                                        .h(px(28.0))
                                        .rounded(px(999.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(rgba(t.hover_wash)))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_love_current();
                                            cx.notify();
                                        }))
                                        .child(icon_svg_rgba(
                                            if self.is_loved {
                                                "icons/heart-filled.svg"
                                            } else {
                                                "icons/heart.svg"
                                            },
                                            15.0,
                                            if self.is_loved {
                                                with_alpha(HEART_PINK, 0xff)
                                            } else {
                                                t.text_secondary
                                            },
                                        )),
                                )
                            })
                            .child(
                                div()
                                    .id("dock-lyrics-btn")
                                    .w(px(30.0))
                                    .h(px(30.0))
                                    .rounded(px(999.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(if self.immersive_open
                                        && self.immersive_tab == ImmersiveTab::Lyrics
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
                                            this.set_immersive(false);
                                        } else {
                                            this.set_immersive_tab(ImmersiveTab::Lyrics);
                                            if !this.immersive_open {
                                                this.set_immersive(true);
                                            }
                                        }
                                        cx.notify();
                                    }))
                                    .child(icon_svg_rgba(
                                        "icons/lyrics.svg",
                                        16.0,
                                        if self.immersive_open
                                            && self.immersive_tab == ImmersiveTab::Lyrics
                                        {
                                            with_alpha(t.accent, 0xff)
                                        } else {
                                            t.text_secondary
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .id("dock-queue-btn")
                                    .w(px(30.0))
                                    .h(px(30.0))
                                    .rounded(px(999.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(if self.immersive_open
                                        && self.immersive_tab == ImmersiveTab::Queue
                                    {
                                        rgba(t.accent_soft)
                                    } else {
                                        rgba(0x00000000)
                                    })
                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.immersive_open
                                            && this.immersive_tab == ImmersiveTab::Queue
                                        {
                                            this.set_immersive(false);
                                        } else {
                                            this.set_immersive_tab(ImmersiveTab::Queue);
                                            if !this.immersive_open {
                                                this.set_immersive(true);
                                            }
                                        }
                                        cx.notify();
                                    }))
                                    .child(icon_svg_rgba(
                                        "icons/queue.svg",
                                        15.0,
                                        if self.immersive_open
                                            && self.immersive_tab == ImmersiveTab::Queue
                                        {
                                            with_alpha(t.accent, 0xff)
                                        } else {
                                            t.text_secondary
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .id("dock-mute-btn")
                                    .w(px(26.0))
                                    .h(px(26.0))
                                    .rounded(px(999.0))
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
                                    .child(icon_svg_rgba(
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
                                    .id("dock-vol-bar")
                                    .relative()
                                    .w(px(vol_w))
                                    .h(px(16.0))
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                            this.dragging_slider = Some(SliderKind::DockVol);
                                            this.apply_slider_position(
                                                SliderKind::DockVol,
                                                ev.position.x,
                                            );
                                            cx.notify();
                                        }),
                                    )
                                    .child(bounds_probe(&self.rect_dock_vol))
                                    .child(
                                        div()
                                            .w_full()
                                            .h(px(4.0))
                                            .rounded(px(999.0))
                                            .bg(rgba(t.slider_track))
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .w(px(vol_fill_w))
                                                    .h_full()
                                                    .rounded(px(999.0))
                                                    .bg(rgba(t.slider_fill)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(vol_thumb_x))
                                            .top(px(2.5))
                                            .w(px(11.0))
                                            .h(px(11.0))
                                            .rounded(px(999.0))
                                            .bg(rgb(t.play_btn_bg))
                                            .shadow_sm(),
                                    ),
                            ),
                    ),
            )
    }

    /// Top-level 1:1 Shared-Element FLIP Flying Artwork Layer (Continuity Motion Engine).
    /// Morphs position, size, corner radius, and elevation shadow seamlessly across page/shell boundaries!
    fn render_artwork_flight(&self, t: ThemeColors) -> Option<Div> {
        let now = Instant::now();
        let f = self.artwork_flight.as_ref()?;
        let to_rect = match f.target {
            FlightTarget::ImmersiveCover => self.rect_imm_cover.get(),
            FlightTarget::DockCover => self.rect_dock_cover.get(),
            FlightTarget::CinemaCover => self.rect_cin_cover.get(),
            FlightTarget::DetailHero => self.rect_detail_hero.get(),
        }?;
        let prog = f.track.sample(now);
        let cur = lerp_bounds(f.from_rect, to_rect, prog);
        let cur_r = lerp_f32(f.from_radius, f.to_radius, prog);
        let cur_w: f32 = cur.size.width.into();
        let cur_h: f32 = cur.size.height.into();
        let shadow_scale = (cur_w / 320.0).clamp(0.25, 1.25);

        Some(
            div()
                .absolute()
                .left(cur.origin.x)
                .top(cur.origin.y)
                .w(px(cur_w))
                .h(px(cur_h))
                .rounded(px(cur_r))
                .overflow_hidden()
                .bg(rgba(t.surface_card_hover))
                .shadow(cover_elevation_shadows(t.is_light, shadow_scale, None))
                .when_some(
                    art_cache::get_or_fetch(&f.artwork_url, &self.rt),
                    |el, path| el.child(img(path).size_full().object_fit(ObjectFit::Cover)),
                ),
        )
    }
}

impl Render for NyxAppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let render_t0 = Instant::now();
        if self.fps_enabled {
            let gap_ms = render_t0
                .duration_since(self.fps_last_tick)
                .as_secs_f64()
                * 1000.0;
            self.fps_last_tick = render_t0;
            self.fps_frames += 1;
            if gap_ms > self.fps_max_gap_ms && gap_ms < 500.0 {
                self.fps_max_gap_ms = gap_ms;
            }
            let elapsed = render_t0.duration_since(self.fps_window_start).as_secs_f64();
            if elapsed >= 1.0 {
                let fps = self.fps_frames as f64 / elapsed;
                let avg_render = self.fps_render_sum_ms / (self.fps_frames.max(1) as f64);
                let mode = if self.cinema_anim > 0.5 {
                    "cinema"
                } else if self.imm_anim > 0.5 {
                    "immersive"
                } else {
                    match self.active_view {
                        ActiveView::Home => "home",
                        ActiveView::Detail => "detail",
                        _ => "other",
                    }
                };
                let line = format!(
                    "mode={mode} playing={} anim={} fps={fps:.1} avg_gap={:.2}ms max_gap={:.2}ms render_build={:.2}ms\n",
                    self.snap.playing,
                    self.is_animating,
                    1000.0 / fps.max(0.1),
                    self.fps_max_gap_ms,
                    avg_render
                );
                if let Some(base) = std::env::var_os("LOCALAPPDATA") {
                    let p = PathBuf::from(base).join("Nyx").join("fps_diag.log");
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
                        use std::io::Write;
                        let _ = f.write_all(line.as_bytes());
                    }
                }
                self.fps_window_start = render_t0;
                self.fps_frames = 0;
                self.fps_max_gap_ms = 0.0;
                self.fps_render_sum_ms = 0.0;
            }
        }
        let t = self.step_animations(window);
        let can_back = !self.nav_history.is_empty();
        let back_op = (1.0 - self.imm_anim * 1.6).clamp(0.0, 1.0);
        let frame_ml = lerp_f32(2.0, 12.0, self.cinema_anim);

        // Avoid double-darkening when immersive overlay is fully open!
        let frame_bg = if self.imm_anim > 0.98 {
            linear_gradient(
                155.0,
                linear_color_stop(rgba(0x00000000), 0.0),
                linear_color_stop(rgba(0x00000000), 1.0),
            )
        } else {
            linear_gradient(
                155.0,
                linear_color_stop(rgba(t.glass_top), 0.0),
                linear_color_stop(rgba(t.glass_bot), 1.0),
            )
        };

        let toast_el = self.toast.clone().map(|(msg, is_err, started, until)| {
            let now = Instant::now();
            let enter = nyx_spring(now.duration_since(started).as_secs_f32() / 0.28);
            let exit = (until.saturating_duration_since(now).as_secs_f32() / 0.28).clamp(0.0, 1.0);
            let op = enter.min(exit);
            let slide_y = (1.0 - enter) * -10.0;
            let bg_toast = if is_err {
                if t.is_light { 0xfef2f2ee } else { 0x3b151eee }
            } else if t.is_light {
                0xecfdf5ee
            } else {
                0x142420ee
            };
            div()
                .occlude()
                .absolute()
                .top(px(54.0 + slide_y))
                .right(px(24.0))
                .opacity(op)
                .px(px(16.0))
                .py(px(10.0))
                .rounded(px(12.0))
                .bg(rgba(bg_toast))
                .border_1()
                .border_color(if is_err { rgb(RED_ERR) } else { rgb(GREEN_OK) })
                .text_sm()
                .text_color(rgb(t.text_primary))
                .shadow_lg()
                .child(msg)
        });

        let out = div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                this.handle_slider_move(ev, cx);
            }))
            .capture_any_mouse_up(cx.listener(|this, ev: &MouseUpEvent, _, cx| {
                if ev.button == MouseButton::Left {
                    this.finish_slider_drag(cx);
                    if this.play_pressed {
                        this.play_pressed = false;
                        cx.notify();
                    }
                }
            }))
            .font_family("Segoe UI Variable Text")
            .relative()
            .size_full()
            .text_color(rgb(t.text_primary))
            .overflow_hidden()
            // Layer 0: Full-window Gaussian-blurred luminous album artwork aurora
            .child(self.render_ambient_backdrop(t))
            // Layer 1: Unified Seamless Translucent Outer Shell (fades cleanly when Cinema opens)
            .when(self.cinema_anim < 0.995, |el| {
                el.child(
                    div()
                        .relative()
                        .size_full()
                        .opacity(1.0 - self.cinema_anim)
                        .bg(rgba(t.shell_tint))
                        .flex()
                        .overflow_hidden()
                        .child(self.render_sidebar(t, cx))
                        .child(
                            div()
                                .flex_1()
                                .h_full()
                                .flex()
                                .flex_col()
                                .overflow_hidden()
                                .child(self.render_topbar(t, cx))
                                // Separated Floating Rounded Frosted Glass Page Frame (`.page-frame`)
                                .child(
                                    div()
                                        .relative()
                                        .flex_1()
                                        .mr(px(12.0))
                                        .mb(px(12.0))
                                        .ml(px(frame_ml))
                                        .rounded(px(20.0))
                                        .overflow_hidden()
                                        .bg(frame_bg)
                                        .border_1()
                                        .border_color(rgba(t.glass_border))
                                        .shadow(vec![BoxShadow {
                                            color: rgba(t.shadow_color).into(),
                                            offset: point(px(0.0), px(22.0)),
                                            blur_radius: px(54.0),
                                            spread_radius: px(0.0),
                                        }])
                                        // Vertical-only optical glass rim on the floating page frame
                                        .child(attach_vertical_glass_rim(
                                            div().absolute().inset_0(),
                                            t.is_light,
                                            20.0,
                                            22.0,
                                        ))
                                        .when(self.imm_anim < 0.995, |el| {
                                            el.child(self.render_main_stage(t, cx))
                                        })
                                        // Subtle bottom fade scrim so scrolling covers melt behind the playbar
                                        .when(self.imm_anim < 0.95, |el| {
                                            el.child(
                                                div()
                                                    .absolute()
                                                    .left_0()
                                                    .right_0()
                                                    .bottom_0()
                                                    .h(px(108.0))
                                                    .bg(linear_gradient(
                                                        180.0,
                                                        linear_color_stop(
                                                            rgba(if t.is_light {
                                                                0xf4f6fc00
                                                            } else {
                                                                0x0b0b0e00
                                                            }),
                                                            0.0,
                                                        ),
                                                        linear_color_stop(
                                                            rgba(if t.is_light {
                                                                0xf4f6fccc
                                                            } else {
                                                                0x0b0b0ee2
                                                            }),
                                                            1.0,
                                                        ),
                                                    )),
                                            )
                                        })
                                        .when(can_back && back_op > 0.02, |el| {
                                            el.child(
                                                div()
                                                    .id("btn-nav-back")
                                                    .occlude()
                                                    .absolute()
                                                    .top(px(24.0))
                                                    .left(px(26.0))
                                                    .w(px(34.0))
                                                    .h(px(34.0))
                                                    .rounded(px(999.0))
                                                    .opacity(back_op)
                                                    .bg(rgba(t.surface_card_hover))
                                                    .border_1()
                                                    .border_color(rgba(t.border_bright))
                                                    .shadow(vec![BoxShadow {
                                                        color: rgba(t.shadow_color).into(),
                                                        offset: point(px(0.0), px(6.0)),
                                                        blur_radius: px(16.0),
                                                        spread_radius: px(0.0),
                                                    }])
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .hover(move |s| s.bg(rgba(t.hover_wash)))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.navigate_back();
                                                        cx.notify();
                                                    }))
                                                    .child(icon_svg(
                                                        "icons/back.svg",
                                                        15.0,
                                                        t.text_primary,
                                                    )),
                                            )
                                        })
                                        .when(self.imm_anim > 0.005, |el| {
                                            el.child(self.render_immersive_overlay(t, cx))
                                        })
                                        .child(self.render_playbar_capsule(t, cx)),
                                ),
                        ),
                )
            })
            // Layer 2: Edge-to-Edge Full-Screen Cinema Player Overlay (Image 6!)
            .when(self.cinema_anim > 0.005, |el| {
                el.child(self.render_cinema_overlay(t, cx))
            })
            // Layer 3: 1:1 Shared-Element FLIP Flying Artwork Overlay (crosses all shell boundaries!)
            .when_some(self.render_artwork_flight(t), |el, fl| el.child(fl))
            .when_some(toast_el, |el, toast| el.child(toast));
        if self.fps_enabled {
            self.fps_render_sum_ms += render_t0.elapsed().as_secs_f64() * 1000.0;
        }
        out
    }
}
