// Native Windows System Media Transport Controls (SMTC) bridge for Nyx Native.
// Broadcasts playback metadata, artwork thumbnail, play/pause status, shuffle/repeat,
// and timeline position to Windows 11 Quick Settings, Lock Screen, hardware/Bluetooth
// media keys, and third-party media bars (e.g. AFMediaBar / Melos).

use crate::state::UiMsg;
use std::sync::mpsc::Sender;
use std::time::Instant;
use windows::core::{HSTRING, Ref};
use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
use windows::Media::{
    AutoRepeatModeChangeRequestedEventArgs, MediaPlaybackAutoRepeatMode, MediaPlaybackStatus,
    MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
    ShuffleEnabledChangeRequestedEventArgs, SystemMediaTransportControls,
    SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

const TICKS_PER_SEC: f64 = 10_000_000.0;
const MAX_DURATION_SEC: f64 = 86_400.0;

#[derive(Clone, Debug, PartialEq)]
pub enum SmtcCommand {
    Play,
    Pause,
    Next,
    Prev,
    Seek(f64),
    SetShuffle(bool),
    SetRepeat(u8),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SmtcMetadata {
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork_url: String,
}

pub fn secs_to_timespan(sec: f64) -> TimeSpan {
    if !sec.is_finite() || sec <= 0.0 {
        return TimeSpan { Duration: 0 };
    }
    let clamped = sec.min(MAX_DURATION_SEC);
    TimeSpan {
        Duration: (clamped * TICKS_PER_SEC).round() as i64,
    }
}

pub fn timespan_to_secs(ts: TimeSpan) -> f64 {
    if ts.Duration <= 0 {
        return 0.0;
    }
    (ts.Duration as f64) / TICKS_PER_SEC
}

#[allow(clippy::too_many_arguments)]
pub fn should_push_timeline(
    force: bool,
    track_changed: bool,
    playing_changed: bool,
    playing: bool,
    pos_sec: f64,
    dur_sec: f64,
    last_pos_sec: f64,
    last_dur_sec: f64,
    elapsed_sec: f64,
) -> bool {
    if !dur_sec.is_finite() || dur_sec <= 0.0 {
        return false;
    }
    if force || track_changed || playing_changed || (dur_sec - last_dur_sec).abs() > 0.5 {
        return true;
    }
    if playing {
        let expected = last_pos_sec + elapsed_sec.max(0.0);
        (pos_sec - expected).abs() > 1.2 || elapsed_sec >= 5.0
    } else {
        (pos_sec - last_pos_sec).abs() > 0.8
    }
}

fn repeat_mode_to_winrt(mode: u8) -> MediaPlaybackAutoRepeatMode {
    match mode {
        1 => MediaPlaybackAutoRepeatMode::Track,
        2 => MediaPlaybackAutoRepeatMode::List,
        _ => MediaPlaybackAutoRepeatMode::None,
    }
}

fn repeat_mode_from_winrt(mode: MediaPlaybackAutoRepeatMode) -> u8 {
    match mode {
        MediaPlaybackAutoRepeatMode::Track => 1,
        MediaPlaybackAutoRepeatMode::List => 2,
        _ => 0,
    }
}

pub struct SmtcBridge {
    controls: SystemMediaTransportControls,
    btn_token: i64,
    seek_token: i64,
    shuffle_token: i64,
    repeat_token: i64,
    last_meta: Option<SmtcMetadata>,
    last_playing: Option<bool>,
    last_connected: bool,
    last_shuffle: Option<bool>,
    last_repeat: Option<u8>,
    last_timeline_at: Instant,
    last_timeline_pos: f64,
    last_timeline_dur: f64,
    cleared: bool,
}

impl SmtcBridge {
    pub fn new(hwnd: HWND, wake_msg: u32, tx: Sender<UiMsg>) -> Option<Self> {
        let interop =
            match windows::core::factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>() {
                Ok(i) => i,
                Err(e) => {
                    eprintln!("[smtc] failed to acquire SMTC interop factory: {e}");
                    return None;
                }
            };
        let controls: SystemMediaTransportControls = match unsafe { interop.GetForWindow(hwnd) } {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[smtc] GetForWindow failed: {e}");
                return None;
            }
        };

        let _ = controls.SetIsEnabled(true);
        let _ = controls.SetIsPlayEnabled(true);
        let _ = controls.SetIsPauseEnabled(true);
        let _ = controls.SetIsNextEnabled(true);
        let _ = controls.SetIsPreviousEnabled(true);
        let _ = controls.SetIsStopEnabled(true);
        let _ = controls.SetPlaybackStatus(MediaPlaybackStatus::Closed);

        let hwnd_raw = hwnd.0 as isize;
        let send_cmd = move |tx: &Sender<UiMsg>, cmd: SmtcCommand| {
            let _ = tx.send(UiMsg::SmtcCmd(cmd));
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut core::ffi::c_void)),
                    wake_msg,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        };

        let tx_btn = tx.clone();
        let send_btn = send_cmd;
        let btn_token = controls
            .ButtonPressed(&TypedEventHandler::<
                SystemMediaTransportControls,
                SystemMediaTransportControlsButtonPressedEventArgs,
            >::new(move |_, args: Ref<'_, SystemMediaTransportControlsButtonPressedEventArgs>| {
                let Some(args) = args.as_ref() else {
                    return Ok(());
                };
                let btn = args.Button()?;
                let cmd = match btn {
                    SystemMediaTransportControlsButton::Play => Some(SmtcCommand::Play),
                    SystemMediaTransportControlsButton::Pause
                    | SystemMediaTransportControlsButton::Stop => Some(SmtcCommand::Pause),
                    SystemMediaTransportControlsButton::Next => Some(SmtcCommand::Next),
                    SystemMediaTransportControlsButton::Previous => Some(SmtcCommand::Prev),
                    _ => None,
                };
                if let Some(c) = cmd {
                    send_btn(&tx_btn, c);
                }
                Ok(())
            }))
            .unwrap_or(0);

        let tx_seek = tx.clone();
        let send_seek = send_cmd;
        let seek_token = controls
            .PlaybackPositionChangeRequested(&TypedEventHandler::<
                SystemMediaTransportControls,
                PlaybackPositionChangeRequestedEventArgs,
            >::new(move |_, args: Ref<'_, PlaybackPositionChangeRequestedEventArgs>| {
                let Some(args) = args.as_ref() else {
                    return Ok(());
                };
                if let Ok(ts) = args.RequestedPlaybackPosition() {
                    send_seek(&tx_seek, SmtcCommand::Seek(timespan_to_secs(ts)));
                }
                Ok(())
            }))
            .unwrap_or(0);

        let tx_shuf = tx.clone();
        let send_shuf = send_cmd;
        let shuffle_token = controls
            .ShuffleEnabledChangeRequested(&TypedEventHandler::<
                SystemMediaTransportControls,
                ShuffleEnabledChangeRequestedEventArgs,
            >::new(move |_, args: Ref<'_, ShuffleEnabledChangeRequestedEventArgs>| {
                let Some(args) = args.as_ref() else {
                    return Ok(());
                };
                if let Ok(en) = args.RequestedShuffleEnabled() {
                    send_shuf(&tx_shuf, SmtcCommand::SetShuffle(en));
                }
                Ok(())
            }))
            .unwrap_or(0);

        let tx_rep = tx;
        let send_rep = send_cmd;
        let repeat_token = controls
            .AutoRepeatModeChangeRequested(&TypedEventHandler::<
                SystemMediaTransportControls,
                AutoRepeatModeChangeRequestedEventArgs,
            >::new(move |_, args: Ref<'_, AutoRepeatModeChangeRequestedEventArgs>| {
                let Some(args) = args.as_ref() else {
                    return Ok(());
                };
                if let Ok(m) = args.RequestedAutoRepeatMode() {
                    send_rep(&tx_rep, SmtcCommand::SetRepeat(repeat_mode_from_winrt(m)));
                }
                Ok(())
            }))
            .unwrap_or(0);

        Some(Self {
            controls,
            btn_token,
            seek_token,
            shuffle_token,
            repeat_token,
            last_meta: None,
            last_playing: None,
            last_connected: false,
            last_shuffle: None,
            last_repeat: None,
            last_timeline_at: Instant::now(),
            last_timeline_pos: 0.0,
            last_timeline_dur: 0.0,
            cleared: false,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync(
        &mut self,
        meta: Option<&SmtcMetadata>,
        playing: bool,
        pos_sec: f64,
        dur_sec: f64,
        shuffle: bool,
        repeat_mode: u8,
        force: bool,
    ) {
        let Some(m) = meta else {
            if self.last_connected || force {
                let _ = self.controls.SetPlaybackStatus(MediaPlaybackStatus::Closed);
                if let Ok(updater) = self.controls.DisplayUpdater() {
                    let _ = updater.ClearAll();
                    let _ = updater.Update();
                }
                self.last_meta = None;
                self.last_playing = None;
                self.last_connected = false;
                self.last_shuffle = None;
                self.last_repeat = None;
                self.last_timeline_pos = 0.0;
                self.last_timeline_dur = 0.0;
            }
            return;
        };

        let track_changed = self.last_meta.as_ref() != Some(m);
        if track_changed || force {
            if let Ok(updater) = self.controls.DisplayUpdater() {
                let _ = updater.SetType(MediaPlaybackType::Music);
                if let Ok(props) = updater.MusicProperties() {
                    let _ = props.SetTitle(&HSTRING::from(m.title.as_str()));
                    let _ = props.SetArtist(&HSTRING::from(m.artist.as_str()));
                    let _ = props.SetAlbumTitle(&HSTRING::from(m.album.as_str()));
                }
                if m.artwork_url.starts_with("http://") || m.artwork_url.starts_with("https://") {
                    if let Ok(uri) = Uri::CreateUri(&HSTRING::from(m.artwork_url.as_str())) {
                        if let Ok(thumb) = RandomAccessStreamReference::CreateFromUri(&uri) {
                            let _ = updater.SetThumbnail(&thumb);
                        }
                    } else {
                        let _ = updater.SetThumbnail(None::<&RandomAccessStreamReference>);
                    }
                } else {
                    let _ = updater.SetThumbnail(None::<&RandomAccessStreamReference>);
                }
                let _ = updater.Update();
            }
            self.last_meta = Some(m.clone());
            self.last_connected = true;
        }

        let playing_changed = self.last_playing != Some(playing);
        if playing_changed || track_changed || force {
            let status = if playing {
                MediaPlaybackStatus::Playing
            } else {
                MediaPlaybackStatus::Paused
            };
            let _ = self.controls.SetPlaybackStatus(status);
            self.last_playing = Some(playing);
        }

        if self.last_shuffle != Some(shuffle) || force {
            let _ = self.controls.SetShuffleEnabled(shuffle);
            self.last_shuffle = Some(shuffle);
        }

        if self.last_repeat != Some(repeat_mode) || force {
            let _ = self
                .controls
                .SetAutoRepeatMode(repeat_mode_to_winrt(repeat_mode));
            self.last_repeat = Some(repeat_mode);
        }

        let now = Instant::now();
        let elapsed = now.duration_since(self.last_timeline_at).as_secs_f64();
        if should_push_timeline(
            force,
            track_changed,
            playing_changed,
            playing,
            pos_sec,
            dur_sec,
            self.last_timeline_pos,
            self.last_timeline_dur,
            elapsed,
        ) {
            if let Ok(tp) = SystemMediaTransportControlsTimelineProperties::new() {
                let dur = dur_sec.max(0.0);
                let pos = pos_sec.clamp(0.0, dur);
                let _ = tp.SetStartTime(secs_to_timespan(0.0));
                let _ = tp.SetMinSeekTime(secs_to_timespan(0.0));
                let _ = tp.SetEndTime(secs_to_timespan(dur));
                let _ = tp.SetMaxSeekTime(secs_to_timespan(dur));
                let _ = tp.SetPosition(secs_to_timespan(pos));
                let _ = self.controls.UpdateTimelineProperties(&tp);
                self.last_timeline_at = now;
                self.last_timeline_pos = pos;
                self.last_timeline_dur = dur;
            }
        }
    }

    pub fn clear(&mut self) {
        if self.cleared {
            return;
        }
        self.cleared = true;
        if self.btn_token != 0 {
            let _ = self.controls.RemoveButtonPressed(self.btn_token);
            self.btn_token = 0;
        }
        if self.seek_token != 0 {
            let _ = self
                .controls
                .RemovePlaybackPositionChangeRequested(self.seek_token);
            self.seek_token = 0;
        }
        if self.shuffle_token != 0 {
            let _ = self
                .controls
                .RemoveShuffleEnabledChangeRequested(self.shuffle_token);
            self.shuffle_token = 0;
        }
        if self.repeat_token != 0 {
            let _ = self
                .controls
                .RemoveAutoRepeatModeChangeRequested(self.repeat_token);
            self.repeat_token = 0;
        }
        let _ = self.controls.SetPlaybackStatus(MediaPlaybackStatus::Closed);
        let _ = self.controls.SetIsEnabled(false);
    }
}

impl Drop for SmtcBridge {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timespan_conversion_handles_normal_and_edge_values() {
        assert_eq!(secs_to_timespan(0.0).Duration, 0);
        assert_eq!(secs_to_timespan(-5.0).Duration, 0);
        assert_eq!(secs_to_timespan(f64::NAN).Duration, 0);
        assert_eq!(secs_to_timespan(f64::INFINITY).Duration, 0);
        let ts = secs_to_timespan(12.5);
        assert_eq!(ts.Duration, 125_000_000);
        assert!((timespan_to_secs(ts) - 12.5).abs() < 1e-6);
        assert_eq!(timespan_to_secs(TimeSpan { Duration: -10 }), 0.0);
        assert_eq!(secs_to_timespan(999_999.0).Duration, 86_400 * 10_000_000);
    }

    #[test]
    fn timeline_push_policy_deduplicates_and_detects_seek_or_drift() {
        // Zero duration never pushes
        assert!(!should_push_timeline(true, true, true, true, 0.0, 0.0, 0.0, 0.0, 10.0));
        // Normal steady playback after 0.5s does not spam
        assert!(!should_push_timeline(false, false, false, true, 10.5, 200.0, 10.0, 200.0, 0.5));
        // Drift/seek > 1.2s pushes immediately
        assert!(should_push_timeline(false, false, false, true, 25.0, 200.0, 10.0, 200.0, 0.5));
        // Periodic 5s keep-alive pushes
        assert!(should_push_timeline(false, false, false, true, 15.0, 200.0, 10.0, 200.0, 5.0));
        // Track change or playing toggle pushes immediately
        assert!(should_push_timeline(false, true, false, true, 0.0, 180.0, 10.0, 200.0, 0.1));
        assert!(should_push_timeline(false, false, true, false, 10.0, 200.0, 10.0, 200.0, 0.1));
        // Paused small jitter ignored, large seek pushed
        assert!(!should_push_timeline(false, false, false, false, 10.2, 200.0, 10.0, 200.0, 10.0));
        assert!(should_push_timeline(false, false, false, false, 15.0, 200.0, 10.0, 200.0, 0.2));
    }
}
