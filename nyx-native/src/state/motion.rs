// State behind the animations of the glass style: the hand-over between songs, hover fades,
// the sliding sidebar highlight and the entrance of a page's cards and rows.

use super::*;

/// How long a new cover may take to load before the old one is replaced anyway.
const COVER_WAIT: Duration = Duration::from_millis(700);

/// Title, artist and album as shown.
#[derive(Clone, Default, PartialEq)]
pub struct SongText {
    pub title: String,
    pub artist: String,
    pub album: String,
}

/// What the player shows of the current song, and what it showed before.
pub struct SongFace {
    pub text: SongText,
    pub old_text: SongText,
    pub text_track: AnimTrack,
    pub art: String,
    pub old_art: String,
    pub art_track: AnimTrack,
    /// 1 = moving on to a later song, -1 = going back.
    pub dir: f32,
    song: String,
    /// Songs that `text` and `art` belong to.
    text_song: String,
    art_song: String,
    changed_at: Instant,
    /// Last press of the "previous" button.
    pub back_at: Option<Instant>,
}

impl SongFace {
    pub fn new(now: Instant) -> Self {
        Self {
            text: SongText::default(),
            old_text: SongText::default(),
            text_track: AnimTrack::settled(1.0, now),
            art: String::new(),
            old_art: String::new(),
            art_track: AnimTrack::settled(1.0, now),
            dir: 1.0,
            song: String::new(),
            text_song: String::new(),
            art_song: String::new(),
            changed_at: now,
            back_at: None,
        }
    }
}

#[derive(Default)]
pub struct HoverFade {
    pos: f32,
    on: bool,
}

/// Highlight behind the current entry of the sidebar, in list coordinates.
pub struct NavPill {
    pub y: AnimTrack,
    shown: bool,
}

impl NavPill {
    pub fn new(now: Instant) -> Self {
        Self { y: AnimTrack::settled(0.0, now), shown: false }
    }
}

impl AppState {
    /// Returns true while something is still moving.
    pub(super) fn step_motion(&mut self, dt: f32, now: Instant) -> bool {
        let mut active = self.step_song_face(now);
        let step = 1.0 - (-18.0 * dt).exp();
        self.hover_fades.retain(|_, fade| {
            let target = if fade.on { 1.0 } else { 0.0 };
            if (target - fade.pos).abs() < 0.01 {
                fade.pos = target;
                return fade.on;
            }
            fade.pos += (target - fade.pos) * step;
            active = true;
            true
        });
        active |= self.nav_pill.y.is_active(now) || self.lyrics_track.is_active(now);

        let sheet = (self.lyrics_song_id.clone(), self.lyrics_loading, self.lyrics_lines.len());
        if sheet != self.lyrics_sheet {
            self.lyrics_sheet = sheet;
            self.lyrics_track = AnimTrack::settled(0.0, now);
            let dur = self.anim_dur(0.46);
            self.lyrics_track.set_target(1.0, dur, EaseKind::EaseOut, now);
            active = true;
        }
        active
    }

    fn step_song_face(&mut self, now: Instant) -> bool {
        let np = self.snap.now_playing.as_ref();
        let song = np.map(|t| t.effective_id().to_string()).unwrap_or_default();
        let text = np
            .map(|t| SongText {
                title: t.title.clone(),
                artist: t.artist.clone(),
                album: t.album.clone(),
            })
            .unwrap_or_default();
        let (text_dur, art_dur) = (self.anim_dur(0.42), self.anim_dur(0.48));
        let art = self.current_art_url();
        let ready = song.is_empty() || self.cover_tones.contains_key(art.trim());
        let face = &mut self.song_face;

        if song != face.song {
            face.song = song;
            face.changed_at = now;
            let back = face.back_at.take();
            let recent = back.is_some_and(|at| now.duration_since(at) < Duration::from_secs(6));
            face.dir = if recent { -1.0 } else { 1.0 };
        }
        if text != face.text {
            face.old_text = std::mem::replace(&mut face.text, text);
            // Details that arrive late for the same song just appear.
            face.text_track = AnimTrack::settled(1.0, now);
            if face.text_song != face.song {
                face.text_song = face.song.clone();
                face.text_track = AnimTrack::settled(0.0, now);
                face.text_track.set_target(1.0, text_dur, EaseKind::NyxSpring, now);
            }
        }
        let waiting = art != face.art;
        if waiting && (ready || now.duration_since(face.changed_at) > COVER_WAIT) {
            face.old_art = std::mem::replace(&mut face.art, art);
            face.art_track = AnimTrack::settled(1.0, now);
            if face.art_song != face.song || face.old_art.is_empty() {
                face.art_song = face.song.clone();
                face.art_track = AnimTrack::settled(0.0, now);
                face.art_track.set_target(1.0, art_dur, EaseKind::NyxSpring, now);
            }
        }
        waiting || face.text_track.is_active(now) || face.art_track.is_active(now)
    }

