use super::*;
use std::collections::BTreeSet;

pub struct Selection {
    platform: ActivePlatform,
    current: Option<String>,
    expected: Vec<String>,
    pub rows: BTreeSet<usize>,
}

impl AppState {
    pub fn toggle_selection(&mut self) {
        if self.queue_selection.take().is_some() || !self.can_edit_queue() {
            return;
        }
        let first = self.first_upcoming_row();
        if first >= self.snap.queue.len() {
            return;
        }
        self.queue_selection = Some(Selection {
            platform: self.active_platform,
            current: self.snap.now_playing.as_ref().map(|t| t.effective_id().to_owned()),
            expected: self.snap.queue[first..].iter().map(|q| q.track.effective_id().to_owned()).collect(),
            rows: BTreeSet::new(),
        });
    }
    pub fn check_selection(&mut self) -> bool {
        let Some(s) = &self.queue_selection else {
            return false;
        };
        let first = self.first_upcoming_row();
        let list = &self.snap.queue[first..];
        if !self.immersive_open && !self.cinema_mode
            || self.immersive_tab != ImmersiveTab::Queue
            || self.mini_mode
        {
            self.queue_selection = None;
            return true;
        }
        if s.platform != self.active_platform
            || !self.can_edit_queue()
            || s.current.as_deref() != self.snap.now_playing.as_ref().map(|t| t.effective_id())
            || list.len() != s.expected.len()
            || list.iter().zip(&s.expected).any(|(q, id)| q.track.effective_id() != id)
        {
            self.queue_selection = None;
            let now = Instant::now();
            self.toast =
                Some(("待播清單已變動，請重新選取".into(), false, now, now + Duration::from_secs(3)));
            return true;
        }
        false
    }
    pub fn select_upcoming_row(&mut self, i: usize) {
        if let Some(s) = &mut self.queue_selection {
            if i < s.expected.len() && !s.rows.insert(i) {
                s.rows.remove(&i);
            }
        }
    }
    pub fn select_upcoming(&mut self) {
        if let Some(s) = &mut self.queue_selection {
            if s.rows.len() == s.expected.len() {
                s.rows.clear()
            } else {
                s.rows = (0..s.expected.len()).collect();
            }
        }
    }
    pub fn apply_selection(&mut self, front: bool) {
        if self.check_selection() || !self.queue_selection.as_ref().is_some_and(|s| !s.rows.is_empty()) {
            return;
        }
        let Some(s) = self.queue_selection.take() else {
            return;
        };
        self.edit_queue(QueueEdit::Batch {
            expected: s.expected,
            offsets: s.rows.into_iter().collect(),
            front,
        });
        if front {
            self.queue_scroll
                .set_target((self.first_upcoming_row() as f32 * QUEUE_PITCH).min(self.queue_scroll_max));
        }
    }
}
