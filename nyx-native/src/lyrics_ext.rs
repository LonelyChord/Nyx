// Multi-Source Syllable Lyrics + Traditional Chinese (zh-TW) Human Translation Engine with Local Disk Cache.
// Waterfall:
//   1. Local disk cache (%LOCALAPPDATA%\Nyx\lyrics_cache\v10_*.json) -> 0ms instant hit
//   2. Apple Music official syllable-lyrics / lyrics (with extend=ttmlLocalizations&l=zh-Hant;
//      Spotify tracks cross-match to Apple Music ID via iTunes Search)
//   3. AMLL TTML DataBase (am-lyrics/<apple_id>.ttml, spotify-lyrics/<sp_id>.ttml, ncm-lyrics/<ncm_id>.ttml)
//      -> native TTML syllables + human translations
//   4. NetEase Cloud Music (YRC millisecond syllables + tlyric human translations, alias/tns aware,
//      duration-verified <= 3.6s, plus lyrics-snippet reverse lookup type=1006)
//   5. LRCLIB fallback (if all above have no lyrics; also seeds post-LRCLIB NetEase type=1006 lookup)
//   6. Offline Simplified -> Traditional Chinese (zh-TW) conversion for human translations (zero machine translation)

use crate::am_api::{self, LyricLine, TimedWord};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LyricsSourcePref {
    Auto,
    AppleMusic,
    Amll,
    Netease,
    QqMusic,
    Lrclib,
}

impl LyricsSourcePref {
    // QQ Music legacy search endpoint is deprecated; omit dead QqMusic from dropdown
    pub const ALL: [LyricsSourcePref; 5] = [
        LyricsSourcePref::Auto,
        LyricsSourcePref::AppleMusic,
        LyricsSourcePref::Amll,
        LyricsSourcePref::Netease,
        LyricsSourcePref::Lrclib,
    ];

