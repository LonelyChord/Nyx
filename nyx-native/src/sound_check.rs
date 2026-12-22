// Native Windows WASAPI Sound Check (Volume Normalization) Engine for AMPLibraryAgent.exe.
// Measures gated track loudness via Core Audio `IAudioMeterInformation` (compensated for user playbar volume)
// and applies smooth, zero-clipping session gain via `ISimpleAudioVolume`, persisting per-track learned gains
// to `%LOCALAPPDATA%\Nyx\sound_check_gains.json` so repeat plays start balanced from beat 1.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use windows::core::Interface;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};

const HEADROOM_GAIN: f32 = 0.78;
const TARGET_PEAK: f32 = 0.34;
const MIN_GAIN: f32 = 0.42;
const MAX_GAIN: f32 = 1.00;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SoundCheckTarget {
    #[default]
    AppleMusic,
    Spotify,
}

#[derive(Clone, Debug, Default)]
struct TrackInput {
    track_id: String,
    playing: bool,
    user_vol: f32,
    agent_pid: Option<u32>,
    target: SoundCheckTarget,
}

static ENABLED: AtomicBool = AtomicBool::new(false);
static STOP_FLAG: AtomicBool = AtomicBool::new(false);
/// Worker thread handle so the engine can be restarted after shutdown()
/// (a OnceLock here made shutdown permanent until app restart).
static WORKER: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);
static INPUT: OnceLock<Mutex<TrackInput>> = OnceLock::new();

fn input_lock() -> &'static Mutex<TrackInput> {
    INPUT.get_or_init(|| Mutex::new(TrackInput::default()))
}

fn cache_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Nyx");
    let _ = fs::create_dir_all(&dir);
    dir.join("sound_check_gains.json")
}

const MAX_GAINS: usize = 2000;

/// Learned gains plus insertion order (oldest first) for bounded eviction.
#[derive(Default)]
struct Gains {
    map: HashMap<String, f32>,
    order: VecDeque<String>,
}

impl Gains {
    fn get(&self, id: &str) -> Option<f32> {
        self.map.get(id).copied()
    }

    fn insert(&mut self, id: String, gain: f32) {
        if id.trim().is_empty() {
            return;
        }
        if self.map.insert(id.clone(), gain).is_none() {
            self.order.push_back(id);
        }
        // Evict oldest entries beyond the cap instead of dropping arbitrary keys.
        while self.map.len() > MAX_GAINS {
            match self.order.pop_front() {
                Some(old) => {
                    self.map.remove(&old);
                }
                None => break,
            }
        }
    }
}

fn load_gains() -> Gains {
    let Ok(raw) = fs::read_to_string(cache_path()) else {
        return Gains::default();
    };
    // Current format: {"gains": {...}, "order": [...]}. Legacy format was a
    // bare {track_id: gain} map; accept both.
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
        if let Some(obj) = v.get("gains").and_then(|g| g.as_object()) {
            let mut gains = Gains::default();
            if let Some(order) = v.get("order").and_then(|o| o.as_array()) {
                for id in order.iter().filter_map(|x| x.as_str()) {
                    if let Some(g) = obj.get(id).and_then(|x| x.as_f64()) {
                        gains.insert(id.to_string(), g as f32);
                    }
                }
            }
            for (id, g) in obj {
                if let Some(g) = g.as_f64() {
                    gains.insert(id.clone(), g as f32);
                }
            }
            return gains;
        }
    }
    let mut gains = Gains::default();
    if let Ok(map) = serde_json::from_str::<HashMap<String, f32>>(&raw) {
        for (id, g) in map {
            gains.insert(id, g);
        }
    }
    gains
}

fn save_gains(gains: &Gains) {
    let payload = serde_json::json!({
        "gains": gains.map,
        "order": gains.order.iter().collect::<Vec<_>>(),
    });
    let Ok(s) = serde_json::to_string(&payload) else {
        return;
    };
    // Atomic write: temp file in the same directory, then rename over the target
    // so a crash mid-write cannot corrupt the learned gains.
    let path = cache_path();
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, s).is_ok() && fs::rename(&tmp, &path).is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

