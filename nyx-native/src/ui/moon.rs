// The flat "月相" style: a full-width playbar, a home page led by one large tile, and a song
// page that fills the window, where the moon behind the cover waxes as the song plays.

use super::chrome::render_window_buttons;
use super::immersive::render_lyrics_or_queue;
use super::*;

const BAR_H: f32 = 86.0;
const COVER_RADIUS: f32 = 18.0;
/// Width of the strips of upcoming covers with their margin, and the least room for lyrics
/// beside them. Without that room the song page leaves the strips out.
const STRIPS_W: f32 = 248.0;
const LYRICS_MIN_W: f32 = 280.0;

/// Everything below the menus: the browsing pages, and the song page on top of them.
pub(super) fn render_moon_shell(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    win_r: f32,
    frame: &mut UiFrame,
) {
    let (w, h) = (gpu.width_dip(), gpu.height_dip());
    let s = Shades::new(state.tone, pal.is_light);
    let open = state.imm_anim.clamp(0.0, 1.0);
    let dock = RectF::new(16.0, h - BAR_H + 16.0, 56.0, 56.0);
    state.rect_dock_cover = Some(dock);
    let layout = SongLayout::new(w, h);
    state.rect_imm_cover = Some(layout.cover);

    gpu.fill_window(s.base, win_r);
    if open < 0.999 {
        render_browse(gpu, state, pal, s, win_r, frame);
    }
    if open > 0.001 {
        // The page grows out of the playbar cover as a circle, and shrinks back into it.
        let clipped = open < 0.999;
        if clipped {
            let (cx, cy) = (dock.x + dock.w * 0.5, dock.y + dock.h * 0.5);
            gpu.push_circle_clip(cx, cy, reach(w, h, cx, cy) * open.powf(1.4));
        }
        let mut page = UiFrame::default();
        let wipe = state.song_wipe.sample(Instant::now()).clamp(0.0, 1.0);
        if wipe < 0.999 {
            let full = RectF::new(0.0, 0.0, w, h);
            gpu.draw_stage_snapshot(full, 1.0, 1.0, 0.0, 0.0);
            let (cx, cy) = state.song_wipe_center;
            gpu.push_circle_clip(cx, cy, reach(w, h, cx, cy) * wipe.powf(1.3));
            render_song_page(gpu, state, pal, s, win_r, &layout, wipe, open, &mut page);
            gpu.pop_clip();
        } else {
            render_song_page(gpu, state, pal, s, win_r, &layout, 1.0, open, &mut page);
        }
        if clipped {
            gpu.pop_clip();
        }
        // The page covers the window, so nothing underneath may react any more.
        if state.immersive_open {
            *frame = page;
        }
    }
    // Page changes and song wipes start from a picture of this frame.
    gpu.capture_and_blur_backdrop();
}

/// Distance from a point to the farthest corner of the window.
fn reach(w: f32, h: f32, x: f32, y: f32) -> f32 {
    x.max(w - x).hypot(y.max(h - y))
}

fn icon_at(gpu: &mut GpuEngine, icon: Icon, r: RectF, size: f32, color: D2D1_COLOR_F) {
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

/// A round icon button.
#[allow(clippy::too_many_arguments)]
fn icon_button(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    r: RectF,
    icon: Icon,
    size: f32,
    color: D2D1_COLOR_F,
    action: UiAction,
    frame: &mut UiFrame,
) {
    if r.contains(state.mouse_x, state.mouse_y) {
        gpu.fill_squircle(r, r.h * 0.5, pal.hover_wash);
    }
    icon_at(gpu, icon, r, size, color);
    frame.push_hit(r, action, true);
}

fn label(gpu: &mut GpuEngine, text: &str, r: RectF, size: f32, weight: u32, color: D2D1_COLOR_F) {
    gpu.draw_text(text, r, size, weight, color, false, DWRITE_TEXT_ALIGNMENT_LEADING, false);
}

// ---- Browsing ----

fn render_browse(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    s: Shades,
    win_r: f32,
    frame: &mut UiFrame,
) {
    let (w, h) = (gpu.width_dip(), gpu.height_dip());
    let sb_w = sidebar_w(state);
    let stage = RectF::new(sb_w, TOPBAR_H, (w - sb_w).max(200.0), (h - TOPBAR_H - BAR_H).max(200.0));
    frame.main_stage_rect = stage;
    state.stage_rect = stage;

    let pt = state.page_trans_anim.clamp(0.0, 1.0);
    if pt < 0.995 {
        // The next page slides over the previous one: from below, from the right, or back.
        gpu.draw_stage_snapshot(state.stage_snap_rect, 1.0, 1.0, 0.0, 0.0);
        let rest = 1.0 - pt;
        let (shown, dx, dy) = match state.page_trans_dir {
            PageTransitionDir::Tab => {
                let top = stage.h * rest;
                (RectF::new(stage.x, stage.y + top, stage.w, stage.h - top), 0.0, 44.0 * rest)
            }
            PageTransitionDir::Forward => {
                let left = stage.w * rest;
                (RectF::new(stage.x + left, stage.y, stage.w - left, stage.h), 44.0 * rest, 0.0)
            }
            PageTransitionDir::Back => {
                (RectF::new(stage.x, stage.y, stage.w * pt, stage.h), -44.0 * rest, 0.0)
            }
        };
        // Known before the page is drawn, so that a cover flying there knows where to land.
        if state.active_view == ActiveView::Detail {
            let y = stage.y + 26.0 - state.page_scroll.pos;
            state.rect_detail_hero = Some(RectF::new(stage.x + 30.0, y, 210.0, 210.0));
        }
        gpu.push_clip(shown);
        gpu.fill_squircle(stage, 0.0, s.base);
        let moved = RectF::new(stage.x + dx, stage.y + dy, stage.w, stage.h);
        render_main_stage(gpu, state, pal, moved, frame);
        gpu.pop_clip();
    } else {
        gpu.push_clip(stage);
        render_main_stage(gpu, state, pal, stage, frame);
        gpu.pop_clip();
    }

    render_topbar(gpu, state, pal, w, frame, 1.0);
    let sidebar = RectF::new(0.0, 0.0, sb_w, h - BAR_H);
    render_sidebar_content(gpu, state, pal, sidebar, frame, 1.0);
    render_sidebar_user_pill(gpu, state, pal, sidebar, frame);
    render_bar(gpu, state, pal, s, win_r, frame);
}

/// Playback position, length and the played fraction.
fn progress(state: &AppState) -> (f64, f64, f32) {
    let (pos, dur) = (state.smooth_position_sec(), state.snap.duration_sec);
    (pos, dur, if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) as f32 } else { 0.0 })
}

