// Fast async disk-backed artwork cache + mainline-grade HSL jewel accent extractor
// + separate Dark & Light Gaussian-blurred luminous ambient wallpaper generator for Nyx GPUI.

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
static AMBIENT_DARK_MAP: Lazy<Mutex<HashMap<String, (PathBuf, PathBuf)>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));
static AMBIENT_LIGHT_MAP: Lazy<Mutex<HashMap<String, (PathBuf, PathBuf)>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));
static AMBIENT_IN_FLIGHT: Lazy<Mutex<HashSet<String>>> = Lazy::new(|| Mutex::new(HashSet::new()));
static PALETTE_MAP: Lazy<Mutex<HashMap<String, Option<((u8, u8, u8), (u8, u8, u8))>>>> =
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

// ---- Exact Mainline HSL & WCAG Contrast Math (mirrors ui/app.js) ----

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let rf = r as f64 / 255.0;
    let gf = g as f64 / 255.0;
    let bf = b as f64 / 255.0;
    let max_c = rf.max(gf).max(bf);
    let min_c = rf.min(gf).min(bf);
    let l = (max_c + min_c) * 0.5;
    let d = max_c - min_c;
    if d < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max_c - min_c)
    } else {
        d / (max_c + min_c)
    };
    let mut h = if (max_c - rf).abs() < 1e-6 {
        (gf - bf) / d + if gf < bf { 6.0 } else { 0.0 }
    } else if (max_c - gf).abs() < 1e-6 {
        (bf - rf) / d + 2.0
    } else {
        (rf - gf) / d + 4.0
    };
    h /= 6.0;
    (h, s, l)
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
    let hue2rgb = |p: f64, q: f64, mut t: f64| -> f64 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            return p + (q - p) * 6.0 * t;
        }
        if t < 0.5 {
            return q;
        }
        if t < 2.0 / 3.0 {
            return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
        }
        p
    };
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let r = (hue2rgb(p, q, h + 1.0 / 3.0) * 255.0).round().clamp(0.0, 255.0) as u8;
    let g = (hue2rgb(p, q, h) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = (hue2rgb(p, q, h - 1.0 / 3.0) * 255.0).round().clamp(0.0, 255.0) as u8;
    (r, g, b)
}

