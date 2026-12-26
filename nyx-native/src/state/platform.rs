use super::*;

impl AppState {
    // ---- Dual-Platform Switcher (Apple Music <-> Spotify) ----

    pub fn switch_platform(&mut self, target: ActivePlatform) {
        if self.active_platform == target {
            return;
        }
        // Save outgoing platform cache
        let outgoing = PlatformCache {
            shelves: std::mem::take(&mut self.shelves),
            top_albums: std::mem::take(&mut self.top_albums),
            top_playlists: std::mem::take(&mut self.top_playlists),
            top_songs: std::mem::take(&mut self.top_songs),
            playlists: std::mem::take(&mut self.playlists),
            lib_albums: std::mem::take(&mut self.lib_albums),
            lib_songs: std::mem::take(&mut self.lib_songs),
            recent_tracks: std::mem::take(&mut self.recent_tracks),
            library_status: std::mem::take(&mut self.library_status),
            loaded: match self.active_platform {
                ActivePlatform::AppleMusic => self.apple_cache.loaded,
                ActivePlatform::Spotify => self.spotify_cache.loaded,
            },
        };
        match self.active_platform {
            ActivePlatform::AppleMusic => self.apple_cache = outgoing,
            ActivePlatform::Spotify => self.spotify_cache = outgoing,
        }

        // Swap in target platform cache
        let incoming = match target {
            ActivePlatform::AppleMusic => std::mem::take(&mut self.apple_cache),
            ActivePlatform::Spotify => std::mem::take(&mut self.spotify_cache),
        };
        let was_loaded = incoming.loaded;
        self.shelves = incoming.shelves;
        self.top_albums = incoming.top_albums;
        self.top_playlists = incoming.top_playlists;
        self.top_songs = incoming.top_songs;
        self.playlists = incoming.playlists;
        self.lib_albums = incoming.lib_albums;
        self.lib_songs = incoming.lib_songs;
        self.recent_tracks = incoming.recent_tracks;
        self.library_status = incoming.library_status;
        self.library_filter.clear();
        match target {
            ActivePlatform::AppleMusic => self.apple_cache.loaded = was_loaded,
            ActivePlatform::Spotify => self.spotify_cache.loaded = was_loaded,
        }

        self.active_platform = target;
        self.settings.active_platform = match target {
            ActivePlatform::AppleMusic => "apple".to_string(),
            ActivePlatform::Spotify => "spotify".to_string(),
        };
        self.save_settings();

        self.nav_history.clear();
        self.nav_scroll_history.clear();
        self.detail = None;
        self.artist_detail = None;
        self.track_menu = None;
        self.playlist_menu = None;
        self.playlist_modal = None;
        self.cancel_queue_drag();
        // Loved/lyrics state belongs to the outgoing platform's track;
        // don't let it bleed into the incoming platform.
        self.loved_song_id.clear();
        self.is_loved = false;
        self.loved_epoch += 1;
        self.lyrics_loading = false;
        self.lyric_focus_springs.clear();
        self.lyric_blur_springs.clear();
        self.hovered_lyric_idx = None;
        self.spotify_device_menu_open = false;
        self.search_songs.clear();
        self.search_artists.clear();
        self.search_albums.clear();
        self.search_playlists.clear();
        self.search_term_shown.clear();
        self.active_view = ActiveView::Home;
        self.detail_gen += 1;
        self.artist_gen += 1;
        self.search_gen += 1;
        self.lyrics_gen += 1;
        self.page_scroll.snap(0.0);
        self.sidebar_scroll.snap(0.0);
        if self.immersive_open || self.cinema_mode {
            self.set_immersive(false);
        }
        self.trigger_page_transition(PageTransitionDir::Tab, 0.34);

        match target {
            ActivePlatform::AppleMusic => {
                self.snap = am_agent::get_snapshot();
                self.snap_synced_at = Instant::now();
                self.lyrics_song_id.clear();
                self.lyrics_lines.clear();
                self.lyrics_source.clear();
                self.translation_source.clear();
                if !was_loaded {
                    self.loading_text = Some("正在從 Apple Music 同步曲庫…".to_string());
                    self.load_home();
                    self.load_library();
                } else {
                    self.loading_text = None;
                }
            }
            ActivePlatform::Spotify => {
                let hydrated = if spotify_soloist::is_ready() {
                    Some(spotify_soloist::get_live_playback())
                } else if spotify_player::is_connected() {
                    Some(spotify_player::get_live_playback())
                } else {
                    None
                };
                self.lyrics_song_id.clear();
                self.lyrics_lines.clear();
                self.lyrics_source.clear();
                self.translation_source.clear();
                if let Some(sp) = hydrated.filter(|p| p.now_playing.is_some() || p.active) {
                    let now = Instant::now();
                    let sp_q = self.settings.spotify_audio_quality.as_str();
                    let sp_lossless = spotify_soloist::is_ready() && sp_q == "lossless";
                    self.snap = empty_playback_snap(sp.volume.clamp(0.0, 1.0));
                    self.snap.connected = sp.active;
                    self.snap.playing = sp.playing;
                    self.snap.position_sec = sp.position_sec;
                    self.snap.duration_sec = sp.duration_sec;
                    self.snap.shuffle_mode = if sp.shuffle { 1 } else { 0 };
                    self.snap.repeat_mode = sp.repeat_mode;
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
                    let np_clone = sp.now_playing.clone();
                    self.snap.now_playing = sp.now_playing;
                    self.spotify_active_device = sp.device;
                    self.snap_synced_at = now;
                    self.last_agent_pos_sec = sp.position_sec;
                    if let Some(t) = np_clone {
                        let tid = t.effective_id().to_string();
                        if !tid.is_empty() {
                            self.fetch_lyrics(
                                tid.clone(),
                                tid.clone(),
                                t.title,
                                t.artist,
                                t.duration_ms,
                            );
                            self.fetch_song_rating(tid, t.id);
                        }
                    }
                } else {
                    self.snap = empty_playback_snap(self.settings.volume.clamp(0.0, 1.0));
                    self.snap_synced_at = Instant::now();
                }
                if spotify_api::is_authorized() {
                    if !was_loaded {
                        self.loading_text = Some("正在從 Spotify 同步曲庫…".to_string());
                        self.load_home();
                        self.load_library();
                    } else {
                        self.loading_text = None;
                    }
                    self.poll_spotify_playback_now();
                    self.refresh_spotify_devices();
                } else {
                    self.loading_text = None;
                }
            }
        }
        self.sync_smtc(true);
    }

