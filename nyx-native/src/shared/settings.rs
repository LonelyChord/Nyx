// Persistent settings for Nyx GPUI stored in %APPDATA%\com.bocchi.applemusic.custom\gpui_settings.json.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

/// Where the main window was, in physical pixels of a monitor with `dpi`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPlacement {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub dpi: u32,
    #[serde(default)]
    pub maximized: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuiSettings {
    /// 0 is the colour of the music service, the rest count from `personal::PRESETS`.
    #[serde(default)]
    pub accent_preset: u8,
    /// In the order of `personal::KEYS`. Empty while nothing was changed.
    #[serde(default)]
    pub shortcuts: Vec<u16>,
    /// Line spacing, translation size and place of the current line: 0 is standard,
    /// 1 is less or higher up, 2 is more or centred.
    #[serde(default)]
    pub lyric_layout: [u8; 3],
    #[serde(default)]
    pub desktop_lyrics: bool,
    /// Top left corner of the desktop lyrics.
    #[serde(default)]
    pub desktop_lyrics_pos: Option<(i32, i32)>,
    /// Clicks go through locked desktop lyrics.
    #[serde(default)]
    pub desktop_lyrics_locked: bool,
    #[serde(default)]
    pub light_theme: bool,
    /// Keep `light_theme` in step with the Windows app colour setting.
    #[serde(default)]
    pub follow_system_theme: bool,
    /// Look of the interface: `glass` or `moon`.
    #[serde(default = "default_style")]
    pub style: String,
    #[serde(default = "default_true")]
    pub dynamic_accent: bool,
    #[serde(default = "default_true")]
    pub ambient_glow: bool,
    #[serde(default = "default_true")]
    pub fluid_motion: bool,
    #[serde(default = "default_true")]
    pub karaoke_words: bool,
    #[serde(default = "default_true")]
    pub lyrics_translation: bool,
    #[serde(default)]
    pub crisp_lyrics: bool,
    #[serde(default = "default_true")]
    pub third_party_lyrics: bool,
    #[serde(default = "default_true")]
    pub discord_rpc: bool,
    #[serde(default = "default_lyrics_size")]
    pub lyrics_size: f32,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub avatar_url: String,
    #[serde(default = "default_font_family")]
    pub font_family: String,
    #[serde(default = "default_english_font")]
    pub english_font: String,
    #[serde(default = "default_anim_speed")]
    pub anim_speed: f32,
    /// One of `pacing::RATES`.
    #[serde(default = "default_frame_rate")]
    pub frame_rate: u16,
    #[serde(default = "default_volume")]
    pub volume: f64,
    #[serde(default = "default_audio_quality")]
    pub audio_quality: String,
    #[serde(default = "default_spotify_audio_quality")]
    pub spotify_audio_quality: String,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default = "default_platform")]
    pub active_platform: String,
    #[serde(default)]
    pub spotify_client_id: String,
    /// Most recent first, shown on the empty search page.
    #[serde(default)]
    pub recent_searches: Vec<String>,
    #[serde(default)]
    pub window: Option<WindowPlacement>,
    /// Show only icons in the sidebar.
    #[serde(default)]
    pub sidebar_collapsed: bool,
    /// Top left corner of the mini player.
    #[serde(default)]
    pub mini_pos: Option<(i32, i32)>,
    /// Lyric timing corrections in ms by song id; positive shows lyrics earlier.
    #[serde(default)]
    pub lyrics_offsets: BTreeMap<String, i32>,
}

const MAX_RECENT_SEARCHES: usize = 8;

