// Native Windows COM/WinRT playback controller for Microsoft Store Apple Music's
// `AMPLibraryAgent.exe` background service.
//
// Delivers full ALAC / Hi-Res Lossless playback without spawning a hidden Apple Music
// WebView2 or Widevine CDM process.
//
// Protocol definitions and COM proxy/stub design derived from AM Light (MIT License).

#![allow(dead_code)]

use crate::amp_compat::{self, AmpInstallInfo, PlaybackCommandTable};
use crate::bplist::{decode_bplist_hex, empty_dict_hex, encode_bplist_hex, PlistValue};
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, Once, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTrack {
    pub id: String,
    pub catalog_id: String,
    pub kind: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub artwork: String,
    pub artwork_small: String,
    pub bg_color: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio_traits: Vec<String>,
}

impl AgentTrack {
    pub fn effective_catalog_id(&self) -> Option<&str> {
        let c = self.catalog_id.trim();
        if is_numeric_catalog_id(c) {
            return Some(c);
        }
        let id = self.id.trim();
        if is_numeric_catalog_id(id) {
            return Some(id);
        }
        None
    }

    pub fn effective_id(&self) -> &str {
        if let Some(c) = self.effective_catalog_id() {
            c
        } else if !self.id.trim().is_empty() {
            self.id.trim()
        } else {
            self.catalog_id.trim()
        }
    }

    pub fn duration_sec(&self) -> f64 {
        (self.duration_ms as f64) / 1000.0
    }
}

pub fn is_numeric_catalog_id(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t.len() <= 20 && t.bytes().all(|b| b.is_ascii_digit())
}

/// A change to the upcoming part of a play queue. The index is where the row was on
/// screen and `id` names its song, so the edit still lands on the right one when the
/// queue moved on in the meantime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueueEdit {
    /// Removes the upcoming songs at `offsets` (ascending, 0 is the next song), or moves them to
    /// the front. `expected` holds the ids of the upcoming songs that the user saw.
    Batch { expected: Vec<String>, offsets: Vec<usize>, front: bool },
    Remove { index: usize, id: String },
    /// `to` is the song's index after the move.
    Move { from: usize, to: usize, id: String },
}

fn apply_batch(
    queue: &mut Vec<AgentTrack>,
    first_upcoming: usize,
    expected: &[String],
    offsets: &[usize],
    front: bool,
) -> Result<(), String> {
    let upcoming = queue.get(first_upcoming..).unwrap_or_default();
    let unchanged = upcoming.len() >= expected.len()
        && upcoming.iter().zip(expected).all(|(t, id)| t.effective_id() == id);
    let valid = !offsets.is_empty()
        && offsets.windows(2).all(|p| p[0] < p[1])
        && offsets.iter().all(|&i| i < expected.len());
    if !unchanged || !valid {
        return Err("待播清單已變動，請重新選取".into());
    }
    let mut picked: Vec<AgentTrack> =
        offsets.iter().rev().map(|&i| queue.remove(first_upcoming + i)).collect();
    if front {
        picked.reverse();
        queue.splice(first_upcoming..first_upcoming, picked);
    }
    Ok(())
}