fn rel_lum(r: u8, g: u8, b: u8) -> f64 {
    let lin = |c: u8| {
        let x = c as f64 / 255.0;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

fn contrast_ratio(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let l1 = rel_lum(a.0, a.1, a.2);
    let l2 = rel_lum(b.0, b.1, b.2);
    (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
}

fn tune_for_contrast(mut rgb: (u8, u8, u8), bg: (u8, u8, u8), min_ratio: f64, lighten: bool) -> (u8, u8, u8) {
    for _ in 0..24 {
        if contrast_ratio(rgb, bg) >= min_ratio {
            break;
        }
        if lighten {
            rgb.0 = ((rgb.0 as f64) + (255.0 - rgb.0 as f64) * 0.14).round().clamp(0.0, 255.0) as u8;
            rgb.1 = ((rgb.1 as f64) + (255.0 - rgb.1 as f64) * 0.14).round().clamp(0.0, 255.0) as u8;
            rgb.2 = ((rgb.2 as f64) + (255.0 - rgb.2 as f64) * 0.14).round().clamp(0.0, 255.0) as u8;
        } else {
            rgb.0 = ((rgb.0 as f64) * 0.86).round().clamp(0.0, 255.0) as u8;
            rgb.1 = ((rgb.1 as f64) * 0.86).round().clamp(0.0, 255.0) as u8;
            rgb.2 = ((rgb.2 as f64) * 0.86).round().clamp(0.0, 255.0) as u8;
        }
    }
    rgb
}

pub fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(clean, 16).ok()?;
    Some((((v >> 16) & 0xff) as u8, ((v >> 8) & 0xff) as u8, (v & 0xff) as u8))
}

/// Exact port of mainline `boostAccentColor` + `applyAccentColor`:
/// Rejects muddy gray (`s < 0.16`), boosts saturation to jewel-like `[0.62, 0.92]`,
/// and returns `(accent_ink_rgb, accent_solid_rgb)` with guaranteed WCAG legibility!
pub fn boost_and_tune_accent(raw: (u8, u8, u8), is_light: bool) -> Option<(u32, u32)> {
    let (h, s, l) = rgb_to_hsl(raw.0, raw.1, raw.2);
    if s < 0.16 {
        return None; // Reject muddy grey/taupe accents -> fall back to signature Nyx Indigo!
    }
    let s_boost = s.clamp(0.62, 0.92);
    let l_boost = if is_light {
        l.clamp(0.34, 0.46)
    } else {
        l.clamp(0.54, 0.66)
    };
    let boosted = hsl_to_rgb(h, s_boost, l_boost);
    let solid = tune_for_contrast(boosted, (255, 255, 255), 4.5, false);
    let ink = if is_light {
        tune_for_contrast(boosted, (238, 241, 248), 4.8, false)
    } else {
        tune_for_contrast(boosted, (26, 28, 38), 4.8, true)
    };
    let ink_u32 = ((ink.0 as u32) << 16) | ((ink.1 as u32) << 8) | (ink.2 as u32);
    let solid_u32 = ((solid.0 as u32) << 16) | ((solid.1 as u32) << 8) | (solid.2 as u32);
    Some((ink_u32, solid_u32))
}

/// Extracts two vibrant jewel hues using a 12-sector HSL Hue Histogram (NEVER averages opposite
/// hues into muddy brown-gray!). Returns `(primary_rgb, secondary_rgb)`.
fn extract_hue_bucket_palette(path: &Path) -> Option<((u8, u8, u8), (u8, u8, u8))> {
    let img = image::open(path).ok()?;
    let small = img.thumbnail(40, 40).to_rgb8();

    let mut buckets: [(f64, f64, f64, f64); 12] = [(0.0, 0.0, 0.0, 0.0); 12]; // (w, r, g, b)

    for px in small.pixels() {
        let (h, s, l) = rgb_to_hsl(px[0], px[1], px[2]);
        if s < 0.24 || l < 0.14 || l > 0.88 {
            continue;
        }
        let sector = ((h * 12.0).floor() as usize).min(11);
        // Strongly reward high-chroma mid-tone pixels
        let l_mid = 1.0 - (l - 0.5).abs() * 1.4;
        let w = (s * s * 4.5) * l_mid.max(0.2);
        buckets[sector].0 += w;
        buckets[sector].1 += px[0] as f64 * w;
        buckets[sector].2 += px[1] as f64 * w;
        buckets[sector].3 += px[2] as f64 * w;
    }

    let mut ranked: Vec<(usize, f64)> = buckets
        .iter()
        .enumerate()
        .filter(|(_, b)| b.0 > 1.5)
        .map(|(i, b)| (i, b.0))
        .collect();
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    let &(best_i, _) = ranked.first()?;
    let b1 = buckets[best_i];
    let p1 = (
        (b1.1 / b1.0).round().clamp(0.0, 255.0) as u8,
        (b1.2 / b1.0).round().clamp(0.0, 255.0) as u8,
        (b1.3 / b1.0).round().clamp(0.0, 255.0) as u8,
    );

    // Pick secondary from a distinct hue sector (>= 2 sectors away) for rich dual-tone orbs
    let p2 = ranked
        .iter()
        .skip(1)
        .find(|&&(sec, _)| {
            let d = sec.abs_diff(best_i);
            d.min(12 - d) >= 2
        })
        .map(|&(sec, _)| {
            let b2 = buckets[sec];
            (
                (b2.1 / b2.0).round().clamp(0.0, 255.0) as u8,
                (b2.2 / b2.0).round().clamp(0.0, 255.0) as u8,
                (b2.3 / b2.0).round().clamp(0.0, 255.0) as u8,
            )
        })
        .unwrap_or_else(|| {
            let (h, s, l) = rgb_to_hsl(p1.0, p1.1, p1.2);
            hsl_to_rgb((h + 0.16) % 1.0, s.max(0.65), l.clamp(0.45, 0.62))
        });

    Some((p1, p2))
}

/// Interleaved Gradient Noise (Jorge Jimenez, 2014) in [0, 1).
#[inline]
fn ign(x: f32, y: f32) -> f32 {
    let v = (52.982_918 * (0.067_110_56 * x + 0.005_837_15 * y).fract()).fract();
    if v < 0.0 { v + 1.0 } else { v }
}

/// Triangular-PDF IGN dithering noise in [-1.0, +1.0] LSB — eliminates 8-bit dark gradient banding.
#[inline]
fn tpdf_ign(x: u32, y: u32, salt: f32) -> f32 {
    let fx = x as f32 + salt;
    let fy = y as f32 + salt * 0.73;
    let r1 = ign(fx, fy);
    let r2 = ign(fx + 5.588_238, fy + 7.123_456);
    (r1 + r2) - 1.0
}

/// Builds 384x384 lossless-PNG dual-current Dark & Light aurora wallpapers with TPDF IGN dithering:
/// - Primary layer (`dst_*_a`): deep jewel-saturated blurred cover + subtle organic vignette + TPDF dither
/// - Secondary current (`dst_*_b`): 180-deg rotated + flipped + shifted chroma current + TPDF dither
///   for smooth counter-drifting living aurora at 240Hz with zero 8-bit banding!
fn build_ambient_variants(
    src: &Path,
    dst_dark_a: &Path,
    dst_dark_b: &Path,
    dst_light_a: &Path,
    dst_light_b: &Path,
) -> bool {
    let Ok(img) = image::open(src) else {
        return false;
    };
    const LOW: u32 = 128;
    const OUT: u32 = 384;

    let base = img
        .resize_exact(LOW, LOW, imageops::FilterType::Triangle)
        .to_rgb8();

    let mut dark_a_low = RgbImage::new(LOW, LOW);
    let mut dark_b_low = RgbImage::new(LOW, LOW);
    let mut light_a_low = RgbImage::new(LOW, LOW);
    let mut light_b_low = RgbImage::new(LOW, LOW);

    for (x, y, px) in base.enumerate_pixels() {
        let r = px[0] as f32;
        let g = px[1] as f32;
        let b = px[2] as f32;
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;

        // Primary Dark: deep obsidian-jewel saturation (AM-Light rich velvet dark tones)
        let sr = (luma + (r - luma) * 2.05).clamp(0.0, 255.0);
        let sg = (luma + (g - luma) * 2.05).clamp(0.0, 255.0);
        let sb = (luma + (b - luma) * 2.05).clamp(0.0, 255.0);
        let dr = (((sr - 128.0) * 1.14 + 128.0) * 0.44).clamp(0.0, 255.0) as u8;
        let dg = (((sg - 128.0) * 1.14 + 128.0) * 0.44).clamp(0.0, 255.0) as u8;
        let db = (((sb - 128.0) * 1.14 + 128.0) * 0.44).clamp(0.0, 255.0) as u8;
        dark_a_low.put_pixel(x, y, Rgb([dr, dg, db]));

        // Secondary Dark current (rotated 180 + slightly lifted vibrant chroma for counter-orbit shimmer)
        let bx = LOW - 1 - x;
        let by = LOW - 1 - y;
        let d2r = (((sr - 128.0) * 1.18 + 128.0) * 0.54).clamp(0.0, 255.0) as u8;
        let d2g = (((sg - 128.0) * 1.18 + 128.0) * 0.54).clamp(0.0, 255.0) as u8;
        let d2b = (((sb - 128.0) * 1.18 + 128.0) * 0.54).clamp(0.0, 255.0) as u8;
        dark_b_low.put_pixel(bx, by, Rgb([d2r, d2g, d2b]));

        // Primary Light: airy luminous pastel
        let lr0 = ((luma + (r - luma) * 1.75) * 1.16).clamp(0.0, 255.0);
        let lg0 = ((luma + (g - luma) * 1.75) * 1.16).clamp(0.0, 255.0);
        let lb0 = ((luma + (b - luma) * 1.75) * 1.16).clamp(0.0, 255.0);
        let lr = (lr0 * 0.44 + 246.0 * 0.56).clamp(0.0, 255.0) as u8;
        let lg = (lg0 * 0.44 + 248.0 * 0.56).clamp(0.0, 255.0) as u8;
        let lb = (lb0 * 0.44 + 254.0 * 0.56).clamp(0.0, 255.0) as u8;
        light_a_low.put_pixel(x, y, Rgb([lr, lg, lb]));
        light_b_low.put_pixel(bx, by, Rgb([lr, lg, lb]));
    }

    let blur_da = imageops::blur(&dark_a_low, 11.5);
    let blur_db = imageops::blur(&dark_b_low, 15.0);
    let blur_la = imageops::blur(&light_a_low, 12.5);
    let blur_lb = imageops::blur(&light_b_low, 15.5);

    let finish_dither = |small: &RgbImage, salt: f32, is_dark: bool, radial_boost: bool| -> RgbImage {
        let mut up = imageops::resize(small, OUT, OUT, imageops::FilterType::CatmullRom);
        let inv_out = 1.0 / (OUT as f32);
        for (x, y, px) in up.enumerate_pixels_mut() {
            let u = (x as f32 + 0.5) * inv_out - 0.5;
            let v = (y as f32 + 0.5) * inv_out - 0.5;
            let r2 = (u * u + v * v).min(0.5);
            // Soft radial depth sculpting + TPDF IGN ±1.0 LSB dithering
            let gain = if is_dark {
                if radial_boost {
                    (1.16 - r2 * 0.72).clamp(0.68, 1.16)
                } else {
                    (1.06 - r2 * 0.34).clamp(0.84, 1.06)
                }
            } else {
                1.0
            };
            let d = tpdf_ign(x, y, salt) * 1.15;
            let nr = (px[0] as f32 * gain + d).round().clamp(0.0, 255.0) as u8;
            let ng = (px[1] as f32 * gain + d).round().clamp(0.0, 255.0) as u8;
            let nb = (px[2] as f32 * gain + d).round().clamp(0.0, 255.0) as u8;
            *px = Rgb([nr, ng, nb]);
        }
        up
    };

    let out_da = finish_dither(&blur_da, 0.0, true, false);
    let out_db = finish_dither(&blur_db, 17.3, true, true);
    let out_la = finish_dither(&blur_la, 31.7, false, false);
    let out_lb = finish_dither(&blur_lb, 47.1, false, true);

    let save_png = |img_buf: &RgbImage, dst: &Path, ext: &str| -> bool {
        let tmp = dst.with_extension(ext);
        img_buf
            .save_with_format(&tmp, image::ImageFormat::Png)
            .is_ok()
            && fs::rename(&tmp, dst).is_ok()
    };

    save_png(&out_da, dst_dark_a, "da4.tmp")
        && save_png(&out_db, dst_dark_b, "db4.tmp")
        && save_png(&out_la, dst_light_a, "la4.tmp")
        && save_png(&out_lb, dst_light_b, "lb4.tmp")
}

pub fn get_palette(url: &str) -> Option<((u8, u8, u8), (u8, u8, u8))> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let norm = normalize_url_for_native(trimmed);
    if let Ok(map) = PALETTE_MAP.lock() {
        if let Some(pal) = map.get(&norm) {
            return *pal;
        }
    }
    let path = CACHE_MAP.lock().ok()?.get(&norm)?.clone();
    let pal = extract_hue_bucket_palette(&path);
    if let Ok(mut map) = PALETTE_MAP.lock() {
        map.insert(norm, pal);
    }
    pal
}

/// Returns `(primary_path, secondary_current_path)` for the 384x384 TPDF-dithered aurora wallpaper.
pub fn get_or_build_ambient_pair(
    url: &str,
    is_light: bool,
    rt: &tokio::runtime::Handle,
) -> Option<(PathBuf, PathBuf)> {
    let trimmed = url.trim();
    if trimmed.is_empty() || !trimmed.starts_with("http") {
        return None;
    }
    let norm = normalize_url_for_native(trimmed);
    let map = if is_light {
        &AMBIENT_LIGHT_MAP
    } else {
        &AMBIENT_DARK_MAP
    };
    if let Ok(g) = map.lock() {
        if let Some(p) = g.get(&norm) {
            return Some(p.clone());
        }
    }

    let hash = fnv1a64(&norm);
    let da = cache_dir().join(format!("{hash:016x}_amb_d4a.png"));
    let db = cache_dir().join(format!("{hash:016x}_amb_d4b.png"));
    let la = cache_dir().join(format!("{hash:016x}_amb_l4a.png"));
    let lb = cache_dir().join(format!("{hash:016x}_amb_l4b.png"));
    let ready = |p: &Path| p.exists() && fs::metadata(p).is_ok_and(|m| m.len() > 256);
    if ready(&da) && ready(&db) && ready(&la) && ready(&lb) {
        if let Ok(mut g) = AMBIENT_DARK_MAP.lock() {
            g.insert(norm.clone(), (da.clone(), db.clone()));
        }
        if let Ok(mut g) = AMBIENT_LIGHT_MAP.lock() {
            g.insert(norm, (la.clone(), lb.clone()));
        }
        return Some(if is_light { (la, lb) } else { (da, db) });
    }

    let src_path = get_or_fetch(&norm, rt)?;
    let should_build = {
        let mut set = AMBIENT_IN_FLIGHT.lock().ok()?;
        set.insert(norm.clone())
    };
    if should_build {
        let norm_owned = norm.clone();
        let da_o = da.clone();
        let db_o = db.clone();
        let la_o = la.clone();
        let lb_o = lb.clone();
        rt.spawn(async move {
            let ok = tokio::task::spawn_blocking(move || {
                build_ambient_variants(&src_path, &da_o, &db_o, &la_o, &lb_o)
            })
            .await
            .unwrap_or(false);
            if ok {
                if let Ok(mut g) = AMBIENT_DARK_MAP.lock() {
                    g.insert(norm_owned.clone(), (da, db));
                }
                if let Ok(mut g) = AMBIENT_LIGHT_MAP.lock() {
                    g.insert(norm_owned.clone(), (la, lb));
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

/// Compatibility helper returning just the primary ambient wallpaper path.
#[allow(dead_code)]
pub fn get_or_build_ambient(url: &str, is_light: bool, rt: &tokio::runtime::Handle) -> Option<PathBuf> {
    get_or_build_ambient_pair(url, is_light, rt).map(|(a, _)| a)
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
