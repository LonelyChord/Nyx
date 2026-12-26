use super::*;

/// Size of the mini player window in DIPs.
pub const MINI_SIZE: (f32, f32) = (380.0, 120.0);

const RADIUS: f32 = 14.0;
const COVER: f32 = 88.0;

/// The small always-on-top player. Everything but its buttons and scrubber moves the window.
pub(super) fn render_mini_player(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    art_url: &str,
    frame: &mut UiFrame,
) {
    let (w, h) = (gpu.width_dip(), gpu.height_dip());
    let (mx, my) = (state.mouse_x, state.mouse_y);
    let full = RectF::new(0.0, 0.0, w, h);
    if pal.flat {
        gpu.fill_window(pal.card_bg, RADIUS);
    } else {
        gpu.render_aurora_backdrop(
            art_url,
            state.fluid_phase,
            pal.is_light,
            state.settings.ambient_glow,
            0.0,
            state.accent_solid_cur,
            state.orb2_cur,
            RADIUS,
        );
        // Text sits right on the backdrop here, so it needs a stronger tint than the full window.
        let mut tint = pal.frame_bg;
        tint.a = if pal.is_light { 0.72 } else { 0.62 };
        gpu.fill_squircle(full, RADIUS, tint);
    }
    frame.drag_caption_rect = full;
    frame.main_stage_rect = full;

    let cover = RectF::new(16.0, (h - COVER) * 0.5, COVER, COVER);
    if pal.flat {
        gpu.draw_squircle_artwork(cover, 11.0, art_url, pal.card_bg, 1.0);
    } else {
        draw_song_cover(gpu, state, pal, cover, 11.0, 1.0);
    }
    let expanded = full.contains(mx, my) || state.drag_target == DragTarget::DockSeek;
    let reveal = if state.settings.anim_speed <= 0.01 {
        expanded as u8 as f32
    } else {
        state.hover_fade("mini:controls", expanded)
    };

    let x = cover.right() + 14.0;
    let col_w = (w - 16.0 - x).max(80.0);

    // Window buttons
    let expand = RectF::new(w - 66.0, 9.0, 28.0, 26.0);
    let close = RectF::new(w - 36.0, 9.0, 28.0, 26.0);
    for (r, icon, size, action, is_close) in [
        (expand, Icon::Expand, 14.0, UiAction::SetMiniMode(false), false),
        (close, Icon::WinClose, 12.0, UiAction::WinClose, true),
    ] {
        let hov = r.contains(mx, my);
        if hov {
            gpu.fill_squircle(r, 8.0, if is_close { color_rgba(0xe81123, 0.95) } else { pal.hover_wash });
        }
        let color = if hov && is_close { color_rgba(0xffffff, 1.0) } else { pal.text_secondary };
        let mut tint = color;
        tint.a *= reveal;
        icon_in(gpu, icon, r, size, tint);
        frame.push_hit(r, action, true);
    }

    let np = state.snap.now_playing.as_ref();
    let title = np.map_or("尚未播放", |t| t.title.as_str());
    let artist = np.map_or("", |t| t.artist.as_str());
    let bar = RectF::new(x, 55.0, col_w, 16.0);
    let scrubbing =
        state.snap.duration_sec > 0.0 && (bar.contains(mx, my) || state.drag_target == DragTarget::DockSeek);
    for (text, y, height, size, weight, color) in [
        (title, 13.0, 21.0, 14.0, 600, pal.text_primary),
        (artist, 34.0, 18.0, 12.0, 400, pal.text_secondary),
    ] {
        if scrubbing {
            break;
        }
        gpu.draw_text(
            text,
            RectF::new(x, y, expand.x - 6.0 - x, height),
            size,
            weight,
            color,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
    }

    // Scrubber
    state.rect_dock_seek = Some(bar);
    let dur = state.snap.duration_sec;
    let frac = if dur > 0.0 { (state.smooth_position_sec() / dur) as f32 } else { 0.0 };
    draw_slider(
        gpu,
        bar,
        frac,
        4.0,
        10.0,
        pal.slider_track,
        pal.slider_fill,
        pal.play_knob,
        bar.contains(mx, my) || state.drag_target == DragTarget::DockSeek,
    );
    frame.push_hit(bar, UiAction::StartDrag(DragTarget::DockSeek), true);

    if reveal < 0.99 {
        let mut ink = pal.text_secondary;
        ink.a *= 1.0 - reveal;
        let elapsed = format_time(state.smooth_position_sec());
        let clock = if dur > 0.0 { format!("{elapsed}    /    {}", format_time(dur)) } else { elapsed };
        gpu.draw_text(
            &clock,
            RectF::new(x, 76.0, col_w, 32.0),
            13.0,
            500,
            ink,
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            true,
        );
    }
    seek_hint(gpu, state, pal, bar, DragTarget::DockSeek);

    // Transport
    let cx = x + col_w * 0.5;
    let cy = 92.0 + 5.0 * (1.0 - reveal);
    let muted = state.snap.volume <= 0.01;
    let (love, love_color) = if state.is_loved {
        (Icon::HeartFilled, color_rgba(HEART_PINK, 1.0))
    } else {
        (Icon::Heart, pal.text_secondary)
    };
    let play = if state.snap.playing { Icon::Pause } else { Icon::Play };
    let volume = if muted { Icon::VolumeMute } else { Icon::VolumeHigh };
    for (dx, box_size, icon, size, color, action) in [
        (-96.0, 28.0, love, 15.0, love_color, UiAction::ToggleLove),
        (-46.0, 30.0, Icon::Prev, 17.0, pal.text_primary, UiAction::Prev),
        (0.0, 36.0, play, 22.0 * state.play_press_spring.pos, pal.text_primary, UiAction::TogglePlay),
        (46.0, 30.0, Icon::Next, 17.0, pal.text_primary, UiAction::Next),
        (96.0, 28.0, volume, 15.0, pal.text_secondary, UiAction::ToggleMute),
    ] {
        let r = RectF::new(cx + dx - box_size * 0.5, cy - box_size * 0.5, box_size, box_size);
        if r.contains(mx, my) {
            gpu.fill_squircle(r, box_size * 0.5, pal.hover_wash);
        }
        let mut tint = color;
        tint.a *= reveal;
        icon_in(gpu, icon, r, size, tint);
        frame.push_hit(r, action, true);
    }

    render_toast(gpu, state, pal, RectF::new(10.0, h - 50.0, w - 20.0, 40.0), frame);
    stroke_window_edge(gpu, pal, RADIUS);
}

/// Draws `icon` in the middle of `r`.
fn icon_in(gpu: &mut GpuEngine, icon: Icon, r: RectF, size: f32, color: D2D1_COLOR_F) {
    gpu.begin_d2d();
    gpu.set_brush(color);
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        icon,
        r.x + r.w * 0.5,
        r.y + r.h * 0.5,
        size,
        &gpu.brush.clone().into(),
    );
}
