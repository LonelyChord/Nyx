// Fast async disk-backed artwork cache + dual-tone palette extractor + Gaussian-blurred
// luminous ambient wallpaper generator for Nyx GPUI.

use image::{imageops, Rgb, RgbImage};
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
static AMBIENT_MAP: Lazy<Mutex<HashMap<String, PathBuf>>> = Lazy::new(|| Mutex::new(HashMap::new()));
static AMBIENT_IN_FLIGHT: Lazy<Mutex<HashSet<String>>> = Lazy::new(|| Mutex::new(HashSet::new()));
static PALETTE_MAP: Lazy<Mutex<HashMap<String, ((u8, u8, u8), (u8, u8, u8))>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));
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

/// Extracts two harmonious vibrant RGB colors (primary dominant + secondary contrast) from an image.
fn extract_dual_palette(path: &Path) -> Option<((u8, u8, u8), (u8, u8, u8))> {
    let img = image::open(path).ok()?;
    let small = img.thumbnail(36, 36).to_rgb8();
    let (w, h) = small.dimensions();

    // Primary: saturated vibrant average across full cover
    let mut r1 = 0.0f64;
    let mut g1 = 0.0f64;
    let mut b1 = 0.0f64;
    let mut w1 = 0.0f64;

    // Secondary: bias toward lower-right / complementary colorful pixels
    let mut r2 = 0.0f64;
    let mut g2 = 0.0f64;
    let mut b2 = 0.0f64;
    let mut w2 = 0.0f64;

    for y in 0..h {
        for x in 0..w {
            let px = small.get_pixel(x, y);
            let r = px[0] as f64;
            let g = px[1] as f64;
            let b = px[2] as f64;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let sat = if max_c > 1.0 {
                (max_c - min_c) / max_c
            } else {
                0.0
            };
            let luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
            if luma < 0.08 || luma > 0.94 {
                continue;
            }
            let weight = 0.20 + sat * sat * 5.0;
            r1 += r * weight;
            g1 += g * weight;
            b1 += b * weight;
            w1 += weight;

            if x + y > (w + h) / 2 {
                let w_sec = 0.15 + sat * sat * 6.0;
                r2 += r * w_sec;
                g2 += g * w_sec;
                b2 += b * w_sec;
                w2 += w_sec;
            }
        }
    }

    if w1 < 1.0 {
        return None;
    }
    let p1 = (
        (r1 / w1).clamp(0.0, 255.0) as u8,
        (g1 / w1).clamp(0.0, 255.0) as u8,
        (b1 / w1).clamp(0.0, 255.0) as u8,
    );
    let p2 = if w2 >= 1.0 {
        (
            (r2 / w2).clamp(0.0, 255.0) as u8,
            (g2 / w2).clamp(0.0, 255.0) as u8,
            (b2 / w2).clamp(0.0, 255.0) as u8,
        )
    } else {
        // Gentle complementary shift
        (
            ((p1.0 as u16 + 40).min(255)) as u8,
            p1.1,
            ((p1.2 as u16 + 65).min(255)) as u8,
        )
    };
    Some((p1, p2))
}

/// Builds a heavily Gaussian-blurred, saturation-boosted luminous ambient wallpaper (~64x64)
/// that GPUI upscales smoothly across the full window to replicate mainline Nyx's frosted aurora.
fn build_blurred_ambient(src: &Path, dst: &Path) -> bool {
    let Ok(img) = image::open(src) else {
        return false;
    };
    let small = img.resize_exact(64, 64, imageops::FilterType::Triangle).to_rgb8();
    let mut boosted = RgbImage::new(64, 64);
    for (x, y, px) in small.enumerate_pixels() {
        let r = px[0] as f32;
        let g = px[1] as f32;
        let b = px[2] as f32;
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
        // Boost saturation 1.48x so frosted glass surfaces refract rich luminous color
        let sat = 1.48;
        let nr = (luma + (r - luma) * sat).clamp(0.0, 255.0) as u8;
        let ng = (luma + (g - luma) * sat).clamp(0.0, 255.0) as u8;
        let nb = (luma + (b - luma) * sat).clamp(0.0, 255.0) as u8;
        boosted.put_pixel(x, y, Rgb([nr, ng, nb]));
    }
    let blurred = imageops::blur(&boosted, 8.5);
    let tmp = dst.with_extension("amb.tmp");
    if blurred.save_with_format(&tmp, image::ImageFormat::Jpeg).is_ok() {
        let _ = fs::rename(&tmp, dst);
        true
    } else {
        false
    }
}

