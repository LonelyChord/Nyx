// Fast async disk-backed artwork cache + dominant accent color extractor for GPUI.

use once_cell::sync::Lazy;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::Semaphore;

static ART_CLIENT: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(14))
        .pool_max_idle_per_host(12)
        .build()
        .expect("art reqwest client")
});

static ART_SEM: Lazy<Semaphore> = Lazy::new(|| Semaphore::new(6));
static CACHE_MAP: Lazy<Mutex<HashMap<String, PathBuf>>> = Lazy::new(|| Mutex::new(HashMap::new()));
static COLOR_MAP: Lazy<Mutex<HashMap<String, (u8, u8, u8)>>> = Lazy::new(|| Mutex::new(HashMap::new()));
static IN_FLIGHT: Lazy<Mutex<HashSet<String>>> = Lazy::new(|| Mutex::new(HashSet::new()));
static ART_EPOCH: AtomicU64 = AtomicU64::new(1);

pub fn art_epoch() -> u64 {
    ART_EPOCH.load(Ordering::Relaxed)
}

fn cache_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("Nyx").join("gpui_art_cache");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn fnv1a64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn normalize_url_for_native(url: &str) -> String {
    let u = url.trim();
    if u.ends_with(".webp") {
        format!("{}.jpg", &u[..u.len() - 5])
    } else {
        u.to_string()
    }
}

/// Extracts a pleasant vibrant dominant RGB color from an image file on disk.
fn extract_vibrant_rgb(path: &Path) -> Option<(u8, u8, u8)> {
    let img = image::open(path).ok()?;
    let small = img.thumbnail(32, 32).to_rgb8();
    let mut r_acc: f64 = 0.0;
    let mut g_acc: f64 = 0.0;
    let mut b_acc: f64 = 0.0;
    let mut w_acc: f64 = 0.0;

    for px in small.pixels() {
        let r = px[0] as f64;
        let g = px[1] as f64;
        let b = px[2] as f64;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let sat = if max_c > 1.0 { (max_c - min_c) / max_c } else { 0.0 };
        let luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
        // Skip near-black and near-white pixels when picking accent hue
        if luma < 0.10 || luma > 0.92 {
            continue;
        }
        let weight = 0.25 + sat * sat * 4.0;
        r_acc += r * weight;
        g_acc += g * weight;
        b_acc += b * weight;
        w_acc += weight;
    }

    if w_acc < 1.0 {
        return None;
    }
    let r = (r_acc / w_acc).clamp(0.0, 255.0) as u8;
    let g = (g_acc / w_acc).clamp(0.0, 255.0) as u8;
    let b = (b_acc / w_acc).clamp(0.0, 255.0) as u8;
    Some((r, g, b))
}

/// Tunes an RGB accent color so it stays legible and attractive on Dark or Light backgrounds.
pub fn tune_accent_for_theme((r, g, b): (u8, u8, u8), is_light: bool) -> (u32, u32, u32) {
    let mut rf = r as f64 / 255.0;
    let mut gf = g as f64 / 255.0;
    let mut bf = b as f64 / 255.0;
    let luma = 0.2126 * rf + 0.7152 * gf + 0.0722 * bf;

    if is_light {
        if luma > 0.48 {
            let scale = 0.44 / luma.max(0.01);
            rf *= scale;
            gf *= scale;
            bf *= scale;
        }
    } else if luma < 0.56 {
        // Lift dark/muted covers so dark-mode accent text & badges stay vibrant and legible
        let lift = (0.60 - luma).clamp(0.0, 0.58);
        rf = (rf + lift * (1.0 - rf)).min(1.0);
        gf = (gf + lift * (1.0 - gf)).min(1.0);
        bf = (bf + lift * (1.0 - bf)).min(1.0);
    }

    let r8 = (rf * 255.0).round().clamp(0.0, 255.0) as u32;
    let g8 = (gf * 255.0).round().clamp(0.0, 255.0) as u32;
    let b8 = (bf * 255.0).round().clamp(0.0, 255.0) as u32;

    let accent_rgb = (r8 << 16) | (g8 << 8) | b8;
    let soft_rgba = (accent_rgb << 8) | if is_light { 0x22 } else { 0x30 };
    let glow_rgba = (accent_rgb << 8) | if is_light { 0x16 } else { 0x28 };
    (accent_rgb, soft_rgba, glow_rgba)
}

pub fn get_dominant_color(url: &str) -> Option<(u8, u8, u8)> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let norm = normalize_url_for_native(trimmed);
    if let Ok(map) = COLOR_MAP.lock() {
        if let Some(&rgb) = map.get(&norm) {
            return Some(rgb);
        }
    }
    // Extract lazily if cached on disk
    let path = CACHE_MAP.lock().ok()?.get(&norm)?.clone();
    if let Some(rgb) = extract_vibrant_rgb(&path) {
        if let Ok(mut map) = COLOR_MAP.lock() {
            map.insert(norm, rgb);
        }
        return Some(rgb);
    }
    None
}

/// Returns local cached file path if already ready; otherwise kicks off an async background fetch.
pub fn get_or_fetch(url: &str, rt: &tokio::runtime::Handle) -> Option<PathBuf> {
    let trimmed = url.trim();
    if trimmed.is_empty() || !trimmed.starts_with("http") {
        return None;
    }
    let norm = normalize_url_for_native(trimmed);
    if let Ok(map) = CACHE_MAP.lock() {
        if let Some(p) = map.get(&norm) {
            return Some(p.clone());
        }
    }

    let hash = fnv1a64(&norm);
    let path = cache_dir().join(format!("{hash:016x}.jpg"));
    if path.exists() && fs::metadata(&path).is_ok_and(|m| m.len() > 256) {
        if let Ok(mut map) = CACHE_MAP.lock() {
            map.insert(norm, path.clone());
        }
        return Some(path);
    }

    let should_spawn = {
        let mut set = IN_FLIGHT.lock().ok()?;
        set.insert(norm.clone())
    };
    if should_spawn {
        let url_owned = norm.clone();
        let path_owned = path.clone();
        rt.spawn(async move {
            let _permit = ART_SEM.acquire().await;
            let ok = match ART_CLIENT.get(&url_owned).send().await {
                Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                    Ok(bytes) if bytes.len() > 128 => {
                        let tmp = path_owned.with_extension("tmp");
                        if fs::write(&tmp, &bytes).is_ok() {
                            let _ = fs::rename(&tmp, &path_owned);
                            true
                        } else {
                            false
                        }
                    }
                    _ => false,
                },
                _ => false,
            };
            if ok {
                if let Ok(mut map) = CACHE_MAP.lock() {
                    map.insert(url_owned.clone(), path_owned);
                }
                ART_EPOCH.fetch_add(1, Ordering::Relaxed);
            }
            if let Ok(mut set) = IN_FLIGHT.lock() {
                set.remove(&url_owned);
            }
        });
    }
    None
}