pub fn ensure_started() {
    let Ok(mut slot) = WORKER.lock() else {
        return;
    };
    if let Some(handle) = slot.as_ref() {
        if !handle.is_finished() {
            return;
        }
        // Previous worker exited (shutdown): join it before respawning so the
        // engine can be re-initialized instead of staying dead until restart.
        if let Some(handle) = slot.take() {
            let _ = handle.join();
        }
    }
    STOP_FLAG.store(false, Ordering::SeqCst);
    *slot = std::thread::Builder::new()
        .name("nyx-sound-check".to_string())
        .spawn(worker_loop)
        .ok();
}

pub fn set_enabled(on: bool) {
    ensure_started();
    ENABLED.store(on, Ordering::SeqCst);
}

fn should_apply_update(
    cur: &TrackInput,
    next_playing: bool,
    next_target: SoundCheckTarget,
) -> bool {
    // Never let an idle browsed UI tab steal Sound Check from the platform
    // that is currently playing audio.
    if next_target != cur.target && !next_playing && cur.playing {
        return false;
    }
    true
}

pub fn update_state(
    track_id: &str,
    playing: bool,
    user_vol: f64,
    agent_pid: Option<u32>,
    target: SoundCheckTarget,
) {
    if let Ok(mut g) = input_lock().lock() {
        if !should_apply_update(&g, playing, target) {
            return;
        }
        if g.track_id != track_id {
            g.track_id = track_id.to_string();
        }
        g.playing = playing;
        g.user_vol = (user_vol as f32).clamp(0.0, 1.0);
        g.agent_pid = agent_pid;
        g.target = target;
    }
}

pub fn shutdown() {
    ENABLED.store(false, Ordering::SeqCst);
    STOP_FLAG.store(true, Ordering::SeqCst);
}

unsafe fn find_agent_session(
    agent_pid: Option<u32>,
    target: SoundCheckTarget,
) -> Option<(IAudioMeterInformation, ISimpleAudioVolume)> {
    let enumerator: IMMDeviceEnumerator =
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
    let device = enumerator
        .GetDefaultAudioEndpoint(eRender, eMultimedia)
        .ok()?;
    let mgr: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None).ok()?;
    let ses_enum = mgr.GetSessionEnumerator().ok()?;
    let count = ses_enum.GetCount().ok()?;
    let needle = match target {
        SoundCheckTarget::AppleMusic => "amplibraryagent",
        SoundCheckTarget::Spotify => "soloist",
    };

    let mut fallback: Option<(IAudioMeterInformation, ISimpleAudioVolume)> = None;
    for i in 0..count {
        let Ok(ctrl) = ses_enum.GetSession(i) else {
            continue;
        };
        let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
            continue;
        };
        let pid = ctrl2.GetProcessId().unwrap_or(0);
        if pid == 0 {
            continue;
        }
        let pid_match = agent_pid.is_some_and(|ap| ap == pid);
        let id_match = ctrl2
            .GetSessionInstanceIdentifier()
            .ok()
            .and_then(|p| p.to_string().ok())
            .is_some_and(|s| s.to_ascii_lowercase().contains(needle));

        if pid_match || id_match {
            if let (Ok(meter), Ok(vol)) = (
                ctrl.cast::<IAudioMeterInformation>(),
                ctrl.cast::<ISimpleAudioVolume>(),
            ) {
                if pid_match {
                    return Some((meter, vol));
                }
                if fallback.is_none() {
                    fallback = Some((meter, vol));
                }
            }
        }
    }
    fallback
}

