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
    ToggleSoundCheck,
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
            gpu.upload_art_rgba(item.url, item.width, item.height, &item.rgba);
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

fn render_topbar(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    w: f32,
    frame: &mut UiFrame,
    alpha: f32,
) {
    let mx = state.mouse_x;
    let my = state.mouse_y;

    // Window drag caption region (between sidebar and right window buttons)
    let drag_r = RectF::new(SIDEBAR_W, 0.0, (w - SIDEBAR_W - 140.0).max(100.0), TOPBAR_H);
    frame.drag_caption_rect = drag_r;

    // Centered Now Playing title
    if let Some(ref np) = state.snap.now_playing {
        if !np.title.is_empty() {
            let mut tc = pal.text_primary;
            tc.a *= alpha;
            gpu.draw_text(
                &np.title,
                RectF::new(SIDEBAR_W + 40.0, 0.0, (w - SIDEBAR_W - 220.0).max(120.0), TOPBAR_H),
                12.5,
                600,
                tc,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
        }
    }

    // Audio quality waveform icon + Min / Max / Close buttons
    let mut rx = w - 12.0;
    let btns = [
        (Icon::WinClose, UiAction::WinClose, true),
        (Icon::WinMax, UiAction::WinMax, false),
        (Icon::WinMin, UiAction::WinMin, false),
    ];
    for (ic, act, is_close) in btns {
        rx -= 32.0;
        let br = RectF::new(rx, 8.0, 30.0, 28.0);
        let hov = br.contains(mx, my);
        if hov {
            gpu.fill_squircle(
                br,
                8.0,
                if is_close { color_rgba(0xe81123, 0.95) } else { pal.hover_wash },
            );
        }
        let mut ic_c = if hov && is_close {
            color_rgba(0xffffff, 1.0)
        } else {
            pal.text_secondary
        };
        ic_c.a *= alpha;
        gpu.set_brush(ic_c);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            ic,
            br.x + 15.0,
            br.y + 14.0,
            13.0,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(br, act, true);
        rx -= 4.0;
    }

    // Platform-aware topbar status pill:
    // - Spotify: clickable Spotify Connect Device Switcher pill
    // - Apple Music: live Lossless / Hi-Res / AAC audio quality badge + waveform icon
    if state.active_platform == ActivePlatform::Spotify {
        if spotify_api::is_authorized() {
            let soloist_ready = matches!(state.soloist_status, SoloistStatus::Ready);
            let soloist_pair = matches!(state.soloist_status, SoloistStatus::WaitingPair);
            let soloist_busy = matches!(
                state.soloist_status,
                SoloistStatus::Downloading | SoloistStatus::Starting
            );
            let embedded_ready = matches!(state.sp_engine_status, EmbeddedPlayerStatus::Connected(_));
            let embedded_busy = matches!(
                state.sp_engine_status,
                EmbeddedPlayerStatus::Authorizing | EmbeddedPlayerStatus::Connecting
            );
            let sp_q_short =
                spotify_soloist::quality_short_label(&state.settings.spotify_audio_quality);
            let dev_name: String = if soloist_ready {
                format!("Nyx Soloist · {sp_q_short}")
            } else if soloist_pair {
                "待配對 Nyx Soloist".to_string()
            } else if soloist_busy {
                "啟動 Soloist…".to_string()
            } else {
                state
                    .spotify_active_device
                    .as_ref()
                    .map(|d| d.name.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(if embedded_ready {
                        "Nyx (PC) 就緒"
                    } else if embedded_busy {
                        "連線中…"
                    } else {
                        "選擇播放裝置"
                    })
                    .to_string()
            };
            let pill_txt = format!("{dev_name} ▾");
            let pw = (pill_txt.chars().count() as f32 * 7.6 + 34.0).clamp(112.0, 224.0);
            let pr = RectF::new(rx - pw - 6.0, 10.0, pw, 24.0);
            let hov = pr.contains(mx, my) || state.spotify_device_menu_open;
            let bg = if hov {
                color_rgba(SPOTIFY_GREEN, if pal.is_light { 0.22 } else { 0.30 } * alpha)
            } else {
                color_rgba(SPOTIFY_GREEN, if pal.is_light { 0.13 } else { 0.18 } * alpha)
            };
            gpu.fill_squircle(pr, 12.0, bg);
            gpu.stroke_squircle(
                pr,
                12.0,
                color_rgba(SPOTIFY_GREEN, if hov { 0.72 } else { 0.42 } * alpha),
                1.0,
            );
            let dot_col = if soloist_ready || state.spotify_active_device.is_some() || embedded_ready {
                color_rgba(SPOTIFY_GREEN, alpha)
            } else if soloist_pair || soloist_busy || embedded_busy {
                color_rgba(0xf59e0b, alpha)
            } else {
                pal.text_muted
            };
            gpu.fill_squircle(RectF::new(pr.x + 10.0, pr.y + 8.5, 7.0, 7.0), 3.5, dot_col);
            let mut tc = if pal.is_light {
                color_rgba(0x0d5c2b, alpha)
            } else {
                color_rgba(0xbef7cf, alpha)
            };
            tc.a = alpha;
            gpu.draw_text(
                &pill_txt,
                RectF::new(pr.x + 22.0, pr.y, pr.w - 30.0, pr.h),
                11.0,
                600,
                tc,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            frame.push_hit(pr, UiAction::ToggleSpotifyDeviceMenu, true);
            rx = pr.x - 6.0;
        }
    } else if state.snap.connected && state.snap.now_playing.is_some() {
        rx -= 30.0;
        let mut ac = pal.accent_ink;
        ac.a *= alpha;
        gpu.set_brush(ac);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            Icon::Waveform,
            rx + 14.0,
            22.0,
            15.0,
            &gpu.brush.clone().into(),
        );
        let q_badge = if let Some(ref fmt) = state.snap.audio_format {
            if let (Some(bd), Some(sr)) = (state.snap.bit_depth, state.snap.sample_rate) {
                let khz = (sr as f32) / 1000.0;
                if (khz - khz.round()).abs() < 0.05 {
                    format!("{fmt} {bd}b/{:.0}k", khz)
                } else {
                    format!("{fmt} {bd}b/{khz:.1}k")
                }
            } else {
                fmt.clone()
            }
        } else {
            match state.settings.audio_quality.as_str() {
                "aac" => "AAC".to_string(),
                "lossless" => "ALAC".to_string(),
                "atmos" => "Atmos".to_string(),
                _ => "Hi-Res".to_string(),
            }
        };
        if !q_badge.is_empty() {
            let bw = (q_badge.chars().count() as f32 * 6.8 + 16.0).clamp(42.0, 126.0);
            let br = RectF::new(rx - bw - 4.0, 12.0, bw, 20.0);
            let mut bg = pal.accent_soft;
            bg.a *= alpha;
            gpu.fill_squircle(br, 6.0, bg);
            gpu.draw_text(
                &q_badge,
                br,
                10.5,
                600,
                ac,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                true,
            );
            rx = br.x - 6.0;
        }
    }

    // Optional glowing Topbar Update Pill (only visible when a newer GitHub Release exists or is downloading!)
    match &state.update_status {
        UpdateStatus::Available(info) => {
            let txt = format!("↑ 更新 v{}", info.version);
            let pw = (txt.chars().count() as f32 * 7.8 + 20.0).clamp(96.0, 148.0);
            let pr = RectF::new(rx - pw - 6.0, 10.0, pw, 24.0);
            let hov = pr.contains(mx, my);
            let mut bg = pal.accent_soft;
            bg.a = (if hov { 0.36 } else { 0.24 }) * alpha;
            let mut bd = pal.accent_ink;
            bd.a = (if hov { 0.85 } else { 0.55 }) * alpha;
            gpu.fill_squircle(pr, 12.0, bg);
            gpu.stroke_squircle(pr, 12.0, bd, 1.0);
            let mut tc = pal.accent_ink;
            tc.a *= alpha;
            gpu.draw_text(
                &txt,
                pr,
                11.0,
                700,
                tc,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(pr, UiAction::Nav(ActiveView::Settings), true);
        }
        UpdateStatus::Downloading(_, frac) => {
            let txt = format!("下載更新 {:.0}%", (frac * 100.0).clamp(0.0, 100.0));
            let pw = 104.0f32;
            let pr = RectF::new(rx - pw - 6.0, 10.0, pw, 24.0);
            let mut bg = pal.accent_soft;
            bg.a = 0.28 * alpha;
            gpu.fill_squircle(pr, 12.0, bg);
            let mut tc = pal.accent_ink;
            tc.a *= alpha;
            gpu.draw_text(
                &txt,
                pr,
                11.0,
                600,
                tc,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                true,
            );
            frame.push_hit(pr, UiAction::Nav(ActiveView::Settings), true);
        }
        _ => {}
    }
}

fn render_sidebar_content(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    sb: RectF,
    frame: &mut UiFrame,
    alpha: f32,
) {
    let mx = state.mouse_x;
    let my = state.mouse_y;

    // Brand Logo + "Nyx"
    let mut bc = pal.accent_ink;
    bc.a *= alpha;
    gpu.set_brush(bc);
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        Icon::BrandLogo,
        28.0,
        24.0,
        22.0,
        &gpu.brush.clone().into(),
    );
    let mut tc = pal.text_primary;
    tc.a *= alpha;
    gpu.draw_text(
        "Nyx",
        RectF::new(46.0, 8.0, 120.0, 32.0),
        17.5,
        700,
        tc,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );

    // Dual-Platform Segmented Switcher (`Apple Music` | `Spotify`)
    let sw_r = RectF::new(14.0, 46.0, sb.w - 28.0, 32.0);
    gpu.fill_squircle(sw_r, 10.0, pal.input_bg);
    gpu.stroke_squircle(sw_r, 10.0, pal.border_subtle, 1.0);
    let seg_w = (sw_r.w - 6.0) * 0.5;
    let seg_h = sw_r.h - 6.0;
    let segs = [
        (
            RectF::new(sw_r.x + 3.0, sw_r.y + 3.0, seg_w, seg_h),
            ActivePlatform::AppleMusic,
            "Apple",
            APPLE_RED,
        ),
        (
            RectF::new(sw_r.x + 3.0 + seg_w, sw_r.y + 3.0, seg_w, seg_h),
            ActivePlatform::Spotify,
            "Spotify",
            SPOTIFY_GREEN,
        ),
    ];
    for (sr, plat, lbl, brand_hex) in segs {
        let active = state.active_platform == plat;
        let hov = sr.contains(mx, my);
        if active {
            gpu.fill_squircle(
                sr,
                7.5,
                color_rgba(
                    brand_hex,
                    if pal.is_light { 0.16 } else { 0.24 } * alpha,
                ),
            );
            gpu.stroke_squircle(sr, 7.5, color_rgba(brand_hex, 0.52 * alpha), 1.0);
        } else if hov {
            gpu.fill_squircle(sr, 7.5, pal.hover_wash);
        }
        let dot_a = if active { 0.96 } else if hov { 0.72 } else { 0.42 };
        gpu.fill_squircle(
            RectF::new(sr.x + 12.0, sr.y + (sr.h - 6.5) * 0.5, 6.5, 6.5),
            3.25,
            color_rgba(brand_hex, dot_a * alpha),
        );
        gpu.draw_text(
            lbl,
            RectF::new(sr.x + 22.0, sr.y, sr.w - 26.0, sr.h),
            12.0,
            if active { 700 } else { 500 },
            if active { pal.text_primary } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        frame.push_hit(sr, UiAction::SwitchPlatform(plat), true);
    }

    // Search Input Pill
    let search_r = RectF::new(14.0, 86.0, sb.w - 28.0, 34.0);
    let focused = state.focused_input == InputField::Search;
    gpu.fill_squircle(search_r, 10.0, pal.input_bg);
    gpu.stroke_squircle(
        search_r,
        10.0,
        if focused { pal.accent_ink } else { pal.border_subtle },
        if focused { 1.4 } else { 1.0 },
    );
    gpu.set_brush(pal.text_muted);
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        Icon::Search,
        search_r.x + 16.0,
        search_r.y + 17.0,
        14.0,
        &gpu.brush.clone().into(),
    );
    let text_r = RectF::new(search_r.x + 30.0, search_r.y, search_r.w - 38.0, search_r.h);
    let sel_id = fnv1a64("input:search", 1, 0);
    if focused && state.input_all_selected && !state.search_query.is_empty() {
        let mut hl = pal.accent_solid;
        hl.a = if pal.is_light { 0.30 } else { 0.44 };
        let len_u16 = state.search_query.encode_utf16().count();
        gpu.draw_text_selection_highlight(
            &state.search_query,
            text_r,
            12.5,
            400,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            0,
            len_u16,
            hl,
        );
    } else if let Some(ref sel) = state.text_selection {
        if sel.id == sel_id && sel.anchor != sel.caret && !state.search_query.is_empty() {
            let mut hl = pal.accent_solid;
            hl.a = if pal.is_light { 0.30 } else { 0.44 };
            gpu.draw_text_selection_highlight(
                &state.search_query,
                text_r,
                12.5,
                400,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                sel.anchor,
                sel.caret,
                hl,
            );
        }
    }
    let search_disp = if state.search_query.is_empty() {
        if focused { "" } else { "搜尋歌曲、藝人、專輯…" }
    } else {
        state.search_query.as_str()
    };
    gpu.draw_text(
        search_disp,
        text_r,
        12.5,
        400,
        if state.search_query.is_empty() { pal.text_muted } else { pal.text_primary },
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    if focused && !state.input_all_selected {
        let end_u16 = state.search_query.encode_utf16().count();
        gpu.draw_text_caret(
            &state.search_query,
            text_r,
            12.5,
            400,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            end_u16,
            pal.accent_ink,
        );
    }
    frame.push_hit(search_r, UiAction::FocusInput(InputField::Search), true);
    frame.push_selectable(
        sel_id,
        text_r,
        &state.search_query,
        12.5,
        400,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        true,
    );

    // Scrollable Sidebar Nav + Playlists area (stops cleanly above bottom User Pill)
    let list_r = RectF::new(0.0, 128.0, sb.w, (sb.h - 202.0).max(80.0));
    frame.sidebar_scroll_rect = list_r;

    gpu.push_clip(list_r);

    let mut y = list_r.y - state.sidebar_scroll.pos;
    let nav_items: &[(Option<&str>, &[(Icon, &str, ActiveView)])] = &[
        (
            None,
            &[
                (Icon::Home, "首頁", ActiveView::Home),
                (Icon::Discover, "新發現與排行", ActiveView::Discover),
                (Icon::Search, "搜尋結果", ActiveView::Search),
            ],
        ),
        (
            Some("資料庫"),
            &[
                (Icon::Albums, "專輯", ActiveView::Albums),
                (Icon::Songs, "歌曲", ActiveView::Songs),
                (Icon::Recent, "最近播放", ActiveView::Recent),
            ],
        ),
        (
            Some("自訂"),
            &[(Icon::Settings, "外觀與設定", ActiveView::Settings)],
        ),
    ];

    for (sec_label, items) in nav_items {
        if let Some(lbl) = sec_label {
            y += 10.0;
            gpu.draw_text(
                lbl,
                RectF::new(22.0, y, sb.w - 36.0, 20.0),
                11.0,
                700,
                pal.text_muted,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            y += 22.0;
        }
        for &(icon, label, view) in *items {
            let row = RectF::new(12.0, y, sb.w - 24.0, 34.0);
            let is_act = state.active_view == view && !state.immersive_open;
            let hov = list_r.contains(mx, my) && row.contains(mx, my);
            if is_act {
                gpu.fill_squircle(
                    row,
                    10.0,
                    if pal.is_light { color_rgba(0xffffff, 0.90) } else { pal.accent_soft },
                );
            } else if hov {
                gpu.fill_squircle(row, 10.0, pal.hover_wash);
            }
            gpu.set_brush(if is_act { pal.accent_ink } else { pal.accent_ink });
            let ic_col = if is_act {
                if pal.is_light { pal.accent_ink } else { pal.text_primary }
            } else {
                pal.accent_ink
            };
            gpu.set_brush(ic_col);
            draw_icon(
                &gpu.dc,
                &gpu.d2d_factory,
                &gpu.round_stroke,
                icon,
                row.x + 19.0,
                row.y + 17.0,
                16.0,
                &gpu.brush.clone().into(),
            );
            gpu.draw_text(
                label,
                RectF::new(row.x + 36.0, row.y, row.w - 44.0, row.h),
                13.5,
                if is_act { 600 } else { 500 },
                if is_act { pal.text_primary } else { pal.text_secondary },
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            if row.bottom() >= list_r.y && row.y <= list_r.bottom() {
                frame.push_hit(row, UiAction::Nav(view), true);
            }
            y += 38.0;
        }
    }

    // Playlists section (always visible with '+' quick create button)
    y += 10.0;
    gpu.draw_text(
        "播放列表",
        RectF::new(22.0, y, sb.w - 64.0, 20.0),
        11.0,
        700,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    if state.active_platform != ActivePlatform::Spotify {
        let add_pl_r = RectF::new(sb.w - 34.0, y - 1.0, 22.0, 22.0);
        if add_pl_r.bottom() >= list_r.y && add_pl_r.y <= list_r.bottom() {
            let add_hov = list_r.contains(mx, my) && add_pl_r.contains(mx, my);
            if add_hov {
                gpu.fill_squircle(add_pl_r, 6.0, pal.hover_wash);
            }
            gpu.set_brush(if add_hov { pal.text_primary } else { pal.text_muted });
            draw_icon(
                &gpu.dc,
                &gpu.d2d_factory,
                &gpu.round_stroke,
                Icon::Plus,
                add_pl_r.x + 11.0,
                add_pl_r.y + 11.0,
                13.0,
                &gpu.brush.clone().into(),
            );
            frame.push_hit(add_pl_r, UiAction::OpenCreatePlaylistModal(None), true);
        }
    }
    y += 22.0;

    if !state.playlists.is_empty() {
        let pls = state.playlists.clone();
        for pl in pls.iter() {
            let row = RectF::new(12.0, y, sb.w - 24.0, 34.0);
            if row.bottom() >= list_r.y && row.y <= list_r.bottom() {
                let hov = list_r.contains(mx, my) && row.contains(mx, my);
                if hov {
                    gpu.fill_squircle(row, 10.0, pal.hover_wash);
                }
                if !pl.artwork.is_empty() {
                    state.ensure_art_loaded(&pl.artwork);
                }
                let art_r = RectF::new(row.x + 8.0, row.y + 6.0, 22.0, 22.0);
                let sb_key = format!("sb:{}", pl.id);
                state.card_rects.insert(sb_key.clone(), art_r);
                let hide_sb_art = state
                    .artwork_flight
                    .as_ref()
                    .is_some_and(|f| matches!(&f.target, FlightTarget::Card(k) if k == &sb_key));
                if !hide_sb_art {
                    gpu.draw_squircle_artwork(art_r, 5.0, &pl.artwork, pal.card_bg, pal.alpha);
                }
                gpu.draw_text(
                    &pl.name,
                    RectF::new(row.x + 38.0, row.y, row.w - 46.0, row.h),
                    13.0,
                    500,
                    pal.text_secondary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                frame.push_hit(
                    row,
                    UiAction::OpenCollection(pl.clone(), Some(sb_key)),
                    true,
                );
            }
            y += 36.0;
        }
    }

    let content_h = (y + state.sidebar_scroll.pos) - list_r.y;
    state.sidebar_scroll_max = (content_h - list_r.h).max(0.0);

    gpu.pop_clip();
}

fn render_sidebar_user_pill(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    sb: RectF,
    frame: &mut UiFrame,
) {
    let pill = RectF::new(12.0, sb.h - 58.0, sb.w - 24.0, 46.0);
    let hov = pill.contains(state.mouse_x, state.mouse_y);

    // Shadow + True Optical Liquid Glass!
    gpu.draw_directional_shadow(pill, 14.0, 0.55, pal.is_light, None, 0.72);
    gpu.draw_liquid_glass(GlassParams {
        rect: pill,
        radius: 14.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.52 } else { 0.62 },
        refraction_px: 10.0,
        dispersion_px: 1.4,
        accent_rgb: pal.accent_solid_rgb,
        accent_mix: 0.25,
        extra_glow: if hov { 0.8 } else { 0.0 },
    });

    let (label, avatar_src, plat_dot) = if state.active_platform == ActivePlatform::Spotify {
        let sp = spotify_api::get_auth_snapshot();
        if spotify_api::is_authorized() {
            let nm = if !sp.user_name.is_empty() {
                sp.user_name
            } else {
                "Spotify".to_string()
            };
            (nm, sp.user_avatar, SPOTIFY_GREEN)
        } else {
            ("連結 Spotify".to_string(), String::new(), SPOTIFY_GREEN)
        }
    } else {
        let auth = am_api::get_auth_snapshot();
        if !am_api::is_authorized() {
            ("登入 Apple Music".to_string(), String::new(), APPLE_RED)
        } else {
            let nm = if !state.settings.display_name.trim().is_empty() {
                state.settings.display_name.trim().to_string()
            } else if !auth.user_name.is_empty() {
                auth.user_name.clone()
            } else {
                "Apple Music".to_string()
            };
            let av = if !state.settings.avatar_url.trim().is_empty() {
                state.settings.avatar_url.trim().to_string()
            } else {
                auth.user_avatar.clone()
            };
            (nm, av, APPLE_RED)
        }
    };
    if !avatar_src.is_empty() {
        state.ensure_art_loaded(&avatar_src);
    }

    let av_r = RectF::new(pill.x + 10.0, pill.y + 8.0, 30.0, 30.0);
    if !avatar_src.is_empty() && gpu.art_bitmaps.contains_key(&avatar_src) {
        gpu.draw_squircle_artwork(av_r, 15.0, &avatar_src, pal.card_bg, 1.0);
    } else {
        gpu.fill_squircle(av_r, 15.0, pal.card_hover);
        let init = label.chars().next().unwrap_or('N').to_string();
        gpu.draw_text(
            &init,
            av_r,
            13.0,
            700,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
    }
    gpu.stroke_squircle(av_r, 15.0, pal.border_bright, 1.0);
    // Tiny platform status badge on avatar corner
    let dot_r = RectF::new(av_r.right() - 8.0, av_r.bottom() - 8.0, 9.0, 9.0);
    gpu.fill_squircle(dot_r, 4.5, color_rgba(plat_dot, 1.0));
    gpu.stroke_squircle(
        dot_r,
        4.5,
        color_rgba(if pal.is_light { 0xffffff } else { 0x101016 }, 0.95),
        1.4,
    );
    gpu.draw_text(
        &label,
        RectF::new(av_r.right() + 10.0, pill.y, pill.w - 58.0, pill.h),
        13.5,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    frame.push_hit(pill, UiAction::Nav(ActiveView::Settings), true);
}

// ---- Main Stage Views (Home / Discover / Search / Albums / Songs / Recent / Detail / Settings) ----

fn render_main_stage(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    stage: RectF,
    frame: &mut UiFrame,
) {
    let pad_x = 30.0;
    let content_w = (stage.w - pad_x * 2.0).max(200.0);
    let mut y = stage.y + 26.0 - state.page_scroll.pos;
    if !state.nav_history.is_empty() {
        y += 34.0;
    }

    if state.active_platform == ActivePlatform::AppleMusic
        && !am_api::is_authorized()
        && state.active_view != ActiveView::Settings
    {
        render_apple_login_stage(gpu, state, pal, stage, frame);
        state.page_scroll_max = 0.0;
        return;
    }

    if state.active_platform == ActivePlatform::Spotify
        && !spotify_api::is_authorized()
        && state.active_view != ActiveView::Settings
    {
        render_spotify_login_stage(gpu, state, pal, stage, frame);
        state.page_scroll_max = 0.0;
        return;
    }

    match state.active_view {
        ActiveView::Home => {
            if let Some(ref msg) = state.loading_text {
                gpu.draw_text(
                    msg,
                    RectF::new(stage.x + pad_x, y, content_w, 32.0),
                    15.0,
                    500,
                    pal.text_secondary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                y += 42.0;
            } else if state.active_platform == ActivePlatform::Spotify && state.shelves.is_empty() {
                let cw = content_w.min(560.0);
                let ch = 252.0f32;
                let cx = stage.x + (stage.w - cw) * 0.5;
                let cy = (stage.y + ((stage.h - 110.0 - ch) * 0.44).max(28.0)).max(stage.y + 28.0);
                let cr = RectF::new(cx, cy, cw, ch);
                gpu.fill_squircle(cr, 18.0, pal.card_bg);
                gpu.stroke_squircle(cr, 18.0, color_rgba(SPOTIFY_GREEN, 0.36 * pal.alpha), 1.0);
                gpu.draw_text(
                    "無法載入 Spotify 曲庫",
                    RectF::new(cr.x + 24.0, cr.y + 22.0, cr.w - 48.0, 28.0),
                    19.0,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                let detail_msg = state
                    .spotify_error
                    .as_deref()
                    .unwrap_or("Spotify 原生連線尚未就緒或未回傳曲庫。請點選「重新整理」或重新登入 Spotify 帳戶。");
                gpu.draw_text(
                    detail_msg,
                    RectF::new(cr.x + 24.0, cr.y + 58.0, cr.w - 48.0, 114.0),
                    12.5,
                    400,
                    pal.text_secondary,
                    true,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                let b_retry = RectF::new(cr.x + 24.0, cr.bottom() - 56.0, 112.0, 36.0);
                let b_out = RectF::new(b_retry.right() + 10.0, cr.bottom() - 56.0, 144.0, 36.0);
                gpu.fill_squircle(b_retry, 10.0, color_rgba(SPOTIFY_GREEN, pal.alpha));
                gpu.draw_text(
                    "重新整理",
                    b_retry,
                    12.5,
                    700,
                    color_rgba(0x08170d, pal.alpha),
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    false,
                );
                frame.push_hit(b_retry, UiAction::RefreshSpotifyHome, true);

                gpu.fill_squircle(b_out, 10.0, pal.input_bg);
                gpu.stroke_squircle(b_out, 10.0, pal.border_bright, 1.0);
                gpu.draw_text(
                    "登出並更換帳戶",
                    b_out,
                    12.5,
                    600,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    false,
                );
                frame.push_hit(b_out, UiAction::LogoutSpotify, true);
                y = cr.bottom() + 24.0;
            }
            let shelves = state.shelves.clone();
            for (si, shelf) in shelves.iter().enumerate() {
                if y + 40.0 >= stage.y && y <= stage.bottom() {
                    gpu.draw_text(
                        &shelf.title,
                        RectF::new(stage.x + pad_x, y, content_w, 28.0),
                        19.0,
                        700,
                        pal.text_primary,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                }
                y += 36.0;
                y = render_card_grid(
                    gpu,
                    state,
                    pal,
                    &format!("home-{si}"),
                    &shelf.items,
                    stage.x + pad_x,
                    y,
                    content_w,
                    stage,
                    frame,
                );
                y += 22.0;
            }
        }
        ActiveView::Discover => {
            gpu.draw_text(
                "新發現與排行",
                RectF::new(stage.x + pad_x, y, content_w, 34.0),
                24.0,
                700,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            y += 48.0;
            let albums = state.top_albums.clone();
            if !albums.is_empty() {
                gpu.draw_text(
                    "熱門專輯",
                    RectF::new(stage.x + pad_x, y, content_w, 26.0),
                    17.5,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                y += 34.0;
                y = render_card_grid(gpu, state, pal, "disc-al", &albums, stage.x + pad_x, y, content_w, stage, frame);
                y += 22.0;
            }
            let songs = state.top_songs.clone();
            if !songs.is_empty() {
                gpu.draw_text(
                    "熱門單曲",
                    RectF::new(stage.x + pad_x, y, content_w, 26.0),
                    17.5,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                y += 34.0;
                y = render_track_rows(gpu, state, pal, &songs, stage.x + pad_x, y, content_w, stage, frame);
            }
        }
        ActiveView::Search => {
            let heading = if state.search_term_shown.is_empty() {
                "在左側搜尋欄輸入關鍵字後按 Enter".to_string()
            } else {
                format!("「{}」的搜尋結果", state.search_term_shown)
            };
            gpu.draw_text(
                &heading,
                RectF::new(stage.x + pad_x, y, content_w, 34.0),
                22.0,
                700,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            y += 46.0;
            let artists = state.search_artists.clone();
            if !artists.is_empty() {
                gpu.draw_text(
                    "藝人",
                    RectF::new(stage.x + pad_x, y, content_w, 26.0),
                    17.5,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                y += 34.0;
                y = render_artist_cards(gpu, state, pal, &artists, stage.x + pad_x, y, content_w, stage, frame);
                y += 20.0;
            }
            let songs = state.search_songs.clone();
            if !songs.is_empty() {
                gpu.draw_text(
                    "歌曲",
                    RectF::new(stage.x + pad_x, y, content_w, 26.0),
                    17.5,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                y += 34.0;
                y = render_track_rows(gpu, state, pal, &songs, stage.x + pad_x, y, content_w, stage, frame);
                y += 24.0;
            }
            let albums = state.search_albums.clone();
            if !albums.is_empty() {
                gpu.draw_text(
                    "專輯",
                    RectF::new(stage.x + pad_x, y, content_w, 26.0),
                    17.5,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                y += 34.0;
                y = render_card_grid(gpu, state, pal, "srch-al", &albums, stage.x + pad_x, y, content_w, stage, frame);
            }
        }
        ActiveView::Albums => {
            gpu.draw_text(
                "資料庫專輯",
                RectF::new(stage.x + pad_x, y, content_w, 34.0),
                24.0,
                700,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            y += 48.0;
            let albums = state.lib_albums.clone();
            y = render_card_grid(gpu, state, pal, "lib-al", &albums, stage.x + pad_x, y, content_w, stage, frame);
        }
        ActiveView::Songs => {
            gpu.draw_text(
                "資料庫歌曲",
                RectF::new(stage.x + pad_x, y, content_w, 34.0),
                24.0,
                700,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            y += 48.0;
            let songs = state.lib_songs.clone();
            y = render_track_rows(gpu, state, pal, &songs, stage.x + pad_x, y, content_w, stage, frame);
        }
        ActiveView::Recent => {
            gpu.draw_text(
                "最近播放",
                RectF::new(stage.x + pad_x, y, content_w, 34.0),
                24.0,
                700,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            y += 48.0;
            let songs = state.recent_tracks.clone();
            y = render_track_rows(gpu, state, pal, &songs, stage.x + pad_x, y, content_w, stage, frame);
        }
        ActiveView::Detail => {
            if let Some(detail) = state.detail.clone() {
                if !detail.artwork.is_empty() {
                    state.ensure_art_loaded(&detail.artwork);
                }
                let hero_r = RectF::new(stage.x + pad_x, y, 210.0, 210.0);
                state.rect_detail_hero = Some(hero_r);
                let hide_hero = state
                    .artwork_flight
                    .as_ref()
                    .is_some_and(|f| f.target == FlightTarget::DetailHero);
                if !hide_hero {
                    gpu.draw_directional_shadow(hero_r, 16.0, 0.85, pal.is_light, None, pal.alpha);
                    gpu.draw_squircle_artwork(hero_r, 16.0, &detail.artwork, pal.card_bg, pal.alpha);
                }

                let tx = hero_r.right() + 28.0;
                let tw = (stage.right() - pad_x - tx).max(160.0);
                let det_title_r = RectF::new(tx, y + 66.0, tw, 40.0);
                draw_selectable_text(
                    gpu,
                    state,
                    pal,
                    frame,
                    "detail:title",
                    &detail.name,
                    det_title_r,
                    28.0,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                if !detail.subtitle.is_empty() {
                    let sub_r = RectF::new(tx, y + 110.0, tw.min(340.0), 24.0);
                    let sub_hov = stage.contains(state.mouse_x, state.mouse_y) && sub_r.contains(state.mouse_x, state.mouse_y);
                    let is_album_artist = detail.col_type.contains("album");
                    draw_selectable_text(
                        gpu,
                        state,
                        pal,
                        frame,
                        "detail:subtitle",
                        &detail.subtitle,
                        sub_r,
                        15.0,
                        500,
                        if sub_hov && is_album_artist { pal.text_primary } else { pal.accent_ink },
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    );
                    if is_album_artist {
                        frame.push_hit(
                            sub_r,
                            UiAction::OpenArtist {
                                name: detail.subtitle.clone(),
                                id: None,
                            },
                            true,
                        );
                    }
                }

                // Play & Shuffle buttons
                let btn_play = RectF::new(tx, y + 154.0, 120.0, 38.0);
                let btn_shuf = RectF::new(btn_play.right() + 12.0, y + 154.0, 114.0, 38.0);
                gpu.fill_squircle(btn_play, 19.0, pal.accent_solid);
                gpu.set_brush(color_rgba(0xffffff, 1.0));
                draw_icon(
                    &gpu.dc,
                    &gpu.d2d_factory,
                    &gpu.round_stroke,
                    Icon::Play,
                    btn_play.x + 26.0,
                    btn_play.y + 19.0,
                    14.0,
                    &gpu.brush.clone().into(),
                );
                gpu.draw_text(
                    "立即播放",
                    RectF::new(btn_play.x + 38.0, btn_play.y, 74.0, btn_play.h),
                    13.5,
                    600,
                    color_rgba(0xffffff, 1.0),
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                frame.push_hit(
                    btn_play,
                    if detail.id.is_empty() || detail.col_type.starts_with("library-") {
                        UiAction::PlayTrack {
                            tracks: detail.tracks.clone(),
                            idx: 0,
                            shuffle: false,
                        }
                    } else {
                        UiAction::PlayCollection(detail.col_type.clone(), detail.id.clone())
                    },
                    true,
                );

                gpu.fill_squircle(btn_shuf, 19.0, pal.card_bg);
                gpu.stroke_squircle(btn_shuf, 19.0, pal.border_bright, 1.0);
                gpu.set_brush(pal.text_primary);
                draw_icon(
                    &gpu.dc,
                    &gpu.d2d_factory,
                    &gpu.round_stroke,
                    Icon::Shuffle,
                    btn_shuf.x + 24.0,
                    btn_shuf.y + 19.0,
                    14.0,
                    &gpu.brush.clone().into(),
                );
                gpu.draw_text(
                    "隨機播放",
                    RectF::new(btn_shuf.x + 38.0, btn_shuf.y, 68.0, btn_shuf.h),
                    13.5,
                    600,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                frame.push_hit(
                    btn_shuf,
                    UiAction::PlayTrack {
                        tracks: detail.tracks.clone(),
                        idx: 0,
                        shuffle: true,
                    },
                    true,
                );

                if !detail.col_type.starts_with("library-") && !detail.id.is_empty() {
                    let btn_lib = RectF::new(btn_shuf.right() + 12.0, y + 154.0, 118.0, 38.0);
                    let lib_hov = stage.contains(state.mouse_x, state.mouse_y)
                        && btn_lib.contains(state.mouse_x, state.mouse_y);
                    gpu.fill_squircle(btn_lib, 19.0, if lib_hov { pal.card_hover } else { pal.card_bg });
                    gpu.stroke_squircle(btn_lib, 19.0, pal.border_bright, 1.0);
                    gpu.set_brush(pal.accent_ink);
                    draw_icon(
                        &gpu.dc,
                        &gpu.d2d_factory,
                        &gpu.round_stroke,
                        Icon::Plus,
                        btn_lib.x + 22.0,
                        btn_lib.y + 19.0,
                        14.0,
                        &gpu.brush.clone().into(),
                    );
                    gpu.draw_text(
                        "加入資料庫",
                        RectF::new(btn_lib.x + 34.0, btn_lib.y, 76.0, btn_lib.h),
                        13.0,
                        600,
                        pal.text_primary,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                    frame.push_hit(
                        btn_lib,
                        UiAction::AddToLibrary {
                            col_type: detail.col_type.clone(),
                            id: detail.id.clone(),
                            catalog_id: detail.id.clone(),
                            label: detail.name.clone(),
                        },
                        true,
                    );
                }

                y += 238.0;
                if detail.tracks.is_empty() {
                    gpu.draw_text(
                        "正在載入曲目列表…",
                        RectF::new(stage.x + pad_x, y, content_w, 28.0),
                        14.0,
                        400,
                        pal.text_muted,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                    y += 36.0;
                } else {
                    y = render_track_rows(
                        gpu,
                        state,
                        pal,
                        &detail.tracks,
                        stage.x + pad_x,
                        y,
                        content_w,
                        stage,
                        frame,
                    );
                }
            }
        }
        ActiveView::Artist => {
            if let Some(artist) = state.artist_detail.clone() {
                if !artist.artwork.is_empty() {
                    state.ensure_art_loaded(&artist.artwork);
                }
                let av_sz = 176.0f32;
                let av_r = RectF::new(stage.x + pad_x, y, av_sz, av_sz);
                gpu.draw_directional_shadow(av_r, av_sz * 0.5, 0.85, pal.is_light, None, pal.alpha);
                gpu.draw_squircle_artwork(av_r, av_sz * 0.5, &artist.artwork, pal.card_bg, pal.alpha);
                gpu.stroke_squircle(av_r, av_sz * 0.5, pal.border_bright, 1.2);

                let tx = av_r.right() + 28.0;
                let tw = (stage.right() - pad_x - tx).max(180.0);
                let name_r = RectF::new(tx, y + 26.0, tw, 42.0);
                draw_selectable_text(
                    gpu,
                    state,
                    pal,
                    frame,
                    "artist:name",
                    &artist.name,
                    name_r,
                    30.0,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                if !artist.genres.is_empty() {
                    let g_str = artist.genres.join(" · ");
                    gpu.draw_text(
                        &g_str,
                        RectF::new(tx, y + 72.0, tw, 22.0),
                        13.5,
                        500,
                        pal.accent_ink,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                }
                if !artist.bio.is_empty() {
                    let bio_r = RectF::new(tx, y + 96.0, tw, 36.0);
                    draw_selectable_text(
                        gpu,
                        state,
                        pal,
                        frame,
                        "artist:bio",
                        &artist.bio,
                        bio_r,
                        12.0,
                        400,
                        pal.text_secondary,
                        true,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    );
                }

                // Play / Shuffle / Artist Radio buttons
                let mut bx = tx;
                let by = y + 138.0;
                if !artist.top_songs.is_empty() {
                    let btn_play = RectF::new(bx, by, 120.0, 38.0);
                    gpu.fill_squircle(btn_play, 19.0, pal.accent_solid);
                    gpu.set_brush(color_rgba(0xffffff, pal.alpha));
                    draw_icon(
                        &gpu.dc,
                        &gpu.d2d_factory,
                        &gpu.round_stroke,
                        Icon::Play,
                        btn_play.x + 26.0,
                        btn_play.y + 19.0,
                        14.0,
                        &gpu.brush.clone().into(),
                    );
                    gpu.draw_text(
                        "立即播放",
                        RectF::new(btn_play.x + 38.0, btn_play.y, 74.0, btn_play.h),
                        13.5,
                        600,
                        color_rgba(0xffffff, pal.alpha),
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                    frame.push_hit(
                        btn_play,
                        UiAction::PlayTrack {
                            tracks: artist.top_songs.clone(),
                            idx: 0,
                            shuffle: false,
                        },
                        true,
                    );
                    bx = btn_play.right() + 10.0;

                    let btn_shuf = RectF::new(bx, by, 114.0, 38.0);
                    gpu.fill_squircle(btn_shuf, 19.0, pal.card_bg);
                    gpu.stroke_squircle(btn_shuf, 19.0, pal.border_bright, 1.0);
                    gpu.set_brush(pal.text_primary);
                    draw_icon(
                        &gpu.dc,
                        &gpu.d2d_factory,
                        &gpu.round_stroke,
                        Icon::Shuffle,
                        btn_shuf.x + 24.0,
                        btn_shuf.y + 19.0,
                        14.0,
                        &gpu.brush.clone().into(),
                    );
                    gpu.draw_text(
                        "隨機播放",
                        RectF::new(btn_shuf.x + 38.0, btn_shuf.y, 68.0, btn_shuf.h),
                        13.5,
                        600,
                        pal.text_primary,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                    frame.push_hit(
                        btn_shuf,
                        UiAction::PlayTrack {
                            tracks: artist.top_songs.clone(),
                            idx: 0,
                            shuffle: true,
                        },
                        true,
                    );
                    bx = btn_shuf.right() + 10.0;
                }
                if !artist.station_id.is_empty() {
                    let btn_st = RectF::new(bx, by, 114.0, 38.0);
                    gpu.fill_squircle(btn_st, 19.0, pal.card_bg);
                    gpu.stroke_squircle(btn_st, 19.0, pal.border_bright, 1.0);
                    gpu.set_brush(pal.accent_ink);
                    draw_icon(
                        &gpu.dc,
                        &gpu.d2d_factory,
                        &gpu.round_stroke,
                        Icon::Radio,
                        btn_st.x + 24.0,
                        btn_st.y + 19.0,
                        14.0,
                        &gpu.brush.clone().into(),
                    );
                    gpu.draw_text(
                        "藝人電台",
                        RectF::new(btn_st.x + 38.0, btn_st.y, 68.0, btn_st.h),
                        13.5,
                        600,
                        pal.text_primary,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                    frame.push_hit(
                        btn_st,
                        UiAction::PlayCollection("stations".to_string(), artist.station_id.clone()),
                        true,
                    );
                }

                y += av_sz + 32.0;

                if artist.top_songs.is_empty() && artist.albums.is_empty() {
                    gpu.draw_text(
                        "正在載入藝人作品…",
                        RectF::new(stage.x + pad_x, y, content_w, 28.0),
                        14.0,
                        400,
                        pal.text_muted,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                    y += 36.0;
                } else {
                    if !artist.top_songs.is_empty() {
                        gpu.draw_text(
                            "熱門歌曲",
                            RectF::new(stage.x + pad_x, y, content_w, 28.0),
                            19.0,
                            700,
                            pal.text_primary,
                            false,
                            DWRITE_TEXT_ALIGNMENT_LEADING,
                            false,
                        );
                        y += 36.0;
                        y = render_track_rows(
                            gpu,
                            state,
                            pal,
                            &artist.top_songs,
                            stage.x + pad_x,
                            y,
                            content_w,
                            stage,
                            frame,
                        );
                        y += 26.0;
                    }
                    if !artist.albums.is_empty() {
                        gpu.draw_text(
                            "專輯",
                            RectF::new(stage.x + pad_x, y, content_w, 28.0),
                            19.0,
                            700,
                            pal.text_primary,
                            false,
                            DWRITE_TEXT_ALIGNMENT_LEADING,
                            false,
                        );
                        y += 36.0;
                        y = render_card_grid(
                            gpu,
                            state,
                            pal,
                            "art-al",
                            &artist.albums,
                            stage.x + pad_x,
                            y,
                            content_w,
                            stage,
                            frame,
                        );
                        y += 22.0;
                    }
                    if !artist.singles.is_empty() {
                        gpu.draw_text(
                            "單曲與 EP",
                            RectF::new(stage.x + pad_x, y, content_w, 28.0),
                            19.0,
                            700,
                            pal.text_primary,
                            false,
                            DWRITE_TEXT_ALIGNMENT_LEADING,
                            false,
                        );
                        y += 36.0;
                        y = render_card_grid(
                            gpu,
                            state,
                            pal,
                            "art-sg",
                            &artist.singles,
                            stage.x + pad_x,
                            y,
                            content_w,
                            stage,
                            frame,
                        );
                    }
                }
            }
        }
        ActiveView::Settings => {
            y = render_settings_view(gpu, state, pal, stage.x + pad_x, y, content_w, frame);
        }
    }

    let content_total_h = (y + state.page_scroll.pos) - stage.y + 118.0;
    state.page_scroll_max = (content_total_h - stage.h).max(0.0);
}

#[allow(clippy::too_many_arguments)]
fn render_card_grid(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    section_id: &str,
    cards: &[CollectionCard],
    x0: f32,
    y0: f32,
    avail_w: f32,
    clip_stage: RectF,
    frame: &mut UiFrame,
) -> f32 {
    let card_w = 176.0f32;
    let card_h = 224.0f32;
    let gap = 18.0f32;
    let cols = ((avail_w + gap) / (card_w + gap)).floor().max(1.0) as usize;
    let mx = state.mouse_x;
    let my = state.mouse_y;

    for (i, card) in cards.iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let cx = x0 + (col as f32) * (card_w + gap);
        let cy = y0 + (row as f32) * (card_h + gap);
        let cr = RectF::new(cx, cy, card_w, card_h);

        // Viewport culling: skip off-screen cards completely!
        if cr.bottom() < clip_stage.y - 40.0 || cr.y > clip_stage.bottom() + 40.0 {
            continue;
        }

        let hov = clip_stage.contains(mx, my) && cr.contains(mx, my);
        gpu.fill_squircle(cr, 15.0, if hov { pal.card_hover } else { pal.card_bg });
        gpu.stroke_squircle(
            cr,
            15.0,
            if hov { pal.border_bright } else { pal.border_subtle },
            1.0,
        );

        let art_r = RectF::new(cx + 11.0, cy + 11.0, 154.0, 154.0);
        let card_key = format!("{section_id}:{i}");
        state.card_rects.insert(card_key.clone(), art_r);
        if !card.artwork.is_empty() {
            state.ensure_art_loaded(&card.artwork);
        }

        // Pure-D2D downward-offset soft elevation shadow (zero D2D<->D3D11 flush per card!) + Squircle cover
        let hide_card_art = state
            .artwork_flight
            .as_ref()
            .is_some_and(|f| matches!(&f.target, FlightTarget::Card(k) if k == &card_key));
        if !hide_card_art {
            let sh_a = (if pal.is_light {
                if hov { 0.16 } else { 0.10 }
            } else if hov {
                0.42
            } else {
                0.28
            }) * pal.alpha;
            gpu.fill_squircle(
                RectF::new(art_r.x + 2.0, art_r.y + 6.0, art_r.w - 4.0, art_r.h - 2.0),
                10.0,
                color_rgba(0x000000, sh_a),
            );
            gpu.draw_squircle_artwork(art_r, 10.0, &card.artwork, pal.card_hover, pal.alpha);
        }

        // Station `((o)) 電台` badge
        let is_station = card.col_type == "stations" || card.id.starts_with("ra.");
        if is_station {
            let br = RectF::new(art_r.x + 8.0, art_r.y + 8.0, 52.0, 20.0);
            gpu.fill_squircle(br, 10.0, color_rgba(0x10121a, 0.78));
            gpu.stroke_squircle(br, 10.0, color_rgba(0xffffff, 0.18), 0.75);
            gpu.set_brush(color_rgba(0xffffff, 1.0));
            draw_icon(
                &gpu.dc,
                &gpu.d2d_factory,
                &gpu.round_stroke,
                Icon::Radio,
                br.x + 12.0,
                br.y + 10.0,
                11.0,
                &gpu.brush.clone().into(),
            );
            gpu.draw_text(
                "電台",
                RectF::new(br.x + 21.0, br.y, 28.0, br.h),
                10.5,
                600,
                color_rgba(0xffffff, 1.0),
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
        }

        // Card click: Stations start playing immediately; Playlists/Albums open Detail with Continuity FLIP!
        let card_act = if is_station {
            UiAction::PlayCollection("stations".to_string(), card.id.clone())
        } else {
            UiAction::OpenCollection(card.clone(), Some(card_key))
        };
        frame.push_hit(cr, card_act, true);
        if hov {
            let pb = RectF::new(art_r.right() - 46.0, art_r.bottom() - 46.0, 38.0, 38.0);
            gpu.fill_squircle(pb, 19.0, pal.accent_solid);
            gpu.set_brush(color_rgba(0xffffff, 1.0));
            draw_icon(
                &gpu.dc,
                &gpu.d2d_factory,
                &gpu.round_stroke,
                Icon::Play,
                pb.x + 20.0,
                pb.y + 19.0,
                15.0,
                &gpu.brush.clone().into(),
            );
            frame.push_hit(
                pb,
                UiAction::PlayCollection(card.col_type.clone(), card.id.clone()),
                true,
            );
        }

        // Card Title & Subtitle
        let sub = if card.subtitle.trim().is_empty() && is_station {
            "Apple Music 電台"
        } else {
            card.subtitle.as_str()
        };
        gpu.draw_text(
            &card.name,
            RectF::new(cx + 11.0, art_r.bottom() + 8.0, 154.0, 20.0),
            13.5,
            600,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        gpu.draw_text(
            sub,
            RectF::new(cx + 11.0, art_r.bottom() + 28.0, 154.0, 18.0),
            11.5,
            400,
            pal.text_secondary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
    }

    let rows = (cards.len() + cols - 1) / cols;
    y0 + (rows as f32) * (card_h + gap)
}

#[allow(clippy::too_many_arguments)]
fn render_artist_cards(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    artists: &[CollectionCard],
    x0: f32,
    y0: f32,
    avail_w: f32,
    clip_stage: RectF,
    frame: &mut UiFrame,
) -> f32 {
    let card_w = 160.0f32;
    let card_h = 200.0f32;
    let gap = 18.0f32;
    let cols = ((avail_w + gap) / (card_w + gap)).floor().max(1.0) as usize;
    let mx = state.mouse_x;
    let my = state.mouse_y;

    for (i, card) in artists.iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let cx = x0 + (col as f32) * (card_w + gap);
        let cy = y0 + (row as f32) * (card_h + gap);
        let cr = RectF::new(cx, cy, card_w, card_h);
        if cr.bottom() < clip_stage.y - 40.0 || cr.y > clip_stage.bottom() + 40.0 {
            continue;
        }
        let hov = clip_stage.contains(mx, my) && cr.contains(mx, my);
        gpu.fill_squircle(cr, 15.0, if hov { pal.card_hover } else { pal.card_bg });
        gpu.stroke_squircle(
            cr,
            15.0,
            if hov { pal.border_bright } else { pal.border_subtle },
            1.0,
        );
        if !card.artwork.is_empty() {
            state.ensure_art_loaded(&card.artwork);
        }
        let av_sz = 122.0f32;
        let av_r = RectF::new(cx + (card_w - av_sz) * 0.5, cy + 14.0, av_sz, av_sz);
        gpu.draw_squircle_artwork(av_r, av_sz * 0.5, &card.artwork, pal.card_hover, pal.alpha);
        gpu.stroke_squircle(av_r, av_sz * 0.5, pal.border_subtle, 1.0);
        gpu.draw_text(
            &card.name,
            RectF::new(cx + 10.0, av_r.bottom() + 12.0, card_w - 20.0, 22.0),
            13.5,
            600,
            if hov { pal.accent_ink } else { pal.text_primary },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        gpu.draw_text(
            "藝人",
            RectF::new(cx + 10.0, av_r.bottom() + 34.0, card_w - 20.0, 18.0),
            11.5,
            400,
            pal.text_muted,
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(
            cr,
            UiAction::OpenArtist {
                name: card.name.clone(),
                id: if card.id.is_empty() { None } else { Some(card.id.clone()) },
            },
            true,
        );
    }

    let rows = (artists.len() + cols - 1) / cols;
    y0 + (rows as f32) * (card_h + gap)
}

#[allow(clippy::too_many_arguments)]
fn render_track_rows(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    tracks: &[AgentTrack],
    x0: f32,
    y0: f32,
    w: f32,
    clip_stage: RectF,
    frame: &mut UiFrame,
) -> f32 {
    let row_h = 54.0f32;
    let gap = 4.0f32;
    let pitch = row_h + gap;
    let mx = state.mouse_x;
    let my = state.mouse_y;
    let active_id = state
        .snap
        .now_playing
        .as_ref()
        .map(|t| t.effective_id().to_string())
        .unwrap_or_default();

    for (idx, tr) in tracks.iter().enumerate() {
        let ry = y0 + (idx as f32) * pitch;
        let rr = RectF::new(x0, ry, w, row_h);
        // Zero-cost O(1) viewport culling
        if rr.bottom() < clip_stage.y - 40.0 || rr.y > clip_stage.bottom() + 40.0 {
            continue;
        }
        let is_now = !active_id.is_empty() && tr.effective_id() == active_id;
        let hov = clip_stage.contains(mx, my) && rr.contains(mx, my);
        if is_now {
            gpu.fill_squircle(rr, 11.0, pal.accent_soft);
        } else if hov {
            gpu.fill_squircle(rr, 11.0, pal.hover_wash);
        }

        let art_url = if !tr.artwork_small.is_empty() {
            tr.artwork_small.as_str()
        } else {
            tr.artwork.as_str()
        };
        if !art_url.is_empty() {
            state.ensure_art_loaded(art_url);
        }
        let art_r = RectF::new(rr.x + 12.0, rr.y + 7.0, 40.0, 40.0);
        gpu.draw_squircle_artwork(art_r, 7.0, art_url, pal.card_bg, pal.alpha);

        let title_x = art_r.right() + 12.0;
        let dur_w = 48.0f32;
        let acts_w = 64.0f32;
        let album_w = 196.0f32.min((w * 0.24).max(0.0));
        let title_w = (w - (title_x - rr.x) - album_w - acts_w - dur_w - 30.0).max(80.0);

        let title_r = RectF::new(title_x, rr.y + 8.0, title_w, 20.0);
        let artist_w = if !tr.artist.trim().is_empty() {
            gpu.get_text_layout(
                &tr.artist,
                title_w,
                18.0,
                12.0,
                400,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            )
            .and_then(|l| {
                let mut m = windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
                unsafe { l.GetMetrics(&mut m).ok().map(|_| m) }
            })
            .map(|m| (m.widthIncludingTrailingWhitespace + 6.0).clamp(32.0, title_w))
            .unwrap_or_else(|| title_w.min(220.0))
        } else {
            0.0
        };
        let artist_r = RectF::new(title_x, rr.y + 28.0, artist_w, 18.0);
        let artist_hov = artist_w > 0.0
            && clip_stage.contains(mx, my)
            && artist_r.contains(mx, my);
        let tr_id_key = tr.effective_id();
        draw_selectable_text(
            gpu,
            state,
            pal,
            frame,
            &format!("tr:{idx}:{tr_id_key}:t"),
            &tr.title,
            title_r,
            13.5,
            600,
            if is_now { pal.accent_ink } else { pal.text_primary },
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        if artist_w > 0.0 {
            draw_selectable_text(
                gpu,
                state,
                pal,
                frame,
                &format!("tr:{idx}:{tr_id_key}:a"),
                &tr.artist,
                artist_r,
                12.0,
                if artist_hov { 600 } else { 400 },
                if artist_hov { pal.accent_ink } else { pal.text_secondary },
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
        }
        if album_w > 60.0 {
            gpu.draw_text(
                &tr.album,
                RectF::new(rr.right() - dur_w - acts_w - album_w - 22.0, rr.y, album_w, row_h),
                12.0,
                400,
                pal.text_muted,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
        }
        gpu.draw_text(
            &format_ms(tr.duration_ms),
            RectF::new(rr.right() - dur_w - 12.0, rr.y, dur_w, row_h),
            12.0,
            400,
            pal.text_muted,
            false,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            true,
        );

        frame.push_hit(
            rr,
            UiAction::PlayTrack {
                tracks: tracks.to_vec(),
                idx,
                shuffle: false,
            },
            true,
        );
        frame.push_context_track(rr, tr.clone());
        if !tr.artist.trim().is_empty() {
            frame.push_hit(
                artist_r,
                UiAction::OpenArtist {
                    name: tr.artist.clone(),
                    id: None,
                },
                true,
            );
        }

        // Hover quick actions: Love (heart) & More ('•••' add to playlist / library / queue)
        let tr_loved = state.is_track_loved(tr);
        let more_r = RectF::new(rr.right() - dur_w - 42.0, rr.y + 13.0, 28.0, 28.0);
        let love_r = RectF::new(more_r.x - 32.0, rr.y + 13.0, 28.0, 28.0);
        if hov || tr_loved {
            let l_hov = clip_stage.contains(mx, my) && love_r.contains(mx, my);
            if l_hov {
                gpu.fill_squircle(love_r, 14.0, pal.hover_wash);
            }
            gpu.set_brush(if tr_loved {
                color_rgba(HEART_PINK, pal.alpha)
            } else if l_hov {
                pal.text_primary
            } else {
                pal.text_secondary
            });
            draw_icon(
                &gpu.dc,
                &gpu.d2d_factory,
                &gpu.round_stroke,
                if tr_loved { Icon::HeartFilled } else { Icon::Heart },
                love_r.x + 14.0,
                love_r.y + 14.0,
                14.5,
                &gpu.brush.clone().into(),
            );
            frame.push_hit(love_r, UiAction::ToggleLoveTrack(tr.clone()), true);
        }
        if hov {
            let m_hov = clip_stage.contains(mx, my) && more_r.contains(mx, my);
            if m_hov {
                gpu.fill_squircle(more_r, 14.0, pal.hover_wash);
            }
            gpu.set_brush(if m_hov { pal.text_primary } else { pal.text_secondary });
            draw_icon(
                &gpu.dc,
                &gpu.d2d_factory,
                &gpu.round_stroke,
                Icon::More,
                more_r.x + 14.0,
                more_r.y + 14.0,
                15.0,
                &gpu.brush.clone().into(),
            );
            frame.push_hit(
                more_r,
                UiAction::OpenTrackMenu(tr.clone(), more_r.right(), more_r.bottom() + 4.0),
                true,
            );
        }
    }

    y0 + (tracks.len() as f32) * pitch
}

fn render_apple_login_stage(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    stage: RectF,
    frame: &mut UiFrame,
) {
    let cw = (stage.w - 64.0).clamp(360.0, 540.0);
    let ch = if state.apple_manual_token_open { 386.0 } else { 312.0 };
    let cx = stage.x + (stage.w - cw) * 0.5;
    let cy = (stage.y + ((stage.h - 110.0 - ch) * 0.45).max(26.0)).max(stage.y + 24.0);
    let card = RectF::new(cx, cy, cw, ch);

    gpu.draw_directional_shadow(card, 20.0, 0.90, pal.is_light, Some([0.98, 0.18, 0.28]), pal.alpha);
    gpu.fill_squircle(card, 20.0, pal.card_bg);
    gpu.stroke_squircle(
        card,
        20.0,
        color_rgba(APPLE_RED, if pal.is_light { 0.30 } else { 0.38 } * pal.alpha),
        1.2,
    );

    let px = card.x + 28.0;
    let pw = card.w - 56.0;
    let mut y = card.y + 26.0;

    // Apple Red badge pill
    let badge = RectF::new(px, y, 226.0, 24.0);
    gpu.fill_squircle(
        badge,
        12.0,
        color_rgba(APPLE_RED, if pal.is_light { 0.13 } else { 0.22 } * pal.alpha),
    );
    gpu.fill_squircle(
        RectF::new(badge.x + 10.0, badge.y + 8.5, 7.0, 7.0),
        3.5,
        color_rgba(APPLE_RED, pal.alpha),
    );
    gpu.draw_text(
        "Apple Music · 按需登入（0 常駐）",
        RectF::new(badge.x + 22.0, badge.y, badge.w - 28.0, badge.h),
        11.0,
        600,
        color_rgba(if pal.is_light { 0xbe123c } else { 0xfda4af }, pal.alpha),
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 38.0;

    // Title & Description
    gpu.draw_text(
        "登入你的 Apple Music 帳戶",
        RectF::new(px, y, pw, 30.0),
        22.0,
        700,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 36.0;
    gpu.draw_text(
        "點擊下方按鈕開啟一次性官方登入視窗；登入完成後 Nyx 會自動擷取憑證、偵測地區並立即銷毀視窗，平時維持 0 WebView2 與原生無損播放。",
        RectF::new(px, y, pw, 44.0),
        12.5,
        400,
        pal.text_secondary,
        true,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 58.0;

    // Primary CTA: Ephemeral WebView2 Login Window
    let cta_r = RectF::new(px, y, pw, 44.0);
    let cta_hov = cta_r.contains(state.mouse_x, state.mouse_y);
    let cta_bg = if state.apple_auth_in_progress {
        color_rgba(APPLE_RED, 0.55 * pal.alpha)
    } else if cta_hov {
        color_rgba(0xff425c, pal.alpha)
    } else {
        color_rgba(APPLE_RED, pal.alpha)
    };
    gpu.fill_squircle(cta_r, 12.0, cta_bg);
    gpu.draw_text(
        if state.apple_auth_in_progress {
            "等待官方登入視窗完成授權…"
        } else {
            "透過官方視窗登入 Apple Music"
        },
        cta_r,
        14.0,
        700,
        color_rgba(0xffffff, pal.alpha),
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(cta_r, UiAction::StartAppleLogin(false), true);
    y += 58.0;

    // Collapsible Manual Token Fallback Toggle
    let tog_r = RectF::new(px, y, pw, 26.0);
    let tog_hov = tog_r.contains(state.mouse_x, state.mouse_y);
    gpu.draw_text(
        if state.apple_manual_token_open {
            "▾ 進階：手動貼上 media-user-token"
        } else {
            "▸ 進階：手動貼上 media-user-token（免 WebView2 備用）"
        },
        tog_r,
        12.0,
        600,
        if tog_hov { pal.text_primary } else { pal.text_muted },
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(tog_r, UiAction::ToggleAppleManualToken, true);
    y += 32.0;

    if state.apple_manual_token_open {
        let in_r = RectF::new(px, y, pw - 96.0, 38.0);
        let ok_r = RectF::new(in_r.right() + 8.0, y, 88.0, 38.0);
        let foc = state.focused_input == InputField::AppleToken;
        gpu.fill_squircle(in_r, 10.0, pal.input_bg);
        gpu.stroke_squircle(
            in_r,
            10.0,
            if foc { color_rgba(APPLE_RED, pal.alpha) } else { pal.border_bright },
            if foc { 1.5 } else { 1.0 },
        );
        let text_r = in_r.inset(12.0, 0.0);
        let val = &state.apple_token_input;
        let sel_id = fnv1a64("input:apple_tok_stage", 1, 0);
        if foc && state.input_all_selected && !val.is_empty() {
            let hl = color_rgba(APPLE_RED, if pal.is_light { 0.25 } else { 0.42 });
            gpu.draw_text_selection_highlight(
                val,
                text_r,
                12.5,
                400,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                0,
                val.encode_utf16().count(),
                hl,
            );
        }
        let disp = if val.is_empty() {
            if foc { "" } else { "貼上 media-user-token 或 Cookie…" }
        } else {
            val.as_str()
        };
        gpu.draw_text(
            disp,
            text_r,
            12.5,
            400,
            if val.is_empty() { pal.text_muted } else { pal.text_primary },
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        if foc && !state.input_all_selected {
            gpu.draw_text_caret(
                val,
                text_r,
                12.5,
                400,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                val.encode_utf16().count(),
                color_rgba(APPLE_RED, pal.alpha),
            );
        }
        frame.push_hit(in_r, UiAction::FocusInput(InputField::AppleToken), true);
        frame.push_selectable(
            sel_id,
            text_r,
            val,
            12.5,
            400,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            true,
        );

        gpu.fill_squircle(ok_r, 10.0, color_rgba(APPLE_RED, pal.alpha));
        gpu.draw_text(
            "驗證登入",
            ok_r,
            12.5,
            700,
            color_rgba(0xffffff, pal.alpha),
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(ok_r, UiAction::SubmitAppleManualToken, true);
    }
}

fn render_spotify_login_stage(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    stage: RectF,
    frame: &mut UiFrame,
) {
    let cw = (stage.w - 64.0).clamp(360.0, 520.0);
    let ch = 264.0f32;
    let cx = stage.x + (stage.w - cw) * 0.5;
    let cy = (stage.y + ((stage.h - 110.0 - ch) * 0.45).max(26.0)).max(stage.y + 24.0);
    let card = RectF::new(cx, cy, cw, ch);

    gpu.draw_directional_shadow(card, 20.0, 0.90, pal.is_light, Some([0.11, 0.72, 0.33]), pal.alpha);
    gpu.fill_squircle(card, 20.0, pal.card_bg);
    gpu.stroke_squircle(
        card,
        20.0,
        color_rgba(SPOTIFY_GREEN, if pal.is_light { 0.32 } else { 0.38 } * pal.alpha),
        1.2,
    );

    let px = card.x + 28.0;
    let pw = card.w - 56.0;
    let mut y = card.y + 26.0;

    // Emerald badge pill
    let badge = RectF::new(px, y, 224.0, 24.0);
    gpu.fill_squircle(
        badge,
        12.0,
        color_rgba(SPOTIFY_GREEN, if pal.is_light { 0.14 } else { 0.22 } * pal.alpha),
    );
    gpu.fill_squircle(
        RectF::new(badge.x + 10.0, badge.y + 8.5, 7.0, 7.0),
        3.5,
        color_rgba(SPOTIFY_GREEN, pal.alpha),
    );
    gpu.draw_text(
        "Spotify 原生引擎 · librespot 320k",
        RectF::new(badge.x + 22.0, badge.y, badge.w - 28.0, badge.h),
        11.0,
        600,
        color_rgba(if pal.is_light { 0x0d5c2b } else { 0x86efac }, pal.alpha),
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 38.0;

    // Title & Subtitle
    gpu.draw_text(
        "登入你的 Spotify 帳戶",
        RectF::new(px, y, pw, 30.0),
        22.0,
        700,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 34.0;
    gpu.draw_text(
        "免開發者設定、免 Client ID，一鍵透過瀏覽器完成一次性授權，即可與 Apple Music 0ms 雙平台切換並直接在 Nyx 內建播放 320kbps 音訊。",
        RectF::new(px, y, pw, 42.0),
        12.5,
        400,
        pal.text_secondary,
        true,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 56.0;

    // Single-click Login CTA Button
    let busy = matches!(
        state.sp_engine_status,
        EmbeddedPlayerStatus::Authorizing | EmbeddedPlayerStatus::Connecting
    );
    let cta_r = RectF::new(px, y, pw, 44.0);
    let cta_hov = cta_r.contains(state.mouse_x, state.mouse_y);
    let cta_bg = if busy {
        color_rgba(SPOTIFY_GREEN, 0.55 * pal.alpha)
    } else if cta_hov {
        color_rgba(0x1ed760, pal.alpha)
    } else {
        color_rgba(SPOTIFY_GREEN, pal.alpha)
    };
    gpu.fill_squircle(cta_r, 12.0, cta_bg);
    let cta_lbl = match state.sp_engine_status {
        EmbeddedPlayerStatus::Authorizing => "等待瀏覽器完成 Spotify 授權…",
        EmbeddedPlayerStatus::Connecting => "正在連線至 Spotify 串流伺服器…",
        _ => "透過瀏覽器登入 Spotify",
    };
    gpu.draw_text(
        cta_lbl,
        cta_r,
        14.0,
        700,
        color_rgba(0x08170d, pal.alpha),
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(cta_r, UiAction::StartSpotifyLogin, true);
    y += 54.0;

    gpu.draw_text(
        "支援 Spotify Premium 會員；憑證安全保存於本機，之後啟動將自動靜默連線。",
        RectF::new(px, y, pw, 20.0),
        11.0,
        400,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
}

fn render_settings_view(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    x0: f32,
    mut y: f32,
    w: f32,
    frame: &mut UiFrame,
) -> f32 {
    let cw = w.min(760.0);
    gpu.draw_text(
        "外觀與設定",
        RectF::new(x0, y, cw, 34.0),
        24.0,
        700,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 48.0;

    // Profile card
    let prof_r = RectF::new(x0, y, cw, 108.0);
    gpu.fill_squircle(prof_r, 16.0, pal.card_bg);
    gpu.stroke_squircle(prof_r, 16.0, pal.border_subtle, 1.0);
    gpu.draw_text(
        "個人顯示名稱與頭像",
        RectF::new(prof_r.x + 18.0, prof_r.y + 14.0, cw - 36.0, 22.0),
        13.5,
        600,
        pal.accent_ink,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let in_w = (cw - 126.0) * 0.5;
    let name_r = RectF::new(prof_r.x + 18.0, prof_r.y + 48.0, in_w, 36.0);
    let av_r = RectF::new(name_r.right() + 10.0, prof_r.y + 48.0, in_w, 36.0);
    let apply_r = RectF::new(av_r.right() + 10.0, prof_r.y + 48.0, 70.0, 36.0);

    for (r, field, val, ph, tag) in [
        (name_r, InputField::DisplayName, &state.display_name_input, "顯示名稱…", "input:name"),
        (av_r, InputField::AvatarUrl, &state.avatar_url_input, "頭像圖片路徑或網址…", "input:avatar"),
    ] {
        let foc = state.focused_input == field;
        gpu.fill_squircle(r, 9.0, pal.input_bg);
        gpu.stroke_squircle(r, 9.0, if foc { pal.accent_ink } else { pal.border_subtle }, if foc { 1.4 } else { 1.0 });
        let text_r = r.inset(10.0, 0.0);
        let sel_id = fnv1a64(tag, 1, 0);
        if foc && state.input_all_selected && !val.is_empty() {
            let mut hl = pal.accent_solid;
            hl.a = if pal.is_light { 0.30 } else { 0.44 };
            gpu.draw_text_selection_highlight(
                val,
                text_r,
                12.5,
                400,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                0,
                val.encode_utf16().count(),
                hl,
            );
        } else if let Some(ref sel) = state.text_selection {
            if sel.id == sel_id && sel.anchor != sel.caret && !val.is_empty() {
                let mut hl = pal.accent_solid;
                hl.a = if pal.is_light { 0.30 } else { 0.44 };
                gpu.draw_text_selection_highlight(
                    val,
                    text_r,
                    12.5,
                    400,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    sel.anchor,
                    sel.caret,
                    hl,
                );
            }
        }
        let disp = if val.is_empty() {
            if foc { "" } else { ph }
        } else {
            val.as_str()
        };
        gpu.draw_text(
            disp,
            text_r,
            12.5,
            400,
            if val.is_empty() { pal.text_muted } else { pal.text_primary },
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        if foc && !state.input_all_selected {
            gpu.draw_text_caret(
                val,
                text_r,
                12.5,
                400,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                val.encode_utf16().count(),
                pal.accent_ink,
            );
        }
        frame.push_hit(r, UiAction::FocusInput(field), true);
        frame.push_selectable(
            sel_id,
            text_r,
            val,
            12.5,
            400,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            true,
        );
    }
    gpu.fill_squircle(apply_r, 9.0, pal.accent_solid);
    gpu.draw_text(
        "套用",
        apply_r,
        13.0,
        600,
        color_rgba(0xffffff, 1.0),
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(apply_r, UiAction::ApplyProfile, true);
    y += 126.0;

    // ---- Expandable Card 1: Apple Music Settings (Account + Apple Music Streaming Quality) ----
    let am_authed = am_api::is_authorized();
    let am_auth = am_api::get_auth_snapshot();
    let am_q_short = match state.settings.audio_quality.as_str() {
        "aac" => "AAC 256k",
        "lossless" => "無損 ALAC",
        "atmos" => "空間音訊",
        _ => "高解析無損",
    };
    let am_open = state.settings_am_expanded;
    let am_header_h = 52.0f32;
    let am_account_h = if !am_authed && state.apple_manual_token_open {
        118.0f32
    } else {
        66.0f32
    };
    let am_quality_h = 68.0f32;
    let am_card_h = if am_open {
        am_header_h + am_account_h + am_quality_h
    } else {
        am_header_h
    };
    let am_r = RectF::new(x0, y, cw, am_card_h);
    gpu.fill_squircle(am_r, 16.0, pal.card_bg);
    gpu.stroke_squircle(
        am_r,
        16.0,
        if am_authed || am_open {
            color_rgba(APPLE_RED, if am_open { 0.42 } else { 0.26 } * pal.alpha)
        } else {
            pal.border_subtle
        },
        1.0,
    );
    // Clickable Accordion Header
    let am_hdr = RectF::new(am_r.x, am_r.y, cw, am_header_h);
    gpu.fill_squircle(
        RectF::new(am_hdr.x + 18.0, am_hdr.y + 22.0, 8.0, 8.0),
        4.0,
        color_rgba(APPLE_RED, pal.alpha),
    );
    gpu.draw_text(
        "Apple Music 設定",
        RectF::new(am_hdr.x + 34.0, am_hdr.y + 14.0, 220.0, 24.0),
        14.0,
        700,
        color_rgba(if pal.is_light { 0xbe123c } else { 0xfda4af }, pal.alpha),
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let am_summary = if am_authed {
        let who_short = if am_auth.user_name.is_empty() {
            "已登入".to_string()
        } else {
            am_auth.user_name.clone()
        };
        format!("{who_short} · {am_q_short}")
    } else {
        format!("未登入 · {am_q_short}")
    };
    gpu.draw_text(
        &am_summary,
        RectF::new(am_hdr.right() - 280.0, am_hdr.y + 15.0, 236.0, 22.0),
        12.0,
        500,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        false,
    );
    gpu.draw_text(
        if am_open { "▾" } else { "▸" },
        RectF::new(am_hdr.right() - 38.0, am_hdr.y + 14.0, 24.0, 24.0),
        14.0,
        600,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(am_hdr, UiAction::ToggleSettingsApple, true);

    if am_open {
        let mut ay = am_r.y + am_header_h;
        gpu.fill_squircle(
            RectF::new(am_r.x + 18.0, ay, cw - 36.0, 1.0),
            0.5,
            pal.border_subtle,
        );
        ay += 12.0;

        if am_authed {
            let sf = am_auth.storefront.to_ascii_uppercase();
            let who = if am_auth.user_name.is_empty() {
                format!("Apple Music（地區：{sf}）")
            } else {
                format!("{}（地區：{sf}）", am_auth.user_name)
            };
            gpu.draw_text(
                &format!("已登入：{who}"),
                RectF::new(am_r.x + 18.0, ay, cw - 270.0, 22.0),
                13.5,
                600,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            gpu.draw_text(
                "按需官方登入視窗 · 0 常駐 WebView2",
                RectF::new(am_r.x + 18.0, ay + 22.0, cw - 270.0, 18.0),
                12.0,
                400,
                pal.text_muted,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            let b_out = RectF::new(am_r.right() - 82.0, ay + 4.0, 64.0, 32.0);
            let b_sw = RectF::new(b_out.x - 102.0, ay + 4.0, 94.0, 32.0);
            gpu.fill_squircle(b_sw, 9.0, pal.input_bg);
            gpu.stroke_squircle(b_sw, 9.0, pal.border_bright, 1.0);
            gpu.draw_text(
                if state.apple_auth_in_progress { "登入中…" } else { "切換帳號" },
                b_sw,
                12.5,
                600,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(b_sw, UiAction::StartAppleLogin(true), true);

            gpu.fill_squircle(b_out, 9.0, color_rgba(RED_ERR, 0.16 * pal.alpha));
            gpu.stroke_squircle(b_out, 9.0, color_rgba(RED_ERR, 0.45 * pal.alpha), 1.0);
            gpu.draw_text(
                "登出",
                b_out,
                12.5,
                600,
                color_rgba(RED_ERR, pal.alpha),
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(b_out, UiAction::LogoutApple, true);
        } else {
            gpu.draw_text(
                "尚未登入 Apple Music 帳戶",
                RectF::new(am_r.x + 18.0, ay, cw - 290.0, 22.0),
                13.5,
                600,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            gpu.draw_text(
                "登入後自動同步個人歌單、喜愛歌曲與高解析無損串流",
                RectF::new(am_r.x + 18.0, ay + 22.0, cw - 290.0, 18.0),
                12.0,
                400,
                pal.text_muted,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            let b_login = RectF::new(am_r.right() - 146.0, ay + 4.0, 128.0, 32.0);
            let b_man = RectF::new(b_login.x - 94.0, ay + 4.0, 86.0, 32.0);
            gpu.fill_squircle(b_man, 9.0, pal.input_bg);
            gpu.stroke_squircle(b_man, 9.0, pal.border_subtle, 1.0);
            gpu.draw_text(
                "手動 Token",
                b_man,
                12.0,
                600,
                pal.text_secondary,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(b_man, UiAction::ToggleAppleManualToken, true);

            gpu.fill_squircle(b_login, 9.0, color_rgba(APPLE_RED, pal.alpha));
            gpu.draw_text(
                if state.apple_auth_in_progress { "登入視窗開啟中…" } else { "登入 Apple Music" },
                b_login,
                12.5,
                700,
                color_rgba(0xffffff, pal.alpha),
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(b_login, UiAction::StartAppleLogin(false), true);

            if state.apple_manual_token_open {
                let in_r = RectF::new(am_r.x + 18.0, ay + 54.0, cw - 126.0, 36.0);
                let ok_r = RectF::new(in_r.right() + 8.0, ay + 54.0, 82.0, 36.0);
                let foc = state.focused_input == InputField::AppleToken;
                gpu.fill_squircle(in_r, 9.0, pal.input_bg);
                gpu.stroke_squircle(
                    in_r,
                    9.0,
                    if foc { color_rgba(APPLE_RED, pal.alpha) } else { pal.border_subtle },
                    if foc { 1.4 } else { 1.0 },
                );
                let text_r = in_r.inset(10.0, 0.0);
                let val = &state.apple_token_input;
                let sel_id = fnv1a64("input:settings_apple_tok", 1, 0);
                if foc && state.input_all_selected && !val.is_empty() {
                    let hl = color_rgba(APPLE_RED, if pal.is_light { 0.25 } else { 0.42 });
                    gpu.draw_text_selection_highlight(
                        val,
                        text_r,
                        12.5,
                        400,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        0,
                        val.encode_utf16().count(),
                        hl,
                    );
                }
                let disp = if val.is_empty() {
                    if foc { "" } else { "貼上 media-user-token 或 Cookie…" }
                } else {
                    val.as_str()
                };
                gpu.draw_text(
                    disp,
                    text_r,
                    12.5,
                    400,
                    if val.is_empty() { pal.text_muted } else { pal.text_primary },
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                if foc && !state.input_all_selected {
                    gpu.draw_text_caret(
                        val,
                        text_r,
                        12.5,
                        400,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        val.encode_utf16().count(),
                        color_rgba(APPLE_RED, pal.alpha),
                    );
                }
                frame.push_hit(in_r, UiAction::FocusInput(InputField::AppleToken), true);
                frame.push_selectable(
                    sel_id,
                    text_r,
                    val,
                    12.5,
                    400,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    true,
                );

                gpu.fill_squircle(ok_r, 9.0, color_rgba(APPLE_RED, pal.alpha));
                gpu.draw_text(
                    "驗證",
                    ok_r,
                    12.5,
                    700,
                    color_rgba(0xffffff, pal.alpha),
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    false,
                );
                frame.push_hit(ok_r, UiAction::SubmitAppleManualToken, true);
            }
        }

        // Apple Music Streaming Quality row
        let aqy = am_r.y + am_header_h + am_account_h;
        gpu.fill_squircle(
            RectF::new(am_r.x + 18.0, aqy, cw - 36.0, 1.0),
            0.5,
            pal.border_subtle,
        );
        let qrow_y = aqy + 13.0;
        gpu.draw_text(
            "Apple Music 串流音質",
            RectF::new(am_r.x + 18.0, qrow_y, 240.0, 20.0),
            13.5,
            600,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        gpu.draw_text(
            "選擇無損 ALAC、高解析無損、空間音訊或省流量 AAC",
            RectF::new(am_r.x + 18.0, qrow_y + 21.0, (cw - 336.0).clamp(120.0, 320.0), 18.0),
            11.8,
            400,
            pal.text_muted,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        let am_q_opts = [
            ("hi-res", "高解析無損", 78.0f32),
            ("lossless", "無損", 52.0f32),
            ("atmos", "空間音訊", 68.0f32),
            ("aac", "高品質 AAC", 78.0f32),
        ];
        let mut aqx = am_r.right() - 18.0;
        for &(qid, lbl, bw) in am_q_opts.iter().rev() {
            aqx -= bw;
            let r = RectF::new(aqx, qrow_y + 4.0, bw, 32.0);
            let active = state.settings.audio_quality == qid;
            gpu.fill_squircle(
                r,
                9.0,
                if active {
                    color_rgba(APPLE_RED, if pal.is_light { 0.16 } else { 0.24 } * pal.alpha)
                } else {
                    pal.input_bg
                },
            );
            gpu.stroke_squircle(
                r,
                9.0,
                if active {
                    color_rgba(APPLE_RED, 0.85 * pal.alpha)
                } else {
                    pal.border_subtle
                },
                1.2,
            );
            gpu.draw_text(
                lbl,
                r,
                12.0,
                600,
                if active { pal.text_primary } else { pal.text_secondary },
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(r, UiAction::SetAudioQuality(qid.to_string()), true);
            aqx -= 6.0;
        }
    }
    y += am_card_h + 14.0;

    // ---- Expandable Card 2: Spotify Settings (Account + Soloist Engine + Spotify Streaming Quality) ----
    let sp_authed = spotify_api::is_authorized();
    let sp_auth = spotify_api::get_auth_snapshot();
    let soloist_has_key = spotify_soloist::has_api_key();
    let show_soloist_input = !soloist_has_key || state.soloist_key_edit_open;
    let sp_q_short = spotify_soloist::quality_short_label(&state.settings.spotify_audio_quality);
    let sp_open = state.settings_sp_expanded;
    let sp_header_h = 52.0f32;
    let sp_body_h = if sp_authed { 132.0f32 } else { 66.0f32 };
    let sp_quality_h = 68.0f32;
    let sp_card_h = if sp_open {
        sp_header_h + sp_body_h + sp_quality_h
    } else {
        sp_header_h
    };
    let sp_r = RectF::new(x0, y, cw, sp_card_h);
    gpu.fill_squircle(sp_r, 16.0, pal.card_bg);
    gpu.stroke_squircle(
        sp_r,
        16.0,
        if sp_authed || sp_open {
            color_rgba(SPOTIFY_GREEN, if sp_open { 0.44 } else { 0.28 } * pal.alpha)
        } else {
            pal.border_subtle
        },
        1.0,
    );
    // Clickable Accordion Header
    let sp_hdr = RectF::new(sp_r.x, sp_r.y, cw, sp_header_h);
    gpu.fill_squircle(
        RectF::new(sp_hdr.x + 18.0, sp_hdr.y + 22.0, 8.0, 8.0),
        4.0,
        color_rgba(SPOTIFY_GREEN, pal.alpha),
    );
    gpu.draw_text(
        "Spotify 設定",
        RectF::new(sp_hdr.x + 34.0, sp_hdr.y + 14.0, 220.0, 24.0),
        14.0,
        700,
        color_rgba(if pal.is_light { 0x0d5c2b } else { 0x6ee7b7 }, pal.alpha),
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let sp_summary = if sp_authed {
        let eng_tag = match &state.soloist_status {
            SoloistStatus::Ready => format!("Nyx Soloist · {sp_q_short}"),
            SoloistStatus::WaitingPair => "待配對 Nyx Soloist".to_string(),
            SoloistStatus::Downloading | SoloistStatus::Starting => "Soloist 啟動中…".to_string(),
            _ => format!("已登入 · {sp_q_short}"),
        };
        if !sp_auth.user_name.is_empty() {
            format!("{} · {eng_tag}", sp_auth.user_name)
        } else {
            eng_tag
        }
    } else {
        format!("未登入 · {sp_q_short}")
    };
    gpu.draw_text(
        &sp_summary,
        RectF::new(sp_hdr.right() - 320.0, sp_hdr.y + 15.0, 276.0, 22.0),
        12.0,
        500,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        false,
    );
    gpu.draw_text(
        if sp_open { "▾" } else { "▸" },
        RectF::new(sp_hdr.right() - 38.0, sp_hdr.y + 14.0, 24.0, 24.0),
        14.0,
        600,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(sp_hdr, UiAction::ToggleSettingsSpotify, true);

    if sp_open {
        let sy = sp_r.y + sp_header_h;
        gpu.fill_squircle(
            RectF::new(sp_r.x + 18.0, sy, cw - 36.0, 1.0),
            0.5,
            pal.border_subtle,
        );
        if sp_authed {
            let who = if !sp_auth.user_name.is_empty() {
                format!("{} (Premium)", sp_auth.user_name)
            } else if let EmbeddedPlayerStatus::Connected(ref u) = state.sp_engine_status {
                u.clone()
            } else {
                "Spotify 使用者".to_string()
            };
            let (eng_dot, eng_txt) = match &state.sp_engine_status {
                EmbeddedPlayerStatus::Connected(_) => (
                    color_rgba(SPOTIFY_GREEN, pal.alpha),
                    "曲庫連線：已就緒（個人化首頁、搜尋、專輯與歌單同步）".to_string(),
                ),
                EmbeddedPlayerStatus::Authorizing | EmbeddedPlayerStatus::Connecting => (
                    color_rgba(0xf59e0b, pal.alpha),
                    "曲庫連線：正在連線至 Spotify 伺服器…".to_string(),
                ),
                EmbeddedPlayerStatus::Error(e) => (
                    color_rgba(RED_ERR, pal.alpha),
                    format!("曲庫連線錯誤：{e}"),
                ),
                EmbeddedPlayerStatus::Disconnected => (
                    pal.text_muted,
                    "曲庫連線：未連線".to_string(),
                ),
            };
            gpu.draw_text(
                &format!("已登入：{who}"),
                RectF::new(sp_r.x + 18.0, sy + 12.0, cw - 120.0, 22.0),
                13.5,
                600,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            gpu.fill_squircle(
                RectF::new(sp_r.x + 18.0, sy + 41.0, 7.0, 7.0),
                3.5,
                eng_dot,
            );
            gpu.draw_text(
                &eng_txt,
                RectF::new(sp_r.x + 31.0, sy + 35.0, cw - 140.0, 20.0),
                11.8,
                400,
                pal.text_muted,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            let b_out = RectF::new(sp_r.right() - 82.0, sy + 16.0, 64.0, 32.0);
            gpu.fill_squircle(b_out, 9.0, color_rgba(RED_ERR, 0.16 * pal.alpha));
            gpu.stroke_squircle(b_out, 9.0, color_rgba(RED_ERR, 0.45 * pal.alpha), 1.0);
            gpu.draw_text(
                "登出",
                b_out,
                12.0,
                600,
                color_rgba(RED_ERR, pal.alpha),
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(b_out, UiAction::LogoutSpotify, true);

            // Divider + Spotify Soloist official lossless engine row
            gpu.fill_squircle(
                RectF::new(sp_r.x + 18.0, sy + 64.0, cw - 36.0, 1.0),
                0.5,
                pal.border_subtle,
            );
            if show_soloist_input {
                gpu.draw_text(
                    "官方無損出聲引擎（Spotify Soloist · 零瀏覽器、支援 24-bit FLAC）：",
                    RectF::new(sp_r.x + 18.0, sy + 72.0, cw - 36.0, 18.0),
                    11.5,
                    600,
                    pal.text_secondary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                let get_w = if cw < 420.0 { 72.0 } else { 86.0 };
                let go_w = if cw < 420.0 { 92.0 } else { 114.0 };
                let key_w = (cw - 36.0 - get_w - go_w - 16.0).max(110.0);
                let key_r = RectF::new(sp_r.x + 18.0, sy + 94.0, key_w, 32.0);
                let get_r = RectF::new(key_r.right() + 8.0, sy + 94.0, get_w, 32.0);
                let go_r = RectF::new(get_r.right() + 8.0, sy + 94.0, go_w, 32.0);

                let foc = state.focused_input == InputField::SpotifyClientId;
                gpu.fill_squircle(key_r, 9.0, pal.input_bg);
                gpu.stroke_squircle(
                    key_r,
                    9.0,
                    if foc { color_rgba(SPOTIFY_GREEN, pal.alpha) } else { pal.border_subtle },
                    if foc { 1.4 } else { 1.0 },
                );
                let text_r = key_r.inset(10.0, 0.0);
                let val = &state.spotify_client_id_input;
                let sel_id = fnv1a64("input:soloist_api_key", 1, 0);
                if foc && state.input_all_selected && !val.is_empty() {
                    let hl = color_rgba(SPOTIFY_GREEN, if pal.is_light { 0.28 } else { 0.42 });
                    gpu.draw_text_selection_highlight(
                        val,
                        text_r,
                        12.0,
                        400,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        0,
                        val.encode_utf16().count(),
                        hl,
                    );
                }
                let masked_key: String;
                let disp = if val.is_empty() {
                    if foc { "" } else { "貼上 Spotify Soloist API Key…" }
                } else if foc {
                    val.as_str()
                } else {
                    let chars: Vec<char> = val.chars().collect();
                    if chars.len() > 6 {
                        let tail: String = chars[chars.len() - 4..].iter().collect();
                        masked_key = format!("••••••••••••{tail}");
                        masked_key.as_str()
                    } else {
                        "••••••••"
                    }
                };
                gpu.draw_text(
                    disp,
                    text_r,
                    12.0,
                    400,
                    if val.is_empty() { pal.text_muted } else { pal.text_primary },
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                if foc && !state.input_all_selected {
                    gpu.draw_text_caret(
                        val,
                        text_r,
                        12.0,
                        400,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        val.encode_utf16().count(),
                        color_rgba(SPOTIFY_GREEN, pal.alpha),
                    );
                }
                frame.push_hit(key_r, UiAction::FocusInput(InputField::SpotifyClientId), true);
                frame.push_selectable(
                    sel_id,
                    text_r,
                    val,
                    12.0,
                    400,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    true,
                );

                gpu.fill_squircle(get_r, 9.0, pal.input_bg);
                gpu.stroke_squircle(get_r, 9.0, pal.border_subtle, 1.0);
                gpu.draw_text(
                    "取得 Key",
                    get_r,
                    11.8,
                    600,
                    pal.text_secondary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    false,
                );
                frame.push_hit(
                    get_r,
                    UiAction::OpenExternalUrl(spotify_soloist::SOLOIST_DASHBOARD_URL.to_string()),
                    true,
                );

                gpu.fill_squircle(go_r, 9.0, color_rgba(SPOTIFY_GREEN, pal.alpha));
                gpu.draw_text(
                    "啟用無損引擎",
                    go_r,
                    12.0,
                    700,
                    color_rgba(0x08170d, pal.alpha),
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    false,
                );
                frame.push_hit(go_r, UiAction::StartSoloist, true);
            } else {
                let (s_dot, s_title, s_sub, s_running) = match &state.soloist_status {
                    SoloistStatus::Ready => (
                        color_rgba(SPOTIFY_GREEN, pal.alpha),
                        format!("Soloist 音訊引擎「Nyx Soloist」已連線（{sp_q_short}）"),
                        "官方 WASAPI 直出 · 支援最高 24-bit/44.1kHz 無損音質".to_string(),
                        true,
                    ),
                    SoloistStatus::WaitingPair => (
                        color_rgba(0xf59e0b, pal.alpha),
                        "Soloist 已啟動 · 等待一次性裝置配對".to_string(),
                        "請打開手機或網頁 Spotify，在裝置列表點選「Nyx Soloist」即可完成配對".to_string(),
                        true,
                    ),
                    SoloistStatus::Downloading => (
                        color_rgba(0xf59e0b, pal.alpha),
                        "正在下載官方 Spotify Soloist 引擎…".to_string(),
                        "自動從 Spotify CDN 下載並解壓至本機".to_string(),
                        true,
                    ),
                    SoloistStatus::Starting => (
                        color_rgba(0xf59e0b, pal.alpha),
                        "正在啟動 Soloist 音訊引擎…".to_string(),
                        "建立本地 WebSocket 連線中".to_string(),
                        true,
                    ),
                    SoloistStatus::Error(e) => (
                        color_rgba(RED_ERR, pal.alpha),
                        "Soloist 引擎啟動失敗".to_string(),
                        e.clone(),
                        false,
                    ),
                    SoloistStatus::Stopped | SoloistStatus::NotConfigured => (
                        pal.text_muted,
                        "Soloist 音訊引擎已暫停".to_string(),
                        "點右側「啟動 Soloist」即可背景直出音訊".to_string(),
                        false,
                    ),
                };
                gpu.fill_squircle(
                    RectF::new(sp_r.x + 18.0, sy + 85.0, 7.0, 7.0),
                    3.5,
                    s_dot,
                );
                gpu.draw_text(
                    &s_title,
                    RectF::new(sp_r.x + 31.0, sy + 77.0, cw - 240.0, 20.0),
                    12.5,
                    600,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                gpu.draw_text(
                    &s_sub,
                    RectF::new(sp_r.x + 31.0, sy + 101.0, cw - 240.0, 18.0),
                    11.3,
                    400,
                    pal.text_muted,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                let b_act = RectF::new(sp_r.right() - 116.0, sy + 84.0, 98.0, 32.0);
                let b_key = RectF::new(b_act.x - 84.0, sy + 84.0, 76.0, 32.0);
                gpu.fill_squircle(b_key, 9.0, pal.input_bg);
                gpu.stroke_squircle(b_key, 9.0, pal.border_subtle, 1.0);
                gpu.draw_text(
                    "更換 Key",
                    b_key,
                    11.5,
                    600,
                    pal.text_secondary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    false,
                );
                frame.push_hit(b_key, UiAction::ToggleSoloistKeyEdit, true);

                if s_running {
                    gpu.fill_squircle(b_act, 9.0, pal.input_bg);
                    gpu.stroke_squircle(b_act, 9.0, pal.border_bright, 1.0);
                    gpu.draw_text(
                        "停止引擎",
                        b_act,
                        12.0,
                        600,
                        pal.text_primary,
                        false,
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                        false,
                    );
                    frame.push_hit(b_act, UiAction::StopSoloist, true);
                } else {
                    gpu.fill_squircle(b_act, 9.0, color_rgba(SPOTIFY_GREEN, 0.22 * pal.alpha));
                    gpu.stroke_squircle(b_act, 9.0, color_rgba(SPOTIFY_GREEN, 0.65 * pal.alpha), 1.0);
                    gpu.draw_text(
                        "啟動 Soloist",
                        b_act,
                        12.0,
                        700,
                        color_rgba(if pal.is_light { 0x0d5c2b } else { 0x86efac }, pal.alpha),
                        false,
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                        false,
                    );
                    frame.push_hit(b_act, UiAction::StartSoloist, true);
                }
            }
        } else {
            gpu.draw_text(
                "尚未登入 Spotify 帳戶",
                RectF::new(sp_r.x + 18.0, sy + 12.0, cw - 190.0, 22.0),
                13.5,
                600,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            gpu.draw_text(
                "無需建立 Web API App，登入後搭配官方 Soloist 引擎即可無損直出",
                RectF::new(sp_r.x + 18.0, sy + 36.0, cw - 190.0, 18.0),
                12.0,
                400,
                pal.text_muted,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            let go_r = RectF::new(sp_r.right() - 146.0, sy + 16.0, 128.0, 34.0);
            let busy = matches!(
                state.sp_engine_status,
                EmbeddedPlayerStatus::Authorizing | EmbeddedPlayerStatus::Connecting
            );
            gpu.fill_squircle(go_r, 9.0, color_rgba(SPOTIFY_GREEN, pal.alpha));
            gpu.draw_text(
                if busy { "授權連線中…" } else { "登入 Spotify" },
                go_r,
                12.5,
                700,
                color_rgba(0x08170d, pal.alpha),
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(go_r, UiAction::StartSpotifyLogin, true);
        }

        // Spotify Streaming Quality row
        let sqy = sp_r.y + sp_header_h + sp_body_h;
        gpu.fill_squircle(
            RectF::new(sp_r.x + 18.0, sqy, cw - 36.0, 1.0),
            0.5,
            pal.border_subtle,
        );
        let qrow_y = sqy + 13.0;
        gpu.draw_text(
            "Spotify 串流音質",
            RectF::new(sp_r.x + 18.0, qrow_y, 240.0, 20.0),
            13.5,
            600,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        gpu.draw_text(
            "套用至 Soloist 引擎（切換後自動重啟引擎即時生效）",
            RectF::new(sp_r.x + 18.0, qrow_y + 21.0, 320.0, 18.0),
            11.8,
            400,
            pal.text_muted,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        let sp_q_opts = [
            ("lossless", "無損 24-bit", 80.0f32),
            ("very-high", "極高 320k", 74.0f32),
            ("high", "高 160k", 64.0f32),
            ("normal", "標準 96k", 68.0f32),
        ];
        let mut sqx = sp_r.right() - 18.0;
        for &(qid, lbl, bw) in sp_q_opts.iter().rev() {
            sqx -= bw;
            let r = RectF::new(sqx, qrow_y + 4.0, bw, 32.0);
            let active = state.settings.spotify_audio_quality == qid;
            gpu.fill_squircle(
                r,
                9.0,
                if active {
                    color_rgba(SPOTIFY_GREEN, if pal.is_light { 0.16 } else { 0.22 } * pal.alpha)
                } else {
                    pal.input_bg
                },
            );
            gpu.stroke_squircle(
                r,
                9.0,
                if active {
                    color_rgba(SPOTIFY_GREEN, 0.85 * pal.alpha)
                } else {
                    pal.border_subtle
                },
                1.2,
            );
            gpu.draw_text(
                lbl,
                r,
                12.0,
                600,
                if active { pal.text_primary } else { pal.text_secondary },
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(r, UiAction::SetSpotifyAudioQuality(qid.to_string()), true);
            sqx -= 6.0;
        }
    }
    y += sp_card_h + 18.0;

    // Software Update card (GitHub Releases `native-v*` auto-check & 1-click self-update)
    let is_dl = matches!(state.update_status, UpdateStatus::Downloading(_, _));
    let up_card_h = if is_dl { 114.0f32 } else { 98.0f32 };
    let up_r = RectF::new(x0, y, cw, up_card_h);
    let up_has_new = matches!(
        state.update_status,
        UpdateStatus::Available(_) | UpdateStatus::Downloading(_, _)
    );
    gpu.fill_squircle(up_r, 16.0, pal.card_bg);
    gpu.stroke_squircle(
        up_r,
        16.0,
        if up_has_new { pal.accent_ink } else { pal.border_subtle },
        1.0,
    );
    gpu.draw_text(
        &format!("版本與軟體更新（Nyx Native v{}）", updater::CURRENT_VERSION),
        RectF::new(up_r.x + 18.0, up_r.y + 14.0, cw - 36.0, 22.0),
        13.5,
        600,
        pal.accent_ink,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let (up_line1, up_line2, up_is_err) = match &state.update_status {
        UpdateStatus::Idle => (
            "GitHub Releases 自動檢查更新".to_string(),
            "啟動時於背景靜默檢查，發現新版本可直接一鍵下載並重啟套用".to_string(),
            false,
        ),
        UpdateStatus::Checking => (
            "正在向 GitHub 檢查最新版本…".to_string(),
            "比對 LonelyChord/Nyx 官方發行版本中".to_string(),
            false,
        ),
        UpdateStatus::UpToDate(tag_opt) => {
            let sub = tag_opt
                .as_deref()
                .map(|t| format!("目前版本 v{} 已與最新發行（{t}）同步", updater::CURRENT_VERSION))
                .unwrap_or_else(|| format!("目前版本 v{} 已是最新", updater::CURRENT_VERSION));
            ("目前已是最新版本".to_string(), sub, false)
        }
        UpdateStatus::Available(info) => {
            let mb = (info.size_bytes as f64) / (1024.0 * 1024.0);
            (
                format!("發現新版本 v{}（{}）", info.version, info.tag),
                format!("可攜版更新檔約 {mb:.1} MB，下載完成將自動替換並重新啟動"),
                false,
            )
        }
        UpdateStatus::Downloading(info, frac) => (
            format!(
                "正在下載 v{}… {:.0}%",
                info.version,
                (frac * 100.0).clamp(0.0, 100.0)
            ),
            "完成後將自動解壓、替換執行檔並重新啟動 Nyx".to_string(),
            false,
        ),
        UpdateStatus::Error(e) => (
            "檢查或下載更新失敗".to_string(),
            e.clone(),
            true,
        ),
    };
    gpu.draw_text(
        &up_line1,
        RectF::new(up_r.x + 18.0, up_r.y + 42.0, cw - 290.0, 22.0),
        13.5,
        600,
        if up_is_err { color_rgba(RED_ERR, pal.alpha) } else { pal.text_primary },
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        &up_line2,
        RectF::new(up_r.x + 18.0, up_r.y + 66.0, cw - 290.0, 18.0),
        12.0,
        400,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );

    match &state.update_status {
        UpdateStatus::Available(info) => {
            let b_go = RectF::new(up_r.right() - 108.0, up_r.y + 46.0, 90.0, 34.0);
            let b_log = RectF::new(b_go.x - 86.0, up_r.y + 46.0, 78.0, 34.0);
            let b_chk = RectF::new(b_log.x - 84.0, up_r.y + 46.0, 76.0, 34.0);

            for (r, lbl, act) in [
                (b_chk, "重新檢查", UiAction::CheckForUpdates),
                (b_log, "更新日誌", UiAction::OpenExternalUrl(info.release_url.clone())),
            ] {
                gpu.fill_squircle(r, 9.0, pal.input_bg);
                gpu.stroke_squircle(r, 9.0, pal.border_subtle, 1.0);
                gpu.draw_text(
                    lbl,
                    r,
                    12.0,
                    600,
                    pal.text_secondary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    false,
                );
                frame.push_hit(r, act, true);
            }
            gpu.fill_squircle(b_go, 9.0, pal.accent_solid);
            gpu.draw_text(
                "立即更新",
                b_go,
                12.5,
                700,
                color_rgba(0xffffff, pal.alpha),
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(b_go, UiAction::DownloadAndInstallUpdate, true);
        }
        UpdateStatus::Downloading(_, frac) => {
            let bar_r = RectF::new(up_r.x + 18.0, up_r.bottom() - 16.0, cw - 36.0, 6.0);
            gpu.fill_squircle(bar_r, 3.0, pal.slider_track);
            let fw = (bar_r.w * frac.clamp(0.02, 1.0)).max(6.0);
            gpu.fill_squircle(
                RectF::new(bar_r.x, bar_r.y, fw, bar_r.h),
                3.0,
                pal.accent_solid,
            );
        }
        _ => {
            let checking = matches!(state.update_status, UpdateStatus::Checking);
            let b_chk = RectF::new(up_r.right() - 114.0, up_r.y + 46.0, 96.0, 34.0);
            gpu.fill_squircle(b_chk, 9.0, if checking { pal.accent_soft } else { pal.input_bg });
            gpu.stroke_squircle(
                b_chk,
                9.0,
                if checking { pal.accent_ink } else { pal.border_bright },
                1.0,
            );
            gpu.draw_text(
                if checking { "檢查中…" } else { "檢查更新" },
                b_chk,
                12.5,
                600,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            if !checking {
                frame.push_hit(b_chk, UiAction::CheckForUpdates, true);
            }
        }
    }
    y += up_card_h + 18.0;

    // Appearance & Motion toggles card (Nyx App General Settings)
    let card_r = RectF::new(x0, y, cw, 810.0);
    gpu.fill_squircle(card_r, 16.0, pal.card_bg);
    gpu.stroke_squircle(card_r, 16.0, pal.border_subtle, 1.0);
    let mut ry = card_r.y + 18.0;

    // Theme row
    gpu.draw_text(
        "介面色彩主題",
        RectF::new(card_r.x + 18.0, ry, 240.0, 22.0),
        14.0,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        "深色曜石液態玻璃 / 純白極簡通透玻璃",
        RectF::new(card_r.x + 18.0, ry + 22.0, 360.0, 18.0),
        12.0,
        400,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let btn_dark = RectF::new(card_r.right() - 166.0, ry + 4.0, 70.0, 32.0);
    let btn_light = RectF::new(card_r.right() - 88.0, ry + 4.0, 70.0, 32.0);
    for (r, lbl, active, target_light) in [
        (btn_dark, "深色", !state.settings.light_theme, false),
        (btn_light, "淺色", state.settings.light_theme, true),
    ] {
        gpu.fill_squircle(r, 9.0, if active { pal.accent_soft } else { pal.input_bg });
        gpu.stroke_squircle(r, 9.0, if active { pal.accent_ink } else { pal.border_subtle }, 1.2);
        gpu.draw_text(
            lbl,
            r,
            12.5,
            600,
            if active { pal.text_primary } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(r, UiAction::SetLightTheme(target_light), true);
    }
    ry += 58.0;

    // CJK Font preset selector
    gpu.draw_text(
        "中／日文主字體",
        RectF::new(card_r.x + 18.0, ry, 220.0, 22.0),
        14.0,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        "即時切換思源黑體、圓體風格（Zen Maru）或思源宋體",
        RectF::new(card_r.x + 18.0, ry + 22.0, 340.0, 18.0),
        12.0,
        400,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let cjk_opts = [
        ("noto-sans", "思源黑體", 76.0f32),
        ("zen-maru", "圓體風格", 76.0f32),
        ("noto-serif", "思源宋體", 76.0f32),
        ("system", "系統預設", 76.0f32),
    ];
    let mut fx = card_r.right() - 18.0;
    for &(id, lbl, bw) in cjk_opts.iter().rev() {
        fx -= bw;
        let r = RectF::new(fx, ry + 4.0, bw, 32.0);
        let active = state.settings.font_family == id;
        gpu.fill_squircle(r, 9.0, if active { pal.accent_soft } else { pal.input_bg });
        gpu.stroke_squircle(r, 9.0, if active { pal.accent_ink } else { pal.border_subtle }, 1.2);
        gpu.draw_text(
            lbl,
            r,
            12.0,
            600,
            if active { pal.text_primary } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(r, UiAction::SetFontFamily(id.to_string()), true);
        fx -= 6.0;
    }
    ry += 58.0;

    // English / Numeric mixed font selector
    gpu.draw_text(
        "英文／數字混排字體",
        RectF::new(card_r.x + 18.0, ry, 220.0, 22.0),
        14.0,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        "自動為英文歌名、藝人與時間碼套用幾何無襯線字體",
        RectF::new(card_r.x + 18.0, ry + 22.0, 340.0, 18.0),
        12.0,
        400,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let en_opts = [
        ("plus-jakarta", "Plus Jakarta", 96.0f32),
        ("inter", "Inter", 68.0f32),
        ("follow", "跟隨主字體", 82.0f32),
    ];
    let mut ex = card_r.right() - 18.0;
    for &(id, lbl, bw) in en_opts.iter().rev() {
        ex -= bw;
        let r = RectF::new(ex, ry + 4.0, bw, 32.0);
        let active = state.settings.english_font == id;
        gpu.fill_squircle(r, 9.0, if active { pal.accent_soft } else { pal.input_bg });
        gpu.stroke_squircle(r, 9.0, if active { pal.accent_ink } else { pal.border_subtle }, 1.2);
        gpu.draw_text(
            lbl,
            r,
            12.0,
            600,
            if active { pal.text_primary } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(r, UiAction::SetEnglishFont(id.to_string()), true);
        ex -= 6.0;
    }
    ry += 58.0;

    // Animation speed selector
    gpu.draw_text(
        "動畫速度",
        RectF::new(card_r.x + 18.0, ry, 220.0, 22.0),
        14.0,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        "調整轉場、封面飛躍、彈簧與捲動速度（即時生效）",
        RectF::new(card_r.x + 18.0, ry + 22.0, 320.0, 18.0),
        12.0,
        400,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let spd_opts = [
        (0.60f32, "0.6x", 48.0f32),
        (0.85f32, "0.85x", 54.0f32),
        (1.00f32, "1.0x", 48.0f32),
        (1.35f32, "1.35x", 54.0f32),
        (1.75f32, "1.75x", 54.0f32),
        (0.00f32, "關閉", 48.0f32),
    ];
    let mut sx = card_r.right() - 18.0;
    for &(spd, lbl, bw) in spd_opts.iter().rev() {
        sx -= bw;
        let r = RectF::new(sx, ry + 4.0, bw, 32.0);
        let active = (state.settings.anim_speed - spd).abs() < 0.04;
        gpu.fill_squircle(r, 9.0, if active { pal.accent_soft } else { pal.input_bg });
        gpu.stroke_squircle(r, 9.0, if active { pal.accent_ink } else { pal.border_subtle }, 1.2);
        gpu.draw_text(
            lbl,
            r,
            12.0,
            600,
            if active { pal.text_primary } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(r, UiAction::SetAnimSpeed(spd), true);
        sx -= 5.0;
    }
    ry += 58.0;

    let toggles = [
        ("音量平衡（Sound Check）", "自動偵測並均衡不同曲目的響度落差，學習後下次開播即時生效", state.settings.sound_check, UiAction::ToggleSoundCheck),
        ("依專輯封面動態取色", "自動強化封面主色並柔和平滑過渡", state.settings.dynamic_accent, UiAction::ToggleDynamicAccent),
        ("FP16 旋轉極光背景", "384×384 浮點多層旋轉流光＋TPDF 零斷層抖動", state.settings.ambient_glow, UiAction::ToggleAmbientGlow),
        ("動態極光緩慢漂浮", "播放時 30Hz GPU 極光流動（暫停零耗能）", state.settings.fluid_motion, UiAction::ToggleFluidMotion),
        ("流動逐字歌詞動效", "240Hz 羽化掃光、漢字防過曝微光與二階彈簧", state.settings.karaoke_words, UiAction::ToggleKaraoke),
        ("歌詞中文翻譯", "優先取官方／AMLL／網易雲人工翻譯，缺漏自動補全繁中並快取", state.settings.lyrics_translation, UiAction::ToggleLyricsTranslation),
        ("第三方逐字歌詞補全", "Apple Music 缺少逐字時，自動從 AMLL 與網易雲補齊逐字", state.settings.third_party_lyrics, UiAction::ToggleThirdPartyLyrics),
        ("關閉視窗後背景播放", "點擊關閉按鈕縮至系統匣繼續播放（系統匣右鍵可完全結束）", state.settings.close_to_tray, UiAction::ToggleCloseToTray),
        ("Discord 狀態同步", "即時顯示播放曲目與剩餘時間", state.settings.discord_rpc, UiAction::ToggleDiscordRpc),
    ];
    for (title, desc, on, act) in toggles {
        gpu.draw_text(
            title,
            RectF::new(card_r.x + 18.0, ry, 340.0, 20.0),
            14.0,
            600,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        gpu.draw_text(
            desc,
            RectF::new(card_r.x + 18.0, ry + 20.0, 440.0, 18.0),
            12.0,
            400,
            pal.text_muted,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        let sw_r = RectF::new(card_r.right() - 62.0, ry + 6.0, 44.0, 24.0);
        gpu.fill_squircle(sw_r, 12.0, if on { pal.accent_solid } else { pal.slider_track });
        let kx = if on { sw_r.right() - 21.0 } else { sw_r.x + 3.0 };
        gpu.fill_squircle(RectF::new(kx, sw_r.y + 3.0, 18.0, 18.0), 9.0, color_rgba(0xffffff, 1.0));
        frame.push_hit(sw_r, act, true);
        ry += 56.0;
    }

    // Lyrics font size row
    gpu.draw_text(
        "歌詞字體大小",
        RectF::new(card_r.x + 18.0, ry + 6.0, 200.0, 22.0),
        14.0,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let b_dec = RectF::new(card_r.right() - 126.0, ry + 2.0, 30.0, 28.0);
    let b_inc = RectF::new(card_r.right() - 48.0, ry + 2.0, 30.0, 28.0);
    gpu.fill_squircle(b_dec, 8.0, pal.input_bg);
    gpu.fill_squircle(b_inc, 8.0, pal.input_bg);
    gpu.draw_text("-", b_dec, 15.0, 600, pal.text_primary, false, DWRITE_TEXT_ALIGNMENT_CENTER, false);
    gpu.draw_text("+", b_inc, 15.0, 600, pal.text_primary, false, DWRITE_TEXT_ALIGNMENT_CENTER, false);
    gpu.draw_text(
        &format!("{} px", state.settings.lyrics_size.round() as i32),
        RectF::new(b_dec.right(), ry + 2.0, 48.0, 28.0),
        12.5,
        600,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        true,
    );
    frame.push_hit(b_dec, UiAction::AdjustLyricsSize(-2.0), true);
    frame.push_hit(b_inc, UiAction::AdjustLyricsSize(2.0), true);

    y + 830.0
}

// ---- Immersive Lyrics & Queue Overlay (Mainline Nyx Canonical Two-Column Layout) ----

fn render_immersive_overlay(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    stage: RectF,
    imm_content_a: f32,
    frame: &mut UiFrame,
) {
    let imm_t = state.imm_anim;
    let veil = if pal.is_light {
        color_rgba(0xf7f9fe, 0.78 * imm_t)
    } else {
        color_rgba(0x0b0b10, 0.42 * imm_t)
    };
    gpu.fill_squircle(stage, 20.0, veil);
    if imm_t > 0.25 {
        frame.push_hit(stage, UiAction::Occlude, false);
    }

    // Always compute the exact resting cover rect (zero slide drift!) so ArtworkFlight lands pixel-exact!
    let body_top_rest = stage.y + 72.0;
    let body_h = (stage.h - 178.0).max(200.0);
    let left_x = stage.x + 40.0;
    let cover_sz = 320.0f32.min((body_h - 110.0).max(200.0));
    let cover_y_rest = body_top_rest + ((body_h - cover_sz - 104.0) * 0.46).max(8.0);
    let cover_r = RectF::new(left_x, cover_y_rest, cover_sz, cover_sz);
    state.rect_imm_cover = Some(cover_r);

    // Non-overlapping choreography: Immersive text, placeholder cover, and lyrics ONLY enter
    // AFTER Main Stage has completely faded out (imm_content_a > 0.01)!
    if imm_content_a <= 0.01 {
        return;
    }

    let slide_y = (1.0 - imm_content_a) * 16.0;
    let np = state.snap.now_playing.clone();
    let art = state.current_art_url();
    let hide_cover = state.artwork_flight.as_ref().is_some_and(|f| {
        matches!(
            f.target,
            FlightTarget::ImmersiveCover | FlightTarget::DockCover | FlightTarget::CinemaCover
        )
    });
    if !hide_cover {
        let cr_draw = RectF::new(cover_r.x, cover_r.y + slide_y, cover_r.w, cover_r.h);
        gpu.draw_directional_shadow(
            cr_draw,
            18.0,
            1.05,
            pal.is_light,
            Some(pal.accent_solid_rgb),
            imm_content_a,
        );
        gpu.draw_squircle_artwork(cr_draw, 18.0, &art, pal.card_bg, imm_content_a);
    }

    let title = np
        .as_ref()
        .map(|t| t.title.as_str())
        .unwrap_or("尚未播放");
    let artist = np.as_ref().map(|t| t.artist.as_str()).unwrap_or("");
    let album = np.as_ref().map(|t| t.album.as_str()).unwrap_or("");
    let mut tp = pal.text_primary;
    tp.a *= imm_content_a;
    let mut ts = pal.text_secondary;
    ts.a *= imm_content_a;
    let mut ac = pal.accent_ink;
    ac.a *= imm_content_a;

    let has_np = np.is_some();
    let title_w = if has_np { (cover_sz - 64.0).max(120.0) } else { cover_sz };
    let title_r = RectF::new(left_x, cover_r.bottom() + 18.0 + slide_y, title_w, 30.0);
    draw_selectable_text(
        gpu,
        state,
        pal,
        frame,
        "imm:title",
        title,
        title_r,
        22.0,
        700,
        tp,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
    );
    if let Some(ref cur_tr) = np {
        let more_r = RectF::new(left_x + cover_sz - 28.0, cover_r.bottom() + 20.0 + slide_y, 28.0, 28.0);
        let love_r = RectF::new(more_r.x - 32.0, cover_r.bottom() + 20.0 + slide_y, 28.0, 28.0);
        if love_r.contains(state.mouse_x, state.mouse_y) {
            gpu.fill_squircle(love_r, 14.0, pal.hover_wash);
        }
        gpu.set_brush(if state.is_loved {
            color_rgba(HEART_PINK, imm_content_a)
        } else {
            ts
        });
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            if state.is_loved { Icon::HeartFilled } else { Icon::Heart },
            love_r.x + 14.0,
            love_r.y + 14.0,
            15.5,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(love_r, UiAction::ToggleLove, true);

        if more_r.contains(state.mouse_x, state.mouse_y) {
            gpu.fill_squircle(more_r, 14.0, pal.hover_wash);
        }
        gpu.set_brush(ts);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            Icon::More,
            more_r.x + 14.0,
            more_r.y + 14.0,
            15.5,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(
            more_r,
            UiAction::OpenTrackMenu(cur_tr.clone(), more_r.right(), more_r.bottom() + 6.0),
            true,
        );
    }
    if !artist.is_empty() {
        let art_txt_r = RectF::new(left_x, cover_r.bottom() + 50.0 + slide_y, cover_sz, 22.0);
        let art_hov = art_txt_r.contains(state.mouse_x, state.mouse_y);
        draw_selectable_text(
            gpu,
            state,
            pal,
            frame,
            "imm:artist",
            artist,
            art_txt_r,
            15.0,
            if art_hov { 600 } else { 500 },
            if art_hov { tp } else { ac },
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        frame.push_hit(
            art_txt_r,
            UiAction::OpenArtist {
                name: artist.to_string(),
                id: None,
            },
            true,
        );
    }
    if !album.is_empty() {
        let alb_r = RectF::new(left_x, cover_r.bottom() + 74.0 + slide_y, cover_sz, 20.0);
        draw_selectable_text(
            gpu,
            state,
            pal,
            frame,
            "imm:album",
            album,
            alb_r,
            13.0,
            400,
            ts,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
    }

    // Separate Lyrics Source & Translation Source Pills (Immersive Mode)
    if has_np {
        let pill_y = cover_r.bottom() + if album.is_empty() { 78.0 } else { 102.0 } + slide_y;
        let src_disp = if state.lyrics_source_pref == LyricsSourcePref::Auto {
            if state.lyrics_source.is_empty() {
                "歌詞：自動最佳 ▾".to_string()
            } else {
                format!("歌詞：{} ▾", state.lyrics_source)
            }
        } else {
            format!("歌詞：{} ▾", state.lyrics_source_pref.label())
        };
        let tr_on = state.settings.lyrics_translation
            && state.translation_source_pref != TranslationSourcePref::Off;
        let tr_disp = if !tr_on {
            "翻譯：關閉 ▾".to_string()
        } else if state.translation_source_pref == TranslationSourcePref::Auto {
            if state.translation_source.is_empty() {
                "翻譯：自動最佳 ▾".to_string()
            } else {
                format!("翻譯：{} ▾", state.translation_source)
            }
        } else {
            format!("翻譯：{} ▾", state.translation_source_pref.label())
        };
        let gap = 8.0f32;
        let total_avail = cover_sz.max(250.0);
        let pw = (src_disp.chars().count() as f32 * 10.2 + 34.0).clamp(112.0, (total_avail * 0.56).max(132.0));
        let tr_w = (tr_disp.chars().count() as f32 * 10.2 + 24.0).clamp(100.0, (total_avail - pw - gap).max(122.0));
        let pr = RectF::new(left_x, pill_y, pw, 26.0);
        let hov = pr.contains(state.mouse_x, state.mouse_y) || state.lyrics_source_menu.is_some();
        gpu.fill_squircle(
            pr,
            13.0,
            color_rgba(
                if pal.is_light { 0x0f172a } else { 0xffffff },
                (if hov { 0.14 } else { 0.08 }) * imm_content_a,
            ),
        );
        gpu.stroke_squircle(
            pr,
            13.0,
            color_rgba(
                if pal.is_light { 0x0f172a } else { 0xffffff },
                (if hov { 0.28 } else { 0.14 }) * imm_content_a,
            ),
            1.0,
        );
        gpu.set_brush(if hov { tp } else { ts });
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            Icon::Lyrics,
            pr.x + 14.0,
            pr.y + 13.0,
            12.5,
            &gpu.brush.clone().into(),
        );
        gpu.draw_text(
            &src_disp,
            RectF::new(pr.x + 26.0, pr.y, pr.w - 34.0, pr.h),
            11.5,
            500,
            if hov { tp } else { ts },
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        frame.push_hit(
            pr,
            UiAction::ToggleLyricsSourceMenu(pr.x, pr.bottom() + 6.0, false),
            true,
        );

        let tr_r = RectF::new(pr.right() + gap, pill_y, tr_w, 26.0);
        let tr_hov = tr_r.contains(state.mouse_x, state.mouse_y) || state.translation_source_menu.is_some();
        let [ar, ag, ab] = pal.accent_solid_rgb;
        let tr_bg = if tr_on {
            D2D1_COLOR_F { r: ar, g: ag, b: ab, a: (if tr_hov { 0.30 } else { 0.18 }) * imm_content_a }
        } else {
            color_rgba(
                if pal.is_light { 0x0f172a } else { 0xffffff },
                (if tr_hov { 0.14 } else { 0.08 }) * imm_content_a,
            )
        };
        let tr_bd = if tr_on {
            D2D1_COLOR_F { r: ar, g: ag, b: ab, a: (if tr_hov { 0.62 } else { 0.38 }) * imm_content_a }
        } else {
            color_rgba(
                if pal.is_light { 0x0f172a } else { 0xffffff },
                (if tr_hov { 0.28 } else { 0.14 }) * imm_content_a,
            )
        };
        gpu.fill_squircle(tr_r, 13.0, tr_bg);
        gpu.stroke_squircle(tr_r, 13.0, tr_bd, 1.0);
        gpu.draw_text(
            &tr_disp,
            RectF::new(tr_r.x + 10.0, tr_r.y, tr_r.w - 18.0, tr_r.h),
            11.5,
            if tr_on { 600 } else { 500 },
            if tr_on || tr_hov { tp } else { ts },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(
            tr_r,
            UiAction::ToggleTranslationSourceMenu(tr_r.x, tr_r.bottom() + 6.0, false),
            true,
        );
    }

    // Right column: Hardware-Blurred Spring1D Flowing Lyrics / Queue
    let right_x = cover_r.right() + 48.0;
    let right_r = RectF::new(
        right_x,
        stage.y + 68.0 + slide_y,
        (stage.right() - 32.0 - right_x).max(200.0),
        (stage.h - 170.0).max(200.0),
    );
    render_lyrics_or_queue(gpu, state, pal, right_r, false, imm_content_a, frame);
}

fn render_immersive_glass_chrome(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    stage: RectF,
    frame: &mut UiFrame,
) {
    // Elastic Sliding Segmented Liquid Glass Pill (`即時歌詞 | 待播清單`)
    let track_r = RectF::new(stage.x + 36.0, stage.y + 20.0, 176.0, 34.0);
    gpu.draw_liquid_glass(GlassParams {
        rect: track_r,
        radius: 17.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.45 } else { 0.50 },
        refraction_px: 8.0,
        dispersion_px: 1.0,
        accent_rgb: pal.accent_solid_rgb,
        accent_mix: 0.15,
        extra_glow: 0.0,
    });

    let pill_w = 82.0f32;
    let pill_x = track_r.x + 4.0 + state.imm_tab_pill_anim * (pill_w + 4.0);
    let active_pill = RectF::new(pill_x, track_r.y + 4.0, pill_w, 26.0);
    gpu.fill_squircle(
        active_pill,
        13.0,
        if pal.is_light { color_rgba(0xffffff, 0.96) } else { color_rgba(0xffffff, 0.20) },
    );

    let r_lyr = RectF::new(track_r.x + 4.0, track_r.y + 4.0, pill_w, 26.0);
    let r_que = RectF::new(track_r.x + 4.0 + pill_w + 4.0, track_r.y + 4.0, pill_w, 26.0);
    gpu.draw_text(
        "即時歌詞",
        r_lyr,
        12.5,
        600,
        if state.immersive_tab == ImmersiveTab::Lyrics { pal.text_primary } else { pal.text_secondary },
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    gpu.draw_text(
        "待播清單",
        r_que,
        12.5,
        600,
        if state.immersive_tab == ImmersiveTab::Queue { pal.text_primary } else { pal.text_secondary },
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(r_lyr, UiAction::SetImmersiveTab(ImmersiveTab::Lyrics), true);
    frame.push_hit(r_que, UiAction::SetImmersiveTab(ImmersiveTab::Queue), true);

    // Top-right Cinema Expand & Collapse Liquid Glass Circles
    let btn_close = RectF::new(stage.right() - 70.0, stage.y + 20.0, 34.0, 34.0);
    let btn_cin = RectF::new(btn_close.x - 42.0, stage.y + 20.0, 34.0, 34.0);
    for (r, ic, act) in [
        (btn_cin, Icon::Expand, UiAction::SetCinema(true)),
        (btn_close, Icon::Down, UiAction::SetImmersive(false)),
    ] {
        let hov = r.contains(state.mouse_x, state.mouse_y);
        gpu.draw_liquid_glass(GlassParams {
            rect: r,
            radius: 17.0,
            is_light: pal.is_light,
            tint_rgb: pal.glass_tint_rgb,
            tint_strength: if pal.is_light { 0.45 } else { 0.50 },
            refraction_px: 8.0,
            dispersion_px: 1.0,
            accent_rgb: pal.accent_solid_rgb,
            accent_mix: 0.15,
            extra_glow: if hov { 0.9 } else { 0.0 },
        });
        gpu.begin_d2d();
        gpu.set_brush(pal.text_primary);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            ic,
            r.x + 17.0,
            r.y + 17.0,
            15.0,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(r, act, true);
    }
}

// ---- Floating Optical Liquid Glass Playbar Capsule (880×70, Live Content Refraction!) ----

fn render_playbar_capsule(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    stage: RectF,
    frame: &mut UiFrame,
) {
    let cap_w = (stage.w - 36.0).min(880.0);
    let cap_h = 70.0f32;
    let cap_x = stage.x + (stage.w - cap_w) * 0.5;
    let cap_y = stage.bottom() - cap_h - 16.0;
    let cap = RectF::new(cap_x, cap_y, cap_w, cap_h);
    let mx = state.mouse_x;
    let my = state.mouse_y;

    // Zero-top-halo elevation shadow + TRUE AM-Light Optical Liquid Glass refracting live content!
    gpu.draw_directional_shadow(cap, 22.0, 0.85, pal.is_light, None, 0.90);
    gpu.draw_liquid_glass(GlassParams {
        rect: cap,
        radius: 22.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.46 } else { 0.54 },
        refraction_px: 14.0,
        dispersion_px: 1.8,
        accent_rgb: pal.accent_solid_rgb,
        accent_mix: 0.30,
        extra_glow: 0.15,
    });
    // Occlude entire playbar capsule so clicks NEVER bleed through to cards behind it!
    frame.push_hit(cap, UiAction::Occlude, false);

    // Left: Artwork + Title/Artist (subtle pill background shown ONLY on hover!)
    let left_pill = RectF::new(cap.x + 12.0, cap.y + 9.0, 226.0, 52.0);
    if left_pill.contains(mx, my) {
        gpu.fill_squircle(
            left_pill,
            12.0,
            if pal.is_light { color_rgba(0xffffff, 0.56) } else { color_rgba(0xffffff, 0.09) },
        );
    }
    let art_r = RectF::new(left_pill.x + 5.0, left_pill.y + 4.0, 44.0, 44.0);
    state.rect_dock_cover = Some(art_r);
    let art_url = state.current_art_url();
    let hide_dock = state.artwork_flight.as_ref().is_some_and(|f| {
        matches!(
            f.target,
            FlightTarget::DockCover | FlightTarget::ImmersiveCover
        )
    });
    if !hide_dock {
        gpu.draw_squircle_artwork(art_r, 9.0, &art_url, pal.card_bg, pal.alpha);
    }

    let np = state.snap.now_playing.as_ref();
    let title = np.map(|t| t.title.as_str()).unwrap_or("尚未播放");
    let has_artist = np.is_some_and(|t| !t.artist.trim().is_empty());
    let artist = np
        .map(|t| t.artist.as_str())
        .unwrap_or("點選任一曲目開始播放");
    let artist_r = RectF::new(art_r.right() + 10.0, left_pill.y + 27.0, 158.0, 18.0);
    let artist_hov = has_artist && artist_r.contains(mx, my);
    gpu.draw_text(
        title,
        RectF::new(art_r.right() + 10.0, left_pill.y + 7.0, 158.0, 20.0),
        13.0,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        artist,
        artist_r,
        11.5,
        if artist_hov { 600 } else { 400 },
        if artist_hov { pal.accent_ink } else { pal.text_secondary },
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    frame.push_hit(left_pill, UiAction::ToggleImmersive, true);
    if let Some(cur_tr) = np.cloned() {
        frame.push_context_track(left_pill, cur_tr);
    }
    if has_artist {
        frame.push_hit(
            artist_r,
            UiAction::OpenArtist {
                name: artist.to_string(),
                id: None,
            },
            true,
        );
    }

    // Center: Transport Controls + 240Hz Draggable Scrubber with Tabular Numerals
    let cx = cap.x + cap.w * 0.5 + 12.0;
    let ty = cap.y + 23.0;
    let play_scale = state.play_press_spring.pos;
    let trans_btns = [
        (cx - 88.0, 28.0, Icon::Shuffle, 15.0, state.snap.shuffle_mode > 0, UiAction::ToggleShuffle),
        (cx - 46.0, 30.0, Icon::Prev, 17.0, false, UiAction::Prev),
        (
            cx,
            36.0,
            if state.snap.playing { Icon::Pause } else { Icon::Play },
            22.0 * play_scale,
            false,
            UiAction::TogglePlay,
        ),
        (cx + 46.0, 30.0, Icon::Next, 17.0, false, UiAction::Next),
        (
            cx + 88.0,
            28.0,
            if state.snap.repeat_mode == 1 { Icon::RepeatOne } else { Icon::Repeat },
            15.0,
            state.snap.repeat_mode > 0,
            UiAction::CycleRepeat,
        ),
    ];
    for (bx, bsz, ic, isz, lit, act) in trans_btns {
        let br = RectF::new(bx - bsz * 0.5, ty - bsz * 0.5, bsz, bsz);
        if br.contains(mx, my) {
            gpu.fill_squircle(br, bsz * 0.5, pal.hover_wash);
        }
        let col = if lit {
            pal.accent_ink
        } else if matches!(ic, Icon::Play | Icon::Pause | Icon::Prev | Icon::Next) {
            pal.text_primary
        } else {
            pal.text_secondary
        };
        gpu.set_brush(col);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            ic,
            bx,
            ty,
            isz,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(br, act, true);
    }

    // Progress Bar + `tnum` timestamps
    let pos = state.smooth_position_sec();
    let dur = state.snap.duration_sec;
    let pct = if dur > 0.0 {
        (pos / dur).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let bar_w = (cap.w - 520.0).clamp(220.0, 340.0);
    let bar_x = cx - bar_w * 0.5;
    let bar_y = cap.y + 44.0;
    let bar_hit = RectF::new(bar_x, bar_y, bar_w, 18.0);
    state.rect_dock_seek = Some(bar_hit);

    gpu.draw_text(
        &format_time(pos),
        RectF::new(bar_x - 42.0, bar_y, 36.0, 18.0),
        11.0,
        400,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        true,
    );
    let rem_str = if state.show_remaining_time && dur > 0.0 {
        format!("-{}", format_time((dur - pos).max(0.0)))
    } else {
        format_time(dur)
    };
    let rem_r = RectF::new(bar_x + bar_w + 6.0, bar_y, 42.0, 18.0);
    gpu.draw_text(
        &rem_str,
        rem_r,
        11.0,
        400,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        true,
    );
    frame.push_hit(rem_r, UiAction::ToggleTimeMode, true);

    draw_slider(
        gpu,
        bar_hit,
        pct,
        4.5,
        11.0,
        pal.slider_track,
        pal.slider_fill,
        pal.play_knob,
        bar_hit.contains(mx, my) || state.drag_target == DragTarget::DockSeek,
    );
    frame.push_hit(bar_hit, UiAction::StartDrag(DragTarget::DockSeek), true);

    // Right: Heart | Lyrics | Queue | Mute | Volume Bar
    let vol_w = 82.0f32;
    let vol_r = RectF::new(cap.right() - 16.0 - vol_w, cap.y + 26.0, vol_w, 18.0);
    state.rect_dock_vol = Some(vol_r);
    let vol_pct = state.snap.volume.clamp(0.0, 1.0) as f32;
    draw_slider(
        gpu,
        vol_r,
        vol_pct,
        4.0,
        10.5,
        pal.slider_track,
        pal.slider_fill,
        pal.play_knob,
        vol_r.contains(mx, my) || state.drag_target == DragTarget::DockVol,
    );
    frame.push_hit(vol_r, UiAction::StartDrag(DragTarget::DockVol), true);

    let mut ix = vol_r.x - 10.0;
    let np_for_menu = state.snap.now_playing.clone();
    let right_btns = [
        (
            if vol_pct <= 0.01 {
                Icon::VolumeMute
            } else if vol_pct < 0.5 {
                Icon::VolumeLow
            } else {
                Icon::VolumeHigh
            },
            false,
            UiAction::ToggleMute,
        ),
        (
            Icon::Queue,
            state.immersive_open && state.immersive_tab == ImmersiveTab::Queue,
            UiAction::SetImmersiveTab(ImmersiveTab::Queue),
        ),
        (
            Icon::Lyrics,
            state.immersive_open && state.immersive_tab == ImmersiveTab::Lyrics,
            UiAction::SetImmersiveTab(ImmersiveTab::Lyrics),
        ),
        (
            if state.is_loved { Icon::HeartFilled } else { Icon::Heart },
            state.is_loved,
            UiAction::ToggleLove,
        ),
    ];
    for (ic, lit, act) in right_btns {
        ix -= 28.0;
        let br = RectF::new(ix, cap.y + 21.0, 28.0, 28.0);
        if br.contains(mx, my) {
            gpu.fill_squircle(br, 14.0, pal.hover_wash);
        } else if lit && !matches!(ic, Icon::HeartFilled) {
            gpu.fill_squircle(br, 14.0, pal.accent_soft);
        }
        let col = if matches!(ic, Icon::HeartFilled) {
            color_rgba(HEART_PINK, 1.0)
        } else if lit {
            pal.accent_ink
        } else {
            pal.text_secondary
        };
        gpu.set_brush(col);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            ic,
            br.x + 14.0,
            br.y + 14.0,
            15.0,
            &gpu.brush.clone().into(),
        );
        // Clicking Queue/Lyrics icon when closed opens Immersive on that tab;
        // clicking it while the OTHER tab is open switches tabs (previously
        // Lyrics closed the whole overlay); clicking the active tab closes.
        let final_act = match act {
            UiAction::SetImmersiveTab(tab) => {
                if state.immersive_open && state.immersive_tab == tab {
                    UiAction::SetImmersive(false)
                } else {
                    UiAction::SetImmersiveTab(tab)
                }
            }
            other => other,
        };
        frame.push_hit(br, final_act, true);
        ix -= 4.0;
    }
    if let Some(cur_tr) = np_for_menu {
        ix -= 28.0;
        let mr = RectF::new(ix, cap.y + 21.0, 28.0, 28.0);
        if mr.contains(mx, my) {
            gpu.fill_squircle(mr, 14.0, pal.hover_wash);
        }
        gpu.set_brush(if mr.contains(mx, my) { pal.text_primary } else { pal.text_secondary });
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            Icon::More,
            mr.x + 14.0,
            mr.y + 14.0,
            15.0,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(
            mr,
            UiAction::OpenTrackMenu(cur_tr, mr.x, mr.y - 6.0),
            true,
        );
    }
}

// ---- Edge-to-Edge Full-Screen Cinema Mode Overlay (Mainline Nyx Canonical Cinema Layout) ----

fn render_cinema_overlay(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    w: f32,
    h: f32,
    frame: &mut UiFrame,
) {
    let cin_raw = state.cinema_anim;
    let cin_t = smoothstep01((cin_raw - 0.34) / 0.66);
    let mx = state.mouse_x;
    let my = state.mouse_y;
    let full = RectF::new(0.0, 0.0, w, h);
    let veil = if pal.is_light {
        color_rgba(0xf8faff, 0.44 * cin_raw)
    } else {
        color_rgba(0x090a10, 0.24 * cin_raw)
    };
    gpu.fill_squircle(full, 0.0, veil);

    // Always pre-compute exact resting Cinema cover rect on frame 0 so CinemaCover FLIP lands pixel-exact!
    let coll = state.cinema_collapse_anim;
    let deck_w = 396.0f32.min((w * 0.36).max(300.0));
    let body_w = (w - 112.0).min(1300.0);
    let body_x = (w - body_w) * 0.5;
    let left_x = lerp(body_x, (w - deck_w) * 0.5, coll);
    let deck_h = deck_w + 236.0;
    let top_y = ((h - deck_h) * 0.5 + 10.0).max(52.0);
    let cov_r = RectF::new(left_x, top_y, deck_w, deck_w);
    state.rect_cin_cover = Some(cov_r);

    // Non-overlapping Cinema choreography: wait until Shell has faded out before drawing Cinema controls & lyrics!
    if cin_t <= 0.01 {
        return;
    }
    frame.push_hit(full, UiAction::Occlude, false);

    let art = state.current_art_url();
    let hide_cov = state.artwork_flight.as_ref().is_some_and(|f| {
        matches!(
            f.target,
            FlightTarget::CinemaCover | FlightTarget::ImmersiveCover | FlightTarget::DockCover
        )
    });
    if !hide_cov {
        gpu.draw_directional_shadow(
            cov_r,
            16.0,
            1.22,
            pal.is_light,
            Some(pal.accent_solid_rgb),
            cin_t,
        );
        gpu.draw_squircle_artwork(cov_r, 16.0, &art, pal.card_bg, cin_t);
    }

    // Meta Row: Title/Artist left + [+] [Heart] [...] right
    let np = state.snap.now_playing.as_ref();
    let title = np.map(|t| t.title.as_str()).unwrap_or("尚未播放");
    let artist = np.map(|t| t.artist.as_str()).unwrap_or("");
    let album = np.map(|t| t.album.as_str()).unwrap_or("");
    let meta_y = cov_r.bottom() + 18.0;
    let mut tp = pal.text_primary;
    tp.a *= cin_t;
    let mut ts = pal.text_secondary;
    ts.a *= cin_t;
    let mut tm = pal.text_muted;
    tm.a *= cin_t;

    let cin_title_r = RectF::new(left_x, meta_y, deck_w - 92.0, 24.0);
    let cin_artist_r = RectF::new(left_x, meta_y + 24.0, deck_w - 92.0, 20.0);
    let cin_artist_hov = !artist.is_empty() && cin_artist_r.contains(mx, my);
    draw_selectable_text(
        gpu,
        state,
        pal,
        frame,
        "cin:title",
        title,
        cin_title_r,
        17.5,
        700,
        tp,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
    );
    if !artist.is_empty() {
        let mut cin_ac = pal.accent_ink;
        cin_ac.a *= cin_t;
        draw_selectable_text(
            gpu,
            state,
            pal,
            frame,
            "cin:artist",
            artist,
            cin_artist_r,
            13.5,
            if cin_artist_hov { 600 } else { 400 },
            if cin_artist_hov { cin_ac } else { ts },
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        frame.push_hit(
            cin_artist_r,
            UiAction::OpenArtist {
                name: artist.to_string(),
                id: None,
            },
            true,
        );
    }
    let love_r = RectF::new(left_x + deck_w - 60.0, meta_y + 8.0, 28.0, 28.0);
    let more_r = RectF::new(left_x + deck_w - 28.0, meta_y + 8.0, 28.0, 28.0);
    if love_r.contains(mx, my) {
        gpu.fill_squircle(love_r, 14.0, pal.hover_wash);
    }
    gpu.set_brush(if state.is_loved { color_rgba(HEART_PINK, cin_t) } else { ts });
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        if state.is_loved { Icon::HeartFilled } else { Icon::Heart },
        love_r.x + 14.0,
        love_r.y + 14.0,
        15.0,
        &gpu.brush.clone().into(),
    );
    frame.push_hit(love_r, UiAction::ToggleLove, true);
    if more_r.contains(mx, my) {
        gpu.fill_squircle(more_r, 14.0, pal.hover_wash);
    }
    gpu.set_brush(ts);
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        Icon::More,
        more_r.x + 14.0,
        more_r.y + 14.0,
        15.0,
        &gpu.brush.clone().into(),
    );
    if let Some(cur_tr) = np.cloned() {
        frame.push_hit(
            more_r,
            UiAction::OpenTrackMenu(cur_tr, more_r.right(), more_r.bottom() + 6.0),
            true,
        );
    }

    // Cinema Scrubber + Time / Album / Remaining (`tnum`)
    let pos = state.smooth_position_sec();
    let dur = state.snap.duration_sec;
    let pct = if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let seek_r = RectF::new(left_x, meta_y + 58.0, deck_w, 18.0);
    state.rect_cin_seek = Some(seek_r);
    draw_slider(
        gpu,
        seek_r,
        pct,
        4.5,
        12.0,
        pal.slider_track,
        pal.slider_fill,
        pal.play_knob,
        seek_r.contains(mx, my) || state.drag_target == DragTarget::CinemaSeek,
    );
    frame.push_hit(seek_r, UiAction::StartDrag(DragTarget::CinemaSeek), true);

    let time_y = seek_r.bottom() + 2.0;
    gpu.draw_text(
        &format_time(pos),
        RectF::new(left_x, time_y, 44.0, 16.0),
        11.0,
        400,
        tm,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        true,
    );
    gpu.draw_text(
        album,
        RectF::new(left_x + 48.0, time_y, deck_w - 96.0, 16.0),
        11.5,
        500,
        tm,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    let rem_str = if state.show_remaining_time && dur > 0.0 {
        format!("-{}", format_time((dur - pos).max(0.0)))
    } else {
        format_time(dur)
    };
    let rem_r = RectF::new(left_x + deck_w - 44.0, time_y, 44.0, 16.0);
    gpu.draw_text(
        &rem_str,
        rem_r,
        11.0,
        400,
        tm,
        false,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        true,
    );
    frame.push_hit(rem_r, UiAction::ToggleTimeMode, true);

    // Transport Row
    let tr_y = time_y + 42.0;
    let cx = left_x + deck_w * 0.5;
    let play_scale = state.play_press_spring.pos;
    for (bx, bsz, ic, isz, lit, act) in [
        (left_x + 24.0, 34.0, Icon::Shuffle, 16.0, state.snap.shuffle_mode > 0, UiAction::ToggleShuffle),
        (cx - 72.0, 38.0, Icon::Prev, 22.0, false, UiAction::Prev),
        (
            cx,
            46.0,
            if state.snap.playing { Icon::Pause } else { Icon::Play },
            28.0 * play_scale,
            false,
            UiAction::TogglePlay,
        ),
        (cx + 72.0, 38.0, Icon::Next, 22.0, false, UiAction::Next),
        (
            left_x + deck_w - 24.0,
            34.0,
            if state.snap.repeat_mode == 1 { Icon::RepeatOne } else { Icon::Repeat },
            16.0,
            state.snap.repeat_mode > 0,
            UiAction::CycleRepeat,
        ),
    ] {
        let br = RectF::new(bx - bsz * 0.5, tr_y - bsz * 0.5, bsz, bsz);
        if br.contains(mx, my) {
            gpu.fill_squircle(br, 10.0, pal.hover_wash);
        } else if lit {
            gpu.fill_squircle(br, 10.0, color_rgba(0xffffff, 0.14 * cin_t));
        }
        let col = if lit { pal.accent_ink } else { tp };
        gpu.set_brush(col);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            ic,
            bx,
            tr_y,
            isz,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(br, act, true);
    }

    // Volume Row
    let vol_y = tr_y + 38.0;
    let vol_pct = state.snap.volume.clamp(0.0, 1.0) as f32;
    let vol_r = RectF::new(left_x + 28.0, vol_y, deck_w - 56.0, 18.0);
    state.rect_cin_vol = Some(vol_r);
    gpu.set_brush(tm);
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        if vol_pct <= 0.01 { Icon::VolumeMute } else { Icon::VolumeLow },
        left_x + 10.0,
        vol_y + 9.0,
        14.0,
        &gpu.brush.clone().into(),
    );
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        Icon::VolumeHigh,
        left_x + deck_w - 10.0,
        vol_y + 9.0,
        14.0,
        &gpu.brush.clone().into(),
    );
    draw_slider(
        gpu,
        vol_r,
        vol_pct,
        4.0,
        11.0,
        pal.slider_track,
        pal.slider_fill,
        pal.play_knob,
        vol_r.contains(mx, my) || state.drag_target == DragTarget::CinemaVol,
    );
    frame.push_hit(vol_r, UiAction::StartDrag(DragTarget::CinemaVol), true);

    // Bottom Audio Device + Queue/Lyrics Panel Toggle Row
    let foot_y = vol_y + 34.0;
    let is_sp = state.active_platform == ActivePlatform::Spotify;
    let dev_r = RectF::new(left_x, foot_y, (deck_w - 82.0).max(120.0), 28.0);
    let dev_hov = is_sp && dev_r.contains(mx, my);
    if dev_hov {
        gpu.fill_squircle(dev_r, 8.0, color_rgba(SPOTIFY_GREEN, 0.16 * cin_t));
    }
    let dev_ic = if state.audio_device.kind == "headphones" && !is_sp {
        Icon::Headphones
    } else {
        Icon::Speaker
    };
    let dev_col = if is_sp {
        color_rgba(SPOTIFY_GREEN, (if dev_hov { 1.0 } else { 0.85 }) * cin_t)
    } else {
        tm
    };
    gpu.set_brush(dev_col);
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        dev_ic,
        left_x + 10.0,
        foot_y + 14.0,
        14.0,
        &gpu.brush.clone().into(),
    );
    let dev_lbl_owned: String;
    let dev_lbl = if is_sp {
        let name = state
            .spotify_active_device
            .as_ref()
            .map(|d| d.name.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("選擇播放裝置");
        dev_lbl_owned = format!("Spotify Connect · {name} ▾");
        dev_lbl_owned.as_str()
    } else if state.audio_device.name.is_empty() {
        "系統音訊輸出"
    } else {
        state.audio_device.name.as_str()
    };
    gpu.draw_text(
        dev_lbl,
        RectF::new(left_x + 24.0, foot_y, deck_w - 106.0, 28.0),
        12.0,
        if is_sp { 600 } else { 400 },
        if is_sp { dev_col } else { tm },
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    if is_sp && spotify_api::is_authorized() {
        frame.push_hit(dev_r, UiAction::ToggleSpotifyDeviceMenu, true);
    }
    let b_lyr = RectF::new(left_x + deck_w - 32.0, foot_y, 32.0, 28.0);
    let b_que = RectF::new(b_lyr.x - 38.0, foot_y, 32.0, 28.0);
    for (r, ic, tab) in [
        (b_que, Icon::Queue, ImmersiveTab::Queue),
        (b_lyr, Icon::Lyrics, ImmersiveTab::Lyrics),
    ] {
        let active = !state.cinema_right_collapsed && state.immersive_tab == tab;
        if active {
            gpu.fill_squircle(r, 8.0, color_rgba(0xffffff, 0.16 * cin_t));
        } else if r.contains(mx, my) {
            gpu.fill_squircle(r, 8.0, pal.hover_wash);
        }
        gpu.set_brush(if active { tp } else { tm });
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            ic,
            r.x + 16.0,
            r.y + 14.0,
            15.0,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(r, UiAction::ToggleCinemaPanel(tab), true);
    }

    // Right Column: Full-Height Hardware-Blurred Spring1D Lyrics / Queue
    let right_op = ((1.0 - coll * 1.45).clamp(0.0, 1.0)) * cin_t;
    if right_op > 0.02 {
        let rx = left_x + deck_w + 64.0;
        let rw = (body_x + body_w - rx).max(200.0);
        let right_r = RectF::new(rx, 58.0, rw, (h - 90.0).max(200.0));
        render_lyrics_or_queue(gpu, state, pal, right_r, true, right_op, frame);
    }

    // Bottom-right corner Separate Lyrics Source Pill & Translation Source Pill (Full-Screen Cinema Mode)
    if state.snap.now_playing.is_some() && cin_t > 0.15 {
        let tr_on = state.settings.lyrics_translation
            && state.translation_source_pref != TranslationSourcePref::Off;
        let tr_disp = if !tr_on {
            "翻譯：關閉 ▾".to_string()
        } else if state.translation_source_pref == TranslationSourcePref::Auto {
            if state.translation_source.is_empty() {
                "翻譯：自動最佳 ▾".to_string()
            } else {
                format!("翻譯：{} ▾", state.translation_source)
            }
        } else {
            format!("翻譯：{} ▾", state.translation_source_pref.label())
        };
        let tr_w = (tr_disp.chars().count() as f32 * 10.6 + 28.0).clamp(108.0, 240.0);
        let tr_r = RectF::new(w - tr_w - 26.0, h - 44.0, tr_w, 28.0);
        let tr_hov = tr_r.contains(mx, my) || state.translation_source_menu.is_some();
        let [ar, ag, ab] = pal.accent_solid_rgb;
        let tr_bg = if tr_on {
            D2D1_COLOR_F { r: ar, g: ag, b: ab, a: (if tr_hov { 0.36 } else { 0.24 }) * cin_t }
        } else {
            color_rgba(
                if pal.is_light { 0xffffff } else { 0x0f1119 },
                (if tr_hov { 0.46 } else { 0.30 }) * cin_t,
            )
        };
        let tr_bd = if tr_on {
            D2D1_COLOR_F { r: ar, g: ag, b: ab, a: (if tr_hov { 0.68 } else { 0.44 }) * cin_t }
        } else {
            color_rgba(
                if pal.is_light { 0x0f172a } else { 0xffffff },
                (if tr_hov { 0.30 } else { 0.16 }) * cin_t,
            )
        };
        gpu.fill_squircle(tr_r, 14.0, tr_bg);
        gpu.stroke_squircle(tr_r, 14.0, tr_bd, 1.0);
        gpu.draw_text(
            &tr_disp,
            RectF::new(tr_r.x + 10.0, tr_r.y, tr_r.w - 18.0, tr_r.h),
            11.5,
            if tr_on { 600 } else { 500 },
            if tr_on || tr_hov { tp } else { ts },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(
            tr_r,
            UiAction::ToggleTranslationSourceMenu(tr_r.right(), tr_r.y - 6.0, true),
            true,
        );

        let src_disp = if state.lyrics_source_pref == LyricsSourcePref::Auto {
            if state.lyrics_source.is_empty() {
                "歌詞：自動最佳 ▾".to_string()
            } else {
                format!("歌詞：{} ▾", state.lyrics_source)
            }
        } else {
            format!("歌詞：{} ▾", state.lyrics_source_pref.label())
        };
        let pw = (src_disp.chars().count() as f32 * 10.6 + 38.0).clamp(118.0, 250.0);
        let pr = RectF::new(tr_r.x - pw - 8.0, h - 44.0, pw, 28.0);
        let hov = pr.contains(mx, my) || state.lyrics_source_menu.is_some();
        gpu.fill_squircle(
            pr,
            14.0,
            color_rgba(
                if pal.is_light { 0xffffff } else { 0x0f1119 },
                (if hov { 0.46 } else { 0.30 }) * cin_t,
            ),
        );
        gpu.stroke_squircle(
            pr,
            14.0,
            color_rgba(
                if pal.is_light { 0x0f172a } else { 0xffffff },
                (if hov { 0.30 } else { 0.16 }) * cin_t,
            ),
            1.0,
        );
        gpu.set_brush(if hov { tp } else { ts });
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            Icon::Lyrics,
            pr.x + 14.0,
            pr.y + 14.0,
            12.5,
            &gpu.brush.clone().into(),
        );
        gpu.draw_text(
            &src_disp,
            RectF::new(pr.x + 26.0, pr.y, pr.w - 34.0, pr.h),
            11.5,
            500,
            if hov { tp } else { ts },
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        frame.push_hit(
            pr,
            UiAction::ToggleLyricsSourceMenu(pr.right(), pr.y - 6.0, true),
            true,
        );
    }

    // Cinema Topbar rendered LAST (highest z-order!) so scrolled lyrics can NEVER cover or block clicks!
    let topbar_r = RectF::new(0.0, 0.0, w, 46.0);
    frame.push_hit(topbar_r, UiAction::Occlude, false);
    frame.drag_caption_rect = RectF::new(0.0, 0.0, w - 160.0, 46.0);
    let handle_r = RectF::new(w * 0.5 - 24.0, 16.0, 48.0, 6.0);
    let handle_hit = handle_r.inset(-14.0, -12.0);
    gpu.fill_squircle(
        handle_r,
        3.0,
        color_rgba(
            if pal.is_light { 0x0f172a } else { 0xffffff },
            if handle_hit.contains(mx, my) { 0.62 * cin_t } else { 0.32 * cin_t },
        ),
    );
    frame.push_hit(handle_hit, UiAction::SetCinema(false), true);

    let mut rx = w - 12.0;
    for (ic, act, is_close) in [
        (Icon::WinClose, UiAction::WinClose, true),
        (Icon::WinMax, UiAction::WinMax, false),
        (Icon::WinMin, UiAction::WinMin, false),
        (Icon::Down, UiAction::SetCinema(false), false),
    ] {
        rx -= 32.0;
        let br = RectF::new(rx, 8.0, 30.0, 28.0);
        let hov = br.contains(mx, my);
        if hov {
            gpu.fill_squircle(
                br,
                8.0,
                if is_close { color_rgba(0xe81123, 0.95) } else { pal.hover_wash },
            );
        }
        let mut c = if hov && is_close { color_rgba(0xffffff, 1.0) } else { pal.text_secondary };
        c.a *= cin_t;
        gpu.set_brush(c);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            ic,
            br.x + 15.0,
            br.y + 14.0,
            13.0,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(br, act, true);
        rx -= 4.0;
    }
}

// ---- AM-Light Hardware-Blurred Spring1D Flowing Lyrics & Queue Panel ----

fn render_lyrics_or_queue(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    area: RectF,
    cinema: bool,
    panel_alpha: f32,
    frame: &mut UiFrame,
) {
    frame.lyrics_rect = area;
    let mx = state.mouse_x;
    let my = state.mouse_y;

    gpu.push_clip(RectF::new(
        area.x - 18.0,
        area.y,
        area.w + 28.0,
        area.h,
    ));

    match state.immersive_tab {
        ImmersiveTab::Lyrics => {
            if state.lyrics_loading {
                let mut tm = pal.text_muted;
                tm.a *= panel_alpha;
                gpu.draw_text(
                    "正在載入同步歌詞…",
                    RectF::new(area.x, area.y + 60.0, area.w, 30.0),
                    16.0,
                    500,
                    tm,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
            } else if state.lyrics_lines.is_empty() {
                let mut tm = pal.text_muted;
                tm.a *= panel_alpha;
                gpu.draw_text(
                    "此歌曲目前沒有提供歌詞",
                    RectF::new(area.x, area.y + 60.0, area.w, 30.0),
                    16.0,
                    500,
                    tm,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
            } else {
                // Active singing line blooms cleanly larger (~1.38x) than inactive lines with zero re-wrap jitter!
                let font_px = (state.settings.lyrics_size * if cinema { 1.36 } else { 1.28 })
                    .round()
                    .clamp(28.0, 50.0);
                let inactive_scale = 0.72f32;
                let max_w = (area.w - 28.0).max(160.0);
                let pos_ms = (state.smooth_position_sec() * 1000.0) as i64;
                let active_idx = state.current_active_lyric_idx();

                // Measure total & active line target Y for AM-Light Spring1D auto-scroll (42% viewport anchor)
                let show_tr = state.settings.lyrics_translation;
                let mut line_ys = Vec::with_capacity(state.lyrics_lines.len());
                let mut line_hs = Vec::with_capacity(state.lyrics_lines.len());
                let mut line_scales = Vec::with_capacity(state.lyrics_lines.len());
                let mut line_base_lhs = Vec::with_capacity(state.lyrics_lines.len());
                let mut line_tr_hs = Vec::with_capacity(state.lyrics_lines.len());
                let mut cur_y = 64.0f32;
                let mut active_center_y = None;

                for (i, line) in state.lyrics_lines.iter().enumerate() {
                    let text_lh = gpu
                        .create_lyric_layout(&line.text, max_w, font_px, 700)
                        .map(|(_, _, h)| h)
                        .unwrap_or(font_px * 1.32);
                    let is_active = active_idx == Some(i);
                    let is_hov_prev = state.hovered_lyric_idx == Some(i);
                    let focus = state
                        .lyric_focus_springs
                        .get(i)
                        .map(|s| s.pos.clamp(0.0, 1.0))
                        .unwrap_or(if is_active { 1.0 } else { 0.0 });
                    let use_karaoke = (is_active || focus > 0.25)
                        && state.settings.karaoke_words
                        && line.words.as_ref().is_some_and(|w| !w.is_empty());
                    let base_lh = if use_karaoke {
                        measure_karaoke_height(
                            gpu,
                            line.words.as_deref().unwrap_or(&[]),
                            max_w,
                            font_px,
                        )
                    } else {
                        text_lh
                    };
                    let l_scale = (lerp(inactive_scale, 1.0, focus)
                        + if is_hov_prev && !is_active { 0.05 } else { 0.0 })
                    .clamp(inactive_scale, 1.0);
                    let tr_h = if show_tr && !line.translation.is_empty() {
                        let tr_px = (font_px * 0.48 * l_scale).clamp(12.5, 20.0);
                        let mh = gpu
                            .create_lyric_layout(&line.translation, max_w, tr_px, 500)
                            .map(|(_, _, h)| h)
                            .unwrap_or(tr_px * 1.35);
                        mh + 5.0
                    } else {
                        0.0
                    };
                    let extra_bg = if line.bg_text.is_empty() {
                        0.0
                    } else {
                        font_px * 0.74 * l_scale
                    };
                    let row_h = base_lh * l_scale + tr_h + extra_bg + lerp(14.0, 26.0, focus);
                    line_ys.push(cur_y);
                    line_hs.push(row_h);
                    line_scales.push(l_scale);
                    line_base_lhs.push(base_lh);
                    line_tr_hs.push(tr_h);
                    if is_active {
                        active_center_y = Some(cur_y + row_h * 0.5);
                    }
                    cur_y += row_h + 6.0;
                }
                let total_h = cur_y + 220.0;
                let max_scroll = (total_h - area.h).max(0.0);
                state.lyrics_scroll_max = max_scroll;

                let user_override = state
                    .manual_lyrics_scroll_until
                    .is_some_and(|until| Instant::now() < until);
                if !user_override {
                    if let Some(acy) = active_center_y {
                        let desired = (acy - area.h * 0.42).clamp(0.0, max_scroll);
                        if !state.lyrics_scroll_initialized {
                            state.lyrics_scroll_spring.snap(desired);
                            state.lyrics_scroll_initialized = true;
                        } else {
                            state.lyrics_scroll_spring.set_target(desired);
                        }
                    }
                } else {
                    state.lyrics_scroll_spring.target =
                        state.lyrics_scroll_spring.target.clamp(0.0, max_scroll);
                }

                let scroll_y = state.lyrics_scroll_spring.pos.clamp(0.0, max_scroll);
                let mut new_hovered = None;
                let lines_count = state.lyrics_lines.len();

                for i in 0..lines_count {
                    let y = area.y + line_ys[i] - scroll_y;
                    let rh = line_hs[i];
                    let l_scale = line_scales[i];
                    let base_lh = line_base_lhs[i];
                    if y + rh < area.y - 30.0 || y > area.bottom() + 30.0 {
                        continue;
                    }

                    let row_r = RectF::new(area.x - 10.0, y - 6.0, max_w + 20.0, rh);
                    let is_hov = area.contains(mx, my) && row_r.contains(mx, my);
                    if is_hov {
                        new_hovered = Some(i);
                        gpu.fill_squircle(row_r, 12.0, pal.hover_wash);
                    }

                    let is_active = active_idx == Some(i);
                    let dist = active_idx.map(|a| a.abs_diff(i)).unwrap_or(99);
                    let focus = state
                        .lyric_focus_springs
                        .get(i)
                        .map(|s| s.pos.clamp(0.0, 1.0))
                        .unwrap_or(if is_active { 1.0 } else { 0.0 });
                    let blur_sigma = state
                        .lyric_blur_springs
                        .get(i)
                        .map(|s| s.pos.max(0.0))
                        .unwrap_or(if is_active || is_hov { 0.0 } else { 2.2 });

                    let base_op = match dist {
                        0 => 1.0,
                        1 => if pal.is_light { 0.50 } else { 0.46 },
                        2 => if pal.is_light { 0.36 } else { 0.30 },
                        3 => if pal.is_light { 0.27 } else { 0.22 },
                        _ => if pal.is_light { 0.20 } else { 0.16 },
                    };
                    let top_f = ((y - area.y - 4.0) / 62.0).clamp(0.0, 1.0);
                    let bot_f = ((area.bottom() - (y + rh) - 6.0) / 86.0).clamp(0.0, 1.0);
                    let edge_f = top_f * bot_f;
                    let op = lerp_clamped(base_op, 1.0, focus)
                        .max(if is_hov { 0.90 } else { 0.0 })
                        * edge_f
                        * panel_alpha;

                    if op > 0.01 {
                        let line = &state.lyrics_lines[i];
                        let mut text_col = pal.text_primary;
                        text_col.a = op;
                        let need_tf = (l_scale - 1.0).abs() > 0.002;
                        let scale_mat = Matrix3x2 {
                            M11: l_scale,
                            M12: 0.0,
                            M21: 0.0,
                            M22: l_scale,
                            M31: area.x * (1.0 - l_scale),
                            M32: y * (1.0 - l_scale),
                        };

                        if (is_active || focus > 0.25)
                            && state.settings.karaoke_words
                            && line.words.as_ref().is_some_and(|w| !w.is_empty())
                        {
                            let words = line.words.as_deref().unwrap_or(&[]);
                            gpu.begin_d2d();
                            if need_tf {
                                unsafe {
                                    gpu.dc.SetTransform(&scale_mat);
                                }
                            }
                            draw_karaoke_line(
                                gpu,
                                pal,
                                words,
                                pos_ms,
                                area.x,
                                y,
                                max_w,
                                font_px,
                                op,
                            );
                            if need_tf {
                                unsafe {
                                    gpu.dc.SetTransform(&Matrix3x2::identity());
                                }
                            }
                        } else if blur_sigma <= 0.35 || is_active || is_hov {
                            if let Some((layout, _, _)) =
                                gpu.create_lyric_layout(&line.text, max_w, font_px, 700)
                            {
                                gpu.begin_d2d();
                                if need_tf {
                                    unsafe {
                                        gpu.dc.SetTransform(&scale_mat);
                                    }
                                }
                                gpu.set_brush(text_col);
                                unsafe {
                                    gpu.dc.DrawTextLayout(
                                        Vector2 { X: area.x, Y: y },
                                        &layout,
                                        &gpu.brush,
                                        D2D1_DRAW_TEXT_OPTIONS_NO_SNAP
                                            | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                                    );
                                }
                                if need_tf {
                                    unsafe {
                                        gpu.dc.SetTransform(&Matrix3x2::identity());
                                    }
                                }
                            }
                        } else {
                            // TRUE Direct2D Hardware Gaussian-Blurred Cached Bitmap scaled cleanly!
                            let ckey = fnv1a64(
                                &line.text,
                                (max_w.round() as u64) << 16 | (font_px as u64),
                                if pal.is_light { 1 } else { 0 },
                            );
                            gpu.draw_blurred_lyric_line(
                                ckey,
                                &line.text,
                                area.x,
                                y,
                                max_w,
                                font_px,
                                blur_sigma,
                                l_scale,
                                text_col,
                            );
                        }

                        let mut sub_y = y + base_lh * l_scale + 6.0;
                        if show_tr && !line.translation.is_empty() {
                            let tr_px = (font_px * 0.48 * l_scale).clamp(12.5, 20.0);
                            let mut tr_c = pal.text_primary;
                            tr_c.a = op * if is_active || is_hov { 0.80 } else { 0.56 };
                            let tr_h = line_tr_hs[i].max(tr_px * 1.35);
                            if blur_sigma <= 0.35 || is_active || is_hov {
                                if let Some((tr_layout, _, _)) =
                                    gpu.create_lyric_layout(&line.translation, max_w, tr_px, 500)
                                {
                                    gpu.begin_d2d();
                                    gpu.set_brush(tr_c);
                                    unsafe {
                                        gpu.dc.DrawTextLayout(
                                            Vector2 { X: area.x, Y: sub_y },
                                            &tr_layout,
                                            &gpu.brush,
                                            D2D1_DRAW_TEXT_OPTIONS_NO_SNAP
                                                | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                                        );
                                    }
                                }
                            } else {
                                let tkey = fnv1a64(
                                    &line.translation,
                                    ((max_w.round() as u64) << 16 | (tr_px.round() as u64)) ^ 0x5452,
                                    if pal.is_light { 1 } else { 0 },
                                );
                                gpu.draw_blurred_lyric_line(
                                    tkey,
                                    &line.translation,
                                    area.x,
                                    sub_y,
                                    max_w,
                                    tr_px,
                                    (blur_sigma * 0.72).max(0.8),
                                    1.0,
                                    tr_c,
                                );
                            }
                            sub_y += tr_h;
                        }

                        if !line.bg_text.is_empty() {
                            let mut bg_c = pal.text_secondary;
                            bg_c.a *= op * 0.85;
                            let bg_px = (font_px * 0.56 * l_scale).max(13.0);
                            gpu.draw_text(
                                &line.bg_text,
                                RectF::new(area.x, sub_y, max_w, bg_px * 1.35),
                                bg_px,
                                600,
                                bg_c,
                                true,
                                DWRITE_TEXT_ALIGNMENT_LEADING,
                                false,
                            );
                        }
                    }

                    if let Some(ms) = state.lyrics_lines[i].start {
                        // Clip lyric hit region strictly to `area` so scrolled rows NEVER bleed over topbar/playbar!
                        let hit_top = row_r.y.max(area.y);
                        let hit_bot = row_r.bottom().min(area.bottom());
                        if hit_bot > hit_top {
                            frame.push_hit(
                                RectF::new(row_r.x, hit_top, (row_r.w - 18.0).max(40.0), hit_bot - hit_top),
                                UiAction::SeekTo((ms as f64) / 1000.0),
                                true,
                            );
                        }
                    }
                }
                state.hovered_lyric_idx = new_hovered;

                // Subtle lyrics source attribution at the bottom of the scroll
                if !state.lyrics_source.is_empty() {
                    let sy = area.y + cur_y + 12.0 - scroll_y;
                    if sy >= area.y && sy <= area.bottom() {
                        let mut sc = pal.text_muted;
                        sc.a *= 0.72 * panel_alpha;
                        gpu.draw_text(
                            &format!("歌詞來源：{}", state.lyrics_source),
                            RectF::new(area.x, sy, max_w, 20.0),
                            11.5,
                            400,
                            sc,
                            false,
                            DWRITE_TEXT_ALIGNMENT_LEADING,
                            false,
                        );
                    }
                }

                // Draggable right-edge scrollbar track & thumb
                if max_scroll > 40.0 {
                    let track_h = (area.h - 48.0).max(40.0);
                    let track_r = RectF::new(area.right() - 14.0, area.y + 24.0, 18.0, track_h);
                    state.rect_lyrics_track = Some(track_r);
                    let sb_active =
                        track_r.contains(mx, my) || state.drag_target == DragTarget::LyricsScroll;
                    let thumb_h = (track_h * (area.h / total_h)).clamp(44.0, 128.0);
                    let frac = (scroll_y / max_scroll).clamp(0.0, 1.0);
                    let ty = track_r.y + frac * (track_h - thumb_h);
                    let bar_rgb = if pal.is_light { 0x0f172a } else { 0xffffff };
                    if sb_active {
                        gpu.fill_squircle(
                            RectF::new(area.right() - 7.0, track_r.y, 7.0, track_h),
                            3.5,
                            color_rgba(bar_rgb, 0.08 * panel_alpha),
                        );
                    }
                    let tw = if sb_active { 7.0 } else { 4.5 };
                    gpu.fill_squircle(
                        RectF::new(area.right() - tw, ty, tw, thumb_h),
                        tw * 0.5,
                        color_rgba(bar_rgb, if sb_active { 0.56 } else { 0.24 } * panel_alpha),
                    );
                    frame.push_hit(track_r, UiAction::StartDrag(DragTarget::LyricsScroll), true);
                } else {
                    state.rect_lyrics_track = None;
                }
            }
        }
        ImmersiveTab::Queue => {
            let row_h = 54.0f32;
            let pitch = 58.0f32;
            let qlen = state.snap.queue.len();
            state.queue_scroll_max = ((qlen as f32) * pitch - area.h + 40.0).max(0.0);
            let sy = state.queue_scroll.pos.clamp(0.0, state.queue_scroll_max);
            let queue = state.snap.queue.clone();
            for (i, q) in queue.iter().enumerate() {
                let y = area.y + 12.0 + (i as f32) * pitch - sy;
                let rr = RectF::new(area.x, y, area.w - 12.0, row_h);
                if rr.bottom() < area.y - 20.0 || rr.y > area.bottom() + 20.0 {
                    continue;
                }
                let hov = area.contains(mx, my) && rr.contains(mx, my);
                if q.is_current {
                    gpu.fill_squircle(rr, 11.0, pal.accent_soft);
                } else if hov {
                    gpu.fill_squircle(rr, 11.0, pal.hover_wash);
                }
                let art_u = if !q.track.artwork_small.is_empty() {
                    q.track.artwork_small.as_str()
                } else {
                    q.track.artwork.as_str()
                };
                if !art_u.is_empty() {
                    state.ensure_art_loaded(art_u);
                }
                gpu.draw_squircle_artwork(
                    RectF::new(rr.x + 10.0, rr.y + 7.0, 40.0, 40.0),
                    7.0,
                    art_u,
                    pal.card_bg,
                    panel_alpha,
                );
                let mut tc = if q.is_current { pal.accent_ink } else { pal.text_primary };
                tc.a *= panel_alpha;
                let mut sc = pal.text_secondary;
                sc.a *= panel_alpha;
                gpu.draw_text(
                    &q.track.title,
                    RectF::new(rr.x + 62.0, rr.y + 8.0, rr.w - 76.0, 20.0),
                    13.5,
                    600,
                    tc,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                gpu.draw_text(
                    &q.track.artist,
                    RectF::new(rr.x + 62.0, rr.y + 28.0, rr.w - 76.0, 18.0),
                    12.0,
                    400,
                    sc,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                let hit_top = rr.y.max(area.y);
                let hit_bot = rr.bottom().min(area.bottom());
                if hit_bot > hit_top {
                    let hr = RectF::new(rr.x, hit_top, rr.w, hit_bot - hit_top);
                    frame.push_hit(hr, UiAction::PlayQueueIdx(q.queue_index), true);
                    frame.push_context_track(hr, q.track.clone());
                }
            }
        }
    }

    gpu.pop_clip();
}

fn measure_karaoke_height(
    gpu: &mut GpuEngine,
    words: &[TimedWord],
    max_w: f32,
    font_px: f32,
) -> f32 {
    let mut cx = 0.0f32;
    let mut cy = 0.0f32;
    let line_step = font_px * 1.32;
    let mut last_lh = line_step;
    for w in words {
        let txt = if cx == 0.0 {
            w.text.trim_start()
        } else {
            w.text.as_str()
        };
        if txt.is_empty() {
            continue;
        }
        let Some((_, word_w, lh)) = gpu.create_lyric_layout(txt, max_w, font_px, 700) else {
            continue;
        };
        if cx > 0.0 && cx + word_w > max_w {
            cx = 0.0;
            cy += line_step;
            let trimmed = w.text.trim_start();
            if let Some((_, tw, tlh)) = gpu.create_lyric_layout(trimmed, max_w, font_px, 700) {
                last_lh = tlh.max(line_step);
                cx += tw;
            }
            continue;
        }
        last_lh = lh.max(line_step);
        cx += word_w;
    }
    cy + last_lh
}

/// Native Apple Music pixel-level intra-glyph horizontal feathered linear gradient karaoke sweep!
/// Smoothly glides a velvety S-curve light edge *inside* every letter & kanji stroke at 240Hz (`NO_SNAP`),
/// preserving 100% native DirectWrite kerning, with smooth asymmetric float & CJK-attenuated frontier glow.
#[allow(clippy::too_many_arguments)]
fn draw_karaoke_line(
    gpu: &mut GpuEngine,
    pal: Palette,
    words: &[TimedWord],
    pos_ms: i64,
    x0: f32,
    y0: f32,
    max_w: f32,
    font_px: f32,
    line_alpha: f32,
) {
    gpu.begin_d2d();
    let mut cx = x0;
    let mut cy = y0;
    let line_step = font_px * 1.32;
    let pending_a = 0.34f32;
    // Soft feathered light frontier width (~1.05 em for silky Apple Music intra-glyph gradient!)
    let feather_px = (font_px * 1.05).clamp(22.0, 48.0);

    for w in words {
        let st = w.start.unwrap_or(0);
        // Ensure ultra-short kana/syllables still glide cleanly across the strokes instead of popping
        let raw_dur = (w.end.unwrap_or(st + 300) - st).max(115) as f32;
        let raw_prog = (pos_ms - st) as f32 / raw_dur;

        let initial_txt = if (cx - x0).abs() < 0.01 {
            w.text.trim_start()
        } else {
            w.text.as_str()
        };
        if initial_txt.is_empty() {
            continue;
        }
        let Some((mut layout, mut word_w, _)) = gpu.create_lyric_layout(initial_txt, max_w, font_px, 700) else {
            continue;
        };
        if cx > x0 && cx + word_w > x0 + max_w {
            cx = x0;
            cy += line_step;
            let trimmed = w.text.trim_start();
            if trimmed != initial_txt {
                if let Some((l2, w2, _)) = gpu.create_lyric_layout(trimmed, max_w, font_px, 700) {
                    layout = l2;
                    word_w = w2;
                }
            }
        }

        // Map progress across the full pixel span including leading/trailing feather margins
        // so p = 0.0 kisses the leftmost stroke and p = 1.0 completes the rightmost stroke seamlessly!
        let sweep_pad = feather_px * 0.50;
        let p_min = -(sweep_pad / word_w.max(8.0)) - 0.12;
        let p_max = 1.0 + (sweep_pad / word_w.max(8.0)) + 0.35;

        if raw_prog <= p_min || raw_prog >= p_max {
            let a = (if raw_prog >= p_max { 1.0 } else { pending_a }) * line_alpha;
            let mut c = pal.text_primary;
            c.a = a;
            gpu.set_brush(c);
            unsafe {
                gpu.dc.DrawTextLayout(
                    Vector2 { X: cx, Y: cy },
                    &layout,
                    &gpu.brush,
                    D2D1_DRAW_TEXT_OPTIONS_NO_SNAP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );
            }
            cx += word_w;
            continue;
        }

        // Continuous subpixel frontier X across [cx - sweep_pad .. cx + word_w + sweep_pad]
        let p_sweep = raw_prog.clamp(-0.25, 1.35);
        let frontier_x = lerp(cx - sweep_pad, cx + word_w + sweep_pad, p_sweep.clamp(0.0, 1.0));
        let grad_start_x = frontier_x - feather_px * 0.55;
        let grad_end_x = frontier_x + feather_px * 0.45;

        // Smooth asymmetric word lift: glides gently up (-2.4px) as light enters, settles gracefully after 1.0
        let lift_env = if raw_prog < 0.0 {
            0.0
        } else if raw_prog < 0.35 {
            let t = raw_prog / 0.35;
            t * t * (3.0 - 2.0 * t)
        } else if raw_prog < 0.85 {
            1.0
        } else if raw_prog < 1.35 {
            let t = 1.0 - (raw_prog - 0.85) / 0.50;
            t * t * (3.0 - 2.0 * t)
        } else {
            0.0
        };
        let lift = lift_env * 1.6;

        // Average CJK stroke-density attenuation for subtle moving frontier luminance (zero overexposure on dense kanji)
        let mut att_sum = 0.0f32;
        let mut att_cnt = 0u32;
        for ch in w.text.chars() {
            if !ch.is_whitespace() {
                att_sum += cjk_stroke_attenuation(ch);
                att_cnt += 1;
            }
        }
        let avg_att = if att_cnt > 0 { att_sum / att_cnt as f32 } else { 1.0 };
        let crest = if raw_prog > -0.05 && raw_prog < 1.10 {
            let u = ((raw_prog + 0.05) / 1.15).clamp(0.0, 1.0);
            (u * std::f32::consts::PI).sin()
        } else {
            0.0
        };
        let glow_alpha = crest * avg_att * 0.20 * line_alpha;

        gpu.draw_karaoke_word_sweep(
            &layout,
            cx,
            cy - lift,
            grad_start_x,
            grad_end_x,
            pal.is_light,
            line_alpha,
            frontier_x,
            feather_px * 0.72,
            glow_alpha,
        );

        cx += word_w;
    }
}

fn render_artwork_flight(gpu: &mut GpuEngine, state: &AppState, pal: Palette) {
    let Some(ref f) = state.artwork_flight else {
        return;
    };
    let to_rect = match f.target {
        FlightTarget::ImmersiveCover => state.rect_imm_cover,
        FlightTarget::DockCover => state.rect_dock_cover,
        FlightTarget::CinemaCover => state.rect_cin_cover,
        FlightTarget::DetailHero => state.rect_detail_hero,
        FlightTarget::Card(ref key) => state.card_rects.get(key).copied(),
    };
    let Some(to) = to_rect else { return; };
    let prog = f.track.sample(Instant::now());
    let cur = RectF::lerp(f.from_rect, to, prog);
    let r = lerp(f.from_radius, f.to_radius, prog);
    let s = (cur.w / 320.0).clamp(0.3, 1.25);
    gpu.draw_directional_shadow(cur, r, s, pal.is_light, Some(pal.accent_solid_rgb), 1.0);
    gpu.draw_squircle_artwork(cur, r, &f.artwork_url, pal.card_hover, 1.0);
}

fn render_track_context_menu(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    w: f32,
    h: f32,
    frame: &mut UiFrame,
) {
    let Some(menu) = state.track_menu.clone() else {
        return;
    };
    let t = crate::physics::nyx_spring(
        Instant::now().duration_since(menu.opened_at).as_secs_f32() / 0.18,
    );
    let mx = state.mouse_x;
    let my = state.mouse_y;

    // Full-screen invisible scrim: clicking outside closes the menu cleanly
    frame.push_hit(RectF::new(0.0, 0.0, w, h), UiAction::CloseTrackMenu, false);

    let tr = &menu.track;
    let is_loved = state.is_track_loved(tr);
    let has_artist = !tr.artist.trim().is_empty();
    let can_edit_playlists =
        state.active_platform != ActivePlatform::Spotify && tr.kind != "spotify-track";
    let playlists = state.playlists.clone();
    let shown_pls = playlists.len().min(12);
    let pl_extra_h = if can_edit_playlists && menu.show_playlists {
        (shown_pls as f32) * 30.0 + 36.0
    } else {
        0.0
    };

    let base_items = if has_artist { 7 } else { 6 };
    let item_count = if can_edit_playlists {
        base_items
    } else {
        base_items - 1
    };
    let menu_w = 248.0f32;
    let header_h = 48.0f32;
    let row_h = 34.0f32;
    let menu_h = header_h + (item_count as f32) * row_h + pl_extra_h + 16.0;

    let px = (menu.x - menu_w * 0.85).clamp(14.0, (w - menu_w - 14.0).max(14.0));
    let mut py = menu.y;
    if py + menu_h > h - 14.0 {
        py = (menu.y - menu_h - 8.0).clamp(48.0, (h - menu_h - 14.0).max(48.0));
    }
    py = py.clamp(48.0, (h - menu_h - 14.0).max(48.0));
    let mr = RectF::new(px, py + (1.0 - t) * -6.0, menu_w, menu_h);

    gpu.draw_directional_shadow(mr, 16.0, 0.90, pal.is_light, None, t);
    gpu.draw_liquid_glass(GlassParams {
        rect: mr,
        radius: 16.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.44 } else { 0.38 },
        refraction_px: 13.0,
        dispersion_px: 1.6,
        accent_rgb: pal.accent_solid_rgb,
        accent_mix: 0.22,
        extra_glow: 0.18,
    });
    gpu.fill_squircle(
        mr,
        16.0,
        color_rgba(
            if pal.is_light { 0xffffff } else { 0x10121b },
            if pal.is_light { 0.22 * t } else { 0.16 * t },
        ),
    );
    gpu.stroke_squircle(
        mr,
        16.0,
        color_rgba(
            if pal.is_light { 0xffffff } else { 0xffffff },
            if pal.is_light { 0.72 * t } else { 0.22 * t },
        ),
        1.0,
    );
    frame.push_hit(mr, UiAction::Occlude, false);

    // Mini track header
    let art_u = if !tr.artwork_small.is_empty() {
        tr.artwork_small.as_str()
    } else {
        tr.artwork.as_str()
    };
    if !art_u.is_empty() {
        state.ensure_art_loaded(art_u);
    }
    let art_r = RectF::new(mr.x + 12.0, mr.y + 10.0, 28.0, 28.0);
    gpu.draw_squircle_artwork(art_r, 6.0, art_u, pal.card_bg, t);
    let mut tp = pal.text_primary;
    tp.a *= t;
    let mut ts = pal.text_secondary;
    ts.a *= t;
    let mut tm = pal.text_muted;
    tm.a *= t;
    gpu.draw_text(
        &tr.title,
        RectF::new(art_r.right() + 9.0, mr.y + 8.0, menu_w - 60.0, 17.0),
        12.0,
        600,
        tp,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        &tr.artist,
        RectF::new(art_r.right() + 9.0, mr.y + 24.0, menu_w - 60.0, 15.0),
        10.5,
        400,
        tm,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );

    // Divider
    gpu.fill_squircle(
        RectF::new(mr.x + 12.0, mr.y + header_h - 1.0, menu_w - 24.0, 1.0),
        0.5,
        pal.border_subtle,
    );

    let mut cy = mr.y + header_h + 6.0;
    let draw_item = |gpu: &mut GpuEngine,
                     frame: &mut UiFrame,
                     cy: &mut f32,
                     icon: Icon,
                     icon_col: D2D1_COLOR_F,
                     label: &str,
                     trailing: Option<&str>,
                     action: UiAction| {
        let ir = RectF::new(mr.x + 7.0, *cy, menu_w - 14.0, row_h);
        let hov = ir.contains(mx, my);
        if hov {
            gpu.fill_squircle(ir, 8.0, pal.hover_wash);
        }
        gpu.set_brush(icon_col);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            icon,
            ir.x + 16.0,
            ir.y + row_h * 0.5,
            14.0,
            &gpu.brush.clone().into(),
        );
        gpu.draw_text(
            label,
            RectF::new(ir.x + 34.0, ir.y, ir.w - 58.0, row_h),
            12.5,
            500,
            tp,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        if let Some(tr_lbl) = trailing {
            gpu.draw_text(
                tr_lbl,
                RectF::new(ir.right() - 24.0, ir.y, 16.0, row_h),
                11.0,
                600,
                tm,
                false,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                false,
            );
        }
        frame.push_hit(ir, action, true);
        *cy += row_h;
    };

    // 1. Love / Unlove
    draw_item(
        gpu,
        frame,
        &mut cy,
        if is_loved { Icon::HeartFilled } else { Icon::Heart },
        if is_loved { color_rgba(HEART_PINK, t) } else { pal.accent_ink },
        if is_loved { "取消喜愛這首歌" } else { "喜愛這首歌" },
        None,
        UiAction::ToggleLoveTrack(tr.clone()),
    );

    // 2. Add to Playlist (expandable inline list; Apple Music only until Spotify playlist write exists)
    if can_edit_playlists {
        draw_item(
            gpu,
            frame,
            &mut cy,
            Icon::Plus,
            pal.accent_ink,
            "加入播放列表",
            Some(if menu.show_playlists { "▾" } else { "▸" }),
            UiAction::ToggleMenuPlaylists,
        );

        if menu.show_playlists {
        let box_h = (shown_pls as f32) * 30.0 + 30.0;
        let sub_r = RectF::new(mr.x + 10.0, cy, menu_w - 20.0, box_h);
        gpu.fill_squircle(
            sub_r,
            10.0,
            color_rgba(
                if pal.is_light { 0x0f172a } else { 0xffffff },
                if pal.is_light { 0.06 * t } else { 0.08 * t },
            ),
        );
        gpu.stroke_squircle(sub_r, 10.0, pal.border_subtle, 0.8);
        let mut sy = cy + 2.0;
        for pl in playlists.iter().take(12) {
            let pr = RectF::new(sub_r.x + 4.0, sy, sub_r.w - 8.0, 28.0);
            if pr.contains(mx, my) {
                gpu.fill_squircle(pr, 6.0, pal.hover_wash);
            }
            gpu.draw_text(
                &pl.name,
                RectF::new(pr.x + 10.0, pr.y, pr.w - 16.0, 28.0),
                12.0,
                500,
                tp,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            frame.push_hit(
                pr,
                UiAction::AddTrackToPlaylist {
                    playlist_id: pl.id.clone(),
                    playlist_name: pl.name.clone(),
                    track: tr.clone(),
                },
                true,
            );
            sy += 30.0;
        }
        let new_r = RectF::new(sub_r.x + 4.0, sy, sub_r.w - 8.0, 26.0);
        if new_r.contains(mx, my) {
            gpu.fill_squircle(new_r, 6.0, pal.accent_soft);
        }
        gpu.draw_text(
            "＋ 建立新播放列表…",
            RectF::new(new_r.x + 10.0, new_r.y, new_r.w - 16.0, 26.0),
            12.0,
            600,
            pal.accent_ink,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
            frame.push_hit(
                new_r,
                UiAction::OpenCreatePlaylistModal(Some(tr.clone())),
                true,
            );
            cy += box_h + 6.0;
        }
    }

    // 3. Add to Library
    draw_item(
        gpu,
        frame,
        &mut cy,
        Icon::Songs,
        ts,
        "加入資料庫",
        None,
        UiAction::AddToLibrary {
            col_type: "songs".to_string(),
            id: tr.id.clone(),
            catalog_id: tr.catalog_id.clone(),
            label: tr.title.clone(),
        },
    );

    // 4. Play Next
    draw_item(
        gpu,
        frame,
        &mut cy,
        Icon::Play,
        ts,
        "下一首播放",
        None,
        UiAction::QueueTrack {
            track: tr.clone(),
            play_next: true,
        },
    );

    // 5. Play Later
    draw_item(
        gpu,
        frame,
        &mut cy,
        Icon::Queue,
        ts,
        "稍後播放",
        None,
        UiAction::QueueTrack {
            track: tr.clone(),
            play_next: false,
        },
    );

    // 6. Go to Artist
    if has_artist {
        draw_item(
            gpu,
            frame,
            &mut cy,
            Icon::Radio,
            ts,
            "前往藝人頁面",
            None,
            UiAction::OpenArtist {
                name: tr.artist.clone(),
                id: None,
            },
        );
    }

    // 7. Copy Title & Artist
    let copy_str = if has_artist {
        format!("{} - {}", tr.title, tr.artist)
    } else {
        tr.title.clone()
    };
    draw_item(
        gpu,
        frame,
        &mut cy,
        Icon::Lyrics,
        ts,
        "複製歌名與藝人",
        None,
        UiAction::CopyText(copy_str),
    );
}

fn render_create_playlist_modal(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    w: f32,
    h: f32,
    frame: &mut UiFrame,
) {
    let Some(ref modal) = state.create_playlist_modal else {
        return;
    };
    let t = crate::physics::nyx_spring(
        Instant::now().duration_since(modal.opened_at).as_secs_f32() / 0.22,
    );
    // Dimmed backdrop
    let full = RectF::new(0.0, 0.0, w, h);
    gpu.fill_squircle(full, 0.0, color_rgba(0x05060c, 0.48 * t));
    frame.push_hit(full, UiAction::CloseCreatePlaylistModal, false);

    let mw = 390.0f32;
    let mh = if modal.pending_track.is_some() { 196.0 } else { 174.0 };
    let mr = RectF::new(
        (w - mw) * 0.5,
        (h - mh) * 0.5 + (1.0 - t) * 12.0,
        mw,
        mh,
    );
    gpu.draw_directional_shadow(mr, 18.0, 1.0, pal.is_light, None, t);
    gpu.draw_liquid_glass(GlassParams {
        rect: mr,
        radius: 18.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.48 } else { 0.44 },
        refraction_px: 14.0,
        dispersion_px: 1.6,
        accent_rgb: pal.accent_solid_rgb,
        accent_mix: 0.22,
        extra_glow: 0.16,
    });
    gpu.fill_squircle(
        mr,
        18.0,
        color_rgba(
            if pal.is_light { 0xffffff } else { 0x10121c },
            if pal.is_light { 0.28 * t } else { 0.20 * t },
        ),
    );
    gpu.stroke_squircle(
        mr,
        18.0,
        color_rgba(0xffffff, if pal.is_light { 0.78 * t } else { 0.22 * t }),
        1.0,
    );
    frame.push_hit(mr, UiAction::Occlude, false);

    gpu.draw_text(
        "建立新播放列表",
        RectF::new(mr.x + 22.0, mr.y + 18.0, mw - 44.0, 26.0),
        17.0,
        700,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let mut iy = mr.y + 52.0;
    if let Some(ref tr) = modal.pending_track {
        gpu.draw_text(
            &format!("建立後自動加入「{}」", tr.title),
            RectF::new(mr.x + 22.0, mr.y + 46.0, mw - 44.0, 20.0),
            12.0,
            400,
            pal.text_secondary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        iy = mr.y + 74.0;
    }

    let in_r = RectF::new(mr.x + 22.0, iy, mw - 44.0, 38.0);
    let foc = state.focused_input == InputField::NewPlaylistName;
    gpu.fill_squircle(in_r, 10.0, pal.input_bg);
    gpu.stroke_squircle(
        in_r,
        10.0,
        if foc { pal.accent_ink } else { pal.border_subtle },
        if foc { 1.4 } else { 1.0 },
    );
    let text_r = in_r.inset(12.0, 0.0);
    let val = &state.new_playlist_input;
    let sel_id = fnv1a64("input:new_playlist", 1, 0);
    if foc && state.input_all_selected && !val.is_empty() {
        let mut hl = pal.accent_solid;
        hl.a = if pal.is_light { 0.30 } else { 0.44 };
        gpu.draw_text_selection_highlight(
            val,
            text_r,
            13.0,
            400,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            0,
            val.encode_utf16().count(),
            hl,
        );
    }
    let disp = if val.is_empty() {
        if foc { "" } else { "輸入播放列表名稱…" }
    } else {
        val.as_str()
    };
    gpu.draw_text(
        disp,
        text_r,
        13.0,
        400,
        if val.is_empty() { pal.text_muted } else { pal.text_primary },
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    if foc && !state.input_all_selected {
        gpu.draw_text_caret(
            val,
            text_r,
            13.0,
            400,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            val.encode_utf16().count(),
            pal.accent_ink,
        );
    }
    frame.push_hit(in_r, UiAction::FocusInput(InputField::NewPlaylistName), true);
    frame.push_selectable(
        sel_id,
        text_r,
        val,
        13.0,
        400,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        true,
    );

    let by = mr.bottom() - 52.0;
    let ok_r = RectF::new(mr.right() - 102.0, by, 80.0, 34.0);
    let cancel_r = RectF::new(ok_r.x - 86.0, by, 76.0, 34.0);
    gpu.fill_squircle(cancel_r, 10.0, pal.card_bg);
    gpu.stroke_squircle(cancel_r, 10.0, pal.border_subtle, 1.0);
    gpu.draw_text(
        "取消",
        cancel_r,
        13.0,
        600,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(cancel_r, UiAction::CloseCreatePlaylistModal, true);

    gpu.fill_squircle(ok_r, 10.0, pal.accent_solid);
    gpu.draw_text(
        "建立",
        ok_r,
        13.0,
        600,
        color_rgba(0xffffff, 1.0),
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(ok_r, UiAction::SubmitCreatePlaylist, true);
}

fn render_spotify_device_menu(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    w: f32,
    h: f32,
    frame: &mut UiFrame,
) {
    let mx = state.mouse_x;
    let my = state.mouse_y;
    frame.push_hit(
        RectF::new(0.0, 0.0, w, h),
        UiAction::CloseSpotifyDeviceMenu,
        false,
    );

    let devs = &state.spotify_devices;
    let menu_w = 304.0f32;
    let header_h = 44.0f32;
    let row_h = 42.0f32;
    let body_h = if devs.is_empty() {
        62.0
    } else {
        (devs.len().min(10) as f32) * row_h + 8.0
    };
    let footer_h = 54.0f32;
    let menu_h = header_h + body_h + footer_h + 6.0;

    let (px, py) = if state.cinema_mode {
        (56.0f32, (h - menu_h - 86.0).clamp(54.0, (h - menu_h - 16.0).max(54.0)))
    } else {
        ((w - menu_w - 116.0).clamp(16.0, (w - menu_w - 16.0).max(16.0)), 48.0)
    };
    let mr = RectF::new(px, py, menu_w, menu_h);

    gpu.draw_directional_shadow(mr, 16.0, 0.90, pal.is_light, None, 1.0);
    gpu.draw_liquid_glass(GlassParams {
        rect: mr,
        radius: 16.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.46 } else { 0.42 },
        refraction_px: 13.0,
        dispersion_px: 1.5,
        accent_rgb: [0.11, 0.72, 0.33],
        accent_mix: 0.22,
        extra_glow: 0.16,
    });
    gpu.fill_squircle(
        mr,
        16.0,
        color_rgba(
            if pal.is_light { 0xffffff } else { 0x0e1417 },
            if pal.is_light { 0.24 } else { 0.18 },
        ),
    );
    gpu.stroke_squircle(mr, 16.0, color_rgba(SPOTIFY_GREEN, 0.45), 1.0);
    frame.push_hit(mr, UiAction::Occlude, false);

    // Header + Refresh button
    gpu.draw_text(
        "Spotify Connect 裝置",
        RectF::new(mr.x + 14.0, mr.y + 10.0, menu_w - 94.0, 24.0),
        13.0,
        700,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let ref_r = RectF::new(mr.right() - 74.0, mr.y + 9.0, 60.0, 26.0);
    let ref_hov = ref_r.contains(mx, my);
    gpu.fill_squircle(ref_r, 8.0, if ref_hov { pal.hover_wash } else { pal.input_bg });
    gpu.stroke_squircle(ref_r, 8.0, pal.border_subtle, 0.9);
    gpu.draw_text(
        "重新整理",
        ref_r,
        11.0,
        600,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(ref_r, UiAction::RefreshSpotifyDevices, true);

    gpu.fill_squircle(
        RectF::new(mr.x + 12.0, mr.y + header_h - 1.0, menu_w - 24.0, 1.0),
        0.5,
        pal.border_subtle,
    );

    if devs.is_empty() {
        gpu.draw_text(
            "找不到作用中的 Spotify 裝置\n點下方即可啟動內建「Nyx Soloist」直接出聲",
            RectF::new(mr.x + 16.0, mr.y + header_h + 10.0, menu_w - 32.0, 44.0),
            12.0,
            400,
            pal.text_muted,
            true,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
    } else {
        let mut cy = mr.y + header_h + 6.0;
        for d in devs.iter().take(10) {
            let rr = RectF::new(mr.x + 8.0, cy, menu_w - 16.0, row_h - 4.0);
            let hov = rr.contains(mx, my);
            if d.is_active {
                gpu.fill_squircle(
                    rr,
                    10.0,
                    color_rgba(SPOTIFY_GREEN, if pal.is_light { 0.14 } else { 0.22 }),
                );
            } else if hov {
                gpu.fill_squircle(rr, 10.0, pal.hover_wash);
            }
            gpu.fill_squircle(
                RectF::new(rr.x + 12.0, rr.y + (rr.h - 8.0) * 0.5, 8.0, 8.0),
                4.0,
                if d.is_active { color_rgba(SPOTIFY_GREEN, 1.0) } else { pal.text_muted },
            );
            gpu.draw_text(
                &d.name,
                RectF::new(rr.x + 28.0, rr.y + 4.0, rr.w - 84.0, 17.0),
                12.5,
                if d.is_active { 700 } else { 500 },
                if d.is_active {
                    color_rgba(if pal.is_light { 0x0d5c2b } else { 0x86efac }, 1.0)
                } else {
                    pal.text_primary
                },
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            gpu.draw_text(
                &d.device_type,
                RectF::new(rr.x + 28.0, rr.y + 20.0, rr.w - 84.0, 14.0),
                10.5,
                400,
                pal.text_muted,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            if d.is_active {
                gpu.draw_text(
                    "使用中",
                    RectF::new(rr.right() - 56.0, rr.y, 46.0, rr.h),
                    11.0,
                    600,
                    color_rgba(SPOTIFY_GREEN, 1.0),
                    false,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                    false,
                );
            }
            frame.push_hit(
                rr,
                UiAction::TransferSpotifyDevice(d.id.clone(), d.name.clone()),
                true,
            );
            cy += row_h;
        }
    }

    // Footer bar: Official Spotify Soloist lossless audio engine status
    let fy = mr.bottom() - footer_h - 4.0;
    gpu.fill_squircle(
        RectF::new(mr.x + 12.0, fy, menu_w - 24.0, 1.0),
        0.5,
        pal.border_subtle,
    );
    let f_inner = RectF::new(mr.x + 10.0, fy + 9.0, menu_w - 20.0, 38.0);
    match &state.soloist_status {
        SoloistStatus::Ready => {
            gpu.fill_squircle(
                RectF::new(f_inner.x + 8.0, f_inner.y + 15.0, 7.0, 7.0),
                3.5,
                color_rgba(SPOTIFY_GREEN, 1.0),
            );
            let sq = spotify_soloist::quality_short_label(&state.settings.spotify_audio_quality);
            let sq_detail = if state.settings.spotify_audio_quality == "lossless" {
                "Soloist 無損運行中 · 24-bit".to_string()
            } else {
                format!("Soloist 引擎運行中 · {sq}")
            };
            gpu.draw_text(
                &sq_detail,
                RectF::new(f_inner.x + 22.0, f_inner.y, f_inner.w - 80.0, f_inner.h),
                11.5,
                600,
                color_rgba(if pal.is_light { 0x0d5c2b } else { 0x86efac }, 1.0),
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            let stop_r = RectF::new(f_inner.right() - 52.0, f_inner.y + 6.0, 48.0, 26.0);
            let stop_hov = stop_r.contains(mx, my);
            gpu.fill_squircle(stop_r, 8.0, if stop_hov { pal.hover_wash } else { pal.input_bg });
            gpu.stroke_squircle(stop_r, 8.0, pal.border_subtle, 0.9);
            gpu.draw_text(
                "停止",
                stop_r,
                11.0,
                600,
                pal.text_secondary,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(stop_r, UiAction::StopSoloist, true);
        }
        SoloistStatus::WaitingPair | SoloistStatus::Downloading | SoloistStatus::Starting => {
            gpu.fill_squircle(
                RectF::new(f_inner.x + 8.0, f_inner.y + 15.0, 7.0, 7.0),
                3.5,
                color_rgba(0xf59e0b, 1.0),
            );
            let txt = match state.soloist_status {
                SoloistStatus::WaitingPair => "請於官方 App 選「Nyx Soloist」配對",
                SoloistStatus::Downloading => "下載官方 Soloist 中…",
                _ => "啟動 Soloist 引擎中…",
            };
            gpu.draw_text(
                txt,
                RectF::new(f_inner.x + 22.0, f_inner.y, f_inner.w - 80.0, f_inner.h),
                11.0,
                600,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            let cancel_r = RectF::new(f_inner.right() - 52.0, f_inner.y + 6.0, 48.0, 26.0);
            gpu.fill_squircle(cancel_r, 8.0, pal.input_bg);
            gpu.stroke_squircle(cancel_r, 8.0, pal.border_subtle, 0.9);
            gpu.draw_text(
                "停止",
                cancel_r,
                11.0,
                600,
                pal.text_secondary,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(cancel_r, UiAction::StopSoloist, true);
        }
        SoloistStatus::Stopped | SoloistStatus::Error(_) if spotify_soloist::has_api_key() => {
            let hov = f_inner.contains(mx, my);
            gpu.fill_squircle(
                f_inner,
                10.0,
                color_rgba(
                    SPOTIFY_GREEN,
                    if hov {
                        if pal.is_light { 0.24 } else { 0.30 }
                    } else if pal.is_light {
                        0.14
                    } else {
                        0.18
                    },
                ),
            );
            gpu.stroke_squircle(
                f_inner,
                10.0,
                color_rgba(SPOTIFY_GREEN, if hov { 0.72 } else { 0.45 }),
                1.0,
            );
            gpu.draw_text(
                "＋ 啟動 Soloist 無損引擎「Nyx Soloist」",
                f_inner,
                11.5,
                700,
                color_rgba(if pal.is_light { 0x0d5c2b } else { 0x86efac }, 1.0),
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(f_inner, UiAction::StartSoloist, true);
        }
        _ => {
            let hov = f_inner.contains(mx, my);
            gpu.fill_squircle(
                f_inner,
                10.0,
                color_rgba(
                    SPOTIFY_GREEN,
                    if hov {
                        if pal.is_light { 0.24 } else { 0.30 }
                    } else if pal.is_light {
                        0.14
                    } else {
                        0.18
                    },
                ),
            );
            gpu.stroke_squircle(
                f_inner,
                10.0,
                color_rgba(SPOTIFY_GREEN, if hov { 0.72 } else { 0.45 }),
                1.0,
            );
            gpu.draw_text(
                "前往設定貼上 Soloist API Key 啟用無損",
                f_inner,
                11.3,
                700,
                color_rgba(if pal.is_light { 0x0d5c2b } else { 0x86efac }, 1.0),
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(f_inner, UiAction::Nav(ActiveView::Settings), true);
        }
    }
}

fn render_lyrics_source_menu(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    w: f32,
    h: f32,
    frame: &mut UiFrame,
) {
    let Some((ax, ay, open_up)) = state.lyrics_source_menu else {
        return;
    };
    let mx = state.mouse_x;
    let my = state.mouse_y;
    frame.push_hit(
        RectF::new(0.0, 0.0, w, h),
        UiAction::CloseLyricsSourceMenu,
        false,
    );

    let items = LyricsSourcePref::ALL;
    let menu_w = 228.0f32;
    let header_h = 36.0f32;
    let row_h = 33.0f32;
    let menu_h = header_h + (items.len() as f32) * row_h + 12.0;

    let px = if open_up {
        (ax - menu_w).clamp(16.0, (w - menu_w - 16.0).max(16.0))
    } else {
        ax.clamp(16.0, (w - menu_w - 16.0).max(16.0))
    };
    let py = if open_up {
        (ay - menu_h).clamp(48.0, (h - menu_h - 16.0).max(48.0))
    } else if ay + menu_h > h - 18.0 {
        (ay - menu_h - 36.0).clamp(48.0, (h - menu_h - 16.0).max(48.0))
    } else {
        ay.clamp(48.0, (h - menu_h - 16.0).max(48.0))
    };
    let mr = RectF::new(px, py, menu_w, menu_h);

    gpu.draw_directional_shadow(mr, 16.0, 0.90, pal.is_light, None, 1.0);
    gpu.draw_liquid_glass(GlassParams {
        rect: mr,
        radius: 16.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.44 } else { 0.38 },
        refraction_px: 13.0,
        dispersion_px: 1.6,
        accent_rgb: pal.accent_solid_rgb,
        accent_mix: 0.22,
        extra_glow: 0.18,
    });
    gpu.fill_squircle(
        mr,
        16.0,
        color_rgba(
            if pal.is_light { 0xffffff } else { 0x10121b },
            if pal.is_light { 0.22 } else { 0.18 },
        ),
    );
    gpu.stroke_squircle(
        mr,
        16.0,
        color_rgba(0xffffff, if pal.is_light { 0.72 } else { 0.22 }),
        1.0,
    );
    frame.push_hit(mr, UiAction::Occlude, false);

    gpu.draw_text(
        "選擇歌詞來源",
        RectF::new(mr.x + 14.0, mr.y + 8.0, menu_w - 28.0, 22.0),
        12.0,
        700,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.fill_squircle(
        RectF::new(mr.x + 12.0, mr.y + header_h - 1.0, menu_w - 24.0, 1.0),
        0.5,
        pal.border_subtle,
    );

    let mut cy = mr.y + header_h + 5.0;
    for pref in items {
        let rr = RectF::new(mr.x + 7.0, cy, menu_w - 14.0, row_h);
        let active = state.lyrics_source_pref == pref;
        let hov = rr.contains(mx, my);
        if active {
            gpu.fill_squircle(rr, 9.0, pal.accent_soft);
        } else if hov {
            gpu.fill_squircle(rr, 9.0, pal.hover_wash);
        }
        let dot_c = if active { pal.accent_ink } else { pal.text_muted };
        gpu.fill_squircle(
            RectF::new(rr.x + 11.0, rr.y + (rr.h - 6.0) * 0.5, 6.0, 6.0),
            3.0,
            if active {
                dot_c
            } else {
                color_rgba(if pal.is_light { 0x0f172a } else { 0xffffff }, 0.22)
            },
        );
        gpu.draw_text(
            pref.label(),
            RectF::new(rr.x + 24.0, rr.y, rr.w - 48.0, rr.h),
            12.5,
            if active { 700 } else { 500 },
            if active { pal.text_primary } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        if active {
            gpu.draw_text(
                "✓",
                RectF::new(rr.right() - 24.0, rr.y, 16.0, rr.h),
                12.0,
                700,
                pal.accent_ink,
                false,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                false,
            );
        }
        frame.push_hit(rr, UiAction::SetLyricsSourcePref(pref), true);
        cy += row_h;
    }
}

fn render_translation_source_menu(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    w: f32,
    h: f32,
    frame: &mut UiFrame,
) {
    let Some((ax, ay, open_up)) = state.translation_source_menu else {
        return;
    };
    let mx = state.mouse_x;
    let my = state.mouse_y;
    frame.push_hit(
        RectF::new(0.0, 0.0, w, h),
        UiAction::CloseTranslationSourceMenu,
        false,
    );

    let items = TranslationSourcePref::ALL;
    let menu_w = 228.0f32;
    let header_h = 36.0f32;
    let row_h = 33.0f32;
    let menu_h = header_h + (items.len() as f32) * row_h + 12.0;

    let px = if open_up {
        (ax - menu_w).clamp(16.0, (w - menu_w - 16.0).max(16.0))
    } else {
        ax.clamp(16.0, (w - menu_w - 16.0).max(16.0))
    };
    let py = if open_up {
        (ay - menu_h).clamp(48.0, (h - menu_h - 16.0).max(48.0))
    } else if ay + menu_h > h - 18.0 {
        (ay - menu_h - 36.0).clamp(48.0, (h - menu_h - 16.0).max(48.0))
    } else {
        ay.clamp(48.0, (h - menu_h - 16.0).max(48.0))
    };
    let mr = RectF::new(px, py, menu_w, menu_h);

    gpu.draw_directional_shadow(mr, 16.0, 0.90, pal.is_light, None, 1.0);
    gpu.draw_liquid_glass(GlassParams {
        rect: mr,
        radius: 16.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.44 } else { 0.38 },
        refraction_px: 13.0,
        dispersion_px: 1.6,
        accent_rgb: pal.accent_solid_rgb,
        accent_mix: 0.22,
        extra_glow: 0.18,
    });
    gpu.fill_squircle(
        mr,
        16.0,
        color_rgba(
            if pal.is_light { 0xffffff } else { 0x10121b },
            if pal.is_light { 0.22 } else { 0.18 },
        ),
    );
    gpu.stroke_squircle(
        mr,
        16.0,
        color_rgba(0xffffff, if pal.is_light { 0.72 } else { 0.22 }),
        1.0,
    );
    frame.push_hit(mr, UiAction::Occlude, false);

    gpu.draw_text(
        "選擇翻譯來源",
        RectF::new(mr.x + 14.0, mr.y + 8.0, menu_w - 28.0, 22.0),
        12.0,
        700,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.fill_squircle(
        RectF::new(mr.x + 12.0, mr.y + header_h - 1.0, menu_w - 24.0, 1.0),
        0.5,
        pal.border_subtle,
    );

    let effective_pref = if !state.settings.lyrics_translation {
        TranslationSourcePref::Off
    } else {
        state.translation_source_pref
    };
    let mut cy = mr.y + header_h + 5.0;
    for pref in items {
        let rr = RectF::new(mr.x + 7.0, cy, menu_w - 14.0, row_h);
        let active = effective_pref == pref;
        let hov = rr.contains(mx, my);
        if active {
            gpu.fill_squircle(rr, 9.0, pal.accent_soft);
        } else if hov {
            gpu.fill_squircle(rr, 9.0, pal.hover_wash);
        }
        let dot_c = if active { pal.accent_ink } else { pal.text_muted };
        gpu.fill_squircle(
            RectF::new(rr.x + 11.0, rr.y + (rr.h - 6.0) * 0.5, 6.0, 6.0),
            3.0,
            if active {
                dot_c
            } else {
                color_rgba(if pal.is_light { 0x0f172a } else { 0xffffff }, 0.22)
            },
        );
        gpu.draw_text(
            pref.label(),
            RectF::new(rr.x + 24.0, rr.y, rr.w - 48.0, rr.h),
            12.5,
            if active { 700 } else { 500 },
            if active { pal.text_primary } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        if active {
            gpu.draw_text(
                "✓",
                RectF::new(rr.right() - 24.0, rr.y, 16.0, rr.h),
                12.0,
                700,
                pal.accent_ink,
                false,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                false,
            );
        }
        frame.push_hit(rr, UiAction::SetTranslationSourcePref(pref), true);
        cy += row_h;
    }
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

/// Dispatches a clicked/pressed `UiAction` onto `AppState`.
pub fn handle_action(
    state: &mut AppState,
    action: UiAction,
    mouse_x: f32,
    mouse_y: f32,
    hwnd: windows::Win32::Foundation::HWND,
) {
    use windows::Win32::UI::Input::KeyboardAndMouse::SetCapture;
    use windows::Win32::UI::WindowsAndMessaging::{
        IsZoomed, PostMessageW, ShowWindow, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, WM_CLOSE,
    };

    // Any click that is not focusing a text input releases keyboard
    // focus, so playback shortcuts (Space etc.) work after clicking
    // play/buttons instead of typing into a stale search box.
    if !matches!(action, UiAction::FocusInput(_)) {
        state.focused_input = InputField::None;
        state.input_all_selected = false;
    }
    match action {
        UiAction::None | UiAction::Occlude => {}
        UiAction::Nav(v) => state.navigate_to(v),
        UiAction::Back => state.navigate_back(),
        UiAction::FocusInput(f) => {
            if state.focused_input != f {
                state.input_all_selected = false;
            }
            state.focused_input = f;
        }
        UiAction::OpenCollection(c, key) => state.open_collection(c, key.as_deref()),
        UiAction::OpenArtist { name, id } => {
            state.track_menu = None;
            state.open_artist(name, id);
        }
        UiAction::PlayCollection(ct, id) => state.play_collection_now(ct, id),
        UiAction::PlayTrack {
            tracks,
            idx,
            shuffle,
        } => state.play_tracks(tracks, idx, shuffle),
        UiAction::PlayQueueIdx(idx) => {
            if state.active_platform == ActivePlatform::Spotify {
                state.play_spotify_queue_index(idx);
            } else {
                state.rt.spawn(async move {
                    let _ =
                        tokio::task::spawn_blocking(move || crate::am_agent::play_queue_index(idx))
                            .await;
                });
            }
        }
        UiAction::TogglePlay => {
            state.play_pressed = true;
            state.send_control("toggle", None);
        }
        UiAction::Prev => state.send_control("prev", None),
        UiAction::Next => state.send_control("next", None),
        UiAction::ToggleShuffle => {
            let next = if state.snap.shuffle_mode > 0 { 0.0 } else { 1.0 };
            state.send_control("shuffle", Some(next));
        }
        UiAction::CycleRepeat => {
            let next = ((state.snap.repeat_mode + 1) % 3) as f64;
            state.send_control("repeat", Some(next));
        }
        UiAction::ToggleLove => {
            state.track_menu = None;
            state.toggle_love_current();
        }
        UiAction::ToggleLoveTrack(track) => {
            state.track_menu = None;
            state.toggle_love_track(track);
        }
        UiAction::OpenTrackMenu(track, x, y) => state.open_track_menu(track, x, y),
        UiAction::CloseTrackMenu => state.track_menu = None,
        UiAction::ToggleMenuPlaylists => {
            if let Some(ref mut m) = state.track_menu {
                m.show_playlists = !m.show_playlists;
            }
        }
        UiAction::AddTrackToPlaylist {
            playlist_id,
            playlist_name,
            track,
        } => state.add_track_to_playlist(playlist_id, playlist_name, track),
        UiAction::OpenCreatePlaylistModal(pending) => state.open_create_playlist_modal(pending),
        UiAction::CloseCreatePlaylistModal => {
            state.create_playlist_modal = None;
            if state.focused_input == InputField::NewPlaylistName {
                state.focused_input = InputField::None;
            }
        }
        UiAction::SubmitCreatePlaylist => state.submit_create_playlist(),
        UiAction::AddToLibrary {
            col_type,
            id,
            catalog_id,
            label,
        } => state.add_to_library(col_type, id, catalog_id, label),
        UiAction::QueueTrack { track, play_next } => state.queue_track_action(track, play_next),
        UiAction::CopyText(s) => {
            state.track_menu = None;
            if crate::write_clipboard_text(hwnd, &s) {
                let now = Instant::now();
                state.toast = Some((
                    "已複製到剪貼簿".to_string(),
                    false,
                    now,
                    now + std::time::Duration::from_secs(2),
                ));
            }
        }
        UiAction::ToggleMute => state.toggle_mute(),
        UiAction::ToggleTimeMode => state.show_remaining_time = !state.show_remaining_time,
        UiAction::ToggleImmersive => {
            let next = !state.immersive_open;
            state.set_immersive(next);
        }
        UiAction::SetImmersive(open) => state.set_immersive(open),
        UiAction::SetCinema(open) => state.set_cinema(open),
        UiAction::SetImmersiveTab(tab) => {
            if !state.immersive_open {
                state.set_immersive(true);
            }
            state.set_immersive_tab(tab);
        }
        UiAction::ToggleCinemaPanel(tab) => state.toggle_cinema_panel(tab),
        UiAction::SeekTo(sec) => {
            let now = Instant::now();
            state.manual_lyrics_scroll_until = None;
            state.snap.position_sec = sec;
            state.snap_synced_at = now;
            state.last_agent_pos_sec = sec;
            state.seek_hold_until = Some(now + std::time::Duration::from_millis(450));
            state.send_control("seek", Some(sec));
        }
        UiAction::StartDrag(target) => {
            state.drag_target = target;
            state.apply_slider(target, mouse_x, mouse_y);
            unsafe {
                SetCapture(hwnd);
            }
        }
        UiAction::WinMin => unsafe {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
        },
        UiAction::WinMax => unsafe {
            let _ = ShowWindow(hwnd, if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
        },
        UiAction::WinClose => unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, Default::default(), Default::default());
        },
        UiAction::SetLightTheme(light) => {
            state.settings.light_theme = light;
            state.clear_blur_lyrics_flag = true;
            state.save_settings();
        }
        UiAction::ToggleDynamicAccent => {
            state.settings.dynamic_accent = !state.settings.dynamic_accent;
            state.save_settings();
        }
        UiAction::ToggleAmbientGlow => {
            state.settings.ambient_glow = !state.settings.ambient_glow;
            state.save_settings();
        }
        UiAction::ToggleFluidMotion => {
            state.settings.fluid_motion = !state.settings.fluid_motion;
            state.save_settings();
        }
        UiAction::ToggleKaraoke => {
            state.settings.karaoke_words = !state.settings.karaoke_words;
            state.save_settings();
        }
        UiAction::ToggleLyricsTranslation => {
            state.settings.lyrics_translation = !state.settings.lyrics_translation;
            if state.settings.lyrics_translation
                && state.translation_source_pref == TranslationSourcePref::Off
            {
                state.translation_source_pref = TranslationSourcePref::Auto;
            } else if !state.settings.lyrics_translation {
                state.translation_source_pref = TranslationSourcePref::Off;
            }
            state.save_settings();
            state.clear_blur_lyrics_flag = true;
            if state.settings.lyrics_translation
                && !state.lyrics_lines.is_empty()
                && !crate::lyrics_ext::has_translations(&state.lyrics_lines)
            {
                state.refetch_current_lyrics();
            }
        }
        UiAction::ToggleThirdPartyLyrics => {
            state.settings.third_party_lyrics = !state.settings.third_party_lyrics;
            state.save_settings();
            state.refetch_current_lyrics();
        }
        UiAction::ToggleDiscordRpc => {
            state.settings.discord_rpc = !state.settings.discord_rpc;
            state.save_settings();
            state.sync_discord_rpc(true);
        }
        UiAction::AdjustLyricsSize(delta) => {
            state.settings.lyrics_size = (state.settings.lyrics_size + delta).clamp(20.0, 40.0);
            state.clear_blur_lyrics_flag = true;
            state.save_settings();
        }
        UiAction::SetFontFamily(fam) => {
            state.settings.font_family = fam;
            state.clear_blur_lyrics_flag = true;
            state.reload_fonts_flag = true;
            state.save_settings();
            state.ensure_fonts_for_settings(true);
        }
        UiAction::SetEnglishFont(en) => {
            state.settings.english_font = en;
            state.clear_blur_lyrics_flag = true;
            state.reload_fonts_flag = true;
            state.save_settings();
            state.ensure_fonts_for_settings(true);
        }
        UiAction::SetAnimSpeed(spd) => {
            state.settings.anim_speed = spd;
            state.save_settings();
        }
        UiAction::SetAudioQuality(q) => state.set_audio_quality(q),
        UiAction::SetSpotifyAudioQuality(q) => state.set_spotify_audio_quality(q),
        UiAction::ToggleSettingsApple => {
            state.settings_am_expanded = !state.settings_am_expanded;
        }
        UiAction::ToggleSettingsSpotify => {
            state.settings_sp_expanded = !state.settings_sp_expanded;
        }
        UiAction::ToggleSoundCheck => state.toggle_sound_check(),
        UiAction::ToggleCloseToTray => {
            state.settings.close_to_tray = !state.settings.close_to_tray;
            state.save_settings();
        }
        UiAction::ApplyProfile => {
            state.settings.display_name = state.display_name_input.trim().to_string();
            state.settings.avatar_url = state.avatar_url_input.trim().to_string();
            state.save_settings();
            let now = Instant::now();
            state.toast = Some((
                "已更新個人名稱與頭像".to_string(),
                false,
                now,
                now + std::time::Duration::from_secs(3),
            ));
        }
        UiAction::SwitchPlatform(plat) => state.switch_platform(plat),
        UiAction::StartSpotifyLogin => state.start_spotify_login(),
        UiAction::LogoutSpotify => state.logout_spotify(),
        UiAction::OpenExternalUrl(url) => spotify_api::open_url_in_browser(&url),
        UiAction::ToggleSpotifyDeviceMenu => {
            state.spotify_device_menu_open = !state.spotify_device_menu_open;
            if state.spotify_device_menu_open {
                state.refresh_spotify_devices();
            }
        }
        UiAction::CloseSpotifyDeviceMenu => state.spotify_device_menu_open = false,
        UiAction::RefreshSpotifyDevices => state.refresh_spotify_devices(),
        UiAction::TransferSpotifyDevice(id, name) => state.transfer_spotify_device(id, name),
        UiAction::StartEmbeddedSpotify => state.start_embedded_spotify(),
        UiAction::StopEmbeddedSpotify => state.stop_embedded_spotify(),
        UiAction::StartSoloist => state.start_soloist(),
        UiAction::StopSoloist => state.stop_soloist(),
        UiAction::ToggleSoloistKeyEdit => {
            state.soloist_key_edit_open = !state.soloist_key_edit_open;
            if state.soloist_key_edit_open {
                state.spotify_client_id_input = spotify_soloist::load_api_key();
                state.focused_input = InputField::SpotifyClientId;
            }
        }
        UiAction::StartAppleLogin(clear_cookies) => state.start_apple_webview_login(clear_cookies),
        UiAction::SubmitAppleManualToken => state.submit_apple_manual_token(),
        UiAction::ToggleAppleManualToken => {
            state.apple_manual_token_open = !state.apple_manual_token_open;
        }
        UiAction::LogoutApple => state.logout_apple(),
        UiAction::CheckForUpdates => state.check_for_updates(false),
        UiAction::DownloadAndInstallUpdate => state.start_download_update(),
        UiAction::RefreshSpotifyHome => {
            state.spotify_error = None;
            state.loading_text = Some("正在重新同步 Spotify 曲庫…".to_string());
            state.load_home();
            state.load_library();
            state.poll_spotify_playback_now();
            state.refresh_spotify_devices();
        }
        UiAction::ToggleLyricsSourceMenu(ax, ay, open_up) => {
            state.translation_source_menu = None;
            if state.lyrics_source_menu.is_some() {
                state.lyrics_source_menu = None;
            } else {
                state.lyrics_source_menu = Some((ax, ay, open_up));
            }
        }
        UiAction::CloseLyricsSourceMenu => state.lyrics_source_menu = None,
        UiAction::SetLyricsSourcePref(pref) => {
            state.lyrics_source_menu = None;
            state.lyrics_source_pref = pref;
            state.clear_blur_lyrics_flag = true;
            let now = Instant::now();
            state.toast = Some((
                format!("已切換歌詞來源：{}", pref.label()),
                false,
                now,
                now + std::time::Duration::from_secs(3),
            ));
            state.refetch_current_lyrics();
        }
        UiAction::ToggleTranslationSourceMenu(ax, ay, open_up) => {
            state.lyrics_source_menu = None;
            if state.translation_source_menu.is_some() {
                state.translation_source_menu = None;
            } else {
                state.translation_source_menu = Some((ax, ay, open_up));
            }
        }
        UiAction::CloseTranslationSourceMenu => state.translation_source_menu = None,
        UiAction::SetTranslationSourcePref(pref) => {
            state.translation_source_menu = None;
            state.translation_source_pref = pref;
            state.settings.lyrics_translation = pref != TranslationSourcePref::Off;
            state.save_settings();
            state.clear_blur_lyrics_flag = true;
            let now = Instant::now();
            state.toast = Some((
                format!("已切換翻譯來源：{}", pref.label()),
                false,
                now,
                now + std::time::Duration::from_secs(3),
            ));
            if pref != TranslationSourcePref::Off {
                state.refetch_current_lyrics();
            }
        }
    }
}