/// Tunes an RGB accent color so it stays vibrant and legible on Dark or Light glass surfaces.
pub fn tune_accent_for_theme((r, g, b): (u8, u8, u8), is_light: bool) -> (u32, u32, u32) {
    let mut rf = r as f64 / 255.0;
    let mut gf = g as f64 / 255.0;
    let mut bf = b as f64 / 255.0;
    // Slight saturation push so accents never look muddy
    let avg = (rf + gf + bf) / 3.0;
    rf = (avg + (rf - avg) * 1.25).clamp(0.0, 1.0);
    gf = (avg + (gf - avg) * 1.25).clamp(0.0, 1.0);
    bf = (avg + (bf - avg) * 1.25).clamp(0.0, 1.0);

    let luma = 0.2126 * rf + 0.7152 * gf + 0.0722 * bf;

    if is_light {
        if luma > 0.46 {
            let scale = 0.42 / luma.max(0.01);
            rf *= scale;
            gf *= scale;
            bf *= scale;
        }
    } else if luma < 0.56 {
        let lift = (0.60 - luma).clamp(0.0, 0.58);
        rf = (rf + lift * (1.0 - rf)).min(1.0);
        gf = (gf + lift * (1.0 - gf)).min(1.0);
        bf = (bf + lift * (1.0 - bf)).min(1.0);
    }

    let r8 = (rf * 255.0).round().clamp(0.0, 255.0) as u32;
    let g8 = (gf * 255.0).round().clamp(0.0, 255.0) as u32;
    let b8 = (bf * 255.0).round().clamp(0.0, 255.0) as u32;

    let accent_rgb = (r8 << 16) | (g8 << 8) | b8;
    let soft_rgba = (accent_rgb << 8) | if is_light { 0x24 } else { 0x38 };
    let glow_rgba = (accent_rgb << 8) | if is_light { 0x42 } else { 0x6b };
    (accent_rgb, soft_rgba, glow_rgba)
}

pub fn get_palette(url: &str) -> Option<((u8, u8, u8), (u8, u8, u8))> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let norm = normalize_url_for_native(trimmed);
    if let Ok(map) = PALETTE_MAP.lock() {
        if let Some(&pal) = map.get(&norm) {
            return Some(pal);
        }
    }
    let path = CACHE_MAP.lock().ok()?.get(&norm)?.clone();
    if let Some(pal) = extract_dual_palette(&path) {
        if let Ok(mut map) = PALETTE_MAP.lock() {
            map.insert(norm, pal);
        }
        return Some(pal);
    }
    None
}

/// Returns a Gaussian-blurred ambient wallpaper path for `url`, generating it asynchronously if needed.
pub fn get_or_build_ambient(url: &str, rt: &tokio::runtime::Handle) -> Option<PathBuf> {
    let trimmed = url.trim();
    if trimmed.is_empty() || !trimmed.starts_with("http") {
        return None;
    }
    let norm = normalize_url_for_native(trimmed);
    if let Ok(map) = AMBIENT_MAP.lock() {
        if let Some(p) = map.get(&norm) {
            return Some(p.clone());
        }
    }

    let hash = fnv1a64(&norm);
    let amb_path = cache_dir().join(format!("{hash:016x}_amb.jpg"));
    if amb_path.exists() && fs::metadata(&amb_path).is_ok_and(|m| m.len() > 128) {
        if let Ok(mut map) = AMBIENT_MAP.lock() {
            map.insert(norm, amb_path.clone());
        }
        return Some(amb_path);
    }

    // Ensure original artwork is fetched first
    let src_path = get_or_fetch(&norm, rt)?;
    let should_build = {
        let mut set = AMBIENT_IN_FLIGHT.lock().ok()?;
        set.insert(norm.clone())
    };
    if should_build {
        let norm_owned = norm.clone();
        let amb_owned = amb_path.clone();
        rt.spawn(async move {
            let ok = tokio::task::spawn_blocking(move || build_blurred_ambient(&src_path, &amb_owned))
                .await
                .unwrap_or(false);
            if ok {
                if let Ok(mut map) = AMBIENT_MAP.lock() {
                    map.insert(norm_owned.clone(), amb_path);
                }
                ART_EPOCH.fetch_add(1, Ordering::Relaxed);
            }
            if let Ok(mut set) = AMBIENT_IN_FLIGHT.lock() {
                set.remove(&norm_owned);
            }
        });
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