    pub fn cache_tag(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::AppleMusic => "apple",
            Self::Amll => "amll",
            Self::Netease => "ncm",
            Self::QqMusic => "qq",
            Self::Lrclib => "lrclib",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "自動最佳",
            Self::AppleMusic => "Apple 官方",
            Self::Amll => "AMLL 社群",
            Self::Netease => "網易雲音樂",
            Self::QqMusic => "QQ 音樂",
            Self::Lrclib => "LRCLIB",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedLyrics {
    lines: Vec<LyricLine>,
    lyrics_source: String,
    translation_source: String,
    has_syllables: bool,
    has_translations: bool,
    /// Unix seconds when cached; 0 = legacy entry without timestamp (treated as expired).
    #[serde(default)]
    saved_at_unix: u64,
    /// Track duration the lyrics were resolved for; 0 = unknown (legacy).
    #[serde(default)]
    duration_ms: u64,
    /// Low-coverage result (missing syllables/translations we wanted): short TTL so a
    /// degraded result is retried soon instead of being served forever.
    #[serde(default)]
    degraded: bool,
}

const CACHE_TTL_SECS: u64 = 30 * 24 * 3600;
const CACHE_DEGRADED_TTL_SECS: u64 = 24 * 3600;

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Fraction of lines carrying syllable timing / a translation, 0.0..=1.0.
fn syllable_coverage(lines: &[LyricLine]) -> f32 {
    if lines.is_empty() {
        return 0.0;
    }
    let cnt = lines
        .iter()
        .filter(|l| l.words.as_ref().is_some_and(|w| w.len() >= 2))
        .count();
    cnt as f32 / lines.len() as f32
}

fn translation_coverage(lines: &[LyricLine]) -> f32 {
    if lines.is_empty() {
        return 0.0;
    }
    let cnt = lines
        .iter()
        .filter(|l| !l.translation.trim().is_empty())
        .count();
    cnt as f32 / lines.len() as f32
}

/// Sanity check before a third-party result replaces existing (official) lyrics:
/// timestamps must fit the track duration and the line count must not collapse,
/// which would indicate a different version/edit of the song.
fn replacement_aligned(candidate: &[LyricLine], existing: &[LyricLine], duration_ms: u64) -> bool {
    if candidate.is_empty() {
        return false;
    }
    if duration_ms > 0 {
        let max_start = candidate.iter().filter_map(|l| l.start).max().unwrap_or(0);
        if max_start > duration_ms as i64 + 10_000 {
            return false;
        }
    }
    if existing.len() > 10 && candidate.len() * 5 < existing.len() * 2 {
        return false;
    }
    true
}

#[derive(Clone, Debug)]
pub struct LyricsResult {
    pub lines: Vec<LyricLine>,
    pub lyrics_source: String,
    pub translation_source: String,
}

fn cache_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Nyx").join("lyrics_cache");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn sanitize_cache_key(
    catalog_id: &str,
    title: &str,
    artist: &str,
    duration_ms: u64,
    want_third_party: bool,
    pref: LyricsSourcePref,
    want_translation: bool,
) -> String {
    let ltag = pref.cache_tag();
    let ttag = if want_translation { "tr" } else { "notr" };
    let tp = if want_third_party { "tp" } else { "no" };
    // Duration (whole seconds) distinguishes same-title different versions/edits.
    let dur_s = duration_ms / 1000;
    let cid = catalog_id.trim();
    if !cid.is_empty() && cid.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_') {
        return format!("v10_{ltag}_{ttag}_{tp}_{cid}_d{dur_s}");
    }
    // Length-prefixed fields so ("a|b", "c") and ("a", "b|c") cannot collide.
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |bytes: &[u8]| {
        for b in (bytes.len() as u64).to_le_bytes().iter().chain(bytes.iter()) {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    mix(title.as_bytes());
    mix(artist.as_bytes());
    mix(&dur_s.to_le_bytes());
    format!("v10_{ltag}_{ttag}_{tp}_h{h:016x}_d{dur_s}")
}

/// 0.01ms 100% offline Simplified Chinese -> Traditional Chinese conversion via Windows LCMapStringEx.
/// Eliminates HTTP rate-limits on human translations from NetEase / AMLL / QQ Music!
pub fn to_traditional_chinese_offline(input: &str) -> String {
    use windows::core::w;
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::Globalization::{LCMapStringEx, LCMAP_TRADITIONAL_CHINESE};

    if input.is_empty() {
        return String::new();
    }
    let src: Vec<u16> = input.encode_utf16().collect();
    if src.is_empty() {
        return String::new();
    }
    unsafe {
        let needed = LCMapStringEx(
            w!("zh-TW"),
            LCMAP_TRADITIONAL_CHINESE,
            &src,
            None,
            None,
            None,
            LPARAM(0),
        );
        if needed <= 0 {
            return input.to_string();
        }
        let mut dst = vec![0u16; needed as usize];
        let written = LCMapStringEx(
            w!("zh-TW"),
            LCMAP_TRADITIONAL_CHINESE,
            &src,
            Some(&mut dst),
            None,
            None,
            LPARAM(0),
        );
        if written <= 0 {
            return input.to_string();
        }
        dst.truncate(written as usize);
        String::from_utf16_lossy(&dst)
    }
}

fn first_lyric_query(lines: &[LyricLine]) -> Option<String> {
    for l in lines.iter().take(12) {
        let t = l.text.trim();
        if t.chars().count() >= 6
            && !is_credit_line(t)
            && t.chars().any(|c| c.is_alphabetic())
        {
            return Some(t.chars().take(28).collect());
        }
    }
    None
}

fn is_live_or_remix_name(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.contains("live")
        || low.contains("concert")
        || low.contains("piano solo")
        || low.contains("karaoke")
        || low.contains("off vocal")
        || low.contains("instrumental")
        || low.contains("instruental")
        || low.contains("inst.")
        || low.contains("(inst")
        || low.contains("[inst")
        || low.contains("tv size")
        || low.contains("伴奏")
        || low.contains("カラオケ")
        || low.contains("純音樂")
        || low.contains("纯音乐")
        || low.contains("remix")
        || low.contains("cover")
}

fn load_cache(key: &str) -> Option<CachedLyrics> {
    let p = cache_dir().join(format!("{key}.json"));
    let raw = fs::read_to_string(&p).ok()?;
    let cached: CachedLyrics = serde_json::from_str(&raw).ok()?;
    // Legacy entries (no timestamp) and expired entries are ignored and removed;
    // degraded results expire after a day so they get retried.
    let ttl = if cached.degraded {
        CACHE_DEGRADED_TTL_SECS
    } else {
        CACHE_TTL_SECS
    };
    if cached.saved_at_unix == 0 || now_unix().saturating_sub(cached.saved_at_unix) > ttl {
        let _ = fs::remove_file(&p);
        return None;
    }
    Some(cached)
}

static CACHE_PRUNE_ONCE: std::sync::Once = std::sync::Once::new();

fn prune_lyrics_cache_once() {
    CACHE_PRUNE_ONCE.call_once(|| {
        let dir = cache_dir();
        let Ok(entries) = fs::read_dir(&dir) else {
            return;
        };
        let mut current_files: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
        for ent in entries.flatten() {
            let p = ent.path();
            if !p.is_file() {
                continue;
            }
            let name = ent.file_name();
            let s = name.to_string_lossy();
            // Remove older cache files (v10 gives every lyric line its own part of a translation)
            if s.ends_with(".json") && !s.starts_with("v10_") {
                let _ = fs::remove_file(&p);
                continue;
            }
            let mtime = ent
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            current_files.push((mtime, p));
        }
        // Cap the cache at 600 files (evict oldest 20%)
        if current_files.len() > 600 {
            current_files.sort_by_key(|(t, _)| *t);
            let remove_n = current_files.len() - 480;
            for (_, p) in current_files.into_iter().take(remove_n) {
                let _ = fs::remove_file(p);
            }
        }
    });
}

fn save_cache(key: &str, data: &CachedLyrics) {
    if data.lines.is_empty() {
        return;
    }
    prune_lyrics_cache_once();
    let p = cache_dir().join(format!("{key}.json"));
    if let Ok(s) = serde_json::to_string(data) {
        let _ = fs::write(p, s);
    }
}

pub fn has_syllables(lines: &[LyricLine]) -> bool {
    if lines.is_empty() {
        return false;
    }
    let cnt = lines
        .iter()
        .filter(|l| l.words.as_ref().is_some_and(|w| w.len() >= 2))
        .count();
    cnt * 4 >= lines.len()
}

pub fn has_translations(lines: &[LyricLine]) -> bool {
    if lines.is_empty() {
        return false;
    }
    let cnt = lines
        .iter()
        .filter(|l| !l.translation.trim().is_empty())
        .count();
    cnt * 4 >= lines.len()
}

/// Returns `true` when the lyrics are primarily foreign (Japanese, Korean, English, etc.)
/// and should receive Traditional Chinese translations; returns `false` for pure Chinese songs.
pub fn needs_chinese_translation(lines: &[LyricLine]) -> bool {
    let mut hanzi = 0usize;
    let mut kana = 0usize;
    let mut hangul = 0usize;
    let mut latin = 0usize;
    for l in lines {
        for ch in l.text.chars() {
            let u = ch as u32;
            if (0x3040..=0x309F).contains(&u) || (0x30A0..=0x30FF).contains(&u) {
                kana += 1;
            } else if (0xAC00..=0xD7AF).contains(&u) || (0x1100..=0x11FF).contains(&u) {
                hangul += 1;
            } else if (0x4E00..=0x9FFF).contains(&u) || (0x3400..=0x4DBF).contains(&u) {
                hanzi += 1;
            } else if ch.is_ascii_alphabetic() {
                latin += 1;
            }
        }
    }
    if kana >= 4 || hangul >= 4 {
        return true;
    }
    let total = hanzi + latin;
    if total == 0 {
        return false;
    }
    // Pure Chinese lyrics (>= 60% Hanzi, no Kana/Hangul) do not need Chinese translation
    (hanzi * 100) / total < 60
}

fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build()
        .unwrap_or_default()
}

#[derive(Clone, Debug)]
struct TransEntry {
    ms: i64,
    orig: String,
    tr: String,
}

/// Checks whether a third-party source's original lyric line matches the target Apple Music line.
/// Prevents bogus cross-line translation bindings (e.g. NetEase "What if I" -> Apple "Bury me, bury me").
fn orig_text_compatible(target_orig: &str, src_orig: &str) -> bool {
    let sn = norm_match_str(src_orig);
    if sn.is_empty() {
        // No original line to verify against: an empty original must not bypass
        // verification (it would match every target line by timestamp alone).
        return false;
    }
    let tn = norm_match_str(target_orig);
    if tn.is_empty() {
        return false;
    }
    if tn == sn || tn.contains(&sn) || sn.contains(&tn) {
        return true;
    }
    // Character bigram Dice similarity (works cleanly across English, Japanese, Korean, Chinese!)
    let tc: Vec<char> = tn.chars().collect();
    let sc: Vec<char> = sn.chars().collect();
    if tc.len() < 2 || sc.len() < 2 {
        return tc.iter().any(|c| sc.contains(c));
    }
    let t_bi: std::collections::HashSet<(char, char)> =
        tc.windows(2).map(|w| (w[0], w[1])).collect();
    let s_bi: std::collections::HashSet<(char, char)> =
        sc.windows(2).map(|w| (w[0], w[1])).collect();
    let inter = t_bi.intersection(&s_bi).count();
    let denom = t_bi.len() + s_bi.len();
    denom > 0 && (inter * 2 * 100) / denom >= 28
}

/// Pairs timestamped translation lines (`tlyric` / `qq.trans`) with their same-source original lines (`lrc` / `yrc`)
/// so every translation carries its own original lyric text for cross-source verification.
fn pair_orig_and_tr(orig_lines: &[LyricLine], tr_pairs: &[(i64, String)]) -> Vec<TransEntry> {
    let mut out = Vec::with_capacity(tr_pairs.len());
    for (tr_ms, tr_txt) in tr_pairs {
        let t = tr_txt.trim();
        if t.is_empty() || is_credit_line(t) {
            continue;
        }
        let mut best_orig: Option<(i64, &str)> = None;
        for ol in orig_lines {
            let Some(oms) = ol.start else { continue };
            let ot = ol.text.trim();
            if ot.is_empty() {
                continue;
            }
            let d = (oms - *tr_ms).abs();
            if d <= 550 && best_orig.is_none_or(|(bd, _)| d < bd) {
                best_orig = Some((d, ot));
            }
        }
        out.push(TransEntry {
            ms: *tr_ms,
            orig: best_orig.map(|(_, s)| s.to_string()).unwrap_or_default(),
            tr: t.to_string(),
        });
    }
    out
}

/// Where `line` sits in `src` (both normalised) at or after `from`, tolerating small spelling
/// differences between lyric sources such as kanji against kana.
fn find_span(src: &[char], line: &[char], from: usize) -> Option<(usize, usize)> {
    let n = line.len();
    let rest = src.get(from..)?;
    if n == 0 || rest.is_empty() {
        return None;
    }
    if let Some(p) = rest.windows(n).position(|w| w == line) {
        return Some((from + p, from + p + n));
    }
    if n < 4 || rest.len() * 10 < n * 7 {
        return None;
    }
    let len = n.min(rest.len());
    let mut best = (0usize, 0usize);
    for p in 0..=rest.len() - len {
        let mut row = vec![0usize; n + 1];
        for &c in &rest[p..p + len] {
            let mut diag = 0;
            for (j, &lc) in line.iter().enumerate() {
                let up = row[j + 1];
                row[j + 1] = if c == lc { diag + 1 } else { up.max(row[j]) };
                diag = up;
            }
        }
        if row[n] > best.0 {
            best = (row[n], p);
        }
    }
    (best.0 * 100 >= n * 65).then_some((from + best.1, from + best.1 + len))
}

/// Lyric lines that one source line spans, with the place of each in the source text. Some
/// sources write as one line what Apple splits into two or three.
fn lines_within_entry(
    target: &[LyricLine],
    taken: &[bool],
    first: usize,
    entry: &TransEntry,
    from_ms: i64,
    until_ms: i64,
) -> Vec<(usize, usize)> {
    let src: Vec<char> = norm_match_str(&entry.orig).chars().collect();
    let chars = |i: usize| norm_match_str(&target[i].text).chars().collect::<Vec<char>>();
    let free = |i: usize| {
        !taken[i]
            && target[i].translation.is_empty()
            && target[i].start.is_some_and(|s| s >= from_ms && s < until_ms)
    };
    let Some((mut start, mut end)) = find_span(&src, &chars(first), 0) else {
        return Vec::new();
    };
    let mut lines = vec![(first, start)];
    let mut i = first;
    while i > 0 && free(i - 1) {
        let Some(span) = find_span(&src[..start], &chars(i - 1), 0) else { break };
        i -= 1;
        start = span.0;
        lines.insert(0, (i, start));
    }
    let mut i = first + 1;
    while i < target.len() && free(i) {
        let Some(span) = find_span(&src, &chars(i), end) else { break };
        lines.push((i, span.0));
        end = span.1;
        i += 1;
    }
    lines
}

fn is_phrase_break(c: char) -> bool {
    c.is_whitespace() || "，、。！？；,;!?／/…".contains(c)
}

/// Cuts a translation at its own phrase breaks so that each part belongs to one of the lyric
/// lines starting at `starts` (positions in the normalised original). Returns `None` when no
/// break is near enough to the place where the original is split.
fn split_translation(orig: &str, tr: &str, starts: &[usize]) -> Option<Vec<String>> {
    let count = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).count();
    let mut orig_breaks = Vec::new();
    let mut at = 0usize;
    for part in orig.split(is_phrase_break) {
        let n = norm_match_str(part).chars().count();
        if n > 0 {
            at += n;
            orig_breaks.push(at);
        }
    }
    let orig_total = at;
    // Byte offset and share of the text before every break of the translation.
    let total = count(tr);
    let mut cuts: Vec<(usize, f32)> = Vec::new();
    let mut prev: Option<char> = None;
    let mut before_break: Option<char> = None;
    for (i, c) in tr.char_indices() {
        if !is_phrase_break(c) {
            if let Some(left) = before_break.take() {
                let within_latin = left.is_ascii_alphanumeric()
                    && c.is_ascii_alphanumeric()
                    && prev.is_some_and(char::is_whitespace);
                let done = count(&tr[..i]);
                if !within_latin && done > 0 && done < total && c.is_alphanumeric() | "「『“‘(（《".contains(c) {
                    cuts.push((i, done as f32 / total as f32));
                }
            }
        } else if let Some(p) = prev.filter(|p| !is_phrase_break(*p)) {
            before_break = Some(p);
        }
        prev = Some(c);
    }
    if orig_total == 0 || starts.len() < 2 || cuts.len() + 1 < starts.len() {
        return None;
    }

