// Sleep timer: pauses playback after a while or at the end of the current song.

use super::*;

/// Minutes offered in the menu.
pub const SLEEP_MINUTES: [u64; 5] = [15, 30, 45, 60, 90];

/// Pausing this long before the end keeps the next song from being heard. It must stay longer
/// than the 200 ms that the main loop may sleep while the window is hidden.
const END_MARGIN_SEC: f64 = 0.35;
/// A song that changes with no more than this left ended by itself instead of being skipped.
const NATURAL_END_SEC: f64 = 3.0;

#[derive(Clone, Debug, PartialEq)]
pub enum SleepTimer {
    At(Instant),
    EndOfTrack {
        song: String,
        /// Time left in `song` when last checked.
        left_sec: f64,
        /// The user has just skipped, so the next change of song is not its end.
        manual_skip_until: Option<Instant>,
    },
}

/// What is playing, as far as the timer cares.
#[derive(Clone, Copy, Debug)]
struct Playhead<'a> {
    song: &'a str,
    playing: bool,
    left_sec: f64,
}

impl SleepTimer {
    /// Follows the playhead and returns true once playback should stop.
    fn step(&mut self, now: Instant, head: Playhead) -> bool {
        match self {
            Self::At(at) => now >= *at,
            Self::EndOfTrack { song, left_sec, manual_skip_until } => {
                if manual_skip_until.is_some_and(|until| now < until) {
                    if head.song.is_empty() || head.song == song {
                        return false;
                    }
                    *manual_skip_until = None;
                    *song = head.song.to_string();
                }
                if head.song.is_empty() {
                    return false;
                }
                if head.song != song {
                    if !song.is_empty() && *left_sec <= NATURAL_END_SEC {
                        return true;
                    }
                    // The user skipped: stop after the song they went to.
                    *song = head.song.to_string();
                }
                *left_sec = head.left_sec;
                head.playing && head.left_sec <= END_MARGIN_SEC
            }
        }
    }
}

impl AppState {
    /// The user picks another song, so an "end of the song" timer moves on to that one.
    pub fn note_manual_skip(&mut self) {
        if let Some(SleepTimer::EndOfTrack { manual_skip_until, .. }) = self.sleep_timer.as_mut() {
            *manual_skip_until = Some(Instant::now() + Duration::from_secs(3));
        }
    }

    fn sleep_playhead(&self) -> (String, bool, f64) {
        let song = self
            .snap
            .now_playing
            .as_ref()
            .map(|t| t.effective_id().to_string())
            .unwrap_or_default();
        let dur = self.snap.duration_sec;
        let left = if dur > 0.0 { dur - self.smooth_position_sec() } else { f64::MAX };
        (song, self.snap.playing, left)
    }

    pub fn set_sleep_minutes(&mut self, minutes: u64) {
        self.sleep_timer = Some(SleepTimer::At(Instant::now() + Duration::from_secs(minutes * 60)));
        self.sleep_toast(&format!("{minutes} 分鐘後暫停播放"));
    }

    pub fn set_sleep_end_of_track(&mut self) {
        let (song, _, left_sec) = self.sleep_playhead();
        self.sleep_timer = Some(SleepTimer::EndOfTrack { song, left_sec, manual_skip_until: None });
        self.sleep_toast("播完這首歌後暫停");
    }

    pub fn cancel_sleep_timer(&mut self) {
        self.sleep_timer = None;
        self.sleep_toast("已關閉睡眠定時器");
    }

    fn sleep_toast(&mut self, text: &str) {
        let now = Instant::now();
        self.sleep_menu = None;
        self.toast = Some((text.to_string(), false, now, now + Duration::from_secs(3)));
    }

    /// Short text for the top bar while the timer runs.
    pub fn sleep_label(&self) -> Option<String> {
        Some(match self.sleep_timer.as_ref()? {
            SleepTimer::At(at) => {
                let left = at.saturating_duration_since(Instant::now()).as_secs();
                format!("{} 分", left.div_ceil(60).max(1))
            }
            SleepTimer::EndOfTrack { .. } => "這首後".to_string(),
        })
    }

    /// Pauses playback when the timer runs out. Returns true if the screen has to be redrawn.
    pub fn step_sleep_timer(&mut self) -> bool {
        let Some(mut timer) = self.sleep_timer.take() else {
            return false;
        };
        let (song, playing, left_sec) = self.sleep_playhead();
        if !timer.step(Instant::now(), Playhead { song: &song, playing, left_sec }) {
            self.sleep_timer = Some(timer);
            let label = self.sleep_label().unwrap_or_default();
            let changed = label != self.sleep_label_shown;
            self.sleep_label_shown = label;
            return changed;
        }
        if playing {
            // For Spotify only "toggle" also updates what Nyx shows right away.
            let action = match self.active_platform {
                ActivePlatform::AppleMusic => "pause",
                ActivePlatform::Spotify => "toggle",
            };
            self.send_control(action, None);
            self.sleep_toast("睡眠定時器已暫停播放");
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(song: &str, left_sec: f64) -> Playhead<'_> {
        Playhead { song, playing: true, left_sec }
    }

    fn after(song: &str) -> SleepTimer {
        SleepTimer::EndOfTrack { song: song.to_string(), left_sec: 100.0, manual_skip_until: None }
    }

    #[test]
    fn explicit_skip_near_end_follows_new_song() {
        let now = Instant::now();
        let mut t = SleepTimer::EndOfTrack {
            song: "a".into(),
            left_sec: 0.4,
            manual_skip_until: Some(now + Duration::from_secs(3)),
        };
        assert!(!t.step(now, head("a", 0.02)));
        assert!(!t.step(now, head("b", 160.0)));
        assert!(t.step(now, head("b", 0.2)));
    }

    #[test]
    fn minutes_run_out_on_time() {
        let now = Instant::now();
        let mut t = SleepTimer::At(now + Duration::from_secs(60));
        assert!(!t.step(now + Duration::from_secs(59), head("a", 90.0)));
        assert!(t.step(now + Duration::from_secs(60), head("a", 90.0)));
    }

    #[test]
    fn stops_just_before_the_song_ends() {
        let now = Instant::now();
        let mut t = after("a");
        assert!(!t.step(now, head("a", 5.0)));
        assert!(t.step(now, head("a", 0.2)));
    }

    #[test]
    fn stops_when_the_end_was_missed() {
        let now = Instant::now();
        let mut t = after("a");
        assert!(!t.step(now, head("a", 1.0)));
        assert!(t.step(now, head("b", 200.0)));
    }

    #[test]
    fn skipping_moves_the_timer_to_the_next_song() {
        let now = Instant::now();
        let mut t = after("a");
        assert!(!t.step(now, head("a", 80.0)));
        assert!(!t.step(now, head("b", 200.0)));
        assert!(t.step(now, head("b", 0.1)));
    }

    #[test]
    fn a_song_paused_at_its_end_does_not_trigger() {
        let mut t = after("a");
        let paused = Playhead { song: "a", playing: false, left_sec: 0.0 };
        assert!(!t.step(Instant::now(), paused));
    }
}