/// Applies `edit` to the songs from `first_upcoming` on; earlier ones never change.
pub fn apply_queue_edit(
    queue: &mut Vec<AgentTrack>,
    first_upcoming: usize,
    edit: &QueueEdit,
) -> Result<(), String> {
    if let QueueEdit::Batch { expected, offsets, front } = edit {
        return apply_batch(queue, first_upcoming, expected, offsets, *front);
    }
    let (index, id) = match edit {
        QueueEdit::Batch { .. } => unreachable!(),
        QueueEdit::Remove { index, id } => (*index, id),
        QueueEdit::Move { from, id, .. } => (*from, id),
    };
    let at = (first_upcoming..queue.len())
        .filter(|&i| queue[i].effective_id() == id)
        .min_by_key(|&i| i.abs_diff(index))
        .ok_or_else(|| "待播清單已經變動，請再試一次".to_string())?;
    let track = queue.remove(at);
    if let QueueEdit::Move { to, .. } = edit {
        let to = (to + at).saturating_sub(index).clamp(first_upcoming, queue.len());
        queue.insert(to, track);
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueTrackItem {
    #[serde(flatten)]
    pub track: AgentTrack,
    pub queue_index: usize,
    pub is_current: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativePlaybackSnapshot {
    pub connected: bool,
    pub agent_pid: Option<u32>,
    pub package_version: Option<String>,
    pub playing: bool,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub volume: f64,
    pub shuffle_mode: u8, // 0 = off, 1 = tracks
    pub repeat_mode: u8,  // 0 = off, 1 = one, 2 = all
    pub now_playing: Option<AgentTrack>,
    pub queue: Vec<QueueTrackItem>,
    /// Changes whenever the queue is edited.
    pub queue_rev: u64,
    pub sample_rate: Option<u64>,
    pub bit_depth: Option<u64>,
    pub audio_format: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Default)]
struct SharedState {
    connected: bool,
    agent_pid: Option<u32>,
    install_info: Option<AmpInstallInfo>,
    playing: bool,
    anchor_pos_sec: f64,
    anchor_instant: Option<Instant>,
    duration_sec: f64,
    volume: f64,
    shuffle_mode: u8,
    repeat_mode: u8,
    pqi_id: Option<u64>,
    can_be_positioned: bool,
    scrubber_indeterminate: bool,
    optimistic_pause_until: Option<Instant>,
    optimistic_seek: Option<(f64, Instant)>,
    now_playing: Option<AgentTrack>,
    queue: Vec<AgentTrack>,
    queue_pos: usize,
    queue_rev: u64,
    /// Songs before this index of `queue` have been handed to the engine.
    engine_end: usize,
    /// The engine cannot drop songs, so after an edit it still holds old ones behind the
    /// edited queue. They are caught when it reaches them (see `stale_advance`).
    engine_stale: bool,
    /// The engine picks its own order, so `queue_pos + 1` does not predict the next song.
    engine_shuffled: bool,
    refill_requested: bool,
    /// The edited queue has played to its end.
    finished: bool,
    track_cache: HashMap<String, AgentTrack>,
    sample_rate: Option<u64>,
    bit_depth: Option<u64>,
    audio_format: Option<String>,
    last_error: Option<String>,
}

impl SharedState {
    fn new() -> Self {
        Self {
            volume: 1.0,
            ..Default::default()
        }
    }

    fn current_position_sec(&self) -> f64 {
        let now = Instant::now();
        if let Some((target, until)) = self.optimistic_seek {
            if now < until {
                let mut pos = target;
                if self.playing {
                    if let Some(anc) = self.anchor_instant {
                        pos += now.saturating_duration_since(anc).as_secs_f64();
                    }
                }
                return if self.duration_sec > 0.0 {
                    pos.clamp(0.0, self.duration_sec)
                } else {
                    pos.max(0.0)
                };
            }
        }
        let mut pos = self.anchor_pos_sec;
        if self.playing && !self.scrubber_indeterminate {
            if let Some(anc) = self.anchor_instant {
                pos += now.saturating_duration_since(anc).as_secs_f64();
            }
        }
        if self.duration_sec > 0.0 {
            pos.clamp(0.0, self.duration_sec)
        } else {
            pos.max(0.0)
        }
    }

    fn next_playable(&self, after: usize) -> Option<usize> {
        (after + 1..self.queue.len()).find(|&i| self.queue[i].effective_catalog_id().is_some())
    }

    /// Where playback goes when the engine moved to another item by itself while it holds
    /// songs that are no longer in the queue. `is_new` tells whether a song is that item.
    fn stale_advance(&self, ended: bool, is_new: impl Fn(&AgentTrack) -> bool) -> StaleAdvance {
        let pos = self.queue_pos;
        if (!ended || self.repeat_mode == 1) && self.queue.get(pos).is_some_and(&is_new) {
            return StaleAdvance::Follow(pos);
        }
        match self.next_playable(pos) {
            Some(i) if is_new(&self.queue[i]) => StaleAdvance::Follow(i),
            Some(i) => StaleAdvance::Replay(i),
            None if self.repeat_mode == 2 => StaleAdvance::Replay(0),
            None => StaleAdvance::Finish,
        }
    }

    fn to_snapshot(&self) -> NativePlaybackSnapshot {
        self.snapshot_with_queue(true)
    }

    /// Whether the part of the queue in `prev` is still the one that would be shown.
    fn can_reuse_queue(&self, prev: &NativePlaybackSnapshot) -> bool {
        let start = self.queue_pos.saturating_sub(10);
        let count = self.queue.len().saturating_sub(start).min(100);
        let current =
            (self.now_playing.is_some() && self.queue_pos < self.queue.len()).then_some(self.queue_pos);
        prev.queue_rev == self.queue_rev
            && prev.queue.len() == count
            && prev.queue.first().map(|q| q.queue_index) == (count > 0).then_some(start)
            && prev.queue.iter().find(|q| q.is_current).map(|q| q.queue_index) == current
    }

    fn snapshot_with_queue(&self, include_queue: bool) -> NativePlaybackSnapshot {
        let now = Instant::now();
        let effective_playing = if let Some(until) = self.optimistic_pause_until {
            if now < until {
                false
            } else {
                self.playing
            }
        } else {
            self.playing
        };
        // A window around the current song: whole libraries can be queued.
        let first_shown = self.queue_pos.saturating_sub(10);
        let shown = if include_queue { 100 } else { 0 };
        let queue_items: Vec<QueueTrackItem> = self
            .queue
            .iter()
            .enumerate()
            .skip(first_shown)
            .take(shown)
            .map(|(idx, t)| QueueTrackItem {
                track: t.clone(),
                queue_index: idx,
                is_current: idx == self.queue_pos && self.now_playing.is_some(),
            })
            .collect();

        NativePlaybackSnapshot {
            connected: self.connected,
            agent_pid: self.agent_pid,
            package_version: self
                .install_info
                .as_ref()
                .and_then(|i| i.package_version.clone()),
            playing: effective_playing,
            position_sec: self.current_position_sec(),
            duration_sec: self.duration_sec,
            volume: self.volume,
            shuffle_mode: self.shuffle_mode,
            repeat_mode: self.repeat_mode,
            now_playing: self.now_playing.clone(),
            queue: queue_items,
            queue_rev: self.queue_rev,
            sample_rate: self.sample_rate,
            bit_depth: self.bit_depth,
            audio_format: self.audio_format.clone(),
            last_error: self.last_error.clone(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum StaleAdvance {
    Follow(usize),
    Replay(usize),
    Finish,
}

/// Songs handed to the engine at a time.
const ENGINE_BATCH: usize = 50;

static SHARED: Lazy<RwLock<SharedState>> = Lazy::new(|| RwLock::new(SharedState::new()));
static ACTIVE_STOREFRONT: Lazy<RwLock<String>> = Lazy::new(|| RwLock::new("tw".to_string()));
static STATE_CALLBACK: Lazy<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>> =
    Lazy::new(|| Mutex::new(None));
static DESIRED_SHUFFLE: AtomicBool = AtomicBool::new(false);
static DESIRED_REPEAT: AtomicU8 = AtomicU8::new(0);
static LAST_NOTIFY_MS: AtomicU64 = AtomicU64::new(0);
static BOOT_INSTANT: Lazy<Instant> = Lazy::new(Instant::now);
static AUDIO_QUALITY: Lazy<RwLock<String>> = Lazy::new(|| RwLock::new("hi-res".to_string()));

/// Maps UI slider [0.0, 1.0] to a perceptual amplitude curve for AMPLibraryAgent
/// so volume matches Spotify Soloist's logarithmic taper (50% -> 0.25 = -12 dB,
/// 75% -> ~0.56 = -5 dB, 100% -> 1.0 = 0 dB).
pub fn ui_volume_to_amp_gain(ui_vol: f64) -> f64 {
    let v = ui_vol.clamp(0.0, 1.0);
    v * v
}

pub fn set_initial_volume(vol: f64) {
    let clamped = vol.clamp(0.0, 1.0);
    if let Ok(mut s) = SHARED.write() {
        s.volume = clamped;
    }
}

pub fn set_audio_quality(q: &str) {
    let clean = match q.trim().to_ascii_lowercase().as_str() {
        "aac" | "high" => "aac",
        "lossless" => "lossless",
        "atmos" | "spatial" => "atmos",
        _ => "hi-res",
    };
    if let Ok(mut g) = AUDIO_QUALITY.write() {
        *g = clean.to_string();
    }
}

pub fn get_audio_quality() -> String {
    AUDIO_QUALITY
        .read()
        .map(|s| s.clone())
        .unwrap_or_else(|_| "hi-res".to_string())
}

pub fn set_active_storefront(sf: &str) {
    let clean = sf.trim().to_ascii_lowercase();
    if !clean.is_empty() && clean.chars().all(|c| c.is_ascii_alphanumeric()) {
        if let Ok(mut g) = ACTIVE_STOREFRONT.write() {
            *g = clean;
        }
    }
}

pub fn get_active_storefront() -> String {
    ACTIVE_STOREFRONT
        .read()
        .map(|s| s.clone())
        .unwrap_or_else(|_| "tw".to_string())
}

pub fn set_state_callback(cb: Arc<dyn Fn() + Send + Sync>) {
    if let Ok(mut g) = STATE_CALLBACK.lock() {
        *g = Some(cb);
    }
}

fn notify_ui_state_changed(force: bool) {
    let now_ms = BOOT_INSTANT.elapsed().as_millis() as u64;
    if !force {
        let prev = LAST_NOTIFY_MS.load(Ordering::Relaxed);
        if now_ms.saturating_sub(prev) < 60 {
            return;
        }
    }
    LAST_NOTIFY_MS.store(now_ms, Ordering::Relaxed);
    let cb = STATE_CALLBACK.lock().ok().and_then(|g| g.clone());
    if let Some(f) = cb {
        f();
    }
}

/// Whether the player is connected and whether it reported an error, without copying the queue.
pub fn connection_flags() -> (bool, bool) {
    SHARED.read().map(|s| (s.connected, s.last_error.is_some())).unwrap_or_default()
}

/// The current state, and whether its empty queue stands for the unchanged one in `prev`.
pub fn poll_snapshot(prev: &NativePlaybackSnapshot) -> (NativePlaybackSnapshot, bool) {
    if let Ok(s) = SHARED.read() {
        let reuse = s.can_reuse_queue(prev);
        (s.snapshot_with_queue(!reuse), reuse)
    } else {
        (SharedState::new().to_snapshot(), false)
    }
}

pub fn get_snapshot() -> NativePlaybackSnapshot {
    SHARED
        .read()
        .map(|s| s.to_snapshot())
        .unwrap_or_else(|_| SharedState::new().to_snapshot())
}

pub fn repeat_mode_to_amp_str(mode: u8) -> &'static str {
    match mode {
        1 => "one",
        2 => "all",
        _ => "off",
    }
}

fn shuffle_slice<T>(slice: &mut [T]) {
    if slice.len() <= 1 {
        return;
    }
    let mut seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    if seed == 0 {
        seed = 0xDEAD_BEEF_CAFE_BABE;
    }
    for i in (1..slice.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let j = (seed as usize) % (i + 1);
        slice.swap(i, j);
    }
}

enum WorkerCommand {
    Connect {
        reply: Sender<Result<(), String>>,
    },
    PlayTracks {
        tracks: Vec<AgentTrack>,
        start_index: usize,
        shuffle: bool,
        start_playing: bool,
        reply: Sender<Result<(), String>>,
    },
    PlayQueueIndex {
        index: usize,
        reply: Sender<Result<(), String>>,
    },
    QueueTrack {
        track: AgentTrack,
        play_next: bool,
        reply: Sender<Result<(), String>>,
    },
    EditQueue {
        edit: QueueEdit,
        reply: Sender<Result<(), String>>,
    },
    /// Hands the engine the next batch of a long queue.
    ExtendQueue,
    /// The edited queue is over; keep the engine from playing its leftovers.
    FinishQueue,
    Control {
        action: String,
        value: Option<f64>,
        reply: Sender<Result<(), String>>,
    },
    Disconnect {
        reply: Sender<()>,
    },
}

#[cfg(target_os = "windows")]
mod win_com {
    use super::*;
    use std::ffi::c_void;
    use std::fs;
    use std::mem::{size_of, zeroed};
    use std::ptr::null_mut;

    const AMP_PROXY_DLL_BYTES: &[u8] = include_bytes!("../../assets/amp_proxy.dll");
    const AMP_COM_MANIFEST_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="Nyx.AmpProxy" version="1.0.0.0" processorArchitecture="amd64" />
  <file name="amp_proxy.dll">
    <comClass clsid="{F707A913-E0CE-4FD4-BCE3-425DD153285B}" threadingModel="Both" />
  </file>
  <comInterfaceExternalProxyStub name="IAMPLibrary" iid="{F707A913-E0CE-4FD4-BCE3-425DD153285B}" proxyStubClsid32="{F707A913-E0CE-4FD4-BCE3-425DD153285B}" />
  <comInterfaceExternalProxyStub name="IAMPMusicLibrary" iid="{68E7097C-F969-4006-AAC3-95115F0ED1C4}" proxyStubClsid32="{F707A913-E0CE-4FD4-BCE3-425DD153285B}" />
  <comInterfaceExternalProxyStub name="IPlaybackEventDelegate" iid="{F0E209BE-7FB1-5E1E-9879-B622AE7CCA41}" proxyStubClsid32="{F707A913-E0CE-4FD4-BCE3-425DD153285B}" />
  <comInterfaceExternalProxyStub name="IPlaybackEventWithCallbackDelegate" iid="{C153DB3C-A412-5A70-A8F9-55EF31878EE3}" proxyStubClsid32="{F707A913-E0CE-4FD4-BCE3-425DD153285B}" />
  <comInterfaceExternalProxyStub name="IStoreServicesUIEventDelegate" iid="{5B4F4F5D-5672-51F2-82DA-CD4C1BBFB42A}" proxyStubClsid32="{F707A913-E0CE-4FD4-BCE3-425DD153285B}" />
  <comInterfaceExternalProxyStub name="IActvityStateEventDelegate" iid="{0A180672-967F-5B4E-9D67-8146D1200522}" proxyStubClsid32="{F707A913-E0CE-4FD4-BCE3-425DD153285B}" />
  <comInterfaceExternalProxyStub name="IBusyChangedEventDelegate" iid="{6F89C3B3-0C25-50C5-BECA-3D5086210E34}" proxyStubClsid32="{F707A913-E0CE-4FD4-BCE3-425DD153285B}" />
  <comInterfaceExternalProxyStub name="ICloudLibraryEventDelegate" iid="{C4C9DE7B-DE44-59DB-9805-54686C6DC298}" proxyStubClsid32="{F707A913-E0CE-4FD4-BCE3-425DD153285B}" />
  <comInterfaceExternalProxyStub name="IDeviceEventDelegate" iid="{897B3128-5D81-4BD0-8A53-7BB9EED8346A}" proxyStubClsid32="{F707A913-E0CE-4FD4-BCE3-425DD153285B}" />
  <comInterfaceExternalProxyStub name="IFetchInvalidationEventDelegate" iid="{E9AE66D5-042E-5058-BEAA-1355425C739A}" proxyStubClsid32="{F707A913-E0CE-4FD4-BCE3-425DD153285B}" />
  <comInterfaceExternalProxyStub name="ILibraryEventDelegate" iid="{7923015C-75C0-5732-86CC-AB09C471A674}" proxyStubClsid32="{F707A913-E0CE-4FD4-BCE3-425DD153285B}" />
  <comInterfaceExternalProxyStub name="ILibraryRevisionChangedEventDelegate" iid="{E4712EB5-60A2-513D-B6E9-71C0ED973E52}" proxyStubClsid32="{F707A913-E0CE-4FD4-BCE3-425DD153285B}" />
</assembly>"#;

    #[repr(C)]
    struct ActCtxW {
        cb_size: u32,
        dw_flags: u32,
        lp_source: *const u16,
        w_processor_architecture: u16,
        w_lang_id: u16,
        lp_assembly_directory: *const u16,
        lp_resource_name: *const u16,
        lp_application_name: *const u16,
        h_module: HANDLE,
    }

    type HRESULT = i32;
    type ULONG = u32;
    type HSTRING = *mut c_void;
    type HANDLE = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct GUID {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const IID_IUNKNOWN: GUID = GUID {
        data1: 0x0000_0000,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IASYNC_INFO: GUID = GUID {
        data1: 0x0000_0036,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const CLSID_AMP_MUSIC_LIBRARY: GUID = GUID {
        data1: 0x68E7_097C,
        data2: 0xF969,
        data3: 0x4006,
        data4: [0xAA, 0xC3, 0x95, 0x11, 0x5F, 0x0E, 0xD1, 0xC4],
    };
    const IID_IAMP_LIBRARY: GUID = GUID {
        data1: 0xF707_A913,
        data2: 0xE0CE,
        data3: 0x4FD4,
        data4: [0xBC, 0xE3, 0x42, 0x5D, 0xD1, 0x53, 0x28, 0x5B],
    };
    const IID_IPLAYBACK_EVENT_DELEGATE: GUID = GUID {
        data1: 0xF0E2_09BE,
        data2: 0x7FB1,
        data3: 0x5E1E,
        data4: [0x98, 0x79, 0xB6, 0x22, 0xAE, 0x7C, 0xCA, 0x41],
    };
    const IID_IPLAYBACK_EVENT_CB_DELEGATE: GUID = GUID {
        data1: 0xC153_DB3C,
        data2: 0xA412,
        data3: 0x5A70,
        data4: [0xA8, 0xF9, 0x55, 0xEF, 0x31, 0x87, 0x8E, 0xE3],
    };

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct EventRegistrationToken {
        value: i64,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct RegisterClientResult {
        client_id: u32,
        persistent_machine_id: u64,
        status: i32,
    }

    #[repr(C)]
    struct IAMPLibrary {
        lp_vtbl: *const IAMPLibraryVtbl,
    }

    #[repr(C)]
    struct IAMPLibraryVtbl {
        // IUnknown
        query_interface: unsafe extern "system" fn(*mut IAMPLibrary, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut IAMPLibrary) -> ULONG,
        release: unsafe extern "system" fn(*mut IAMPLibrary) -> ULONG,
        // IInspectable
        get_iids: unsafe extern "system" fn(*mut IAMPLibrary, *mut ULONG, *mut *mut GUID) -> HRESULT,
        get_runtime_class_name: unsafe extern "system" fn(*mut IAMPLibrary, *mut HSTRING) -> HRESULT,
        get_trust_level: unsafe extern "system" fn(*mut IAMPLibrary, *mut i32) -> HRESULT,
        // IAMPLibrary
        get_version: unsafe extern "system" fn(*mut IAMPLibrary, *mut HSTRING) -> HRESULT,
        get_server_info: unsafe extern "system" fn(*mut IAMPLibrary, *mut HSTRING) -> HRESULT,
        get_state: unsafe extern "system" fn(*mut IAMPLibrary, *mut i32) -> HRESULT,
        setup: unsafe extern "system" fn(*mut IAMPLibrary, u32, *mut u32, *mut i32) -> HRESULT,
        cleanup: unsafe extern "system" fn(*mut IAMPLibrary, u32, *mut i32) -> HRESULT,
        media_app_starting: unsafe extern "system" fn(*mut IAMPLibrary, i32, *mut HSTRING) -> HRESULT,
        media_app_quitting: unsafe extern "system" fn(*mut IAMPLibrary, *mut i32) -> HRESULT,
        media_app_get_library_info_async: unsafe extern "system" fn(*mut IAMPLibrary, *mut *mut c_void) -> HRESULT,
        media_app_open_library_async: unsafe extern "system" fn(*mut IAMPLibrary, *mut *mut c_void) -> HRESULT,
        media_app_set_library_location_async: unsafe extern "system" fn(*mut IAMPLibrary, HSTRING, *mut *mut c_void) -> HRESULT,
        media_app_exec_fetch_request_async: unsafe extern "system" fn(*mut IAMPLibrary, HSTRING, *mut *mut c_void) -> HRESULT,
        media_app_release_fetch_request_write_stream: unsafe extern "system" fn(*mut IAMPLibrary, u64, u64, *mut i32) -> HRESULT,
        media_app_close_fetch_request: unsafe extern "system" fn(*mut IAMPLibrary, u64, u64, *mut i32) -> HRESULT,
        media_app_exec_agent_command_async: unsafe extern "system" fn(*mut IAMPLibrary, HSTRING, *mut *mut c_void) -> HRESULT,
        get_client_id: unsafe extern "system" fn(*mut IAMPLibrary, *mut u32) -> HRESULT,
        get_media_domains_opened: unsafe extern "system" fn(*mut IAMPLibrary, *mut u8) -> HRESULT,
        get_server_protocol_version: unsafe extern "system" fn(*mut IAMPLibrary, *mut HSTRING) -> HRESULT,
        register_library_client: unsafe extern "system" fn(*mut IAMPLibrary, HSTRING, u32, *mut RegisterClientResult) -> HRESULT,
        get_domain_info_async: unsafe extern "system" fn(*mut IAMPLibrary, u32, u32, HSTRING, *mut *mut c_void) -> HRESULT,
        open_domains_async: unsafe extern "system" fn(*mut IAMPLibrary, u32, u32, HSTRING, *mut *mut c_void) -> HRESULT,
        close_domains_for_client_id: unsafe extern "system" fn(*mut IAMPLibrary, u32, *mut i32) -> HRESULT,
        send_db_changes_to_library_async: unsafe extern "system" fn(*mut IAMPLibrary, u32, HSTRING, *mut *mut c_void) -> HRESULT,
        fetch_library_from_revision_async: unsafe extern "system" fn(*mut IAMPLibrary, u32, u32, u8, *mut *mut c_void) -> HRESULT,
        save_agent_log_to_file_async: unsafe extern "system" fn(*mut IAMPLibrary, HSTRING, HSTRING, *mut *mut c_void) -> HRESULT,
        add_playback_event_handler: unsafe extern "system" fn(*mut IAMPLibrary, *mut c_void, *mut EventRegistrationToken) -> HRESULT,
        remove_playback_event_handler: unsafe extern "system" fn(*mut IAMPLibrary, EventRegistrationToken) -> HRESULT,
        add_playback_event_with_callback_handler: unsafe extern "system" fn(*mut IAMPLibrary, *mut c_void, *mut EventRegistrationToken) -> HRESULT,
        remove_playback_event_with_callback_handler: unsafe extern "system" fn(*mut IAMPLibrary, EventRegistrationToken) -> HRESULT,
        playback_event_response: unsafe extern "system" fn(*mut IAMPLibrary, u32, HSTRING) -> HRESULT,
    }

    #[repr(C)]
    struct PROCESSENTRY32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> HRESULT;
        fn CoUninitialize();
        fn CoInitializeSecurity(
            p_sec_desc: *mut c_void,
            c_auth_svc: i32,
            as_auth_svc: *mut c_void,
            p_reserved1: *mut c_void,
            dw_authn_level: u32,
            dw_imp_level: u32,
            p_auth_list: *mut c_void,
            dw_capabilities: u32,
            p_reserved3: *mut c_void,
        ) -> HRESULT;
        fn CoCreateInstance(
            rclsid: *const GUID,
            p_unk_outer: *mut c_void,
            dw_cls_context: u32,
            riid: *const GUID,
            ppv: *mut *mut c_void,
        ) -> HRESULT;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const u8) -> HANDLE;
        fn GetProcAddress(h_module: HANDLE, lp_proc_name: *const u8) -> *mut c_void;
        fn GetCurrentProcessId() -> u32;
        fn CloseHandle(h_object: HANDLE) -> i32;
        fn OpenFileMappingA(dw_desired_access: u32, b_inherit_handle: i32, lp_name: *const u8) -> HANDLE;
        fn MapViewOfFile(
            h_file_mapping_object: HANDLE,
            dw_desired_access: u32,
            dw_file_offset_high: u32,
            dw_file_offset_low: u32,
            dw_number_of_bytes_to_map: usize,
        ) -> *const c_void;
        fn UnmapViewOfFile(lp_base_address: *const c_void) -> i32;
        fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> HANDLE;
        fn Process32FirstW(h_snapshot: HANDLE, lppe: *mut PROCESSENTRY32W) -> i32;
        fn Process32NextW(h_snapshot: HANDLE, lppe: *mut PROCESSENTRY32W) -> i32;
        fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> HANDLE;
        fn TerminateProcess(h_process: HANDLE, u_exit_code: u32) -> i32;
        fn CreateActCtxW(p_act_ctx: *const ActCtxW) -> HANDLE;
        fn ActivateActCtx(h_act_ctx: HANDLE, lp_cookie: *mut usize) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(lp_enum_func: unsafe extern "system" fn(*mut c_void, isize) -> i32, l_param: isize) -> i32;
        fn GetWindowThreadProcessId(h_wnd: *mut c_void, lpdw_process_id: *mut u32) -> u32;
        fn PostMessageW(h_wnd: *mut c_void, msg: u32, w_param: usize, l_param: isize) -> i32;
    }

    struct ComGuard {
        should_uninit: bool,
    }

    impl ComGuard {
        unsafe fn init_mta() -> Self {
            let hr = CoInitializeEx(null_mut(), 0); // COINIT_MULTITHREADED
            Self {
                should_uninit: hr == 0 || hr == 1,
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    static COM_SEC_ONCE: Once = Once::new();
    static COM_SEC_HR: AtomicI32 = AtomicI32::new(i32::MIN);

    pub fn init_process_com_security() -> i32 {
        unsafe {
            COM_SEC_ONCE.call_once(|| {
                let mut hr = CoInitializeSecurity(
                    null_mut(),
                    -1,
                    null_mut(),
                    null_mut(),
                    1, // RPC_C_AUTHN_LEVEL_NONE
                    2, // RPC_C_IMP_LEVEL_IDENTIFY
                    null_mut(),
                    0,
                    null_mut(),
                );
                if hr == 0x8004_01F0u32 as i32 {
                    let _g = ComGuard::init_mta();
                    hr = CoInitializeSecurity(
                        null_mut(),
                        -1,
                        null_mut(),
                        null_mut(),
                        1,
                        2,
                        null_mut(),
                        0,
                        null_mut(),
                    );
                }
                if hr == 0x8001_0119u32 as i32 {
                    hr = 0;
                }
                COM_SEC_HR.store(hr, Ordering::Release);
            });
            COM_SEC_HR.load(Ordering::Acquire)
        }
    }

    fn ensure_amp_proxy_dll() -> Result<std::path::PathBuf, String> {
        let mut candidates = Vec::new();
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(dir) = exe_path.parent() {
                candidates.push(dir.join("amp_proxy.dll"));
            }
        }
        candidates.push(std::env::temp_dir().join("nyx_amp_proxy.dll"));

        for dll_path in &candidates {
            let needs_write = match fs::metadata(dll_path) {
                Ok(m) => m.len() != AMP_PROXY_DLL_BYTES.len() as u64,
                Err(_) => true,
            };
            if !needs_write || fs::write(dll_path, AMP_PROXY_DLL_BYTES).is_ok() {
                if dll_path.exists() {
                    if let Some(dir) = dll_path.parent() {
                        let manifest_path = dir.join("nyx_amp_com.manifest");
                        let _ = fs::write(&manifest_path, AMP_COM_MANIFEST_XML);
                        unsafe {
                            let mut src_w: Vec<u16> =
                                manifest_path.to_string_lossy().encode_utf16().collect();
                            src_w.push(0);
                            let mut dir_w: Vec<u16> =
                                dir.to_string_lossy().encode_utf16().collect();
                            dir_w.push(0);
                            let act = ActCtxW {
                                cb_size: size_of::<ActCtxW>() as u32,
                                dw_flags: 0x004, // ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID
                                lp_source: src_w.as_ptr(),
                                w_processor_architecture: 0,
                                w_lang_id: 0,
                                lp_assembly_directory: dir_w.as_ptr(),
                                lp_resource_name: std::ptr::null(),
                                lp_application_name: std::ptr::null(),
                                h_module: null_mut(),
                            };
                            let h = CreateActCtxW(&act);
                            if !h.is_null() && (h as isize) != -1 {
                                let mut cookie: usize = 0;
                                let _ = ActivateActCtx(h, &mut cookie);
                            }
                        }
                    }
                    return Ok(dll_path.clone());
                }
            }
        }
        Err("無法釋放 amp_proxy.dll".to_string())
    }

    type FnWinCreateString = unsafe extern "system" fn(*const u16, u32, *mut HSTRING) -> HRESULT;
    type FnWinDeleteString = unsafe extern "system" fn(HSTRING) -> HRESULT;
    type FnWinGetStringRawBuffer = unsafe extern "system" fn(HSTRING, *mut u32) -> *const u16;

    struct CombaseFns {
        create_string: FnWinCreateString,
        delete_string: FnWinDeleteString,
        get_raw_buffer: FnWinGetStringRawBuffer,
    }

    static COMBASE: Lazy<CombaseFns> = Lazy::new(|| unsafe {
        let h = LoadLibraryA(b"combase.dll\0".as_ptr());
        assert!(!h.is_null(), "failed to load combase.dll");
        let p_create = GetProcAddress(h, b"WindowsCreateString\0".as_ptr());
        let p_delete = GetProcAddress(h, b"WindowsDeleteString\0".as_ptr());
        let p_buf = GetProcAddress(h, b"WindowsGetStringRawBuffer\0".as_ptr());
        assert!(!p_create.is_null() && !p_delete.is_null() && !p_buf.is_null());
        CombaseFns {
            create_string: std::mem::transmute(p_create),
            delete_string: std::mem::transmute(p_delete),
            get_raw_buffer: std::mem::transmute(p_buf),
        }
    });

    #[allow(non_snake_case)]
    unsafe fn WindowsCreateString(source: *const u16, len: u32, out: *mut HSTRING) -> HRESULT {
        (COMBASE.create_string)(source, len, out)
    }

    #[allow(non_snake_case)]
    unsafe fn WindowsDeleteString(s: HSTRING) -> HRESULT {
        (COMBASE.delete_string)(s)
    }

    #[allow(non_snake_case)]
    unsafe fn WindowsGetStringRawBuffer(s: HSTRING, len: *mut u32) -> *const u16 {
        (COMBASE.get_raw_buffer)(s, len)
    }

    unsafe fn rust_to_hstring(s: &str) -> Result<HSTRING, String> {
        let wide: Vec<u16> = s.encode_utf16().collect();
        let mut h: HSTRING = null_mut();
        let hr = WindowsCreateString(wide.as_ptr(), wide.len() as u32, &mut h);
        if hr < 0 {
            Err(format!("WindowsCreateString 失敗: 0x{:08X}", hr as u32))
        } else {
            Ok(h)
        }
    }

    unsafe fn hstring_to_rust(h: HSTRING) -> String {
        if h.is_null() {
            return String::new();
        }
        let mut len: u32 = 0;
        let ptr = WindowsGetStringRawBuffer(h, &mut len);
        if ptr.is_null() || len == 0 {
            return String::new();
        }
        let slice = std::slice::from_raw_parts(ptr, len as usize);
        String::from_utf16_lossy(slice)
    }

    unsafe fn await_async_hstring(op: *mut c_void, timeout_ms: u64) -> Result<String, String> {
        if op.is_null() {
            return Err("IAsyncOperation_HSTRING 為空".to_string());
        }
        let unk_vtbl = *(op
            as *const *const unsafe extern "system" fn(
                *mut c_void,
                *const GUID,
                *mut *mut c_void,
            ) -> HRESULT);
        let qi_fn = *unk_vtbl;
        let release_fn: unsafe extern "system" fn(*mut c_void) -> ULONG =
            std::mem::transmute(*(unk_vtbl.add(2)));

        let mut async_info: *mut c_void = null_mut();
        let hr = qi_fn(op, &IID_IASYNC_INFO, &mut async_info);
        if hr < 0 || async_info.is_null() {
            release_fn(op);
            return Err(format!("QueryInterface(IAsyncInfo) 失敗: 0x{:08X}", hr as u32));
        }

        let ai_vtbl = *(async_info as *const *const *const c_void);
        let get_status_fn: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT =
            std::mem::transmute(*(ai_vtbl.add(7)));
        let close_fn: unsafe extern "system" fn(*mut c_void) -> HRESULT =
            std::mem::transmute(*(ai_vtbl.add(10)));
        let ai_release_fn: unsafe extern "system" fn(*mut c_void) -> ULONG =
            std::mem::transmute(*(ai_vtbl.add(2)));

        let start = Instant::now();
        let mut status: i32 = 0;
        loop {
            let s_hr = get_status_fn(async_info, &mut status);
            if s_hr < 0 || status != 0 {
                break;
            }
            if start.elapsed() > Duration::from_millis(timeout_ms) {
                let _ = close_fn(async_info);
                ai_release_fn(async_info);
                release_fn(op);
                return Err("等待 AMPLibraryAgent 非同步回應逾時".to_string());
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        let mut output = String::new();
        if status == 1 {
            let op_vtbl = *(op as *const *const *const c_void);
            let get_results_fn: unsafe extern "system" fn(*mut c_void, *mut HSTRING) -> HRESULT =
                std::mem::transmute(*(op_vtbl.add(8)));
            let mut h_res: HSTRING = null_mut();
            let r_hr = get_results_fn(op, &mut h_res);
            if r_hr >= 0 && !h_res.is_null() {
                output = hstring_to_rust(h_res);
                let _ = WindowsDeleteString(h_res);
            }
        }

        let _ = close_fn(async_info);
        ai_release_fn(async_info);
        release_fn(op);

        if status == 1 {
            Ok(output)
        } else {
            Err(format!("AMPLibraryAgent 非同步命令異常: status={status}"))
        }
    }

    pub fn list_matching_pids(exe_name_lower: &str) -> Vec<u32> {
        let mut out = Vec::new();
        let target = exe_name_lower.to_ascii_lowercase();
        unsafe {
            let snap = CreateToolhelp32Snapshot(0x0000_0002 /* TH32CS_SNAPPROCESS */, 0);
            if snap.is_null() || (snap as isize) == -1 {
                return out;
            }
            let mut pe: PROCESSENTRY32W = zeroed();
            pe.dw_size = size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut pe) != 0 {
                loop {
                    let len = pe
                        .sz_exe_file
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(pe.sz_exe_file.len());
                    let name = String::from_utf16_lossy(&pe.sz_exe_file[..len]).to_ascii_lowercase();
                    if name == target {
                        out.push(pe.th32_process_id);
                    }
                    if Process32NextW(snap, &mut pe) == 0 {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        out
    }

    unsafe extern "system" fn close_window_for_pid_proc(hwnd: *mut c_void, lparam: isize) -> i32 {
        let target_pid = lparam as u32;
        let mut wnd_pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut wnd_pid);
        if wnd_pid == target_pid {
            let _ = PostMessageW(hwnd, 0x0010 /* WM_CLOSE */, 0, 0);
        }
        1
    }

    pub fn close_apple_music_frontend_if_running() {
        let pids = list_matching_pids("applemusic.exe");
        if pids.is_empty() {
            return;
        }
        unsafe {
            for &pid in &pids {
                let _ = EnumWindows(close_window_for_pid_proc, pid as isize);
            }
        }
        std::thread::sleep(Duration::from_millis(260));
        let remaining = list_matching_pids("applemusic.exe");
        unsafe {
            for pid in remaining {
                let h = OpenProcess(0x0001 /* PROCESS_TERMINATE */, 0, pid);
                if !h.is_null() {
                    let _ = TerminateProcess(h, 0);
                    let _ = CloseHandle(h);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(160));
    }

    // ---- COM Playback Event Delegates ----

    #[repr(C)]
    struct PlaybackDelegateVtbl {
        query_interface: unsafe extern "system" fn(*mut PlaybackDelegateObj, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut PlaybackDelegateObj) -> ULONG,
        release: unsafe extern "system" fn(*mut PlaybackDelegateObj) -> ULONG,
        invoke: unsafe extern "system" fn(*mut PlaybackDelegateObj, u32, HSTRING) -> HRESULT,
    }

    #[repr(C)]
    struct PlaybackDelegateObj {
        lp_vtbl: *const PlaybackDelegateVtbl,
        ref_count: AtomicI32,
    }

    unsafe impl Sync for PlaybackDelegateObj {}

    unsafe extern "system" fn pb_qi(
        this: *mut PlaybackDelegateObj,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> HRESULT {
        if ppv.is_null() || riid.is_null() {
            return -2147467261i32; // E_POINTER
        }
        let iid = *riid;
        // Reject IID_IAgileObject so AMPLibraryAgent wraps our out-of-proc proxy via RoGetAgileReference.
        if iid == IID_IUNKNOWN || iid == IID_IPLAYBACK_EVENT_DELEGATE {
            *ppv = this as *mut c_void;
            (*this).ref_count.fetch_add(1, Ordering::Relaxed);
            0
        } else {
            *ppv = null_mut();
            -2147467262i32 // E_NOINTERFACE
        }
    }

    unsafe extern "system" fn pb_add_ref(this: *mut PlaybackDelegateObj) -> ULONG {
        ((*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1) as ULONG
    }

    unsafe extern "system" fn pb_release(this: *mut PlaybackDelegateObj) -> ULONG {
        ((*this).ref_count.fetch_sub(1, Ordering::Relaxed) - 1).max(1) as ULONG
    }

    unsafe extern "system" fn pb_invoke(
        _this: *mut PlaybackDelegateObj,
        _message: u32,
        params_dict: HSTRING,
    ) -> HRESULT {
        let hex = hstring_to_rust(params_dict);
        if let Ok(plist) = decode_bplist_hex(&hex) {
            handle_playback_event(&plist);
        }
        0
    }

    static PB_VTBL: PlaybackDelegateVtbl = PlaybackDelegateVtbl {
        query_interface: pb_qi,
        add_ref: pb_add_ref,
        release: pb_release,
        invoke: pb_invoke,
    };

    static mut PB_DELEGATE: PlaybackDelegateObj = PlaybackDelegateObj {
        lp_vtbl: &PB_VTBL,
        ref_count: AtomicI32::new(1),
    };

    #[repr(C)]
    struct PlaybackCbDelegateVtbl {
        query_interface: unsafe extern "system" fn(*mut PlaybackCbDelegateObj, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut PlaybackCbDelegateObj) -> ULONG,
        release: unsafe extern "system" fn(*mut PlaybackCbDelegateObj) -> ULONG,
        invoke: unsafe extern "system" fn(*mut PlaybackCbDelegateObj, u32, u32, HSTRING) -> HRESULT,
    }

    #[repr(C)]
    struct PlaybackCbDelegateObj {
        lp_vtbl: *const PlaybackCbDelegateVtbl,
        ref_count: AtomicI32,
    }

    unsafe impl Sync for PlaybackCbDelegateObj {}

    static ACTIVE_LIB_LOCK: Lazy<Mutex<usize>> = Lazy::new(|| Mutex::new(0));

    fn set_active_lib_ptr(lib: *mut IAMPLibrary) {
        if let Ok(mut g) = ACTIVE_LIB_LOCK.lock() {
            *g = lib as usize;
        }
    }

    fn clear_active_lib_ptr(lib: *mut IAMPLibrary) {
        if let Ok(mut g) = ACTIVE_LIB_LOCK.lock() {
            if lib.is_null() || *g == (lib as usize) {
                *g = 0;
            }
        }
    }

    unsafe fn acquire_active_lib_ref() -> *mut IAMPLibrary {
        let g = ACTIVE_LIB_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let raw = *g as *mut IAMPLibrary;
        if !raw.is_null() {
            let _ = ((*(*raw).lp_vtbl).add_ref)(raw);
        }
        raw
    }

    unsafe extern "system" fn pbcb_qi(
        this: *mut PlaybackCbDelegateObj,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> HRESULT {
        if ppv.is_null() || riid.is_null() {
            return -2147467261i32;
        }
        let iid = *riid;
        if iid == IID_IUNKNOWN || iid == IID_IPLAYBACK_EVENT_CB_DELEGATE {
            *ppv = this as *mut c_void;
            (*this).ref_count.fetch_add(1, Ordering::Relaxed);
            0
        } else {
            *ppv = null_mut();
            -2147467262i32
        }
    }

    unsafe extern "system" fn pbcb_add_ref(this: *mut PlaybackCbDelegateObj) -> ULONG {
        ((*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1) as ULONG
    }

    unsafe extern "system" fn pbcb_release(this: *mut PlaybackCbDelegateObj) -> ULONG {
        ((*this).ref_count.fetch_sub(1, Ordering::Relaxed) - 1).max(1) as ULONG
    }

    unsafe extern "system" fn pbcb_invoke(
        _this: *mut PlaybackCbDelegateObj,
        event_id: u32,
        _message: u32,
        params_dict: HSTRING,
    ) -> HRESULT {
        let hex = hstring_to_rust(params_dict);
        if let Ok(plist) = decode_bplist_hex(&hex) {
            handle_playback_event(&plist);
        }
        let lib = acquire_active_lib_ref();
        if !lib.is_null() {
            if let Ok(h_empty) = rust_to_hstring(&empty_dict_hex()) {
                let _ = ((*(*lib).lp_vtbl).playback_event_response)(lib, event_id, h_empty);
                let _ = WindowsDeleteString(h_empty);
            }
            let _ = ((*(*lib).lp_vtbl).release)(lib);
        }
        0
    }

    static PBCB_VTBL: PlaybackCbDelegateVtbl = PlaybackCbDelegateVtbl {
        query_interface: pbcb_qi,
        add_ref: pbcb_add_ref,
        release: pbcb_release,
        invoke: pbcb_invoke,
    };

    static mut PBCB_DELEGATE: PlaybackCbDelegateObj = PlaybackCbDelegateObj {
        lp_vtbl: &PBCB_VTBL,
        ref_count: AtomicI32::new(1),
    };

    fn parse_id_field(v: &PlistValue) -> Option<String> {
        match v {
            PlistValue::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
            PlistValue::Int(n) if *n > 0 => Some(n.to_string()),
            PlistValue::UInt(n) if *n > 0 => Some(n.to_string()),
            _ => None,
        }
    }

    fn extract_descriptor_ids(desc: Option<&PlistValue>) -> (Option<String>, Option<String>) {
        let Some(d) = desc else {
            return (None, None);
        };
        let ids = d.get("identifiers");
        let get = |k: &str| {
            ids.and_then(|m| m.get(k))
                .and_then(parse_id_field)
                .or_else(|| d.get(k).and_then(parse_id_field))
        };
        let adam = get("storeAdamID")
            .or_else(|| get("subscriptionAdamID"))
            .or_else(|| get("adamID"));
        let cloud = get("cloudUniversalLibraryID").or_else(|| get("libraryItemID"));
        (adam, cloud)
    }

    fn handle_playback_event(plist: &PlistValue) {
        let root = plist.get("responseDict").unwrap_or(plist);
        let time_d = root.get("time");
        let ctrl_d = root.get("controls");
        let now_d = root.get("nowplaying");
        let media_d = root.get("media").or_else(|| now_d.and_then(|n| n.get("media")));

        let cbp_opt = root
            .get("canBePositioned")
            .or_else(|| time_d.and_then(|d| d.get("canBePositioned")))
            .and_then(PlistValue::as_bool);
        let scrubber_opt = root
            .get("scrubberState")
            .or_else(|| time_d.and_then(|d| d.get("scrubberState")))
            .and_then(PlistValue::as_str);
        let cur_time_opt = root
            .get("currentTime")
            .or_else(|| time_d.and_then(|d| d.get("currentTime")))
            .or_else(|| now_d.and_then(|d| d.get("currentTime")))
            .and_then(PlistValue::as_f64);
        let dur_opt = root
            .get("duration")
            .or_else(|| now_d.and_then(|d| d.get("duration")))
            .or_else(|| time_d.and_then(|d| d.get("duration")))
            .and_then(PlistValue::as_f64);

        let play_btn_state = root
            .get("playButtonState")
            .or_else(|| ctrl_d.and_then(|d| d.get("playButtonState")))
            .and_then(PlistValue::as_str);
        let explicit_playing = root.get("isPlaying").and_then(PlistValue::as_bool);

        let np_pqi = now_d.and_then(|d| d.get("pqiID")).and_then(PlistValue::as_u64);
        let (adam_id, cloud_id) = extract_descriptor_ids(
            now_d.and_then(|d| d.get("descriptor")).or(now_d),
        );
        let np_title = now_d
            .and_then(|d| d.get("line1").or_else(|| d.get("name")))
            .and_then(PlistValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let np_artist = now_d
            .and_then(|d| d.get("artist"))
            .and_then(PlistValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let np_album = now_d
            .and_then(|d| d.get("album"))
            .and_then(PlistValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let np_line2 = now_d
            .and_then(|d| d.get("line2"))
            .and_then(PlistValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let sr_opt = root
            .get("audioFormatSampleRate")
            .or_else(|| media_d.and_then(|d| d.get("audioFormatSampleRate")))
            .or_else(|| media_d.and_then(|d| d.get("sampleRate")))
            .and_then(PlistValue::as_u64);
        let bd_opt = root
            .get("audioFormatBitDepth")
            .or_else(|| media_d.and_then(|d| d.get("audioFormatBitDepth")))
            .or_else(|| media_d.and_then(|d| d.get("bitDepth")))
            .and_then(PlistValue::as_u64);
        let fmt_opt = root
            .get("audioFormat")
            .or_else(|| media_d.and_then(|d| d.get("audioFormat")))
            .and_then(PlistValue::as_str)
            .map(str::to_string);

        let mut changed = false;
        let mut major_change = false;

        if let Ok(mut s) = SHARED.write() {
            if s.finished {
                return;
            }
            let now = Instant::now();

            if let Some(cbp) = cbp_opt {
                s.can_be_positioned = cbp;
            }
            if let Some(sc) = scrubber_opt {
                let indet = sc.eq_ignore_ascii_case("indeterminate") || sc.eq_ignore_ascii_case("unknown");
                if s.scrubber_indeterminate != indet {
                    s.scrubber_indeterminate = indet;
                    changed = true;
                }
            }
            if let Some(sr) = sr_opt {
                if sr > 0 {
                    s.sample_rate = Some(sr);
                    changed = true;
                }
            }
            if let Some(bd) = bd_opt {
                if bd > 0 {
                    s.bit_depth = Some(bd);
                    changed = true;
                }
            }
            if let Some(fmt) = fmt_opt {
                if !fmt.is_empty() {
                    s.audio_format = Some(fmt);
                    changed = true;
                }
            }

            // Track identity & queue position sync
            let pqi_changed = np_pqi.is_some() && s.pqi_id != np_pqi;
            if let Some(pqi) = np_pqi {
                s.pqi_id = Some(pqi);
            }

            let primary_id = adam_id.as_deref().or(cloud_id.as_deref());
            let title_lower = np_title.map(str::to_lowercase);
            // Without a store id the engine only names its own database entry.
            let is_new = |t: &AgentTrack| {
                primary_id.is_some_and(|pid| t.catalog_id == pid || t.id == pid)
                    || (adam_id.is_none()
                        && title_lower.as_deref() == Some(t.title.to_lowercase().as_str()))
            };
            if pqi_changed && s.engine_stale && (primary_id.is_some() || np_title.is_some()) {
                let ended = s.duration_sec - s.current_position_sec() <= 3.0;
                match s.stale_advance(ended, is_new) {
                    StaleAdvance::Follow(_) => {}
                    StaleAdvance::Replay(index) => {
                        drop(s);
                        let (reply, _) = mpsc::channel();
                        post_cmd(WorkerCommand::PlayQueueIndex { index, reply });
                        return;
                    }
                    StaleAdvance::Finish => {
                        s.finished = true;
                        s.playing = false;
                        s.anchor_pos_sec = s.duration_sec;
                        s.anchor_instant = None;
                        drop(s);
                        post_cmd(WorkerCommand::FinishQueue);
                        notify_ui_state_changed(true);
                        return;
                    }
                }
            }
            if pqi_changed || (s.now_playing.is_none() && (primary_id.is_some() || np_title.is_some())) {
                // Neighbours first: the same song can be in the queue more than once.
                let pos = s.queue_pos;
                let mut matched_idx = [pos, pos + 1, pos.wrapping_sub(1)]
                    .into_iter()
                    .find(|&i| s.queue.get(i).is_some_and(is_new));
                if let (None, Some(pid)) = (matched_idx, primary_id) {
                    matched_idx = s.queue.iter().position(|t| {
                        t.catalog_id == pid || t.id == pid
                    });
                }
                if matched_idx.is_none() {
                    if let Some(t_title) = np_title {
                        let tl = t_title.to_lowercase();
                        matched_idx = s.queue.iter().position(|t| t.title.to_lowercase() == tl);
                    }
                }

                if let Some(idx) = matched_idx {
                    s.queue_pos = idx;
                    if !s.engine_shuffled
                        && !s.refill_requested
                        && s.engine_end < s.queue.len()
                        && idx + 5 >= s.engine_end
                    {
                        s.refill_requested = true;
                        post_cmd(WorkerCommand::ExtendQueue);
                    }
                    let mut track = s.queue[idx].clone();
                    if let Some(d) = dur_opt.filter(|&d| d > 0.0) {
                        track.duration_ms = (d * 1000.0).round() as u64;
                        s.duration_sec = d;
                    } else if track.duration_ms > 0 {
                        s.duration_sec = track.duration_sec();
                    }
                    s.now_playing = Some(track);
                    major_change = true;
                } else if let Some(cached) = primary_id.and_then(|pid| s.track_cache.get(pid).cloned()) {
                    if cached.duration_ms > 0 {
                        s.duration_sec = cached.duration_sec();
                    }
                    s.now_playing = Some(cached);
                    major_change = true;
                } else if let Some(title) = np_title {
                    // Fallback metadata directly from AMPLibraryAgent event
                    let (artist, album) = if let Some(ar) = np_artist {
                        (ar.to_string(), np_album.unwrap_or("").to_string())
                    } else if let Some(l2) = np_line2 {
                        if let Some((ar, al)) = l2.split_once(" — ") {
                            (ar.to_string(), al.to_string())
                        } else {
                            (l2.to_string(), np_album.unwrap_or("").to_string())
                        }
                    } else {
                        (String::new(), np_album.unwrap_or("").to_string())
                    };
                    let id_str = primary_id.unwrap_or("").to_string();
                    let dur_ms = dur_opt.filter(|&d| d > 0.0).map(|d| (d * 1000.0).round() as u64).unwrap_or(0);
                    s.now_playing = Some(AgentTrack {
                        id: id_str.clone(),
                        catalog_id: adam_id.clone().unwrap_or(id_str),
                        kind: "songs".to_string(),
                        title: title.to_string(),
                        artist,
                        album,
                        duration_ms: dur_ms,
                        artwork: String::new(),
                        artwork_small: String::new(),
                        bg_color: String::new(),
                        audio_traits: Vec::new(),
                    });
                    major_change = true;
                }

                if pqi_changed {
                    s.sample_rate = None;
                    s.bit_depth = None;
                    s.audio_format = None;
                    s.anchor_pos_sec = cur_time_opt.unwrap_or(0.0).max(0.0);
                    s.anchor_instant = Some(now);
                    s.optimistic_seek = None;
                    major_change = true;
                }
            }

            if let Some(d) = dur_opt.filter(|&d| d > 0.0) {
                if (s.duration_sec - d).abs() > 0.25 {
                    s.duration_sec = d;
                    if let Some(ref mut np) = s.now_playing {
                        np.duration_ms = (d * 1000.0).round() as u64;
                    }
                    changed = true;
                }
            }

            // Authoritative play/pause state
            let new_playing = match play_btn_state {
                Some("pause") => Some(true),
                Some("play") | Some("stop") => Some(false),
                _ => explicit_playing,
            };
            if let Some(pl) = new_playing {
                let blocked_by_optimistic_pause = pl
                    && s.optimistic_pause_until.is_some_and(|until| now < until);
                if !blocked_by_optimistic_pause && s.playing != pl {
                    if !pl {
                        s.anchor_pos_sec = s.current_position_sec();
                        s.anchor_instant = None;
                    } else {
                        s.anchor_instant = Some(now);
                    }
                    s.playing = pl;
                    major_change = true;
                }
            }

            if let Some(ct) = cur_time_opt.filter(|t| t.is_finite() && *t >= 0.0) {
                let ignore_seek = s
                    .optimistic_seek
                    .is_some_and(|(target, until)| now < until && (ct - target).abs() > 2.0);
                if !ignore_seek {
                    if s.optimistic_seek.is_some_and(|(target, _)| (ct - target).abs() <= 2.0) {
                        s.optimistic_seek = None;
                    }
                    s.anchor_pos_sec = ct;
                    s.anchor_instant = if s.playing { Some(now) } else { None };
                    changed = true;
                }
            }
        }

        if major_change || changed {
            notify_ui_state_changed(major_change);
        }
    }

    // ---- Shared memory / DB fetch helpers for cloud library `i.*` tracks ----

    const FILE_MAP_READ: u32 = 0x0004;
    const DB_ITEM_IDENTIFIER_SIZE: usize = 0x28;

    fn plist_u64_bits(v: &PlistValue) -> Option<u64> {
        match v {
            PlistValue::UInt(u) => Some(*u),
            PlistValue::Int(i) => Some(*i as u64),
            PlistValue::String(s) => {
                let t = s.trim();
                if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                    u64::from_str_radix(hex, 16).ok()
                } else {
                    t.parse::<u64>().ok()
                }
            }
            _ => None,
        }
    }

    fn extract_library_dbid(plist: &PlistValue) -> Option<u64> {
        let root = plist.get("responseDict").unwrap_or(plist);
        for k in ["dbid", "dbID", "library-persistent-id", "persistent-id"] {
            if let Some(v) = root.get(k).and_then(plist_u64_bits).filter(|&d| d != 0) {
                return Some(v);
            }
        }
        None
    }

    fn db_item_kind_to_ikind(kind: u8) -> Option<&'static str> {
        match kind {
            5 => Some("eSong"),
            6 => Some("eMusicVideo"),
            _ => None,
        }
    }

    fn format_library_item_id(dbid: u64, pid: u64, ppid: u64, pipid: u64, item_kind: u8) -> Option<String> {
        if dbid == 0 || pid == 0 {
            return None;
        }
        let ikind = db_item_kind_to_ikind(item_kind)?;
        Some(format!(
            "DBID:0x{dbid:016x}-PID:0x{pid:016x}-PPID:0x{ppid:x}-PIPID:0x{pipid:x}-IKIND:{ikind}"
        ))
    }

    fn build_store_item_plist(t: &AgentTrack) -> PlistValue {
        let aid = t.effective_catalog_id().unwrap_or(t.effective_id()).to_string();
        let sf = get_active_storefront();
        let kind = if t.kind.contains("video") { "musicVideo" } else { "song" };
        let play_params = PlistValue::dict([
            ("id", PlistValue::String(aid.clone())),
            ("kind", PlistValue::String(kind.to_string())),
        ]);

        // Apply user-selected audio quality tier via audioTraits so AMPLibraryAgent selects the matching stream tier.
        let quality = get_audio_quality();
        let traits: Vec<PlistValue> = match quality.as_str() {
            "aac" => vec![PlistValue::String("lossy-stereo".to_string())],
            "lossless" => {
                let mut v: Vec<PlistValue> = t
                    .audio_traits
                    .iter()
                    .filter(|s| s.as_str() != "hi-res-lossless" && s.as_str() != "atmos" && s.as_str() != "spatial")
                    .map(|s| PlistValue::String(s.clone()))
                    .collect();
                if v.is_empty() {
                    v.push(PlistValue::String("lossless".to_string()));
                }
                if !v.iter().any(|p| matches!(p, PlistValue::String(s) if s == "lossy-stereo")) {
                    v.push(PlistValue::String("lossy-stereo".to_string()));
                }
                v
            }
            "atmos" => {
                if t.audio_traits.is_empty() {
                    ["atmos", "spatial", "hi-res-lossless", "lossless", "lossy-stereo"]
                        .into_iter()
                        .map(|s| PlistValue::String(s.to_string()))
                        .collect()
                } else {
                    let mut v: Vec<PlistValue> = t
                        .audio_traits
                        .iter()
                        .map(|s| PlistValue::String(s.clone()))
                        .collect();
                    if !t.audio_traits.iter().any(|s| s == "lossy-stereo") {
                        v.push(PlistValue::String("lossy-stereo".to_string()));
                    }
                    v
                }
            }
            _ => {
                // "hi-res": prioritize Hi-Res Lossless / Lossless stereo ALAC
                if t.audio_traits.is_empty() {
                    ["hi-res-lossless", "lossless", "lossy-stereo"]
                        .into_iter()
                        .map(|s| PlistValue::String(s.to_string()))
                        .collect()
                } else {
                    let mut v: Vec<PlistValue> = t
                        .audio_traits
                        .iter()
                        .filter(|s| s.as_str() != "atmos" && s.as_str() != "spatial")
                        .map(|s| PlistValue::String(s.clone()))
                        .collect();
                    if v.is_empty() {
                        v.push(PlistValue::String("hi-res-lossless".to_string()));
                        v.push(PlistValue::String("lossless".to_string()));
                    }
                    if !v.iter().any(|p| matches!(p, PlistValue::String(s) if s == "lossy-stereo")) {
                        v.push(PlistValue::String("lossy-stereo".to_string()));
                    }
                    v
                }
            }
        };

        let mut attrs = BTreeMap::new();
        if !t.title.is_empty() {
            attrs.insert("name".to_string(), PlistValue::String(t.title.clone()));
        }
        if !t.artist.is_empty() {
            attrs.insert("artistName".to_string(), PlistValue::String(t.artist.clone()));
        }
        if !t.album.is_empty() {
            attrs.insert("albumName".to_string(), PlistValue::String(t.album.clone()));
        }
        if t.duration_ms > 0 {
            attrs.insert("durationInMillis".to_string(), PlistValue::Int(t.duration_ms as i64));
        }
        attrs.insert(
            "url".to_string(),
            PlistValue::String(format!("https://music.apple.com/{sf}/song/{aid}")),
        );
        attrs.insert("audioTraits".to_string(), PlistValue::Array(traits));
        attrs.insert("playParams".to_string(), play_params.clone());

        let mut item = BTreeMap::new();
        item.insert("id".to_string(), PlistValue::String(aid));
        item.insert("type".to_string(), PlistValue::String("songs".to_string()));
        item.insert("kind".to_string(), PlistValue::String(kind.to_string()));
        if !t.title.is_empty() {
            item.insert("name".to_string(), PlistValue::String(t.title.clone()));
        }
        if !t.artist.is_empty() {
            item.insert("artistName".to_string(), PlistValue::String(t.artist.clone()));
        }
        if !t.album.is_empty() {
            item.insert("albumName".to_string(), PlistValue::String(t.album.clone()));
        }
        item.insert("attributes".to_string(), PlistValue::Dict(attrs));
        item.insert("playParams".to_string(), play_params);
        PlistValue::Dict(item)
    }

    /// Notices when the Apple Music agent ends. It holds a handle, because Windows may give the
    /// same process id to another program. Without access only failing COM calls show the end.
    struct AgentWatch(windows::Win32::Foundation::HANDLE);
    impl AgentWatch {
        fn open(pid: u32) -> Option<Self> {
            use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
            unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid).ok().map(Self) }
        }
        fn exited(&self) -> bool {
            use windows::Win32::Foundation::WAIT_OBJECT_0;
            use windows::Win32::System::Threading::WaitForSingleObject;
            unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
        }
    }
    impl Drop for AgentWatch {
        fn drop(&mut self) {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }

    struct AgentSession {
        watch: Option<AgentWatch>,
        lib: *mut IAMPLibrary,
        my_pid: u32,
        agent_pid: Option<u32>,
        client_id: u32,
        pb_tok: EventRegistrationToken,
        pbcb_tok: EventRegistrationToken,
        next_cid: u64,
        next_fid: u64,
        next_seqid: u32,
        library_dbid: Option<u64>,
        cloud_lib_id_cache: HashMap<String, String>,
        cmds: PlaybackCommandTable,
        install_info: AmpInstallInfo,
    }

    impl AgentSession {
        unsafe fn connect() -> Result<Self, String> {
            let _ = ensure_amp_proxy_dll()?;
            let _ = init_process_com_security();

            // Official AppleMusic.exe holds the single Music MediaApp slot if running.
            close_apple_music_frontend_if_running();

            let mut raw_lib: *mut c_void = null_mut();
            let hr = CoCreateInstance(
                &CLSID_AMP_MUSIC_LIBRARY,
                null_mut(),
                0x4, // CLSCTX_LOCAL_SERVER
                &IID_IAMP_LIBRARY,
                &mut raw_lib,
            );
            if hr < 0 || raw_lib.is_null() {
                return Err(format!(
                    "無法連線至本機 Apple Music 播放服務 (AMPLibraryAgent, HRESULT=0x{:08X})。請確認已安裝微軟商店版 Apple Music 並曾播放過任意歌曲。",
                    hr as u32
                ));
            }
            let lib = raw_lib as *mut IAMPLibrary;
            set_active_lib_ptr(lib);

            let my_pid = GetCurrentProcessId();
            let mut agent_pid: u32 = 0;
            let mut setup_res: i32 = 0;
            let hr_setup = ((*(*lib).lp_vtbl).setup)(lib, my_pid, &mut agent_pid, &mut setup_res);
            if hr_setup < 0 {
                clear_active_lib_ptr(lib);
                let _ = ((*(*lib).lp_vtbl).release)(lib);
                return Err(format!("AMPLibrary.Setup 失敗: 0x{:08X}", hr_setup as u32));
            }

            let mut pb_tok = EventRegistrationToken::default();
            let mut pbcb_tok = EventRegistrationToken::default();
            let _ = ((*(*lib).lp_vtbl).add_playback_event_handler)(
                lib,
                (&raw mut PB_DELEGATE) as *mut c_void,
                &mut pb_tok,
            );
            let _ = ((*(*lib).lp_vtbl).add_playback_event_with_callback_handler)(
                lib,
                (&raw mut PBCB_DELEGATE) as *mut c_void,
                &mut pbcb_tok,
            );

            let mut h_start_res: HSTRING = null_mut();
            let hr_start = ((*(*lib).lp_vtbl).media_app_starting)(lib, 1 /* Music */, &mut h_start_res);
            if !h_start_res.is_null() {
                let _ = WindowsDeleteString(h_start_res);
            }
            if hr_start < 0 {
                Self::cleanup_raw(lib, pb_tok, pbcb_tok);
                return Err(format!("AMPLibrary.MediaAppStarting 失敗: 0x{:08X}", hr_start as u32));
            }

            let mut open_op: *mut c_void = null_mut();
            let hr_open = ((*(*lib).lp_vtbl).media_app_open_library_async)(lib, &mut open_op);
            if hr_open < 0 {
                Self::cleanup_raw(lib, pb_tok, pbcb_tok);
                return Err(format!("AMPLibrary.OpenLibrary 失敗: 0x{:08X}", hr_open as u32));
            }
            let open_hex = await_async_hstring(open_op, 20_000).map_err(|e| {
                Self::cleanup_raw(lib, pb_tok, pbcb_tok);
                e
            })?;
            let open_dbid = decode_bplist_hex(&open_hex)
                .ok()
                .and_then(|p| extract_library_dbid(&p));

            let mut info_dbid: Option<u64> = None;
            let mut info_op: *mut c_void = null_mut();
            if ((*(*lib).lp_vtbl).media_app_get_library_info_async)(lib, &mut info_op) >= 0
                && !info_op.is_null()
            {
                if let Ok(info_hex) = await_async_hstring(info_op, 5_000) {
                    if let Ok(info_plist) = decode_bplist_hex(&info_hex) {
                        info_dbid = extract_library_dbid(&info_plist);
                    }
                }
            }

            let mut client_id: u32 = 0;
            let _ = ((*(*lib).lp_vtbl).get_client_id)(lib, &mut client_id);
            if client_id == 0 {
                if let Ok(h_name) = rust_to_hstring("Music") {
                    let mut reg_res = RegisterClientResult::default();
                    let _ = ((*(*lib).lp_vtbl).register_library_client)(lib, h_name, 200, &mut reg_res);
                    let _ = WindowsDeleteString(h_name);
                    if reg_res.client_id != 0 {
                        client_id = reg_res.client_id;
                    }
                }
                if client_id == 0 {
                    client_id = 200;
                }
            }

            if let Ok(h_empty) = rust_to_hstring(&empty_dict_hex()) {
                let mut dom_op: *mut c_void = null_mut();
                if ((*(*lib).lp_vtbl).open_domains_async)(lib, 1, client_id, h_empty, &mut dom_op) >= 0
                    && !dom_op.is_null()
                {
                    let _ = await_async_hstring(dom_op, 12_000);
                }
                let _ = WindowsDeleteString(h_empty);
            }

            let resolved_pid = if agent_pid > 0 {
                Some(agent_pid)
            } else {
                list_matching_pids("amplibraryagent.exe").into_iter().next()
            };
            let mut install_info = amp_compat::detect_install_info(resolved_pid);
            let mut sess = Self {
                lib,
                my_pid,
                agent_pid: resolved_pid,
                watch: resolved_pid.and_then(AgentWatch::open),
                client_id,
                pb_tok,
                pbcb_tok,
                next_cid: 100,
                next_fid: 1,
                next_seqid: 1,
                library_dbid: info_dbid.or(open_dbid),
                cloud_lib_id_cache: HashMap::new(),
                cmds: install_info.cmd_table,
                install_info: install_info.clone(),
            };

            // A Store update can renumber the commands: use the table whose queue query answers.
            if !sess.probe_queue_cmd(sess.cmds.get_play_queue_state) {
                let expected = sess.cmds;
                for table in PlaybackCommandTable::ALL.into_iter().filter(|t| *t != expected) {
                    if sess.probe_queue_cmd(table.get_play_queue_state) {
                        sess.cmds = table;
                        install_info.cmd_table = table;
                        sess.install_info = install_info.clone();
                        break;
                    }
                }
            }

            let initial_vol = ui_volume_to_amp_gain(SHARED.read().map(|s| s.volume).unwrap_or(1.0));
            let _ = sess.exec_playback_cmd(
                sess.cmds.set_volume,
                Some(PlistValue::dict([("volume", PlistValue::Real(initial_vol))])),
            );

            if let Ok(mut s) = SHARED.write() {
                s.connected = true;
                s.agent_pid = resolved_pid;
                s.install_info = Some(install_info);
                s.last_error = None;
            }
            notify_ui_state_changed(true);
            Ok(sess)
        }

        unsafe fn cleanup_raw(
            lib: *mut IAMPLibrary,
            pb_tok: EventRegistrationToken,
            pbcb_tok: EventRegistrationToken,
        ) {
            if pbcb_tok.value != 0 {
                let _ = ((*(*lib).lp_vtbl).remove_playback_event_with_callback_handler)(lib, pbcb_tok);
            }
            if pb_tok.value != 0 {
                let _ = ((*(*lib).lp_vtbl).remove_playback_event_handler)(lib, pb_tok);
            }
            clear_active_lib_ptr(lib);
            let _ = ((*(*lib).lp_vtbl).release)(lib);
        }

        unsafe fn probe_queue_cmd(&mut self, cmd_id: u32) -> bool {
            match self.exec_playback_cmd(cmd_id, None) {
                Ok(resp) => resp.get("err").and_then(PlistValue::as_i64).unwrap_or(-1) == 0,
                Err(_) => false,
            }
        }

        unsafe fn exec_playback_cmd(
            &mut self,
            command_id: u32,
            params: Option<PlistValue>,
        ) -> Result<PlistValue, String> {
            self.next_cid += 1;
            let mut envelope = BTreeMap::new();
            envelope.insert("cid".to_string(), PlistValue::UInt(self.next_cid));
            envelope.insert("subsystem-id".to_string(), PlistValue::Int(2));
            envelope.insert("command-id".to_string(), PlistValue::Int(command_id as i64));
            if let Some(p) = params {
                envelope.insert("command-params".to_string(), p);
            }
            let hex_cmd = encode_bplist_hex(&PlistValue::Dict(envelope));
            let h_cmd = rust_to_hstring(&hex_cmd)?;
            let mut op: *mut c_void = null_mut();
            let hr = ((*(*self.lib).lp_vtbl).media_app_exec_agent_command_async)(
                self.lib,
                h_cmd,
                &mut op,
            );
            let _ = WindowsDeleteString(h_cmd);
            if hr < 0 {
                return Err(format!(
                    "AMPLibraryAgent 指令 ({command_id}) 失敗: HRESULT=0x{:08X}",
                    hr as u32
                ));
            }
            let out_hex = await_async_hstring(op, 15_000)?;
            decode_bplist_hex(&out_hex)
        }

        unsafe fn resolve_cloud_library_item_id(
            &mut self,
            cloud_id: &str,
            kind: &str,
        ) -> Result<String, String> {
            let cid = cloud_id.trim();
            if cid.is_empty() {
                return Err("缺少雲端曲目 ID".to_string());
            }
            if cid.starts_with("DBID:0x") && cid.contains("-PID:0x") {
                return Ok(cid.to_string());
            }
            if let Some(cached) = self.cloud_lib_id_cache.get(cid) {
                return Ok(cached.clone());
            }
            let Some(dbid) = self.library_dbid.filter(|&d| d != 0) else {
                return Err("本機 Apple Music 資料庫尚未同步此上傳曲目".to_string());
            };

            let fid = self.next_fid.max(1);
            self.next_fid = fid.wrapping_add(1).max(1);
            let seqid = self.next_seqid.max(1);
            self.next_seqid = seqid.wrapping_add(1).max(1);

            let desc_kind = if kind.contains("video") { "musicVideo" } else { "song" };
            let desc = PlistValue::dict([
                ("kind", PlistValue::String(desc_kind.to_string())),
                (
                    "identifiers",
                    PlistValue::dict([("cloudUniversalLibraryID", PlistValue::String(cid.to_string()))]),
                ),
            ]);
            let req = PlistValue::dict([
                ("dbid", PlistValue::UInt(dbid)),
                ("fid", PlistValue::UInt(fid)),
                ("seqid", PlistValue::UInt(seqid as u64)),
                ("media-domains", PlistValue::UInt(1)),
                ("fetch-kind", PlistValue::UInt(0x6d)),
                ("fetch-options", PlistValue::UInt(0)),
                ("fetch-props-setting", PlistValue::UInt(1)),
                ("range-start", PlistValue::UInt(0)),
                ("range-count", PlistValue::UInt(0)),
                ("scoped-playlist-pid", PlistValue::UInt(0)),
                ("filter-string", PlistValue::String(String::new())),
                ("[scoped-descriptors]", PlistValue::Array(vec![desc])),
            ]);

            let h_req = rust_to_hstring(&encode_bplist_hex(&req))?;
            let mut op: *mut c_void = null_mut();
            let hr = ((*(*self.lib).lp_vtbl).media_app_exec_fetch_request_async)(
                self.lib,
                h_req,
                &mut op,
            );
            let _ = WindowsDeleteString(h_req);
            if hr < 0 || op.is_null() {
                return Err(format!("查詢本機雲端曲目失敗: 0x{:08X}", hr as u32));
            }

            let out_res = await_async_hstring(op, 10_000);
            let mut echoed_fid = fid;
            let resolved = (|| -> Result<String, String> {
                let resp = decode_bplist_hex(&out_res?)?;
                if let Some(f) = resp.get("fid").and_then(PlistValue::as_u64).filter(|&x| x != 0) {
                    echoed_fid = f;
                }
                let resp_dict = resp
                    .get("responseDict")
                    .ok_or_else(|| "找不到本機資料庫回應".to_string())?;
                let resp_dbid = resp_dict
                    .get("dbID")
                    .and_then(plist_u64_bits)
                    .filter(|&d| d != 0)
                    .unwrap_or(dbid);
                let sections = resp_dict
                    .get("sectionArray")
                    .and_then(PlistValue::as_array)
                    .ok_or_else(|| "本機資料庫找不到此曲目".to_string())?;

                for sec in sections {
                    if let Some(arr) = sec.get("resultsArray").and_then(PlistValue::as_array) {
                        for entry in arr {
                            let e_dbid = entry
                                .get("dbID")
                                .or_else(|| entry.get("dbid"))
                                .and_then(plist_u64_bits)
                                .filter(|&d| d != 0)
                                .unwrap_or(resp_dbid);
                            let Some(pid) = entry.get("pid").and_then(plist_u64_bits) else {
                                continue;
                            };
                            let ik = entry.get("itemKind").and_then(PlistValue::as_u64).unwrap_or(5) as u8;
                            let ppid = entry.get("ppid").and_then(plist_u64_bits).unwrap_or(0);
                            let pipid = entry.get("pipid").and_then(plist_u64_bits).unwrap_or(0);
                            if let Some(lib_id) = format_library_item_id(e_dbid, pid, ppid, pipid, ik) {
                                return Ok(lib_id);
                            }
                        }
                    }
                    // Shared-memory buffer fallback (`useSMB == true`)
                    if let (Some(shm_name), Some(buf_size), Some(count)) = (
                        sec.get("smbName").and_then(PlistValue::as_str),
                        sec.get("smbSize").and_then(PlistValue::as_u64),
                        sec.get("itemCount").and_then(PlistValue::as_u64),
                    ) {
                        if count > 0 && buf_size as usize >= DB_ITEM_IDENTIFIER_SIZE {
                            let mut c_name = shm_name.as_bytes().to_vec();
                            c_name.push(0);
                            let handle = OpenFileMappingA(FILE_MAP_READ, 0, c_name.as_ptr());
                            if !handle.is_null() {
                                let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, buf_size as usize);
                                if !view.is_null() {
                                    let bytes = std::slice::from_raw_parts(view as *const u8, buf_size as usize);
                                    let rec_dbid = u64::from_le_bytes(bytes[0x00..0x08].try_into().unwrap());
                                    let rec_pid = u64::from_le_bytes(bytes[0x08..0x10].try_into().unwrap());
                                    let rec_kind = bytes[0x10];
                                    let rec_ppid = u64::from_le_bytes(bytes[0x18..0x20].try_into().unwrap());
                                    let rec_pipid = u64::from_le_bytes(bytes[0x20..0x28].try_into().unwrap());
                                    let _ = UnmapViewOfFile(view);
                                    let _ = CloseHandle(handle);
                                    if let Some(lib_id) = format_library_item_id(rec_dbid, rec_pid, rec_ppid, rec_pipid, rec_kind) {
                                        return Ok(lib_id);
                                    }
                                } else {
                                    let _ = CloseHandle(handle);
                                }
                            }
                        }
                    }
                }
                Err("本機 Apple Music 資料庫尚未同步此上傳曲目".to_string())
            })();

            let mut st_rel: i32 = 0;
            let _ = ((*(*self.lib).lp_vtbl).media_app_release_fetch_request_write_stream)(
                self.lib,
                dbid,
                echoed_fid,
                &mut st_rel,
            );
            let mut st_cls: i32 = 0;
            let _ = ((*(*self.lib).lp_vtbl).media_app_close_fetch_request)(
                self.lib,
                dbid,
                echoed_fid,
                &mut st_cls,
            );

            if let Ok(ref lib_id) = resolved {
                self.cloud_lib_id_cache.insert(cid.to_string(), lib_id.clone());
            }
            resolved
        }

        unsafe fn play_tracks(
            &mut self,
            mut tracks: Vec<AgentTrack>,
            start_index: usize,
            shuffle: bool,
            start_playing: bool,
        ) -> Result<(), String> {
            if tracks.is_empty() {
                return Err("沒有可播放的歌曲".to_string());
            }

            let mut selected_idx = start_index.min(tracks.len() - 1);
            if shuffle && tracks.len() > 1 {
                let first = tracks.remove(selected_idx);
                shuffle_slice(&mut tracks);
                tracks.insert(0, first);
                selected_idx = 0;
            }
            DESIRED_SHUFFLE.store(shuffle, Ordering::Release);
            if let Ok(mut s) = SHARED.write() {
                s.shuffle_mode = if shuffle { 1 } else { 0 };
            }
            self.start_queue(tracks, selected_idx, start_playing)
        }

        /// The engine must follow the order it is given; Nyx does the shuffling.
        unsafe fn stop_engine_shuffle(&mut self) {
            if !SHARED.read().is_ok_and(|s| s.engine_shuffled) {
                return;
            }
            let off = PlistValue::dict([("shuffle", PlistValue::String("off".to_string()))]);
            if self.exec_playback_cmd(self.cmds.set_shuffle_mode, Some(off)).is_ok() {
                if let Ok(mut s) = SHARED.write() {
                    s.engine_shuffled = false;
                }
            }
        }

        /// Replaces the engine's queue with `tracks` and starts at `selected_idx`.
        unsafe fn start_queue(
            &mut self,
            tracks: Vec<AgentTrack>,
            selected_idx: usize,
            start_playing: bool,
        ) -> Result<(), String> {
            self.stop_engine_shuffle();
            // Window up to 60 tracks starting around selected_idx for snappy COM payload
            let win_start = selected_idx.saturating_sub(10);
            let win_end = (win_start + 60).min(tracks.len());
            // An uploaded song is played alone, outside the store queue.
            let is_store = tracks[selected_idx].effective_catalog_id().is_some();

            // Cache metadata for all tracks in the queue
            if let Ok(mut s) = SHARED.write() {
                for t in &tracks {
                    if !t.id.is_empty() {
                        s.track_cache.insert(t.id.clone(), t.clone());
                    }
                    if !t.catalog_id.is_empty() {
                        s.track_cache.insert(t.catalog_id.clone(), t.clone());
                    }
                }
                let chosen = tracks[selected_idx].clone();
                s.queue = tracks.clone();
                s.queue_pos = selected_idx;
                s.queue_rev += 1;
                s.engine_end = if is_store { win_end } else { tracks.len() };
                s.engine_stale = false;
                s.refill_requested = false;
                s.finished = false;
                s.duration_sec = chosen.duration_sec();
                s.anchor_pos_sec = 0.0;
                s.anchor_instant = None;
                s.optimistic_pause_until = None;
                s.optimistic_seek = None;
                s.sample_rate = None;
                s.bit_depth = None;
                s.audio_format = None;
                s.now_playing = Some(chosen);
                s.playing = start_playing;
            }
            notify_ui_state_changed(true);

            let rel_selected = selected_idx - win_start;
            let window = &tracks[win_start..win_end];
            let chosen = &window[rel_selected];

            let action = if start_playing { "play" } else { "pause" };

            if is_store {
                // Keep contiguous store-track window (filter to catalog-playable tracks while preserving selected index)
                let mut store_items = Vec::with_capacity(window.len());
                let mut mapped_sel = 0usize;
                for (i, t) in window.iter().enumerate() {
                    if t.effective_catalog_id().is_some() {
                        if i == rel_selected {
                            mapped_sel = store_items.len();
                        }
                        store_items.push(build_store_item_plist(t));
                    }
                }
                let params = PlistValue::dict([
                    (
                        "storeParams",
                        PlistValue::dict([
                            ("items", PlistValue::Array(store_items)),
                            ("selectedTrackIndex", PlistValue::Int(mapped_sel as i64)),
                        ]),
                    ),
                    ("action", PlistValue::String(action.to_string())),
                ]);
                let _ = self.exec_playback_cmd(self.cmds.start_or_queue_playback, Some(params))?;
            } else {
                // Cloud-uploaded library song (`i.*`) -> resolve local libraryItemID & play via libraryParams
                let lib_id = self.resolve_cloud_library_item_id(&chosen.id, &chosen.kind)?;
                let desc_kind = if lib_id.ends_with("-IKIND:eMusicVideo") {
                    "musicVideo"
                } else {
                    "song"
                };
                let desc = PlistValue::dict([
                    ("kind", PlistValue::String(desc_kind.to_string())),
                    (
                        "identifiers",
                        PlistValue::dict([("libraryItemID", PlistValue::String(lib_id))]),
                    ),
                ]);
                let params = PlistValue::dict([(
                    "libraryParams",
                    PlistValue::dict([
                        ("action", PlistValue::String("play".to_string())),
                        ("items", PlistValue::Array(vec![desc])),
                        ("shuffle", PlistValue::String("off".to_string())),
                        ("queueAfterID", PlistValue::UInt(0)),
                    ]),
                )]);
                let _ = self.exec_playback_cmd(self.cmds.start_or_queue_playback, Some(params))?;
                if !start_playing {
                    let _ = self.exec_playback_cmd(self.cmds.pause, None);
                }
            }

            // Re-assert repeat mode if user had one enabled
            let rep = DESIRED_REPEAT.load(Ordering::Acquire);
            if rep > 0 {
                let _ = self.exec_playback_cmd(
                    self.cmds.set_repeat_mode,
                    Some(PlistValue::dict([(
                        "repeat",
                        PlistValue::String(repeat_mode_to_amp_str(rep).to_string()),
                    )])),
                );
            }

            Ok(())
        }

        unsafe fn send_batch(&mut self, batch: &[AgentTrack], action: &str) -> Result<(), String> {
            let items: Vec<PlistValue> = batch
                .iter()
                .filter(|t| t.effective_catalog_id().is_some())
                .map(build_store_item_plist)
                .collect();
            if items.is_empty() {
                return Ok(());
            }
            let params = PlistValue::dict([
                ("storeParams", PlistValue::dict([("items", PlistValue::Array(items))])),
                ("action", PlistValue::String(action.to_string())),
            ]);
            self.exec_playback_cmd(self.cmds.start_or_queue_playback, Some(params))
                .map(|_| ())
        }

        /// Puts the edited queue right behind the current song. What the engine held before
        /// ends up behind it.
        unsafe fn insert_upcoming(&mut self) -> Result<(), String> {
            let batch: Vec<AgentTrack> = {
                let mut s = SHARED.write().map_err(|_| "播放狀態鎖定失敗".to_string())?;
                let from = (s.queue_pos + 1).min(s.queue.len());
                let to = (from + ENGINE_BATCH).min(s.queue.len());
                s.engine_stale = true;
                s.engine_end = to;
                s.queue[from..to].to_vec()
            };
            self.send_batch(&batch, "queueNext")
        }

        unsafe fn extend_queue(&mut self) -> Result<(), String> {
            let batch: Vec<AgentTrack> = {
                let mut s = SHARED.write().map_err(|_| "播放狀態鎖定失敗".to_string())?;
                s.refill_requested = false;
                let from = s.engine_end;
                if s.finished || from >= s.queue.len() {
                    return Ok(());
                }
                if s.engine_stale {
                    drop(s);
                    return self.insert_upcoming();
                }
                let to = (from + ENGINE_BATCH).min(s.queue.len());
                s.engine_end = to;
                s.queue[from..to].to_vec()
            };
            self.send_batch(&batch, "queueLater")
        }

        unsafe fn edit_queue(&mut self, edit: &QueueEdit) -> Result<(), String> {
            {
                let mut s = SHARED.write().map_err(|_| "播放狀態鎖定失敗".to_string())?;
                let first_upcoming = s.queue_pos + 1;
                apply_queue_edit(&mut s.queue, first_upcoming, edit)?;
                s.queue_rev += 1;
                s.engine_stale = true;
                if s.engine_shuffled {
                    // The order on screen is the user's own now.
                    s.shuffle_mode = 0;
                    DESIRED_SHUFFLE.store(false, Ordering::Release);
                }
            }
            notify_ui_state_changed(true);
            self.stop_engine_shuffle();
            self.insert_upcoming()
        }

        /// Restarts Nyx's queue at `index` without touching the shuffle setting.
        unsafe fn play_at(&mut self, index: usize) -> Result<(), String> {
            let queue = SHARED.read().map(|s| s.queue.clone()).unwrap_or_default();
            if index >= queue.len() {
                return Err("待播清單索引超出範圍".to_string());
            }
            self.start_queue(queue, index, true)
        }

        unsafe fn queue_track(&mut self, track: AgentTrack, play_next: bool) -> Result<(), String> {
            if !play_next {
                // The engine's end is not the queue's end: list it, and hand it over in turn.
                let deferred = SHARED.write().is_ok_and(|mut s| {
                    let deferred = s.engine_stale || s.engine_end < s.queue.len();
                    if deferred {
                        s.queue.push(track.clone());
                        s.queue_rev += 1;
                    }
                    deferred
                });
                if deferred {
                    notify_ui_state_changed(true);
                    let near_end = SHARED.read().is_ok_and(|s| {
                        s.engine_end + 1 == s.queue.len() && s.engine_end <= s.queue_pos + 5
                    });
                    return if near_end { self.extend_queue() } else { Ok(()) };
                }
            }
            let action = if play_next { "queueNext" } else { "queueLater" };
            if track.effective_catalog_id().is_some() {
                let params = PlistValue::dict([
                    (
                        "storeParams",
                        PlistValue::dict([("items", PlistValue::Array(vec![build_store_item_plist(&track)]))]),
                    ),
                    ("action", PlistValue::String(action.to_string())),
                ]);
                let _ = self.exec_playback_cmd(self.cmds.start_or_queue_playback, Some(params))?;
            } else {
                let lib_id = self.resolve_cloud_library_item_id(&track.id, &track.kind)?;
                let desc = PlistValue::dict([
                    ("kind", PlistValue::String("song".to_string())),
                    (
                        "identifiers",
                        PlistValue::dict([("libraryItemID", PlistValue::String(lib_id))]),
                    ),
                ]);
                let params = PlistValue::dict([(
                    "libraryParams",
                    PlistValue::dict([
                        ("action", PlistValue::String(action.to_string())),
                        ("items", PlistValue::Array(vec![desc])),
                        ("shuffle", PlistValue::String("off".to_string())),
                        ("queueAfterID", PlistValue::UInt(0)),
                    ]),
                )]);
                let _ = self.exec_playback_cmd(self.cmds.start_or_queue_playback, Some(params))?;
            }

            if let Ok(mut s) = SHARED.write() {
                if !track.id.is_empty() {
                    s.track_cache.insert(track.id.clone(), track.clone());
                }
                if !track.catalog_id.is_empty() {
                    s.track_cache.insert(track.catalog_id.clone(), track.clone());
                }
                if play_next {
                    let insert_at = (s.queue_pos + 1).min(s.queue.len());
                    s.queue.insert(insert_at, track);
                } else {
                    s.queue.push(track);
                }
                s.engine_end += 1;
                s.queue_rev += 1;
            }
            notify_ui_state_changed(true);
            Ok(())
        }

        unsafe fn control(&mut self, action: &str, value: Option<f64>) -> Result<(), String> {
            let (stale, finished, pos, next, repeat_all) = SHARED
                .read()
                .map(|s| {
                    (s.engine_stale, s.finished, s.queue_pos, s.next_playable(s.queue_pos), s.repeat_mode == 2)
                })
                .unwrap_or_default();
            match action {
                "play" if finished => self.play_at(pos),
                "seek" if finished => Ok(()),
                "next" if stale && (finished || next.is_none()) => match next {
                    Some(i) => self.play_at(i),
                    None if repeat_all => self.play_at(0),
                    None => Ok(()),
                },
                "prev" if stale => {
                    let at_start = SHARED.read().is_ok_and(|s| s.current_position_sec() < 3.0);
                    if finished || (at_start && pos > 0) {
                        self.play_at(if at_start { pos - 1 } else { pos })
                    } else {
                        self.control("seek", Some(0.0))
                    }
                }
                "play" => {
                    if let Ok(mut s) = SHARED.write() {
                        s.optimistic_pause_until = None;
                        s.playing = true;
                        s.anchor_instant = Some(Instant::now());
                    }
                    let _ = self.exec_playback_cmd(self.cmds.play, None)?;
                    notify_ui_state_changed(true);
                    Ok(())
                }
                "pause" => {
                    if let Ok(mut s) = SHARED.write() {
                        s.anchor_pos_sec = s.current_position_sec();
                        s.anchor_instant = None;
                        s.playing = false;
                        s.optimistic_pause_until = Some(Instant::now() + Duration::from_millis(550));
                    }
                    let _ = self.exec_playback_cmd(self.cmds.pause, None)?;
                    notify_ui_state_changed(true);
                    Ok(())
                }
                "toggle" => {
                    let is_playing = SHARED.read().map(|s| s.playing).unwrap_or(false);
                    if is_playing {
                        self.control("pause", None)
                    } else {
                        self.control("play", None)
                    }
                }
                "next" => {
                    let _ = self.exec_playback_cmd(self.cmds.skip_next, None)?;
                    notify_ui_state_changed(true);
                    Ok(())
                }
                "prev" => {
                    let _ = self.exec_playback_cmd(self.cmds.skip_previous, None)?;
                    notify_ui_state_changed(true);
                    Ok(())
                }
                "seek" => {
                    let sec = value.unwrap_or(0.0).max(0.0);
                    if let Ok(mut s) = SHARED.write() {
                        s.anchor_pos_sec = sec;
                        s.anchor_instant = if s.playing { Some(Instant::now()) } else { None };
                        s.optimistic_seek = Some((sec, Instant::now() + Duration::from_millis(2000)));
                    }
                    let params = PlistValue::dict([("currentTime", PlistValue::Real(sec))]);
                    let res = self.exec_playback_cmd(self.cmds.set_position_with_confirmation, Some(params.clone()));
                    let ok = res
                        .as_ref()
                        .ok()
                        .and_then(|p| p.get("err").and_then(PlistValue::as_i64))
                        .unwrap_or(-1)
                        == 0;
                    if !ok {
                        let _ = self.exec_playback_cmd(self.cmds.set_position, Some(params))?;
                    }
                    notify_ui_state_changed(true);
                    Ok(())
                }
                "volume" => {
                    let vol = value.unwrap_or(1.0).clamp(0.0, 1.0);
                    if let Ok(mut s) = SHARED.write() {
                        s.volume = vol;
                    }
                    let _ = self.exec_playback_cmd(
                        self.cmds.set_volume,
                        Some(PlistValue::dict([(
                            "volume",
                            PlistValue::Real(ui_volume_to_amp_gain(vol)),
                        )])),
                    )?;
                    notify_ui_state_changed(false);
                    Ok(())
                }
                "shuffle" => {
                    let on = value.unwrap_or(0.0) >= 0.5;
                    DESIRED_SHUFFLE.store(on, Ordering::Release);
                    if let Ok(mut s) = SHARED.write() {
                        s.shuffle_mode = if on { 1 } else { 0 };
                        s.engine_shuffled = on;
                    }
                    let mode_str = if on { "tracks" } else { "off" };
                    let _ = self.exec_playback_cmd(
                        self.cmds.set_shuffle_mode,
                        Some(PlistValue::dict([("shuffle", PlistValue::String(mode_str.to_string()))])),
                    )?;
                    notify_ui_state_changed(true);
                    Ok(())
                }
                "repeat" => {
                    let mode = value.unwrap_or(0.0).round().clamp(0.0, 2.0) as u8;
                    DESIRED_REPEAT.store(mode, Ordering::Release);
                    if let Ok(mut s) = SHARED.write() {
                        s.repeat_mode = mode;
                    }
                    let _ = self.exec_playback_cmd(
                        self.cmds.set_repeat_mode,
                        Some(PlistValue::dict([(
                            "repeat",
                            PlistValue::String(repeat_mode_to_amp_str(mode).to_string()),
                        )])),
                    )?;
                    notify_ui_state_changed(true);
                    Ok(())
                }
                other => Err(format!("未知播放控制命令: {other}")),
            }
        }
    }

    impl Drop for AgentSession {
        fn drop(&mut self) {
            unsafe {
                if !self.lib.is_null() {
                    let _ = ((*(*self.lib).lp_vtbl).close_domains_for_client_id)(
                        self.lib,
                        self.client_id,
                        &mut 0i32,
                    );
                    let _ = ((*(*self.lib).lp_vtbl).media_app_quitting)(self.lib, &mut 0i32);
                    let _ = ((*(*self.lib).lp_vtbl).cleanup)(self.lib, self.my_pid, &mut 0i32);
                    Self::cleanup_raw(self.lib, self.pb_tok, self.pbcb_tok);
                    self.lib = null_mut();
                }
            }
            if let Ok(mut s) = SHARED.write() {
                s.connected = false;
                s.playing = false;
                s.anchor_instant = None;
            }
        }
    }

    unsafe fn ensure_worker_session(
        sess_slot: &mut Option<AgentSession>,
    ) -> Result<&mut AgentSession, String> {
        if sess_slot.is_none() {
            match AgentSession::connect() {
                Ok(s) => *sess_slot = Some(s),
                Err(e) => {
                    if let Ok(mut sh) = SHARED.write() {
                        sh.connected = false;
                        sh.last_error = Some(e.clone());
                    }
                    notify_ui_state_changed(true);
                    return Err(e);
                }
            }
        }
        Ok(sess_slot.as_mut().unwrap())
    }

    pub fn spawn_worker() -> Sender<WorkerCommand> {
        let (tx, rx) = mpsc::channel::<WorkerCommand>();
        std::thread::Builder::new()
            .name("nyx-amp-agent".to_string())
            .spawn(move || unsafe {
                let _com = ComGuard::init_mta();
                let _ = init_process_com_security();
                let mut session: Option<AgentSession> = None;

                loop {
                    let pending = if session.as_ref().is_some_and(|s| s.watch.is_some()) {
                        match rx.recv_timeout(Duration::from_secs(2)) {
                            Ok(cmd) => Some(cmd),
                            Err(mpsc::RecvTimeoutError::Timeout) => None,
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        match rx.recv() {
                            Ok(cmd) => Some(cmd),
                            Err(_) => break,
                        }
                    };
                    if session.as_ref().and_then(|s| s.watch.as_ref()).is_some_and(AgentWatch::exited) {
                        session = None;
                        if let Ok(mut sh) = SHARED.write() {
                            sh.agent_pid = None;
                            sh.last_error = Some("Apple Music 播放服務已結束".into());
                        }
                        notify_ui_state_changed(true);
                    }
                    let Some(cmd) = pending else { continue };
                    match cmd {
                        WorkerCommand::Connect { reply } => {
                            let res = ensure_worker_session(&mut session).map(|_| ());
                            let _ = reply.send(res);
                        }
                        WorkerCommand::PlayTracks {
                            tracks,
                            start_index,
                            shuffle,
                            start_playing,
                            reply,
                        } => {
                            let res = match ensure_worker_session(&mut session) {
                                Ok(sess) => {
                                    let first = sess.play_tracks(
                                        tracks.clone(),
                                        start_index,
                                        shuffle,
                                        start_playing,
                                    );
                                    if first.is_err() {
                                        // Reconnect once if AMPLibraryAgent died externally
                                        session = None;
                                        match ensure_worker_session(&mut session) {
                                            Ok(s2) => s2.play_tracks(tracks, start_index, shuffle, start_playing),
                                            Err(e) => Err(e),
                                        }
                                    } else {
                                        first
                                    }
                                }
                                Err(e) => Err(e),
                            };
                            let _ = reply.send(res);
                        }
                        WorkerCommand::PlayQueueIndex { index, reply } => {
                            let res = ensure_worker_session(&mut session)
                                .and_then(|sess| sess.play_at(index));
                            let _ = reply.send(res);
                        }
                        WorkerCommand::EditQueue { edit, reply } => {
                            let res = ensure_worker_session(&mut session)
                                .and_then(|sess| sess.edit_queue(&edit));
                            if res.is_err() {
                                // Makes the UI drop the edit it already shows.
                                if let Ok(mut s) = SHARED.write() {
                                    s.queue_rev += 1;
                                }
                                notify_ui_state_changed(true);
                            }
                            let _ = reply.send(res);
                        }
                        WorkerCommand::ExtendQueue => {
                            if let Some(ref mut sess) = session {
                                if let Err(e) = sess.extend_queue() {
                                    eprintln!("[am] extending the queue failed: {e}");
                                }
                            }
                        }
                        WorkerCommand::FinishQueue => {
                            if let Some(ref mut sess) = session {
                                let _ = sess.exec_playback_cmd(sess.cmds.pause, None);
                            }
                        }
                        WorkerCommand::QueueTrack {
                            track,
                            play_next,
                            reply,
                        } => {
                            let res = match ensure_worker_session(&mut session) {
                                Ok(sess) => sess.queue_track(track, play_next),
                                Err(e) => Err(e),
                            };
                            let _ = reply.send(res);
                        }
                        WorkerCommand::Control {
                            action,
                            value,
                            reply,
                        } => {
                            if session.is_none() && action == "volume" {
                                if let Ok(mut s) = SHARED.write() {
                                    s.volume = value.unwrap_or(1.0).clamp(0.0, 1.0);
                                }
                                notify_ui_state_changed(false);
                                let _ = reply.send(Ok(()));
                                continue;
                            }
                            if session.is_none()
                                && matches!(action.as_str(), "pause" | "next" | "prev" | "seek")
                            {
                                let _ = reply.send(Ok(()));
                                continue;
                            }
                            let res = match ensure_worker_session(&mut session) {
                                Ok(sess) => {
                                    let r = sess.control(&action, value);
                                    if r.is_err() {
                                        session = None;
                                        match ensure_worker_session(&mut session) {
                                            Ok(s2) => s2.control(&action, value),
                                            Err(e) => Err(e),
                                        }
                                    } else {
                                        r
                                    }
                                }
                                Err(e) => Err(e),
                            };
                            let _ = reply.send(res);
                        }
                        WorkerCommand::Disconnect { reply } => {
                            if let Some(ref mut sess) = session {
                                let _ = sess.exec_playback_cmd(sess.cmds.pause, None);
                            }
                            session = None;
                            notify_ui_state_changed(true);
                            let _ = reply.send(());
                        }
                    }
                }
                drop(session);
            })
            .expect("spawn nyx-amp-agent thread");
        tx
    }
}

#[cfg(not(target_os = "windows"))]
mod win_com {
    use super::*;
    pub fn init_process_com_security() -> i32 {
        0
    }
    pub fn spawn_worker() -> Sender<WorkerCommand> {
        let (tx, rx) = mpsc::channel::<WorkerCommand>();
        std::thread::spawn(move || {
            while let Ok(cmd) = rx.recv() {
                match cmd {
                    WorkerCommand::Connect { reply } => {
                        let _ = reply.send(Err("原生 AMPLibraryAgent 僅支援 Windows".to_string()));
                    }
                    WorkerCommand::PlayTracks { reply, .. }
                    | WorkerCommand::PlayQueueIndex { reply, .. }
                    | WorkerCommand::QueueTrack { reply, .. }
                    | WorkerCommand::EditQueue { reply, .. }
                    | WorkerCommand::Control { reply, .. } => {
                        let _ = reply.send(Err("原生 AMPLibraryAgent 僅支援 Windows".to_string()));
                    }
                    WorkerCommand::ExtendQueue | WorkerCommand::FinishQueue => {}
                    WorkerCommand::Disconnect { reply } => {
                        let _ = reply.send(());
                    }
                }
            }
        });
        tx
    }
}

static WORKER_TX: Lazy<Mutex<Sender<WorkerCommand>>> =
    Lazy::new(|| Mutex::new(win_com::spawn_worker()));

pub fn init_process_com_security() -> i32 {
    win_com::init_process_com_security()
}

/// Sends a command without waiting, for use from playback event callbacks.
fn post_cmd(cmd: WorkerCommand) {
    if let Ok(tx) = WORKER_TX.lock() {
        let _ = tx.send(cmd);
    }
}

pub fn edit_queue(edit: QueueEdit) -> Result<(), String> {
    send_cmd(|reply| WorkerCommand::EditQueue { edit, reply })?
}

fn send_cmd<T>(build: impl FnOnce(Sender<T>) -> WorkerCommand) -> Result<T, String> {
    let (reply_tx, reply_rx) = mpsc::channel();
    let tx = WORKER_TX
        .lock()
        .map_err(|_| "AMPLibraryAgent 工作執行緒鎖定失敗".to_string())?
        .clone();
    tx.send(build(reply_tx))
        .map_err(|_| "AMPLibraryAgent 工作執行緒已停止".to_string())?;
    reply_rx
        .recv_timeout(Duration::from_secs(25))
        .map_err(|_| "等待 AMPLibraryAgent 回應逾時".to_string())
}

pub fn connect() -> Result<(), String> {
    send_cmd(|reply| WorkerCommand::Connect { reply })?
}

pub fn play_tracks(
    tracks: Vec<AgentTrack>,
    start_index: usize,
    shuffle: bool,
    start_playing: bool,
) -> Result<(), String> {
    send_cmd(|reply| WorkerCommand::PlayTracks {
        tracks,
        start_index,
        shuffle,
        start_playing,
        reply,
    })?
}

pub fn play_queue_index(index: usize) -> Result<(), String> {
    send_cmd(|reply| WorkerCommand::PlayQueueIndex { index, reply })?
}

pub fn queue_track(track: AgentTrack, play_next: bool) -> Result<(), String> {
    send_cmd(|reply| WorkerCommand::QueueTrack {
        track,
        play_next,
        reply,
    })?
}

pub fn control(action: &str, value: Option<f64>) -> Result<(), String> {
    send_cmd(|reply| WorkerCommand::Control {
        action: action.to_string(),
        value,
        reply,
    })?
}

pub fn disconnect() {
    let _ = send_cmd(|reply| WorkerCommand::Disconnect { reply });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn live_verify_native_backend() {
        let sec_hr = init_process_com_security();
        println!("COM security hr = 0x{:08X}", sec_hr as u32);

        connect().expect("AMPLibraryAgent COM connect should succeed");
        let snap = get_snapshot();
        println!(
            "AMPLibraryAgent connected={} pid={:?} version={:?}",
            snap.connected, snap.agent_pid, snap.package_version
        );
        assert!(snap.connected, "expected connected=true");
        assert!(snap.agent_pid.is_some(), "expected agent_pid");

        let rt = tokio::runtime::Runtime::new().unwrap();
        let search_res = rt
            .block_on(async {
                let dev = crate::am_api::ensure_dev_token(false).await?;
                assert!(dev.starts_with("eyJ"), "expected JWT dev token");
                println!("Fetched Apple Music developerToken (len={})", dev.len());
                crate::am_api::rpc_search(&serde_json::json!({ "term": "Daft Punk", "lang": "zh-TW" })).await
            })
            .expect("direct Rust Apple Music API search should succeed");
        let song_count = search_res
            .get("songs")
            .and_then(|v| v.as_array())
            .map(|a| a.len())
            .unwrap_or(0);
        println!("Direct Rust amp-api search returned {song_count} songs");
        assert!(song_count > 0, "expected search songs > 0");

        disconnect();
    }

    fn songs(ids: &[&str]) -> Vec<AgentTrack> {
        ids.iter()
            .map(|id| AgentTrack {
                id: id.to_string(),
                catalog_id: id.to_string(),
                ..Default::default()
            })
            .collect()
    }

    fn ids(queue: &[AgentTrack]) -> Vec<&str> {
        queue.iter().map(|t| t.id.as_str()).collect()
    }

    #[test]
    fn queue_poll_skips_unchanged_tracks_and_refreshes_edits() {
        let mut s = SharedState::new();
        s.queue = songs(&["a"; 150]);
        s.now_playing = Some(s.queue[0].clone());
        let prev = s.to_snapshot();
        assert_eq!(prev.queue.len(), 100);
        assert!(s.can_reuse_queue(&prev));
        assert!(s.snapshot_with_queue(false).queue.is_empty());
        s.queue_rev += 1;
        assert!(!s.can_reuse_queue(&prev));
    }

    #[test]
    fn queue_poll_tracks_duplicate_positions_and_window() {
        let mut s = SharedState::new();
        s.queue = songs(&["a"; 150]);
        s.now_playing = Some(s.queue[0].clone());
        let prev = s.to_snapshot();
        s.queue_pos = 1;
        assert!(!s.can_reuse_queue(&prev));
        let next = s.to_snapshot();
        assert!(next.queue[1].is_current);
        s.now_playing = None;
        assert!(!s.can_reuse_queue(&next));
        let stopped = s.to_snapshot();
        s.queue_pos = 24;
        assert!(!s.can_reuse_queue(&stopped));
        assert_eq!(s.to_snapshot().queue[0].queue_index, 14);
    }

    #[test]
    fn a_batch_keeps_played_songs_and_the_order_of_the_selection() {
        let batch = |expected: &[&str], offsets: &[usize], front| QueueEdit::Batch {
            expected: expected.iter().map(|id| id.to_string()).collect(),
            offsets: offsets.to_vec(),
            front,
        };
        let mut q = songs(&["0", "1", "2", "3", "2", "4"]);
        let edit = batch(&["2", "3", "2", "4"], &[1, 3], true);
        apply_queue_edit(&mut q, 2, &edit).unwrap();
        assert_eq!(ids(&q), ["0", "1", "3", "4", "2", "2"]);
        // The queue no longer looks like what was selected.
        assert!(apply_queue_edit(&mut q, 2, &edit).is_err());
        assert_eq!(ids(&q), ["0", "1", "3", "4", "2", "2"]);
        apply_queue_edit(&mut q, 2, &batch(&["3", "4", "2", "2"], &[0, 2], false)).unwrap();
        assert_eq!(ids(&q), ["0", "1", "4", "2"]);
    }

    #[test]
    fn queue_edits_follow_the_song_and_keep_played_ones() {
        let mv = |from, to, id: &str| QueueEdit::Move { from, to, id: id.to_string() };
        let rm = |index, id: &str| QueueEdit::Remove { index, id: id.to_string() };

        let mut q = songs(&["1", "2", "3", "4", "5"]);
        apply_queue_edit(&mut q, 1, &mv(4, 1, "5")).unwrap();
        assert_eq!(ids(&q), ["1", "5", "2", "3", "4"]);
        apply_queue_edit(&mut q, 1, &mv(1, 4, "5")).unwrap();
        assert_eq!(ids(&q), ["1", "2", "3", "4", "5"]);
        apply_queue_edit(&mut q, 1, &rm(2, "3")).unwrap();
        assert_eq!(ids(&q), ["1", "2", "4", "5"]);

        // The queue lost its first row after the user grabbed "5" at 3 to drop it at 2.
        q.remove(0);
        apply_queue_edit(&mut q, 1, &mv(3, 2, "5")).unwrap();
        assert_eq!(ids(&q), ["2", "5", "4"]);

        // Never in front of, or out of, the part already played.
        apply_queue_edit(&mut q, 1, &mv(2, 0, "4")).unwrap();
        assert_eq!(ids(&q), ["2", "4", "5"]);
        assert!(apply_queue_edit(&mut q, 1, &rm(0, "2")).is_err());
        assert!(apply_queue_edit(&mut q, 1, &rm(1, "9")).is_err());
        assert_eq!(ids(&q), ["2", "4", "5"]);

        // Of two equal songs, the one that was picked.
        let mut q = songs(&["1", "2", "3", "2"]);
        apply_queue_edit(&mut q, 1, &rm(3, "2")).unwrap();
        assert_eq!(ids(&q), ["1", "2", "3"]);
    }

    #[test]
    fn leftover_songs_do_not_play_after_an_edit() {
        let mut s = SharedState::new();
        s.queue = songs(&["1", "3", "2"]);
        let to = |id: &'static str| move |t: &AgentTrack| t.id == id;
        assert_eq!(s.stale_advance(true, to("3")), StaleAdvance::Follow(1));
        assert_eq!(s.stale_advance(true, to("2")), StaleAdvance::Replay(1));
        // The engine renumbered its queue while the song kept playing.
        assert_eq!(s.stale_advance(false, to("1")), StaleAdvance::Follow(0));

        s.queue_pos = 2;
        assert_eq!(s.stale_advance(true, to("2")), StaleAdvance::Finish);
        s.repeat_mode = 1;
        assert_eq!(s.stale_advance(true, to("2")), StaleAdvance::Follow(2));
        s.repeat_mode = 2;
        assert_eq!(s.stale_advance(true, to("3")), StaleAdvance::Replay(0));
    }

    #[test]
    fn shown_queue_is_a_window_around_the_current_song() {
        let all: Vec<String> = (1..=300).map(|n| n.to_string()).collect();
        let mut s = SharedState::new();
        s.queue = songs(&all.iter().map(String::as_str).collect::<Vec<_>>());
        s.queue_pos = 150;
        s.now_playing = Some(s.queue[150].clone());
        let shown = s.to_snapshot().queue;
        assert_eq!(shown.len(), 100);
        assert_eq!(shown[0].queue_index, 140);
        assert!(shown[10].is_current && shown[10].track.id == "151");
    }

    #[test]
    fn ui_volume_taper_is_clamped_and_perceptual() {
        assert_eq!(ui_volume_to_amp_gain(-0.5), 0.0);
        assert_eq!(ui_volume_to_amp_gain(0.0), 0.0);
        assert!((ui_volume_to_amp_gain(0.5) - 0.25).abs() < 1e-12);
        assert!((ui_volume_to_amp_gain(0.75) - 0.5625).abs() < 1e-12);
        assert_eq!(ui_volume_to_amp_gain(1.0), 1.0);
        assert_eq!(ui_volume_to_amp_gain(2.0), 1.0);
        assert!(ui_volume_to_amp_gain(0.3) < ui_volume_to_amp_gain(0.6));
        assert!(ui_volume_to_amp_gain(0.6) < ui_volume_to_amp_gain(0.9));
    }
}
