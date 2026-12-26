//! What the desktop lyrics show. Their window is in `floating.rs`.

use super::immersive::draw_karaoke_line;
use super::*;
use std::time::Duration;

const PAD: f32 = 28.0;
const ROW: f32 = 1.32;
/// Long lines shrink down to this, and then take two rows.
const SMALLEST: f32 = 0.62;
const TWO_ROWS: f32 = 0.54;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptionButton {
    Lock,
    Close,
}

/// The text on show, with everything else that changes the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Caption {
    line: Option<usize>,
    main: String,
    sub: String,
    /// When the last word ends, for lines that light up word by word.
    sung_until: Option<i64>,
    /// Position in the song while it is paused.
    paused_at: Option<i64>,
    look: String,
}

impl Caption {
    pub fn of(state: &AppState) -> Self {
        let set = &state.settings;
        let pos = state.lyrics_pos_ms();
        let index = state.current_active_lyric_idx();
        let line = index.and_then(|i| state.lyrics_lines.get(i)).filter(|l| !l.text.trim().is_empty());
        let (main, sub) = match (line, &state.snap.now_playing) {
            (Some(l), _) if set.lyrics_translation && !l.translation.trim().is_empty() => {
                (l.text.trim(), l.translation.trim())
            }
            (Some(l), _) => {
                let rest = &state.lyrics_lines[index.map_or(0, |i| i + 1)..];
                let next = rest.iter().map(|l| l.text.trim()).find(|t| !t.is_empty());
                (l.text.trim(), next.unwrap_or(""))
            }
            (None, Some(song)) => (song.title.as_str(), song.artist.as_str()),
            (None, None) => ("Nyx", ""),
        };
        let just_locked = set.desktop_lyrics_locked
            && state.desktop_lyrics_locked_at.is_some_and(|at| at.elapsed() < Duration::from_secs(3));
        let sub = if just_locked { "已鎖定，可以在 Nyx 的歌詞設定解鎖" } else { sub };
        let words = line.and_then(|l| l.words.as_deref()).filter(|_| set.karaoke_words);
        Self {
            line: line.and(index),
            main: main.to_string(),
            sub: sub.to_string(),
            sung_until: words.and_then(|w| w.last()).and_then(|w| w.end),
            paused_at: (!state.snap.playing).then_some(pos),
            look: format!(
                "{} {} {} {} {}",
                set.style, set.light_theme, set.font_family, set.english_font, set.lyrics_size
            ),
        }
    }

    pub fn same_text(&self, other: &Self) -> bool {
        self.line == other.line && self.main == other.main
    }

    /// Whether words are lighting up right now.
    pub fn is_sung_at(&self, state: &AppState) -> bool {
        // The light leaves the last word a little after it ends.
        state.snap.playing && self.sung_until.is_some_and(|end| state.lyrics_pos_ms() < end + 600)
    }
}

/// Time until the next line starts.
pub fn next_line_in(state: &AppState) -> Duration {
    if !state.snap.playing {
        return Duration::MAX;
    }
    let pos = state.lyrics_pos_ms() + LYRIC_LEAD_MS;
    let next = state.lyrics_lines.iter().filter_map(|l| l.start).find(|&start| start > pos);
    next.map_or(Duration::MAX, |start| Duration::from_millis((start - pos) as u64))
}

fn font_size(state: &AppState) -> f32 {
    state.settings.lyrics_size.clamp(18.0, 40.0)
}

fn sub_size(state: &AppState) -> f32 {
    (font_size(state) * 0.5).clamp(13.0, 18.0)
}

/// Height of the window for the chosen lyric size.
pub fn height(state: &AppState) -> f32 {
    (font_size(state) * 1.4 + sub_size(state) * 1.6 + 26.0).round()
}

pub fn buttons(width: f32) -> [(CaptionButton, RectF); 2] {
    let close = RectF::new(width - 62.0, 9.0, 50.0, 26.0);
    [(CaptionButton::Lock, RectF::new(close.x - 56.0, 9.0, 50.0, 26.0)), (CaptionButton::Close, close)]
}

/// Font size for a line that is `natural` wide at `size`, and whether it needs two rows.
fn fit(natural: f32, room: f32, size: f32) -> (f32, bool) {
    let scale = room / natural.max(1.0);
    if scale >= 1.0 {
        (size, false)
    } else if scale >= SMALLEST {
        // Slightly smaller than needed, because widths are rounded.
        (size * scale * 0.985, false)
    } else {
        (size * TWO_ROWS, true)
    }
}

