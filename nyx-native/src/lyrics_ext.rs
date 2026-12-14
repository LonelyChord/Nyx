// Multi-Source Syllable Lyrics + Traditional Chinese (zh-TW) Translation Engine with Local Disk Cache.
// Waterfall:
//   1. Local disk cache (%LOCALAPPDATA%\Nyx\lyrics_cache\v1_*.json) -> 0ms instant hit
//   2. Apple Music official syllable-lyrics / lyrics (with extend=ttmlLocalizations&l=zh-Hant)
//   3. AMLL TTML DataBase (am-lyrics/<apple_id>.ttml & ncm-lyrics/<ncm_id>.ttml) -> native TTML syllables + human translations
//   4. NetEase Cloud Music (YRC millisecond syllables + tlyric human translations, duration-verified <= 3.5s)
//   5. LRCLIB fallback (if all above have no lyrics at all)
//   6. Traditional Chinese (zh-TW) normalization / free auto-translation fallback -> persisted to disk cache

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
    AutoTranslate,
    OriginalOnly,
}

impl LyricsSourcePref {
    pub const ALL: [LyricsSourcePref; 7] = [
        LyricsSourcePref::Auto,
        LyricsSourcePref::AppleMusic,
        LyricsSourcePref::Amll,
        LyricsSourcePref::Netease,
        LyricsSourcePref::QqMusic,
        LyricsSourcePref::AutoTranslate,
        LyricsSourcePref::OriginalOnly,
    ];

