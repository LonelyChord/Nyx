// Immediate-Mode Direct2D + Direct3D11 HLSL UI Renderer & Hit-Testing Engine
// Canonical Mainline Nyx Layout × AM-Light Optical Liquid Glass, FP16 Aurora,
// Continuous-Curvature Squircles, Zero-Top-Halo Shadows, and Hardware-Blurred Spring1D Lyrics.

#![allow(dead_code)]

use crate::am_agent::AgentTrack;
use crate::am_api::{self, TimedWord};
use crate::gpu::{color_rgba, GlassParams, GpuEngine};
use crate::icons::{draw_icon, Icon};
use crate::lyrics_ext::{LyricsSourcePref, TranslationSourcePref};
use crate::physics::{cjk_stroke_attenuation, lerp, lerp_clamped, RectF};
use crate::state::{
    format_ms, format_time, rgb_f32_to_u32, ActivePlatform, ActiveView, AppState, CollectionCard,
    DragTarget, FlightTarget, ImmersiveTab, InputField, PageTransitionDir, UpdateStatus,
};
use crate::spotify_api;
use crate::spotify_player::EmbeddedPlayerStatus;
use crate::spotify_soloist::{self, SoloistStatus};
use crate::updater;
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
mod chrome;
mod immersive;
mod overlays;
mod pages;
mod settings;

pub use actions::handle_action;
use chrome::{
    render_playbar_capsule, render_sidebar_content, render_sidebar_user_pill, render_topbar,
};
use immersive::{
    render_artwork_flight, render_cinema_overlay, render_immersive_glass_chrome,
    render_immersive_overlay,
};
use overlays::{
    render_create_playlist_modal, render_lyrics_source_menu, render_spotify_device_menu,
    render_track_context_menu, render_translation_source_menu,
};
use pages::render_main_stage;