fn words_width(gpu: &mut GpuEngine, words: &[TimedWord], room: f32, font: f32) -> f32 {
    let mut width = 0.0;
    for w in words {
        let text = if width == 0.0 { w.text.trim_start() } else { w.text.as_str() };
        if !text.is_empty() {
            width += gpu.create_lyric_layout(text, room, font, 700).map_or(0.0, |(_, w, _)| w);
        }
    }
    width
}

/// `entered` goes from 0 to 1 when the text changes, `hover` while the pointer is over the window.
pub fn draw(gpu: &mut GpuEngine, state: &AppState, caption: &Caption, entered: f32, hover: f32) {
    let pal = build_palette(state);
    let (w, h) = (gpu.width_dip(), gpu.height_dip());
    let full = RectF::new(0.0, 0.0, w, h);
    let back = if pal.flat {
        tones::with_alpha(Shades::new(state.tone, pal.is_light).panel, lerp(0.92, 1.0, hover))
    } else {
        let base = if pal.is_light { 0xf6f6fb } else { 0x10111c };
        color_rgba(base, lerp(if pal.is_light { 0.80 } else { 0.68 }, 0.95, hover))
    };
    gpu.fill_window(back, 20.0);
    if !pal.flat {
        let edge = if pal.is_light { 0x10111c } else { 0xffffff };
        gpu.stroke_squircle(full.inset(0.6, 0.6), 19.4, color_rgba(edge, 0.13), 1.0);
    }

    let ease = 1.0 - (1.0 - entered).powi(3);
    let rise = 6.0 * (1.0 - ease);
    let size = font_size(state);
    let room = w - PAD * 2.0;
    let row = RectF::new(PAD, 12.0 + rise, room, size * 1.4);
    let line = caption.line.and_then(|i| state.lyrics_lines.get(i));
    let words = line.and_then(|l| l.words.as_deref()).filter(|_| caption.sung_until.is_some());
    if let Some(words) = words {
        let natural = words_width(gpu, words, room, size);
        let (font, two_rows) = fit(natural, room, size);
        let rows = if two_rows { 2.0 } else { 1.0 };
        let width = if two_rows { room } else { words_width(gpu, words, room, font) };
        let x = row.x + (room - width).max(0.0) * 0.5;
        let y = row.y + (row.h - font * ROW * rows) * 0.5;
        // Without a limit in one row, so that rounding cannot push the last word to a second.
        let limit = if two_rows { room } else { room + size };
        draw_karaoke_line(gpu, pal, words, state.lyrics_pos_ms(), x, y, limit, font, ease);
    } else {
        let natural = gpu.measure_text(&caption.main, size, 700);
        let (font, two_rows) = fit(natural, room, size);
        let mut ink = pal.text_primary;
        ink.a *= ease;
        gpu.draw_text(&caption.main, row, font, 700, ink, two_rows, DWRITE_TEXT_ALIGNMENT_CENTER, false);
    }
    let sub = sub_size(state);
    let mut ink = pal.text_secondary;
    ink.a *= ease;
    gpu.draw_text(
        &caption.sub,
        RectF::new(PAD, row.bottom() + 2.0, room, sub * 1.6),
        sub,
        500,
        ink,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );

    if hover > 0.0 {
        for (button, r) in buttons(w) {
            let label = if button == CaptionButton::Lock { "鎖定" } else { "關閉" };
            let solid = if pal.is_light { 0xe6e6ef } else { 0x2b2c3a };
            let mut ink = pal.text_primary;
            ink.a *= hover;
            gpu.fill_squircle(r, 13.0, color_rgba(solid, hover));
            gpu.draw_text(label, r, 12.0, 600, ink, false, DWRITE_TEXT_ALIGNMENT_CENTER, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_shrink_before_they_wrap() {
        assert_eq!(fit(400.0, 700.0, 28.0), (28.0, false));
        let (font, two_rows) = fit(900.0, 700.0, 28.0);
        assert!(!two_rows && font < 28.0 && 900.0 * font / 28.0 <= 700.0);
        assert_eq!(fit(1600.0, 700.0, 28.0), (28.0 * TWO_ROWS, true));
    }

    #[test]
    fn buttons_stay_inside_the_window() {
        let [(_, lock), (_, close)] = buttons(420.0);
        assert!(lock.right() < close.x && close.right() < 420.0);
    }
}