    let mut parts = Vec::with_capacity(starts.len());
    let (mut next_cut, mut from) = (0usize, 0usize);
    for (k, &start) in starts.iter().enumerate().skip(1) {
        let share = start as f32 / orig_total as f32;
        let phrase = orig_breaks.iter().position(|&b| b == start).map(|i| i + 1);
        let still_needed = starts.len() - 1 - k;
        let (best, cost) = (next_cut..cuts.len() - still_needed)
            .map(|c| {
                // The same number of phrases before or after the cut is a strong hint.
                let hint = match phrase {
                    Some(p) if p == c + 1 => 0.12,
                    Some(p) if orig_breaks.len() - p == cuts.len() - c => 0.06,
                    _ => 0.0,
                };
                (c, (cuts[c].1 - share).abs() - hint)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        if cost > 0.2 {
            return None;
        }
        parts.push(&tr[from..cuts[best].0]);
        from = cuts[best].0;
        next_cut = best + 1;
    }
    parts.push(&tr[from..]);
    Some(parts.into_iter().map(|p| trim_joints(p).to_string()).collect())
}

/// Drops the separators left at the ends of a piece of a translation.
fn trim_joints(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || "，、,/／".contains(c))
}

/// Chinese often turns the order of two Japanese phrases around. The characters both languages
/// share show it: neither part has any in common with its own line, but does with the other.
fn parts_are_swapped(lines: [&str; 2], parts: &[String]) -> bool {
    let kanji = |s: &str| -> std::collections::HashSet<char> {
        to_traditional_chinese_offline(s)
            .chars()
            .filter(|c| ('\u{4E00}'..='\u{9FFF}').contains(c))
            .collect()
    };
    let [a, b] = lines.map(kanji);
    let (x, y) = (kanji(&parts[0]), kanji(&parts[1]));
    let shared = |l: &std::collections::HashSet<char>, r: &std::collections::HashSet<char>| {
        l.intersection(r).count()
    };
    shared(&a, &x) + shared(&b, &y) == 0 && shared(&a, &y) + shared(&b, &x) > 0
}

/// Order-preserving, strict 1-to-1, original-text-verified timestamp alignment with global median
/// offset compensation. Lines that one side splits and the other combines are joined or cut to fit.
fn merge_translations_verified(target: &mut [LyricLine], entries: &[TransEntry]) {
    if target.is_empty() || entries.is_empty() {
        return;
    }
    let mut clean: Vec<&TransEntry> = entries
        .iter()
        .filter(|e| {
            let t = e.tr.trim();
            !t.is_empty() && !is_credit_line(t)
        })
        .collect();
    if clean.is_empty() {
        return;
    }
    clean.sort_by_key(|e| e.ms);

    // 1. Estimate global median timestamp offset using ONLY text-compatible candidate pairs <= 2500ms
    let mut deltas: Vec<i64> = Vec::new();
    for line in target.iter() {
        if !line.translation.is_empty() {
            continue;
        }
        let Some(t_ms) = line.start else { continue };
        let mut best_d: Option<i64> = None;
        for e in &clean {
            if !orig_text_compatible(&line.text, &e.orig) {
                continue;
            }
            let d = e.ms - t_ms;
            if d.abs() <= 2500 && best_d.is_none_or(|bd| d.abs() < bd.abs()) {
                best_d = Some(d);
            }
        }
        if let Some(d) = best_d {
            deltas.push(d);
        }
    }
    let median_offset = if deltas.len() >= 3 {
        deltas.sort_unstable();
        deltas[deltas.len() / 2].clamp(-2000, 2000)
    } else {
        0
    };

    // 2. Collect text-compatible candidate (diff, line_idx, tr_idx) pairs within 1400ms
    let mut cands: Vec<(i64, usize, usize)> = Vec::new();
    for (li, line) in target.iter().enumerate() {
        if !line.translation.is_empty() {
            continue;
        }
        let Some(t_ms) = line.start else { continue };
        let orig = line.text.trim();
        for (ti, e) in clean.iter().enumerate() {
            if e.tr.trim() == orig {
                continue;
            }
            if !orig_text_compatible(orig, &e.orig) {
                continue;
            }
            let diff = ((e.ms - median_offset) - t_ms).abs();
            if diff <= 1400 {
                cands.push((diff, li, ti));
            }
        }
    }
    cands.sort_by_key(|&(diff, li, ti)| (diff, li, ti));
    // Sources can disagree on when a line starts by a few seconds. Accept that only for the
    // very same text, and only after the closer pairs are settled.
    let mut far: Vec<(i64, usize, usize)> = Vec::new();
    for (li, line) in target.iter().enumerate() {
        let Some(t_ms) = line.start.filter(|_| line.translation.is_empty()) else { continue };
        let t_norm = norm_match_str(&line.text);
        for (ti, e) in clean.iter().enumerate() {
            let diff = ((e.ms - median_offset) - t_ms).abs();
            if (1401..=4000).contains(&diff)
                && !t_norm.is_empty()
                && e.tr.trim() != line.text.trim()
                && norm_match_str(&e.orig) == t_norm
            {
                far.push((diff, li, ti));
            }
        }
    }
    far.sort_unstable();
    cands.extend(far);

    // 3. Strict 1-to-1 + monotonic primary assignment
    let mut used_line = vec![false; target.len()];
    let mut used_tr = vec![false; clean.len()];
    let mut assigned: Vec<(usize, usize)> = Vec::new();
    let mut line_to_trs: Vec<Vec<usize>> = vec![Vec::new(); target.len()];

    for &(_diff, li, ti) in &cands {
        if used_line[li] || used_tr[ti] {
            continue;
        }
        let monotonic_ok = assigned
            .iter()
            .all(|&(oli, oti)| (oli < li && oti < ti) || (oli > li && oti > ti));
        if !monotonic_ok {
            continue;
        }
        used_line[li] = true;
        used_tr[ti] = true;
        assigned.push((li, ti));
        line_to_trs[li].push(ti);
    }

    // 4. Split-line auto-join: if a matched target line combines multiple short source lines
    //    (e.g. Apple "What if I, what if I, what if I, what if I" vs 4 NetEase "What if I" lines),
    //    join the unclaimed matching sub-lines that fall strictly inside this line's time span!
    for li in 0..target.len() {
        if line_to_trs[li].is_empty() {
            continue;
        }
        let Some(t_start) = target[li].start else { continue };
        let next_start = target
            .get(li + 1)
            .and_then(|n| n.start)
            .or(target[li].end)
            .unwrap_or(t_start + 5000);
        let t_norm = norm_match_str(&target[li].text);
        if t_norm.len() < 8 {
            continue;
        }
        let primary_ti = line_to_trs[li][0];
        let next_claimed_ti = assigned
            .iter()
            .filter(|&&(oli, _)| oli > li)
            .map(|&(_, oti)| oti)
            .min()
            .unwrap_or(clean.len());

        let t_chars: Vec<char> = t_norm.chars().collect();
        let first_len = norm_match_str(&clean[primary_ti].orig).chars().count();
        let mut covered = first_len;

        for ti in (primary_ti + 1)..next_claimed_ti {
            if used_tr[ti] {
                continue;
            }
            let e = clean[ti];
            let adj_ms = e.ms - median_offset;
            if adj_ms < t_start - 200 || adj_ms >= next_start - 150 {
                continue;
            }
            let s_chars: Vec<char> = norm_match_str(&e.orig).chars().collect();
            if let Some((_, end)) = find_span(&t_chars, &s_chars, covered) {
                covered = end;
                used_tr[ti] = true;
                line_to_trs[li].push(ti);
            }
        }
    }

    // 5. The reverse: one source line covers several of ours, which would leave the later ones
    //    without a translation. Give every line its own part.
    assigned.sort_unstable();
    for &(li, ti) in &assigned {
        if line_to_trs[li].len() != 1 {
            continue;
        }
        let e = clean[ti];
        let from_ms = e.ms - median_offset - 1400;
        let until_ms = clean
            .get(ti + 1)
            .map_or(i64::MAX, |n| n.ms - median_offset + 1400)
            .min(e.ms - median_offset + 20_000);
        let covered = lines_within_entry(target, &used_line, li, e, from_ms, until_ms);
        if covered.len() < 2 {
            continue;
        }
        let starts: Vec<usize> = covered.iter().map(|c| c.1).collect();
        line_to_trs[li].clear();
        for &(line, _) in &covered {
            used_line[line] = true;
        }
        match split_translation(&e.orig, &e.tr, &starts) {
            Some(mut parts) => {
                if let [(a, _), (b, _)] = covered[..] {
                    if parts_are_swapped([&target[a].text, &target[b].text], &parts) {
                        parts.swap(0, 1);
                    }
                }
                for (&(line, _), part) in covered.iter().zip(parts) {
                    target[line].translation = part;
                }
            }
            // It cannot be cut cleanly: show it whole from the first line on.
            None => target[covered[0].0].translation = e.tr.trim().to_string(),
        }
    }

    for (li, tr_idxs) in line_to_trs.into_iter().enumerate() {
        if tr_idxs.is_empty() {
            continue;
        }
        let joined: Vec<&str> = tr_idxs.into_iter().map(|ti| clean[ti].tr.trim()).collect();
        target[li].translation = if let [only] = joined[..] {
            only.to_string()
        } else {
            let parts: Vec<&str> =
                joined.into_iter().map(trim_joints).filter(|s| !s.is_empty()).collect();
            parts.join("，")
        };
    }
}

fn extract_translation_entries(lines: &[LyricLine]) -> Vec<TransEntry> {
    lines
        .iter()
        .filter_map(|l| {
            let t = l.translation.trim();
            if t.is_empty() {
                None
            } else {
                Some(TransEntry {
                    ms: l.start?,
                    orig: l.text.trim().to_string(),
                    tr: t.to_string(),
                })
            }
        })
        .collect()
}

// ---- Cross-Platform Apple Music ID Resolution via iTunes Search ----

fn pick_best_itunes_catalog_ids(
    results: &[Value],
    title: &str,
    artist: &str,
    duration_ms: u64,
) -> Vec<String> {
    let want_t = norm_match_str(title);
    let want_a = norm_match_str(artist);
    let want_live = is_live_or_remix_name(title);

    let mut ranked: Vec<(i32, String)> = Vec::new();
    for (rank, r) in results.iter().enumerate() {
        let Some(track_id) = r.get("trackId").and_then(Value::as_u64) else {
            continue;
        };
        let track_name = r.get("trackName").and_then(Value::as_str).unwrap_or("");
        let artist_name = r.get("artistName").and_then(Value::as_str).unwrap_or("");
        let dur = r
            .get("trackTimeMillis")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if duration_ms > 0 && dur > 0 && duration_ms.abs_diff(dur) > 3600 {
            continue;
        }
        if !want_live && is_live_or_remix_name(track_name) {
            continue;
        }
        let cand_t = norm_match_str(track_name);
        let cand_a = norm_match_str(artist_name);

        let mut score = 0i32;
        if !want_t.is_empty() && !cand_t.is_empty() {
            if cand_t == want_t {
                score += 65;
            } else if contains_nonempty(&cand_t, &want_t)
                || contains_nonempty(&want_t, &cand_t)
            {
                score += 42;
            }
        }
        let artist_ok = artist_matches(&cand_a, &want_a);
        if artist_ok {
            score += 35;
        }
        if duration_ms > 0 && dur > 0 {
            let diff = duration_ms.abs_diff(dur);
            if diff <= 600 {
                score += 30;
            } else if diff <= 1500 {
                score += 20;
            } else if diff <= 2500 {
                score += 10;
            }
        }
        if rank == 0 {
            score += 10;
        } else if rank == 1 {
            score += 5;
        }
        let tight_dur = duration_ms > 0 && dur > 0 && duration_ms.abs_diff(dur) <= 1500;
        if score >= 65 && (artist_ok || want_a.is_empty() || tight_dur) {
            ranked.push((score, track_id.to_string()));
        }
    }
    ranked.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out: Vec<String> = Vec::new();
    for (_, id) in ranked {
        if !out.contains(&id) {
            out.push(id);
            if out.len() >= 3 {
                break;
            }
        }
    }
    out
}

async fn resolve_itunes_catalog_ids(
    client: &reqwest::Client,
    title: &str,
    artist: &str,
    duration_ms: u64,
) -> Vec<String> {
    let term = format!("{} {}", title.trim(), artist.trim()).trim().to_string();
    if term.is_empty() {
        return Vec::new();
    }
    let sf = am_api::get_auth_snapshot().storefront;
    let sf_lower = sf.trim().to_ascii_lowercase();
    let mut countries: Vec<String> = Vec::new();
    if title.is_ascii() {
        countries.push("us".to_string());
        if !sf_lower.is_empty() && sf_lower != "us" {
            countries.push(sf_lower);
        }
    } else {
        if !sf_lower.is_empty() && sf_lower != "us" {
            countries.push(sf_lower);
        }
        countries.push("us".to_string());
    }

    for country in countries {
        let Ok(resp) = client
            .get("https://itunes.apple.com/search")
            .query(&[
                ("term", term.as_str()),
                ("entity", "song"),
                ("limit", "8"),
                ("country", country.as_str()),
            ])
            .timeout(Duration::from_secs(4))
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(v) = resp.json::<Value>().await else {
            continue;
        };
        if let Some(results) = v.get("results").and_then(Value::as_array) {
            let ids = pick_best_itunes_catalog_ids(results, title, artist, duration_ms);
            if !ids.is_empty() {
                return ids;
            }
        }
    }
    Vec::new()
}

// ---- Source 2: AMLL TTML DataBase (GitHub raw) ----

async fn fetch_amll_ttml(client: &reqwest::Client, folder: &str, id: &str) -> Option<Vec<LyricLine>> {
    if id.trim().is_empty() {
        return None;
    }
    let url = format!(
        "https://raw.githubusercontent.com/amll-dev/amll-ttml-db/main/{folder}/{id}.ttml"
    );
    let resp = client.get(&url).timeout(Duration::from_secs(4)).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.text().await.ok()?;
    if body.len() < 40 || !body.contains("<p") {
        return None;
    }
    let lines = am_api::parse_ttml_lyrics(&body);
    if lines.is_empty() {
        None
    } else {
        Some(lines)
    }
}

// ---- Source 3: NetEase Cloud Music (YRC Syllable + TLyric Human Translation) ----

fn norm_match_str(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// `contains` where an empty needle/haystack never counts as a match
/// (`"".contains("")` and `x.contains("")` are both true in Rust).
fn contains_nonempty(haystack: &str, needle: &str) -> bool {
    !haystack.is_empty() && !needle.is_empty() && haystack.contains(needle)
}

/// Artist match requiring both sides non-empty, so a same-title cover by a
/// different (or unknown) artist is not accepted on title alone.
fn artist_matches(cand_a: &str, want_a: &str) -> bool {
    !cand_a.is_empty()
        && !want_a.is_empty()
        && (cand_a == want_a || contains_nonempty(cand_a, want_a) || contains_nonempty(want_a, cand_a))
}

fn is_credit_line(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return true;
    }
    let prefixes = [
        "作词", "作詞", "作曲", "编曲", "編曲", "制作人", "製作人", "混音", "母带", "母帶",
        "录音", "錄音", "和声", "和聲", "吉他", "贝斯", "貝斯", "鼓", "发行", "發行", "出品",
        "词：", "詞：", "曲：", "词:", "詞:", "曲:",
    ];
    prefixes.iter().any(|p| t.starts_with(p))
}

fn score_netease_pass1_candidate(
    s: &Value,
    want_t: &str,
    want_a: &str,
    duration_ms: u64,
    want_live: bool,
) -> Option<(i32, u64)> {
    let id = s.get("id").and_then(Value::as_u64)?;
    let name = s.get("name").and_then(Value::as_str).unwrap_or("");
    let dur = s
        .get("dt")
        .or_else(|| s.get("duration"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if duration_ms > 0 && dur > 0 && duration_ms.abs_diff(dur) > 3600 {
        return None;
    }
    if !want_live && is_live_or_remix_name(name) {
        return None;
    }

    let mut title_score = 0i32;
    if !want_t.is_empty() {
        let mut cand_titles: Vec<&str> = Vec::new();
        if !name.is_empty() {
            cand_titles.push(name);
        }
        for key in ["alia", "alias", "tns"] {
            if let Some(arr) = s.get(key).and_then(Value::as_array) {
                for v in arr {
                    if let Some(st) = v.as_str() {
                        if !st.is_empty() {
                            cand_titles.push(st);
                        }
                    }
                }
            }
        }
        for ct in cand_titles {
            let cand_t = norm_match_str(ct);
            if cand_t.is_empty() {
                continue;
            }
            if cand_t == want_t {
                title_score = title_score.max(65);
            } else if contains_nonempty(&cand_t, want_t) || contains_nonempty(want_t, &cand_t) {
                title_score = title_score.max(42);
            }
        }
    }

    let mut artist_ok = false;
    if !want_a.is_empty() {
        if let Some(arr) = s.get("ar").or_else(|| s.get("artists")).and_then(Value::as_array) {
            let joined = arr
                .iter()
                .filter_map(|a| a.get("name").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join(" ");
            if artist_matches(&norm_match_str(&joined), want_a) {
                artist_ok = true;
            }
            if !artist_ok {
                'outer: for a in arr {
                    if let Some(n) = a.get("name").and_then(Value::as_str) {
                        if artist_matches(&norm_match_str(n), want_a) {
                            artist_ok = true;
                            break 'outer;
                        }
                    }
                    for key in ["alias", "tns"] {
                        if let Some(aliases) = a.get(key).and_then(Value::as_array) {
                            for av in aliases {
                                if let Some(al) = av.as_str() {
                                    if artist_matches(&norm_match_str(al), want_a) {
                                        artist_ok = true;
                                        break 'outer;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut score = title_score;
    if artist_ok {
        score += 35;
    }
    if duration_ms > 0 && dur > 0 {
        let diff = duration_ms.abs_diff(dur);
        if diff <= 1200 {
            score += 20;
        } else if diff <= 2500 {
            score += 10;
        }
    }
    // Title alone (>=65) must not accept a same-title cover:
    // require an artist match, an unknown wanted artist, or a
    // tight duration match.
    let tight_dur = duration_ms > 0 && dur > 0 && duration_ms.abs_diff(dur) <= 1500;
    if score >= 65 && (artist_ok || want_a.is_empty() || tight_dur) {
        Some((score, id))
    } else {
        None
    }
}

async fn search_netease_by_lyric_hint(
    client: &reqwest::Client,
    artist: &str,
    duration_ms: u64,
    want_live: bool,
    hint: &str,
) -> Option<u64> {
    let want_a = norm_match_str(artist);
    let h_trim = hint.trim();
    if h_trim.is_empty() {
        return None;
    }
    let mut lyric_queries: Vec<String> = Vec::new();
    if !artist.trim().is_empty() {
        lyric_queries.push(format!("{h_trim} {}", artist.trim()));
    }
    if h_trim.chars().count() >= 6 {
        lyric_queries.push(h_trim.to_string());
    }
    for q_lyr in lyric_queries {
        if let Ok(resp) = client
            .post("https://music.163.com/api/cloudsearch/pc")
            .header("Referer", "https://music.163.com/")
            .form(&[("s", q_lyr.as_str()), ("type", "1006"), ("limit", "8"), ("offset", "0")])
            .timeout(Duration::from_secs(4))
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(v) = resp.json::<Value>().await {
                    if let Some(songs) = v.pointer("/result/songs").and_then(Value::as_array) {
                        let mut best: Option<(i32, u64)> = None;
                        for (rank, s) in songs.iter().enumerate() {
                            let Some(id) = s.get("id").and_then(Value::as_u64) else { continue };
                            let name = s.get("name").and_then(Value::as_str).unwrap_or("");
                            let dur = s
                                .get("dt")
                                .or_else(|| s.get("duration"))
                                .and_then(Value::as_u64)
                                .unwrap_or(0);
                            if duration_ms > 0 && dur > 0 && duration_ms.abs_diff(dur) > 3600 {
                                continue;
                            }
                            if !want_live && is_live_or_remix_name(name) {
                                continue;
                            }
                            let cand_artists: String = s
                                .get("ar")
                                .or_else(|| s.get("artists"))
                                .and_then(Value::as_array)
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|a| a.get("name").and_then(Value::as_str))
                                        .collect::<Vec<_>>()
                                        .join(" ")
                                })
                                .unwrap_or_default();
                            let cand_a = norm_match_str(&cand_artists);
                            let artist_ok = artist_matches(&cand_a, &want_a);
                            let tight_dur = duration_ms > 0 && dur > 0 && duration_ms.abs_diff(dur) <= 2500;
                            if !artist_ok && !tight_dur {
                                continue;
                            }
                            let mut score = 60 - (rank as i32 * 4);
                            if artist_ok {
                                score += 35;
                            }
                            if duration_ms > 0 && dur > 0 {
                                let diff = duration_ms.abs_diff(dur);
                                if diff <= 1200 {
                                    score += 30;
                                } else if diff <= 2500 {
                                    score += 15;
                                }
                            }
                            if best.is_none_or(|(bs, _)| score > bs) {
                                best = Some((score, id));
                            }
                        }
                        if let Some((_, id)) = best {
                            return Some(id);
                        }
                    }
                }
            }
        }
    }
    None
}

async fn search_netease_song_id(
    client: &reqwest::Client,
    title: &str,
    artist: &str,
    duration_ms: u64,
    lyric_hint: Option<&str>,
) -> Option<u64> {
    let want_t = norm_match_str(title);
    let want_a = norm_match_str(artist);
    let want_live = is_live_or_remix_name(title);

    // Pass 1: Standard song title + artist search (type=1) with alias/tns matching
    let q = format!("{} {}", title.trim(), artist.trim()).trim().to_string();
    if !q.is_empty() {
        if let Ok(resp) = client
            .post("https://music.163.com/api/cloudsearch/pc")
            .header("Referer", "https://music.163.com/")
            .form(&[("s", q.as_str()), ("type", "1"), ("limit", "8"), ("offset", "0")])
            .timeout(Duration::from_secs(4))
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(v) = resp.json::<Value>().await {
                    if let Some(songs) = v.pointer("/result/songs").and_then(Value::as_array) {
                        let mut best: Option<(i32, u64)> = None;
                        for s in songs {
                            if let Some(cand) = score_netease_pass1_candidate(
                                s,
                                &want_t,
                                &want_a,
                                duration_ms,
                                want_live,
                            ) {
                                if best.is_none_or(|(bs, _)| cand.0 > bs) {
                                    best = Some(cand);
                                }
                            }
                        }
                        if let Some((_, id)) = best {
                            return Some(id);
                        }
                    }
                }
            }
        }
    }

    // Pass 2: Lyrics-snippet reverse lookup (type=1006) — solves Romaji/English localized titles
    // (e.g. Apple Music "Gira Gira" -> NetEase "ギラギラ" via first Japanese lyric line + artist!)
    if let Some(hint) = lyric_hint {
        return search_netease_by_lyric_hint(client, artist, duration_ms, want_live, hint).await;
    }

    None
}

fn parse_netease_yrc(raw: &str) -> Vec<LyricLine> {
    static LINE_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"^\[(\d+),(\d+)\](.+)$").unwrap());
    static WORD_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"\((\d+),(\d+),\d+\)([^(\r\n]*)").unwrap());

    let mut out = Vec::new();
    for line in raw.lines() {
        let trim = line.trim();
        if trim.is_empty() || trim.starts_with('{') {
            continue;
        }
        let Some(cap) = LINE_RE.captures(trim) else {
            continue;
        };
        let l_start: i64 = cap[1].parse().unwrap_or(0);
        let l_dur: i64 = cap[2].parse().unwrap_or(0);
        let body = &cap[3];

        let mut words = Vec::new();
        let mut full_text = String::new();
        for wc in WORD_RE.captures_iter(body) {
            let ws: i64 = wc[1].parse().unwrap_or(l_start);
            let wd: i64 = wc[2].parse().unwrap_or(120);
            let wt = wc[3].to_string();
            if !wt.is_empty() {
                full_text.push_str(&wt);
                words.push(TimedWord {
                    start: Some(ws),
                    end: Some(ws + wd.max(40)),
                    text: wt,
                });
            }
        }
        let clean = full_text.trim().to_string();
        if clean.is_empty() || is_credit_line(&clean) {
            continue;
        }
        out.push(LyricLine {
            start: Some(l_start),
            end: Some(l_start + l_dur.max(200)),
            text: clean,
            words: if words.len() >= 2 { Some(words) } else { None },
            bg_text: String::new(),
            bg_words: None,
            is_alt_voice: false,
            translation: String::new(),
        });
    }
    out.sort_by_key(|l| l.start.unwrap_or(0));
    out
}

fn parse_lrc_pairs(raw: &str) -> Vec<(i64, String)> {
    static LRC_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"\[(\d{1,3}):(\d{2})(?:\.(\d{1,3}))?\]").unwrap());
    static OFFSET_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?i)\[offset:\s*([+-]?\d+)\s*\]").unwrap());
    // [offset:+500] shifts lyrics earlier by 500ms (positive = sooner), per LRC convention.
    let offset_ms: i64 = OFFSET_RE
        .captures(raw)
        .and_then(|c| c[1].parse::<i64>().ok())
        .unwrap_or(0)
        .clamp(-30_000, 30_000);
    let mut out = Vec::new();
    for line in raw.lines() {
        let trim = line.trim();
        if trim.is_empty() || trim.starts_with('{') {
            continue;
        }
        let mut stamps = Vec::new();
        let mut last_end = 0usize;
        for cap in LRC_RE.captures_iter(trim) {
            let m: i64 = cap[1].parse().unwrap_or(0);
            let s: i64 = cap[2].parse().unwrap_or(0);
            let ms: i64 = match cap.get(3).map(|x| x.as_str()) {
                Some(f) if f.len() == 1 => f.parse::<i64>().unwrap_or(0) * 100,
                Some(f) if f.len() == 2 => f.parse::<i64>().unwrap_or(0) * 10,
                Some(f) => f.parse::<i64>().unwrap_or(0),
                None => 0,
            };
            stamps.push((m * 60_000 + s * 1000 + ms - offset_ms).max(0));
            last_end = cap.get(0).map(|m| m.end()).unwrap_or(last_end);
        }
        if stamps.is_empty() {
            continue;
        }
        let text = trim[last_end..].trim().to_string();
        if text.is_empty() || is_credit_line(&text) {
            continue;
        }
        for ts in stamps {
            out.push((ts, text.clone()));
        }
    }
    out.sort_by_key(|(t, _)| *t);
    out
}