fn worker_loop() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let mut gains = load_gains();
    let mut last_track = String::new();
    let mut last_target = SoundCheckTarget::AppleMusic;
    // Gain that still needs to be pushed to the session (session may not exist
    // yet at track change); applied_gain only ever reflects a successful set.
    let mut pending_gain: Option<f32> = None;
    let mut applied_gain: f32 = 1.0;
    let mut ema_peak: f32 = TARGET_PEAK;
    let mut gated_sum: f32 = 0.0;
    let mut gated_cnt: u32 = 0;
    let mut saved_for_track = false;

    while !STOP_FLAG.load(Ordering::Relaxed) {
        let enabled = ENABLED.load(Ordering::Relaxed);
        let snap = input_lock()
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();

        if snap.target != last_target {
            if !snap.playing {
                std::thread::sleep(Duration::from_millis(180));
                continue;
            }
            if (applied_gain - 1.0).abs() > 0.005 {
                unsafe {
                    if let Some((_, vol)) = find_agent_session(None, last_target) {
                        let _ = vol.SetMasterVolume(1.0, std::ptr::null());
                    }
                }
            }
            last_target = snap.target;
            last_track.clear();
            pending_gain = None;
            applied_gain = 1.0;
            gated_sum = 0.0;
            gated_cnt = 0;
            saved_for_track = false;
        }

        if !enabled {
            pending_gain = None;
            if (applied_gain - 1.0).abs() > 0.005 {
                unsafe {
                    if let Some((_, vol)) = find_agent_session(snap.agent_pid, snap.target) {
                        if vol.SetMasterVolume(1.0, std::ptr::null()).is_ok() {
                            applied_gain = 1.0;
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(240));
            continue;
        }

        if !snap.playing || snap.user_vol < 0.02 {
            std::thread::sleep(Duration::from_millis(180));
            continue;
        }

        // Empty track id: stop learning into the previous track.
        if snap.track_id.trim().is_empty() {
            if !last_track.is_empty() {
                last_track.clear();
                gated_sum = 0.0;
                gated_cnt = 0;
                saved_for_track = false;
                pending_gain = None;
            }
            std::thread::sleep(Duration::from_millis(180));
            continue;
        }

        // Detect track change: apply previously learned gain at beat 1 (zero intro jump!)
        if snap.track_id != last_track {
            last_track = snap.track_id.clone();
            gated_sum = 0.0;
            gated_cnt = 0;
            saved_for_track = false;
            let target = match gains.get(&last_track) {
                Some(learned) => {
                    let target = learned.clamp(MIN_GAIN, MAX_GAIN);
                    ema_peak = TARGET_PEAK * (HEADROOM_GAIN / target.max(0.2));
                    target
                }
                None => {
                    ema_peak = TARGET_PEAK;
                    HEADROOM_GAIN
                }
            };
            // Record as pending; applied_gain updates only after a successful set.
            pending_gain = Some(target);
        }

        if let Some(target) = pending_gain {
            unsafe {
                if let Some((_, vol)) = find_agent_session(snap.agent_pid, snap.target) {
                    if vol.SetMasterVolume(target, std::ptr::null()).is_ok() {
                        applied_gain = target;
                        pending_gain = None;
                    }
                }
            }
        }

        // Sample active audio session meter and adjust gently
        unsafe {
            if let Some((meter, vol)) = find_agent_session(snap.agent_pid, snap.target) {
                if let Ok(raw_peak) = meter.GetPeakValue() {
                    let eff_user_vol = (snap.user_vol * snap.user_vol).clamp(0.02, 1.0);
                    let denom = (eff_user_vol * applied_gain).max(0.03);
                    let true_peak = (raw_peak / denom).clamp(0.0, 2.5);
                    // Gate out silence / ultra-quiet intros so quiet passages aren't artificially boosted
                    if true_peak >= 0.045 {
                        gated_sum += true_peak;
                        gated_cnt = gated_cnt.saturating_add(1);
                        let avg = gated_sum / (gated_cnt as f32);
                        ema_peak = if gated_cnt <= 25 {
                            avg
                        } else {
                            ema_peak * 0.94 + true_peak * 0.06
                        };
                        let desired = (HEADROOM_GAIN * (TARGET_PEAK / ema_peak.max(0.08)))
                            .clamp(MIN_GAIN, MAX_GAIN);
                        let next_gain = applied_gain + (desired - applied_gain) * 0.14;
                        if (next_gain - applied_gain).abs() > 0.004
                            && vol.SetMasterVolume(next_gain, std::ptr::null()).is_ok()
                        {
                            // Only record the gain once it was actually applied.
                            applied_gain = next_gain;
                            pending_gain = None;
                        }
                        if !last_track.trim().is_empty() && gated_cnt >= 55 && !saved_for_track {
                            // Persist the gain actually in effect, not the target.
                            gains.insert(last_track.clone(), applied_gain);
                            save_gains(&gains);
                            // Fresh measurement window: repeat plays / long tracks
                            // re-measure instead of accumulating stale gated stats.
                            gated_sum = 0.0;
                            gated_cnt = 0;
                            saved_for_track = false;
                        }
                    }
                }
            }
        }

        std::thread::sleep(Duration::from_millis(100));
    }

    // Restore 100% session volume on clean exit
    let snap = input_lock()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    if (applied_gain - 1.0).abs() > 0.005 {
        unsafe {
            if let Some((_, vol)) = find_agent_session(snap.agent_pid, snap.target) {
                let _ = vol.SetMasterVolume(1.0, std::ptr::null());
            }
        }
    }
    unsafe {
        CoUninitialize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_gains_json(raw: &str) -> Gains {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) {
            if let Some(obj) = v.get("gains").and_then(|g| g.as_object()) {
                let mut gains = Gains::default();
                if let Some(order) = v.get("order").and_then(|o| o.as_array()) {
                    for id in order.iter().filter_map(|x| x.as_str()) {
                        if let Some(g) = obj.get(id).and_then(|x| x.as_f64()) {
                            gains.insert(id.to_string(), g as f32);
                        }
                    }
                }
                for (id, g) in obj {
                    if let Some(g) = g.as_f64() {
                        gains.insert(id.clone(), g as f32);
                    }
                }
                return gains;
            }
        }
        let mut gains = Gains::default();
        if let Ok(map) = serde_json::from_str::<HashMap<String, f32>>(raw) {
            for (id, g) in map {
                gains.insert(id, g);
            }
        }
        gains
    }

    #[test]
    fn gains_evicts_oldest_fifo_beyond_cap() {
        let mut g = Gains::default();
        for i in 0..(MAX_GAINS + 15) {
            g.insert(format!("t{i}"), 0.75);
        }
        assert_eq!(g.map.len(), MAX_GAINS);
        assert!(g.get("t0").is_none());
        assert!(g.get("t14").is_none());
        assert_eq!(g.get("t15"), Some(0.75));
        assert_eq!(g.get(&format!("t{}", MAX_GAINS + 14)), Some(0.75));
    }

    #[test]
    fn gains_parses_current_and_legacy_formats() {
        let cur = r#"{"gains":{"a":0.6,"b":0.8},"order":["a","b"]}"#;
        let g1 = parse_gains_json(cur);
        assert_eq!(g1.get("a"), Some(0.6));
        assert_eq!(g1.get("b"), Some(0.8));

        let legacy = r#"{"legacy1":0.55}"#;
        let g2 = parse_gains_json(legacy);
        assert_eq!(g2.get("legacy1"), Some(0.55));
    }

    #[test]
    fn idle_tab_switch_does_not_clobber_playing_target() {
        let sp_playing = TrackInput {
            track_id: "sp:abc".to_string(),
            playing: true,
            user_vol: 0.75,
            agent_pid: Some(1234),
            target: SoundCheckTarget::Spotify,
        };
        assert!(!should_apply_update(
            &sp_playing,
            false,
            SoundCheckTarget::AppleMusic
        ));
        assert!(should_apply_update(
            &sp_playing,
            true,
            SoundCheckTarget::AppleMusic
        ));
        assert!(should_apply_update(
            &sp_playing,
            false,
            SoundCheckTarget::Spotify
        ));
        let sp_paused = TrackInput {
            playing: false,
            ..sp_playing
        };
        assert!(should_apply_update(
            &sp_paused,
            false,
            SoundCheckTarget::AppleMusic
        ));
    }
}
