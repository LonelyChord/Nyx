// Drawing helpers for the hand-over between songs in the glass style.

use super::*;
use crate::state::SongText;

/// Cover of the current song. When the song changes, the next cover fades in over the last one.
pub(super) fn draw_song_cover(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    rect: RectF,
    radius: f32,
    alpha: f32,
) {
    let face = &state.song_face;
    let t = face.art_track.sample(Instant::now());
    if t > 0.998 {
        gpu.draw_squircle_artwork(rect, radius, &face.art, pal.card_bg, alpha);
        return;
    }
    let blend = smoothstep01(t.clamp(0.0, 1.0));
    let zoom = |amount: f32| {
        let pad = rect.w * amount * 0.5;
        RectF::new(rect.x - pad, rect.y - pad, rect.w + pad * 2.0, rect.h + pad * 2.0)
    };
    gpu.push_rounded_clip(rect, radius);
    gpu.draw_squircle_artwork(
        zoom(0.035 * blend),
        0.0,
        &face.old_art,
        pal.card_bg,
        alpha * (1.0 - blend * (1.0 - alpha)),
    );
    gpu.draw_squircle_artwork(zoom(0.075 * (1.0 - blend)), 0.0, &face.art, pal.card_bg, alpha * blend);
    gpu.pop_clip();
}

/// Opacity and offset of the current song's text, and of the one it replaces.
#[derive(Clone, Copy)]
pub(super) struct TextSwap {
    pub alpha: f32,
    pub dx: f32,
    old_alpha: f32,
    old_dx: f32,
}

pub(super) fn text_swap(state: &AppState) -> TextSwap {
    let face = &state.song_face;
    let t = face.text_track.sample(Instant::now()).clamp(0.0, 1.0);
    TextSwap {
        alpha: smoothstep01((t - 0.30) / 0.60),
        dx: face.dir * 26.0 * (1.0 - t),
        old_alpha: smoothstep01(1.0 - t / 0.45),
        old_dx: -face.dir * 20.0 * t,
    }
}

impl TextSwap {
    pub fn color(&self, mut c: D2D1_COLOR_F) -> D2D1_COLOR_F {
        c.a *= self.alpha;
        c
    }

    pub fn rect(&self, r: RectF) -> RectF {
        RectF::new(r.x + self.dx, r.y, r.w, r.h)
    }

    /// Draws a line of the previous song on its way out.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_old(
        &self,
        gpu: &mut GpuEngine,
        state: &AppState,
        line: fn(&SongText) -> &str,
        r: RectF,
        size_px: f32,
        weight: u32,
        mut color: D2D1_COLOR_F,
    ) {
        color.a *= self.old_alpha;
        let text = line(&state.song_face.old_text);
        if text.is_empty() || color.a < 0.01 {
            return;
        }
        let r = RectF::new(r.x + self.old_dx, r.y, r.w, r.h);
        gpu.draw_text(text, r, size_px, weight, color, false, DWRITE_TEXT_ALIGNMENT_LEADING, false);
    }
}