/// Shuffle, previous, play, next and repeat around `cx`.
fn render_transport(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    cx: f32,
    cy: f32,
    frame: &mut UiFrame,
) {
    let snap = &state.snap;
    let toggled = |on: bool| if on { pal.accent_ink } else { pal.text_secondary };
    let repeat = if snap.repeat_mode == 1 { Icon::RepeatOne } else { Icon::Repeat };
    for (dx, icon, size, color, action) in [
        (-112.0, Icon::Shuffle, 16.0, toggled(snap.shuffle_mode > 0), UiAction::ToggleShuffle),
        (-60.0, Icon::Prev, 20.0, pal.text_primary, UiAction::Prev),
        (60.0, Icon::Next, 20.0, pal.text_primary, UiAction::Next),
        (112.0, repeat, 16.0, toggled(snap.repeat_mode > 0), UiAction::CycleRepeat),
    ] {
        let r = RectF::new(cx + dx - 20.0, cy - 20.0, 40.0, 40.0);
        icon_button(gpu, state, pal, r, icon, size, color, action, frame);
    }
    let r = RectF::new(cx - 26.0, cy - 26.0, 52.0, 52.0);
    let (fill, ink) = if r.contains(state.mouse_x, state.mouse_y) {
        (pal.text_primary, pal.frame_bg)
    } else {
        (pal.accent_solid, pal.on_accent)
    };
    gpu.fill_squircle(r, 26.0, fill);
    let icon = if snap.playing { Icon::Pause } else { Icon::Play };
    icon_at(gpu, icon, r, 23.0 * state.play_press_spring.pos, ink);
    frame.push_hit(r, UiAction::TogglePlay, true);
}

/// Mute button and slider ending at `right`. Returns the left end.
#[allow(clippy::too_many_arguments)]
fn render_volume(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    slider: RectF,
    target: DragTarget,
    frame: &mut UiFrame,
) -> f32 {
    let volume = state.snap.volume.clamp(0.0, 1.0) as f32;
    let active = slider.contains(state.mouse_x, state.mouse_y) || state.drag_target == target;
    draw_slider(gpu, slider, volume, 3.0, 11.0, pal.slider_track, pal.text_secondary, pal.text_primary, active);
    frame.push_hit(slider, UiAction::StartDrag(target), true);
    let icon = match volume {
        v if v <= 0.01 => Icon::VolumeMute,
        v if v < 0.5 => Icon::VolumeLow,
        _ => Icon::VolumeHigh,
    };
    let r = RectF::new(slider.x - 38.0, slider.y + slider.h * 0.5 - 16.0, 32.0, 32.0);
    icon_button(gpu, state, pal, r, icon, 16.0, pal.text_secondary, UiAction::ToggleMute, frame);
    r.x
}

fn time_label(state: &AppState, pos: f64, dur: f64) -> String {
    if state.show_remaining_time && dur > 0.0 {
        format!("-{}", format_time((dur - pos).max(0.0)))
    } else {
        format_time(dur)
    }
}

