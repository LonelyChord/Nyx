// Fast async disk-backed artwork cache for GPUI `img(PathBuf)` rendering.
// Converts Apple Music `{f}` / `.webp` URLs to `.jpg` for universal zero-cost native decode.

use once_cell::sync::Lazy;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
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
