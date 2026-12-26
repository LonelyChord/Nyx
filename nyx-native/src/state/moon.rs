// State of the flat "月相" style: colours that follow the cover, the wipe between songs
// on the song page, and the tiles of the home page.

use super::*;

/// Next covers shown as strips on the song page.
pub const SONG_STRIPS: usize = 5;

impl Mosaic {
    pub fn new(now: Instant) -> Self {
        Self {
            big: String::new(),
            played: String::new(),
            big_on_right: false,
            from: HashMap::new(),
            last: HashMap::new(),
            track: AnimTrack::settled(1.0, now),
        }
    }
}

impl AppState {
    pub fn is_moon(&self) -> bool {
        self.settings.style == "moon"
    }

    pub fn set_style(&mut self, style: &str) {
        self.settings.style = style.to_string();
        self.clear_blur_lyrics_flag = true;
        self.song_shown.clear();
        self.tone = self.target_tone();
        self.save_settings();
    }

    fn target_tone(&self) -> Tone {
        if let Some(preset) = crate::personal::preset(&self.settings) {
            return Tone { hue: preset.hue, pop_hue: preset.pop, chroma: 0.76 };
        }
        if !self.settings.dynamic_accent || self.snap.now_playing.is_none() {
            return Tone::default();
        }
        // Until the cover is decoded, stay with the colours on screen.
        self.cover_tones.get(self.current_art_url().trim()).copied().unwrap_or(self.tone)
    }

    /// Returns true while something is still moving.
    pub(super) fn step_moon(&mut self, dt: f32, now: Instant) -> bool {
        let target = self.target_tone();
        let mut active = self.tone.approach(target, 1.0 - (-5.0 * dt).exp());
        active |= self.song_wipe.is_active(now) || self.mosaic.track.is_active(now);
        for (i, spring) in self.strip_widths.iter_mut().enumerate() {
            let hovered = self.immersive_open
                && self.strip_rects.get(i).is_some_and(|r| r.contains(self.mouse_x, self.mouse_y));
            spring.set_target(if hovered { 4.5 } else { 1.0 });
            active |= spring.step(dt, SPRING_PRESS_OUT, 0.002, 0.01);
        }
        active
    }

    /// Notices a new song. Returns true when the song page should wipe over to it, in which
    /// case the colours change at once because the old page stays visible as a picture.
    pub fn begin_song_wipe(&mut self) -> bool {
        let now = Instant::now();
        let key = self
            .snap
            .now_playing
            .as_ref()
            .map(|t| t.effective_id().to_string())
            .unwrap_or_default();
        if key == self.song_shown {
            return false;
        }
        let had_song = !self.song_shown.is_empty();
        self.song_shown = key;
        let clicked = self
            .strip_clicked
            .take()
            .filter(|(_, at)| now.duration_since(*at) < Duration::from_secs(6))
            .map(|(r, _)| r);
        let settled = self.immersive_open && !self.imm_track.is_active(now) && self.imm_anim > 0.99;
        if !had_song || !settled || self.settings.anim_speed <= 0.01 {
            return false;
        }
        let cover = self.rect_imm_cover.unwrap_or_default();
        let from = clicked.unwrap_or(RectF::new(cover.right() + cover.w, cover.y, 44.0, cover.h));
        self.song_wipe_center = (from.x + from.w * 0.5, from.y + from.h * 0.5);
        self.song_wipe = AnimTrack::settled(0.0, now);
        let wipe = self.anim_dur(0.70);
        self.song_wipe.set_target(1.0, wipe, EaseKind::NyxSpring, now);
        self.tone = self.target_tone();
        let art = self.current_art_url();
        if clicked.is_some() && !art.is_empty() {
            let mut track = AnimTrack::settled(0.0, now);
            track.set_target(1.0, self.anim_dur(0.62), EaseKind::NyxSpring, now);
            self.artwork_flight = Some(ArtworkFlight {
                from_rect: from,
                from_radius: 12.0,
                to_radius: 18.0,
                artwork_url: art,
                target: FlightTarget::ImmersiveCover,
                track,
            });
        }
        true
    }

    /// Chooses the large tile: what was started last, then the album that is playing.
    pub fn mosaic_pick(&self, cards: &[CollectionCard]) -> String {
        let album = self.snap.now_playing.as_ref().map_or("", |t| t.album.trim());
        cards
            .iter()
            .find(|c| !self.mosaic.played.is_empty() && c.id == self.mosaic.played)
            .or_else(|| cards.iter().find(|c| !album.is_empty() && c.name.trim() == album))
            .or_else(|| cards.iter().find(|c| c.id == self.mosaic.big))
            .or_else(|| cards.first())
            .map(|c| c.id.clone())
            .unwrap_or_default()
    }

    /// Makes `big` the large tile and sends every tile from where it is to its new place.
    pub fn mosaic_focus(&mut self, big: String) {
        if big == self.mosaic.big {
            return;
        }
        let now = Instant::now();
        let first = self.mosaic.big.is_empty();
        self.mosaic.big = big;
        if first {
            return;
        }
        self.mosaic.big_on_right = !self.mosaic.big_on_right;
        self.mosaic.from = self.mosaic.last.clone();
        self.mosaic.track = AnimTrack::settled(0.0, now);
        let dur = self.anim_dur(0.80);
        self.mosaic.track.set_target(1.0, dur, EaseKind::NyxSpring, now);
    }
}