fn render_bar(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    s: Shades,
    win_r: f32,
    frame: &mut UiFrame,
) {
    let (w, h) = (gpu.width_dip(), gpu.height_dip());
    let (mx, my) = (state.mouse_x, state.mouse_y);
    let bar = RectF::new(0.0, h - BAR_H, w, BAR_H);
    // Drawn as the bottom of the window shape, so that it follows the rounded corners.
    let window = RectF::new(0.0, 0.0, w, h);
    gpu.push_clip(bar);
    gpu.fill_squircle(window, win_r, s.raised);
    gpu.pop_clip();
    frame.push_hit(bar, UiAction::SetImmersive(true), true);

    let np = state.snap.now_playing.clone();
    let art = state.current_art_url();
    let cover = state.rect_dock_cover.unwrap_or_default();
    let cx = w * 0.5;
    let info_w = (cx - 150.0 - cover.right() - 14.0).max(80.0);
    let info = RectF::new(0.0, bar.y + 3.0, cover.right() + 14.0 + info_w, BAR_H - 3.0);
    let on_info = info.contains(mx, my);
    if state.artwork_flight.is_none() {
        gpu.draw_squircle_artwork(cover, 9.0, &art, pal.input_bg, 1.0);
    }
    let x = cover.right() + 14.0;
    let title = np.as_ref().map_or("尚未播放", |t| t.title.as_str());
    let artist = np.as_ref().map_or("點選任一曲目開始播放", |t| t.artist.as_str());
    label(gpu, title, RectF::new(x, bar.y + 22.0, info_w, 22.0), 15.0, 600, pal.text_primary);
    let artist_w = (gpu.measure_text(artist, 12.5, 500) + 6.0).min(info_w);
    let artist_r = RectF::new(x, bar.y + 45.0, artist_w, 19.0);
    let on_artist = np.is_some() && !artist.is_empty() && artist_r.contains(mx, my);
    let artist_ink = if on_artist { pal.accent_ink } else { pal.text_secondary };
    label(gpu, artist, artist_r, 12.5, 500, artist_ink);
    if on_info && !on_artist {
        // Points up, to where the song page comes from.
        let c = RectF::new(cover.x, cover.y, cover.w, cover.h);
        gpu.fill_squircle(c, 9.0, tones::with_alpha(s.base, 0.74));
        icon_at(gpu, Icon::Up, c, 20.0, s.ink);
    }
    if let Some(track) = np.as_ref() {
        frame.push_context(info, ContextTarget::Track(track.clone(), TrackOrigin::None));
        if !artist.is_empty() {
            let open = UiAction::OpenArtist { name: artist.to_string(), id: None };
            frame.push_hit(artist_r, open, true);
        }
    }

    render_transport(gpu, state, pal, cx, bar.y + 44.0, frame);

    // Right side, from the window edge inwards
    let cy = bar.y + 44.0;
    let vol_w = lerp(64.0, 96.0, ((w - 960.0) / 240.0).clamp(0.0, 1.0));
    let vol = RectF::new(w - 24.0 - vol_w, cy - 9.0, vol_w, 18.0);
    state.rect_dock_vol = Some(vol);
    let mut rx = render_volume(gpu, state, pal, vol, DragTarget::DockVol, frame);
    let love = if state.is_loved {
        (Icon::HeartFilled, color_rgba(HEART_PINK, 1.0))
    } else {
        (Icon::Heart, pal.text_secondary)
    };
    for (icon, color, action) in [
        (Icon::Queue, pal.text_secondary, UiAction::SetImmersiveTab(ImmersiveTab::Queue)),
        (Icon::Lyrics, pal.text_secondary, UiAction::SetImmersiveTab(ImmersiveTab::Lyrics)),
        (love.0, love.1, UiAction::ToggleLove),
    ] {
        rx -= 34.0;
        let r = RectF::new(rx, cy - 16.0, 32.0, 32.0);
        icon_button(gpu, state, pal, r, icon, 16.0, color, action, frame);
    }
    if let Some(track) = np {
        rx -= 34.0;
        let r = RectF::new(rx, cy - 16.0, 32.0, 32.0);
        let open = UiAction::OpenTrackMenu(track, r.x, r.y - 6.0, TrackOrigin::None);
        icon_button(gpu, state, pal, r, Icon::More, 16.0, pal.text_secondary, open, frame);
    }

    let (pos, dur, played) = progress(state);
    if rx - (cx + 140.0) > 96.0 {
        let r = RectF::new(rx - 96.0, cy - 10.0, 88.0, 20.0);
        let text = format!("{} / {}", format_time(pos), time_label(state, pos, dur));
        gpu.draw_text(&text, r, 12.0, 500, pal.text_secondary, false, DWRITE_TEXT_ALIGNMENT_TRAILING, true);
        frame.push_hit(r, UiAction::ToggleTimeMode, true);
    }

    // The top edge of the bar is the scrubber. It thickens under the pointer.
    let seek = RectF::new(0.0, bar.y - 5.0, w, 14.0);
    state.rect_dock_seek = Some(seek);
    let active = seek.contains(mx, my) || state.drag_target == DragTarget::DockSeek;
    let line_h = if active { 5.0 } else { 3.0 };
    gpu.fill_squircle(RectF::new(0.0, bar.y, w, line_h), 0.0, pal.slider_track);
    gpu.fill_squircle(RectF::new(0.0, bar.y, w * played, line_h), 0.0, pal.slider_fill);
    if active && dur > 0.0 {
        let kx = (w * played).clamp(7.0, w - 7.0);
        gpu.fill_squircle(RectF::new(kx - 7.0, bar.y + 2.5 - 7.0, 14.0, 14.0), 7.0, pal.play_knob);
    }
    frame.push_hit(seek, UiAction::StartDrag(DragTarget::DockSeek), true);
}

