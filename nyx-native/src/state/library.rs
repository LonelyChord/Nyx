//! Sorting and filtering for the library's 專輯 and 歌曲 pages.

use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibraryStatus {
    #[default]
    Loading,
    /// The first page of each list is showing while the rest downloads.
    Partial,
    Ready,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibrarySort {
    /// The order the service returned.
    Service,
    Title,
    Artist,
    Album,
    Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortOrder {
    pub key: LibrarySort,
    pub descending: bool,
}

impl Default for SortOrder {
    fn default() -> Self {
        Self {
            key: LibrarySort::Service,
            descending: false,
        }
    }
}

impl SortOrder {
    /// Choosing the active key again reverses the direction.
    pub fn choose(self, key: LibrarySort) -> Self {
        Self {
            key,
            descending: self.key == key && !self.descending,
        }
    }
}

pub trait LibraryItem: Clone {
    fn title(&self) -> &str;
    fn artist(&self) -> &str;
    fn album(&self) -> &str {
        ""
    }
    fn duration_ms(&self) -> u64 {
        0
    }
}

impl LibraryItem for AgentTrack {
    fn title(&self) -> &str {
        &self.title
    }
    fn artist(&self) -> &str {
        &self.artist
    }
    fn album(&self) -> &str {
        &self.album
    }
    fn duration_ms(&self) -> u64 {
        self.duration_ms
    }
}

impl LibraryItem for CollectionCard {
    fn title(&self) -> &str {
        &self.name
    }
    fn artist(&self) -> &str {
        &self.subtitle
    }
}

/// Byte key that orders text the way Windows does for the user's language:
/// case-insensitive, with digit runs compared as numbers.
fn collation_key(text: &str) -> Vec<u8> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::Globalization::{
        LCMapStringEx, LCMAP_SORTKEY, NORM_IGNORECASE, SORT_DIGITSASNUMBERS,
    };

    let src: Vec<u16> = text.trim().encode_utf16().collect();
    if src.is_empty() {
        return Vec::new();
    }
    let flags = LCMAP_SORTKEY | NORM_IGNORECASE.0 | SORT_DIGITSASNUMBERS.0;
    // With LCMAP_SORTKEY both the length and the output are in bytes, although the
    // binding types the buffer as UTF-16.
    let fallback = || text.trim().to_lowercase().into_bytes();
    unsafe {
        let needed = LCMapStringEx(PCWSTR::null(), flags, &src, None, None, None, LPARAM(0));
        if needed <= 0 {
            return fallback();
        }
        let mut buf = vec![0u16; needed as usize];
        let written =
            LCMapStringEx(PCWSTR::null(), flags, &src, Some(&mut buf), None, None, LPARAM(0));
        if written <= 0 {
            return fallback();
        }
        buf.iter()
            .flat_map(|w| w.to_le_bytes())
            .take(written as usize)
            .collect()
    }
}

fn arrange<T: LibraryItem>(source: &[T], filter: &str, order: SortOrder) -> Vec<T> {
    let terms: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
    let mut shown: Vec<T> = source
        .iter()
        .filter(|it| {
            terms.is_empty() || {
                let hay = format!("{}\n{}\n{}", it.title(), it.artist(), it.album()).to_lowercase();
                terms.iter().all(|t| hay.contains(t.as_str()))
            }
        })
        .cloned()
        .collect();
    match order.key {
        LibrarySort::Service => {}
        LibrarySort::Title => shown.sort_by_cached_key(|it| collation_key(it.title())),
        LibrarySort::Artist => {
            shown.sort_by_cached_key(|it| (collation_key(it.artist()), collation_key(it.title())))
        }
        // No title tie-break: keeps an album's own track order.
        LibrarySort::Album => shown.sort_by_cached_key(|it| collation_key(it.album())),
        LibrarySort::Duration => shown.sort_by_key(|it| it.duration_ms()),
    }
    if order.descending {
        shown.reverse();
    }
    shown
}

/// The arranged list, rebuilt only when the source, filter or order changes, since
/// pages ask for it on every frame.
pub struct LibraryView<T> {
    source: Arc<Vec<T>>,
    filter: String,
    order: SortOrder,
    shown: Arc<Vec<T>>,
}

impl<T> Default for LibraryView<T> {
    fn default() -> Self {
        let empty = Arc::new(Vec::new());
        Self {
            source: Arc::clone(&empty),
            filter: String::new(),
            order: SortOrder::default(),
            shown: empty,
        }
    }
}

impl<T: LibraryItem> LibraryView<T> {
    pub fn get(&mut self, source: &Arc<Vec<T>>, filter: &str, order: SortOrder) -> Arc<Vec<T>> {
        let filter = filter.trim();
        if !Arc::ptr_eq(&self.source, source) || self.filter != filter || self.order != order {
            self.source = Arc::clone(source);
            self.filter = filter.to_string();
            self.order = order;
            self.shown = if filter.is_empty() && order == SortOrder::default() {
                Arc::clone(source)
            } else {
                Arc::new(arrange(source, filter, order))
            };
        }
        Arc::clone(&self.shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, artist: &str, album: &str, secs: u64) -> AgentTrack {
        AgentTrack {
            title: title.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            duration_ms: secs * 1000,
            ..Default::default()
        }
    }

    fn titles(list: &[AgentTrack]) -> Vec<&str> {
        list.iter().map(|t| t.title.as_str()).collect()
    }

    fn sample() -> Arc<Vec<AgentTrack>> {
        Arc::new(vec![
            track("Track 10", "Ado", "狂言", 200),
            track("track 2", "Kalafina", "Magia", 300),
            track("Aria", "kalafina", "狂言", 100),
        ])
    }

    fn by(key: LibrarySort, descending: bool) -> SortOrder {
        SortOrder { key, descending }
    }

    #[test]
    fn sorts_ignore_case_and_compare_numbers() {
        let src = sample();
        let mut view = LibraryView::default();
        assert_eq!(titles(&view.get(&src, "", SortOrder::default())), ["Track 10", "track 2", "Aria"]);
        assert_eq!(
            titles(&view.get(&src, "", by(LibrarySort::Title, false))),
            ["Aria", "track 2", "Track 10"]
        );
        assert_eq!(
            titles(&view.get(&src, "", by(LibrarySort::Artist, false))),
            ["Track 10", "Aria", "track 2"]
        );
        assert_eq!(
            titles(&view.get(&src, "", by(LibrarySort::Duration, true))),
            ["track 2", "Track 10", "Aria"]
        );
    }

    #[test]
    fn filter_needs_every_word_in_any_field() {
        let src = sample();
        let mut view = LibraryView::default();
        assert_eq!(titles(&view.get(&src, " KALAFINA 狂言 ", SortOrder::default())), ["Aria"]);
        assert!(view.get(&src, "ado magia", SortOrder::default()).is_empty());
        assert_eq!(view.get(&src, "", SortOrder::default()).len(), 3);
    }

    #[test]
    fn view_is_reused_until_something_changes() {
        let src = sample();
        let mut view = LibraryView::default();
        let order = by(LibrarySort::Title, false);
        let first = view.get(&src, "", order);
        assert!(Arc::ptr_eq(&first, &view.get(&src, "", order)));
        assert!(!Arc::ptr_eq(&first, &view.get(&sample(), "", order)));
    }

    #[test]
    fn choosing_the_active_key_reverses_it() {
        let a = SortOrder::default().choose(LibrarySort::Title);
        assert_eq!(a, by(LibrarySort::Title, false));
        assert_eq!(a.choose(LibrarySort::Title), by(LibrarySort::Title, true));
        assert_eq!(a.choose(LibrarySort::Title).choose(LibrarySort::Artist), by(LibrarySort::Artist, false));
    }
}