    /// Everything fetched once after launch.
    pub fn load_startup_content(&mut self) {
        self.load_home();
        self.load_library();
        self.auto_start_embedded_spotify();
        self.auto_start_soloist();
        if self.active_platform == ActivePlatform::Spotify && spotify_api::is_authorized() {
            self.poll_spotify_playback_now();
            self.refresh_spotify_devices();
        }
        self.check_for_updates(true);
    }

    /// At sign-in the network is often not up yet: wait for it, but no longer than two minutes.
    pub fn load_startup_content_when_online(&self) {
        let tx = self.tx.clone();
        // A plain thread, because quitting would wait for a task on the runtime.
        std::thread::spawn(move || {
            use std::net::ToSocketAddrs;
            let until = Instant::now() + Duration::from_secs(120);
            while Instant::now() < until
                && ("music.apple.com", 443).to_socket_addrs().is_err()
            {
                std::thread::sleep(Duration::from_secs(2));
            }
            let _ = tx.send(UiMsg::NetworkReady);
        });
    }

    // ---- Theme, startup and mini player ----

    /// Picks up the Windows light/dark setting. Returns true if the theme changed.
    pub fn sync_system_theme(&mut self) -> bool {
        if !self.settings.follow_system_theme {
            return false;
        }
        match desktop::system_uses_light_theme() {
            Some(light) if light != self.settings.light_theme => {
                self.settings.light_theme = light;
                self.clear_blur_lyrics_flag = true;
                self.save_settings();
                true
            }
            _ => false,
        }
    }

    pub fn toggle_autostart(&mut self) {
        let result = desktop::set_autostart(!self.autostart);
        self.autostart = desktop::autostart_enabled();
        if let Err(e) = result {
            let now = Instant::now();
            self.toast = Some((
                format!("無法變更開機啟動：{e}"),
                true,
                now,
                now + Duration::from_secs(5),
            ));
        }
    }

    /// Puts the caret in a search box; the collapsed sidebar has none, so the page is used.
    pub fn focus_search(&mut self) {
        if self.settings.sidebar_collapsed {
            self.navigate_to(ActiveView::Search);
            self.page_scroll.snap(0.0);
        }
        self.focused_input = InputField::Search;
        self.input_all_selected = !self.search_query.is_empty();
    }