// ---- Home page tiles ----

const TILE_GAP: f32 = 10.0;

/// Rows and columns beside the large tile, which is as tall as all rows together.
#[derive(Clone, Copy, Debug)]
struct MosaicShape {
    rows: usize,
    cols: usize,
    tile: f32,
    /// Cards shown, the large one included.
    used: usize,
}

impl MosaicShape {
    /// The shape for `cards` that leaves the fewest out and, among those, has the largest tiles.
    /// `None` when there are too few cards for one.
    fn new(cards: usize, w: f32, max_h: f32) -> Option<Self> {
        let mut best: Option<Self> = None;
        for rows in 2..=3usize {
            for cols in 2..=8usize {
                let tile = (w - TILE_GAP * (rows + cols - 1) as f32) / (rows + cols) as f32;
                let used = cards.min(rows * cols + 1);
                let shape = Self { rows, cols, tile, used };
                // Each row can take one tile that is two cells wide, to use up empty cells.
                if used < 4 || shape.wide() > rows || shape.height() > max_h || tile < 84.0 {
                    continue;
                }
                if best.is_none_or(|b| (used, shape.height()) > (b.used, b.height())) {
                    best = Some(shape);
                }
            }
        }
        best
    }

    fn height(&self) -> f32 {
        self.tile * self.rows as f32 + TILE_GAP * (self.rows - 1) as f32
    }

    /// How many rows have a tile that is two cells wide.
    fn wide(&self) -> usize {
        self.rows * self.cols + 1 - self.used
    }

    /// Cells of the small tiles, row by row, relative to the grid.
    fn cells(&self) -> Vec<RectF> {
        let step = self.tile + TILE_GAP;
        let mut cells = Vec::with_capacity(self.used);
        for row in 0..self.rows {
            let mut col = 0;
            while col < self.cols {
                let wide_col = if row % 2 == 0 { self.cols - 2 } else { 0 };
                let span = if row < self.wide() && col == wide_col { 2 } else { 1 };
                let w = self.tile * span as f32 + TILE_GAP * (span - 1) as f32;
                cells.push(RectF::new(col as f32 * step, row as f32 * step, w, self.tile));
                col += span;
            }
        }
        cells
    }
}