struct NeteaseLyrics {
    yrc: Vec<LyricLine>,
    lrc: Vec<LyricLine>,
    tlyric: Vec<(i64, String)>,
}

async fn fetch_netease_lyrics(client: &reqwest::Client, ncm_id: u64) -> Option<NeteaseLyrics> {
    let url = format!(
        "https://interface3.music.163.com/api/song/lyric?id={ncm_id}&lv=1&tv=1&yv=1&rv=0"
    );
    let resp = client
        .get(&url)
        .header("Referer", "https://music.163.com/")
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: Value = resp.json().await.ok()?;
    let yrc_raw = v.pointer("/yrc/lyric").and_then(Value::as_str).unwrap_or("");
    let lrc_raw = v.pointer("/lrc/lyric").and_then(Value::as_str).unwrap_or("");
    let t_raw = v.pointer("/tlyric/lyric").and_then(Value::as_str).unwrap_or("");

    let yrc = parse_netease_yrc(yrc_raw);
    let lrc_pairs = parse_lrc_pairs(lrc_raw);
    let mut lrc: Vec<LyricLine> = Vec::with_capacity(lrc_pairs.len());
    for i in 0..lrc_pairs.len() {
        let (st, ref txt) = lrc_pairs[i];
        let en = lrc_pairs
            .get(i + 1)
            .map(|(nt, _)| *nt)
            .unwrap_or(st + 4500);
        lrc.push(LyricLine {
            start: Some(st),
            end: Some(en),
            text: txt.clone(),
            words: None,
            bg_text: String::new(),
            bg_words: None,
            is_alt_voice: false,
            translation: String::new(),
        });
    }
    let tlyric = parse_lrc_pairs(t_raw);
    Some(NeteaseLyrics { yrc, lrc, tlyric })
}