    pub fn toggle_sidebar(&mut self) {
        self.settings.sidebar_collapsed = !self.settings.sidebar_collapsed;
        self.focused_input = InputField::None;
        self.save_settings();
    }

    pub fn toggle_desktop_lyrics(&mut self) {
        self.settings.desktop_lyrics = !self.settings.desktop_lyrics;
        self.save_settings();
        if self.settings.desktop_lyrics && self.snap.now_playing.is_none() {
            let now = Instant::now();
            let text = "播放歌曲時就會顯示桌面歌詞".to_string();
            self.toast = Some((text, false, now, now + Duration::from_secs(3)));
        }
    }

    pub fn toggle_desktop_lyrics_lock(&mut self) {
        self.settings.desktop_lyrics_locked = !self.settings.desktop_lyrics_locked;
        self.desktop_lyrics_locked_at = Some(Instant::now());
        self.save_settings();
    }

    pub fn set_mini_mode(&mut self, on: bool) {
        self.mini_mode = on;
        self.focused_input = InputField::None;
        self.text_selection = None;
        self.track_menu = None;
        self.playlist_menu = None;
        self.sleep_menu = None;
        self.lyrics_source_menu = None;
        self.spotify_device_menu_open = false;
    }

    pub fn start_spotify_login(&mut self) {
        self.start_embedded_spotify();
    }