/// One large tile beside a grid of small ones. When another collection starts playing, it
/// becomes the large tile and all of them move to new places.
/// Returns how many cards it used and where it ends.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_mosaic(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    cards: &[CollectionCard],
    x0: f32,
    y0: f32,
    w: f32,
    clip: RectF,
    frame: &mut UiFrame,
) -> (usize, f32) {
    let y0 = y0 + 4.0;
    let Some(shape) = MosaicShape::new(cards.len(), w, clip.h * 0.74) else {
        return (0, y0);
    };
    let tile = shape.tile;
    let used = &cards[..shape.used];
    let pick = state.mosaic_pick(used);
    state.mosaic_focus(pick);
    let big_h = shape.height();
    let grid_w = w - big_h;
    let cells = shape.cells();
    let right = state.mosaic.big_on_right;
    let big = RectF::new(if right { grid_w } else { 0.0 }, 0.0, big_h, big_h);
    let grid_x = if right { 0.0 } else { big_h + TILE_GAP };

    let t = state.mosaic.track.sample(Instant::now()).clamp(0.0, 1.0);
    let mut placed = Vec::with_capacity(used.len());
    let mut slot = 0;
    for (i, card) in used.iter().enumerate() {
        let is_big = card.id == state.mosaic.big;
        let goal = if is_big {
            big
        } else {
            let cell = cells[slot.min(cells.len() - 1)];
            slot += 1;
            RectF::new(grid_x + cell.x, cell.y, cell.w, cell.h)
        };
        // Tiles leave one after another.
        let delay = if is_big { 0.0 } else { slot as f32 * 0.02 };
        let own = ((t - delay) / (1.0 - delay)).clamp(0.0, 1.0);
        let r = match state.mosaic.from.get(&card.id) {
            Some(&from) if t < 0.999 => RectF::lerp(from, goal, own),
            _ => goal,
        };
        placed.push((i, is_big, r));
    }
    state.mosaic.last = placed.iter().map(|&(i, _, r)| (used[i].id.clone(), r)).collect();
    // The large tile passes over the others.
    placed.sort_by_key(|p| p.1);

    let (mx, my) = (state.mouse_x, state.mouse_y);
    let moving = t < 0.999;
    let hovered = placed
        .iter()
        .rev()
        .find(|(_, _, r)| {
            let r = RectF::new(x0 + r.x, y0 + r.y, r.w, r.h);
            !moving && clip.contains(mx, my) && r.contains(mx, my)
        })
        .map(|p| p.0);
    for (i, is_big, r) in placed {
        let card = &used[i];
        let r = RectF::new(x0 + r.x, y0 + r.y, r.w, r.h);
        let key = format!("home-0:{i}");
        state.card_rects.insert(key.clone(), r);
        if r.bottom() < clip.y - 40.0 || r.y > clip.bottom() + 40.0 {
            continue;
        }
        if !card.artwork.is_empty() {
            state.ensure_art_loaded(&card.artwork);
        }
        let away = state
            .artwork_flight
            .as_ref()
            .is_some_and(|f| matches!(&f.target, FlightTarget::Card(k) if *k == key));
        if away {
            continue;
        }
        let hov = hovered == Some(i);
        // Radius follows the size, so that it does not jump when a tile grows.
        let radius = lerp(12.0, 18.0, ((r.h - tile) / (big_h - tile).max(1.0)).clamp(0.0, 1.0));
        gpu.draw_squircle_artwork(r, radius, &card.artwork, pal.input_bg, 1.0);
        let station = card.col_type == "stations" || card.id.starts_with("ra.");
        let action = if station {
            UiAction::PlayCollection("stations".to_string(), card.id.clone())
        } else {
            UiAction::OpenCollection(card.clone(), Some(key))
        };
        frame.push_hit(r, action, true);
        if !station {
            frame.push_context(r, ContextTarget::Playlist(card.clone()));
        }

        let subtitle = if station && card.subtitle.trim().is_empty() { "電台" } else { card.subtitle.trim() };
        if is_big {
            let text_w = gpu.measure_text(&card.name, 21.0, 700).max(gpu.measure_text(subtitle, 12.5, 500));
            let plate_h = if subtitle.is_empty() { 50.0 } else { 68.0 };
            let plate_w = (text_w + 36.0).min(r.w - 28.0);
            let plate = RectF::new(r.x + 14.0, r.bottom() - 14.0 - plate_h, plate_w, plate_h);
            if r.h > tile * 1.4 {
                gpu.fill_squircle(plate, 12.0, pal.frame_bg);
                let text = RectF::new(plate.x + 18.0, plate.y + 10.0, plate.w - 34.0, 30.0);
                label(gpu, &card.name, text, 21.0, 700, pal.text_primary);
                let sub = RectF::new(text.x, text.bottom(), text.w, 19.0);
                label(gpu, subtitle, sub, 12.5, 500, pal.text_secondary);
            }
        } else if hov || card.artwork.is_empty() {
            let plate = RectF::new(r.x + 7.0, r.bottom() - 39.0, r.w - 14.0, 32.0);
            gpu.fill_squircle(plate, 8.0, pal.frame_bg);
            let text = RectF::new(plate.x + 10.0, plate.y, plate.w - 18.0, plate.h);
            label(gpu, &card.name, text, 12.5, 600, pal.text_primary);
        }
        if hov {
            let d = if is_big { 48.0 } else { 36.0 };
            let inset = if is_big { 14.0 } else { 8.0 };
            let play = RectF::new(r.right() - d - inset, r.y + inset, d, d);
            gpu.fill_squircle(play, d * 0.5, pal.accent_solid);
            let shape = RectF::new(play.x + 1.0, play.y, play.w, play.h);
            icon_at(gpu, Icon::Play, shape, d * 0.4, pal.on_accent);
            frame.push_hit(play, UiAction::PlayCollection(card.col_type.clone(), card.id.clone()), true);
        }
    }
    (used.len(), y0 + big_h + 22.0)
}

// ---- Song page ----

struct SongLayout {
    cover: RectF,
    /// Centre and radius.
    moon: (f32, f32, f32),
    left: f32,
    right: f32,
    /// Space for the lyrics and the strips.
    body: RectF,
}