// ---- Source 4: LRCLIB last-resort synced LRC fallback ----

async fn fetch_lrclib_lyrics(
    client: &reqwest::Client,
    title: &str,
    artist: &str,
    duration_ms: u64,
) -> Option<Vec<LyricLine>> {
    if title.trim().is_empty() {
        return None;
    }
    let mut query: Vec<(&str, String)> = vec![
        ("track_name", title.trim().to_string()),
        ("artist_name", artist.trim().to_string()),
    ];
    if duration_ms > 0 {
        query.push(("duration", (duration_ms / 1000).to_string()));
    }
    let resp = client
        .get("https://lrclib.net/api/get")
        .query(&query)
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: Value = resp.json().await.ok()?;
    // Verify the returned record really is this track/version, not a same-title cover.
    if duration_ms > 0 {
        if let Some(dur_s) = v.get("duration").and_then(Value::as_f64) {
            if dur_s > 0.0 && (dur_s * 1000.0 - duration_ms as f64).abs() > 4000.0 {
                return None;
            }
        }
    }
    let want_t = norm_match_str(title);
    let cand_t = norm_match_str(v.get("trackName").and_then(Value::as_str).unwrap_or(""));
    if !want_t.is_empty()
        && !cand_t.is_empty()
        && cand_t != want_t
        && !contains_nonempty(&cand_t, &want_t)
        && !contains_nonempty(&want_t, &cand_t)
    {
        return None;
    }
    let want_a = norm_match_str(artist);
    let cand_a = norm_match_str(v.get("artistName").and_then(Value::as_str).unwrap_or(""));
    if !want_a.is_empty() && !cand_a.is_empty() && !artist_matches(&cand_a, &want_a) {
        return None;
    }
    let synced = v.get("syncedLyrics").and_then(Value::as_str)?;
    let pairs = parse_lrc_pairs(synced);
    if pairs.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(pairs.len());
    for i in 0..pairs.len() {
        let (st, ref txt) = pairs[i];
        let en = pairs.get(i + 1).map(|(nt, _)| *nt).unwrap_or(st + 4500);
        out.push(LyricLine {
            start: Some(st),
            end: Some(en),
            text: txt.clone(),
            words: None,
            bg_text: String::new(),
            bg_words: None,
            is_alt_voice: false,
            translation: String::new(),
        });
    }
    Some(out)
}