const SIDEBAR_W: f32 = 238.0;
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
    OpenCollection(CollectionCard, Option<String>),
    OpenArtist {
        name: String,
        id: Option<String>,
    },
    PlayCollection(String, String),
    PlayTrack {
        tracks: Vec<AgentTrack>,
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
    OpenTrackMenu(AgentTrack, f32, f32),
    CloseTrackMenu,
    ToggleMenuPlaylists,
    AddTrackToPlaylist {
        playlist_id: String,
        playlist_name: String,
        track: AgentTrack,
    },
    OpenCreatePlaylistModal(Option<AgentTrack>),
    CloseCreatePlaylistModal,
    SubmitCreatePlaylist,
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
    SetLightTheme(bool),
    ToggleDynamicAccent,
    ToggleAmbientGlow,
    ToggleFluidMotion,
    ToggleKaraoke,
    ToggleLyricsTranslation,
    ToggleThirdPartyLyrics,
    ToggleDiscordRpc,
    AdjustLyricsSize(f32),
    SetFontFamily(String),
    SetEnglishFont(String),
    SetAnimSpeed(f32),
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
    ToggleTranslationSourceMenu(f32, f32, bool),
    CloseTranslationSourceMenu,
    SetTranslationSourcePref(TranslationSourcePref),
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

#[inline]
fn smoothstep01(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn build_palette(state: &AppState) -> Palette {
    let is_light = state.settings.light_theme;
    let accent_ink_u32 = rgb_f32_to_u32(state.accent_ink_cur);
    let accent_solid_u32 = rgb_f32_to_u32(state.accent_solid_cur);
    if is_light {
        Palette {
            is_light: true,
            alpha: 1.0,
            shell_tint: color_rgba(0xf4f6fc, 0.36),
            frame_bg: color_rgba(0xf9fafe, 0.90),
            frame_border: color_rgba(0xffffff, 0.82),
            card_bg: color_rgba(0xffffff, 0.88),
            card_hover: color_rgba(0xffffff, 0.98),
            input_bg: color_rgba(0xffffff, 0.84),
            text_primary: color_rgba(0x11141c, 1.0),
            text_secondary: color_rgba(0x3f4556, 0.82),
            text_muted: color_rgba(0x525a6e, 0.64),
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
            alpha: 1.0,
            shell_tint: color_rgba(0x0b0b0f, 0.44),
            frame_bg: color_rgba(0x121218, 0.86),
            frame_border: color_rgba(0xffffff, 0.10),
            card_bg: color_rgba(0x1a1a20, 0.94),
            card_hover: color_rgba(0x24242c, 0.98),
            input_bg: color_rgba(0x1c1c23, 0.92),
            text_primary: color_rgba(0xf5f5f7, 1.0),
            text_secondary: color_rgba(0x9a9aa4, 0.95),
            text_muted: color_rgba(0x767682, 0.90),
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

pub struct UiFrame {
    pub hits: Vec<HitRegion>,
    pub selectables: Vec<SelectableText>,
    pub context_tracks: Vec<(RectF, AgentTrack)>,
    pub drag_caption_rect: RectF,
    pub main_stage_rect: RectF,
    pub sidebar_scroll_rect: RectF,
    pub lyrics_rect: RectF,
}

impl Default for UiFrame {
    fn default() -> Self {
        Self {
            hits: Vec::with_capacity(160),
            selectables: Vec::with_capacity(64),
            context_tracks: Vec::with_capacity(64),
            drag_caption_rect: RectF::default(),
            main_stage_rect: RectF::default(),
            sidebar_scroll_rect: RectF::default(),
            lyrics_rect: RectF::default(),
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

    fn push_context_track(&mut self, rect: RectF, track: AgentTrack) {
        self.context_tracks.push((rect, track));
    }

    pub fn hit_context_track(&self, x: f32, y: f32) -> Option<AgentTrack> {
        for (r, tr) in self.context_tracks.iter().rev() {
            if r.contains(x, y) {
                return Some(tr.clone());
            }
        }
        None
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
            let evicted = gpu.upload_art_rgba(item.url, item.width, item.height, &item.rgba);
            for key in evicted {
                state.art_decode_requested.remove(&key);
            }
        }
    }
    if state.reload_fonts_flag {
        state.reload_fonts_flag = false;
        let dir = AppState::fonts_cache_dir();
        gpu.reload_custom_fonts(&dir);
    }
    gpu.set_font_preset(&state.settings.font_family, &state.settings.english_font);
    if state.clear_blur_lyrics_flag {
        state.clear_blur_lyrics_flag = false;
        gpu.clear_blurred_lyrics_cache();
    }
    // Freeze the clean pre-playbar snapshot of the previous page in 0.015ms GPU CopyResource
    // whenever a Forward / Back / Tab navigation begins!
    if state.need_stage_snapshot {
        state.need_stage_snapshot = false;
        gpu.freeze_stage_snapshot();
    }

    let w = gpu.width_dip();
    let h = gpu.height_dip();
    let pal = build_palette(state);
    let mut frame = UiFrame::default();
    let mx = state.mouse_x;
    let my = state.mouse_y;

    let np_art = state.current_art_url();
    if !np_art.is_empty() {
        state.ensure_art_loaded(&np_art);
    }

    // ---- LAYER 0: 30Hz FP16 Living Multi-Current Rotating Aurora + TPDF Dither + Borderless Window Squircle ----
    let win_r = if is_maximized { 0.0 } else { 14.0 };
    gpu.render_aurora_backdrop(
        &np_art,
        state.fluid_phase,
        pal.is_light,
        state.settings.ambient_glow,
        state.cinema_anim,
        state.accent_solid_cur,
        state.orb2_cur,
        win_r,
    );

    // ---- LAYER 1: Unified Translucent Shell (Sidebar + Topbar + Floating Obsidian .page-frame) ----
    // Staggered non-overlapping Cinema transition: Shell exits cleanly over cinema_anim [0.0..0.42]
    let shell_alpha = smoothstep01(1.0 - state.cinema_anim / 0.42);
    if shell_alpha > 0.005 {
        let shell_pal = pal.scaled(shell_alpha);
        let mut shell_tint = pal.shell_tint;
        shell_tint.a *= shell_alpha;
        gpu.fill_squircle(RectF::new(0.0, 0.0, w, h), win_r, shell_tint);

        // Topbar (44px)
        render_topbar(gpu, state, shell_pal, w, &mut frame, shell_alpha);

        // Left Sidebar (238px, matching Mainline Nyx)
        let sb_rect = RectF::new(0.0, 0.0, SIDEBAR_W, h);
        render_sidebar_content(gpu, state, shell_pal, sb_rect, &mut frame, shell_alpha);

        // Floating Apple-Squircle Page Frame (`.page-frame`, mr=12, mb=12, rounded=20)
        let frame_rect = RectF::new(
            SIDEBAR_W + 2.0,
            TOPBAR_H,
            (w - SIDEBAR_W - 14.0).max(200.0),
            (h - TOPBAR_H - 12.0).max(200.0),
        );
        frame.main_stage_rect = frame_rect;

        // Subtle elevation shadow under .page-frame
        gpu.draw_directional_shadow(frame_rect, 20.0, 0.90, pal.is_light, None, 0.72 * shell_alpha);

        // Non-overlapping Immersive choreography:
        // - Main Stage fades & glides out cleanly over imm_anim [0.0..0.38] (100% gone before lyrics appear!)
        // - Immersive content fades & glides in cleanly over imm_anim [0.34..1.00]
        let stage_imm_vis = smoothstep01(1.0 - state.imm_anim / 0.38);
        let imm_content_vis = smoothstep01((state.imm_anim - 0.34) / 0.66);

        // Opaque high-contrast obsidian content surface smoothly clears out as Immersive opens
        let stage_bg_a = stage_imm_vis * shell_alpha;
        if stage_bg_a > 0.01 {
            let mut bg = pal.frame_bg;
            bg.a *= stage_bg_a;
            gpu.fill_squircle(frame_rect, 20.0, bg);
        }

        // Clip inside .page-frame cleanly via auto-reapplied D2D clip stack
        gpu.push_clip(frame_rect);

        // Main Stage (Home / Discover / Search / Library / Detail / Settings)
        // with smooth GPU-snapshot bidirectional page transitions (Forward / Back / Tab)!
        if stage_imm_vis > 0.005 {
            let pt = state.page_trans_anim.clamp(0.0, 1.0);
            let imm_push_y = (1.0 - stage_imm_vis) * 14.0;

            if pt < 0.995 {
                // Departing page snapshot fades cleanly over pt [0.0..0.44] (zero overlap with incoming!)
                let out_a = smoothstep01(1.0 - pt / 0.44) * stage_imm_vis * shell_alpha;
                if out_a > 0.01 {
                    let (sc, dx, dy) = match state.page_trans_dir {
                        PageTransitionDir::Forward => (1.0 - 0.03 * pt, -14.0 * pt, imm_push_y),
                        PageTransitionDir::Back => (1.0 - 0.02 * pt, 34.0 * pt, 4.0 * pt + imm_push_y),
                        PageTransitionDir::Tab => (1.0, 0.0, -8.0 * pt + imm_push_y),
                    };
                    gpu.draw_stage_snapshot(frame_rect, out_a, sc, dx, dy);
                }

                // Incoming page enters cleanly over pt [0.28..1.00]
                let in_a = smoothstep01((pt - 0.28) / 0.72) * stage_imm_vis * shell_alpha;
                // Always pre-compute Detail hero rect on frame 0 so ArtworkFlight knows exact target!
                if state.active_view == ActiveView::Detail {
                    let base_y = frame_rect.y + 26.0 + if !state.nav_history.is_empty() { 34.0 } else { 0.0 } - state.page_scroll.pos;
                    state.rect_detail_hero = Some(RectF::new(frame_rect.x + 30.0, base_y, 210.0, 210.0));
                }
                if in_a > 0.01 {
                    let (dx, dy) = match state.page_trans_dir {
                        PageTransitionDir::Forward => ((1.0 - in_a) * 18.0, (1.0 - in_a) * 8.0 + imm_push_y),
                        PageTransitionDir::Back => (-(1.0 - in_a) * 18.0, imm_push_y),
                        PageTransitionDir::Tab => (0.0, (1.0 - in_a) * 10.0 + imm_push_y),
                    };
                    let shifted = RectF::new(frame_rect.x + dx, frame_rect.y + dy, frame_rect.w, frame_rect.h);
                    render_main_stage(gpu, state, pal.scaled(in_a), shifted, &mut frame);
                }
            } else {
                let stage_a = stage_imm_vis * shell_alpha;
                let shifted = RectF::new(frame_rect.x, frame_rect.y + imm_push_y, frame_rect.w, frame_rect.h);
                render_main_stage(gpu, state, pal.scaled(stage_a), shifted, &mut frame);
            }

            // Back button (floating top-left of .page-frame)
            let back_a = stage_imm_vis * shell_alpha;
            if !state.nav_history.is_empty() && back_a > 0.05 {
                let bp = pal.scaled(back_a);
                let br = RectF::new(frame_rect.x + 22.0, frame_rect.y + 18.0, 34.0, 34.0);
                let hov = br.contains(mx, my);
                gpu.fill_squircle(
                    br,
                    17.0,
                    if hov { bp.card_hover } else { bp.card_bg },
                );
                gpu.stroke_squircle(br, 17.0, bp.border_bright, 1.0);
                gpu.begin_d2d();
                gpu.set_brush(bp.text_primary);
                draw_icon(
                    &gpu.dc,
                    &gpu.d2d_factory,
                    &gpu.round_stroke,
                    Icon::Back,
                    br.x + 17.0,
                    br.y + 17.0,
                    15.0,
                    &gpu.brush.clone().into(),
                );
                frame.push_hit(br, UiAction::Back, true);
            }
        }

        // Immersive Lyrics & Queue Overlay (inside .page-frame, staggered cleanly after Main Stage exits!)
        if state.imm_anim > 0.005 {
            render_immersive_overlay(
                gpu,
                state,
                pal,
                frame_rect,
                imm_content_vis * shell_alpha,
                &mut frame,
            );
        }

        gpu.pop_clip();

        // Crisp 1px border around .page-frame
        let mut fb = pal.frame_border;
        fb.a *= shell_alpha;
        gpu.stroke_squircle(frame_rect, 20.0, fb, 1.0);

        // ---- TRUE OPTICAL LIQUID GLASS PASS ----
        // Capture live rendered frame (scrolling cards / lyrics / aurora!) & blur at half-res!
        gpu.capture_and_blur_backdrop();

        // 1. Bottom-left Optical Liquid Glass User Pill (Sidebar)
        if shell_alpha > 0.15 {
            render_sidebar_user_pill(gpu, state, shell_pal, sb_rect, &mut frame);
        }

        // 2. Immersive Floating Liquid Glass Top Pills (ONLY after Main Stage has exited -> zero overlap!)
        if imm_content_vis * shell_alpha > 0.08 {
            render_immersive_glass_chrome(
                gpu,
                state,
                pal.scaled(imm_content_vis * shell_alpha),
                frame_rect,
                &mut frame,
            );
        }

        // 3. Centered Floating Optical Liquid Glass Playbar Capsule (880x70, refracting live scrolling cards!)
        if shell_alpha > 0.15 {
            render_playbar_capsule(gpu, state, shell_pal, frame_rect, &mut frame);
        }
    }

    // ---- LAYER 2: Edge-to-Edge Full-Screen Cinema Mode Overlay ----
    if state.cinema_anim > 0.005 {
        render_cinema_overlay(gpu, state, pal, w, h, &mut frame);
    }

    // ---- LAYER 3: 1:1 Shared-Element FLIP Flying Artwork ----
    render_artwork_flight(gpu, state, pal);

    // ---- LAYER 3.5: True Frosted Optical Liquid Glass Floating Menus & Modals ----
    if state.track_menu.is_some()
        || state.create_playlist_modal.is_some()
        || state.spotify_device_menu_open
        || state.lyrics_source_menu.is_some()
        || state.translation_source_menu.is_some()
    {
        gpu.capture_and_blur_backdrop();
    }
    if state.track_menu.is_some() {
        render_track_context_menu(gpu, state, pal, w, h, &mut frame);
    }
    if state.create_playlist_modal.is_some() {
        render_create_playlist_modal(gpu, state, pal, w, h, &mut frame);
    }
    if state.spotify_device_menu_open {
        render_spotify_device_menu(gpu, state, pal, w, h, &mut frame);
    }
    if state.lyrics_source_menu.is_some() {
        render_lyrics_source_menu(gpu, state, pal, w, h, &mut frame);
    }
    if state.translation_source_menu.is_some() {
        render_translation_source_menu(gpu, state, pal, w, h, &mut frame);
    }

    // ---- LAYER 4: Toast Notification ----
    if let Some((ref msg, is_err, started, until)) = state.toast {
        let now = Instant::now();
        let enter = crate::physics::nyx_spring(now.duration_since(started).as_secs_f32() / 0.28);
        let exit = (until.saturating_duration_since(now).as_secs_f32() / 0.28).clamp(0.0, 1.0);
        let op = enter.min(exit);
        let tr = RectF::new(w - 310.0, 54.0 + (1.0 - enter) * -10.0, 286.0, 40.0);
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

    // Subtle 1px outer window squircle hairline
    if !is_maximized {
        gpu.stroke_squircle(
            RectF::new(0.5, 0.5, w - 1.0, h - 1.0),
            win_r,
            color_rgba(if pal.is_light { 0x0f172a } else { 0xffffff }, if pal.is_light { 0.12 } else { 0.14 }),
            1.0,
        );
    }

    frame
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