    pub fn cache_tag(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::AppleMusic => "apple",
            Self::Amll => "amll",
            Self::Netease => "ncm",
            Self::QqMusic => "qq",
            Self::AutoTranslate => "mt",
            Self::OriginalOnly => "orig",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "自動最佳",
            Self::AppleMusic => "Apple 官方",
            Self::Amll => "AMLL 社群",
            Self::Netease => "網易雲音樂",
            Self::QqMusic => "QQ 音樂",
            Self::AutoTranslate => "自動繁中翻譯",
            Self::OriginalOnly => "僅原文（關閉翻譯）",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedLyrics {
    lines: Vec<LyricLine>,
    source_label: String,
    has_syllables: bool,
    has_translations: bool,
}

#[derive(Clone, Debug)]
pub struct LyricsResult {
    pub lines: Vec<LyricLine>,
    pub source_label: String,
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
    pref: LyricsSourcePref,
) -> String {
    let tag = pref.cache_tag();
    let cid = catalog_id.trim();
    if !cid.is_empty() && cid.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_') {
        return format!("v4_{tag}_{cid}");
    }
    let mut h: u64 = 0xcbf29ce484222325;
    for b in title.as_bytes().iter().chain(b"|").chain(artist.as_bytes()) {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("v4_{tag}_h{h:016x}")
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
        || low.contains("remix")
        || low.contains("cover")
}

fn load_cache(key: &str) -> Option<CachedLyrics> {
    let p = cache_dir().join(format!("{key}.json"));
    let raw = fs::read_to_string(p).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_cache(key: &str, data: &CachedLyrics) {
    if data.lines.is_empty() {
        return;
    }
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
        // Source had no original line to compare against -> allow timestamp-only match
        return true;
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

/// Order-preserving, strict 1-to-1, original-text-verified timestamp alignment with global median
/// offset compensation AND automatic split-line joining (when Apple Music combines lines that a
/// third-party source split into multiple short lines).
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

        for ti in (primary_ti + 1)..next_claimed_ti {
            if used_tr[ti] {
                continue;
            }
            let e = clean[ti];
            let adj_ms = e.ms - median_offset;
            if adj_ms < t_start - 200 || adj_ms >= next_start - 150 {
                continue;
            }
            let s_norm = norm_match_str(&e.orig);
            if !s_norm.is_empty()
                && t_norm.len() >= s_norm.len() * 2
                && t_norm.contains(&s_norm)
            {
                used_tr[ti] = true;
                line_to_trs[li].push(ti);
            }
        }
    }

    for (li, tr_idxs) in line_to_trs.into_iter().enumerate() {
        if tr_idxs.is_empty() {
            continue;
        }
        let joined: Vec<&str> = tr_idxs.into_iter().map(|ti| clean[ti].tr.trim()).collect();
        target[li].translation = joined.join("，");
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

    // Pass 1: Standard song title + artist search (type=1)
    let q = format!("{} {}", title.trim(), artist.trim()).trim().to_string();
    if !q.is_empty() {
        if let Ok(resp) = client
            .post("https://music.163.com/api/search/get/web")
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
                            let Some(id) = s.get("id").and_then(Value::as_u64) else { continue };
                            let name = s.get("name").and_then(Value::as_str).unwrap_or("");
                            let dur = s.get("duration").and_then(Value::as_u64).unwrap_or(0);
                            if duration_ms > 0 && dur > 0 && duration_ms.abs_diff(dur) > 3600 {
                                continue;
                            }
                            if !want_live && is_live_or_remix_name(name) {
                                continue;
                            }
                            let cand_t = norm_match_str(name);
                            let cand_artists: String = s
                                .get("artists")
                                .and_then(Value::as_array)
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|a| a.get("name").and_then(Value::as_str))
                                        .collect::<Vec<_>>()
                                        .join(" ")
                                })
                                .unwrap_or_default();
                            let cand_a = norm_match_str(&cand_artists);

                            let mut score = 0i32;
                            if !want_t.is_empty() {
                                if cand_t == want_t {
                                    score += 65;
                                } else if cand_t.contains(&want_t) || want_t.contains(&cand_t) {
                                    score += 42;
                                }
                            }
                            if !want_a.is_empty()
                                && (cand_a == want_a
                                    || cand_a.contains(&want_a)
                                    || want_a.contains(&cand_a))
                            {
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
                            if score >= 65 && best.is_none_or(|(bs, _)| score > bs) {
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

    // Pass 2: Lyrics-snippet reverse lookup (type=1006) — solves Romaji/English localized titles
    // (e.g. Apple Music "Gira Gira" -> NetEase "ギラギラ" via first Japanese lyric line + artist!)
    if let Some(hint) = lyric_hint {
        let q_lyr = format!("{} {}", hint.trim(), artist.trim()).trim().to_string();
        if let Ok(resp) = client
            .post("https://music.163.com/api/search/get/web")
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
                            let dur = s.get("duration").and_then(Value::as_u64).unwrap_or(0);
                            if duration_ms > 0 && dur > 0 && duration_ms.abs_diff(dur) > 3600 {
                                continue;
                            }
                            if !want_live && is_live_or_remix_name(name) {
                                continue;
                            }
                            let cand_artists: String = s
                                .get("artists")
                                .and_then(Value::as_array)
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|a| a.get("name").and_then(Value::as_str))
                                        .collect::<Vec<_>>()
                                        .join(" ")
                                })
                                .unwrap_or_default();
                            let cand_a = norm_match_str(&cand_artists);
                            let artist_ok = want_a.is_empty()
                                || cand_a == want_a
                                || cand_a.contains(&want_a)
                                || want_a.contains(&cand_a);
                            if !artist_ok {
                                continue;
                            }
                            let mut score = 60 - (rank as i32 * 4);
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
            stamps.push(m * 60_000 + s * 1000 + ms);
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
) -> Option<Vec<LyricLine>> {
    if title.trim().is_empty() {
        return None;
    }
    let resp = client
        .get("https://lrclib.net/api/get")
        .query(&[("track_name", title.trim()), ("artist_name", artist.trim())])
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: Value = resp.json().await.ok()?;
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
            let artist_ok = want_a.is_empty()
                || cand_a == want_a
                || cand_a.contains(&want_a)
                || want_a.contains(&cand_a);
            if !artist_ok {
                continue;
            }

            let mut score = 40 - (rank as i32 * 3);
            if !want_t.is_empty() {
                if cand_t == want_t {
                    score += 55;
                } else if cand_t.contains(&want_t) || want_t.contains(&cand_t) {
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

// ---- Source 5: Multi-Endpoint Auto-Translate Fallback (zh-TW) ----

async fn translate_chunk_endpoint(
    client: &reqwest::Client,
    lines: &[String],
    sl: &str,
    tl: &str,
    endpoint_kind: u8,
) -> Option<Vec<String>> {
    if lines.is_empty() {
        return Some(Vec::new());
    }
    let joined = lines.join("\n");
    let resp = match endpoint_kind {
        0 => client
            .post("https://translate.googleapis.com/translate_a/single")
            .query(&[("client", "gtx"), ("sl", sl), ("tl", tl), ("dt", "t")])
            .form(&[("q", joined.as_str())])
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .ok()?,
        1 => client
            .post("https://clients5.google.com/translate_a/t")
            .query(&[("client", "dict-chrome-ex"), ("sl", sl), ("tl", tl)])
            .form(&[("q", joined.as_str())])
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .ok()?,
        _ => client
            .post("https://translate.googleapis.com/translate_a/single")
            .query(&[("client", "webapp"), ("sl", sl), ("tl", tl), ("dt", "t")])
            .form(&[("q", joined.as_str())])
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .ok()?,
    };
    if !resp.status().is_success() {
        return None;
    }
    let v: Value = resp.json().await.ok()?;
    let full = if endpoint_kind == 1 {
        // clients5 returns either ["translated"] or [["translated", "src_lang"]]
        v.get(0)
            .and_then(|x| {
                x.as_str()
                    .map(String::from)
                    .or_else(|| x.get(0).and_then(Value::as_str).map(String::from))
            })?
    } else {
        let arr = v.get(0)?.as_array()?;
        let mut buf = String::new();
        for seg in arr {
            if let Some(piece) = seg.get(0).and_then(Value::as_str) {
                buf.push_str(piece);
            }
        }
        buf
    };
    let split: Vec<String> = full.split('\n').map(|s| s.trim().to_string()).collect();
    if split.len() == lines.len() {
        return Some(split);
    }
    None
}

async fn translate_chunk_gtx(
    client: &reqwest::Client,
    lines: &[String],
    sl: &str,
    tl: &str,
) -> Option<Vec<String>> {
    for kind in 0..=2u8 {
        if let Some(res) = translate_chunk_endpoint(client, lines, sl, tl, kind).await {
            return Some(res);
        }
    }
    None
}

async fn batch_translate_to_zhtw(
    client: &reqwest::Client,
    inputs: &[String],
    sl: &str,
) -> Vec<String> {
    let mut results = vec![String::new(); inputs.len()];
    let mut i = 0usize;
    while i < inputs.len() {
        let mut chunk_idx = Vec::new();
        let mut chunk_txt = Vec::new();
        let mut char_sum = 0usize;
        while i < inputs.len() && chunk_txt.len() < 16 && char_sum < 900 {
            let clean = inputs[i].replace('\n', " ").trim().to_string();
            if !clean.is_empty() {
                char_sum += clean.len() + 1;
                chunk_idx.push(i);
                chunk_txt.push(clean);
            }
            i += 1;
        }
        if chunk_txt.is_empty() {
            continue;
        }
        if let Some(tr) = translate_chunk_gtx(client, &chunk_txt, sl, "zh-TW").await {
            for (idx, t) in chunk_idx.into_iter().zip(tr.into_iter()) {
                results[idx] = t;
            }
        } else {
            // Sub-chunk fallback (4 lines at a time) if newline alignment ever drifted
            for (sub_i, sub_t) in chunk_idx.chunks(4).zip(chunk_txt.chunks(4)) {
                if let Some(tr) = translate_chunk_gtx(client, sub_t, sl, "zh-TW").await {
                    for (idx, t) in sub_i.iter().zip(tr.into_iter()) {
                        results[*idx] = t;
                    }
                }
            }
        }
    }
    results
}

/// Full multi-source syllable lyrics + zh-TW translation loader with selectable source preference.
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
    let effective_want_tr = want_translation && source_pref != LyricsSourcePref::OriginalOnly;
    let cache_key = sanitize_cache_key(&catalog_id, &title, &artist, source_pref);

    // 0. Check local disk cache (0ms instant!)
    if let Some(cached) = load_cache(&cache_key) {
        let tr_ok = !effective_want_tr
            || cached.has_translations
            || !needs_chinese_translation(&cached.lines);
        let syl_ok = source_pref != LyricsSourcePref::Auto
            || !want_third_party
            || cached.has_syllables;
        if tr_ok && syl_ok && !cached.lines.is_empty() {
            return LyricsResult {
                lines: cached.lines,
                source_label: cached.source_label,
            };
        }
    }

    // 1. Apple Music Official Lyrics (with extend=ttmlLocalizations&l=zh-Hant)
    let mut lines: Vec<LyricLine> = am_api::rpc_get_lyrics(&json!({ "catalogId": catalog_id }))
        .await
        .ok()
        .and_then(|v| v.get("lines").cloned())
        .and_then(|arr| serde_json::from_value(arr).ok())
        .unwrap_or_default();

    let mut source_tag = if has_syllables(&lines) {
        "Apple Music 逐字".to_string()
    } else if !lines.is_empty() {
        "Apple Music 逐行".to_string()
    } else {
        String::new()
    };
    let mut tr_source_is_sc = false;
    let mut tr_tag = if has_translations(&lines) {
        "官方翻譯".to_string()
    } else {
        String::new()
    };

    // Emit initial Apple Music lyrics immediately so user sees lyrics with zero delay!
    if !lines.is_empty() && source_pref == LyricsSourcePref::Auto {
        let init_lbl = if tr_tag.is_empty() {
            source_tag.clone()
        } else {
            format!("{source_tag} · {tr_tag}")
        };
        on_progress(LyricsResult {
            lines: lines.clone(),
            source_label: init_lbl,
        });
    }

    let client = http_client();
    let lyric_hint = first_lyric_query(&lines);
    let need_tr_lang =
        effective_want_tr && (lines.is_empty() || needs_chinese_translation(&lines));

    // Clear official translations when user explicitly requested a different translation source
    if matches!(
        source_pref,
        LyricsSourcePref::Amll
            | LyricsSourcePref::Netease
            | LyricsSourcePref::QqMusic
            | LyricsSourcePref::AutoTranslate
            | LyricsSourcePref::OriginalOnly
    ) {
        for l in &mut lines {
            l.translation.clear();
        }
        tr_tag.clear();
    }

    let use_amll = match source_pref {
        LyricsSourcePref::Amll => true,
        LyricsSourcePref::Auto | LyricsSourcePref::AutoTranslate | LyricsSourcePref::OriginalOnly => {
            want_third_party
        }
        _ => false,
    };
    let use_netease = match source_pref {
        LyricsSourcePref::Netease | LyricsSourcePref::Amll => true,
        LyricsSourcePref::Auto | LyricsSourcePref::AutoTranslate | LyricsSourcePref::OriginalOnly => {
            want_third_party
        }
        _ => false,
    };
    let use_qq = match source_pref {
        LyricsSourcePref::QqMusic => true,
        LyricsSourcePref::Auto => want_third_party,
        _ => false,
    };

    // 2. AMLL TTML DataBase by Apple Music catalog ID
    if use_amll
        && (source_pref == LyricsSourcePref::Amll
            || !has_syllables(&lines)
            || (need_tr_lang && !has_translations(&lines)))
    {
        if let Some(amll) = fetch_amll_ttml(&client, "am-lyrics", &catalog_id).await {
            if source_pref == LyricsSourcePref::Amll || (!has_syllables(&lines) && has_syllables(&amll)) {
                lines = amll;
                source_tag = if has_syllables(&lines) {
                    "AMLL 逐字".to_string()
                } else {
                    "AMLL 歌詞".to_string()
                };
                if effective_want_tr && has_translations(&lines) {
                    tr_tag = "AMLL 人工翻譯".to_string();
                    tr_source_is_sc = true;
                } else if !effective_want_tr {
                    for l in &mut lines {
                        l.translation.clear();
                    }
                }
            } else if lines.is_empty() {
                lines = amll;
                source_tag = "AMLL 歌詞".to_string();
                if effective_want_tr && has_translations(&lines) {
                    tr_tag = "AMLL 人工翻譯".to_string();
                    tr_source_is_sc = true;
                }
            } else if need_tr_lang && !has_translations(&lines) && has_translations(&amll) {
                let entries = extract_translation_entries(&amll);
                merge_translations_verified(&mut lines, &entries);
                if has_translations(&lines) {
                    tr_tag = "AMLL 人工翻譯".to_string();
                    tr_source_is_sc = true;
                }
            }
        }
    }

    // 3. NetEase Cloud Music (AMLL ncm-lyrics + YRC syllables + tlyric human translations)
    let still_need_tr = effective_want_tr
        && (lines.is_empty() || needs_chinese_translation(&lines))
        && !has_translations(&lines);
    if use_netease
        && (source_pref == LyricsSourcePref::Netease
            || (source_pref == LyricsSourcePref::Amll && !has_translations(&lines))
            || !has_syllables(&lines)
            || still_need_tr)
    {
        if let Some(ncm_id) =
            search_netease_song_id(&client, &title, &artist, duration_ms, lyric_hint.as_deref())
                .await
        {
            // 3a. Try AMLL ncm-lyrics (richest community TTML catalog!)
            if use_amll && source_pref != LyricsSourcePref::Netease {
                let ncm_id_str = ncm_id.to_string();
                if let Some(amll_ncm) = fetch_amll_ttml(&client, "ncm-lyrics", &ncm_id_str).await {
                    if source_pref == LyricsSourcePref::Amll
                        || (!has_syllables(&lines) && has_syllables(&amll_ncm))
                    {
                        lines = amll_ncm;
                        source_tag = if has_syllables(&lines) {
                            "AMLL 逐字".to_string()
                        } else {
                            "AMLL 歌詞".to_string()
                        };
                        if effective_want_tr && has_translations(&lines) {
                            tr_tag = "AMLL 人工翻譯".to_string();
                            tr_source_is_sc = true;
                        } else if !effective_want_tr {
                            for l in &mut lines {
                                l.translation.clear();
                            }
                        }
                    } else if still_need_tr && has_translations(&amll_ncm) {
                        let entries = extract_translation_entries(&amll_ncm);
                        merge_translations_verified(&mut lines, &entries);
                        if has_translations(&lines) {
                            tr_tag = "AMLL 人工翻譯".to_string();
                            tr_source_is_sc = true;
                        }
                    }
                }
            }

            // 3b. NetEase native YRC syllables + tlyric human translation
            let need_more_syl = !has_syllables(&lines);
            let need_more_tr = effective_want_tr
                && (lines.is_empty() || needs_chinese_translation(&lines))
                && !has_translations(&lines);
            if source_pref == LyricsSourcePref::Netease || need_more_syl || need_more_tr {
                if let Some(ncm) = fetch_netease_lyrics(&client, ncm_id).await {
                    let ncm_orig_for_pair: Vec<LyricLine> = if !ncm.lrc.is_empty() {
                        ncm.lrc.clone()
                    } else {
                        ncm.yrc.clone()
                    };
                    if (source_pref == LyricsSourcePref::Netease || need_more_syl)
                        && has_syllables(&ncm.yrc)
                    {
                        let existing_tr = extract_translation_entries(&lines);
                        lines = ncm.yrc;
                        source_tag = "網易雲 逐字".to_string();
                        if effective_want_tr && !existing_tr.is_empty() && source_pref != LyricsSourcePref::Netease {
                            merge_translations_verified(&mut lines, &existing_tr);
                        }
                    } else if lines.is_empty() && !ncm.lrc.is_empty() {
                        lines = ncm.lrc;
                        source_tag = "網易雲 逐行".to_string();
                    }
                    if effective_want_tr
                        && source_pref != LyricsSourcePref::AutoTranslate
                        && needs_chinese_translation(&lines)
                        && !has_translations(&lines)
                        && !ncm.tlyric.is_empty()
                    {
                        let entries = pair_orig_and_tr(&ncm_orig_for_pair, &ncm.tlyric);
                        merge_translations_verified(&mut lines, &entries);
                        if has_translations(&lines) {
                            tr_tag = "網易雲人工翻譯".to_string();
                            tr_source_is_sc = true;
                        }
                    }
                }
            }
        }
    }

    // 3.5. QQ Music synced lyrics + human translation
    let need_qq_tr = effective_want_tr
        && (lines.is_empty() || needs_chinese_translation(&lines))
        && !has_translations(&lines);
    if use_qq && (source_pref == LyricsSourcePref::QqMusic || lines.is_empty() || need_qq_tr) {
        if let Some(mid) =
            search_qq_song_mid(&client, &title, &artist, duration_ms, lyric_hint.as_deref()).await
        {
            if let Some(qq) = fetch_qq_lyrics(&client, &mid).await {
                let qq_orig_for_pair = qq.lrc.clone();
                if lines.is_empty() && !qq.lrc.is_empty() {
                    lines = qq.lrc;
                    source_tag = "QQ 音樂 逐行".to_string();
                }
                if effective_want_tr && !qq.trans.is_empty() && !has_translations(&lines) {
                    let entries = pair_orig_and_tr(&qq_orig_for_pair, &qq.trans);
                    merge_translations_verified(&mut lines, &entries);
                    if has_translations(&lines) {
                        tr_tag = "QQ 音樂翻譯".to_string();
                        tr_source_is_sc = true;
                    }
                }
            }
        }
    }

    // 4. LRCLIB last-resort fallback when completely empty
    if want_third_party && lines.is_empty() {
        if let Some(lrc) = fetch_lrclib_lyrics(&client, &title, &artist).await {
            lines = lrc;
            source_tag = "LRCLIB 逐行".to_string();
        }
    }

    // 5. Offline Traditional Chinese (zh-TW) conversion (0ms, zero rate limit!) + gap-fill auto-translation
    if source_pref == LyricsSourcePref::OriginalOnly {
        for l in &mut lines {
            l.translation.clear();
        }
        tr_tag = "僅原文".to_string();
    } else if effective_want_tr && !lines.is_empty() && needs_chinese_translation(&lines) {
        if source_pref == LyricsSourcePref::AutoTranslate {
            for l in &mut lines {
                l.translation.clear();
            }
            tr_tag.clear();
            tr_source_is_sc = false;
        }

        if has_translations(&lines) && tr_source_is_sc {
            for l in &mut lines {
                if !l.translation.trim().is_empty() {
                    l.translation = to_traditional_chinese_offline(&l.translation);
                }
            }
        }

        // Fill any lines still missing translations (either whole song had none, or source skipped lines)
        let missing_indices: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter_map(|(i, l)| {
                let txt = l.text.trim();
                if l.translation.trim().is_empty()
                    && !txt.is_empty()
                    && !is_credit_line(txt)
                    && txt.chars().any(|c| c.is_alphabetic())
                {
                    Some(i)
                } else {
                    None
                }
            })
            .collect();
        if !missing_indices.is_empty() {
            let missing_texts: Vec<String> = missing_indices
                .iter()
                .map(|&i| lines[i].text.clone())
                .collect();
            let translated = batch_translate_to_zhtw(&client, &missing_texts, "auto").await;
            let mut any_filled = false;
            for (&idx, t) in missing_indices.iter().zip(translated.into_iter()) {
                if !t.is_empty() && t != lines[idx].text.trim() {
                    lines[idx].translation = to_traditional_chinese_offline(&t);
                    any_filled = true;
                }
            }
            if any_filled && tr_tag.is_empty() {
                tr_tag = "自動繁中翻譯".to_string();
            }
        }
    }

    let final_has_syl = has_syllables(&lines);
    let final_has_tr = has_translations(&lines);
    let source_label = if source_tag.is_empty() {
        String::new()
    } else if tr_tag.is_empty() {
        source_tag
    } else {
        format!("{source_tag} · {tr_tag}")
    };

    if !lines.is_empty() {
        save_cache(
            &cache_key,
            &CachedLyrics {
                lines: lines.clone(),
                source_label: source_label.clone(),
                has_syllables: final_has_syl,
                has_translations: final_has_tr,
            },
        );
    }

    LyricsResult {
        lines,
        source_label,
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
                orig: String::new(),
                tr: "渴望與宣言沈沒 傷口破裂 終嚥下禁忌之餞宴".to_string(),
            },
            TransEntry {
                ms: 21050,
                orig: String::new(),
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

    #[test]
    fn test_offline_sc_to_tc() {
        assert_eq!(
            to_traditional_chinese_offline("如扼喉般无法呼吸"),
            "如扼喉般無法呼吸"
        );
    }
}
