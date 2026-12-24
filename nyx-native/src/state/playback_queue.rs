use super::*;

/// Playback commands are executed strictly in submission order by a single
/// worker task (see `run_playback_queue`), so rapid play/pause/next/seek/
/// volume clicks can no longer race each other via independent spawns.
pub(crate) enum PlaybackCmd {
    SpotifyControl {
        action: String,
        value: Option<f64>,
        starting_play: bool,
    },
    AppleControl {
        action: String,
        value: Option<f64>,
    },
    SpotifyPlayTracks {
        tracks: Vec<AgentTrack>,
        start_index: usize,
        shuffle: bool,
        pref_dev: Option<String>,
    },
    ApplePlayTracks {
        tracks: Vec<AgentTrack>,
        start_index: usize,
        shuffle: bool,
    },
    SpotifyPlayCollection {
        col_type: String,
        id: String,
        pref_dev: Option<String>,
    },
    ApplePlayCollection {
        col_type: String,
        id: String,
        is_station: bool,
    },
    SpotifyQueueIndex {
        idx: usize,
    },
    SpotifyQueueEdit(QueueEdit),
    AppleQueueEdit(QueueEdit),
    SpotifyTransfer {
        device_id: String,
        device_name: String,
        play_now: bool,
    },
}

impl PlaybackCmd {
    /// Seek/volume commands coalesce: only the latest pending value of the
    /// same kind on the same platform is worth sending to the engine.
    fn coalesce_key(&self) -> Option<(&'static str, &'static str)> {
        match self {
            PlaybackCmd::SpotifyControl { action, .. } if action == "seek" => {
                Some(("spotify", "seek"))
            }
            PlaybackCmd::SpotifyControl { action, .. } if action == "volume" => {
                Some(("spotify", "volume"))
            }
            PlaybackCmd::AppleControl { action, .. } if action == "seek" => {
                Some(("apple", "seek"))
            }
            PlaybackCmd::AppleControl { action, .. } if action == "volume" => {
                Some(("apple", "volume"))
            }
            _ => None,
        }
    }
}

pub(super) fn next_playback_seq(seq: &AtomicU64) -> u64 {
    seq.fetch_add(1, Ordering::SeqCst) + 1
}

/// Delayed authoritative playback refresh after a control/play command.
/// Detached from the command queue so the sleep does not block later
/// commands; the generation is assigned when the fetch starts, so a newer
/// push event or poll arriving in between wins over this refresh.
fn spawn_spotify_playback_refresh(
    tx: Sender<UiMsg>,
    seq: Arc<AtomicU64>,
    delay: Duration,
) {
    tokio::spawn(async move {
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        let gen = next_playback_seq(&seq);
        if let Ok(pb) = spotify_api::get_playback_state().await {
            let _ = tx.send(UiMsg::SpotifyPlaybackLoaded { gen, state: pb });
        }
    });
}