impl SongLayout {
    fn new(w: f32, h: f32) -> Self {
        let left = lerp(44.0, 64.0, ((w - 960.0) / 220.0).clamp(0.0, 1.0));
        // Between the window buttons and the horizon
        let room = (h - 276.0 - 88.0).max(160.0);
        let size = (room - 20.0).min(w * 0.30).clamp(140.0, 480.0);
        let r = size * 0.744;
        // The moon may reach past the left margin, like in the sky behind a window.
        let cx = left + size * 0.143 + size * 0.5;
        let cy = 88.0 + room * 0.5 - 10.0;
        let x = cx + r + 32.0;
        Self {
            cover: RectF::new(cx - size * 0.5, cy - size * 0.5, size, size),
            moon: (cx, cy, r),
            left,
            right: w - left,
            body: RectF::new(x, 70.0, (w - left - x).max(160.0), (h - 276.0 - 58.0).max(160.0)),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_song_page(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    s: Shades,
    win_r: f32,
    layout: &SongLayout,
    wipe: f32,
    open: f32,
    frame: &mut UiFrame,
) {
    let (w, h) = (gpu.width_dip(), gpu.height_dip());
    let (mx, my) = (state.mouse_x, state.mouse_y);
    let full = RectF::new(0.0, 0.0, w, h);
    gpu.fill_squircle(full, win_r, s.raised);
    frame.push_hit(full, UiAction::Occlude, false);
    frame.main_stage_rect = full;
    frame.drag_caption_rect = RectF::new(130.0, 0.0, (w - 130.0 - 230.0).max(60.0), TOPBAR_H);

    // The moon rises over the horizon with the page, and passes over when the song changes.
    let (pos, dur, played) = progress(state);
    let (cx, cy, r) = layout.moon;
    let phase = if dur > 0.0 { played.max(0.015) } else { 0.0 };
    gpu.fill_moon(cx + 260.0 * (1.0 - wipe), cy + (r * 2.0 + 30.0) * (1.0 - open), r, phase, s.panel, s.lit);
    // `fluid_phase` wraps after eight turns, so whole periods keep the waves seamless.
    let cycle = state.fluid_phase / (std::f32::consts::TAU * 8.0);
    gpu.fill_wave(w, h, win_r, h - 256.0, 24.0, cycle * 3.0, s.panel);
    gpu.fill_wave(w, h, win_r, h - 214.0, 15.0, 0.35 + cycle * 4.0, s.base);

    let art = state.current_art_url();
    if state.artwork_flight.is_none() {
        gpu.draw_squircle_artwork(layout.cover, COVER_RADIUS, &art, s.line, 1.0);
        if art.is_empty() {
            icon_at(gpu, Icon::Headphones, layout.cover, layout.cover.w * 0.26, pal.text_secondary);
        }
    }

    // ---- Lyrics or queue, and the next covers ----
    let first = state.first_upcoming_row();
    let next: Vec<_> = state.snap.queue.iter().skip(first).take(SONG_STRIPS).cloned().collect();
    let on_lyrics = state.immersive_tab == ImmersiveTab::Lyrics;
    let mut body = layout.body;
    state.strip_rects.clear();
    if on_lyrics && !next.is_empty() && body.w - STRIPS_W >= LYRICS_MIN_W {
        body.w -= STRIPS_W;
        let strips = RectF::new(body.right() + 24.0, layout.cover.y, STRIPS_W - 24.0, layout.cover.h);
        render_strips(gpu, state, pal, strips, &next, frame);
    }
    let np = state.snap.now_playing.clone();
    if np.is_none() && on_lyrics {
        let hint = RectF::new(body.x, layout.cover.y, body.w, 28.0);
        label(gpu, "播放歌曲後，歌詞會顯示在這裡", hint, 16.0, 500, pal.text_secondary);
    } else {
        render_lyrics_or_queue(gpu, state, pal, body, false, 1.0, frame);
    }

    // ---- Title ----
    let title = np.as_ref().map_or("尚未播放", |t| t.title.as_str());
    let artist = np.as_ref().map_or("", |t| t.artist.trim());
    let album = np.as_ref().map_or("", |t| t.album.trim());
    let title_r = RectF::new(layout.left, h - 202.0, layout.right - layout.left - 96.0, 54.0);
    let natural = gpu.measure_text(title, 42.0, 700).max(1.0);
    let size = (42.0 * (title_r.w - 4.0) / natural).clamp(24.0, 42.0).floor();
    draw_selectable_text(
        gpu,
        state,
        pal,
        frame,
        "song:title",
        title,
        title_r,
        size,
        700,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
    );
    let line_y = h - 148.0;
    let mut x = layout.left;
    if !artist.is_empty() {
        let aw = (gpu.measure_text(artist, 15.0, 600) + 6.0).min(title_r.w * 0.6);
        let ar = RectF::new(x, line_y, aw, 24.0);
        let hov = ar.contains(mx, my);
        label(gpu, artist, ar, 15.0, 600, if hov { pal.accent_ink } else { pal.text_primary });
        frame.push_hit(ar, UiAction::OpenArtist { name: artist.to_string(), id: None }, true);
        x = ar.right() + 14.0;
    }
    if !album.is_empty() {
        let r = RectF::new(x, line_y, (title_r.right() - x).max(20.0), 24.0);
        label(gpu, album, r, 14.0, 400, pal.text_secondary);
    }
    if let Some(track) = np.as_ref() {
        let more = RectF::new(layout.right - 38.0, h - 194.0, 38.0, 38.0);
        let love = RectF::new(more.x - 42.0, more.y, 38.0, 38.0);
        let (icon, color) = if state.is_loved {
            (Icon::HeartFilled, color_rgba(HEART_PINK, 1.0))
        } else {
            (Icon::Heart, pal.text_secondary)
        };
        icon_button(gpu, state, pal, love, icon, 19.0, color, UiAction::ToggleLove, frame);
        let menu = UiAction::OpenTrackMenu(track.clone(), more.right(), more.y - 6.0, TrackOrigin::None);
        icon_button(gpu, state, pal, more, Icon::More, 19.0, pal.text_secondary, menu, frame);
    }

    // ---- Position ----
    let seek = RectF::new(layout.left, h - 114.0, layout.right - layout.left, 20.0);
    state.rect_cin_seek = Some(seek);
    let active = seek.contains(mx, my) || state.drag_target == DragTarget::CinemaSeek;
    draw_slider(gpu, seek, played, 3.0, 14.0, pal.slider_track, pal.slider_fill, pal.play_knob, active);
    frame.push_hit(seek, UiAction::StartDrag(DragTarget::CinemaSeek), true);
    let time_y = h - 92.0;
    let now_r = RectF::new(layout.left, time_y, 80.0, 18.0);
    let end_r = RectF::new(layout.right - 80.0, time_y, 80.0, 18.0);
    gpu.draw_text(&format_time(pos), now_r, 12.0, 500, pal.text_secondary, false, DWRITE_TEXT_ALIGNMENT_LEADING, true);
    let end = time_label(state, pos, dur);
    gpu.draw_text(&end, end_r, 12.0, 500, pal.text_secondary, false, DWRITE_TEXT_ALIGNMENT_TRAILING, true);
    frame.push_hit(end_r, UiAction::ToggleTimeMode, true);

    // ---- Controls ----
    let row = h - 50.0;
    let mid = w * 0.5;
    render_transport(gpu, state, pal, mid, row, frame);

    let vol_w = lerp(70.0, 110.0, ((w - 960.0) / 240.0).clamp(0.0, 1.0));
    let vol = RectF::new(layout.right - vol_w, row - 9.0, vol_w, 18.0);
    state.rect_cin_vol = Some(vol);
    let mut rx = render_volume(gpu, state, pal, vol, DragTarget::CinemaVol, frame);
    let tab_ink = |on: bool| if on { pal.accent_ink } else { pal.text_secondary };
    let mut tools = vec![
        (Icon::Queue, !on_lyrics, UiAction::SetImmersiveTab(ImmersiveTab::Queue)),
        (Icon::Lyrics, on_lyrics, UiAction::SetImmersiveTab(ImmersiveTab::Lyrics)),
    ];
    if state.active_platform == ActivePlatform::Spotify && spotify_api::is_authorized() {
        tools.push((Icon::Speaker, state.spotify_device_menu_open, UiAction::ToggleSpotifyDeviceMenu));
    }
    for (icon, on, action) in tools {
        rx -= 38.0;
        let r = RectF::new(rx, row - 17.0, 34.0, 34.0);
        if on {
            gpu.fill_squircle(r, 17.0, pal.accent_soft);
        }
        icon_button(gpu, state, pal, r, icon, 17.0, tab_ink(on), action, frame);
    }

    if np.is_some() {
        render_lyric_options(gpu, state, pal, layout.left, row, mid - 144.0, frame);
    }

    // ---- Top row ----
    let back = RectF::new(14.0, 9.0, 86.0, 34.0);
    if back.contains(mx, my) {
        gpu.fill_squircle(back, 17.0, pal.hover_wash);
    }
    icon_at(gpu, Icon::Down, RectF::new(back.x + 8.0, back.y, 24.0, back.h), 15.0, pal.text_primary);
    label(gpu, "返回", RectF::new(back.x + 38.0, back.y, 44.0, back.h), 13.5, 600, pal.text_primary);
    frame.push_hit(back, UiAction::SetImmersive(false), true);
    render_window_buttons(gpu, state, pal, w, frame, 1.0);
}

/// Lyric source and translation, from `x` to at most `max_x`.
#[allow(clippy::too_many_arguments)]
fn render_lyric_options(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    x: f32,
    cy: f32,
    max_x: f32,
    frame: &mut UiFrame,
) {
    let source = match state.lyrics_source_pref {
        LyricsSourcePref::Auto if state.lyrics_source.is_empty() => "歌詞：自動".to_string(),
        LyricsSourcePref::Auto => format!("歌詞：{}", state.lyrics_source),
        other => format!("歌詞：{}", other.label()),
    };
    let translated = state.settings.lyrics_translation;
    let translation = if translated { "翻譯：開" } else { "翻譯：關" };
    let tr_w = gpu.measure_text(translation, 12.0, 600) + 26.0;
    let src_w = (gpu.measure_text(&source, 12.0, 600) + 28.0).min(max_x - x - tr_w - 8.0);
    let src_r = RectF::new(x, cy - 15.0, src_w.max(60.0), 30.0);
    let tr_r = RectF::new(src_r.right() + 8.0, src_r.y, tr_w, 30.0);
    for (r, text, on, action) in [
        (
            src_r,
            source.as_str(),
            state.lyrics_source_menu.is_some(),
            UiAction::ToggleLyricsSourceMenu(src_r.right(), src_r.y - 8.0, true),
        ),
        (tr_r, translation, translated, UiAction::ToggleLyricsTranslation),
    ] {
        gpu.fill_squircle(r, 15.0, if on { pal.accent_soft } else { pal.card_bg });
        if r.contains(state.mouse_x, state.mouse_y) {
            gpu.fill_squircle(r, 15.0, pal.hover_wash);
        }
        let ink = if on { pal.text_primary } else { pal.text_secondary };
        label(gpu, text, RectF::new(r.x + 13.0, r.y, r.w - 22.0, r.h), 12.0, 600, ink);
        frame.push_hit(r, action, true);
    }
}

/// The next covers as narrow strips. The one under the pointer widens.
fn render_strips(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    area: RectF,
    next: &[crate::am_agent::QueueTrackItem],
    frame: &mut UiFrame,
) {
    const GAP: f32 = 8.0;
    let heading = RectF::new(area.x, area.y - 32.0, area.w, 22.0);
    label(gpu, "接下來", heading, 13.0, 600, pal.text_secondary);
    // Fewer covers keep the width they have in a full row.
    let slots = SONG_STRIPS as f32;
    let share = area.w - GAP * (slots - 1.0);
    let sum: f32 = state.strip_widths.iter().map(|s| s.pos.max(0.2)).sum();
    let mut x = area.x;
    for (i, item) in next.iter().enumerate() {
        let weight = state.strip_widths[i].pos.max(0.2);
        let r = RectF::new(x, area.y, share * weight / sum, area.h);
        x = r.right() + GAP;
        let art = if item.track.artwork.is_empty() { &item.track.artwork_small } else { &item.track.artwork };
        if !art.is_empty() {
            state.ensure_art_loaded(art);
        }
        gpu.draw_squircle_artwork(r, 12.0, art, pal.input_bg, 1.0);
        let shown = smoothstep01((weight - 2.6) / 1.4);
        if shown > 0.01 {
            let plate = RectF::new(r.x + 6.0, r.bottom() - 52.0, r.w - 12.0, 46.0);
            let p = pal.scaled(shown);
            gpu.fill_squircle(plate, 8.0, p.frame_bg);
            let text = RectF::new(plate.x + 9.0, plate.y + 5.0, plate.w - 14.0, 19.0);
            label(gpu, &item.track.title, text, 12.5, 600, p.text_primary);
            let sub = RectF::new(text.x, text.bottom(), text.w, 17.0);
            label(gpu, &item.track.artist, sub, 11.5, 400, p.text_secondary);
        }
        frame.push_hit(r, UiAction::PlayStrip(item.queue_index, r), true);
        frame.push_context(r, ContextTarget::Track(item.track.clone(), TrackOrigin::Queue(item.queue_index)));
        state.strip_rects.push(r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mosaic_fills_the_width_and_fits_the_page() {
        for w in (560..=1800).step_by(7) {
            for h in [420.0f32, 520.0, 700.0] {
                for cards in 0..=40 {
                    let at = format!("{cards} cards, {w} x {h}");
                    let Some(shape) = MosaicShape::new(cards, w as f32, h) else {
                        assert!(cards < 7 || w > 1200, "no mosaic: {at}");
                        continue;
                    };
                    assert!(shape.height() <= h, "{at}");
                    let cells = shape.cells();
                    assert_eq!(cells.len() + 1, shape.used, "{at}");
                    // Every row ends at the right edge.
                    let grid_w = w as f32 - shape.height() - TILE_GAP;
                    let ends = cells.iter().filter(|c| (c.right() - grid_w).abs() < 0.5).count();
                    assert_eq!(ends, shape.rows, "{at}");
                    assert!(cells.iter().all(|c| c.right() < grid_w + 0.5), "{at}");
                }
            }
        }
    }

    #[test]
    fn song_page_parts_do_not_overlap() {
        for w in (960..=2560).step_by(40) {
            for h in (660..=1440).step_by(30) {
                let l = SongLayout::new(w as f32, h as f32);
                let at = format!("{w} x {h}");
                assert!(l.cover.y >= 60.0, "{at}: {}", l.cover.y);
                assert!(l.cover.bottom() <= h as f32 - 256.0, "{at}");
                assert!(l.moon.0 + l.moon.2 < l.body.x, "{at}");
                assert!(l.body.w >= LYRICS_MIN_W, "{at}: {}", l.body.w);
                if w >= 1180 {
                    assert!(l.body.w - STRIPS_W >= LYRICS_MIN_W, "no strips at {at}");
                }
                assert!(l.body.bottom() <= h as f32 - 220.0, "{at}");
            }
        }
    }
}
