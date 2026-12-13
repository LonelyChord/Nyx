// Native Windows WASAPI Sound Check (Volume Normalization) Engine for AMPLibraryAgent.exe.
// Measures gated track loudness via Core Audio `IAudioMeterInformation` (compensated for user playbar volume)
// and applies smooth, zero-clipping session gain via `ISimpleAudioVolume`, persisting per-track learned gains
// to `%LOCALAPPDATA%\Nyx\sound_check_gains.json` so repeat plays start balanced from beat 1.

use std::collections::HashMap;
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

#[derive(Clone, Debug, Default)]
struct TrackInput {
    track_id: String,
    playing: bool,
    user_vol: f32,
    agent_pid: Option<u32>,
}

static ENABLED: AtomicBool = AtomicBool::new(false);
static STOP_FLAG: AtomicBool = AtomicBool::new(false);
static STARTED: OnceLock<()> = OnceLock::new();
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

fn load_gains() -> HashMap<String, f32> {
    fs::read_to_string(cache_path())
        .ok()
        .and_then(|s| serde_json::from_str::<HashMap<String, f32>>(&s).ok())
        .unwrap_or_default()
}

fn save_gains(map: &HashMap<String, f32>) {
    if let Ok(s) = serde_json::to_string(map) {
        let _ = fs::write(cache_path(), s);
    }
}

pub fn ensure_started() {
    STARTED.get_or_init(|| {
        std::thread::Builder::new()
            .name("nyx-sound-check".to_string())
            .spawn(worker_loop)
            .ok();
    });
}

pub fn set_enabled(on: bool) {
    ensure_started();
    ENABLED.store(on, Ordering::SeqCst);
}

pub fn update_state(track_id: &str, playing: bool, user_vol: f64, agent_pid: Option<u32>) {
    if let Ok(mut g) = input_lock().lock() {
        if g.track_id != track_id {
            g.track_id = track_id.to_string();
        }
        g.playing = playing;
        g.user_vol = (user_vol as f32).clamp(0.0, 1.0);
        g.agent_pid = agent_pid;
    }
}

pub fn shutdown() {
    ENABLED.store(false, Ordering::SeqCst);
    STOP_FLAG.store(true, Ordering::SeqCst);
}

unsafe fn find_agent_session(
    agent_pid: Option<u32>,
) -> Option<(IAudioMeterInformation, ISimpleAudioVolume)> {
    let enumerator: IMMDeviceEnumerator =
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
    let device = enumerator
        .GetDefaultAudioEndpoint(eRender, eMultimedia)
        .ok()?;
    let mgr: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None).ok()?;
    let ses_enum = mgr.GetSessionEnumerator().ok()?;
    let count = ses_enum.GetCount().ok()?;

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
            .is_some_and(|s| s.to_ascii_lowercase().contains("amplibraryagent"));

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

        if !enabled {
            if (applied_gain - 1.0).abs() > 0.005 {
                unsafe {
                    if let Some((_, vol)) = find_agent_session(snap.agent_pid) {
                        let _ = vol.SetMasterVolume(1.0, std::ptr::null());
                    }
                }
                applied_gain = 1.0;
            }
            std::thread::sleep(Duration::from_millis(240));
            continue;
        }

        if !snap.playing || snap.user_vol < 0.02 {
            std::thread::sleep(Duration::from_millis(180));
            continue;
        }

        // Detect track change: apply previously learned gain at beat 1 (zero intro jump!)
        if !snap.track_id.is_empty() && snap.track_id != last_track {
            last_track = snap.track_id.clone();
            gated_sum = 0.0;
            gated_cnt = 0;
            saved_for_track = false;
            if let Some(&learned) = gains.get(&last_track) {
                let target = learned.clamp(MIN_GAIN, MAX_GAIN);
                ema_peak = TARGET_PEAK * (HEADROOM_GAIN / target.max(0.2));
                applied_gain = target;
                unsafe {
                    if let Some((_, vol)) = find_agent_session(snap.agent_pid) {
                        let _ = vol.SetMasterVolume(applied_gain, std::ptr::null());
                    }
                }
            } else {
                ema_peak = TARGET_PEAK;
                applied_gain = HEADROOM_GAIN;
                unsafe {
                    if let Some((_, vol)) = find_agent_session(snap.agent_pid) {
                        let _ = vol.SetMasterVolume(applied_gain, std::ptr::null());
                    }
                }
            }
        }

        // Sample active AMPLibraryAgent audio meter and adjust gently
        unsafe {
            if let Some((meter, vol)) = find_agent_session(snap.agent_pid) {
                if let Ok(raw_peak) = meter.GetPeakValue() {
                    let denom = (snap.user_vol * applied_gain).max(0.05);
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
                        if (next_gain - applied_gain).abs() > 0.004 {
                            applied_gain = next_gain;
                            let _ = vol.SetMasterVolume(applied_gain, std::ptr::null());
                        }
                        if !last_track.is_empty()
                            && ((gated_cnt == 55 && !saved_for_track)
                                || (gated_cnt > 55 && gated_cnt % 90 == 0))
                        {
                            saved_for_track = true;
                            if gains.len() > 2000 {
                                gains.clear();
                            }
                            gains.insert(last_track.clone(), desired);
                            save_gains(&gains);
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
            if let Some((_, vol)) = find_agent_session(snap.agent_pid) {
                let _ = vol.SetMasterVolume(1.0, std::ptr::null());
            }
        }
    }
    unsafe {
        CoUninitialize();
    }
}
