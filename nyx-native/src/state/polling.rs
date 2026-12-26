use super::*;

pub(super) fn parse_card(v: &Value, default_type: &str) -> Option<CollectionCard> {
    let id = v.get("id").and_then(Value::as_str)?.to_string();
    let name = v.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    if id.is_empty() || name.is_empty() {
        return None;
    }
    Some(CollectionCard {
        id,
        col_type: v
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or(default_type)
            .to_string(),
        name,
        subtitle: v
            .get("subtitle")
            .or_else(|| v.get("artist"))
            .or_else(|| v.get("curator"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        artwork: v
            .get("artwork")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        can_edit: v.get("canEdit").and_then(Value::as_bool).unwrap_or(false),
    })
}

pub(super) fn parse_track(v: &Value) -> Option<AgentTrack> {
    let id = v.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    let title = v
        .get("title")
        .or_else(|| v.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if title.is_empty() {
        return None;
    }
    let art = v
        .get("artwork")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let art_sm = v
        .get("artworkSmall")
        .and_then(Value::as_str)
        .unwrap_or(&art)
        .to_string();
    Some(AgentTrack {
        id: id.clone(),
        catalog_id: v
            .get("catalogId")
            .and_then(Value::as_str)
            .unwrap_or(&id)
            .to_string(),
        title,
        artist: v
            .get("artist")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        album: v
            .get("album")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        artwork: art,
        artwork_small: art_sm,
        bg_color: v
            .get("bgColor")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        duration_ms: v
            .get("durationMs")
            .or_else(|| v.get("durationMillis"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
        kind: v
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("songs")
            .to_string(),
        audio_traits: v
            .get("audioTraits")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

impl AppState {
    /// Polls async UI messages & `AMPLibraryAgent` COM snapshot (every 60ms) with
    /// monotonic drift-corrected playhead clock. Returns true if visual redraw is needed.
    pub fn poll_updates(&mut self) -> bool {
        let mut dirty = false;
        if self.active_view == ActiveView::Settings && self.settings_section == SettingsTab::Connections {
            let flags = am_agent::connection_flags();
            if flags != self.apple_flags {
                self.apple_flags = flags;
                dirty = true;
            }
        }
        while let Ok(msg) = self.rx.try_recv() {
            dirty = true;
            match msg {
                UiMsg::HomeLoaded {
                    platform,
                    shelves,
                    top_albums,
                    top_playlists,
                    top_songs,
                } => {
                    // A Spotify load issued before logout must not resurrect
                    // cleared content when it lands afterwards.
                    if platform == ActivePlatform::Spotify && !spotify_api::is_authorized() {
                        continue;
                    }
                    if platform == ActivePlatform::Spotify {
                        self.spotify_error = None;
                    }
                    if platform == self.active_platform {
                        self.shelves = shelves;
                        self.top_albums = top_albums;
                        self.top_playlists = top_playlists;
                        self.top_songs = top_songs;
                        self.loading_text = None;
                        match platform {
                            ActivePlatform::AppleMusic => self.apple_cache.loaded = true,
                            ActivePlatform::Spotify => self.spotify_cache.loaded = true,
                        }
                    } else {
                        let c = match platform {
                            ActivePlatform::AppleMusic => &mut self.apple_cache,
                            ActivePlatform::Spotify => &mut self.spotify_cache,
                        };
                        c.shelves = shelves;
                        c.top_albums = top_albums;
                        c.top_playlists = top_playlists;
                        c.top_songs = top_songs;
                        c.loaded = true;
                    }
                }
                UiMsg::LibraryLoaded {
                    platform,
                    playlists,
                    albums,
                    songs,
                    recent,
                    status,
                } => {
                    let authorized = match platform {
                        ActivePlatform::AppleMusic => am_api::is_authorized(),
                        ActivePlatform::Spotify => spotify_api::is_authorized(),
                    };
                    if !authorized {
                        continue;
                    }
                    let (albums, songs, recent) =
                        (Arc::new(albums), Arc::new(songs), Arc::new(recent));
                    if platform == self.active_platform {
                        self.playlists = playlists;
                        self.lib_albums = albums;
                        self.lib_songs = songs;
                        self.recent_tracks = recent;
                        self.library_status = status;
                        self.loading_text = None;
                    } else {
                        let c = match platform {
                            ActivePlatform::AppleMusic => &mut self.apple_cache,
                            ActivePlatform::Spotify => &mut self.spotify_cache,
                        };
                        c.playlists = playlists;
                        c.lib_albums = albums;
                        c.lib_songs = songs;
                        c.recent_tracks = recent;
                        c.library_status = status;
                    }
                }
                UiMsg::LibraryFailed { platform, message } => {
                    if platform == self.active_platform {
                        self.library_status = LibraryStatus::Failed;
                    } else {
                        match platform {
                            ActivePlatform::AppleMusic => &mut self.apple_cache,
                            ActivePlatform::Spotify => &mut self.spotify_cache,
                        }
                        .library_status = LibraryStatus::Failed;
                    }
                    let _ = self.tx.send(UiMsg::ContentLoadFailed { platform, message });
                }
                UiMsg::SearchLoaded {
                    gen,
                    platform,
                    term,
                    songs,
                    artists,
                    albums,
                    playlists,
                } => {
                    if gen == self.search_gen
                        && term == self.search_term_shown
                        && platform == self.active_platform
                    {
                        self.search_term_shown = term;
                        self.search_songs = songs;
                        self.search_artists = artists;
                        self.search_albums = albums;
                        self.search_playlists = playlists;
                        self.search_status = SearchStatus::Done;
                        self.loading_text = None;
                    }
                }
                UiMsg::SearchFailed { gen, message } => {
                    if gen == self.search_gen {
                        self.search_status = SearchStatus::Failed;
                        self.loading_text = None;
                        let now = Instant::now();
                        self.toast = Some((message, true, now, now + Duration::from_secs(5)));
                    }
                }
                UiMsg::NetworkReady => self.load_startup_content(),
                UiMsg::SpotifyAuthDone(res) => {
                    self.spotify_auth_in_progress = false;
                    match res {
                        Ok(auth) => {
                            if !auth.user_avatar.is_empty() {
                                self.ensure_art_loaded(&auth.user_avatar);
                            }
                            let now = Instant::now();
                            self.toast = Some((
                                format!("已連結 Spotify 帳戶：{}", auth.user_name),
                                false,
                                now,
                                now + Duration::from_secs(4),
                            ));
                            self.spotify_cache.loaded = false;
                            if self.active_platform == ActivePlatform::Spotify {
                                self.load_home();
                                self.load_library();
                                self.poll_spotify_playback_now();
                                self.refresh_spotify_devices();
                            }
                        }
                        Err(e) => {
                            let now = Instant::now();
                            self.toast = Some((
                                format!("Spotify 登入失敗：{e}"),
                                true,
                                now,
                                now + Duration::from_secs(5),
                            ));
                        }
                    }
                }
                UiMsg::SpotifyPlaybackLoaded { gen, state: sp } => {
                    // Drop out-of-order polls/refreshes: a newer playback
                    // state (poll or engine push event) was already applied.
                    if gen > self.sp_playback_applied_seq {
                        self.sp_playback_applied_seq = gen;
                    }
                    if gen == self.sp_playback_applied_seq
                        && self.active_platform == ActivePlatform::Spotify
                        && spotify_api::is_authorized()
                    {
                        let now = Instant::now();
                        let prev_id = self
                            .snap
                            .now_playing
                            .as_ref()
                            .map(|t| t.effective_id().to_string())
                            .unwrap_or_default();
                        let next_id = sp
                            .now_playing
                            .as_ref()
                            .map(|t| t.effective_id().to_string())
                            .unwrap_or_default();
                        let dragging_seek = matches!(
                            self.drag_target,
                            DragTarget::DockSeek | DragTarget::CinemaSeek
                        );
                        let dragging_vol = matches!(
                            self.drag_target,
                            DragTarget::DockVol | DragTarget::CinemaVol
                        );
                        let in_seek_hold = self.seek_hold_until.is_some_and(|u| now < u);
                        let prev_playing = self.snap.playing;
                        let est_pos = self.smooth_position_sec();
                        self.snap.connected = sp.active;
                        self.snap.playing = sp.playing;
                        self.snap.duration_sec = sp.duration_sec;
                        let hold_shuffle_repeat = self
                            .shuffle_repeat_hold_until
                            .is_some_and(|until| now < until);
                        if !hold_shuffle_repeat {
                            self.snap.shuffle_mode = if sp.shuffle { 1 } else { 0 };
                            self.snap.repeat_mode = sp.repeat_mode;
                        }
                        let sp_q = self.settings.spotify_audio_quality.as_str();
                        let sp_lossless = spotify_soloist::is_ready() && sp_q == "lossless";
                        self.snap.audio_format = if sp.active {
                            Some(if spotify_soloist::is_ready() {
                                match sp_q {
                                    "very-high" => "Ogg 320k".to_string(),
                                    "high" => "Ogg 160k".to_string(),
                                    "normal" => "Ogg 96k".to_string(),
                                    _ => "Lossless".to_string(),
                                }
                            } else {
                                "Spotify".to_string()
                            })
                        } else {
                            None
                        };
                        self.snap.bit_depth = if sp.active && sp_lossless {
                            Some(24)
                        } else {
                            None
                        };
                        self.snap.sample_rate = if sp.active && sp_lossless {
                            Some(44100)
                        } else {
                            None
                        };
                        if !dragging_vol && sp.active {
                            self.snap.volume = sp.volume;
                        }
                        if !dragging_seek && (!in_seek_hold || prev_id != next_id) {
                            let track_changed = prev_id != next_id;
                            let state_changed = prev_playing != sp.playing;
                            let drift = (sp.position_sec - est_pos).abs();
                            let drift_thresh = if spotify_soloist::is_ready() { 0.03 } else { 0.25 };
                            let stale_anchor = now.duration_since(self.snap_synced_at) >= Duration::from_secs(2);
                            if track_changed || state_changed || !sp.playing || drift > drift_thresh || stale_anchor {
                                self.snap.position_sec = sp.position_sec;
                                self.snap_synced_at = now;
                                self.last_agent_pos_sec = sp.position_sec;
                            }
                        }
                        if !sp.queue.is_empty() {
                            self.snap.queue = sp
                                .queue
                                .into_iter()
                                .enumerate()
                                .map(|(i, tr)| crate::am_agent::QueueTrackItem {
                                    track: tr,
                                    queue_index: i,
                                    is_current: i == 0,
                                })
                                .collect();
                        } else if let Some(ref np) = sp.now_playing {
                            // Authoritative empty queue with a now-playing
                            // track: replace any stale queue instead of
                            // keeping rows from a previous context.
                            let stale = self.snap.queue.first().map_or(true, |q| {
                                q.track.effective_id() != np.effective_id()
                            });
                            if stale {
                                self.snap.queue = vec![crate::am_agent::QueueTrackItem {
                                    track: np.clone(),
                                    queue_index: 0,
                                    is_current: true,
                                }];
                            }
                        } else {
                            // Nothing playing and no queue: clear stale rows
                            // so they cannot be clicked into a wrong index.
                            self.snap.queue.clear();
                        }
                        self.snap.now_playing = sp.now_playing;
                        self.spotify_active_device = sp.device;
                        if !next_id.is_empty() && next_id != self.lyrics_song_id {
                            if let Some(ref t) = self.snap.now_playing.clone() {
                                self.fetch_lyrics(
                                    next_id.clone(),
                                    next_id.clone(),
                                    t.title.clone(),
                                    t.artist.clone(),
                                    t.duration_ms,
                                );
                                self.fetch_song_rating(next_id, t.id.clone());
                            }
                        }
                        self.sync_discord_rpc(false);
                        self.sync_smtc(false);
                    } else if gen == self.sp_playback_applied_seq
                        && spotify_api::is_authorized()
                        && spotify_soloist::is_ready()
                    {
                        self.sync_smtc(false);
                    }
                }
                UiMsg::SpotifyDevicesLoaded(devs) => {
                    if !spotify_api::is_authorized() {
                        continue;
                    }
                    if let Some(act) = devs.iter().find(|d| d.is_active).cloned() {
                        self.spotify_active_device = Some(act);
                    }
                    self.spotify_devices = devs;
                }
                UiMsg::SpotifyEngineStatus(st) => {
                    let prev = std::mem::replace(&mut self.sp_engine_status, st.clone());
                    let now = Instant::now();
                    match st {
                        EmbeddedPlayerStatus::Authorizing => {
                            self.spotify_auth_in_progress = true;
                            self.toast = Some((
                                "已開啟瀏覽器，請完成一次性 Spotify 授權…".to_string(),
                                false,
                                now,
                                now + Duration::from_secs(5),
                            ));
                        }
                        EmbeddedPlayerStatus::Connecting => {
                            self.spotify_auth_in_progress = true;
                        }
                        EmbeddedPlayerStatus::Connected(_) => {
                            self.spotify_auth_in_progress = false;
                            let freshly_connected =
                                !matches!(prev, EmbeddedPlayerStatus::Connected(_));
                            if freshly_connected {
                                self.spotify_cache.loaded = false;
                                self.spotify_error = None;
                                let tx = self.tx.clone();
                                self.rt.spawn(async move {
                                    let res = spotify_api::refresh_profile_from_session().await;
                                    let _ = tx.send(UiMsg::SpotifyAuthDone(res));
                                });
                            }
                            self.refresh_spotify_devices();
                            if self.active_platform == ActivePlatform::Spotify {
                                self.poll_spotify_playback_now();
                            }
                        }
                        EmbeddedPlayerStatus::Error(msg) => {
                            self.spotify_auth_in_progress = false;
                            self.toast = Some((msg, true, now, now + Duration::from_secs(6)));
                        }
                        EmbeddedPlayerStatus::Disconnected => {
                            self.spotify_auth_in_progress = false;
                            if matches!(prev, EmbeddedPlayerStatus::Connected(_)) {
                                self.refresh_spotify_devices();
                            }
                        }
                    }
                }
                UiMsg::SoloistStatus(st) => {
                    // A later status may already be on its way.
                    if st != spotify_soloist::get_status() || st == self.soloist_status {
                        continue;
                    }
                    let prev = std::mem::replace(&mut self.soloist_status, st.clone());
                    let now = Instant::now();
                    match st {
                        SoloistStatus::Reconnecting(1) => {
                            self.toast = Some((
                                "Soloist 連線中斷，正在重新連線…".into(),
                                false,
                                now,
                                now + Duration::from_secs(3),
                            ));
                        }
                        SoloistStatus::Reconnecting(_) => {}
                        SoloistStatus::Downloading => {
                            self.toast = Some((
                                "正在下載 Spotify Soloist…".to_string(),
                                false,
                                now,
                                now + Duration::from_secs(6),
                            ));
                        }
                        SoloistStatus::WaitingPair => {
                            if !matches!(prev, SoloistStatus::WaitingPair | SoloistStatus::Ready) {
                                self.toast = Some((
                                    "請在相同區域網路的 Spotify App 選擇「Nyx Soloist」完成配對"
                                        .to_string(),
                                    false,
                                    now,
                                    now + Duration::from_secs(8),
                                ));
                            }
                            self.refresh_spotify_devices();
                        }
                        SoloistStatus::Ready => {
                            self.soloist_key_edit_open = false;
                            if !matches!(prev, SoloistStatus::Ready) {
                                self.toast = Some((
                                    "「Nyx Soloist」已就緒，可以開始播放"
                                        .to_string(),
                                    false,
                                    now,
                                    now + Duration::from_secs(4),
                                ));
                            }
                            self.refresh_spotify_devices();
                        }
                        SoloistStatus::Error(msg) => {
                            self.toast = Some((msg, true, now, now + Duration::from_secs(7)));
                        }
                        SoloistStatus::Stopped | SoloistStatus::NotConfigured | SoloistStatus::Starting => {}
                    }
                }
                UiMsg::DetailLoaded { gen, detail } => {
                    // Only the latest detail request may apply, and only
                    // while the user is still on that detail page; a stale
                    // completion must not yank navigation back here.
                    if gen == self.detail_gen {
                        self.loading_text = None;
                        if self.active_view == ActiveView::Detail {
                            self.detail = Some(detail);
                        }
                    }
                }
                UiMsg::ArtistLoaded { gen, artist } => {
                    if gen == self.artist_gen {
                        self.loading_text = None;
                        if self.active_view == ActiveView::Artist {
                            self.artist_detail = Some(artist);
                        }
                    }
                }
                UiMsg::LyricsLoaded {
                    gen,
                    is_final,
                    song_id,
                    lines,
                    lyrics_source,
                    translation_source,
                } => {
                    if gen == self.lyrics_gen && song_id == self.lyrics_song_id {
                        let same_count =
                            !self.lyrics_lines.is_empty() && self.lyrics_lines.len() == lines.len();
                        if !same_count {
                            self.lyric_focus_springs = vec![Spring1D::settled(0.0); lines.len()];
                            self.lyric_blur_springs = vec![Spring1D::settled(2.2); lines.len()];
                            if self.lyrics_lines.is_empty() {
                                self.lyrics_scroll_spring.snap(0.0);
                                self.lyrics_scroll_initialized = false;
                            }
                            self.hovered_lyric_idx = None;
                        }
                        self.lyrics_lines = lines;
                        self.lyrics_source = lyrics_source;
                        self.translation_source = translation_source;
                        // Partial (progress) results keep the loading flag
                        // until the final result for this generation lands.
                        if is_final {
                            self.lyrics_loading = false;
                        }
                        self.clear_blur_lyrics_flag = true;
                    }
                }
                UiMsg::SongRatingLoaded {
                    song_id,
                    loved,
                    toggle_seq,
                    epoch,
                } => {
                    // Drop results from before a platform switch/logout, and
                    // fetches that started before a newer local toggle.
                    let local_seq = self
                        .loved_local_seq
                        .get(&song_id)
                        .copied()
                        .unwrap_or(0);
                    if epoch == self.loved_epoch && local_seq <= toggle_seq {
                        if loved {
                            self.loved_ids.insert(song_id.clone());
                        } else {
                            self.loved_ids.remove(&song_id);
                        }
                        if song_id == self.loved_song_id {
                            self.is_loved = loved;
                        }
                    }
                }
                UiMsg::TrackRatingUpdated {
                    song_id,
                    catalog_id,
                    loved,
                    toggle_seq,
                    epoch,
                } => {
                    // Rollback of a failed toggle: only apply if no newer
                    // local toggle for this song has superseded it.
                    let local_seq = [&song_id, &catalog_id]
                        .iter()
                        .filter_map(|k| self.loved_local_seq.get(*k).copied())
                        .max()
                        .unwrap_or(0);
                    if epoch != self.loved_epoch || local_seq > toggle_seq {
                        continue;
                    }
                    for k in [&song_id, &catalog_id] {
                        if !k.is_empty() {
                            if loved {
                                self.loved_ids.insert(k.clone());
                            } else {
                                self.loved_ids.remove(k);
                            }
                        }
                    }
                    let is_curr = self.snap.now_playing.as_ref().is_some_and(|np| {
                        let np_eff = np.effective_id();
                        (!song_id.is_empty() && (np_eff == song_id || np.id == song_id))
                            || (!catalog_id.is_empty()
                                && (np_eff == catalog_id || np.catalog_id == catalog_id))
                    });
                    if is_curr {
                        self.is_loved = loved;
                    }
                }
                UiMsg::PlaylistChanged { platform, id, change } => {
                    self.apply_playlist_change(platform, &id, change)
                }
                UiMsg::PlaylistCreated { platform, card } => {
                    // Route to the platform the playlist was created on, even
                    // if the user switched platforms while it was in flight.
                    if platform == ActivePlatform::Spotify && !spotify_api::is_authorized() {
                        continue;
                    }
                    let list = if platform == self.active_platform {
                        &mut self.playlists
                    } else {
                        match platform {
                            ActivePlatform::AppleMusic => &mut self.apple_cache.playlists,
                            ActivePlatform::Spotify => &mut self.spotify_cache.playlists,
                        }
                    };
                    if !list.iter().any(|c| c.id == card.id) {
                        list.insert(0, card);
                    }
                }
                UiMsg::RadioTracksReady {
                    platform,
                    name,
                    tracks,
                } => {
                    if self.active_platform == platform && !tracks.is_empty() {
                        let msg = if name.trim().is_empty() {
                            "已開啟相似歌曲電台".to_string()
                        } else {
                            format!("已開始播放電台「{}」", name.trim())
                        };
                        self.play_tracks(Arc::new(tracks), 0, false);
                        let now = Instant::now();
                        self.toast = Some((msg, false, now, now + Duration::from_secs(3)));
                    }
                }
                UiMsg::ContentLoadFailed { platform, message } => {
                    // Keep whatever content is already shown; only surface
                    // the failure and clear the loading flag.
                    if platform == self.active_platform {
                        self.loading_text = None;
                        let now = Instant::now();
                        self.toast = Some((
                            message,
                            true,
                            now,
                            now + Duration::from_secs(5),
                        ));
                    }
                }
                UiMsg::ArtDecoded(d) => {
                    self.art_failed_at.remove(&d.url);
                    self.cover_tones.insert(d.url.clone(), d.tone);
                    self.pending_gpu_art.push(d);
                }
                UiMsg::ArtDecodeFailed(url) => {
                    self.art_decode_requested.remove(&url);
                    self.art_failed_at.insert(url, Instant::now());
                }
                UiMsg::ProfileSynced => {
                    let av = am_api::get_auth_snapshot().user_avatar;
                    if !av.is_empty() {
                        self.ensure_art_loaded(&av);
                    }
                }
                UiMsg::FontsReady => {
                    self.reload_fonts_flag = true;
                }
                UiMsg::AppleAuthDone(res) => {
                    self.apple_auth_in_progress = false;
                    match res {
                        Ok(auth) => {
                            self.apple_token_input.clear();
                            self.apple_manual_token_open = false;
                            if self.focused_input == InputField::AppleToken {
                                self.focused_input = InputField::None;
                            }
                            if !auth.user_avatar.is_empty() {
                                self.ensure_art_loaded(&auth.user_avatar);
                            }
                            let sf = auth.storefront.to_ascii_uppercase();
                            let who = if auth.user_name.is_empty() {
                                format!("地區：{sf}")
                            } else {
                                format!("{}（{sf}）", auth.user_name)
                            };
                            let now = Instant::now();
                            self.toast = Some((
                                format!("已登入 Apple Music：{who}"),
                                false,
                                now,
                                now + Duration::from_secs(4),
                            ));
                            self.apple_cache.loaded = false;
                            if self.active_platform == ActivePlatform::AppleMusic {
                                self.loading_text = Some("正在從 Apple Music 同步曲庫…".to_string());
                                self.load_home();
                                self.load_library();
                            }
                        }
                        Err(e) => {
                            let now = Instant::now();
                            self.toast = Some((
                                e,
                                true,
                                now,
                                now + Duration::from_secs(4),
                            ));
                        }
                    }
                }
                UiMsg::UpdateChecked { silent, result } => match result {
                    Ok(UpdateCheckResult::Available(info)) => {
                        let ver = info.version.clone();
                        self.update_status = UpdateStatus::Available(info);
                        let now = Instant::now();
                        self.toast = Some((
                            format!("發現新版本 v{ver}，可至「外觀與設定」一鍵更新"),
                            false,
                            now,
                            now + Duration::from_secs(5),
                        ));
                    }
                    Ok(UpdateCheckResult::UpToDate { latest_tag, .. }) => {
                        self.update_status = UpdateStatus::UpToDate(latest_tag.clone());
                        if !silent {
                            let now = Instant::now();
                            self.toast = Some((
                                format!("目前已是最新版本（v{}）", updater::CURRENT_VERSION),
                                false,
                                now,
                                now + Duration::from_secs(3),
                            ));
                        }
                    }
                    Err(e) => {
                        self.update_status = UpdateStatus::Error(e.clone());
                        if !silent {
                            let now = Instant::now();
                            self.toast = Some((
                                e,
                                true,
                                now,
                                now + Duration::from_secs(4),
                            ));
                        }
                    }
                },
                UiMsg::UpdateProgress(p) => {
                    if let UpdateStatus::Downloading(ref info, _) = self.update_status {
                        let info_c = info.clone();
                        self.update_status = UpdateStatus::Downloading(info_c, p);
                    }
                }
                UiMsg::UpdateReadyToRestart => {
                    self.request_quit_for_update = true;
                }
                UiMsg::UpdateFailed(e) => {
                    self.update_status = UpdateStatus::Error(e.clone());
                    let now = Instant::now();
                    self.toast = Some((e, true, now, now + Duration::from_secs(5)));
                }
                UiMsg::SpotifyError(e) => {
                    self.spotify_error = Some(e.clone());
                    if self.active_platform == ActivePlatform::Spotify {
                        self.loading_text = None;
                    }
                    let now = Instant::now();
                    self.toast = Some((e, true, now, now + Duration::from_secs(5)));
                }
                UiMsg::SmtcCmd(cmd) => {
                    self.handle_smtc_command(cmd);
                }
                UiMsg::Toast { text, is_error } => {
                    let now = Instant::now();
                    if is_error {
                        self.loading_text = None;
                    }
                    self.toast = Some((text, is_error, now, now + Duration::from_secs(4)));
                }
            }
        }

        let now = Instant::now();
        if let Some((_, _, _, until)) = self.toast {
            if now >= until {
                self.toast = None;
                dirty = true;
            }
        }

        if self.active_platform == ActivePlatform::AppleMusic
            && now.duration_since(self.last_poll_at) >= Duration::from_millis(60)
        {
            self.last_poll_at = now;
            let (mut fresh, reuse_queue) = am_agent::poll_snapshot(&self.snap);
            let prev_id = self
                .snap
                .now_playing
                .as_ref()
                .map(|t| t.effective_id().to_string())
                .unwrap_or_default();
            let next_id = fresh
                .now_playing
                .as_ref()
                .map(|t| t.effective_id().to_string())
                .unwrap_or_default();

            let est_pos = self.smooth_position_sec();
            let track_changed = prev_id != next_id;
            let state_changed = fresh.connected != self.snap.connected
                || fresh.last_error != self.snap.last_error
                || fresh.playing != self.snap.playing
                || fresh.shuffle_mode != self.snap.shuffle_mode
                || fresh.repeat_mode != self.snap.repeat_mode
                || fresh.audio_format != self.snap.audio_format
                || track_changed
                || !reuse_queue;
            let dragging_seek = matches!(self.drag_target, DragTarget::DockSeek | DragTarget::CinemaSeek);
            let dragging_vol = matches!(self.drag_target, DragTarget::DockVol | DragTarget::CinemaVol);
            let in_seek_hold = self.seek_hold_until.is_some_and(|until| now < until);
            let vol_changed = !dragging_vol && (fresh.volume - self.snap.volume).abs() > 0.01;
            let agent_pos_moved = (fresh.position_sec - self.last_agent_pos_sec).abs() > 0.005;

            if state_changed || vol_changed || agent_pos_moved {
                let keep_shuffle = self.snap.shuffle_mode;
                let keep_repeat = self.snap.repeat_mode;
                let keep_vol = self.snap.volume;
                let keep_pos = self.snap.position_sec;
                let keep_synced = self.snap_synced_at;
                let agent_pos = fresh.position_sec;
                if reuse_queue {
                    fresh.queue = std::mem::take(&mut self.snap.queue);
                }
                self.snap = fresh;
                if self
                    .shuffle_repeat_hold_until
                    .is_some_and(|until| now < until)
                {
                    self.snap.shuffle_mode = keep_shuffle;
                    self.snap.repeat_mode = keep_repeat;
                }
                if dragging_vol {
                    self.snap.volume = keep_vol;
                }
                if dragging_seek || (in_seek_hold && !track_changed) {
                    self.snap.position_sec = keep_pos;
                    self.snap_synced_at = keep_synced;
                } else if track_changed || state_changed {
                    self.snap_synced_at = now;
                    self.last_agent_pos_sec = agent_pos;
                } else if agent_pos_moved {
                    self.last_agent_pos_sec = agent_pos;
                    if self.snap.playing {
                        let drift = agent_pos - est_pos;
                        if drift.abs() > 0.45 {
                            self.snap.position_sec = agent_pos;
                            self.snap_synced_at = now;
                        } else if drift > 0.0 {
                            self.snap.position_sec = est_pos + drift * 0.35;
                            self.snap_synced_at = now;
                        } else if drift < -0.18 {
                            self.snap.position_sec = est_pos + drift * 0.12;
                            self.snap_synced_at = now;
                        } else {
                            self.snap.position_sec = est_pos;
                            self.snap_synced_at = now;
                        }
                    } else {
                        self.snap.position_sec = agent_pos;
                        self.snap_synced_at = now;
                    }
                } else {
                    self.snap.position_sec = keep_pos;
                    self.snap_synced_at = keep_synced;
                }
                dirty = true;
            }

            if !next_id.is_empty() && next_id != self.lyrics_song_id {
                let (cat_id, title, artist, dur_ms) = self
                    .snap
                    .now_playing
                    .as_ref()
                    .map(|t| {
                        let c = if !t.catalog_id.is_empty() {
                            t.catalog_id.clone()
                        } else {
                            t.id.clone()
                        };
                        let d = if t.duration_ms > 0 {
                            t.duration_ms
                        } else {
                            (self.snap.duration_sec * 1000.0).round() as u64
                        };
                        (c, t.title.clone(), t.artist.clone(), d)
                    })
                    .unwrap_or_default();
                self.fetch_lyrics(next_id.clone(), cat_id.clone(), title, artist, dur_ms);
                self.fetch_song_rating(next_id.clone(), cat_id);
                dirty = true;
            }

            self.sync_discord_rpc(false);
            self.sync_smtc(false);
        } else if self.active_platform == ActivePlatform::Spotify
            && spotify_api::is_authorized()
            && now.duration_since(self.last_sp_poll_at)
                >= if spotify_soloist::is_ready() {
                    Duration::from_secs(12)
                } else {
                    Duration::from_millis(2000)
                }
        {
            self.last_sp_poll_at = now;
            self.poll_spotify_playback_now();
        }

        dirty
    }
}