    pub fn check_for_updates(&mut self, silent: bool) {
        if matches!(
            self.update_status,
            UpdateStatus::Checking | UpdateStatus::Downloading(_, _)
        ) {
            return;
        }
        self.update_status = UpdateStatus::Checking;
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            if silent {
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
            let result = updater::check_for_updates().await;
            let _ = tx.send(UiMsg::UpdateChecked { silent, result });
        });
    }

    pub fn start_download_update(&mut self) {
        let info = match self.update_status.clone() {
            UpdateStatus::Available(i) => i,
            _ => return,
        };
        self.update_status = UpdateStatus::Downloading(info.clone(), 0.01);
        let now = Instant::now();
        self.toast = Some((
            format!("開始下載 v{}，完成後將自動重啟套用更新…", info.version),
            false,
            now,
            now + Duration::from_secs(4),
        ));
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let tx_p = tx.clone();
            match updater::download_and_prepare_update(info, move |frac| {
                let _ = tx_p.send(UiMsg::UpdateProgress(frac));
            })
            .await
            {
                Ok(()) => {
                    let _ = tx.send(UiMsg::UpdateReadyToRestart);
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::UpdateFailed(e));
                }
            }
        });
    }

    pub fn start_apple_webview_login(&mut self, clear_cookies: bool) {
        if self.apple_auth_in_progress || crate::apple_login::is_login_window_open() {
            return;
        }
        self.apple_auth_in_progress = true;
        let now = Instant::now();
        self.toast = Some((
            "正在開啟 Apple Music 官方登入視窗，完成登入後將自動關閉…".to_string(),
            false,
            now,
            now + Duration::from_secs(4),
        ));
        let tx = self.tx.clone();
        let rt = self.rt.clone();
        crate::apple_login::launch_login_window(clear_cookies, move |capture_res| match capture_res
        {
            Ok(payload) => {
                rt.spawn(async move {
                    let dev_opt = if payload.developer_token.is_empty() {
                        None
                    } else {
                        Some(payload.developer_token.as_str())
                    };
                    let sf_opt = if payload.storefront.is_empty() {
                        None
                    } else {
                        Some(payload.storefront.as_str())
                    };
                    let res = am_api::set_and_verify_credentials(
                        &payload.user_token,
                        dev_opt,
                        sf_opt,
                        None,
                        None,
                    )
                    .await;
                    let _ = tx.send(UiMsg::AppleAuthDone(res));
                });
            }
            Err(e) => {
                let _ = tx.send(UiMsg::AppleAuthDone(Err(e)));
            }
        });
    }

    pub fn submit_apple_manual_token(&mut self) {
        if self.apple_auth_in_progress {
            return;
        }
        let raw = self.apple_token_input.trim().to_string();
        if raw.len() < 16 {
            let now = Instant::now();
            self.toast = Some((
                "請貼上有效的 media-user-token（或含 media-user-token 的 Cookie）".to_string(),
                true,
                now,
                now + Duration::from_secs(4),
            ));
            return;
        }
        self.apple_auth_in_progress = true;
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let res = am_api::set_and_verify_credentials(&raw, None, None, None, None).await;
            let _ = tx.send(UiMsg::AppleAuthDone(res));
        });
    }

    pub fn logout_apple(&mut self) {
        am_api::clear_user_auth();
        self.apple_cache = PlatformCache::default();
        self.loved_ids.clear();
        if self.active_platform == ActivePlatform::AppleMusic {
            self.shelves.clear();
            self.top_albums.clear();
            self.top_playlists.clear();
            self.top_songs.clear();
            self.playlists.clear();
            self.lib_albums = Arc::default();
            self.lib_songs = Arc::default();
            self.recent_tracks = Arc::default();
            self.library_status = LibraryStatus::default();
            self.loading_text = None;
        }
        let now = Instant::now();
        self.toast = Some((
            "已登出 Apple Music 帳戶".to_string(),
            false,
            now,
            now + Duration::from_secs(3),
        ));
    }

    pub fn auto_start_embedded_spotify(&mut self) {
        if !spotify_player::has_cached_credentials() {
            return;
        }
        let tx_st = self.tx.clone();
        let tx_pb = self.tx.clone();
        let seq_pb = Arc::clone(&self.sp_playback_seq);
        let norm = true;
        spotify_player::start_with_cached_credentials(
            self.rt.clone(),
            norm,
            move |st| {
                let _ = tx_st.send(UiMsg::SpotifyEngineStatus(st));
            },
            move |pb| {
                let gen = next_playback_seq(&seq_pb);
                let _ = tx_pb.send(UiMsg::SpotifyPlaybackLoaded { gen, state: pb });
            },
        );
    }

    pub fn start_embedded_spotify(&mut self) {
        let tx_st = self.tx.clone();
        let tx_pb = self.tx.clone();
        let seq_pb = Arc::clone(&self.sp_playback_seq);
        let norm = true;
        spotify_player::authorize_and_start(
            self.rt.clone(),
            norm,
            move |st| {
                let _ = tx_st.send(UiMsg::SpotifyEngineStatus(st));
            },
            move |pb| {
                let gen = next_playback_seq(&seq_pb);
                let _ = tx_pb.send(UiMsg::SpotifyPlaybackLoaded { gen, state: pb });
            },
        );
    }

    pub fn stop_embedded_spotify(&mut self) {
        spotify_player::shutdown();
        self.sp_engine_status = EmbeddedPlayerStatus::Disconnected;
        let now = Instant::now();
        self.toast = Some((
            "已停止在這台電腦播放 Spotify".to_string(),
            false,
            now,
            now + Duration::from_secs(3),
        ));
        self.refresh_spotify_devices();
    }

    pub fn auto_start_soloist(&mut self) {
        if !spotify_soloist::has_api_key() {
            return;
        }
        let key = spotify_soloist::load_api_key();
        self.spotify_client_id_input = key.clone();
        self.launch_soloist_with_key(key);
    }

    pub fn start_soloist(&mut self) {
        let key = self.spotify_client_id_input.trim().to_string();
        let effective = if key.len() >= 12 {
            key
        } else {
            spotify_soloist::load_api_key()
        };
        if effective.len() < 12 {
            let now = Instant::now();
            self.toast = Some((
                "請先貼上有效的 Spotify Soloist API Key".to_string(),
                true,
                now,
                now + Duration::from_secs(4),
            ));
            return;
        }
        self.soloist_key_edit_open = false;
        self.focused_input = InputField::None;
        spotify_player::release_spirc_for_soloist();
        self.launch_soloist_with_key(effective);
    }

    fn launch_soloist_with_key(&mut self, key: String) {
        let tx_st = self.tx.clone();
        let tx_pb = self.tx.clone();
        let seq_pb = Arc::clone(&self.sp_playback_seq);
        let init_vol = self.settings.volume.clamp(0.0, 1.0);
        spotify_soloist::start(
            self.rt.clone(),
            key,
            init_vol,
            move |st| {
                let _ = tx_st.send(UiMsg::SoloistStatus(st));
            },
            move |pb| {
                let gen = next_playback_seq(&seq_pb);
                let _ = tx_pb.send(UiMsg::SpotifyPlaybackLoaded { gen, state: pb });
            },
        );
    }

    pub fn stop_soloist(&mut self) {
        spotify_soloist::shutdown();
        self.soloist_status = if spotify_soloist::has_api_key() {
            SoloistStatus::Stopped
        } else {
            SoloistStatus::NotConfigured
        };
        let now = Instant::now();
        self.toast = Some((
            "已停止 Soloist".to_string(),
            false,
            now,
            now + Duration::from_secs(3),
        ));
        self.refresh_spotify_devices();
    }

    pub fn logout_spotify(&mut self) {
        // Invalidate every in-flight async result that could resurrect
        // Spotify state after the clear below: generation counters for
        // detail/artist/search/lyrics, playback sequence, loved epoch.
        // Home/library/device/playlist results are additionally dropped in
        // poll_updates while Spotify is unauthorized.
        self.detail_gen += 1;
        self.artist_gen += 1;
        self.search_gen += 1;
        self.lyrics_gen += 1;
        self.loved_epoch += 1;
        self.sp_playback_applied_seq = next_playback_seq(&self.sp_playback_seq);
        spotify_soloist::clear_user_session();
        spotify_player::disconnect_and_clear();
        self.sp_engine_status = EmbeddedPlayerStatus::Disconnected;
        self.soloist_status = if spotify_soloist::has_api_key() {
            SoloistStatus::Stopped
        } else {
            SoloistStatus::NotConfigured
        };
        self.spotify_auth_in_progress = false;
        spotify_api::logout();
        self.spotify_cache = PlatformCache::default();
        self.spotify_devices.clear();
        self.spotify_active_device = None;
        self.spotify_device_menu_open = false;
        self.spotify_error = None;
        // Loved ids from both platforms share one set; clearing it is the
        // only way to guarantee no Spotify loved state survives logout.
        // The current track's rating is re-fetched on next playback.
        self.loved_ids.clear();
        self.loved_local_seq.clear();
        if self.active_platform == ActivePlatform::Spotify {
            self.shelves.clear();
            self.top_albums.clear();
            self.top_playlists.clear();
            self.top_songs.clear();
            self.playlists.clear();
            self.lib_albums = Arc::default();
            self.lib_songs = Arc::default();
            self.recent_tracks = Arc::default();
            self.library_status = LibraryStatus::default();
            self.search_songs.clear();
            self.search_artists.clear();
            self.search_albums.clear();
            self.search_playlists.clear();
            self.search_term_shown.clear();
            self.detail = None;
            self.artist_detail = None;
            self.track_menu = None;
            self.playlist_menu = None;
            self.playlist_modal = None;
            self.cancel_queue_drag();
            self.lyrics_song_id.clear();
            self.lyrics_lines.clear();
            self.lyrics_source.clear();
            self.translation_source.clear();
            self.lyrics_loading = false;
            self.lyric_focus_springs.clear();
            self.lyric_blur_springs.clear();
            self.hovered_lyric_idx = None;
            self.loved_song_id.clear();
            self.is_loved = false;
            self.loading_text = None;
            self.snap = empty_playback_snap(self.settings.volume.clamp(0.0, 1.0));
            self.snap_synced_at = Instant::now();
        }
        let now = Instant::now();
        self.toast = Some((
            "已登出 Spotify 帳戶".to_string(),
            false,
            now,
            now + Duration::from_secs(3),
        ));
    }

    pub fn poll_spotify_playback_now(&self) {
        if matches!(spotify_soloist::get_status(), SoloistStatus::Reconnecting(_)) {
            return;
        }
        if !spotify_api::is_authorized() {
            return;
        }
        if spotify_soloist::is_ready() {
            spotify_soloist::request_state_sync();
            return;
        }
        let tx = self.tx.clone();
        // Sequence assigned at request time: if a newer poll or engine push
        // event lands first, this result is dropped as stale on arrival.
        let gen = next_playback_seq(&self.sp_playback_seq);
        self.rt.spawn(async move {
            if let Ok(pb) = spotify_api::get_playback_state().await {
                let _ = tx.send(UiMsg::SpotifyPlaybackLoaded { gen, state: pb });
            }
        });
    }

    pub fn refresh_spotify_devices(&self) {
        if !spotify_api::is_authorized() {
            return;
        }
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            if let Ok(devs) = spotify_api::get_devices().await {
                let _ = tx.send(UiMsg::SpotifyDevicesLoaded(devs));
            }
        });
    }

    pub fn transfer_spotify_device(&mut self, device_id: String, device_name: String) {
        self.spotify_device_menu_open = false;
        let play_now = self.snap.playing;
        let _ = self.playback_cmd_tx.send(PlaybackCmd::SpotifyTransfer {
            device_id,
            device_name,
            play_now,
        });
    }
}
