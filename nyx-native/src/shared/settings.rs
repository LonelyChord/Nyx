// Persistent settings for Nyx GPUI stored in %APPDATA%\com.bocchi.applemusic.custom\gpui_settings.json.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuiSettings {
    #[serde(default)]
    pub light_theme: bool,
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
    #[serde(default = "default_volume")]
    pub volume: f64,
    #[serde(default = "default_audio_quality")]
    pub audio_quality: String,
    #[serde(default = "default_spotify_audio_quality")]
    pub spotify_audio_quality: String,
    #[serde(default)]
    pub sound_check: bool,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default = "default_platform")]
    pub active_platform: String,
    #[serde(default)]
    pub spotify_client_id: String,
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
            light_theme: false,
            dynamic_accent: true,
            ambient_glow: true,
            fluid_motion: true,
            karaoke_words: true,
            lyrics_translation: true,
            third_party_lyrics: true,
            discord_rpc: true,
            lyrics_size: 28.0,
            display_name: String::new(),
            avatar_url: String::new(),
            font_family: default_font_family(),
            english_font: default_english_font(),
            anim_speed: default_anim_speed(),
            volume: default_volume(),
            audio_quality: default_audio_quality(),
            spotify_audio_quality: default_spotify_audio_quality(),
            sound_check: false,
            close_to_tray: true,
            active_platform: default_platform(),
            spotify_client_id: String::new(),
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
    let path = settings_path();
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<GpuiSettings>(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(s: &GpuiSettings) {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(s) {
        let _ = fs::write(&path, json);
    }
}