    /// Call once per frame before drawing. Whatever is still hovered reports back in.
    pub fn begin_hover_frame(&mut self) {
        for fade in self.hover_fades.values_mut() {
            fade.on = false;
        }
    }

    /// How far the control `key` has faded to its hovered look (0 to 1).
    pub fn hover_fade(&mut self, key: &str, hovered: bool) -> f32 {
        if self.is_moon() {
            return if hovered { 1.0 } else { 0.0 };
        }
        if let Some(fade) = self.hover_fades.get_mut(key) {
            fade.on |= hovered;
            return fade.pos;
        }
        if hovered {
            self.hover_fades.insert(key.to_string(), HoverFade { pos: 0.0, on: true });
        }
        0.0
    }

    /// Position and opacity of the sidebar highlight, given where the current entry is.
    pub fn nav_pill_at(&mut self, entry: Option<f32>) -> (f32, f32) {
        let now = Instant::now();
        let alpha = self.hover_fade("nav:pill", entry.is_some());
        if let Some(y) = entry {
            // Nothing to slide from, or the list itself is moving.
            if !self.nav_pill.shown || self.sidebar_track.is_active(now) {
                self.nav_pill.y = AnimTrack::settled(y, now);
            } else if (y - self.nav_pill.y.to).abs() > 0.01 {
                let dur = self.anim_dur(0.38);
                self.nav_pill.y.set_target(y, dur, EaseKind::NyxSpring, now);
            }
        }
        self.nav_pill.shown = entry.is_some() || alpha > 0.02;
        (self.nav_pill.y.sample(now), alpha)
    }

    /// Opacity and vertical offset of the `order`-th thing on a page that just opened.
    pub fn page_entrance(&self, order: f32) -> (f32, f32) {
        let now = Instant::now();
        if self.is_moon()
            || self.page_trans_dir == PageTransitionDir::Back
            || !self.page_trans_track.is_active(now)
        {
            return (1.0, 0.0);
        }
        let t = entrance_progress(self.page_trans_track.raw_t(now), order);
        (t, (1.0 - t) * 22.0 * self.page_trans_sign)
    }

    /// Where the flying cover is right now, with its corner radius.
    pub fn flight_rect(&self, now: Instant) -> Option<(RectF, f32)> {
        let f = self.artwork_flight.as_ref()?;
        let to = match f.target {
            FlightTarget::ImmersiveCover => self.rect_imm_cover,
            FlightTarget::DockCover => self.rect_dock_cover,
            FlightTarget::CinemaCover => self.rect_cin_cover,
            FlightTarget::DetailHero => self.rect_detail_hero,
            FlightTarget::Card(ref key) => self.card_rects.get(key).copied(),
        }?;
        let t = f.track.sample(now);
        Some((RectF::lerp(f.from_rect, to, t), f.from_radius + (f.to_radius - f.from_radius) * t))
    }

    /// Sends the cover of the current song to `target`. One that is already on its way
    /// there or back turns around from where it is.
    pub(super) fn fly_song_cover(&mut self, target: FlightTarget, to_radius: f32, rest: Option<(RectF, f32)>, dur: f32) {
        let now = Instant::now();
        let art = self.current_art_url();
        if art.is_empty() || self.settings.anim_speed <= 0.01 {
            return;
        }
        let in_air = self
            .artwork_flight
            .as_ref()
            .is_some_and(|f| f.artwork_url == art && f.track.is_active(now) && is_song_cover(&f.target));
        let start = if in_air { self.flight_rect(now) } else { None };
        let Some((from_rect, from_radius)) = start.or(rest) else {
            return;
        };
        let mut track = AnimTrack::settled(0.0, now);
        track.set_target(1.0, dur, EaseKind::NyxSpring, now);
        self.artwork_flight = Some(ArtworkFlight {
            from_rect,
            from_radius,
            to_radius,
            artwork_url: art,
            target,
            track,
        });
    }
}

fn is_song_cover(target: &FlightTarget) -> bool {
    matches!(
        target,
        FlightTarget::ImmersiveCover | FlightTarget::DockCover | FlightTarget::CinemaCover
    )
}

/// Each thing starts a little after the one before it, and all have arrived by `t` = 1.
fn entrance_progress(t: f32, order: f32) -> f32 {
    let start = 0.06 + order.clamp(0.0, 9.0) * 0.035;
    let u = ((t - start) / 0.60).clamp(0.0, 1.0);
    1.0 - (1.0 - u).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entrance_is_staggered_and_complete() {
        for order in 0..40 {
            assert_eq!(entrance_progress(0.0, order as f32), 0.0);
            assert_eq!(entrance_progress(1.0, order as f32), 1.0);
        }
        assert!(entrance_progress(0.3, 0.0) > entrance_progress(0.3, 4.0));
    }
}
