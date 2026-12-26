use crate::settings::GpuiSettings;

pub struct Preset {
    pub title: &'static str,
    pub ink: u32,
    pub solid: u32,
    pub glow: u32,
    pub hue: f32,
    pub pop: f32,
}

pub const PRESETS: [Preset; 5] = [
    Preset { title: "鳶尾", ink: 0xb5a3ff, solid: 0x6842cd, glow: 0x7873ee, hue: 277., pop: 302. },
    Preset { title: "潮汐", ink: 0x84caff, solid: 0x1965b5, glow: 0x28bac4, hue: 249., pop: 218. },
    Preset { title: "松露綠", ink: 0x6adbc3, solid: 0x087564, glow: 0x44ae8b, hue: 179., pop: 156. },
    Preset { title: "琥珀", ink: 0xffc375, solid: 0xa34f09, glow: 0xee7661, hue: 64., pop: 42. },
    Preset { title: "薔薇", ink: 0xff98b7, solid: 0xba315b, glow: 0xe468a6, hue: 351., pop: 16. },
];

pub fn preset(s: &GpuiSettings) -> Option<&'static Preset> {
    if s.dynamic_accent {
        return None;
    }
    PRESETS.get(s.accent_preset.checked_sub(1)? as usize)
}

const CTRL: u16 = 0x100;
pub const fn chord(key: u16, ctrl: bool) -> u16 {
    key | if ctrl { CTRL } else { 0 }
}

// Persist in this order. Each original chord also identifies its dispatch action.
pub const KEYS: [(&str, u16); 12] = [
    ("桌面歌詞", CTRL | 0x44),
    ("回到目前歌詞", CTRL | 0x4a),
    ("沉浸模式", CTRL | 0x4c),
    ("待播清單", 0x51),
    ("迷你播放器", CTRL | 0x4d),
    ("全螢幕", 0x7a),
    ("播放或暫停", 0x20),
    ("上一首", CTRL | 0x25),
    ("下一首", CTRL | 0x27),
    ("隨機播放", 0x53),
    ("循環播放", 0x52),
    ("靜音", 0x4d),
];

/// How many of `KEYS`, from the first, are about lyrics and windows.
pub const VIEW_KEYS: usize = 6;

pub fn current(keys: &[u16], i: usize) -> u16 {
    keys.get(i).copied().unwrap_or(KEYS[i].1)
}

pub fn label(code: u16) -> String {
    let key = match code & 255 {
        0x20 => "Space".to_string(),
        0x25 => "←".to_string(),
        0x27 => "→".to_string(),
        0x7a => "F11".to_string(),
        c => (c as u8 as char).to_string(),
    };
    if code & CTRL != 0 {
        format!("Ctrl + {key}")
    } else {
        key
    }
}

fn allowed(code: u16) -> bool {
    if KEYS.iter().any(|k| k.1 == code) {
        return true;
    }
    code <= 0x15a
        && matches!(code & 255, 0x41..=0x5a)
        && !(code & CTRL != 0 && b"ABCFKUVXZ".contains(&(code as u8)))
}

pub fn normalize(s: &mut GpuiSettings) {
    let keys = &s.shortcuts;
    if keys.len() != KEYS.len() || keys.iter().enumerate().any(|(i, k)| !allowed(*k) || keys[..i].contains(k))
    {
        s.shortcuts.clear();
    }
    if s.accent_preset as usize > PRESETS.len() {
        s.accent_preset = 0;
    }
    if !crate::pacing::RATES.contains(&s.frame_rate) {
        s.frame_rate = crate::pacing::DEFAULT_RATE;
    }
    for value in &mut s.lyric_layout {
        if *value > 2 {
            *value = 0;
        }
    }
}

