use super::*;

/// Dispatches a clicked/pressed `UiAction` onto `AppState`.
pub fn handle_action(
    state: &mut AppState,
    action: UiAction,
    mouse_x: f32,
    mouse_y: f32,
    hwnd: windows::Win32::Foundation::HWND,
) {
    use windows::Win32::UI::Input::KeyboardAndMouse::SetCapture;
    use windows::Win32::UI::WindowsAndMessaging::{
        IsZoomed, PostMessageW, ShowWindow, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, WM_CLOSE,
    };

    // Any click that is not focusing a text input releases keyboard
    // focus, so playback shortcuts (Space etc.) work after clicking
    // play/buttons instead of typing into a stale search box.
    if !matches!(action, UiAction::FocusInput(_)) {
        state.focused_input = InputField::None;
        state.input_all_selected = false;
    }
    if matches!(
        action,
        UiAction::PlayQueueIdx(_)
            | UiAction::PlayStrip(..)
            | UiAction::PlayTrack { .. }
            | UiAction::PlayCollection(..)
    ) {
        state.note_manual_skip();
    }
    match action {
        UiAction::None | UiAction::Occlude => {}
        UiAction::Nav(v) => {
            // Pressing 搜尋 again while its results are showing starts a new search.
            if v == ActiveView::Search
                && state.active_view == ActiveView::Search
                && !state.immersive_open
                && !state.search_term_shown.is_empty()
            {
                state.reset_search();
            }
            if v != state.active_view {
                state.library_filter.clear();
            }
            state.navigate_to(v);
            // An empty search page is only useful with the search box ready for typing.
            if v == ActiveView::Search && state.search_term_shown.is_empty() {
                state.focused_input = InputField::Search;
            }
        }
        UiAction::SearchFor(term) => {
            state.search_query = term;
            state.run_search();
        }
        UiAction::ClearRecentSearches => {
            state.settings.recent_searches.clear();
            state.save_settings();
        }
        UiAction::SetLibraryOrder(order) => match state.active_view {
            ActiveView::Albums => state.album_order = order,
            _ => state.song_order = order,
        },
        UiAction::ClearLibraryFilter => state.library_filter.clear(),
        UiAction::ClearSearch => {
            state.reset_search();
            state.focused_input = InputField::Search;
        }
        UiAction::Back => state.navigate_back(),
        UiAction::FocusInput(f) => {
            if state.focused_input != f {
                state.input_all_selected = false;
            }
            state.focused_input = f;
        }
        UiAction::OpenCollection(c, key) => state.open_collection(c, key.as_deref()),
        UiAction::OpenArtist { name, id } => {
            state.track_menu = None;
            state.open_artist(name, id);
        }
        UiAction::PlayCollection(ct, id) => {
            state.playlist_menu = None;
            state.mosaic.played = id.clone();
            state.play_collection_now(ct, id);
        }
        UiAction::PlayTrack {
            tracks,
            idx,
            shuffle,
        } => state.play_tracks(tracks, idx, shuffle),
        UiAction::PlayQueueIdx(idx) => {
            if state.active_platform == ActivePlatform::Spotify {
                state.play_spotify_queue_index(idx);
            } else {
                state.rt.spawn(async move {
                    let _ =
                        tokio::task::spawn_blocking(move || crate::am_agent::play_queue_index(idx))
                            .await;
                });
            }
        }
        UiAction::TogglePlay => {
            state.play_pressed = true;
            state.send_control("toggle", None);
        }
        UiAction::Prev => state.send_control("prev", None),
        UiAction::Next => state.send_control("next", None),
        UiAction::ToggleShuffle => {
            let next = if state.snap.shuffle_mode > 0 { 0.0 } else { 1.0 };
            state.send_control("shuffle", Some(next));
        }
        UiAction::CycleRepeat => {
            let next = ((state.snap.repeat_mode + 1) % 3) as f64;
            state.send_control("repeat", Some(next));
        }
        UiAction::ToggleLove => {
            state.track_menu = None;
            state.toggle_love_current();
        }
        UiAction::ToggleLoveTrack(track) => {
            state.track_menu = None;
            state.toggle_love_track(track);
        }
        UiAction::OpenTrackMenu(track, x, y, origin) => state.open_track_menu(track, x, y, origin),
        UiAction::OpenPlaylistMenu(card, x, y) => state.open_playlist_menu(card, x, y),
        UiAction::ClosePlaylistMenu => state.playlist_menu = None,
        UiAction::EditQueue(edit) => state.edit_queue(edit),
        UiAction::StartQueueDrag(row) => {
            state.begin_queue_drag(row, mouse_y);
            unsafe {
                SetCapture(hwnd);
            }
        }
        UiAction::RemoveFromPlaylist(card, track) => state.remove_track_from_playlist(card, track),
        UiAction::CloseTrackMenu => state.track_menu = None,
        UiAction::ToggleMenuPlaylists => {
            if let Some(ref mut m) = state.track_menu {
                m.show_playlists = !m.show_playlists;
            }
        }
        UiAction::AddTrackToPlaylist {
            playlist_id,
            playlist_name,
            track,
        } => state.add_track_to_playlist(playlist_id, playlist_name, track),
        UiAction::OpenPlaylistModal(kind) => state.open_playlist_modal(kind),
        UiAction::ClosePlaylistModal => state.close_playlist_modal(),
        UiAction::SubmitPlaylistModal => state.submit_playlist_modal(),
        UiAction::AddToLibrary {
            col_type,
            id,
            catalog_id,
            label,
        } => state.add_to_library(col_type, id, catalog_id, label),
        UiAction::QueueTrack { track, play_next } => state.queue_track_action(track, play_next),
        UiAction::StartTrackRadio(track) => state.start_track_radio(track),
        UiAction::CopyText(s) => {
            state.track_menu = None;
            if crate::write_clipboard_text(hwnd, &s) {
                let now = Instant::now();
                state.toast = Some((
                    "已複製到剪貼簿".to_string(),
                    false,
                    now,
                    now + std::time::Duration::from_secs(2),
                ));
            }
        }
        UiAction::ToggleMute => state.toggle_mute(),
        UiAction::ToggleTimeMode => state.show_remaining_time = !state.show_remaining_time,
        UiAction::ToggleImmersive => {
            let next = !state.immersive_open;
            state.set_immersive(next);
        }
        UiAction::SetImmersive(open) => state.set_immersive(open),
        UiAction::SetCinema(open) => state.set_cinema(open),
        UiAction::SetImmersiveTab(tab) => {
            if !state.immersive_open {
                state.set_immersive(true);
            }
            state.set_immersive_tab(tab);
        }
        UiAction::ToggleCinemaPanel(tab) => state.toggle_cinema_panel(tab),
        UiAction::SeekTo(sec) => {
            let now = Instant::now();
            state.manual_lyrics_scroll_until = None;
            state.snap.position_sec = sec;
            state.snap_synced_at = now;
            state.last_agent_pos_sec = sec;
            state.seek_hold_until = Some(now + std::time::Duration::from_millis(450));
            state.send_control("seek", Some(sec));
        }
        UiAction::StartDrag(target) => {
            state.drag_target = target;
            state.apply_slider(target, mouse_x, mouse_y);
            unsafe {
                SetCapture(hwnd);
            }
        }
        UiAction::WinMin => unsafe {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
        },
        UiAction::WinMax => unsafe {
            let _ = ShowWindow(hwnd, if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
        },
        UiAction::QuitApp => unsafe {
            let _ = PostMessageW(
                Some(hwnd),
                windows::Win32::UI::WindowsAndMessaging::WM_COMMAND,
                windows::Win32::Foundation::WPARAM(crate::TRAY_CMD_QUIT),
                Default::default(),
            );
        },
        UiAction::WinClose => unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, Default::default(), Default::default());
        },
        UiAction::ToggleSidebar => state.toggle_sidebar(),
        UiAction::SetMiniMode(on) => state.set_mini_mode(on),
        UiAction::ToggleSleepMenu(x, y) => {
            state.sleep_menu = if state.sleep_menu.is_some() { None } else { Some((x, y)) };
        }
        UiAction::CloseSleepMenu => state.sleep_menu = None,
        UiAction::SetSleepMinutes(minutes) => state.set_sleep_minutes(minutes),
        UiAction::SetSleepEndOfTrack => state.set_sleep_end_of_track(),
        UiAction::CancelSleepTimer => state.cancel_sleep_timer(),
        UiAction::AdjustLyricsOffset(delta) => state.adjust_lyrics_offset(delta),
        UiAction::FollowSystemTheme => {
            state.settings.follow_system_theme = true;
            if !state.sync_system_theme() {
                state.save_settings();
            }
        }
        UiAction::ToggleAutostart => state.toggle_autostart(),
        UiAction::SetLightTheme(light) => {
            state.settings.follow_system_theme = false;
            state.settings.light_theme = light;
            state.clear_blur_lyrics_flag = true;
            state.save_settings();
        }
        UiAction::SetStyle(style) => state.set_style(style),
        UiAction::PlayStrip(idx, from) => {
            state.strip_clicked = Some((from, Instant::now()));
            handle_action(state, UiAction::PlayQueueIdx(idx), mouse_x, mouse_y, hwnd);
        }
        UiAction::SetAccent(i) => {
            state.settings.dynamic_accent = i == 0;
            state.settings.accent_preset = i.saturating_sub(1);
            state.save_settings();
        }
        UiAction::SetLyricLayout(row, choice) => {
            state.settings.lyric_layout[row] = choice;
            state.clear_blur_lyrics_flag = true;
            state.lyrics_scroll_initialized = false;
            state.save_settings();
        }
        UiAction::RecordKey(i) => {
            state.record_key = Some(i);
            state.toast = None;
        }
        UiAction::ResetKeys => {
            state.record_key = None;
            state.settings.shortcuts.clear();
            state.save_settings();
        }
        UiAction::ToggleDynamicAccent => {
            state.settings.dynamic_accent = !state.settings.dynamic_accent;
            state.save_settings();
        }
        UiAction::ToggleAmbientGlow => {
            state.settings.ambient_glow = !state.settings.ambient_glow;
            state.save_settings();
        }
        UiAction::ToggleFluidMotion => {
            state.settings.fluid_motion = !state.settings.fluid_motion;
            state.save_settings();
        }
        UiAction::ToggleKaraoke => {
            state.settings.karaoke_words = !state.settings.karaoke_words;
            state.save_settings();
        }
        UiAction::ToggleDesktopLyrics => state.toggle_desktop_lyrics(),
        UiAction::ToggleDesktopLyricsLock => state.toggle_desktop_lyrics_lock(),
        UiAction::QueueSelectMode => state.toggle_selection(),
        UiAction::QueueSelect(i) => state.select_upcoming_row(i),
        UiAction::QueueAll => state.select_upcoming(),
        UiAction::QueueApply(front) => state.apply_selection(front),
        UiAction::ToggleCrispLyrics => {
            state.settings.crisp_lyrics = !state.settings.crisp_lyrics;
            state.save_settings();
        }
        UiAction::FollowLyrics => {
            state.manual_lyrics_scroll_until = None;
        }
        UiAction::SettingsSection(section) => {
            state.settings_section = section;
            state.page_scroll.snap(0.0);
        }
        UiAction::ToggleLyricsTranslation => {
            state.settings.lyrics_translation = !state.settings.lyrics_translation;
            state.save_settings();
            state.clear_blur_lyrics_flag = true;
            if state.settings.lyrics_translation
                && !state.lyrics_fetched_with_translation
                && state.snap.now_playing.is_some()
            {
                state.refetch_current_lyrics();
            }
        }
        UiAction::ToggleThirdPartyLyrics => {
            state.settings.third_party_lyrics = !state.settings.third_party_lyrics;
            state.save_settings();
            state.refetch_current_lyrics();
        }
        UiAction::ToggleDiscordRpc => {
            state.settings.discord_rpc = !state.settings.discord_rpc;
            state.save_settings();
            state.sync_discord_rpc(true);
        }
        UiAction::AdjustLyricsSize(delta) => {
            state.settings.lyrics_size = (state.settings.lyrics_size + delta).clamp(20.0, 40.0);
            state.clear_blur_lyrics_flag = true;
            state.save_settings();
        }
        UiAction::SetFontFamily(fam) => {
            state.settings.font_family = fam;
            state.clear_blur_lyrics_flag = true;
            state.reload_fonts_flag = true;
            state.save_settings();
            state.ensure_fonts_for_settings(true);
        }
        UiAction::SetEnglishFont(en) => {
            state.settings.english_font = en;
            state.clear_blur_lyrics_flag = true;
            state.reload_fonts_flag = true;
            state.save_settings();
            state.ensure_fonts_for_settings(true);
        }
        UiAction::SetAnimSpeed(spd) => {
            state.settings.anim_speed = spd;
            state.save_settings();
        }
        UiAction::SetFrameRate(rate) => {
            state.settings.frame_rate = rate;
            state.save_settings();
        }
        UiAction::SetAudioQuality(q) => state.set_audio_quality(q),
        UiAction::SetSpotifyAudioQuality(q) => state.set_spotify_audio_quality(q),
        UiAction::ToggleSettingsApple => {
            state.settings_am_expanded = !state.settings_am_expanded;
        }
        UiAction::ToggleSettingsSpotify => {
            state.settings_sp_expanded = !state.settings_sp_expanded;
        }
        UiAction::ToggleCloseToTray => {
            state.settings.close_to_tray = !state.settings.close_to_tray;
            state.save_settings();
        }
        UiAction::ApplyProfile => {
            state.settings.display_name = state.display_name_input.trim().to_string();
            state.settings.avatar_url = state.avatar_url_input.trim().to_string();
            state.save_settings();
            let now = Instant::now();
            state.toast = Some((
                "已更新個人名稱與頭像".to_string(),
                false,
                now,
                now + std::time::Duration::from_secs(3),
            ));
        }
        UiAction::SwitchPlatform(plat) => state.switch_platform(plat),
        UiAction::StartSpotifyLogin => state.start_spotify_login(),
        UiAction::LogoutSpotify => state.logout_spotify(),
        UiAction::OpenExternalUrl(url) => spotify_api::open_url_in_browser(&url),
        UiAction::ToggleSpotifyDeviceMenu => {
            state.spotify_device_menu_open = !state.spotify_device_menu_open;
            if state.spotify_device_menu_open {
                state.refresh_spotify_devices();
            }
        }
        UiAction::CloseSpotifyDeviceMenu => state.spotify_device_menu_open = false,
        UiAction::RefreshSpotifyDevices => state.refresh_spotify_devices(),
        UiAction::TransferSpotifyDevice(id, name) => state.transfer_spotify_device(id, name),
        UiAction::StartEmbeddedSpotify => state.start_embedded_spotify(),
        UiAction::StopEmbeddedSpotify => state.stop_embedded_spotify(),
        UiAction::SyncSoloist => {
            let now = Instant::now();
            let sent = spotify_soloist::probe();
            if sent {
                state.refresh_spotify_devices();
            }
            // The connection is checked every few seconds, so its status is up to date.
            let (label, is_error) = match spotify_soloist::get_status() {
                SoloistStatus::Ready if sent => ("Soloist 連線正常，已配對", false),
                SoloistStatus::WaitingPair if sent => ("Soloist 連線正常，等待配對", false),
                _ => ("Soloist 沒有回應", true),
            };
            state.toast = Some((label.into(), is_error, now, now + std::time::Duration::from_secs(3)));
        }
        UiAction::StartSoloist => state.start_soloist(),
        UiAction::StopSoloist => state.stop_soloist(),
        UiAction::ToggleSoloistKeyEdit => {
            state.soloist_key_edit_open = !state.soloist_key_edit_open;
            if state.soloist_key_edit_open {
                state.spotify_client_id_input = spotify_soloist::load_api_key();
                state.focused_input = InputField::SpotifyClientId;
            }
        }
        UiAction::StartAppleLogin(clear_cookies) => state.start_apple_webview_login(clear_cookies),
        UiAction::SubmitAppleManualToken => state.submit_apple_manual_token(),
        UiAction::ToggleAppleManualToken => {
            state.apple_manual_token_open = !state.apple_manual_token_open;
        }
        UiAction::LogoutApple => state.logout_apple(),
        UiAction::CheckForUpdates => state.check_for_updates(false),
        UiAction::DownloadAndInstallUpdate => state.start_download_update(),
        UiAction::RefreshSpotifyHome => {
            state.spotify_error = None;
            state.loading_text = Some("正在重新同步 Spotify 曲庫…".to_string());
            state.load_home();
            state.load_library();
            state.poll_spotify_playback_now();
            state.refresh_spotify_devices();
        }
        UiAction::ToggleLyricsSourceMenu(ax, ay, open_up) => {
            if state.lyrics_source_menu.is_some() {
                state.lyrics_source_menu = None;
            } else {
                state.lyrics_source_menu = Some((ax, ay, open_up));
            }
        }
        UiAction::CloseLyricsSourceMenu => state.lyrics_source_menu = None,
        UiAction::SetLyricsSourcePref(pref) => {
            state.lyrics_source_menu = None;
            state.lyrics_source_pref = pref;
            state.clear_blur_lyrics_flag = true;
            let now = Instant::now();
            state.toast = Some((
                format!("已切換歌詞來源：{}", pref.label()),
                false,
                now,
                now + std::time::Duration::from_secs(3),
            ));
            state.refetch_current_lyrics();
        }
    }
}