/// Moves `term` to the front, dropping an earlier entry that differs only in letter case.
pub fn remember_search(recent: &mut Vec<String>, term: &str) {
    let folded = term.to_lowercase();
    recent.retain(|t| t.to_lowercase() != folded);
    recent.insert(0, term.to_string());
    recent.truncate(MAX_RECENT_SEARCHES);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_searches_are_deduplicated_and_capped() {
        let mut recent = Vec::new();
        for t in ["Ado", "Kalafina", "ado"] {
            remember_search(&mut recent, t);
        }
        assert_eq!(recent, ["ado", "Kalafina"]);
        for i in 0..20 {
            remember_search(&mut recent, &format!("term {i}"));
        }
        assert_eq!(recent.len(), MAX_RECENT_SEARCHES);
        assert_eq!(recent[0], "term 19");
    }

    #[test]
    fn settings_file_is_replaced_whole() {
        let dir = std::env::temp_dir().join(format!("nyx-settings-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("gpui_settings.json");
        fs::write(&path, "a much longer file from before").unwrap();
        write_whole(&path, b"{}").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"{}");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn settings_from_an_older_version_still_load() {
        let old = r#"{"lightTheme":true,"volume":0.4,"recentSearches":["Ado"]}"#;
        let s: GpuiSettings = serde_json::from_str(old).unwrap();
        assert!(s.light_theme && !s.follow_system_theme);
        assert_eq!(s.style, "glass");
        assert_eq!((s.accent_preset, s.lyric_layout, s.shortcuts.len()), (0, [0; 3], 0));
        assert_eq!((s.desktop_lyrics, s.desktop_lyrics_pos), (false, None));
        assert_eq!(s.frame_rate, crate::pacing::DEFAULT_RATE);
        assert_eq!((s.window, s.mini_pos, s.lyrics_offsets.len()), (None, None, 0));

        let mut s = s;
        s.window = Some(WindowPlacement { x: -5, y: 7, w: 1200, h: 800, dpi: 144, maximized: true });
        s.mini_pos = Some((30, 40));
        s.lyrics_offsets.insert("123".to_string(), -500);
        let back: GpuiSettings =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!((back.window, back.mini_pos), (s.window, s.mini_pos));
        assert_eq!(back.lyrics_offsets, s.lyrics_offsets);
    }
}

fn default_style() -> String {
    "glass".to_string()
}

fn default_platform() -> String {
    "apple".to_string()
}

fn default_volume() -> f64 {
    0.75
}

fn default_audio_quality() -> String {
    "hi-res".to_string()
}

fn default_spotify_audio_quality() -> String {
    "lossless".to_string()
}

fn default_anim_speed() -> f32 {
    1.0
}

fn default_frame_rate() -> u16 {
    crate::pacing::DEFAULT_RATE
}

fn default_font_family() -> String {
    "noto-sans".to_string()
}

fn default_english_font() -> String {
    "plus-jakarta".to_string()
}

fn default_true() -> bool {
    true
}

fn default_lyrics_size() -> f32 {
    28.0
}

impl Default for GpuiSettings {
    fn default() -> Self {
        Self {
            accent_preset: 0,
            shortcuts: Vec::new(),
            lyric_layout: [0; 3],
            desktop_lyrics: false,
            desktop_lyrics_pos: None,
            desktop_lyrics_locked: false,
            light_theme: false,
            follow_system_theme: false,
            style: default_style(),
            dynamic_accent: true,
            ambient_glow: true,
            fluid_motion: true,
            karaoke_words: true,
            lyrics_translation: true,
            crisp_lyrics: false,
            third_party_lyrics: true,
            discord_rpc: true,
            lyrics_size: 28.0,
            display_name: String::new(),
            avatar_url: String::new(),
            font_family: default_font_family(),
            english_font: default_english_font(),
            anim_speed: default_anim_speed(),
            frame_rate: default_frame_rate(),
            volume: default_volume(),
            audio_quality: default_audio_quality(),
            spotify_audio_quality: default_spotify_audio_quality(),
            close_to_tray: true,
            active_platform: default_platform(),
            spotify_client_id: String::new(),
            recent_searches: Vec::new(),
            window: None,
            sidebar_collapsed: false,
            mini_pos: None,
            lyrics_offsets: BTreeMap::new(),
        }
    }
}

fn settings_path() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|p| PathBuf::from(p).join("com.bocchi.applemusic.custom"))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("gpui_settings.json")
}

pub fn load_settings() -> GpuiSettings {
    let mut s = fs::read_to_string(settings_path())
        .ok()
        .and_then(|s| serde_json::from_str::<GpuiSettings>(&s).ok())
        .unwrap_or_default();
    crate::personal::normalize(&mut s);
    s
}

/// Replaces the file in one step, so that a crash cannot leave half of it behind.
fn write_whole(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, data)?;
    fs::rename(temporary, path)
}

pub fn save_settings(s: &GpuiSettings) {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(s) {
        let _ = write_whole(&path, json.as_bytes());
    }
}