pub fn bind(keys: &mut Vec<u16>, index: usize, code: u16) -> Result<(), String> {
    if index >= KEYS.len() || !allowed(code) {
        return Err("此鍵保留或不支援，請用英文字母或 Ctrl 加字母".into());
    }
    if let Some(i) = (0..KEYS.len()).find(|&i| i != index && current(keys, i) == code) {
        return Err(format!("{} 已用於「{}」，請換一組按鍵", label(code), KEYS[i].0));
    }
    if keys.len() != KEYS.len() {
        *keys = KEYS.iter().map(|k| k.1).collect();
    }
    keys[index] = code;
    Ok(())
}

pub fn resolve(keys: &[u16], vk: u16, ctrl: bool) -> Option<(u16, bool)> {
    let input = chord(vk, ctrl);
    if let Some(i) = keys.iter().position(|&key| key == input) {
        let base = KEYS.get(i)?.1;
        return Some((base & 255, base & CTRL != 0));
    }
    if !keys.is_empty() && KEYS.iter().any(|k| k.1 == input) {
        return None;
    }
    Some((vk, ctrl))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_keys_replace_the_old_action_and_keep_reserved_commands() {
        let mut keys = vec![];
        bind(&mut keys, 3, chord(0x50, true)).unwrap();
        assert_eq!(resolve(&keys, 0x50, true), Some((0x51, false)));
        assert_eq!(resolve(&keys, 0x51, false), None);
        assert_eq!(resolve(&keys, 0x50, false), Some((0x50, false)));
        assert_eq!(resolve(&keys, 0x41, true), Some((0x41, true)));
        assert_eq!(resolve(&keys, 0xb3, false), Some((0xb3, false)));
        keys.clear();
        assert_eq!(resolve(&keys, 0x51, false), Some((0x51, false)));
    }

    #[test]
    fn invalid_or_duplicate_key_keeps_previous_mapping() {
        let mut keys = vec![];
        bind(&mut keys, 0, 0x54).unwrap();
        let old = keys.clone();
        for code in [0x54, 0x51, 0x20, 0x141, 0x143, 0x146, 0x1b, 0x25, 0x09, 0x70] {
            assert!(bind(&mut keys, 1, code).is_err());
            assert_eq!(keys, old);
        }
        bind(&mut keys, 1, 0x154).unwrap();
    }

    #[test]
    fn older_preferences_and_layout_round_trip() {
        let mut s: GpuiSettings = serde_json::from_str(r#"{"volume":0.42,"dynamicAccent":false}"#).unwrap();
        normalize(&mut s);
        assert!(preset(&s).is_none());
        assert_eq!(s.lyric_layout, [0; 3]);
        assert_eq!(current(&s.shortcuts, 0), 0x144);
        s.accent_preset = 3;
        s.lyric_layout = [2, 1, 2];
        bind(&mut s.shortcuts, 0, 0x54).unwrap();
        let mut restored: GpuiSettings = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        normalize(&mut restored);
        assert_eq!(restored.volume, 0.42);
        assert_eq!(restored.lyric_layout, [2, 1, 2]);
        assert_eq!(restored.shortcuts, s.shortcuts);
        assert_eq!(preset(&restored).unwrap().ink, PRESETS[2].ink);
        restored.dynamic_accent = true;
        assert!(preset(&restored).is_none());
    }

    #[test]
    fn invalid_options_do_not_discard_other_settings() {
        let mut s = GpuiSettings::default();
        s.shortcuts = vec![0x51; KEYS.len()];
        s.lyric_layout = [1, 99, 0];
        s.accent_preset = 255;
        s.volume = 0.34;
        normalize(&mut s);
        assert!(s.shortcuts.is_empty());
        assert_eq!(s.lyric_layout, [1, 0, 0]);
        assert_eq!(s.accent_preset, 0);
        assert_eq!(s.volume, 0.34);
    }

    #[test]
    fn all_default_keys_are_unique() {
        for (i, k) in KEYS.iter().enumerate() {
            assert!(allowed(k.1));
            assert!(!KEYS[..i].iter().any(|other| other.1 == k.1));
            assert!(!label(k.1).is_empty());
        }
    }
}