// ---- Source 3.5: QQ Music Synced Lyrics + Human Translation ----

struct QqLyrics {
    lrc: Vec<LyricLine>,
    trans: Vec<(i64, String)>,
}

fn decode_html_entities_basic(s: &str) -> String {
    s.replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#10;", "\n")
        .replace("&#13;", "")
}

async fn search_qq_song_mid(
    client: &reqwest::Client,
    title: &str,
    artist: &str,
    duration_ms: u64,
    lyric_hint: Option<&str>,
) -> Option<String> {
    let want_t = norm_match_str(title);
    let want_a = norm_match_str(artist);
    let want_live = is_live_or_remix_name(title);

    let mut queries = Vec::new();
    let q1 = format!("{} {}", title.trim(), artist.trim()).trim().to_string();
    if !q1.is_empty() {
        queries.push((q1, true));
    }
    if let Some(hint) = lyric_hint {
        let q2 = format!("{} {}", hint.trim(), artist.trim()).trim().to_string();
        if !q2.is_empty() {
            queries.push((q2, false));
        }
    }

    for (q, require_title_or_tight) in queries {
        let Ok(resp) = client
            .get("https://c.y.qq.com/soso/fcgi-bin/client_search_cp")
            .header("Referer", "https://y.qq.com/")
            .query(&[("w", q.as_str()), ("format", "json"), ("n", "8"), ("p", "1")])
            .timeout(Duration::from_secs(4))
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(v) = resp.json::<Value>().await else {
            continue;
        };
        let Some(list) = v.pointer("/data/song/list").and_then(Value::as_array) else {
            continue;
        };
        let mut best: Option<(i32, String)> = None;
        for (rank, s) in list.iter().enumerate() {
            let Some(mid) = s.get("songmid").and_then(Value::as_str).filter(|x| !x.is_empty())
            else {
                continue;
            };
            let name = s.get("songname").and_then(Value::as_str).unwrap_or("");
            if !want_live && is_live_or_remix_name(name) {
                continue;
            }
            let interval_ms = s.get("interval").and_then(Value::as_u64).unwrap_or(0) * 1000;
            if duration_ms > 0 && interval_ms > 0 && duration_ms.abs_diff(interval_ms) > 4000 {
                continue;
            }
            let singers: String = s
                .get("singer")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.get("name").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            let cand_a = norm_match_str(&singers);
            let cand_t = norm_match_str(name);
            let artist_ok = want_a.is_empty() || artist_matches(&cand_a, &want_a);
            if !artist_ok {
                continue;
            }

            let mut score = 40 - (rank as i32 * 3);
            if !want_t.is_empty() && !cand_t.is_empty() {
                if cand_t == want_t {
                    score += 55;
                } else if contains_nonempty(&cand_t, &want_t)
                    || contains_nonempty(&want_t, &cand_t)
                {
                    score += 36;
                }
            }
            if duration_ms > 0 && interval_ms > 0 {
                let diff = duration_ms.abs_diff(interval_ms);
                if diff <= 1500 {
                    score += 25;
                } else if diff <= 3000 {
                    score += 12;
                }
            }
            let threshold = if require_title_or_tight { 62 } else { 52 };
            if score >= threshold && best.as_ref().is_none_or(|(bs, _)| score > *bs) {
                best = Some((score, mid.to_string()));
            }
        }
        if let Some((_, mid)) = best {
            return Some(mid);
        }
    }
    None
}

async fn fetch_qq_lyrics(client: &reqwest::Client, songmid: &str) -> Option<QqLyrics> {
    let resp = client
        .get("https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg")
        .header("Referer", "https://y.qq.com/")
        .query(&[
            ("songmid", songmid),
            ("format", "json"),
            ("nobase64", "1"),
        ])
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: Value = resp.json().await.ok()?;
    let l_raw = decode_html_entities_basic(v.get("lyric").and_then(Value::as_str).unwrap_or(""));
    let t_raw = decode_html_entities_basic(v.get("trans").and_then(Value::as_str).unwrap_or(""));
    let l_pairs = parse_lrc_pairs(&l_raw);
    let mut lrc = Vec::with_capacity(l_pairs.len());
    for i in 0..l_pairs.len() {
        let (st, ref txt) = l_pairs[i];
        let en = l_pairs.get(i + 1).map(|(nt, _)| *nt).unwrap_or(st + 4500);
        lrc.push(LyricLine {
            start: Some(st),
            end: Some(en),
            text: txt.clone(),
            words: None,
            bg_text: String::new(),
            bg_words: None,
            is_alt_voice: false,
            translation: String::new(),
        });
    }
    let trans: Vec<(i64, String)> = parse_lrc_pairs(&t_raw)
        .into_iter()
        .filter(|(_, s)| {
            let t = s.trim();
            !t.is_empty() && t != "//"
        })
        .collect();
    if lrc.is_empty() && trans.is_empty() {
        None
    } else {
        Some(QqLyrics { lrc, trans })
    }
}

#[allow(clippy::too_many_arguments)]
async fn apply_netease_id(
    client: &reqwest::Client,
    ncm_id: u64,
    duration_ms: u64,
    want_translation: bool,
    want_third_party: bool,
    source_pref: LyricsSourcePref,
    lines: &mut Vec<LyricLine>,
    source_tag: &mut String,
    tr_tag: &mut String,
    tr_source_is_sc: &mut bool,
) {
    let try_amll_ncm_lyrics = source_pref == LyricsSourcePref::Amll
        || (source_pref == LyricsSourcePref::Auto && want_third_party && !has_syllables(lines));
    let try_amll_ncm_tr = want_translation && !has_translations(lines) && want_third_party;

    if try_amll_ncm_lyrics || try_amll_ncm_tr {
        let ncm_id_str = ncm_id.to_string();
        if let Some(amll_ncm) = fetch_amll_ttml(client, "ncm-lyrics", &ncm_id_str).await {
            if (source_pref == LyricsSourcePref::Amll
                || (source_pref == LyricsSourcePref::Auto
                    && !has_syllables(lines)
                    && has_syllables(&amll_ncm)))
                && (lines.is_empty() || replacement_aligned(&amll_ncm, lines, duration_ms))
            {
                let prev_tr = extract_translation_entries(lines);
                *lines = amll_ncm;
                *source_tag = if has_syllables(lines) {
                    "AMLL 逐字".to_string()
                } else {
                    "AMLL 歌詞".to_string()
                };
                if want_translation && has_translations(lines) {
                    *tr_tag = "AMLL 翻譯".to_string();
                    *tr_source_is_sc = true;
                } else {
                    for l in lines.iter_mut() {
                        l.translation.clear();
                    }
                    if want_translation && !prev_tr.is_empty() {
                        merge_translations_verified(lines, &prev_tr);
                    }
                }
            } else if try_amll_ncm_tr
                && !lines.is_empty()
                && has_translations(&amll_ncm)
                && needs_chinese_translation(lines)
            {
                let entries = extract_translation_entries(&amll_ncm);
                merge_translations_verified(lines, &entries);
                if has_translations(lines) {
                    *tr_tag = "AMLL 翻譯".to_string();
                    *tr_source_is_sc = true;
                }
            }
        }
    }

    let want_ncm_lrc = source_pref == LyricsSourcePref::Netease
        || (source_pref == LyricsSourcePref::Auto && want_third_party && !has_syllables(lines));
    let want_ncm_tr = want_translation && !has_translations(lines);
    if want_ncm_lrc || want_ncm_tr {
        if let Some(ncm) = fetch_netease_lyrics(client, ncm_id).await {
            let ncm_orig_for_pair: Vec<LyricLine> = if !ncm.lrc.is_empty() {
                ncm.lrc.clone()
            } else {
                ncm.yrc.clone()
            };
            if want_ncm_lrc
                && has_syllables(&ncm.yrc)
                && (lines.is_empty() || replacement_aligned(&ncm.yrc, lines, duration_ms))
            {
                let existing_tr = extract_translation_entries(lines);
                *lines = ncm.yrc;
                *source_tag = "網易雲 逐字".to_string();
                if want_translation && !existing_tr.is_empty() {
                    merge_translations_verified(lines, &existing_tr);
                }
            } else if want_ncm_lrc
                && (source_pref == LyricsSourcePref::Netease || lines.is_empty())
                && !ncm.lrc.is_empty()
            {
                *lines = ncm.lrc;
                *source_tag = "網易雲 逐行".to_string();
            }
            if want_ncm_tr
                && !lines.is_empty()
                && !has_translations(lines)
                && !ncm.tlyric.is_empty()
                && needs_chinese_translation(lines)
            {
                let entries = pair_orig_and_tr(&ncm_orig_for_pair, &ncm.tlyric);
                merge_translations_verified(lines, &entries);
                if has_translations(lines) {
                    *tr_tag = "網易雲翻譯".to_string();
                    *tr_source_is_sc = true;
                }
            }
        }
    }
}