pub(super) async fn run_playback_queue(
    mut rx: tokio::sync::mpsc::UnboundedReceiver<PlaybackCmd>,
    tx: Sender<UiMsg>,
    sp_seq: Arc<AtomicU64>,
) {
    let mut pending: VecDeque<PlaybackCmd> = VecDeque::new();
    loop {
        let cmd = match pending.pop_front() {
            Some(c) => c,
            None => match rx.recv().await {
                Some(c) => c,
                None => return,
            },
        };
        // Drain everything already queued and drop superseded seek/volume
        // values (a later same-kind command in the queue wins).
        while let Ok(c) = rx.try_recv() {
            pending.push_back(c);
        }
        let cmd = if let Some(key) = cmd.coalesce_key() {
            if pending.iter().any(|c| c.coalesce_key() == Some(key)) {
                continue;
            }
            cmd
        } else {
            cmd
        };
        match cmd {
            PlaybackCmd::SpotifyControl {
                action,
                value,
                starting_play,
            } => {
                if starting_play {
                    let _ =
                        tokio::task::spawn_blocking(|| am_agent::control("pause", None)).await;
                }
                match spotify_api::control(&action, value).await {
                    Ok(_) => {
                        if !spotify_soloist::is_ready() {
                            spawn_spotify_playback_refresh(
                                tx.clone(),
                                Arc::clone(&sp_seq),
                                Duration::from_millis(320),
                            );
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("Spotify 控制失敗：{e}"),
                            is_error: true,
                        });
                        spawn_spotify_playback_refresh(
                            tx.clone(),
                            Arc::clone(&sp_seq),
                            Duration::ZERO,
                        );
                    }
                }
            }
            PlaybackCmd::AppleControl { action, value } => {
                let _ = tokio::task::spawn_blocking(move || am_agent::control(&action, value))
                    .await;
            }
            PlaybackCmd::SpotifyPlayTracks {
                tracks,
                start_index,
                shuffle,
                pref_dev,
            } => {
                let _ = tokio::task::spawn_blocking(|| am_agent::control("pause", None)).await;
                match spotify_api::play_tracks(&tracks, start_index, shuffle, pref_dev.as_deref())
                    .await
                {
                    Ok(_) => spawn_spotify_playback_refresh(
                        tx.clone(),
                        Arc::clone(&sp_seq),
                        Duration::from_millis(450),
                    ),
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("Spotify 播放失敗：{e}"),
                            is_error: true,
                        });
                    }
                }
            }
            PlaybackCmd::ApplePlayTracks {
                tracks,
                start_index,
                shuffle,
            } => {
                let res = tokio::task::spawn_blocking(move || {
                    am_agent::play_tracks(tracks, start_index, shuffle, true)
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
                if let Err(e) = res {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("播放失敗：{e}"),
                        is_error: true,
                    });
                }
            }
            PlaybackCmd::SpotifyPlayCollection {
                col_type,
                id,
                pref_dev,
            } => {
                let _ = tokio::task::spawn_blocking(|| am_agent::control("pause", None)).await;
                match spotify_api::play_collection(&col_type, &id, pref_dev.as_deref()).await {
                    Ok(_) => spawn_spotify_playback_refresh(
                        tx.clone(),
                        Arc::clone(&sp_seq),
                        Duration::from_millis(450),
                    ),
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("Spotify 播放失敗：{e}"),
                            is_error: true,
                        });
                    }
                }
            }
            PlaybackCmd::ApplePlayCollection {
                col_type,
                id,
                is_station,
            } => {
                let res: Result<Vec<AgentTrack>, String> = if is_station {
                    am_api::fetch_station_tracks(&id).await
                } else {
                    am_api::fetch_collection_tracks(&col_type, &id, Some("zh-TW"), am_api::MAX_TRACK_PAGES)
                        .await
                        .map(|(_obj, tr)| tr)
                };
                match res {
                    Ok(tracks) => {
                        if !tracks.is_empty() {
                            let play_res = tokio::task::spawn_blocking(move || {
                                am_agent::play_tracks(tracks, 0, false, true)
                            })
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()));
                            if let Err(e) = play_res {
                                let _ = tx.send(UiMsg::Toast {
                                    text: format!("播放失敗：{e}"),
                                    is_error: true,
                                });
                            }
                        } else {
                            let _ = tx.send(UiMsg::Toast {
                                text: "目前沒有可播放的曲目".to_string(),
                                is_error: true,
                            });
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("無法播放：{e}"),
                            is_error: true,
                        });
                    }
                }
            }
            PlaybackCmd::SpotifyQueueIndex { idx } => {
                if let Err(e) = spotify_soloist::play_queue_index(idx) {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("切換待播曲目失敗：{e}"),
                        is_error: true,
                    });
                }
            }
            PlaybackCmd::SpotifyQueueEdit(edit) => {
                let notice = match spotify_soloist::edit_queue(edit).await {
                    Ok(true) => None,
                    Ok(false) => Some((
                        "已更新待播清單，但只保留清單上看得到的歌曲".to_string(),
                        false,
                    )),
                    Err(e) => Some((format!("無法更新待播清單：{e}"), true)),
                };
                if let Some((text, is_error)) = notice {
                    let _ = tx.send(UiMsg::Toast { text, is_error });
                }
                spawn_spotify_playback_refresh(tx.clone(), Arc::clone(&sp_seq), Duration::ZERO);
            }
            PlaybackCmd::AppleQueueEdit(edit) => {
                let res = tokio::task::spawn_blocking(move || am_agent::edit_queue(edit))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()));
                if let Err(e) = res {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("無法更新待播清單：{e}"),
                        is_error: true,
                    });
                }
            }
            PlaybackCmd::SpotifyTransfer {
                device_id,
                device_name,
                play_now,
            } => match spotify_api::transfer_playback(&device_id, play_now).await {
                Ok(_) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("已切換 Spotify 播放裝置至「{device_name}」"),
                        is_error: false,
                    });
                    spawn_spotify_playback_refresh(
                        tx.clone(),
                        Arc::clone(&sp_seq),
                        Duration::from_millis(450),
                    );
                    let tx_dev = tx.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(450)).await;
                        if let Ok(devs) = spotify_api::get_devices().await {
                            let _ = tx_dev.send(UiMsg::SpotifyDevicesLoaded(devs));
                        }
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("切換裝置失敗：{e}"),
                        is_error: true,
                    });
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesce_key_separates_platforms_and_only_coalesces_seek_volume() {
        let sp_seek = PlaybackCmd::SpotifyControl {
            action: "seek".to_string(),
            value: Some(12.0),
            starting_play: false,
        };
        let sp_vol = PlaybackCmd::SpotifyControl {
            action: "volume".to_string(),
            value: Some(0.5),
            starting_play: false,
        };
        let am_seek = PlaybackCmd::AppleControl {
            action: "seek".to_string(),
            value: Some(30.0),
        };
        let am_vol = PlaybackCmd::AppleControl {
            action: "volume".to_string(),
            value: Some(0.8),
        };
        assert_eq!(sp_seek.coalesce_key(), Some(("spotify", "seek")));
        assert_eq!(sp_vol.coalesce_key(), Some(("spotify", "volume")));
        assert_eq!(am_seek.coalesce_key(), Some(("apple", "seek")));
        assert_eq!(am_vol.coalesce_key(), Some(("apple", "volume")));
        assert_ne!(sp_seek.coalesce_key(), am_seek.coalesce_key());
        assert_ne!(sp_vol.coalesce_key(), am_vol.coalesce_key());

        for non_coalescable in ["play", "pause", "next", "prev", "toggle_shuffle"] {
            let sp = PlaybackCmd::SpotifyControl {
                action: non_coalescable.to_string(),
                value: None,
                starting_play: false,
            };
            let am = PlaybackCmd::AppleControl {
                action: non_coalescable.to_string(),
                value: None,
            };
            assert_eq!(sp.coalesce_key(), None, "sp {non_coalescable}");
            assert_eq!(am.coalesce_key(), None, "am {non_coalescable}");
        }
        assert_eq!(
            PlaybackCmd::SpotifyPlayTracks {
                tracks: vec![],
                start_index: 0,
                shuffle: false,
                pref_dev: None,
            }
            .coalesce_key(),
            None
        );
        assert_eq!(
            PlaybackCmd::ApplePlayTracks {
                tracks: vec![],
                start_index: 0,
                shuffle: false,
            }
            .coalesce_key(),
            None
        );
    }

    #[test]
    fn next_playback_seq_is_strictly_monotonic() {
        let seq = AtomicU64::new(0);
        assert_eq!(next_playback_seq(&seq), 1);
        assert_eq!(next_playback_seq(&seq), 2);
        assert_eq!(next_playback_seq(&seq), 3);
    }
}
