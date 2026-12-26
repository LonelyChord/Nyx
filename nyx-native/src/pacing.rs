//! How often a window is redrawn while something in it moves.

use std::time::{Duration, Instant};

/// Frames per second the user can choose. The last one follows the display.
pub const RATES: [u16; 4] = [60, 120, 180, UNLIMITED];
pub const UNLIMITED: u16 = 0;
pub const DEFAULT_RATE: u16 = 120;

/// Time between two frames, zero if only the display limits them.
pub fn interval(rate: u16) -> Duration {
    match rate {
        UNLIMITED => Duration::ZERO,
        rate => Duration::from_secs(1) / u32::from(rate),
    }
}

/// Keeps the chosen rate on average, even when single frames come a little late.
#[derive(Default)]
pub struct FrameClock {
    next: Option<Instant>,
}

impl FrameClock {
    /// Time until the next frame may be drawn.
    pub fn due_in(&self, now: Instant) -> Duration {
        self.next.map_or(Duration::ZERO, |next| next.saturating_duration_since(now))
    }

    pub fn drawn(&mut self, now: Instant, interval: Duration) {
        // After a pause the rhythm starts anew instead of catching up.
        let from = self.next.filter(|&next| next <= now && now - next < interval).unwrap_or(now);
        self.next = Some(from + interval);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames in one second if the loop wakes up `late` after each was due.
    fn frames(rate: u16, late: Duration) -> usize {
        let start = Instant::now();
        let mut now = start;
        let mut clock = FrameClock::default();
        let mut n = 0;
        while now - start < Duration::from_secs(1) {
            clock.drawn(now, interval(rate));
            n += 1;
            now += clock.due_in(now) + late;
        }
        n
    }

    #[test]
    fn late_frames_do_not_lower_the_rate() {
        for rate in [60, 120, 180] {
            let n = frames(rate, Duration::from_micros(900));
            assert!(n.abs_diff(usize::from(rate)) <= 1, "{rate}: {n}");
        }
    }

    #[test]
    fn a_pause_is_not_caught_up() {
        let start = Instant::now();
        let mut clock = FrameClock::default();
        clock.drawn(start, interval(60));
        let later = start + Duration::from_secs(5);
        assert_eq!(clock.due_in(later), Duration::ZERO);
        clock.drawn(later, interval(60));
        assert_eq!(clock.due_in(later), interval(60));
    }

    #[test]
    fn without_a_limit_a_frame_is_always_due() {
        let now = Instant::now();
        let mut clock = FrameClock::default();
        clock.drawn(now, interval(UNLIMITED));
        assert_eq!(clock.due_in(now), Duration::ZERO);
    }
}