/// Full multi-source syllable lyrics + zh-TW human translation loader with selectable lyrics source preference.
/// Calls `on_progress` immediately once official lyrics arrive (zero wait!), then returns the final upgraded/translated result.
#[allow(clippy::too_many_arguments)]
pub async fn resolve_enhanced_lyrics<F>(
    catalog_id: String,
    title: String,
    artist: String,
    duration_ms: u64,
    want_translation: bool,
    want_third_party: bool,
    source_pref: LyricsSourcePref,
    mut on_progress: F,
) -> LyricsResult
where
    F: FnMut(LyricsResult),
{
    let cache_key = sanitize_cache_key(
        &catalog_id,
        &title,
        &artist,
        duration_ms,
        want_third_party,
        source_pref,
        want_translation,
    );

    if let Some(cached) = load_cache(&cache_key) {
        // Same key but a materially different duration = different version; refetch.
        let dur_ok = cached.duration_ms == 0
            || duration_ms == 0
            || cached.duration_ms.abs_diff(duration_ms) <= 4000;
        if dur_ok && !cached.lines.is_empty() {
            return LyricsResult {
                lines: cached.lines,
                lyrics_source: cached.lyrics_source,
                translation_source: cached.translation_source,
            };
        }
    }

    let client = http_client();
    let is_apple_id = !catalog_id.is_empty()
        && (catalog_id.chars().all(|c| c.is_ascii_digit()) || catalog_id.starts_with("i."));
    let want_live = is_live_or_remix_name(&title);

    // Cross-match Spotify (non-Apple) tracks to Apple Music catalog IDs via iTunes Search
    let itunes_apple_ids: Vec<String> = if !is_apple_id
        && (matches!(
            source_pref,
            LyricsSourcePref::Auto | LyricsSourcePref::AppleMusic | LyricsSourcePref::Amll
        ) || want_translation)
    {
        resolve_itunes_catalog_ids(&client, &title, &artist, duration_ms).await
    } else {
        Vec::new()
    };

    let apple_lines: Vec<LyricLine> = if matches!(
        source_pref,
        LyricsSourcePref::Auto | LyricsSourcePref::AppleMusic
    ) {
        if is_apple_id {
            am_api::rpc_get_lyrics(&json!({ "catalogId": catalog_id }))
                .await
                .ok()
                .and_then(|v| v.get("lines").cloned())
                .and_then(|arr| serde_json::from_value(arr).ok())
                .unwrap_or_default()
        } else if am_api::is_authorized() && !itunes_apple_ids.is_empty() {
            let mut best_lines: Vec<LyricLine> = Vec::new();
            for aid in &itunes_apple_ids {
                let cand: Vec<LyricLine> = am_api::rpc_get_lyrics(&json!({ "catalogId": aid }))
                    .await
                    .ok()
                    .and_then(|v| v.get("lines").cloned())
                    .and_then(|arr| serde_json::from_value(arr).ok())
                    .unwrap_or_default();
                if has_syllables(&cand) {
                    best_lines = cand;
                    break;
                }
                if best_lines.is_empty() && !cand.is_empty() {
                    best_lines = cand;
                }
            }
            best_lines
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    let mut lines: Vec<LyricLine> = apple_lines;

    let mut source_tag = if has_syllables(&lines) {
        "Apple 逐字".to_string()
    } else if !lines.is_empty() {
        "Apple 逐行".to_string()
    } else {
        String::new()
    };
    let mut tr_source_is_sc = false;
    let mut tr_tag = if want_translation && has_translations(&lines) {
        "官方翻譯".to_string()
    } else {
        String::new()
    };

    if !want_translation {
        for l in &mut lines {
            l.translation.clear();
        }
        tr_tag.clear();
    }

    if !lines.is_empty() && source_pref == LyricsSourcePref::Auto {
        on_progress(LyricsResult {
            lines: lines.clone(),
            lyrics_source: source_tag.clone(),
            translation_source: tr_tag.clone(),
        });
    }

    let lyric_hint = first_lyric_query(&lines);

    let need_lyrics_from_amll = match source_pref {
        LyricsSourcePref::Amll => true,
        LyricsSourcePref::Auto => want_third_party && !has_syllables(&lines),
        _ => false,
    };
    let need_tr_from_amll = want_translation && want_third_party && !has_translations(&lines);

    if need_lyrics_from_amll || need_tr_from_amll {
        let amll_opt = if is_apple_id && catalog_id.chars().all(|c| c.is_ascii_digit()) {
            fetch_amll_ttml(&client, "am-lyrics", &catalog_id).await
        } else {
            let mut found = fetch_amll_ttml(&client, "spotify-lyrics", &catalog_id).await;
            if found.is_none() {
                for aid in &itunes_apple_ids {
                    if let Some(hit) = fetch_amll_ttml(&client, "am-lyrics", aid).await {
                        found = Some(hit);
                        break;
                    }
                }
            }
            found
        };
        if let Some(amll) = amll_opt {
            if (source_pref == LyricsSourcePref::Amll
                || (source_pref == LyricsSourcePref::Auto
                    && !has_syllables(&lines)
                    && has_syllables(&amll))
                || (source_pref == LyricsSourcePref::Auto && lines.is_empty()))
                && (lines.is_empty() || replacement_aligned(&amll, &lines, duration_ms))
            {
                let prev_tr = extract_translation_entries(&lines);
                lines = amll;
                source_tag = if has_syllables(&lines) {
                    "AMLL 逐字".to_string()
                } else {
                    "AMLL 歌詞".to_string()
                };
                if want_translation && has_translations(&lines) {
                    tr_tag = "AMLL 翻譯".to_string();
                    tr_source_is_sc = true;
                } else {
                    for l in &mut lines {
                        l.translation.clear();
                    }
                    if want_translation && !prev_tr.is_empty() {
                        merge_translations_verified(&mut lines, &prev_tr);
                    }
                }
            } else if need_tr_from_amll
                && !lines.is_empty()
                && !has_translations(&lines)
                && has_translations(&amll)
                && needs_chinese_translation(&lines)
            {
                let entries = extract_translation_entries(&amll);
                merge_translations_verified(&mut lines, &entries);
                if has_translations(&lines) {
                    tr_tag = "AMLL 翻譯".to_string();
                    tr_source_is_sc = true;
                }
            }
        }
    }

    let need_lyrics_from_ncm = match source_pref {
        LyricsSourcePref::Netease => true,
        LyricsSourcePref::Amll => lines.is_empty(),
        LyricsSourcePref::Auto => want_third_party && !has_syllables(&lines),
        _ => false,
    };
    let need_tr_from_ncm = want_translation
        && !has_translations(&lines)
        && (want_third_party || matches!(source_pref, LyricsSourcePref::Netease));

    let mut ncm_id_found: Option<u64> = None;
    if need_lyrics_from_ncm || need_tr_from_ncm {
        if let Some(ncm_id) =
            search_netease_song_id(&client, &title, &artist, duration_ms, lyric_hint.as_deref())
                .await
        {
            ncm_id_found = Some(ncm_id);
            apply_netease_id(
                &client,
                ncm_id,
                duration_ms,
                want_translation,
                want_third_party,
                source_pref,
                &mut lines,
                &mut source_tag,
                &mut tr_tag,
                &mut tr_source_is_sc,
            )
            .await;
        }
    }

    if source_pref == LyricsSourcePref::Lrclib
        || (source_pref == LyricsSourcePref::Auto && want_third_party && lines.is_empty())
    {
        if let Some(lrc) = fetch_lrclib_lyrics(&client, &title, &artist, duration_ms).await {
            // LRCLIB is a last resort: never replace existing (official) lyrics
            // unless explicitly preferred and the replacement aligns.
            if lines.is_empty()
                || (source_pref == LyricsSourcePref::Lrclib
                    && replacement_aligned(&lrc, &lines, duration_ms))
            {
                lines = lrc;
                source_tag = "LRCLIB 逐行".to_string();
            }
        }
    }

    // Post-LRCLIB NetEase reverse lookup (type=1006): when Pass 1 missed a localized/Romaji title
    // and we didn't have a lyric hint before LRCLIB ran, use LRCLIB's first lyric line to upgrade
    // to AMLL/NetEase syllables and/or human translation.
    if !lines.is_empty()
        && ncm_id_found.is_none()
        && lyric_hint.is_none()
        && ((source_pref == LyricsSourcePref::Auto && want_third_party && !has_syllables(&lines))
            || (want_translation
                && !has_translations(&lines)
                && needs_chinese_translation(&lines)))
    {
        if let Some(lrclib_hint) = first_lyric_query(&lines) {
            if let Some(ncm_id) = search_netease_by_lyric_hint(
                &client,
                &artist,
                duration_ms,
                want_live,
                &lrclib_hint,
            )
            .await
            {
                apply_netease_id(
                    &client,
                    ncm_id,
                    duration_ms,
                    want_translation,
                    want_third_party,
                    source_pref,
                    &mut lines,
                    &mut source_tag,
                    &mut tr_tag,
                    &mut tr_source_is_sc,
                )
                .await;
            }
        }
    } else if lines.is_empty()
        && matches!(source_pref, LyricsSourcePref::Netease | LyricsSourcePref::Amll)
        && ncm_id_found.is_none()
        && lyric_hint.is_none()
    {
        if let Some(lrc_for_hint) = fetch_lrclib_lyrics(&client, &title, &artist, duration_ms).await
        {
            if let Some(lrclib_hint) = first_lyric_query(&lrc_for_hint) {
                if let Some(ncm_id) = search_netease_by_lyric_hint(
                    &client,
                    &artist,
                    duration_ms,
                    want_live,
                    &lrclib_hint,
                )
                .await
                {
                    apply_netease_id(
                        &client,
                        ncm_id,
                        duration_ms,
                        want_translation,
                        want_third_party,
                        source_pref,
                        &mut lines,
                        &mut source_tag,
                        &mut tr_tag,
                        &mut tr_source_is_sc,
                    )
                    .await;
                }
            }
        }
    }

    if !want_translation {
        for l in &mut lines {
            l.translation.clear();
        }
        tr_tag.clear();
    } else if has_translations(&lines) && tr_source_is_sc {
        for l in &mut lines {
            if !l.translation.trim().is_empty() {
                l.translation = to_traditional_chinese_offline(&l.translation);
            }
        }
    }

    let final_has_syl = has_syllables(&lines);
    let final_has_tr = has_translations(&lines);

    if !lines.is_empty() {
        // Degraded = we wanted syllables/translations but coverage is low
        // (has_* alone passes at only 25% coverage). Such entries get a 1-day
        // TTL in load_cache instead of being served permanently.
        let degraded = (source_pref == LyricsSourcePref::Auto
            && want_third_party
            && syllable_coverage(&lines) < 0.5)
            || (want_translation
                && needs_chinese_translation(&lines)
                && translation_coverage(&lines) < 0.5);
        save_cache(
            &cache_key,
            &CachedLyrics {
                lines: lines.clone(),
                lyrics_source: source_tag.clone(),
                translation_source: tr_tag.clone(),
                has_syllables: final_has_syl,
                has_translations: final_has_tr,
                saved_at_unix: now_unix(),
                duration_ms,
                degraded,
            },
        );
    }

    LyricsResult {
        lines,
        lyrics_source: source_tag,
        translation_source: tr_tag,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_line(start: i64, text: &str) -> LyricLine {
        LyricLine {
            start: Some(start),
            end: Some(start + 1500),
            text: text.to_string(),
            translation: String::new(),
            words: None,
            is_alt_voice: false,
            bg_text: String::new(),
            bg_words: None,
        }
    }

    #[test]
    fn test_merge_translations_no_duplication() {
        let mut lines = vec![
            mk_line(16000, "嬲り"),
            mk_line(17100, "渴望と澱む宣言 裂けた瑕疵 喰らう禁忌の餞"),
            mk_line(21000, "無残な其の姿は 己が咎"),
        ];
        let tr = vec![
            TransEntry {
                ms: 17120,
                orig: "渴望と澱む宣言 裂けた瑕疵 喰らう禁忌の餞".to_string(),
                tr: "渴望與宣言沈沒 傷口破裂 終嚥下禁忌之餞宴".to_string(),
            },
            TransEntry {
                ms: 21050,
                orig: "無残な其の姿は 己が咎".to_string(),
                tr: "那悽慘的模樣乃自身之罪".to_string(),
            },
        ];
        merge_translations_verified(&mut lines, &tr);
        assert_eq!(lines[0].translation, "");
        assert_eq!(lines[1].translation, "渴望與宣言沈沒 傷口破裂 終嚥下禁忌之餞宴");
        assert_eq!(lines[2].translation, "那悽慘的模樣乃自身之罪");
    }

    #[test]
    fn test_merge_translations_with_global_offset() {
        let mut lines = vec![
            mk_line(10000, "A"),
            mk_line(14000, "B"),
            mk_line(18000, "C"),
            mk_line(22000, "D"),
        ];
        // Uniformly shifted +900ms
        let tr = vec![
            TransEntry { ms: 10900, orig: "A".into(), tr: "甲".into() },
            TransEntry { ms: 14900, orig: "B".into(), tr: "乙".into() },
            TransEntry { ms: 18900, orig: "C".into(), tr: "丙".into() },
            TransEntry { ms: 22900, orig: "D".into(), tr: "丁".into() },
        ];
        merge_translations_verified(&mut lines, &tr);
        assert_eq!(lines[0].translation, "甲");
        assert_eq!(lines[1].translation, "乙");
        assert_eq!(lines[2].translation, "丙");
        assert_eq!(lines[3].translation, "丁");
    }

    #[test]
    fn test_merge_verified_rejects_mismatch_and_joins_split() {
        // Exact real-world case from "The Kill (Bury Me)"
        let mut lines = vec![
            mk_line(216605, "What if I wanted to break?"),
            mk_line(224487, "What if I, what if I, what if I, what if I"),
            mk_line(228447, "Bury me, bury me"),
        ];
        let entries = vec![
            TransEntry { ms: 217060, orig: "What if I wanted to break?".into(), tr: "如果我想要解脫".into() },
            TransEntry { ms: 224310, orig: "What if I".into(), tr: "如果我".into() },
            TransEntry { ms: 225250, orig: "What if I".into(), tr: "如果我".into() },
            TransEntry { ms: 226330, orig: "What if I".into(), tr: "如果我".into() },
            TransEntry { ms: 227220, orig: "What if I".into(), tr: "如果我".into() },
        ];
        merge_translations_verified(&mut lines, &entries);
        assert_eq!(lines[0].translation, "如果我想要解脫");
        assert_eq!(lines[1].translation, "如果我，如果我，如果我，如果我");
        // Must NOT attach "What if I" -> "如果我" to "Bury me, bury me" (leaves clean for gap-fill!)
        assert_eq!(lines[2].translation, "");
    }

    fn merged(lines: &[(i64, &str)], entries: &[(i64, &str, &str)]) -> Vec<String> {
        let mut target: Vec<LyricLine> = lines.iter().map(|&(ms, t)| mk_line(ms, t)).collect();
        let entries: Vec<TransEntry> = entries
            .iter()
            .map(|&(ms, orig, tr)| TransEntry { ms, orig: orig.into(), tr: tr.into() })
            .collect();
        merge_translations_verified(&mut target, &entries);
        target.into_iter().map(|l| l.translation).collect()
    }

    #[test]
    fn combined_translation_is_cut_between_its_lines() {
        let got = merged(
            &[(1000, "赤い電車に乗って"), (3000, "海を見に行こう"), (6000, "おはよう世界")],
            &[
                (1100, "赤い電車に乗って　海を見に行こう", "搭上红色的电车 去看海吧"),
                (6100, "おはよう世界", "早安世界"),
            ],
        );
        assert_eq!(got, ["搭上红色的电车", "去看海吧", "早安世界"]);
        // Three lines, and phrases counted from the front.
        let got = merged(
            &[(1000, "犬も 猫も 鳥も"), (4000, "みんな眠ったこの町"), (7000, "静かな夜")],
            &[(1000, "犬も　猫も　鳥も　みんな眠った　この町　静かな夜", "狗也好 猫也好 鸟也好 全都睡着的这个小镇 安静的夜")],
        );
        assert_eq!(got, ["狗也好 猫也好 鸟也好", "全都睡着的这个小镇", "安静的夜"]);
    }

    #[test]
    fn combined_translation_without_a_fitting_break_stays_whole() {
        let got = merged(
            &[(1000, "赤い電車に乗って"), (3000, "海を見に行こう")],
            &[(1000, "赤い電車に乗って海を見に行こう", "搭上红色的电车去看海吧")],
        );
        assert_eq!(got, ["搭上红色的电车去看海吧", ""]);
    }

    #[test]
    fn turned_around_phrases_go_to_their_own_lines() {
        let got = merged(
            &[(1000, "古い時計の下で"), (3000, "君を待つ")],
            &[(1000, "古い時計の下で　君を待つ", "等待着你，在古旧时钟之下")],
        );
        assert_eq!(got, ["在古旧时钟之下", "等待着你"]);
    }

    #[test]
    fn same_text_matches_despite_a_late_time_stamp() {
        let lines = [(10_000, "おはよう世界"), (20_000, "赤い電車"), (30_000, "静かな夜")];
        let got = merged(
            &lines,
            &[(10_000, "おはよう世界", "早安"), (17_500, "赤い電車", "红色电车"), (30_000, "静かな夜", "静夜")],
        );
        assert_eq!(got, ["早安", "红色电车", "静夜"]);
        // Too far apart: probably another verse.
        assert_eq!(merged(&lines, &[(14_500, "赤い電車", "红色电车")])[1], "");
    }

    #[test]
    fn test_empty_orig_never_verifies() {
        assert!(!orig_text_compatible("何か", ""));
        assert!(!orig_text_compatible("", "何か"));
        assert!(orig_text_compatible("何か", "何か"));
    }

    #[test]
    fn test_lrc_offset_applied() {
        let pairs = parse_lrc_pairs("[offset:+500]\n[00:10.00]hello\n[00:12.50]world");
        assert_eq!(pairs[0].0, 9500);
        assert_eq!(pairs[1].0, 12000);
        let pairs = parse_lrc_pairs("[offset:-250]\n[00:10.00]hello");
        assert_eq!(pairs[0].0, 10250);
    }

    #[test]
    fn test_offline_sc_to_tc() {
        assert_eq!(
            to_traditional_chinese_offline("如扼喉般无法呼吸"),
            "如扼喉般無法呼吸"
        );
    }

    #[test]
    fn test_pick_best_itunes_catalog_id_matches_romaji_and_rejects_live_and_wrong_dur() {
        let results = vec![
            json!({
                "trackId": 111,
                "trackName": "Akuma no Ko (Live)",
                "artistName": "Ai Higuchi",
                "trackTimeMillis": 229969
            }),
            json!({
                "trackId": 222,
                "trackName": "Akuma no Ko",
                "artistName": "Ai Higuchi",
                "trackTimeMillis": 293239
            }),
            json!({
                "trackId": 1603599716,
                "trackName": "Akuma no Ko (Instruental)",
                "artistName": "Ai Higuchi",
                "trackTimeMillis": 227667
            }),
            json!({
                "trackId": 1601391184,
                "trackName": "Akuma no Ko",
                "artistName": "Ai Higuchi",
                "trackTimeMillis": 227673
            }),
            json!({
                "trackId": 1609932617,
                "trackName": "Akuma no Ko",
                "artistName": "Ai Higuchi",
                "trackTimeMillis": 229969
            }),
        ];
        let ids = pick_best_itunes_catalog_ids(&results, "Akuma no Ko", "Ai Higuchi", 229960);
        assert_eq!(ids, vec!["1609932617".to_string(), "1601391184".to_string()]);
        assert!(!ids.contains(&"1603599716".to_string()));
    }

    #[test]
    fn test_score_netease_pass1_matches_alias_and_tns() {
        let cand = json!({
            "id": 1910623420,
            "name": "悪魔の子",
            "alia": ["Akuma no Ko"],
            "dt": 227679,
            "ar": [{
                "name": "ヒグチアイ",
                "alias": ["Ai Higuchi"]
            }]
        });
        let want_t = norm_match_str("Akuma no Ko");
        let want_a = norm_match_str("Ai Higuchi");
        let got = score_netease_pass1_candidate(&cand, &want_t, &want_a, 229000, false);
        assert!(got.is_some());
        let (score, id) = got.unwrap();
        assert_eq!(id, 1910623420);
        assert!(score >= 100);

        let wrong_dur = score_netease_pass1_candidate(&cand, &want_t, &want_a, 293000, false);
        assert!(wrong_dur.is_none());
    }
}
